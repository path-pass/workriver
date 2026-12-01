//! `agents` (code.md 4.3): the agents' rows, the machine's harnesses, the idle reminders, and
//! the agent runtime behind a trait.
//!
//! It owns `agent`, `machine_harness` and `reminder` (each a machine stream's; data.md 2 and
//! 6.2). Its commands are permissions.md T14-T17 (a worker's start by its teamlead, a stop of
//! a turn, a close, a resume); its reactions X8 (hand one message over), X10 (recover a
//! manager or teamlead), X11 (complete or fail a launch), X12 (managers), X13 (harnesses),
//! X14 (idle reminders), X18 (a sidecar's notices), X24 (remember a manager the user closed)
//! and X25 (spawn a claimed launch), with `agents`' part of X2 (close a stopped team's
//! agents) and of the close's fence (inputs.md 2.4); its read R12, and R3's harness rows.
//!
//! It is built to runtime.md section 12:
//!
//! - **Every change of a row is decided in the unit that writes it** (12.1 item 1): each
//!   write reads the row in its unit and goes through only if the generation, the state and
//!   the turn are what that step needs. A list a pass read, and what a runtime call returned,
//!   only say where to look.
//! - **A condition is checked in the last unit before the effect** (12.1 item 2): for a spawn
//!   the unit that issues its tokens; for a prompt the accepting unit and again the read just
//!   before it is written.
//! - **Effects on one agent are issued one at a time** (12.1 item 3): a step that calls the
//!   runtime for an agent takes that agent's turn ([`Steps`]), reads its row anew, acts,
//!   records and lets go. Recording a notice does not wait for it.
//! - **Liveness has three answers** ([`Liveness`], 12.2); "not known" leads to nothing that
//!   cannot be taken back.
//! - **What a notice may change, and what it must match, is one table** (`Agents::rule`,
//!   12.3).
//! - **One generation at a time** (12.4): a new one is claimed only when the present one is
//!   known dead with no close owed, or closed with its close accounted for
//!   ([`Agent::claimable`]); so what is owed (a spawn, a close) is always the present
//!   generation's and is found in its row.
//! - **A prompt is written only to an idle agent** (12.5): checked at acceptance, again by
//!   the step that writes it, and by the sidecar, which answers `busy`.
//! - **A pass treats each target on its own** (code.md 2 rule 7): a fault for one is logged
//!   and returned with it, and the others are still done.
//!
//! **An effect outside the database is a row** (code.md 2 rule 6): a process to spawn is a
//! row `starting`; a close to carry out is a row whose close was accepted for its generation
//! and is not yet accounted for. Each reaction, run again, finds the same work in the rows and
//! asks the runtime what an earlier run left before it acts (inputs.md 1.3). Units of work
//! never span a runtime call: accept, act, record (code.md checklist row 7).
//!
//! What it needs of records it does not own it reads through their owners' functions
//! (`work`, `projects`, `access`, the chat crate), and two facts of modules not built yet
//! through [`Others`]: whether project state is current (`sync`) and whether an agent waits
//! on the user (`work`'s gates and `inputs`' approvals).
//!
//! For `inputs` (its slice comes next), the agent side of the user's and the teamlead's
//! orders: [`accept_close`] (the fence, in the accepting unit), [`Agents::carry_out_closes`]
//! and [`close_outcome`] (what a close's receipt is confirmed with), [`Agents::dispatch_stop`]
//! and [`Agents::dispatch_sweep`] (X6 for a stop and a sweep), and the evidence a notice
//! carries ([`Recorded::evidence`]).

pub mod runtime;
pub mod sqlite;
#[cfg(feature = "stand-in")]
pub mod stand_in;
mod store;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

pub use runtime::{ActionId, ActionState, CloseOutcome, Done, Fail, Hello, How, Launch, Live, Liveness, Notice, Process, ProcessOutcome, Prompted, Runtime, Spawned};
pub use store::{Agent, AgentState, AgentsChanged, By, Harness, Quota, Reminder};

use store::{Own, Port};
use workriver_chat::{Accept, Author, Chat, ChatStore, DeliveryKey, Inputs, Reason, Refusal, Taken, Target as To, Turn};
use workriver_unit::{Backend, Fault, FaultKind, Side};

use crate::access::chat::{self as access_chat, Channel, Place, PlaceFacts, Recipient, Scope};
use crate::access::{self, AccessStore, Action, AgentRef, AgentRow, BlindTask, Bound, Caller, End, Error, Principal, Role, Target, authorize};
use crate::ids::{AgentId, Fresh, InputId, IntentId, MachineId, ProjectId};
use crate::projects::{self, Here, MachineState, Model, ProjectState, ProjectsStore};
use crate::work::{self, AgentFacts, Fence, Life, Task, TeamState, WorkStore};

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

/// How long after a step was left in doubt (or a delivery answered `busy`) `agents` asks
/// again by itself (runtime.md 12.1; two-way: N2 sets the bounds of a call).
pub const ASK_AGAIN: Duration = Duration::from_secs(30);

/// What `agents` needs of modules not built yet, in the operation's view.
pub trait Others<B: Backend>: Send + Sync {
    /// `sync`: project state is current (inputs.md 1.6).
    fn current(&self, view: &B::View<'_>) -> Result<bool, Fault>;
    /// `work` and `inputs`: the agent waits on the user: a gate of its task is waiting, or
    /// an approval of it is pending (runtime.md 6).
    fn waits_on_user(&self, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault>;
}

// --- one step at a time per agent (runtime.md 12.1 item 3) ---

#[derive(Default)]
struct StepsInner {
    held: HashSet<AgentId>,
    waiting: usize,
    /// The deadline kept for each agent something of is in doubt (runtime.md 12.1).
    due: HashMap<AgentId, SystemTime>,
    /// How many notices of each agent were recorded: an answer the runtime gave before one
    /// was recorded is not applied after it (12.3's rule, match before you change).
    heard: HashMap<AgentId, u64>,
}

/// The daemon's own memory for its steps, not a record: which agents a step holds now, and
/// when to ask again what was left in doubt. A restarted daemon has none of it and finds what
/// was under way in the rows and the sidecars' records (runtime.md 12.1 item 3).
#[derive(Default)]
pub struct Steps {
    inner: Mutex<StepsInner>,
    free: Condvar,
}

/// A step's turn on an agent; given back when dropped.
struct Step<'a> {
    of: &'a Steps,
    agent: AgentId,
}

impl Drop for Step<'_> {
    fn drop(&mut self) {
        self.of.lock().held.remove(&self.agent);
        self.of.free.notify_all();
    }
}

