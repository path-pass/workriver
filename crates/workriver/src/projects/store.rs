//! The port of `projects` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. Outside `projects` the port is the bound
//! [`super::ProjectsStore`] and nothing more, and every method takes [`Own`], which only
//! `projects` can make (code.md 4.5 item 2).

use std::time::SystemTime;

use workriver_unit::{Backend, Fault};

use crate::ids::{AgentId, IntentId, MachineId, MessageId, ProjectId, RepositoryId, RulesId, ScheduleId, TodoId};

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
    /// Whose yes a new merge request needs.
    pub merge_yes: MergeYes,
}

/// Whose yes a merge needs in a project: set by the user alone. It decides one thing, whether a
/// new merge request is taken when its line and commit have no merge gate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum MergeYes {
    #[default]
    User,
    None,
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
    /// Set once by the data service, never by W7 or an opening.
    pub(crate) local: bool,
    pub name: String,
    pub state: MachineState,
    pub command_table: Option<String>,
    pub service_start: Option<String>,
    /// Added or cut off at this time on the data service. None while bound.
    pub heard_at: Option<std::time::SystemTime>,
    pub version: Option<String>,
}

impl Machine {
    /// Since when this machine has been cut off, from its record alone: it connected before
    /// and is not bound now. None for one never connected, and for a removed one.
    pub fn cut_off(&self) -> Option<std::time::SystemTime> {
        self.heard_at.filter(|_| self.state == MachineState::Active && self.command_table.is_some())
    }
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

/// Which of a project's three texts of rules: whom workriver gives it to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Audience {
    /// The manager, the teamleads and their ordinary workers.
    Everyone,
    /// The manager and the teamleads: how the work is run.
    Leads,
    Manager,
}

/// What became of one version of a text of rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RulesState {
    /// The manager suggests it, and the user has not answered.
    Proposed,
    InForce,
    /// It was in force.
    Past,
    Declined,
    /// A suggestion another text took the place of before it was answered.
    Outdated,
}

/// A suggestion's author, and the message that carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggested {
    pub agent: AgentId,
    pub message: MessageId,
}

/// One version of one of a project's texts of rules. Only its state changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    pub id: RulesId,
    pub project: ProjectId,
    pub audience: Audience,
    /// From 1, over every row of that text, suggestions too.
    pub no: i64,
    /// Empty when the user took the rules away.
    pub text: String,
    pub state: RulesState,
    /// None: the user wrote it.
    pub suggested: Option<Suggested>,
    /// Since when it is in this state, as the store wrote it (RFC 3339); empty in a row not
    /// written yet.
    pub updated_at: String,
}

/// When a schedule is due: in one of two shapes, which the table holds too.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub enum ScheduleRule {
    /// Each day at `at` (`HH:MM`) in the time zone `zone`, by its IANA name.
    Daily { at: String, zone: String },
    /// Every so many minutes of real time, in half hours from 30 to 1440.
    Every { minutes: i64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum ScheduleState {
    Active,
    Paused,
    Deleted,
    /// The manager suggests it, and the user has not answered.
    Proposed,
    Declined,
    /// A suggestion another took the place of before it was answered.
    Outdated,
}

/// An instruction to a project's manager, which workriver sends when it is due.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub id: ScheduleId,
    pub project: ProjectId,
    /// The instruction.
    pub text: String,
    pub rule: ScheduleRule,
    /// When the rule was put in force or the schedule resumed; None: it never was in force.
    pub counts_from: Option<SystemTime>,
    pub state: ScheduleState,
    /// None: the user made it.
    pub suggested: Option<Suggested>,
    /// When the next run is due: there exactly when `Active`.
    pub next_at: Option<SystemTime>,
    /// The message of the last run.
    pub last: Option<MessageId>,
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
    fn last_command(&self, own: Own, view: &Self::View<'_>, id: &MachineId) -> Result<(i64, Option<String>, Option<String>), Fault>;
    fn record_command(&self, own: Own, unit: &mut Self::Unit<'_>, id: &MachineId, seq: i64, mark: &str, outcome: &str) -> Result<(), Fault>;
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

    fn insert_rules(&self, own: Own, unit: &mut Self::Unit<'_>, rules: &Rules) -> Result<(), Fault>;
    /// Needs: the version in force is ended before another is put in its place, and so is an open
    /// suggestion (a text has one of each at the most).
    fn set_rules_state(&self, own: Own, unit: &mut Self::Unit<'_>, id: &RulesId, state: RulesState) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (the state check).
    fn rules(&self, own: Own, view: &Self::View<'_>, id: &RulesId) -> Result<Option<Rules>, Fault>;
    /// Every project's suggestions not answered, oldest first.
    fn suggestions(&self, own: Own, view: &Self::View<'_>) -> Result<Vec<Rules>, Fault>;
    /// A project's versions in force and open suggestions, of its three texts.
    /// Needs: read in a unit, they cannot change before that unit commits (the number check).
    fn standing_rules(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<Vec<Rules>, Fault>;
    /// The highest number of one text, 0 with none.
    /// Needs: read in a unit, no other unit takes the next before it commits.
    fn last_rules(&self, own: Own, view: &Self::View<'_>, project: &ProjectId, audience: Audience) -> Result<i64, Fault>;

    fn insert_schedule(&self, own: Own, unit: &mut Self::Unit<'_>, schedule: &Schedule) -> Result<(), Fault>;
    /// Writes every field of a schedule that is here but its project and who suggested it.
    fn update_schedule(&self, own: Own, unit: &mut Self::Unit<'_>, schedule: &Schedule) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (the state check).
    fn schedule(&self, own: Own, view: &Self::View<'_>, id: &ScheduleId) -> Result<Option<Schedule>, Fault>;
    /// A project's schedules, active, paused and proposed, by the time they were made, then id.
    /// Needs: read in a unit, no other unit adds one before it commits (how many may wait).
    fn schedules(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<Vec<Schedule>, Fault>;
    /// The active schedules of the open projects, the one due first before the others.
    fn active_schedules(&self, own: Own, view: &Self::View<'_>) -> Result<Vec<Schedule>, Fault>;

    /// Calls `f` after every commit that changed one of these tables, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn() + Send + Sync>);
}
