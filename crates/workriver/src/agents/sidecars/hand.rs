//! The hand (sidecar.md 6.0, rule B): per agent, the one place the daemon takes the agent's
//! instance lock, the lock's one waiter, and the executions in their turn.
//!
//! - **One execution at a time per agent** (B4): an execution takes the agent's turn
//!   ([`Hands::turn`]) and keeps it until it ends; the next one waits for it. The turn is no
//!   lock of the kernel's and holds nothing a sidecar needs.
//! - **The lock, without a wait** ([`Hands::try_lock`]). Held by a sidecar: the execution is
//!   put aside ([`Hands::aside`]), holding neither the lock nor the turn (B6), and the lock's
//!   one waiter gives the lock, when it comes free, to the first of those put aside, in order;
//!   with none, it lets it go at once. Either way the agent is looked at again (2.6).
//! - **From the sweep before a spawn to the spawn** the lock is kept ([`Turn::keep`]) with the
//!   turn, and `spawn` takes it ([`Hands::kept`]); `kill` lets it go ([`Hands::told_off`]).
//!   From that sweep's ask until either, the generation is not started (2.2).

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use workriver_sidecar::host::lock::{self, Lock, Refused};

use super::{helper, lock as guard};
use crate::agents::daemon::Handle;
use crate::agents::runtime::Event;
use crate::ids::AgentId;

/// What one agent's hand holds.
#[derive(Default)]
struct Hand {
    /// An execution of this agent acts (or the lock is kept for a spawn): it has the turn.
    busy: bool,
    /// Put aside for the lock, in their order: each waits on its channel for the lock.
    aside: Vec<Sender<Lock>>,
    /// The lock's one waiter runs.
    waiting: bool,
    /// The lock kept after the sweep before a spawn, for that generation's spawn.
    kept: Option<(u32, Lock)>,
    /// The generations whose sweep before a spawn was asked and whose spawn was neither made
    /// nor told off (2.2: `NotStarted`).
    not_started: BTreeSet<u32>,
    /// The launches told off (`kill`): an execution of theirs ends with nothing sent.
    told_off: BTreeSet<u32>,
    /// A look found the lock held by an execution of this runtime: the look comes again at
    /// the end of the turn.
    looked: bool,
}

pub(super) struct Hands {
    hands: Mutex<HashMap<AgentId, Hand>>,
    free: Condvar,
    queue: Handle,
}

/// What a try for the lock gave.
pub(super) enum Tried {
    Taken(Lock),
    /// A sidecar, or another process, holds it.
    Held,
    /// An execution of this runtime holds it (or keeps it for a spawn).
    Ours,
    Failed(String),
}

/// An agent's turn, held by one execution until it is dropped.
pub(super) struct Turn {
    hands: Arc<Hands>,
    agent: AgentId,
    kept: bool,
}

impl Hands {
    pub fn new(queue: Handle) -> Arc<Hands> {
        Arc::new(Hands { hands: Mutex::default(), free: Condvar::new(), queue })
    }

