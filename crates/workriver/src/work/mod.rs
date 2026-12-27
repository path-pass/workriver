//! `work` (code.md 4.3): intents, teams, lines, tasks and what is recorded of them.
//!
//! It owns `intent` (the project stream's) and `team`, `line`, `task`, `task_dep`, `task_cause`,
//! `evidence`, `finding` and `note` (the team's machine's; data.md 2 and 6). Its commands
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

mod designs;
mod kinds;
mod options;
mod posts;
pub(crate) mod store;

pub use designs::{Earlier, History, Revision};
pub use posts::{ChatPosts, RecordKind};
pub use options::{GateOption, OTHER};
pub use store::{Asked, Copied, Counted, Decider, Dep, Dropped, Evidence, External, Finding, FindingState, GateRefusal, GateResult, Handed, Intent, IntentState, Kind, Level, Line, LineState, Note, Outcome, Phase, By, Suggested, Suggestion, Task, TaskState, Team, TeamState, Times, Verdict, WaitingGate};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::SystemTime;

use store::{Own, Port};
use workriver_chat::{clean, shows_nothing};
use workriver_unit::{Backend, Fault, FaultKind};

use crate::access::chat::{self, Channel, Place, Poster, Scope};
use crate::access::{Action, AgentRef, BlindTask, Caller, Each, Error, Principal, Role, Row, Sight, Target, TaskRef, Thing, Who, Why, authorize, sight};
use crate::files::{self, FilesStore, Owner, Posted};
use crate::ids::{AgentId, EvidenceId, FindingId, Fresh, InputId, IntentId, LineId, MachineId, MessageId, NoteId, ProjectId, RepositoryId, TaskId, TeamId, TodoId};
use crate::merges::{self, MergesStore};
use crate::projects::{self, Here, MachineState, Model, ProjectState, ProjectsStore, RepositoryState, Size, Source, TodoStarts};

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
    /// `inputs`: a request has yet to settle.
    fn pending_approval(&self, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault>;
    /// `inputs`: a request still needs the user's answer.
    fn unanswered_approval(&self, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault>;
    /// The chat crate, under the reader's `scope`: the texts of those of `messages` that are
    /// here and that it may read, as a page of a channel gives them, a long one as its
    /// beginning (`beginnings`, in batches of its bound).
    fn texts(&self, view: &B::View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<(MessageId, (String, bool))>, Fault>;
    /// The chat crate: the whole text of the message `id`, for a write that says it again where it stands.
    fn said(&self, view: &B::View<'_>, id: &MessageId) -> Result<String, Fault>;
    /// `agents`, X1: claims the launch of an intent's teamlead, in the caller's unit: the row
    /// made with the intent, `starting` with a new generation. Spawns nothing:
    /// `agents` finds the claim (X25). Returns its id.
    fn claim_teamlead(&self, unit: &mut B::Unit<'_>, project: &ProjectId, intent: &IntentId, lead: &Model) -> Result<AgentId, Fault>;
    /// `agents`: the row of the teamlead of an intent being made, in the caller's unit
    /// (data.md 6.1). Returns its id.
    fn make_teamlead(&self, unit: &mut B::Unit<'_>, project: &ProjectId, intent: &IntentId) -> Result<AgentId, Fault>;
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
    /// "Assigned to you", in the task's thread, to `agent` (chat.md 6).
    fn assigned(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, agent: &AgentRef) -> Result<MessageId, Error>;
    /// A delivery note, in the task's thread, to the teamlead; `amended`: the delivery's, corrected.
    fn delivered(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, note: &str, amended: bool) -> Result<MessageId, Error>;
    /// The record card of one finding of a review's delivery, in its thread. No recipient.
    fn finding(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, finding: &Finding) -> Result<MessageId, Error>;
    /// What a finding's reviewer added to it, in the review's thread, to the teamlead.
    fn finding_noted(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, finding: &FindingId, text: &str) -> Result<MessageId, Error>;
    /// What the user decided of a finding, in the review's thread (a blind one's: the intent's channel), to the teamlead.
    fn finding_decided(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, finding: &FindingId, text: &str) -> Result<MessageId, Error>;
    /// What was added to a task, or that it was dropped (`kind`), in its thread, to `agent` or, with none, the teamlead.
    fn task_told(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, kind: RecordKind, agent: Option<&AgentRef>, text: &str) -> Result<MessageId, Error>;
    /// That the finding which caused `task` was added to, in `task`'s thread, to `agent`.
    fn cause_noted(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, finding: &FindingId, task: &TaskId, agent: &AgentRef) -> Result<MessageId, Error>;
    /// A line's handoff, in the intent's channel, to the manager.
    fn line_closed(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, line: &LineId, handoff: &str) -> Result<MessageId, Error>;
    /// A team's handoff, in the intent's channel, to the manager.
    fn team_finished(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, team: &TeamId, handoff: &str) -> Result<MessageId, Error>;
    /// A waiting gate's card in its thread.
    fn gate_waits(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId) -> Result<MessageId, Error>;
    /// The user's answer to a gate, in its thread, to the teamlead (W26).
    fn gate_answered(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, text: &str) -> Result<MessageId, Error>;
    /// "This intent is delegated to you.", in the intent's channel, to the teamlead (W12;
    /// agents-cli.md 5.2): a system message, which waits for the teamlead's first start.
    fn delegated(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId) -> Result<MessageId, Error>;
    /// What the user set or picked for the whole of an intent, in its channel, to the teamlead.
    fn lead_told(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId, text: &str) -> Result<MessageId, Error>;
    /// A delegated intent abandoned, or superseded by `superseded_by`, in its channel, to
    /// the teamlead (W14, W15).
    fn intent_ended(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId, superseded_by: Option<&IntentId>) -> Result<MessageId, Error>;
    /// The record card of a started to-do, in the project's channel (decision 134). No
    /// recipient (W18a).
    fn todo_started(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, todo: &TodoId, text: &str) -> Result<MessageId, Error>;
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
fn system() -> Result<Poster, Error> {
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

/// What `line add` makes. As built, a line that produces no code names no repository, and
/// then no branch, base or worktree. Not built yet: the user decided (2026-12-10) that every
/// line names a repository, a branch and a base (data.md, `line`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewLine {
    pub title: String,
    pub repository: Option<RepositoryId>,
    pub branch: Option<String>,
    pub base: Option<String>,
    pub worktree: Option<String>,
}

/// What `line edit` changes; a field left out stays. The repository is not changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineEdit {
    pub title: Option<String>,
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
    pub line: Option<LineId>,
    /// Done blind: its agent reaches its own task and thread only, for its whole life.
    /// Fixed when the task is made.
    pub blind: bool,
    /// The tasks it comes after.
    pub after: Vec<TaskId>,
    /// A review: the task it reviews.
    pub reviews: Option<TaskId>,
    /// A design: the design it is a new version of. One that answers a finding of a design's
    /// review revises that design without it.
    pub revises: Option<TaskId>,
    /// The accepted findings it answers, of any reviews of the intent.
    pub causes: Vec<FindingId>,
    /// A `decide` gate: what the user picks from; empty: none.
    pub options: Vec<GateOption>,
}

/// What `task edit` changes; a field left out stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskEdit {
    pub title: Option<String>,
    pub text: Option<String>,
    /// The whole list a gate offers; empty: none any more.
    pub options: Option<Vec<GateOption>>,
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
    fn cleaned(all: &[NewFinding]) -> Vec<NewFinding> {
        all.iter().map(|f| NewFinding {
            text: clean(&f.text),
            impact: clean(&f.impact),
            places: f.places.iter().map(|p| clean(p)).collect(),
            suggestion: f.suggestion.as_ref().map(|s| Suggestion { reason: clean(&s.reason), ..s.clone() }),
            ..f.clone()
        }).collect()
    }

    /// What it lacks, by the present version's rule.
    fn lacks(&self) -> Option<&'static str> {
        let blank = |s: &String| shows_nothing(s);
        [(blank(&self.text), "problem"), (blank(&self.impact), "impact"), (self.places.iter().all(blank), "where")].into_iter().find(|(lacks, _)| *lacks).map(|(_, what)| what)
    }
}

/// What `task deliver` carries: its note; the findings of a review or of tests (possibly
/// none); the commit it looked at, which a review must name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Delivery {
    pub note: String,
    pub findings: Vec<NewFinding>,
    pub reviewed_sha: Option<String>,
}

impl Delivery {
    /// Its texts as chat keeps them, without what hides: what is asked of them, stored and posted
    /// is one text.
    fn cleaned(&self) -> Delivery {
        Delivery { note: clean(&self.note), findings: NewFinding::cleaned(&self.findings), reviewed_sha: self.reviewed_sha.clone() }
    }
}

/// What `task deliver --amend` carries: a new note; findings in the place of those there; or more of
/// them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Amendment {
    pub note: Option<String>,
    pub findings: Option<Vec<NewFinding>>,
    pub add: Vec<NewFinding>,
}

impl Amendment {
    fn cleaned(&self) -> Amendment {
        Amendment { note: self.note.as_deref().map(clean), findings: self.findings.as_deref().map(NewFinding::cleaned), add: NewFinding::cleaned(&self.add) }
    }
}

/// A check as `task evidence` gives it, `instead` of another of the same task or not.
#[derive(Clone, Debug)]
pub struct Check<'a> {
    pub command: &'a str,
    pub result: &'a str,
    pub outcome: Option<Outcome>,
    pub instead: Option<&'a EvidenceId>,
    pub files: Vec<files::Named>,
}

