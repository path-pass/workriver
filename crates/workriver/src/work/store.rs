//! The port of `work` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. The module is private: outside `work` the port is the bound
//! [`super::WorkStore`] and nothing more, and every method takes [`Own`], which only `work`
//! can make, so not even generic code holding that bound can call one (code.md 4.5 item 2).
//! An intent is the project's record. Everything else here is the team's work, written by
//! the team's machine (data.md 2).

use std::collections::HashMap;
use std::time::SystemTime;

use workriver_unit::{Backend, Fault};

use super::options::GateOption;
use crate::ids::{AgentId, EvidenceId, FindingId, InputId, IntentId, LineId, MachineId, MessageId, NoteId, ProjectId, RepositoryId, TaskId, TeamId};

/// The witness of a call from inside `work`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::work) ());
use crate::projects::{Model, Size};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum IntentState {
    Draft,
    Delegated,
    Done,
    Abandoned,
}

impl IntentState {
    /// The phase an intent in this state is in.
    pub fn phase(self) -> Phase {
        match self {
            IntentState::Draft | IntentState::Delegated => Phase::UnderWay,
            IntentState::Done | IntentState::Abandoned => Phase::Ended,
        }
    }
}

/// Which intents a list holds by their state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Draft or delegated.
    UnderWay,
    /// Done or abandoned.
    Ended,
}

/// Who did it: the user, or an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum By {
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
    /// The machine it is delegated to; changed after only by W13, for an intent whose team has
    /// finished.
    pub machine: Option<MachineId>,
    /// The delegation note.
    pub brief: Option<String>,
    /// What its teamlead runs.
    pub lead: Model,
    pub supersedes: Option<IntentId>,
    pub split_from: Option<IntentId>,
    /// Raised to start the team again.
    pub start_try: i64,
    pub start_by: Option<By>,
    pub close_note: Option<String>,
    /// Who decides its findings.
    pub findings: Decider,
}

/// Who decides an intent's findings: set by the user alone. The user may decide any all the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Decider {
    #[default]
    Teamlead,
    User,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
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
    /// The intent's `start_try` it last acted on.
    pub tried: i64,
    pub fail_reason: Option<String>,
    /// Set by `team finish` only.
    pub handoff: Option<MessageId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum LineState {
    Open,
    Closed,
    Dropped,
}

/// Who ended a line, when, and why; a closed one's why is its handoff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    pub by: By,
    pub at: String,
    pub why: Option<String>,
}

/// Where an open line stands, worked out as it is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Standing {
    /// No task yet, or one to do or under way.
    Working,
    /// A gate waits, or a finding is open, or accepted with no task for it.
    Waiting,
    /// Everything on it is delivered and decided, but no review of a commit is among it. A spike's line
    /// is never this: it is not to be merged.
    Unreviewed,
    /// Everything on it is delivered and decided.
    Ready,
}

/// A branch in one repository within an intent, and the tasks around it. Whether it has code is
/// seen from its branch's commits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: LineId,
    pub intent: IntentId,
    pub no: i64,
    pub title: String,
    /// Not changed after the line is made.
    pub repository: RepositoryId,
    pub branch: String,
    pub base: String,
    pub worktree: Option<String>,
    pub state: LineState,
    /// Set by `line close` only.
    pub handoff: Option<MessageId>,
    /// One or two sentences on what it is for.
    pub purpose: Option<String>,
    /// None while it is open.
    pub ended: Option<Ended>,
}

/// A line whose code is copied to the data service (machines.md 5.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    pub line: Line,
    /// When its close or drop was recorded; none while it is open.
    pub ended_at: Option<SystemTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename = "TaskKind", export_to = "wire.ts")]
pub enum Kind {
    Implement,
    Review,
    Tests,
    Gate,
    Design,
    Research,
}

/// A task's state; a gate's are `Todo`, `Waiting`, `Answered`, `Dropped`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum TaskState {
    Todo,
    Doing,
    Delivered,
    Dropped,
    Waiting,
    Answered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum GateResult {
    Done,
    Problem,
    /// An option picked, of a gate that offers some: an answer, not a go.
    Answered,
}

