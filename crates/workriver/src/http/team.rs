//! The agents' own writes (page.md 21's A8 row): one route a row of the inventory's T1 to T17,
//! with T6a, each calling that row's one module function with the caller's own token, as an
//! agent's command line does. Each answers the row it wrote as the caller reads it now
//! ([`receipt`]: after the commit, never a failure); a stop or a close also tells the queue
//! which sidecars hear of it (`Event::More`).

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::routing::post;
use serde::Deserialize;
use serde_json::{Value, json};
use workriver_store::Sqlite;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking, receipt};
use super::projects::body;
use super::wire::{self, id, word};
use crate::access::Error;
use crate::agents::CloseAccepted;
use crate::ids::{AgentId, FindingId, IntentId, LineId, MergeRequestId, RepositoryId, TaskId};
use crate::merges::{self, Way};
use crate::views;
use crate::work::{self, Delivery, FindingState, Kind, Level, LineEdit, NewFinding, NewLine, NewTask, NewWorker, TaskEdit};

type View<'v> = <Sqlite as Backend>::View<'v>;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/intents/{id}/finish", post(finish))
        .route("/api/intents/{id}/lines", post(add_line))
        .route("/api/lines/{id}/edit", post(edit_line))
        .route("/api/lines/{id}/close", post(close_line))
        .route("/api/lines/{id}/drop", post(drop_line))
        .route("/api/lines/{id}/reopen", post(reopen_line))
        .route("/api/intents/{id}/tasks", post(add_task))
        .route("/api/tasks/{id}/edit", post(edit_task))
        .route("/api/tasks/{id}/assign", post(assign))
        .route("/api/tasks/{id}/assign-new", post(assign_new))
        .route("/api/tasks/{id}/drop", post(drop_task))
        .route("/api/tasks/{id}/start", post(start_task))
        .route("/api/tasks/{id}/deliver", post(deliver))
        .route("/api/tasks/{id}/evidence", post(add_evidence))
        .route("/api/tasks/{id}/notes", post(add_note))
        .route("/api/findings/{id}/decide", post(decide))
        .route("/api/lines/{id}/merge-requests", post(request_merge))
        .route("/api/merge-requests/{id}/withdraw", post(withdraw))
        .route("/api/merge-requests/{id}/done", post(merged))
        .route("/api/merge-requests/{id}/failed", post(merge_failed))
        .route("/api/intents/{id}/agents", post(start_worker))
        .route("/api/agents/{id}/stop", post(stop))
        .route("/api/agents/{id}/close", post(close))
        .route("/api/agents/{id}/resume", post(resume))
}

fn intent_id(s: &str) -> Result<IntentId, Refusal> {
    id(s, IntentId::parse, "intent id")
}

fn repository_id(s: &str) -> Result<RepositoryId, Refusal> {
    id(s, RepositoryId::parse, "repository id")
}

fn line_id(s: &str) -> Result<LineId, Refusal> {
    id(s, LineId::parse, "line id")
}

fn task_id(s: &str) -> Result<TaskId, Refusal> {
    id(s, TaskId::parse, "task id")
}

fn agent_id(s: &str) -> Result<AgentId, Refusal> {
    id(s, AgentId::parse, "agent id")
}

fn finding_id(s: &str) -> Result<FindingId, Refusal> {
    id(s, FindingId::parse, "finding id")
}

fn merge_id(s: &str) -> Result<MergeRequestId, Refusal> {
    id(s, MergeRequestId::parse, "merge request id")
}

/// One of `all` by its name on the wire ([`word`]), or the one refusal of a body.
fn one_of<T: std::fmt::Debug + Copy>(given: &str, all: &[T], what: &str) -> Result<T, Refusal> {
    all.iter().copied().find(|t| word(t) == given).ok_or_else(|| {
        let names: Vec<String> = all.iter().map(word).collect();
        Refusal::invalid("http.bad_body", format!("{given:?} is not a {what}: one of {}", names.join(", ")))
    })
}

