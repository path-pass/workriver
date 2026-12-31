//! The port of `agents` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. `agent`, `machine_harness` and `reminder` are each the
//! record of the machine they are about (data.md 2). The module is private: outside `agents`
//! the port is the bound
//! [`super::AgentsStore`] and nothing more, and every method takes [`Own`], which only
//! `agents` can make (code.md 4.5 item 2).

use std::time::SystemTime;

use workriver_unit::{Backend, Fault};

use crate::access::Role;
use crate::ids::{AgentId, IntentId, MachineId, ProjectId, TaskId};

/// The witness of a call from inside `agents`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::agents) ());

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum HarnessError {
    NotAdded,
    CannotRun,
}

/// Where an agent is (runtime.md 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum AgentState {
    /// Its row is the launch's claim; nothing has confirmed a process yet.
    Starting,
    Idle,
    Working,
    /// An approval waits.
    Blocked,
    /// The connection to its sidecar is gone; not known dead.
    Lost,
    /// Known dead; can be recovered.
    Stopped,
    Closed,
}

impl AgentState {
    /// Every state, for a read that wants them all.
    pub const ALL: [AgentState; 7] =
        [AgentState::Starting, AgentState::Idle, AgentState::Working, AgentState::Blocked, AgentState::Lost, AgentState::Stopped, AgentState::Closed];

    /// A process of it is believed to run.
    pub fn running(self) -> bool {
        matches!(self, AgentState::Idle | AgentState::Working | AgentState::Blocked)
    }
}

/// Who started an agent, or who closed it (data.md 6.2: an agent id, `human`, `workriver`);
/// on the wire by `kind`, the user's `user` (wire.md 2 item 5).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum By {
    #[serde(rename = "user")]
    Human,
    Agent {
        #[serde(serialize_with = "crate::ids::text")]
        #[ts(as = "String")]
        agent: AgentId,
    },
    Workriver,
}

/// An agent's row (data.md 6.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub id: AgentId,
    /// The machine it runs on, its `machine_id` (data.md 2), which decides the machine that
    /// starts it: a manager's is its role's, set when its row is made and moved by the user
    /// (W2a); a teamlead's and a worker's is its intent's, a teamlead's written by its claims
    /// (none before its first start, data.md 6.1). Read: a manager and a worker have one, a
    /// teamlead has one exactly when it has a start.
    pub machine: Option<MachineId>,
    pub project: ProjectId,
    /// Its role with what it serves, one fact (data.md 6.1).
    pub scope: RoleScope,
    pub name: String,
    /// What its present start was claimed with; none only for a role's row never started
    /// (data.md 6.1: `generation` 0). Read whole or not at all.
    pub start: Option<Start>,
    /// What the harness reports it really runs; none when not reported.
    pub runs_model: Option<String>,
    pub runs_version: Option<String>,
    /// The harness's own session id.
    pub session: Option<String>,
    pub generation: u32,
    pub turn: u32,
    pub state: AgentState,
    pub state_since: SystemTime,
    /// That its harness cannot be used now (runtime.md 6): why (`quota`, `sign_in`: the
    /// adapter's list) and since when; a fact beside the state, not a state. Set and emptied
    /// by its own sidecar alone (decision 182): `unusable`, `usable`, and a `hello`, which
    /// states what holds.
    pub unusable_reason: Option<String>,
    pub unusable_since: Option<SystemTime>,
    /// The generation the last close carried out was of, and what it ended and what it left
    /// (JSON): written together when that close is accounted for (S7, or the sweep's
    /// outcome), never at a close's arrival. The removal of its machine (W7) writes the
    /// generation alone. Who closed it and at which try are the close's
    /// own delivery rows (runtime.md 12.4).
    pub closed_generation: Option<u32>,
    pub close_outcome: Option<String>,
    /// Why the last launch failed, as the harness said it; emptied when a new generation is
    /// claimed (data.md 6.2).
    pub start_error: Option<String>,
    /// A reason the page can translate independently of the text the CLI reads.
    pub harness_error: Option<HarnessError>,
    /// A manager's: the project's `start_try` its present generation was claimed at, so that
    /// a failed launch waits for a newer `project start-again` (runtime.md 7). DEVIATION:
    /// data.md 6.2 has no column for "its row keeps the project's start try for that launch".
    pub launch_try: Option<i64>,
    /// The blind task its row was made for (T6a): written when the row is made, never
    /// changed.
    pub blind: Option<TaskId>,
    /// The latest turn of the present generation whose end the row recorded (S6, or S2's
    /// `idle`). `state` says it too while the row is `idle`; this stays when the row becomes
    /// `lost`, so a lost connection does not erase what the row knew of its turn. Emptied with
    /// a new generation (data.md 6.2).
    pub ended_turn: Option<u32>,
    /// Since when the harness of the present generation is up: its first report of a state.
    /// Kept when it ends by itself, which X10 then waits after; emptied when the restart of
    /// its machine's service ended it, and with a new generation.
    pub up_since: Option<SystemTime>,
    /// How many starts in a row ended by themselves soon after they were up (a manager's or a
    /// teamlead's: X10). Only X10's claim keeps it.
    pub short_runs: u32,
}

