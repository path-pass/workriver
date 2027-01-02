//! Projects, their repositories and machines (page.md 14.1 and 21.2's A1 row): reads R1,
//! R2 with R2a, R2a, R3, R4's two lists, R9's merges; writes W1 to W3 and W5 to W7, each
//! answering the row it wrote ([`receipt`]: after the commit, never a failure).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use workriver_unit::{Backend, Fault};

use super::Entry;
use super::answer::{Answer, Called, Receipt, Refusal, Written, blocking, receipt};
use super::wire::agents::Agent;
use super::wire::merges::MergeRequest;
use super::wire::projects::{Machine, Project, Repository};
use super::wire::work::Intent;
use super::wire::{self, Items, id};
use crate::agents;
use crate::ids::{MachineId, ProjectId, RepositoryId};
use crate::projects::{self, MergeYes, Model, NewProject, ProjectEdit, Source};
use crate::views;
use crate::work::{self, Phase};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/projects", get(list).post(add))
        .route("/api/projects/{id}", get(one))
        .route("/api/projects/{id}/repositories", get(repositories).post(add_repository))
        .route("/api/projects/{id}/sidebar", get(sidebar))
        .route("/api/projects/{id}/merges", get(merges_of))
        .route("/api/projects/{id}/edit", post(edit))
        .route("/api/projects/{id}/archive", post(archive))
        .route("/api/projects/{id}/manager-machine", post(move_manager))
        .route("/api/projects/{id}/start-again", post(start_again))
        .route("/api/repositories/{id}/edit", post(edit_repository))
        .route("/api/repositories/{id}/remove", post(remove_repository))
        .route("/api/machines", get(machines).post(add_machine))
        .route("/api/machines/{id}/remove", post(remove_machine))
}

pub(super) fn reads() -> super::Operations {
    vec![
        ("/api/projects/{id}/intents", get(intents)),
    ]
}

use crate::link::{harnesses::{HarnessRequest, Inspection}, server::Server};

pub(super) fn harnesses(link: Arc<Server>) -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/machines/{id}/harnesses", post(add_harnesses).layer(axum::Extension(link)))
        .route("/api/machines/{id}/harnesses/{harness}/remove", post(remove_harness))
}

/// W33a, on the data service alone. No connection to the machine is needed.
async fn remove_harness(State(e): State<Arc<Entry>>, called: Called, Path((id, name)): Path<(String, String)>) -> Answer<Receipt<MachineNow>> {
    let id = machine_id(&id)?;
    blocking(move || {
        agents::remove_harness(e.parts.b, &called.caller, &id, &name)?;
        machine_now(&e, &called, &id)
    }).await
}

#[derive(Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub(super) enum HarnessAnswer {
    Added,
    #[serde(untagged)]
    Found(Inspection),
}

async fn add_harnesses(axum::Extension(link): axum::Extension<Arc<Server>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<HarnessAnswer> {
    let id = machine_id(&id)?;
    let request: HarnessRequest = body(&b)?;
    blocking(move || Ok(axum::Json(match link.harnesses(&called.caller, &id, request)? {
        Some(found) => HarnessAnswer::Found(found),
        None => HarnessAnswer::Added,
    }))).await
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

/// `GET /api/projects` (R1): the open projects, a list of them all, unpaged (14.1: "all open
/// projects"), each with its manager's line (`manager_agent`: the project already has a
/// `manager`, its model), how many of its intents are under way and how many ended, and its
/// needs-you number;
/// and the footer's counts of machines (section 4).
async fn list(State(e): State<Arc<Entry>>, called: Called) -> Answer<ProjectList> {
    blocking(move || {
        let b = e.parts.b;
        let now = Instant::now();
        let all = b.read(|v| views::projects(b, v, e.parts.chat, &called.caller, e.parts.agents.looks, now))?;
        let items = all
            .items
            .iter()
            .map(|r| ProjectLine { project: (&r.project).into(), manager_agent: (&r.manager).into(), under_way: r.under_way, ended: r.ended, needs: r.needs })
            .collect();
        let older = crate::access::older(b).map(|why| Older {
            code: why.code(),
            params: why.params().iter().cloned().collect(),
        });
        let m = all.machines;
        Ok(axum::Json(ProjectList { items, signed_out_machines: m.signed_out, cut_off_machines: m.cut_off, troubled_machines: m.troubled, unconnected_machines: m.unconnected, older }))
    })
    .await
}

/// A project as R1 lists it: its row, its manager's line, how many of its intents are under
/// way and how many ended, and its needs-you number.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ProjectLine {
    #[serde(flatten)]
    project: Project,
    manager_agent: Agent,
    under_way: u32,
    ended: u32,
    needs: u32,
}

/// The proof of an older database (machines.md 7.3), in the page's one shared read.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Older {
    code: &'static str,
    params: std::collections::BTreeMap<&'static str, String>,
}