/// The user's answer to a gate as given (inputs.md 2.2): done, with a note or none; a problem
/// says what it is; or the option picked, with its note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Done(Option<String>),
    Problem(String),
    Answered { option: String, note: Option<String> },
}

impl Verdict {
    pub fn result(&self) -> GateResult {
        match self {
            Verdict::Done(_) => GateResult::Done,
            Verdict::Problem(_) => GateResult::Problem,
            Verdict::Answered { .. } => GateResult::Answered,
        }
    }

    /// What the user wrote with it.
    pub fn note(&self) -> Option<&str> {
        match self {
            Verdict::Done(note) | Verdict::Answered { note, .. } => note.as_deref(),
            Verdict::Problem(what) => Some(what),
        }
    }

    /// The option picked.
    pub fn picked(&self) -> Option<&str> {
        match self {
            Verdict::Answered { option, .. } => Some(option),
            Verdict::Done(_) | Verdict::Problem(_) => None,
        }
    }
}

/// Why a gate answer is not accepted (inputs.md 1.2): what the gate's rows say in the unit
/// that writes the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename = "ReceiptCode", export_to = "wire.ts")]
pub enum GateRefusal {
    NoTarget,
    IntentAbandoned,
    AlreadyAnswered,
    NotWaiting,
}

impl GateRefusal {
    pub const ALL: [GateRefusal; 4] = [GateRefusal::NoTarget, GateRefusal::IntentAbandoned, GateRefusal::AlreadyAnswered, GateRefusal::NotWaiting];

    pub fn code(self) -> &'static str {
        match self {
            GateRefusal::NoTarget => "no_target",
            GateRefusal::IntentAbandoned => "intent_abandoned",
            GateRefusal::AlreadyAnswered => "already_answered",
            GateRefusal::NotWaiting => "not_waiting",
        }
    }
}

/// When a task was made, started and first delivered: the store's own clock, written with the
/// state and only read here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Times {
    pub made: String,
    pub started: Option<String>,
    pub delivered: Option<String>,
}

/// The checks recorded when a task was delivered, by what came of them, the delivery's
/// findings, by level, and the gates put before the task that were not over. What is recorded later changes none of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
pub struct Counted {
    pub passed: u32,
    pub failed: u32,
    pub not_said: u32,
    pub p1: u32,
    pub p2: u32,
    pub p3: u32,
    /// Told to the teamlead with the delivery, and shown nowhere else.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub gates: Vec<String>,
}

/// A task that is no longer needed: who said so, when, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dropped {
    pub by: By,
    pub at: String,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: TaskId,
    pub intent: IntentId,
    pub no: i64,
    pub line: LineId,
    pub kind: Kind,
    /// A review's or a gate's own kind, by its name ([`Kind::subkinds`]).
    pub subkind: Option<String>,
    pub title: String,
    pub text: String,
    pub state: TaskState,
    /// Who made it; none when its reader is not told.
    pub made_by: Option<By>,
    pub dropped: Option<Dropped>,
    pub times: Times,
    /// An agent of the same machine; none for a gate.
    pub agent: Option<AgentId>,
    pub blind: bool,
    /// The system message posted when the task was made: its thread is the task's.
    pub thread_root: MessageId,
    /// A review: the task it reviews, and the commit it reviewed (given at delivery).
    pub reviews: Option<TaskId>,
    pub reviewed_sha: Option<String>,
    /// A `decide` gate that asks which: what the user picks from; empty: none.
    pub options: Vec<GateOption>,
    /// A gate put before a task under way or to do: that task. Written with the row, never changed;
    /// none for any other.
    pub blocks: Option<TaskId>,
    /// The finding that led to it.
    pub causes: Vec<FindingId>,
    /// Copied from its agent at delivery: what it was started with.
    pub asked: Option<Model>,
    /// Copied from its agent at delivery: what the harness reported it ran; none when not
    /// reported.
    pub ran_model: Option<String>,
    /// Set by `task deliver` only.
    pub delivery: Option<MessageId>,
    /// What the delivery counted, written with it; none when its reader is not told.
    pub counted: Option<Counted>,
    /// A gate: its result, and the answer that completed it.
    pub result: Option<GateResult>,
    /// The option the answer picked.
    pub picked: Option<String>,
    pub answer: Option<InputId>,
    /// A gate: the message that shows it waiting to the user (its card, page.md 8.2), kept in
    /// the unit that makes it wait.
    pub card: Option<MessageId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS, Hash)]