/// What a start of an agent is claimed with, written whole by every claim (runtime.md 12.4):
/// the harness and model it runs, where it works and who started it. The directory is the
/// claiming machine's: a role's is derived there from that machine's data and the project at
/// each claim, never carried from a start on another machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub harness: String,
    pub model: Option<String>,
    /// Empty for a worker whose project directory is resolved at launch.
    pub dir: String,
    pub started_by: By,
}

/// An agent's role with what it serves: a manager its project alone, a teamlead and a worker
/// an intent (data.md 6.1). Read and written as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleScope {
    Manager,
    Teamlead(IntentId),
    Worker(IntentId),
}

impl Agent {
    pub fn role(&self) -> Role {
        match self.scope {
            RoleScope::Manager => Role::Manager,
            RoleScope::Teamlead(_) => Role::Teamlead,
            RoleScope::Worker(_) => Role::Worker,
        }
    }

    /// The intent it serves; a manager serves none.
    pub fn intent(&self) -> Option<&IntentId> {
        match &self.scope {
            RoleScope::Manager => None,
            RoleScope::Teamlead(i) | RoleScope::Worker(i) => Some(i),
        }
    }

    /// The close of this generation is accounted for: by its outcome, or by the removal of its
    /// machine.
    pub fn accounted(&self) -> bool {
        self.closed_generation == Some(self.generation)
    }

    /// Its harness had been up for [`super::STEADY`] when it stopped.
    pub(super) fn was_steady(&self) -> bool {
        self.up_since.and_then(|up| self.state_since.duration_since(up).ok()).is_some_and(|lived| lived >= super::STEADY)
    }

    /// How many times in a row it stopped soon after its start, when X10 starts it no more.
    pub fn not_started_again(&self) -> Option<u32> {
        (self.state == AgentState::Stopped && self.short_runs >= super::MOST_SHORT_RUNS).then_some(self.short_runs)
    }

    /// Closed without a sweep outcome. A manager or a teamlead may already have
    /// moved away from the start: [`super::closed_by_removal`] asks its machine too.
    pub fn machine_removed(&self) -> bool {
        self.accounted() && self.close_outcome.is_none()
    }
}

/// A harness of a machine (data.md 6.2, `machine_harness`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Harness {
    pub machine: MachineId,
    pub harness: String,
    /// Only a registered harness has a path. Removal keeps the last version and checks.
    pub path: Option<String>,
    pub version: Option<String>,
    /// JSON: the models it offers, when it says. For reference only.
    pub models: Option<String>,
    pub seen_at: SystemTime,
    pub passed_version: Option<String>,
    pub check_result: Option<String>,
    pub check_summary: Option<String>,
    pub checked_at: Option<SystemTime>,
    /// When an agent of this machine and harness last reported `unusable` with reason
    /// `quota` (data.md 6.1). That the harness is out of quota now is not stored.
    pub quota_seen_at: Option<SystemTime>,
}

impl Harness {
    pub fn registered(&self) -> bool {
        self.path.is_some()
    }
}

/// A reminder's kind with its stage (runtime.md 6's table): an open task held, to the agent
/// and then to the one above it; a teamlead of a working team, likewise; a worker with no
/// task, once, to its teamlead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReminderKind {
    Task(Stage),
    Lead(Stage),
    Free,
}

/// A reminder's stage: the first, at [`super::FIRST_REMINDER`], the second at
/// [`super::SECOND_REMINDER`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    First,
    Second,
}

/// One reminder sent (runtime.md 6): its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reminder {
    /// What it is about: the task for a task's reminder, the idle agent for the others.
    pub subject: String,
    pub kind: ReminderKind,
    /// When the agent became idle, as it was sent: a fact, compared with nothing.
    pub idle_since: SystemTime,
}

