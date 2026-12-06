//! The port of `agents` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. `agent`, `machine_harness` and `reminder` are each the
//! record of the machine they are about (data.md 2): a unit that writes one is opened for
//! that machine's side. The module is private: outside `agents` the port is the bound
//! [`super::AgentsStore`] and nothing more, and every method takes [`Own`], which only
//! `agents` can make (code.md 4.5 item 2).

use std::time::SystemTime;

use workriver_unit::{Backend, Fault, Side, Where};

use crate::access::Role;
use crate::ids::{AgentId, IntentId, MachineId, ProjectId, TaskId};

/// The witness of a call from inside `agents`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::agents) ());

/// Where an agent is (runtime.md 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentState {
    /// Its row is the launch's claim; nothing has confirmed a process yet.
    Starting,
    Idle,
    Working,
    /// An approval waits.
    Blocked,
    WaitingQuota,
    /// The connection to its sidecar is gone; not known dead.
    Lost,
    /// Known dead; can be recovered.
    Stopped,
    Closed,
}

impl AgentState {
    /// Every state, for a read that wants them all.
    pub const ALL: [AgentState; 8] =
        [AgentState::Starting, AgentState::Idle, AgentState::Working, AgentState::Blocked, AgentState::WaitingQuota, AgentState::Lost, AgentState::Stopped, AgentState::Closed];

    /// A process of it is believed to run.
    pub fn running(self) -> bool {
        matches!(self, AgentState::Idle | AgentState::Working | AgentState::Blocked | AgentState::WaitingQuota)
    }
}

/// Who started an agent, or who closed it (data.md 6.2: an agent id, `human`, `workriver`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum By {
    Human,
    Agent(AgentId),
    Workriver,
}

/// Where a page of agents stands: the key of the last row, when it was made and its id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentAt {
    pub created_at: String,
    pub id: AgentId,
}

/// An agent's row (data.md 6.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub id: AgentId,
    /// The machine it runs on, its `machine_id` (data.md 2): its project's for a manager;
    /// its intent's for a teamlead and a worker. Written with the row, not changed after.
    pub machine: MachineId,
    pub project: ProjectId,
    /// A manager has none.
    pub intent: Option<IntentId>,
    pub role: Role,
    pub name: String,
    /// What it was started with.
    pub harness: String,
    pub model: Option<String>,
    pub dir: String,
    /// What the harness reports it really runs; none when not reported.
    pub runs_model: Option<String>,
    pub runs_version: Option<String>,
    /// The harness's own session id.
    pub session: Option<String>,
    pub generation: u32,
    pub turn: u32,
    pub state: AgentState,
    pub state_since: SystemTime,
    pub quota_until: Option<String>,
    pub started_by: By,
    /// The generation the last close carried out was of, and what it ended and what it left
    /// (JSON): written together when that close is accounted for (S7, or the sweep's
    /// outcome), never at a close's arrival. Who closed it and at which try are the close's
    /// own delivery rows (runtime.md 12.4).
    pub closed_generation: Option<u32>,
    pub close_outcome: Option<String>,
    /// Why the last launch failed, as the harness said it; emptied when a new generation is
    /// claimed (data.md 6.2).
    pub start_error: Option<String>,
    /// A manager's: the project's `start_try` its present generation was claimed at, so that
    /// a failed launch waits for a newer `project start-again` (runtime.md 7). DEVIATION:
    /// data.md 6.2 has no column for "its row keeps the project's start try for that launch".
    pub launch_try: Option<i64>,
    /// The blind review its row was made for (T6a): written when the row is made, never
    /// changed.
    pub blind: Option<TaskId>,
    /// The latest turn of the present generation whose end the row recorded (S6, or S2's
    /// `idle`). `state` says it too while the row is `idle`; this stays when the row becomes
    /// `lost`, so a lost connection does not erase what the row knew of its turn. Emptied with
    /// a new generation (data.md 6.2).
    pub ended_turn: Option<u32>,
}

impl Agent {
    /// The close of this generation is accounted for: its outcome is recorded.
    pub fn accounted(&self) -> bool {
        self.closed_generation == Some(self.generation) && self.close_outcome.is_some()
    }
}

