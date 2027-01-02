//! Intents and their tasks (page.md 14.1 and 21.2's A1 row): `intents/{id}` (R4, with R5,
//! R6 and R9 by rule 1), `intents/{id}/tasks` and `tasks/{id}` (R7; R8 for a blind
//! worker), each task with its evidence, findings and notes; lists whole (services.md 4.3);
//! writes W8 to W17, each answering the intent it wrote ([`receipt`]: after the commit, never
//! a failure).

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Receipt, Refusal, Written, blocking, receipt};
use super::projects::{ModelIn, body};
use super::wire::chat::Names;
use super::wire::merges::MergeRequest;
use super::wire::work::{Intent, Line, TaskCounts, TaskDetail, TaskRow, Team, task_counts};
use super::wire::{Items, id};
use crate::ids::{IntentId, MachineId, ProjectId, TaskId};
use crate::views;
use crate::work::{self, IntentEdit, NewIntent};

pub(super) fn reads() -> super::Operations {
    vec![
        ("/api/intents/{id}", get(one)),
        ("/api/intents/{id}/tasks", get(tasks)),
        ("/api/tasks/{id}", get(task)),
    ]
}

pub(super) fn writes() -> super::Operations {
    vec![
        ("/api/projects/{id}/intents", post(add)),
        ("/api/intents/{id}/edit", post(edit)),
        ("/api/intents/{id}/lead", post(lead)),
        ("/api/intents/{id}/rank", post(rank)),
        ("/api/intents/{id}/delegate", post(delegate)),
        ("/api/intents/{id}/start-again", post(start_again)),
        ("/api/intents/{id}/abandon", post(abandon)),
        ("/api/intents/{id}/supersede", post(supersede)),
        ("/api/intents/{id}/split", post(split)),
        ("/api/intents/{id}/done", post(done)),
    ]
}

fn intent_id(s: &str) -> Result<IntentId, Refusal> {
    id(s, IntentId::parse, "intent id")
}

/// `GET /api/intents/{id}`: the intent (R4); its team (R5), its lines (R6), its merge
/// requests with their results (R9), each present only when the caller's row gives it.
/// An intent (R4) with its team (R5: null when there is none), its lines (R6), its merge
/// requests (R9) and its tasks counted by state (R7), each present only when the caller's row
/// gives it.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct IntentOne {
    intent: Intent,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    team: Option<Option<Team>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    lines: Option<Vec<Line>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    merge_requests: Option<Vec<MergeRequest>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    task_counts: Option<TaskCounts>,
}

async fn one(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<IntentOne> {
    let id = intent_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let (parts, team) = b.read(|v| {
            let parts = views::intent(b, v, &called.caller, &id)?;
            let team = match &parts.team {
                Some(Some(t)) => Some(Some(Team::of(t, &super::team::lead_of(b, v, t)?))),
                Some(None) => Some(None),
                None => None,
            };
            Ok::<_, crate::access::Error>((parts, team))
        })?;
        Ok(axum::Json(IntentOne {
            intent: (&parts.intent).into(),
            team,
            lines: parts.lines.as_ref().map(|l| l.iter().map(|l| Line { standing: parts.standings.get(&l.id).copied(), ..Line::from(l) }).collect()),
            merge_requests: parts.merges.as_ref().map(|m| m.iter().map(MergeRequest::from).collect()),
            task_counts: parts.task_counts.as_deref().map(task_counts),
        }))
    })
    .await
}

/// `GET /api/intents/{id}/tasks` (R7), as rows, in its order: a task's detail is `tasks/{id}`'s.
async fn tasks(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Items<TaskRow>> {
    let id = intent_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let all = b.read(|v| work::tasks(b, v, &called.caller, &id))?;
        Ok(axum::Json(Items::of(&all)))
    })
    .await
}

/// `GET /api/tasks/{id}` (R7; a blind worker's own task by R8, as `work` leaves it).
/// A task (R7), with a gate's answers when they are its part, and the names of the ids in its
/// texts (none for a blind worker).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct TaskOne {
    task: TaskDetail,
    /// `i14#9`, which its commits' messages may name; absent for a blind worker.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    name: Option<String>,
    /// To its teamlead: a delivered review that no gate comes after.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    no_gate_after: bool,
    /// To its teamlead: a merge gate for a merge that needs no yes of the user's.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    yes_not_needed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    names: Option<Names>,
}

