//! `agents` (code.md 4.3): the agents' rows, the machine's harnesses, the idle reminders, and
//! the agent runtime behind a trait.
//!
//! It owns `agent`, `machine_harness` and `reminder` (each a machine stream's; data.md 2 and
//! 6.2). Its commands are permissions.md T14-T17 (a worker's start by its teamlead, a stop of
//! a turn, a close, a resume); its reactions X8 (accept one message for an idle agent), X10
//! (recover a manager or teamlead), X11 (complete or fail a launch), X12 (managers), X13
//! (harnesses), X14 (idle reminders), X18 (a sidecar's notices), X24 (remember a manager the
//! user closed) and X25 (spawn a claimed launch), with `agents`' part of X2 (close a stopped
//! team's agents) and of the close's fence (inputs.md 2.4); its read R12, and R3's harness
//! rows.
//!
//! It is built to runtime.md section 12: the user's decision 83, **the queue of an agent is
//! its sidecar's**, and decision 85, **in the daemon one dispatch out, and one queue with one
//! consumer in**.
//!
//! - **A request is a row** (12.1 item 1): a prompt is chat's delivery receipt, accepted in
//!   one unit that checks everything the daemon checks ([`Agents::hand_over`]); a stop is
//!   `inputs`' receipt ([`Others::accept_stop`]); a close is the fence ([`accept_close`]); a
//!   launch is the row `starting` (the claim). Nothing in the daemon checks it again or
//!   carries it out later: the sidecar does.
//! - **One queue, one consumer** (12.1 item 4, [`Consumer`]): every sidecar's `hello` and
//!   notices, a connection's end, a child's exit, "rows changed", a deadline and a sweep's
//!   completion go into the daemon's one queue; the one consumer handles each in units that
//!   read the agent's row and write by runtime.md 12.3's table. "Rows changed" names no
//!   agent: it starts a pass over the rows, which runs `agents`' reactions and, for each
//!   agent, the spawn of a claim (12.1 item 5) and the dispatch: what is owed, read from the
//!   rows, written to that agent's connection alone, a close first. There is no task per
//!   agent. [`Daemon`] is the thread and queue around it; the tests are the queue and call
//!   [`Consumer::handle`] one event at a time.
//! - **No command and no reaction writes what is so**: state, turn, session, model,
//!   version, the launch's error, the quota and a close's outcome are the consumer's alone.
//! - **Liveness has three answers** (12.2): `alive` is the binding the consumer holds; `dead`
//!   and `not known` are what it observes when there is none. "Not known" leads to nothing
//!   that cannot be taken back.
//! - **One generation at a time** (12.4): a new one is claimed only when the present one is
//!   known dead with no close owed, or closed with its close accounted for
//!   ([`Agent::claimable`]); so what is owed (a spawn, a close) is always the present
//!   generation's and is found in its row.
//! - **A pass treats each target on its own** (code.md 2 rule 7): a fault for one is logged
//!   and returned with it, and the others are still done.
//!
//! What it needs of records it does not own it reads through their owners' functions
//! (`work`, `projects`, `access`, the chat crate), and the facts of modules not built yet
//! through [`Others`]: whether project state is current (`sync`), whether an agent waits on
//! the user (`work`'s gates and `inputs`' approvals), and `inputs`' requests and receipts.
//!
//! For `inputs` (its slice comes next): [`accept_close`] (the fence, in the accepting unit)
//! and [`close_outcome`] (what a close's receipt is confirmed with); [`Others::owed`],
//! [`Others::accept_stop`] and [`Others::evidence`], which `inputs` answers: its stops and
//! answers in progress are owed to the sidecar, and the outcomes and turns' ends are its
//! evidence; [`Agents::dispatch_sweep`] for the user's sweep, whose outcome comes to the
//! machine as a [`Swept`].

pub mod runtime;
pub mod sqlite;
#[cfg(feature = "stand-in")]
pub mod stand_in;
mod store;
mod consumer;
mod daemon;

use std::path::Path;
use std::time::{Duration, SystemTime};

pub use consumer::{Consumer, Handled, PASS_AGAIN};
pub use daemon::{Daemon, Queue, SHARE, Timings};
pub use runtime::{ActionId, Asked, ChildId, CloseOutcome, Conn, Done, Ended, Event, Fail, Hello, How, Launch, Live, Notice, Observed, Process, ProcessOutcome, Publish, RecordRead, Recorded, Request, Runtime, SweepTarget, Swept, Unwritten};
pub use store::{Agent, AgentState, AgentsChanged, By, Harness, Quota, Reminder};

use store::{Own, Port};
use workriver_chat::{Accept, Chat, ChatStore, DeliveryKey, Inputs, Taken, Target as To};
use workriver_unit::{Backend, Fault, FaultKind, Side};

use crate::access::chat::{self as access_chat, Channel, Place, PlaceFacts, Recipient, Scope};
use crate::access::{self, AccessStore, Action, AgentRef, AgentRow, BlindTask, Caller, End, Error, Principal, Role, Target, authorize};
use crate::ids::{AgentId, Fresh, IntentId, MachineId, ProjectId};
use crate::projects::{self, Here, MachineState, Model, ProjectState, ProjectsStore};
use crate::work::{self, AgentFacts, Fence, Life, Task as WorkTask, TeamState, WorkStore};
/// `agents`' storage port, as a bound: every backend that implements the port, inside
/// `agents`, has it. Its methods are not reachable through it (code.md 4.5 item 2): each
/// takes a witness whose constructor is visible only inside `agents`.
///
/// ```compile_fail,E0277
/// // A generic caller holding the bound cannot make the witness a port method takes.
/// fn around<B: workriver::agents::AgentsStore>(b: &B) {
///     b.watch(Default::default(), Box::new(|_| {}));
/// }
/// ```
///
/// ```compile_fail
/// // Nor can code outside implement the port: the trait with its methods has no name there.
/// struct Elsewhere;
/// impl workriver::agents::store::Port for Elsewhere {}
/// ```
pub trait AgentsStore: Port {}

impl<B: Port> AgentsStore for B {}

/// The witness every port call carries.
const O: Own = Own(());

/// The most rows one list returns.
pub const MOST_PER_PAGE: u32 = 200;

/// The idle reminders' thresholds (runtime.md 6; two-way).
pub const FIRST_REMINDER: Duration = Duration::from_secs(10 * 60);
pub const SECOND_REMINDER: Duration = Duration::from_secs(30 * 60);

/// How long the consumer waits before it observes again a generation it found "not known"
/// (runtime.md 12.2; two-way: N2 sets it).
pub const OBSERVE_AGAIN: Duration = Duration::from_secs(30);

