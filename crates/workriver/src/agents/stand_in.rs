//! N1's stand-in for the agent runtime (README 9.1): it keeps the three states of an action id
//! per agent and generation as a sidecar would, **counts every effect it is asked for**, and
//! can be told, independently: to lose the confirmation while the effect happened; to die
//! before the mark, after the mark, after the write, after the outcome; to be unreachable; to
//! return a spawn late. It answers liveness with three answers and a prompt to a busy harness
//! with `busy` (runtime.md 12). Compiled for tests only (the `stand-in` feature, which the
//! crate's own tests turn on): `node` has no default runtime.
//!
//! "Dies" is the sidecar dying in the middle of the command: the command comes back
//! [`Fail::Lost`] and the sidecar comes back with its durable record of action ids, the harness
//! still alive. The record only goes forward. An id it has marked `possibly_issued` is issued
//! again only where the effect is idempotent on its exact target (a stop of a named turn, a
//! close of a named generation, a signal to a process that still matches), or for a prompt
//! when it is told it deduplicates prompts by id (inputs.md 1.3): then a prompt that started a
//! turn is that turn for as long as the generation lives, also after the turn ended.
//!
//! Its sidecars send nothing by themselves: a test plays the harness ([`StandIn::end_turn`],
//! [`StandIn::die`], …) and takes the notices with [`StandIn::take_notices`], to hand them to
//! `agents` as the entry would, with the sidecar's own token ([`StandIn::sidecar_token`]).
//! A sidecar sends `hello` when it comes up and when the runtime becomes reachable again.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use workriver_chat::Posts;

use super::runtime::{ActionId, ActionState, CloseOutcome, Done, Fail, Hello, How, Launch, Live, Liveness, Notice, Process, ProcessOutcome, Prompted, Runtime, Spawned};
use crate::ids::AgentId;

/// Where the next command with an effect dies, or what it loses (one at a time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// It dies having received the id and done nothing more.
    DieBeforeMark,
    /// It dies having marked the id `possibly_issued`, before writing to the harness.
    DieAfterMark,
    /// It dies after the write: the effect happened; the id stays `possibly_issued`.
    DieAfterWrite,
    /// It dies after recording the outcome: the effect happened, the id is `done`, the reply
    /// is lost.
    DieAfterOutcome,
    /// The effect happens and the harness never confirms it: the id stays `possibly_issued`,
    /// and the command answers [`Fail::NoConfirmation`].
    LoseConfirmation,
}

/// One effect the stand-in was asked for and carried out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Spawn { agent: AgentId, generation: u32 },
    Prompt { agent: AgentId, generation: u32, text: String },
    Interrupt { agent: AgentId, generation: u32, turn: u32 },
    /// A close that ended a running sidecar of that generation.
    Close { agent: AgentId, generation: u32 },
    Signal { process: Process },
}

/// A sidecar the stand-in holds up.
#[derive(Clone, Debug)]
struct Sidecar {
    /// The last turn started.
    turn: u32,
    /// The turn that runs, if one does, and the action that started it.
    running: Option<(u32, Option<ActionId>)>,
    /// Every prompt it wrote, with the turn it started: what a deduplicating harness knows.
    started: HashMap<ActionId, u32>,
    /// Its harness's process.
    process: Process,
    hello: Spawned,
}

/// Whose record an action is in: an agent's generation, or the machine's (a sweep).
type Of = Option<(AgentId, u32)>;

#[derive(Default)]
struct Inner {
    actions: HashMap<(Of, ActionId), ActionState>,
    sidecars: HashMap<(AgentId, u32), Sidecar>,
    /// Every launch that came up, kept after its sidecar is gone: its tokens are what a
    /// late notice of it carries.
    launched: HashMap<(AgentId, u32), Launch>,
    effects: Vec<Effect>,
    notices: VecDeque<(AgentId, u32, Notice)>,
    next: Option<Fault>,
    unreachable: bool,
    dedupes_prompts: bool,
    hold_spawns: bool,
    held: usize,
    /// Models the harness refuses, with its error.
    refused_models: HashMap<String, String>,
    missing: HashSet<String>,
    /// Processes left behind on the machine, and those whose environment cannot be read.
    leftovers: Vec<Process>,
    unreadable: HashSet<u32>,
    /// What each spawn's harness reports it runs, per model asked.
    runs: HashMap<String, String>,
    pids: u32,
}

