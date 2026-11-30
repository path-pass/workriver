//! `agents` (code.md 4.3): the agents' rows, the machine's harnesses, the idle reminders, and
//! the agent runtime behind a trait.
//!
//! It owns `agent`, `machine_harness` and `reminder` (each a machine stream's; data.md 2 and
//! 6.2). Its commands are permissions.md T14-T17 (a worker's start by its teamlead, a stop of
//! a turn, a close, a resume); its reactions X8 (hand one message over), X10 (recover a
//! manager or teamlead), X11 (complete or fail a launch), X12 (managers), X13 (harnesses),
//! X14 (idle reminders), X18 (a sidecar's notices) and X25 (spawn a claimed launch), with
//! `agents`' part of X2 (close a stopped team's agents) and of the close's fence
//! (inputs.md 2.4); its read R12, and R3's harness rows.
//!
//! **An effect outside the database is a row** (code.md 2 rule 6). A process to spawn is an
//! agent row `starting` with no spawn of this daemon under way for its generation; a close to
//! carry out is a row whose close was accepted for its generation ([`Agent::fenced`]) and is
//! not yet accounted for. A function's return only says where to look: each reaction, run
//! again, finds the same work in the rows, and asks the runtime what an earlier run left
//! before it acts (inputs.md 1.3). Units of work never span a runtime call: accept, act,
//! record (code.md checklist row 7).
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
pub mod stand_in;
mod store;

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

pub use runtime::{ActionId, ActionState, CloseOutcome, Done, Fail, How, Launch, Live, Notice, Process, ProcessOutcome, Runtime, Spawned};
pub use store::{Agent, AgentState, AgentsChanged, By, Harness, Quota, Reminder};

use store::{Own, Port};
use workriver_chat::{Accept, Author, Chat, ChatStore, DeliveryKey, Inputs, Taken, Target as To, Turn};
use workriver_unit::{Backend, Fault, FaultKind, Side};

use crate::access::chat::{self as access_chat, Channel, Place, PlaceFacts, Recipient, Scope};
use crate::access::{self, AccessStore, Action, AgentRef, AgentRow, BlindTask, Bound, Caller, End, Error, Principal, Role, Target, authorize};
use crate::ids::{AgentId, Fresh, InputId, IntentId, MachineId, ProjectId};
use crate::projects::{self, Here, MachineState, Model, ProjectState, ProjectsStore};
use crate::work::{self, AgentFacts, Life, TeamState, WorkStore};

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

/// What `agents` needs of modules not built yet, in the operation's view.
pub trait Others<B: Backend>: Send + Sync {
    /// `sync`: project state is current (inputs.md 1.6).
    fn current(&self, view: &B::View<'_>) -> Result<bool, Fault>;
    /// `work` and `inputs`: the agent waits on the user: a gate of its task is waiting, or
    /// an approval of it is pending (runtime.md 6).
    fn waits_on_user(&self, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault>;
}

/// The spawns this daemon has under way: its own state, not a record (a restarted daemon
/// has none, and finds what an earlier one left by asking the runtime).
#[derive(Default)]
pub struct UnderWay(Mutex<HashSet<(AgentId, u32)>>);

impl UnderWay {
    fn take(&self, key: (AgentId, u32)) -> Option<Spawning<'_>> {
        let fresh = self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(key.clone());
        // Made only when taken: its drop gives the key back.
        if fresh { Some(Spawning { of: self, key }) } else { None }
    }

    fn has(&self, key: &(AgentId, u32)) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).contains(key)
    }
}

/// A spawn under way; it is no longer when this is dropped.
struct Spawning<'a> {
    of: &'a UnderWay,
    key: (AgentId, u32),
}

impl Drop for Spawning<'_> {
    fn drop(&mut self) {
        self.of.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.key);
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
    pub under_way: &'a UnderWay,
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

/// An agent as a target names it.
pub fn reference(a: &Agent) -> AgentRef {
    AgentRef { id: a.id.clone(), role: a.role, project: a.project.clone(), intent: a.intent.clone(), generation: a.generation, machine: a.machine.clone() }
}

/// An agent as `work` needs to know it.
pub fn work_facts(a: &Agent) -> AgentFacts {
    let life = match a.state {
        AgentState::Starting => Life::Starting,
        AgentState::Idle | AgentState::Working | AgentState::Blocked | AgentState::WaitingQuota => Life::Running,
        AgentState::Stopped => Life::Stopped,
        AgentState::Lost => Life::Lost,
        AgentState::Closed => Life::Closed { by_human: a.closed_by == Some(By::Human), at_try: a.closed_try },
    };
    AgentFacts { agent: reference(a), life, asked: Model { harness: a.harness.clone(), model: a.model.clone() }, runs_model: a.runs_model.clone() }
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
    }
}

