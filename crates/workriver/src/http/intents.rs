//! Intents and their tasks (page.md 14.1 and 21.2's A1 row): `intents/{id}` (R4, with R5,
//! R6 and R9 by rule 1), `intents/{id}/tasks` and `tasks/{id}` (R7; R8 for a blind
//! worker), with each task's evidence, findings and notes going on by routes of their own;
//! writes W8 to W17, each answering the intent it wrote ([`receipt`]: after the commit, never
//! a failure).

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::{Value, json};
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking, receipt};
use super::projects::{ModelIn, Params, body, limit};
use super::wire::{self, id};
use crate::ids::{IntentId, MachineId, ProjectId, TaskId};
use crate::views;
use crate::work::{self, IntentEdit, NewIntent};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/intents/{id}", get(one))
        .route("/api/intents/{id}/tasks", get(tasks))
        .route("/api/tasks/{id}", get(task))
        .route("/api/tasks/{id}/evidence", get(evidence))
        .route("/api/tasks/{id}/findings", get(findings))
        .route("/api/tasks/{id}/notes", get(notes))
        .route("/api/projects/{id}/intents", post(add))
        .route("/api/intents/{id}/edit", post(edit))
        .route("/api/intents/{id}/lead", post(lead))
        .route("/api/intents/{id}/rank", post(rank))
        .route("/api/intents/{id}/delegate", post(delegate))
        .route("/api/intents/{id}/start-again", post(start_again))
        .route("/api/intents/{id}/abandon", post(abandon))
        .route("/api/intents/{id}/supersede", post(supersede))
        .route("/api/intents/{id}/split", post(split))
        .route("/api/intents/{id}/done", post(done))
}

fn intent_id(s: &str) -> Result<IntentId, Refusal> {
    id(s, IntentId::parse, "intent id")
}

/// `GET /api/intents/{id}`: the intent (R4); its team (R5), its lines (R6), its merge
/// requests with their results (R9), each present only when the caller's row gives it.
async fn one(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = intent_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let parts = b.read(|v| views::intent(b, v, &called.caller, &id))?;
        let mut out = json!({"intent": wire::intent(&parts.intent)});
        if let Some(team) = parts.team {
            out["team"] = team.as_ref().map_or(Value::Null, wire::team);
        }
        if let Some(lines) = parts.lines {
            out["lines"] = Value::Array(lines.iter().map(wire::line).collect());
        }
        if let Some(merges) = parts.merges {
            out["merge_requests"] = Value::Array(merges.iter().map(wire::merge_request).collect());
        }
        Ok(axum::Json(out))
    })
    .await
}

/// How many tasks a page holds (page.md 14.1: 500), read in one view.
pub const TASKS_PER_PAGE: u32 = 500;

/// `GET /api/intents/{id}/tasks` (R7), in its order, up to [`TASKS_PER_PAGE`] a page.
async fn tasks(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, Query(q): Params) -> Answer {
    let id = intent_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let at = q.get("after").map(|a| wire::task_at_of(a, &id)).transpose()?;
        let limit = limit(&q, TASKS_PER_PAGE)?;
        let page = b.read(|v| views::tasks(b, v, e.parts.work.others, &called.caller, &id, at.as_ref(), limit))?;
        Ok(axum::Json(wire::page(page.items.iter().map(wire::task).collect(), page.next.as_ref().map(|a| wire::task_at(&id, a)))))
    })
    .await
}

/// `GET /api/tasks/{id}/evidence?after=` (R7; a blind worker's own): the task's evidence after
/// the position its first page (in the task) or the page before gave, 50 a page.
async fn evidence(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, Query(q): Params) -> Answer {
    let id = id_task(&id)?;
    let at = q.get("after").map(|a| wire::evidence_at_of(a, &id)).transpose()?;
    let limit = limit(&q, work::EACH_IN_A_LIST)?;
    blocking(move || {
        let b = e.parts.b;
        let page = b.read(|v| work::evidence(b, v, &called.caller, &id, at.as_ref(), limit))?;
        Ok(axum::Json(wire::evidence_page(&id, &page)))
    })
    .await
}

/// `GET /api/tasks/{id}/findings?after=` (R7), 50 a page.
async fn findings(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, Query(q): Params) -> Answer {
    let id = id_task(&id)?;
    let at = q.get("after").map(|a| wire::finding_at_of(a, &id)).transpose()?;
    let limit = limit(&q, work::EACH_IN_A_LIST)?;
    blocking(move || {
        let b = e.parts.b;
        let page = b.read(|v| work::findings(b, v, &called.caller, &id, at.as_ref(), limit))?;
        Ok(axum::Json(wire::findings_page(&id, &page)))
    })
    .await
}

/// `GET /api/tasks/{id}/notes?after=` (R7), 50 a page.
async fn notes(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, Query(q): Params) -> Answer {
    let id = id_task(&id)?;
    let at = q.get("after").map(|a| wire::note_at_of(a, &id)).transpose()?;
    let limit = limit(&q, work::EACH_IN_A_LIST)?;
    blocking(move || {
        let b = e.parts.b;
        let page = b.read(|v| work::notes(b, v, &called.caller, &id, at.as_ref(), limit))?;
        Ok(axum::Json(wire::notes_page(&id, &page)))
    })
    .await
}