impl Inner {
    fn state(&self, of: &Of, action: &ActionId) -> ActionState {
        self.actions.get(&(of.clone(), action.clone())).cloned().unwrap_or(ActionState::Unknown)
    }

    /// Moves an action's record forward, never back: `accepted` < `possibly_issued` < `done`.
    fn mark(&mut self, of: &Of, action: &ActionId, to: ActionState) {
        let rank = |s: &ActionState| match s {
            ActionState::Unknown => 0,
            ActionState::Accepted => 1,
            ActionState::PossiblyIssued => 2,
            ActionState::Done(_) => 3,
        };
        let now = self.state(of, action);
        if rank(&to) > rank(&now) {
            self.actions.insert((of.clone(), action.clone()), to);
        }
    }

    fn hello(&self, s: &Sidecar) -> Hello {
        Hello {
            state: if s.running.is_some() { Live::Working } else { Live::Idle },
            turn: s.turn,
            session: s.hello.session.clone(),
            runs_model: s.hello.runs_model.clone(),
            runs_version: s.hello.runs_version.clone(),
        }
    }
}

/// The stand-in runtime.
#[derive(Default)]
pub struct StandIn {
    inner: Mutex<Inner>,
    released: Condvar,
}

/// Whether a command's effect may be issued again on its exact target when it is only known
/// to be `possibly_issued`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Again {
    Idempotent,
    Never,
}

