//! Projects, their repositories and machines (page.md 14.1 and 21.2's A1 row): reads R1,
//! R2 with R2a, R2a, R3, R4's two lists, R9's merges; writes W1 to W7, each answering the
//! row it wrote ([`receipt`]: after the commit, never a failure).

use std::collections::HashMap;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use workriver_unit::{Backend, Fault};

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking, receipt};
use super::wire::{self, id};
use crate::agents::{self, AgentAt, AgentState};
use crate::ids::{MachineId, ProjectId, RepositoryId};
use crate::access::Role;
use crate::merges;
use crate::projects::{self, Approvals, Model, NewProject, ProjectEdit, Source};
use crate::views;
use crate::work::{self, Phase};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/projects", get(list).post(add))
        .route("/api/projects/{id}", get(one))
        .route("/api/projects/{id}/repositories", get(repositories).post(add_repository))
        .route("/api/projects/{id}/sidebar", get(sidebar))
        .route("/api/projects/{id}/intents", get(intents))
        .route("/api/projects/{id}/merges", get(merges_of))
        .route("/api/projects/{id}/edit", post(edit))
        .route("/api/projects/{id}/archive", post(archive))
        .route("/api/projects/{id}/start-again", post(start_again))
        .route("/api/projects/{id}/machines/{machine}/approvals", post(machine_approvals))
        .route("/api/repositories/{id}/edit", post(edit_repository))
        .route("/api/repositories/{id}/remove", post(remove_repository))
        .route("/api/machines", get(machines).post(add_machine))
        .route("/api/machines/{id}/remove", post(remove_machine))
}

/// A query's parameters, as given; each read takes what it names and refuses what it cannot
/// read (never the framework's own refusal, which has not the one shape).
pub type Params = Query<HashMap<String, String>>;

/// A limit asked in `limit`, clamped to `1..=most` (rule 4, 14.1's bound).
pub fn limit(q: &HashMap<String, String>, most: u32) -> Result<u32, Refusal> {
    match q.get("limit") {
        None => Ok(most),
        Some(s) => s.parse::<u32>().map(|n| wire::limit(Some(n), most)).map_err(|_| Refusal::invalid("http.bad_limit", format!("{s:?} is not a limit"))),
    }
}

/// A body of the type `T`, or the one refusal of a body that is not one.
pub fn body<T: DeserializeOwned>(b: &Bytes) -> Result<T, Refusal> {
    serde_json::from_slice(b).map_err(|e| Refusal::invalid("http.bad_body", format!("the body is not what this write takes: {e}")))
}

fn project_id(s: &str) -> Result<ProjectId, Refusal> {
    id(s, ProjectId::parse, "project id")
}

fn machine_id(s: &str) -> Result<MachineId, Refusal> {
    id(s, MachineId::parse, "machine id")
}

fn repository_id(s: &str) -> Result<RepositoryId, Refusal> {
    id(s, RepositoryId::parse, "repository id")
}

/// `GET /api/projects` (R1): the open projects. Their counts are later slices' (19, item
/// 11); a list of them all, unpaged (14.1: "all open projects").
async fn list(State(e): State<Arc<Entry>>, called: Called) -> Answer {
    blocking(move || {
        let b = e.parts.b;
        let all = b.read(|v| projects::open_projects(b, v, &called.caller))?;
        Ok(axum::Json(json!({"items": all.iter().map(wire::project).collect::<Vec<_>>()})))
    })
    .await
}

/// `GET /api/projects/{id}` (R2; its repositories R2a, rule 1).
async fn one(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = project_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let parts = b.read(|v| views::project(b, v, &called.caller, &id))?;
        let mut out = json!({"project": wire::project(&parts.project)});
        if let Some(r) = parts.repositories {
            out["repositories"] = Value::Array(r.iter().map(wire::repository).collect());
        }
        Ok(axum::Json(out))
    })
    .await
}

/// `GET /api/projects/{id}/repositories` (R2a).
async fn repositories(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = project_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let r = b.read(|v| projects::repositories(b, v, &called.caller, &id))?;
        Ok(axum::Json(json!({"items": r.iter().map(wire::repository).collect::<Vec<_>>()})))
    })
    .await
}