/// What `agents` needs of modules not built yet, in the operation's view or unit.
pub trait Others<B: Backend>: Send + Sync {
    /// `sync`: project state is current (inputs.md 1.6).
    fn current(&self, view: &B::View<'_>) -> Result<bool, Fault>;
    /// `work` and `inputs`: the agent waits on the user: a gate of its task is waiting, or
    /// an approval of it is pending (runtime.md 6).
    fn waits_on_user(&self, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault>;
    /// `inputs`: the stops and answers owed to that generation of the agent, each with its
    /// action id: its receipts in progress (runtime.md 12.1 item 1).
    fn owed(&self, view: &B::View<'_>, agent: &AgentId, generation: u32) -> Result<Vec<Request>, Fault>;
    /// `inputs`: a teamlead's stop of that turn (T15, X23), its `order_receipt` with origin
    /// `local`, `accepted`, written in the command's unit; returns its action id.
    fn accept_stop(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, turn: u32) -> Result<ActionId, Fault>;
    /// `inputs`: a sidecar's notice that is evidence for its receipts (X7): an outcome of an
    /// action that is not a delivery, and every turn's end; in the unit that applies it.
    fn evidence(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, notice: &Notice) -> Result<(), Fault>;
}

/// `agents` over one backend, with what `node` gives it.
pub struct Agents<'a, B: ChatStore> {
    pub b: &'a B,
    pub here: &'a Here<B>,
    /// workriver's data directory: where agents work (runtime.md 7).
    pub data: &'a Path,
    pub runtime: &'a dyn Runtime,
    pub chat: &'a Chat<B>,
    pub others: &'a dyn Others<B>,
}

impl<B: ChatStore> Clone for Agents<'_, B> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<B: ChatStore> Copy for Agents<'_, B> {}


fn found<T>(what: &str, id: &impl std::fmt::Display, t: Option<T>) -> Result<T, Error> {
    t.ok_or_else(|| Error::Missing(format!("{what} {id}")))
}

fn nonempty(what: &str, s: &str) -> Result<(), Error> {
    if s.trim().is_empty() { Err(Error::Invalid(format!("{what} is empty"))) } else { Ok(()) }
}

fn broken(why: String) -> Error {
    Error::Fault(Fault::new(FaultKind::Broken, why))
}

/// The number after `n`: a counter at its end is damage, never a panic.
fn after(n: u32, what: &str) -> Result<u32, Error> {
    n.checked_add(1).ok_or_else(|| broken(format!("{what} is at its end")))
}

/// One pass's outcome for each of its targets: what it came to, or the fault or refusal that
/// leaves that one for the next run (code.md 2 rule 7).
pub type Each<K, T> = Vec<(K, Result<T, Error>)>;

/// Logs what failed for one target of a pass and hands it back with the others.
fn each<K: std::fmt::Display, T>(pass: &str, key: K, r: Result<T, Error>) -> (K, Result<T, Error>) {
    if let Err(e) = &r {
        tracing::warn!(pass, target = %key, error = %e, "left for the next run");
    }
    (key, r)
}

/// An agent as a target names it.
pub fn reference(a: &Agent) -> AgentRef {
    AgentRef { id: a.id.clone(), role: a.role, project: a.project.clone(), intent: a.intent.clone(), generation: a.generation, machine: a.machine.clone() }
}

/// An agent as `work` needs to know it: its state, the close accepted for its present
/// generation (by whom, at which try) and whether that close is accounted for
/// (runtime.md 12.4).
pub fn work_facts(a: &Agent) -> AgentFacts {
    let life = match a.state {
        AgentState::Starting => Life::Starting,
        AgentState::Idle | AgentState::Working | AgentState::Blocked | AgentState::WaitingQuota => Life::Running,
        AgentState::Stopped => Life::Stopped,
        AgentState::Lost => Life::Lost,
        AgentState::Closed => Life::Closed,
    };
    let fence = a.fenced().then(|| Fence { by_human: a.closed_by == Some(By::Human), at_try: a.closed_try, accounted: a.close_outcome.is_some() });
    AgentFacts { agent: reference(a), life, fence, asked: Model { harness: a.harness.clone(), model: a.model.clone() }, runs_model: a.runs_model.clone() }
}

#[allow(clippy::too_many_arguments)]
fn new_agent(id: AgentId, machine: &MachineId, project: &ProjectId, intent: Option<&IntentId>, role: Role, name: &str, m: &Model, dir: String, started_by: By) -> Agent {
    Agent {
        id,
        machine: machine.clone(),
        project: project.clone(),
        intent: intent.cloned(),
        role,
        name: name.to_string(),
        harness: m.harness.clone(),
        model: m.model.clone(),
        dir,
        runs_model: None,
        runs_version: None,
        session: None,
        generation: 1,
        turn: 0,
        state: AgentState::Starting,
        state_since: SystemTime::now(),
        quota_until: None,
        started_by,
        closed_by: None,
        closed_generation: None,
        closed_try: None,
        close_outcome: None,
        start_error: None,
        launch_try: None,
    }
}

/// Claims a new generation of `a` in the caller's unit (runtime.md 12.4): only when the
/// present one is known dead with no close owed, or closed with its close accounted for; the
/// row `starting` at turn 0, what the earlier generation's harness said emptied, its session
/// kept for the resume, and the earlier generations' tokens ended. The spawn is X25's.
fn new_generation<B: AgentsStore + AccessStore>(b: &B, unit: &mut B::Unit<'_>, mut a: Agent) -> Result<Agent, Error> {
    if !a.claimable() {
        return Err(Error::Fault(Fault::new(FaultKind::Refused, format!("agent {} generation {} may still run: no new generation beside it", a.id, a.generation))));
    }
    a.generation = after(a.generation, "the agent's generation")?;
    a.turn = 0;
    a.state = AgentState::Starting;
    a.state_since = SystemTime::now();
    a.start_error = None;
    a.runs_model = None;
    a.runs_version = None;
    a.quota_until = None;
    b.update_agent(O, unit, &a)?;
    access::end(b, unit, &a.id, End::NewGeneration(a.generation))?;
    Ok(a)
}

/// The start counter a close records: its intent's, or its project's for a manager.
fn start_try<B: WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, a: &Agent) -> Result<Option<i64>, Error> {
    Ok(match &a.intent {
        Some(i) => work::intent(b, view, i)?.map(|i| i.start_try),
        None => projects::project(b, view, &a.project)?.map(|p| p.start_try),
    })
}

/// The fence (inputs.md 2.4), in the caller's unit: who closed it, which generation, the
/// start counter then, the outcome emptied. It writes what is asked and nothing of what is
/// so (runtime.md 12.1 item 4): the row's state is the consumer's, and the tokens end when the
/// close is accounted for.
fn fence<B: AgentsStore + WorkStore + ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, mut a: Agent, by: By) -> Result<Agent, Error> {
    a.closed_try = start_try(b, B::view(unit), &a)?;
    a.closed_by = Some(by);
    a.closed_generation = Some(a.generation);
    a.close_outcome = None;
    b.update_agent(O, unit, &a)?;
    Ok(a)
}

// --- facts for other modules, in their own unit or view ---

/// An agent's row, for a module that authorizes its own row.
pub fn agent<B: AgentsStore>(b: &B, view: &B::View<'_>, id: &AgentId) -> Result<Option<Agent>, Fault> {
    b.agent(O, view, id)
}

/// `work`'s `Others::agent`: the agent's row as `work` needs it, if it is here.
pub fn facts<B: AgentsStore>(b: &B, view: &B::View<'_>, id: &AgentId) -> Result<Option<AgentFacts>, Fault> {
    Ok(b.agent(O, view, id)?.as_ref().map(work_facts))
}

/// `work`'s `Others::agents_of`: every agent of an intent whose row is here.
pub fn facts_of<B: AgentsStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<Vec<AgentFacts>, Fault> {
    Ok(b.agents_of(O, view, intent)?.iter().map(work_facts).collect())
}

/// `work`'s `Others::claim_teamlead` (X1): the launch's claim of an intent's teamlead, in
/// the caller's unit, opened for this machine `me`: a new row `starting`, or a new
/// generation of `agent`, only when it may be claimed (runtime.md 12.4). Spawns nothing: X25
/// finds the claim. Returns its id.
#[allow(clippy::too_many_arguments)]
pub fn claim_teamlead<B: AgentsStore + AccessStore>(b: &B, unit: &mut B::Unit<'_>, me: &MachineId, data: &Path, project: &ProjectId, intent: &IntentId, lead: &Model, agent: Option<&AgentId>) -> Result<AgentId, Fault> {
    let claimed = match agent.map(|a| b.agent(O, B::view(unit), a)).transpose()?.flatten() {
        Some(mut a) => {
            a.harness = lead.harness.clone();
            a.model = lead.model.clone();
            new_generation(b, unit, a).map_err(fault_of)?
        }
        None => {
            let dir = projects::project_dir(data, project).display().to_string();
            let a = new_agent(AgentId::new(), me, project, Some(intent), Role::Teamlead, "teamlead", lead, dir, By::Workriver);
            b.insert_agent(O, unit, &a)?;
            a
        }
    };
    Ok(claimed.id)
}

/// An `Error` where the caller's signature has only a `Fault`.
fn fault_of(e: Error) -> Fault {
    match e {
        Error::Fault(f) => f,
        other => Fault::new(FaultKind::Refused, other.to_string()),
    }
}