#[serde(rename_all = "snake_case")]
#[ts(rename = "FindingLevel", export_to = "wire.ts")]
pub enum Level {
    P1,
    P2,
    P3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum FindingState {
    Open,
    Accepted,
    Rejected,
    Deferred,
    /// To be fixed in the way its decision's note gives.
    Revised,
    /// Put off, and picked by the user to be done now.
    Scheduled,
    /// Scheduled, and a task it caused was delivered.
    Done,
    /// Put off, and given up by the user: its note is why.
    Dropped,
}

impl FindingState {
    /// Whether a task may be made for a finding of this state.
    pub fn leads_to_work(self) -> bool {
        matches!(self, FindingState::Accepted | FindingState::Revised | FindingState::Scheduled)
    }
}

/// What its reviewer suggests be decided of a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Suggested {
    Accept,
    Reject,
    Defer,
}

/// A reviewer's suggestion, with one sentence of why. Who decides does so all the same.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub struct Suggestion {
    pub decision: Suggested,
    pub reason: String,
}

/// A finding's number in an outside tracker: only kept and shown.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub struct External {
    pub system: String,
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url: Option<String>,
}

/// A problem a review found, delivered with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub id: FindingId,
    /// The review task that found it.
    pub task: TaskId,
    pub no: i64,
    pub level: Level,
    /// Its place within its level, in the order of `no`: counted in the read, no column.
    pub place: i64,
    /// The problem.
    pub text: String,
    /// What happens if it is left.
    pub impact: String,
    /// File paths that show it, each with a line if there is one: text, never opened here.
    pub places: Vec<String>,
    pub suggestion: Option<Suggestion>,
    pub external: Option<External>,
    pub state: FindingState,
    pub decided_note: Option<String>,
    /// Whose the decision is, and when; none while it is open.
    pub decided_by: Option<By>,
    pub decided_at: Option<String>,
    /// What it was before the user changed it.
    pub decided_before: Option<FindingState>,
}

impl Finding {
    /// What people call it: its level and its place within it, `P2-1`. Findings are numbered as
    /// they come, so it never changes.
    pub fn name(&self) -> String {
        format!("{:?}-{}", self.level, self.place)
    }
}

/// What came of a check, by the word of the agent that ran it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Outcome {
    Passed,
    Failed,
}

/// A version of a document an intent's work handed in, `d1 v1`: a delivery, or the user's answer
/// to a gate (`gate`). `id`: the message that has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub id: MessageId,
    pub intent: IntentId,
    pub doc: i64,
    pub version: i64,
    pub title: String,
    pub task: TaskId,
    pub task_no: i64,
    pub gate: bool,
    /// The version of the same document it was made from; none: it is a new document.
    pub base: Option<Base>,
}

/// The version of its document an output was made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    pub id: MessageId,
    pub version: i64,
    pub title: String,
}

/// What a task is given a version for: to work from, as what it reviews, or to make its next version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Use {
    Input,
    Review,
    Revise,
}

/// A check run on a task's work: the command, what came of it and its result in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    pub id: EvidenceId,
    pub task: TaskId,
    /// Who added it.
    pub by: AgentId,
    pub command: String,
    pub result: String,
    /// None of a command line that did not say it.
    pub outcome: Option<Outcome>,
}

/// A note on a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: NoteId,
    pub intent: IntentId,
    pub task: Option<TaskId>,
    /// The finding of that task it was added to; none when it is the task's.
    pub finding: Option<FindingId>,
    pub by: By,
    pub text: String,
    /// When it was added.
    pub at: String,
}

/// A gate that waits for the user (page.md 7.2), and since when: its row's last change, which
/// for a waiting gate is its becoming `waiting` unless its title or text were edited after.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingGate {
    pub task: Task,
    pub since: String,
    /// The message that shows it to the user (its card, page.md 8.2).
    pub card: MessageId,
}