/// A harness's quota as last seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quota {
    Ok,
    Exhausted,
}

/// A harness of a machine (data.md 6.2, `machine_harness`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Harness {
    pub machine: MachineId,
    pub harness: String,
    /// The executable found and its version; none when not installed.
    pub path: Option<String>,
    pub version: Option<String>,
    /// JSON: the models it offers, when it says. For reference only.
    pub models: Option<String>,
    pub seen_at: SystemTime,
    pub passed_version: Option<String>,
    pub check_result: Option<String>,
    pub check_summary: Option<String>,
    pub checked_at: Option<SystemTime>,
    pub quota: Quota,
    pub quota_until: Option<String>,
    pub quota_seen_at: Option<SystemTime>,
}

impl Harness {
    pub fn installed(&self) -> bool {
        self.path.is_some()
    }
}

/// One reminder sent (runtime.md 6): its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reminder {
    /// What it is about: the task for a task's reminder, the idle agent for the others.
    pub subject: String,
    pub kind: String,
    pub stage: u32,
    /// When that idle period began: one reminder of a kind and stage per idle period.
    pub idle_since: SystemTime,
    pub machine: MachineId,
}

/// What changed of `agents`' records, and where (code.md 4.5, "Notices that say where"). A
/// notice may say more than changed, never less.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentsChanged {
    pub agents: bool,
    pub harnesses: bool,
    pub reminders: bool,
    pub places: Where,
}

