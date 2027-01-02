//! `work` (code.md 4.3): intents, teams, lines, tasks and what is recorded of them.
//!
//! It owns `intent` (the project stream's) and `team`, `line`, `task`, `task_dep`, `task_cause`,
//! `task_output`, `task_input`, `evidence`, `finding` and `note` (the team's machine's; data.md 2 and 6). Its commands
//! are permissions.md W8-W17, and T1-T11 on the team's machine; its
//! reactions X1 (start a team), X2's first target (stop a team) and X17 (make a gate wait),
//! which the daemon's one consumer runs in its pass (`agents`; X2's second target, closing a
//! stopped team's agents, and X3 are `agents`' writes), with the team's part of X11 and the
//! gate's part of X5 for the modules that run those; its reads R4-R8. README section 5 holds
//! its state machines.
//!
//! Every command resolves its target, authorizes it, then checks the state, in its one
//! unit; a refusal says which it was. The product enforces mechanism, not workflow: a
//! delivery has a note, a line's close and a team's finish have a handoff, and everything
//! that adds work is fenced by `team.state = working`. Reviews, who did them, and human
//! confirmations are recorded and shown.
//!
//! **An effect outside the database is a row** (code.md 2 rule 6): a teamlead to spawn is
//! its row `starting`, written here through `agents` with the team's row; an agent to close
//! is one not `closed` in a team that is `stopped`. What a function returns only says where
//! to look; run again, it finds the same work in the rows.
//!
//! What `work` needs of records it does not own (an agent's row, a pending approval, the
//! texts of messages) it asks of [`Others`], and the messages it posts it hands to
//! [`Posts`], both in the operation's own unit or view. A post to an agent or a role has its
//! delivery row written in the same unit, whose write raises it to be given after the
//! commit (delivery.md R2).
//! [`ChatPosts`] is `Posts` over the chat crate. OPEN: `agents`, `inputs` and `sync`
//! implement `Others` where `node` puts the backend together; until then the tests stand in.

mod kinds;
pub(crate) mod options;
mod outputs;
mod posts;
mod cause;
pub(crate) mod store;

pub use posts::{ChatPosts, RecordKind};
pub(crate) use posts::asked_back;
pub use cause::Cause;
pub use options::{GateOption, OTHER};
pub use outputs::{Given, Handed, NotGiven, answered_with, awaited, not_given, output, outputs};
pub use store::{Copied, Counted, Decider, Dropped, Ended, Evidence, External, Finding, FindingState, GateRefusal, GateResult, Gates, Intent, IntentState, Kind, Level, Line, LineState, Note, Outcome, Output, Base, Phase, By, Standing, Suggested, Suggestion, Task, TaskState, Team, TeamState, Times, Use, Verdict, WaitingGate};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::SystemTime;

use store::{Own, Port};
use workriver_chat::{clean, shows_nothing};
use workriver_unit::{Backend, Fault, FaultKind};

use crate::access::chat::{self, Channel, Place, Poster, Recipient, Scope};
use crate::access::{Action, AgentRef, BlindTask, Caller, Each, Error, Principal, Role, Row, Sight, Target, TaskRef, Thing, Who, Why, authorize, sight};
use crate::files::{self, FilesStore, Owner, Posted};
use crate::ids::{AgentId, EvidenceId, FindingId, Fresh, InputId, IntentId, LineId, MachineId, MessageId, NoteId, ProjectId, RepositoryId, RulesId, ScheduleId, TaskId, TeamId, TodoId};
use crate::merges::{self, MergesStore};
use crate::projects::{self, Here, MachineState, MergeYes, Model, ProjectState, ProjectsStore, RepositoryState, RulesPosts, SchedulePosts, Size, Source, TodoStarts};

/// `work`'s storage port, as a bound: every backend that implements the port has it. Its
/// methods are not reachable through it (code.md 4.5 item 2): each takes a witness whose
/// constructor is visible only inside `work`, so neither a sibling module nor another crate
/// can make one.
///
/// ```compile_fail,E0277
/// // A generic caller holding the bound cannot make the witness a port method takes.
/// fn around<B: workriver::work::WorkStore>(b: &B) {
///     b.watch(Default::default(), Box::new(|_| {}));
/// }
/// ```
///
/// ```compile_fail
/// // Nor can code outside implement the port: the trait with its methods has no name there.
/// struct Elsewhere;
/// impl workriver::work::store::Port for Elsewhere {}
/// ```
pub trait WorkStore: Port {}

impl<B: Port> WorkStore for B {}

/// The witness every port call carries.
const O: Own = Own(());

/// Where an agent is in its life, as `agents` reads its row's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Life {
    /// Its row is written and the launch is under way.
    Starting,
    /// Idle, working or blocked.
    Running,
    /// Known dead.
    Stopped,
    /// Not known: nothing starts it again.
    Lost,
    Closed,
}

/// A close that arrived for the agent's present generation (runtime.md 12.4: its delivery
/// row, the user's first): who closed it is decided by it, whatever the state says
/// meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloseArrived {
    pub by_human: bool,
    /// The close is carried out and its outcome recorded.
    pub accounted: bool,
}

/// An agent as `work` needs to know it: the three facts of runtime.md 12.4.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentFacts {
    pub agent: AgentRef,
    pub life: Life,
    /// A close arrived for its present generation and was not withdrawn.
    pub close: Option<CloseArrived>,
    /// What it was started with; none for a role never started.
    pub asked: Option<Model>,
    /// What the harness reports it really runs; none when not reported.
    pub runs_model: Option<String>,
    /// The blind task its row was made for (T6a): a blind worker for its whole life, before
    /// that review is delivered and after. Written when the row is made; it never changes.
    pub blind: Option<TaskId>,
}

impl AgentFacts {
    pub fn closed(&self) -> bool {
        self.life == Life::Closed
    }

    /// A close is accepted and not yet accounted for: nothing may start the agent.
    pub fn close_owed(&self) -> bool {
        self.close.is_some_and(|c| !c.accounted)
    }

    /// The user closed its present start.
    pub fn closed_by_human(&self) -> bool {
        self.close.is_some_and(|c| c.by_human)
    }
}

/// What `work` asks of records other modules own, in the operation's unit or view.
pub trait Others<B: Backend>: Send + Sync {
    /// W12 checks the live connection and the final harness in its write.
    fn ready(&self, view: &B::View<'_>, machine: &projects::Machine, harness: &str) -> Result<(), Error>;

    /// `agents`: the agent's row, if it is here.
    fn agent(&self, view: &B::View<'_>, id: &AgentId) -> Result<Option<AgentFacts>, Fault>;
    /// `agents`: the row of an intent's teamlead, made with the intent (data.md 6.1): read by
    /// its role, the one place that names it; a fault when it is not there.
    fn teamlead(&self, view: &B::View<'_>, project: &ProjectId, intent: &IntentId) -> Result<AgentFacts, Fault>;
    /// `agents`: every agent of an intent whose row is here, of any role.
    fn agents_of(&self, view: &B::View<'_>, intent: &IntentId) -> Result<Vec<AgentFacts>, Fault>;
    /// `agents`: something new came to an agent, so that what was said of its waiting may be said
    /// again (runtime.md 6). A message to it says so by itself.
    fn news(&self, unit: &mut B::Unit<'_>, agent: &AgentId) -> Result<(), Fault>;
    /// `inputs`: a request has yet to settle.
    fn pending_approval(&self, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault>;
    /// `inputs`: the first question of the agent that waits for the user.
    fn waiting_question(&self, view: &B::View<'_>, agent: &AgentId) -> Result<Option<MessageId>, Fault>;
    /// `inputs`: a request still needs the user's answer.
    fn unanswered_approval(&self, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault>;
    /// The chat crate, under the reader's `scope`: the texts of those of `messages` that are
    /// here and that it may read, as a page of a channel gives them, a long one as its
    /// beginning (`beginnings`, in batches of its bound).
    fn texts(&self, view: &B::View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<(MessageId, (String, bool))>, Fault>;
    /// `agents`, X1: claims the launch of an intent's teamlead, in the caller's unit: the row
    /// made with the intent, `starting` with a new generation. Spawns nothing:
    /// `agents` finds the claim (X25). Returns its id.
    fn claim_teamlead(&self, unit: &mut B::Unit<'_>, project: &ProjectId, intent: &IntentId, lead: &Model) -> Result<AgentId, Fault>;
    /// `agents`: the row of the teamlead of an intent being made, in the caller's unit
    /// (data.md 6.1). Returns its id.
    fn make_teamlead(&self, unit: &mut B::Unit<'_>, project: &ProjectId, intent: &IntentId) -> Result<AgentId, Fault>;
    /// `agents`, W13 on another machine: the next start of an intent's teamlead is on `target`,
    /// in a new conversation, in the caller's unit. Refused while its present start may still run.
    fn move_teamlead(&self, unit: &mut B::Unit<'_>, row: &Row, project: &ProjectId, intent: &IntentId, target: &MachineId) -> Result<(), Error>;
    /// `agents`, T6a: claims a worker of `intent` in the caller's unit, the claim `agent start`
    /// (T14) makes, made for the blind task `blind` (written with the row, never changed),
    /// started by `by`; `row` is the one that allowed the caller. Refused as T14 refuses: a
    /// harness not registered on this machine (with the list), a name taken in the intent.
    /// Spawns nothing (X25). Returns its id.
    #[allow(clippy::too_many_arguments)]
    fn claim_worker(&self, unit: &mut B::Unit<'_>, row: &Row, project: &ProjectId, intent: &IntentId, new: &NewWorker, by: &AgentId, blind: &TaskId) -> Result<AgentId, Error>;
}

/// A worker to start (T14 `agent start NAME --harness H [--model M] [--dir D]`; T6a's `--new`
/// with the same options). The model is passed to the harness as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewWorker {
    pub name: String,
    pub harness: String,
    pub model: Option<String>,
    /// Where it works; the project's place on this machine when none.
    pub dir: Option<String>,
}

/// The messages `work` posts, each in the unit that writes its record (X9, chat.md 6 and 7),
/// one method per kind. Each takes who posts ([`Poster`]: the author's chat scope as
/// `access` builds it, its turn when the entry knows it for certain), the place, and the records the message is about. Each returns the
/// message's id; a post to an agent or a role has its delivery row written by chat in the same
/// unit, one to the user or to nobody has none. A post chat refuses refuses the command.
pub trait Posts<B: Backend>: Send + Sync {
    /// The record card announcing a task in its intent's channel; its thread is the task's.
    /// No recipient.
    fn task_made(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, task: &TaskId) -> Result<MessageId, Error>;
    /// That `task` was given to another agent, in its thread, to the one that had it. Its record is
    /// that agent: a card of the task would say that what it asks has changed.
    fn given_away(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, former: &AgentRef) -> Result<MessageId, Error>;
    /// "Assigned to you", in the task's thread, to `agent` (chat.md 6).
    fn assigned(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, agent: &AgentRef) -> Result<MessageId, Error>;
    /// What a delivery hands in, in the task's thread, to the teamlead.
    fn delivered(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, text: &str) -> Result<MessageId, Error>;
    /// Another text of the same delivery, there. No recipient: the teamlead is told of it with the first.
    fn delivered_too(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, text: &str) -> Result<MessageId, Error>;
    /// The record card of one finding of a review's delivery, in its thread. No recipient.
    fn finding(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, finding: &Finding) -> Result<MessageId, Error>;
    /// What a finding's reviewer added to it, in the review's thread, to the teamlead.
    fn finding_noted(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, finding: &FindingId, text: &str) -> Result<MessageId, Error>;
    /// What the user decided of a finding, in the review's thread (a blind one's: the intent's channel), to the teamlead or the manager.
    fn finding_decided(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, to: Recipient, finding: &FindingId, text: &str) -> Result<MessageId, Error>;
    /// What was added to a task, that it was dropped, or of a gate put before one (`kind`), in `thread`, to `agent` or, with none, the teamlead.
    fn task_told(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, kind: RecordKind, agent: Option<&AgentRef>, text: &str) -> Result<MessageId, Error>;
    /// That the finding which caused `task` was added to, in `task`'s thread, to `agent`.
    fn cause_noted(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, finding: &FindingId, task: &TaskId, agent: &AgentRef) -> Result<MessageId, Error>;
    /// A line's handoff, in the intent's channel, to the manager.
    fn line_closed(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, line: &LineId, handoff: &str) -> Result<MessageId, Error>;
    /// A team's handoff, in the intent's channel, to the manager.
    fn team_finished(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, team: &TeamId, handoff: &str) -> Result<MessageId, Error>;
    /// A waiting gate's card in its thread.
    fn gate_waits(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId) -> Result<MessageId, Error>;
    /// The user's answer to a gate, in its thread, to `agent`, whose task it was put before, or, with none, the teamlead (W26).
    fn gate_answered(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, agent: Option<&AgentRef>, text: &str) -> Result<MessageId, Error>;
    /// "This intent is delegated to you.", in the intent's channel, to the teamlead (W12;
    /// agents-cli.md 5.2): a system message, which waits for the teamlead's first start.
    fn delegated(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId) -> Result<MessageId, Error>;
    /// What the user or the manager set, or the user picked, for the whole of an intent, in its
    /// channel, to the teamlead.
    fn lead_told(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId, text: &str) -> Result<MessageId, Error>;
    /// A delegated intent abandoned, or superseded by `superseded_by`, in its channel, to
    /// the teamlead (W14, W15).
    fn intent_ended(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId, superseded_by: Option<&IntentId>) -> Result<MessageId, Error>;
    /// The record card of a started to-do, in the project's channel (decision 134). No
    /// recipient (W18a).
    fn todo_started(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, todo: &TodoId, text: &str) -> Result<MessageId, Error>;
    /// A suggested text of the project's rules, by the manager, a card to nobody: its own row is
    /// what waits for the user; or what became of one, to the manager or a teamlead (W2b to W2d).
    fn rules(&self, unit: &mut B::Unit<'_>, by: &Poster, place: &Place, to: Option<Recipient>, rules: &RulesId, text: &str) -> Result<MessageId, Error>;
    /// A suggested schedule, by the manager to the user; or the user's answer, to the manager
    /// (W43, W44).
    fn schedule_suggestion(&self, unit: &mut B::Unit<'_>, by: &Poster, place: &Place, to: Recipient, schedule: &ScheduleId, text: &str) -> Result<MessageId, Error>;
}

/// What a note is added to.
pub enum NoteOn<'a> {
    Task(&'a TaskId),
    Finding(&'a FindingId),
}

/// `work` over one backend, with what `node` gives it: where it runs and the other modules'
/// answers.
pub struct Work<'a, B: Backend> {
    pub b: &'a B,
    pub here: &'a Here,
    pub others: &'a dyn Others<B>,
    pub posts: &'a dyn Posts<B>,
}

fn found<T>(what: &str, id: &impl std::fmt::Display, t: Option<T>) -> Result<T, Error> {
    t.ok_or_else(|| Error::Missing(Why::new("not_found", format!("{what} {id}")).with("what", &what).with("id", &id)))
}

fn nonempty(what: &str, s: &str) -> Result<(), Error> {
    if shows_nothing(s) { Err(Error::Invalid(Why::new("empty", format!("{what} is empty")).with("what", &what))) } else { Ok(()) }
}

/// Git's full id in lowercase. A review and a merge request match by exact text.
pub(crate) fn is_commit_id(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn require_commit(what: &str, s: &str) -> Result<(), Error> {
    nonempty(what, s)?;
    if !is_commit_id(s) {
        return Err(Error::Invalid(Why::new("work.bad_commit", format!("{what} must be a full id (40 or 64 lowercase hex digits)")).with("what", what)));
    }
    Ok(())
}

fn model(m: &Model) -> Result<(), Error> {
    nonempty("the teamlead's harness", &m.harness)?;
    if let Some(name) = &m.model {
        nonempty("the teamlead's model", name)?;
    }
    Ok(())
}

fn broken(why: String) -> Error {
    Error::Fault(Fault::new(FaultKind::Broken, why))
}

/// The number after `last`: a counter at its end is damage, never a panic.
fn next(last: Option<i64>, what: &str) -> Result<i64, Error> {
    last.unwrap_or(0).checked_add(1).ok_or_else(|| broken(format!("{what} is at its end")))
}

/// An intent's channel.
pub fn channel(intent: &Intent) -> Place {
    Place::main(Channel::Intent(intent.id.clone()))
}

/// A task's thread: the replies under its announcing message.
pub fn thread(intent: &Intent, task: &Task) -> Place {
    Place::thread(Channel::Intent(intent.id.clone()), task.thread_root.clone())
}

/// Who acts, taken out of the principal before the unit writes: a principal stays in the
/// view it was bound in.
struct Acting {
    who: Who,
    agent: Option<AgentId>,
    /// The author of what it posts: its chat scope, as `access` builds it, and the turn the
    /// call was made in when the entry knows it for certain (chat.md 4). Built with the rest, but a command answers for it only when it
    /// posts: one that posts nothing needs no chat scope ([`Acting::poster`]).
    poster: Result<Poster, Error>,
}

/// Who hears what became of a task: the agent on it, the teamlead, or the teamlead who is both.
enum Hears {
    Agent,
    Lead(Its),
    Both,
}

/// What the teamlead can be told of the task's agent.
enum Its {
    None,
    Closed,
    Told,
}

impl Acting {
    /// The author of a post, or why there is none (the caller has no chat scope).
    fn poster(&self) -> Result<&Poster, Error> {
        self.poster.as_ref().map_err(Clone::clone)
    }

    /// Who did it, as a row keeps it.
    fn by(&self) -> By {
        self.agent.clone().map_or(By::Human, By::Agent)
    }
}

fn acting(p: &Principal<'_>) -> Result<Acting, Error> {
    let poster = chat::scope(p).map(|scope| Poster { scope });
    Ok(Acting { who: p.who(), agent: p.agent_id().cloned(), poster })
}

/// workriver itself, the author of a system message: no turn.
pub(crate) fn system() -> Result<Poster, Error> {
    Ok(Poster { scope: chat::scope(&Principal::workriver())? })
}

fn task_target(intent: &Intent, task: &Task) -> Target {
    Target::task(&intent.project, &intent.id, TaskRef { id: task.id.clone(), agent: task.agent.clone() })
}

impl Intent {
    pub(crate) fn target_machine(&self) -> Result<&MachineId, Error> {
        self.machine.as_ref().ok_or_else(|| Error::Invalid(Why::new("work.intent_not_delegated", "This intent is not delegated.")))
    }
}

/// The team's machine's rows (permissions.md section 5): the caller's agent row is on
/// machine `me`.
pub fn require_on_machine(p: &Principal<'_>, me: &MachineId, row: &Row) -> Result<(), Error> {
    match p.agent() {
        Some(a) if a.machine.as_ref() == Some(me) => Ok(()),
        _ => Err(Error::Invalid(Why::new("work.agent_elsewhere", format!("{row}: the caller's agent row is not on this machine")).with("row", row.id))),
    }
}

/// The fence (README 5.2): machine `me`'s team of `intent` is `working`. Every operation
/// that adds work, agents or turns calls this in its own unit.
pub fn require_working<B: WorkStore>(b: &B, view: &B::View<'_>, me: &MachineId, row: &Row, intent: &IntentId) -> Result<Team, Error> {
    match b.team(O, view, intent, me)? {
        Some(t) if t.state == TeamState::Working => Ok(t),
        Some(t) => Err(Error::Invalid(Why::new("work.team_not_working", format!("{row}: the team of intent {intent} is {:?}, not working", t.state)).with("row", row.id).with("intent", &intent))),
        None => Err(Error::Invalid(Why::new("work.no_team_here", format!("{row}: intent {intent} has no team on this machine")).with("row", row.id).with("intent", &intent))),
    }
}

/// What `intent add`, `intent supersede` and `intent split` make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewIntent {
    pub title: String,
    pub goal: String,
    /// The teamlead's; the project's when none.
    pub lead: Option<Model>,
    /// `S`, `M` or `L`, or none (decision 130).
    pub size: Option<Size>,
}

/// What `intent edit` changes; a field left out stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IntentEdit {
    pub title: Option<String>,
    pub goal: Option<String>,
    pub brief: Option<String>,
    /// `Some(None)` takes the size away.
    pub size: Option<Option<Size>>,
    /// Who decides its findings: the user's alone to say.
    pub findings: Option<Decider>,
}

/// What `line add` makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewLine {
    pub title: String,
    pub purpose: Option<String>,
    /// None is refused, with what to do first.
    pub repository: Option<RepositoryId>,
    pub branch: String,
    pub base: String,
    pub worktree: Option<String>,
}

/// What `line edit` changes; a field left out stays, a blank purpose is taken away. The repository is
/// not changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineEdit {
    pub title: Option<String>,
    pub purpose: Option<String>,
    pub branch: Option<String>,
    pub base: Option<String>,
    pub worktree: Option<String>,
}

/// What `task add` makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTask {
    pub kind: Kind,
    /// A gate's or a review's own kind ([`Kind::subkinds`]): a gate names it, a review with
    /// none is a code review.
    pub subkind: Option<String>,
    pub title: String,
    pub text: String,
    /// None only of a gate put before a task (`blocks`), which is on that task's.
    pub line: Option<LineId>,
    /// Done blind: its agent reaches its own task and thread only, for its whole life.
    /// Fixed when the task is made.
    pub blind: bool,
    /// The tasks it comes after.
    pub after: Vec<TaskId>,
    /// A review: the task whose code it reviews, or, by its id, the output it reads.
    pub reviews: Option<TaskId>,
    /// The outputs it works from; of a gate, what it asks the user about.
    pub inputs: Vec<MessageId>,
    /// The versions it is to change, each of another document; it works from them too.
    pub revises: Vec<MessageId>,
    /// The accepted findings it answers, of any reviews of the intent.
    pub causes: Vec<FindingId>,
    /// A `decide` gate: what the user picks from; empty: none.
    pub options: Vec<GateOption>,
    /// A gate: the task it is put before, which comes after it from then on. It has nothing else
    /// of its own to stand on: it takes that task's line, comes after nothing and waits at once.
    pub blocks: Option<TaskId>,
    /// A `merge` gate: the full id of the commit it asks about, never changed.
    pub commit: Option<String>,
}

/// What `task edit` changes; a field left out stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskEdit {
    pub title: Option<String>,
    pub text: Option<String>,
    /// The whole list a gate offers; empty: none any more.
    pub options: Option<Vec<GateOption>>,
    /// All the outputs it works from; empty: none any more.
    pub inputs: Option<Vec<MessageId>>,
    /// All the versions it is to change; empty: none any more.
    pub revises: Option<Vec<MessageId>>,
}

/// A finding as a review delivers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFinding {
    pub level: Level,
    pub text: String,
    pub impact: String,
    pub places: Vec<String>,
    pub suggestion: Option<Suggestion>,
    pub external: Option<External>,
}

impl NewFinding {
    /// What it lacks, by the present version's rule.
    fn lacks(&self) -> Option<&'static str> {
        let blank = |s: &String| shows_nothing(s);
        [(blank(&self.text), "problem"), (blank(&self.impact), "impact"), (self.places.iter().all(blank), "where")].into_iter().find(|(lacks, _)| *lacks).map(|(_, what)| what)
    }
}

/// A commit linked to a task by hand, by its full id.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
pub struct CommitLinked {
    pub commit: String,
    /// It is one of the task's line. False: not known, for it has not arrived.
    pub checked: bool,
}

/// One text a delivery hands in: the next version of the document of `of`, or with none a new document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub text: String,
    pub of: Option<MessageId>,
    /// None: that of `of`, or the task's.
    pub title: Option<String>,
}

impl<T: Into<String>> From<T> for Written {
    /// A new document titled as its task.
    fn from(text: T) -> Written {
        Written { text: text.into(), ..Written::default() }
    }
}

/// What `task deliver` carries: its texts, the first of which the teamlead is sent; the findings of a review or of tests (possibly
/// none); the commit it looked at, which a review must name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Delivery {
    pub outputs: Vec<Written>,
    pub findings: Vec<NewFinding>,
    pub reviewed_sha: Option<String>,
}

impl Delivery {
    /// Its texts as chat keeps them, without what hides: what is asked of them, stored and posted
    /// is one text.
    fn cleaned(&self) -> Delivery {
        let findings = self.findings.iter().map(|f| NewFinding {
            text: clean(&f.text),
            impact: clean(&f.impact),
            places: f.places.iter().map(|p| clean(p)).collect(),
            suggestion: f.suggestion.as_ref().map(|s| Suggestion { reason: clean(&s.reason), ..s.clone() }),
            ..f.clone()
        });
        let outputs = self.outputs.iter().map(|o| Written { text: clean(&o.text), of: o.of.clone(), title: o.title.as_deref().map(clean) });
        Delivery { outputs: outputs.collect(), findings: findings.collect(), reviewed_sha: self.reviewed_sha.clone() }
    }
}

/// The files given with a delivery, by the record each belongs to: each text's, and each
/// finding's, by its place in the delivery (none there: no files).
#[derive(Clone, Debug, Default)]
pub struct DeliveryFiles {
    pub outputs: Vec<Vec<Posted>>,
    pub findings: Vec<Vec<Posted>>,
}

impl<B: WorkStore + ProjectsStore + MergesStore> Work<'_, B> {
    fn working(&self, view: &B::View<'_>, row: &Row, intent: &Intent) -> Result<Team, Error> {
        require_working(self.b, view, intent.target_machine()?, row, &intent.id)
    }

    fn intent(&self, view: &B::View<'_>, id: &IntentId) -> Result<Intent, Error> {
        found("intent", id, self.b.intent(O, view, id)?)
    }

    /// A write of one intent by the user or a manager: binds, resolves, authorizes.
    fn intent_write<T: serde::Serialize>(&self, c: &Caller<'_, B>, id: &IntentId, action: Action, f: impl Fn(&mut B::Unit<'_>, Acting, &Row, Intent) -> Result<T, Error>) -> Result<T, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let intent = self.intent(view, id)?;
            let row = authorize(&p, action, &Target::intent(&intent.project, id))?;
            let by = acting(&p)?;
            f(unit, by, row, intent)
        })
    }

