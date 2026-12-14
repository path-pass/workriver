//! The hand (sidecar.md 6.0, rule B): per agent, the one place the daemon takes the agent's
//! instance lock, the lock's one waiter, and the executions in their turn.
//!
//! - **The daemon uses an agent's lock only inside that agent's turn** (B6). A [`Turn`] takes
//!   it ([`Turn::try_lock`], once, without a wait) and holds it; the turn's end lets it go, or
//!   keeps it for a spawn ([`Turn::keep`]), in the one operation of the hand that ends the turn
//!   and reads whether the launch was told off.
//! - **Two kinds of turn.** An execution's ([`Hands::turn`]): one at a time per agent (B4); the
//!   next one waits for it. A reader's (a look, the list: one read, nothing waited for in it;
//!   [`Hands::read`]): another reader waits for it, and finds an execution's taken.
//! - **Held by a sidecar**: the execution is put aside ([`Hands::aside`]), holding neither the
//!   lock nor the turn, and the lock's one waiter blocks in the kernel's wait. **Its wait
//!   obtains the lock only to let it go at once**: it wakes those put aside (a wake, no lock),
//!   each asks its turn and tries the lock in it, and the agent is looked at again (2.6). While
//!   the waiter runs, a lock held by nothing identified may be its, for an instant.
//! - **From the sweep before a spawn to the spawn** the lock is kept with the turn, and `spawn`
//!   takes it ([`Hands::kept`]); `kill` lets it go ([`Hands::told_off`]).
//! - **The launch state** only moves forward ([`Launch`]): set by the ask, the spawn and `kill`
//!   alone, in any order (2.2).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use workriver_sidecar::host::lock::{self, Lock, Refused};

use super::{helper, lock as guard};
use crate::agents::daemon::Handle;
use crate::agents::runtime::Event;
use crate::ids::AgentId;

/// Whose an agent's turn is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A look or the list: one read, nothing waited for in it.
    Read,
    /// An execution, or the lock kept for a spawn.
    Execute,
}

/// Where a generation's launch stands, only forward: pending (its sweep before the spawn asked:
/// not started, 2.2), then spawned (made or failed) or off (`kill`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Launch { Pending, Spawned, Off }

/// What one agent's hand holds.
#[derive(Default)]
struct Hand {
    turn: Option<Kind>,
    /// Put aside for the lock: each is woken (no lock) when the waiter saw it free.
    aside: Vec<(Option<u32>, Sender<()>)>,
    /// The lock's one waiter runs.
    waiting: bool,
    /// The lock kept after the sweep before a spawn, for that generation's spawn.
    kept: Option<(u32, Lock)>,
    /// Each generation's launch state; none: nothing asked of it.
    launch: BTreeMap<u32, Launch>,
    /// A look found an execution's turn: the look comes again at that turn's end.
    looked: bool,
}

type Hold<'a> = MutexGuard<'a, HashMap<AgentId, Hand>>;

pub(super) struct Hands {
    hands: Mutex<HashMap<AgentId, Hand>>,
    free: Condvar,
    queue: Handle,
    /// A test's hold at a named point: `waiter_got` (the waiter, between its wait's return and
    /// the lock's release), `read` (a reader admitted, its turn held) and `read_woken` (a reader
    /// that waited, woken, before it looks again), each with the hand's mutex let go; and,
    /// under the mutex (it must not block there), `read_queued` and `turn_queued` (a reader,
    /// an execution, about to wait for the turn).
    #[cfg(feature = "stand-in")]
    pub at: Mutex<Option<Point>>,
}

/// A test's hold at a point of the hand.
#[cfg(feature = "stand-in")]
pub(super) type Point = Arc<dyn Fn(&str) + Send + Sync>;

/// What a try for the lock in a turn gave.
pub(super) enum Tried {
    /// The turn holds it.
    Taken,
    /// Another holds it; `waiting`: the lock's waiter ran at the try, so a holder that is not
    /// identified may be the waiter, for the instant before it lets the lock go.
    Held { waiting: bool },
    Failed(String),
}

/// An agent's turn, and the lock while it holds it, until it is dropped (or kept).
pub(super) struct Turn {
    hands: Arc<Hands>,
    agent: AgentId,
    lock: Option<Lock>,
    /// Kept for a spawn: its end is the spawn's, or `kill`'s.
    kept: bool,
}

impl Hands {
    pub fn new(queue: Handle) -> Arc<Hands> {
        Arc::new(Hands {
            hands: Mutex::default(),
            free: Condvar::new(),
            queue,
            #[cfg(feature = "stand-in")]
            at: Mutex::default(),
        })
    }

    fn at(&self, _point: &str) {
        #[cfg(feature = "stand-in")]
        {
            let at = guard(&self.at).clone();
            if let Some(at) = at {
                at(_point);
            }
        }
    }

    fn turn_of(self: &Arc<Hands>, agent: &AgentId) -> Turn {
        Turn { hands: Arc::clone(self), agent: agent.clone(), lock: None, kept: false }
    }

