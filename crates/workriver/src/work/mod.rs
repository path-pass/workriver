//! `work` (code.md 4.3): intents, teams, lines, tasks and what is recorded of them.
//!
//! It owns `intent` (the project stream's) and `team`, `line`, `task`, `task_dep`,
//! `evidence`, `finding` and `note` (the team's machine's; data.md 2 and 6). Its commands
//! are permissions.md W8-W17 on the page machine and T1-T11 on the team's machine; its
//! reactions X1 (start a team), X2 (stop a team, and name what of a stopped team is still to
//! close) and X17 (make a gate wait), with the team's part of X11 and the gate's part of X5
//! for the modules that run those; its reads R4-R8. README section 5 holds its state
//! machines.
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
//! What `work` needs of records it does not own (an agent's row, a pending approval, a
//! message in a channel, whether project state is current) it asks of [`Others`], and the
//! messages it posts it hands to [`Posts`], both in the operation's own unit or view.
//! [`ChatPosts`] is `Posts` over the chat crate. OPEN: `agents`, `inputs` and `sync`
//! implement `Others` where `node` puts the backend together; until then the tests stand in.

mod posts;
pub mod sqlite;
mod store;

pub use posts::ChatPosts;
pub use store::{Evidence, Finding, FindingState, GateResult, Intent, IntentState, Kind, Level, Line, LineState, Note, Phase, StartBy, Task, TaskState, Team, TeamState, WorkChanged};

use store::{IntentList, Own, Port};
use workriver_unit::{Backend, Fault, FaultKind, Read, Side};

use crate::access::chat::{self, Channel, Place, Poster, Scope};
use crate::access::{Action, AgentRef, BlindTask, Caller, Error, Principal, Role, Row, Sight, Target, TaskRef, Thing, Who, Why, authorize, sight};
use crate::ids::{AgentId, EvidenceId, FindingId, Fresh, InputId, IntentId, LineId, MachineId, MessageId, NoteId, ProjectId, RepositoryId, TaskId, TeamId, TodoId};
use crate::merges::{self, MergesStore};
use crate::projects::{self, Here, MachineState, Model, ProjectState, ProjectsStore, RepositoryState, Size, Source, TodoStarts, require_serving};

/// `work`'s storage port, as a bound: every backend that implements the port, inside `work`,
/// has it. Its methods are not reachable through it (code.md 4.5 item 2): each takes a
/// witness whose constructor is visible only inside `work`, in a module no other module of
/// the crate can name, so neither a sibling module nor another crate can make one.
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

/// The most rows one list returns.
pub const MOST_PER_PAGE: u32 = 200;

/// How many findings, pieces of evidence and notes of each task a list of tasks carries;
/// the rest is read a page at a time ([`findings`], [`evidence`], [`notes`]).
pub const EACH_IN_A_LIST: u32 = 50;

/// One page of a paged read, and where the next page goes on from.
///
/// **What every paged read of `work` and `merges` promises** (R4 a project's intents, R6
/// an intent's lines, R7 an intent's tasks and each task's findings, evidence and notes, R9
/// an intent's merge requests, the project's queue with its tail, and a request's
/// implementations). A reading is a first page, read with no position, and the pages read
/// after it, each from the `next` of the one before.
///
/// 1. **Order.** The rows are in a total order of keys, each read's own (its function says
///    which). `next` is a position in that order, the key of the last row returned, made
///    by the read and passed back as it is: never a count of rows read, and never something
///    the caller works out from the rows. A page goes on from the position itself, not from
///    where the row it names stands now.
/// 2. **More.** `next` is set exactly when a further page, read now, would return a row
///    the reader may see; otherwise it is `None`, and the reading is at its end.
/// 3. **Exactly once.** A row that is there and visible to the reader at the same key for
///    the whole reading is returned exactly once.
/// 4. **At most once.** A row that moves (its key changes), appears or disappears between
///    pages is returned at most once: at its old place, at its new place, or not at all.
///    Never twice. The keys that can change: an intent's rank (R4; the queue's tail), which
///    the reading's `epoch` covers: an intent ranked or made after the reading began is
///    left out of the rest of it, with its requests in the tail; and a request's place in
///    the queue (R9: being queued moves it out of the tail to the end of the queue). A
///    request queued during a reading is seen at its new place while the reading is still
///    in the queue, and may be missed once the reading is in the tail. A request sent back
///    keeps its number and its place; a turn, a withdrawal or a result moves nothing.
/// 5. **Visibility first.** What the reader may not see is left out before the limit: a
///    page holds at most `limit` rows, all visible to the reader, and a row the reader may
///    not see never makes `next` set (a blind worker's notes: none, and no `next`).
/// 6. **Each page seeks.** A page starts at its position by an index: what it costs does
///    not grow with the rows read before it or with how deep the page is in the reading.
///    The queue's tail (R9) also pays for the ranked intents it reads in batches and the
///    requests it walks in rank order, including queued requests it skips. Once it finds
///    one row beyond the page, it reads no requests from later intents in the batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T, K> {
    pub items: Vec<T>,
    pub next: Option<K>,
}

impl<T, K> Page<T, K> {
    /// The page of `rows`, read one beyond `limit` (all visible to the reader, in order):
    /// at most `limit` of them, and the key of the last one kept when one more was there.
    pub fn cut(mut rows: Vec<T>, limit: u32, key: impl Fn(&T) -> K) -> Page<T, K> {
        let limit = limit as usize;
        if rows.len() <= limit {
            return Page { items: rows, next: None };
        }
        rows.truncate(limit);
        let next = rows.last().map(key);
        Page { items: rows, next }
    }

    /// A page with nothing on it, and no more.
    pub fn none() -> Page<T, K> {
        Page { items: Vec::new(), next: None }
    }

    pub fn map<U>(self, f: impl FnMut(T) -> U) -> Page<U, K> {
        Page { items: self.items.into_iter().map(f).collect(), next: self.next }
    }
}

/// The refusal of a position whose anchor is gone (page.md 21.2 rule 4): the row it was
/// read up to is not in its list's place any more (removed, as a whole content replaced by a
/// sync can remove one, or moved to another place). A row that is still there, at another key
/// or in another state, is a row that moved ([`Page`] 4), and the reading goes on from the
/// position. It is the entry's invalid-position refusal, by the same code: never a restart.
pub fn anchor_gone() -> Error {
    Error::Invalid(Why::new("position.invalid", "the row this position was read up to is no longer in this list: read the list again from its start"))
}

/// [`anchor_gone`] unless `there`.
fn anchored(there: bool) -> Result<(), Error> {
    if there { Ok(()) } else { Err(anchor_gone()) }
}

/// Where a reading of a project's intents in rank order stands (R4): after this place
/// (rank, number, id), among the intents whose rank was set before the reading began
/// (`ranked` not above `epoch`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntentAt {
    pub rank: i64,
    pub no: i64,
    pub id: IntentId,
    pub epoch: i64,
}

/// A line's place in its intent's order: its number, then its id (R6).
pub type LineAt = (i64, LineId);

/// A task's place in its intent's or its line's order: its number, then its id (R7, R9).
pub type TaskAt = (i64, TaskId);

/// A finding's place in its task's order: its number, then its id (R7).
pub type FindingAt = (i64, FindingId);

/// Where an agent is in its life, as `agents` reads its row's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Life {
    /// Its row is written and the launch is under way.
    Starting,
    /// Idle, working, blocked or waiting for quota.
    Running,
    /// Known dead.
    Stopped,
    /// Not known: nothing starts it again.
    Lost,
    Closed,
}

/// A close that arrived for the agent's present generation (runtime.md 12.4: its delivery
/// row, the user's first): who closed it and at which try is decided by it, whatever the
/// state says meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloseArrived {
    pub by_human: bool,
    /// The intent's `start_try` (a manager's: the project's) when the close was accepted.
    pub at_try: Option<i64>,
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
    /// What it was started with.
    pub asked: Model,
    /// What the harness reports it really runs; none when not reported.
    pub runs_model: Option<String>,
    /// The blind review its row was made for (T6a): a blind worker for its whole life, before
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

    /// The user closed it: the try it was closed at.
    pub fn closed_by_human(&self) -> Option<Option<i64>> {
        self.close.filter(|c| c.by_human).map(|c| c.at_try)
    }
}