/// What a close is confirmed with (inputs.md 2.4): the outcome of the close of `generation`,
/// once it is accounted for, also after a later generation was claimed (the row keeps the last
/// close's record until the next close); none while it is not, or when that generation was not
/// the last closed.
pub fn close_outcome<B: AgentsStore>(b: &B, view: &B::View<'_>, agent: &AgentId, generation: u32) -> Result<Option<String>, Fault> {
    Ok(b.agent(O, view, agent)?.filter(|a| a.closed_generation == Some(generation)).and_then(|a| a.close_outcome))
}

/// What an accepted close found (inputs.md 2.4's table, for `close`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseAccepted {
    /// The fence is down for that generation (or was, and the user's close took it over).
    /// For a manager the user closed, X24 follows from the row ([`Agents::remember_manager_closes`]).
    Fenced,
    /// It was already closed, its close accounted for.
    AlreadyClosed,
    /// No such agent on this machine: `no_target`.
    NoTarget,
    /// It has moved to a newer generation: `agent_restarted`. Nothing changed.
    Restarted,
}

/// The agent's part of a close's acceptance, in the accepting unit (opened for this machine
/// `me`): the agent exists here and is that generation, or is already closed; then the
/// fence. A close of a row `starting` is accepted as any other (the user's decision 86): it is
/// first in the `owed` its sidecar's `hello` gets, which then starts no harness; a claim not
/// yet spawned is not spawned and is accounted for with nothing run; one whose sidecar never
/// says `hello` is closed when its generation is known dead.
/// The user's close takes over a fence that is not yet accounted for, and records the counter
/// as it stands now, so a later close of the user's is never lost behind an earlier one
/// (runtime.md 12.4); another's close on a fence changes nothing. `inputs` calls it for the
/// user's close (W29, X5) and `agents` for the teamlead's (T16).
pub fn accept_close<B: AgentsStore + WorkStore + ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, me: &MachineId, agent: &AgentId, generation: u32, by: By) -> Result<CloseAccepted, Error> {
    let Some(mut a) = b.agent(O, B::view(unit), agent)?.filter(|a| &a.machine == me) else { return Ok(CloseAccepted::NoTarget) };
    if generation < a.generation {
        return Ok(CloseAccepted::Restarted);
    }
    if generation > a.generation {
        return Ok(CloseAccepted::NoTarget);
    }
    if a.state == AgentState::Closed && a.close_outcome.is_some() {
        return Ok(CloseAccepted::AlreadyClosed);
    }
    if a.fenced() {
        if by == By::Human {
            a.closed_by = Some(By::Human);
            a.closed_try = start_try(b, B::view(unit), &a)?;
            b.update_agent(O, unit, &a)?;
        }
        return Ok(CloseAccepted::Fenced);
    }
    fence(b, unit, a, by)?;
    Ok(CloseAccepted::Fenced)
}

/// `access`' facts of an agent's binding, from `agents`' rows (and `work`'s blind review and
/// `projects`' machines): `node` hands it to every caller. An agent is closed for its tokens
/// once its close is accounted for (permissions.md 7.1): a fenced row's sidecar may still bind
/// and report the close.
pub struct AccessFacts<'a, B> {
    pub b: &'a B,
}

impl<B: AgentsStore + WorkStore + ProjectsStore> access::Facts<B> for AccessFacts<'_, B> {
    fn agent(&self, view: &B::View<'_>, id: &AgentId) -> Result<Option<AgentRow>, Fault> {
        Ok(self.b.agent(O, view, id)?.map(|a| AgentRow { agent: reference(&a), closed: a.state == AgentState::Closed && a.close_outcome.is_some() }))
    }

    fn blind(&self, view: &B::View<'_>, agent: &AgentId) -> Result<Option<BlindTask>, Fault> {
        work::blind_task(self.b, view, agent)
    }

    fn registered(&self, view: &B::View<'_>, machine: &MachineId) -> Result<bool, Fault> {
        Ok(projects::machine(self.b, view, machine)?.is_some_and(|m| m.state == MachineState::Active))
    }
}

// --- harnesses (X13; R3's harness rows) ---

/// A harness the daemon found on this machine at its start (real detection is N2's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detected {
    pub harness: String,
    pub path: String,
    pub version: Option<String>,
    /// JSON: the models it offers, when it says.
    pub models: Option<String>,
}

/// X13, as workriver itself: writes this machine's harness rows from what was detected. A
/// harness known before and not found now is written as not installed. The quota and the
/// behaviour test's columns stay, as read in this unit.
pub fn record_harnesses<B: AgentsStore>(b: &B, me: &MachineId, detected: &[Detected]) -> Result<(), Error> {
    let now = SystemTime::now();
    b.write(&Side::Machine(me.clone()), |unit| {
        authorize(&Principal::workriver(), Action::DetectHarnesses, &Target::none())?;
        let known = b.harnesses(O, B::view(unit), me)?;
        for d in detected {
            nonempty("a harness's name", &d.harness)?;
            let h = match known.iter().find(|h| h.harness == d.harness) {
                Some(h) => Harness { path: Some(d.path.clone()), version: d.version.clone(), models: d.models.clone(), seen_at: now, ..h.clone() },
                None => Harness {
                    machine: me.clone(),
                    harness: d.harness.clone(),
                    path: Some(d.path.clone()),
                    version: d.version.clone(),
                    models: d.models.clone(),
                    seen_at: now,
                    passed_version: None,
                    check_result: None,
                    check_summary: None,
                    checked_at: None,
                    quota: Quota::Ok,
                    quota_until: None,
                    quota_seen_at: None,
                },
            };
            b.put_harness(O, unit, &h)?;
        }
        for h in known.into_iter().filter(|h| h.installed() && !detected.iter().any(|d| d.harness == h.harness)) {
            b.put_harness(O, unit, &Harness { path: None, version: None, seen_at: now, ..h })?;
        }
        Ok(())
    })
}

/// R3, the harness rows of `machine`: the user; a manager, teamlead or worker (a blind
/// worker is refused).
pub fn harnesses<B: AgentsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, machine: &MachineId) -> Result<Vec<Harness>, Error> {
    authorize(&c.principal(view)?, Action::ReadMachines, &Target::none())?;
    Ok(b.harnesses(O, view, machine)?)
}

// --- reads (R12) ---

fn clamp(limit: u32) -> u32 {
    limit.clamp(1, MOST_PER_PAGE)
}

/// R12 an agent's state (`agent status`): the user; a manager in its project; a teamlead or
/// worker in its intent.
pub fn show_agent<B: AgentsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &AgentId) -> Result<Agent, Error> {
    let p = c.principal(view)?;
    let a = found("agent", id, b.agent(O, view, id)?)?;
    authorize(&p, Action::ReadAgent, &Target::agent(reference(&a)))?;
    Ok(a)
}

/// R12 `agent list`: a page of a project's agents (`intent` none) or an intent's, in the
/// order they were made, those after `after`.
pub fn list_agents<B: AgentsStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId, intent: Option<&IntentId>, after: Option<&AgentId>, limit: u32) -> Result<Vec<Agent>, Error> {
    let p = c.principal(view)?;
    let target = match intent {
        Some(i) => {
            let at = found("intent", i, work::intent(b, view, i)?)?;
            if &at.project != project {
                return Err(Error::Invalid(format!("intent {i} is of another project")));
            }
            Target::intent(project, i)
        }
        None => Target::project(project),
    };
    authorize(&p, Action::ReadAgent, &target)?;
    Ok(b.page(O, view, project, intent, after, clamp(limit))?)
}

/// Calls `f` after every committed change to `agents`' records, outside the unit: `node`
/// connects the reactions and the page service once.
pub fn watch<B: AgentsStore>(b: &B, f: Box<dyn Fn(AgentsChanged) + Send + Sync>) {
    b.watch(O, f)
}