    /// An execution's turn of `agent`, when the turn before it has ended.
    pub fn turn(self: &Arc<Hands>, agent: &AgentId) -> Turn {
        let mut h = guard(&self.hands);
        while h.get(agent).is_some_and(|a| a.turn.is_some()) {
            self.at("turn_queued");
            h = self.free.wait(h).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        h.entry(agent.clone()).or_default().turn = Some(Kind::Execute);
        self.turn_of(agent)
    }

    /// A reader's turn of `agent`: after another reader's; none while an execution has it (or
    /// keeps its lock for a spawn), and then, when `owe` (a look, 2.6), the look is owed at that
    /// turn's end, in the same step as the turn is seen taken, so no end comes between.
    pub fn read(self: &Arc<Hands>, agent: &AgentId, owe: bool) -> Option<Turn> {
        let mut h = guard(&self.hands);
        while h.get(agent).is_some_and(|a| a.turn == Some(Kind::Read)) {
            self.at("read_queued");
            h = self.free.wait(h).unwrap_or_else(std::sync::PoisonError::into_inner);
            #[cfg(feature = "stand-in")]
            {
                drop(h);
                self.at("read_woken");
                h = guard(&self.hands);
            }
        }
        let a = h.entry(agent.clone()).or_default();
        if a.turn.is_some() {
            a.looked |= owe;
            return None;
        }
        a.turn = Some(Kind::Read);
        drop(h);
        self.at("read");
        Some(self.turn_of(agent))
    }

    /// The turn of a look (2.6): [`Hands::read`], the look owed at an execution's end.
    pub fn look_turn(self: &Arc<Hands>, agent: &AgentId) -> Option<Turn> {
        self.read(agent, true)
    }

    /// Whether the lock's waiter of `agent` runs (a unit test's).
    #[cfg(test)]
    pub fn waiting(&self, agent: &AgentId) -> bool {
        guard(&self.hands).get(agent).is_some_and(|a| a.waiting)
    }

    /// Whether a lock is kept for `agent`'s `generation`'s spawn (B3).
    pub fn keeps(&self, agent: &AgentId, generation: u32) -> bool {
        guard(&self.hands).get(agent).is_some_and(|a| a.kept.as_ref().is_some_and(|(g, _)| *g == generation))
    }

    /// The turn of `agent` ends, with `lock`, which goes in the same operation: the one place a
    /// turn is cleared, whoever ends it; a look owed at its end is put to the queue at once.
    fn end(&self, mut h: Hold<'_>, agent: &AgentId, lock: Option<Lock>) {
        drop(lock);
        let looked = h.get_mut(agent).is_some_and(|a| {
            a.turn = None;
            std::mem::take(&mut a.looked)
        });
        drop(h);
        self.free.notify_all();
        if looked {
            self.queue.put(Event::Look { agent: agent.clone() });
        }
    }

    /// An execution put aside for the lock (B6), its turn given back first: woken when the
    /// waiter saw the lock free, it asks its turn and tries the lock again. The one waiter is
    /// started if none runs; one that cannot start, or whose wait failed, leaves the channel
    /// closed.
    pub fn aside(self: &Arc<Hands>, turn: Turn, dir: PathBuf, launch: Option<u32>) -> Option<Receiver<()>> {
        let agent = turn.agent.clone();
        drop(turn);
        let (tx, rx) = channel();
        // O2 may already have run. Check and register under its lock.
        let mut h = guard(&self.hands);
        let a = h.entry(agent.clone()).or_default();
        if launch.is_some_and(|g| a.launch.get(&g) == Some(&Launch::Off)) {
            return None;
        }
        a.aside.push((launch, tx));
        drop(h);
        self.wait(&agent, dir);
        Some(rx)
    }

    /// The lock's one waiter for `agent` (2.6), started unless it runs. Its kernel wait obtains
    /// the lock only to let it go at once, before the waiter is said to end (under the hand's
    /// mutex); then those put aside are woken and the agent is looked at again.
    pub fn wait(self: &Arc<Hands>, agent: &AgentId, dir: PathBuf) -> bool {
        {
            let mut h = guard(&self.hands);
            let a = h.entry(agent.clone()).or_default();
            if a.waiting {
                return true;
            }
            a.waiting = true;
        }
        let (hands, who) = (Arc::clone(self), agent.clone());
        let started = helper("sidecar-lock", move || {
            let got = lock::wait(&dir);
            hands.at("waiter_got");
            let mut h = guard(&hands.hands);
            let a = h.entry(who.clone()).or_default();
            match got {
                Ok(l) => {
                    drop(l);
                    for (_, w) in a.aside.drain(..) {
                        let _ = w.send(());
                    }
                }
                Err(e) => {
                    tracing::warn!(dir = %dir.display(), error = ?e, "the wait for an instance lock failed");
                    // Those put aside are let go: their channels close, and each ends.
                    a.aside.clear();
                }
            }
            a.waiting = false;
            drop(h);
            hands.queue.put(Event::Look { agent: who });
        });
        if let Err(e) = started {
            tracing::error!(error = %e, "the thread that waits for an instance lock cannot start");
            let mut h = guard(&self.hands);
            let a = h.entry(agent.clone()).or_default();
            a.waiting = false;
            a.aside.clear();
            return false;
        }
        true
    }

    /// The launch of `agent`'s `generation` moves to `to`, unless it stands there or beyond.
    fn advance(a: &mut Hand, generation: u32, to: Launch) {
        let now = a.launch.entry(generation).or_insert(to);
        if *now == Launch::Pending {
            *now = to;
        }
    }

    fn launch(&self, agent: &AgentId, generation: u32) -> Option<Launch> {
        guard(&self.hands).get(agent).and_then(|a| a.launch.get(&generation).copied())
    }

    /// The sweep before `agent`'s `generation` was asked: pending, unless it stands further.
    pub fn asked(&self, agent: &AgentId, generation: u32) {
        Self::advance(guard(&self.hands).entry(agent.clone()).or_default(), generation, Launch::Pending);
    }

    /// Asked and neither spawned nor told off (2.2: `NotStarted`).
    pub fn not_started(&self, agent: &AgentId, generation: u32) -> bool {
        self.launch(agent, generation) == Some(Launch::Pending)
    }

    /// Only this machine process remembers making the spawn.
    pub fn launched_here(&self, agent: &AgentId, generation: u32) -> bool {
        self.launch(agent, generation) == Some(Launch::Spawned)
    }

    pub fn is_told_off(&self, agent: &AgentId, generation: u32) -> bool {
        self.launch(agent, generation) == Some(Launch::Off)
    }

    /// The lock kept for `agent`'s `generation`'s spawn, taken out by it: the kept turn is the
    /// spawn's until [`Hands::spawned`].
    pub fn kept(&self, agent: &AgentId, generation: u32) -> Option<Lock> {
        let mut h = guard(&self.hands);
        let a = h.get_mut(agent)?;
        match a.kept.take() {
            Some((g, l)) if g == generation => Some(l),
            other => {
                a.kept = other;
                None
            }
        }
    }

    /// The spawn of `agent`'s `generation` is made, or failed: spawned, unless told off; when it
    /// `took` the kept lock, the turn that lock held goes. A spawn that took none holds no turn
    /// and ends none.
    pub fn spawned(&self, agent: &AgentId, generation: u32, took: bool) {
        let mut h = guard(&self.hands);
        let a = h.entry(agent.clone()).or_default();
        Self::advance(a, generation, Launch::Spawned);
        if took {
            self.end(h, agent, None);
        }
    }

    /// `kill` of `agent`'s `generation` (2.7): off, unless spawned; the lock kept for it is let
    /// go with its turn, and an execution of its launch, now or still to come, ends with nothing
    /// sent.
    pub fn told_off(&self, agent: &AgentId, generation: u32) {
        let mut h = guard(&self.hands);
        let a = h.entry(agent.clone()).or_default();
        Self::advance(a, generation, Launch::Off);
        // The old lock holder need never leave. Release this launch alone.
        a.aside.retain(|(launch, wake)| {
            if *launch == Some(generation) {
                let _ = wake.send(());
                return false;
            }
            true
        });
        if a.kept.as_ref().is_some_and(|(g, _)| *g == generation) {
            let lock = a.kept.take().map(|(_, l)| l);
            self.end(h, agent, lock);
        }
    }
}

impl Turn {
    /// The lock of the agent's instance directory `dir`, tried once without a wait (the one
    /// place the daemon takes it), held by this turn.
    pub fn try_lock(&mut self, dir: &Path) -> Tried {
        // The waiter's state read with the try, under the hand's mutex: it lets the lock go
        // before it is said to end.
        let h = guard(&self.hands.hands);
        let waiting = h.get(&self.agent).is_some_and(|a| a.waiting);
        match lock::try_once(dir) {
            Ok(l) => {
                self.lock = Some(l);
                Tried::Taken
            }
            Err(Refused::Held) => Tried::Held { waiting },
            Err(Refused::Directory(e) | Refused::NotTheLock(e)) => Tried::Failed(e),
        }
    }

    pub fn locked(&self) -> bool {
        self.lock.is_some()
    }

    /// The turn's end for the sweep before the spawn of `generation` (B3), in one operation of
    /// the hand: unless that launch was told off, its lock is kept for the spawn with the turn;
    /// else both go. Whether it was kept.
    pub fn keep(mut self, generation: u32) -> bool {
        let hands = Arc::clone(&self.hands);
        let mut h = guard(&hands.hands);
        let lock = self.lock.take();
        self.kept = true;
        let a = h.entry(self.agent.clone()).or_default();
        match lock {
            Some(l) if a.launch.get(&generation) != Some(&Launch::Off) => {
                a.kept = Some((generation, l));
                true
            }
            lock => {
                hands.end(h, &self.agent, lock);
                false
            }
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        let lock = self.lock.take();
        self.hands.end(guard(&self.hands.hands), &self.agent, lock);
    }
}