impl Steps {
    fn lock(&self) -> MutexGuard<'_, StepsInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes `agent`'s turn, waiting while another step holds it.
    fn take(&self, agent: &AgentId) -> Step<'_> {
        let mut s = self.lock();
        while s.held.contains(agent) {
            s.waiting += 1;
            s = self.free.wait(s).unwrap_or_else(PoisonError::into_inner);
            s.waiting -= 1;
        }
        s.held.insert(agent.clone());
        Step { of: self, agent: agent.clone() }
    }

    /// How many steps wait for another's turn on an agent now.
    pub fn waiting(&self) -> usize {
        self.lock().waiting
    }

    /// When to ask again by itself: the earliest deadline kept for an agent something of is
    /// in doubt, or a delivery to it answered `busy`. `node` keeps a timer on it and calls
    /// [`Agents::ask_again`].
    pub fn due(&self) -> Option<SystemTime> {
        self.lock().due.values().min().copied()
    }

    /// The deadline kept for `agent`, if one is.
    pub fn due_for(&self, agent: &AgentId) -> Option<SystemTime> {
        self.lock().due.get(agent).copied()
    }

    /// Something of `agent` is in doubt: ask again by [`ASK_AGAIN`] at the latest.
    fn doubt(&self, agent: &AgentId) {
        let at = SystemTime::now() + ASK_AGAIN;
        let mut s = self.lock();
        let d = s.due.entry(agent.clone()).or_insert(at);
        *d = (*d).min(at);
    }

    /// Something may have changed what is in doubt for `agent`: its sidecar connected, its
    /// turn ended, it went idle (runtime.md 12.1, 12.5): ask again now.
    fn soon(&self, agent: &AgentId) {
        self.lock().due.insert(agent.clone(), SystemTime::now());
    }

    /// The agents whose deadline has come by `now`; their deadlines are taken.
    fn take_due(&self, now: SystemTime) -> Vec<AgentId> {
        let mut s = self.lock();
        let mut due: Vec<AgentId> = s.due.iter().filter(|(_, at)| **at <= now).map(|(a, _)| a.clone()).collect();
        due.sort();
        for a in &due {
            s.due.remove(a);
        }
        due
    }

    fn heard(&self, agent: &AgentId) -> u64 {
        self.lock().heard.get(agent).copied().unwrap_or(0)
    }

    fn hear(&self, agent: &AgentId) {
        *self.lock().heard.entry(agent.clone()).or_insert(0) += 1;
    }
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
    pub steps: &'a Steps,
}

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
/// start counter then, the outcome emptied; a row still `starting` is `closed` there and
/// then, so the launch's own completion cannot succeed. The tokens end when the close is
/// accounted for.
fn fence<B: AgentsStore + WorkStore + ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, mut a: Agent, by: By) -> Result<Agent, Error> {
    a.closed_try = start_try(b, B::view(unit), &a)?;
    a.closed_by = Some(by);
    a.closed_generation = Some(a.generation);
    a.close_outcome = None;
    if a.state == AgentState::Starting {
        a.state = AgentState::Closed;
        a.state_since = SystemTime::now();
    }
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
/// `me`): the agent exists here and is that generation, or is already closed; then the fence.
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
/// once its close is accounted for (permissions.md 7.1): a row set `closed` at acceptance may
/// still bind its sidecar and report the close.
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

/// What a launch came to (X25, X11). A hint only: the rows say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launched {
    /// It came up: the agent is idle.
    Up,
    /// The harness refused or is missing: the agent is `stopped`, with the error as it is.
    Failed(String),
    /// It came up for a claim that is gone (a close accepted for that generation, or a later
    /// generation): the process was ended, and the close accounted for when it is the row's.
    Ended,
    /// Nothing to do: the row is not `starting` for that generation (another run completed
    /// it, or a close took it), or its team is stopped (X2 closes it).
    Nothing,
    /// The runtime does not answer, or did not say: still `starting`; asked again.
    InDoubt,
    /// An earlier spawn may have been made and it is known dead: a new generation is claimed,
    /// to be spawned on the next run.
    Reclaimed(u32),
}

/// What a carried-out close came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Closing {
    Closed(CloseOutcome),
    /// The runtime did not answer or did not say: still owed; asked again.
    InDoubt,
    /// Nothing is owed any more (another step accounted for it).
    Nothing,
}

/// What a stop came to when it was dispatched (X6 for a stop).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopping {
    /// That turn is not the running one, or the generation is older: nothing is sent; the
    /// result is `already_ended`.
    AlreadyEnded,
    /// Sent with this action id; whether it stopped the turn is that turn's end.
    Issued(ActionId),
    /// Sent, and it came back without its outcome: not reached, possibly written, or refused
    /// by the harness, kept apart (inputs.md 1.3).
    Failed(ActionId, Fail),
}

/// What a hand-over came to (X8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handed {
    /// Nothing waits, or the agent is not idle, or a delivery to it is in progress.
    Nothing,
    /// The side would not take it up: `not_accepted` with chat's code.
    Refused,
    /// Given; the runtime confirmed the turn it started.
    Confirmed(u32),
    /// Given and no confirmation came: `unconfirmed`, to reconcile.
    Unconfirmed,
    /// Known not given (the harness refused it, it is gone, or the recipient may no longer
    /// read it): `unconfirmed`, `not_issued`.
    NotIssued,
    /// Possibly given, the harness alive, nothing shows it took it: `no_echo`.
    NoEcho,
    /// Possibly given, and the agent is gone: `agent_gone`.
    AgentGone,
    /// The sidecar answered `busy`: the receipt stays `accepted`, tried again at a turn's end,
    /// an `idle`, a reconnect, the daemon's start or the deadline.
    Busy,
    /// The sidecar does not answer, or a close is owed, or the team stopped: the receipt
    /// stays in progress.
    InProgress,
}

/// What a notice was recorded as (X18).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recorded {
    /// Taken (whether or not it changed the row, by 12.3's table); with the evidence it
    /// carries for `inputs` (an echo, a turn's end).
    Written { evidence: Vec<Notice> },
    /// Dropped, with why (permissions.md 7.1): not the connection bound to that agent and
    /// generation, not its present generation, its close accounted for, or a `hello` of a
    /// generation known dead.
    Dropped(String),
}