    fn make(&self, view: &B::View<'_>, project: &ProjectId, new: &NewIntent, supersedes: Option<&Intent>) -> Result<Intent, Error> {
        let proj = found("project", project, projects::project(self.b, view, project)?)?;
        nonempty("the title", &new.title)?;
        let lead = new.lead.clone().unwrap_or(proj.lead);
        model(&lead)?;
        let no = match supersedes {
            Some(old) => old.no,
            None => next(self.b.last_intent_no(O, view, project)?, "the project's intent number")?,
        };
        Ok(Intent {
            id: IntentId::new(),
            project: project.clone(),
            no,
            title: new.title.clone(),
            goal: new.goal.clone(),
            state: IntentState::Draft,
            rank: no,
            size: new.size,
            machine: None,
            brief: None,
            lead,
            supersedes: supersedes.map(|old| old.id.clone()),
            split_from: None,
            start_try: 0,
            start_by: None,
            close_note: None,
            findings: Decider::default(),
        })
    }

    /// Ends an intent (W14, W15) in the caller's unit: `abandoned`, and for a delegated one
    /// the message to its teamlead, whose sidecar is told `more` after the commit.
    fn end(&self, unit: &mut B::Unit<'_>, by: &Acting, mut intent: Intent, note: Option<&str>, superseded_by: Option<&IntentId>) -> Result<(), Error> {
        let delegated = intent.state == IntentState::Delegated;
        intent.state = IntentState::Abandoned;
        intent.close_note = note.map(str::to_string);
        self.b.update_intent(O, unit, &intent)?;
        if !delegated {
            return Ok(());
        }
        self.posts.intent_ended(unit, by.poster()?, &channel(&intent), &intent.id, superseded_by)?;
        Ok(())
    }

    // --- intents (W8-W17) ---