/// R1: the open projects, any pause, and how many machines have an expired sign-in, are cut
/// off, have either (each once), and never connected.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ProjectList {
    items: Vec<ProjectLine>,
    signed_out_machines: u32,
    cut_off_machines: u32,
    troubled_machines: u32,
    unconnected_machines: u32,
    older: Option<Older>,
}

/// R2: a project, its manager's line, and (R2a, rule 1) its repositories.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ProjectOne {
    project: Project,
    manager: Agent,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    repositories: Option<Vec<Repository>>,
}

/// `GET /api/projects/{id}` (R2; its manager's line, R12; its repositories R2a, rule 1).
async fn one(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<ProjectOne> {
    let id = project_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let now = Instant::now();
        let parts = b.read(|v| views::project(b, v, &called.caller, e.parts.agents.looks, now, &id))?;
        Ok(axum::Json(ProjectOne { project: (&parts.project).into(), manager: (&parts.manager).into(), repositories: parts.repositories.as_ref().map(|r| r.iter().map(Repository::from).collect()) }))
    })
    .await
}

/// `GET /api/projects/{id}/repositories` (R2a).
async fn repositories(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Items<Repository>> {
    let id = project_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let r = b.read(|v| projects::repositories(b, v, &called.caller, &id))?;
        Ok(axum::Json(Items::of(&r)))
    })
    .await
}

/// R4 also serves the plain intent list to agent commands. Only ended
/// intents have a state line the row alone can give.
#[derive(Serialize)]
#[serde(untagged)]
enum Intents {
    UnderWay(Items<Intent>),
    Ended(Items<IntentLine>),
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct IntentLine {
    #[serde(flatten)]
    intent: Intent,
    needs: u32,
    shown: views::intent::Shown,
    acts: Vec<views::intent::IntentAct>,
}

impl From<views::intent::Line> for IntentLine {
    fn from(line: views::intent::Line) -> Self {
        Self { intent: (&line.intent).into(), needs: line.needs, shown: line.shown, acts: line.acts }
    }
}

/// The sidebar: the intents under way, how many have ended, the other projects' needs-you
/// number.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Sidebar {
    items: Vec<IntentLine>,
    ended: u32,
    others_need: u32,
}

/// `GET /api/projects/{id}/sidebar` (R1, R4): the intents under way, in rank order, each
/// with its needs-you number; how many have ended; and the other projects' needs-you number
/// (14.1).
async fn sidebar(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Sidebar> {
    let id = project_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let got = b.read(|v| views::sidebar(b, v, e.parts.chat, e.parts.work.others, &called.caller, &id))?;
        let items = got.intents.into_iter().map(IntentLine::from).collect();
        Ok(axum::Json(Sidebar { items, ended: got.ended, others_need: got.others }))
    })
    .await
}

/// `GET /api/projects/{id}/intents` (R4).
async fn intents(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, Query(q): Params) -> Answer<Intents> {
    let id = project_id(&id)?;
    let phase = match q.get("state").map(String::as_str) {
        Some("under_way") => Phase::UnderWay,
        Some("ended") => Phase::Ended,
        _ => return Err(Refusal::invalid("http.bad_state", "name the list: `state=under_way` or `state=ended`")),
    };
    blocking(move || {
        let b = e.parts.b;
        Ok(axum::Json(match phase {
            Phase::UnderWay => Intents::UnderWay(Items::of(&b.read(|v| work::intents_of(b, v, &called.caller, &id, Some(phase)))?)),
            Phase::Ended => {
                let items = b.read(|v| views::ended(b, v, &called.caller, &id))?;
                Intents::Ended(Items { items: items.into_iter().map(IntentLine::from).collect() })
            }
        }))
    }).await
}

/// `GET /api/projects/{id}/merges` (R9): every request of the project by its intent's rank,
/// then by request id (`views::project_merges`), whole; each with its intent's number and
/// title and its repository's name.
async fn merges_of(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Items<ProjectMerge>> {
    let id = project_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let all = b.read(|v| views::project_merges(b, v, &called.caller, &id))?;
        let items = all.iter().map(|m| ProjectMerge { request: (&m.merge).into(), intent_no: m.intent_no, intent_title: m.intent_title.clone(), repository_name: m.repository_name.clone() }).collect();
        Ok(axum::Json(Items { items }))
    })
    .await
}

/// A merge request as R9 lists it: with its intent's number and title and its repository's
/// name.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ProjectMerge {
    #[serde(flatten)]
    request: MergeRequest,
    intent_no: i64,
    intent_title: String,
    repository_name: String,
}