    /// The turn of `agent`, when the execution before it has ended.
    pub fn turn(self: &Arc<Hands>, agent: &AgentId) -> Turn {
        let mut h = guard(&self.hands);
        while h.get(agent).is_some_and(|a| a.busy) {
            h = self.free.wait(h).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        h.entry(agent.clone()).or_default().busy = true;
        Turn { hands: Arc::clone(self), agent: agent.clone(), kept: false }
    }

    /// The lock of `agent`'s instance directory `dir`, tried once without a wait: the one
    /// place the daemon takes it.
    pub fn try_lock(&self, agent: &AgentId, dir: &std::path::Path) -> Tried {
        if guard(&self.hands).get(agent).is_some_and(|a| a.kept.is_some()) {
            return Tried::Ours;
        }
        match lock::try_once(dir) {
            Ok(l) => Tried::Taken(l),
            Err(Refused::Held) => Tried::Held,
            Err(Refused::Directory(e) | Refused::NotTheLock(e)) => Tried::Failed(e),
        }
    }

    /// The lock of `agent` for a reader that takes no turn (the list): `Ours` while an
    /// execution of this runtime has the turn or keeps the lock (what the directory shows is
    /// its, and is not read meanwhile); else tried once, without a wait, in the same step.
    pub fn peek(&self, agent: &AgentId, dir: &std::path::Path) -> Tried {
        let h = guard(&self.hands);
        if h.get(agent).is_some_and(|a| a.busy || a.kept.is_some()) {
            return Tried::Ours;
        }
        match lock::try_once(dir) {
            Ok(l) => Tried::Taken(l),
            Err(Refused::Held) => Tried::Held,
            Err(Refused::Directory(e) | Refused::NotTheLock(e)) => Tried::Failed(e),
        }
    }

    /// The turn of `agent` for a look (2.6), without a wait: the look holds the lock only
    /// within a turn, as every holder of the daemon's does (B6). None while an execution of
    /// this runtime has it (or keeps its lock for a spawn), and the look is owed at that turn's
    /// end, in the same step as the turn is seen taken, so no end comes between.
    pub fn look_turn(self: &Arc<Hands>, agent: &AgentId) -> Option<Turn> {
        let mut h = guard(&self.hands);
        let a = h.entry(agent.clone()).or_default();
        if a.busy {
            a.looked = true;
            return None;
        }
        a.busy = true;
        Some(Turn { hands: Arc::clone(self), agent: agent.clone(), kept: false })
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

    /// The turn of `agent` ends: the one place `busy` is cleared, whoever ends it; whether a
    /// look is owed at its end, which is put to the queue at once (the flag consumed here).
    fn end_turn(&self, mut h: std::sync::MutexGuard<'_, HashMap<AgentId, Hand>>, agent: &AgentId) {
        let looked = h.get_mut(agent).is_some_and(|a| {
            a.busy = false;
            std::mem::take(&mut a.looked)
        });
        drop(h);
        self.free.notify_all();
        if looked {
            self.queue.put(Event::Look { agent: agent.clone() });
        }
    }

    /// An execution put aside for the lock (B6), its turn given back first: the lock comes on
    /// the channel when the waiter has it, in the order of those put aside. The one waiter is
    /// started if none runs; one that cannot start leaves the execution's channel closed.
    pub fn aside(self: &Arc<Hands>, turn: Turn, dir: PathBuf) -> Receiver<Lock> {
        let agent = turn.agent.clone();
        drop(turn);
        let (tx, rx) = channel();
        guard(&self.hands).entry(agent.clone()).or_default().aside.push(tx);
        self.wait(&agent, dir);
        rx
    }

    /// The lock's one waiter for `agent` (2.6), started unless it runs. When the lock comes
    /// free it is given to the first put aside whose channel is open, and waited for again
    /// once that one lets it go; with none put aside it is let go at once and the waiter ends.
    /// Each time, the agent is looked at again.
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
            loop {
                let got = lock::wait(&dir);
                let mut h = guard(&hands.hands);
                let a = h.entry(who.clone()).or_default();
                let mut lock = match got {
                    Ok(l) => Some(l),
                    Err(e) => {
                        tracing::warn!(dir = %dir.display(), error = ?e, "the wait for an instance lock failed");
                        // Those put aside are let go: their channels close, and each ends.
                        a.aside.clear();
                        None
                    }
                };
                while let Some(l) = lock.take() {
                    if a.aside.is_empty() {
                        drop(l);
                        break;
                    }
                    let next = a.aside.remove(0);
                    if let Err(back) = next.send(l) {
                        lock = Some(back.0);
                    }
                }
                let more = !a.aside.is_empty();
                if !more {
                    a.waiting = false;
                }
                drop(h);
                hands.queue.put(Event::Look { agent: who.clone() });
                if !more {
                    return;
                }
            }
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

    /// The sweep before `agent`'s `generation` was asked: not started until its spawn or
    /// `kill`.
    pub fn asked(&self, agent: &AgentId, generation: u32) {
        let mut h = guard(&self.hands);
        let a = h.entry(agent.clone()).or_default();
        a.not_started.insert(generation);
        a.told_off.remove(&generation);
    }

    pub fn not_started(&self, agent: &AgentId, generation: u32) -> bool {
        guard(&self.hands).get(agent).is_some_and(|a| a.not_started.contains(&generation))
    }

    pub fn is_told_off(&self, agent: &AgentId, generation: u32) -> bool {
        guard(&self.hands).get(agent).is_some_and(|a| a.told_off.contains(&generation))
    }

    /// The lock kept for `agent`'s `generation`'s spawn, taken out by it.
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

    /// The spawn of `agent`'s `generation` is made, or failed: it is not "not started" any
    /// more; when it `took` the kept lock, the turn that lock held goes. A spawn that took none
    /// holds no turn and ends none.
    pub fn spawned(&self, agent: &AgentId, generation: u32, took: bool) {
        let mut h = guard(&self.hands);
        let Some(a) = h.get_mut(agent) else { return };
        a.not_started.remove(&generation);
        if took {
            self.end_turn(h, agent);
        }
    }

    /// `kill` of `agent`'s `generation` (2.7): the lock kept for it is let go, it is not
    /// started any more, and an execution of its launch still to come ends with nothing sent.
    pub fn told_off(&self, agent: &AgentId, generation: u32) {
        let mut h = guard(&self.hands);
        let Some(a) = h.get_mut(agent) else { return };
        a.told_off.insert(generation);
        a.not_started.remove(&generation);
        if a.kept.as_ref().is_some_and(|(g, _)| *g == generation) {
            a.kept = None;
            self.end_turn(h, agent);
        }
    }
}

impl Turn {
    /// The lock this turn took, kept for the spawn of `generation` (B3): the turn with it.
    pub fn keep(mut self, generation: u32, l: Lock) {
        let mut h = guard(&self.hands.hands);
        let a = h.entry(self.agent.clone()).or_default();
        a.kept = Some((generation, l));
        self.kept = true;
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        self.hands.end_turn(guard(&self.hands.hands), &self.agent);
    }
}