    /// W8 `intent add`: the user or the project's manager; the project open. The teamlead's
    /// harness and model are the project's unless given.
    pub fn add_intent(&self, c: &Caller<'_, B>, project: &ProjectId, new: &NewIntent) -> Result<IntentId, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let proj = found("project", project, projects::project(self.b, view, project)?)?;
            let row = authorize(&p, Action::IntentMake, &Target::project(project))?;
            in_open_project(row, &proj)?;
            let intent = self.make(view, project, new, None)?;
            self.b.insert_intent(O, unit, &intent)?;
            self.others.make_teamlead(unit, project, &intent.id)?;
            Ok(intent.id)
        })
    }

    /// W9 `intent edit` (title, goal, brief, size): draft or delegated. The teamlead of a
    /// delegated one is told, in one message, what changed of who decides the findings and of
    /// what the team works from: the title, the goal and the brief.
    pub fn edit_intent(&self, c: &Caller<'_, B>, id: &IntentId, edit: &IntentEdit) -> Result<(), Error> {
        self.intent_write(c, id, Action::IntentEdit, |unit, by, row, mut intent| {
            open(row, &intent)?;
            let was = intent.clone();
            if let Some(findings) = edit.findings {
                if by.agent.is_some() {
                    return Err(Error::Invalid(Why::new("work.decider_is_the_users", "only the user says who decides an intent's findings")));
                }
                intent.findings = findings;
            }
            if let Some(title) = &edit.title {
                nonempty("the title", title)?;
                intent.title = title.clone();
            }
            if let Some(goal) = &edit.goal {
                intent.goal = goal.clone();
            }
            if let Some(brief) = &edit.brief {
                intent.brief = Some(brief.clone());
            }
            if let Some(size) = edit.size {
                intent.size = size;
            }
            let mut told = Vec::new();
            if intent.findings != was.findings {
                told.push(match intent.findings {
                    Decider::User => "The user now decides the findings of this intent, on the page. You are told each decision.",
                    Decider::Teamlead => "You decide the findings of this intent again, with `workriver finding decide`.",
                });
            }
            // No brief and an empty one are the same to a reader.
            let brief = |i: &Intent| i.brief.clone().unwrap_or_default();
            if (&intent.title, &intent.goal, brief(&intent)) != (&was.title, &was.goal, brief(&was)) {
                told.push(match by.agent {
                    None => "The user changed this intent's title, goal or brief. Run `workriver brief` to read them as they are now, and adjust the work.",
                    Some(_) => "The manager changed this intent's title, goal or brief. Run `workriver brief` to read them as they are now, and adjust the work.",
                });
            }
            if intent.state == IntentState::Delegated && !told.is_empty() {
                self.posts.lead_told(unit, &system()?, &channel(&intent), id, &told.join("\n\n"))?;
            }
            self.b.update_intent(O, unit, &intent)?;
            Ok(())
        })
    }

    /// W10 `intent lead --harness H [--model M]`: a draft, or an intent W13 could start again or
    /// reopen, its teamlead ended ([`lead_open`]). It starts nothing: the next start takes it.
    pub fn set_lead(&self, c: &Caller<'_, B>, id: &IntentId, lead: &Model) -> Result<(), Error> {
        self.intent_write(c, id, Action::IntentLeadModel, |unit, by, row, mut intent| {
            let view = B::view(unit);
            let team = match &intent.machine {
                Some(machine) => self.b.team(O, view, id, machine)?,
                None => None,
            };
            // Said before what the teamlead does: to wait for that would lead nowhere.
            match &intent.machine {
                Some(_) if team.as_ref().is_some_and(|t| t.state == TeamState::Finished) => self.in_open_project(view, row, &intent)?,
                Some(machine) if intent.state == IntentState::Delegated => self.still_there(view, machine)?,
                _ => {}
            }
            lead_open(row, &intent, team.as_ref(), by.agent.is_some(), || self.others.teamlead(view, &intent.project, id))?;
            model(lead)?;
            intent.lead = lead.clone();
            self.b.update_intent(O, unit, &intent)?;
            Ok(())
        })
    }

    /// W11 `intent rank`: draft or delegated; the rank within `projects::MOST_RANK`, as a
    /// to-do's (W18).
    pub fn rank_intent(&self, c: &Caller<'_, B>, id: &IntentId, rank: i64) -> Result<(), Error> {
        self.intent_write(c, id, Action::IntentRank, |unit, _, row, mut intent| {
            open(row, &intent)?;
            intent.rank = projects::bounded_rank(row, rank)?;
            self.b.update_intent(O, unit, &intent)?;
            Ok(())
        })
    }

    /// W12 `intent delegate --machine`: draft; the machine registered and active. Which
    /// repositories the intent needs is not known yet and not checked (T2 is). The lead and
    /// the delegation note may be set with it. In the same unit, the system's notice to the
    /// teamlead that the intent is delegated to it (agents-cli.md 5.2): it waits for the
    /// teamlead's first start, which X1 claims.
    pub fn delegate(&self, c: &Caller<'_, B>, id: &IntentId, machine: &MachineId, lead: Option<&Model>, brief: Option<&str>) -> Result<(), Error> {
        self.intent_write(c, id, Action::IntentDelegate, |unit, _, row, mut intent| {
            draft(row, &intent)?;
            let target = match projects::machine(self.b, B::view(unit), machine)? {
                Some(m) if m.state == MachineState::Active => m,
                _ => return Err(Error::Invalid(Why::new("work.machine_not_active", format!("{row}: machine {machine} is not registered and active")).with("row", row.id).with("machine", &machine))),
            };
            if let Some(lead) = lead {
                model(lead)?;
                intent.lead = lead.clone();
            }
            if let Some(brief) = brief {
                intent.brief = Some(brief.to_string());
            }
            self.others.ready(B::view(unit), &target, &intent.lead.harness)?;
            intent.machine = Some(machine.clone());
            intent.state = IntentState::Delegated;
            self.b.update_intent(O, unit, &intent)?;
            self.posts.delegated(unit, &system()?, &channel(&intent), &intent.id)?;
            Ok(())
        })
    }

    /// An intent whose team has not finished goes on where it is: not on a removed machine.
    fn still_there(&self, view: &B::View<'_>, machine: &MachineId) -> Result<(), Error> {
        match projects::removed_name(self.b, view, machine)? {
            None => Ok(()),
            Some(name) => Err(Error::Invalid(Why::new("work.machine_removed",
                format!("{name} was removed. Supersede this intent and delegate its successor. Work that hasn’t been pushed stays on {name}.")).with("machine", &name))),
        }
    }

    fn in_open_project(&self, view: &B::View<'_>, row: &Row, intent: &Intent) -> Result<(), Error> {
        in_open_project(row, &found("project", &intent.project, projects::project(self.b, view, &intent.project)?)?)
    }

    /// W13 `intent start-again`: delegated; the team written by the intent's machine is
    /// neither `finished` nor `stopped` (nothing starts such a team); it is
    /// `failed`, or its teamlead is closed or stopped. A teamlead the user closed is the
    /// user's alone to start again, whatever the team's state. Raises `start_try`, which X1
    /// acts on. Returns the new `start_try`.
    pub fn start_team_again(&self, c: &Caller<'_, B>, id: &IntentId) -> Result<i64, Error> {
        self.intent_write(c, id, Action::IntentStartTeam, |unit, by, row, mut intent| {
            let view = B::view(unit);
            delegated(row, &intent)?;
            let machine = intent.machine.clone().ok_or_else(|| broken(format!("intent {id} is delegated to no machine")))?;
            let team = self.b.team(O, view, id, &machine)?;
            restart(row, id, team.as_ref(), by.agent.is_some(), || self.others.teamlead(view, &intent.project, id))?;
            self.still_there(view, &machine)?;
            intent.start_try = next(Some(intent.start_try), "the intent's start_try")?;
            intent.start_by = Some(by.by());
            self.b.update_intent(O, unit, &intent)?;
            Ok(intent.start_try)
        })
    }

    /// W13 `intent start-again --reopen [--machine M]`: more work in an intent whose team has
    /// finished, done or not (README 5.2). It goes on in the same intent, on its machine, or on
    /// `machine`, where the teamlead has a new conversation. The team is `working` at once, so
    /// a teamlead still open goes on as it is, and X1 starts one that has ended. In the same
    /// unit, the notice that says so. Returns the new `start_try`.
    pub fn reopen(&self, c: &Caller<'_, B>, id: &IntentId, machine: Option<&MachineId>) -> Result<i64, Error> {
        self.intent_write(c, id, Action::IntentStartTeam, |unit, by, row, mut intent| {
            let view = B::view(unit);
            if intent.state != IntentState::Done {
                delegated(row, &intent)?;
            }
            let old = intent.target_machine()?.clone();
            let team = self.b.team(O, view, id, &old)?;
            let mut team = finished(row, id, team.as_ref())?.clone();
            self.in_open_project(view, row, &intent)?;
            let handoff = team.handoff.as_ref().ok_or_else(|| broken(format!("a finished team of intent {id} without a handoff")))?;
            let mut text = format!("This intent is open again: there is more work to do in it. Run `workriver brief` first: the goal and the project's rules may have changed. This is not a failure, and what the team finished stays done. The new work is in this channel, or comes next. Add its tasks as before, in a new line or in one you reopen. Your workers are closed: start new ones, under new names. When the new work is done, run `workriver team finish` again. If you do not remember this intent, read the last handoff with `workriver chat show {handoff}`: the brief does not show it.");
            let stays = found("machine", &old, projects::machine(self.b, view, &old)?)?;
            match machine.filter(|m| **m != old) {
                None if stays.state == MachineState::Removed => return Err(projects::removed(&old)),
                None => {}
                Some(to) => {
                    if projects::removed_name(self.b, view, to)?.is_some() {
                        return Err(projects::removed(to));
                    }
                    let target = projects::registered(self.b, view, to)?;
                    self.others.ready(view, &target, &intent.lead.harness)?;
                    self.others.move_teamlead(unit, row, &intent.project, id, to)?;
                    self.b.leave_lines_of(O, unit, id)?;
                    intent.machine = Some(to.clone());
                    text += &format!("\n\nYou now run on {}, in a new conversation. Worktrees and work that was not pushed stay on {}.", target.name, stays.name);
                }
            }
            intent.state = IntentState::Delegated;
            intent.start_try = next(Some(intent.start_try), "the intent's start_try")?;
            intent.start_by = Some(by.by());
            self.b.update_intent(O, unit, &intent)?;
            team.state = TeamState::Working;
            team.fail_reason = None;
            self.b.update_team(O, unit, &team)?;
            self.posts.lead_told(unit, &system()?, &channel(&intent), id, &text)?;
            Ok(intent.start_try)
        })
    }

    /// W14 `intent abandon`: draft or delegated. A delegated one's teamlead is told in the
    /// intent's channel, in the same unit; its team is stopped by X2 on its machine.
    pub fn abandon(&self, c: &Caller<'_, B>, id: &IntentId, note: Option<&str>) -> Result<(), Error> {
        self.intent_write(c, id, Action::IntentAbandon, |unit, by, row, intent| {
            open(row, &intent)?;
            self.end(unit, &by, intent, note, None)
        })
    }

    /// W15 `intent supersede`: in one unit, the old intent (draft or delegated) is abandoned,
    /// with W14's message, and the new one made in its project, with `supersedes`. Returns
    /// the new one.
    pub fn supersede(&self, c: &Caller<'_, B>, old: &IntentId, new: &NewIntent, note: Option<&str>) -> Result<IntentId, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let before = self.intent(view, old)?;
            let target = Target::intent(&before.project, old).and(Target::project(&before.project));
            let row = authorize(&p, Action::IntentSupersede, &target)?;
            open(row, &before)?;
            let by = acting(&p)?;
            let after = self.make(view, &before.project, new, Some(&before))?;
            self.b.insert_intent(O, unit, &after)?;
            self.others.make_teamlead(unit, &after.project, &after.id)?;
            self.end(unit, &by, before, note, Some(&after.id))?;
            Ok(after.id)
        })
    }

    /// W16 `intent split`: a new intent made in the source's project with `split_from`; the
    /// source delegated. While the source takes work its teamlead is told that the part is the
    /// new one's, which it may read (R4). Nothing is checked of its letting go (README 7.2).
    pub fn split(&self, c: &Caller<'_, B>, source: &IntentId, new: &NewIntent) -> Result<IntentId, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let from = self.intent(view, source)?;
            let target = Target::project(&from.project).and(Target::intent(&from.project, source));
            let row = authorize(&p, Action::IntentSplit, &target)?;
            delegated(row, &from)?;
            let mut intent = self.make(view, &from.project, new, None)?;
            intent.split_from = Some(source.clone());
            self.b.insert_intent(O, unit, &intent)?;
            self.others.make_teamlead(unit, &intent.project, &intent.id)?;
            if takes_work(&from, self.b.teams_of(O, B::view(unit), std::slice::from_ref(source))?.first()) {
                let new = &intent.id;
                let text = format!("A part of this intent is now that of intent {new}, which was split from this one. Read its title and goal with `workriver intent show {new}`. Stop what you and your workers have begun of that part, and begin none of it. If it is unclear where the part ends, ask the manager.");
                self.posts.lead_told(unit, &system()?, &channel(&from), source, &text)?;
            }
            Ok(intent.id)
        })
    }

    /// W17 `intent done` (README 5.1): delegated; the team written by the intent's machine is
    /// `finished`, with its handoff; every agent of the intent is closed; and no approval of
    /// them is pending.
    pub fn done(&self, c: &Caller<'_, B>, id: &IntentId, note: Option<&str>) -> Result<(), Error> {
        self.intent_write(c, id, Action::IntentDone, |unit, _, row, mut intent| {
            let view = B::view(unit);
            delegated(row, &intent)?;
            let machine = intent.machine.clone().ok_or_else(|| broken(format!("intent {id} is delegated to no machine")))?;
            let team = self.b.team(O, view, id, &machine)?;
            finishable(row, id, team.as_ref(), self.others, view)?;
            intent.state = IntentState::Done;
            // Done a second time without one, it keeps what the first said.
            if let Some(note) = note {
                intent.close_note = Some(note.to_string());
            }
            self.b.update_intent(O, unit, &intent)?;
            Ok(())
        })
    }

    // --- the team (T1; its reactions X1 and X2 are below) ---

    /// T1 `team finish --handoff-file` (README 5.2): the teamlead; the team working; every
    /// task delivered, dropped or answered; every line closed or dropped; no approval of its
    /// agents awaiting the user; every worker closed (a launch under way counts as a live worker);
    /// every merge request with a result or withdrawn; a handoff. Writes the handoff in the
    /// intent's channel to the manager and finishes the team, in one unit. Returns the
    /// handoff.
    pub fn finish_team(&self, c: &Caller<'_, B>, id: &IntentId, handoff: &str) -> Result<MessageId, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let intent = self.intent(view, id)?;
            let row = authorize(&p, Action::TeamFinish, &Target::intent(&intent.project, id))?;
            require_on_machine(&p, intent.target_machine()?, row)?;
            let by = acting(&p)?;
            let mut team = self.working(view, row, &intent)?;
            nonempty("the handoff", handoff)?;
            if let Some(t) = self.b.unsettled_task(O, view, id)? {
                return Err(Error::Invalid(format!("{row}: task {} is {:?}", t.no, t.state).into()));
            }
            if let Some(l) = self.b.open_line(O, view, id)? {
                return Err(Error::Invalid(format!("{row}: line {} is open", l.no).into()));
            }
            let agents = self.others.agents_of(view, id)?;
            for a in &agents {
                if self.others.unanswered_approval(view, &a.agent.id)? {
                    return Err(Error::Invalid(format!("{row}: a pending approval of the team's agents awaits the user's answer").into()));
                }
            }
            if let Some(a) = agents.iter().find(|a| a.agent.role == Role::Worker && !a.closed()) {
                return Err(Error::Invalid(format!("{row}: worker {} is not closed ({:?})", a.agent.id, a.life).into()));
            }
            if merges::unsettled(self.b, view, id)? {
                return Err(Error::Invalid(format!("{row}: a merge request of the intent has no result and is not withdrawn").into()));
            }
            let message = self.posts.team_finished(unit, by.poster()?, &channel(&intent), &team.id, handoff)?;
            team.handoff = Some(message.clone());
            team.state = TeamState::Finished;
            self.b.update_team(O, unit, &team)?;
            Ok(message)
        })
    }

    // --- lines (T2-T4) ---

    /// T2 `line add`: the teamlead; the team working. A line names its repository, which
    /// must be of the intent's project and active, and for a local path on this machine; its
    /// branch and the base that is made from.
    pub fn add_line(&self, c: &Caller<'_, B>, intent: &IntentId, new: &NewLine) -> Result<LineId, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let i = self.intent(view, intent)?;
            let repository = new.repository.as_ref().map(|r| projects::repository(self.b, view, r)?.ok_or_else(|| Error::Missing(format!("repository {r}").into()))).transpose()?;
            let target = Target::intent(&i.project, intent).and(Target::project(repository.as_ref().map_or(&i.project, |r| &r.project)));
            let row = authorize(&p, Action::LineWrite, &target)?;
            require_on_machine(&p, i.target_machine()?, row)?;
            self.working(view, row, &i)?;
            nonempty("the title", &new.title)?;
            let Some(r) = &repository else {
                let some = projects::repositories(self.b, view, c, &i.project)?.iter().any(|r| r.state == RepositoryState::Active);
                return Err(Error::Invalid(format!("{row}: {}", if some {
                    "a line is in a repository: give it with --repository; `workriver brief` lists the project's"
                } else {
                    "a line is in a repository and this project has none: ask the user to add one to the project, which only the user can, then add the line"
                }).into()));
            };
            self.usable(row, i.target_machine()?, r)?;
            nonempty("the base", &new.base)?;
            own_branch(row, &new.branch, &new.base, true)?;
            plain_names(row, Some(&new.branch), Some(&new.base))?;
            let line = Line {
                id: LineId::new(),
                intent: intent.clone(),
                no: next(self.b.last_line_no(O, view, intent)?, "the intent's line number")?,
                title: new.title.clone(),
                repository: r.id.clone(),
                branch: new.branch.clone(),
                base: new.base.clone(),
                worktree: new.worktree.clone(),
                state: LineState::Open,
                handoff: None,
                purpose: new.purpose.as_deref().and_then(said),
                ended: None,
            };
            self.b.insert_line(O, unit, &line)?;
            Ok(line.id)
        })
    }

    /// T2: a repository a line on this machine may be in: active, and for a local path,
    /// this machine's.
    fn usable(&self, row: &Row, target: &MachineId, r: &projects::Repository) -> Result<(), Error> {
        if r.state != RepositoryState::Active {
            return Err(Error::Invalid(format!("{row}: repository {} is removed", r.name).into()));
        }
        self.within_reach(row, target, r)
    }

    /// A repository that is a path on a machine is that machine's alone.
    fn within_reach(&self, row: &Row, target: &MachineId, r: &projects::Repository) -> Result<(), Error> {
        if let Source::Local { machine, .. } = &r.source
            && machine != target
        {
            return Err(Error::Invalid(format!(
                "{row}: repository {} is a local path on machine {machine}; a line in it is made only by a team on that machine, and this is machine {}",
                r.name, target
            ).into()));
        }
        Ok(())
    }

    /// A line of this machine's team, its intent, and the row that allows `action` on it.
    fn line_unit<T: serde::Serialize>(&self, c: &Caller<'_, B>, id: &LineId, action: Action, f: impl Fn(&mut B::Unit<'_>, Acting, &Row, Intent, Line) -> Result<T, Error>) -> Result<T, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let line = found("line", id, self.b.line(O, view, id)?)?;
            let intent = self.intent(view, &line.intent)?;
            let mut target = Target::intent(&intent.project, &intent.id);
            if action == Action::LineWrite {
                target = target.and(Target::project(&intent.project));
            }
            let row = authorize(&p, action, &target)?;
            // The user's row (W41) is of no machine.
            if p.who() != Who::User {
                require_on_machine(&p, intent.target_machine()?, row)?;
            }
            self.working(view, row, &intent)?;
            let by = acting(&p)?;
            f(unit, by, row, intent, line)
        })
    }

    /// T2 `line edit`: its title, purpose, branch, base or worktree; its repository stays, and must
    /// still be usable here. Branch and base stay while it has a merge gate: what the user is asked,
    /// or said, is of them.
    pub fn edit_line(&self, c: &Caller<'_, B>, id: &LineId, edit: &LineEdit) -> Result<(), Error> {
        self.line_unit(c, id, Action::LineWrite, |unit, _, row, intent, mut line| {
            let r = &line.repository;
            self.usable(row, intent.target_machine()?, &found("repository", r, projects::repository(self.b, B::view(unit), r)?)?)?;
            if let Some(title) = &edit.title {
                nonempty("the title", title)?;
                line.title = title.clone();
            }
            if let Some(purpose) = &edit.purpose {
                line.purpose = said(purpose);
            }
            let was = (line.branch.clone(), line.base.clone());
            line.branch = edit.branch.clone().unwrap_or(line.branch);
            line.base = edit.base.clone().unwrap_or(line.base);
            if (&line.branch, &line.base) != (&was.0, &was.1) && let Some(gate) = self.b.merge_gates(O, B::view(unit), id)?.last() {
                return Err(Error::Invalid(format!("{row}: line {} has merge gate {}, so its branch and base stay as the user was shown them. For another target make a new line; a gate without an answer can be dropped", line.no, gate.id).into()));
            }
            nonempty("the base", &line.base)?;
            // A branch kept as it is is not named again.
            own_branch(row, &line.branch, &line.base, edit.branch.is_some())?;
            plain_names(row, edit.branch.as_deref(), edit.base.as_deref())?;
            line.worktree = edit.worktree.clone().or(line.worktree);
            self.b.update_line(O, unit, &line)?;
            Ok(())
        })
    }

    /// T3 `line close --handoff-file`: the line open; writes the handoff in the intent's
    /// channel to the manager and keeps its id. Returns the handoff.
    pub fn close_line(&self, c: &Caller<'_, B>, id: &LineId, handoff: &str) -> Result<MessageId, Error> {
        self.line_unit(c, id, Action::LineEnd, |unit, by, row, intent, line| {
            still_open(row, &line)?;
            nonempty("the handoff", handoff)?;
            let message = self.posts.line_closed(unit, by.poster()?, &channel(&intent), &line.id, handoff)?;
            self.b.end_line(O, unit, id, LineState::Closed, &by.by(), Some(&message), None)?;
            Ok(message)
        })
    }

    /// T3 `line drop`: the teamlead; W41: the user; with why; the line open. Its branch is not merged
    /// and its tasks stay. The teamlead is told of the user's.
    pub fn drop_line(&self, c: &Caller<'_, B>, id: &LineId, why: &str) -> Result<(), Error> {
        let why = clean(why);
        let why = why.trim();
        self.line_unit(c, id, Action::LineDrop, |unit, by, row, intent, line| {
            let user = by.by() == By::Human;
            // The same again, after an answer that did not arrive.
            if user && line.ended.as_ref().is_some_and(|e| e.by == By::Human && e.why.as_deref() == Some(why)) {
                return Ok(());
            }
            still_open(row, &line)?;
            if shows_nothing(why) {
                return Err(Error::Invalid(Why::new("work.end_without_reason", "ending a line needs a reason: `workriver line drop LINE --text WHY`")));
            }
            self.b.end_line(O, unit, id, LineState::Dropped, &by.by(), None, Some(why))?;
            if user {
                let at = self.b.line(O, B::view(unit), id)?.and_then(|l| l.ended).ok_or_else(|| broken(format!("line {id} was ended and does not say when")))?.at;
                let text = format!("The user ended line {id} at {at}. This does not merge its branch. Its tasks stay as they are: drop those no longer needed. The user's reason:\n\n{why}");
                self.posts.lead_told(unit, &system()?, &channel(&intent), &intent.id, &text)?;
            }
            Ok(())
        })
    }

    /// T4 `line reopen`: the line closed (a returned merge, or more work in it); its repository
    /// within reach of the machine the intent is on, which may be another than when it closed.
    pub fn reopen_line(&self, c: &Caller<'_, B>, id: &LineId) -> Result<(), Error> {
        self.line_unit(c, id, Action::LineReopen, |unit, _, row, intent, mut line| {
            if line.state != LineState::Closed {
                return Err(Error::Invalid(format!("{row}: line {} is {:?}, not closed", line.no, line.state).into()));
            }
            let r = &line.repository;
            self.within_reach(row, intent.target_machine()?, &found("repository", r, projects::repository(self.b, B::view(unit), r)?)?)?;
            line.state = LineState::Open;
            // The message stays in the channel; it is no longer what this line was closed with.
            line.handoff = None;
            self.b.update_line(O, unit, &line)?;
            Ok(())
        })
    }

    // --- tasks (T5-T11) ---

    /// T5 `task add`: the teamlead; T5a, a gate put before a task (`blocks`): also that task's agent,
    /// never a blind one; the team working. Posts the record card that is the
    /// root of the task's thread. Its line, the tasks it comes after and the task it
    /// reviews are of its intent; its kind says what else it may have (`kinds`); a cause is
    /// an accepted finding of its intent, which names this task as its fix when it names none
    /// yet.
    pub fn add_task(&self, c: &Caller<'_, B>, intent: &IntentId, new: &NewTask) -> Result<TaskId, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let i = self.intent(view, intent)?;
            let held = new.blocks.as_ref().map(|t| found("task", t, self.b.task(O, view, t)?)).transpose()?;
            let row = match &held {
                Some(t) => authorize(&p, Action::TaskBlock, &task_target(&i, t))?,
                None => authorize(&p, Action::TaskWrite, &Target::intent(&i.project, intent))?,
            };
            require_on_machine(&p, i.target_machine()?, row)?;
            self.working(view, row, &i)?;
            nonempty("the title", &new.title)?;
            let of_intent = |what: &str, of: &IntentId| -> Result<(), Error> {
                if of != intent { Err(Error::Invalid(format!("{row}: {what} is of another intent").into())) } else { Ok(()) }
            };
            if let Some(t) = &held {
                of_intent("the task it is put before", &t.intent)?;
                may_hold(row, new, t)?;
            }
            let line = match (&held, &new.line) {
                (Some(t), _) => t.line.clone(),
                (None, Some(l)) => {
                    of_intent("the line", &found("line", l, self.b.line(O, view, l)?)?.intent)?;
                    l.clone()
                }
                (None, None) => return Err(Error::Invalid(format!("{row}: a task is on a line: give it with --line; `workriver line add` makes one").into())),
            };
            let subkind = new.kind.subkind(new.subkind.as_deref()).map_err(|why| Error::Invalid(format!("{row}: {why}").into()))?;
            if subkind.as_deref() == Some(kinds::MERGE) {
                self.may_ask_to_merge(view, row, &line, new.commit.as_deref())?;
            } else if new.commit.is_some() {
                return Err(Error::Invalid(format!("{row}: only a merge gate takes --commit").into()));
            }
            if new.blind && !new.kind.may_be_blind() {
                return Err(Error::Invalid(format!("{row}: blind is for looking at work without being told about it: a review, tests, research or design task").into()));
            }
            if new.reviews.is_some() && new.kind != Kind::Review {
                return Err(Error::Invalid(format!("{row}: only a review reviews a task").into()));
            }
            let (mut reviews, mut reads) = (None, None);
            if let Some(t) = &new.reviews {
                if let Some(task) = self.b.task(O, view, t)? {
                    of_intent("the reviewed task", &task.intent)?;
                    reviews = Some(t.clone());
                } else {
                    let output = MessageId::parse(t.as_str()).ok().map(|o| self.b.output(O, view, &o)).transpose()?.flatten();
                    let output = found("task or output", t, output)?;
                    of_intent("the reviewed output", &output.intent)?;
                    reads = Some(output.id);
                }
            }
            for t in &new.after {
                let before = found("task", t, self.b.task(O, view, t)?)?;
                of_intent("a task it comes after", &before.intent)?;
            }
            let mut causes: Vec<FindingId> = Vec::new();
            for f in &new.causes {
                let finding = found("finding", f, self.b.finding(O, view, f)?)?;
                of_intent("the finding", &found("task", &finding.task, self.b.task(O, view, &finding.task)?)?.intent)?;
                if !finding.state.leads_to_work() {
                    return Err(Error::Invalid(format!("{row}: finding {f} is {:?}, not accepted", finding.state).into()));
                }
                if !causes.contains(f) {
                    causes.push(f.clone());
                }
            }
            let id = TaskId::new();
            let no = next(self.b.last_task_no(O, view, intent)?, "the intent's task number")?;
            let sys = system()?;
            let by = acting(&p)?;
            let thread_root = self.posts.task_made(unit, &sys, &channel(&i), &id)?;
            let task = Task {
                id: id.clone(),
                intent: intent.clone(),
                no,
                line,
                kind: new.kind,
                subkind,
                title: new.title.clone(),
                text: new.text.clone(),
                state: TaskState::Todo,
                made_by: Some(by.by()),
                times: Times::default(),
                agent: None,
                blind: new.blind,
                thread_root,
                reviews,
                reviewed_sha: new.commit.clone(),
                options: new.options.clone(),
                blocks: new.blocks.clone(),
                causes,
                asked: None,
                ran_model: None,
                delivery: None,
                counted: None,
                result: None,
                picked: None,
                answer: None,
                card: None,
                dropped: None,
            };
            self.b.insert_task(O, unit, &task)?;
            let mut after = new.after.clone();
            after.sort();
            after.dedup();
            for a in &after {
                self.b.put_dep(O, unit, &id, a, Some(a) == new.after.first())?;
            }
            if let Some(t) = &held {
                self.b.put_dep(O, unit, &t.id, &id, false)?;
                self.tell_of_hold(unit, &by, &i, t, &task)?;
            }
            if let Some(output) = reads {
                self.b.give(O, unit, &id, Use::Review, &[output])?;
            }
            self.give(unit, row, &task, Some(&new.inputs), Some(&new.revises))?;
            if !task.options.is_empty() {
                self.may_offer(B::view(unit), row, &task)?;
            }
            // What follows a question depends on the pick.
            for before in after.iter().chain(&task.reviews) {
                if let Some(t) = self.b.task(O, B::view(unit), before)?.filter(|t| !t.options.is_empty() && matches!(t.state, TaskState::Todo | TaskState::Waiting)) {
                    return Err(Error::Invalid(format!("{row}: task {} asks the user to choose; add what follows once it is answered", t.no).into()));
                }
            }
            Ok(id)
        })
    }

    /// Tells of a gate just put before `held`, in that task's thread: the teamlead when its agent
    /// did, the agent when the teamlead did.
    fn tell_of_hold(&self, unit: &mut B::Unit<'_>, by: &Acting, intent: &Intent, held: &Task, gate: &Task) -> Result<(), Error> {
        let (t, g) = (&held.id, &gate.id);
        let (to, said) = if by.who == Who::Teamlead {
            let Some(agent) = self.waiting(B::view(unit), intent, held)? else { return Ok(()) };
            (Some(agent.agent), format!("I put gate {g} before your task {t}: the user is asked first, and the answer is sent to you. Meanwhile do what does not need it."))
        } else {
            (None, format!("I am stuck on task {t} and put gate {g} before it. The user's answer is sent to me, not to you; to read it: `workriver task show {g}`."))
        };
        self.posts.task_told(unit, by.poster()?, &thread(intent, held), g, RecordKind::TaskHeld, to.as_ref(), &format!("{said} It asks the user:\n\n{}", gate.title))?;
        Ok(())
    }

    /// The agent that hears of a gate put before `held`: the one on that task while it is `todo` or
    /// `doing`. None: there is none, it is closed, or the task is the teamlead's own. A blind worker is told of no gate.
    fn waiting(&self, view: &B::View<'_>, intent: &Intent, held: &Task) -> Result<Option<AgentFacts>, Error> {
        let Some(id) = held.agent.as_ref().filter(|_| !held.blind && matches!(held.state, TaskState::Todo | TaskState::Doing)) else { return Ok(None) };
        let a = self.others.agent(view, id)?.ok_or_else(|| broken(format!("the agent {id} of task {} is not here", held.id)))?;
        Ok((!a.closed() && !a.close_owed() && a.agent.id != self.others.teamlead(view, &intent.project, &intent.id)?.agent.id).then_some(a))
    }

    /// The task a gate was put before.
    fn held(&self, view: &B::View<'_>, gate: &Task) -> Result<Option<Task>, Error> {
        gate.blocks.as_ref().map(|t| self.b.task(O, view, t)?.ok_or_else(|| broken(format!("task {t}, which gate {} was put before, is not here", gate.id)))).transpose()
    }

    /// T5: a merge gate asks about one full commit of a line that may be merged, and is not made while
    /// another asks about it, after a yes to it, or beside a request for it that is open.
    fn may_ask_to_merge(&self, view: &B::View<'_>, row: &Row, line: &LineId, commit: Option<&str>) -> Result<(), Error> {
        let refuse = |why: String| Err(Error::Invalid(format!("{row}: {why}").into()));
        let Some(commit) = commit else { return refuse("a merge gate names the commit it asks about: --commit SHA, the full id".into()) };
        require_commit("the commit to merge", commit)?;
        let line = found("line", line, self.b.line(O, view, line)?)?;
        let no = line.no;
        if is_spike(&line.branch) {
            return refuse(format!("{} is a spike's branch; a spike is never merged", line.branch));
        }
        if line.state == LineState::Dropped {
            return refuse(format!("line {no} is dropped: no merge of it can be requested any more"));
        }
        match asked_to_merge(&self.b.merge_gates(O, view, &line.id)?, commit).map(|g| (&g.id, g.result)) {
            Some((gate, None)) => return refuse(format!("gate {gate} already asks about {commit} on line {no}: workriver task show {gate}. To ask in another way, drop it first")),
            Some((gate, Some(GateResult::Done))) => return refuse(format!("the user already said yes to merging {commit} on line {no}, in gate {gate}. Request the merge, unless a request for it is open already")),
            Some((_, Some(_))) | None => {}
        }
        match merges::outstanding(self.b, view, &line, commit)? {
            Some(request) => refuse(format!("merge request {request} for {commit} on line {no} has no result. Withdraw it before you ask: workriver merge withdraw {request}")),
            None => Ok(()),
        }
    }

    /// What T5 asks of a task whose options were given, once it is written: that it is a `decide`
    /// gate, whose list may be emptied; else a good list. Only the task the gate was put before
    /// may already depend on it; any other follow-up depends on the pick.
    fn may_offer(&self, view: &B::View<'_>, row: &Row, task: &Task) -> Result<(), Error> {
        let refuse = |why: String| Err(Error::Invalid(format!("{row}: {why}").into()));
        if task.kind != Kind::Gate || task.subkind.as_deref() != Some(kinds::DECIDE) {
            return refuse("options are for a decide gate: --kind gate --gate decide --option ID=LABEL".into());
        }
        if task.options.is_empty() {
            return Ok(());
        }
        if let Some(why) = options::wrong(&task.options) {
            return refuse(why);
        }
        let mut open = self.b.tasks(O, view, &task.intent)?;
        open.retain(|t| t.state != TaskState::Dropped);
        let after = self.b.deps_of(O, view, &open.iter().map(|t| t.id.clone()).collect::<Vec<_>>())?;
        match open.iter().find(|t| t.reviews.as_ref() == Some(&task.id) || (task.blocks.as_ref() != Some(&t.id) && after.iter().any(|(of, before, _)| *of == t.id && *before == task.id))) {
            Some(t) => refuse(format!("task {} follows it already; what follows a question is added once it is answered", t.no)),
            None => Ok(()),
        }
    }

    /// A task of this machine's team, its intent, and the row that allows `action` on
    /// `target`, made from them.
    fn task_unit<T: serde::Serialize>(
        &self,
        c: &Caller<'_, B>,
        id: &TaskId,
        action: Action,
        target: impl Fn(&B::View<'_>, &Intent, &Task) -> Result<Target, Error>,
        f: impl Fn(&mut B::Unit<'_>, Acting, &Row, Intent, Task) -> Result<T, Error>,
    ) -> Result<T, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let (row, intent, task) = self.allowed(view, &p, id, action, &target)?;
            let by = acting(&p)?;
            f(unit, by, row, intent, task)
        })
    }

    fn allowed(&self, view: &B::View<'_>, p: &Principal<'_>, id: &TaskId, action: Action, target: impl Fn(&B::View<'_>, &Intent, &Task) -> Result<Target, Error>) -> Result<(&'static Row, Intent, Task), Error> {
        let task = found("task", id, self.b.task(O, view, id)?)?;
        let intent = self.intent(view, &task.intent)?;
        let row = authorize(p, action, &target(view, &intent, &task)?)?;
        // The user's rows (W38, W39) are of no machine.
        if p.who() != Who::User {
            require_on_machine(p, intent.target_machine()?, row)?;
        }
        Ok((row, intent, task))
    }

    fn plain(_: &B::View<'_>, intent: &Intent, task: &Task) -> Result<Target, Error> {
        Ok(task_target(intent, task))
    }

    /// T5 `task edit`: its title, text, options, inputs or what it is to change, until it is started or, a gate, waits: from then it is
    /// added to (T10); the team working.
    pub fn edit_task(&self, c: &Caller<'_, B>, id: &TaskId, edit: &TaskEdit) -> Result<(), Error> {
        self.task_unit(c, id, Action::TaskWrite, Self::plain, |unit, _, row, intent, mut task| {
            self.working(B::view(unit), row, &intent)?;
            if task.state != TaskState::Todo {
                return Err(Error::Invalid(format!("{row}: task {} is {:?}: what it asks is not rewritten any more; add to it with `workriver task note`", task.no, task.state).into()));
            }
            if let Some(title) = &edit.title {
                nonempty("the title", title)?;
                task.title = title.clone();
            }
            if let Some(text) = &edit.text {
                task.text = text.clone();
            }
            if task.blocks.is_some() && edit.inputs.as_ref().is_some_and(|i| !i.is_empty()) {
                return Err(Error::Invalid(format!("{row}: a gate put before a task has no input: a question about an output is a gate of its own").into()));
            }
            if let Some(options) = &edit.options {
                task.options = options.clone();
            }
            self.b.update_task(O, unit, &task)?;
            if edit.options.is_some() {
                self.may_offer(B::view(unit), row, &task)?;
            }
            self.give(unit, row, &task, edit.inputs.as_deref(), edit.revises.as_deref())
        })
    }

    /// T6 `task assign`: the teamlead; the task and the agent both of its intent; the team
    /// working; the agent not closed and on this machine; the task `todo` or `doing` and not
    /// a gate; neither is blind (a blind task's worker is made for it by T6a, and a blind
    /// worker has its one task). Posts "assigned to you" in the task's thread to the agent; before
    /// it, when another agent had the task, to that one that it is no longer its own, unless it is
    /// closed or gives it away itself. Nothing of that agent is stopped.
    pub fn assign(&self, c: &Caller<'_, B>, id: &TaskId, agent: &AgentId) -> Result<(), Error> {
        let target = |view: &B::View<'_>, intent: &Intent, task: &Task| -> Result<Target, Error> {
            let a = found("agent", agent, self.others.agent(view, agent)?)?;
            Ok(Target { agent: Some(a.agent), ..task_target(intent, task) })
        };
        self.task_unit(c, id, Action::TaskAssign, target, |unit, by, row, intent, mut task| {
            let view = B::view(unit);
            self.working(view, row, &intent)?;
            let a = found("agent", agent, self.others.agent(view, agent)?)?;
            if task.kind == Kind::Gate {
                return Err(Error::Invalid(format!("{row}: a gate is the user's and has no agent").into()));
            }
            if !matches!(task.state, TaskState::Todo | TaskState::Doing) {
                return Err(Error::Invalid(format!("{row}: task {} is {:?}", task.no, task.state).into()));
            }
            if a.closed() {
                return Err(Error::Invalid(format!("{row}: agent {agent} is closed").into()));
            }
            if a.agent.machine != intent.machine {
                return Err(Error::Invalid(format!("{row}: agent {agent} is not on this machine").into()));
            }
            if task.blind {
                return Err(Error::Invalid(format!("{row}: a blind task is given only to a worker made for it (T6a)").into()));
            }
            if a.blind.is_some() {
                return Err(Error::Invalid(format!("{row}: agent {agent} is a blind worker; it has its one task").into()));
            }
            let former = match task.agent.replace(agent.clone()).filter(|f| f != agent && Some(f) != by.agent.as_ref()) {
                Some(f) => Some(found("agent", &f, self.others.agent(view, &f)?)?).filter(|f| !f.closed()),
                None => None,
            };
            self.b.update_task(O, unit, &task)?;
            let place = thread(&intent, &task);
            if let Some(former) = former {
                self.posts.given_away(unit, by.poster()?, &place, &task.id, &former.agent)?;
            }
            self.posts.assigned(unit, by.poster()?, &place, &task.id, &a.agent)?;
            Ok(())
        })
    }

    /// T6a `task assign TASK --new NAME --harness H [--model M] [--dir D]`: the teamlead, in its
    /// intent; the team working; the task blind, `todo` or `doing`, with no agent yet
    /// (once assigned it keeps that worker, even closed). One unit: `agents`' claim of a worker
    /// made for this task (its row `starting`, refused as T14 refuses), the task's agent, and
    /// "assigned to you" in its thread to it. Returns the new worker.
    pub fn assign_new(&self, c: &Caller<'_, B>, id: &TaskId, new: &NewWorker) -> Result<AgentId, Error> {
        self.task_unit(c, id, Action::TaskAssignNew, Self::plain, |unit, by, row, intent, mut task| {
            self.working(B::view(unit), row, &intent)?;
            if !task.blind || !matches!(task.state, TaskState::Todo | TaskState::Doing) || task.agent.is_some() {
                return Err(Error::Invalid(format!("{row}: task {} is not a blind task waiting for its worker", task.no).into()));
            }
            let lead = by.agent.clone().ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            let made = self.others.claim_worker(unit, row, &intent.project, &intent.id, new, &lead, &task.id)?;
            let a = found("agent", &made, self.others.agent(B::view(unit), &made)?)?;
            task.agent = Some(made.clone());
            self.b.update_task(O, unit, &task)?;
            self.posts.assigned(unit, by.poster()?, &thread(&intent, &task), &task.id, &a.agent)?;
            Ok(made)
        })
    }

    /// T7 `task drop`: the teamlead; W38: the user; T7a, a gate put before a task: the worker that put it; with why; the team working; not delivered (a
    /// gate: not answered). The teamlead is told of the user's, and its agent of either, which is
    /// not stopped. The findings it answers stay as they are.
    pub fn drop_task(&self, c: &Caller<'_, B>, id: &TaskId, why: &str) -> Result<Vec<TaskId>, Error> {
        let why = clean(why);
        let why = why.trim();
        // What a worker may drop is what it put before a task.
        let target = |_: &B::View<'_>, intent: &Intent, task: &Task| {
            let maker = task.made_by.as_ref().filter(|_| task.blocks.is_some()).and_then(|by| match by { By::Agent(a) => Some(a.clone()), _ => None });
            Ok(Target::task(&intent.project, &intent.id, TaskRef { id: task.id.clone(), agent: maker }))
        };
        self.task_unit(c, id, Action::TaskDrop, target, |unit, by, row, intent, task| {
            let user = by.by() == By::Human;
            // The same again, after an answer that did not arrive.
            if user && task.dropped.as_ref().is_some_and(|d| d.by == By::Human && d.why == why) {
                return Ok(gates_left(self.b, B::view(unit), id)?);
            }
            delegated(row, &intent)?;
            self.working(B::view(unit), row, &intent)?;
            if matches!(task.state, TaskState::Delivered | TaskState::Answered | TaskState::Dropped) {
                return Err(Error::Invalid(Why::new("work.task_over", format!("{row}: task {} is {:?}; only work not done yet is dropped", task.no, task.state))));
            }
            if shows_nothing(why) {
                return Err(Error::Invalid(Why::new("work.drop_without_reason", "dropping a task needs a reason: `workriver task drop TASK --reason WHY`")));
            }
            self.b.drop_task(O, unit, id, &by.by(), why)?;
            let at = self.b.task(O, B::view(unit), id)?.and_then(|t| t.dropped).ok_or_else(|| broken(format!("task {id} was dropped and does not say when")))?.at;
            if task.kind == Kind::Gate {
                self.gate_over(unit, &intent, id)?;
            }
            if let Some(held) = self.held(B::view(unit), &task)? {
                self.tell_of_release(unit, &by, &intent, &task, &held, &at, why)?;
                return Ok(Vec::new());
            }
            let left = gates_left(self.b, B::view(unit), id)?;
            let said = format!("{} dropped this task at {at}. It is no longer needed", if user { "The user" } else { "The teamlead" });
            let stop = "stop working on it and do not deliver it; keep what you committed.";
            // A blind worker reads all of its thread: that a gate waits is told where it does not read.
            let still = if task.blind { String::new() } else { still_asked(&left) };
            let plan = format!("Plan again what comes after it, a gate above all: it does not come to wait after a dropped task.{still}");
            self.tell_of_task(unit, &by, &intent, &task, RecordKind::TaskDropped, |to| match to {
                Hears::Agent => Some(format!("{said}: {stop}\n\n{why}")),
                Hears::Both => Some(format!("{said}: {stop} {plan}\n\n{why}")),
                Hears::Lead(Its::Told) => Some(format!("{said}; its agent is told to stop. {plan}\n\n{why}")),
                Hears::Lead(Its::Closed) => Some(format!("{said}; its agent is closed and is not told. {plan}\n\n{why}")),
                Hears::Lead(Its::None) => Some(format!("{said}. {plan}\n\n{why}")),
            })?;
            if task.blind && user && !left.is_empty() {
                let text = format!("The user dropped the blind task {id}.{}", still_asked(&left));
                self.posts.task_told(unit, &system()?, &channel(&intent), id, RecordKind::TaskDropped, None, &text)?;
            }
            Ok(left)
        })
    }

    /// Tells that `gate`, put before `held`, was dropped, in its thread: the agent that waits and the
    /// teamlead, each unless it did it.
    fn tell_of_release(&self, unit: &mut B::Unit<'_>, by: &Acting, intent: &Intent, gate: &Task, held: &Task, at: &str, why: &str) -> Result<(), Error> {
        let system = system()?;
        let who = match (&by.agent, by.who) {
            (None, _) => "The user".to_string(),
            (Some(_), Who::Teamlead) => "The teamlead".to_string(),
            (Some(a), _) => format!("Agent {a}"),
        };
        let poster = if by.agent.is_none() { &system } else { by.poster()? };
        let said = format!("{who} dropped gate {} at {at}: task {} does not wait for it any more.", gate.id, held.id);
        let place = thread(intent, gate);
        if let Some(a) = self.waiting(B::view(unit), intent, held)?.filter(|a| Some(&a.agent.id) != by.agent.as_ref()) {
            self.posts.task_told(unit, poster, &place, &gate.id, RecordKind::TaskDropped, Some(&a.agent), &format!("{said} {}\n\n{why}", go_on(&held.id)))?;
        }
        if by.who != Who::Teamlead {
            self.posts.task_told(unit, poster, &place, &gate.id, RecordKind::TaskDropped, None, &format!("{said}\n\n{why}"))?;
        }
        Ok(())
    }

    /// Tells what became of a task's row in its thread, each who hears it once: the teamlead when
    /// the user did it, and the agent on it; never the one who did it, never a closed one. `text`:
    /// what each hears, if anything.
    fn tell_of_task(&self, unit: &mut B::Unit<'_>, by: &Acting, intent: &Intent, task: &Task, kind: RecordKind, text: impl Fn(Hears) -> Option<String>) -> Result<(), Error> {
        let system = system()?;
        let user = by.by() == By::Human;
        let poster = if user { &system } else { by.poster()? };
        let place = thread(intent, task);
        let lead = self.others.teamlead(B::view(unit), &intent.project, &intent.id)?.agent.id;
        let on_it = match task.agent.as_ref().filter(|a| **a != lead) {
            Some(a) => Some(self.others.agent(B::view(unit), a)?.ok_or_else(|| broken(format!("the agent {a} of task {} is not here", task.id)))?),
            None => None,
        };
        let to_agent = on_it.as_ref().filter(|a| !a.closed() && Some(&a.agent.id) != by.agent.as_ref()).zip(text(Hears::Agent));
        if user {
            let hears = match &on_it {
                _ if task.agent.as_ref() == Some(&lead) => Hears::Both,
                Some(a) if a.closed() => Hears::Lead(Its::Closed),
                Some(_) => Hears::Lead(Its::Told),
                None => Hears::Lead(Its::None),
            };
            if let Some(text) = text(hears) {
                self.posts.task_told(unit, poster, &place, &task.id, kind, None, &text)?;
            }
        }
        if let Some((a, text)) = to_agent {
            self.posts.task_told(unit, poster, &place, &task.id, kind, Some(&a.agent), &text)?;
        }
        Ok(())
    }

    /// T8 `task start`: its agent (a teamlead: also an unassigned task, which becomes its
    /// own, with the "assigned to you" reply T6 posts, never a blind task); the team
    /// working; the task `todo` and not a gate.
    pub fn start_task(&self, c: &Caller<'_, B>, id: &TaskId) -> Result<(), Error> {
        self.task_unit(c, id, Action::TaskStart, Self::plain, |unit, by, row, intent, mut task| {
            let view = B::view(unit);
            self.working(view, row, &intent)?;
            if task.kind == Kind::Gate || task.state != TaskState::Todo {
                return Err(Error::Invalid(format!("{row}: task {} is a {:?} that is {:?}, not a task to start", task.no, task.kind, task.state).into()));
            }
            if task.blind && by.who == Who::Teamlead {
                return Err(Error::Invalid(format!("{row}: a teamlead never takes a blind task").into()));
            }
            let taken = task.agent.is_none();
            let agent = task.agent.clone().or(by.agent.clone()).ok_or_else(|| Error::Invalid(format!("{row}: the task has no agent").into()))?;
            // The task gets its agent here: the reply T6 makes goes to it (chat.md 6).
            let to = if taken { Some(found("agent", &agent, self.others.agent(view, &agent)?)?.agent) } else { None };
            task.agent = Some(agent.clone());
            task.state = TaskState::Doing;
            self.b.update_task(O, unit, &task)?;
            let Some(to) = &to else { return Ok(()) };
            self.posts.assigned(unit, by.poster()?, &thread(&intent, &task), &task.id, to)?;
            Ok(())
        })
    }

    /// T9 `task deliver`: its agent; the team working; `doing`; its texts, each a message in the
    /// task's thread and an output, the first to the teamlead, and a record card per finding there. A review and tests
    /// deliver their findings (possibly none) and the commit they looked at, which a review
    /// must name, but one whose subject is an output never does. What the agent was started with and what its harness reported it ran are
    /// copied to the task. Returns the findings.
    pub fn deliver(&self, c: &Caller<'_, B>, id: &TaskId, d: &Delivery) -> Result<Vec<FindingId>, Error>
    where
        B: FilesStore,
    {
        self.deliver_with(c, id, d, &DeliveryFiles::default())
    }

    /// What T9 asks of the team, the task and the delivery itself.
    fn deliverable(&self, view: &B::View<'_>, row: &Row, intent: &Intent, task: &Task, d: &Delivery) -> Result<(), Error> {
        self.working(view, row, intent)?;
        if task.state != TaskState::Doing {
            return Err(Error::Invalid(format!("{row}: task {} is {:?}, not doing", task.no, task.state).into()));
        }
        let given = self.b.given_to(O, view, std::slice::from_ref(&task.id))?;
        outputs::may_hand_in(row, &d.outputs, &given)?;
        if !d.findings.is_empty() && !task.kind.finds() {
            return Err(Error::Invalid(format!("{row}: findings belong to a review or tests task; record a review task and deliver them there").into()));
        }
        // What a review of an output looked at is that version, which has no commit.
        let reads = task.kind == Kind::Review && given.iter().any(|(.., used)| *used == Use::Review);
        if task.kind == Kind::Review && !reads {
            require_commit("the reviewed commit", d.reviewed_sha.as_deref().unwrap_or(""))?;
        } else if let Some(sha) = &d.reviewed_sha {
            if task.kind != Kind::Tests {
                return Err(Error::Invalid(format!("{row}: only a review of code or a tests task names a commit it looked at").into()));
            }
            require_commit("the commit the tests ran on", sha)?;
        }
        for (n, f) in d.findings.iter().enumerate() {
            if let Some(what) = f.lacks() {
                // A command line made before a finding had these fields sends neither.
                let older = if f.impact.is_empty() && f.places.is_empty() { "; if the command line has no --findings, update workriver on this machine" } else { "" };
                return Err(Error::Invalid(format!("{row}: a finding needs a problem, an impact and at least one where (a file path); finding {} of the list has no {what}{older}", n + 1).into()));
            }
        }
        Ok(())
    }

    /// Whether `c` may make this delivery with files now, by everything its write asks again:
    /// asked alone before a route stores any, so that a refusal known by then leaves no byte.
    pub fn may_deliver(&self, view: &B::View<'_>, c: &Caller<'_, B>, id: &TaskId, d: &Delivery) -> Result<(), Error> {
        let (row, intent, task) = self.may_write_files(view, c, id, Action::TaskDeliver)?;
        self.deliverable(view, row, &intent, &task, &d.cleaned())
    }

    /// [`Work::may_deliver`] for evidence.
    pub fn may_add_evidence(&self, view: &B::View<'_>, c: &Caller<'_, B>, id: &TaskId, command: &str, result: &str) -> Result<(), Error> {
        let (row, _, task) = self.may_write_files(view, c, id, Action::TaskAnnotate)?;
        provable(row, &task, command, result)
    }

    /// [`Work::may_deliver`] for a note.
    pub fn may_add_note(&self, view: &B::View<'_>, c: &Caller<'_, B>, on: &NoteOn<'_>, text: &str) -> Result<(), Error> {
        let (id, _) = self.note_place(view, on)?;
        let (row, intent, task) = self.may_write_files(view, c, &id, Action::TaskNote)?;
        notable(row, &intent, &task, matches!(on, NoteOn::Task(_)), &clean(text), true)
    }

    fn may_write_files(&self, view: &B::View<'_>, c: &Caller<'_, B>, id: &TaskId, action: Action) -> Result<(&'static Row, Intent, Task), Error> {
        let p = c.principal(view)?;
        let (row, intent, task) = self.allowed(view, &p, id, action, Self::plain)?;
        may_attach(&p, &intent, &task)?;
        Ok((row, intent, task))
    }

    /// [`Work::deliver`] with files (T20), each written with the record it belongs to: the
    /// note's with its message, a finding's with the finding.
    pub fn deliver_with(&self, c: &Caller<'_, B>, id: &TaskId, d: &Delivery, files: &DeliveryFiles) -> Result<Vec<FindingId>, Error>
    where
        B: FilesStore,
    {
        let d = &d.cleaned();
        self.task_unit(c, id, Action::TaskDeliver, Self::plain, |unit, by, row, intent, mut task| {
            let view = B::view(unit);
            if files.outputs.iter().chain(&files.findings).any(|f| !f.is_empty()) {
                may_attach(&c.principal(view)?, &intent, &task)?;
            }
            self.deliverable(view, row, &intent, &task, d)?;
            let agent = task.agent.clone().ok_or_else(|| broken(format!("task {id} is doing with no agent")))?;
            let a = self.others.agent(view, &agent)?.ok_or_else(|| broken(format!("the agent {agent} of task {id} is not here")))?;
            let place = thread(&intent, &task);
            let message = self.hand_in(unit, by.poster()?, &place, &task, d, files)?;
            let mut ids = Vec::new();
            let mut places: HashMap<Level, i64> = HashMap::new();
            for (n, f) in d.findings.iter().enumerate() {
                let no = i64::try_from(n).ok().and_then(|n| n.checked_add(1)).ok_or_else(|| broken("too many findings to number".into()))?;
                let place_in_level = places.entry(f.level).or_default();
                *place_in_level += 1;
                let finding = Finding { id: FindingId::new(), task: id.clone(), no, level: f.level, place: *place_in_level, text: f.text.clone(), impact: f.impact.clone(), places: f.places.clone(), suggestion: f.suggestion.clone(), external: f.external.clone(), state: FindingState::Open, decided_note: None, decided_by: None, decided_at: None, decided_before: None };
                self.b.insert_finding(O, unit, &finding)?;
                if let Some(its) = files.findings.get(n) {
                    files::attach(self.b, unit, &Owner::Finding(finding.id.clone()), its)?;
                }
                self.posts.finding(unit, by.poster()?, &place, id, &finding)?;
                ids.push(finding.id);
            }
            task.state = TaskState::Delivered;
            task.delivery = Some(message);
            // What the user picked to be done, and this work answers, is done.
            let done: Vec<FindingId> = task.causes.iter().filter_map(|f| self.b.finding(O, B::view(unit), f).transpose()).collect::<Result<Vec<_>, _>>()?.into_iter().filter(|f| f.state == FindingState::Scheduled).map(|f| f.id).collect();
            self.b.move_findings(O, unit, &done, FindingState::Done)?;
            let gates = gates_left(self.b, B::view(unit), id)?.iter().map(ToString::to_string).collect();
            task.counted = Some(Counted { gates, ..counted(&self.b.evidence_of(O, B::view(unit), std::slice::from_ref(id), None)?, &d.findings) });
            task.reviewed_sha = d.reviewed_sha.clone();
            task.asked = a.asked;
            task.ran_model = a.runs_model;
            self.b.update_task(O, unit, &task)?;
            Ok(ids)
        })
    }

    /// T10 `evidence add`: its agent, or the teamlead for any task of its intent; the task
    /// not dropped.
    pub fn add_evidence(&self, c: &Caller<'_, B>, id: &TaskId, command: &str, result: &str, outcome: Option<Outcome>) -> Result<EvidenceId, Error>
    where
        B: FilesStore,
    {
        self.add_evidence_with(c, id, command, result, outcome, &[])
    }

    /// [`Work::add_evidence`] with files (T20).
    pub fn add_evidence_with(&self, c: &Caller<'_, B>, id: &TaskId, command: &str, result: &str, outcome: Option<Outcome>, files: &[Posted]) -> Result<EvidenceId, Error>
    where
        B: FilesStore,
    {
        self.task_unit(c, id, Action::TaskAnnotate, Self::plain, |unit, by, row, intent, task| {
            provable(row, &task, command, result)?;
            if !files.is_empty() {
                may_attach(&c.principal(B::view(unit))?, &intent, &task)?;
            }
            let by = by.agent.ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            let evidence = Evidence { id: EvidenceId::new(), task: id.clone(), by, command: command.to_string(), result: result.to_string(), outcome };
            self.b.insert_evidence(O, unit, &evidence)?;
            files::attach(self.b, unit, &Owner::Evidence(evidence.id.clone()), files)?;
            Ok(evidence.id)
        })
    }

    /// T10 `task note`: as `task evidence`; W39: the user.
    pub fn add_note(&self, c: &Caller<'_, B>, id: &TaskId, text: &str) -> Result<NoteId, Error>
    where
        B: FilesStore,
    {
        self.add_note_with(c, &NoteOn::Task(id), text, &[])
    }

    /// [`Work::add_note`] with files (T20), or on a finding, whatever was decided of it: T10 on
    /// the task that found it. The finding stays as reported; who works from it is told. W39: the
    /// user, to a task not done, or to a finding.
    pub fn add_note_with(&self, c: &Caller<'_, B>, on: &NoteOn<'_>, text: &str, files: &[Posted]) -> Result<NoteId, Error>
    where
        B: FilesStore,
    {
        let text = &clean(text);
        let text = if shows_nothing(text) { "" } else { text };
        let (id, finding) = self.b.read(|view| self.note_place(view, on))?;
        self.task_unit(c, &id, Action::TaskNote, Self::plain, |unit, by, row, intent, task| {
            notable(row, &intent, &task, finding.is_none(), text, !files.is_empty())?;
            if !files.is_empty() {
                may_attach(&c.principal(B::view(unit))?, &intent, &task)?;
            }
            let note = NoteId::new();
            self.b.insert_note(O, unit, &note, &task, finding, &by.by(), text)?;
            files::attach(self.b, unit, &Owner::Note(note.clone()), files)?;
            let told = if text.is_empty() { format!("(Files alone: `workriver task show {id} --full` names them.)") } else { text.to_string() };
            // An agent writes in a team at work; the user also in an intent that is over.
            match finding {
                Some(f) if by.agent.is_some() || intent.state == IntentState::Delegated => self.tell_of_note(unit, &by, &intent, &task, f, &told)?,
                Some(_) => {}
                None => {
                    let said = if by.agent.is_none() { "The user" } else { "The teamlead" };
                    let to_agent = format!("{said} added to what your task {id} asks: it is part of the task now. Read it: `workriver task show {id} --full`.\n\n{told}");
                    // One not started reads it there when it starts.
                    let at_work = task.state == TaskState::Doing;
                    self.tell_of_task(unit, &by, &intent, &task, RecordKind::TaskNoted, |to| match to {
                        Hears::Agent if !at_work => None,
                        Hears::Agent => Some(to_agent.clone()),
                        Hears::Both if at_work => Some(to_agent.clone()),
                        Hears::Both | Hears::Lead(_) => Some(format!("The user added to what this task asks.\n\n{told}")),
                    })?;
                }
            }
            Ok(note)
        })
    }

    /// T21, W40: the commit `hash` is this task's by hand, whatever its message names and in
    /// place of an earlier link. Whether it is `checked` to be one of the line's is the caller's
    /// to say (`views::diff::commit_of`): this port knows no git.
    pub fn link_commit(&self, c: &Caller<'_, B>, id: &TaskId, hash: &str, checked: bool) -> Result<CommitLinked, Error> {
        self.task_unit(c, id, Action::TaskCommit, Self::plain, |unit, by, _, _, task| {
            require_commit("the commit", hash)?;
            linkable(&task)?;
            self.b.link_commit(O, unit, &task, hash, &by.by())?;
            Ok(CommitLinked { commit: hash.to_string(), checked })
        })
    }

    /// The link of the commit whose id begins with `begins` taken back, and that id: one of
    /// `task`'s, or of the caller's own intent. The task it is linked to decides who may.
    pub fn unlink_commit(&self, c: &Caller<'_, B>, begins: &str, task: Option<&TaskId>) -> Result<String, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let begins = begins.trim();
            let intent = match task {
                Some(id) => self.allowed(view, &p, id, Action::TaskCommit, Self::plain)?.1,
                None => {
                    let id = p.intent().ok_or_else(|| Error::Invalid(Why::new("commit.whose", "which task is it linked to?")))?;
                    let intent = self.intent(view, id)?;
                    authorize(&p, Action::ReadTasks, &Target::intent(&intent.project, id))?;
                    intent
                }
            };
            if begins.is_empty() {
                return Err(Error::Invalid(Why::new("commit.which", "which commit? give its id, or the beginning of it")));
            }
            let mut links = self.b.commit_links(O, view, &intent.id)?;
            links.retain(|(hash, of)| hash.starts_with(begins) && task.is_none_or(|t| t == of));
            if links.len() > 1 {
                return Err(Error::Invalid(Why::new("commit.several", format!("{} linked commits begin with {begins}: give more of its id", links.len())).with("commit", &begins)));
            }
            let (hash, of) = links.pop().ok_or_else(|| Error::Missing(Why::new("commit.not_linked", format!("no commit {begins} is linked to {}", if task.is_some() { "this task" } else { "a task" })).with("commit", &begins)))?;
            self.allowed(view, &p, &of, Action::TaskCommit, Self::plain)?;
            let by = acting(&p)?.by();
            self.b.unlink_commit(O, unit, &intent.id, &hash, &by)?;
            Ok(hash)
        })
    }

    /// The task a note is written on, and its finding when it is on one.
    fn note_place<'n>(&self, view: &B::View<'_>, on: &NoteOn<'n>) -> Result<(TaskId, Option<&'n FindingId>), Error> {
        Ok(match on {
            NoteOn::Task(id) => ((*id).clone(), None),
            NoteOn::Finding(id) => (found("finding", *id, self.b.finding(O, view, id)?)?.task, Some(id)),
        })
    }

    /// An addition is told to the teamlead, and to the agent of each open task the finding
    /// caused, but not to its writer. A blind task's agent is told nothing of its cause.
    fn tell_of_note(&self, unit: &mut B::Unit<'_>, by: &Acting, intent: &Intent, review: &Task, finding: &FindingId, text: &str) -> Result<(), Error> {
        let lead = self.others.teamlead(B::view(unit), &intent.project, &intent.id)?.agent.id;
        let writer = by.agent.as_ref();
        let caused: Vec<TaskId> = self.b.caused_by(O, B::view(unit), std::slice::from_ref(finding))?.into_iter().map(|(_, task)| task).collect();
        let mut open = self.b.tasks_in(O, B::view(unit), &caused)?;
        open.retain(|t| !t.blind && matches!(t.state, TaskState::Todo | TaskState::Doing));
        // A blind review's thread is read by its reviewer, who knows of no other task.
        let place = if review.blind { channel(intent) } else { thread(intent, review) };
        // What of it is the teamlead's own work: told once, by workriver, apart from the writer's words.
        let own: String = open.iter().filter(|t| t.agent.as_ref() == Some(&lead)).map(|t| format!(" Your task {} must meet it too.", t.id)).collect();
        if writer.is_none() {
            self.posts.finding_noted(unit, &system()?, &place, finding, &format!("The user added this.{own}\n\n{text}"))?;
        } else if writer != Some(&lead) {
            self.posts.finding_noted(unit, by.poster()?, &thread(intent, review), finding, text)?;
            if !own.is_empty() {
                self.posts.finding_noted(unit, &system()?, &place, finding, &format!("Something was added to this finding.{own}"))?;
            }
        }
        for task in open {
            let Some(agent) = task.agent.as_ref().filter(|a| Some(*a) != writer && **a != lead) else { continue };
            let a = self.others.agent(B::view(unit), agent)?.ok_or_else(|| broken(format!("the agent {agent} of task {} is not here", task.id)))?;
            if !a.closed() {
                self.posts.cause_noted(unit, &system()?, &thread(intent, &task), finding, &task.id, &a.agent)?;
            }
        }
        Ok(())
    }

    /// T11 `finding decide`: the teamlead, once, with its reason, while the intent's findings
    /// are its to decide. W36: the user, any finding, and again after a decision, the
    /// teamlead's or their own; the teamlead is told while the intent is under way, and the
    /// manager once the team has finished, done or not, of what makes work or calls it off. A fix
    /// is a task added with the finding as its cause.
    pub fn decide(&self, c: &Caller<'_, B>, id: &FindingId, decision: FindingState, note: Option<&str>) -> Result<(), Error> {
        use FindingState::{Accepted, Deferred, Done, Dropped, Open, Rejected, Revised, Scheduled};
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let finding = found("finding", id, self.b.finding(O, view, id)?)?;
            let task = found("task", &finding.task, self.b.task(O, view, &finding.task)?)?;
            let intent = self.intent(view, &task.intent)?;
            let row = authorize(&p, Action::FindingDecide, &Target::intent(&intent.project, &intent.id))?;
            let by = acting(&p)?.by();
            let user = by == By::Human;
            if !user {
                require_on_machine(&p, intent.target_machine()?, row)?;
            }
            if !matches!(decision, Accepted | Rejected | Deferred | Revised) {
                return Err(Error::Invalid(format!("{row}: a decision accepts, rejects, defers or revises").into()));
            }
            let note = note.map(clean);
            let note = note.as_deref().map(str::trim).filter(|n| !shows_nothing(n));
            // The same again, after an answer that did not arrive: decided so, and told, already.
            if user && finding.state == decision && finding.decided_by == Some(By::Human) && finding.decided_note.as_deref() == note {
                return Ok(());
            }
            let before = match finding.state {
                Open => None,
                was if !user => return Err(Error::Invalid(format!("{row}: finding {id} is {was:?}, not open; only the user changes a decision").into())),
                was @ (Scheduled | Done | Dropped) => return Err(Error::Invalid(Why::new("work.finding_past_deciding", format!("finding {id} is {was:?}: that is no longer changed here")))),
                was if was == decision && decision != Revised => return Err(Error::Invalid(Why::new("work.decided_so_already", format!("finding {id} is already {was:?}")))),
                was => Some(was),
            };
            if decision == Revised && note.is_none() {
                return Err(Error::Invalid(Why::new("revise_without_note", "revise needs a note saying how it is to be fixed")));
            }
            if !user && intent.findings == Decider::User {
                return Err(Error::Invalid(format!("{row}: the findings of this intent are the user's to decide, on the page").into()));
            }
            if !user && note.is_none() {
                return Err(Error::Invalid(format!("{row}: a decision needs its reason").into()));
            }
            self.b.decide_finding(O, unit, id, decision, &by, note, before)?;
            if !user || !matches!(intent.state, IntentState::Delegated | IntentState::Done) {
                return Ok(());
            }
            // It names other tasks and their states, and a blind review's thread is read by its reviewer.
            let place = if task.blind { channel(&intent) } else { thread(&intent, &task) };
            let work = [Some(decision), before].iter().any(|s| matches!(s, Some(Accepted | Revised)));
            let finished = work && !takes_work(&intent, self.b.teams_of(O, B::view(unit), std::slice::from_ref(&intent.id))?.first());
            if intent.state == IntentState::Delegated {
                let text = self.user_decided(B::view(unit), &finding, decision, note, before, Told::Teamlead { finished })?;
                self.posts.finding_decided(unit, &system()?, &place, Recipient::Teamlead, id, &text)?;
            }
            if finished {
                let text = self.user_decided(B::view(unit), &finding, decision, note, before, Told::Manager(&intent.id))?;
                self.posts.finding_decided(unit, &system()?, &place, Recipient::Manager, id, &text)?;
            }
            Ok(())
        })
    }

    /// The findings `ids`, once each in the order given, each with its intent, and those intents,
    /// once each, for the user, who alone settles what was put off (W37). Of a review only whose
    /// it is stays: many findings share one, and an intent.
    fn put_off(&self, view: &B::View<'_>, c: &Caller<'_, B>, ids: &[FindingId]) -> Result<PickedUp, Error> {
        let p = c.principal(view)?;
        let (mut out, mut seen) = (PickedUp::default(), HashSet::new());
        let mut reviews: HashMap<TaskId, IntentId> = HashMap::new();
        for id in ids.iter().filter(|id| seen.insert(*id)) {
            let finding = found("finding", id, self.b.finding(O, view, id)?)?;
            let intent = match reviews.get(&finding.task) {
                Some(i) => i.clone(),
                None => found("task", &finding.task, self.b.task(O, view, &finding.task)?)?.intent,
            };
            if !out.intents.contains_key(&intent) {
                out.intents.insert(intent.clone(), self.intent(view, &intent)?);
            }
            authorize(&p, Action::FindingPutOff, &Target::intent(&out.intents[&intent].project, &intent))?;
            reviews.insert(finding.task.clone(), intent);
            out.findings.push(finding);
        }
        if out.findings.is_empty() { Err(Error::Invalid("pick at least one finding".to_string().into())) } else { Ok(out) }
    }

    /// W37 findings put off are done together: `scheduled`, all of one intent that is under way,
    /// whose teamlead is told once of them all. Whether it was told now: all of them scheduled
    /// already, by this act sent before or by others, it is not told again.
    pub fn together(&self, c: &Caller<'_, B>, ids: &[FindingId]) -> Result<bool, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let PickedUp { findings: picked, intents } = self.put_off(view, c, ids)?;
            let mut of = intents.into_values();
            let (Some(intent), None) = (of.next(), of.next()) else {
                return Err(Error::Invalid(Why::new("work.findings_of_one_intent", "findings done together are of one intent")));
            };
            if picked.iter().all(|f| f.state == FindingState::Scheduled) {
                return Ok(false);
            }
            if !takes_work(&intent, self.b.teams_of(O, view, std::slice::from_ref(&intent.id))?.first()) {
                return Err(Error::Invalid(Why::new("work.findings_nobody_there", format!("intent {} is not under way: it has no team to do them", intent.id))));
            }
            if let Some(f) = picked.iter().find(|f| f.state != FindingState::Deferred) {
                return Err(Error::Invalid(Why::new("work.finding_not_deferred", format!("finding {} is {:?}, not deferred", f.id, f.state))));
            }
            let list: Vec<String> = picked.iter().map(|f| format!("- {} {} of task {}", f.name(), f.id, f.task)).collect();
            let causes: Vec<String> = picked.iter().map(|f| format!("--cause {}", f.id)).collect();
            let text = format!(
                "The user picked {} of the findings put off, to do together:\n{}\nRead each in its task: `workriver task show T --full`.\nNext: one line for all of them (`workriver line add`, a branch `chore/<name>`), then one task on it with every finding as a cause: `workriver task add` with {}. Delivered, it closes them.",
                picked.len(), list.join("\n"), causes.join(" ")
            );
            let ids: Vec<FindingId> = picked.into_iter().map(|f| f.id).collect();
            self.b.move_findings(O, unit, &ids, FindingState::Scheduled)?;
            self.posts.lead_told(unit, &system()?, &channel(&intent), &intent.id, &text)?;
            Ok(true)
        })
    }

    /// W37 findings put off are dropped, one or several, with the reason. All of them dropped so
    /// already is the same act sent again.
    pub fn drop_findings(&self, c: &Caller<'_, B>, ids: &[FindingId], reason: &str) -> Result<(), Error> {
        c.write(self.b, |unit| {
            let picked = self.put_off(B::view(unit), c, ids)?.findings;
            let reason = clean(reason);
            let reason = reason.trim();
            if shows_nothing(reason) {
                return Err(Error::Invalid(Why::new("work.drop_without_reason", "dropping a finding needs a reason")));
            }
            // Each keeps it: together they are what one write may add to a review's read.
            if serde_json::json!(reason).to_string().len().saturating_mul(picked.len()) > TEXTS_MOST {
                return Err(Error::Invalid(Why::new("work.reason_too_large", format!("a reason for {} findings is kept with each, and together they must fit in 1 MiB; say it shorter", picked.len()))));
            }
            if picked.iter().all(|f| f.state == FindingState::Dropped && f.decided_note.as_deref() == Some(reason)) {
                return Ok(());
            }
            if let Some(f) = picked.iter().find(|f| !matches!(f.state, FindingState::Deferred | FindingState::Scheduled)) {
                return Err(Error::Invalid(Why::new("work.finding_not_put_off", format!("finding {} is {:?}: only deferred or scheduled ones are dropped", f.id, f.state))));
            }
            for f in &picked {
                self.b.decide_finding(O, unit, &f.id, FindingState::Dropped, &By::Human, Some(reason), Some(f.state))?;
            }
            Ok(())
        })
    }

    /// What the teamlead is told of the user's decision: the decision, what it changes and what
    /// was made for the earlier one, what is next, then the user's note. Or what the manager is,
    /// once the team has finished: also where the finding is, and the ways to have work done there.
    fn user_decided(&self, view: &B::View<'_>, f: &Finding, decision: FindingState, note: Option<&str>, before: Option<FindingState>, to: Told<'_>) -> Result<String, Error> {
        let (name, id) = (f.name(), &f.id);
        let word = |s: FindingState| format!("{s:?}").to_lowercase();
        let mut said = match decision {
            FindingState::Revised => format!("The user wants finding {name} fixed their way: follow what the user wrote below, not the finding's suggestion."),
            d => format!("The user {} finding {name}.", word(d)),
        };
        if let Told::Manager(intent) = to {
            said += &format!("\nIt is finding {id} of task {} in intent {intent}, whose team has finished. Read it with `workriver task show {} --full`.", f.task, f.task);
        }
        if let Some(was) = before {
            said += &format!("\nThis changes the earlier decision (it was {}); the user's decision stands.", word(was));
            let caused: Vec<TaskId> = self.b.caused_by(O, view, std::slice::from_ref(id))?.into_iter().map(|(_, task)| task).collect();
            let made: Vec<String> = self.b.tasks_in(O, view, &caused)?.iter().map(|t| format!("{} ({})", t.id, format!("{:?}", t.state).to_lowercase())).collect();
            if !made.is_empty() {
                said += &format!(" Work already handed out for it: {}.", made.join(", "));
                if matches!(to, Told::Teamlead { .. }) {
                    said += " Stop or adjust what is still open, and tell its agents.";
                }
            }
        }
        let wanted = matches!(decision, FindingState::Accepted | FindingState::Revised);
        said += &match (to, decision) {
            (Told::Manager(intent), _) => format!(
                "\nNext: {} open the intent again with `workriver intent start-again {intent} --reopen`, with `--machine MACHINE` if its machine was removed, and post the work to its teamlead, or put it on a to-do with `workriver todo add`.",
                if wanted { "this is work to do:" } else { "the work for it is not wanted now: take it off any to-do it is on. If what was done must be taken back," }
            ),
            (_, FindingState::Rejected) => "\nNo work is needed for it; tell whoever waits on it, if anyone does.".into(),
            (_, FindingState::Deferred) => "\nLeave it for now, until the user picks it.".into(),
            (Told::Teamlead { finished: true }, _) => "\nNext: the manager was told too, for your team had finished when the user decided this. Add no task for it before the intent is open again; once it is, make one with `workriver task add`, this finding its `--cause`, and assign it, unless the manager put the work elsewhere. See `workriver guide review`.".into(),
            (Told::Teamlead { finished: false }, _) => "\nNext: make a task for it with `workriver task add`, this finding its `--cause`, and assign it. See `workriver guide review`.".into(),
        };
        Ok(note.map_or(said.clone(), |n| format!("{said}\n\n{n}")))
    }

    // --- gates (X5's part; X17 is below) ---

    /// The gate `id` and its intent when it takes an answer now, or why not (inputs.md 1.2).
    pub fn answerable(&self, view: &B::View<'_>, id: &TaskId) -> Result<Result<(Task, Intent), GateRefusal>, Error> {
        let Some(task) = self.b.task(O, view, id)?.filter(|t| t.kind == Kind::Gate) else { return Ok(Err(GateRefusal::NoTarget)) };
        match task.state {
            TaskState::Waiting => {}
            TaskState::Answered => return Ok(Err(GateRefusal::AlreadyAnswered)),
            TaskState::Todo | TaskState::Dropped => return Ok(Err(GateRefusal::NotWaiting)),
            TaskState::Doing | TaskState::Delivered => return Err(broken(format!("gate {id} is {:?}, which a gate never is", task.state))),
        }
        let intent = self.intent(view, &task.intent)?;
        if intent.state == IntentState::Abandoned {
            return Ok(Err(GateRefusal::IntentAbandoned));
        }
        let machine = intent.machine.as_ref().ok_or_else(|| broken(format!("intent {} of the waiting gate {id} is delegated to no machine", intent.id)))?;
        let team = self.b.team(O, view, &intent.id, machine)?.ok_or_else(|| broken(format!("intent {} of the waiting gate {id} has no team on {machine}", intent.id)))?;
        if intent.state != IntentState::Delegated || team.state != TeamState::Working {
            return Err(broken(format!("the waiting gate {id}'s intent is {:?} and its team {:?}", intent.state, team.state)));
        }
        Ok(Ok((task, intent)))
    }

    /// Whether the gate `id` takes `verdict`: that it answers what the gate asks, whatever state the
    /// gate is in, so that no receipt holds an answer it never had; then [`Work::answerable`]. One that
    /// offers options is answered by a pick, any other by "done"; a problem is open to both.
    pub fn takes(&self, view: &B::View<'_>, id: &TaskId, verdict: &Verdict) -> Result<Result<(Task, Intent), GateRefusal>, Error> {
        if let Some(task) = self.b.task(O, view, id)?.filter(|t| t.kind == Kind::Gate) {
            let refuse = |code, why: String| Err(Error::Invalid(Why::new(code, why).with("task", id)));
            match (verdict, task.options.is_empty()) {
                (Verdict::Done(_), false) => return refuse("inputs.asks_to_choose", format!("{id} asks the user to choose; answer it with an option")),
                (Verdict::Answered { .. }, true) => return refuse("inputs.no_options", format!("{id} has no options; answer done or problem")),
                (Verdict::Answered { option, note }, false) => options::picked(&task.options, option, note.as_deref())?,
                (Verdict::Done(_), true) | (Verdict::Problem(_), _) => {}
            }
        }
        self.answerable(view, id)
    }

    /// W26's part in `work`, in the unit `inputs` opened to write the answer `answer`: the
    /// gate's rows classified there (inputs.md 1.2). Accepted, the gate `waiting` becomes
    /// `answered` with its result and the answer, and the message of it goes to the teamlead,
    /// or to the agent that waits when the gate was put before its task (`waiting`),
    /// in the gate's thread (a system message, order 1000), whose id is returned; nothing is
    /// written otherwise. A
    /// waiting gate's intent is delegated with its team working, or abandoned: X17 makes it
    /// wait only so, `team finish` is refused while it waits, and only abandoning stops a
    /// team (README 5.2). Anything else is a fault.
    pub fn answer_gate(&self, unit: &mut B::Unit<'_>, id: &TaskId, verdict: &Verdict, answer: &InputId) -> Result<Result<MessageId, GateRefusal>, Error> {
        let (mut task, intent) = match self.takes(B::view(unit), id, verdict)? {
            Ok(waits) => waits,
            Err(refusal) => return Ok(Err(refusal)),
        };
        task.state = TaskState::Answered;
        task.result = Some(verdict.result());
        task.picked = verdict.picked().map(str::to_string);
        task.answer = Some(answer.clone());
        self.b.update_task(O, unit, &task)?;
        let text = outputs::answered(&task, &outputs::asked(self.b, B::view(unit), id)?, verdict);
        let to = match self.held(B::view(unit), &task)? {
            // A stopped one would not read it.
            Some(held) => self.waiting(B::view(unit), &intent, &held)?.filter(|a| a.life != Life::Stopped).map(|a| a.agent),
            None => None,
        };
        let message = self.posts.gate_answered(unit, &system()?, &thread(&intent, &task), id, to.as_ref(), &text)?;
        self.b.insert_output(O, unit, &message, &task, &task.title, None)?;
        self.gate_over(unit, &intent, id)?;
        Ok(Ok(message))
    }

    /// The end of a gate is something new to those it held back, told of it or not (runtime.md 6):
    /// the intent's teamlead and whoever holds a task that comes after it.
    fn gate_over(&self, unit: &mut B::Unit<'_>, intent: &Intent, gate: &TaskId) -> Result<(), Error> {
        let view = B::view(unit);
        let held = self.b.held_in(O, view, std::slice::from_ref(&intent.id))?;
        let after: HashSet<TaskId> = self.b.deps_of(O, view, &held.iter().map(|t| t.id.clone()).collect::<Vec<_>>())?.into_iter().filter(|(_, after, _)| after == gate).map(|(task, ..)| task).collect();
        let lead = self.others.teamlead(view, &intent.project, &intent.id)?.agent.id;
        for agent in std::iter::once(lead).chain(held.into_iter().filter(|t| after.contains(&t.id)).filter_map(|t| t.agent)) {
            self.others.news(unit, &agent)?;
        }
        Ok(())
    }

}