/// Claims a new generation of `a` in the caller's unit: its row `starting`, and the tokens of
/// every earlier generation ended (runtime.md 4.1). The spawn is X25's.
fn new_generation<B: AgentsStore + AccessStore>(b: &B, unit: &mut B::Unit<'_>, mut a: Agent) -> Result<Agent, Error> {
    a.generation = after(a.generation, "the agent's generation")?;
    a.turn = 0;
    a.state = AgentState::Starting;
    a.state_since = SystemTime::now();
    a.start_error = None;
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
/// start counter then; a row still `starting` is `closed` there and then, so the launch's
/// own completion cannot succeed, and its tokens end.
fn fence<B: AgentsStore + AccessStore + WorkStore + ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, mut a: Agent, by: By) -> Result<Agent, Error> {
    a.closed_try = start_try(b, B::view(unit), &a)?;
    a.closed_by = Some(by);
    a.closed_generation = Some(a.generation);
    a.close_outcome = None;
    if a.state == AgentState::Starting {
        a.state = AgentState::Closed;
        a.state_since = SystemTime::now();
        access::end(b, unit, &a.id, End::Closed)?;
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
/// generation of `agent`. Spawns nothing: X25 finds the claim. Returns its id.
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
/// once it is accounted for; none while it is not, or when that generation was not closed.
pub fn close_outcome<B: AgentsStore>(b: &B, view: &B::View<'_>, agent: &AgentId, generation: u32) -> Result<Option<String>, Fault> {
    Ok(b.agent(O, view, agent)?.filter(|a| a.closed_generation == Some(generation) && a.generation == generation).and_then(|a| a.close_outcome))
}

/// What an accepted close found (inputs.md 2.4's table, for `close`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseAccepted {
    /// The fence is down for that generation. For a manager the user closed, the project
    /// and its start counter, for X24 in the project's own unit (a second transaction).
    Fenced { manager_closed: Option<(ProjectId, i64)> },
    /// It was already closed.
    AlreadyClosed,
    /// No such agent on this machine: `no_target`.
    NoTarget,
    /// It has moved to a newer generation: `agent_restarted`. Nothing changed.
    Restarted,
}

/// The agent's part of a close's acceptance, in the accepting unit (opened for this machine
/// `me`): the agent exists here and is that generation, or is already closed; then the fence.
/// `inputs` calls it for the user's close (W29, X5) and `agents` for the teamlead's (T16).
pub fn accept_close<B: AgentsStore + AccessStore + WorkStore + ProjectsStore>(b: &B, unit: &mut B::Unit<'_>, me: &MachineId, agent: &AgentId, generation: u32, by: By) -> Result<CloseAccepted, Error> {
    let Some(a) = b.agent(O, B::view(unit), agent)?.filter(|a| &a.machine == me) else { return Ok(CloseAccepted::NoTarget) };
    if a.state == AgentState::Closed {
        return Ok(CloseAccepted::AlreadyClosed);
    }
    if a.generation != generation {
        return Ok(CloseAccepted::Restarted);
    }
    if a.fenced() {
        return Ok(CloseAccepted::Fenced { manager_closed: None });
    }
    let human = by == By::Human;
    let a = fence(b, unit, a, by)?;
    let manager_closed = (human && a.role == Role::Manager).then(|| a.closed_try.map(|t| (a.project.clone(), t))).flatten();
    Ok(CloseAccepted::Fenced { manager_closed })
}

/// `access`' facts of an agent's binding, from `agents`' rows (and `work`'s blind review and
/// `projects`' machines): `node` hands it to every caller.
pub struct AccessFacts<'a, B> {
    pub b: &'a B,
}

impl<B: AgentsStore + WorkStore + ProjectsStore> access::Facts<B> for AccessFacts<'_, B> {
    fn agent(&self, view: &B::View<'_>, id: &AgentId) -> Result<Option<AgentRow>, Fault> {
        Ok(self.b.agent(O, view, id)?.map(|a| AgentRow { agent: reference(&a), closed: a.state == AgentState::Closed }))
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
/// behaviour test's columns stay.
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

// --- the commands and reactions ---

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
    /// The row was no longer `starting` when it came up (a close took the claim): the
    /// process was ended and accounted for.
    Ended,
    /// A spawn of this daemon is under way for it.
    UnderWay,
    /// The runtime does not answer, or did not say: still `starting`; run again.
    InDoubt,
    /// An earlier spawn may have been made and nothing of it is up: a new generation is
    /// claimed, to be spawned on the next run.
    Reclaimed(u32),
}

/// What a carried-out close came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Closing {
    Closed(CloseOutcome),
    /// The runtime did not answer or did not say: still owed; run again.
    InDoubt,
}

/// What a stop came to when it was dispatched (X6 for a stop).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopping {
    /// That turn is not the running one, or the generation is older: nothing is sent; the
    /// result is `already_ended`.
    AlreadyEnded,
    /// Sent with this action id; whether it stopped the turn is that turn's end.
    Issued(ActionId),
    /// Sent, and no answer said so: whether it was written is not known (`asked` tells).
    InDoubt(ActionId),
}

/// What a hand-over came to (X8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handed {
    /// Nothing waits, or the agent is not idle, or a delivery to it is in progress.
    Nothing,
    /// The side would not take it up: `not_accepted` with chat's code, or no receipt yet.
    Refused,
    /// Given; the runtime confirmed the turn it started.
    Confirmed(u32),
    /// Given and no confirmation came: `unconfirmed`, to reconcile.
    Unconfirmed,
    /// Known not given (the harness refused it, or it is gone): `unconfirmed`, `not_issued`.
    NotIssued,
    /// The sidecar does not answer: the receipt stays `accepted`, "in progress".
    InProgress,
}