impl StandIn {
    pub fn new() -> StandIn {
        StandIn::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // --- what a test tells it ---

    /// The next command with an effect meets `fault`.
    pub fn fail_next(&self, fault: Fault) {
        self.lock().next = Some(fault);
    }

    /// No fault waits for the next command any more.
    pub fn clear_fault(&self) {
        self.lock().next = None;
    }

    /// While set, every command answers [`Fail::Unreachable`] and nothing happens, and
    /// liveness is not known. When it is cleared each sidecar connects again and says `hello`.
    pub fn unreachable(&self, on: bool) {
        let mut i = self.lock();
        let was = i.unreachable;
        i.unreachable = on;
        if was && !on {
            let mut up: Vec<(AgentId, u32)> = i.sidecars.keys().cloned().collect();
            up.sort();
            for key in up {
                let hello = i.hello(&i.sidecars[&key]);
                i.notices.push_back((key.0, key.1, Notice::Hello(hello)));
            }
        }
    }

    /// Whether the harness deduplicates prompts by their action id (then a `possibly_issued`
    /// prompt is issued again, and starts no second turn).
    pub fn dedupes_prompts(&self, on: bool) {
        self.lock().dedupes_prompts = on;
    }

    /// While set, a spawn makes its effect and then waits for [`StandIn::release`] before it
    /// returns, whatever its reply: a spawn that returns late.
    pub fn hold_spawns(&self, on: bool) {
        self.lock().hold_spawns = on;
        self.released.notify_all();
    }

    /// How many spawns are being held now.
    pub fn held(&self) -> usize {
        self.lock().held
    }

    /// Lets every held spawn return.
    pub fn release(&self) {
        self.hold_spawns(false);
    }

    /// The harness refuses `model`, with `error` as it would say it.
    pub fn refuse_model(&self, model: &str, error: &str) {
        self.lock().refused_models.insert(model.into(), error.into());
    }

    /// The harness reports it runs `runs` when started with `model`.
    pub fn reports(&self, model: &str, runs: &str) {
        self.lock().runs.insert(model.into(), runs.into());
    }

    /// `harness` is not on the machine after all.
    pub fn missing(&self, harness: &str) {
        self.lock().missing.insert(harness.into());
    }

    /// A process left on the machine; with `readable` false its environment cannot be read.
    pub fn leave(&self, process: Process, readable: bool) {
        let mut i = self.lock();
        if !readable {
            i.unreadable.insert(process.pid);
        }
        i.leftovers.push(process);
    }

    // --- what a test plays as the harness ---

    /// The running turn of that generation ends; the notice names the action that started it
    /// and, when interrupted, `stopped_by`.
    pub fn end_turn(&self, agent: &AgentId, generation: u32, how: How, stopped_by: Option<ActionId>, posts: Posts) -> Option<u32> {
        let mut i = self.lock();
        let s = i.sidecars.get_mut(&(agent.clone(), generation))?;
        let (turn, started_by) = s.running.take()?;
        i.notices.push_back((agent.clone(), generation, Notice::TurnEnded { turn, how, started_by, stopped_by, posts }));
        i.notices.push_back((agent.clone(), generation, Notice::State { state: Live::Idle, turn }));
        Some(turn)
    }

    /// The harness of that generation starts a turn by itself.
    pub fn own_turn(&self, agent: &AgentId, generation: u32) -> Option<u32> {
        let mut i = self.lock();
        let s = i.sidecars.get_mut(&(agent.clone(), generation))?;
        s.turn += 1;
        let turn = s.turn;
        s.running = Some((turn, None));
        i.notices.push_back((agent.clone(), generation, Notice::State { state: Live::Working, turn }));
        Some(turn)
    }

    /// The harness and its sidecar of that generation are gone, known dead.
    pub fn die(&self, agent: &AgentId, generation: u32) {
        let mut i = self.lock();
        if i.sidecars.remove(&(agent.clone(), generation)).is_some() {
            i.notices.push_back((agent.clone(), generation, Notice::Stopped));
        }
    }

    /// The sidecar of that generation says the quota is exhausted.
    pub fn quota(&self, agent: &AgentId, generation: u32, until: Option<&str>) {
        self.lock().notices.push_back((agent.clone(), generation, Notice::Quota { until: until.map(str::to_string) }));
    }

    /// The sidecar of that generation connects again and says `hello`.
    pub fn reconnect(&self, agent: &AgentId, generation: u32) {
        let mut i = self.lock();
        if let Some(s) = i.sidecars.get(&(agent.clone(), generation)) {
            let hello = i.hello(s);
            i.notices.push_back((agent.clone(), generation, Notice::Hello(hello)));
        }
    }

    /// Every notice its sidecars sent, oldest first: (agent, generation, notice).
    pub fn take_notices(&self) -> Vec<(AgentId, u32, Notice)> {
        self.lock().notices.drain(..).collect()
    }

    /// How many notices its sidecars sent that were not taken yet.
    pub fn queued(&self) -> usize {
        self.lock().notices.len()
    }

    // --- what a test reads ---

    /// Every effect carried out, in order.
    pub fn effects(&self) -> Vec<Effect> {
        self.lock().effects.clone()
    }

    /// How many effects match `f`.
    pub fn count(&self, f: impl Fn(&Effect) -> bool) -> usize {
        self.lock().effects.iter().filter(|e| f(e)).count()
    }

    pub fn spawns_of(&self, agent: &AgentId) -> usize {
        self.count(|e| matches!(e, Effect::Spawn { agent: a, .. } if a == agent))
    }

    pub fn prompts_of(&self, agent: &AgentId) -> Vec<String> {
        self.lock().effects.iter().filter_map(|e| if let Effect::Prompt { agent: a, text, .. } = e { (a == agent).then(|| text.clone()) } else { None }).collect()
    }

    pub fn closes_of(&self, agent: &AgentId) -> usize {
        self.count(|e| matches!(e, Effect::Close { agent: a, .. } if a == agent))
    }

    /// The generations of `agent` whose sidecar is up.
    pub fn up(&self, agent: &AgentId) -> Vec<u32> {
        let mut g: Vec<u32> = self.lock().sidecars.keys().filter(|(a, _)| a == agent).map(|(_, g)| *g).collect();
        g.sort();
        g
    }

    /// The turn that runs in that generation, if one does.
    pub fn running(&self, agent: &AgentId, generation: u32) -> Option<u32> {
        self.lock().sidecars.get(&(agent.clone(), generation)).and_then(|s| s.running.as_ref().map(|r| r.0))
    }

    /// The sidecar token the launch of that generation was given.
    pub fn sidecar_token(&self, agent: &AgentId, generation: u32) -> Option<String> {
        self.lock().launched.get(&(agent.clone(), generation)).map(|l| l.sidecar_token.clone())
    }

    /// The agent token the launch of that generation was given (`WORKRIVER_TOKEN`).
    pub fn agent_token(&self, agent: &AgentId, generation: u32) -> Option<String> {
        self.lock().launched.get(&(agent.clone(), generation)).map(|l| l.agent_token.clone())
    }

    /// The launch that generation was started with.
    pub fn launch(&self, agent: &AgentId, generation: u32) -> Option<Launch> {
        self.lock().launched.get(&(agent.clone(), generation)).cloned()
    }

    /// The state the stand-in keeps of an action id of that agent and generation.
    pub fn state_of(&self, agent: &AgentId, generation: u32, action: &ActionId) -> ActionState {
        self.lock().state(&Some((agent.clone(), generation)), action)
    }

    // --- the three states ---

    /// Runs one command with an effect: a repeat of a `done` id gets its outcome; an id
    /// `possibly_issued` is issued again only when `again` allows; otherwise accepted, marked,
    /// written (`effect`), and done, meeting the fault it was told of on the way. The record
    /// only goes forward.
    fn act<T>(&self, of: Of, action: &ActionId, again: Again, from: impl Fn(&Done) -> Option<T>, effect: impl FnOnce(&mut Inner) -> Result<(T, Done), Fail>) -> Result<T, Fail> {
        let mut i = self.lock();
        if i.unreachable {
            return Err(Fail::Unreachable);
        }
        match i.state(&of, action) {
            ActionState::Done(Done::Failed(e)) => return Err(Fail::Harness(e)),
            ActionState::Done(d) => return from(&d).ok_or(Fail::Lost),
            ActionState::PossiblyIssued if again == Again::Never => return Err(Fail::NoConfirmation),
            _ => {}
        }
        let fault = i.next.take();
        write(&mut i, &of, action, fault, effect)
    }
}

/// The write of a command, from its mark to its outcome, meeting `fault` on the way.
fn write<T>(i: &mut Inner, of: &Of, action: &ActionId, fault: Option<Fault>, effect: impl FnOnce(&mut Inner) -> Result<(T, Done), Fail>) -> Result<T, Fail> {
    i.mark(of, action, ActionState::Accepted);
    if fault == Some(Fault::DieBeforeMark) {
        return Err(Fail::Lost);
    }
    let was = i.state(of, action);
    i.mark(of, action, ActionState::PossiblyIssued);
    if fault == Some(Fault::DieAfterMark) {
        return Err(Fail::Lost);
    }
    let (out, done) = match effect(i) {
        Ok(r) => r,
        Err(Fail::Harness(e)) => {
            i.actions.insert((of.clone(), action.clone()), ActionState::Done(Done::Failed(e.clone())));
            return Err(Fail::Harness(e));
        }
        Err(f) => {
            // Nothing was written (the harness is not there): the mark of this call is taken
            // back, never an earlier one.
            if was == ActionState::Accepted {
                i.actions.insert((of.clone(), action.clone()), ActionState::Accepted);
            }
            return Err(f);
        }
    };
    match fault {
        Some(Fault::DieAfterWrite) => return Err(Fail::Lost),
        Some(Fault::LoseConfirmation) => return Err(Fail::NoConfirmation),
        _ => {}
    }
    i.mark(of, action, ActionState::Done(done));
    if fault == Some(Fault::DieAfterOutcome) {
        return Err(Fail::Lost);
    }
    Ok(out)
}

impl Runtime for StandIn {
    fn spawn(&self, action: &ActionId, launch: &Launch) -> Result<Spawned, Fail> {
        let key = (launch.agent.clone(), launch.generation);
        let made = |i: &Inner| i.effects.iter().filter(|e| matches!(e, Effect::Spawn { agent, generation } if (agent, *generation) == (&key.0, key.1))).count();
        let before = made(&self.lock());
        let out = self.act(
            Some(key.clone()),
            action,
            Again::Never,
            |d| if let Done::Spawned(s) = d { Some(s.clone()) } else { None },
            |i| {
                if i.missing.contains(&launch.harness) {
                    return Err(Fail::HarnessMissing);
                }
                i.effects.push(Effect::Spawn { agent: launch.agent.clone(), generation: launch.generation });
                if let Some(e) = launch.model.as_ref().and_then(|m| i.refused_models.get(m)) {
                    return Err(Fail::Harness(e.clone()));
                }
                let runs_model = launch.model.as_ref().map(|m| i.runs.get(m).cloned().unwrap_or_else(|| m.clone()));
                let s = Spawned { runs_model, runs_version: Some("stand-in 1".into()), session: Some(launch.resume.clone().unwrap_or_else(|| format!("session-{}-{}", launch.agent, launch.generation))) };
                i.pids += 1;
                let process = Process { pid: 1000 + i.pids, start: format!("start-{}", i.pids), marker: format!("{}/{}", launch.agent, launch.generation) };
                let sidecar = Sidecar { turn: 0, running: None, started: HashMap::new(), process, hello: s.clone() };
                let hello = i.hello(&sidecar);
                i.sidecars.insert(key.clone(), sidecar);
                i.launched.insert(key.clone(), launch.clone());
                i.notices.push_back((key.0.clone(), key.1, Notice::Hello(hello)));
                Ok((s.clone(), Done::Spawned(s)))
            },
        );
        let mut i = self.lock();
        // A spawn that happened returns late when told, whatever its reply.
        if made(&i) > before && i.hold_spawns {
            i.held += 1;
            while i.hold_spawns {
                i = self.released.wait(i).unwrap_or_else(PoisonError::into_inner);
            }
            i.held -= 1;
        }
        out
    }