/// `work`'s reactions (permissions.md 7.3; code.md 2), run by the daemon's one consumer in its
/// pass, as workriver itself, for the machine the pass runs for (`me`): each lists its
/// targets by their ids alone, then reads and acts on each in units of its own, so a row that
/// cannot be read fails its own target and no other. Run again, each finds only what is still
/// to do.
impl<B: WorkStore> Work<'_, B> {
    /// X1 over its targets: each intent delegated to `me` with no team there, or a live team
    /// that tried less than `start_try` ([`Work::start_team`]).
    #[deny(dead_code)]
    pub(crate) fn start_teams(&self, me: &MachineId) -> Result<Each<IntentId>, Error> {
        let ids = self.b.read(|view| self.b.delegated_to(O, view, me))?;
        let one = |id: &IntentId| {
            if self.b.read(|view| start_due(self.b, view, me, id))? {
                self.start_team(me, id)?;
            }
            Ok(())
        };
        Ok(ids.iter().map(|id| (id.clone(), one(id))).collect())
    }

    /// X2's first target over its targets: each live team of `me` whose intent is abandoned
    /// or not here is `stopped` ([`Work::stop_team`]). Its second target, the agents of a
    /// `stopped` team not closed, is `agents`' close in the same pass.
    #[deny(dead_code)]
    pub(crate) fn stop_teams(&self, me: &MachineId) -> Result<Each<IntentId>, Error> {
        let ids = self.b.read(|view| self.b.live_teams_of(O, view, me))?;
        let one = |id: &IntentId| {
            let due = self.b.read(|view| Ok::<_, Error>(self.b.intent(O, view, id)?.is_none_or(|i| i.state == IntentState::Abandoned)))?;
            if due {
                self.stop_team(me, id)?;
            }
            Ok(())
        };
        Ok(ids.iter().map(|id| (id.clone(), one(id))).collect())
    }

    /// X17 over its targets: each `todo` gate of an intent delegated to `me`
    /// ([`Work::make_gate_wait`]).
    #[deny(dead_code)]
    pub(crate) fn make_gates_wait(&self, me: &MachineId) -> Result<Each<TaskId>, Error> where B: ProjectsStore {
        let ids = self.b.read(|view| self.b.todo_gates_on(O, view, me))?;
        Ok(ids.iter().map(|id| (id.clone(), self.make_gate_wait(me, id))).collect())
    }

    /// X1, start a team: an intent delegated to this machine.
    /// No team yet, or `start_try` above `team.tried`, never for a `finished` or `stopped`
    /// team; the user's close of the teamlead took `tried` up to the request in its unit, so
    /// only a request newer than the close starts it, which only the user may make (W13;
    /// data.md 6.1). A request that may
    /// not start it is taken up all the same (`tried` reaches it, nothing is claimed), so
    /// the team is off the start list until a newer request. Writes the
    /// team and claims its teamlead's launch (the teamlead's row `starting`) in one unit of
    /// this machine, and spawns nothing: `agents` finds the claim (X25). It decides on the
    /// teamlead's row as it is in this unit: while it is `starting`, or running because a
    /// launch claimed for an earlier `start_try` completed since, it only takes `tried` up,
    /// and the launch under way or done answers for the request. A new claim is made only
    /// for a new team or one whose teamlead is stopped, lost or closed. Safe to run again.
    fn start_team(&self, me: &MachineId, id: &IntentId) -> Result<(), Error> {
        self.b.write(|unit| {
            let view = B::view(unit);
            let Some(intent) = self.b.intent(O, view, id)? else { return Ok(()) };
            if intent.state != IntentState::Delegated || intent.machine.as_ref() != Some(me) {
                return Ok(());
            }
            let team = self.b.team(O, view, id, me)?;
            let existed = team.is_some();
            let team = match team {
                None => Team { id: TeamId::new(), intent: id.clone(), machine: me.clone(), state: TeamState::Starting, tried: intent.start_try, fail_reason: None, handoff: None },
                Some(t) if intent.start_try <= t.tried || matches!(t.state, TeamState::Finished | TeamState::Stopped) => return Ok(()),
                Some(mut t) => {
                    let lead = self.others.teamlead(view, &intent.project, id)?;
                    // While its close is owed, or it is lost, nothing starts it and the
                    // request is kept: `tried` is left (runtime.md 12.4).
                    if lead.close_owed() || lead.life == Life::Lost {
                        return Ok(());
                    }
                    if lead.close.is_none() && matches!(lead.life, Life::Starting | Life::Running) {
                        t.tried = intent.start_try;
                        self.b.update_team(O, unit, &t)?;
                        return Ok(());
                    }
                    let state = if t.state == TeamState::Working { TeamState::Working } else { TeamState::Starting };
                    Team { state, tried: intent.start_try, fail_reason: None, ..t }
                }
            };
            self.others.claim_teamlead(unit, &intent.project, id, &intent.lead)?;
            if existed {
                self.b.update_team(O, unit, &team)?;
            } else {
                self.b.insert_team(O, unit, &team)?;
            }
            Ok(())
        })
    }

    /// X2, stop a team, its first target: a live team of this machine whose intent is
    /// abandoned, or not here, is set `stopped`, and nothing else is written. Safe to run
    /// again.
    fn stop_team(&self, me: &MachineId, id: &IntentId) -> Result<(), Error> {
        self.b.write(|unit| {
            let view = B::view(unit);
            let intent = self.b.intent(O, view, id)?;
            let Some(mut team) = self.b.team(O, view, id, me)? else { return Ok(()) };
            let ended = intent.as_ref().is_none_or(|i| i.state == IntentState::Abandoned);
            if !matches!(team.state, TeamState::Starting | TeamState::Working | TeamState::Failed) || !ended {
                return Ok(());
            }
            team.state = TeamState::Stopped;
            self.b.update_team(O, unit, &team)?;
            Ok(())
        })
    }

    /// X17, make a gate wait: a `todo` gate whose intent is delegated to this machine and
    /// whose team is `working`, every task it comes after delivered (a gate: answered), all checked in the unit
    /// that writes. Sets it `waiting` and posts its card in its thread. A gate with a
    /// dropped predecessor is left as it is: the read shows that. Safe to run again.
    fn make_gate_wait(&self, me: &MachineId, id: &TaskId) -> Result<(), Error> where B: ProjectsStore {
        self.b.write(|unit| {
            let view = B::view(unit);
            let Some(mut task) = self.b.task(O, view, id)? else { return Ok(()) };
            let intent = found("intent", &task.intent, self.b.intent(O, view, &task.intent)?)?;
            if task.kind != Kind::Gate || task.state != TaskState::Todo {
                return Ok(());
            }
            let here = intent.state == IntentState::Delegated && intent.machine.as_ref() == Some(me);
            if !here || !projects::active(self.b, view, me)? || self.b.team(O, view, &intent.id, me)?.is_none_or(|t| t.state != TeamState::Working) {
                return Ok(());
            }
            if self.b.deps_of(O, view, std::slice::from_ref(id))?.iter().any(|(_, _, state)| !matches!(state, Some(TaskState::Delivered | TaskState::Answered))) {
                return Ok(());
            }
            let sys = system()?;
            task.card = Some(self.posts.gate_waits(unit, &sys, &thread(&intent, &task), id)?);
            task.state = TaskState::Waiting;
            self.b.update_task(O, unit, &task)?;
            Ok(())
        })
    }
}