/// What `work` asks of records other modules own, in the operation's unit or view.
pub trait Others<B: Backend>: Send + Sync {
    /// `agents`: the agent's row, if it is here.
    fn agent(&self, view: &B::View<'_>, id: &AgentId) -> Result<Option<AgentFacts>, Fault>;
    /// `agents`: every agent of an intent whose row is here, of any role.
    fn agents_of(&self, view: &B::View<'_>, intent: &IntentId) -> Result<Vec<AgentFacts>, Fault>;
    /// `inputs`: an approval of an agent of the intent is `pending`.
    fn pending_approval(&self, view: &B::View<'_>, intent: &IntentId) -> Result<bool, Fault>;
    /// The chat crate, under workriver's scope: `message` is here, in `channel`'s main line,
    /// placed in its order (`full`).
    fn ordered_in(&self, view: &B::View<'_>, message: &MessageId, channel: &Place) -> Result<bool, Fault>;
    /// The chat crate, under the reader's `scope`: the texts of those of `messages` that are
    /// here and that it may read, as a page of a channel gives them, a long one as its
    /// beginning (`beginnings`; at most [`MOST_PER_PAGE`] ids, one read).
    fn texts(&self, view: &B::View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<(MessageId, String)>, Fault>;
    /// `sync`: project state is current (inputs.md 1.6).
    fn current(&self, view: &B::View<'_>) -> Result<bool, Fault>;
    /// `sync`: this copy of `machine`'s records is not based on the present schema.
    fn stale(&self, view: &B::View<'_>, machine: &MachineId) -> Result<bool, Fault>;
    /// `agents`, X1: claims the launch of an intent's teamlead, in the caller's unit: its
    /// row `starting` with a new generation (of `agent` when it has one). Spawns nothing:
    /// `agents` finds the claim (X25). Returns its id.
    fn claim_teamlead(&self, unit: &mut B::Unit<'_>, project: &ProjectId, intent: &IntentId, lead: &Model, agent: Option<&AgentId>) -> Result<AgentId, Fault>;
    /// `agents`, T6a: claims a worker of `intent` in the caller's unit, the claim `agent start`
    /// (T14) makes, made for the blind review `blind` (written with the row, never changed),
    /// started by `by`; `row` is the one that allowed the caller. Refused as T14 refuses: a
    /// harness not installed on this machine (with the list), a name taken in the intent.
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
/// `access` builds it, its turn when the entry knows it for certain, the side the unit was
/// opened for), the place, and the records the message is about. A post chat refuses
/// refuses the command.
pub trait Posts<B: Backend>: Send + Sync {
    /// The record card announcing a task in its intent's channel; its thread is the task's.
    /// No recipient.
    fn task_made(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, task: &TaskId, title: &str) -> Result<MessageId, Error>;
    /// "Assigned to you", in the task's thread, to `agent` (chat.md 6).
    fn assigned(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, agent: &AgentRef) -> Result<MessageId, Error>;
    /// A delivery note, in the task's thread, to the teamlead.
    fn delivered(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, note: &str) -> Result<MessageId, Error>;
    /// The record card of one finding of a review's delivery, in its thread. No recipient.
    fn finding(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, finding: &Finding) -> Result<MessageId, Error>;
    /// A line's handoff, in the intent's channel, to the manager.
    fn line_closed(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, line: &LineId, handoff: &str) -> Result<MessageId, Error>;
    /// A team's handoff, in the intent's channel, to the manager.
    fn team_finished(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, team: &TeamId, handoff: &str) -> Result<MessageId, Error>;
    /// A gate that waits, in its thread, to the user.
    fn gate_waits(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId) -> Result<MessageId, Error>;
    /// A delegated intent abandoned, or superseded by `superseded_by`, in its channel, to
    /// the teamlead. Written in the project's side (W14, W15).
    fn intent_ended(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId, superseded_by: Option<&IntentId>) -> Result<MessageId, Error>;
    /// The record card of a started to-do, in the project's channel (decision 134). No
    /// recipient. Written in the project's side (W18a).
    fn todo_started(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, todo: &TodoId, text: &str) -> Result<MessageId, Error>;
}

/// `work` over one backend, with what `node` gives it: where it runs and the other modules'
/// answers.
pub struct Work<'a, B: Backend> {
    pub b: &'a B,
    pub here: &'a Here<B>,
    pub others: &'a dyn Others<B>,
    pub posts: &'a dyn Posts<B>,
}

fn found<T>(what: &str, id: &impl std::fmt::Display, t: Option<T>) -> Result<T, Error> {
    t.ok_or_else(|| Error::Missing(Why::new("not_found", format!("{what} {id}")).with("what", &what).with("id", &id)))
}

fn nonempty(what: &str, s: &str) -> Result<(), Error> {
    if s.trim().is_empty() { Err(Error::Invalid(Why::new("empty", format!("{what} is empty")).with("what", &what))) } else { Ok(()) }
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
    /// The author of what it posts, in the unit opened for `side`: its chat scope, as
    /// `access` builds it, and the turn the call was made in when the entry knows it for
    /// certain (chat.md 4). Built with the rest, but a command answers for it only when it
    /// posts: one that posts nothing needs no page machine on record ([`Acting::poster`]).
    poster: Result<Poster, Error>,
}

impl Acting {
    /// The author of a post, or why there is none here (no page machine on record).
    fn poster(&self) -> Result<&Poster, Error> {
        self.poster.as_ref().map_err(Clone::clone)
    }
}

fn acting<B: ProjectsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, p: &Principal<'_>, side: &Side) -> Result<Acting, Error> {
    let turn = c.turn(p)?;
    let poster = chat::scope(b, view, p).map(|scope| Poster { scope, turn, side: side.clone() });
    Ok(Acting { who: p.who(), agent: p.agent_id().cloned(), poster })
}

/// workriver itself, the author of a system message in a unit opened for `side`: no turn.
fn system<B: ProjectsStore>(b: &B, view: &B::View<'_>, side: &Side) -> Result<Poster, Error> {
    Ok(Poster { scope: chat::scope(b, view, &Principal::workriver())?, turn: chat::AuthorTurn(None), side: side.clone() })
}

fn task_target(intent: &Intent, task: &Task) -> Target {
    Target::task(&intent.project, &intent.id, TaskRef { id: task.id.clone(), agent: task.agent.clone() })
}

/// The team's machine's rows (permissions.md section 5): the caller's agent row is on
/// machine `me`.
pub fn require_on_machine(p: &Principal<'_>, me: &MachineId, row: &Row) -> Result<(), Error> {
    match p.agent() {
        Some(a) if &a.machine == me => Ok(()),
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
}

/// What `line add` makes. A line that produces no code names no repository, and then no
/// branch, base or worktree.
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
    pub title: String,
    pub text: String,
    pub line: Option<LineId>,
    /// A blind review: until delivered, its agent reaches its own task and thread only.
    /// Fixed when the task is made.
    pub blind: bool,
    /// The tasks it comes after.
    pub after: Vec<TaskId>,
    /// A review: the task it reviews.
    pub reviews: Option<TaskId>,
    /// The accepted finding it fixes.
    pub cause: Option<FindingId>,
}

/// What `task edit` changes; a field left out stays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskEdit {
    pub title: Option<String>,
    pub text: Option<String>,
}

/// A finding as a review delivers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFinding {
    pub level: Level,
    pub text: String,
}

/// What `task deliver` carries: its note; a review's findings (possibly none) and the commit
/// it reviewed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Delivery {
    pub note: String,
    pub findings: Vec<NewFinding>,
    pub reviewed_sha: Option<String>,
}

impl<B: WorkStore + ProjectsStore + MergesStore> Work<'_, B> {
    fn working(&self, view: &B::View<'_>, row: &Row, intent: &IntentId) -> Result<Team, Error> {
        require_working(self.b, view, &self.here.me, row, intent)
    }

    fn intent(&self, view: &B::View<'_>, id: &IntentId) -> Result<Intent, Error> {
        found("intent", id, self.b.intent(O, view, id)?)
    }

    /// A page-machine write of one intent: binds, resolves, authorizes, checks serving.
    fn page<T>(&self, c: &Caller<'_, B>, id: &IntentId, action: Action, f: impl Fn(&mut B::Unit<'_>, Acting, &Row, Intent) -> Result<T, Error>) -> Result<T, Error> {
        let side = Side::Project;
        self.b.write(&side, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let intent = self.intent(view, id)?;
            let row = authorize(&p, action, &Target::intent(&intent.project, id))?;
            require_serving(self.b, view, self.here, row)?;
            let by = acting(self.b, view, c, &p, &side)?;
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
        let ranked = next(self.b.last_ranked(O, view)?, "the intents' rank number")?;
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
            human_try: 0,
            ranked,
            close_note: None,
        })
    }

    /// Ends an intent (W14, W15) in the caller's unit: `abandoned`, and for a delegated one
    /// the message to its teamlead.
    fn end(&self, unit: &mut B::Unit<'_>, by: &Acting, mut intent: Intent, note: Option<&str>, superseded_by: Option<&IntentId>) -> Result<(), Error> {
        let delegated = intent.state == IntentState::Delegated;
        intent.state = IntentState::Abandoned;
        intent.close_note = note.map(str::to_string);
        self.b.update_intent(O, unit, &intent)?;
        if delegated {
            self.posts.intent_ended(unit, by.poster()?, &channel(&intent), &intent.id, superseded_by)?;
        }
        Ok(())
    }

    // --- intents, on the page machine (W8-W17) ---

    /// W8 `intent add`: the user or the project's manager; the project open. The teamlead's
    /// harness and model are the project's unless given.
    pub fn add_intent(&self, c: &Caller<'_, B>, project: &ProjectId, new: &NewIntent) -> Result<IntentId, Error> {
        self.b.write(&Side::Project, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let proj = found("project", project, projects::project(self.b, view, project)?)?;
            let row = authorize(&p, Action::IntentMake, &Target::project(project))?;
            require_serving(self.b, view, self.here, row)?;
            if proj.state != ProjectState::Open {
                return Err(Error::Invalid(Why::new("work.project_not_open", format!("{row}: project {project} is not open")).with("row", row.id).with("project", &project)));
            }
            let intent = self.make(view, project, new, None)?;
            self.b.insert_intent(O, unit, &intent)?;
            Ok(intent.id)
        })
    }