    fn prompt(&self, action: &ActionId, agent: &AgentId, generation: u32, text: &str) -> Result<Prompted, Fail> {
        let key = (agent.clone(), generation);
        let of = Some(key.clone());
        let mut i = self.lock();
        if i.unreachable {
            return Err(Fail::Unreachable);
        }
        // Its record first (runtime.md 12.5).
        match i.state(&of, action) {
            ActionState::Done(Done::Prompted { turn }) => return Ok(Prompted::Turn(turn)),
            ActionState::Done(Done::Failed(e)) => return Err(Fail::Harness(e)),
            ActionState::Done(_) => return Err(Fail::Lost),
            ActionState::PossiblyIssued if !i.dedupes_prompts => return Err(Fail::NoConfirmation),
            ActionState::PossiblyIssued => {
                // The harness knows the id: the turn it started, if it started one.
                if let Some(turn) = i.sidecars.get(&key).and_then(|s| s.started.get(action)).copied() {
                    i.mark(&of, action, ActionState::Done(Done::Prompted { turn }));
                    return Ok(Prompted::Turn(turn));
                }
            }
            ActionState::Unknown | ActionState::Accepted => {}
        }
        let Some(s) = i.sidecars.get(&key) else { return Err(Fail::Unreachable) };
        // Then whether the harness is busy: a running turn. Nothing is written or marked.
        if s.running.is_some() {
            i.mark(&of, action, ActionState::Accepted);
            return Ok(Prompted::Busy);
        }
        let fault = i.next.take();
        write(&mut i, &of, action, fault, |i| {
            let s = i.sidecars.get_mut(&key).ok_or(Fail::Unreachable)?;
            s.turn += 1;
            let turn = s.turn;
            s.running = Some((turn, Some(action.clone())));
            s.started.insert(action.clone(), turn);
            i.effects.push(Effect::Prompt { agent: agent.clone(), generation, text: text.to_string() });
            i.notices.push_back((agent.clone(), generation, Notice::State { state: Live::Working, turn }));
            Ok((Prompted::Turn(turn), Done::Prompted { turn }))
        })
    }