/// What a notice was recorded as (X18).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recorded {
    /// Written; with the evidence it carries for `inputs` (an echo, a turn's end).
    Written { evidence: Vec<Notice> },
    /// Dropped, with why (permissions.md 7.1): not the connection bound to that agent and
    /// generation, not its present generation, or the agent is closed.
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
    pub subject: AgentId,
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

    /// T14 `agent start NAME --harness H [--model M] [--dir D]`: the teamlead, in its intent;
    /// the team working; the harness installed on this machine (else refused with the list of
    /// what is); the name free in the intent. Writes the worker's row `starting`, the launch's
    /// claim; X25 spawns it. Assigns no task.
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
            if let Some(m) = &new.model {
                nonempty("the model", m)?;
            }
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
    /// `stopped` and not closed. A new generation `starting`, resuming its session; the
    /// earlier generation's tokens end. Returns the new generation.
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
    /// origin `local`) is `inputs`'; until then the command dispatches at once.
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

    /// X6 for a stop (inputs.md 2.4): the exact target checked again against the row, then
    /// the runtime. The turn's end that names this action is the evidence that it stopped.
    pub fn dispatch_stop(&self, action: &ActionId, id: &AgentId, generation: u32, turn: u32) -> Result<Stopping, Error> {
        let a = self.b.read(|view| self.row(view, id))?;
        let running = matches!(a.state, AgentState::Working | AgentState::Blocked) && a.turn == turn;
        if a.generation != generation || !running {
            return Ok(Stopping::AlreadyEnded);
        }
        match self.runtime.interrupt(action, id, generation, turn) {
            Ok(()) => Ok(Stopping::Issued(action.clone())),
            Err(_) => Ok(Stopping::InDoubt(action.clone())),
        }
    }

    /// T16 `agent close --generation G`: the teamlead, a worker of its intent; that
    /// generation, or already closed (an older one is refused: the teamlead never saw the
    /// newer). Writes the fence; the close itself is carried out by
    /// [`Agents::carry_out_closes`], which finds it in the row. OPEN: the teamlead's own
    /// receipt (X23) is `inputs`'.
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
                CloseAccepted::NoTarget => Err(Error::Invalid(format!("{row}: agent {id} is not on this machine"))),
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

    // --- X25 and X11: launches ---

    /// X25 then X11, for every claim of this machine: an agent row `starting` with no spawn
    /// of this daemon under way for its generation, its team (if any) not `stopped`. What an
    /// earlier run left is asked of the runtime first, so no launch is spawned twice and none
    /// is lost. Safe to run again.
    pub fn spawn_claimed(&self) -> Result<Vec<(AgentId, Launched)>, Error> {
        let claims = self.b.read(|view| {
            let mut out = Vec::new();
            for a in self.b.in_states(O, view, self.me(), &[AgentState::Starting])? {
                if let Some(i) = &a.intent
                    && work::team(self.b, view, i, self.me())?.is_some_and(|t| t.state == TeamState::Stopped)
                {
                    continue;
                }
                out.push(a);
            }
            Ok::<_, Error>(out)
        })?;
        let mut out = Vec::new();
        for a in claims {
            let id = a.id.clone();
            out.push((id, self.launch(a)?));
        }
        Ok(out)
    }

    fn launch(&self, a: Agent) -> Result<Launched, Error> {
        let Some(_spawning) = self.under_way.take((a.id.clone(), a.generation)) else { return Ok(Launched::UnderWay) };
        let action = ActionId::spawn(&a.id, a.generation);
        match self.runtime.asked(&action) {
            Err(_) => return Ok(Launched::InDoubt),
            Ok(ActionState::Done(Done::Spawned(s))) => return self.complete(&a, Ok(s)),
            Ok(ActionState::Done(Done::Failed(e))) => return self.complete(&a, Err(Fail::Harness(e))),
            Ok(ActionState::Done(other)) => return Err(broken(format!("the launch {action} is recorded as {other:?}"))),
            Ok(ActionState::PossiblyIssued) => {
                return match self.runtime.live(&a.id, a.generation) {
                    Ok(true) => self.complete(&a, Ok(Spawned::default())),
                    Ok(false) => self.reclaim(&a),
                    Err(_) => Ok(Launched::InDoubt),
                };
            }
            Ok(ActionState::Unknown | ActionState::Accepted) => {}
        }
        let launch = self.b.write(&self.mine(), |unit| {
            let view = B::view(unit);
            let now = self.row(view, &a.id)?;
            authorize(&Principal::workriver(), Action::SpawnLaunch, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Starting || now.generation != a.generation {
                return Ok(None);
            }
            let approvals = projects::approvals_for(self.b, view, &a.project, self.me())?;
            let agent_token = access::issue(self.b, unit, &Bound::Agent { agent: a.id.clone(), generation: a.generation })?;
            let sidecar_token = access::issue(self.b, unit, &Bound::Sidecar { agent: a.id.clone(), generation: a.generation })?;
            Ok::<_, Error>(Some(Launch {
                agent: a.id.clone(),
                generation: a.generation,
                role: a.role,
                project: a.project.clone(),
                intent: a.intent.clone(),
                name: a.name.clone(),
                harness: a.harness.clone(),
                model: a.model.clone(),
                dir: a.dir.clone(),
                approvals,
                resume: a.session.clone(),
                agent_token: agent_token.expose().to_string(),
                sidecar_token: sidecar_token.expose().to_string(),
            }))
        })?;
        let Some(launch) = launch else { return Ok(Launched::InDoubt) };
        match self.runtime.spawn(&action, &launch) {
            Ok(s) => self.complete(&a, Ok(s)),
            Err(f @ (Fail::Harness(_) | Fail::HarnessMissing)) => self.complete(&a, Err(f)),
            Err(Fail::Unreachable | Fail::Lost | Fail::NoConfirmation) => Ok(Launched::InDoubt),
        }
    }

    /// A spawn that may have been made and is not up: a new generation is claimed. The old
    /// one's tokens end with it.
    fn reclaim(&self, a: &Agent) -> Result<Launched, Error> {
        self.b.write(&self.mine(), |unit| {
            let now = self.row(B::view(unit), &a.id)?;
            if now.state != AgentState::Starting || now.generation != a.generation {
                return Ok(Launched::InDoubt);
            }
            Ok(Launched::Reclaimed(new_generation(self.b, unit, now)?.generation))
        })
    }

    /// X11: completes or fails the launch of `a`'s generation, only while its row is still
    /// `starting` for it. On success the agent is idle; on failure `stopped`, with the
    /// harness's error as it is (and a missing harness's row updated). A teamlead's team
    /// follows (`work::launched`). A spawn that returns to a row no longer `starting` is ended
    /// and accounted for in the close's outcome.
    fn complete(&self, a: &Agent, outcome: Result<Spawned, Fail>) -> Result<Launched, Error> {
        let p = Principal::workriver();
        let me = self.me();
        let done = self.b.write(&self.mine(), |unit| {
            let view = B::view(unit);
            let mut now = self.row(view, &a.id)?;
            authorize(&p, Action::CompleteLaunch, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Starting || now.generation != a.generation {
                return Ok(None);
            }
            now.state_since = SystemTime::now();
            let launched = match &outcome {
                Ok(s) => {
                    now.state = AgentState::Idle;
                    now.start_error = None;
                    now.runs_model = s.runs_model.clone().or(now.runs_model.take());
                    now.runs_version = s.runs_version.clone().or(now.runs_version.take());
                    now.session = s.session.clone().or(now.session.take());
                    Launched::Up
                }
                Err(f) => {
                    now.state = AgentState::Stopped;
                    now.start_error = Some(f.to_string());
                    if *f == Fail::HarnessMissing
                        && let Some(h) = self.b.harnesses(O, view, me)?.into_iter().find(|h| h.harness == now.harness)
                    {
                        self.b.put_harness(O, unit, &Harness { path: None, version: None, seen_at: SystemTime::now(), ..h })?;
                    }
                    Launched::Failed(f.to_string())
                }
            };
            self.b.update_agent(O, unit, &now)?;
            if now.role == Role::Teamlead
                && let Some(i) = &now.intent
            {
                let why = outcome.as_ref().err().map(Fail::to_string);
                work::launched(self.b, unit, &p, me, i, why.as_deref().map_or(Ok(()), Err))?;
            }
            Ok::<_, Error>(Some(launched))
        })?;
        if let Some(l) = done {
            return Ok(l);
        }
        // The claim was taken by a close: what came up is ended before the close counts.
        let ended = match outcome {
            Ok(_) => match self.runtime.close(&ActionId::close(&a.id, a.generation), &a.id, a.generation) {
                Ok(o) => o,
                Err(_) => return Ok(Launched::InDoubt),
            },
            Err(_) => CloseOutcome::default(),
        };
        self.record_closed(&a.id, a.generation, &ended)?;
        Ok(Launched::Ended)
    }

    // --- closes ---

    /// `agents`' part of X2's second target: each agent `work` named of a `stopped` team gets
    /// the fence, closed by workriver. Run again, it fences none twice.
    pub fn close_for_stopped(&self, ids: &[AgentId]) -> Result<(), Error> {
        let p = Principal::workriver();
        for id in ids {
            self.b.write(&self.mine(), |unit| {
                let view = B::view(unit);
                let a = self.row(view, id)?;
                authorize(&p, Action::StopTeam, &Target::agent(reference(&a)))?;
                if a.state == AgentState::Closed || a.fenced() || &a.machine != self.me() {
                    return Ok(());
                }
                let Some(i) = &a.intent else { return Ok(()) };
                if !work::team(self.b, view, i, self.me())?.is_some_and(|t| t.state == TeamState::Stopped) {
                    return Ok(());
                }
                fence(self.b, unit, a, By::Workriver)?;
                Ok::<_, Error>(())
            })?;
        }
        Ok(())
    }

    /// Carries out every close owed on this machine: a row whose close was accepted for its
    /// generation and is not accounted for, with no spawn of this daemon under way for it (a
    /// spawn that returns is ended by X11). The runtime's close is idempotent on its exact
    /// generation, so a close run again after a crash ends nothing twice.
    pub fn carry_out_closes(&self) -> Result<Vec<(AgentId, Closing)>, Error> {
        let owed = self.b.read(|view| Ok::<_, Error>(self.b.closes_owed(O, view, self.me())?))?;
        let mut out = Vec::new();
        for a in owed.into_iter().filter(|a| !self.under_way.has(&(a.id.clone(), a.generation))) {
            let closing = match self.runtime.close(&ActionId::close(&a.id, a.generation), &a.id, a.generation) {
                Ok(o) => {
                    self.record_closed(&a.id, a.generation, &o)?;
                    Closing::Closed(o)
                }
                Err(_) => Closing::InDoubt,
            };
            out.push((a.id, closing));
        }
        Ok(out)
    }

    /// Records a close of `generation` as accounted for: `closed`, its outcome, its tokens
    /// ended. A close nobody accepted (the sidecar's own `closed`) is written as workriver's.
    fn record_closed(&self, id: &AgentId, generation: u32, outcome: &CloseOutcome) -> Result<(), Error> {
        self.b.write(&self.mine(), |unit| {
            let mut a = self.row(B::view(unit), id)?;
            if a.generation != generation || a.close_outcome.is_some() {
                return Ok(());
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
            access::end(self.b, unit, id, End::Closed)?;
            Ok(())
        })
    }

    // --- X10, X12 ---

    /// X10: recovers each manager or teamlead of this machine whose process died (`stopped`)
    /// and that nobody closed: a new generation, to be spawned by X25. A teamlead only while
    /// its team is `working` and its last start did not fail (that one is left to `intent
    /// start-again`); a manager only while its project is open and this machine serves the
    /// page. A worker is not recovered: its teamlead decides.
    pub fn recover(&self) -> Result<Vec<AgentId>, Error> {
        let p = Principal::workriver();
        let dead = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &[AgentState::Stopped])?))?;
        let mut out = Vec::new();
        for d in dead.into_iter().filter(|a| a.role != Role::Worker) {
            let recovered = self.b.write(&self.mine(), |unit| {
                let view = B::view(unit);
                let a = self.row(view, &d.id)?;
                authorize(&p, Action::RecoverAgent, &Target::agent(reference(&a)))?;
                if a.state != AgentState::Stopped || a.fenced() || a.generation != d.generation {
                    return Ok(false);
                }
                let may = match (&a.role, &a.intent) {
                    (Role::Teamlead, Some(i)) => work::team(self.b, view, i, self.me())?.is_some_and(|t| t.state == TeamState::Working && t.fail_reason.is_none()),
                    (Role::Manager, None) => {
                        projects::serving(self.b, view, self.here)? && projects::project(self.b, view, &a.project)?.is_some_and(|pr| projects::manager_wanted(&pr))
                    }
                    _ => false,
                };
                if may {
                    new_generation(self.b, unit, a)?;
                }
                Ok::<_, Error>(may)
            })?;
            if recovered {
                out.push(d.id);
            }
        }
        Ok(out)
    }

    /// X12, the start: on the page machine while it serves, each open project's manager is
    /// claimed unless the user closed it and has not started it again (`manager_closed_try`
    /// not below `start_try`, and its own row's `closed_try` likewise). A new manager row, or
    /// a new generation of a closed one; one that runs, starts or died is left to itself and
    /// to X10.
    pub fn start_managers(&self) -> Result<Vec<AgentId>, Error> {
        let p = Principal::workriver();
        let me = self.me();
        let open = self.b.read(|view| Ok::<_, Error>(projects::open_projects_here(self.b, view)?))?;
        let mut out = Vec::new();
        for project in open {
            let claimed: Option<AgentId> = self.b.write(&self.mine(), |unit| -> Result<Option<AgentId>, Error> {
                let view = B::view(unit);
                authorize(&p, Action::StartStopManagers, &Target::project(&project.id))?;
                let Some(pr) = projects::project(self.b, view, &project.id)? else { return Ok(None) };
                if !projects::serving(self.b, view, self.here)? || pr.state != ProjectState::Open || !projects::manager_wanted(&pr) {
                    return Ok(None);
                }
                match self.b.manager(O, view, &pr.id, me)? {
                    None => {
                        let dir = projects::manager_dir(self.data, &pr.id).display().to_string();
                        let a = new_agent(AgentId::new(), me, &pr.id, None, Role::Manager, "manager", &pr.manager, dir, By::Workriver);
                        self.b.insert_agent(O, unit, &a)?;
                        Ok(Some(a.id))
                    }
                    Some(m) if m.state == AgentState::Closed && m.close_outcome.is_some() => {
                        if m.closed_by == Some(By::Human) && m.closed_try.is_some_and(|t| t >= pr.start_try) {
                            return Ok(None);
                        }
                        let m = Agent { harness: pr.manager.harness.clone(), model: pr.manager.model.clone(), ..m };
                        Ok(Some(new_generation(self.b, unit, m)?.id))
                    }
                    Some(_) => Ok(None),
                }
            })?;
            out.extend(claimed);
        }
        Ok(out)
    }

    /// X12, the stop: the managers of this machine are closed by workriver: all of them when
    /// the page service stops (`all`), else those of a project that is no longer open. Writes
    /// the fence; [`Agents::carry_out_closes`] carries the closes out.
    pub fn stop_managers(&self, all: bool) -> Result<Vec<AgentId>, Error> {
        let p = Principal::workriver();
        let live = self.b.read(|view| {
            let states = [AgentState::Starting, AgentState::Idle, AgentState::Working, AgentState::Blocked, AgentState::WaitingQuota, AgentState::Lost, AgentState::Stopped];
            Ok::<_, Error>(self.b.in_states(O, view, self.me(), &states)?.into_iter().filter(|a| a.role == Role::Manager && !a.fenced()).collect::<Vec<_>>())
        })?;
        let mut out = Vec::new();
        for m in live {
            let fenced = self.b.write(&self.mine(), |unit| {
                let view = B::view(unit);
                let a = self.row(view, &m.id)?;
                authorize(&p, Action::StartStopManagers, &Target::agent(reference(&a)))?;
                let open = projects::project(self.b, view, &a.project)?.is_some_and(|pr| pr.state == ProjectState::Open);
                if a.fenced() || a.state == AgentState::Closed || (!all && open) {
                    return Ok(false);
                }
                fence(self.b, unit, a, By::Workriver)?;
                Ok::<_, Error>(true)
            })?;
            if fenced {
                out.push(m.id);
            }
        }
        Ok(out)
    }

    /// At the daemon's start (runtime.md 7): an agent recorded as running whose sidecar is not
    /// up is `stopped` (known dead); one the runtime cannot answer for is `lost`.
    pub fn check_running(&self) -> Result<Vec<(AgentId, AgentState)>, Error> {
        let states = [AgentState::Idle, AgentState::Working, AgentState::Blocked, AgentState::WaitingQuota, AgentState::Lost];
        let rows = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &states)?))?;
        let mut out = Vec::new();
        for a in rows {
            let to = match self.runtime.live(&a.id, a.generation) {
                Ok(true) if a.state == AgentState::Lost => AgentState::Idle,
                Ok(true) => continue,
                Ok(false) => AgentState::Stopped,
                Err(_) if a.state == AgentState::Lost => continue,
                Err(_) => AgentState::Lost,
            };
            let changed = self.b.write(&self.mine(), |unit| {
                let mut now = self.row(B::view(unit), &a.id)?;
                if now.generation != a.generation || now.state != a.state {
                    return Ok(false);
                }
                now.state = to;
                now.state_since = SystemTime::now();
                self.b.update_agent(O, unit, &now)?;
                Ok::<_, Error>(true)
            })?;
            if changed {
                out.push((a.id, to));
            }
        }
        Ok(out)
    }

    // --- X18: a sidecar's notices ---

    /// X18: records a notice of the sidecar `c`, which must be bound to that agent and
    /// generation on the connection that sent `hello`, the generation the present one and
    /// the agent not closed (permissions.md 7.1); else it is dropped, with why. A turn's end
    /// also settles the delivery it names, in that delivery's side; an echo confirms it.
    pub fn notice(&self, c: &Caller<'_, B>, agent: &AgentId, notice: &Notice) -> Result<Recorded, Error> {
        let action = match notice {
            Notice::State { .. } | Notice::Runs { .. } | Notice::Quota { .. } | Notice::Gone => Action::SidecarState,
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
            Ok::<_, Error>(Ok(a))
        })?;
        let a = match bound {
            Ok(a) => a,
            Err(why) => return Ok(Recorded::Dropped(why)),
        };
        let generation = a.generation;
        let mut evidence = Vec::new();
        match notice {
            Notice::State { state, turn } => self.update(&a, |r| {
                let to = match state {
                    Live::Idle => AgentState::Idle,
                    Live::Working => AgentState::Working,
                    Live::Blocked => AgentState::Blocked,
                };
                if r.state == AgentState::Starting || r.state == AgentState::Closed {
                    return false;
                }
                if r.state != to {
                    r.state_since = SystemTime::now();
                }
                r.state = to;
                r.turn = r.turn.max(*turn);
                true
            })?,
            Notice::Runs { model, version, session } => self.update(&a, |r| {
                r.runs_model = model.clone().or(r.runs_model.take());
                r.runs_version = version.clone().or(r.runs_version.take());
                r.session = session.clone().or(r.session.take());
                true
            })?,
            Notice::Gone => self.update(&a, |r| {
                if r.state == AgentState::Closed {
                    return false;
                }
                r.state = AgentState::Stopped;
                r.state_since = SystemTime::now();
                true
            })?,
            Notice::Quota { until } => self.quota(&a, until.as_deref())?,
            Notice::Closed { outcome } => self.record_closed(agent, generation, outcome)?,
            Notice::Echo { action, turn } => {
                if let Some(key) = action.delivery_key() {
                    self.confirm(&a, &key, *turn)?;
                }
                evidence.push(notice.clone());
            }
            Notice::TurnEnded { turn, started_by, posts, .. } => {
                self.update(&a, |r| {
                    if r.state == AgentState::Closed || r.state == AgentState::Starting {
                        return false;
                    }
                    r.turn = r.turn.max(*turn);
                    if matches!(r.state, AgentState::Working | AgentState::Blocked) {
                        r.state = AgentState::Idle;
                        r.state_since = SystemTime::now();
                    }
                    true
                })?;
                let by = started_by.as_ref().and_then(ActionId::delivery_key);
                if let Some(key) = &by {
                    let side = self.delivery_side(&a, key);
                    let t = Turn { agent: agent.clone(), generation, n: *turn };
                    self.b.write(&side, |unit| Ok::<_, Error>(self.chat.turn_ended(unit, t.clone(), Some(key.clone()), *posts)?))?;
                }
                evidence.push(notice.clone());
            }
        }
        Ok(Recorded::Written { evidence })
    }

    /// Changes `a`'s row in a unit of this machine, if it is still that generation and `f`
    /// says so.
    fn update(&self, a: &Agent, f: impl Fn(&mut Agent) -> bool) -> Result<(), Error> {
        let p = Principal::workriver();
        self.b.write(&self.mine(), |unit| {
            let mut now = self.row(B::view(unit), &a.id)?;
            authorize(&p, Action::RecordSidecarNotice, &Target::agent(reference(&now)))?;
            // A notice never touches a closed row: a close may have committed since it was bound.
            if now.generation != a.generation || now.state == AgentState::Closed || !f(&mut now) {
                return Ok(());
            }
            self.b.update_agent(O, unit, &now)?;
            Ok(())
        })
    }

    /// Quota exhausted (runtime.md 6): recorded and shown, nothing else. The agent is
    /// `waiting_quota`; the machine's harness row has the quota; a message tells the one who
    /// decides: in the agent's task's thread to the teamlead (an agent with no task: the
    /// intent's channel, to the teamlead, or to the manager for the teamlead itself; a
    /// manager: the project's channel, to the user).
    fn quota(&self, a: &Agent, until: Option<&str>) -> Result<(), Error> {
        let me = self.me();
        self.b.write(&self.mine(), |unit| {
            let mut now = self.row(B::view(unit), &a.id)?;
            authorize(&Principal::workriver(), Action::RecordSidecarNotice, &Target::agent(reference(&now)))?;
            if now.generation != a.generation || now.state == AgentState::Closed || now.state == AgentState::WaitingQuota {
                return Ok(());
            }
            let harness = self.b.harnesses(O, B::view(unit), me)?.into_iter().find(|h| h.harness == now.harness);
            let (place, to) = self.place_for(B::view(unit), &now, Recipient::Teamlead)?;
            now.state = AgentState::WaitingQuota;
            now.state_since = SystemTime::now();
            now.quota_until = until.map(str::to_string);
            self.b.update_agent(O, unit, &now)?;
            if let Some(h) = harness {
                self.b.put_harness(O, unit, &Harness { quota: Quota::Exhausted, quota_until: now.quota_until.clone(), quota_seen_at: Some(SystemTime::now()), ..h })?;
            }
            let text = match until {
                Some(t) => format!("Agent {} ({}) is waiting for quota until {t}.", now.name, now.id),
                None => format!("Agent {} ({}) is waiting for quota.", now.name, now.id),
            };
            self.post(unit, &place, to, &text, &now)?;
            Ok::<_, Error>(())
        })
    }

    /// Where a notice about `a` goes and to whom: its doing task's thread to `role`; with no
    /// task the intent's channel (to the manager when `a` is the teamlead and `role` is the
    /// teamlead); a manager's, the project's channel to the user.
    fn place_for(&self, view: &B::View<'_>, a: &Agent, role: Recipient) -> Result<(Place, Recipient), Error> {
        let Some(intent) = &a.intent else { return Ok((Place::main(Channel::Project(a.project.clone())), Recipient::Human)) };
        let channel = Channel::Intent(intent.clone());
        let to = if a.role == Role::Teamlead && role == Recipient::Teamlead { Recipient::Manager } else { role };
        Ok(match work::doing_of(self.b, view, &a.id)?.into_iter().next() {
            Some(t) if !(a.role == Role::Teamlead && to == Recipient::Manager) => (Place::thread(channel, t.thread_root), to),
            _ => (Place::main(channel), to),
        })
    }

    /// A system message about `a` in `place` to `to`, in the caller's unit (this machine's
    /// side: it takes no `ord`).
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

    /// The side a delivery to `a` is receipted on: the page machine's for a manager, its own
    /// machine's otherwise (chat.md 3.2).
    fn delivery_side(&self, a: &Agent, key: &DeliveryKey) -> Side {
        match (&key.recipient, a.role) {
            (Recipient::Manager, _) | (_, Role::Manager) => Side::Project,
            _ => self.mine(),
        }
    }

    /// X8 for every idle agent of this machine: hands one waiting message over to each.
    pub fn hand_over(&self) -> Result<Vec<(AgentId, Handed)>, Error> {
        let idle = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &[AgentState::Idle])?))?;
        let mut out = Vec::new();
        for a in idle.into_iter().filter(|a| !a.fenced()) {
            let h = self.hand_one(&a.id)?;
            out.push((a.id, h));
        }
        Ok(out)
    }

    /// X8 for one agent: the next waiting message on its side, accepted in that side's unit
    /// with its scope asked again there (one delivery in progress per agent, chat.md 3.2),
    /// then prompted outside any unit, then the confirmation recorded.
    pub fn hand_one(&self, id: &AgentId) -> Result<Handed, Error> {
        let inputs = |view: &B::View<'_>| -> Result<Inputs, Error> { Ok(if self.others.current(view)? { Inputs::Open } else { Inputs::Held }) };
        let next = self.b.read(|view| {
            let a = self.row(view, id)?;
            if a.state != AgentState::Idle || a.fenced() || &a.machine != self.me() {
                return Ok(None);
            }
            let scope = self.scope(view, &a)?;
            Ok::<_, Error>(self.chat.next_for(view, &scope, inputs(view)?)?.map(|p| (a, p)))
        })?;
        let Some((a, pending)) = next else { return Ok(Handed::Nothing) };
        let side = self.delivery_side(&a, &pending.key);
        let taken = self.b.write(&side, |unit| {
            let view = B::view(unit);
            let now = self.row(view, id)?;
            authorize(&Principal::workriver(), Action::HandMessage, &Target::agent(reference(&now)))?;
            if now.state != AgentState::Idle || now.generation != a.generation || now.fenced() {
                return Ok(Taken::Later);
            }
            let scope = self.scope(view, &now)?;
            let held = inputs(view)?;
            Ok::<_, Error>(self.chat.accept(unit, pending.key.clone(), Some(To { scope: &scope, generation: now.generation }), Accept::Accepted, held)?)
        })?;
        match taken {
            Taken::Accepted => {}
            Taken::NotAccepted(_) => return Ok(Handed::Refused),
            Taken::Already(_) | Taken::Later => return Ok(Handed::Nothing),
        }
        let text = self.b.read(|view| self.form(view, &a, &pending.key))?;
        self.prompt(&a, &pending.key, &text)
    }

    /// The agent's chat scope, from its row and the blind review it holds (chat.md 5).
    fn scope(&self, view: &B::View<'_>, a: &Agent) -> Result<Scope, Error> {
        let blind = work::blind_task(self.b, view, &a.id)?;
        access_chat::scope_of(self.b, view, &reference(a), blind.as_ref())
    }

    /// The one form a message is given in (chat.md 3.2), the author's role from workriver's
    /// records.
    fn form(&self, view: &B::View<'_>, a: &Agent, key: &DeliveryKey) -> Result<String, Error> {
        let scope = self.scope(view, a)?;
        let m = self.chat.full(view, &scope, key.message.clone())?;
        let role = match &m.author {
            Author::Agent(by) => self.b.agent(O, view, by)?.map(|r| r.role),
            _ => None,
        };
        Ok(m.form(role))
    }

    /// Gives an accepted delivery to its agent's generation, and records what came back.
    fn prompt(&self, a: &Agent, key: &DeliveryKey, text: &str) -> Result<Handed, Error> {
        let side = self.delivery_side(a, key);
        match self.runtime.prompt(&ActionId::delivery(key), &a.id, a.generation, text) {
            Ok(turn) => {
                self.confirm(a, key, turn)?;
                Ok(Handed::Confirmed(turn))
            }
            Err(Fail::Unreachable) => Ok(Handed::InProgress),
            Err(Fail::Lost | Fail::NoConfirmation) => {
                self.b.write(&side, |unit| Ok::<_, Error>(self.chat.reconciling(unit, key.clone())?))?;
                Ok(Handed::Unconfirmed)
            }
            Err(Fail::Harness(_) | Fail::HarnessMissing) => {
                self.b.write(&side, |unit| Ok::<_, Error>(self.chat.end_unconfirmed(unit, key.clone(), workriver_chat::Reason::NotIssued)?))?;
                Ok(Handed::NotIssued)
            }
        }
    }

    /// The prompt started `turn`: the agent is working on it (its own machine's unit, first,
    /// so that nothing else is handed over meanwhile), then the delivery is confirmed and
    /// bound to that turn (its side's unit).
    fn confirm(&self, a: &Agent, key: &DeliveryKey, turn: u32) -> Result<(), Error> {
        self.update(a, |r| {
            if r.state == AgentState::Closed || r.state == AgentState::Starting {
                return false;
            }
            if r.turn < turn {
                r.turn = turn;
                r.state = AgentState::Working;
                r.state_since = SystemTime::now();
            }
            true
        })?;
        let t = Turn { agent: a.id.clone(), generation: a.generation, n: turn };
        let side = self.delivery_side(a, key);
        self.b.write(&side, |unit| Ok::<_, Error>(self.chat.confirm(unit, key.clone(), t.clone(), workriver_chat::Confirm::Handed)?))
    }

    /// Reconciles every delivery in progress on this machine's side (and the page machine's,
    /// for a manager here), at the daemon's start and whenever a sidecar comes back
    /// (inputs.md 1.4, the message's row): `done` → confirmed; only accepted, or never
    /// received, and that generation alive → given now; only accepted and gone →
    /// `not_issued`; `possibly_issued` → `no_echo` while the harness lives (issued again only
    /// where it deduplicates), `agent_gone` when it does not. While the runtime does not
    /// answer the receipt stays in progress.
    pub fn reconcile_deliveries(&self) -> Result<Vec<(DeliveryKey, Handed)>, Error> {
        let sides = self.b.read(|view| {
            let mut sides = vec![self.mine()];
            if projects::serving(self.b, view, self.here)? {
                sides.push(Side::Project);
            }
            Ok::<_, Error>(sides)
        })?;
        let mut out = Vec::new();
        for side in sides {
            let open = self.b.read(|view| Ok::<_, Error>(self.chat.in_progress(view, &side)?))?;
            for d in open {
                let h = self.reconcile_one(&side, &d)?;
                out.push((d.key, h));
            }
        }
        Ok(out)
    }

    fn reconcile_one(&self, side: &Side, d: &workriver_chat::InProgress) -> Result<Handed, Error> {
        let key = &d.key;
        let end = |reason| self.b.write(side, |unit| Ok::<_, Error>(self.chat.end_unconfirmed(unit, key.clone(), reason)?));
        if !d.message_here {
            // Its input left P: chat ends it `input_lost` at the next step, whatever it is.
            self.b.write(side, |unit| Ok::<_, Error>(self.chat.reconciling(unit, key.clone())?))?;
            return Ok(Handed::NotIssued);
        }
        let Some((agent, generation)) = d.receipt.target.clone() else { return Ok(Handed::Nothing) };
        let a = match self.b.read(|view| Ok::<_, Error>(self.b.agent(O, view, &agent)?))? {
            Some(a) if &a.machine == self.me() => a,
            _ => return Ok(Handed::Nothing),
        };
        let action = ActionId::delivery(key);
        let state = match self.runtime.asked(&action) {
            Ok(s) => s,
            Err(_) => return Ok(Handed::InProgress),
        };
        let alive = |a: &Agent| -> Result<Option<bool>, Error> {
            if a.generation != generation || a.state == AgentState::Closed {
                return Ok(Some(false));
            }
            Ok(self.runtime.live(&a.id, generation).ok())
        };
        match state {
            ActionState::Done(Done::Prompted { turn }) => {
                let at = Agent { generation, ..a };
                self.confirm(&at, key, turn)?;
                Ok(Handed::Confirmed(turn))
            }
            ActionState::Done(other) => Err(broken(format!("the delivery {action} is recorded as {other:?}"))),
            ActionState::Unknown | ActionState::Accepted => match alive(&a)? {
                Some(true) => {
                    let text = self.b.read(|view| self.form(view, &a, key))?;
                    self.prompt(&a, key, &text)
                }
                Some(false) => {
                    end(workriver_chat::Reason::NotIssued)?;
                    Ok(Handed::NotIssued)
                }
                None => Ok(Handed::InProgress),
            },
            ActionState::PossiblyIssued => match alive(&a)? {
                Some(true) => {
                    self.b.write(side, |unit| Ok::<_, Error>(self.chat.reconciling(unit, key.clone())?))?;
                    end(workriver_chat::Reason::NoEcho)?;
                    Ok(Handed::Unconfirmed)
                }
                Some(false) => {
                    end(workriver_chat::Reason::AgentGone)?;
                    Ok(Handed::Unconfirmed)
                }
                None => Ok(Handed::InProgress),
            },
        }
    }

    // --- X14: idle reminders ---

    /// X14 (runtime.md 6): for each idle agent of this machine that is not waiting on the
    /// user, the reminders due at `now` that were not sent for this idle period, each one
    /// ordinary message with its one recipient and a `reminder` row, in one unit. Returns
    /// what it sent and the deadline of the next one.
    pub fn remind(&self, now: SystemTime) -> Result<Reminding, Error> {
        let p = Principal::workriver();
        let idle = self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &[AgentState::Idle])?))?;
        let mut out = Reminding::default();
        for a in idle.into_iter().filter(|a| !a.fenced()) {
            let plan = self.b.read(|view| self.plan(view, &a))?;
            for (kind, stage, wait, to) in plan {
                let due = a.state_since + wait;
                if due > now {
                    out.next = Some(out.next.map_or(due, |n| n.min(due)));
                    continue;
                }
                let reminder = Reminder { subject: a.id.clone(), kind: kind.to_string(), stage, idle_since: a.state_since, machine: self.me().clone() };
                let sent = self.b.write(&self.mine(), |unit| {
                    let view = B::view(unit);
                    let row = self.row(view, &a.id)?;
                    authorize(&p, Action::SendReminder, &Target::agent(reference(&row)))?;
                    if row.state != AgentState::Idle || row.state_since != a.state_since || row.generation != a.generation || self.b.reminded(O, view, &reminder)? {
                        return Ok(false);
                    }
                    if self.others.waits_on_user(view, &a.id)? {
                        return Ok(false);
                    }
                    let (place, recipient) = self.place_for(view, &row, to.clone())?;
                    self.b.put_reminder(O, unit, &reminder)?;
                    self.post(unit, &place, recipient, &reminder_text(kind, stage, &row), &row)?;
                    Ok::<_, Error>(true)
                })?;
                if sent {
                    out.sent.push(Sent { subject: a.id.clone(), kind, stage });
                }
            }
        }
        Ok(out)
    }

    /// The reminders runtime.md 6's table gives for `a` now: (kind, stage, wait, recipient).
    fn plan(&self, view: &B::View<'_>, a: &Agent) -> Result<Vec<(&'static str, u32, Duration, Recipient)>, Error> {
        if self.others.waits_on_user(view, &a.id)? {
            return Ok(Vec::new());
        }
        let Some(intent) = &a.intent else { return Ok(Vec::new()) };
        let doing = !work::doing_of(self.b, view, &a.id)?.is_empty();
        let me = Recipient::Agent(a.id.clone());
        Ok(match a.role {
            _ if doing => vec![("task", 1, FIRST_REMINDER, me), ("task", 2, SECOND_REMINDER, Recipient::Teamlead)],
            Role::Teamlead if work::team(self.b, view, intent, self.me())?.is_some_and(|t| t.state == TeamState::Working) => {
                vec![("lead", 1, FIRST_REMINDER, me), ("lead", 2, SECOND_REMINDER, Recipient::Manager)]
            }
            Role::Worker => vec![("free", 1, FIRST_REMINDER, Recipient::Teamlead)],
            _ => Vec::new(),
        })
    }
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