/// R3: the machines, and which is this one.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Machines {
    items: Vec<Machine>,
    this: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    socket: Option<String>,
    /// The user's too, when the service runs from the installer's package.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    package: Option<crate::settings::Package>,
}

/// `GET /api/machines` (R3): the machines with their harness rows. Output sizes (R13) are
/// `machines/{id}/processes`'.
async fn machines(State(e): State<Arc<Entry>>, called: Called, link: Option<axum::Extension<Arc<Server>>>) -> Answer<Machines> {
    blocking(move || {
        let b = e.parts.b;
        let (all, user) = b.read(|v| Ok::<_, crate::access::Error>((
            views::machines(b, v, &called.caller)?,
            matches!(called.caller.principal(v)?.who(), crate::access::Who::User),
        )))?;
        let connected = link.as_ref().map(|link| link.connected()).unwrap_or_default();
        let mut items = Vec::with_capacity(all.len());
        for row in &all {
            let mut m = Machine::from(row);
            m.connected = connected.contains(&row.machine.id);
            if user && m.state == projects::MachineState::Active && let Some(link) = &link {
                m.connection_refused = link.refused(&row.machine.id).map(Into::into);
                m.command_refused = link.command_refused(&row.machine.id).map(Into::into);
                let (ssh, data) = link.said(&row.machine.id);
                m.ssh = ssh;
                // This machine's as `serve` was given it: it takes no other spelling.
                let data = if row.machine.id == *e.parts.me { e.parts.socket.parent() } else { data.as_deref() };
                m.data = data.map(|d| crate::settings::plain(d).map(Into::into));
            }
            items.push(m);
        }
        let socket = user.then(|| e.parts.socket.display().to_string());
        let package = e.parts.package.filter(|_| user).cloned();
        Ok(axum::Json(Machines { items, this: e.parts.me.to_string(), socket, package }))
    })
    .await
}

// --- writes (W1 to W3, W5 to W7): one POST per act, each answering the row it wrote ---

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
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

/// A project after a write (R2), and a start of its manager's try.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ProjectNow {
    project: Project,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    start_try: Option<i64>,
}

/// The project as the caller reads it now (R2), after a write.
fn project_now(e: &Entry, called: &Called, id: &ProjectId) -> Result<ProjectNow, Refusal> {
    let b = e.parts.b;
    let p = b.read(|v| projects::show_project(b, v, &called.caller, id))?;
    Ok(ProjectNow { project: (&p).into(), start_try: None })
}