/// R4's two lists of a project's intents: under way (the sidebar, R1 and R4: the user's
/// alone, 200 a page) and ended (50 a page), each with positions of its own.
fn intents_in(e: &Entry, called: &Called, project: &ProjectId, phase: Phase, q: &HashMap<String, String>, most: u32) -> Answer {
    let b = e.parts.b;
    let list = match phase {
        Phase::UnderWay => "sidebar",
        Phase::Ended => "ended",
    };
    let at = q.get("after").map(|a| wire::intent_at_of(a, list, project)).transpose()?;
    let limit = limit(q, most)?;
    let page = b.read(|v| work::intents_of(b, v, &called.caller, project, Some(phase), at.as_ref(), limit))?;
    Ok(axum::Json(wire::page(page.items.iter().map(wire::intent).collect(), page.next.as_ref().map(|a| wire::intent_at(list, project, a)))))
}

/// `GET /api/projects/{id}/sidebar` (R1, R4): the intents under way, in rank order. The
/// needs-you counts and the ended count are later slices' (14.1).
async fn sidebar(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, Query(q): Params) -> Answer {
    let id = project_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        b.read(|v| {
            let p = called.caller.principal(v)?;
            crate::access::authorize(&p, crate::access::Action::ReadSidebar, &crate::access::Target::none())?;
            Ok::<_, Refusal>(())
        })?;
        intents_in(&e, &called, &id, Phase::UnderWay, &q, 200)
    })
    .await
}

/// `GET /api/projects/{id}/intents?state=ended` (R4), 50 a page.
async fn intents(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, Query(q): Params) -> Answer {
    let id = project_id(&id)?;
    if q.get("state").map(String::as_str) != Some("ended") {
        return Err(Refusal::invalid("http.bad_state", "this list is of `state=ended`; those under way are the sidebar"));
    }
    blocking(move || intents_in(&e, &called, &id, Phase::Ended, &q, 50)).await
}

/// `GET /api/projects/{id}/merges` (R9): every request of the project by its intent's rank,
/// then by request id, queued or not (`merges::of_project`), 50 a page.
async fn merges_of(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, Query(q): Params) -> Answer {
    let id = project_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let at = q.get("after").map(|a| wire::merge_at_of(a, &id)).transpose()?;
        let limit = limit(&q, 50)?;
        let page = b.read(|v| merges::of_project(b, v, &called.caller, &id, at.as_ref(), limit))?;
        let next = page.next.map(|a| wire::merge_at(&id, &a));
        Ok(axum::Json(wire::page(page.items.iter().map(wire::merge_request).collect(), next)))
    })
    .await
}

/// `GET /api/machines` (R3): the machines with their harness rows. Output sizes (R13) are A4's.
async fn machines(State(e): State<Arc<Entry>>, called: Called) -> Answer {
    blocking(move || {
        let b = e.parts.b;
        let all = b.read(|v| views::machines(b, v, &called.caller))?;
        Ok(axum::Json(json!({"items": all.iter().map(wire::machine).collect::<Vec<_>>(), "this": e.parts.me.as_str()})))
    })
    .await
}

// --- writes (W1 to W7): one POST per act, each answering the row it wrote ---

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelIn {
    pub harness: String,
    #[serde(default)]
    pub model: Option<String>,
}

impl From<ModelIn> for Model {
    fn from(m: ModelIn) -> Model {
        Model { harness: m.harness, model: m.model }
    }
}

fn approvals(s: &str) -> Result<Approvals, Refusal> {
    match s {
        "ask" => Ok(Approvals::Ask),
        "auto" => Ok(Approvals::Auto),
        _ => Err(Refusal::invalid("http.bad_approvals", format!("{s:?} is not ask or auto"))),
    }
}

/// The project as the caller reads it now (R2), after a write.
fn project_now(e: &Entry, called: &Called, id: &ProjectId) -> Result<Value, Refusal> {
    let b = e.parts.b;
    let p = b.read(|v| projects::show_project(b, v, &called.caller, id))?;
    Ok(json!({"project": wire::project(&p)}))
}