async fn task(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<TaskOne> {
    let id = id_task(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let (t, names, intent, no_gate_after, yes_not_needed) = b.read(|v| {
            let (t, names) = views::task_alone(b, v, e.parts.work.others, e.parts.chat, &called.caller, &id)?;
            let intent = if names.is_some() { work::intent(b, v, &t.detail.task.intent)? } else { None };
            let no_gate_after = work::no_gate_after(b, v, &called.caller, &t.detail.task)?;
            let yes_not_needed = work::yes_not_needed(b, v, &called.caller, &t.detail.task)?;
            Ok::<_, crate::access::Error>((t, names, intent, no_gate_after, yes_not_needed))
        })?;
        let name = intent.map(|i| views::names::task_name(i.no, t.detail.task.no));
        Ok(axum::Json(TaskOne { task: (&t).into(), name, no_gate_after, yes_not_needed, names: names.as_ref().map(Names::from) }))
    })
    .await
}

fn id_task(s: &str) -> Result<TaskId, Refusal> {
    id(s, TaskId::parse, "task id")
}

// --- writes (W8 to W17) ---

/// The intent as the caller reads it now (R4), after a write; with `more`, what the write
/// says besides; or, when the read fails, that it was written.
fn intent_now(e: &Entry, called: &Called, id: &IntentId, more: More) -> Answer<Receipt<IntentNow>> {
    let b = e.parts.b;
    let mut written = Written::of("intent", id.as_str());
    if let Some(t) = more.start_try {
        written = written.and("start_try", t);
    }
    if let Some(s) = &more.superseded {
        written = written.and("superseded", s);
    }
    let read = b.read(|v| work::show_intent(b, v, &called.caller, id)).map_err(Refusal::from).map(|i| IntentNow { intent: (&i).into(), more });
    receipt(written, read)
}

/// What a write of an intent says besides the intent: W13's try, W15's old intent.
#[derive(Serialize, TS, Default)]
#[ts(export_to = "wire.ts", rename = "IntentMore")]
pub(super) struct More {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    start_try: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    superseded: Option<String>,
}

/// An intent after a write (R4), with what the write says besides.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct IntentNow {
    intent: Intent,
    #[serde(flatten)]
    more: More,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct IntentIn {
    title: String,
    goal: String,
    #[serde(default)]
    lead: Option<ModelIn>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    size: Option<String>,
}

impl IntentIn {
    fn into_parts(self) -> Result<(NewIntent, Option<String>), Refusal> {
        let size = self.size.as_deref().map(super::todos::size).transpose()?;
        Ok((NewIntent { title: self.title, goal: self.goal, lead: self.lead.map(Into::into), size }, self.note))
    }
}

