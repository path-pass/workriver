//! `agents` (code.md 4.3): the agents' rows, the machine's harnesses, the idle reminders, the
//! agent runtime behind a trait, and the daemon's one consumer of what sidecars say.
//!
//! It owns `agent`, `machine_harness` and `reminder` (each a machine stream's; data.md 2 and
//! 6.2) and the local `agent_position`. Its commands are permissions.md T14-T17 (a worker's
//! start by its teamlead, a stop of a turn, a close, a resume); its reactions X10 (recover a
//! manager or teamlead), X11 (complete or fail a launch), X12 (managers), X13 (harnesses), X14
//! (idle reminders), X18 (a sidecar's frames) and X25
//! (spawn a claimed launch), with `agents`' part of X2 (close a stopped team's agents); its
//! read R12, and R3's harness rows.
//!
//! Everything sent to an agent is a delivery (delivery.md): the delivery module is the only
//! writer of a delivery's state. `agents` answers its seam of objects ([`AgentObjects`]: an
//! agent's generation, the closes that arrived for it, its turn, a role's holder) and is its
//! consumer: every frame
//! of a bound sidecar is read into the delivery entry it is, and every delivery handed is
//! written as the frame the sidecar reads, in one place ([`seam`]). A teamlead's stop or close
//! and workriver's own close arrive as deliveries in the unit that writes them (delivery.md
//! 4.1); that a close arrived is that delivery's row.
//!
//! - **One queue, one consumer** (runtime.md 12.1 item 4, [`Consumer`]): every sidecar's
//!   `hello` and frames, a connection's end, a child's exit, "rows changed", a deadline and a
//!   sweep's completion go into the daemon's one queue; the one consumer handles each. "Rows
//!   changed" names no agent: it starts a pass, which runs `agents`' reactions, the arrival of
//!   what this machine keeps, and for each agent the spawn of a claim (12.1 item 5) and what a
//!   dead generation leaves (delivery.md 5.2). [`Daemon`] is the thread and queue around it;
//!   the tests are the queue and call [`Consumer::handle`] one event at a time.
//! - **No command and no reaction writes what is so**: state, turn, session, model,
//!   version, the launch's error, the quota and a close's outcome are the consumer's alone.
//! - **Liveness has three answers** (12.2): `alive` is the binding the consumer holds; `dead`
//!   and `not known` are what it observes when there is none.
//! - **One generation at a time** (12.4): a new one is claimed only when the present one is
//!   known dead with no close owed, or closed with its close accounted for ([`claimable`]).
//! - **No fence**: that a close of a generation arrived and was not withdrawn is its delivery
//!   row on the keeper's side, read ([`Closes`]); the agent's row records only the close
//!   carried out (`closed_generation`, `close_outcome`).
//! - **A pass treats each target on its own** (code.md 2 rule 7): a fault for one is logged
//!   and returned with it, and the others are still done.
//!
//! What it needs of records it does not own it reads through their owners' functions
//! (`work`, `projects`, `access`, the chat crate, `delivery`), and the facts of modules not
//! built yet through [`Others`]: whether project state is current (`sync`), whether an agent
//! waits on the user, and what `inputs` holds of an answer and of a take-back.

#[cfg(feature = "dev")]
pub mod dev;
pub mod runtime;
pub mod sidecars;
pub mod sqlite;
mod store;
mod consumer;
mod daemon;
mod objects;
pub mod seam;

use std::path::Path;
use std::time::{Duration, SystemTime};

pub use consumer::{Consumer, Handled, PASS_AGAIN};
pub use daemon::{Daemon, Handle, Queue, SHARE, Timings};
pub use objects::AgentObjects;
pub use runtime::{ActionId, ChildId, CloseOutcome, Conn, DirSeen, Entry, Event, Fail, Found, Killed, Launch, ListedAs, Listed, Listing, Observed, Process, ProcessOutcome, Runtime, Seen, SeenBy, SweepTarget, Swept};
pub use store::{Agent, AgentAt, AgentState, AgentsChanged, By, Harness, Position, Quota, Reminder, Stuck};

use store::{Own, Port};
use workriver_chat::{Chat, ChatStore};
use workriver_sidecar::protocol::{Decoded, ToDaemon};
use workriver_unit::{Backend, Fault, FaultKind, Read, Side};