/// The files given with a delivery, by the record each belongs to: the note's, and each
/// finding's by its place in the delivery (none there: no files).
#[derive(Clone, Debug, Default)]
pub struct DeliveryFiles {
    pub note: Vec<Posted>,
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
            if proj.state != ProjectState::Open {
                return Err(Error::Invalid(Why::new("work.project_not_open", format!("{row}: project {project} is not open")).with("row", row.id).with("project", &project)));
            }
            let intent = self.make(view, project, new, None)?;
            self.b.insert_intent(O, unit, &intent)?;
            self.others.make_teamlead(unit, project, &intent.id)?;
            Ok(intent.id)
        })
    }

    /// W9 `intent edit` (title, goal, brief, size): draft or delegated.
    pub fn edit_intent(&self, c: &Caller<'_, B>, id: &IntentId, edit: &IntentEdit) -> Result<(), Error> {
        self.intent_write(c, id, Action::IntentEdit, |unit, by, row, mut intent| {
            open(row, &intent)?;
            if let Some(findings) = edit.findings {
                if by.agent.is_some() {
                    return Err(Error::Invalid(Why::new("work.decider_is_the_users", "only the user says who decides an intent's findings")));
                }
                if intent.findings != findings && intent.state == IntentState::Delegated {
                    let text = match findings {
                        Decider::User => "The user now decides the findings of this intent, on the page. You are told each decision.",
                        Decider::Teamlead => "You decide the findings of this intent again, with `workriver finding decide`.",
                    };
                    self.posts.lead_told(unit, &system()?, &channel(&intent), id, text)?;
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
            self.b.update_intent(O, unit, &intent)?;
            Ok(())
        })
    }

    /// W10 `intent lead --harness H [--model M]`: draft.
    pub fn set_lead(&self, c: &Caller<'_, B>, id: &IntentId, lead: &Model) -> Result<(), Error> {
        self.intent_write(c, id, Action::IntentLeadModel, |unit, _, row, mut intent| {
            draft(row, &intent)?;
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
            if let Some(name) = projects::removed_name(self.b, view, &machine)? {
                return Err(Error::Invalid(Why::new("work.machine_removed",
                    format!("{name} was removed. Supersede this intent and delegate its successor. Work that hasn’t been pushed stays on {name}.")).with("machine", &name)));
            }
            intent.start_try = next(Some(intent.start_try), "the intent's start_try")?;
            intent.start_by = Some(by.by());
            self.b.update_intent(O, unit, &intent)?;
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
    /// source delegated. Nothing more is recorded or checked (README 7.2).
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
            intent.close_note = note.map(str::to_string);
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
    /// must be of the intent's project and active, and for a local path on this machine; a
    /// line with no repository produces no code and names no branch, base or worktree.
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
            match &repository {
                Some(r) => {
                    self.usable(row, i.target_machine()?, r)?;
                    if let Some(branch) = &new.branch {
                        own_branch(row, branch, new.base.as_deref(), true)?;
                    }
                }
                None if new.branch.is_some() || new.base.is_some() || new.worktree.is_some() => {
                    return Err(Error::Invalid(format!("{row}: a line with no repository produces no code and has no branch, base or worktree").into()));
                }
                None => {}
            }
            let line = Line {
                id: LineId::new(),
                intent: intent.clone(),
                no: next(self.b.last_line_no(O, view, intent)?, "the intent's line number")?,
                title: new.title.clone(),
                repository: new.repository.clone(),
                branch: new.branch.clone(),
                base: new.base.clone(),
                worktree: new.worktree.clone(),
                state: LineState::Open,
                handoff: None,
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
            require_on_machine(&p, intent.target_machine()?, row)?;
            self.working(view, row, &intent)?;
            let by = acting(&p)?;
            f(unit, by, row, intent, line)
        })
    }

    /// T2 `line edit`: its title, branch, base or worktree; its repository stays, and must
    /// still be usable here.
    pub fn edit_line(&self, c: &Caller<'_, B>, id: &LineId, edit: &LineEdit) -> Result<(), Error> {
        self.line_unit(c, id, Action::LineWrite, |unit, _, row, intent, mut line| {
            match &line.repository {
                Some(r) => {
                    self.usable(row, intent.target_machine()?, &found("repository", r, projects::repository(self.b, B::view(unit), r)?)?)?;
                    // Against the line as it would be after the edit; a branch kept as it is
                    // is not named again.
                    if let Some(branch) = edit.branch.as_ref().or(line.branch.as_ref()).filter(|_| edit.branch.is_some() || edit.base.is_some()) {
                        own_branch(row, branch, edit.base.as_deref().or(line.base.as_deref()), edit.branch.is_some())?;
                    }
                }
                None if edit.branch.is_some() || edit.base.is_some() || edit.worktree.is_some() => {
                    return Err(Error::Invalid(format!("{row}: a line with no repository has no branch, base or worktree").into()));
                }
                None => {}
            }
            if let Some(title) = &edit.title {
                nonempty("the title", title)?;
                line.title = title.clone();
            }
            line.branch = edit.branch.clone().or(line.branch);
            line.base = edit.base.clone().or(line.base);
            line.worktree = edit.worktree.clone().or(line.worktree);
            self.b.update_line(O, unit, &line)?;
            Ok(())
        })
    }

    /// T3 `line close --handoff-file`: the line open; writes the handoff in the intent's
    /// channel to the manager and keeps its id. Returns the handoff.
    pub fn close_line(&self, c: &Caller<'_, B>, id: &LineId, handoff: &str) -> Result<MessageId, Error> {
        self.line_unit(c, id, Action::LineEnd, |unit, by, row, intent, mut line| {
            if line.state != LineState::Open {
                return Err(Error::Invalid(format!("{row}: line {} is {:?}, not open", line.no, line.state).into()));
            }
            nonempty("the handoff", handoff)?;
            let message = self.posts.line_closed(unit, by.poster()?, &channel(&intent), &line.id, handoff)?;
            line.handoff = Some(message.clone());
            line.state = LineState::Closed;
            self.b.update_line(O, unit, &line)?;
            Ok(message)
        })
    }

    /// T3 `line drop`: the line open.
    pub fn drop_line(&self, c: &Caller<'_, B>, id: &LineId) -> Result<(), Error> {
        self.line_unit(c, id, Action::LineEnd, |unit, _, row, _, mut line| {
            if line.state != LineState::Open {
                return Err(Error::Invalid(format!("{row}: line {} is {:?}, not open", line.no, line.state).into()));
            }
            line.state = LineState::Dropped;
            self.b.update_line(O, unit, &line)?;
            Ok(())
        })
    }

    /// T4 `line reopen`: the line closed (a returned merge).
    pub fn reopen_line(&self, c: &Caller<'_, B>, id: &LineId) -> Result<(), Error> {
        self.line_unit(c, id, Action::LineReopen, |unit, _, row, _, mut line| {
            if line.state != LineState::Closed {
                return Err(Error::Invalid(format!("{row}: line {} is {:?}, not closed", line.no, line.state).into()));
            }
            line.state = LineState::Open;
            self.b.update_line(O, unit, &line)?;
            Ok(())
        })
    }

    // --- tasks (T5-T11) ---

    /// T5 `task add`: the teamlead; the team working. Posts the record card that is the
    /// root of the task's thread. Its line, the tasks it comes after and the task it
    /// reviews are of its intent; its kind says what else it may have (`kinds`); a cause is
    /// an accepted finding of its intent, which names this task as its fix when it names none
    /// yet.
    pub fn add_task(&self, c: &Caller<'_, B>, intent: &IntentId, new: &NewTask) -> Result<TaskId, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let i = self.intent(view, intent)?;
            let row = authorize(&p, Action::TaskWrite, &Target::intent(&i.project, intent))?;
            require_on_machine(&p, i.target_machine()?, row)?;
            self.working(view, row, &i)?;
            nonempty("the title", &new.title)?;
            let of_intent = |what: &str, of: &IntentId| -> Result<(), Error> {
                if of != intent { Err(Error::Invalid(format!("{row}: {what} is of another intent").into())) } else { Ok(()) }
            };
            if let Some(l) = &new.line {
                of_intent("the line", &found("line", l, self.b.line(O, view, l)?)?.intent)?;
            }
            let subkind = new.kind.subkind(new.subkind.as_deref()).map_err(|why| Error::Invalid(format!("{row}: {why}").into()))?;
            if new.blind && !new.kind.may_be_blind() {
                return Err(Error::Invalid(format!("{row}: blind is for looking at work without being told about it: a review, tests, research or design task").into()));
            }
            if new.reviews.is_some() && new.kind != Kind::Review {
                return Err(Error::Invalid(format!("{row}: only a review reviews a task").into()));
            }
            if let Some(t) = &new.reviews {
                of_intent("the reviewed task", &found("task", t, self.b.task(O, view, t)?)?.intent)?;
            }
            if let Some(t) = &new.revises {
                let revised = found("task", t, self.b.task(O, view, t)?)?;
                of_intent("the revised design", &revised.intent)?;
                if new.kind != Kind::Design || revised.kind != Kind::Design {
                    return Err(Error::Invalid(format!("{row}: only a design revises a task, and only a design").into()));
                }
            }
            for t in &new.after {
                let before = found("task", t, self.b.task(O, view, t)?)?;
                of_intent("a task it comes after", &before.intent)?;
            }
            let mut causes: Vec<FindingId> = Vec::new();
            let mut designs: Vec<TaskId> = Vec::new();
            for f in &new.causes {
                let finding = found("finding", f, self.b.finding(O, view, f)?)?;
                of_intent("the finding", &found("task", &finding.task, self.b.task(O, view, &finding.task)?)?.intent)?;
                if !finding.state.leads_to_work() {
                    return Err(Error::Invalid(format!("{row}: finding {f} is {:?}, not accepted", finding.state).into()));
                }
                if !causes.contains(f) {
                    causes.push(f.clone());
                }
                if new.kind == Kind::Design && new.revises.is_none() {
                    designs.extend(self.design_found_in(view, &finding.task)?.filter(|d| !designs.contains(d)));
                }
            }
            if designs.len() > 1 {
                let of: Vec<_> = designs.iter().map(ToString::to_string).collect();
                return Err(Error::Invalid(format!("{row}: its findings are about different designs ({}); a design revises one: name it with --revises", of.join(", ")).into()));
            }
            let id = TaskId::new();
            let no = next(self.b.last_task_no(O, view, intent)?, "the intent's task number")?;
            let sys = system()?;
            let made_by = acting(&p)?.by();
            let thread_root = self.posts.task_made(unit, &sys, &channel(&i), &id)?;
            let task = Task {
                id: id.clone(),
                intent: intent.clone(),
                no,
                line: new.line.clone(),
                kind: new.kind,
                subkind,
                title: new.title.clone(),
                text: new.text.clone(),
                state: TaskState::Todo,
                made_by: Some(made_by),
                times: Times::default(),
                agent: None,
                blind: new.blind,
                thread_root,
                reviews: new.reviews.clone(),
                reviewed_sha: None,
                revises: new.revises.clone(),
                asks: Vec::new(),
                read: None,
                options: new.options.clone(),
                causes,
                asked: None,
                ran_model: None,
                delivery: None,
                amended: None,
                result: None,
                picked: None,
                answer: None,
                card: None,
                dropped: None,
            };
            self.b.insert_task(O, unit, &task)?;
            let main = new.after.first();
            let mut after = new.after.clone();
            after.sort();
            after.dedup();
            for a in &after {
                self.b.put_dep(O, unit, &id, a, Some(a) == main)?;
            }
            if !task.options.is_empty() {
                self.may_offer(B::view(unit), row, &task)?;
            }
            if !after.is_empty() || task.reviews.is_some() {
                if let Some(open) = designs::Graph::read(self.b, B::view(unit), &task.intent)?.open_question(&id) {
                    return Err(Error::Invalid(format!("{row}: task {open} asks the user to choose; add what follows once it is answered").into()));
                }
            }
            Ok(id)
        })
    }

    /// What T5 asks of a task whose options were given, once it is written: that it is a `decide`
    /// gate, whose list may be emptied; else a good list, on a gate that asks about no design (a pick
    /// is no go, so it confirms none) and that nothing
    /// follows yet (what does depends on the pick).
    fn may_offer(&self, view: &B::View<'_>, row: &Row, task: &Task) -> Result<(), Error> {
        let refuse = |why: String| Err(Error::Invalid(format!("{row}: {why}").into()));
        if task.kind != Kind::Gate || task.subkind.as_deref() != Some(kinds::DECIDE) {
            return refuse("options are for a decide gate: --kind gate --gate decide --option ID=LABEL".into());
        }
        if task.options.is_empty() {
            return Ok(());
        }
        if let Some(why) = options::wrong(&task.options).or(designs::Graph::read(self.b, view, &task.intent)?.no_question(&task.id)) {
            return refuse(why);
        }
        Ok(())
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

    /// T5 `task edit`: its title, text or options, until it is started or, a gate, waits: from then it is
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
            if let Some(options) = &edit.options {
                task.options = options.clone();
            }
            self.b.update_task(O, unit, &task)?;
            if edit.options.is_some() {
                self.may_offer(B::view(unit), row, &task)?;
            }
            Ok(())
        })
    }

    /// T6 `task assign`: the teamlead; the task and the agent both of its intent; the team
    /// working; the agent not closed and on this machine; the task `todo` or `doing` and not
    /// a gate; neither is blind (a blind task's worker is made for it by T6a, and a blind
    /// worker has its one task). Posts "assigned to you" in the task's thread to the agent.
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
            task.agent = Some(agent.clone());
            self.b.update_task(O, unit, &task)?;
            self.posts.assigned(unit, by.poster()?, &thread(&intent, &task), &task.id, &a.agent)?;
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

    /// T7 `task drop`: the teamlead; W38: the user; with why; the team working; not delivered (a
    /// gate: not answered). The teamlead is told of the user's, and its agent of either, which is
    /// not stopped. The findings it answers stay as they are.
    pub fn drop_task(&self, c: &Caller<'_, B>, id: &TaskId, why: &str) -> Result<(), Error> {
        let why = clean(why);
        let why = why.trim();
        self.task_unit(c, id, Action::TaskDrop, Self::plain, |unit, by, row, intent, task| {
            let user = by.by() == By::Human;
            // The same again, after an answer that did not arrive.
            if user && task.dropped.as_ref().is_some_and(|d| d.by == By::Human && d.why == why) {
                return Ok(());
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
            let said = format!("{} dropped this task at {at}. It is no longer needed", if user { "The user" } else { "The teamlead" });
            let stop = "stop working on it and do not deliver it; keep what you committed.";
            let plan = "Plan again what comes after it, a gate above all: it does not come to wait after a dropped task.";
            self.tell_of_task(unit, &by, &intent, &task, RecordKind::TaskDropped, |to| match to {
                Hears::Agent => Some(format!("{said}: {stop}\n\n{why}")),
                Hears::Both => Some(format!("{said}: {stop} {plan}\n\n{why}")),
                Hears::Lead(Its::Told) => Some(format!("{said}; its agent is told to stop. {plan}\n\n{why}")),
                Hears::Lead(Its::Closed) => Some(format!("{said}; its agent is closed and is not told. {plan}\n\n{why}")),
                Hears::Lead(Its::None) => Some(format!("{said}. {plan}\n\n{why}")),
            })
        })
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
            // What a review reads is what stands now: a correction made later is not that.
            if let Some(of) = &task.reviews {
                task.read = self.b.task(O, view, of)?.and_then(|t| t.delivery);
            }
            self.b.update_task(O, unit, &task)?;
            let Some(to) = &to else { return Ok(()) };
            self.posts.assigned(unit, by.poster()?, &thread(&intent, &task), &task.id, to)?;
            Ok(())
        })
    }

    /// T9 `task deliver --note`: its agent; the team working; `doing`; a note, written in the
    /// task's thread to the teamlead, and a record card per finding there. A review and tests
    /// deliver their findings (possibly none) and the commit they looked at, which a review
    /// must name. What the agent was started with and what its harness reported it ran are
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
        nonempty("the delivery note", &d.note)?;
        if !d.findings.is_empty() && !task.kind.finds() {
            return Err(Error::Invalid(format!("{row}: findings belong to a review or tests task; record a review task and deliver them there").into()));
        }
        if task.kind == Kind::Review {
            require_commit("the reviewed commit", d.reviewed_sha.as_deref().unwrap_or(""))?;
        } else if let Some(sha) = &d.reviewed_sha {
            if task.kind != Kind::Tests {
                return Err(Error::Invalid(format!("{row}: only a review or tests task names a commit it looked at").into()));
            }
            require_commit("the commit the tests ran on", sha)?;
        }
        whole(row, &d.findings)
    }

    /// What T10 asks of a correction: the team at work, the task delivered, and each part as its
    /// delivery needs it. A blind task is corrected by its own agent alone, and findings, of any task,
    /// by the agent that found the first: who reads a task's findings may take them for that agent's.
    /// They are put in the place of others only while nobody has decided any.
    fn amendable(&self, view: &B::View<'_>, row: &Row, intent: &Intent, task: &Task, by: Option<&AgentId>, a: &Amendment, files: bool) -> Result<(), Error> {
        self.working(view, row, intent)?;
        let refuse = |why: String| Err(Error::Invalid(format!("{row}: {why}").into()));
        let no = task.no;
        if task.kind == Kind::Gate || task.state != TaskState::Delivered {
            return refuse(format!("task {no} is not a delivered task; only a delivered task can be amended"));
        }
        whose(row, task, by)?;
        if a.note.is_none() && a.findings.is_none() && a.add.is_empty() && !files {
            return refuse("nothing to amend: give a note, findings or a file".into());
        }
        if a.findings.is_some() && !a.add.is_empty() {
            return refuse("either replace the findings (--findings) or add to them (--add-findings), not both".into());
        }
        if let Some(note) = &a.note {
            nonempty("the delivery note", note)?;
        }
        if (a.findings.is_some() || !a.add.is_empty()) && !task.kind.finds() {
            return refuse("findings belong to a review or tests task; record a review task and deliver them there".into());
        }
        if (a.findings.is_some() || !a.add.is_empty()) && by != task.agent.as_ref() {
            return refuse(format!("the findings of task {no} are its reviewer's to change"));
        }
        whole(row, a.findings.as_deref().unwrap_or(&a.add))?;
        if a.findings.is_some() && self.b.findings_of(O, view, std::slice::from_ref(&task.id))?.iter().any(|f| f.state != FindingState::Open) {
            return refuse(format!(
                "some findings of task {no} are already decided, so they cannot be replaced; add new ones with `workriver task deliver {id} --amend --add-findings FILE`, or add to a finding with `workriver finding note FINDING --text TEXT`",
                id = task.id
            ));
        }
        Ok(())
    }

    /// [`Work::may_deliver`] for a correction.
    pub fn may_amend(&self, view: &B::View<'_>, c: &Caller<'_, B>, id: &TaskId, a: &Amendment) -> Result<(), Error> {
        let (row, intent, task) = self.may_write_files(view, c, id, Action::TaskAnnotate)?;
        let by = acting(&c.principal(view)?)?.agent;
        self.amendable(view, row, &intent, &task, by.as_ref(), &a.cleaned(), true)
    }

    /// T10 `task deliver --amend`: its agent, or the teamlead for any task of its intent. What is
    /// given takes the place of what was there, the rest stays, and the teamlead is told once. A
    /// part that stands already is not written again; with nothing left, nothing is written. Returns
    /// the findings given.
    pub fn amend(&self, c: &Caller<'_, B>, id: &TaskId, a: &Amendment, files: &DeliveryFiles) -> Result<Vec<FindingId>, Error>
    where
        B: FilesStore,
    {
        let a = &a.cleaned();
        self.task_unit(c, id, Action::TaskAnnotate, Self::plain, |unit, by, row, intent, task| {
            let view = B::view(unit);
            let with_files = !files.note.is_empty() || files.findings.iter().any(|f| !f.is_empty());
            if with_files {
                may_attach(&c.principal(view)?, &intent, &task)?;
            }
            self.amendable(view, row, &intent, &task, by.agent.as_ref(), a, !files.note.is_empty())?;
            let stand = self.b.findings_of(O, view, std::slice::from_ref(id))?;
            let given = a.findings.as_deref().unwrap_or(&a.add);
            let mut ids = if a.findings.is_none() { self.standing(view, stand.get(stand.len().saturating_sub(given.len())..), given, files)? } else { self.standing(view, Some(&stand), given, files)? };
            let mut changed = Vec::new();
            let old = task.delivery.as_ref().ok_or_else(|| broken(format!("task {id} is delivered with no message")))?;
            let was = self.others.said(view, old)?;
            let note = a.note.as_ref().filter(|n| **n != was);
            if note.is_some() {
                changed.push("the note".to_string());
            }
            let more = self.not_held(view, Owner::Message(old.clone()), &files.note)?;
            if !more.is_empty() {
                changed.push(format!("{} more", several(more.len(), "file")));
            }
            let findings = ids.is_none().then_some(given);
            if findings.is_some() {
                changed.push(if a.findings.is_some() { format!("its findings, now {}", given.len()) } else { format!("{} added", several(given.len(), "finding")) });
            }
            if changed.is_empty() {
                return Ok(ids.unwrap_or_default());
            }
            if findings.is_some() && a.findings.is_some() {
                self.b.move_findings(O, unit, &stand.into_iter().map(|f| f.id).collect::<Vec<_>>(), FindingState::Replaced)?;
            }
            self.say_again(unit, &by, &intent, task, note.map(String::as_str), &more, &changed.join(", "), |unit, place| {
                if let Some(given) = findings {
                    ids = Some(self.put_findings(unit, &by, place, id, given, &files.findings)?);
                }
                Ok(())
            })?;
            Ok(ids.unwrap_or_default())
        })
    }

    /// One new message for a delivery corrected (`changed`: in which parts): its note, `note` or the
    /// one it had, with the files it had and `more`; then `rest`, and what it counts now. The message
    /// before stays as it was.
    #[allow(clippy::too_many_arguments)]
    fn say_again(&self, unit: &mut B::Unit<'_>, by: &Acting, intent: &Intent, task: Task, note: Option<&str>, more: &[Posted], changed: &str, rest: impl FnOnce(&mut B::Unit<'_>, &Place) -> Result<(), Error>) -> Result<(), Error>
    where
        B: FilesStore,
    {
        let old = task.delivery.clone().ok_or_else(|| broken(format!("task {} is delivered with no message", task.id)))?;
        let note = note.map_or_else(|| self.others.said(B::view(unit), &old), |n| Ok(n.to_string()))?;
        let had = files::of_messages(self.b, B::view(unit), std::slice::from_ref(&old))?.remove(&old).unwrap_or_default();
        let all: Vec<Posted> = had.iter().map(Posted::again).chain(more.iter().cloned()).collect();
        let place = thread(intent, &task);
        let message = self.posts.delivered(unit, by.poster()?, &place, &task.id, &note, true)?;
        files::attach(self.b, unit, &Owner::Message(message.clone()), &all)?;
        rest(unit, &place)?;
        self.handed_in(unit, task, message, Some(changed))
    }

    /// The files of `given` that the record `owner` does not have yet, by name and bytes.
    fn not_held(&self, view: &B::View<'_>, owner: Owner, given: &[Posted]) -> Result<Vec<Posted>, Fault>
    where
        B: FilesStore,
    {
        let had = if given.is_empty() { Vec::new() } else { files::of(self.b, view, std::slice::from_ref(&owner))?.remove(&owner).unwrap_or_default() };
        Ok(given.iter().filter(|g| !had.iter().any(|h| h.name == g.name && h.sha256 == g.stored.sha256())).cloned().collect())
    }

    /// Whether `given` are the files of the record `owner`: every one, in this order, and no other.
    fn same_files(&self, view: &B::View<'_>, owner: Owner, given: &[files::Named]) -> Result<bool, Fault>
    where
        B: FilesStore,
    {
        let had = files::of(self.b, view, std::slice::from_ref(&owner))?.remove(&owner).unwrap_or_default();
        Ok(had.len() == given.len() && had.iter().zip(given).all(|(h, g)| h.name == g.name && h.sha256 == g.sha256))
    }

    /// The ids of `stand` when they are the findings `given`, each with its files.
    fn standing(&self, view: &B::View<'_>, stand: Option<&[Finding]>, given: &[NewFinding], files: &DeliveryFiles) -> Result<Option<Vec<FindingId>>, Fault>
    where
        B: FilesStore,
    {
        let Some(stand) = stand.filter(|s| s.len() == given.len()) else { return Ok(None) };
        for (n, (f, g)) in stand.iter().zip(given).enumerate() {
            let same = (f.level, &f.text, &f.impact, &f.places, &f.suggestion, &f.external) == (g.level, &g.text, &g.impact, &g.places, &g.suggestion, &g.external);
            let its: Vec<files::Named> = files.findings.get(n).into_iter().flatten().map(files::Named::from).collect();
            if !same || !self.same_files(view, Owner::Finding(f.id.clone()), &its)? {
                return Ok(None);
            }
        }
        Ok(Some(stand.iter().map(|f| f.id.clone()).collect()))
    }

    /// Findings of the task `id`, numbered after those that stand, each with its files and its card
    /// in `place`.
    fn put_findings(&self, unit: &mut B::Unit<'_>, by: &Acting, place: &Place, id: &TaskId, given: &[NewFinding], files: &[Vec<Posted>]) -> Result<Vec<FindingId>, Error>
    where
        B: FilesStore,
    {
        let stand = self.b.findings_of(O, B::view(unit), std::slice::from_ref(id))?;
        let mut no = stand.iter().map(|f| f.no).max().unwrap_or(0);
        let mut places: HashMap<Level, i64> = HashMap::new();
        for f in &stand {
            *places.entry(f.level).or_default() += 1;
        }
        let mut ids = Vec::new();
        for (n, f) in given.iter().enumerate() {
            no = no.checked_add(1).ok_or_else(|| broken("too many findings to number".into()))?;
            let place_in_level = places.entry(f.level).or_default();
            *place_in_level += 1;
            let finding = Finding { id: FindingId::new(), task: id.clone(), no, level: f.level, place: *place_in_level, text: f.text.clone(), impact: f.impact.clone(), places: f.places.clone(), suggestion: f.suggestion.clone(), external: f.external.clone(), state: FindingState::Open, decided_note: None, decided_by: None, decided_at: None, decided_before: None };
            self.b.insert_finding(O, unit, &finding)?;
            if let Some(its) = files.get(n) {
                files::attach(self.b, unit, &Owner::Finding(finding.id.clone()), its)?;
            }
            self.posts.finding(unit, by.poster()?, place, id, &finding)?;
            ids.push(finding.id);
        }
        Ok(ids)
    }

    /// `task` with `message` as its delivery, and what that counts, of the checks and the findings
    /// that stand now.
    fn handed_in(&self, unit: &mut B::Unit<'_>, mut task: Task, message: MessageId, changed: Option<&str>) -> Result<(), Error> {
        let view = B::view(unit);
        let id = std::slice::from_ref(&task.id);
        let counted = counted(&self.b.evidence_of(O, view, id, None)?, &self.b.findings_of(O, view, id)?);
        let begun = if changed.is_some() { designs::Graph::read(self.b, view, &task.intent)?.begun_on(&task.id, task.delivery.as_ref()) } else { None };
        self.b.insert_handed(O, unit, &message, &task.id, &Handed { counted, changed: changed.map(str::to_string), begun })?;
        task.delivery = Some(message);
        Ok(self.b.update_task(O, unit, &task)?)
    }

    /// Whether `c` may make this delivery with files now, by everything its write asks again:
    /// asked alone before a route stores any, so that a refusal known by then leaves no byte.
    pub fn may_deliver(&self, view: &B::View<'_>, c: &Caller<'_, B>, id: &TaskId, d: &Delivery) -> Result<(), Error> {
        let (row, intent, task) = self.may_write_files(view, c, id, Action::TaskDeliver)?;
        self.deliverable(view, row, &intent, &task, &d.cleaned())
    }

    /// [`Work::may_deliver`] for evidence.
    pub fn may_add_evidence(&self, view: &B::View<'_>, c: &Caller<'_, B>, id: &TaskId, new: &Check<'_>) -> Result<(), Error>
    where
        B: FilesStore,
    {
        let (row, intent, task) = self.may_write_files(view, c, id, Action::TaskAnnotate)?;
        self.checkable(view, &c.principal(view)?, row, &intent, &task, new).map(|_| ())
    }

    /// What T10 asks of a check, before its files are stored and again in its write; of one in the
    /// place of another also that this one is of the task, read by the caller and not replaced yet.
    /// Given again, the check that took the place already.
    fn checkable(&self, view: &B::View<'_>, p: &Principal<'_>, row: &Row, intent: &Intent, task: &Task, new: &Check<'_>) -> Result<Option<EvidenceId>, Error>
    where
        B: FilesStore,
    {
        provable(row, task, new.command, new.result)?;
        let Some(old) = new.instead else { return Ok(None) };
        whose(row, task, p.agent_id())?;
        let mine = only_by(p);
        let was = found("evidence", old, self.b.evidence(O, view, old)?.filter(|e| e.task == task.id && mine.is_none_or(|me| me == e.by)))?;
        if let Some(by) = &was.replaced_by {
            let now = found("evidence", by, self.b.evidence(O, view, by)?)?;
            if (now.command.as_str(), now.result.as_str(), now.outcome) == (new.command, new.result, new.outcome) && self.same_files(view, Owner::Evidence(now.id.clone()), &new.files)? {
                return Ok(Some(now.id));
            }
            return Err(Error::Invalid(format!("{row}: {old} was replaced by {by}; name that one").into()));
        }
        if task.state == TaskState::Delivered {
            self.working(view, row, intent)?;
        }
        Ok(None)
    }

    /// [`Work::may_deliver`] for a note.
    pub fn may_add_note(&self, view: &B::View<'_>, c: &Caller<'_, B>, on: &NoteOn<'_>, text: &str) -> Result<(), Error> {
        let (id, finding) = self.note_place(view, on)?;
        self.stands(view, finding)?;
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
            if !files.note.is_empty() || files.findings.iter().any(|f| !f.is_empty()) {
                may_attach(&c.principal(view)?, &intent, &task)?;
            }
            self.deliverable(view, row, &intent, &task, d)?;
            let agent = task.agent.clone().ok_or_else(|| broken(format!("task {id} is doing with no agent")))?;
            let a = self.others.agent(view, &agent)?.ok_or_else(|| broken(format!("the agent {agent} of task {id} is not here")))?;
            let place = thread(&intent, &task);
            let message = self.posts.delivered(unit, by.poster()?, &place, id, &d.note, false)?;
            files::attach(self.b, unit, &Owner::Message(message.clone()), &files.note)?;
            let ids = self.put_findings(unit, &by, &place, id, &d.findings, &files.findings)?;
            task.state = TaskState::Delivered;
            // What the user picked to be done, and this work answers, is done.
            let done: Vec<FindingId> = task.causes.iter().filter_map(|f| self.b.finding(O, B::view(unit), f).transpose()).collect::<Result<Vec<_>, _>>()?.into_iter().filter(|f| f.state == FindingState::Scheduled).map(|f| f.id).collect();
            self.b.move_findings(O, unit, &done, FindingState::Done)?;
            task.reviewed_sha = d.reviewed_sha.clone();
            task.asked = a.asked;
            task.ran_model = a.runs_model;
            self.handed_in(unit, task, message, None)?;
            Ok(ids)
        })
    }

    /// T10 `evidence add`: its agent, or the teamlead for any task of its intent; the task
    /// not dropped.
    pub fn add_evidence(&self, c: &Caller<'_, B>, id: &TaskId, command: &str, result: &str, outcome: Option<Outcome>) -> Result<EvidenceId, Error>
    where
        B: FilesStore,
    {
        self.add_evidence_with(c, id, command, result, outcome, &[], None)
    }

    /// [`Work::add_evidence`] with files (T20), or in the place of `instead`, a check of the same task
    /// that stands. Of a delivered task that corrects the delivery: the teamlead is told, with what it
    /// counts now. The same again gives the check that took the place.
    pub fn add_evidence_with(&self, c: &Caller<'_, B>, id: &TaskId, command: &str, result: &str, outcome: Option<Outcome>, files: &[Posted], instead: Option<&EvidenceId>) -> Result<EvidenceId, Error>
    where
        B: FilesStore,
    {
        self.task_unit(c, id, Action::TaskAnnotate, Self::plain, |unit, by, row, intent, task| {
            let new = Check { command, result, outcome, instead, files: files.iter().map(files::Named::from).collect() };
            if let Some(again) = self.checkable(B::view(unit), &c.principal(B::view(unit))?, row, &intent, &task, &new)? {
                return Ok(again);
            }
            if !files.is_empty() {
                may_attach(&c.principal(B::view(unit))?, &intent, &task)?;
            }
            let agent = by.agent.clone().ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            let evidence = Evidence { id: EvidenceId::new(), task: id.clone(), by: agent, command: command.to_string(), result: result.to_string(), outcome, replaced_by: None };
            self.b.insert_evidence(O, unit, &evidence)?;
            files::attach(self.b, unit, &Owner::Evidence(evidence.id.clone()), files)?;
            if let Some(old) = instead {
                self.b.replace_evidence(O, unit, old, &evidence.id)?;
                if task.state == TaskState::Delivered {
                    self.say_again(unit, &by, &intent, task, None, &[], "a check", |_, _| Ok(()))?;
                }
            }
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
            self.stands(B::view(unit), finding)?;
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

    /// The design the review `task` is of, through the reviews of reviews; none when it is of other work.
    fn design_found_in(&self, view: &B::View<'_>, task: &TaskId) -> Result<Option<TaskId>, Error> {
        let mut at = found("task", task, self.b.task(O, view, task)?)?;
        while at.kind == Kind::Review {
            let Some(of) = &at.reviews else { return Ok(None) };
            at = found("task", of, self.b.task(O, view, of)?)?;
        }
        Ok((at.kind == Kind::Design).then_some(at.id))
    }

    /// The task a note is written on, and its finding when it is on one.
    fn note_place<'n>(&self, view: &B::View<'_>, on: &NoteOn<'n>) -> Result<(TaskId, Option<&'n FindingId>), Error> {
        Ok(match on {
            NoteOn::Task(id) => ((*id).clone(), None),
            NoteOn::Finding(id) => (found("finding", *id, self.b.finding(O, view, id)?)?.task, Some(id)),
        })
    }

    /// The finding `id`, if one is named, was not replaced: such a one is shown nowhere, and what is
    /// added to it would be lost. Asked in the write itself: its task never changes, its state does.
    fn stands(&self, view: &B::View<'_>, id: Option<&FindingId>) -> Result<(), Error> {
        let Some(id) = id else { return Ok(()) };
        found("finding", id, self.b.finding(O, view, id)?.filter(|f| f.state != FindingState::Replaced)).map(|_| ())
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
    /// teamlead's or their own; the teamlead is told while the intent is under way. A fix is a
    /// task added with the finding as its cause.
    pub fn decide(&self, c: &Caller<'_, B>, id: &FindingId, decision: FindingState, note: Option<&str>) -> Result<(), Error> {
        use FindingState::{Accepted, Deferred, Done, Dropped, Open, Rejected, Replaced, Revised, Scheduled};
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
                was @ (Scheduled | Done | Dropped | Replaced) => return Err(Error::Invalid(Why::new("work.finding_past_deciding", format!("finding {id} is {was:?}: that is no longer changed here")))),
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
            if user && intent.state == IntentState::Delegated {
                let text = self.user_decided(B::view(unit), &finding, decision, note, before)?;
                // It names other tasks and their states, and a blind review's thread is read by its reviewer.
                let place = if task.blind { channel(&intent) } else { thread(&intent, &task) };
                self.posts.finding_decided(unit, &system()?, &place, id, &text)?;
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
    /// was made for the earlier one, what is next, then the user's note.
    fn user_decided(&self, view: &B::View<'_>, f: &Finding, decision: FindingState, note: Option<&str>, before: Option<FindingState>) -> Result<String, Error> {
        let (name, id) = (f.name(), &f.id);
        let word = |s: FindingState| format!("{s:?}").to_lowercase();
        let mut said = match decision {
            FindingState::Revised => format!("The user wants finding {name} fixed their way: follow what the user wrote below, not the finding's suggestion."),
            d => format!("The user {} finding {name}.", word(d)),
        };
        if let Some(was) = before {
            said += &format!("\nThis changes the earlier decision (it was {}); the user's decision stands.", word(was));
            let caused: Vec<TaskId> = self.b.caused_by(O, view, std::slice::from_ref(id))?.into_iter().map(|(_, task)| task).collect();
            let made: Vec<String> = self.b.tasks_in(O, view, &caused)?.iter().map(|t| format!("{} ({})", t.id, format!("{:?}", t.state).to_lowercase())).collect();
            if !made.is_empty() {
                said += &format!(" Work already handed out for it: {}. Stop or adjust what is still open, and tell its agents.", made.join(", "));
            }
        }
        said += match decision {
            FindingState::Rejected => "\nNo work is needed for it; tell whoever waits on it, if anyone does.",
            FindingState::Deferred => "\nLeave it for now, until the user picks it.",
            _ => "\nNext: make a task for it with `workriver task add`, this finding its `--cause`, and assign it. See `workriver guide review`.",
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
    /// `answered` with its result and the answer, and the message of it goes to the teamlead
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
        let said = if task.subkind.as_deref() == Some(kinds::DECIDE) {
            let mut designs = Vec::new();
            for asked in &task.asks {
                if self.b.task(O, B::view(unit), &asked.task)?.is_some_and(|t| t.kind == Kind::Design) {
                    designs.push(asked.task.clone());
                }
            }
            let said = match verdict.picked() {
                Some(option) => chosen(&task, option),
                None => decided(&task, &designs, verdict.result() == GateResult::Done),
            };
            match &designs::Graph::read(self.b, B::view(unit), &task.intent)?.amended_since(id)[..] {
                [] => said,
                late => format!("{said}\nAmended after the gate began to wait, so that the answer is about the delivery before: {}.", late.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")),
            }
        } else {
            format!("The user answered the gate: {}.", if verdict.result() == GateResult::Done { "done" } else { "problem" })
        };
        let text = verdict.note().map_or(said.clone(), |note| format!("{said}\n\n{note}"));
        Ok(Ok(self.posts.gate_answered(unit, &system()?, &thread(&intent, &task), id, &text)?))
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
    /// that writes. Sets it `waiting` with what it asks about and posts its card in its thread. A gate with a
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
            if self.b.deps_of(O, view, std::slice::from_ref(id))?.iter().any(|d| !matches!(d.state, Some(TaskState::Delivered | TaskState::Answered))) {
                return Ok(());
            }
            if task.subkind.as_deref() == Some(kinds::DECIDE) {
                task.asks = designs::Graph::read(self.b, view, &task.intent)?.asks(id);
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

/// Why a start did not happen, or an agent is closed, once its machine was removed (W7).
pub const MACHINE_REMOVED: &str = "its machine was removed";

/// W7's part, in the unit that removes `machine`: each intent delegated there has its start
/// requests taken up. A start not made yet ends failed; a team that ended is left as it is.
pub(crate) fn machine_removed<B: WorkStore>(b: &B, unit: &mut B::Unit<'_>, machine: &MachineId) -> Result<(), Error> {
    for id in b.delegated_to(O, B::view(unit), machine)? {
        let view = B::view(unit);
        let intent = found("intent", &id, b.intent(O, view, &id)?)?;
        let reason = Some(MACHINE_REMOVED.to_string());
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
fn start_due<B: WorkStore>(b: &B, view: &B::View<'_>, machine: &MachineId, id: &IntentId) -> Result<bool, Fault> {
    let Some(intent) = b.intent(O, view, id)? else { return Ok(false) };
    Ok(match b.team(O, view, id, machine)? {
        None => true,
        Some(t) => intent.start_try > t.tried && matches!(t.state, TeamState::Starting | TeamState::Working | TeamState::Failed),
    })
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
        return Err(Error::Invalid(Why::new("work.teamlead_closed_by_user", format!("{row}: the user closed the teamlead; only the user starts it again")).with("row", row.id)));
    }
    // A close that arrived decides it, whatever the state says meanwhile (runtime.md 12.4).
    let lead_ended = matches!(lead.life, Life::Closed | Life::Stopped) || lead.close.is_some();
    if team.state != TeamState::Failed && !lead_ended {
        return Err(Error::Invalid(Why::new("work.teamlead_not_ended", format!("{row}: the team is {:?} and its teamlead is neither closed nor stopped", team.state)).with("row", row.id)));
    }
    Ok(())
}

/// W17. Only a finished team needs the agent and approval reads.
pub(crate) fn finishable<B: Backend>(row: &Row, id: &IntentId, team: Option<&Team>, others: &dyn Others<B>, view: &B::View<'_>) -> Result<(), Error> {
    let Some(team) = team.filter(|t| t.state == TeamState::Finished) else {
        return Err(Error::Invalid(Why::new("work.team_not_finished", format!("{row}: the team of intent {id} has not finished")).with("row", row.id).with("intent", &id)));
    };
    team.handoff.as_ref().ok_or_else(|| broken(format!("a finished team of intent {id} without a handoff")))?;
    let agents = others.agents_of(view, id)?;
    if let Some(a) = agents.iter().find(|a| !a.closed()) {
        return Err(Error::Invalid(Why::new("work.agent_not_closed", format!("{row}: agent {} of the intent is not closed", a.agent.id)).with("row", row.id).with("agent", &a.agent.id)));
    }
    for a in &agents {
        if others.pending_approval(view, &a.agent.id)? {
            return Err(Error::Invalid(Why::new("work.approval_pending", format!("{row}: an approval of the intent's agents is pending")).with("row", row.id)));
        }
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
/// "1 finding", "2 findings".
fn several(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// Whether each of `findings` says what a finding must.
fn whole(row: &Row, findings: &[NewFinding]) -> Result<(), Error> {
    for (n, f) in findings.iter().enumerate() {
        if let Some(what) = f.lacks() {
            // A command line made before a finding had these fields sends neither.
            let older = if f.impact.is_empty() && f.places.is_empty() { "; if the command line has no --findings, update workriver on this machine" } else { "" };
            return Err(Error::Invalid(format!("{row}: a finding needs a problem, an impact and at least one where (a file path); finding {} of the list has no {what}{older}", n + 1).into()));
        }
    }
    Ok(())
}

/// A blind task is corrected by its own agent alone: its reads give it nothing that another wrote.
fn whose(row: &Row, task: &Task, by: Option<&AgentId>) -> Result<(), Error> {
    if task.blind && by != task.agent.as_ref() {
        return Err(Error::Invalid(format!("{row}: task {} is blind: a blind task is corrected only by its own agent", task.no).into()));
    }
    Ok(())
}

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

/// R4 an intent: the user; its project's manager; its teamlead and workers; and a teamlead,
/// the intent its own supersedes or was split from.
pub fn show_intent<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &IntentId) -> Result<Intent, Error> {
    let p = c.principal(view)?;
    let intent = found("intent", id, b.intent(O, view, id)?)?;
    let (followed_by, _) = followers(b, view, std::slice::from_ref(id))?.remove(id).unwrap_or_default();
    let target = Target { followed_by, ..Target::intent(&intent.project, id) };
    authorize(&p, Action::ReadIntent, &target)?;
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

/// R6 one line.
pub fn show_line<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &LineId) -> Result<Line, Error> {
    let p = c.principal(view)?;
    let line = found("line", id, b.line(O, view, id)?)?;
    let i = found("intent", &line.intent, b.intent(O, view, &line.intent)?)?;
    authorize(&p, Action::ReadLines, &Target::intent(&i.project, &i.id))?;
    Ok(line)
}

/// The kinds a line's branch is named by (README section 5.3, permissions.md T2).
const BRANCH_PREFIXES: [&str; 4] = ["feat/", "fix/", "chore/", "spike/"];

/// T2: a line's branch, when written, is its own: never its base nor the base's upstream
/// (everyone's commits on it would count as the line's), and, when `named` now, one of
/// [`BRANCH_PREFIXES`] and a name. The refusal says how to name it.
fn own_branch(row: &Row, branch: &str, base: Option<&str>, named: bool) -> Result<(), Error> {
    if let Some(base) = base
        && (branch == base || base.strip_prefix("origin/") == Some(branch))
    {
        return Err(Error::Invalid(format!("{row}: a line's branch must not be its base ({base}): create the line's own branch from {base} (git switch -c feat/<name> {base}) and give that").into()));
    }
    let named_with = |p: &str| branch.strip_prefix(p).is_some_and(|rest| !rest.is_empty());
    if named && !BRANCH_PREFIXES.iter().any(|p| named_with(p)) {
        let name = branch.rsplit('/').find(|w| !w.is_empty()).unwrap_or("name");
        return Err(Error::Invalid(format!("{row}: a line's branch starts with feat/, fix/, chore/ or spike/ and a name (feat/<name> for new work, fix/<name> for a fix, chore/<name> for the rest, spike/<name> for an experiment, which is never merged); {branch} does not: name it so, e.g. feat/{name}").into()));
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
    /// The tasks it comes after, the main one first.
    pub after: Vec<TaskId>,
    pub main: Option<TaskId>,
    /// The delivery note's text, when it is here.
    pub delivery_note: Option<String>,
    pub delivery_long: bool,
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
    pub main: Option<TaskId>,
    /// An implement task delivered with no check run; not said to a blind worker.
    pub untested: bool,
}

/// What a delivery with these checks and findings counts.
fn counted(checks: &[Evidence], findings: &[Finding]) -> Counted {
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

/// What the teamlead is told with the delivery of task `id`, before its note: what the
/// delivery counted, so a message given again says the same.
pub fn delivered_with<B: WorkStore>(b: &B, view: &B::View<'_>, message: &MessageId, id: &TaskId) -> Result<Option<String>, Fault> {
    let Some(task) = b.task(O, view, id)? else { return Ok(None) };
    let Some((_, Handed { counted: n, changed, begun })) = b.handed(O, view, std::slice::from_ref(message))?.pop() else { return Ok(None) };
    let mut said: Vec<String> = changed.iter().map(|what| format!("The delivery was amended: {what}. This takes the place of the one before.")).collect();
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
    said.extend(begun);
    Ok((!said.is_empty()).then(|| said.join(" ")))
}

/// What each of `messages` that hands in a task's work counted: of messages their reader was given.
pub(crate) fn counted_by<B: WorkStore>(b: &B, view: &B::View<'_>, messages: &[MessageId]) -> Result<HashMap<MessageId, Counted>, Fault> {
    Ok(if messages.is_empty() { Vec::new() } else { b.handed(O, view, messages)? }.into_iter().map(|(m, h)| (m, h.counted)).collect())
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

/// What a task comes after, and which of them is the main one.
fn after_of(deps: Vec<Dep>) -> (Vec<TaskId>, Option<TaskId>) {
    let main = deps.iter().find(|d| d.main).map(|d| d.after.clone());
    (deps.into_iter().map(|d| d.after).collect(), main)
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
    let messages: Vec<MessageId> = tasks.iter().filter_map(|t| t.delivery.clone()).collect();
    let texts = if messages.is_empty() || blind { Vec::new() } else { others.texts(view, &chat::scope(p)?, &messages)? };
    let mut deps = by_task(deps, |d| Some(&d.task));
    let mut evidence = by_task(evidence, |e| Some(&e.task));
    let mut findings = by_task(findings, |f| Some(&f.task));
    let mut notes = by_task(notes, |n| n.task.as_ref());
    let mut additions = by_task(additions, |n| n.task.as_ref());
    let texts: HashMap<_, _> = texts.into_iter().collect();
    let mut out = Vec::new();
    for mut task in tasks {
        let mine = deps.remove(&task.id).unwrap_or_default();
        let predecessor_dropped = task.kind == Kind::Gate && mine.iter().any(|d| d.state == Some(TaskState::Dropped));
        let (after, main) = after_of(mine);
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
            task.amended = None;
            task.read = None;
            task.made_by = None;
        }
        out.push(TaskDetail { task, after, main, delivery_note, delivery_long, evidence, findings, notes, additions, predecessor_dropped });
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
    let mut deps = by_task(b.deps_of(O, view, &ids)?, |d| Some(&d.task));
    Ok(rows
        .into_iter()
        .map(|mut task| {
            // R8, as in `details`: a blind worker is not told what its task was run with.
            if blind {
                task.asked = None;
                task.ran_model = None;
                task.delivery = None;
                task.amended = None;
                task.read = None;
                task.made_by = None;
            }
            let (after, main) = after_of(deps.remove(&task.id).unwrap_or_default());
            TaskRow { untested: unchecked.contains(&task.id), task, after, main }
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

/// What the message of a `decide` gate's answer says, and what to do next: of a design only when
/// the gate asks about one; any other question (merge, deploy, the goal) is confirmed or not as
/// what it is.
fn decided(gate: &Task, designs: &[TaskId], done: bool) -> String {
    let (id, intent) = (&gate.id, &gate.intent);
    let which = designs.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
    let (one, each) = match designs {
        [one] => (one.to_string(), ""),
        _ => ("DESIGN".to_string(), " (one for each of them that changes)"),
    };
    match (designs.is_empty(), done) {
        (false, true) => format!(
            "The user confirmed the design {which} in gate {id}.\nNext: hand out the implementation accordingly, after this gate: `workriver task add {intent} --kind implement --after {id} --title OUTCOME --file JOB`, citing the user's decision in the task's text."
        ),
        (false, false) => format!(
            "The user did not confirm the design {which} in gate {id}: revise the design.\nNext: a revised design task after this gate: `workriver task add {intent} --kind design --revises {one} --after {id} --title OUTCOME --file JOB`{each}, its architecture review if the design sets the shape of the work, and a new decide gate after that; the implementation comes after the new gate, not after this one."
        ),
        (true, true) => format!("The user confirmed gate {id}.\nNext: do what it asked about, as the user decided."),
        (true, false) => format!("The user did not confirm gate {id}.\nNext: the work behind it waits until what the user says is dealt with."),
    }
}

/// What the message of a pick says: the option by its id, never by the words an agent wrote; what
/// the gate asked about; and that nothing starts from it.
fn chosen(gate: &Task, option: &str) -> String {
    let id = &gate.id;
    let about = if gate.asks.is_empty() { String::new() } else { format!(", which asked about {},", gate.asks.iter().map(|a| a.task.to_string()).collect::<Vec<_>>().join(", ")) };
    let (which, what) = if option == options::OTHER {
        ("with none of its options: Other (`other`), with a note saying what to do instead.".to_string(), "what the note says")
    } else {
        (format!("with option `{option}`; its words: `workriver task show {id}`."), "what that option says")
    };
    format!("The user answered gate {id}{about} {which}\nNext: do {what}, within the question; add its task with `--after {id}`. Nothing follows from the answer by itself.")
}

/// What was designed and found before a task that [`show_task`] gave to `c`, each with its note.
/// Nothing for a blind worker: it is told of no other task.
pub fn earlier<B: WorkStore>(b: &B, view: &B::View<'_>, others: &dyn Others<B>, c: &Caller<'_, B>, t: &TaskDetail) -> Result<History, Error> {
    let p = c.principal(view)?;
    // One that follows nothing has nothing before it; a gate says that it asks about nothing, a design how it stands itself.
    if p.blind().is_some() || (!matches!(t.task.kind, Kind::Gate | Kind::Design) && t.after.is_empty() && t.task.reviews.is_none() && t.task.revises.is_none() && t.task.causes.is_empty()) {
        return Ok(History::default());
    }
    let mut out = designs::Graph::read(b, view, &t.task.intent)?.history(&t.task.id);
    let messages: Vec<MessageId> = out.earlier.iter().chain(out.asks.iter().flatten()).filter_map(|e| e.delivery.clone()).collect();
    if !messages.is_empty() {
        let mut texts: HashMap<_, _> = others.texts(view, &chat::scope(&p)?, &messages)?.into_iter().collect();
        for e in out.earlier.iter_mut().chain(out.asks.iter_mut().flatten()) {
            e.note = e.delivery.as_ref().and_then(|m| texts.remove(m));
        }
    }
    Ok(out)
}

/// Whether a design or research `agent` delivered waits for the gate that asks the user about
/// it: until it is answered the user may discuss it with the agent.
pub fn awaited<B: WorkStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault> {
    let mut results: HashMap<IntentId, Vec<TaskId>> = HashMap::new();
    for t in b.results_by(O, view, agent)? {
        results.entry(t.intent).or_default().push(t.id);
    }
    for (intent, results) in results {
        if designs::Graph::read(b, view, &intent)?.awaited(&results) {
            return Ok(true);
        }
    }
    Ok(false)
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

/// An intent the caller may read (R4), given what follows it ([`followers`]), with whether it
/// is an earlier attempt; none when R4 refuses it, as for an intent that is not here (page.md
/// 3.4: an id carries no right).
fn readable_intent(p: &Principal<'_>, intent: Intent, (followed_by, earlier): (Vec<IntentId>, bool)) -> Result<Option<(Intent, bool)>, Error> {
    let target = Target { followed_by, ..Target::intent(&intent.project, &intent.id) };
    match authorize(p, Action::ReadIntent, &target) {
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
/// worker), which refuses as it does, then the file in the task's thread. Of a record that a
/// correction replaced, or an addition to one, there is no file any more. A message's file is not
/// asked here.
pub fn may_read_file_of<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, owner: &Owner) -> Result<(), Error> {
    let stands = |id: &FindingId| found("finding", id, Some(show_finding(b, view, c, id)?).filter(|f| f.state != FindingState::Replaced));
    let task = match owner {
        Owner::Evidence(id) => found("evidence", id, Some(show_evidence(b, view, c, id)?).filter(|e| e.replaced_by.is_none()))?.task,
        Owner::Finding(id) => stands(id)?.task,
        Owner::Note(id) => {
            let (task, finding) = show_note(b, view, c, id)?;
            finding.map(|f| stands(&f)).transpose()?;
            task
        }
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

/// The task of a note, and its finding when it is on one, for a reader of the note ([`note_seen`]; else it is not here for it).
fn show_note<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &NoteId) -> Result<(TaskId, Option<FindingId>), Error> {
    let p = c.principal(view)?;
    let n = found("note", id, b.note(O, view, id)?)?;
    let task = n.task.clone().ok_or_else(|| broken(format!("note {id} is of no task")))?;
    readable(b, view, &p, &task)?;
    if note_seen(&p, &n) { Ok((task, n.finding)) } else { found("note", id, None) }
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
    let waiting: Vec<TaskId> = deps.iter().filter(|d| d.state == Some(TaskState::Waiting)).map(|d| d.after.clone()).collect();
    let gates: BTreeSet<TaskId> = b.tasks_in(O, view, &waiting)?.into_iter().filter(|t| t.kind == Kind::Gate).map(|t| t.id).collect();
    let on_gate: BTreeSet<&TaskId> = deps.iter().filter(|d| gates.contains(&d.after)).map(|d| &d.task).collect();
    Ok(held.into_iter().filter(|t| !on_gate.contains(&t.id)).collect())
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

/// Whether a gate of `agent`'s task waits (runtime.md 6, the manager's reading): a task
/// assigned to it, `todo` or `doing`, comes after a gate that is `waiting`. A gate after a
/// task it delivered is not of its task.
pub fn waits_on_gate<B: WorkStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault> {
    let held: Vec<TaskId> = b.held_by(O, view, agent)?.into_iter().map(|t| t.id).collect();
    for Dep { after, state, .. } in b.deps_of(O, view, &held)? {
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
