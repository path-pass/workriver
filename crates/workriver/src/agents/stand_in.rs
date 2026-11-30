//! N1's stand-in for the agent runtime (README 9.1): it keeps the three states of an action id
//! as a sidecar would, **counts every effect it is asked for**, and can be told,
//! independently: to lose the confirmation while the effect happened; to die before the mark,
//! after the mark, after the write, after the outcome; to be unreachable; to return a spawn
//! late. It is a public module of the library, not `cfg(test)`, so that the tests of later
//! slices use it too. Nothing in a running daemon uses it.
//!
//! "Dies" is the sidecar dying in the middle of the command: the command comes back
//! [`Fail::Lost`] and the sidecar comes back with its durable record of action ids, the harness
//! still alive. An id it has marked `possibly_issued` is issued again only where the effect
//! is idempotent on its exact target (a stop of a named turn, a close of a named generation,
//! a signal to a process that still matches), or for a prompt when it is told it deduplicates
//! prompts by id (inputs.md 1.3); otherwise never.
//!
//! Its sidecars send nothing by themselves: a test plays the harness ([`StandIn::end_turn`],
//! [`StandIn::die`], …) and takes the notices with [`StandIn::take_notices`], to hand them to
//! `agents` as the entry would, with the sidecar's own token ([`StandIn::sidecar_token`]).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use workriver_chat::Posts;

use super::runtime::{ActionId, ActionState, CloseOutcome, Done, Fail, How, Launch, Live, Notice, Process, ProcessOutcome, Runtime, Spawned};
use crate::ids::AgentId;

/// Where the next command dies, or what it loses (one at a time, for the next command that
/// has an effect).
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
}

#[derive(Default)]
struct Inner {
    actions: HashMap<ActionId, ActionState>,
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

    /// While set, every command answers [`Fail::Unreachable`] and nothing happens.
    pub fn unreachable(&self, on: bool) {
        self.lock().unreachable = on;
    }

    /// Whether the harness deduplicates prompts by their action id (then a `possibly_issued`
    /// prompt is issued again).
    pub fn dedupes_prompts(&self, on: bool) {
        self.lock().dedupes_prompts = on;
    }

    /// While set, a spawn makes its effect and then waits for [`StandIn::release`] before it
    /// returns: a spawn that returns late.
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
            i.notices.push_back((agent.clone(), generation, Notice::Gone));
        }
    }

    /// The sidecar of that generation says the quota is exhausted.
    pub fn quota(&self, agent: &AgentId, generation: u32, until: Option<&str>) {
        self.lock().notices.push_back((agent.clone(), generation, Notice::Quota { until: until.map(str::to_string) }));
    }

    /// Every notice its sidecars sent, oldest first: (agent, generation, notice).
    pub fn take_notices(&self) -> Vec<(AgentId, u32, Notice)> {
        self.lock().notices.drain(..).collect()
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

    /// The state the stand-in keeps of an action id.
    pub fn state_of(&self, action: &ActionId) -> ActionState {
        self.lock().actions.get(action).cloned().unwrap_or(ActionState::Unknown)
    }

    // --- the three states ---

    /// Runs one command with an effect: a repeat of a `done` id gets its outcome; an id
    /// `possibly_issued` is issued again only when `again` allows; otherwise accepted, marked,
    /// written (`effect`), and done, meeting the fault it was told of on the way.
    fn act<T>(&self, action: &ActionId, again: Again, from: impl Fn(&Done) -> Option<T>, effect: impl FnOnce(&mut Inner) -> Result<(T, Done), Fail>) -> Result<T, Fail> {
        let mut i = self.lock();
        if i.unreachable {
            return Err(Fail::Unreachable);
        }
        match i.actions.get(action).cloned() {
            Some(ActionState::Done(d)) => return from(&d).ok_or(Fail::Lost),
            Some(ActionState::PossiblyIssued) if again == Again::Never => return Err(Fail::NoConfirmation),
            _ => {}
        }
        let fault = i.next.take();
        i.actions.insert(action.clone(), ActionState::Accepted);
        if fault == Some(Fault::DieBeforeMark) {
            return Err(Fail::Lost);
        }
        i.actions.insert(action.clone(), ActionState::PossiblyIssued);
        if fault == Some(Fault::DieAfterMark) {
            return Err(Fail::Lost);
        }
        let (out, done) = match effect(&mut i) {
            Ok(r) => r,
            Err(Fail::Harness(e)) => {
                i.actions.insert(action.clone(), ActionState::Done(Done::Failed(e.clone())));
                return Err(Fail::Harness(e));
            }
            Err(f) => {
                // Nothing was written: the harness is not there.
                i.actions.insert(action.clone(), ActionState::Accepted);
                return Err(f);
            }
        };
        match fault {
            Some(Fault::DieAfterWrite) => return Err(Fail::Lost),
            Some(Fault::LoseConfirmation) => return Err(Fail::NoConfirmation),
            _ => {}
        }
        i.actions.insert(action.clone(), ActionState::Done(done));
        if fault == Some(Fault::DieAfterOutcome) {
            return Err(Fail::Lost);
        }
        Ok(out)
    }
}

