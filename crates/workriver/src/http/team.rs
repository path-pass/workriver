//! The agents' own writes (page.md 21's A8 row): one route a row of the inventory's T1 to T17,
//! with T6a, each calling that row's one module function with the caller's own token, as an
//! agent's command line does. Each answers the row it wrote as the caller reads it now
//! ([`receipt`]: after the commit, never a failure); a stop or a close also tells the queue
//! which sidecars hear of it (`Event::More`).

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::routing::post;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use crate::store::Sqlite;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Receipt, Refusal, Written, blocking, receipt};
use super::chat::{Sent, sent, stored};
use super::diff::{Link, on_copies};
use super::projects::body;
use super::wire::agents::Agent;
use super::wire::merges::MergeRequest;
use super::wire::work::{Finding, Line, TaskDetail, Team};
use super::wire::{id, word};
use crate::access::Error;
use crate::agents::CloseAccepted;
use crate::ids::{AgentId, EvidenceId, FindingId, IntentId, LineId, MessageId, MergeRequestId, NoteId, RepositoryId, TaskId};
use crate::merges::{self, Way};
use crate::views;
use crate::work::{GateOption, self, Delivery, DeliveryFiles, FindingState, Kind, Level, LineEdit, NewFinding, NewLine, NewTask, NewWorker, NoteOn, Outcome, TaskEdit};

type View<'v> = <Sqlite as Backend>::View<'v>;

pub(super) fn routes() -> super::Operations {
    vec![
        ("/api/intents/{id}/finish", post(finish)),
        ("/api/intents/{id}/lines", post(add_line)),
        ("/api/lines/{id}/edit", post(edit_line)),
        ("/api/lines/{id}/close", post(close_line)),
        ("/api/lines/{id}/drop", post(drop_line)),
        ("/api/lines/{id}/reopen", post(reopen_line)),
        ("/api/intents/{id}/tasks", post(add_task)),
        ("/api/tasks/{id}/edit", post(edit_task)),
        ("/api/tasks/{id}/assign", post(assign)),
        ("/api/tasks/{id}/assign-new", post(assign_new)),
        ("/api/tasks/{id}/drop", post(drop_task)),
        ("/api/tasks/{id}/start", post(start_task)),
        ("/api/tasks/{id}/deliver", post(deliver).layer(DefaultBodyLimit::disable())),
        ("/api/tasks/{id}/evidence", post(add_evidence).layer(DefaultBodyLimit::disable())),
        ("/api/tasks/{id}/notes", post(add_note).layer(DefaultBodyLimit::disable())),
        ("/api/tasks/{id}/commits", post(link_commit)),
        ("/api/commits/unlink", post(unlink_commit)),
        ("/api/findings/{id}/notes", post(add_to_finding).layer(DefaultBodyLimit::disable())),
        ("/api/findings/{id}/decide", post(decide)),
        ("/api/lines/{id}/merge-requests", post(request_merge)),
        ("/api/merge-requests/{id}/withdraw", post(withdraw)),
        ("/api/merge-requests/{id}/done", post(merged)),
        ("/api/merge-requests/{id}/failed", post(merge_failed)),
        ("/api/intents/{id}/agents", post(start_worker)),
        ("/api/agents/{id}/stop", post(stop)),
        ("/api/agents/{id}/close", post(close)),
        ("/api/agents/{id}/resume", post(resume)),
    ]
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

fn output_ids(all: &[String]) -> Result<Vec<MessageId>, Refusal> {
    all.iter().map(|o| output_id(o)).collect()
}

fn output_id(s: &str) -> Result<MessageId, Refusal> {
    id(s, MessageId::parse, "output id")
}

fn finding_id(s: &str) -> Result<FindingId, Refusal> {
    id(s, FindingId::parse, "finding id")
}

fn merge_id(s: &str) -> Result<MergeRequestId, Refusal> {
    id(s, MergeRequestId::parse, "merge request id")
}

/// One of `all` by its name on the wire ([`word`]), or the one refusal of a body.
pub(super) fn one_of<T: serde::Serialize + Copy>(given: &str, all: &[T], what: &str) -> Result<T, Refusal> {
    all.iter().copied().find(|t| word(t) == given).ok_or_else(|| {
        let names: Vec<String> = all.iter().map(word).collect();
        Refusal::invalid("http.bad_body", format!("{given:?} is not a {what}: one of {}", names.join(", ")))
    })
}

/// What a write answers: the row it wrote as the caller reads it now (`read`), with what
/// the write says besides; or, when that read fails, that it was written (`written`).
fn now<T>(e: &Entry, written: Written, read: impl Fn(&Sqlite, &View<'_>) -> Result<T, Error>) -> Answer<Receipt<T>> {
    let b = e.parts.b;
    receipt(written, b.read(|v| read(b, v)).map_err(Refusal::from))
}

/// A close's handoff, which `team finish` and `line close` write: its message.
#[derive(Serialize, TS, Default)]
#[ts(export_to = "wire.ts")]
pub(super) struct Handoff {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    handoff: Option<String>,
}

/// A team after a write (R5): null when the intent has none.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct TeamNow {
    team: Option<Team>,
    #[serde(flatten)]
    more: Handoff,
}

fn team_now(e: &Entry, called: &Called, intent: &IntentId, more: Handoff) -> Answer<Receipt<TeamNow>> {
    let written = Written::of("team", intent.as_str()).with(&more);
    now(e, written, |b, v| {
        let team = match work::show_team(b, v, &called.caller, intent)? {
            Some(t) => Some(Team::of(&t, &lead_of(b, v, &t)?)),
            None => None,
        };
        Ok(TeamNow { team, more: Handoff { handoff: more.handoff.clone() } })
    })
}

/// The teamlead of a team: its intent's role row (data.md 6.1), the one place that names it.
pub(super) fn lead_of(b: &Sqlite, v: &View<'_>, t: &work::Team) -> Result<AgentId, Error> {
    let broken = |why: String| Error::Fault(workriver_unit::Fault::new(workriver_unit::FaultKind::Broken, why));
    let i = work::intent(b, v, &t.intent)?.ok_or_else(|| broken(format!("the intent of team {} is not here", t.id)))?;
    Ok(crate::agents::role(b, v, &i.project, Some(&t.intent))?.ok_or_else(|| broken(format!("intent {} has no teamlead's row", t.intent)))?.id)
}

/// A line after a write (R6).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct LineNow {
    line: Line,
    #[serde(flatten)]
    more: Handoff,
}