impl Recorded {
    pub fn evidence(&self) -> &[Notice] {
        match self {
            Recorded::Written { evidence } => evidence,
            Recorded::Dropped(_) => &[],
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

/// What the step that writes a delivery found when it looked again (runtime.md 12.5).
enum Write {
    /// Its agent's generation is gone, known dead, or closed: `not_issued`.
    Gone,
    /// The recipient may no longer read the message (a blind review since): `not_issued`.
    Hidden,
    /// Not now: the agent is not idle, a close is owed, or its team stopped.
    Wait,
    /// Decided: write it, in this form; the row is marked.
    Text(String, Mark),
}

/// The mark [`Agents::decide`] left on the row: the turn it was at, and how much had been
/// heard of the agent then.
struct Mark {
    turn: u32,
    heard: u64,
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
    /// state. The exact target is the command's: a turn that is not the running one, or an
    /// older generation, sends nothing. OPEN: its durable receipt (X23's `order_receipt`,
    /// origin `local`, written before anything is sent: runtime.md 12.6) is `inputs`' table;
    /// until that slice, the command dispatches at once.
    pub fn stop_turn(&self, c: &Caller<'_, B>, id: &AgentId, generation: u32, turn: u32) -> Result<Stopping, Error> {
        let me = self.me();
        self.b.read(|view| {
            let p = c.principal(view)?;
            let a = self.row(view, id)?;
            let row = authorize(&p, Action::AgentStop, &Target::agent(reference(&a)))?;
            work::require_on_machine(&p, me, row)?;
            if &a.machine != me {
                return Err(Error::Invalid(format!("{row}: agent {id} is not on this machine")));
            }
            Ok(())
        })?;
        self.dispatch_stop(&ActionId::order(InputId::new().as_str()), id, generation, turn)
    }

    /// X6 for a stop (inputs.md 2.4): in that agent's step, the exact target checked again
    /// against the row, then the runtime. The turn's end that names this action is the
    /// evidence that it stopped. What came back without an outcome is handed on as it is.
    pub fn dispatch_stop(&self, action: &ActionId, id: &AgentId, generation: u32, turn: u32) -> Result<Stopping, Error> {
        let _step = self.steps.take(id);
        let a = self.b.read(|view| self.row(view, id))?;
        // That turn may run: the row's own turn, not known ended (a row lost may still run it),
        // and no close accepted (that close stops it: inputs.md 4.13, `already_ended`).
        let may_run = matches!(a.state, AgentState::Working | AgentState::Blocked | AgentState::WaitingQuota | AgentState::Lost) && a.turn == turn && !a.fenced();
        if a.generation != generation || !may_run {
            return Ok(Stopping::AlreadyEnded);
        }
        match self.runtime.interrupt(action, id, generation, turn) {
            Ok(()) => Ok(Stopping::Issued(action.clone())),
            Err(f) => {
                if !matches!(f, Fail::Harness(_) | Fail::HarnessMissing) {
                    self.steps.doubt(id);
                }
                Ok(Stopping::Failed(action.clone(), f))
            }
        }
    }

    /// T16 `agent close --generation G`: the teamlead, a worker of its intent; that
    /// generation, or already closed (an older one is refused: the teamlead never saw the
    /// newer). Writes the fence; the close itself is carried out by
    /// [`Agents::carry_out_closes`], which finds it in the row. OPEN: the teamlead's own
    /// receipt (X23, written in this unit: runtime.md 12.6) is `inputs`' table.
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
    /// The user's alone (W30); its acceptance and receipt are `inputs`'. An empty list is
    /// refused: there is no "all".
    pub fn dispatch_sweep(&self, action: &ActionId, processes: &[Process]) -> Result<Result<Vec<(Process, ProcessOutcome)>, Fail>, Error> {
        if processes.is_empty() {
            return Err(Error::Invalid("a sweep names its processes; there is no \"all\"".into()));
        }
        Ok(self.runtime.sweep(action, processes))
    }

    /// What was left in doubt is asked again (runtime.md 12.1), for each agent whose deadline
    /// has come by `now`: its claim to spawn, its close owed, its deliveries in progress.
    /// `node` calls it at [`Steps::due`]; at the daemon's start the passes run whole.
    pub fn ask_again(&self, now: SystemTime) -> Result<Each<AgentId, ()>, Error> {
        let due = self.steps.take_due(now);
        let open = self.b.read(|view| {
            let mut open = Vec::new();
            for side in self.sides(view)? {
                for d in self.chat.in_progress(view, &side)? {
                    open.push((side.clone(), d));
                }
            }
            Ok::<_, Error>(open)
        })?;
        let one = |id: &AgentId| -> Result<(), Error> {
            self.launch(id)?;
            self.close_one(id)?;
            for (side, d) in open.iter().filter(|(_, d)| d.receipt.target.as_ref().is_some_and(|(a, _)| a == id)) {
                self.reconcile_one(side, d)?;
            }
            Ok(())
        };
        Ok(due.into_iter().map(|id| each("ask again", id.clone(), one(&id))).collect())
    }

    // --- X25 and X11: launches ---

    /// X25 then X11, for every claim of this machine: an agent row `starting`. Each is
    /// decided in its own step from its row read anew; what an earlier run left is asked of
    /// the runtime first, so no launch is spawned twice and none is lost. Safe to run again.
    pub fn spawn_claimed(&self) -> Result<Each<AgentId, Launched>, Error> {
        let claims = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &[AgentState::Starting])?))?;
        Ok(claims.into_iter().map(|a| each("launch", a.id.clone(), self.launch(&a.id))).collect())
    }