    fn interrupt(&self, action: &ActionId, agent: &AgentId, generation: u32, turn: u32) -> Result<(), Fail> {
        let key = (agent.clone(), generation);
        self.act(
            Some(key.clone()),
            action,
            Again::Idempotent,
            |d| matches!(d, Done::Interrupted { .. }).then_some(()),
            |i| {
                let s = i.sidecars.get_mut(&key).ok_or(Fail::Unreachable)?;
                if s.running.as_ref().is_some_and(|r| r.0 == turn) {
                    let (_, started_by) = s.running.take().unwrap_or((turn, None));
                    i.effects.push(Effect::Interrupt { agent: agent.clone(), generation, turn });
                    let ended = Notice::TurnEnded { turn, how: How::Interrupted, started_by, stopped_by: Some(action.clone()), posts: Posts::Unknown };
                    i.notices.push_back((agent.clone(), generation, ended));
                    i.notices.push_back((agent.clone(), generation, Notice::State { state: Live::Idle, turn }));
                }
                Ok(((), Done::Interrupted { turn }))
            },
        )
    }

    fn close(&self, action: &ActionId, agent: &AgentId, generation: u32) -> Result<CloseOutcome, Fail> {
        let key = (agent.clone(), generation);
        self.act(
            Some(key.clone()),
            action,
            Again::Idempotent,
            |d| if let Done::Closed(o) = d { Some(o.clone()) } else { None },
            |i| {
                let mut out = CloseOutcome::default();
                if let Some(s) = i.sidecars.remove(&key) {
                    i.effects.push(Effect::Close { agent: agent.clone(), generation });
                    out.ended.push(s.process);
                }
                Ok((out.clone(), Done::Closed(out)))
            },
        )
    }