use crate::access::chat::{self as access_chat, Channel, Place, PlaceFacts, Recipient, Scope};
use crate::delivery::{self, Deliveries, Delivery, DeliveryStore, NewThing, Order, Origin, Reason, Sender, State};
use crate::access::{self, AccessStore, Action, AgentRef, AgentRow, BlindTask, Caller, End, Error, Principal, Role, Target, authorize};
use crate::ids::{AgentId, Fresh, IntentId, MachineId, ProjectId, TaskId, ThingId};
use crate::projects::{self, Here, MachineState, Model, Project, ProjectState, ProjectsStore};
use crate::work::{self, AgentFacts, CloseArrived, Life, Task as WorkTask, TeamState, WorkStore};
pub use crate::work::NewWorker;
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
    /// `inputs`: the take-back of a thing with a row of its own was asked (its `void_at`).
    fn void(&self, view: &B::View<'_>, d: &Delivery) -> Result<bool, Fault>;
    /// `inputs`: the answer an answer's delivery carries, as its row holds it; none when that
    /// row is not in this copy yet.
    fn answer(&self, view: &B::View<'_>, d: &Delivery) -> Result<Option<delivery::Answer>, Fault>;
    /// `inputs`: why an answer's request is gone (`request_ended`, `already_answered`), if it
    /// is (delivery.md 4.1).
    fn request_gone(&self, view: &B::View<'_>, d: &Delivery) -> Result<Option<Reason>, Fault>;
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
    /// The delivery module, over [`AgentObjects`] of this machine.
    pub delivery: &'a Deliveries<'a, B>,
}

impl<B: ChatStore> Clone for Agents<'_, B> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<B: ChatStore> Copy for Agents<'_, B> {}


fn found<T>(what: &str, id: &impl std::fmt::Display, t: Option<T>) -> Result<T, Error> {
    t.ok_or_else(|| Error::Missing(access::Why::new("not_found", format!("{what} {id}")).with("what", &what).with("id", &id)))
}

fn nonempty(what: &str, s: &str) -> Result<(), Error> {
    if s.trim().is_empty() { Err(Error::Invalid(format!("{what} is empty").into())) } else { Ok(()) }
}

fn broken(why: String) -> Error {
    Error::Fault(Fault::new(FaultKind::Broken, why))
}

/// The number after `n`: a counter at its end is damage, never a panic.
fn after(n: u32, what: &str) -> Result<u32, Error> {
    n.checked_add(1).ok_or_else(|| broken(format!("{what} is at its end")))
}

/// The entries of one read, grouped by the rows read with it (sidecar.md 6.3): by our exact
/// marker, the agent's present generation while it is not known dead and its close is not
/// accounted for, else a leftover; by the second marker (`asked`: whose pair it is), the
/// agent's while a generation of it is starting or alive, else a leftover; the harness a dead
/// sidecar left as an entry of its own, found by its record. Each carries its directory's
/// fence and whether its lock's file names it as the sidecar.
fn listing(rows: &[Agent], asked: &[(AgentId, (String, String))], seen: Seen) -> Listing {
    let row = |id: &AgentId| rows.iter().find(|a| a.id == *id);
    let ended = |a: &Agent| a.state == AgentState::Stopped || a.accounted();
    let dir = |id: &AgentId| seen.dirs.iter().find(|d| d.agent == *id);
    let mut out = Listing { entries: Vec::new(), incomplete: seen.incomplete.clone() };
    for d in &seen.dirs {
        if let Err(why) = &d.fence {
            out.incomplete.push(format!("the fence of agent {} cannot be read: {why}", d.agent));
        }
    }
    let entry = |id: &workriver_sidecar::process::Identity, agent: &AgentId, found: Found, listed: ListedAs, command: &str| {
        let d = dir(agent);
        let entry = Entry {
            pid: id.pid,
            start: id.start,
            boot: id.boot.clone(),
            found,
            agent: agent.clone(),
            sidecar: d.and_then(|d| d.sidecar.as_ref()) == Some(id),
            fence: d.map_or(Ok(0), |d| d.fence.clone()).ok(),
            command: command.to_string(),
        };
        Listed { entry, listed }
    };
    for (id, by, command) in &seen.procs {
        match by {
            SeenBy::Marker { agent, generation, value } => {
                let listed = match row(agent) {
                    Some(a) if a.generation == *generation && !ended(a) => ListedAs::Generation,
                    _ => ListedAs::Leftover,
                };
                out.entries.push(entry(id, agent, Found::Marker(format!("{}={value}", workriver_sidecar::launch::MARKER)), listed, command));
            }
            SeenBy::Second(i) => {
                let Some((agent, (name, value))) = asked.get(*i) else { continue };
                let listed = if row(agent).is_none_or(ended) { ListedAs::LeftoverBySecond } else { ListedAs::Generation };
                out.entries.push(entry(id, agent, Found::Marker(format!("{name}={value}")), listed, command));
            }
        }
    }
    for d in &seen.dirs {
        let Some((id, command)) = &d.left else { continue };
        // Whatever its environment shows: one entry, found by its maker's record.
        out.entries.retain(|e| !(e.entry.pid == id.pid && e.entry.start == id.start));
        out.entries.push(entry(id, &d.agent, Found::Record, ListedAs::HarnessLeft, command));
    }
    out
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

/// An agent as `work` needs to know it: its state, the close that arrived for its present
/// generation (by whom, at which try) and whether that close is accounted for
/// (runtime.md 12.4), from its row and the closes read for it.
pub fn work_facts(a: &Agent, c: &Closes) -> AgentFacts {
    let life = match a.state {
        AgentState::Starting => Life::Starting,
        AgentState::Idle | AgentState::Working | AgentState::Blocked | AgentState::WaitingQuota => Life::Running,
        AgentState::Stopped => Life::Stopped,
        AgentState::Lost => Life::Lost,
        AgentState::Closed => Life::Closed,
    };
    let close = c.closed().then(|| CloseArrived { by_human: c.by() == By::Human, at_try: c.at_try(), accounted: c.accounted });
    AgentFacts { agent: reference(a), life, close, asked: Model { harness: a.harness.clone(), model: a.model.clone() }, runs_model: a.runs_model.clone(), blind: a.blind.clone() }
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
        ended_turn: None,
        state: AgentState::Starting,
        state_since: crate::ids::now(),
        quota_until: None,
        started_by,
        closed_generation: None,
        close_outcome: None,
        start_error: None,
        launch_try: None,
        blind: None,
    }
}

/// Claims a new generation of `a` in the caller's unit (runtime.md 12.4): only when the
/// present one is known dead with no close owed, or closed with its close accounted for; the
/// row `starting` at turn 0, what the earlier generation's harness said emptied, its session
/// kept for the resume, and the earlier generations' tokens ended. The spawn is X25's.
fn new_generation<B: AgentsStore + AccessStore + DeliveryStore>(b: &B, unit: &mut B::Unit<'_>, mut a: Agent) -> Result<Agent, Error> {
    if !may_claim(b, B::view(unit), &a)? {
        return Err(Error::Fault(Fault::new(FaultKind::Refused, format!("agent {} generation {} may still run: no new generation beside it", a.id, a.generation))));
    }
    a.generation = after(a.generation, "the agent's generation")?;
    a.turn = 0;
    a.ended_turn = None;
    a.state = AgentState::Starting;
    a.state_since = crate::ids::now();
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

/// What arrived of closes for one generation of an agent, read from the keeper's own delivery
/// rows (runtime.md 12.4: there is no fence), beside what the agent's row records of the
/// close carried out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Closes {
    /// A close of that generation arrived and was not withdrawn: who sent it (the user's when
    /// one of them is the user's, else the first to arrive) and the start counter its arrival
    /// recorded.
    pub arrived: Option<(By, Option<i64>)>,
    /// The close of that generation is accounted for: its outcome is in the row.
    pub accounted: bool,
}

impl Closes {
    /// That generation is closed: a close of it arrived, or one was carried out (the sidecar's
    /// own `closed`, which nobody sent).
    pub fn closed(&self) -> bool {
        self.arrived.is_some() || self.accounted
    }

    /// A close of it arrived and is not accounted for yet.
    pub fn owed(&self) -> bool {
        self.arrived.is_some() && !self.accounted
    }

    /// Who closed it: the close that arrived; workriver for a `closed` nobody sent.
    pub fn by(&self) -> By {
        self.arrived.as_ref().map_or(By::Workriver, |(b, _)| b.clone())
    }

    /// The start counter the close recorded at its arrival.
    pub fn at_try(&self) -> Option<i64> {
        self.arrived.as_ref().and_then(|(_, t)| *t)
    }
}

/// Who sent a close, as `agents` names who closed an agent.
fn by_of(s: &Sender) -> By {
    match s {
        Sender::User => By::Human,
        Sender::Agent(a) => By::Agent(a.clone()),
        Sender::System => By::Workriver,
    }
}

/// The closes of `a`'s present generation.
pub fn closes<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, a: &Agent) -> Result<Closes, Fault> {
    closes_of(b, view, a, a.generation)
}

/// The closes of `generation` of `a`, read on the side that keeps its deliveries.
pub fn closes_of<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, a: &Agent, generation: u32) -> Result<Closes, Fault> {
    let arrived = delivery::governing_close(b, view, &keeper(a), &a.id, generation)?.map(|d| (by_of(&d.by), d.closed_try));
    Ok(Closes { arrived, accounted: a.closed_generation == Some(generation) && a.close_outcome.is_some() })
}

