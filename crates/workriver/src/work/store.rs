//! The port of `work` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. The module is private: outside `work` the port is the bound
//! [`super::WorkStore`] and nothing more, and every method takes [`Own`], which only `work`
//! can make, so not even generic code holding that bound can call one (code.md 4.5 item 2). An intent is the project's record: a unit that writes it
//! is opened for the project's side. Everything else here is the team's work, written by
//! the team's machine: a unit that writes it is opened for that machine's side (data.md 2).

use workriver_unit::{Backend, Fault, Where};

use crate::ids::{AgentId, EvidenceId, FindingId, InputId, IntentId, LineId, MachineId, MessageId, NoteId, ProjectId, RepositoryId, TaskId, TeamId};

/// The witness of a call from inside `work`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::work) ());
use crate::projects::{Model, Size};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentState {
    Draft,
    Delegated,
    Done,
    Abandoned,
}

/// R4 lists one attempt per display number. Merge requests can belong to any attempt.
pub enum IntentList<'a> {
    Current(&'a ProjectId),
    All(&'a ProjectId),
    /// The current attempts in these states only (the page's sidebar and its ended list,
    /// page.md 14.1).
    CurrentIn(&'a ProjectId, Phase),
}

/// Which intents a list holds by their state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Draft or delegated.
    UnderWay,
    /// Done or abandoned.
    Ended,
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
    /// `S`, `M` or `L`: its to-do's, or set on it (decision 130); shown, read by no rule.
    pub size: Option<Size>,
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
    /// The highest `start_try` the user asked for; 0 when the user asked for none. A start
    /// by the manager that follows does not hide it (README 5.2: a teamlead the user closed
    /// starts again only on a newer start by the user).
    pub human_try: i64,
    /// One above the highest `ranked` of every intent here, taken when it is made and again
    /// each time its rank changes: a reading in rank order leaves out an intent whose number
    /// is above the highest there was when the reading began, since its place may have moved
    /// (`Page` 4).
    pub ranked: i64,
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
    /// Its intent's machine (data.md 2): read from the intent, never written with the team.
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

/// What changed of `work`'s records, and where (code.md 4.5, "Notices that say where"): an
/// intent in its project; a team, a line, a task and what hangs on a task in the project and
/// the intent. A notice may say more than changed, never less.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkChanged {
    pub intents: bool,
    pub teams: bool,
    pub lines: bool,
    /// Tasks, their dependencies, evidence and notes.
    pub tasks: bool,
    pub findings: bool,
    pub places: Where,
}

/// `work`'s port: its reads and writes, in its own terms. Only `work` names it.
///
/// Every read of one record that a unit then writes on carries the same need: read in a
/// unit, the record cannot change before that unit commits (the state check).
pub trait Port: Backend {
    fn insert_intent(&self, own: Own, unit: &mut Self::Unit<'_>, intent: &Intent) -> Result<(), Fault>;
    /// Writes every field of an intent that is here but its project and number.
    fn update_intent(&self, own: Own, unit: &mut Self::Unit<'_>, intent: &Intent) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn intent(&self, own: Own, view: &Self::View<'_>, id: &IntentId) -> Result<Option<Intent>, Fault>;
    /// A page of a project's intents by rank, then number, then id, of those whose `ranked`
    /// is not above `epoch`: after the place `after` (rank, number, id) in that order, from
    /// the first when none; at most `limit`.
    fn intents_page(&self, own: Own, view: &Self::View<'_>, list: IntentList<'_>, after: Option<(i64, i64, &IntentId)>, epoch: i64, limit: u32) -> Result<Vec<Intent>, Fault>;
    /// The highest `ranked` of every intent here.
    /// Needs: serial with every other taker of a number (the project's side writes alone).
    fn last_ranked(&self, own: Own, view: &Self::View<'_>) -> Result<Option<i64>, Fault>;
    /// The highest display number of a project's intents.
    /// Needs: serial with every other taker of a number in that project.
    fn last_intent_no(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<Option<i64>, Fault>;
    /// The intents that supersede `intent` or were split from it.
    fn followed_by(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<IntentId>, Fault>;
    /// The intents delegated to `machine` and not ended, in the order they were made.
    fn delegated_to(&self, own: Own, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<Intent>, Fault>;

    /// Writes a team. Its machine is its intent's and is not written.
    fn insert_team(&self, own: Own, unit: &mut Self::Unit<'_>, team: &Team) -> Result<(), Fault>;
    fn update_team(&self, own: Own, unit: &mut Self::Unit<'_>, team: &Team) -> Result<(), Fault>;
    /// The team of `intent`, if one is here and `intent` is delegated to `machine`.
    /// Needs: read in a unit, it cannot change before that unit commits (the fence).
    fn team(&self, own: Own, view: &Self::View<'_>, intent: &IntentId, machine: &MachineId) -> Result<Option<Team>, Fault>;
    /// The teams of the intents delegated to `machine` that are in one of `states`, in the
    /// order they were made.
    fn teams_in(&self, own: Own, view: &Self::View<'_>, machine: &MachineId, states: &[TeamState]) -> Result<Vec<Team>, Fault>;

    fn insert_line(&self, own: Own, unit: &mut Self::Unit<'_>, line: &Line) -> Result<(), Fault>;
    /// Writes the fields of a line that change: its title, branch, base, worktree, state and
    /// handoff. Its intent, number and repository stay.
    fn update_line(&self, own: Own, unit: &mut Self::Unit<'_>, line: &Line) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn line(&self, own: Own, view: &Self::View<'_>, id: &LineId) -> Result<Option<Line>, Fault>;
    /// A page of an intent's lines by number, then id: after the place `after`, at most
    /// `limit`.
    fn lines_page(&self, own: Own, view: &Self::View<'_>, intent: &IntentId, after: Option<(i64, &LineId)>, limit: u32) -> Result<Vec<Line>, Fault>;
    /// Which of `lines` are here.
    fn lines_here(&self, own: Own, view: &Self::View<'_>, lines: &[LineId]) -> Result<Vec<LineId>, Fault>;
    /// The first open line of an intent, by number, if one.
    /// Needs: read in a unit, no other unit adds or reopens one before it commits (`team
    /// finish`).
    fn open_line(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Option<Line>, Fault>;
    /// Needs: serial with every other taker of a number in that intent.
    fn last_line_no(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Option<i64>, Fault>;
    /// Whether a line in `repository` is open, of any machine whose rows are here.
    /// Needs: read in a unit, no line of this machine opens before it commits.
    fn open_line_in(&self, own: Own, view: &Self::View<'_>, repository: &RepositoryId) -> Result<bool, Fault>;
    fn insert_task(&self, own: Own, unit: &mut Self::Unit<'_>, task: &Task) -> Result<(), Fault>;
    /// Writes every field of a task that is here but its intent, number, kind, blindness and
    /// thread.
    fn update_task(&self, own: Own, unit: &mut Self::Unit<'_>, task: &Task) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn task(&self, own: Own, view: &Self::View<'_>, id: &TaskId) -> Result<Option<Task>, Fault>;
    /// A page of an intent's tasks by number, then id: after the place `after` (from the
    /// first when none), at most `limit`.
    fn tasks_page(&self, own: Own, view: &Self::View<'_>, intent: &IntentId, after: Option<(i64, &TaskId)>, limit: u32) -> Result<Vec<Task>, Fault>;
    /// The first task of an intent, by number, that is not delivered, dropped or answered.
    /// Needs: read in a unit, no other unit adds or reopens one before it commits (`team
    /// finish`).
    fn unsettled_task(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Option<Task>, Fault>;
    /// The `todo` gates of an intent, by number.
    fn todo_gates(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<TaskId>, Fault>;
    /// The delivered reviews of each (line, commit) pair: the reviews of those commits alone.
    fn reviews_of(&self, own: Own, view: &Self::View<'_>, commits: &[(LineId, String)]) -> Result<Vec<Task>, Fault>;
    /// A page of a line's implementation tasks by number, then id: after the place `after`,
    /// at most `limit`.
    fn implementations_page(&self, own: Own, view: &Self::View<'_>, line: &LineId, after: Option<(i64, &TaskId)>, limit: u32) -> Result<Vec<Task>, Fault>;
    /// Needs: serial with every other taker of a number in that intent.
    fn last_task_no(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Option<i64>, Fault>;
    /// The tasks `agent` holds that are `doing`, by id.
    fn doing_of(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault>;
    /// The tasks `agent` holds that are `todo` or `doing`, by id.
    fn held_by(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault>;
    /// Records that `task` comes after `after`.
    fn put_dep(&self, own: Own, unit: &mut Self::Unit<'_>, task: &TaskId, after: &TaskId) -> Result<(), Fault>;
    /// What each of `tasks` comes after, with that task's state when it is here: (task,
    /// after, its state).
    /// Needs: read in a unit, none of them changes state before it commits (a gate waits).
    fn deps_of(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, TaskId, Option<TaskState>)>, Fault>;

    fn insert_finding(&self, own: Own, unit: &mut Self::Unit<'_>, finding: &Finding) -> Result<(), Fault>;
    /// Writes a finding's state, decided note and fix task.
    fn update_finding(&self, own: Own, unit: &mut Self::Unit<'_>, finding: &Finding) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn finding(&self, own: Own, view: &Self::View<'_>, id: &FindingId) -> Result<Option<Finding>, Fault>;
    /// The findings of `tasks`, at most `each` per task, each task's by number.
    fn findings_of(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId], each: u32) -> Result<Vec<Finding>, Fault>;
    /// A page of one task's findings by number, then id: after the place `after`, at most
    /// `limit`.
    fn findings_page(&self, own: Own, view: &Self::View<'_>, task: &TaskId, after: Option<(i64, &FindingId)>, limit: u32) -> Result<Vec<Finding>, Fault>;
    /// The findings of each of `lines`' reviews, counted by state and by whether a delivered
    /// task has the finding as its cause: (line, state, handled, how many).
    fn finding_counts(&self, own: Own, view: &Self::View<'_>, lines: &[LineId]) -> Result<Vec<(LineId, FindingState, bool, i64)>, Fault>;

    fn insert_evidence(&self, own: Own, unit: &mut Self::Unit<'_>, evidence: &Evidence) -> Result<(), Fault>;
    /// The evidence of `tasks` (added by `by` alone when it is set), at most `each` per
    /// task, each task's in the order added (by id: ids sort as they were made).
    fn evidence_of(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId], by: Option<&AgentId>, each: u32) -> Result<Vec<Evidence>, Fault>;
    /// A page of one task's evidence in the order added, by id (added by `by` alone when it
    /// is set): after the id `after`, at most `limit`.
    fn evidence_page(&self, own: Own, view: &Self::View<'_>, task: &TaskId, by: Option<&AgentId>, after: Option<&EvidenceId>, limit: u32) -> Result<Vec<Evidence>, Fault>;

    fn insert_note(&self, own: Own, unit: &mut Self::Unit<'_>, note: &Note) -> Result<(), Fault>;
    /// The notes of `tasks`, at most `each` per task, each task's in the order added (by id).
    fn notes_of(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId], each: u32) -> Result<Vec<Note>, Fault>;
    /// A page of one task's notes in the order added, by id: after the id `after`, at most
    /// `limit`.
    fn notes_page(&self, own: Own, view: &Self::View<'_>, task: &TaskId, after: Option<&NoteId>, limit: u32) -> Result<Vec<Note>, Fault>;
    /// Whether the evidence `id` is one of `task`'s: a position's anchor is still in its list.
    fn evidence_in(&self, own: Own, view: &Self::View<'_>, task: &TaskId, id: &EvidenceId) -> Result<bool, Fault>;
    /// Whether the note `id` is one of `task`'s: a position's anchor is still in its list.
    fn note_in(&self, own: Own, view: &Self::View<'_>, task: &TaskId, id: &NoteId) -> Result<bool, Fault>;

    /// Calls `f` after every committed change to these records, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn(WorkChanged) + Send + Sync>);
}