/// The team's part of X11, in the unit `agents` opened for this machine to complete or fail
/// the teamlead's launch. Only a `starting` team changes state: `working`, or `failed` with
/// the reason. A `working` team whose teamlead's new start failed stays `working` and keeps
/// the reason (shown as Stuck). Any other team is left as it is.
pub fn launched<B: WorkStore>(b: &B, unit: &mut B::Unit<'_>, me: &MachineId, intent: &IntentId, outcome: Result<(), &str>) -> Result<(), Error> {
    let view = B::view(unit);
    found("intent", intent, b.intent(O, view, intent)?)?;
    let mut team = found("team of intent", intent, b.team(O, view, intent, me)?)?;
    match (team.state, outcome) {
        (TeamState::Starting, Ok(())) => team.state = TeamState::Working,
        (TeamState::Starting, Err(why)) => {
            team.state = TeamState::Failed;
            team.fail_reason = Some(why.to_string());
        }
        (TeamState::Working, Err(why)) => team.fail_reason = Some(why.to_string()),
        _ => return Ok(()),
    }
    b.update_team(O, unit, &team)?;
    Ok(())
}

/// W7's part, in the unit that removes `machine`: each intent delegated there has its start
/// requests taken up. A start not made yet ends failed; a team that ended is left as it is.
pub(crate) fn machine_removed<B: WorkStore>(b: &B, unit: &mut B::Unit<'_>, machine: &MachineId) -> Result<(), Error> {
    for id in b.delegated_to(O, B::view(unit), machine)? {
        let view = B::view(unit);
        let intent = found("intent", &id, b.intent(O, view, &id)?)?;
        let reason = Some(Cause::MachineRemoved.stored());
        let Some(mut team) = b.team(O, view, &id, machine)? else {
            let team = Team { id: TeamId::new(), intent: id, machine: machine.clone(), state: TeamState::Failed, tried: intent.start_try, fail_reason: reason, handoff: None };
            b.insert_team(O, unit, &team)?;
            continue;
        };
        match team.state {
            TeamState::Finished | TeamState::Stopped => continue,
            TeamState::Starting => (team.state, team.fail_reason) = (TeamState::Failed, reason),
            TeamState::Working | TeamState::Failed if team.tried < intent.start_try => team.fail_reason = reason,
            TeamState::Working | TeamState::Failed => {}
        }
        team.tried = intent.start_try;
        b.update_team(O, unit, &team)?;
    }
    Ok(())
}