/// What a write answers: under `key`, the row it wrote as the caller reads it now (`read`),
/// with `more`, what the write says besides; or, when that read fails, that it was written.
fn now(e: &Entry, key: &str, written: &str, more: Value, read: impl Fn(&Sqlite, &View<'_>) -> Result<Value, Error>) -> Answer {
    let b = e.parts.b;
    let with = |mut out: Value| {
        if let (Some(o), Some(m)) = (out.as_object_mut(), more.as_object()) {
            o.extend(m.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        out
    };
    let read = b.read(|v| read(b, v)).map_err(Refusal::from).map(|row| with(json!({ key: row })));
    receipt(with(json!({ key: written })), read)
}

fn team_now(e: &Entry, called: &Called, intent: &IntentId, more: Value) -> Answer {
    now(e, "team", intent.as_str(), more, |b, v| match work::show_team(b, v, &called.caller, intent)? {
        Some(t) => Ok(wire::team(&t, &lead_of(b, v, &t)?)),
        None => Ok(Value::Null),
    })
}

/// The teamlead of a team: its intent's role row (data.md 6.1), the one place that names it.
pub(super) fn lead_of(b: &Sqlite, v: &View<'_>, t: &work::Team) -> Result<AgentId, Error> {
    let broken = |why: String| Error::Fault(workriver_unit::Fault::new(workriver_unit::FaultKind::Broken, why));
    let i = work::intent(b, v, &t.intent)?.ok_or_else(|| broken(format!("the intent of team {} is not here", t.id)))?;
    Ok(crate::agents::role(b, v, &i.project, Some(&t.intent))?.ok_or_else(|| broken(format!("intent {} has no teamlead's row", t.intent)))?.id)
}

fn line_now(e: &Entry, called: &Called, line: &LineId, more: Value) -> Answer {
    now(e, "line", line.as_str(), more, |b, v| Ok(wire::line(&work::show_line(b, v, &called.caller, line)?)))
}

fn task_now(e: &Entry, called: &Called, task: &TaskId, more: Value) -> Answer {
    now(e, "task", task.as_str(), more, |b, v| Ok(wire::task(&work::show_task(b, v, e.parts.work.others, &called.caller, task)?)))
}

fn finding_now(e: &Entry, called: &Called, finding: &FindingId) -> Answer {
    now(e, "finding", finding.as_str(), json!({}), |b, v| Ok(wire::finding(&work::show_finding(b, v, &called.caller, finding)?)))
}

fn merge_now(e: &Entry, called: &Called, request: &MergeRequestId) -> Answer {
    now(e, "merge_request", request.as_str(), json!({}), |b, v| Ok(wire::merge_request(&merges::show(b, v, &called.caller, request)?)))
}

fn agent_now(e: &Entry, called: &Called, agent: &AgentId, more: Value) -> Answer {
    now(e, "agent", agent.as_str(), more, |b, v| Ok(wire::agent_parts(&views::agent(b, v, &called.caller, e.parts.agents.looks, std::time::Instant::now(), agent)?)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandoffIn {
    handoff: String,
}

/// T1 `team finish`.
async fn finish(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let x: HandoffIn = body(&b)?;
    blocking(move || {
        let handoff = e.parts.work.finish_team(&called.caller, &id, &x.handoff)?;
        team_now(&e, &called, &id, json!({"handoff": handoff.as_str()}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LineIn {
    title: String,
    #[serde(default)]
    repository: Option<String>,
    #[serde(default)]
    branch: Option<String>,
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    worktree: Option<String>,
}

/// T2 `line add`.
async fn add_line(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let x: LineIn = body(&b)?;
    let repository = x.repository.as_deref().map(repository_id).transpose()?;
    let new = NewLine { title: x.title, repository, branch: x.branch, base: x.base, worktree: x.worktree };
    blocking(move || {
        let made = e.parts.work.add_line(&called.caller, &id, &new)?;
        line_now(&e, &called, &made, json!({}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LineEditIn {
    title: Option<String>,
    branch: Option<String>,
    base: Option<String>,
    worktree: Option<String>,
}

/// T2 `line edit`.
async fn edit_line(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = line_id(&id)?;
    let x: LineEditIn = body(&b)?;
    let edit = LineEdit { title: x.title, branch: x.branch, base: x.base, worktree: x.worktree };
    blocking(move || {
        e.parts.work.edit_line(&called.caller, &id, &edit)?;
        line_now(&e, &called, &id, json!({}))
    })
    .await
}

/// T3 `line close`.
async fn close_line(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = line_id(&id)?;
    let x: HandoffIn = body(&b)?;
    blocking(move || {
        let handoff = e.parts.work.close_line(&called.caller, &id, &x.handoff)?;
        line_now(&e, &called, &id, json!({"handoff": handoff.as_str()}))
    })
    .await
}

/// T3 `line drop`.
async fn drop_line(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = line_id(&id)?;
    blocking(move || {
        e.parts.work.drop_line(&called.caller, &id)?;
        line_now(&e, &called, &id, json!({}))
    })
    .await
}

/// T4 `line reopen`.
async fn reopen_line(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = line_id(&id)?;
    blocking(move || {
        e.parts.work.reopen_line(&called.caller, &id)?;
        line_now(&e, &called, &id, json!({}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskIn {
    kind: String,
    title: String,
    text: String,
    #[serde(default)]
    line: Option<String>,
    #[serde(default)]
    blind: bool,
    #[serde(default)]
    after: Vec<String>,
    #[serde(default)]
    reviews: Option<String>,
    #[serde(default)]
    cause: Option<String>,
}

/// T5 `task add`.
async fn add_task(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let x: TaskIn = body(&b)?;
    let new = NewTask {
        kind: one_of(&x.kind, &[Kind::Implement, Kind::Review, Kind::Gate, Kind::Research], "task kind")?,
        title: x.title,
        text: x.text,
        line: x.line.as_deref().map(line_id).transpose()?,
        blind: x.blind,
        after: x.after.iter().map(|t| task_id(t)).collect::<Result<_, _>>()?,
        reviews: x.reviews.as_deref().map(task_id).transpose()?,
        cause: x.cause.as_deref().map(finding_id).transpose()?,
    };
    blocking(move || {
        let made = e.parts.work.add_task(&called.caller, &id, &new)?;
        task_now(&e, &called, &made, json!({}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskEditIn {
    title: Option<String>,
    text: Option<String>,
}

/// T5 `task edit`.
async fn edit_task(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = task_id(&id)?;
    let x: TaskEditIn = body(&b)?;
    let edit = TaskEdit { title: x.title, text: x.text };
    blocking(move || {
        e.parts.work.edit_task(&called.caller, &id, &edit)?;
        task_now(&e, &called, &id, json!({}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssignIn {
    agent: String,
}

/// T6 `task assign`.
async fn assign(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = task_id(&id)?;
    let x: AssignIn = body(&b)?;
    let agent = agent_id(&x.agent)?;
    blocking(move || {
        e.parts.work.assign(&called.caller, &id, &agent)?;
        task_now(&e, &called, &id, json!({}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkerIn {
    name: String,
    harness: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    dir: Option<String>,
}

impl From<WorkerIn> for NewWorker {
    fn from(w: WorkerIn) -> NewWorker {
        NewWorker { name: w.name, harness: w.harness, model: w.model, dir: w.dir }
    }
}

/// T6a `task assign --new`: the blind review's worker is made, and it is given the review.
async fn assign_new(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = task_id(&id)?;
    let new: NewWorker = body::<WorkerIn>(&b)?.into();
    blocking(move || {
        let made = e.parts.work.assign_new(&called.caller, &id, &new)?;
        task_now(&e, &called, &id, json!({"agent": made.as_str()}))
    })
    .await
}

/// T7 `task drop`.
async fn drop_task(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = task_id(&id)?;
    blocking(move || {
        e.parts.work.drop_task(&called.caller, &id)?;
        task_now(&e, &called, &id, json!({}))
    })
    .await
}

/// T8 `task start`.
async fn start_task(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = task_id(&id)?;
    blocking(move || {
        e.parts.work.start_task(&called.caller, &id)?;
        task_now(&e, &called, &id, json!({}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FindingIn {
    level: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeliverIn {
    note: String,
    #[serde(default)]
    findings: Vec<FindingIn>,
    #[serde(default)]
    reviewed_sha: Option<String>,
}

/// T9 `task deliver`.
async fn deliver(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = task_id(&id)?;
    let x: DeliverIn = body(&b)?;
    let findings = x.findings.into_iter().map(|f| Ok(NewFinding { level: one_of(&f.level, &[Level::P1, Level::P2, Level::P3], "finding level")?, text: f.text })).collect::<Result<_, Refusal>>()?;
    let d = Delivery { note: x.note, findings, reviewed_sha: x.reviewed_sha };
    blocking(move || {
        let found = e.parts.work.deliver(&called.caller, &id, &d)?;
        task_now(&e, &called, &id, json!({"findings_made": found.iter().map(|f| f.as_str()).collect::<Vec<_>>()}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvidenceIn {
    command: String,
    result: String,
}

/// T10 `task evidence`.
async fn add_evidence(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = task_id(&id)?;
    let x: EvidenceIn = body(&b)?;
    blocking(move || {
        let made = e.parts.work.add_evidence(&called.caller, &id, &x.command, &x.result)?;
        task_now(&e, &called, &id, json!({"evidence_made": made.as_str()}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoteIn {
    text: String,
}

/// T10 `task note`.
async fn add_note(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = task_id(&id)?;
    let x: NoteIn = body(&b)?;
    blocking(move || {
        let made = e.parts.work.add_note(&called.caller, &id, &x.text)?;
        task_now(&e, &called, &id, json!({"note_made": made.as_str()}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DecideIn {
    decision: String,
    #[serde(default)]
    note: Option<String>,
}

/// T11 `finding accept|reject|defer`.
async fn decide(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = finding_id(&id)?;
    let x: DecideIn = body(&b)?;
    let decision = one_of(&x.decision, &[FindingState::Accepted, FindingState::Rejected, FindingState::Deferred], "decision")?;
    blocking(move || {
        e.parts.work.decide(&called.caller, &id, decision, x.note.as_deref())?;
        finding_now(&e, &called, &id)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestIn {
    branch: String,
    head_sha: String,
}

/// T12 `merge request`.
async fn request_merge(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = line_id(&id)?;
    let x: RequestIn = body(&b)?;
    blocking(move || {
        let made = e.parts.merges.request(&called.caller, &id, &x.branch, &x.head_sha)?;
        merge_now(&e, &called, &made)
    })
    .await
}

/// T13 `merge withdraw`.
async fn withdraw(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = merge_id(&id)?;
    blocking(move || {
        e.parts.merges.withdraw(&called.caller, &id)?;
        merge_now(&e, &called, &id)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DoneIn {
    sha: String,
    how: String,
}

/// T13a `merge done`.
async fn merged(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = merge_id(&id)?;
    let x: DoneIn = body(&b)?;
    let how = one_of(&x.how, &[Way::FastForward, Way::MergeCommit, Way::Other], "way of merging")?;
    blocking(move || {
        e.parts.merges.done(&called.caller, &id, &x.sha, how)?;
        merge_now(&e, &called, &id)
    })
    .await
}

/// T13a `merge failed`.
async fn merge_failed(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = merge_id(&id)?;
    let x: NoteIn = body(&b)?;
    blocking(move || {
        e.parts.merges.failed(&called.caller, &id, &x.text)?;
        merge_now(&e, &called, &id)
    })
    .await
}

/// T14 `agent start`: a worker of the intent.
async fn start_worker(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let new: NewWorker = body::<WorkerIn>(&b)?.into();
    blocking(move || {
        let made = e.parts.agents.start_worker(&called.caller, &id, &new)?;
        agent_now(&e, &called, &made, json!({}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StopIn {
    generation: u32,
    turn: u32,
}

/// T15 `agent stop`, and W28 the user's: the turn named.
async fn stop(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = agent_id(&id)?;
    let x: StopIn = body(&b)?;
    blocking(move || {
        let action = e.parts.agents.stop_turn(&called.caller, &id, x.generation, x.turn)?;
        let stopping = json!({"waits": action.as_str()});
        agent_now(&e, &called, &id, json!({"stopping": stopping}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CloseIn {
    generation: u32,
}

/// T16 `agent close`, and W29 the user's: the generation named.
async fn close(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = agent_id(&id)?;
    let x: CloseIn = body(&b)?;
    blocking(move || {
        let accepted = e.parts.agents.close(&called.caller, &id, x.generation)?;
        let closing = match accepted {
            CloseAccepted::Waits => "waits",
            CloseAccepted::AlreadyClosed => "already_closed",
            CloseAccepted::Over => "over",
        };
        agent_now(&e, &called, &id, json!({"closing": closing}))
    })
    .await
}

/// T17 `agent resume`.
async fn resume(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = agent_id(&id)?;
    blocking(move || {
        let generation = e.parts.agents.resume(&called.caller, &id)?;
        agent_now(&e, &called, &id, json!({"generation": generation}))
    })
    .await
}