    /// W9 `intent edit` (title, goal, brief, size): draft or delegated.
    pub fn edit_intent(&self, c: &Caller<'_, B>, id: &IntentId, edit: &IntentEdit) -> Result<(), Error> {
        self.page(c, id, Action::IntentEdit, |unit, _, row, mut intent| {
            open(row, &intent)?;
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

    /// W10 `intent edit --lead-harness/--lead-model`: draft.
    pub fn set_lead(&self, c: &Caller<'_, B>, id: &IntentId, lead: &Model) -> Result<(), Error> {
        self.page(c, id, Action::IntentLeadModel, |unit, _, row, mut intent| {
            draft(row, &intent)?;
            model(lead)?;
            intent.lead = lead.clone();
            self.b.update_intent(O, unit, &intent)?;
            Ok(())
        })
    }

    /// W11 `intent rank`: draft or delegated; the rank within `projects::MOST_RANK`, as a
    /// to-do's (W18). A new rank takes the next `ranked` number: a
    /// reading in rank order under way leaves the intent out of the rest of it (`Page`).
    pub fn rank_intent(&self, c: &Caller<'_, B>, id: &IntentId, rank: i64) -> Result<(), Error> {
        self.page(c, id, Action::IntentRank, |unit, _, row, mut intent| {
            open(row, &intent)?;
            let rank = projects::bounded_rank(row, rank)?;
            if intent.rank != rank {
                intent.ranked = next(self.b.last_ranked(O, B::view(unit))?, "the intents' rank number")?;
            }
            intent.rank = rank;
            self.b.update_intent(O, unit, &intent)?;
            Ok(())
        })
    }

    /// W12 `intent delegate --machine`: draft; the machine registered and active. Which
    /// repositories the intent needs is not known yet and not checked (T2 is). The lead and
    /// the delegation note may be set with it.
    pub fn delegate(&self, c: &Caller<'_, B>, id: &IntentId, machine: &MachineId, lead: Option<&Model>, brief: Option<&str>) -> Result<(), Error> {
        self.page(c, id, Action::IntentDelegate, |unit, _, row, mut intent| {
            draft(row, &intent)?;
            match projects::machine(self.b, B::view(unit), machine)? {
                Some(m) if m.state == MachineState::Active => {}
                _ => return Err(Error::Invalid(Why::new("work.machine_not_active", format!("{row}: machine {machine} is not registered and active")).with("row", row.id).with("machine", &machine))),
            }
            if let Some(lead) = lead {
                model(lead)?;
                intent.lead = lead.clone();
            }
            if let Some(brief) = brief {
                intent.brief = Some(brief.to_string());
            }
            intent.machine = Some(machine.clone());
            intent.state = IntentState::Delegated;
            self.b.update_intent(O, unit, &intent)?;
            Ok(())
        })
    }

    /// W13 `intent start-again`: delegated; the team written by the intent's machine, as
    /// synced here, is neither `finished` nor `stopped` (nothing starts such a team); it is
    /// `failed`, or its teamlead is closed or stopped. A teamlead the user closed is the
    /// user's alone to start again, whatever the team's state. Raises `start_try`, which X1
    /// acts on; the user's start also raises `human_try` to it, which a later start by the
    /// manager leaves as it is. Returns the new `start_try`.
    pub fn start_team_again(&self, c: &Caller<'_, B>, id: &IntentId) -> Result<i64, Error> {
        self.page(c, id, Action::IntentStartTeam, |unit, by, row, mut intent| {
            let view = B::view(unit);
            if intent.state != IntentState::Delegated {
                return Err(Error::Invalid(Why::new("work.intent_not_delegated", format!("{row}: intent {id} is {:?}, not delegated", intent.state)).with("row", row.id).with("intent", &id)));
            }
            let machine = intent.machine.clone().ok_or_else(|| broken(format!("intent {id} is delegated to no machine")))?;
            let team = self.b.team(O, view, id, &machine)?.ok_or_else(|| Error::Invalid(Why::new("work.no_team_yet", format!("{row}: intent {id} has no team yet")).with("row", row.id).with("intent", &id)))?;
            if matches!(team.state, TeamState::Finished | TeamState::Stopped) {
                return Err(Error::Invalid(Why::new("work.team_ended", format!("{row}: the team of intent {id} is {:?}; nothing starts it again", team.state)).with("row", row.id).with("intent", &id)));
            }
            let lead = match &team.lead {
                Some(a) => self.others.agent(view, a)?,
                None => None,
            };
            if by.agent.is_some() && lead.as_ref().is_some_and(|l| l.closed_by_human().is_some()) {
                return Err(Error::Invalid(Why::new("work.teamlead_closed_by_user", format!("{row}: the user closed the teamlead; only the user starts it again")).with("row", row.id)));
            }
            // A close that arrived decides it, whatever the state says meanwhile (runtime.md 12.4).
            let lead_ended = lead.as_ref().is_some_and(|l| matches!(l.life, Life::Closed | Life::Stopped) || l.close.is_some());
            if team.state != TeamState::Failed && !lead_ended {
                return Err(Error::Invalid(Why::new("work.teamlead_not_ended", format!("{row}: the team is {:?} and its teamlead is neither closed nor stopped", team.state)).with("row", row.id)));
            }
            intent.start_try = next(Some(intent.start_try), "the intent's start_try")?;
            intent.start_by = Some(match by.agent {
                Some(a) => StartBy::Agent(a),
                None => {
                    intent.human_try = intent.start_try;
                    StartBy::Human
                }
            });
            self.b.update_intent(O, unit, &intent)?;
            Ok(intent.start_try)
        })
    }

    /// W14 `intent abandon`: draft or delegated. A delegated one's teamlead is told in the
    /// intent's channel, in the same unit; its team is stopped by X2 on its machine.
    pub fn abandon(&self, c: &Caller<'_, B>, id: &IntentId, note: Option<&str>) -> Result<(), Error> {
        self.page(c, id, Action::IntentAbandon, |unit, by, row, intent| {
            open(row, &intent)?;
            self.end(unit, &by, intent, note, None)
        })
    }

    /// W15 `intent supersede`: in one unit, the old intent (draft or delegated) is abandoned,
    /// with W14's message, and the new one made in its project, with `supersedes`. Returns
    /// the new one.
    pub fn supersede(&self, c: &Caller<'_, B>, old: &IntentId, new: &NewIntent, note: Option<&str>) -> Result<IntentId, Error> {
        let side = Side::Project;
        self.b.write(&side, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let before = self.intent(view, old)?;
            let target = Target::intent(&before.project, old).and(Target::project(&before.project));
            let row = authorize(&p, Action::IntentSupersede, &target)?;
            require_serving(self.b, view, self.here, row)?;
            open(row, &before)?;
            let by = acting(self.b, view, c, &p, &side)?;
            let after = self.make(view, &before.project, new, Some(&before))?;
            self.b.insert_intent(O, unit, &after)?;
            self.end(unit, &by, before, note, Some(&after.id))?;
            Ok(after.id)
        })
    }

    /// W16 `intent split`: a new intent made in the source's project with `split_from`; the
    /// source delegated. Nothing more is recorded or checked (README 7.2).
    pub fn split(&self, c: &Caller<'_, B>, source: &IntentId, new: &NewIntent) -> Result<IntentId, Error> {
        self.b.write(&Side::Project, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let from = self.intent(view, source)?;
            let target = Target::project(&from.project).and(Target::intent(&from.project, source));
            let row = authorize(&p, Action::IntentSplit, &target)?;
            require_serving(self.b, view, self.here, row)?;
            if from.state != IntentState::Delegated {
                return Err(Error::Invalid(Why::new("work.intent_not_delegated", format!("{row}: intent {source} is {:?}, not delegated", from.state)).with("row", row.id).with("intent", &source)));
            }
            let mut intent = self.make(view, &from.project, new, None)?;
            intent.split_from = Some(source.clone());
            self.b.insert_intent(O, unit, &intent)?;
            Ok(intent.id)
        })
    }

    /// W17 `intent done` (README 5.1): delegated, and as synced here: the team written by
    /// the intent's machine is `finished`; its handoff is here, in this intent's channel,
    /// with its order row; every agent of the intent is closed; no approval of them is
    /// pending; and this copy of that machine's records is based on the present schema.
    pub fn done(&self, c: &Caller<'_, B>, id: &IntentId, note: Option<&str>) -> Result<(), Error> {
        self.page(c, id, Action::IntentDone, |unit, _, row, mut intent| {
            let view = B::view(unit);
            if intent.state != IntentState::Delegated {
                return Err(Error::Invalid(Why::new("work.intent_not_delegated", format!("{row}: intent {id} is {:?}, not delegated", intent.state)).with("row", row.id).with("intent", &id)));
            }
            let machine = intent.machine.clone().ok_or_else(|| broken(format!("intent {id} is delegated to no machine")))?;
            if self.others.stale(view, &machine)? {
                return Err(Error::Invalid(Why::new("work.copy_not_based", format!("{row}: this copy of machine {machine}'s records is not based on the present schema")).with("row", row.id).with("machine", &machine)));
            }
            let team = self.b.team(O, view, id, &machine)?;
            let Some(team) = team.filter(|t| t.state == TeamState::Finished) else {
                return Err(Error::Invalid(Why::new("work.team_not_finished", format!("{row}: the team of intent {id} has not finished")).with("row", row.id).with("intent", &id)));
            };
            let handoff = team.handoff.clone().ok_or_else(|| broken(format!("a finished team of intent {id} without a handoff")))?;
            if !self.others.ordered_in(view, &handoff, &channel(&intent))? {
                return Err(Error::Invalid(Why::new("work.handoff_not_here", format!("{row}: the team's handoff {handoff} is not here in the intent's channel with its order row")).with("row", row.id)));
            }
            if let Some(a) = self.others.agents_of(view, id)?.iter().find(|a| !a.closed()) {
                return Err(Error::Invalid(Why::new("work.agent_not_closed", format!("{row}: agent {} of the intent is not closed", a.agent.id)).with("row", row.id).with("agent", &a.agent.id)));
            }
            if self.others.pending_approval(view, id)? {
                return Err(Error::Invalid(Why::new("work.approval_pending", format!("{row}: an approval of the intent's agents is pending")).with("row", row.id)));
            }
            intent.state = IntentState::Done;
            intent.close_note = note.map(str::to_string);
            self.b.update_intent(O, unit, &intent)?;
            Ok(())
        })
    }

    // --- the team (X1, X2, T1, and the team's part of X11) ---

    /// The intents X1 may have to act on: delegated to this machine, with no team here or
    /// a live team that tried less than `start_try`. As workriver itself.
    pub fn teams_to_start(&self) -> Result<Vec<IntentId>, Error> {
        self.b.read(|view| {
            let mut out = Vec::new();
            for intent in self.b.delegated_to(O, view, &self.here.me)? {
                match self.b.team(O, view, &intent.id, &self.here.me)? {
                    None => out.push(intent.id),
                    Some(t) if intent.start_try > t.tried && matches!(t.state, TeamState::Starting | TeamState::Working | TeamState::Failed) => out.push(intent.id),
                    Some(_) => {}
                }
            }
            Ok(out)
        })
    }

    /// X1, start a team: an intent delegated to this machine, with project state current.
    /// No team yet, or `start_try` above `team.tried`, never for a `finished` or `stopped`
    /// team; when the user closed the teamlead, only a newer start by the user: `human_try`
    /// above the try it was closed at, whoever raised `start_try` last. A request that may
    /// not start it is taken up all the same (`tried` reaches it, nothing is claimed), so
    /// the team is off the start list until a newer request. Writes the
    /// team and claims its teamlead's launch (the teamlead's row `starting`) in one unit of
    /// this machine, and spawns nothing: `agents` finds the claim (X25). It decides on the
    /// teamlead's row as it is in this unit: while it is `starting`, or running because a
    /// launch claimed for an earlier `start_try` completed since, it only takes `tried` up,
    /// and the launch under way or done answers for the request. A new claim is made only
    /// for a team with no teamlead or one whose teamlead is stopped, lost or closed. Returns
    /// the teamlead newly claimed, a hint only. Safe to run again.
    pub fn start_team(&self, c: &Caller<'_, B>, id: &IntentId) -> Result<Option<AgentId>, Error> {
        let me = &self.here.me;
        self.b.write(&Side::Machine(me.clone()), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let Some(intent) = self.b.intent(O, view, id)? else { return Ok(None) };
            authorize(&p, Action::StartTeam, &Target::intent(&intent.project, id))?;
            if !self.others.current(view)? || intent.state != IntentState::Delegated || intent.machine.as_ref() != Some(me) {
                return Ok(None);
            }
            let team = self.b.team(O, view, id, me)?;
            let existed = team.is_some();
            let mut team = match team {
                None => Team { id: TeamId::new(), intent: id.clone(), machine: me.clone(), state: TeamState::Starting, lead: None, tried: intent.start_try, fail_reason: None, handoff: None },
                Some(t) if intent.start_try <= t.tried || matches!(t.state, TeamState::Finished | TeamState::Stopped) => return Ok(None),
                Some(mut t) => {
                    let lead = match &t.lead {
                        Some(a) => self.others.agent(view, a)?,
                        None => None,
                    };
                    match &lead {
                        // While its close is owed, or it is lost, nothing starts it and the
                        // request is kept: `tried` is left (runtime.md 12.4).
                        Some(l) if l.close_owed() || l.life == Life::Lost => return Ok(None),
                        Some(l) if l.closed_by_human().is_some_and(|at| intent.human_try <= at.unwrap_or(0)) => {
                            t.tried = intent.start_try;
                            self.b.update_team(O, unit, &t)?;
                            return Ok(None);
                        }
                        Some(l) if l.close.is_none() && matches!(l.life, Life::Starting | Life::Running) => {
                            t.tried = intent.start_try;
                            self.b.update_team(O, unit, &t)?;
                            return Ok(None);
                        }
                        _ => {}
                    }
                    let state = if t.state == TeamState::Working { TeamState::Working } else { TeamState::Starting };
                    Team { state, tried: intent.start_try, fail_reason: None, ..t }
                }
            };
            let lead = self.others.claim_teamlead(unit, &intent.project, id, &intent.lead, team.lead.as_ref())?;
            team.lead = Some(lead.clone());
            if existed {
                self.b.update_team(O, unit, &team)?;
            } else {
                self.b.insert_team(O, unit, &team)?;
            }
            Ok(Some(lead))
        })
    }