/// The present generation is known dead with no close owed, or closed with its close
/// accounted for (runtime.md 12.4).
pub fn claimable(a: &Agent, c: &Closes) -> bool {
    (a.state == AgentState::Stopped && !c.owed()) || (a.state == AgentState::Closed && c.accounted)
}

/// A new generation of `a` may be claimed: its present one is [`claimable`], its file was
/// read to its end if it is known dead (no `agent_unread` row: its notices come before any
/// claim, delivery.md 5.2), and the keeper's rows have nothing unsettled of it (runtime.md
/// 12.4: nothing handed to it in progress, no close of it waiting or handed, no answer or stop
/// of it waiting; and, once it is closed, nothing waiting for the agent, which row 9 ends
/// first). Read in the claiming unit. What waits for a stopped agent is no bar: it goes on
/// to the next generation.
pub fn may_claim<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, a: &Agent) -> Result<bool, Fault> {
    Ok(claimable(a, &closes(b, view, a)?) && b.unread(O, view, &a.id)?.is_none() && !delivery::unsettled(b, view, &keeper(a), &a.id, a.generation, a.accounted())?)
}

/// X12's predicate: the project's manager is to run, its project open, unless the user closed
/// it and has not started it again: a close of the user's on P that stands, at a start counter
/// not below the project's (read from the rows; a close taken back leaves nothing behind).
fn manager_wanted<B: DeliveryStore>(b: &B, view: &B::View<'_>, project: &Project) -> Result<bool, Fault> {
    Ok(project.state == ProjectState::Open && !delivery::user_closed_manager(b, view, &project.id, project.start_try)?)
}

// --- facts for other modules, in their own unit or view ---

/// An agent's row, for a module that authorizes its own row.
pub fn agent<B: AgentsStore>(b: &B, view: &B::View<'_>, id: &AgentId) -> Result<Option<Agent>, Fault> {
    b.agent(O, view, id)
}

/// `work`'s `Others::agent`: the agent's row as `work` needs it, if it is here.
pub fn facts<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, id: &AgentId) -> Result<Option<AgentFacts>, Fault> {
    b.agent(O, view, id)?.map(|a| Ok(work_facts(&a, &closes(b, view, &a)?))).transpose()
}

/// `work`'s `Others::agents_of`: every agent of an intent whose row is here.
pub fn facts_of<B: AgentsStore + DeliveryStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<Vec<AgentFacts>, Fault> {
    b.agents_of(O, view, intent)?.iter().map(|a| Ok(work_facts(a, &closes(b, view, a)?))).collect()
}