/// W8 `intent add`.
async fn add(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, b: Bytes) -> Answer<Receipt<IntentNow>> {
    let project = id(&project, ProjectId::parse, "project id")?;
    let (new, note) = body::<IntentIn>(&b)?.into_parts()?;
    if note.is_some() {
        return Err(Refusal::invalid("http.bad_body", "a new intent takes no note"));
    }
    blocking(move || {
        let made = e.parts.work.add_intent(&called.caller, &project, &new)?;
        intent_now(&e, &called, &made, More::default())
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", rename = "IntentEditIn", optional_fields = nullable)]
pub(super) struct EditIn {
    title: Option<String>,
    goal: Option<String>,
    brief: Option<String>,
    // Left out, or null to take the size away: the outer Option is the leaving out.
    #[serde(default, deserialize_with = "super::todos::present")]
    #[ts(optional)]
    size: Option<Option<String>>,
    /// Who decides its findings, `teamlead` or `user`: the user's alone to say.
    findings: Option<String>,
}

/// W9 `intent edit`.
async fn edit(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<IntentNow>> {
    let id = intent_id(&id)?;
    let x: EditIn = body(&b)?;
    let edit = IntentEdit { title: x.title, goal: x.goal, brief: x.brief, size: super::todos::size_edit(x.size)?, findings: x.findings.map(|f| super::team::one_of(&f, &[work::Decider::Teamlead, work::Decider::User], "decider")).transpose()? };
    blocking(move || {
        e.parts.work.edit_intent(&called.caller, &id, &edit)?;
        intent_now(&e, &called, &id, More::default())
    })
    .await
}

/// W10 `intent lead --harness H [--model M]`.
async fn lead(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<IntentNow>> {
    let id = intent_id(&id)?;
    let m: ModelIn = body(&b)?;
    blocking(move || {
        e.parts.work.set_lead(&called.caller, &id, &m.into())?;
        intent_now(&e, &called, &id, More::default())
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", rename = "IntentRankIn", optional_fields = nullable)]
pub(super) struct RankIn {
    rank: i64,
}

/// W11 `intent rank`.
async fn rank(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<IntentNow>> {
    let id = intent_id(&id)?;
    let r: RankIn = body(&b)?;
    blocking(move || {
        e.parts.work.rank_intent(&called.caller, &id, r.rank)?;
        intent_now(&e, &called, &id, More::default())
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct DelegateIn {
    machine: String,
    #[serde(default)]
    lead: Option<ModelIn>,
    #[serde(default)]
    brief: Option<String>,
}

/// W12 `intent delegate --machine`.
async fn delegate(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<IntentNow>> {
    let id = intent_id(&id)?;
    let d: DelegateIn = body(&b)?;
    let machine = super::wire::id(&d.machine, MachineId::parse, "machine id")?;
    let lead = d.lead.map(Into::into);
    blocking(move || {
        e.parts.work.delegate(&called.caller, &id, &machine, lead.as_ref(), d.brief.as_deref())?;
        intent_now(&e, &called, &id, More::default())
    })
    .await
}

#[derive(Deserialize, Default, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct StartAgainIn {
    /// More work in an intent whose team has finished; left out, the start of a team that has not.
    #[serde(default)]
    reopen: Option<ReopenIn>,
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct ReopenIn {
    /// The intent's own machine when left out.
    #[serde(default)]
    machine: Option<String>,
}

/// W13 `intent start-again [--reopen [--machine M]]`.
async fn start_again(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<IntentNow>> {
    let id = intent_id(&id)?;
    let StartAgainIn { reopen } = maybe(&b)?;
    let machine = reopen.as_ref().and_then(|r| r.machine.as_deref()).map(|m| super::wire::id(m, MachineId::parse, "machine id")).transpose()?;
    blocking(move || {
        let tried = match reopen {
            Some(_) => e.parts.work.reopen(&called.caller, &id, machine.as_ref())?,
            None => e.parts.work.start_team_again(&called.caller, &id)?,
        };
        intent_now(&e, &called, &id, More { start_try: Some(tried), superseded: None })
    })
    .await
}

#[derive(Deserialize, Default, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", rename = "IntentNoteIn", optional_fields = nullable)]
pub(super) struct NoteIn {
    #[serde(default)]
    note: Option<String>,
}

/// A body that may be empty: then it is the type's default.
fn maybe<T: Default + serde::de::DeserializeOwned>(b: &Bytes) -> Result<T, Refusal> {
    if b.is_empty() { Ok(T::default()) } else { body(b) }
}

/// W14 `intent abandon`.
async fn abandon(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<IntentNow>> {
    let id = intent_id(&id)?;
    let n: NoteIn = maybe(&b)?;
    blocking(move || {
        e.parts.work.abandon(&called.caller, &id, n.note.as_deref())?;
        intent_now(&e, &called, &id, More::default())
    })
    .await
}

/// W15 `intent supersede`: answers the new intent, with the old one's id.
async fn supersede(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<IntentNow>> {
    let id = intent_id(&id)?;
    let (new, note) = body::<IntentIn>(&b)?.into_parts()?;
    blocking(move || {
        let made = e.parts.work.supersede(&called.caller, &id, &new, note.as_deref())?;
        intent_now(&e, &called, &made, More { start_try: None, superseded: Some(id.to_string()) })
    })
    .await
}

/// W16 `intent split`: answers the new intent.
async fn split(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<IntentNow>> {
    let id = intent_id(&id)?;
    let (new, note) = body::<IntentIn>(&b)?.into_parts()?;
    if note.is_some() {
        return Err(Refusal::invalid("http.bad_body", "a split takes no note"));
    }
    blocking(move || {
        let made = e.parts.work.split(&called.caller, &id, &new)?;
        intent_now(&e, &called, &made, More::default())
    })
    .await
}

/// W17 `intent done`.
async fn done(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<IntentNow>> {
    let id = intent_id(&id)?;
    let n: NoteIn = maybe(&b)?;
    blocking(move || {
        e.parts.work.done(&called.caller, &id, n.note.as_deref())?;
        intent_now(&e, &called, &id, More::default())
    })
    .await
}
