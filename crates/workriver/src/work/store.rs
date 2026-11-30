//! The port of `work` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. An intent is the project's record: a unit that writes it
//! is opened for the project's side. Everything else here is the team's work, written by
//! the team's machine: a unit that writes it is opened for that machine's side (data.md 2).

use workriver_unit::{Backend, Fault};

use crate::ids::{AgentId, EvidenceId, FindingId, InputId, IntentId, LineId, MachineId, MessageId, NoteId, ProjectId, RepositoryId, TaskId, TeamId};
use crate::projects::Model;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentState {
    Draft,
    Delegated,
    Done,
    Abandoned,
}

/// Who raised an intent's `start_try` last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartBy {
    Human,
    Agent(AgentId),
}

/// The project's half of an intent (data.md 6.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Intent {
    pub id: IntentId,
    pub project: ProjectId,
    /// Its display number in the project.
    pub no: i64,
    pub title: String,
    pub goal: String,
    pub state: IntentState,
    /// Its order within the project.
    pub rank: i64,
    /// The machine it is delegated to; not changed after.
    pub machine: Option<MachineId>,
    /// The delegation note.
    pub brief: Option<String>,
    /// What its teamlead runs.
    pub lead: Model,
    pub supersedes: Option<IntentId>,
    pub split_from: Option<IntentId>,
    /// Raised to start the team again.
    pub start_try: i64,
    pub start_by: Option<StartBy>,
    pub close_note: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamState {
    Starting,
    Working,
    Finished,
    Stopped,
    Failed,
}

/// The execution half of an intent: one per intent per machine (data.md 6.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Team {
    pub id: TeamId,
    pub intent: IntentId,
    /// The machine whose record this is: the one that wrote it.
    pub machine: MachineId,
    pub state: TeamState,
    pub lead: Option<AgentId>,
    /// The intent's `start_try` it last acted on.
    pub tried: i64,
    pub fail_reason: Option<String>,
    /// Set by `team finish` only.
    pub handoff: Option<MessageId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineState {
    Open,
    Closed,
    Dropped,
}

/// A branch in one repository within an intent, and the tasks around it. A line that
/// produces no code names no repository, branch, base or worktree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: LineId,
    pub intent: IntentId,
    pub no: i64,
    pub title: String,
    /// Not changed after the line is made.
    pub repository: Option<RepositoryId>,
    pub branch: Option<String>,
    pub base: Option<String>,
    pub worktree: Option<String>,
    pub state: LineState,
    /// Set by `line close` only.
    pub handoff: Option<MessageId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Implement,
    Review,
    Gate,
    Research,
}

/// A task's state; a gate's are `Todo`, `Waiting`, `Answered`, `Dropped`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Todo,
    Doing,
    Delivered,
    Dropped,
    Waiting,
    Answered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateResult {
    Pass,
    Fail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: TaskId,
    pub intent: IntentId,
    pub no: i64,
    pub line: Option<LineId>,
    pub kind: Kind,
    pub title: String,
    pub text: String,
    pub state: TaskState,
    /// An agent of the same machine; none for a gate.
    pub agent: Option<AgentId>,
    pub blind: bool,
    /// The system message posted when the task was made: its thread is the task's.
    pub thread_root: MessageId,
    /// A review: the task it reviews, and the commit it reviewed (given at delivery).
    pub reviews: Option<TaskId>,
    pub reviewed_sha: Option<String>,
    /// The finding that led to it.
    pub cause: Option<FindingId>,
    /// Copied from its agent at delivery: what it was started with.
    pub asked: Option<Model>,
    /// Copied from its agent at delivery: what the harness reported it ran; none when not
    /// reported.
    pub ran_model: Option<String>,
    /// Set by `task deliver` only.
    pub delivery: Option<MessageId>,
    /// A gate: its result, and the answer that completed it.
    pub result: Option<GateResult>,
    pub answer: Option<InputId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    P1,
    P2,
    P3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindingState {
    Open,
    Accepted,
    Rejected,
    Deferred,
}

/// A problem a review found, delivered with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub id: FindingId,
    /// The review task that found it.
    pub task: TaskId,
    pub no: i64,
    pub level: Level,
    pub text: String,
    pub state: FindingState,
    pub decided_note: Option<String>,
    pub fix_task: Option<TaskId>,
}

/// A check run on a task's work: the command and its result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub id: EvidenceId,
    pub task: TaskId,
    /// Who added it.
    pub by: AgentId,
    pub command: String,
    pub result: String,
}

/// A note on a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: NoteId,
    pub intent: IntentId,
    pub task: Option<TaskId>,
    pub by: AgentId,
    pub text: String,
}

/// What changed of `work`'s records. A notice may say more than changed, never less.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkChanged {
    pub intents: bool,
    pub teams: bool,
    pub lines: bool,
    /// Tasks, their dependencies, evidence, notes and commits.
    pub tasks: bool,
    pub findings: bool,
}