/// `work`'s `Others::claim_teamlead` (X1): the launch's claim of an intent's teamlead, in
/// the caller's unit, opened for this machine `me`: a new row `starting`, or a new
/// generation of `agent`, only when it may be claimed (runtime.md 12.4). Spawns nothing: X25
/// finds the claim. Returns its id.
#[allow(clippy::too_many_arguments)]
pub fn claim_teamlead<B: AgentsStore + AccessStore + DeliveryStore>(b: &B, unit: &mut B::Unit<'_>, me: &MachineId, data: &Path, project: &ProjectId, intent: &IntentId, lead: &Model, agent: Option<&AgentId>) -> Result<AgentId, Fault> {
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

/// The claim of a worker in the caller's unit, opened for this machine `me`, after the caller
/// authorized it and found the team working: `agent start` (T14), and `task assign --new`
/// (T6a) through `work`, which names the blind review `blind` the worker is made for (written
/// with the row, never changed after). The harness installed on this machine (else refused
/// with the list of what is); the name free in the intent. Its row `starting`, started by
/// `by`; X25 spawns it. The model is passed to the harness as it is.
#[allow(clippy::too_many_arguments)]
pub fn claim_worker<B: AgentsStore>(b: &B, unit: &mut B::Unit<'_>, me: &MachineId, data: &Path, row: &access::Row, project: &ProjectId, intent: &IntentId, new: &NewWorker, by: &AgentId, blind: Option<&TaskId>) -> Result<AgentId, Error> {
    let view = B::view(unit);
    nonempty("the name", &new.name)?;
    nonempty("the harness", &new.harness)?;
    let installed: Vec<String> = b.harnesses(O, view, me)?.into_iter().filter(Harness::installed).map(|h| h.harness).collect();
    if !installed.contains(&new.harness) {
        let list = if installed.is_empty() { "none".to_string() } else { installed.join(", ") };
        return Err(Error::Invalid(format!("{row}: harness {} is not installed on this machine; installed: {list}", new.harness).into()));
    }
    if b.named(O, view, project, Some(intent), &new.name)?.is_some() {
        return Err(Error::Invalid(format!("{row}: the name {} is taken in intent {intent}", new.name).into()));
    }
    let dir = new.dir.clone().unwrap_or_else(|| projects::project_dir(data, project).display().to_string());
    let model = Model { harness: new.harness.clone(), model: new.model.clone() };
    let mut a = new_agent(AgentId::new(), me, project, Some(intent), Role::Worker, &new.name, &model, dir, By::Agent(by.clone()));
    a.blind = blind.cloned();
    b.insert_agent(O, unit, &a)?;
    Ok(a.id)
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

/// The side that keeps an agent's deliveries (delivery.md 1; data.md 2): the page machine's
/// side (P) for a manager, the agent's own machine for a teamlead or a worker.
pub fn keeper(a: &Agent) -> Side {
    if a.role == Role::Manager { Side::Project } else { Side::Machine(a.machine.clone()) }
}

/// What a close's arrival came to, read from its row.
fn closing(d: &Delivery) -> Result<CloseAccepted, Error> {
    Ok(match (d.state, d.reason) {
        (State::Waiting, _) => CloseAccepted::Waits,
        (State::Effect, _) => CloseAccepted::AlreadyClosed,
        (State::Moot, Some(Reason::AgentRestarted)) => CloseAccepted::Restarted,
        (State::Moot, _) => CloseAccepted::NoTarget,
        (other, _) => return Err(broken(format!("a close arrived as {other:?}"))),
    })
}

/// A delivery entry's failure where only an `Error` can be given: "not yet" is the store's
/// copy lacking a stream it needs (data.md 5.5), which the caller tries again.
fn not_yet(e: delivery::Error) -> Error {
    match e {
        delivery::Error::NotYet(what) => Error::Missing(format!("not here yet: {what}").into()),
        delivery::Error::Fault(f) => Error::Fault(f),
    }
}

/// `access`' facts of an agent's binding, from `agents`' rows (and `work`'s blind review and
/// `projects`' machines): `node` hands it to every caller. An agent is closed for its tokens
/// once its close is accounted for (permissions.md 7.1): the sidecar of a generation whose
/// close arrived may still bind and report the close.
pub struct AccessFacts<'a, B> {
    pub b: &'a B,
}

impl<B: AgentsStore + WorkStore + ProjectsStore + AccessStore> access::Facts<B> for AccessFacts<'_, B> {
    fn agent(&self, view: &B::View<'_>, id: &AgentId) -> Result<Read<AgentRow>, Fault> {
        Ok(match self.b.agent(O, view, id)? {
            Some(a) => Read::Here(AgentRow { agent: reference(&a), closed: a.state == AgentState::Closed && a.close_outcome.is_some() }),
            None => Read::NotHere(format!("agent {id}")),
        })
    }

    /// From the agent's own row: the blind review it was made for, as `work` holds it. A row
    /// that names none is an ordinary agent's; one that names a task this copy does not hold
    /// yet is not here, never an ordinary agent's.
    fn blind(&self, view: &B::View<'_>, agent: &AgentId) -> Result<Read<Option<BlindTask>>, Fault> {
        match self.b.agent(O, view, agent)? {
            None => Ok(Read::NotHere(format!("agent {agent}"))),
            Some(Agent { blind: None, .. }) => Ok(Read::Here(None)),
            Some(Agent { blind: Some(task), .. }) => Ok(work::blind_review(self.b, view, &task)?.map(Some)),
        }
    }

    fn registered(&self, view: &B::View<'_>, machine: &MachineId) -> Result<bool, Fault> {
        Ok(projects::machine(self.b, view, machine)?.is_some_and(|m| m.state == MachineState::Active))
    }

    fn live_token(&self, view: &B::View<'_>, secret: &str) -> Result<bool, Fault> {
        Ok(AccessStore::token(self.b, view, secret)?.is_some_and(|t| t.ended.is_none()))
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
    let now = crate::ids::now();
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

/// R12 `agent list`: a page of a project's agents (`intent` none) or an intent's, the live
/// ones or the closed ones (`closed`, page.md 14.1: they page apart), in the order they were
/// made, those after `after`, each with its key.
#[allow(clippy::too_many_arguments)]
pub fn list_agents<B: AgentsStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId, intent: Option<&IntentId>, closed: bool, after: Option<&AgentAt>, limit: u32) -> Result<Vec<(AgentAt, Agent)>, Error> {
    let p = c.principal(view)?;
    let target = match intent {
        Some(i) => {
            let at = found("intent", i, work::intent(b, view, i)?)?;
            if &at.project != project {
                return Err(Error::Invalid(access::Why::new("agents.intent_of_another_project", format!("intent {i} is of another project")).with("intent", &i)));
            }
            Target::intent(project, i)
        }
        None => Target::project(project),
    };
    authorize(&p, Action::ReadAgent, &target)?;
    if let Some(a) = after
        && !b.agent(O, view, &a.id)?.is_some_and(|x| &x.project == project && intent.is_none_or(|i| x.intent.as_ref() == Some(i)))
    {
        return Err(work::anchor_gone());
    }
    Ok(b.page(O, view, project, intent, closed, after, clamp(limit))?)
}

/// Calls `f` after every committed change to `agents`' records, outside the unit: `node`
/// connects the reactions and the page service once.
pub fn watch<B: AgentsStore>(b: &B, f: Box<dyn Fn(AgentsChanged) + Send + Sync>) {
    b.watch(O, f)
}

/// Connects to `wake` (the daemon's [`Daemon::changed`]) the commit notice of every owner
/// whose records a pass reads or an entry waits for (runtime.md 12.1 item 4, "rows changed";
/// code.md 2): `agents`' own, chat's messages, `delivery`'s rows, `work`'s and `projects`'.
/// `node` calls it once when it assembles; `inputs`' notice joins it when `inputs` has its
/// port. The event position is a local table whose writes notify nobody.
pub fn wake_on_commits<B>(b: &B, deliveries: &Deliveries<'_, B>, wake: std::sync::Arc<dyn Fn() + Send + Sync>)
where
    B: AgentsStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore,
{
    let w = std::sync::Arc::clone(&wake);
    watch(b, Box::new(move |_| w()));
    let w = std::sync::Arc::clone(&wake);
    workriver_chat::watch(b, Box::new(move |c| if c.messages { w() }));
    let w = std::sync::Arc::clone(&wake);
    deliveries.watch(Box::new(move |_| w()));
    let w = std::sync::Arc::clone(&wake);
    work::watch(b, Box::new(move |_| w()));
    ProjectsStore::watch(b, Box::new(move |_| wake()));
}


// --- what the commands and reactions answer ---

/// What a teamlead's stop came to at its arrival (T15; delivery.md 4.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopping {
    /// It waits, with this action id: the sidecar says whether that turn ran.
    Waits(ActionId),
    /// Its object is gone (row 6a), for this reason.
    Moot(Reason),
}

/// What a close came to at its arrival (delivery.md 4.1, rows 6, 6a, 6c).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseAccepted {
    /// It waits: a close of that generation arrived (this one, or an earlier one it joins); the
    /// sidecar, or the daemon for a generation known dead, carries it out. For a manager the
    /// user closed, X12 reads it from the row.
    Waits,
    /// That generation is already closed, its close accounted for (row 6c).
    AlreadyClosed,
    /// No such agent or generation here: `no_target`.
    NoTarget,
    /// It has moved to a newer generation: `agent_restarted`.
    Restarted,
}

