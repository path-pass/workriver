//! The port of `projects` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. Every record here but a route is the project's: a unit
//! that writes them is opened for the project's side. A route is local: this machine's
//! side.

use workriver_unit::{Backend, Fault, Where};

use crate::ids::{AgentId, HubId, IntentId, MachineId, ProjectId, RepositoryId, TodoId};

/// What an agent runs: a harness, and a model when one is named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub harness: String,
    pub model: Option<String>,
}

/// The approval mode agents are started with (runtime.md 9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approvals {
    Ask,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectState {
    Open,
    Archived,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub id: ProjectId,
    pub title: String,
    pub state: ProjectState,
    /// What the project's manager runs.
    pub manager: Model,
    /// The default for an intent's teamlead.
    pub lead: Model,
    pub approvals: Approvals,
    /// Raised when the user starts the manager again.
    pub start_try: i64,
    /// The machine its manager runs on (data.md 2), written when the project is made: the
    /// machine that makes it (the always-on machine's id does not exist before services.md
    /// 11.3 step 5). `project edit` of it (W2) is not built yet.
    pub machine: MachineId,
}

/// A repository's own code source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Any registered machine can work in it.
    Remote { url: String },
    /// It lives on that machine only.
    Local { path: String, machine: MachineId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepositoryState {
    Active,
    Removed,
}

/// One of a project's repositories. Its name is not changed after it is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub id: RepositoryId,
    pub project: ProjectId,
    pub name: String,
    pub source: Source,
    pub state: RepositoryState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineState {
    Active,
    Removed,
}

/// A registered machine; its id is the machine's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub id: MachineId,
    pub name: String,
    pub state: MachineState,
}

/// The size of a to-do or an intent (decision 130): shown, and read by no rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Size {
    S,
    M,
    L,
}

impl Size {
    /// The size as written: `S`, `M` or `L`.
    pub fn letter(self) -> &'static str {
        match self {
            Size::S => "S",
            Size::M => "M",
            Size::L => "L",
        }
    }

    /// The size `S`, `M` or `L` names; none for anything else.
    pub fn parse(s: &str) -> Option<Size> {
        match s {
            "S" => Some(Size::S),
            "M" => Some(Size::M),
            "L" => Some(Size::L),
            _ => None,
        }
    }
}

/// A to-do's state (decision 132): it leaves the list `started` or `archived`, and an archived
/// one comes back `open` (decision 135). A started one is not written again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodoState {
    Open,
    Started,
    Archived,
}

/// Who added a to-do: the user, or the project's manager (an agent).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddedBy {
    Human,
    Agent(AgentId),
}

/// One item of a project's roadmap: something that has not started (decision 129).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    pub id: TodoId,
    pub project: ProjectId,
    pub title: String,
    /// A few sentences.
    pub text: String,
    pub size: Option<Size>,
    /// Its place in the order of the project's to-dos.
    pub rank: i64,
    /// One above the highest `ranked` of every to-do here, taken when it is made and each time
    /// its rank changes: a reading in rank order leaves out a to-do whose number is above the
    /// highest there was when the reading began (as an intent's, `work::Page` 4).
    pub ranked: i64,
    pub added_by: AddedBy,
    pub state: TodoState,
    /// The intent it became, set with `started`.
    pub intent: Option<IntentId>,
    /// When it was made and last written, as the store wrote them (RFC 3339); empty in a row
    /// not written yet.
    pub created_at: String,
    pub updated_at: String,
}

/// Where a reading of a project's open to-dos in rank order stands (R21): after this place
/// (rank, id), among the to-dos ranked by `epoch`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoAt {
    pub rank: i64,
    pub id: TodoId,
    pub epoch: i64,
}

/// Where a reading of a project's archived to-dos, newest first, stands (R21): before this
/// place (when it was last written, id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchivedAt {
    pub at: String,
    pub id: TodoId,
}

/// How a machine took the page machine's role (sync.md 5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    First,
    Switch,
    Emergency,
    Keep,
}

/// Who the page machine is: one row each time a machine takes the role. Insert only; the
/// row with the highest number holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hub {
    pub id: HubId,
    /// Goes up by one each time a machine takes the role.
    pub n: i64,
    pub machine: MachineId,
    pub how: How,
}

/// How this machine reaches another (local to this machine).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub machine: MachineId,
    pub ssh: String,
}

/// What changed of `projects`' records, and where (code.md 4.5, "Notices that say where"). A
/// notice may say more than changed, never less.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectsChanged {
    /// Projects, and their per-machine settings.
    pub projects: bool,
    pub repositories: bool,
    pub machines: bool,
    pub todos: bool,
    /// Who the page machine is.
    pub hub: bool,
    pub routes: bool,
    pub places: Where,
}