/// What a write of a project answers: the project, or that it was written.
fn project_receipt(e: &Entry, called: &Called, id: &ProjectId) -> Answer<Receipt<ProjectNow>> {
    receipt(Written::of("project", id.as_str()), project_now(e, called, id))
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct ProjectIn {
    title: String,
    manager: ModelIn,
    lead: ModelIn,
}

/// W1 `project add`.
async fn add(State(e): State<Arc<Entry>>, called: Called, b: Bytes) -> Answer<Receipt<ProjectNow>> {
    let p: ProjectIn = body(&b)?;
    let new = NewProject { title: p.title, manager: p.manager.into(), lead: p.lead.into() };
    blocking(move || {
        let id = projects::add_project(e.parts.b, e.parts.here, &called.caller, &agents::RoleRows(e.parts.b), &new)?;
        project_receipt(&e, &called, &id)
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct ProjectEditIn {
    title: Option<String>,
    manager: Option<ModelIn>,
    lead: Option<ModelIn>,
    /// Whose yes a new merge request needs, `user` or `none`.
    merge_yes: Option<String>,
}

/// W2 `project edit`.
async fn edit(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<ProjectNow>> {
    let id = project_id(&id)?;
    let p: ProjectEditIn = body(&b)?;
    let merge_yes = p.merge_yes.map(|y| super::team::one_of(&y, &[MergeYes::User, MergeYes::None], "value of merge_yes")).transpose()?;
    let edit = ProjectEdit { title: p.title, manager: p.manager.map(Into::into), lead: p.lead.map(Into::into), merge_yes };
    blocking(move || {
        projects::edit_project(e.parts.b, &called.caller, &id, &edit)?;
        project_receipt(&e, &called, &id)
    })
    .await
}

/// W5 `project archive`.
async fn archive(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Receipt<ProjectNow>> {
    let id = project_id(&id)?;
    blocking(move || {
        projects::archive_project(e.parts.b, &called.caller, &id)?;
        project_receipt(&e, &called, &id)
    })
    .await
}

/// W2a: only the data service exposes the user's move.
async fn move_manager(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<ProjectNow>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Move { machine: String }

    let id = project_id(&id)?;
    let target = machine_id(&body::<Move>(&b)?.machine)?;
    blocking(move || {
        e.parts.agents.move_manager(&called.caller, &id, &target)?;
        project_receipt(&e, &called, &id)
    }).await
}

/// W6 checks the manager's state on the machine it actually runs on.
async fn start_again(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Receipt<ProjectNow>> {
    let id = project_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let tried = projects::start_manager_again(b, &called.caller, &id, |v| agents::manager_startable(b, v, &id))?;
        let read = project_now(&e, &called, &id).map(|out| ProjectNow { start_try: Some(tried), ..out });
        receipt(Written::of("project", id.as_str()).and("start_try", tried), read)
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub(super) enum SourceIn {
    Remote { url: String },
    Local { path: String, machine: String },
}

fn source(s: SourceIn) -> Result<Source, Refusal> {
    Ok(match s {
        SourceIn::Remote { url } => Source::Remote { url },
        SourceIn::Local { path, machine } => Source::Local { path, machine: machine_id(&machine)? },
    })
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct RepositoryIn {
    name: String,
    source: SourceIn,
}

/// The repository as it is now, after a write (R2a, through its project's list), or that it
/// was written.
fn repository_now(e: &Entry, called: &Called, id: &RepositoryId) -> Answer<Receipt<RepositoryNow>> {
    let b = e.parts.b;
    let read = b
        .read(|v| {
            let r = projects::repository(b, v, id)?.ok_or_else(|| Refusal::missing("not_found", format!("repository {id}")))?;
            let all = projects::repositories(b, v, &called.caller, &r.project)?;
            Ok::<_, Refusal>(all.into_iter().find(|x| &x.id == id).unwrap_or(r))
        })
        .map(|r| RepositoryNow { repository: (&r).into() });
    receipt(Written::of("repository", id), read)
}

/// A repository after a write (R2a).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct RepositoryNow {
    repository: Repository,
}

/// W3 `project repo add`.
async fn add_repository(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<RepositoryNow>> {
    let id = project_id(&id)?;
    let r: RepositoryIn = body(&b)?;
    let src = source(r.source)?;
    blocking(move || {
        let made = projects::add_repository(e.parts.b, &called.caller, &id, &r.name, &src)?;
        repository_now(&e, &called, &made)
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct RepositoryEditIn {
    source: SourceIn,
}

fn open_line(b: &crate::store::Sqlite) -> impl Fn(&<crate::store::Sqlite as Backend>::View<'_>, &RepositoryId) -> Result<bool, Fault> + '_ {
    move |v, r| work::open_line_in(b, v, r)
}

/// W3 `project repo edit`.
async fn edit_repository(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer<Receipt<RepositoryNow>> {
    let id = repository_id(&id)?;
    let r: RepositoryEditIn = body(&b)?;
    let src = source(r.source)?;
    blocking(move || {
        projects::edit_repository(e.parts.b, &called.caller, &id, &src, open_line(e.parts.b), |unit, id| crate::work::leave_lines(e.parts.b, unit, id))?;
        repository_now(&e, &called, &id)
    })
    .await
}

/// W3 `project repo remove`.
async fn remove_repository(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer<Receipt<RepositoryNow>> {
    let id = repository_id(&id)?;
    blocking(move || {
        projects::remove_repository(e.parts.b, &called.caller, &id, open_line(e.parts.b))?;
        repository_now(&e, &called, &id)
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct MachineIn {
    id: String,
    name: String,
}

/// The machine as it is now (R3: that one row, with its harness rows), after a write, or that
/// it was written.
/// A machine after a write (R3).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct MachineNow {
    machine: Machine,
}

fn machine_now(e: &Entry, called: &Called, id: &MachineId) -> Answer<Receipt<MachineNow>> {
    let b = e.parts.b;
    let read = b.read(|v| views::machine(b, v, &called.caller, id)).map_err(Refusal::from).map(|m| MachineNow { machine: (&m).into() });
    receipt(Written::of("machine", id.as_str()), read)
}

/// W7 `machine add`.
async fn add_machine(State(e): State<Arc<Entry>>, called: Called, b: Bytes) -> Answer<Receipt<MachineNow>> {
    let m: MachineIn = body(&b)?;
    let id = machine_id(&m.id)?;
    blocking(move || {
        projects::add_machine(e.parts.b, &called.caller, &id, &m.name)?;
        machine_now(&e, &called, &id)
    })
    .await
}

/// W7 `machine remove`.
async fn remove_machine(State(e): State<Arc<Entry>>, called: Called, link: Option<axum::Extension<Arc<Server>>>, Path(id): Path<String>) -> Answer<Receipt<MachineNow>> {
    let id = machine_id(&id)?;
    blocking(move || {
        agents::remove_machine(e.parts.b, &called.caller, e.parts.me, &id)?;
        if let Some(link) = link { link.removed(&id) }
        machine_now(&e, &called, &id)
    })
    .await
}