/// Connects to `wake` (the daemon's [`Daemon::changed`]) the commit notice of every owner
/// whose records an `agents` reaction or the dispatch reads (runtime.md 12.1 item 4, "rows
/// changed"; code.md 2): `agents`' own, chat's messages and deliveries (waiting messages,
/// order rows, receipts), `work`'s (teams, tasks) and `projects`' (managers, approvals,
/// serving). `node` calls it once when it assembles; `inputs`' notice joins it when `inputs`
/// has its port (its orders are read through [`Others`]).
pub fn wake_on_commits<B>(b: &B, wake: std::sync::Arc<dyn Fn() + Send + Sync>)
where
    B: AgentsStore + WorkStore + ProjectsStore + ChatStore,
{
    let w = std::sync::Arc::clone(&wake);
    watch(b, Box::new(move |_| w()));
    let w = std::sync::Arc::clone(&wake);
    workriver_chat::watch(b, Box::new(move |c| if c.messages || c.deliveries { w() }));
    let w = std::sync::Arc::clone(&wake);
    work::watch(b, Box::new(move |_| w()));
    ProjectsStore::watch(b, Box::new(move |_| wake()));
}


// --- what the commands and reactions answer ---

/// What `agent start` makes (T14). The model is passed to the harness as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewWorker {
    pub name: String,
    pub harness: String,
    pub model: Option<String>,
    /// Where it works; the project's place on this machine when none.
    pub dir: Option<String>,
}

/// What a teamlead's stop came to at acceptance (T15; runtime.md 12.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopping {
    /// A generation the row has left, one known dead, or one whose close is accounted for:
    /// `confirmed`, `already_ended`, and nothing is owed.
    AlreadyEnded,
    /// Its receipt is written `accepted` with this action id; the sidecar says whether that
    /// turn ran.
    Accepted(ActionId),
}

/// What one acceptance of X8 came to. A hint only: the receipt says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handed {
    /// Nothing waits, or the agent is not idle, or a delivery to it is in progress.
    Nothing,
    /// The side would not take it up: `not_accepted` with chat's code.
    Refused,
    /// Accepted for the agent's present generation: owed to its sidecar.
    Accepted(DeliveryKey),
}

/// A sidecar's frame on its connection, as the entry reads it (runtime.md 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame {
    Hello(Hello),
    Notice(Notice),
}

/// An input waiting in X8's ordered pass: its `ord`, the agent of this machine it is for,
/// and its delivery's key, which the pass takes up exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub ord: workriver_chat::Ord,
    pub agent: AgentId,
    pub key: DeliveryKey,
}

/// What one step of X8's walk did: the acceptances in the order they committed, where the
/// walk goes on when inputs remain, and each acceptance that failed (`agent: why`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Walked {
    pub accepted: Vec<(AgentId, DeliveryKey)>,
    pub next: Option<workriver_chat::Ord>,
    pub failures: Vec<String>,
}

impl Walked {
    fn took(&mut self, agent: AgentId, r: Result<Handed, Error>) {
        match r {
            Ok(Handed::Accepted(key)) => self.accepted.push((agent, key)),
            Ok(_) => {}
            Err(e) => self.failures.push(format!("{agent}: {e}")),
        }
    }
}

/// One reminder sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    /// The task for a task's reminder, the agent for the others.
    pub subject: String,
    pub agent: AgentId,
    pub kind: &'static str,
    pub stage: u32,
}

/// What a run of X14 did, and when it is to run again: the deadline of the earliest reminder
/// not due yet (a timer that something owns, not a poll).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reminding {
    pub sent: Vec<Sent>,
    pub next: Option<SystemTime>,
}

/// A reminder runtime.md 6's table gives for an idle agent now.
struct Due {
    subject: String,
    kind: &'static str,
    stage: u32,
    wait: Duration,
    place: Place,
    to: Recipient,
}

