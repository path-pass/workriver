//! The port of `projects` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. Outside `projects` the port is the bound
//! [`super::ProjectsStore`] and nothing more, and every method takes [`Own`], which only
//! `projects` can make (code.md 4.5 item 2).

use workriver_unit::{Backend, Fault};

use crate::ids::{AgentId, IntentId, MachineId, ProjectId, RepositoryId, TodoId};

/// The witness of a call from inside `projects`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::projects) ());

/// What an agent runs: a harness, and a model when one is named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub harness: String,
    pub model: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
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
    pub added_by: AddedBy,
    pub state: TodoState,
    /// The intent it became, set with `started`.
    pub intent: Option<IntentId>,
    /// When it was made and last written, as the store wrote them (RFC 3339); empty in a row
    /// not written yet.
    pub created_at: String,
    pub updated_at: String,
}

pub trait Port: Backend {
    fn insert_project(&self, own: Own, unit: &mut Self::Unit<'_>, project: &Project) -> Result<(), Fault>;
    /// Writes every field of a project that is here.
    fn update_project(&self, own: Own, unit: &mut Self::Unit<'_>, project: &Project) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (the state check).
    fn project(&self, own: Own, view: &Self::View<'_>, id: &ProjectId) -> Result<Option<Project>, Fault>;
    /// The open projects, by the time they were made, then id.
    fn open_projects(&self, own: Own, view: &Self::View<'_>) -> Result<Vec<Project>, Fault>;

    fn insert_repository(&self, own: Own, unit: &mut Self::Unit<'_>, repository: &Repository) -> Result<(), Fault>;
    /// Writes the source and state of a repository that is here; its name and project stay.
    fn update_repository(&self, own: Own, unit: &mut Self::Unit<'_>, repository: &Repository) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (the state check).
    fn repository(&self, own: Own, view: &Self::View<'_>, id: &RepositoryId) -> Result<Option<Repository>, Fault>;
    /// A project's repositories, removed ones included, by the time they were made, then id.
    /// Needs: read in a unit, no other unit adds one before it commits (a name is free).
    fn repositories(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<Vec<Repository>, Fault>;

    fn insert_machine(&self, own: Own, unit: &mut Self::Unit<'_>, machine: &Machine) -> Result<(), Fault>;
    fn update_machine(&self, own: Own, unit: &mut Self::Unit<'_>, machine: &Machine) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (the state check).
    fn machine(&self, own: Own, view: &Self::View<'_>, id: &MachineId) -> Result<Option<Machine>, Fault>;
    /// Every machine, removed ones included, by name, then id: no order of registration is
    /// promised (a machine's id is its own, not one the writer makes).
    fn machines(&self, own: Own, view: &Self::View<'_>) -> Result<Vec<Machine>, Fault>;

    /// Writes a new to-do; its times are the store's.
    fn insert_todo(&self, own: Own, unit: &mut Self::Unit<'_>, todo: &Todo) -> Result<(), Fault>;
    /// Writes every field of a to-do that is here but its project, who added it and when.
    fn update_todo(&self, own: Own, unit: &mut Self::Unit<'_>, todo: &Todo) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (the state check).
    fn todo(&self, own: Own, view: &Self::View<'_>, id: &TodoId) -> Result<Option<Todo>, Fault>;
    /// The highest rank of a project's open to-dos, if one is open.
    /// Needs: read in a unit, no other unit ranks one before it commits (the end of the order).
    fn last_open_rank(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<Option<i64>, Fault>;
    /// A project's open to-dos by rank, then id.
    fn open_todos(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<Vec<Todo>, Fault>;
    /// A project's archived to-dos, newest first (by when they were last written, then id,
    /// both descending).
    fn archived_todos(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<Vec<Todo>, Fault>;
    /// How many of a project's to-dos are archived.
    fn archived_count(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<i64, Fault>;

    /// Calls `f` after every commit that changed one of these tables, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn() + Send + Sync>);
}

#[cfg(test)]
mod tests {
    use crate::store::projects::{V1, v1};
    use crate::store::{Schema, Sqlite, Version};
    use workriver_unit::{Backend, MachineId};

    use super::*;
    use crate::ids::Fresh;

    const O: Own = Own(());

    fn store(dir: &std::path::Path) -> Sqlite {
        let schema = Schema::new(vec![Version { tables: V1.to_vec(), step: v1 }]).unwrap();
        Sqlite::open(&dir.join("db.sqlite"), &schema).unwrap()
    }

    /// services.md 11.3 step 1: a project's machine is its `machine_id`, written as given.
    #[test]
    fn a_projects_machine_is_its_column() {
        let dir = tempfile::TempDir::new().unwrap();
        let b = store(dir.path());
        let other = MachineId::parse("0193a000-0000-7000-8000-00000000000b").unwrap();
        let p = Project {
            id: ProjectId::new(),
            title: "p".into(),
            state: ProjectState::Open,
            manager: Model { harness: "claude".into(), model: None },
            lead: Model { harness: "claude".into(), model: None },
            start_try: 0,
            machine: other.clone(),
        };
        b.write(|u| b.insert_project(O, u, &p)).unwrap();
        b.write(|u| b.update_project(O, u, &Project { title: "q".into(), ..p.clone() })).unwrap();
        let read = b.read(|v| b.project(O, v, &p.id)).unwrap().unwrap();
        assert_eq!((read.machine, read.title.as_str()), (other, "q"));
    }
}