/// What an intent's gates say of its teamlead (runtime.md 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gates {
    /// One of them waits for the user.
    pub waits: bool,
    /// When the last one that is over ended, answered or dropped.
    pub ended: Option<SystemTime>,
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
    /// A project's current intents in the requested phase, by rank, then number, then id.
    fn intents(&self, own: Own, view: &Self::View<'_>, project: &ProjectId, phase: Option<Phase>) -> Result<Vec<Intent>, Fault>;
    /// How many of a project's intents without a successor are in `phase`: what `intents`
    /// lists, counted.
    fn intent_count(&self, own: Own, view: &Self::View<'_>, project: &ProjectId, phase: Phase) -> Result<u32, Fault>;
    /// The highest display number of a project's intents.
    /// Needs: serial with every other taker of a number in that project.
    fn last_intent_no(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<Option<i64>, Fault>;
    /// What follows each of these intents, one read: per (intent, an intent that supersedes it
    /// or was split from it), whether that one supersedes it; by intent, then follower.
    fn followers(&self, own: Own, view: &Self::View<'_>, intents: &[IntentId]) -> Result<Vec<(IntentId, IntentId, bool)>, Fault>;
    /// The intents of these ids, those that are here, in no order.
    fn intents_in(&self, own: Own, view: &Self::View<'_>, ids: &[IntentId]) -> Result<Vec<Intent>, Fault>;
    /// The present attempt of a project's intent number `no`: the one no intent supersedes.
    fn intent_by_no(&self, own: Own, view: &Self::View<'_>, project: &ProjectId, no: i64) -> Result<Option<Intent>, Fault>;
    /// The ids of the intents delegated to `machine` and not ended, in the order they were
    /// made: the ids alone, so a row that cannot be read fails only its own target (X1).
    fn delegated_to(&self, own: Own, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<IntentId>, Fault>;

    /// Writes a team. Its machine is its intent's and is not written.
    fn insert_team(&self, own: Own, unit: &mut Self::Unit<'_>, team: &Team) -> Result<(), Fault>;
    fn update_team(&self, own: Own, unit: &mut Self::Unit<'_>, team: &Team) -> Result<(), Fault>;
    fn teams_of(&self, own: Own, view: &Self::View<'_>, intents: &[IntentId]) -> Result<Vec<Team>, Fault>;
    /// The team of `intent`, if one is here and `intent` is delegated to `machine`.
    /// Needs: read in a unit, it cannot change before that unit commits (the fence).
    fn team(&self, own: Own, view: &Self::View<'_>, intent: &IntentId, machine: &MachineId) -> Result<Option<Team>, Fault>;
    /// The intents whose team is of `machine` and live (`starting`, `working` or `failed`), in
    /// the order the teams were made: the ids alone (X2).
    fn live_teams_of(&self, own: Own, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<IntentId>, Fault>;

    fn insert_line(&self, own: Own, unit: &mut Self::Unit<'_>, line: &Line) -> Result<(), Fault>;
    /// Writes the fields of a line that change: its title, purpose, branch, base, worktree, state
    /// and handoff; open, it has no end any more. Its intent, number and repository stay.
    fn update_line(&self, own: Own, unit: &mut Self::Unit<'_>, line: &Line) -> Result<(), Fault>;
    /// Closed with `handoff`, or dropped with `why`, by whom, now.
    #[allow(clippy::too_many_arguments)]
    fn end_line(&self, own: Own, unit: &mut Self::Unit<'_>, id: &LineId, to: LineState, by: &By, handoff: Option<&MessageId>, why: Option<&str>) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn line(&self, own: Own, view: &Self::View<'_>, id: &LineId) -> Result<Option<Line>, Fault>;
    /// The lines of these ids, those that are here, in no order.
    fn lines_in(&self, own: Own, view: &Self::View<'_>, ids: &[LineId]) -> Result<Vec<Line>, Fault>;
    /// An intent's lines by number, then id.
    fn lines(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<Line>, Fault>;
    /// Where each open line of an intent stands.
    fn standings(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<HashMap<LineId, Standing>, Fault>;
    /// The first open line of an intent, by number, if one.
    /// Needs: read in a unit, no other unit adds or reopens one before it commits (`team
    /// finish`).
    fn open_line(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Option<Line>, Fault>;
    /// Needs: serial with every other taker of a number in that intent.
    fn last_line_no(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Option<i64>, Fault>;
    /// Whether a line in `repository` is open, of any machine whose rows are here.
    /// Needs: read in a unit, no line of this machine opens before it commits.
    fn open_line_in(&self, own: Own, view: &Self::View<'_>, repository: &RepositoryId) -> Result<bool, Fault>;
    /// The ended lines in `repository` are left behind, until they are opened again.
    fn leave_lines(&self, own: Own, unit: &mut Self::Unit<'_>, repository: &RepositoryId) -> Result<(), Fault>;
    /// The same of the lines of `intent`, which have all ended.
    fn leave_lines_of(&self, own: Own, unit: &mut Self::Unit<'_>, intent: &IntentId) -> Result<(), Fault>;
    fn left_behind(&self, own: Own, view: &Self::View<'_>, id: &LineId) -> Result<bool, Fault>;
    /// The lines of `machine`'s intents that name a repository and a branch, and are open or
    /// ended after `since` and were not left behind; by repository, then id.
    fn copied_lines(&self, own: Own, view: &Self::View<'_>, machine: &MachineId, since: SystemTime) -> Result<Vec<Copied>, Fault>;
    fn insert_task(&self, own: Own, unit: &mut Self::Unit<'_>, task: &Task) -> Result<(), Fault>;
    /// Writes every field of a task that is here but its intent, number, kind, blindness and
    /// thread.
    fn update_task(&self, own: Own, unit: &mut Self::Unit<'_>, task: &Task) -> Result<(), Fault>;
    /// `dropped`, by whom and why, now.
    fn drop_task(&self, own: Own, unit: &mut Self::Unit<'_>, id: &TaskId, by: &By, why: &str) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn task(&self, own: Own, view: &Self::View<'_>, id: &TaskId) -> Result<Option<Task>, Fault>;
    /// An intent's tasks by number, then id.
    fn tasks(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<Task>, Fault>;
    /// The tasks of these ids, those that are here, in no order.
    fn tasks_in(&self, own: Own, view: &Self::View<'_>, ids: &[TaskId]) -> Result<Vec<Task>, Fault>;
    /// An intent's task number `no`.
    fn task_by_no(&self, own: Own, view: &Self::View<'_>, intent: &IntentId, no: i64) -> Result<Option<Task>, Fault>;
    /// How many of an intent's tasks are in each state, the states it has.
    fn task_counts(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<(TaskState, i64)>, Fault>;
    /// Every gate that waits for the user, with since when, oldest first: the waiting gates of
    /// intents under way (an abandoned or finished intent's gate waits for nobody) in these
    /// projects.
    fn waiting_gates(&self, own: Own, view: &Self::View<'_>, projects: &[ProjectId]) -> Result<Vec<WaitingGate>, Fault>;
    /// The first task of an intent, by number, that is not delivered, dropped or answered.
    /// Needs: read in a unit, no other unit adds or reopens one before it commits (`team
    /// finish`).
    fn unsettled_task(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Option<Task>, Fault>;
    /// The `todo` gates of the intents delegated to `machine`: the ids alone (X17).
    fn todo_gates_on(&self, own: Own, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<TaskId>, Fault>;
    /// The delivered reviews of each (line, commit) pair: the reviews of those commits alone.
    fn reviews_of(&self, own: Own, view: &Self::View<'_>, commits: &[(LineId, String)]) -> Result<Vec<Task>, Fault>;
    /// The merge gates of `line` that are not dropped, by number.
    /// Needs: read in a unit, no other unit adds, answers or drops one before it commits.
    fn merge_gates(&self, own: Own, view: &Self::View<'_>, line: &LineId) -> Result<Vec<Task>, Fault>;
    /// Whether a merge gate about `commit` has the user's yes, on any line of this repository and base.
    /// Needs: read in a unit, no other unit answers one before it commits.
    fn agreed_to_merge(&self, own: Own, view: &Self::View<'_>, repository: &RepositoryId, base: &str, commit: &str) -> Result<bool, Fault>;
    /// The implementation tasks of each of `lines`, by line, then number, then id.
    fn implementations_of(&self, own: Own, view: &Self::View<'_>, lines: &[LineId]) -> Result<Vec<Task>, Fault>;
    /// Needs: serial with every other taker of a number in that intent.
    fn last_task_no(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Option<i64>, Fault>;
    /// The tasks `agent` holds that are `doing`, by task number.
    fn doing_of(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault>;
    /// The tasks these agents hold that are `doing`, by task number then id.
    fn doing_in(&self, own: Own, view: &Self::View<'_>, agents: &[AgentId]) -> Result<Vec<Task>, Fault>;
    /// The tasks `agent` holds that are `todo` or `doing`, by task number.
    fn held_by(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault>;
    /// The tasks of these intents that an agent holds and that are `todo` or `doing`, by task
    /// number then id.
    fn held_in(&self, own: Own, view: &Self::View<'_>, intents: &[IntentId]) -> Result<Vec<Task>, Fault>;
    /// Every intent of a project, in any state, also one another took the place of.
    fn all_intents(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<Vec<Intent>, Fault>;
    /// The delegated intents of these projects, by number then id.
    fn delegated_in(&self, own: Own, view: &Self::View<'_>, projects: &[ProjectId]) -> Result<Vec<Intent>, Fault>;
    /// Records that `task` comes after `after`; `main`: the first named when the task was made. One added later never is.
    fn put_dep(&self, own: Own, unit: &mut Self::Unit<'_>, task: &TaskId, after: &TaskId, main: bool) -> Result<(), Fault>;
    /// What each of `tasks` comes after, with that task's state when it is here: (task,
    /// after, its state), its main one first.
    /// Needs: read in a unit, none of them changes state before it commits (a gate waits).
    fn deps_of(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, TaskId, Option<TaskState>)>, Fault>;

    /// When the last gate that a task `agent` holds (`todo` or `doing`) comes after ended, answered or
    /// dropped: nothing writes a gate's row after that.
    fn gate_ended(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<Option<SystemTime>, Fault>;

    /// The gates of an intent.
    fn gates_in(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Gates, Fault>;

    /// The implement tasks of an intent delivered with no check run.
    fn unchecked_in(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<TaskId>, Fault>;
    /// Whether a gate not yet answered was given something `agent` handed in.
    fn asked_about(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<bool, Fault>;

    fn insert_finding(&self, own: Own, unit: &mut Self::Unit<'_>, finding: &Finding) -> Result<(), Fault>;
    /// Writes a decision: the state, whose, now, its note, and the state it changed, if one.
    #[allow(clippy::too_many_arguments)]
    fn decide_finding(&self, own: Own, unit: &mut Self::Unit<'_>, id: &FindingId, to: FindingState, by: &By, note: Option<&str>, before: Option<FindingState>) -> Result<(), Fault>;
    /// These findings are `to` now; the decision on each stays as it is.
    fn move_findings(&self, own: Own, unit: &mut Self::Unit<'_>, ids: &[FindingId], to: FindingState) -> Result<(), Fault>;
    /// The findings in one of `states` of the tasks of `intents`, by task, then number.
    fn findings_in(&self, own: Own, view: &Self::View<'_>, intents: &[IntentId], states: &[FindingState]) -> Result<Vec<Finding>, Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn finding(&self, own: Own, view: &Self::View<'_>, id: &FindingId) -> Result<Option<Finding>, Fault>;
    /// The findings of `tasks`, each task's by number, then id.
    fn findings_of(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId]) -> Result<Vec<Finding>, Fault>;
    /// The tasks each of `findings` caused, each finding's by number: (finding, task).
    fn caused_by(&self, own: Own, view: &Self::View<'_>, findings: &[FindingId]) -> Result<Vec<(FindingId, TaskId)>, Fault>;
    /// The findings of each of `lines`' reviews, counted by state and by whether a delivered
    /// task has the finding as its cause: (line, state, handled, how many).
    fn finding_counts(&self, own: Own, view: &Self::View<'_>, lines: &[LineId]) -> Result<Vec<(LineId, FindingState, bool, i64)>, Fault>;

    /// Numbers `message`, which `task` hands in: the next version of the document of `base`, or with
    /// none version 1 of the next document of its intent. Never written again.
    fn insert_output(&self, own: Own, unit: &mut Self::Unit<'_>, message: &MessageId, task: &Task, title: &str, base: Option<&Output>) -> Result<(), Fault>;
    fn output(&self, own: Own, view: &Self::View<'_>, id: &MessageId) -> Result<Option<Output>, Fault>;
    /// An intent's, by document, then version.
    fn outputs(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<Output>, Fault>;
    /// Those of each of `tasks`, by document, then version.
    fn outputs_of(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId]) -> Result<Vec<Output>, Fault>;
    /// Every version of the documents the outputs `ids` are of, by document, then version.
    fn versions_of(&self, own: Own, view: &Self::View<'_>, ids: &[MessageId]) -> Result<Vec<Output>, Fault>;
    /// What `task` is given for `used`: these versions, and no other any more. One it has for another
    /// use stays that when it is named as an input.
    fn give(&self, own: Own, unit: &mut Self::Unit<'_>, task: &TaskId, used: Use, outputs: &[MessageId]) -> Result<(), Fault>;
    /// The versions each of `tasks` is given: (task, output, what for).
    fn given_to(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, MessageId, Use)>, Fault>;
    /// Each task and each distinct task whose output it currently uses as an input or revision.
    fn given_sources(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, TaskId)>, Fault>;
    /// Each document review and the task that handed in the version it reviews.
    fn document_reviews(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, TaskId)>, Fault>;
    /// Each task and each distinct task that reported a finding it answers, in first cause order.
    fn finding_sources(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId]) -> Result<Vec<(TaskId, TaskId)>, Fault>;

    /// `hash` is `task`'s by hand, in place of what it was linked to before in this intent.
    fn link_commit(&self, own: Own, unit: &mut Self::Unit<'_>, task: &Task, hash: &str, by: &By) -> Result<(), Fault>;
    fn unlink_commit(&self, own: Own, unit: &mut Self::Unit<'_>, intent: &IntentId, hash: &str, by: &By) -> Result<(), Fault>;
    /// The commits linked by hand in an intent, by their ids, and the task of each.
    fn commit_links(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<(String, TaskId)>, Fault>;

    fn insert_evidence(&self, own: Own, unit: &mut Self::Unit<'_>, evidence: &Evidence) -> Result<(), Fault>;
    fn evidence(&self, own: Own, view: &Self::View<'_>, id: &EvidenceId) -> Result<Option<Evidence>, Fault>;
    /// The evidence of `tasks` (added by `by` alone when it is set), each task's in the
    /// order added (by id: ids sort as they were made).
    fn evidence_of(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId], by: Option<&AgentId>) -> Result<Vec<Evidence>, Fault>;

    fn insert_note(&self, own: Own, unit: &mut Self::Unit<'_>, id: &NoteId, task: &Task, finding: Option<&FindingId>, by: &By, text: &str) -> Result<(), Fault>;
    fn note(&self, own: Own, view: &Self::View<'_>, id: &NoteId) -> Result<Option<Note>, Fault>;
    /// The notes of `tasks` and of their findings, each task's in the order added (by id).
    fn notes_of(&self, own: Own, view: &Self::View<'_>, tasks: &[TaskId]) -> Result<Vec<Note>, Fault>;
    /// The last `limit` notes `by` added to tasks of `intent`, those on findings aside.
    fn latest_notes(&self, own: Own, view: &Self::View<'_>, intent: &IntentId, by: &AgentId, limit: u32) -> Result<Vec<Note>, Fault>;

    /// Calls `f` after every commit that changed one of these tables, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn() + Send + Sync>);
}

/// Tests of the port over the store's SQLite implementation, which take the witness only this
/// module can make.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::Model;
    use crate::store::Sqlite;
    use crate::store::work::{V1, v1};

    /// What follows a list of intents is one read: per intent, each intent that supersedes it
    /// or was split from it, and whether it supersedes it; an intent nothing follows has none.
    #[test]
    fn what_follows_a_list_of_intents_is_one_read() {
        use crate::ids::Fresh;
        use crate::store::{Schema, Version};
        use workriver_unit::Backend;
        const O: Own = Own(());
        let dir = tempfile::TempDir::new().unwrap();
        let schema = Schema::new(vec![Version { tables: V1.to_vec(), step: v1 }]).unwrap();
        let b = Sqlite::open(&dir.path().join("db.sqlite"), &schema).unwrap();
        let project = ProjectId::new();
        let put = |no: i64, supersedes: Option<&IntentId>, split_from: Option<&IntentId>| {
            let i = Intent {
                id: IntentId::new(),
                project: project.clone(),
                no,
                title: "t".into(),
                goal: "g".into(),
                state: IntentState::Draft,
                rank: no,
                size: None,
                machine: None,
                brief: None,
                lead: Model { harness: "claude".into(), model: None },
                supersedes: supersedes.cloned(),
                split_from: split_from.cloned(),
                start_try: 0,
                start_by: None,
                close_note: None, findings: Default::default(),
            };
            b.write(|u| b.insert_intent(O, u, &i)).unwrap();
            i.id
        };
        let first = put(1, None, None);
        let again = put(1, Some(&first), None);
        let part = put(2, None, Some(&first));
        let later = put(3, None, Some(&again));
        let alone = put(4, None, None);
        let mut want = vec![(first.clone(), again.clone(), true), (first.clone(), part, false), (again.clone(), later, false)];
        want.sort();
        let asked = [first, again, alone];
        assert_eq!(b.read(|v| b.followers(O, v, &asked)).unwrap(), want);
        assert!(b.read(|v| b.followers(O, v, &[])).unwrap().is_empty());
    }

    /// services.md 11.3 step 1: a team's machine is its intent's `machine_id` (data.md 2). A
    /// team of an intent delegated to machine B is B's for every read that names a machine.
    #[test]
    fn a_teams_machine_is_its_intents_column() {
        use crate::ids::Fresh;
        use crate::store::{Schema, Version};
        use workriver_unit::Backend;
        const O: Own = Own(());
        let (a, b_) = (MachineId::parse("0193a000-0000-7000-8000-00000000000a").unwrap(), MachineId::parse("0193a000-0000-7000-8000-00000000000b").unwrap());
        let dir = tempfile::TempDir::new().unwrap();
        let schema = Schema::new(vec![Version { tables: V1.to_vec(), step: v1 }]).unwrap();
        let b = Sqlite::open(&dir.path().join("db.sqlite"), &schema).unwrap();
        let intent = Intent {
            id: IntentId::new(),
            project: ProjectId::new(),
            no: 1,
            title: "t".into(),
            goal: "g".into(),
            state: IntentState::Delegated,
            rank: 1,
            size: None,
            machine: Some(b_.clone()),
            brief: None,
            lead: Model { harness: "claude".into(), model: None },
            supersedes: None,
            split_from: None,
            start_try: 0,
            start_by: None,
            close_note: None, findings: Default::default(),
        };
        b.write(|u| b.insert_intent(O, u, &intent)).unwrap();
        let t = Team { id: TeamId::new(), intent: intent.id.clone(), machine: b_.clone(), state: TeamState::Starting, tried: 0, fail_reason: None, handoff: None };
        b.write(|u| b.insert_team(O, u, &t)).unwrap();
        let working = Team { state: TeamState::Working, ..t.clone() };
        b.write(|u| b.update_team(O, u, &working)).unwrap();
        b.read(|v| {
            assert_eq!(b.team(O, v, &intent.id, &b_)?, Some(working.clone()));
            assert_eq!(b.team(O, v, &intent.id, &a)?, None);
            assert_eq!(b.live_teams_of(O, v, &b_)?, vec![intent.id.clone()]);
            assert!(b.live_teams_of(O, v, &a)?.is_empty());
            Ok::<_, Fault>(())
        })
        .unwrap();
    }
}