/// What a write of the agents' own that arrived a delivery leaves for the consumer: the
/// agents whose sidecars are told `more` (delivery.md 1), as [`Event::More`].
pub type More = std::collections::BTreeSet<AgentId>;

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

impl<B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore> Agents<'_, B> {
    fn me(&self) -> &MachineId {
        &self.here.me
    }

    fn mine(&self) -> Side {
        Side::Machine(self.me().clone())
    }

    /// The sides whose deliveries this machine keeps: its own, and P for its managers while
    /// it serves the page.
    fn sides(&self, view: &B::View<'_>) -> Result<Vec<Side>, Error> {
        let mut sides = vec![self.mine()];
        if projects::serving(self.b, view, self.here)? {
            sides.push(Side::Project);
        }
        Ok(sides)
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
            let by = p.agent_id().cloned().ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            claim_worker(self.b, unit, me, self.data, row, &i.project, intent, new, &by, None)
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
                return Err(Error::Invalid(format!("{row}: agent {id} is not on this machine").into()));
            }
            let intent = a.intent.clone().ok_or_else(|| broken(format!("worker {id} has no intent")))?;
            work::require_working(self.b, view, me, row, &intent)?;
            if a.state == AgentState::Closed || closes(self.b, view, &a)?.closed() {
                return Err(Error::Invalid(format!("{row}: agent {id} is closed").into()));
            }
            if a.state != AgentState::Stopped {
                return Err(Error::Invalid(format!("{row}: agent {id} is {:?}, not stopped", a.state).into()));
            }
            Ok(new_generation(self.b, unit, a)?.generation)
        })
    }


    /// T15 `agent stop --generation G --turn N`: the teamlead, a worker of its intent; no team
    /// state. The stop arrives as a delivery written on its side, in the command's unit
    /// (delivery.md 4.1): it waits, or its object is already gone. Whether that turn runs is
    /// the sidecar's to say.
    pub fn stop_turn(&self, c: &Caller<'_, B>, id: &AgentId, generation: u32, turn: u32) -> Result<(Stopping, More), Error> {
        let me = self.me();
        self.b.write(&self.mine(), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let a = self.row(view, id)?;
            let row = authorize(&p, Action::AgentStop, &Target::agent(reference(&a)))?;
            work::require_on_machine(&p, me, row)?;
            if &a.machine != me {
                return Err(Error::Invalid(format!("{row}: agent {id} is not on this machine").into()));
            }
            let by = p.agent_id().cloned().ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            let (d, more) = self.arrive_local(unit, &a, generation, Order::Stop { turn }, Sender::Agent(by))?;
            Ok(match d.state {
                State::Waiting => (Stopping::Waits(ActionId(d.action())), more),
                State::Moot => (Stopping::Moot(d.reason.unwrap_or(Reason::NoTarget)), more),
                other => return Err(broken(format!("a stop arrived as {other:?}"))),
            })
        })
    }

    /// T16 `agent close --generation G`: the teamlead, a worker of its intent; that
    /// generation, or already closed (an older one is refused: the teamlead never saw the
    /// newer); also while it is `starting` (the user's decision 86). The close arrives as a
    /// delivery written on its side, and its arrival is all there is of it (delivery.md 4.1).
    pub fn close(&self, c: &Caller<'_, B>, id: &AgentId, generation: u32) -> Result<(CloseAccepted, More), Error> {
        let me = self.me();
        self.b.write(&self.mine(), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let a = self.row(view, id)?;
            let row = authorize(&p, Action::AgentClose, &Target::agent(reference(&a)))?;
            work::require_on_machine(&p, me, row)?;
            let by = p.agent_id().cloned().ok_or_else(|| broken(format!("{row} allowed a principal that is no agent")))?;
            let (d, more) = self.arrive_local(unit, &a, generation, Order::Close, Sender::Agent(by))?;
            match closing(&d)? {
                CloseAccepted::Restarted => Err(Error::Invalid(format!("{row}: agent {id} has moved to generation {}; look at it as it is now", a.generation).into())),
                CloseAccepted::NoTarget => Err(Error::Invalid(format!("{row}: agent {id} has no generation {generation} on this machine").into())),
                done => Ok((done, more)),
            }
        })
    }

    /// A stop or a close of `a` written on its side (delivery.md 4.1: "a teamlead's stop or
    /// close of a worker; workriver's own close"): the delivery row is the thing, arrived in
    /// the caller's unit, which is opened for the agent's keeper side. Returns the row as it
    /// arrived and whose sidecars to tell `more`.
    fn arrive_local(&self, unit: &mut B::Unit<'_>, a: &Agent, generation: u32, order: Order, by: Sender) -> Result<(Delivery, More), Error> {
        let thing = ThingId::new();
        let t = NewThing { order, thing: thing.clone(), origin: Origin::Local, by, project: a.project.clone(), intent: a.intent.clone(), agent: a.id.clone(), generation };
        let done = self.delivery.arrive(unit, &t).map_err(not_yet)?;
        let d = self.delivery.delivery(B::view(unit), &keeper(a), &thing)?.ok_or_else(|| broken(format!("the delivery {thing} it arrived is not there")))?;
        Ok((d, done.more))
    }

    /// X6 for a sweep: the processes named, each checked again at the signal by the runtime.
    /// The user's alone (W30); its acceptance and receipt are `inputs`', and its outcome comes
    /// to the machine as a [`Swept`]. An empty list is refused: there is no "all".
    pub fn dispatch_sweep(&self, action: &ActionId, entries: &[Entry]) -> Result<(), Error> {
        if entries.is_empty() {
            return Err(Error::Invalid("a sweep names its processes; there is no \"all\"".into()));
        }
        self.runtime.sweep(action, &SweepTarget::Processes(entries.to_vec()));
        Ok(())
    }

    // --- closes and managers ---

    /// `agents`' part of X2's second target: each agent `work` named of a `stopped` team gets
    /// workriver's own close, arrived on its side. Run again, it closes none twice.
    pub fn close_for_stopped(&self, ids: &[AgentId]) -> Result<Each<AgentId, Option<More>>, Error> {
        let p = Principal::workriver();
        let one = |id: &AgentId| {
            self.b.write(&self.mine(), |unit| {
                let view = B::view(unit);
                let a = self.row(view, id)?;
                authorize(&p, Action::StopTeam, &Target::agent(reference(&a)))?;
                if a.state == AgentState::Closed || &a.machine != self.me() || closes(self.b, view, &a)?.closed() || !self.team_stopped(view, &a)? {
                    return Ok(None);
                }
                let g = a.generation;
                Ok::<_, Error>(Some(self.arrive_local(unit, &a, g, Order::Close, Sender::System)?.1))
            })
        };
        Ok(ids.iter().map(|id| each("close a stopped team's agent", id.clone(), one(id))).collect())
    }

    // --- X10, X12 ---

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
                if a.state != AgentState::Stopped || !may_claim(self.b, view, &a)? || closes(self.b, view, &a)?.closed() || a.start_error.is_some() {
                    return Ok(false);
                }
                let launch_try = match (&a.role, &a.intent) {
                    (Role::Teamlead, Some(i)) => match work::team(self.b, view, i, self.me())? {
                        Some(t) if t.state == TeamState::Working && t.fail_reason.is_none() => None,
                        _ => return Ok(false),
                    },
                    (Role::Manager, None) => match projects::project(self.b, view, &a.project)? {
                        Some(pr) if &pr.machine == self.me() && projects::serving(self.b, view, self.here)? && manager_wanted(self.b, view, &pr)? => Some(pr),
                        _ => return Ok(false),
                    },
                    _ => return Ok(false),
                };
                // A manager's machine is its project's, taken at each claim (data.md 2).
                let mut claimed = new_generation(self.b, unit, a)?;
                if let Some(pr) = launch_try {
                    claimed.launch_try = Some(pr.start_try);
                    claimed.machine = pr.machine;
                    self.b.update_agent(O, unit, &claimed)?;
                }
                self.tell(unit, &claimed, &format!("Agent {} ({}) stopped and is being started again (generation {}).", claimed.name, claimed.id, claimed.generation))?;
                Ok::<_, Error>(true)
            })
        };
        Ok(dead.into_iter().filter(|a| a.role != Role::Worker).map(|a| each("recover", a.id.clone(), one(&a.id))).collect())
    }

    /// X12, the start: on the page machine while it serves, each open project of this machine
    /// (its `machine_id`, data.md 2) has its manager
    /// claimed unless the user closed it and has not started it again (a close of the user's
    /// on P that stands, its `closed_try` not below `start_try`: [`manager_wanted`]): a new manager row, or
    /// a new generation of a closed one once its close is accounted for, or of one whose
    /// launch failed once `project start-again` raised the try past that launch's. One that
    /// runs, starts, is lost, owes a close or died, or whose last generation has deliveries
    /// not settled, is left to itself and to X10.
    pub fn start_managers(&self) -> Result<Each<ProjectId, Option<AgentId>>, Error> {
        let me = self.me();
        let open = self.b.read(|view| Ok::<_, Error>(projects::open_projects_here(self.b, view)?))?;
        let one = |project: &ProjectId| {
            self.b.write(&self.mine(), |unit| -> Result<Option<AgentId>, Error> {
                let view = B::view(unit);
                let Some(pr) = projects::project(self.b, view, project)? else { return Ok(None) };
                // Only on the machine the project names (data.md 2; X12).
                if &pr.machine != me || !projects::serving(self.b, view, self.here)? || !manager_wanted(self.b, view, &pr)? {
                    return Ok(None);
                }
                // Each claim takes the manager's machine from its project (data.md 2).
                let again = |m: Agent, unit: &mut B::Unit<'_>| -> Result<Option<AgentId>, Error> {
                    let m = Agent { harness: pr.manager.harness.clone(), model: pr.manager.model.clone(), machine: pr.machine.clone(), ..m };
                    let mut claimed = new_generation(self.b, unit, m)?;
                    claimed.launch_try = Some(pr.start_try);
                    self.b.update_agent(O, unit, &claimed)?;
                    Ok(Some(claimed.id))
                };
                match self.b.manager(O, view, &pr.id, &pr.machine)? {
                    None => {
                        let dir = projects::manager_dir(self.data, &pr.id).display().to_string();
                        let a = Agent { launch_try: Some(pr.start_try), ..new_agent(AgentId::new(), &pr.machine, &pr.id, None, Role::Manager, "manager", &pr.manager, dir, By::Workriver) };
                        self.b.insert_agent(O, unit, &a)?;
                        Ok(Some(a.id))
                    }
                    // What its last generation was handed is settled first (12.4).
                    Some(m) if !may_claim(self.b, view, &m)? => Ok(None),
                    Some(m) if m.state == AgentState::Closed && m.accounted() => {
                        let c = closes(self.b, view, &m)?;
                        if c.by() == By::Human && c.at_try().is_some_and(|t| t >= pr.start_try) {
                            return Ok(None);
                        }
                        again(m, unit)
                    }
                    Some(m) if m.state == AgentState::Stopped && !closes(self.b, view, &m)?.closed() && m.start_error.is_some() && m.launch_try.is_none_or(|t| t < pr.start_try) => again(m, unit),
                    Some(_) => Ok(None),
                }
            })
        };
        Ok(open.into_iter().map(|pr| each("start a manager", pr.id.clone(), one(&pr.id))).collect())
    }

    /// X12, the stop: the managers of this machine are closed by workriver: all of them when
    /// the page service stops (`all`), else those of a project that is no longer open. Each
    /// close arrives on the manager's side (P), in a unit of P that writes nothing of M.
    pub fn stop_managers(&self, all: bool) -> Result<Each<AgentId, Option<More>>, Error> {
        let p = Principal::workriver();
        let live = self.b.read(|view| {
            let mut out = Vec::new();
            for a in self.b.managers(O, view, self.me())? {
                if a.state != AgentState::Closed && !closes(self.b, view, &a)?.closed() {
                    out.push(a);
                }
            }
            Ok::<_, Error>(out)
        })?;
        let one = |m: &Agent| {
            self.b.write(&keeper(m), |unit| {
                let view = B::view(unit);
                let a = self.row(view, &m.id)?;
                authorize(&p, Action::StartStopManagers, &Target::agent(reference(&a)))?;
                let open = projects::project(self.b, view, &a.project)?.is_some_and(|pr| pr.state == ProjectState::Open);
                if a.state == AgentState::Closed || closes(self.b, view, &a)?.closed() || (!all && open) {
                    return Ok(None);
                }
                let g = a.generation;
                Ok::<_, Error>(Some(self.arrive_local(unit, &a, g, Order::Close, Sender::System)?.1))
            })
        };
        Ok(live.iter().map(|m| each("stop a manager", m.id.clone(), one(m))).collect())
    }

    // --- the entry's part (X18) ---

    /// What the entry does with a sidecar's frame on `conn` (runtime.md 12.1 item 4): it
    /// authenticates it, the sidecar's token bound to its agent and generation on the
    /// connection that sent `hello` (permissions.md 7.1, the entry's half), and returns the
    /// event for the daemon's queue: a `Connected` names the token's agent and generation. It
    /// applies nothing: the consumer does, in the order the frames arrived. A frame that does
    /// not authenticate is refused, with why.
    pub fn frame(&self, c: &Caller<'_, B>, conn: Conn, frame: Decoded<ToDaemon>) -> Result<(AgentId, Event), Error> {
        let action = match &frame {
            Decoded::Known(ToDaemon::Hello(_)) => Action::SidecarHello,
            Decoded::Known(ToDaemon::Take { .. } | ToDaemon::Outcome { .. } | ToDaemon::Used { .. }) => Action::SidecarOutcome,
            Decoded::Known(ToDaemon::TurnEnded { .. }) => Action::SidecarTurnEnded,
            Decoded::Known(ToDaemon::Closed { .. }) => Action::SidecarClosed,
            Decoded::Known(_) | Decoded::Unknown { .. } => Action::SidecarState,
        };
        let (agent, generation) = self.b.read(|view| {
            let p = c.principal(view)?;
            let (agent, generation) = p.sidecar().map(|(a, g)| (a.clone(), g)).ok_or_else(|| Error::NotAllowed("not a sidecar".into()))?;
            let a = self.row(view, &agent)?;
            authorize(&p, action, &Target::agent(reference(&a)))?;
            Ok::<_, Error>((agent, generation))
        })?;
        let event = match frame {
            Decoded::Known(ToDaemon::Hello(hello)) => Event::Connected { conn, agent: agent.clone(), generation, hello: Box::new(hello) },
            // Whose a frame is, is the binding's: the consumer's map of connections.
            frame => Event::Frame { conn, frame },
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
            Channel::Intent(i) => work::team_of(self.b, view, i)?.here_or(|what| Error::Missing(format!("not here yet: {what}").into()))?,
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

    /// "A report of its sidecar cannot be applied" (sidecar.md 3.5): the report three bindings
    /// in a row of its present generation ended on, with the seq and the error, which is passed
    /// over; while that generation is the row's and its close is not accounted for. None
    /// otherwise.
    pub fn stuck(&self, id: &AgentId) -> Result<Option<Stuck>, Error> {
        self.b.read(|view| {
            let Some(s) = self.b.stuck(O, view, id)? else { return Ok(None) };
            let Some(a) = self.b.agent(O, view, id)? else { return Ok(None) };
            Ok((s.generation == a.generation && !a.accounted() && s.bindings >= Stuck::BINDINGS).then_some(s))
        })
    }

    // --- the list (sidecar.md 6.3) ---

    /// The machine page's list of processes (sidecar.md 6.3), made when asked: the runtime's
    /// one read of the table ([`Runtime::processes`]), asked with the second markers of this
    /// machine's agents that have a session and whose present generation reported a version
    /// (the row's `runs_version`, 14.1.3), grouped by their rows. **An entry is one fact**:
    /// the rows are read before and after the runtime's read (which reads the fences before and
    /// after its own), and the whole is read again while what the grouping uses of them
    /// changed, so no entry pairs what one start showed with the fence of the next.
    pub fn processes(&self) -> Result<Listing, Error> {
        /// What the grouping reads of a row.
        fn key(a: &Agent) -> (AgentId, u32, bool, Option<String>, String, Option<String>) {
            (a.id.clone(), a.generation, a.state == AgentState::Stopped || a.accounted(), a.session.clone(), a.harness.clone(), a.runs_version.clone())
        }
        const TRIES: usize = 5;
        let rows = || self.b.read(|view| Ok::<_, Error>(self.b.in_states(O, view, self.me(), &AgentState::ALL)?));
        for _ in 0..TRIES {
            let before = rows()?;
            let asked: Vec<(AgentId, (String, String))> =
                before.iter().filter_map(|a| a.session.as_ref().and_then(|s| self.runtime.second_marker(&a.harness, a.runs_version.as_deref(), s)).map(|p| (a.id.clone(), p))).collect();
            let pairs: Vec<(String, String)> = asked.iter().map(|(_, p)| p.clone()).collect();
            let seen = self.runtime.processes(&pairs).map_err(|why| Error::Fault(Fault::new(FaultKind::Unavailable, format!("the processes cannot be listed: {why}"))))?;
            let after = rows()?;
            if before.iter().map(key).eq(after.iter().map(key)) {
                return Ok(listing(&before, &asked, seen));
            }
        }
        Err(Error::Fault(Fault::new(FaultKind::Unavailable, format!("the agents changed under {TRIES} reads of the processes in a row"))))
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
        if closes(self.b, view, a)?.closed() || self.others.waits_on_user(view, &a.id)? || self.team_stopped(view, a)? {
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