/// X1: whether `machine` has yet to take the start asked of it for an intent delegated there:
/// no team, or one that has not taken the latest request.
pub(crate) fn start_due<B: WorkStore>(b: &B, view: &B::View<'_>, machine: &MachineId, id: &IntentId) -> Result<bool, Fault> {
    let Some(intent) = b.intent(O, view, id)? else { return Ok(false) };
    Ok(due(&intent, b.team(O, view, id, machine)?.as_ref()))
}

/// [`start_due`], of a delegated intent and its team as read.
fn due(intent: &Intent, team: Option<&Team>) -> bool {
    team.is_none_or(|t| intent.start_try > t.tried && matches!(t.state, TeamState::Starting | TeamState::Working | TeamState::Failed))
}

/// The intents whose start `machine` has yet to take.
pub(crate) fn starts_due<B: WorkStore>(b: &B, view: &B::View<'_>, machine: &MachineId) -> Result<Vec<IntentId>, Fault> {
    let mut due = Vec::new();
    for id in b.delegated_to(O, view, machine)? {
        if start_due(b, view, machine, &id)? { due.push(id); }
    }
    Ok(due)
}

/// The most bytes the texts of one command add to a task, as JSON; a request's own bound is the
/// same (`http::answer::BODY_MOST`).
pub const TEXTS_MOST: usize = 1 << 20;

/// Who is told of the user's decision on a finding. A team that has `finished` takes no task.
#[derive(Clone, Copy)]
enum Told<'a> {
    Teamlead { finished: bool },
    Manager(&'a IntentId),
}

/// Findings picked to be settled, and the intents they are of.
#[derive(Default)]
struct PickedUp {
    findings: Vec<Finding>,
    intents: BTreeMap<IntentId, Intent>,
}

/// The teams of the intents the sidebar has read.
/// Whether work can be given to `intent`: it is under way, and its team, which may not have
/// started yet, has not ended.
pub(crate) fn takes_work(intent: &Intent, team: Option<&Team>) -> bool {
    intent.state == IntentState::Delegated && team.is_none_or(|t| !matches!(t.state, TeamState::Finished | TeamState::Stopped))
}

/// The findings in one of `states` of the tasks of `intents`, for a module that authorizes its
/// own row.
pub(crate) fn findings_in<B: WorkStore>(b: &B, view: &B::View<'_>, intents: &[IntentId], states: &[FindingState]) -> Result<Vec<Finding>, Fault> {
    b.findings_in(O, view, intents, states)
}

pub(crate) fn teams_of<B: WorkStore>(b: &B, view: &B::View<'_>, ids: &[IntentId]) -> Result<Vec<Team>, Fault> {
    b.teams_of(O, view, ids)
}

pub(crate) fn delegated(row: &Row, intent: &Intent) -> Result<(), Error> {
    let id = &intent.id;
    if intent.state != IntentState::Delegated {
        return Err(Error::Invalid(Why::new("work.intent_not_delegated", format!("{row}: intent {id} is {:?}, not delegated", intent.state)).with("row", row.id).with("intent", &id)));
    }
    Ok(())
}

/// W13. The write reads the lead only after checking the team.
pub(crate) fn restart(row: &Row, id: &IntentId, team: Option<&Team>, by_agent: bool, lead: impl FnOnce() -> Result<AgentFacts, Fault>) -> Result<(), Error> {
    let team = team.ok_or_else(|| Error::Invalid(Why::new("work.no_team_yet", format!("{row}: intent {id} has no team yet")).with("row", row.id).with("intent", &id)))?;
    if matches!(team.state, TeamState::Finished | TeamState::Stopped) {
        return Err(Error::Invalid(Why::new("work.team_ended", format!("{row}: the team of intent {id} is {:?}; nothing starts it again", team.state)).with("row", row.id).with("intent", &id)));
    }
    let lead = lead()?;
    if by_agent && lead.closed_by_human() {
        return Err(closed_by_user(row));
    }
    // A close that arrived decides it, whatever the state says meanwhile (runtime.md 12.4).
    let lead_ended = matches!(lead.life, Life::Closed | Life::Stopped) || lead.close.is_some();
    if team.state != TeamState::Failed && !lead_ended {
        return Err(Error::Invalid(Why::new("work.teamlead_not_ended", format!("{row}: the team is {:?} and its teamlead is neither closed nor stopped", team.state)).with("row", row.id)));
    }
    Ok(())
}

fn closed_by_user(row: &Row) -> Error {
    Error::Invalid(Why::new("work.teamlead_closed_by_user",
        format!("{row}: the user closed the teamlead; only the user starts it again or sets its harness and model, in the intent's menu")).with("row", row.id))
}

/// W10: a draft; or an intent W13 could start again ([`restart`]) or reopen ([`finished`]), done
/// or not, once its teamlead has ended: no close of it owed, and no start of it asked for that
/// would take the lead as it was. The write reads the teamlead only after checking the intent.
pub(crate) fn lead_open(row: &Row, intent: &Intent, team: Option<&Team>, by_agent: bool, lead: impl FnOnce() -> Result<AgentFacts, Fault>) -> Result<(), Error> {
    let id = &intent.id;
    match intent.state {
        IntentState::Draft => return Ok(()),
        IntentState::Delegated | IntentState::Done => {}
        IntentState::Abandoned => return open(row, intent),
    }
    let no = |code, text: &str| Err(Error::Invalid(Why::new(code, format!("{row}: {text}")).with("row", row.id).with("intent", id)));
    let lead = lead()?;
    let over = finished(row, id, team).is_ok();
    if by_agent && !over && lead.closed_by_human() {
        return Err(closed_by_user(row));
    }
    let ended = matches!(lead.life, Life::Closed | Life::Stopped);
    // workriver closes the teamlead of a finished team by itself.
    if lead.close_owed() || over && !ended {
        return no("work.lead_closing", "the teamlead has not closed yet. Set its harness and model after it closes.");
    }
    if !ended {
        return no("work.lead_not_closed", "the teamlead has not ended. Only the user can close it: ask the user to close it, set its harness and model in the intent's menu and start it again there.");
    }
    if due(intent, team) {
        return no("work.lead_start_asked", "a start of the teamlead is asked for. Once it has started, only the user can close it, set its harness and model in the intent's menu and start it again there.");
    }
    if over {
        return Ok(());
    }
    restart(row, id, team, by_agent, || Ok(lead))
}

/// The team of intent `id`, which has finished.
pub(crate) fn finished<'t>(row: &Row, id: &IntentId, team: Option<&'t Team>) -> Result<&'t Team, Error> {
    team.filter(|t| t.state == TeamState::Finished)
        .ok_or_else(|| Error::Invalid(Why::new("work.team_not_finished", format!("{row}: the team of intent {id} has not finished")).with("row", row.id).with("intent", &id)))
}

/// W17. Only a finished team needs the agent, question and approval reads. A question of the
/// teamlead keeps it open (X3), so it is named first.
pub(crate) fn finishable<B: Backend>(row: &Row, id: &IntentId, team: Option<&Team>, others: &dyn Others<B>, view: &B::View<'_>) -> Result<(), Error> {
    let team = finished(row, id, team)?;
    team.handoff.as_ref().ok_or_else(|| broken(format!("a finished team of intent {id} without a handoff")))?;
    let agents = others.agents_of(view, id)?;
    if let Some(a) = agents.iter().find(|a| !a.closed()) {
        if let Some(q) = others.waiting_question(view, &a.agent.id)? {
            return Err(Error::Invalid(Why::new("work.question_waits", format!("{row}: question {q} of the intent's agent {} waits for the user", a.agent.id)).with("row", row.id).with("agent", &a.agent.id).with("question", &q)));
        }
        return Err(Error::Invalid(Why::new("work.agent_not_closed", format!("{row}: agent {} of the intent is not closed", a.agent.id)).with("row", row.id).with("agent", &a.agent.id)));
    }
    for a in &agents {
        if others.pending_approval(view, &a.agent.id)? {
            return Err(Error::Invalid(Why::new("work.approval_pending", format!("{row}: an approval of the intent's agents is pending")).with("row", row.id)));
        }
    }
    Ok(())
}

fn in_open_project(row: &Row, project: &projects::Project) -> Result<(), Error> {
    if project.state != ProjectState::Open {
        let id = &project.id;
        return Err(Error::Invalid(Why::new("work.project_not_open", format!("{row}: project {id} is not open")).with("row", row.id).with("project", id)));
    }
    Ok(())
}

pub(crate) fn open(row: &Row, intent: &Intent) -> Result<(), Error> {
    match intent.state {
        IntentState::Draft | IntentState::Delegated => Ok(()),
        s => Err(Error::Invalid(Why::new("work.intent_not_open", format!("{row}: intent {} is {s:?}", intent.id)).with("row", row.id).with("intent", &intent.id))),
    }
}

pub(crate) fn draft(row: &Row, intent: &Intent) -> Result<(), Error> {
    match intent.state {
        IntentState::Draft => Ok(()),
        s => Err(Error::Invalid(Why::new("work.intent_not_draft", format!("{row}: intent {} is {s:?}, not a draft", intent.id)).with("row", row.id).with("intent", &intent.id))),
    }
}

fn annotatable(row: &Row, task: &Task) -> Result<(), Error> {
    if task.state == TaskState::Dropped {
        return Err(Error::Invalid(format!("{row}: task {} is dropped", task.no).into()));
    }
    // The record of what the user said yes or no to. W39 refuses whatever is over, in its own words.
    if row.id == "T10" && task.subkind.as_deref() == Some(kinds::MERGE) && task.state == TaskState::Answered {
        return Err(Error::Invalid(format!("{row}: merge gate {} is answered, and what the user was shown is not added to: put this on the task it belongs to", task.no).into()));
    }
    Ok(())
}

/// What T10 and W39 ask of the task and the note itself; `asked`: added to what the task asks, by
/// the user only while it is not done. `files`: it comes with some, which can be all of it.
fn notable(row: &Row, intent: &Intent, task: &Task, asked: bool, text: &str, files: bool) -> Result<(), Error> {
    annotatable(row, task)?;
    if asked && row.id == "W39" {
        delegated(row, intent)?;
        if matches!(task.state, TaskState::Delivered | TaskState::Answered) {
            return Err(Error::Invalid(Why::new("work.task_over", format!("{row}: task {} is {:?}; what it asked is not changed after that: ask the teamlead for more work", task.no, task.state))));
        }
    }
    if shows_nothing(text) && !files {
        let what = if asked { "a requirement" } else { "a note" };
        return Err(Error::Invalid(Why::new("empty", format!("{what} needs its text: --text \"...\" (or a file: --attach FILE)")).with("what", &"the note")));
    }
    Ok(())
}

/// What T10 asks of the task and the evidence itself.
fn provable(row: &Row, task: &Task, command: &str, result: &str) -> Result<(), Error> {
    annotatable(row, task)?;
    nonempty("the command", command)?;
    nonempty("the result", result)
}

// --- reads (R4-R8) ---
//
// Each takes the caller's view, so that a read across owners is one snapshot, and binds the
// caller in it. A list is returned whole (services.md 4.3).

/// W18a's parts that are `work`'s and chat's, written in `projects`' unit (`node` gives
/// `projects` this): the draft as W8 makes it, and the record card, posted by workriver as a
/// task's card is.
impl<B: WorkStore + ProjectsStore + MergesStore> TodoStarts<B> for Work<'_, B> {
    fn draft(&self, unit: &mut B::Unit<'_>, project: &ProjectId, title: &str, goal: &str, size: Option<Size>) -> Result<(IntentId, i64), Error> {
        let intent = self.make(B::view(unit), project, &NewIntent { title: title.to_string(), goal: goal.to_string(), lead: None, size }, None)?;
        self.b.insert_intent(O, unit, &intent)?;
        self.others.make_teamlead(unit, project, &intent.id)?;
        Ok((intent.id, intent.no))
    }

    fn card(&self, unit: &mut B::Unit<'_>, project: &ProjectId, todo: &TodoId, text: &str) -> Result<MessageId, Error> {
        let sys = system()?;
        self.posts.todo_started(unit, &sys, &Place::main(Channel::Project(project.clone())), todo, text)
    }
}

/// W2b's to W2d's messages, posted in `projects`' unit.
impl<B: WorkStore + ProjectsStore + MergesStore> RulesPosts<B> for Work<'_, B> {
    fn suggested(&self, unit: &mut B::Unit<'_>, by: &Poster, project: &ProjectId, rules: &RulesId, why: &str) -> Result<MessageId, Error> {
        self.posts.rules(unit, by, &Place::main(Channel::Project(project.clone())), None, rules, why)
    }

    fn manager_told(&self, unit: &mut B::Unit<'_>, project: &ProjectId, under: Option<&MessageId>, rules: &RulesId, text: &str) -> Result<(), Error> {
        let place = Place { channel: Channel::Project(project.clone()), root: under.cloned() };
        self.posts.rules(unit, &system()?, &place, Some(Recipient::Manager), rules, text).map(drop)
    }

    fn teamleads_told(&self, unit: &mut B::Unit<'_>, project: &ProjectId, rules: &RulesId, text: &str) -> Result<(), Error> {
        let view = B::view(unit);
        let intents = self.b.intents(O, view, project, Some(Phase::UnderWay))?;
        let teams = self.b.teams_of(O, view, &intents.iter().map(|i| i.id.clone()).collect::<Vec<_>>())?;
        let mut told = Vec::new();
        for intent in &intents {
            let there = intent.machine.as_ref().map(|m| projects::active(self.b, view, m)).transpose()?;
            if takes_work(intent, teams.iter().find(|t| t.intent == intent.id)) && there == Some(true) {
                told.push(channel(intent));
            }
        }
        for place in told {
            self.posts.rules(unit, &system()?, &place, Some(Recipient::Teamlead), rules, text)?;
        }
        Ok(())
    }
}

/// W43's and W44's messages, posted in `projects`' unit.
impl<B: WorkStore + ProjectsStore + MergesStore> SchedulePosts<B> for Work<'_, B> {
    fn suggested(&self, unit: &mut B::Unit<'_>, by: &Poster, project: &ProjectId, schedule: &ScheduleId, why: &str) -> Result<MessageId, Error> {
        self.posts.schedule_suggestion(unit, by, &Place::main(Channel::Project(project.clone())), Recipient::Human, schedule, why)
    }

    fn answered(&self, unit: &mut B::Unit<'_>, project: &ProjectId, under: &MessageId, schedule: &ScheduleId, text: &str) -> Result<(), Error> {
        let place = Place { channel: Channel::Project(project.clone()), root: Some(under.clone()) };
        self.posts.schedule_suggestion(unit, &system()?, &place, Recipient::Manager, schedule, text).map(drop)
    }
}

/// R4 an intent: the user; its project's manager; its teamlead and workers; and a teamlead,
/// the intent its own supersedes or was split from, and those split from its own.
pub fn show_intent<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &IntentId) -> Result<Intent, Error> {
    let p = c.principal(view)?;
    let intent = found("intent", id, b.intent(O, view, id)?)?;
    let (followed_by, _) = followers(b, view, std::slice::from_ref(id))?.remove(id).unwrap_or_default();
    authorize(&p, Action::ReadIntent, &to_read(&intent, followed_by))?;
    Ok(intent)
}

/// R4, a project's intents without a successor, by rank, then number, then id; the user; its
/// manager.
pub fn intents<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId) -> Result<Vec<Intent>, Error> {
    intents_of(b, view, c, project, None)
}

/// R4 as [`intents`], those in `phase` only when one is named: the page's sidebar (under
/// way) and its list of ended intents (page.md 14.1).
pub fn intents_of<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId, phase: Option<Phase>) -> Result<Vec<Intent>, Error> {
    let p = c.principal(view)?;
    authorize(&p, Action::ReadIntent, &Target::project(project))?;
    Ok(b.intents(O, view, project, phase)?)
}

/// R4 as [`intents_of`], counted: how many intents of the project are in `phase` (the left
/// column's numbers, page.md 4).
pub fn count_intents<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId, phase: Phase) -> Result<u32, Error> {
    let p = c.principal(view)?;
    authorize(&p, Action::ReadIntent, &Target::project(project))?;
    Ok(b.intent_count(O, view, project, phase)?)
}

/// R5 an intent's team: the one written by the machine it is delegated to; none before.
pub fn show_team<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, intent: &IntentId) -> Result<Option<Team>, Error> {
    let p = c.principal(view)?;
    let i = found("intent", intent, b.intent(O, view, intent)?)?;
    authorize(&p, Action::ReadTeam, &Target::intent(&i.project, intent))?;
    match &i.machine {
        Some(m) => Ok(b.team(O, view, intent, m)?),
        None => Ok(None),
    }
}

/// R6 an intent's lines by number, then id.
pub fn lines<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, intent: &IntentId) -> Result<Vec<Line>, Error> {
    let p = c.principal(view)?;
    let i = found("intent", intent, b.intent(O, view, intent)?)?;
    authorize(&p, Action::ReadLines, &Target::intent(&i.project, intent))?;
    Ok(b.lines(O, view, intent)?)
}

/// Where each open line of an intent stands, for a module that authorizes its own row (R6).
pub fn standings<B: WorkStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<HashMap<LineId, Standing>, Fault> {
    b.standings(O, view, intent)
}

/// R6 one line.
pub fn show_line<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &LineId) -> Result<Line, Error> {
    let p = c.principal(view)?;
    let line = found("line", id, b.line(O, view, id)?)?;
    let i = found("intent", &line.intent, b.intent(O, view, &line.intent)?)?;
    authorize(&p, Action::ReadLines, &Target::intent(&i.project, &i.id))?;
    Ok(line)
}