    fn sweep(&self, action: &ActionId, processes: &[Process]) -> Result<Vec<(Process, ProcessOutcome)>, Fail> {
        self.act(
            None,
            action,
            Again::Idempotent,
            |d| if let Done::Swept(o) = d { Some(o.clone()) } else { None },
            |i| {
                let mut out = Vec::new();
                for p in processes {
                    let outcome = if i.unreadable.contains(&p.pid) {
                        ProcessOutcome::Unverifiable
                    } else if let Some(at) = i.leftovers.iter().position(|l| l == p) {
                        // Checked again at the signal: pid, start and marker still match.
                        let gone = i.leftovers.remove(at);
                        i.effects.push(Effect::Signal { process: gone });
                        ProcessOutcome::Ended
                    } else if i.leftovers.iter().any(|l| l.pid == p.pid) {
                        // Another process holds that pid now: not signalled.
                        ProcessOutcome::Alive
                    } else {
                        ProcessOutcome::Ended
                    };
                    out.push((p.clone(), outcome));
                }
                Ok((out.clone(), Done::Swept(out)))
            },
        )
    }

    fn asked(&self, agent: &AgentId, generation: u32, action: &ActionId) -> Result<ActionState, Fail> {
        let i = self.lock();
        if i.unreachable {
            return Err(Fail::Unreachable);
        }
        Ok(i.state(&Some((agent.clone(), generation)), action))
    }

    fn asked_sweep(&self, action: &ActionId) -> Result<ActionState, Fail> {
        let i = self.lock();
        if i.unreachable {
            return Err(Fail::Unreachable);
        }
        Ok(i.state(&None, action))
    }

    fn live(&self, agent: &AgentId, generation: u32) -> Liveness {
        let i = self.lock();
        if i.unreachable {
            return Liveness::NotKnown;
        }
        match i.sidecars.get(&(agent.clone(), generation)) {
            Some(s) => Liveness::Alive(i.hello(s)),
            // The stand-in sees the whole machine: no sidecar and no harness is known dead.
            None => Liveness::Dead,
        }
    }
}