fn line_now(e: &Entry, called: &Called, line: &LineId, more: Handoff) -> Answer<Receipt<LineNow>> {
    now(e, Written::of("line", line).with(&more), |b, v| Ok(LineNow { line: (&work::show_line(b, v, &called.caller, line)?).into(), more: Handoff { handoff: more.handoff.clone() } }))
}

/// What a write of a task says besides the task: the worker it started, the findings, the
/// evidence or the note it made.
#[derive(Serialize, TS, Default, Clone)]
#[ts(export_to = "wire.ts")]
pub(super) struct TaskMore {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    findings_made: Option<Vec<FindingId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    evidence_made: Option<EvidenceId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    note_made: Option<NoteId>,
}

/// A task after a write (R7).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct TaskNow {
    task: TaskDetail,
    #[serde(flatten)]
    more: TaskMore,
}

fn task_now(e: &Entry, called: &Called, task: &TaskId, more: TaskMore) -> Answer<Receipt<TaskNow>> {
    now(e, Written::of("task", task).with(&more), |b, v| Ok(TaskNow { task: (&work::show_task(b, v, e.parts.work.others, &called.caller, task)?).into(), more: more.clone() }))
}

/// A finding after its decision, or after something was added to it.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct FindingNow {
    finding: Finding,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    note_made: Option<NoteId>,
}

fn finding_now(e: &Entry, called: &Called, finding: &FindingId, note_made: Option<NoteId>) -> Answer<Receipt<FindingNow>> {
    let written = Written::of("finding", finding).with(&TaskMore { note_made: note_made.clone(), ..TaskMore::default() });
    now(e, written, |b, v| Ok(FindingNow { finding: (&work::show_finding(b, v, &called.caller, finding)?).into(), note_made: note_made.clone() }))
}