/// T3, W41: only an open line is ended.
fn still_open(row: &Row, line: &Line) -> Result<(), Error> {
    if line.state == LineState::Open { Ok(()) } else { Err(Error::Invalid(Why::new("work.line_over", format!("{row}: line {} is {:?}, not open", line.no, line.state)))) }
}

/// What a line is for, as written; a blank one is none.
fn said(purpose: &str) -> Option<String> {
    (!shows_nothing(purpose)).then(|| purpose.trim().to_string())
}

/// The kinds a line's branch is named by (README section 5.3, permissions.md T2).
const BRANCH_PREFIXES: [&str; 4] = ["feat/", "fix/", "chore/", "spike/"];

/// T2: a line's branch is its own: never its base nor the base's upstream
/// (everyone's commits on it would count as the line's), and, when `named` now, one of
/// [`BRANCH_PREFIXES`] and a name. The refusal says how to name it.
fn own_branch(row: &Row, branch: &str, base: &str, named: bool) -> Result<(), Error> {
    if branch == base || base.strip_prefix("origin/") == Some(branch) {
        return Err(Error::Invalid(format!("{row}: a line's branch must not be its base ({base}): create the line's own branch from {base} (git switch -c feat/<name> {base}) and give that").into()));
    }
    let named_with = |p: &str| branch.strip_prefix(p).is_some_and(|rest| !rest.is_empty());
    if named && !BRANCH_PREFIXES.iter().any(|p| named_with(p)) {
        let name = branch.rsplit('/').find(|w| !w.is_empty()).unwrap_or("name");
        return Err(Error::Invalid(format!("{row}: a line's branch starts with feat/, fix/, chore/ or spike/ and a name (feat/<name> for new work, fix/<name> for a fix, chore/<name> for the rest, spike/<name> for an experiment, which is never merged); {branch} does not: name it so, e.g. feat/{name}").into()));
    }
    Ok(())
}

/// T2: a branch and a base, where they are written: they stand in the record the user decides a merge
/// by, and no sentence can stand there as one. 255 bytes is what git can keep as a file's name.
fn plain_names(row: &Row, branch: Option<&str>, base: Option<&str>) -> Result<(), Error> {
    for (what, name) in [("branch", branch), ("base", base)] {
        let name = name.unwrap_or_default();
        let why = if name.contains(char::is_whitespace) {
            "has white space"
        } else if name.contains(char::is_control) || clean(name) != name {
            "has a control character"
        } else if name.len() > 255 {
            "is longer"
        } else {
            continue;
        };
        return Err(Error::Invalid(format!("{row}: the {what} is a name with no white space and no control character, of at most 255 bytes; this one {why}").into()));
    }
    Ok(())
}

/// Whether `branch` is a spike's: an experiment, never merged (T12).
pub fn is_spike(branch: &str) -> bool {
    branch.starts_with("spike/")
}

/// A task as R7 returns it, with what is recorded of it: its findings, evidence and notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskDetail {
    pub task: Task,
    /// The tasks it comes after.
    pub after: Vec<TaskId>,
    /// The gates put before it that are not over; not said to a blind worker.
    pub waits_for: Vec<TaskId>,
    /// The delivery note's text, when it is here.
    pub delivery_note: Option<String>,
    pub delivery_long: bool,
    /// What it handed in, or the user answered; not said to a blind worker.
    pub output: Option<Output>,
    /// What it handed in with that, by document.
    pub more: Vec<Handed>,
    /// The versions the teamlead gave it, by document, then version.
    pub given: Vec<Given>,
    pub evidence: Vec<Evidence>,
    pub findings: Vec<Finding>,
    pub notes: Vec<Note>,
    /// What was added to its findings, each finding's oldest first.
    pub additions: Vec<Note>,
    /// A gate: a task it comes after was dropped (README 5.4); the teamlead deals with it.
    pub predecessor_dropped: bool,
}

/// A task as an intent's list gives it (R7): its row and the tasks it comes after, and
/// nothing its detail reads besides (its findings, evidence, notes, delivery note).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRow {
    pub task: Task,
    pub after: Vec<TaskId>,
    /// The subject of a review in the flow, independent of its prerequisites.
    pub review_of: Option<TaskId>,
    /// The tasks that reported the findings this task answers, for the flow alone.
    pub finding_sources: Vec<TaskId>,
    /// The tasks that supplied the outputs this task works from, for the flow alone.
    pub given_sources: Vec<TaskId>,
    /// An implement task delivered with no check run; not said to a blind worker.
    pub untested: bool,
    /// The commits linked to it by hand (T21, W40), by their ids; not said to a blind worker.
    pub linked: Vec<String>,
}

/// What a delivery with these checks and findings counts.
fn counted(checks: &[Evidence], findings: &[NewFinding]) -> Counted {
    let mut n = Counted::default();
    for e in checks {
        *match e.outcome {
            Some(Outcome::Passed) => &mut n.passed,
            Some(Outcome::Failed) => &mut n.failed,
            None => &mut n.not_said,
        } += 1;
    }
    for f in findings {
        *match f.level {
            Level::P1 => &mut n.p1,
            Level::P2 => &mut n.p2,
            Level::P3 => &mut n.p3,
        } += 1;
    }
    n
}

/// What the teamlead is told with the delivery of task `id`, before its text: the numbers of what it
/// hands in and what the delivery counted, so a message given again says the same.
pub fn delivered_with<B: WorkStore>(b: &B, view: &B::View<'_>, id: &TaskId, message: &MessageId) -> Result<Option<String>, Fault> {
    let Some(task) = b.task(O, view, id)? else { return Ok(None) };
    let mut said: Vec<String> = vec![outputs::handed_in(b, view, id, message)?];
    let Some(n) = task.counted else { return Ok(said.pop()) };
    if n.passed + n.failed + n.not_said > 0 {
        let more = if n.not_said > 0 { format!(", {} not said", n.not_said) } else { String::new() };
        said.push(format!("Evidence: {} passed, {} failed{more}.", n.passed, n.failed));
    } else if !matches!(task.kind, Kind::Design | Kind::Research) {
        // Those hand in a note, not checks.
        said.push("No checks run.".to_string());
    }
    let per: Vec<String> = [("P1", n.p1), ("P2", n.p2), ("P3", n.p3)].into_iter().filter(|(_, n)| *n > 0).map(|(name, n)| format!("{name} {n}")).collect();
    if !per.is_empty() {
        said.push(format!("Findings: {}.", per.join(", ")));
    }
    Ok(Some(said.join(" ") + &still_asked(&n.gates)))
}

/// The one writer whose evidence a reader is limited to, if any (R8: a blind worker reads
/// only what it wrote itself).
fn only_by(p: &Principal<'_>) -> Option<AgentId> {
    p.blind().and(p.agent_id().cloned())
}

fn findings_seen(p: &Principal<'_>, task: &Task) -> bool {
    // A finding is written by its review task's agent.
    task.agent.as_ref().is_some_and(|by| sight(p, Thing::Written { by, task: &task.id }) == Sight::Whole)
}

/// Whether a reader may read a note (R8: a blind worker, what was added to its own task, which is
/// part of what it asks, and to a finding what it added itself).
fn note_seen(p: &Principal<'_>, n: &Note) -> bool {
    only_by(p).is_none_or(|me| n.finding.is_none() || n.by == By::Agent(me))
}

fn by_task<T>(rows: Vec<T>, task: impl Fn(&T) -> Option<&TaskId>) -> HashMap<TaskId, Vec<T>> {
    let mut groups = HashMap::<TaskId, Vec<T>>::new();
    for row in rows {
        if let Some(id) = task(&row) {
            groups.entry(id.clone()).or_default().push(row);
        }
    }
    groups
}

/// The details of tasks: one read per kind of child for them all, of the children the
/// reader may see alone: a blind worker's evidence is its own,
/// its notes all, its findings those of a task whose findings it may read, and of what was
/// added to them its own.
fn details<B: WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, others: &dyn Others<B>, p: &Principal<'_>, tasks: Vec<Task>) -> Result<Vec<TaskDetail>, Error> {
    let ids: Vec<TaskId> = tasks.iter().map(|t| t.id.clone()).collect();
    let blind = p.blind().is_some();
    let deps = b.deps_of(O, view, &ids)?;
    let seen: Vec<TaskId> = tasks.iter().filter(|t| !blind || findings_seen(p, t)).map(|t| t.id.clone()).collect();
    let findings = if seen.is_empty() { Vec::new() } else { b.findings_of(O, view, &seen)? };
    let evidence = b.evidence_of(O, view, &ids, only_by(p).as_ref())?;
    let (additions, notes): (Vec<Note>, Vec<Note>) = b.notes_of(O, view, &ids)?.into_iter().filter(|n| note_seen(p, n)).partition(|n| n.finding.is_some());
    let outputs = if blind { Vec::new() } else { b.outputs_of(O, view, &ids)? };
    let messages: Vec<MessageId> = outputs.iter().filter(|o| !o.gate).map(|o| o.id.clone()).collect();
    let texts = if messages.is_empty() { Vec::new() } else { others.texts(view, &chat::scope(p)?, &messages)? };
    let mut outputs = by_task(outputs, |o| Some(&o.task));
    let mut given = outputs::given(b, view, &ids, blind)?;
    let mut held = by_task(if blind { Vec::new() } else { gates_before(b, view, &ids)? }, |t| t.blocks.as_ref());
    let mut deps = by_task(deps, |(task, _, _)| Some(task));
    let mut evidence = by_task(evidence, |e| Some(&e.task));
    let mut findings = by_task(findings, |f| Some(&f.task));
    let mut notes = by_task(notes, |n| n.task.as_ref());
    let mut additions = by_task(additions, |n| n.task.as_ref());
    let texts: HashMap<_, _> = texts.into_iter().collect();
    let mut out = Vec::new();
    for mut task in tasks {
        let mine = deps.remove(&task.id).unwrap_or_default();
        let predecessor_dropped = task.kind == Kind::Gate && mine.iter().any(|(_, _, s)| *s == Some(TaskState::Dropped));
        let after = mine.into_iter().map(|(_, id, _)| id).collect();
        let evidence = evidence.remove(&task.id).unwrap_or_default();
        let findings = findings.remove(&task.id).unwrap_or_default();
        let notes = notes.remove(&task.id).unwrap_or_default();
        let additions = additions.remove(&task.id).unwrap_or_default();
        let delivery = task.delivery.as_ref().and_then(|m| texts.get(m));
        let delivery_note = delivery.map(|(text, _)| text.clone());
        let delivery_long = delivery.is_some_and(|(_, long)| *long);
        if blind {
            task.asked = None;
            task.ran_model = None;
            task.delivery = None;
            task.counted = None;
            task.made_by = None;
            task.blocks = None;
        }
        let (mut output, mut more) = (None, Vec::new());
        for o in outputs.remove(&task.id).unwrap_or_default() {
            if o.gate || task.delivery.as_ref() == Some(&o.id) {
                output = Some(o);
            } else {
                let (text, long) = texts.get(&o.id).cloned().unzip();
                more.push(Handed { output: o, text, long: long.unwrap_or_default() });
            }
        }
        if output.is_none() && !blind && (task.delivery.is_some() || task.answer.is_some()) {
            return Err(Fault::new(FaultKind::Broken, format!("task {} handed something in and has no output", task.id)).into());
        }
        let given = given.remove(&task.id).unwrap_or_default();
        let waits_for = held.remove(&task.id).unwrap_or_default().into_iter().map(|g| g.id).collect();
        out.push(TaskDetail { task, after, waits_for, delivery_note, delivery_long, output, more, given, evidence, findings, notes, additions, predecessor_dropped });
    }
    Ok(out)
}

/// R7 an intent's tasks by number, then id; R8 for a blind worker: its blind task alone.
pub fn tasks<B: WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, intent: &IntentId) -> Result<Vec<TaskRow>, Error> {
    let p = c.principal(view)?;
    let i = found("intent", intent, b.intent(O, view, intent)?)?;
    let rows = if let Some(blind) = p.blind() {
        let task = found("task", &blind.task, b.task(O, view, &blind.task)?)?;
        authorize(&p, Action::ReadTasks, &task_target(&i, &task))?;
        if &task.intent != intent { Vec::new() } else { vec![task] }
    } else {
        authorize(&p, Action::ReadTasks, &Target::intent(&i.project, intent))?;
        b.tasks(O, view, intent)?
    };
    let blind = p.blind().is_some();
    let unchecked: HashSet<TaskId> = if blind { HashSet::new() } else { b.unchecked_in(O, view, intent)?.into_iter().collect() };
    let ids: Vec<TaskId> = rows.iter().map(|t| t.id.clone()).collect();
    let mut deps = by_task(b.deps_of(O, view, &ids)?, |(task, _, _)| Some(task));
    let mut linked = by_task(if blind { Vec::new() } else { b.commit_links(O, view, intent)? }, |(_, task)| Some(task));
    let mut documents = HashMap::new();
    let mut given = HashMap::<TaskId, Vec<TaskId>>::new();
    let mut sources = HashMap::<TaskId, Vec<TaskId>>::new();
    if !blind {
        for (task, source) in b.given_sources(O, view, &ids)? {
            given.entry(task).or_default().push(source);
        }
        let reviews: Vec<_> = rows.iter().filter(|t| t.kind == Kind::Review && t.reviews.is_none()).map(|t| t.id.clone()).collect();
        if !reviews.is_empty() {
            documents.extend(b.document_reviews(O, view, &reviews)?);
        }
        let fixes: Vec<_> = rows.iter().filter(|t| !t.causes.is_empty()).map(|t| t.id.clone()).collect();
        if !fixes.is_empty() {
            for (task, source) in b.finding_sources(O, view, &fixes)? {
                sources.entry(task).or_default().push(source);
            }
        }
    }
    Ok(rows
        .into_iter()
        .map(|mut task| {
            // R8, as in `details`: a blind worker is not told what its task was run with.
            if blind {
                task.asked = None;
                task.ran_model = None;
                task.delivery = None;
                task.counted = None;
                task.made_by = None;
                task.blocks = None;
            }
            let after = deps.remove(&task.id).unwrap_or_default().into_iter().map(|(_, id, _)| id).collect();
            let linked = linked.remove(&task.id).unwrap_or_default().into_iter().map(|(hash, _)| hash).collect();
            let review_of = if blind { None } else { task.reviews.clone().or_else(|| documents.remove(&task.id)) };
            let finding_sources = sources.remove(&task.id).unwrap_or_default();
            let given_sources = given.remove(&task.id).unwrap_or_default();
            TaskRow { untested: unchecked.contains(&task.id), linked, task, after, review_of, finding_sources, given_sources }
        })
        .collect())
}

/// The lead's R7 tasks also give its own notes and open findings across the whole intent.
pub(crate) fn for_lead<B: WorkStore>(b: &B, view: &B::View<'_>, intent: &IntentId, by: &AgentId, tasks: &[TaskRow]) -> Result<(Vec<Finding>, Vec<Note>), Fault> {
    let ids: Vec<_> = tasks.iter().map(|r| r.task.id.clone()).collect();
    let mut groups = by_task(b.findings_of(O, view, &ids)?, |f| Some(&f.task));
    let findings = ids.iter().flat_map(|id| groups.remove(id).unwrap_or_default()).filter(|f| f.state == FindingState::Open).collect();
    let mut notes = b.latest_notes(O, view, intent, by, 5)?;
    notes.reverse();
    Ok((findings, notes))
}

/// R7 one task; R8 for a blind worker, its blind task.
pub fn show_task<B: WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, others: &dyn Others<B>, c: &Caller<'_, B>, id: &TaskId) -> Result<TaskDetail, Error> {
    let p = c.principal(view)?;
    let task = readable(b, view, &p, id)?;
    Ok(details(b, view, others, &p, vec![task])?.remove(0))
}

/// The line whose commits can be linked to a task: its own, when it is no gate.
fn linkable(task: &Task) -> Result<&LineId, Error> {
    if task.kind == Kind::Gate { Err(Error::Invalid(Why::new("commit.of_gate", "a commit is linked to no gate"))) } else { Ok(&task.line) }
}

/// T21, W40: the line whose commits the caller may link to the task.
pub fn line_to_link<B: WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &TaskId) -> Result<LineId, Error> {
    let task = found("task", id, b.task(O, view, id)?)?;
    let intent = found("intent", &task.intent, b.intent(O, view, &task.intent)?)?;
    authorize(&c.principal(view)?, Action::TaskCommit, &task_target(&intent, &task))?;
    linkable(&task).cloned()
}

/// The tasks each finding of `t` led to, by number, for a reader [`show_task`] gave it to: they
/// are of its intent.
pub fn led_to<B: WorkStore>(b: &B, view: &B::View<'_>, t: &TaskDetail) -> Result<HashMap<FindingId, Vec<TaskId>>, Fault> {
    let ids: Vec<FindingId> = t.findings.iter().map(|f| f.id.clone()).collect();
    let mut out: HashMap<FindingId, Vec<TaskId>> = ids.iter().map(|id| (id.clone(), Vec::new())).collect();
    if !ids.is_empty() {
        for (f, task) in b.caused_by(O, view, &ids)? {
            out.entry(f).or_default().push(task);
        }
    }
    Ok(out)
}

/// Whether `t`, given by [`show_task`], is a delivered review that no gate comes after: said to its teamlead,
/// who makes the user's gates, and to nobody else. What follows a task is put after it, reviews it, is given an
/// output of it or answers a finding of it, and what follows that; a dropped gate asks nobody.
pub fn no_gate_after<B: WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, t: &Task) -> Result<bool, Error> {
    if c.principal(view)?.who() != Who::Teamlead || t.kind != Kind::Review || t.state != TaskState::Delivered {
        return Ok(false);
    }
    let all: HashMap<TaskId, Task> = b.tasks(O, view, &t.intent)?.into_iter().map(|t| (t.id.clone(), t)).collect();
    let ids: Vec<TaskId> = all.keys().cloned().collect();
    let found: HashMap<FindingId, TaskId> = b.findings_of(O, view, &ids)?.into_iter().map(|f| (f.id, f.task)).collect();
    let handed: HashMap<MessageId, TaskId> = b.outputs_of(O, view, &ids)?.into_iter().map(|o| (o.id, o.task)).collect();
    // Each task with one it follows, then by the one followed.
    let mut follow: Vec<(TaskId, TaskId)> = b.deps_of(O, view, &ids)?.into_iter().map(|(task, before, _)| (task, before)).collect();
    follow.extend(b.given_to(O, view, &ids)?.into_iter().filter_map(|(task, output, _)| Some((task, handed.get(&output)?.clone()))));
    follow.extend(all.values().flat_map(|t| t.reviews.iter().chain(t.causes.iter().filter_map(|f| found.get(f))).map(|before| (t.id.clone(), before.clone()))));
    let mut later = by_task(follow, |(_, before)| Some(before));
    let mut left = vec![t.id.clone()];
    while let Some(before) = left.pop() {
        for (next, _) in later.remove(&before).unwrap_or_default() {
            if all.get(&next).is_some_and(|t| t.kind == Kind::Gate && t.state != TaskState::Dropped) {
                return Ok(false);
            }
            left.push(next);
        }
    }
    Ok(true)
}

/// Whether `t`, given by [`show_task`], is a merge gate its project does not ask for: said to its teamlead
/// alone, while it can still be dropped for that. An earlier no to the same commit on the same line asks for one, whatever the project says (T12).
pub fn yes_not_needed<B: WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, t: &Task) -> Result<bool, Error> {
    let Some(commit) = t.reviewed_sha.as_deref().filter(|_| t.kind == Kind::Gate && matches!(t.state, TaskState::Todo | TaskState::Waiting)) else { return Ok(false) };
    if c.principal(view)?.who() != Who::Teamlead {
        return Ok(false);
    }
    let intent = found("intent", &t.intent, b.intent(O, view, &t.intent)?)?;
    if found("project", &intent.project, projects::project(b, view, &intent.project)?)?.merge_yes == MergeYes::User {
        return Ok(false);
    }
    let mut others = b.merge_gates(O, view, &t.line)?;
    others.retain(|g| g.id != t.id);
    Ok(asked_to_merge(&others, commit).is_none())
}

/// What follows each of these intents (decision 81), in one read: the intents that supersede
/// it or were split from it, by id, and whether one supersedes it (it is an earlier attempt).
/// An intent nothing follows has no entry.
fn followers<B: WorkStore>(b: &B, view: &B::View<'_>, ids: &[IntentId]) -> Result<HashMap<IntentId, (Vec<IntentId>, bool)>, Fault> {
    let mut out: HashMap<IntentId, (Vec<IntentId>, bool)> = HashMap::new();
    for (of, by, supersedes) in b.followers(O, view, ids)? {
        let (followed_by, earlier) = out.entry(of).or_default();
        followed_by.push(by);
        *earlier |= supersedes;
    }
    Ok(out)
}

/// R4's target: an intent, with what follows it ([`followers`]) and what it was split from.
fn to_read(intent: &Intent, followed_by: Vec<IntentId>) -> Target {
    Target { followed_by, split_from: intent.split_from.clone(), ..Target::intent(&intent.project, &intent.id) }
}