    /// The teams X2 may have to act on, as workriver itself: with project state current, a
    /// live team of this machine whose intent is abandoned or not here; and, with no
    /// condition, a `stopped` team of this machine with an agent that is not `closed`.
    pub fn teams_to_stop(&self) -> Result<Vec<IntentId>, Error> {
        self.b.read(|view| {
            let mut out = Vec::new();
            if self.others.current(view)? {
                for t in self.b.teams_in(O, view, &self.here.me, &[TeamState::Starting, TeamState::Working, TeamState::Failed])? {
                    if self.b.intent(O, view, &t.intent)?.is_none_or(|i| i.state == IntentState::Abandoned) {
                        out.push(t.intent);
                    }
                }
            }
            for t in self.b.teams_in(O, view, &self.here.me, &[TeamState::Stopped])? {
                if self.others.agents_of(view, &t.intent)?.iter().any(|a| !a.closed()) {
                    out.push(t.intent);
                }
            }
            Ok(out)
        })
    }

    /// X2, stop a team. Its first target: a live team of this machine whose intent is
    /// abandoned, or no longer in the project stream, with project state current: it is set
    /// `stopped`, and nothing else is written. Its second: a `stopped` team, with no
    /// condition: nothing is written. Either way it names the agents of the intent that are
    /// not `closed`, for `agents` to close; run again, it names only those still not closed.
    pub fn stop_team(&self, c: &Caller<'_, B>, id: &IntentId) -> Result<Vec<AgentId>, Error> {
        let me = &self.here.me;
        self.b.write(&Side::Machine(me.clone()), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let intent = self.b.intent(O, view, id)?;
            let target = match &intent {
                Some(i) => Target::intent(&i.project, id),
                None => Target { intent: Some(id.clone()), ..Target::none() },
            };
            authorize(&p, Action::StopTeam, &target)?;
            let Some(mut team) = self.b.team(O, view, id, me)? else { return Ok(Vec::new()) };
            let ended = intent.as_ref().is_none_or(|i| i.state == IntentState::Abandoned);
            if matches!(team.state, TeamState::Starting | TeamState::Working | TeamState::Failed) && ended && self.others.current(view)? {
                team.state = TeamState::Stopped;
                self.b.update_team(O, unit, &team)?;
            }
            if team.state != TeamState::Stopped {
                return Ok(Vec::new());
            }
            Ok(self.others.agents_of(B::view(unit), id)?.into_iter().filter(|a| !a.closed()).map(|a| a.agent.id).collect())
        })
    }

    /// T1 `team finish --handoff-file` (README 5.2): the teamlead; the team working; every
    /// task delivered, dropped or answered; every line closed or dropped; no approval of its
    /// agents pending; every worker closed (a launch under way counts as a live worker);
    /// every merge request with a result or withdrawn; a handoff. Writes the handoff in the
    /// intent's channel to the manager and finishes the team, in one unit.
    pub fn finish_team(&self, c: &Caller<'_, B>, id: &IntentId, handoff: &str) -> Result<MessageId, Error> {
        let side = Side::Machine(self.here.me.clone());
        self.b.write(&side, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let intent = self.intent(view, id)?;
            let row = authorize(&p, Action::TeamFinish, &Target::intent(&intent.project, id))?;
            require_on_machine(&p, &self.here.me, row)?;
            let by = acting(self.b, view, c, &p, &side)?;
            let mut team = self.working(view, row, id)?;
            nonempty("the handoff", handoff)?;
            if let Some(t) = self.b.unsettled_task(O, view, id)? {
                return Err(Error::Invalid(format!("{row}: task {} is {:?}", t.no, t.state).into()));
            }
            if let Some(l) = self.b.open_line(O, view, id)? {
                return Err(Error::Invalid(format!("{row}: line {} is open", l.no).into()));
            }
            if self.others.pending_approval(view, id)? {
                return Err(Error::Invalid(format!("{row}: an approval of the team's agents is pending").into()));
            }
            if let Some(a) = self.others.agents_of(view, id)?.iter().find(|a| a.agent.role == Role::Worker && !a.closed()) {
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
        self.b.write(&Side::Machine(self.here.me.clone()), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let i = self.intent(view, intent)?;
            let repository = new.repository.as_ref().map(|r| projects::repository(self.b, view, r)?.ok_or_else(|| Error::Missing(format!("repository {r}").into()))).transpose()?;
            let target = Target::intent(&i.project, intent).and(Target::project(repository.as_ref().map_or(&i.project, |r| &r.project)));
            let row = authorize(&p, Action::LineWrite, &target)?;
            require_on_machine(&p, &self.here.me, row)?;
            self.working(view, row, intent)?;
            nonempty("the title", &new.title)?;
            match &repository {
                Some(r) => {
                    self.usable(row, r)?;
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
    fn usable(&self, row: &Row, r: &projects::Repository) -> Result<(), Error> {
        if r.state != RepositoryState::Active {
            return Err(Error::Invalid(format!("{row}: repository {} is removed", r.name).into()));
        }
        if let Source::Local { machine, .. } = &r.source
            && machine != &self.here.me
        {
            return Err(Error::Invalid(format!(
                "{row}: repository {} is a local path on machine {machine}; a line in it is made only by a team on that machine, and this is machine {}",
                r.name, self.here.me
            ).into()));
        }
        Ok(())
    }

    /// A line of this machine's team, its intent, and the row that allows `action` on it.
    fn line_unit<T>(&self, c: &Caller<'_, B>, id: &LineId, action: Action, f: impl Fn(&mut B::Unit<'_>, Acting, &Row, Intent, Line) -> Result<T, Error>) -> Result<T, Error> {
        let side = Side::Machine(self.here.me.clone());
        self.b.write(&side, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let line = found("line", id, self.b.line(O, view, id)?)?;
            let intent = self.intent(view, &line.intent)?;
            let mut target = Target::intent(&intent.project, &intent.id);
            if action == Action::LineWrite {
                target = target.and(Target::project(&intent.project));
            }
            let row = authorize(&p, action, &target)?;
            require_on_machine(&p, &self.here.me, row)?;
            self.working(view, row, &intent.id)?;
            let by = acting(self.b, view, c, &p, &side)?;
            f(unit, by, row, intent, line)
        })
    }

    /// T2 `line edit`: its title, branch, base or worktree; its repository stays, and must
    /// still be usable here.
    pub fn edit_line(&self, c: &Caller<'_, B>, id: &LineId, edit: &LineEdit) -> Result<(), Error> {
        self.line_unit(c, id, Action::LineWrite, |unit, _, row, _, mut line| {
            match &line.repository {
                Some(r) => {
                    self.usable(row, &found("repository", r, projects::repository(self.b, B::view(unit), r)?)?)?;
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
    /// channel to the manager and keeps its id.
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
    /// reviews are of its intent; only a review is blind or reviews; a cause is an accepted
    /// finding of its intent, which names this task as its fix when it names none yet.
    pub fn add_task(&self, c: &Caller<'_, B>, intent: &IntentId, new: &NewTask) -> Result<TaskId, Error> {
        let side = Side::Machine(self.here.me.clone());
        self.b.write(&side, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let i = self.intent(view, intent)?;
            let row = authorize(&p, Action::TaskWrite, &Target::intent(&i.project, intent))?;
            require_on_machine(&p, &self.here.me, row)?;
            self.working(view, row, intent)?;
            nonempty("the title", &new.title)?;
            let of_intent = |what: &str, of: &IntentId| -> Result<(), Error> {
                if of != intent { Err(Error::Invalid(format!("{row}: {what} is of another intent").into())) } else { Ok(()) }
            };
            if let Some(l) = &new.line {
                of_intent("the line", &found("line", l, self.b.line(O, view, l)?)?.intent)?;
            }
            if new.kind != Kind::Review && (new.blind || new.reviews.is_some()) {
                return Err(Error::Invalid(format!("{row}: only a review is blind or reviews a task").into()));
            }
            if let Some(t) = &new.reviews {
                of_intent("the reviewed task", &found("task", t, self.b.task(O, view, t)?)?.intent)?;
            }
            for t in &new.after {
                of_intent("a task it comes after", &found("task", t, self.b.task(O, view, t)?)?.intent)?;
            }
            let mut cause = match &new.cause {
                Some(f) => {
                    let finding = found("finding", f, self.b.finding(O, view, f)?)?;
                    of_intent("the finding", &found("task", &finding.task, self.b.task(O, view, &finding.task)?)?.intent)?;
                    if finding.state != FindingState::Accepted {
                        return Err(Error::Invalid(format!("{row}: finding {f} is {:?}, not accepted", finding.state).into()));
                    }
                    Some(finding)
                }
                None => None,
            };
            let id = TaskId::new();
            let no = next(self.b.last_task_no(O, view, intent)?, "the intent's task number")?;
            let sys = system(self.b, B::view(unit), &side)?;
            let thread_root = self.posts.task_made(unit, &sys, &channel(&i), &id, &new.title)?;
            let task = Task {
                id: id.clone(),
                intent: intent.clone(),
                no,
                line: new.line.clone(),
                kind: new.kind,
                title: new.title.clone(),
                text: new.text.clone(),
                state: TaskState::Todo,
                agent: None,
                blind: new.blind,
                thread_root,
                reviews: new.reviews.clone(),
                reviewed_sha: None,
                cause: new.cause.clone(),
                asked: None,
                ran_model: None,
                delivery: None,
                result: None,
                answer: None,
            };
            self.b.insert_task(O, unit, &task)?;
            let mut after = new.after.clone();
            after.sort();
            after.dedup();
            for a in &after {
                self.b.put_dep(O, unit, &id, a)?;
            }
            if let Some(f) = cause.as_mut().filter(|f| f.fix_task.is_none()) {
                f.fix_task = Some(id.clone());
                self.b.update_finding(O, unit, f)?;
            }
            Ok(id)
        })
    }

    /// A task of this machine's team, its intent, and the row that allows `action` on
    /// `target`, made from them.
    fn task_unit<T>(
        &self,
        c: &Caller<'_, B>,
        id: &TaskId,
        action: Action,
        target: impl Fn(&B::View<'_>, &Intent, &Task) -> Result<Target, Error>,
        f: impl Fn(&mut B::Unit<'_>, Acting, &Row, Intent, Task) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let side = Side::Machine(self.here.me.clone());
        self.b.write(&side, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let task = found("task", id, self.b.task(O, view, id)?)?;
            let intent = self.intent(view, &task.intent)?;
            let row = authorize(&p, action, &target(view, &intent, &task)?)?;
            require_on_machine(&p, &self.here.me, row)?;
            let by = acting(self.b, view, c, &p, &side)?;
            f(unit, by, row, intent, task)
        })
    }

    fn plain(_: &B::View<'_>, intent: &Intent, task: &Task) -> Result<Target, Error> {
        Ok(task_target(intent, task))
    }

    /// T5 `task edit`: its title or text; the team working.
    pub fn edit_task(&self, c: &Caller<'_, B>, id: &TaskId, edit: &TaskEdit) -> Result<(), Error> {
        self.task_unit(c, id, Action::TaskWrite, Self::plain, |unit, _, row, _, mut task| {
            self.working(B::view(unit), row, &task.intent)?;
            if let Some(title) = &edit.title {
                nonempty("the title", title)?;
                task.title = title.clone();
            }
            if let Some(text) = &edit.text {
                task.text = text.clone();
            }
            self.b.update_task(O, unit, &task)?;
            Ok(())
        })
    }

    /// T6 `task assign`: the teamlead; the task and the agent both of its intent; the team
    /// working; the agent not closed and on this machine; the task `todo` or `doing` and not
    /// a gate; neither is blind (a blind review's worker is made for it by T6a, and a blind
    /// worker has its one task). Posts "assigned to you" in the task's thread to the agent.
    pub fn assign(&self, c: &Caller<'_, B>, id: &TaskId, agent: &AgentId) -> Result<(), Error> {
        let target = |view: &B::View<'_>, intent: &Intent, task: &Task| -> Result<Target, Error> {
            let a = found("agent", agent, self.others.agent(view, agent)?)?;
            Ok(Target { agent: Some(a.agent), ..task_target(intent, task) })
        };
        self.task_unit(c, id, Action::TaskAssign, target, |unit, by, row, intent, mut task| {
            let view = B::view(unit);
            self.working(view, row, &task.intent)?;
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
            if a.agent.machine != self.here.me {
                return Err(Error::Invalid(format!("{row}: agent {agent} is not on this machine").into()));
            }
            if task.blind {
                return Err(Error::Invalid(format!("{row}: a blind review is given only to a worker made for it (T6a)").into()));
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
    /// intent; the team working; the task a blind review, `todo` or `doing`, with no agent yet
    /// (once assigned it keeps that worker, even closed). One unit: `agents`' claim of a worker
    /// made for this review (its row `starting`, refused as T14 refuses), the task's agent, and
    /// "assigned to you" in its thread to it. Returns the new worker.
    pub fn assign_new(&self, c: &Caller<'_, B>, id: &TaskId, new: &NewWorker) -> Result<AgentId, Error> {
        self.task_unit(c, id, Action::TaskAssignNew, Self::plain, |unit, by, row, intent, mut task| {
            self.working(B::view(unit), row, &task.intent)?;
            if task.kind != Kind::Review || !task.blind || !matches!(task.state, TaskState::Todo | TaskState::Doing) || task.agent.is_some() {
                return Err(Error::Invalid(format!("{row}: task {} is not a blind review waiting for its worker", task.no).into()));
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

    /// T7 `task drop`: the teamlead; the team working; not delivered (a gate: not answered).
    /// The teamlead may drop a gate at any time.
    pub fn drop_task(&self, c: &Caller<'_, B>, id: &TaskId) -> Result<(), Error> {
        self.task_unit(c, id, Action::TaskDrop, Self::plain, |unit, _, row, _, mut task| {
            self.working(B::view(unit), row, &task.intent)?;
            if matches!(task.state, TaskState::Delivered | TaskState::Answered | TaskState::Dropped) {
                return Err(Error::Invalid(format!("{row}: task {} is {:?}", task.no, task.state).into()));
            }
            task.state = TaskState::Dropped;
            self.b.update_task(O, unit, &task)?;
            Ok(())
        })
    }

    /// T8 `task start`: its agent (a teamlead: also an unassigned task, which becomes its
    /// own, with the "assigned to you" reply T6 posts, never a blind review); the team
    /// working; the task `todo` and not a gate.
    pub fn start_task(&self, c: &Caller<'_, B>, id: &TaskId) -> Result<(), Error> {
        self.task_unit(c, id, Action::TaskStart, Self::plain, |unit, by, row, intent, mut task| {
            let view = B::view(unit);
            self.working(view, row, &task.intent)?;
            if task.kind == Kind::Gate || task.state != TaskState::Todo {
                return Err(Error::Invalid(format!("{row}: task {} is a {:?} that is {:?}, not a task to start", task.no, task.kind, task.state).into()));
            }
            if task.blind && by.who == Who::Teamlead {
                return Err(Error::Invalid(format!("{row}: a teamlead never takes a blind review").into()));
            }
            let taken = task.agent.is_none();
            let agent = task.agent.clone().or(by.agent.clone()).ok_or_else(|| Error::Invalid(format!("{row}: the task has no agent").into()))?;
            // The task gets its agent here: the reply T6 makes goes to it (chat.md 6).
            let to = if taken { Some(found("agent", &agent, self.others.agent(view, &agent)?)?.agent) } else { None };
            task.agent = Some(agent.clone());
            task.state = TaskState::Doing;
            self.b.update_task(O, unit, &task)?;
            if let Some(to) = &to {
                self.posts.assigned(unit, by.poster()?, &thread(&intent, &task), &task.id, to)?;
            }
            Ok(())
        })
    }

    /// T9 `task deliver --note`: its agent; the team working; `doing`; a note, written in the
    /// task's thread to the teamlead, and a record card per finding there. A review delivers
    /// its findings (possibly none) and the commit it reviewed; another task delivers
    /// neither. What the agent was started with and what its harness reported it ran are
    /// copied to the task.
    pub fn deliver(&self, c: &Caller<'_, B>, id: &TaskId, d: &Delivery) -> Result<Vec<FindingId>, Error> {
        self.task_unit(c, id, Action::TaskDeliver, Self::plain, |unit, by, row, intent, mut task| {
            let view = B::view(unit);
            self.working(view, row, &task.intent)?;
            if task.state != TaskState::Doing {
                return Err(Error::Invalid(format!("{row}: task {} is {:?}, not doing", task.no, task.state).into()));
            }
            nonempty("the delivery note", &d.note)?;
            match task.kind {
                Kind::Review => nonempty("the reviewed commit", d.reviewed_sha.as_deref().unwrap_or(""))?,
                _ if !d.findings.is_empty() || d.reviewed_sha.is_some() => {
                    return Err(Error::Invalid(format!("{row}: only a review delivers findings and a reviewed commit").into()));
                }
                _ => {}
            }
            for f in &d.findings {
                nonempty("a finding's text", &f.text)?;
            }
            let agent = task.agent.clone().ok_or_else(|| broken(format!("task {id} is doing with no agent")))?;
            let a = self.others.agent(view, &agent)?.ok_or_else(|| broken(format!("the agent {agent} of task {id} is not here")))?;
            let place = thread(&intent, &task);
            let message = self.posts.delivered(unit, by.poster()?, &place, id, &d.note)?;
            let mut ids = Vec::new();
            for (n, f) in d.findings.iter().enumerate() {
                let no = i64::try_from(n).ok().and_then(|n| n.checked_add(1)).ok_or_else(|| broken("too many findings to number".into()))?;
                let finding = Finding { id: FindingId::new(), task: id.clone(), no, level: f.level, text: f.text.clone(), state: FindingState::Open, decided_note: None, fix_task: None };
                self.b.insert_finding(O, unit, &finding)?;
                self.posts.finding(unit, by.poster()?, &place, id, &finding)?;
                ids.push(finding.id);
            }
            task.state = TaskState::Delivered;
            task.delivery = Some(message);
            task.reviewed_sha = d.reviewed_sha.clone();
            task.asked = Some(a.asked);
            task.ran_model = a.runs_model;
            self.b.update_task(O, unit, &task)?;
            Ok(ids)
        })
    }

    /// T10 `evidence add`: its agent, or the teamlead for any task of its intent; the task
    /// not dropped.
    pub fn add_evidence(&self, c: &Caller<'_, B>, id: &TaskId, command: &str, result: &str) -> Result<EvidenceId, Error> {
        self.task_unit(c, id, Action::TaskAnnotate, Self::plain, |unit, by, row, _, task| {
            annotatable(row, &task)?;
            nonempty("the command", command)?;
            nonempty("the result", result)?;
            let by = by.agent.ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            let evidence = Evidence { id: EvidenceId::new(), task: id.clone(), by, command: command.to_string(), result: result.to_string() };
            self.b.insert_evidence(O, unit, &evidence)?;
            Ok(evidence.id)
        })
    }

    /// T10 `note add`: as `evidence add`.
    pub fn add_note(&self, c: &Caller<'_, B>, id: &TaskId, text: &str) -> Result<NoteId, Error> {
        self.task_unit(c, id, Action::TaskAnnotate, Self::plain, |unit, by, row, _, task| {
            annotatable(row, &task)?;
            nonempty("the note", text)?;
            let by = by.agent.ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            let note = Note { id: NoteId::new(), intent: task.intent.clone(), task: Some(id.clone()), by, text: text.to_string() };
            self.b.insert_note(O, unit, &note)?;
            Ok(note.id)
        })
    }

    /// T11 `finding decide`: the teamlead; the finding `open`; accepted, rejected or deferred.
    /// A fix is a task added with the finding as its cause.
    pub fn decide(&self, c: &Caller<'_, B>, id: &FindingId, decision: FindingState, note: Option<&str>) -> Result<(), Error> {
        self.b.write(&Side::Machine(self.here.me.clone()), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let mut finding = found("finding", id, self.b.finding(O, view, id)?)?;
            let task = found("task", &finding.task, self.b.task(O, view, &finding.task)?)?;
            let intent = self.intent(view, &task.intent)?;
            let row = authorize(&p, Action::FindingDecide, &Target::intent(&intent.project, &intent.id))?;
            require_on_machine(&p, &self.here.me, row)?;
            if finding.state != FindingState::Open {
                return Err(Error::Invalid(format!("{row}: finding {id} is {:?}, not open", finding.state).into()));
            }
            if decision == FindingState::Open {
                return Err(Error::Invalid(format!("{row}: a decision accepts, rejects or defers").into()));
            }
            finding.state = decision;
            finding.decided_note = note.map(str::to_string);
            self.b.update_finding(O, unit, &finding)?;
            Ok(())
        })
    }

    // --- gates (X17, X5's part) ---

    /// The gates X17 may have to make wait: `todo` gates of the intents delegated to this
    /// machine. As workriver itself.
    pub fn gates_to_wait(&self) -> Result<Vec<TaskId>, Error> {
        self.b.read(|view| {
            let mut out = Vec::new();
            for intent in self.b.delegated_to(O, view, &self.here.me)? {
                out.extend(self.b.todo_gates(O, view, &intent.id)?);
            }
            Ok(out)
        })
    }

    /// X17, make a gate wait: a `todo` gate whose intent is delegated to this machine and
    /// whose team is `working`, every task it comes after delivered, all checked in the unit
    /// that writes. Sets it `waiting` and posts to the user in its thread. A gate with a
    /// dropped predecessor is left as it is: the read shows that. Returns whether it waits.
    /// Safe to run again.
    pub fn make_gate_wait(&self, c: &Caller<'_, B>, id: &TaskId) -> Result<bool, Error> {
        let me = &self.here.me;
        let side = Side::Machine(me.clone());
        self.b.write(&side, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let Some(mut task) = self.b.task(O, view, id)? else { return Ok(false) };
            let intent = self.intent(view, &task.intent)?;
            authorize(&p, Action::MakeGateWait, &task_target(&intent, &task))?;
            if task.kind != Kind::Gate || task.state != TaskState::Todo {
                return Ok(task.kind == Kind::Gate && task.state == TaskState::Waiting);
            }
            let here = intent.state == IntentState::Delegated && intent.machine.as_ref() == Some(me);
            if !here || self.b.team(O, view, &intent.id, me)?.is_none_or(|t| t.state != TeamState::Working) {
                return Ok(false);
            }
            if self.b.deps_of(O, view, std::slice::from_ref(id))?.iter().any(|(_, _, state)| *state != Some(TaskState::Delivered)) {
                return Ok(false);
            }
            let sys = system(self.b, view, &side)?;
            self.posts.gate_waits(unit, &sys, &thread(&intent, &task), id)?;
            task.state = TaskState::Waiting;
            self.b.update_task(O, unit, &task)?;
            Ok(true)
        })
    }
}

/// The gate's part of X5, in the unit `inputs` opened for this machine to accept a gate's
/// answer: the gate `waiting` becomes `answered`, with its result and the answer. `inputs`
/// posts the answer's message. `p` is the reaction's principal.
pub fn answer_gate<B: WorkStore>(b: &B, unit: &mut B::Unit<'_>, p: &Principal<'_>, id: &TaskId, result: GateResult, answer: &InputId) -> Result<(), Error> {
    let view = B::view(unit);
    let mut task = found("task", id, b.task(O, view, id)?)?;
    let intent = found("intent", &task.intent, b.intent(O, view, &task.intent)?)?;
    let row = authorize(p, Action::AcceptInput, &task_target(&intent, &task))?;
    if task.kind != Kind::Gate || task.state != TaskState::Waiting {
        return Err(Error::Invalid(format!("{row}: task {} is a {:?} that is {:?}, not a waiting gate", task.no, task.kind, task.state).into()));
    }
    task.state = TaskState::Answered;
    task.result = Some(result);
    task.answer = Some(answer.clone());
    b.update_task(O, unit, &task)?;
    Ok(())
}

/// The team's part of X11, in the unit `agents` opened for this machine to complete or fail
/// the teamlead's launch. Only a `starting` team changes state: `working`, or `failed` with
/// the reason. A `working` team whose teamlead's new start failed stays `working` and keeps
/// the reason (shown as Stuck). Any other team is left as it is. `p` is the reaction's
/// principal.
pub fn launched<B: WorkStore>(b: &B, unit: &mut B::Unit<'_>, p: &Principal<'_>, me: &MachineId, intent: &IntentId, outcome: Result<(), &str>) -> Result<(), Error> {
    let view = B::view(unit);
    let i = found("intent", intent, b.intent(O, view, intent)?)?;
    authorize(p, Action::CompleteLaunch, &Target::intent(&i.project, intent))?;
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

fn open(row: &Row, intent: &Intent) -> Result<(), Error> {
    match intent.state {
        IntentState::Draft | IntentState::Delegated => Ok(()),
        s => Err(Error::Invalid(Why::new("work.intent_not_open", format!("{row}: intent {} is {s:?}", intent.id)).with("row", row.id).with("intent", &intent.id))),
    }
}

fn draft(row: &Row, intent: &Intent) -> Result<(), Error> {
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

// --- reads (R4-R8) ---
//
// Each takes the caller's view, so that a read across owners is one snapshot, and binds the
// caller in it. A list is a [`Page`]: at most `limit` rows (clamped to 1..=MOST_PER_PAGE),
// read one beyond it to know whether there are more.

fn clamp(limit: u32) -> u32 {
    limit.clamp(1, MOST_PER_PAGE)
}

/// W18a's parts that are `work`'s and chat's, written in `projects`' unit (`node` gives
/// `projects` this): the draft as W8 makes it, and the record card, posted by workriver as a
/// task's card is.
impl<B: WorkStore + ProjectsStore + MergesStore> TodoStarts<B> for Work<'_, B> {
    fn draft(&self, unit: &mut B::Unit<'_>, project: &ProjectId, title: &str, goal: &str, size: Option<Size>) -> Result<(IntentId, i64), Error> {
        let intent = self.make(B::view(unit), project, &NewIntent { title: title.to_string(), goal: goal.to_string(), lead: None, size }, None)?;
        self.b.insert_intent(O, unit, &intent)?;
        Ok((intent.id, intent.no))
    }

    fn card(&self, unit: &mut B::Unit<'_>, project: &ProjectId, todo: &TodoId, text: &str) -> Result<MessageId, Error> {
        let sys = system(self.b, B::view(unit), &Side::Project)?;
        self.posts.todo_started(unit, &sys, &Place::main(Channel::Project(project.clone())), todo, text)
    }
}

/// R4 an intent: the user; its project's manager; its teamlead and workers; and a teamlead,
/// the intent its own supersedes or was split from.
pub fn show_intent<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &IntentId) -> Result<Intent, Error> {
    let p = c.principal(view)?;
    let intent = found("intent", id, b.intent(O, view, id)?)?;
    let target = Target { followed_by: b.followed_by(O, view, id)?, ..Target::intent(&intent.project, id) };
    authorize(&p, Action::ReadIntent, &target)?;
    Ok(intent)
}

/// R4, a page of a project's intents without a successor, by rank, then number, then id,
/// after `at`; the user; its manager. An intent ranked or made after the reading began is left
/// out of the rest of it ([`Page`] 4).
pub fn intents<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId, at: Option<&IntentAt>, limit: u32) -> Result<Page<Intent, IntentAt>, Error> {
    intents_of(b, view, c, project, None, at, limit)
}

/// R4 as [`intents`], those in `phase` only when one is named: the page's sidebar (under
/// way) and its list of ended intents (page.md 14.1).
pub fn intents_of<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId, phase: Option<Phase>, at: Option<&IntentAt>, limit: u32) -> Result<Page<Intent, IntentAt>, Error> {
    let p = c.principal(view)?;
    authorize(&p, Action::ReadIntent, &Target::project(project))?;
    if let Some(a) = at {
        anchored(b.intent(O, view, &a.id)?.is_some_and(|i| &i.project == project))?;
    }
    let epoch = match at {
        Some(a) => a.epoch,
        None => rank_epoch(b, view)?,
    };
    let limit = clamp(limit);
    let list = match phase {
        Some(phase) => IntentList::CurrentIn(project, phase),
        None => IntentList::Current(project),
    };
    let rows = b.intents_page(O, view, list, at.map(|a| (a.rank, a.no, &a.id)), epoch, limit + 1)?;
    Ok(Page::cut(rows, limit, |i| IntentAt { rank: i.rank, no: i.no, id: i.id.clone(), epoch }))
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

/// R6 a page of an intent's lines by number, then id, after `at`.
pub fn lines<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, intent: &IntentId, at: Option<&LineAt>, limit: u32) -> Result<Page<Line, LineAt>, Error> {
    let p = c.principal(view)?;
    let i = found("intent", intent, b.intent(O, view, intent)?)?;
    authorize(&p, Action::ReadLines, &Target::intent(&i.project, intent))?;
    let limit = clamp(limit);
    Ok(Page::cut(b.lines_page(O, view, intent, at.map(|(no, id)| (*no, id)), limit + 1)?, limit, |l| (l.no, l.id.clone())))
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

/// A task as R7 returns it, with what is recorded of it: the first page of its findings,
/// evidence and notes, at most [`EACH_IN_A_LIST`] each, whose `next` goes on with
/// [`findings`], [`evidence`] and [`notes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskDetail {
    pub task: Task,
    /// The tasks it comes after.
    pub after: Vec<TaskId>,
    /// The delivery note's text, when it is here.
    pub delivery_note: Option<String>,
    pub evidence: Page<Evidence, EvidenceId>,
    pub findings: Page<Finding, FindingAt>,
    pub notes: Page<Note, NoteId>,
    /// A gate: a task it comes after was dropped (README 5.4); the teamlead deals with it.
    pub predecessor_dropped: bool,
}

/// The one writer whose evidence a reader is limited to, if any (R8: a blind worker reads
/// only what it wrote itself). Reads apply it before their limit ([`Page`] 5).
fn only_by(p: &Principal<'_>) -> Option<AgentId> {
    p.blind().and(p.agent_id().cloned())
}

fn findings_seen(p: &Principal<'_>, task: &Task) -> bool {
    // A finding is written by its review task's agent.
    task.agent.as_ref().is_some_and(|by| sight(p, Thing::Written { by, task: &task.id }) == Sight::Whole)
}

/// The details of a page of tasks: one read per kind of child for the whole page, of the
/// children the reader may see alone ([`Page`] 5): a blind worker's evidence is its own,
/// its notes none, and its findings those of a task whose findings it may read.
fn details<B: WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, others: &dyn Others<B>, p: &Principal<'_>, tasks: Vec<Task>) -> Result<Vec<TaskDetail>, Error> {
    let ids: Vec<TaskId> = tasks.iter().map(|t| t.id.clone()).collect();
    let blind = p.blind().is_some();
    let deps = b.deps_of(O, view, &ids)?;
    let fetch = EACH_IN_A_LIST + 1;
    let seen: Vec<TaskId> = tasks.iter().filter(|t| !blind || findings_seen(p, t)).map(|t| t.id.clone()).collect();
    let findings = if seen.is_empty() { Vec::new() } else { b.findings_of(O, view, &seen, fetch)? };
    let evidence = b.evidence_of(O, view, &ids, only_by(p).as_ref(), fetch)?;
    let notes = if blind { Vec::new() } else { b.notes_of(O, view, &ids, fetch)? };
    let messages: Vec<MessageId> = tasks.iter().filter_map(|t| t.delivery.clone()).collect();
    let texts = if messages.is_empty() || blind { Vec::new() } else { others.texts(view, &chat::scope(b, view, p)?, &messages)? };
    let mut out = Vec::new();
    for mut task in tasks {
        let mine: Vec<&(TaskId, TaskId, Option<TaskState>)> = deps.iter().filter(|(t, _, _)| t == &task.id).collect();
        let after: Vec<TaskId> = mine.iter().map(|(_, a, _)| a.clone()).collect();
        let predecessor_dropped = task.kind == Kind::Gate && mine.iter().any(|(_, _, s)| *s == Some(TaskState::Dropped));
        let evidence = Page::cut(evidence.iter().filter(|e| e.task == task.id).cloned().collect(), EACH_IN_A_LIST, |e| e.id.clone());
        let findings = Page::cut(findings.iter().filter(|f| f.task == task.id).cloned().collect(), EACH_IN_A_LIST, |f| (f.no, f.id.clone()));
        let notes = Page::cut(notes.iter().filter(|n| n.task.as_ref() == Some(&task.id)).cloned().collect(), EACH_IN_A_LIST, |n| n.id.clone());
        let delivery_note = task.delivery.as_ref().and_then(|m| texts.iter().find(|(id, _)| id == m).map(|(_, t)| t.clone()));
        if blind {
            task.asked = None;
            task.ran_model = None;
            task.delivery = None;
        }
        out.push(TaskDetail { task, after, delivery_note, evidence, findings, notes, predecessor_dropped });
    }
    Ok(out)
}

/// R7 a page of an intent's tasks by number, then id, after `at`; R8 for a blind worker:
/// its blind task alone.
pub fn tasks<B: WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, others: &dyn Others<B>, c: &Caller<'_, B>, intent: &IntentId, at: Option<&TaskAt>, limit: u32) -> Result<Page<TaskDetail, TaskAt>, Error> {
    let p = c.principal(view)?;
    let i = found("intent", intent, b.intent(O, view, intent)?)?;
    let limit = clamp(limit);
    if let Some((_, id)) = at {
        anchored(b.task(O, view, id)?.is_some_and(|t| &t.intent == intent))?;
    }
    let rows = if let Some(blind) = p.blind() {
        let task = found("task", &blind.task, b.task(O, view, &blind.task)?)?;
        authorize(&p, Action::ReadTasks, &task_target(&i, &task))?;
        let after = at.is_some_and(|(no, id)| (task.no, &task.id) <= (*no, id));
        if &task.intent != intent || after { Vec::new() } else { vec![task] }
    } else {
        authorize(&p, Action::ReadTasks, &Target::intent(&i.project, intent))?;
        b.tasks_page(O, view, intent, at.map(|(no, id)| (*no, id)), limit + 1)?
    };
    let page = Page::cut(rows, limit, |t| (t.no, t.id.clone()));
    Ok(Page { items: details(b, view, others, &p, page.items)?, next: page.next })
}

/// R7 one task; R8 for a blind worker, its blind task.
pub fn show_task<B: WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, others: &dyn Others<B>, c: &Caller<'_, B>, id: &TaskId) -> Result<TaskDetail, Error> {
    let p = c.principal(view)?;
    let task = readable(b, view, &p, id)?;
    Ok(details(b, view, others, &p, vec![task])?.remove(0))
}

/// The task `id`, authorized for R7 or R8 in the caller's view.
fn readable<B: WorkStore>(b: &B, view: &B::View<'_>, p: &Principal<'_>, id: &TaskId) -> Result<Task, Error> {
    let task = found("task", id, b.task(O, view, id)?)?;
    let intent = found("intent", &task.intent, b.intent(O, view, &task.intent)?)?;
    authorize(p, Action::ReadTasks, &task_target(&intent, &task))?;
    Ok(task)
}

/// R7 a page of one task's findings by number, then id, after `at`. A blind worker reads
/// those of a task whose findings it may read, else none.
pub fn findings<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, task: &TaskId, at: Option<&FindingAt>, limit: u32) -> Result<Page<Finding, FindingAt>, Error> {
    let p = c.principal(view)?;
    let t = readable(b, view, &p, task)?;
    if p.blind().is_some() && !findings_seen(&p, &t) {
        return Ok(Page::none());
    }
    if let Some((_, id)) = at {
        anchored(b.finding(O, view, id)?.is_some_and(|f| &f.task == task))?;
    }
    let limit = clamp(limit);
    Ok(Page::cut(b.findings_page(O, view, task, at.map(|(no, id)| (*no, id)), limit + 1)?, limit, |f| (f.no, f.id.clone())))
}

/// R7 one finding, as a page of its task's findings gives it (a blind worker: one of a task
/// whose findings it may read; else it is not here for it).
pub fn show_finding<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &FindingId) -> Result<Finding, Error> {
    let p = c.principal(view)?;
    let f = found("finding", id, b.finding(O, view, id)?)?;
    let t = readable(b, view, &p, &f.task)?;
    if p.blind().is_some() && !findings_seen(&p, &t) {
        return found("finding", id, None);
    }
    Ok(f)
}

/// R7 a page of one task's evidence in the order added (by id), after `at`. A blind worker
/// reads what it added itself.
pub fn evidence<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, task: &TaskId, at: Option<&EvidenceId>, limit: u32) -> Result<Page<Evidence, EvidenceId>, Error> {
    let p = c.principal(view)?;
    readable(b, view, &p, task)?;
    if let Some(id) = at {
        anchored(b.evidence_in(O, view, task, id)?)?;
    }
    let limit = clamp(limit);
    Ok(Page::cut(b.evidence_page(O, view, task, only_by(&p).as_ref(), at, limit + 1)?, limit, |e| e.id.clone()))
}

/// R7 a page of one task's notes in the order added (by id), after `at`. A blind worker
/// reads none.
pub fn notes<B: WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, task: &TaskId, at: Option<&NoteId>, limit: u32) -> Result<Page<Note, NoteId>, Error> {
    let p = c.principal(view)?;
    readable(b, view, &p, task)?;
    if p.blind().is_some() {
        return Ok(Page::none());
    }
    if let Some(id) = at {
        anchored(b.note_in(O, view, task, id)?)?;
    }
    let limit = clamp(limit);
    Ok(Page::cut(b.notes_page(O, view, task, at, limit + 1)?, limit, |n| n.id.clone()))
}

// --- facts for other modules, in their own unit or view ---

/// Calls `f` after every committed change to `work`'s records, outside the unit: `node`
/// connects the reactions and the page service once.
pub fn watch<B: WorkStore>(b: &B, f: Box<dyn Fn(WorkChanged) + Send + Sync>) {
    b.watch(O, f)
}

/// The blind review an agent's row names (access's binding: permissions.md 2), as `work`
/// holds it: its intent and its thread. Not here while this copy does not hold the task; a
/// task that is here and is not a blind review is a fault: the row names it as one.
pub fn blind_review<B: WorkStore>(b: &B, view: &B::View<'_>, task: &TaskId) -> Result<Read<BlindTask>, Fault> {
    match b.task(O, view, task)? {
        None => Ok(Read::NotHere(format!("task {task}, a blind review an agent's row names"))),
        // A blind review is a review that is blind: a row that is not both is here and wrong.
        Some(t) if !t.blind || t.kind != Kind::Review => Err(Fault::new(FaultKind::Broken, format!("task {task}, which an agent's row names as its blind review, is not a blind review"))),
        Some(t) => Ok(Read::Here(BlindTask { task: t.id, intent: t.intent, thread_root: t.thread_root })),
    }
}

/// An intent's project, for a module that authorizes its own row.
pub fn intent_project<B: WorkStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<Option<ProjectId>, Fault> {
    Ok(b.intent(O, view, intent)?.map(|i| i.project))
}

/// An intent channel's project and its team's machine (chat.md 4, `TeamOf`): not here while
/// this copy does not hold the intent's row; none before the first delegation; still
/// answered after the intent ends.
pub fn team_of<B: WorkStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<Read<Option<(ProjectId, MachineId)>>, Fault> {
    Ok(match b.intent(O, view, intent)? {
        None => Read::NotHere(format!("intent {intent}")),
        Some(i) => Read::Here(i.machine.map(|m| (i.project, m))),
    })
}

/// Whether a line in `repository` is open, as synced here, for `projects`' W3.
pub fn open_line_in<B: WorkStore>(b: &B, view: &B::View<'_>, repository: &RepositoryId) -> Result<bool, Fault> {
    b.open_line_in(O, view, repository)
}

/// The team `machine` wrote for `intent`, for a module that authorizes its own row
/// (`agents`: a launch's team, the fence of `agent start` and `agent resume`).
pub fn team<B: WorkStore>(b: &B, view: &B::View<'_>, intent: &IntentId, machine: &MachineId) -> Result<Option<Team>, Fault> {
    b.team(O, view, intent, machine)
}

/// The tasks `agent` holds that are `doing` (`agents`' idle reminders).
pub fn doing_of<B: WorkStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault> {
    b.doing_of(O, view, agent)
}

/// `agents`' read for the idle reminders (runtime.md 6): the tasks `agent` holds that are
/// `todo` or `doing`, by id.
pub fn held_by<B: WorkStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<Vec<Task>, Fault> {
    b.held_by(O, view, agent)
}

/// An intent, for a module that authorizes its own row.
pub fn intent<B: WorkStore>(b: &B, view: &B::View<'_>, id: &IntentId) -> Result<Option<Intent>, Fault> {
    b.intent(O, view, id)
}

/// The epoch a reading in rank order begins with: the highest `ranked` here ([`Page`] 4).
pub fn rank_epoch<B: WorkStore>(b: &B, view: &B::View<'_>) -> Result<i64, Fault> {
    Ok(b.last_ranked(O, view)?.unwrap_or(0))
}

/// Up to `limit` of a project's intents in rank order after the place `after` (rank,
/// number, id), of those ranked by `epoch`, for a module that authorizes its own row.
pub fn ranked_intents<B: WorkStore>(b: &B, view: &B::View<'_>, project: &ProjectId, after: Option<(i64, i64, &IntentId)>, epoch: i64, limit: u32) -> Result<Vec<Intent>, Fault> {
    b.intents_page(O, view, IntentList::All(project), after, epoch, limit)
}

/// A line, for a module that authorizes its own row.
pub fn line<B: WorkStore>(b: &B, view: &B::View<'_>, id: &LineId) -> Result<Option<Line>, Fault> {
    b.line(O, view, id)
}

/// Which of `lines` are here, for a merge request's showing.
pub fn lines_here<B: WorkStore>(b: &B, view: &B::View<'_>, lines: &[LineId]) -> Result<Vec<LineId>, Fault> {
    b.lines_here(O, view, lines)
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

/// A page of a line's implementation tasks by number, then id, after `at`, for a module
/// that authorizes its own row.
pub fn implementations<B: WorkStore>(b: &B, view: &B::View<'_>, line: &LineId, at: Option<&TaskAt>, limit: u32) -> Result<Page<Task, TaskAt>, Fault> {
    let limit = clamp(limit);
    Ok(Page::cut(b.implementations_page(O, view, line, at.map(|(no, id)| (*no, id)), limit + 1)?, limit, |t| (t.no, t.id.clone())))
}