    fn launch(&self, id: &AgentId) -> Result<Launched, Error> {
        let _step = self.steps.take(id);
        let a = self.b.read(|view| self.row(view, id))?;
        if a.state != AgentState::Starting || &a.machine != self.me() {
            return Ok(Launched::Nothing);
        }
        let generation = a.generation;
        let action = ActionId::spawn(id, generation);
        let asked = match self.runtime.asked(id, generation, &action) {
            Ok(s) => s,
            Err(_) => return Ok(self.in_doubt(id, Launched::InDoubt)),
        };
        match asked {
            ActionState::Done(Done::Spawned(s)) => return self.complete(id, generation, Ok(s), None),
            ActionState::Done(Done::Failed(e)) => return self.complete(id, generation, Err(Fail::Harness(e)), None),
            ActionState::Done(other) => return Err(broken(format!("the launch {action} is recorded as {other:?}"))),
            ActionState::PossiblyIssued => {
                return match self.runtime.live(id, generation) {
                    Liveness::Alive(h) => self.complete(id, generation, Ok(Spawned { runs_model: h.runs_model, runs_version: h.runs_version, session: h.session }), Some((h.state, h.turn))),
                    Liveness::Dead => self.reclaim(id, generation),
                    Liveness::NotKnown => Ok(self.in_doubt(id, Launched::InDoubt)),
                };
            }
            ActionState::Unknown | ActionState::Accepted => {}
        }
        // The last unit before the spawn: the claim and its team checked, the tokens issued.
        let launch = self.b.write(&self.mine(), |unit| {
            let view = B::view(unit);
            let now = self.row(view, id)?;
            authorize(&Principal::workriver(), Action::SpawnLaunch, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Starting || now.generation != generation || self.team_stopped(view, &now)? {
                return Ok(None);
            }
            let approvals = projects::approvals_for(self.b, view, &now.project, self.me())?;
            // One live pair per generation: issuing again ends the earlier pair of it.
            access::end(self.b, unit, id, End::Reissued(generation))?;
            let agent_token = access::issue(self.b, unit, &Bound::Agent { agent: id.clone(), generation })?;
            let sidecar_token = access::issue(self.b, unit, &Bound::Sidecar { agent: id.clone(), generation })?;
            Ok::<_, Error>(Some(Launch {
                agent: id.clone(),
                generation,
                role: now.role,
                project: now.project.clone(),
                intent: now.intent.clone(),
                name: now.name.clone(),
                harness: now.harness.clone(),
                model: now.model.clone(),
                dir: now.dir.clone(),
                approvals,
                resume: now.session.clone(),
                agent_token: agent_token.expose().to_string(),
                sidecar_token: sidecar_token.expose().to_string(),
            }))
        })?;
        let Some(launch) = launch else { return Ok(Launched::Nothing) };
        match self.runtime.spawn(&action, &launch) {
            Ok(s) => self.complete(id, generation, Ok(s), None),
            Err(f @ (Fail::Harness(_) | Fail::HarnessMissing)) => self.complete(id, generation, Err(f), None),
            Err(Fail::Unreachable | Fail::Lost | Fail::NoConfirmation) => Ok(self.in_doubt(id, Launched::InDoubt)),
        }
    }

    fn in_doubt<T>(&self, agent: &AgentId, t: T) -> T {
        self.steps.doubt(agent);
        t
    }

    /// A spawn that may have been made, and that generation is known dead: a new generation
    /// is claimed, in a unit that finds the row still that claim (runtime.md 12.4).
    fn reclaim(&self, id: &AgentId, generation: u32) -> Result<Launched, Error> {
        self.b.write(&self.mine(), |unit| {
            let view = B::view(unit);
            let mut now = self.row(view, id)?;
            authorize(&Principal::workriver(), Action::SpawnLaunch, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Starting || now.generation != generation || now.fenced() || self.team_stopped(view, &now)? {
                return Ok(Launched::Nothing);
            }
            // Known dead: claimable as a stopped row is.
            now.state = AgentState::Stopped;
            let claimed = new_generation(self.b, unit, now)?;
            Ok(Launched::Reclaimed(claimed.generation))
        })
    }

    /// X11 after a spawn came back for `generation`: completes or fails the launch only while
    /// its row is still `starting` for it. A spawn that came up for a claim that is gone (a
    /// close accepted for that generation, or a later generation) is ended, and accounted for
    /// when the close is the row's. A row already up for that generation was completed by
    /// another run: nothing is done.
    /// `seen` is the state and turn a live generation's hello carried, when that is how the
    /// launch is completed: the row takes them as S2 allows.
    fn complete(&self, id: &AgentId, generation: u32, outcome: Result<Spawned, Fail>, seen: Option<(Live, u32)>) -> Result<Launched, Error> {
        enum Next {
            Done(Launched),
            End,
        }
        let next = self.b.write(&self.mine(), |unit| {
            let now = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::CompleteLaunch, &Target::agent(reference(&now)))?;
            if now.state == AgentState::Starting && now.generation == generation {
                let launched = self.settle_launch(unit, now, outcome.clone())?;
                if let Some((state, turn)) = seen {
                    let mut up = self.row(B::view(unit), id)?;
                    if up.generation == generation && up.state.running() && s2(&mut up, state, turn) {
                        self.b.update_agent(O, unit, &up)?;
                    }
                }
                return Ok(Next::Done(launched));
            }
            let gone = now.generation > generation || (now.generation == generation && now.fenced());
            Ok::<_, Error>(if outcome.is_ok() && gone { Next::End } else { Next::Done(Launched::Nothing) })
        })?;
        match next {
            Next::Done(l) => Ok(l),
            Next::End => match self.runtime.close(&ActionId::close(id, generation), id, generation) {
                Ok(o) => {
                    self.record_closed(id, generation, &o)?;
                    Ok(Launched::Ended)
                }
                Err(_) => Ok(self.in_doubt(id, Launched::InDoubt)),
            },
        }
    }

    /// X11 in the caller's unit, for a row `starting` of the launch's generation: on success
    /// the agent is idle with what its harness reports; on failure `stopped`, with the
    /// harness's error as it is (and a missing harness's row updated), and its teamlead or
    /// manager is told. A teamlead's team follows (`work::launched`).
    fn settle_launch(&self, unit: &mut B::Unit<'_>, mut a: Agent, outcome: Result<Spawned, Fail>) -> Result<Launched, Error> {
        let me = self.me();
        a.state_since = SystemTime::now();
        let launched = match &outcome {
            Ok(s) => {
                a.state = AgentState::Idle;
                a.start_error = None;
                a.runs_model = s.runs_model.clone().or(a.runs_model.take());
                a.runs_version = s.runs_version.clone().or(a.runs_version.take());
                a.session = s.session.clone().or(a.session.take());
                self.b.update_agent(O, unit, &a)?;
                Launched::Up
            }
            Err(f) => {
                a.state = AgentState::Stopped;
                a.start_error = Some(f.to_string());
                if *f == Fail::HarnessMissing
                    && let Some(h) = self.b.harnesses(O, B::view(unit), me)?.into_iter().find(|h| h.harness == a.harness)
                {
                    self.b.put_harness(O, unit, &Harness { path: None, version: None, seen_at: SystemTime::now(), ..h })?;
                }
                self.b.update_agent(O, unit, &a)?;
                self.tell(unit, &a, &format!("Agent {} ({}) could not start: {f}", a.name, a.id))?;
                Launched::Failed(f.to_string())
            }
        };
        if a.role == Role::Teamlead
            && let Some(i) = &a.intent
        {
            let why = outcome.as_ref().err().map(Fail::to_string);
            work::launched(self.b, unit, &Principal::workriver(), me, i, why.as_deref().map_or(Ok(()), Err))?;
        }
        Ok(launched)
    }

    // --- closes ---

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

    /// Carries out every close owed on this machine: a row whose close was accepted for its
    /// present generation and is not accounted for, each in its agent's step (a spawn of it
    /// that returns meanwhile is ended by X11 first). The runtime's close is idempotent on its
    /// exact generation, so a close run again after a crash ends nothing twice.
    pub fn carry_out_closes(&self) -> Result<Each<AgentId, Closing>, Error> {
        let owed = self.b.read(|view| Ok::<_, Error>(self.b.closes_owed(O, view, self.me())?))?;
        Ok(owed.into_iter().map(|a| each("close", a.id.clone(), self.close_one(&a.id))).collect())
    }

    fn close_one(&self, id: &AgentId) -> Result<Closing, Error> {
        let _step = self.steps.take(id);
        let a = self.b.read(|view| self.row(view, id))?;
        if !a.close_owed() || &a.machine != self.me() {
            return Ok(Closing::Nothing);
        }
        match self.runtime.close(&ActionId::close(id, a.generation), id, a.generation) {
            Ok(o) => {
                self.record_closed(id, a.generation, &o)?;
                Ok(Closing::Closed(o))
            }
            Err(_) => Ok(self.in_doubt(id, Closing::InDoubt)),
        }
    }

    /// Records the close of `generation` as accounted for, in a unit of its own.
    fn record_closed(&self, id: &AgentId, generation: u32, outcome: &CloseOutcome) -> Result<bool, Error> {
        self.b.write(&self.mine(), |unit| {
            let a = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            self.closed_in(unit, a, generation, outcome)
        })
    }

    /// S7 in the caller's unit: `closed`, its outcome, its tokens ended, once per generation
    /// (an earlier generation's outcome in the row does not count). A close nobody accepted
    /// (the sidecar's own `closed`) is written as workriver's (N2 confirms a close by hand).
    fn closed_in(&self, unit: &mut B::Unit<'_>, mut a: Agent, generation: u32, outcome: &CloseOutcome) -> Result<bool, Error> {
        if a.generation != generation || a.accounted() {
            return Ok(false);
        }
        if !a.fenced() {
            a.closed_try = start_try(self.b, B::view(unit), &a)?;
            a.closed_by = Some(By::Workriver);
            a.closed_generation = Some(generation);
        }
        if a.state != AgentState::Closed {
            a.state = AgentState::Closed;
            a.state_since = SystemTime::now();
        }
        a.close_outcome = Some(outcome.json());
        self.b.update_agent(O, unit, &a)?;
        access::end(self.b, unit, &a.id, End::Closed)?;
        let left = outcome.alive.iter().chain(&outcome.unverifiable).map(|p| p.pid.to_string()).collect::<Vec<_>>();
        let text = if left.is_empty() { format!("Agent {} ({}) was closed.", a.name, a.id) } else { format!("Agent {} ({}) was closed; still there: {}.", a.name, a.id, left.join(", ")) };
        self.tell(unit, &a, &text)?;
        Ok(true)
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
    /// the fence; [`Agents::carry_out_closes`] carries the closes out.
    pub fn stop_managers(&self, all: bool) -> Result<Each<AgentId, bool>, Error> {
        let p = Principal::workriver();
        let live = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &AgentState::ALL)?.into_iter().filter(|a| a.role == Role::Manager && a.state != AgentState::Closed && !a.fenced()).collect::<Vec<_>>()))?;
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
            for a in self.b.in_states(O, view, self.me(), &AgentState::ALL)? {
                if a.role == Role::Manager
                    && a.fenced()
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

    /// At the daemon's start, and when a connection is lost (runtime.md 12.2): each agent
    /// recorded as running or `lost`, with no close owed, is asked for: known dead → `stopped`;
    /// not known → `lost` (a row already `lost` stays); alive → nothing: whether it is idle or
    /// working is its sidecar's to say. The check never writes `idle` or `working`.
    pub fn check_running(&self) -> Result<Each<AgentId, Option<AgentState>>, Error> {
        let states = [AgentState::Idle, AgentState::Working, AgentState::Blocked, AgentState::WaitingQuota, AgentState::Lost];
        let rows = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &states)?))?;
        Ok(rows.into_iter().filter(|a| !a.close_owed()).map(|a| each("check", a.id.clone(), self.check_one(&a.id))).collect())
    }

    fn check_one(&self, id: &AgentId) -> Result<Option<AgentState>, Error> {
        let _step = self.steps.take(id);
        let a = self.b.read(|view| self.row(view, id))?;
        let checked = a.state.running() || a.state == AgentState::Lost;
        if !checked || a.close_owed() {
            return Ok(None);
        }
        let heard = self.steps.heard(id);
        let to = match self.runtime.live(id, a.generation) {
            Liveness::Alive(_) => return Ok(None),
            Liveness::Dead => AgentState::Stopped,
            Liveness::NotKnown if a.state == AgentState::Lost => return Ok(None),
            Liveness::NotKnown => AgentState::Lost,
        };
        self.b.write(&self.mine(), |unit| {
            let mut now = self.row(B::view(unit), id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&now)))?;
            // The answer is applied only to the row it was asked about: the same generation,
            // state and turn, and no notice of it recorded since (a hello that said the same
            // still makes the answer old).
            let still = (now.generation, now.state, now.turn) == (a.generation, a.state, a.turn) && self.steps.heard(id) == heard && !now.close_owed();
            if !still {
                return Ok(None);
            }
            now.state = to;
            now.state_since = SystemTime::now();
            self.b.update_agent(O, unit, &now)?;
            if to == AgentState::Stopped {
                self.tell(unit, &now, &format!("Agent {} ({}) stopped: its process is gone.", now.name, now.id))?;
            }
            Ok::<_, Error>(Some(to))
        })
    }

    // --- X18: a sidecar's notices ---

    /// X18: records a notice of the sidecar `c` for `agent`. It must be bound to that agent
    /// and generation on the connection that sent `hello`, the generation the present one and
    /// its close not accounted for (permissions.md 7.1, at the entry and again in the writing
    /// unit); else it is dropped, with why. Then **runtime.md 12.3's table, in `rule` and
    /// nowhere else**, decides what it may change and what it must match. A turn's end also
    /// settles the delivery it names, in that delivery's side; an echo confirms it. Recording
    /// a notice does not wait for the agent's step.
    pub fn notice(&self, c: &Caller<'_, B>, agent: &AgentId, notice: &Notice) -> Result<Recorded, Error> {
        let action = match notice {
            Notice::Hello(_) => Action::SidecarHello,
            Notice::State { .. } | Notice::Stopped | Notice::Quota { .. } => Action::SidecarState,
            Notice::Echo { .. } => Action::SidecarOutcome,
            Notice::TurnEnded { .. } => Action::SidecarTurnEnded,
            Notice::Closed { .. } => Action::SidecarClosed,
        };
        let bound = self.b.read(|view| {
            let p = match c.principal(view) {
                Ok(p) => p,
                Err(Error::NotAuthenticated(why)) => return Ok(Err(why)),
                Err(e) => return Err(e),
            };
            let a = self.row(view, agent)?;
            if let Err(e) = authorize(&p, action, &Target::agent(reference(&a))) {
                return Ok(Err(e.to_string()));
            }
            Ok::<_, Error>(p.sidecar().map(|(_, g)| g).ok_or_else(|| "not a sidecar".to_string()))
        })?;
        let generation = match bound {
            Ok(g) => g,
            Err(why) => return Ok(Recorded::Dropped(why)),
        };
        let applied = self.b.write(&self.mine(), |unit| {
            let a = self.row(B::view(unit), agent)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&a)))?;
            if a.generation != generation {
                return Ok(Err(format!("generation {generation} of agent {agent} is not its present one")));
            }
            if a.accounted() {
                return Ok(Err(format!("the close of generation {generation} of agent {agent} is accounted for")));
            }
            self.steps.hear(agent);
            self.rule(unit, a, notice)
        })?;
        if let Err(why) = applied {
            tracing::info!(agent = %agent, generation, why, "a sidecar's notice is dropped");
            return Ok(Recorded::Dropped(why));
        }
        let mut evidence = Vec::new();
        match notice {
            Notice::Echo { action, turn } => {
                if let Some(key) = action.delivery_key() {
                    let side = self.delivery_side(agent, &key)?;
                    let t = Turn { agent: agent.clone(), generation, n: *turn };
                    // The receipt must name this agent and generation: chat refuses otherwise.
                    match self.b.write(&side, |unit| Ok::<_, Error>(self.chat.confirm(unit, key.clone(), t.clone(), workriver_chat::Confirm::Handed))) {
                        Ok(Ok(())) => {}
                        // Evidence the receipt does not take (another agent or turn): logged.
                        Ok(Err(workriver_chat::Error::Refused(why))) => tracing::info!(agent = %agent, %why, "an echo confirms nothing"),
                        // A fault of the store is a fault, never a rejected confirmation.
                        Ok(Err(workriver_chat::Error::Fault(f))) => return Err(f.into()),
                        Err(e) => return Err(e),
                    }
                }
                evidence.push(notice.clone());
            }
            Notice::TurnEnded { turn, started_by, posts, .. } => {
                if let Some(key) = started_by.as_ref().and_then(ActionId::delivery_key) {
                    let side = self.delivery_side(agent, &key)?;
                    let t = Turn { agent: agent.clone(), generation, n: *turn };
                    self.b.write(&side, |unit| Ok::<_, Error>(self.chat.turn_ended(unit, t.clone(), Some(key.clone()), *posts)?))?;
                }
                evidence.push(notice.clone());
                self.steps.soon(agent);
            }
            Notice::Hello(_) | Notice::State { state: Live::Idle, .. } => self.steps.soon(agent),
            _ => {}
        }
        Ok(Recorded::Written { evidence })
    }

    /// runtime.md 12.3's table, in the notice's writing unit, for a row of the notice's
    /// generation whose close is not accounted for. `Err` drops the notice with why.
    fn rule(&self, unit: &mut B::Unit<'_>, mut a: Agent, notice: &Notice) -> Result<Result<(), String>, Error> {
        use AgentState as S;
        let running = |a: &Agent| a.state.running() || a.state == S::Lost;
        match notice {
            // S1 `hello`: the binding (the entry's); `session`, `runs_model`, `runs_version`,
            // each only when it states one. A row `starting`: X11 completes the launch. Every
            // running row takes the state and turn as S2 allows. Never moves a row `stopped`.
            Notice::Hello(h) => {
                if a.state == S::Stopped {
                    return Ok(Err(format!("a hello of generation {} of agent {}, which is known dead", a.generation, a.id)));
                }
                a.session = h.session.clone().or(a.session.take());
                a.runs_model = h.runs_model.clone().or(a.runs_model.take());
                a.runs_version = h.runs_version.clone().or(a.runs_version.take());
                if a.state == S::Starting {
                    let spawned = Spawned { runs_model: a.runs_model.clone(), runs_version: a.runs_version.clone(), session: a.session.clone() };
                    self.settle_launch(unit, a.clone(), Ok(spawned))?;
                    a = self.row(B::view(unit), &a.id)?;
                }
                if running(&a) {
                    s2(&mut a, h.state, h.turn);
                }
                self.b.update_agent(O, unit, &a)?;
            }
            // S2 `state`: the row running or lost; the notice's turn not below the row's; with
            // the row's own turn, `working` or `blocked` only while the row does not say that
            // turn ended. Never completes a launch nor revives a row `stopped`.
            Notice::State { state, turn } => {
                if running(&a) && s2(&mut a, *state, *turn) {
                    self.b.update_agent(O, unit, &a)?;
                }
            }
            // S2 `stopped`: a running row with no close accepted becomes `stopped`; with one
            // accepted, the close finds it dead. A row `starting`: X11 fails the launch.
            Notice::Stopped => {
                if a.state == S::Starting {
                    self.settle_launch(unit, a, Err(Fail::Harness("the harness exited before it came up".into())))?;
                } else if running(&a) && !a.fenced() {
                    a.state = S::Stopped;
                    a.state_since = SystemTime::now();
                    self.b.update_agent(O, unit, &a)?;
                    self.tell(unit, &a, &format!("Agent {} ({}) stopped: its harness exited.", a.name, a.id))?;
                }
            }
            // S2 `quota`: a row idle, working or blocked becomes `waiting_quota` and one
            // message goes; a row already `waiting_quota` takes `quota_until` and the harness
            // columns from the later notice and posts nothing.
            Notice::Quota { until } => {
                let entering = matches!(a.state, S::Idle | S::Working | S::Blocked);
                if !entering && a.state != S::WaitingQuota {
                    return Ok(Ok(()));
                }
                if entering {
                    a.state = S::WaitingQuota;
                    a.state_since = SystemTime::now();
                }
                if until.is_some() || entering {
                    a.quota_until = until.clone().or(a.quota_until.take());
                }
                self.b.update_agent(O, unit, &a)?;
                if let Some(h) = self.b.harnesses(O, B::view(unit), self.me())?.into_iter().find(|h| h.harness == a.harness) {
                    self.b.put_harness(O, unit, &Harness { quota: Quota::Exhausted, quota_until: a.quota_until.clone(), quota_seen_at: Some(SystemTime::now()), ..h })?;
                }
                if entering {
                    let text = match &a.quota_until {
                        Some(t) => format!("Agent {} ({}) is waiting for quota until {t}.", a.name, a.id),
                        None => format!("Agent {} ({}) is waiting for quota.", a.name, a.id),
                    };
                    self.tell(unit, &a, &text)?;
                }
            }
            // S5 `echo`: the row's `turn` and `working`, only when the echo's turn is above
            // the row's. The receipt is X7's (after this unit).
            Notice::Echo { turn, .. } => {
                if a.state.running() && *turn > a.turn {
                    a.turn = *turn;
                    a.state = S::Working;
                    a.state_since = SystemTime::now();
                    self.b.update_agent(O, unit, &a)?;
                }
            }
            // S6 `turn_ended`: `turn` upward only; `idle` only when that turn is not below the
            // row's and the row is working or blocked. Its evidence settles only what names it.
            Notice::TurnEnded { turn, .. } => {
                if running(&a) && *turn >= a.turn {
                    let was = (a.state, a.turn);
                    a.turn = *turn;
                    if matches!(a.state, S::Working | S::Blocked) {
                        a.state = S::Idle;
                        a.state_since = SystemTime::now();
                    }
                    if (a.state, a.turn) != was {
                        self.b.update_agent(O, unit, &a)?;
                    }
                }
            }
            // S7 `closed`: recorded once per generation.
            Notice::Closed { outcome } => {
                let g = a.generation;
                self.closed_in(unit, a, g, outcome)?;
            }
        }
        Ok(Ok(()))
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

    /// X8 for this machine. What the text gives (code.md 2, X8's row; chat.md 3.2): messages
    /// written in P are taken in `ord` across agents, the pass walking the waiting inputs and
    /// not the agents; for one agent the order is chat's `next_for`, one delivery in progress
    /// at a time. So the inputs of every side this machine answers for (its own, and P's for
    /// its managers) are merged by `ord`, and each is offered to its recipient in that order,
    /// as often as it appears; then each idle agent's own next message (those written in a
    /// machine stream).
    pub fn hand_over(&self) -> Result<Each<AgentId, Handed>, Error> {
        let (inputs, idle) = self.b.read(|view| {
            let mut inputs: Vec<(workriver_chat::Ord, AgentId)> = Vec::new();
            let open = self.inputs(view)?;
            for side in self.sides(view)? {
                let mut after = None;
                loop {
                    let page = self.chat.waiting(view, &side, open, after, MOST_PER_PAGE)?;
                    let Some(last) = page.last() else { break };
                    after = last.ord;
                    for p in &page {
                        if let (Some(ord), Some(id)) = (p.ord, self.recipient(view, p)?) {
                            inputs.push((ord, id));
                        }
                    }
                }
            }
            inputs.sort_by_key(|(ord, _)| *ord);
            let idle: Vec<AgentId> = self.b.in_states(O, view, self.me(), &[AgentState::Idle])?.into_iter().map(|a| a.id).collect();
            Ok::<_, Error>((inputs, idle))
        })?;
        let mut out = Vec::new();
        for (_, id) in inputs {
            out.push(each("hand over", id.clone(), self.hand_one(&id)));
        }
        for id in idle {
            out.push(each("hand over", id.clone(), self.hand_one(&id)));
        }
        Ok(out)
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

    /// X8 for one agent, in its step: the next waiting message on its side, accepted in that
    /// side's unit with the agent idle, of its present generation, no close accepted, its team
    /// not stopped and its scope asked again there (one delivery in progress per agent,
    /// chat.md 3.2); then the write step, which checks again (runtime.md 12.5).
    /// A message the side refuses (voided, out of its scope) is taken up all the same, and
    /// the agent's next one is offered in the same step.
    pub fn hand_one(&self, id: &AgentId) -> Result<Handed, Error> {
        let _step = self.steps.take(id);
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

    /// One message, in the caller's step.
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
        match taken {
            Taken::Accepted => self.give(&side, &pending.key, id, a.generation),
            Taken::NotAccepted(_) => Ok(Handed::Refused),
            Taken::Already(_) | Taken::Later => Ok(Handed::Nothing),
        }
    }

    /// The agent's chat scope, from its row and the blind review it holds (chat.md 5).
    fn scope(&self, view: &B::View<'_>, a: &Agent) -> Result<Scope, Error> {
        let blind = work::blind_task(self.b, view, &a.id)?;
        access_chat::scope_of(self.b, view, &reference(a), blind.as_ref())
    }

    /// The decision to write a prompt, with its last check, in one unit of the agent's machine
    /// (runtime.md 12.1 item 2 and 12.5): the generation, the idle state, the close fence, the
    /// team and the recipient's scope are read, and the row is marked `working`, in the same
    /// unit. **What makes the check and the decision one is the unit**: it reads and writes the
    /// agent's row, which a unit accepting a close also writes, so the two are serial (12.1
    /// item 1's `Needs:`). A close or team stop committed before it is seen here, and nothing
    /// is written. One committed after it finds the agent recorded as working: it is a close
    /// of a turn that runs, which 12.1 item 2 allows ("the close stops the turn"), and the
    /// close's own step, which waits for this agent's step, reaches the harness after the
    /// prompt. The mark is taken back when the prompt did not start a turn ([`Self::unmark`]).
    fn decide(&self, key: &DeliveryKey, agent: &AgentId, generation: u32) -> Result<Write, Error> {
        self.b.write(&self.mine(), |unit| {
            let view = B::view(unit);
            let Some(mut a) = self.b.agent(O, view, agent)? else { return Ok(Write::Gone) };
            authorize(&Principal::workriver(), Action::HandMessage, &Target::agent(reference(&a)))?;
            if a.generation != generation || a.state == AgentState::Stopped || a.accounted() || (a.state == AgentState::Closed && !a.fenced()) {
                return Ok(Write::Gone);
            }
            if a.fenced() || self.team_stopped(view, &a)? || a.state != AgentState::Idle {
                return Ok(Write::Wait);
            }
            let scope = self.scope(view, &a)?;
            let m = match self.chat.full(view, &scope, key.message.clone()) {
                Ok(m) => m,
                Err(workriver_chat::Error::Refused(Refusal::OutOfScope)) => return Ok(Write::Hidden),
                // Its message left P: ending it ends it `input_lost` (chat.md 3.2).
                Err(workriver_chat::Error::Refused(Refusal::NoSuchMessage)) => return Ok(Write::Gone),
                // A fault of the store is a fault, never a message out of scope.
                Err(e) => return Err(e.into()),
            };
            let role = match &m.author {
                Author::Agent(by) => self.b.agent(O, view, by)?.map(|r| r.role),
                _ => None,
            };
            let mark = Mark { turn: a.turn, heard: self.steps.heard(agent) };
            a.state = AgentState::Working;
            self.b.update_agent(O, unit, &a)?;
            Ok::<_, Error>(Write::Text(m.form(role), mark))
        })
    }

    /// Takes the mark of [`Self::decide`] back, in its own unit, when the prompt started no
    /// turn: only while the row is still that mark (the same generation, `working` at the same
    /// turn) and nothing was heard of the agent since; its `state_since` was never moved.
    fn unmark(&self, agent: &AgentId, generation: u32, mark: &Mark) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let mut a = self.row(B::view(unit), agent)?;
            authorize(&Principal::workriver(), Action::HandMessage, &Target::agent(reference(&a)))?;
            if (a.generation, a.state, a.turn) == (generation, AgentState::Working, mark.turn) && self.steps.heard(agent) == mark.heard {
                a.state = AgentState::Idle;
                self.b.update_agent(O, unit, &a)?;
            }
            Ok::<_, Error>(())
        })
    }

    /// The write step of a delivery accepted for `agent`'s `generation` and known unwritten
    /// (runtime.md 12.5 item 1): decided in one unit with its last check ([`Self::decide`]),
    /// then the prompt; the sidecar checks its record and whether the harness is busy.
    fn give(&self, side: &Side, key: &DeliveryKey, agent: &AgentId, generation: u32) -> Result<Handed, Error> {
        match self.decide(key, agent, generation)? {
            Write::Gone | Write::Hidden => self.end(side, key, Reason::NotIssued, Handed::NotIssued),
            Write::Wait => Ok(self.in_doubt(agent, Handed::InProgress)),
            Write::Text(text, mark) => self.prompt(side, key, agent, generation, &text, &mark),
        }
    }

    fn end(&self, side: &Side, key: &DeliveryKey, reason: Reason, h: Handed) -> Result<Handed, Error> {
        self.b.write(side, |unit| Ok::<_, Error>(self.chat.end_unconfirmed(unit, key.clone(), reason)?))?;
        Ok(h)
    }

    /// Gives a decided delivery to its agent's generation, and records what came back.
    fn prompt(&self, side: &Side, key: &DeliveryKey, agent: &AgentId, generation: u32, text: &str, mark: &Mark) -> Result<Handed, Error> {
        let out = self.runtime.prompt(&ActionId::delivery(key), agent, generation, text);
        if let Ok(Prompted::Turn(turn)) = out {
            self.confirm(side, key, agent, generation, turn)?;
            return Ok(Handed::Confirmed(turn));
        }
        self.unmark(agent, generation, mark)?;
        match out {
            Ok(Prompted::Turn(_)) => unreachable!("handled above"),
            Ok(Prompted::Busy) => Ok(self.in_doubt(agent, Handed::Busy)),
            Err(Fail::Unreachable) => Ok(self.in_doubt(agent, Handed::InProgress)),
            Err(Fail::Lost | Fail::NoConfirmation) => {
                self.b.write(side, |unit| Ok::<_, Error>(self.chat.reconciling(unit, key.clone())?))?;
                Ok(self.in_doubt(agent, Handed::Unconfirmed))
            }
            Err(Fail::Harness(_) | Fail::HarnessMissing) => self.end(side, key, Reason::NotIssued, Handed::NotIssued),
        }
    }

    /// The prompt started `turn`: the agent is working on it (its own machine's unit, only when
    /// the turn is above the row's), then the delivery is confirmed and bound to that turn
    /// (its side's unit).
    fn confirm(&self, side: &Side, key: &DeliveryKey, agent: &AgentId, generation: u32, turn: u32) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let mut now = self.row(B::view(unit), agent)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&now)))?;
            if now.generation == generation && now.state.running() && turn > now.turn {
                now.turn = turn;
                now.state = AgentState::Working;
                now.state_since = SystemTime::now();
                self.b.update_agent(O, unit, &now)?;
            }
            Ok::<_, Error>(())
        })?;
        let t = Turn { agent: agent.clone(), generation, n: turn };
        self.b.write(side, |unit| Ok::<_, Error>(self.chat.confirm(unit, key.clone(), t.clone(), workriver_chat::Confirm::Handed)?))
    }

    /// Reconciles every delivery in progress on this machine's sides (inputs.md 1.4): at the
    /// daemon's start, when a sidecar connects, at a turn's end or `idle`, and at the deadline
    /// (an accepted delivery answered `busy` is one of them). Each in its agent's step.
    pub fn reconcile_deliveries(&self) -> Result<Each<String, Handed>, Error> {
        let open = self.b.read(|view| {
            let mut open = Vec::new();
            for side in self.sides(view)? {
                for d in self.chat.in_progress(view, &side)? {
                    open.push((side.clone(), d));
                }
            }
            Ok::<_, Error>(open)
        })?;
        Ok(open.into_iter().map(|(side, d)| each("reconcile", format!("{}/{}", d.key.message, runtime::recipient_code(&d.key.recipient)), self.reconcile_one(&side, &d))).collect())
    }

    fn reconcile_one(&self, side: &Side, d: &workriver_chat::InProgress) -> Result<Handed, Error> {
        let key = &d.key;
        if !d.message_here {
            // Its input left P: chat ends it `input_lost` at the next step, whatever it is.
            self.b.write(side, |unit| Ok::<_, Error>(self.chat.reconciling(unit, key.clone())?))?;
            return Ok(Handed::NotIssued);
        }
        let Some((agent, generation)) = d.receipt.target.clone() else { return Ok(Handed::Nothing) };
        if !self.b.read(|view| Ok::<_, Error>(self.b.agent(O, view, &agent)?.is_some_and(|a| &a.machine == self.me())))? {
            return Ok(Handed::Nothing);
        }
        let _step = self.steps.take(&agent);
        // Another step may have settled it meanwhile.
        let still = self.b.read(|view| Ok::<_, Error>(self.chat.in_progress(view, side)?.into_iter().find(|i| &i.key == key)))?;
        let Some(d) = still else { return Ok(Handed::Nothing) };
        if d.receipt.target != Some((agent.clone(), generation)) {
            return Ok(Handed::Nothing);
        }
        let action = ActionId::delivery(key);
        let state = match self.runtime.asked(&agent, generation, &action) {
            Ok(s) => s,
            Err(_) => return Ok(self.in_doubt(&agent, Handed::InProgress)),
        };
        match state {
            ActionState::Done(Done::Prompted { turn }) => {
                self.confirm(side, key, &agent, generation, turn)?;
                Ok(Handed::Confirmed(turn))
            }
            ActionState::Done(Done::Failed(_)) => self.end(side, key, Reason::NotIssued, Handed::NotIssued),
            ActionState::Done(other) => Err(broken(format!("the delivery {action} is recorded as {other:?}"))),
            // Only accepted, or never received: the alive branch writes it now under 12.5.
            ActionState::Unknown | ActionState::Accepted => match self.runtime.live(&agent, generation) {
                Liveness::Alive(_) => self.give(side, key, &agent, generation),
                Liveness::Dead => self.end(side, key, Reason::NotIssued, Handed::NotIssued),
                Liveness::NotKnown => Ok(self.in_doubt(&agent, Handed::InProgress)),
            },
            // Possibly given: sent again, and the sidecar decides (it writes again only if
            // its harness deduplicates by the id); gone: `agent_gone`.
            ActionState::PossiblyIssued => self.again(side, key, &agent, generation),
        }
    }

    /// A delivery `possibly_issued`, in its agent's step: `agent_gone` when that generation is
    /// gone or known dead; in progress while it is lost or not known; then decided with its
    /// last check like a first write ([`Self::decide`]: in progress while a close is owed or
    /// its team is stopped, `no_echo` when the recipient may no longer read it); then sent
    /// again with the same id, and the sidecar applies inputs.md 1.3 (written again only where
    /// its harness deduplicates; else it answers that it may have been, and the receipt ends
    /// `no_echo`).
    fn again(&self, side: &Side, key: &DeliveryKey, agent: &AgentId, generation: u32) -> Result<Handed, Error> {
        let action = ActionId::delivery(key);
        let row = self.b.read(|view| Ok::<_, Error>(self.b.agent(O, view, agent)?))?;
        if row.as_ref().is_none_or(|a| a.generation != generation || a.state == AgentState::Stopped || a.accounted()) {
            return self.end(side, key, Reason::AgentGone, Handed::AgentGone);
        }
        if row.as_ref().is_some_and(|a| a.state == AgentState::Lost) {
            return Ok(self.in_doubt(agent, Handed::InProgress));
        }
        match self.runtime.live(agent, generation) {
            Liveness::Dead => return self.end(side, key, Reason::AgentGone, Handed::AgentGone),
            Liveness::NotKnown => return Ok(self.in_doubt(agent, Handed::InProgress)),
            Liveness::Alive(_) => {}
        }
        let (text, mark) = match self.decide(key, agent, generation)? {
            Write::Gone => return self.end(side, key, Reason::AgentGone, Handed::AgentGone),
            Write::Wait => return Ok(self.in_doubt(agent, Handed::InProgress)),
            // What the recipient may no longer read is not sent again, in any form.
            Write::Hidden => {
                self.b.write(side, |unit| Ok::<_, Error>(self.chat.reconciling(unit, key.clone())?))?;
                return self.end(side, key, Reason::NoEcho, Handed::NoEcho);
            }
            Write::Text(text, mark) => (text, mark),
        };
        let out = self.runtime.prompt(&action, agent, generation, &text);
        if let Ok(Prompted::Turn(turn)) = out {
            self.confirm(side, key, agent, generation, turn)?;
            return Ok(Handed::Confirmed(turn));
        }
        self.unmark(agent, generation, &mark)?;
        match out {
            Ok(Prompted::Turn(_)) => unreachable!("handled above"),
            Ok(Prompted::Busy) | Err(Fail::Unreachable | Fail::Lost) => Ok(self.in_doubt(agent, Handed::InProgress)),
            Err(Fail::NoConfirmation | Fail::Harness(_) | Fail::HarnessMissing) => {
                self.b.write(side, |unit| Ok::<_, Error>(self.chat.reconciling(unit, key.clone())?))?;
                self.end(side, key, Reason::NoEcho, Handed::NoEcho)
            }
        }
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
        let doing: Vec<Task> = work::doing_of(self.b, view, &a.id)?;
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