pub trait ProjectsStore: Backend {
    fn insert_project(&self, unit: &mut Self::Unit<'_>, project: &Project) -> Result<(), Fault>;
    /// Writes every field of a project that is here.
    fn update_project(&self, unit: &mut Self::Unit<'_>, project: &Project) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (the state check).
    fn project(&self, view: &Self::View<'_>, id: &ProjectId) -> Result<Option<Project>, Fault>;
    /// The open projects, by the time they were made, then id.
    fn open_projects(&self, view: &Self::View<'_>) -> Result<Vec<Project>, Fault>;

    fn insert_repository(&self, unit: &mut Self::Unit<'_>, repository: &Repository) -> Result<(), Fault>;
    /// Writes the source and state of a repository that is here; its name and project stay.
    fn update_repository(&self, unit: &mut Self::Unit<'_>, repository: &Repository) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (the state check).
    fn repository(&self, view: &Self::View<'_>, id: &RepositoryId) -> Result<Option<Repository>, Fault>;
    /// A project's repositories, removed ones included, by the time they were made, then id.
    /// Needs: read in a unit, no other unit adds one before it commits (a name is free).
    fn repositories(&self, view: &Self::View<'_>, project: &ProjectId) -> Result<Vec<Repository>, Fault>;

    fn insert_machine(&self, unit: &mut Self::Unit<'_>, machine: &Machine) -> Result<(), Fault>;
    fn update_machine(&self, unit: &mut Self::Unit<'_>, machine: &Machine) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (the state check).
    fn machine(&self, view: &Self::View<'_>, id: &MachineId) -> Result<Option<Machine>, Fault>;
    /// Every machine, removed ones included, by name, then id: no order of registration is
    /// promised (a machine's id is its own, not one the writer makes).
    fn machines(&self, view: &Self::View<'_>) -> Result<Vec<Machine>, Fault>;

    /// Sets the approval mode of `project` on `machine`; none clears it (the project's
    /// holds there).
    fn put_machine_approvals(&self, unit: &mut Self::Unit<'_>, project: &ProjectId, machine: &MachineId, approvals: Option<Approvals>) -> Result<(), Fault>;
    /// The approval mode set for `project` on `machine`, if one is.
    fn machine_approvals(&self, view: &Self::View<'_>, project: &ProjectId, machine: &MachineId) -> Result<Option<Approvals>, Fault>;

    /// Writes a new to-do; its times are the store's.
    fn insert_todo(&self, unit: &mut Self::Unit<'_>, todo: &Todo) -> Result<(), Fault>;
    /// Writes every field of a to-do that is here but its project, who added it and when.
    fn update_todo(&self, unit: &mut Self::Unit<'_>, todo: &Todo) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (the state check).
    fn todo(&self, view: &Self::View<'_>, id: &TodoId) -> Result<Option<Todo>, Fault>;
    /// The highest `ranked` of every to-do here, if one is.
    /// Needs: read in a unit, no other unit ranks one before it commits (the next number).
    fn last_todo_ranked(&self, view: &Self::View<'_>) -> Result<Option<i64>, Fault>;
    /// The highest rank of a project's open to-dos, if one is open.
    /// Needs: read in a unit, no other unit ranks one before it commits (the end of the order).
    fn last_open_rank(&self, view: &Self::View<'_>, project: &ProjectId) -> Result<Option<i64>, Fault>;
    /// Up to `limit` of a project's open to-dos ranked by `epoch` (`ranked` not above it), by
    /// rank, then id, after the place `after` (rank, id), or from the first. Each page seeks
    /// its place by an index.
    fn open_todos_page(&self, view: &Self::View<'_>, project: &ProjectId, after: Option<(i64, &TodoId)>, epoch: i64, limit: u32) -> Result<Vec<Todo>, Fault>;
    /// Up to `limit` of a project's archived to-dos, newest first (by when they were last
    /// written, then id, both descending), before the place `before`, or from the newest.
    fn archived_todos_page(&self, view: &Self::View<'_>, project: &ProjectId, before: Option<(&str, &TodoId)>, limit: u32) -> Result<Vec<Todo>, Fault>;
    /// How many of a project's to-dos are archived.
    fn archived_count(&self, view: &Self::View<'_>, project: &ProjectId) -> Result<i64, Fault>;

    fn insert_hub(&self, unit: &mut Self::Unit<'_>, hub: &Hub) -> Result<(), Fault>;
    /// The row with the highest number. Two rows with that number (two machines that took
    /// the role apart): the one first in id order.
    /// Needs: read in a unit, no other unit adds a row before it commits (the next number).
    fn newest_hub(&self, view: &Self::View<'_>) -> Result<Option<Hub>, Fault>;

    /// Sets this machine's route to `route.machine`.
    fn put_route(&self, unit: &mut Self::Unit<'_>, route: &Route) -> Result<(), Fault>;
    fn route(&self, view: &Self::View<'_>, machine: &MachineId) -> Result<Option<Route>, Fault>;

    /// Calls `f` after every committed change to these records, outside the unit.
    fn watch(&self, f: Box<dyn Fn(ProjectsChanged) + Send + Sync>);
}