/// `agents`' port: its reads and writes, in its own terms. Only `agents` names it.
pub trait Port: Backend {
    fn move_role(&self, own: Own, unit: &mut Self::Unit<'_>, id: &AgentId, next: u32, old: &MachineId, target: &MachineId) -> Result<(), Fault>;
    fn before_move(&self, own: Own, view: &Self::View<'_>, id: &AgentId, generation: u32) -> Result<Option<MachineId>, Fault>;

    /// Writes a new agent, its machine as `agent.machine` says.
    fn insert_agent(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &Agent) -> Result<(), Fault>;
    /// Writes an agent's row as it now is; its id, project, intent and role stay, and its
    /// machine once it has one.
    fn update_agent(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &Agent) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (every check of an
    /// agent's state, then write).
    fn agent(&self, own: Own, view: &Self::View<'_>, id: &AgentId) -> Result<Option<Agent>, Fault>;
    /// Every agent of an intent whose row is here, in the order they were made.
    /// Needs: read in a unit, no other unit adds one before it commits (`team finish`).
    fn agents_of(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<Agent>, Fault>;
    /// The agents of these ids, those that are here, in no order.
    fn agents_in(&self, own: Own, view: &Self::View<'_>, ids: &[AgentId]) -> Result<Vec<Agent>, Fault>;
    /// The manager rows of these projects.
    fn managers_of(&self, own: Own, view: &Self::View<'_>, projects: &[ProjectId]) -> Result<Vec<Agent>, Fault>;
    /// The teamlead rows of these intents.
    fn teamleads_of(&self, own: Own, view: &Self::View<'_>, intents: &[IntentId]) -> Result<Vec<Agent>, Fault>;
    /// Whether any agent in the intent, even a closed one, holds the name.
    /// Needs: read in a unit, no other unit takes the name before it commits.
    fn name_taken(&self, own: Own, view: &Self::View<'_>, intent: &IntentId, name: &str) -> Result<bool, Fault>;
    /// The agents of `machine` in one of `states`, in the order they were made. A list says
    /// where to look; each is decided from its row read again in the unit that acts.
    fn in_states(&self, own: Own, view: &Self::View<'_>, machine: &MachineId, states: &[AgentState]) -> Result<Vec<Agent>, Fault>;
    /// The agents, of any machine, not closed and whose harness cannot be used now for `reason`,
    /// in the order they were made.
    fn unusable_for(&self, own: Own, view: &Self::View<'_>, reason: &str) -> Result<Vec<Agent>, Fault>;
    /// The ids of `machine`'s agents whose close is not accounted for, in the order they were
    /// made, read without the rest of their rows: an old row, closed and accounted for, is not
    /// read at all, and each listed row is read on its own by whoever acts on it.
    fn open(&self, own: Own, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<AgentId>, Fault>;
    /// The managers that run on `machine`, whatever their state, in the order they were made.
    fn managers(&self, own: Own, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<Agent>, Fault>;
    /// The row of a role (data.md 6.1): the manager of `project` (`intent` none), or the
    /// teamlead of `intent`; one by a unique index, made with the project or the intent.
    fn role(&self, own: Own, view: &Self::View<'_>, project: &ProjectId, intent: Option<&IntentId>) -> Result<Option<Agent>, Fault>;
    /// The live agents (not closed) of a project (`intent` none) or of an intent, or the
    /// closed ones (`closed`), in the order they were made (when made, then id).
    fn agents(&self, own: Own, view: &Self::View<'_>, project: &ProjectId, intent: Option<&IntentId>, closed: bool) -> Result<Vec<Agent>, Fault>;

    /// Writes a harness row of `harness.machine` as it now is, made or replaced: the whole row
    /// from what the unit read. Needs: a harness row read in a unit cannot change before that
    /// unit commits (detection, a quota notice and a failed start each read, then write it).
    fn put_harness(&self, own: Own, unit: &mut Self::Unit<'_>, harness: &Harness) -> Result<(), Fault>;
    /// The harness rows of `machine`, by name. Needs: read in a unit, as `put_harness` says.
    fn harnesses(&self, own: Own, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<Harness>, Fault>;

    /// Whether that reminder stands: it was sent, and nothing new came since.
    /// Needs: read in a unit, no other unit sends it before it commits.
    fn reminded(&self, own: Own, view: &Self::View<'_>, subject: &str, kind: ReminderKind) -> Result<bool, Fault>;
    /// Those of these tasks whose second reminder stands.
    fn escalated(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId]) -> Result<Vec<TaskId>, Fault>;
    /// No reminder of these subjects stands any more.
    fn end_reminders(&self, own: Own, unit: &mut Self::Unit<'_>, subjects: &[String]) -> Result<(), Fault>;
    /// The agents of these machines in one of `states`, by when they were made.
    fn on_machines(&self, own: Own, view: &Self::View<'_>, machines: &[MachineId], states: &[AgentState]) -> Result<Vec<Agent>, Fault>;
    fn put_reminder(&self, own: Own, unit: &mut Self::Unit<'_>, reminder: &Reminder) -> Result<(), Fault>;

    /// The event position of an agent's sidecar (sidecar.md 3.5): the generation, the file
    /// and the `seq` of the last event row applied. Not registered (data.md 6.1), one row per
    /// agent, written with the events it applied. A restart records zero with its
    /// first accepted hello and restart message, before it has applied an event.
    fn position(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<Option<Position>, Fault>;
    fn put_position(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &AgentId, position: &Position) -> Result<(), Fault>;
    /// Calls `f` after every commit that changed one of these tables, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn() + Send + Sync>);
}

/// Where a sidecar's events were applied: a `seq` is a position in one file of one generation
/// (sidecar.md 3.5). A position that names another generation or another file is at that
/// one's start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    pub generation: u32,
    pub file: String,
    pub seq: u64,
}

impl Position {
    /// The `seq` this position gives in `file` of `generation`: 0 when it is of another.
    pub fn in_file(&self, generation: u32, file: &str) -> u64 {
        if self.generation == generation && self.file == file { self.seq } else { 0 }
    }
}