/// An intent the caller may read (R4), given what follows it ([`followers`]), with whether it
/// is an earlier attempt; none when R4 refuses it, as for an intent that is not here (page.md
/// 3.4: an id carries no right).
fn readable_intent(p: &Principal<'_>, intent: Intent, (followed_by, earlier): (Vec<IntentId>, bool)) -> Result<Option<(Intent, bool)>, Error> {
    match authorize(p, Action::ReadIntent, &to_read(&intent, followed_by)) {
        Ok(_) => Ok(Some((intent, earlier))),
        Err(Error::NotAllowed(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The intents of these ids the caller may read (R4), each with whether it is an earlier
/// attempt; the others are left out, as those that are not here (page.md 3.4).
pub fn named_intents<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, ids: &[IntentId]) -> Result<Vec<(Intent, bool)>, Error> {
    let p = c.principal(view)?;
    let intents = b.intents_in(O, view, ids)?;
    let mut follow = followers(b, view, &intents.iter().map(|i| i.id.clone()).collect::<Vec<_>>())?;
    let mut out = Vec::new();
    for i in intents {
        let f = follow.remove(&i.id).unwrap_or_default();
        out.extend(readable_intent(&p, i, f)?);
    }
    Ok(out)
}

/// The tasks of these ids the caller may read (R7; R8 for a blind worker: its own task),
/// each with its intent and whether that intent is an earlier attempt; the others are left
/// out (page.md 3.4).
pub fn named_tasks<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, ids: &[TaskId]) -> Result<Vec<(Task, Intent, bool)>, Error> {
    let p = c.principal(view)?;
    let tasks = b.tasks_in(O, view, ids)?;
    let mut of: Vec<IntentId> = tasks.iter().map(|t| t.intent.clone()).collect();
    of.sort();
    of.dedup();
    let follow = followers(b, view, &of)?;
    let mut intents = HashMap::new();
    for i in b.intents_in(O, view, &of)? {
        let earlier = follow.get(&i.id).is_some_and(|(_, earlier)| *earlier);
        intents.insert(i.id.clone(), (i, earlier));
    }
    let mut out = Vec::new();
    for t in tasks {
        let (intent, earlier) = intents.get(&t.intent).cloned().ok_or_else(|| Fault::new(FaultKind::Broken, format!("task {} names intent {}, which is not here", t.id, t.intent)))?;
        match authorize(&p, Action::ReadTasks, &task_target(&intent, &t)) {
            Ok(_) => out.push((t, intent, earlier)),
            Err(Error::NotAllowed(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(out)
}

/// The present attempt of the project's intent number `no`, if the caller may read it (R4;
/// page.md 3.4 (b): a typed `i14`).
pub fn intent_by_no<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId, no: i64) -> Result<Option<Intent>, Error> {
    let p = c.principal(view)?;
    match b.intent_by_no(O, view, project, no)? {
        Some(i) => {
            let f = followers(b, view, std::slice::from_ref(&i.id))?.remove(&i.id).unwrap_or_default();
            Ok(readable_intent(&p, i, f)?.map(|(i, _)| i))
        }
        None => Ok(None),
    }
}

/// An intent's task number `no`, if the caller may read it (R7; page.md 3.4 (b): a typed
/// `i14#5`).
pub fn task_by_no<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, intent: &Intent, no: i64) -> Result<Option<Task>, Error> {
    let p = c.principal(view)?;
    let Some(t) = b.task_by_no(O, view, &intent.id, no)? else { return Ok(None) };
    match authorize(&p, Action::ReadTasks, &task_target(intent, &t)) {
        Ok(_) => Ok(Some(t)),
        Err(Error::NotAllowed(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// R7 how many of an intent's tasks are in each state (page.md 14.1, `intents/{id}`).
pub fn task_counts<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, intent: &Intent) -> Result<Vec<(TaskState, i64)>, Error> {
    let p = c.principal(view)?;
    authorize(&p, Action::ReadTasks, &Target::intent(&intent.project, &intent.id))?;
    Ok(b.task_counts(O, view, &intent.id)?)
}

/// Every gate waiting for the user, oldest first: those of intents under way in these
/// projects, the open ones (page.md 7.2; one read for "needs you" and the numbers). Its
/// caller checks R1 for the user or R7 for the gates in a manager's brief.
pub fn waiting_gates<B: WorkStore>(b: &B, view: &B::View<'_>, projects: &BTreeSet<ProjectId>) -> Result<Vec<WaitingGate>, Fault> {
    b.waiting_gates(O, view, &projects.iter().cloned().collect::<Vec<_>>())
}

/// The intents of these ids, without a caller: what `views` counts by (its caller authorized
/// the read as the user's).
pub fn intents_in<B: WorkStore>(b: &B, view: &B::View<'_>, ids: &[IntentId]) -> Result<Vec<Intent>, Fault> {
    b.intents_in(O, view, ids)
}

/// What a card draws of a task, by R7 (R8): its row without the text, and none of its children.
pub fn task_card<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &TaskId) -> Result<Task, Error> {
    let p = c.principal(view)?;
    let mut task = readable(b, view, &p, id)?;
    task.text.clear();
    if p.blind().is_some() {
        task.counted = None;
    }
    Ok(task)
}

/// The task `id`, authorized for R7 or R8 in the caller's view.
fn readable<B: WorkStore>(b: &B, view: &B::View<'_>, p: &Principal<'_>, id: &TaskId) -> Result<Task, Error> {
    let task = found("task", id, b.task(O, view, id)?)?;
    let intent = found("intent", &task.intent, b.intent(O, view, &task.intent)?)?;
    authorize(p, Action::ReadTasks, &task_target(&intent, &task))?;
    Ok(task)
}

/// T20 for a file of a delivery, of evidence or of a finding: asked in the task's thread, where
/// a post of the same agent about it would be.
fn may_attach(p: &Principal<'_>, intent: &Intent, task: &Task) -> Result<(), Error> {
    authorize(p, Action::AttachmentAdd, &Target::place(&intent.project, thread(intent, task)))?;
    Ok(())
}

/// R16 for a file of a record of `work`: its owner by the owner's own read (R7; R8 for a blind
/// worker), which refuses as it does, then the file in the task's thread. A message's file is
/// not asked here.
pub fn may_read_file_of<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, owner: &Owner) -> Result<(), Error> {
    let task = match owner {
        Owner::Evidence(id) => show_evidence(b, view, c, id)?.task,
        Owner::Finding(id) => show_finding(b, view, c, id)?.task,
        Owner::Note(id) => show_note(b, view, c, id)?,
        Owner::Message(id) => return Err(broken(format!("message {id} is no record of work"))),
    };
    let p = c.principal(view)?;
    let task = readable(b, view, &p, &task)?;
    let intent = found("intent", &task.intent, b.intent(O, view, &task.intent)?)?;
    authorize(&p, Action::ReadAttachment, &Target::place(&intent.project, thread(&intent, &task)))?;
    Ok(())
}

/// R7 one piece of evidence, as its task gives it (a blind worker: one it added itself; else
/// it is not here for it).
fn show_evidence<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &EvidenceId) -> Result<Evidence, Error> {
    let p = c.principal(view)?;
    let e = found("evidence", id, b.evidence(O, view, id)?)?;
    readable(b, view, &p, &e.task)?;
    if only_by(&p).is_some_and(|me| me != e.by) {
        return found("evidence", id, None);
    }
    Ok(e)
}

/// The task of a note, for a reader of the note ([`note_seen`]; else it is not here for it).
fn show_note<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &NoteId) -> Result<TaskId, Error> {
    let p = c.principal(view)?;
    let n = found("note", id, b.note(O, view, id)?)?;
    let task = n.task.clone().ok_or_else(|| broken(format!("note {id} is of no task")))?;
    readable(b, view, &p, &task)?;
    if note_seen(&p, &n) { Ok(task) } else { found("note", id, None) }
}

/// What was added to one finding, oldest first, for a reader of the finding.
pub fn additions<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, f: &Finding) -> Result<Vec<Note>, Error> {
    let p = c.principal(view)?;
    readable(b, view, &p, &f.task)?;
    Ok(b.notes_of(O, view, std::slice::from_ref(&f.task))?.into_iter().filter(|n| n.finding.as_ref() == Some(&f.id) && note_seen(&p, n)).collect())
}

/// What an agent is told with an addition to the finding `id`, before its text: which finding
/// it is, by the name its review gives it.
pub fn noted_with<B: WorkStore>(b: &B, view: &B::View<'_>, id: &FindingId) -> Result<Option<String>, Fault> {
    Ok(b.finding(O, view, id)?.map(|f| format!("Added to finding {} of task {}.", f.name(), f.task)))
}

/// R7 one finding, as its task gives it (a blind worker: one of a task whose findings it may
/// read; else it is not here for it).
pub fn show_finding<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &FindingId) -> Result<Finding, Error> {
    let p = c.principal(view)?;
    let f = found("finding", id, b.finding(O, view, id)?)?;
    let t = readable(b, view, &p, &f.task)?;
    seen_with(&p, f, &t)
}

/// [`show_finding`] of many findings: `task` gives the task each is of, as [`task_card`] gave it
/// to this caller in this view, so that one is read once for all of its findings; none: refused,
/// and so is the finding.
pub fn finding_card<'t, B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &FindingId, task: impl FnOnce(&TaskId) -> Result<Option<&'t Task>, Error>) -> Result<Option<Finding>, Error> {
    let f = found("finding", id, b.finding(O, view, id)?)?;
    let Some(t) = task(&f.task)? else { return Ok(None) };
    seen_with(&c.principal(view)?, f, t).map(Some)
}

/// `f`, for a reader of its task `t`: a blind one has only the findings it may see.
fn seen_with(p: &Principal<'_>, f: Finding, t: &Task) -> Result<Finding, Error> {
    if p.blind().is_some() && !findings_seen(p, t) {
        return found("finding", &f.id, None);
    }
    Ok(f)
}

// --- facts for other modules, in their own unit or view ---

/// Calls `f` after every committed change to `work`'s records, outside the unit: `node`
/// connects the reactions and the page service once.
pub fn watch<B: WorkStore>(b: &B, f: Box<dyn Fn() + Send + Sync>) {
    b.watch(O, f)
}

/// The blind task an agent's row names (access's binding: permissions.md 2), as `work`
/// holds it: its intent and its thread. The row names a task of ours: one that is not there,
/// is not blind, or is of a kind that is never done blind, is a fault.
pub fn blind_task<B: WorkStore>(b: &B, view: &B::View<'_>, task: &TaskId) -> Result<BlindTask, Fault> {
    match b.task(O, view, task)? {
        None => Err(Fault::new(FaultKind::Broken, format!("task {task}, which an agent's row names as its blind task, is not there"))),
        Some(t) if !t.blind || !t.kind.may_be_blind() => Err(Fault::new(FaultKind::Broken, format!("task {task}, which an agent's row names as its blind task, is not one"))),
        Some(t) => Ok(BlindTask { task: t.id, intent: t.intent, thread_root: t.thread_root }),
    }
}

/// An intent's project, for a module that authorizes its own row.
pub fn intent_project<B: WorkStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<Option<ProjectId>, Fault> {
    Ok(b.intent(O, view, intent)?.map(|i| i.project))
}

/// An intent channel's project and its team's machine (chat.md 4, `TeamOf`): none before the
/// first delegation, and none for an id that names no intent; still answered after the
/// intent ends.
pub fn team_of<B: WorkStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<Option<(ProjectId, MachineId)>, Fault> {
    Ok(b.intent(O, view, intent)?.and_then(|i| i.machine.map(|m| (i.project, m))))
}

/// Whether a line in `repository` is open, for `projects`' W3.
pub fn open_line_in<B: WorkStore>(b: &B, view: &B::View<'_>, repository: &RepositoryId) -> Result<bool, Fault> {
    b.open_line_in(O, view, repository)
}

/// The source of `repository` is changed in this unit, for `projects`' W3: the last commits of the
/// lines that ended before are not where it now points, so they are copied no more. **The unit
/// orders the two, not the clock.** No line in it is open.
pub fn leave_lines<B: WorkStore>(b: &B, unit: &mut B::Unit<'_>, repository: &RepositoryId) -> Result<(), Fault> {
    b.leave_lines(O, unit, repository)
}

/// Whether line `id` is left behind: nothing more of it is copied from where its row points.
pub(crate) fn left_behind<B: WorkStore>(b: &B, view: &B::View<'_>, id: &LineId) -> Result<bool, Fault> {
    b.left_behind(O, view, id)
}

/// The lines of `machine` whose code is copied to the data service, those that ended after
/// `since` with the open ones, for the list it is given (`code`).
pub fn copied_lines<B: WorkStore>(b: &B, view: &B::View<'_>, machine: &MachineId, since: SystemTime) -> Result<Vec<Copied>, Fault> {
    b.copied_lines(O, view, machine, since)
}

/// The team `machine` wrote for `intent`, for a module that authorizes its own row
/// (`agents`: a launch's team, the fence of `agent start` and `agent resume`).
pub fn team<B: WorkStore>(b: &B, view: &B::View<'_>, intent: &IntentId, machine: &MachineId) -> Result<Option<Team>, Fault> {
    b.team(O, view, intent, machine)
}

/// The user's close of an intent's teamlead takes the mark up to the request, in the unit
/// that writes the close (data.md 6.1): `tried` of its team, on the intent's machine, reaches
/// the intent's `start_try`. `agents`' user's close calls it.
pub fn take_tried_up<B: WorkStore>(b: &B, unit: &mut B::Unit<'_>, intent: &IntentId) -> Result<(), Error> {
    let view = B::view(unit);
    let i = b.intent(O, view, intent)?.ok_or_else(|| broken(format!("intent {intent} is not here")))?;
    let machine = i.machine.as_ref().ok_or_else(|| broken(format!("intent {intent}, whose teamlead was closed, is delegated to no machine")))?;
    let t = b.team(O, view, intent, machine)?.ok_or_else(|| broken(format!("intent {intent} has no team on {machine}")))?;
    b.update_team(O, unit, &Team { tried: i.start_try, ..t })?;
    Ok(())
}

/// The tasks `agent` holds that are `doing`, by number (the first one's thread
/// gets system messages about the agent).
pub fn doing_of<B: WorkStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault> {
    b.doing_of(O, view, agent)
}

/// The tasks these agents hold that are `doing`, by number then id. "Needs you"
/// takes the first task of each agent.
pub fn doing_in<B: WorkStore>(b: &B, view: &B::View<'_>, agents: &[AgentId]) -> Result<Vec<Task>, Fault> {
    b.doing_in(O, view, agents)
}

/// The tasks of these intents that an agent holds and that are `todo` or `doing`, by number
/// then id.
pub(crate) fn held_in<B: WorkStore>(b: &B, view: &B::View<'_>, intents: &[IntentId]) -> Result<Vec<Task>, Fault> {
    b.held_in(O, view, intents)
}

/// Of these tasks, those that do not come after a gate that waits: the agent of one that does
/// waits on the user, and the gate says so.
pub(crate) fn not_on_a_gate<B: WorkStore>(b: &B, view: &B::View<'_>, held: Vec<Task>) -> Result<Vec<Task>, Fault> {
    let deps = b.deps_of(O, view, &held.iter().map(|t| t.id.clone()).collect::<Vec<_>>())?;
    let waiting: Vec<TaskId> = deps.iter().filter(|(_, _, s)| *s == Some(TaskState::Waiting)).map(|(_, after, _)| after.clone()).collect();
    let gates: BTreeSet<TaskId> = b.tasks_in(O, view, &waiting)?.into_iter().filter(|t| t.kind == Kind::Gate).map(|t| t.id).collect();
    let on_gate: BTreeSet<&TaskId> = deps.iter().filter(|(_, after, _)| gates.contains(after)).map(|(t, _, _)| t).collect();
    Ok(held.into_iter().filter(|t| !on_gate.contains(&t.id)).collect())
}

/// What the teamlead is told of the gates put before a task that ended first: they stay until
/// someone drops them.
fn still_asked(gates: &[impl std::fmt::Display]) -> String {
    gates.iter().map(|g| format!(" Gate {g}, put before it, still asks the user, and an answer comes to you; if it is not needed any more: `workriver task drop {g} --reason WHY`.")).collect()
}

/// The gates put before `task` that are not over, in the order they were made.
fn gates_left<B: WorkStore>(b: &B, view: &B::View<'_>, task: &TaskId) -> Result<Vec<TaskId>, Fault> {
    let mut gates = gates_before(b, view, std::slice::from_ref(task))?;
    gates.sort_by_key(|g| g.no);
    Ok(gates.into_iter().map(|g| g.id).collect())
}

/// What an agent is told of a gate that is over, put before its task `held`. The message may wait
/// in its queue while the task goes to another or ends, so it looks first.
fn go_on(held: &TaskId) -> String {
    format!("Look first with `workriver task show {held}`: if it is not yours any more or is over, stop and tell your teamlead; else go on with it.")
}

/// When the last gate before a task `agent` holds ended: until then it waited on the user.
pub(crate) fn gate_ended<B: WorkStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<Option<SystemTime>, Fault> {
    b.gate_ended(O, view, agent)
}

/// Whether a gate of the intent waits for the user, and when the last of them ended.
pub(crate) fn gates_in<B: WorkStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<Gates, Fault> {
    b.gates_in(O, view, intent)
}

/// The gates put before `tasks` that are not over: they wait for the user, or do in the next pass.
fn gates_before<B: WorkStore>(b: &B, view: &B::View<'_>, tasks: &[TaskId]) -> Result<Vec<Task>, Fault> {
    let after: Vec<TaskId> = b.deps_of(O, view, tasks)?.into_iter().filter(|(.., s)| matches!(s, Some(TaskState::Todo | TaskState::Waiting))).map(|(_, after, _)| after).collect();
    if after.is_empty() {
        return Ok(Vec::new());
    }
    Ok(b.tasks_in(O, view, &after)?.into_iter().filter(|t| t.blocks.as_ref().is_some_and(|held| tasks.contains(held))).collect())
}

/// T5a: a gate put before `held` is a gate, that task is not over and no gate itself, and the gate
/// has nothing that says where else it stands.
fn may_hold(row: &Row, new: &NewTask, held: &Task) -> Result<(), Error> {
    let refuse = |why: String| Err(Error::Invalid(format!("{row}: {why}").into()));
    if new.kind != Kind::Gate {
        return refuse("only a gate is put before a task: --kind gate --gate deploy|test|decide".into());
    }
    if new.subkind.as_deref() == Some(kinds::MERGE) {
        return refuse("a merge gate is not put before a task: give it --line".into());
    }
    if held.kind == Kind::Gate {
        return refuse(format!("task {} is a gate; no gate is put before a gate", held.no));
    }
    if !matches!(held.state, TaskState::Todo | TaskState::Doing) {
        return refuse(format!("task {} is {:?}; a gate is put before a task to do or under way", held.no, held.state));
    }
    if new.blind || new.line.is_some() || new.reviews.is_some() || !(new.after.is_empty() && new.inputs.is_empty() && new.revises.is_empty() && new.causes.is_empty()) {
        return refuse("a gate put before a task stands where that task does: give it no line, order, input, review or finding".into());
    }
    Ok(())
}

/// Every intent of a project, also one another took the place of, for a module that authorizes
/// its own row.
pub(crate) fn all_intents<B: WorkStore>(b: &B, view: &B::View<'_>, project: &ProjectId) -> Result<Vec<Intent>, Fault> {
    b.all_intents(O, view, project)
}

/// The tasks of these ids, those that are here, for a module that authorizes its own row.
pub(crate) fn tasks_in<B: WorkStore>(b: &B, view: &B::View<'_>, ids: &[TaskId]) -> Result<Vec<Task>, Fault> {
    b.tasks_in(O, view, ids)
}

/// The delegated intents of these projects, by number, without a caller: what `views` reads
/// for the user it authorized.
pub(crate) fn delegated_in<B: WorkStore>(b: &B, view: &B::View<'_>, projects: &BTreeSet<ProjectId>) -> Result<Vec<Intent>, Fault> {
    b.delegated_in(O, view, &projects.iter().cloned().collect::<Vec<_>>())
}

/// Whether a gate of `agent`'s task waits (runtime.md 6): a task
/// assigned to it, `todo` or `doing`, comes after a gate that is `waiting`. A gate after a
/// task it delivered is not of its task.
pub fn waits_on_gate<B: WorkStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault> {
    let held: Vec<TaskId> = b.held_by(O, view, agent)?.into_iter().map(|t| t.id).collect();
    for (_, after, state) in b.deps_of(O, view, &held)? {
        if state == Some(TaskState::Waiting) && b.task(O, view, &after)?.is_some_and(|t| t.kind == Kind::Gate) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What W26 is checked against: the gate's task as a target, or no scope when there is no
/// such task (its answer is then `no_target`, inputs.md 1.2).
pub fn gate_target<B: WorkStore>(b: &B, view: &B::View<'_>, id: &TaskId) -> Result<Target, Error> {
    let Some(task) = b.task(O, view, id)? else { return Ok(Target::none()) };
    let intent = found("intent", &task.intent, b.intent(O, view, &task.intent)?)?;
    Ok(task_target(&intent, &task))
}

/// The tasks `agent` holds that are `todo` or `doing`, by number, for idle
/// reminders (runtime.md 6) and the restart notice (sidecar.md 9).
pub fn held_by<B: WorkStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault> {
    b.held_by(O, view, agent)
}

/// An intent, for a module that authorizes its own row.
pub fn intent<B: WorkStore>(b: &B, view: &B::View<'_>, id: &IntentId) -> Result<Option<Intent>, Fault> {
    b.intent(O, view, id)
}

/// A line, for a module that authorizes its own row.
pub fn line<B: WorkStore>(b: &B, view: &B::View<'_>, id: &LineId) -> Result<Option<Line>, Fault> {
    b.line(O, view, id)
}

/// The lines of these ids, those that are here, for a module that authorizes its own rows
/// ("needs you": each gate's line, read together).
pub fn lines_in<B: WorkStore>(b: &B, view: &B::View<'_>, ids: &[LineId]) -> Result<Vec<Line>, Fault> {
    b.lines_in(O, view, ids)
}

/// The delivered reviews of each (line, commit) pair: what a merge request of that commit
/// shows of its reviews, read for those commits alone.
pub fn reviews_of<B: WorkStore>(b: &B, view: &B::View<'_>, commits: &[(LineId, String)]) -> Result<Vec<Task>, Fault> {
    b.reviews_of(O, view, commits)
}

/// The merge gates of `line` that are not dropped, by number, for a module that authorizes its own row.
pub(crate) fn merge_gates<B: WorkStore>(b: &B, view: &B::View<'_>, line: &LineId) -> Result<Vec<Task>, Fault> {
    b.merge_gates(O, view, line)
}

/// Whether the user said yes to merging `commit` into the base of `line`, there or on any other line of the
/// same repository and base, for a module that authorizes its own row.
pub(crate) fn agreed_to_merge<B: WorkStore>(b: &B, view: &B::View<'_>, line: &Line, commit: &str) -> Result<bool, Fault> {
    b.agreed_to_merge(O, view, &line.repository, &line.base, commit)
}

/// Those of `gates`, all of one intent, that have an answer, in the order the answers were recorded: by the
/// number each was given as an output then. An answer's id gives no order (data.md 3).
pub(crate) fn answered_gates<B: WorkStore>(b: &B, view: &B::View<'_>, mut gates: Vec<Task>) -> Result<Vec<Task>, Fault> {
    let order: Vec<TaskId> = b.outputs_of(O, view, &gates.iter().map(|g| g.id.clone()).collect::<Vec<_>>())?.into_iter().map(|o| o.task).collect();
    gates.retain(|g| order.contains(&g.id));
    gates.sort_by_key(|g| order.iter().position(|id| *id == g.id));
    Ok(gates)
}

/// Which of a line's merge gates ([`merge_gates`]) says how the user stands on merging `commit`: the last
/// that asks about it, for none is made after one without an answer or with a yes (T5).
pub(crate) fn asked_to_merge<'a>(gates: &'a [Task], commit: &str) -> Option<&'a Task> {
    gates.iter().rfind(|g| g.reviewed_sha.as_deref() == Some(commit))
}

/// The findings of `lines`' reviews counted by state and by whether a delivered task has
/// the finding as its cause (README 5.6: an accepted finding is handled when any of its
/// fixes is delivered): (line, state, handled, how many).
pub fn finding_counts<B: WorkStore>(b: &B, view: &B::View<'_>, lines: &[LineId]) -> Result<Vec<(LineId, FindingState, bool, i64)>, Fault> {
    b.finding_counts(O, view, lines)
}

/// The implementation tasks of each of `lines`, by line, then number, then id: what a merge
/// request of a line shows of its implementation, read for the list's lines alone, for a
/// module that authorizes its own row.
pub fn implementations_of<B: WorkStore>(b: &B, view: &B::View<'_>, lines: &[LineId]) -> Result<Vec<Task>, Fault> {
    b.implementations_of(O, view, lines)
}