impl<B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore> Agents<'_, B> {
    fn me(&self) -> &MachineId {
        &self.here.me
    }

    fn mine(&self) -> Side {
        Side::Machine(self.me().clone())
    }

    fn row(&self, view: &B::View<'_>, id: &AgentId) -> Result<Agent, Error> {
        found("agent", id, self.b.agent(O, view, id)?)
    }

    fn team_stopped(&self, view: &B::View<'_>, a: &Agent) -> Result<bool, Error> {
        Ok(match &a.intent {
            Some(i) => work::team(self.b, view, i, self.me())?.is_some_and(|t| t.state == TeamState::Stopped),
            None => false,
        })
    }

    // --- T14-T17 ---

    /// T14 `agent start NAME --harness H [--model M] [--dir D]`: the teamlead, in its intent;
    /// the team working; the harness installed on this machine (else refused with the list of
    /// what is); the name free in the intent. The model is passed to the harness as it is.
    /// Writes the worker's row `starting`, the launch's claim; X25 spawns it. Assigns no task.
    pub fn start_worker(&self, c: &Caller<'_, B>, intent: &IntentId, new: &NewWorker) -> Result<AgentId, Error> {
        let me = self.me();
        self.b.write(&self.mine(), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let i = found("intent", intent, work::intent(self.b, view, intent)?)?;
            let row = authorize(&p, Action::AgentStartWorker, &Target::intent(&i.project, intent))?;
            work::require_on_machine(&p, me, row)?;
            work::require_working(self.b, view, me, row, intent)?;
            nonempty("the name", &new.name)?;
            nonempty("the harness", &new.harness)?;
            let installed: Vec<String> = self.b.harnesses(O, view, me)?.into_iter().filter(Harness::installed).map(|h| h.harness).collect();
            if !installed.contains(&new.harness) {
                let list = if installed.is_empty() { "none".to_string() } else { installed.join(", ") };
                return Err(Error::Invalid(format!("{row}: harness {} is not installed on this machine; installed: {list}", new.harness)));
            }
            if self.b.named(O, view, &i.project, Some(intent), &new.name)?.is_some() {
                return Err(Error::Invalid(format!("{row}: the name {} is taken in intent {intent}", new.name)));
            }
            let by = p.agent_id().cloned().ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            let dir = new.dir.clone().unwrap_or_else(|| projects::project_dir(self.data, &i.project).display().to_string());
            let model = Model { harness: new.harness.clone(), model: new.model.clone() };
            let a = new_agent(AgentId::new(), me, &i.project, Some(intent), Role::Worker, &new.name, &model, dir, By::Agent(by));
            self.b.insert_agent(O, unit, &a)?;
            Ok(a.id)
        })
    }

    /// T17 `agent resume`: the teamlead, a worker of its intent; the team working; the agent
    /// `stopped` (known dead, never `lost`) and no close accepted for it. A new generation
    /// `starting`, resuming its session; the earlier generation's tokens end. Returns the new
    /// generation.
    pub fn resume(&self, c: &Caller<'_, B>, id: &AgentId) -> Result<u32, Error> {
        let me = self.me();
        self.b.write(&self.mine(), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let a = self.row(view, id)?;
            let row = authorize(&p, Action::AgentResume, &Target::agent(reference(&a)))?;
            work::require_on_machine(&p, me, row)?;
            if &a.machine != me {
                return Err(Error::Invalid(format!("{row}: agent {id} is not on this machine")));
            }
            let intent = a.intent.clone().ok_or_else(|| broken(format!("worker {id} has no intent")))?;
            work::require_working(self.b, view, me, row, &intent)?;
            if a.state == AgentState::Closed || a.fenced() {
                return Err(Error::Invalid(format!("{row}: agent {id} is closed")));
            }
            if a.state != AgentState::Stopped {
                return Err(Error::Invalid(format!("{row}: agent {id} is {:?}, not stopped", a.state)));
            }
            Ok(new_generation(self.b, unit, a)?.generation)
        })
    }


    /// T15 `agent stop --generation G --turn N`: the teamlead, a worker of its intent; no team
    /// state. In one unit (runtime.md 12.6): a generation the row has left, one known dead, or
    /// one whose close is accounted for answers `already_ended` and nothing is owed; else
    /// `inputs`' receipt is written `accepted` with the exact target, and the command answers
    /// from it at once. Whether that turn runs is the sidecar's to say.
    pub fn stop_turn(&self, c: &Caller<'_, B>, id: &AgentId, generation: u32, turn: u32) -> Result<Stopping, Error> {
        let me = self.me();
        self.b.write(&self.mine(), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let a = self.row(view, id)?;
            let row = authorize(&p, Action::AgentStop, &Target::agent(reference(&a)))?;
            work::require_on_machine(&p, me, row)?;
            if &a.machine != me {
                return Err(Error::Invalid(format!("{row}: agent {id} is not on this machine")));
            }
            if a.generation != generation || a.state == AgentState::Stopped || a.accounted() {
                return Ok(Stopping::AlreadyEnded);
            }
            Ok(Stopping::Accepted(self.others.accept_stop(unit, id, generation, turn)?))
        })
    }

    /// T16 `agent close --generation G`: the teamlead, a worker of its intent; that
    /// generation, or already closed (an older one is refused: the teamlead never saw the
    /// newer); also while it is `starting` (the user's decision 86). Writes the fence: the close is owed to the agent's sidecar from then on.
    /// OPEN: the teamlead's own receipt (X23, written in this unit: runtime.md 12.6) is
    /// `inputs`' table.
    pub fn close(&self, c: &Caller<'_, B>, id: &AgentId, generation: u32) -> Result<CloseAccepted, Error> {
        let me = self.me();
        self.b.write(&self.mine(), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let a = self.row(view, id)?;
            let row = authorize(&p, Action::AgentClose, &Target::agent(reference(&a)))?;
            work::require_on_machine(&p, me, row)?;
            let by = p.agent_id().cloned().ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            match accept_close(self.b, unit, me, id, generation, By::Agent(by))? {
                CloseAccepted::Restarted => Err(Error::Invalid(format!("{row}: agent {id} has moved to generation {}; look at it as it is now", a.generation))),
                CloseAccepted::NoTarget => Err(Error::Invalid(format!("{row}: agent {id} has no generation {generation} on this machine"))),
                done => Ok(done),
            }
        })
    }

    /// X6 for a sweep: the processes named, each checked again at the signal by the runtime.
    /// The user's alone (W30); its acceptance and receipt are `inputs`', and its outcome comes
    /// to the machine as a [`Swept`]. An empty list is refused: there is no "all".
    pub fn dispatch_sweep(&self, action: &ActionId, processes: &[Process]) -> Result<(), Error> {
        if processes.is_empty() {
            return Err(Error::Invalid("a sweep names its processes; there is no \"all\"".into()));
        }
        self.runtime.sweep(action, &SweepTarget::Processes(processes.to_vec()));
        Ok(())
    }

    // --- closes and managers ---

    /// `agents`' part of X2's second target: each agent `work` named of a `stopped` team gets
    /// the fence, closed by workriver. Run again, it fences none twice.
    pub fn close_for_stopped(&self, ids: &[AgentId]) -> Result<Each<AgentId, bool>, Error> {
        let p = Principal::workriver();
        let one = |id: &AgentId| {
            self.b.write(&self.mine(), |unit| {
                let view = B::view(unit);
                let a = self.row(view, id)?;
                authorize(&p, Action::StopTeam, &Target::agent(reference(&a)))?;
                if a.state == AgentState::Closed || a.fenced() || &a.machine != self.me() || !self.team_stopped(view, &a)? {
                    return Ok(false);
                }
                fence(self.b, unit, a, By::Workriver)?;
                Ok::<_, Error>(true)
            })
        };
        Ok(ids.iter().map(|id| each("close a stopped team's agent", id.clone(), one(id))).collect())
    }

    // --- X10, X12, X24 ---

    /// X10: recovers each manager or teamlead of this machine whose process died (`stopped`,
    /// never `lost`) and for which no close is accepted: a new generation, to be spawned by
    /// X25. A teamlead only while its team is `working` and its last start did not fail (that
    /// one is left to `intent start-again`); a manager only while its project is open, this
    /// machine serves the page, and its last launch did not fail (that one waits for `project
    /// start-again`: X12). A worker is not recovered: its teamlead decides.
    pub fn recover(&self) -> Result<Each<AgentId, bool>, Error> {
        let dead = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &[AgentState::Stopped])?))?;
        let one = |id: &AgentId| {
            self.b.write(&self.mine(), |unit| {
                let view = B::view(unit);
                let a = self.row(view, id)?;
                authorize(&Principal::workriver(), Action::RecoverAgent, &Target::agent(reference(&a)))?;
                if a.state != AgentState::Stopped || !a.claimable() || a.fenced() || a.start_error.is_some() {
                    return Ok(false);
                }
                let launch_try = match (&a.role, &a.intent) {
                    (Role::Teamlead, Some(i)) => match work::team(self.b, view, i, self.me())? {
                        Some(t) if t.state == TeamState::Working && t.fail_reason.is_none() => None,
                        _ => return Ok(false),
                    },
                    (Role::Manager, None) => match projects::project(self.b, view, &a.project)? {
                        Some(pr) if projects::serving(self.b, view, self.here)? && projects::manager_wanted(&pr) => Some(pr.start_try),
                        _ => return Ok(false),
                    },
                    _ => return Ok(false),
                };
                let mut claimed = new_generation(self.b, unit, a)?;
                if launch_try.is_some() {
                    claimed.launch_try = launch_try;
                    self.b.update_agent(O, unit, &claimed)?;
                }
                self.tell(unit, &claimed, &format!("Agent {} ({}) stopped and is being started again (generation {}).", claimed.name, claimed.id, claimed.generation))?;
                Ok::<_, Error>(true)
            })
        };
        Ok(dead.into_iter().filter(|a| a.role != Role::Worker).map(|a| each("recover", a.id.clone(), one(&a.id))).collect())
    }

    /// X12, the start: on the page machine while it serves, each open project's manager is
    /// claimed unless the user closed it and has not started it again (`manager_closed_try`
    /// not below `start_try`, and its own row's `closed_try` likewise): a new manager row, or
    /// a new generation of a closed one once its close is accounted for, or of one whose
    /// launch failed once `project start-again` raised the try past that launch's. One that
    /// runs, starts, is lost, owes a close or died is left to itself and to X10.
    pub fn start_managers(&self) -> Result<Each<ProjectId, Option<AgentId>>, Error> {
        let p = Principal::workriver();
        let me = self.me();
        let open = self.b.read(|view| Ok::<_, Error>(projects::open_projects_here(self.b, view)?))?;
        let one = |project: &ProjectId| {
            self.b.write(&self.mine(), |unit| -> Result<Option<AgentId>, Error> {
                let view = B::view(unit);
                authorize(&p, Action::StartStopManagers, &Target::project(project))?;
                let Some(pr) = projects::project(self.b, view, project)? else { return Ok(None) };
                if !projects::serving(self.b, view, self.here)? || pr.state != ProjectState::Open || !projects::manager_wanted(&pr) {
                    return Ok(None);
                }
                let again = |m: Agent, unit: &mut B::Unit<'_>| -> Result<Option<AgentId>, Error> {
                    let m = Agent { harness: pr.manager.harness.clone(), model: pr.manager.model.clone(), ..m };
                    let mut claimed = new_generation(self.b, unit, m)?;
                    claimed.launch_try = Some(pr.start_try);
                    self.b.update_agent(O, unit, &claimed)?;
                    Ok(Some(claimed.id))
                };
                match self.b.manager(O, view, &pr.id, me)? {
                    None => {
                        let dir = projects::manager_dir(self.data, &pr.id).display().to_string();
                        let a = Agent { launch_try: Some(pr.start_try), ..new_agent(AgentId::new(), me, &pr.id, None, Role::Manager, "manager", &pr.manager, dir, By::Workriver) };
                        self.b.insert_agent(O, unit, &a)?;
                        Ok(Some(a.id))
                    }
                    Some(m) if m.state == AgentState::Closed && m.accounted() => {
                        if m.closed_by == Some(By::Human) && m.closed_try.is_some_and(|t| t >= pr.start_try) {
                            return Ok(None);
                        }
                        again(m, unit)
                    }
                    Some(m) if m.state == AgentState::Stopped && !m.fenced() && m.start_error.is_some() && m.launch_try.is_none_or(|t| t < pr.start_try) => again(m, unit),
                    Some(_) => Ok(None),
                }
            })
        };
        Ok(open.into_iter().map(|pr| each("start a manager", pr.id.clone(), one(&pr.id))).collect())
    }

    /// X12, the stop: the managers of this machine are closed by workriver: all of them when
    /// the page service stops (`all`), else those of a project that is no longer open. Writes
    /// the fence: each close is owed to its sidecar from then on.
    pub fn stop_managers(&self, all: bool) -> Result<Each<AgentId, bool>, Error> {
        let p = Principal::workriver();
        let live = self.b.read(|view| Ok::<_, Error>(self.b.managers(O, view, self.me())?.into_iter().filter(|a| a.state != AgentState::Closed && !a.fenced()).collect::<Vec<_>>()))?;
        let one = |id: &AgentId| {
            self.b.write(&self.mine(), |unit| {
                let view = B::view(unit);
                let a = self.row(view, id)?;
                authorize(&p, Action::StartStopManagers, &Target::agent(reference(&a)))?;
                let open = projects::project(self.b, view, &a.project)?.is_some_and(|pr| pr.state == ProjectState::Open);
                if a.fenced() || a.state == AgentState::Closed || (!all && open) {
                    return Ok(false);
                }
                fence(self.b, unit, a, By::Workriver)?;
                Ok::<_, Error>(true)
            })
        };
        Ok(live.into_iter().map(|m| each("stop a manager", m.id.clone(), one(&m.id))).collect())
    }

    /// X24: for each manager of this machine closed by the user (the fence of its present
    /// generation) whose `closed_try` is above the project's `manager_closed_try`, the project
    /// remembers it, read from the row, also at the daemon's start; on the page machine while
    /// it serves.
    pub fn remember_manager_closes(&self) -> Result<Each<ProjectId, ()>, Error> {
        let closed = self.b.read(|view| {
            if !projects::serving(self.b, view, self.here)? {
                return Ok::<_, Error>(Vec::new());
            }
            let mut out = Vec::new();
            for a in self.b.managers(O, view, self.me())? {
                if a.fenced()
                    && a.closed_by == Some(By::Human)
                    && let Some(t) = a.closed_try
                    && projects::project(self.b, view, &a.project)?.is_some_and(|pr| pr.manager_closed_try.is_none_or(|m| m < t))
                {
                    out.push((a.project.clone(), t));
                }
            }
            Ok(out)
        })?;
        let workriver = Caller::workriver();
        Ok(closed.into_iter().map(|(project, at)| each("remember a manager's close", project.clone(), projects::remember_manager_closed(self.b, self.here, &workriver, &project, at))).collect())
    }

    // --- the entry's part (X18) ---

    /// What the entry does with a sidecar's frame on `conn` (runtime.md 12.1 item 4): it
    /// authenticates it, the sidecar's token bound to its agent and generation on the
    /// connection that sent `hello` (permissions.md 7.1, the entry's half), and returns the
    /// event for the daemon's queue: a `Connected` names the token's agent and generation. It
    /// applies nothing: the consumer does, in the order the frames arrived. A frame that does
    /// not authenticate is refused, with why.
    pub fn frame(&self, c: &Caller<'_, B>, conn: Conn, frame: Frame) -> Result<(AgentId, Event), Error> {
        let action = match &frame {
            Frame::Hello(_) => Action::SidecarHello,
            Frame::Notice(Notice::State { .. } | Notice::Stopped { .. } | Notice::Quota { .. }) => Action::SidecarState,
            Frame::Notice(Notice::Busy { .. } | Notice::Outcome { .. }) => Action::SidecarOutcome,
            Frame::Notice(Notice::TurnEnded { .. }) => Action::SidecarTurnEnded,
            Frame::Notice(Notice::Closed { .. }) => Action::SidecarClosed,
        };
        let (agent, generation) = self.b.read(|view| {
            let p = c.principal(view)?;
            let (agent, generation) = p.sidecar().map(|(a, g)| (a.clone(), g)).ok_or_else(|| Error::NotAllowed("not a sidecar".into()))?;
            let a = self.row(view, &agent)?;
            authorize(&p, action, &Target::agent(reference(&a)))?;
            Ok::<_, Error>((agent, generation))
        })?;
        let event = match frame {
            Frame::Hello(hello) => Event::Connected { conn, agent: agent.clone(), generation, hello },
            // Whose a notice is, is the binding's: the consumer's map of connections.
            Frame::Notice(notice) => Event::Notice { conn, notice },
        };
        Ok((agent, event))
    }

    /// A system message about `a` to the one who decides (chat.md 7: an agent stopped,
    /// closed, recovered, waiting for quota): in its doing task's thread, else its intent's
    /// channel, to its teamlead (a teamlead's: to the manager, in the same place); a
    /// manager's, in the project's channel to the user. In the caller's unit, which writes the
    /// record (this machine's side: it takes no `ord`).
    fn tell(&self, unit: &mut B::Unit<'_>, a: &Agent, text: &str) -> Result<(), Error> {
        let (place, to) = self.place_for(B::view(unit), a)?;
        self.post(unit, &place, to, text, a)
    }

    fn place_for(&self, view: &B::View<'_>, a: &Agent) -> Result<(Place, Recipient), Error> {
        let Some(intent) = &a.intent else { return Ok((Place::main(Channel::Project(a.project.clone())), Recipient::Human)) };
        let channel = Channel::Intent(intent.clone());
        let to = if a.role == Role::Teamlead { Recipient::Manager } else { Recipient::Teamlead };
        Ok(match work::doing_of(self.b, view, &a.id)?.into_iter().next() {
            Some(t) => (Place::thread(channel, t.thread_root), to),
            None => (Place::main(channel), to),
        })
    }

    /// A system message about `a` in `place` to `to`, in the caller's unit.
    fn post(&self, unit: &mut B::Unit<'_>, place: &Place, to: Recipient, text: &str, a: &Agent) -> Result<(), Error> {
        let view = B::view(unit);
        let by: Scope = access_chat::scope(self.b, view, &Principal::workriver())?;
        let team = match &place.channel {
            Channel::Intent(i) => work::team_of(self.b, view, i)?,
            Channel::Project(_) => None,
        };
        let named = match &to {
            Recipient::Agent(id) => Some(reference(&self.row(view, id)?)),
            _ => None,
        };
        let routing = access_chat::routing(&by, place, Some(&to), &PlaceFacts { team }, named.as_ref())?;
        let record = workriver_chat::RecordRef { kind: "agent".into(), id: a.id.to_string() };
        self.chat.post(unit, &by, place.clone(), text, routing, workriver_chat::AuthorTurn(None), Some(record))?;
        Ok(())
    }

    // --- X8: hand one message over ---

    /// The side a delivery to agent `id` is receipted on: the page machine's for a manager,
    /// its own machine's otherwise (chat.md 3.2).
    fn delivery_side(&self, id: &AgentId, key: &DeliveryKey) -> Result<Side, Error> {
        let role = self.b.read(|view| Ok::<_, Error>(self.b.agent(O, view, id)?.map(|a| a.role)))?;
        Ok(match (&key.recipient, role) {
            (Recipient::Manager, _) | (_, Some(Role::Manager)) => Side::Project,
            _ => self.mine(),
        })
    }

    fn inputs(&self, view: &B::View<'_>) -> Result<Inputs, Error> {
        Ok(if self.others.current(view)? { Inputs::Open } else { Inputs::Held })
    }

    /// The sides whose receipts this machine writes: its own, and the page machine's for its
    /// managers while it serves.
    fn sides(&self, view: &B::View<'_>) -> Result<Vec<Side>, Error> {
        let mut sides = vec![self.mine()];
        if projects::serving(self.b, view, self.here)? {
            sides.push(Side::Project);
        }
        Ok(sides)
    }

    /// X8 for this machine (code.md 2, X8's row; chat.md 3.2; runtime.md 12.5): the waiting
    /// inputs of every side this machine answers for (its own, and P's for its managers) are
    /// merged by `ord`, and each is taken up as itself, **one accepting unit per input**, so
    /// acceptances commit in `ord` across agents (a refused one, voided say, takes that input's
    /// turn and passes nothing); then each idle agent's own next messages (those written in a
    /// machine stream).
    ///
    /// What orders passes that overlap (two run at once, or one runs on a snapshot another has
    /// already acted on): each slot accepts exactly the key it was read with, never "the
    /// recipient's next", and chat's `accept` writes a key's receipt once (a key already
    /// receipted answers `Already` and passes nothing) and only for an agent with nothing in
    /// progress, in a unit the backend keeps serial with every other acceptance. Ords are
    /// given in P by serial units in increasing order, so a snapshot that holds a key holds
    /// every earlier key not yet receipted. So whichever pass reaches a slot first, a key is
    /// never accepted in an earlier key's place, and each pass commits in `ord`. An acceptance is the request:
    /// the consumer's dispatch publishes it to the sidecar, which writes it when the agent is
    /// free.
    pub fn hand_over(&self) -> Result<Each<AgentId, Handed>, Error> {
        let mut out = Vec::new();
        let mut after = None;
        loop {
            let (inputs, next) = self.b.read(|view| self.waiting_page(view, after, MOST_PER_PAGE))?;
            out.extend(self.hand_inputs(&inputs));
            match next {
                Some(n) => after = Some(n),
                None => break,
            }
        }
        let idle = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &[AgentState::Idle])?))?;
        for a in idle {
            out.push(each("hand over", a.id.clone(), self.hand_one(&a.id)));
        }
        Ok(out)
    }

    /// X8 as the consumer's pass runs it (runtime.md 12.1 item 4): one page of the waiting
    /// inputs after `after`, at most `page` of them (chat.md 4, `waiting`'s `limit`: at most
    /// [`MOST_PER_PAGE`]), in `ord`, one accepting unit each; when no more remain, each idle
    /// agent's own next messages. Returns the acceptances in the order they committed and
    /// where the walk goes on, if inputs remain (the pass gives the queue a turn first).
    pub fn walk(&self, after: Option<workriver_chat::Ord>, page: u32) -> Result<Walked, Error> {
        let (inputs, next) = self.b.read(|view| self.waiting_page(view, after, page))?;
        let mut w = Walked { next, ..Walked::default() };
        for (agent, r) in self.hand_inputs(&inputs) {
            w.took(agent, r);
        }
        if next.is_none() {
            let idle = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &[AgentState::Idle])?))?;
            for a in idle {
                let (agent, r) = each("hand over", a.id.clone(), self.hand_one(&a.id));
                w.took(agent, r);
            }
        }
        Ok(w)
    }

    /// The inputs waiting on every side this machine answers for, after `after`, merged by
    /// `ord`: at most one page, each with the agent of this machine it is for (one for no
    /// agent here is passed over); and, when more remain, the `ord` the walk goes on after.
    fn waiting_page(&self, view: &B::View<'_>, after: Option<workriver_chat::Ord>, limit: u32) -> Result<(Vec<Waiting>, Option<workriver_chat::Ord>), Error> {
        let limit = clamp(limit);
        let open = self.inputs(view)?;
        let mut page: Vec<workriver_chat::Pending> = Vec::new();
        let mut full = false;
        for side in self.sides(view)? {
            let one = self.chat.waiting(view, &side, open, after, limit)?;
            full |= one.len() >= limit as usize;
            page.extend(one.into_iter().filter(|p| p.ord.is_some()));
        }
        page.sort_by_key(|p| p.ord);
        if page.len() > limit as usize {
            page.truncate(limit as usize);
            full = true;
        }
        let next = if full { page.last().and_then(|p| p.ord) } else { None };
        let mut inputs = Vec::new();
        for p in &page {
            if let (Some(ord), Some(agent)) = (p.ord, self.recipient(view, p)?) {
                inputs.push(Waiting { ord, agent, key: p.key.clone() });
            }
        }
        Ok((inputs, next))
    }

    /// The first half of X8's ordered pass, whole: every input waiting, merged by `ord`.
    pub fn waiting_inputs(&self, view: &B::View<'_>) -> Result<Vec<Waiting>, Error> {
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let (page, next) = self.waiting_page(view, after, MOST_PER_PAGE)?;
            all.extend(page);
            match next {
                Some(n) => after = Some(n),
                None => return Ok(all),
            }
        }
    }

    /// The second half: each input taken up as itself, in the order given, one accepting unit
    /// each. Passes may overlap: what orders them is said at [`Agents::hand_over`].
    pub fn hand_inputs(&self, inputs: &[Waiting]) -> Each<AgentId, Handed> {
        inputs.iter().map(|w| each("hand over", w.agent.clone(), self.hand_key(&w.agent, &w.key))).collect()
    }

    /// The agent of this machine a waiting input is for, if it is here.
    fn recipient(&self, view: &B::View<'_>, p: &workriver_chat::Pending) -> Result<Option<AgentId>, Error> {
        let Some(m) = &p.message else { return Ok(None) };
        let id = match (&p.key.recipient, &m.place.channel) {
            (Recipient::Agent(id), _) => Some(id.clone()),
            (Recipient::Teamlead, Channel::Intent(i)) => work::team(self.b, view, i, self.me())?.and_then(|t| t.lead),
            (Recipient::Manager, _) => self.b.manager(O, view, &m.project, self.me())?.map(|a| a.id),
            _ => None,
        };
        Ok(match id {
            Some(id) if self.b.agent(O, view, &id)?.is_some_and(|a| &a.machine == self.me()) => Some(id),
            _ => None,
        })
    }

    /// X8 for one agent: its next waiting message on its side, accepted in that side's unit
    /// with the agent idle as its sidecar last said, of its present generation, no close
    /// accepted, its team not stopped and its scope asked there (one delivery in progress per
    /// agent, chat.md 3.2). That is all the daemon checks (runtime.md 12.5 item 1). A message
    /// the side refuses (voided, out of its scope) is taken up all the same, and the agent's
    /// next one is offered.
    pub fn hand_one(&self, id: &AgentId) -> Result<Handed, Error> {
        let mut refused = false;
        for _ in 0..MOST_PER_PAGE {
            match self.hand_next(id)? {
                Handed::Refused => refused = true,
                Handed::Nothing if refused => return Ok(Handed::Refused),
                h => return Ok(h),
            }
        }
        Ok(Handed::Refused)
    }

    /// One input of the ordered pass, exactly as read: accepted for its recipient `id` if that
    /// agent may take it now (as `hand_next` checks) and it is that agent's next message in
    /// chat's hand-over order (chat.md 3: for one agent, messages written in P first, by
    /// `ord`), else nothing. So an input the walk passed over while its agent was busy is
    /// never overtaken by a later one for the same agent, on a later page or after the agent
    /// became idle: that agent gets it first, here or as its own next message at the walk's end.
    fn hand_key(&self, id: &AgentId, key: &DeliveryKey) -> Result<Handed, Error> {
        let side = self.delivery_side(id, key)?;
        let taken = self.b.write(&side, |unit| {
            let view = B::view(unit);
            let now = self.row(view, id)?;
            authorize(&Principal::workriver(), Action::HandMessage, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Idle || now.fenced() || &now.machine != self.me() || self.team_stopped(view, &now)? {
                return Ok(Taken::Later);
            }
            let scope = self.scope(view, &now)?;
            let held = self.inputs(view)?;
            if self.chat.next_for(view, &scope, held)?.is_none_or(|head| &head.key != key) {
                return Ok(Taken::Later);
            }
            Ok::<_, Error>(self.chat.accept(unit, key.clone(), Some(To { scope: &scope, generation: now.generation }), Accept::Accepted, held)?)
        })?;
        Ok(match taken {
            Taken::Accepted => Handed::Accepted(key.clone()),
            Taken::NotAccepted(_) => Handed::Refused,
            Taken::Already(_) | Taken::Later => Handed::Nothing,
        })
    }

    fn hand_next(&self, id: &AgentId) -> Result<Handed, Error> {
        let next = self.b.read(|view| {
            let a = self.row(view, id)?;
            if a.state != AgentState::Idle || a.fenced() || &a.machine != self.me() || self.team_stopped(view, &a)? {
                return Ok(None);
            }
            let scope = self.scope(view, &a)?;
            Ok::<_, Error>(self.chat.next_for(view, &scope, self.inputs(view)?)?.map(|p| (a, p)))
        })?;
        let Some((a, pending)) = next else { return Ok(Handed::Nothing) };
        let side = self.delivery_side(id, &pending.key)?;
        let taken = self.b.write(&side, |unit| {
            let view = B::view(unit);
            let now = self.row(view, id)?;
            authorize(&Principal::workriver(), Action::HandMessage, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Idle || now.generation != a.generation || now.fenced() || self.team_stopped(view, &now)? {
                return Ok(Taken::Later);
            }
            let scope = self.scope(view, &now)?;
            let held = self.inputs(view)?;
            Ok::<_, Error>(self.chat.accept(unit, pending.key.clone(), Some(To { scope: &scope, generation: now.generation }), Accept::Accepted, held)?)
        })?;
        Ok(match taken {
            Taken::Accepted => Handed::Accepted(pending.key),
            Taken::NotAccepted(_) => Handed::Refused,
            Taken::Already(_) | Taken::Later => Handed::Nothing,
        })
    }

    /// The agent's chat scope, from its row and the blind review it holds (chat.md 5).
    fn scope(&self, view: &B::View<'_>, a: &Agent) -> Result<Scope, Error> {
        let blind = work::blind_task(self.b, view, &a.id)?;
        access_chat::scope_of(self.b, view, &reference(a), blind.as_ref())
    }

    // --- X14: idle reminders ---

    /// X14 (runtime.md 6): for each idle agent of this machine, the reminders due at `now`
    /// that were not sent for this idle period, each one ordinary message with its one
    /// recipient and a `reminder` row, in one unit that checks everything again. Returns what
    /// it sent and the deadline of the next one.
    pub fn remind(&self, now: SystemTime) -> Result<Reminding, Error> {
        let p = Principal::workriver();
        let idle = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &[AgentState::Idle])?))?;
        let mut out = Reminding::default();
        for a in idle {
            let plan = match self.b.read(|view| self.plan(view, &a)) {
                Ok(p) => p,
                Err(e) => {
                    let _ = each("remind", a.id.clone(), Err::<(), _>(e));
                    continue;
                }
            };
            for d in plan {
                let due = a.state_since + d.wait;
                if due > now {
                    out.next = Some(out.next.map_or(due, |n| n.min(due)));
                    continue;
                }
                let reminder = Reminder { subject: d.subject.clone(), kind: d.kind.to_string(), stage: d.stage, idle_since: a.state_since, machine: self.me().clone() };
                let sent = self.b.write(&self.mine(), |unit| {
                    let view = B::view(unit);
                    let row = self.row(view, &a.id)?;
                    authorize(&p, Action::SendReminder, &Target::agent(reference(&row)))?;
                    if row.state != AgentState::Idle || row.state_since != a.state_since || row.generation != a.generation || self.b.reminded(O, view, &reminder)? {
                        return Ok(false);
                    }
                    // Everything the plan looked at, again in this unit.
                    if !self.plan(view, &row)?.iter().any(|n| n.subject == d.subject && n.kind == d.kind && n.stage == d.stage) {
                        return Ok(false);
                    }
                    self.b.put_reminder(O, unit, &reminder)?;
                    self.post(unit, &d.place, d.to.clone(), &reminder_text(d.kind, d.stage, &row), &row)?;
                    Ok::<_, Error>(true)
                });
                match sent {
                    Ok(true) => out.sent.push(Sent { subject: d.subject, agent: a.id.clone(), kind: d.kind, stage: d.stage }),
                    Ok(false) => {}
                    Err(e) => {
                        let _ = each("remind", a.id.clone(), Err::<(), _>(e));
                    }
                }
            }
        }
        Ok(out)
    }

    /// The reminders runtime.md 6's table gives for `a` now. None while it waits on the user,
    /// a close is accepted for it, or its team is stopped. A task `doing` of it: one for each
    /// such task, to it in the task's thread, then to its teamlead there (the teamlead's own
    /// task: in the intent channel to the manager). A teamlead of a working team with none: to
    /// it, then to the manager. A worker holding no task `todo` or `doing`: to its teamlead,
    /// to close it. A worker with a task assigned and not started gets none.
    fn plan(&self, view: &B::View<'_>, a: &Agent) -> Result<Vec<Due>, Error> {
        if a.fenced() || self.others.waits_on_user(view, &a.id)? || self.team_stopped(view, a)? {
            return Ok(Vec::new());
        }
        let Some(intent) = &a.intent else { return Ok(Vec::new()) };
        let channel = Channel::Intent(intent.clone());
        let me = Recipient::Agent(a.id.clone());
        let doing: Vec<WorkTask> = work::doing_of(self.b, view, &a.id)?;
        let mut out = Vec::new();
        for t in &doing {
            let thread = Place::thread(channel.clone(), t.thread_root.clone());
            out.push(Due { subject: t.id.to_string(), kind: "task", stage: 1, wait: FIRST_REMINDER, place: thread.clone(), to: me.clone() });
            let (place, to) = if a.role == Role::Teamlead { (Place::main(channel.clone()), Recipient::Manager) } else { (thread, Recipient::Teamlead) };
            out.push(Due { subject: t.id.to_string(), kind: "task", stage: 2, wait: SECOND_REMINDER, place, to });
        }
        if !doing.is_empty() {
            return Ok(out);
        }
        match a.role {
            Role::Teamlead if work::team(self.b, view, intent, self.me())?.is_some_and(|t| t.state == TeamState::Working) => {
                out.push(Due { subject: a.id.to_string(), kind: "lead", stage: 1, wait: FIRST_REMINDER, place: Place::main(channel.clone()), to: me });
                out.push(Due { subject: a.id.to_string(), kind: "lead", stage: 2, wait: SECOND_REMINDER, place: Place::main(channel), to: Recipient::Manager });
            }
            Role::Worker if work::held_by(self.b, view, &a.id)?.is_empty() => {
                out.push(Due { subject: a.id.to_string(), kind: "free", stage: 1, wait: FIRST_REMINDER, place: Place::main(channel), to: Recipient::Teamlead });
            }
            _ => {}
        }
        Ok(out)
    }
}