/// Every read of one record that a unit then writes on carries the same need: read in a
/// unit, the record cannot change before that unit commits (the state check).
pub trait WorkStore: Backend {
    fn insert_intent(&self, unit: &mut Self::Unit<'_>, intent: &Intent) -> Result<(), Fault>;
    /// Writes every field of an intent that is here but its project and number.
    fn update_intent(&self, unit: &mut Self::Unit<'_>, intent: &Intent) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn intent(&self, view: &Self::View<'_>, id: &IntentId) -> Result<Option<Intent>, Fault>;
    /// A project's intents, by rank, then number.
    fn intents_of(&self, view: &Self::View<'_>, project: &ProjectId) -> Result<Vec<Intent>, Fault>;
    /// The highest display number of a project's intents.
    /// Needs: serial with every other taker of a number in that project.
    fn last_intent_no(&self, view: &Self::View<'_>, project: &ProjectId) -> Result<Option<i64>, Fault>;
    /// The intents that supersede `intent` or were split from it.
    fn followed_by(&self, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<IntentId>, Fault>;
    /// The intents delegated to `machine` and not ended, in the order they were made.
    fn delegated_to(&self, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<Intent>, Fault>;

    /// Writes a team as `team.machine`'s record: the unit must be opened for that side.
    fn insert_team(&self, unit: &mut Self::Unit<'_>, team: &Team) -> Result<(), Fault>;
    fn update_team(&self, unit: &mut Self::Unit<'_>, team: &Team) -> Result<(), Fault>;
    /// The team of `intent` that `machine` wrote, if one is here.
    /// Needs: read in a unit, it cannot change before that unit commits (the fence).
    fn team(&self, view: &Self::View<'_>, intent: &IntentId, machine: &MachineId) -> Result<Option<Team>, Fault>;
    /// The teams `machine` wrote that are `starting`, `working` or `failed`.
    fn live_teams(&self, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<Team>, Fault>;

    fn insert_line(&self, unit: &mut Self::Unit<'_>, line: &Line) -> Result<(), Fault>;
    /// Writes the fields of a line that change: its title, branch, base, worktree, state and
    /// handoff. Its intent, number and repository stay.
    fn update_line(&self, unit: &mut Self::Unit<'_>, line: &Line) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn line(&self, view: &Self::View<'_>, id: &LineId) -> Result<Option<Line>, Fault>;
    /// An intent's lines, by number.
    /// Needs: read in a unit, no other unit adds or reopens one before it commits (`team
    /// finish`).
    fn lines_of(&self, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<Line>, Fault>;
    /// Needs: serial with every other taker of a number in that intent.
    fn last_line_no(&self, view: &Self::View<'_>, intent: &IntentId) -> Result<Option<i64>, Fault>;
    /// Whether a line in `repository` is open, of any machine whose rows are here.
    /// Needs: read in a unit, no line of this machine opens before it commits.
    fn open_line_in(&self, view: &Self::View<'_>, repository: &RepositoryId) -> Result<bool, Fault>;

    fn insert_task(&self, unit: &mut Self::Unit<'_>, task: &Task) -> Result<(), Fault>;
    /// Writes every field of a task that is here but its intent, number, kind and thread.
    fn update_task(&self, unit: &mut Self::Unit<'_>, task: &Task) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn task(&self, view: &Self::View<'_>, id: &TaskId) -> Result<Option<Task>, Fault>;
    /// An intent's tasks, by number.
    /// Needs: read in a unit, no other unit adds or reopens one before it commits (`team
    /// finish`).
    fn tasks_of(&self, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<Task>, Fault>;
    /// Needs: serial with every other taker of a number in that intent.
    fn last_task_no(&self, view: &Self::View<'_>, intent: &IntentId) -> Result<Option<i64>, Fault>;
    /// The blind tasks `agent` holds that are not delivered or dropped.
    /// Needs: read in a unit, no other unit gives it one before that unit commits (at most
    /// one).
    fn blind_held(&self, view: &Self::View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault>;
    /// Records that `task` comes after `after`.
    fn put_dep(&self, unit: &mut Self::Unit<'_>, task: &TaskId, after: &TaskId) -> Result<(), Fault>;
    /// The tasks `task` comes after.
    /// Needs: read in a unit, none of them changes state before it commits (a gate waits).
    fn deps_of(&self, view: &Self::View<'_>, task: &TaskId) -> Result<Vec<TaskId>, Fault>;

    fn insert_finding(&self, unit: &mut Self::Unit<'_>, finding: &Finding) -> Result<(), Fault>;
    /// Writes a finding's state, decided note and fix task.
    fn update_finding(&self, unit: &mut Self::Unit<'_>, finding: &Finding) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn finding(&self, view: &Self::View<'_>, id: &FindingId) -> Result<Option<Finding>, Fault>;
    /// A review task's findings, by number.
    fn findings_of(&self, view: &Self::View<'_>, task: &TaskId) -> Result<Vec<Finding>, Fault>;

    fn insert_evidence(&self, unit: &mut Self::Unit<'_>, evidence: &Evidence) -> Result<(), Fault>;
    /// A task's evidence, in the order it was added.
    fn evidence_of(&self, view: &Self::View<'_>, task: &TaskId) -> Result<Vec<Evidence>, Fault>;

    fn insert_note(&self, unit: &mut Self::Unit<'_>, note: &Note) -> Result<(), Fault>;
    /// A task's notes, in the order they were added.
    fn notes_of(&self, view: &Self::View<'_>, task: &TaskId) -> Result<Vec<Note>, Fault>;

    /// Calls `f` after every committed change to these records, outside the unit.
    fn watch(&self, f: Box<dyn Fn(WorkChanged) + Send + Sync>);
}