/// What a write of a project answers: the project, or that it was written.
fn project_receipt(e: &Entry, called: &Called, id: &ProjectId) -> Answer {
    receipt(json!({"project": id.as_str()}), project_now(e, called, id))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectIn {
    title: String,
    manager: ModelIn,
    lead: ModelIn,
    approvals: String,
}

/// W1 `project add`.
async fn add(State(e): State<Arc<Entry>>, called: Called, b: Bytes) -> Answer {
    let p: ProjectIn = body(&b)?;
    let new = NewProject { title: p.title, manager: p.manager.into(), lead: p.lead.into(), approvals: approvals(&p.approvals)? };
    blocking(move || {
        let id = projects::add_project(e.parts.b, e.parts.here, &called.caller, &new)?;
        project_receipt(&e, &called, &id)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectEditIn {
    title: Option<String>,
    manager: Option<ModelIn>,
    lead: Option<ModelIn>,
    approvals: Option<String>,
}

/// W2 `project edit`.
async fn edit(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = project_id(&id)?;
    let p: ProjectEditIn = body(&b)?;
    let edit = ProjectEdit { title: p.title, manager: p.manager.map(Into::into), lead: p.lead.map(Into::into), approvals: p.approvals.as_deref().map(approvals).transpose()? };
    blocking(move || {
        projects::edit_project(e.parts.b, e.parts.here, &called.caller, &id, &edit)?;
        project_receipt(&e, &called, &id)
    })
    .await
}

/// W5 `project archive`.
async fn archive(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = project_id(&id)?;
    blocking(move || {
        projects::archive_project(e.parts.b, e.parts.here, &called.caller, &id)?;
        project_receipt(&e, &called, &id)
    })
    .await
}

/// W6 `project start-again`: when the project's manager on this machine is closed or stopped,
/// or there is none. Read from `agents`' list of live agents as the caller (R12), in the
/// write's unit.
async fn start_again(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = project_id(&id)?;
    blocking(move || {
        let (b, me) = (e.parts.b, e.parts.me);
        let caller = &called.caller;
        let ended = |v: &<workriver_store::Sqlite as Backend>::View<'_>| -> Result<bool, Fault> {
            let mut after: Option<AgentAt> = None;
            loop {
                let page = agents::list_agents(b, v, caller, &id, None, false, after.as_ref(), agents::MOST_PER_PAGE).map_err(|e| match e {
                    crate::access::Error::Fault(f) => f,
                    other => Fault::new(workriver_unit::FaultKind::Refused, other.to_string()),
                })?;
                if page.iter().any(|(_, a)| a.role == Role::Manager && &a.machine == me && !matches!(a.state, AgentState::Closed | AgentState::Stopped)) {
                    return Ok(false);
                }
                match page.last() {
                    Some((key, _)) if page.len() == agents::MOST_PER_PAGE as usize => after = Some(key.clone()),
                    _ => return Ok(true),
                }
            }
        };
        let tried = projects::start_manager_again(b, e.parts.here, caller, &id, ended)?;
        let read = project_now(&e, &called, &id).map(|mut out| {
            out["start_try"] = json!(tried);
            out
        });
        receipt(json!({"project": id.as_str(), "start_try": tried}), read)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApprovalsIn {
    approvals: Option<String>,
}

/// W4 `project machine --approvals`: the mode for this project on that machine, or none for
/// the project's own. It answers the override as stored (`approvals`, null when the machine
/// follows the project) and, apart, the mode that comes to (`effective`).
async fn machine_approvals(State(e): State<Arc<Entry>>, called: Called, Path((id, machine)): Path<(String, String)>, b: Bytes) -> Answer {
    let (id, machine) = (project_id(&id)?, machine_id(&machine)?);
    let a: ApprovalsIn = body(&b)?;
    let mode = a.approvals.as_deref().map(approvals).transpose()?;
    blocking(move || {
        let b = e.parts.b;
        projects::set_machine_approvals(b, e.parts.here, &called.caller, &id, &machine, mode)?;
        let written = json!({"project": id.as_str(), "machine": machine.as_str()});
        let read = b.read(|v| projects::machine_approvals(b, v, &called.caller, &id, &machine)).map_err(Refusal::from).map(|(set, effective)| {
            json!({"project": id.as_str(), "machine": machine.as_str(), "approvals": set.as_ref().map(wire::word), "effective": wire::word(&effective)})
        });
        receipt(written, read)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "snake_case")]
enum SourceIn {
    Remote { url: String },
    Local { path: String, machine: String },
}

fn source(s: SourceIn) -> Result<Source, Refusal> {
    Ok(match s {
        SourceIn::Remote { url } => Source::Remote { url },
        SourceIn::Local { path, machine } => Source::Local { path, machine: machine_id(&machine)? },
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryIn {
    name: String,
    source: SourceIn,
}

/// The repository as it is now, after a write (R2a, through its project's list), or that it
/// was written.
fn repository_now(e: &Entry, called: &Called, id: &RepositoryId) -> Answer {
    let b = e.parts.b;
    let read = b
        .read(|v| {
            let r = projects::repository(b, v, id)?.ok_or_else(|| Refusal::missing("not_found", format!("repository {id}")))?;
            let all = projects::repositories(b, v, &called.caller, &r.project)?;
            Ok::<_, Refusal>(all.into_iter().find(|x| &x.id == id).unwrap_or(r))
        })
        .map(|r| json!({"repository": wire::repository(&r)}));
    receipt(json!({"repository": id.as_str()}), read)
}

/// W3 `project repo add`.
async fn add_repository(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = project_id(&id)?;
    let r: RepositoryIn = body(&b)?;
    let src = source(r.source)?;
    blocking(move || {
        let made = projects::add_repository(e.parts.b, e.parts.here, &called.caller, &id, &r.name, &src)?;
        repository_now(&e, &called, &made)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RepositoryEditIn {
    source: SourceIn,
}

fn open_line(b: &workriver_store::Sqlite) -> impl Fn(&<workriver_store::Sqlite as Backend>::View<'_>, &RepositoryId) -> Result<bool, Fault> + '_ {
    move |v, r| work::open_line_in(b, v, r)
}

/// W3 `project repo edit`.
async fn edit_repository(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = repository_id(&id)?;
    let r: RepositoryEditIn = body(&b)?;
    let src = source(r.source)?;
    blocking(move || {
        projects::edit_repository(e.parts.b, e.parts.here, &called.caller, &id, &src, open_line(e.parts.b))?;
        repository_now(&e, &called, &id)
    })
    .await
}

/// W3 `project repo remove`.
async fn remove_repository(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = repository_id(&id)?;
    blocking(move || {
        projects::remove_repository(e.parts.b, e.parts.here, &called.caller, &id, open_line(e.parts.b))?;
        repository_now(&e, &called, &id)
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MachineIn {
    id: String,
    name: String,
}

/// The machine as it is now (R3: that one row, with its harness rows), after a write, or that
/// it was written.
fn machine_now(e: &Entry, called: &Called, id: &MachineId) -> Answer {
    let b = e.parts.b;
    let read = b.read(|v| views::machine(b, v, &called.caller, id)).map_err(Refusal::from).map(|m| json!({"machine": wire::machine(&m)}));
    receipt(json!({"machine": id.as_str()}), read)
}

/// W7 `machine add`.
async fn add_machine(State(e): State<Arc<Entry>>, called: Called, b: Bytes) -> Answer {
    let m: MachineIn = body(&b)?;
    let id = machine_id(&m.id)?;
    blocking(move || {
        projects::add_machine(e.parts.b, e.parts.here, &called.caller, &id, &m.name)?;
        machine_now(&e, &called, &id)
    })
    .await
}

/// W7 `machine remove`.
async fn remove_machine(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = machine_id(&id)?;
    blocking(move || {
        projects::remove_machine(e.parts.b, e.parts.here, &called.caller, &id)?;
        machine_now(&e, &called, &id)
    })
    .await
}