impl Runtime for StandIn {
    fn spawn(&self, action: &ActionId, launch: &Launch) -> Result<Spawned, Fail> {
        let key = (launch.agent.clone(), launch.generation);
        let out = self.act(
            action,
            Again::Never,
            |d| if let Done::Spawned(s) = d { Some(s.clone()) } else { None },
            |i| {
                if i.missing.contains(&launch.harness) {
                    return Err(Fail::HarnessMissing);
                }
                if let Some(e) = launch.model.as_ref().and_then(|m| i.refused_models.get(m)) {
                    i.effects.push(Effect::Spawn { agent: launch.agent.clone(), generation: launch.generation });
                    return Err(Fail::Harness(e.clone()));
                }
                i.effects.push(Effect::Spawn { agent: launch.agent.clone(), generation: launch.generation });
                i.sidecars.insert(key.clone(), Sidecar { turn: 0, running: None });
                i.launched.insert(key.clone(), launch.clone());
                let runs_model = launch.model.as_ref().map(|m| i.runs.get(m).cloned().unwrap_or_else(|| m.clone()));
                let s = Spawned { runs_model, runs_version: Some("stand-in 1".into()), session: Some(launch.resume.clone().unwrap_or_else(|| format!("session-{}-{}", launch.agent, launch.generation))) };
                Ok((s.clone(), Done::Spawned(s)))
            },
        );
        let mut i = self.lock();
        if out.is_ok() && i.hold_spawns {
            i.held += 1;
            while i.hold_spawns {
                i = self.released.wait(i).unwrap_or_else(PoisonError::into_inner);
            }
            i.held -= 1;
        }
        out
    }

    fn prompt(&self, action: &ActionId, agent: &AgentId, generation: u32, text: &str) -> Result<u32, Fail> {
        let again = if self.lock().dedupes_prompts { Again::Idempotent } else { Again::Never };
        let key = (agent.clone(), generation);
        self.act(
            action,
            again,
            |d| if let Done::Prompted { turn } = d { Some(*turn) } else { None },
            |i| {
                let s = i.sidecars.get_mut(&key).ok_or(Fail::Unreachable)?;
                if s.running.as_ref().is_some_and(|(_, by)| by.as_ref() == Some(action)) {
                    // Deduplicated by its id: the same turn, no second effect.
                    let turn = s.running.as_ref().map(|r| r.0).unwrap_or(s.turn);
                    return Ok((turn, Done::Prompted { turn }));
                }
                s.turn += 1;
                let turn = s.turn;
                s.running = Some((turn, Some(action.clone())));
                i.effects.push(Effect::Prompt { agent: agent.clone(), generation, text: text.to_string() });
                i.notices.push_back((agent.clone(), generation, Notice::State { state: Live::Working, turn }));
                Ok((turn, Done::Prompted { turn }))
            },
        )
    }

    fn interrupt(&self, action: &ActionId, agent: &AgentId, generation: u32, turn: u32) -> Result<(), Fail> {
        let key = (agent.clone(), generation);
        self.act(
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
            action,
            Again::Idempotent,
            |d| if let Done::Closed(o) = d { Some(o.clone()) } else { None },
            |i| {
                let mut out = CloseOutcome::default();
                if i.sidecars.remove(&key).is_some() {
                    i.effects.push(Effect::Close { agent: agent.clone(), generation });
                    out.ended.push(format!("{agent}/{generation}"));
                }
                Ok((out.clone(), Done::Closed(out)))
            },
        )
    }

    fn sweep(&self, action: &ActionId, processes: &[Process]) -> Result<Vec<(Process, ProcessOutcome)>, Fail> {
        self.act(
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

    fn asked(&self, action: &ActionId) -> Result<ActionState, Fail> {
        let i = self.lock();
        if i.unreachable {
            return Err(Fail::Unreachable);
        }
        Ok(i.actions.get(action).cloned().unwrap_or(ActionState::Unknown))
    }

    fn live(&self, agent: &AgentId, generation: u32) -> Result<bool, Fail> {
        let i = self.lock();
        if i.unreachable {
            return Err(Fail::Unreachable);
        }
        Ok(i.sidecars.contains_key(&(agent.clone(), generation)))
    }
}