/// A merge request after a write (R9).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct MergeNow {
    merge_request: MergeRequest,
}

fn merge_now(e: &Entry, called: &Called, request: &MergeRequestId) -> Answer<Receipt<MergeNow>> {
    now(e, Written::of("merge_request", request), |b, v| Ok(MergeNow { merge_request: (&merges::show(b, v, &called.caller, request)?).into() }))
}

/// A stop ordered: the delivery it waits on.
#[derive(Serialize, TS, Clone)]
#[ts(export_to = "wire.ts")]
pub(super) struct Stopping {
    waits: String,
}

/// What a write of an agent says besides the agent: the stop it ordered, how its close was
/// taken, the generation it resumed as.
#[derive(Serialize, TS, Default, Clone)]
#[ts(export_to = "wire.ts")]
pub(super) struct AgentMore {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    stopping: Option<Stopping>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    closing: Option<CloseAccepted>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    generation: Option<u32>,
}

/// An agent after a write (R12, with R19's part as the caller may read it).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct AgentNow {
    agent: Agent,
    #[serde(flatten)]
    more: AgentMore,
}

fn agent_now(e: &Entry, called: &Called, agent: &AgentId, more: AgentMore) -> Answer<Receipt<AgentNow>> {
    now(e, Written::of("agent", agent.as_str()).with(&more), |b, v| Ok(AgentNow { agent: (&views::agent(b, v, &called.caller, e.parts.agents.looks, std::time::Instant::now(), agent)?).into(), more: more.clone() }))
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct HandoffIn {
    handoff: String,
}

/// T1 `team finish`.
async fn finish(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<TeamNow>> {
    let id = intent_id(&id)?;
    let x: HandoffIn = body(&b)?;
    blocking(move || {
        let handoff = e.parts.work.finish_team(&called.caller, &id, &x.handoff)?;
        team_now(&e, &called, &id, Handoff { handoff: Some(handoff.to_string()) })
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct LineIn {
    title: String,
    #[serde(default)]
    purpose: Option<String>,
    #[serde(default)]
    repository: Option<String>,
    branch: String,
    base: String,
    #[serde(default)]
    worktree: Option<String>,
}

/// T2 `line add`.
async fn add_line(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<LineNow>> {
    let id = intent_id(&id)?;
    let x: LineIn = body(&b)?;
    let repository = x.repository.as_deref().map(repository_id).transpose()?;
    let new = NewLine { title: x.title, purpose: x.purpose, repository, branch: x.branch, base: x.base, worktree: x.worktree };
    blocking(move || {
        let made = e.parts.work.add_line(&called.caller, &id, &new)?;
        line_now(&e, &called, &made, Handoff::default())
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct LineEditIn {
    title: Option<String>,
    purpose: Option<String>,
    branch: Option<String>,
    base: Option<String>,
    worktree: Option<String>,
}

/// T2 `line edit`.
async fn edit_line(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<LineNow>> {
    let id = line_id(&id)?;
    let x: LineEditIn = body(&b)?;
    let edit = LineEdit { title: x.title, purpose: x.purpose, branch: x.branch, base: x.base, worktree: x.worktree };
    blocking(move || {
        e.parts.work.edit_line(&called.caller, &id, &edit)?;
        line_now(&e, &called, &id, Handoff::default())
    })
    .await
}

/// T3 `line close`.
async fn close_line(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<LineNow>> {
    let id = line_id(&id)?;
    let x: HandoffIn = body(&b)?;
    blocking(move || {
        let handoff = e.parts.work.close_line(&called.caller, &id, &x.handoff)?;
        line_now(&e, &called, &id, Handoff { handoff: Some(handoff.to_string()) })
    })
    .await
}

/// T3 `line drop`, W41 the user's.
async fn drop_line(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<LineNow>> {
    let id = line_id(&id)?;
    let x: DropIn = body(&b)?;
    blocking(move || {
        e.parts.work.drop_line(&called.caller, &id, &x.reason)?;
        line_now(&e, &called, &id, Handoff::default())
    })
    .await
}

/// T4 `line reopen`.
async fn reopen_line(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Receipt<LineNow>> {
    let id = line_id(&id)?;
    blocking(move || {
        e.parts.work.reopen_line(&called.caller, &id)?;
        line_now(&e, &called, &id, Handoff::default())
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct TaskIn {
    kind: String,
    /// A gate's or a review's own kind.
    #[serde(default)]
    subkind: Option<String>,
    title: String,
    text: String,
    #[serde(default)]
    line: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    blind: bool,
    #[serde(default)]
    #[ts(optional = nullable)]
    after: Vec<String>,
    #[serde(default)]
    reviews: Option<String>,
    /// The outputs it works from.
    #[serde(default)]
    #[ts(optional = nullable)]
    inputs: Vec<String>,
    /// The outputs it is to make the next version of.
    #[serde(default)]
    #[ts(optional = nullable)]
    revises: Vec<String>,
    /// The findings it answers.
    #[serde(default)]
    #[ts(optional = nullable)]
    causes: Vec<String>,
    /// A `decide` gate: what the user picks from.
    #[serde(default)]
    #[ts(optional = nullable)]
    options: Vec<GateOption>,
    /// A gate: the task it is put before.
    #[serde(default)]
    blocks: Option<String>,
    /// A `merge` gate: the full id of the commit it asks about.
    #[serde(default)]
    commit: Option<String>,
    /// The one a command line of an earlier build names, or its null.
    #[serde(default)]
    #[ts(skip)]
    cause: Option<String>,
}

/// T5 `task add`; T5a, with `blocks`.
async fn add_task(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<TaskNow>> {
    let id = intent_id(&id)?;
    let x: TaskIn = body(&b)?;
    let new = NewTask {
        kind: one_of(&x.kind, &Kind::ALL, "task kind")?,
        subkind: x.subkind,
        title: x.title,
        text: x.text,
        line: x.line.as_deref().map(line_id).transpose()?,
        blind: x.blind,
        after: x.after.iter().map(|t| task_id(t)).collect::<Result<_, _>>()?,
        reviews: x.reviews.as_deref().map(task_id).transpose()?,
        inputs: output_ids(&x.inputs)?,
        revises: output_ids(&x.revises)?,
        causes: x.causes.iter().chain(&x.cause).map(|f| finding_id(f)).collect::<Result<_, _>>()?,
        options: x.options,
        blocks: x.blocks.as_deref().map(task_id).transpose()?,
        commit: x.commit,
    };
    blocking(move || {
        let made = e.parts.work.add_task(&called.caller, &id, &new)?;
        task_now(&e, &called, &made, TaskMore::default())
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct TaskEditIn {
    title: Option<String>,
    text: Option<String>,
    /// The whole list a gate offers; empty: none any more.
    options: Option<Vec<GateOption>>,
    /// All the outputs it works from; empty: none any more.
    inputs: Option<Vec<String>>,
    /// All the outputs it is to make the next version of; empty: none any more.
    revises: Option<Vec<String>>,
}

/// T5 `task edit`.
async fn edit_task(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<TaskNow>> {
    let id = task_id(&id)?;
    let x: TaskEditIn = body(&b)?;
    let edit = TaskEdit { title: x.title, text: x.text, options: x.options, inputs: x.inputs.as_deref().map(output_ids).transpose()?, revises: x.revises.as_deref().map(output_ids).transpose()? };
    blocking(move || {
        e.parts.work.edit_task(&called.caller, &id, &edit)?;
        task_now(&e, &called, &id, TaskMore::default())
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct AssignIn {
    agent: String,
}

/// T6 `task assign`.
async fn assign(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<TaskNow>> {
    let id = task_id(&id)?;
    let x: AssignIn = body(&b)?;
    let agent = agent_id(&x.agent)?;
    blocking(move || {
        e.parts.work.assign(&called.caller, &id, &agent)?;
        task_now(&e, &called, &id, TaskMore::default())
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct WorkerIn {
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

/// T6a `task assign --new`: the blind task's worker is made, and it is given the review.
async fn assign_new(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<TaskNow>> {
    let id = task_id(&id)?;
    let new: NewWorker = body::<WorkerIn>(&b)?.into();
    blocking(move || {
        let made = e.parts.work.assign_new(&called.caller, &id, &new)?;
        task_now(&e, &called, &id, TaskMore { agent: Some(made.to_string()), ..TaskMore::default() })
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", rename = "TaskDropIn")]
pub(super) struct DropIn {
    /// Needed; a command line of an earlier build sends none, and is told so.
    #[serde(default)]
    reason: String,
}

/// T7 `task drop`, W38 the user's.
async fn drop_task(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<TaskNow>> {
    let id = task_id(&id)?;
    let x: DropIn = body(&b)?;
    blocking(move || {
        e.parts.work.drop_task(&called.caller, &id, &x.reason)?;
        task_now(&e, &called, &id, TaskMore::default())
    })
    .await
}

/// T8 `task start`.
async fn start_task(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Receipt<TaskNow>> {
    let id = task_id(&id)?;
    blocking(move || {
        e.parts.work.start_task(&called.caller, &id)?;
        task_now(&e, &called, &id, TaskMore::default())
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct FindingIn {
    level: String,
    text: String,
    /// It and `places` are needed: the write says which finding lacks one.
    #[serde(default)]
    #[ts(as = "String")]
    impact: String,
    #[serde(default)]
    #[ts(as = "Vec<String>")]
    places: Vec<String>,
    #[serde(default)]
    suggestion: Option<work::Suggestion>,
    #[serde(default)]
    external: Option<work::External>,
    /// Its files, by their place among the files sent.
    #[serde(default)]
    #[ts(optional = nullable)]
    files: Vec<usize>,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct WrittenIn {
    text: String,
    #[serde(default)]
    of: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    files: Vec<usize>,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct DeliverIn {
    note: String,
    /// The output the note is the next version of; none: a new document.
    #[serde(default)]
    of: Option<String>,
    #[serde(default)]
    title: Option<String>,
    /// The note's files, by their place among the files sent. Each file sent is named once,
    /// here, by another text or by a finding.
    #[serde(default)]
    #[ts(optional = nullable)]
    files: Vec<usize>,
    /// What is handed in after the note, each as the note is.
    #[serde(default)]
    #[ts(optional = nullable)]
    more: Vec<WrittenIn>,
    #[serde(default)]
    #[ts(optional = nullable)]
    findings: Vec<FindingIn>,
    #[serde(default)]
    reviewed_sha: Option<String>,
}

/// T9 `task deliver`, as JSON or with files (`chat::sent`).
async fn deliver(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, request: Request) -> Answer<Receipt<TaskNow>> {
    let id = task_id(&id)?;
    let (x, sent) = sent::<DeliverIn>(request, "deliver").await?;
    let all: Vec<WrittenIn> = std::iter::once(WrittenIn { text: x.note, of: x.of, title: x.title, files: x.files }).chain(x.more).collect();
    let of_outputs: Vec<Vec<usize>> = all.iter().map(|o| o.files.clone()).collect();
    let of_findings: Vec<Vec<usize>> = x.findings.iter().map(|f| f.files.clone()).collect();
    let mut named: Vec<usize> = of_outputs.iter().chain(&of_findings).flatten().copied().collect();
    named.sort_unstable();
    if !named.into_iter().eq(0..sent.len()) {
        return Err(Refusal::invalid("http.files_named_once", "each file sent is named once, by one text or by one finding, by its place from 0"));
    }
    let findings = x.findings.into_iter().map(|f| Ok(NewFinding { level: one_of(&f.level, &[Level::P1, Level::P2, Level::P3], "finding level")?, text: f.text, impact: f.impact, places: f.places, suggestion: f.suggestion, external: f.external })).collect::<Result<_, Refusal>>()?;
    let outputs = all.into_iter().map(|o| Ok(work::Written { text: o.text, of: o.of.as_deref().map(output_id).transpose()?, title: o.title })).collect::<Result<_, Refusal>>()?;
    let d = Delivery { outputs, findings, reviewed_sha: x.reviewed_sha };
    blocking(move || {
        if !sent.is_empty() {
            e.parts.b.read(|v| e.parts.work.may_deliver(v, &called.caller, &id, &d))?;
        }
        let all = stored(&e, &sent)?;
        let of = |lists: &[Vec<usize>]| lists.iter().map(|l| l.iter().map(|&n| all[n].clone()).collect()).collect();
        let files = DeliveryFiles { outputs: of(&of_outputs), findings: of(&of_findings) };
        let found = e.parts.work.deliver_with(&called.caller, &id, &d, &files)?;
        task_now(&e, &called, &id, TaskMore { findings_made: Some(found), ..TaskMore::default() })
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct EvidenceIn {
    command: String,
    result: String,
    outcome: Option<Outcome>,
}

/// T10 `task evidence`, as JSON or with files, all of them its own.
async fn add_evidence(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, request: Request) -> Answer<Receipt<TaskNow>> {
    let id = task_id(&id)?;
    let (x, sent) = sent::<EvidenceIn>(request, "evidence").await?;
    blocking(move || {
        if !sent.is_empty() {
            e.parts.b.read(|v| e.parts.work.may_add_evidence(v, &called.caller, &id, &x.command, &x.result))?;
        }
        let files = stored(&e, &sent)?;
        let made = e.parts.work.add_evidence_with(&called.caller, &id, &x.command, &x.result, x.outcome, &files)?;
        task_now(&e, &called, &id, TaskMore { evidence_made: Some(made), ..TaskMore::default() })
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", rename = "TextIn", optional_fields = nullable)]
pub(super) struct NoteIn {
    /// None when its files are all of it.
    #[serde(default)]
    text: String,
}

/// The note of a request, with its files, written on `on` (T10, W39).
fn noted(e: &Entry, called: &Called, on: &NoteOn<'_>, x: &NoteIn, sent: &Sent) -> Result<NoteId, Refusal> {
    if !sent.is_empty() {
        e.parts.b.read(|v| e.parts.work.may_add_note(v, &called.caller, on, &x.text))?;
    }
    Ok(e.parts.work.add_note_with(&called.caller, on, &x.text, &stored(e, sent)?)?)
}

/// T10 `finding note`, as JSON or with files.
async fn add_to_finding(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, request: Request) -> Answer<Receipt<FindingNow>> {
    let id = finding_id(&id)?;
    let (x, sent) = sent::<NoteIn>(request, "notes").await?;
    blocking(move || {
        let made = noted(&e, &called, &NoteOn::Finding(&id), &x, &sent)?;
        finding_now(&e, &called, &id, Some(made))
    })
    .await
}

/// T10 `task note`, as JSON or with files.
async fn add_note(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, request: Request) -> Answer<Receipt<TaskNow>> {
    let id = task_id(&id)?;
    let (x, sent) = sent::<NoteIn>(request, "notes").await?;
    blocking(move || {
        let made = noted(&e, &called, &NoteOn::Task(&id), &x, &sent)?;
        task_now(&e, &called, &id, TaskMore { note_made: Some(made), ..TaskMore::default() })
    })
    .await
}

/// A commit to link to a task by hand, by its id or the beginning of it; let go, by its full id.
#[derive(Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct CommitNow {
    commit: String,
}

/// T21, W40 `commit link`: a commit of the task's line, or one that has not arrived.
async fn link_commit(State(e): State<Arc<Entry>>, called: Called, link: Link, Path(id): Path<String>, b: Bytes) -> Answer<work::CommitLinked> {
    let id = task_id(&id)?;
    let x: CommitNow = body(&b)?;
    blocking(move || {
        let p = &e.parts;
        let (hash, checked) = on_copies(&e, &link, |copies| views::diff::commit_of(p.b, &called.caller, copies, &id, &x.commit))?;
        Ok(axum::Json(p.work.link_commit(&called.caller, &id, &hash, checked)?))
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct UnlinkIn {
    commit: String,
    /// The task it is linked to; an agent's may leave it out: any of its intent's.
    #[serde(default)]
    task: Option<String>,
}

/// T21, W40 `commit unlink`: by what is recorded, so also of a commit that is not on the line any more.
async fn unlink_commit(State(e): State<Arc<Entry>>, called: Called, b: Bytes) -> Answer<CommitNow> {
    let x: UnlinkIn = body(&b)?;
    let task = x.task.as_deref().map(task_id).transpose()?;
    blocking(move || Ok(axum::Json(CommitNow { commit: e.parts.work.unlink_commit(&called.caller, &x.commit, task.as_ref())? }))).await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct DecideIn {
    decision: String,
    #[serde(default)]
    note: Option<String>,
}

/// T11 `finding accept|reject|defer|revise`.
async fn decide(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<FindingNow>> {
    let id = finding_id(&id)?;
    let x: DecideIn = body(&b)?;
    let decision = one_of(&x.decision, &[FindingState::Accepted, FindingState::Rejected, FindingState::Deferred, FindingState::Revised], "decision")?;
    blocking(move || {
        e.parts.work.decide(&called.caller, &id, decision, x.note.as_deref())?;
        finding_now(&e, &called, &id, None)
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", rename = "MergeRequestIn", optional_fields = nullable)]
pub(super) struct RequestIn {
    branch: String,
    head_sha: String,
}

/// T12 `merge request`.
async fn request_merge(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<MergeNow>> {
    let id = line_id(&id)?;
    let x: RequestIn = body(&b)?;
    blocking(move || {
        let made = e.parts.merges.request(&called.caller, &id, &x.branch, &x.head_sha)?;
        merge_now(&e, &called, &made)
    })
    .await
}

/// T13 `merge withdraw`.
async fn withdraw(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Receipt<MergeNow>> {
    let id = merge_id(&id)?;
    blocking(move || {
        e.parts.merges.withdraw(&called.caller, &id)?;
        merge_now(&e, &called, &id)
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", rename = "MergedIn", optional_fields = nullable)]
pub(super) struct DoneIn {
    sha: String,
    how: String,
}

/// T13a `merge done`.
async fn merged(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<MergeNow>> {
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
async fn merge_failed(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<MergeNow>> {
    let id = merge_id(&id)?;
    let x: NoteIn = body(&b)?;
    blocking(move || {
        e.parts.merges.failed(&called.caller, &id, &x.text)?;
        merge_now(&e, &called, &id)
    })
    .await
}

/// T14 `agent start`: a worker of the intent.
async fn start_worker(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<AgentNow>> {
    let id = intent_id(&id)?;
    let new: NewWorker = body::<WorkerIn>(&b)?.into();
    blocking(move || {
        let made = e.parts.agents.start_worker(&called.caller, &id, &new)?;
        agent_now(&e, &called, &made, AgentMore::default())
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct StopIn {
    generation: u32,
    turn: u32,
}

/// T15 `agent stop`, and W28 the user's: the turn named.
async fn stop(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<AgentNow>> {
    let id = agent_id(&id)?;
    let x: StopIn = body(&b)?;
    blocking(move || {
        let action = e.parts.agents.stop_turn(&called.caller, &id, x.generation, x.turn)?;
        agent_now(&e, &called, &id, AgentMore { stopping: Some(Stopping { waits: action.to_string() }), ..AgentMore::default() })
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct CloseIn {
    generation: u32,
}

/// T16 `agent close`, and W29 the user's: the generation named.
async fn close(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<AgentNow>> {
    let id = agent_id(&id)?;
    let x: CloseIn = body(&b)?;
    blocking(move || {
        let accepted = e.parts.agents.close(&called.caller, &id, x.generation)?;
        agent_now(&e, &called, &id, AgentMore { closing: Some(accepted), ..AgentMore::default() })
    })
    .await
}

/// T17 `agent resume`.
async fn resume(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Receipt<AgentNow>> {
    let id = agent_id(&id)?;
    blocking(move || {
        let generation = e.parts.agents.resume(&called.caller, &id)?;
        agent_now(&e, &called, &id, AgentMore { generation: Some(generation), ..AgentMore::default() })
    })
    .await
}
