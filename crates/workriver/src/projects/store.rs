//! The port of `projects` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. Every record here but a route is the project's: a unit
//! that writes them is opened for the project's side. A route is local: this machine's
//! side.

use workriver_unit::{Backend, Fault};

use crate::ids::{HubId, IntentId, MachineId, ProjectId, RepositoryId, TodoId};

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
    /// The `start_try` at which the user closed the manager.
    pub manager_closed_try: Option<i64>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodoState {
    Open,
    Done,
}

/// A manager's note of something unfinished in a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    pub id: TodoId,
    pub project: ProjectId,
    pub intent: Option<IntentId>,
    pub text: String,
    pub state: TodoState,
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

/// What changed of `projects`' records. A notice may say more than changed, never less.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProjectsChanged {
    /// Projects, and their per-machine settings.
    pub projects: bool,
    pub repositories: bool,
    pub machines: bool,
    pub todos: bool,
    /// Who the page machine is.
    pub hub: bool,
    pub routes: bool,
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

    fn insert_todo(&self, unit: &mut Self::Unit<'_>, todo: &Todo) -> Result<(), Fault>;
    fn update_todo(&self, unit: &mut Self::Unit<'_>, todo: &Todo) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (the state check).
    fn todo(&self, view: &Self::View<'_>, id: &TodoId) -> Result<Option<Todo>, Fault>;
    /// A project's to-dos in the order they were written, which the writer gives each in its
    /// unit, whatever the clock: at most `limit`, those after the to-do `after` (a to-do of
    /// that project), or from the first.
    /// Needs: to-dos of one project are written one unit after another.
    fn todos(&self, view: &Self::View<'_>, project: &ProjectId, after: Option<&TodoId>, limit: u32) -> Result<Vec<Todo>, Fault>;
    /// A project's open to-dos, in the order they were written.
    fn open_todos(&self, view: &Self::View<'_>, project: &ProjectId) -> Result<Vec<Todo>, Fault>;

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