/// `agents`' port: its reads and writes, in its own terms. Only `agents` names it.
pub trait Port: Backend {
    /// Writes a new agent, its machine as `agent.machine` says.
    fn insert_agent(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &Agent) -> Result<(), Fault>;
    /// Writes an agent's row as it now is; its id, machine, project, intent and role stay.
    fn update_agent(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &Agent) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits (every check of an
    /// agent's state, then write).
    fn agent(&self, own: Own, view: &Self::View<'_>, id: &AgentId) -> Result<Option<Agent>, Fault>;
    /// Every agent of an intent whose row is here, in the order they were made.
    /// Needs: read in a unit, no other unit adds one before it commits (`team finish`).
    fn agents_of(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<Agent>, Fault>;
    /// The agent named `name` in `intent` (or, with none, among the project's managers).
    /// Needs: read in a unit, no other unit takes the name before it commits.
    fn named(&self, own: Own, view: &Self::View<'_>, project: &ProjectId, intent: Option<&IntentId>, name: &str) -> Result<Option<Agent>, Fault>;
    /// The agents of `machine` in one of `states`, in the order they were made. A list says
    /// where to look; each is decided from its row read again in the unit that acts.
    fn in_states(&self, own: Own, view: &Self::View<'_>, machine: &MachineId, states: &[AgentState]) -> Result<Vec<Agent>, Fault>;
    /// The ids of `machine`'s agents whose close is not accounted for, in the order they were
    /// made, read without the rest of their rows: an old row, closed and accounted for, is not
    /// read at all, and each listed row is read on its own by whoever acts on it.
    fn open(&self, own: Own, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<AgentId>, Fault>;
    /// The managers that run on `machine`, whatever their state, in the order they were made.
    fn managers(&self, own: Own, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<Agent>, Fault>;
    /// The manager of `project` that runs on `machine`, if one was ever made there.
    /// Needs: read in a unit, no other unit makes one before it commits.
    fn manager(&self, own: Own, view: &Self::View<'_>, project: &ProjectId, machine: &MachineId) -> Result<Option<Agent>, Fault>;
    /// A page of the live agents (not closed) of a project (`intent` none) or of an intent,
    /// or of the closed ones (`closed`), in the order they were made: after the key `after`
    /// (when made, then id: the whole key, whether its row is still there or not), at most
    /// `limit`, each with its key.
    #[allow(clippy::too_many_arguments)]
    fn page(&self, own: Own, view: &Self::View<'_>, project: &ProjectId, intent: Option<&IntentId>, closed: bool, after: Option<&AgentAt>, limit: u32) -> Result<Vec<(AgentAt, Agent)>, Fault>;

    /// Writes a harness row of `harness.machine` as it now is, made or replaced: the whole row
    /// from what the unit read. Needs: a harness row read in a unit cannot change before that
    /// unit commits (detection, a quota notice and a failed start each read, then write it).
    fn put_harness(&self, own: Own, unit: &mut Self::Unit<'_>, harness: &Harness) -> Result<(), Fault>;
    /// The harness rows of `machine`, by name. Needs: read in a unit, as `put_harness` says.
    fn harnesses(&self, own: Own, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<Harness>, Fault>;

    /// Whether that reminder was sent.
    /// Needs: read in a unit, no other unit sends it before it commits.
    fn reminded(&self, own: Own, view: &Self::View<'_>, reminder: &Reminder) -> Result<bool, Fault>;
    fn put_reminder(&self, own: Own, unit: &mut Self::Unit<'_>, reminder: &Reminder) -> Result<(), Fault>;

    /// The event position of an agent's sidecar on one stream it writes (sidecar.md 3.5): the
    /// generation, the file and the `seq` of the last event row applied to that stream. A
    /// local table (data.md 6.3), one row per (agent, stream): written in the unit of that
    /// stream.
    fn position(&self, own: Own, view: &Self::View<'_>, agent: &AgentId, stream: &Side) -> Result<Option<Position>, Fault>;
    fn put_position(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &AgentId, stream: &Side, position: &Position) -> Result<(), Fault>;
    /// The report of `agent`'s sidecar that its bindings ended on (sidecar.md 3.5), if any.
    fn stuck(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<Option<Stuck>, Fault>;
    fn put_stuck(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &AgentId, stuck: &Stuck) -> Result<(), Fault>;
    /// The streak of `agent`'s bindings ends: its row goes.
    fn drop_stuck(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &AgentId) -> Result<(), Fault>;
    /// The generation of `agent` known dead whose file is not yet read to its end (runtime.md
    /// 12.4, delivery.md 5.2): what the daemon owes it before any new generation. A local row,
    /// one per agent, written in the unit that records the death ([`super::Agents::died`]).
    fn unread(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<Option<u32>, Fault>;
    /// The agents with such a generation on this machine, by agent id after `after`, at most
    /// `limit`.
    fn unread_page(&self, own: Own, view: &Self::View<'_>, after: Option<&AgentId>, limit: u32) -> Result<Vec<(AgentId, u32)>, Fault>;
    /// `agent`'s `generation` is known dead: its file is owed a read to its end, unless that
    /// generation's death was recorded before (a second record owes nothing more).
    fn put_unread(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &AgentId, generation: u32) -> Result<(), Fault>;
    /// `agent`'s `generation`'s file is read to its end (a row of another generation stays
    /// owed).
    fn read_to_end(&self, own: Own, unit: &mut Self::Unit<'_>, agent: &AgentId, generation: u32) -> Result<(), Fault>;
    /// Calls `f` after every committed change to these records, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn(AgentsChanged) + Send + Sync>);
}

/// Where a sidecar's events were applied on one stream: a `seq` is a position in one file of
/// one generation (sidecar.md 3.5). A stream whose position names another generation or
/// another file is at that one's start.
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

/// A report of a sidecar that could not be applied, by its identity (its file, its
/// generation and its `seq`, also when it is an outcome given again), and how many bindings
/// in a row ended on it (sidecar.md 3.5). A local row, `agents`' own, beside the positions; a
/// daemon's start keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stuck {
    pub file: String,
    pub generation: u32,
    pub seq: u64,
    pub bindings: u32,
    pub error: String,
}

impl Stuck {
    /// Bindings in a row that ended on one report before it is passed over.
    pub const BINDINGS: u32 = 3;

    /// Whether it is the report `seq` of `generation` in `file`.
    pub fn is(&self, file: &str, generation: u32, seq: u64) -> bool {
        self.file == file && self.generation == generation && self.seq == seq
    }

    /// Whether the report `seq` of `generation` in `file` is passed over when it comes: it is
    /// the one three bindings in a row ended on. Another file's report at that `seq` is
    /// another report.
    pub fn holds(&self, file: &str, generation: u32, seq: u64) -> bool {
        self.is(file, generation, seq) && self.bindings >= Stuck::BINDINGS
    }
}