/// `GET /api/tasks/{id}` (R7; a blind worker's own task by R8, as `work` leaves it).
async fn task(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = id_task(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let t = b.read(|v| work::show_task(b, v, e.parts.work.others, &called.caller, &id))?;
        Ok(axum::Json(json!({"task": wire::task(&t)})))
    })
    .await
}

fn id_task(s: &str) -> Result<TaskId, Refusal> {
    id(s, TaskId::parse, "task id")
}

// --- writes (W8 to W17) ---

/// The intent as the caller reads it now (R4), after a write; with `more`, what the write
/// says besides; or, when the read fails, that it was written.
fn intent_now(e: &Entry, called: &Called, id: &IntentId, more: Value) -> Answer {
    let b = e.parts.b;
    let read = b.read(|v| work::show_intent(b, v, &called.caller, id)).map_err(Refusal::from).map(|i| {
        let mut out = json!({"intent": wire::intent(&i)});
        merge(&mut out, &more);
        out
    });
    let mut written = json!({"intent": id.as_str()});
    merge(&mut written, &more);
    receipt(written, read)
}

fn merge(into: &mut Value, more: &Value) {
    if let (Some(into), Some(more)) = (into.as_object_mut(), more.as_object()) {
        into.extend(more.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntentIn {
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
async fn add(State(e): State<Arc<Entry>>, called: Called, Path(project): Path<String>, b: Bytes) -> Answer {
    let project = id(&project, ProjectId::parse, "project id")?;
    let (new, note) = body::<IntentIn>(&b)?.into_parts()?;
    if note.is_some() {
        return Err(Refusal::invalid("http.bad_body", "a new intent takes no note"));
    }
    blocking(move || {
        let made = e.parts.work.add_intent(&called.caller, &project, &new)?;
        intent_now(&e, &called, &made, json!({}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditIn {
    title: Option<String>,
    goal: Option<String>,
    brief: Option<String>,
    #[serde(default, deserialize_with = "super::todos::present")]
    size: Option<Option<String>>,
}

/// W9 `intent edit`.
async fn edit(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let x: EditIn = body(&b)?;
    let edit = IntentEdit { title: x.title, goal: x.goal, brief: x.brief, size: super::todos::size_edit(x.size)? };
    blocking(move || {
        e.parts.work.edit_intent(&called.caller, &id, &edit)?;
        intent_now(&e, &called, &id, json!({}))
    })
    .await
}

/// W10 `intent edit --lead-harness/--lead-model`.
async fn lead(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let m: ModelIn = body(&b)?;
    blocking(move || {
        e.parts.work.set_lead(&called.caller, &id, &m.into())?;
        intent_now(&e, &called, &id, json!({}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RankIn {
    rank: i64,
}

/// W11 `intent rank`.
async fn rank(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let r: RankIn = body(&b)?;
    blocking(move || {
        e.parts.work.rank_intent(&called.caller, &id, r.rank)?;
        intent_now(&e, &called, &id, json!({}))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DelegateIn {
    machine: String,
    #[serde(default)]
    lead: Option<ModelIn>,
    #[serde(default)]
    brief: Option<String>,
}

/// W12 `intent delegate --machine`.
async fn delegate(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let d: DelegateIn = body(&b)?;
    let machine = super::wire::id(&d.machine, MachineId::parse, "machine id")?;
    let lead = d.lead.map(Into::into);
    blocking(move || {
        e.parts.work.delegate(&called.caller, &id, &machine, lead.as_ref(), d.brief.as_deref())?;
        intent_now(&e, &called, &id, json!({}))
    })
    .await
}

/// W13 `intent start-again`.
async fn start_again(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = intent_id(&id)?;
    blocking(move || {
        let tried = e.parts.work.start_team_again(&called.caller, &id)?;
        intent_now(&e, &called, &id, json!({"start_try": tried}))
    })
    .await
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct NoteIn {
    #[serde(default)]
    note: Option<String>,
}

/// A body that may be empty: then it is the type's default.
fn note(b: &Bytes) -> Result<NoteIn, Refusal> {
    if b.is_empty() { Ok(NoteIn::default()) } else { body(b) }
}

/// W14 `intent abandon`.
async fn abandon(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let n = note(&b)?;
    blocking(move || {
        e.parts.work.abandon(&called.caller, &id, n.note.as_deref())?;
        intent_now(&e, &called, &id, json!({}))
    })
    .await
}

/// W15 `intent supersede`: answers the new intent, with the old one's id.
async fn supersede(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let (new, note) = body::<IntentIn>(&b)?.into_parts()?;
    blocking(move || {
        let made = e.parts.work.supersede(&called.caller, &id, &new, note.as_deref())?;
        intent_now(&e, &called, &made, json!({"superseded": id.as_str()}))
    })
    .await
}

/// W16 `intent split`: answers the new intent.
async fn split(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let (new, note) = body::<IntentIn>(&b)?.into_parts()?;
    if note.is_some() {
        return Err(Refusal::invalid("http.bad_body", "a split takes no note"));
    }
    blocking(move || {
        let made = e.parts.work.split(&called.caller, &id, &new)?;
        intent_now(&e, &called, &made, json!({}))
    })
    .await
}

/// W17 `intent done`.
async fn done(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = intent_id(&id)?;
    let n = note(&b)?;
    blocking(move || {
        e.parts.work.done(&called.caller, &id, n.note.as_deref())?;
        intent_now(&e, &called, &id, json!({}))
    })
    .await
}