/// S2's rule for a state of a running row (runtime.md 12.3): the notice's turn is not below
/// the row's; with the row's own turn, `working` or `blocked` only while the row does not say
/// that turn ended. Returns whether the row changed.
fn s2(a: &mut Agent, state: Live, turn: u32) -> bool {
    if turn < a.turn {
        return false;
    }
    let to = match state {
        Live::Idle => AgentState::Idle,
        Live::Working => AgentState::Working,
        Live::Blocked => AgentState::Blocked,
    };
    if turn == a.turn && to != AgentState::Idle && a.state == AgentState::Idle {
        return false;
    }
    if (a.state, a.turn) == (to, turn) {
        return false;
    }
    if a.state != to {
        a.state_since = SystemTime::now();
    }
    a.state = to;
    a.turn = turn;
    true
}

/// The words of a reminder. Messages to agents are content, not UI text.
fn reminder_text(kind: &str, stage: u32, a: &Agent) -> String {
    match (kind, stage) {
        ("task", 1) => "Your task is still doing and you have been idle for 10 minutes. If you are waiting for something, say what; else go on or deliver.".into(),
        ("task", _) => format!("Agent {} ({}) has been idle for 30 minutes on a task that is still doing.", a.name, a.id),
        ("lead", 1) => "Your team is working and you have been idle for 10 minutes. If you are waiting for something, say what.".into(),
        ("lead", _) => format!("Teamlead {} has been idle for 30 minutes while its team is working.", a.id),
        _ => format!("Worker {} ({}) has been idle for 10 minutes with no task. Close it if it is not needed: idle agents hold memory.", a.name, a.id),
    }
}

