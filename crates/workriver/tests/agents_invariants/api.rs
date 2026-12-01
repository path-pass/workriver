//! The adapter between the generator and the module's API: the only part of the test that
//! follows the module's signatures. (At f8aa540 it was the same calls in that build's terms:
//! `asked(action)`, `live -> Result<bool, Fail>`, `prompt -> Result<u32, Fail>`, `UnderWay`.)

use super::*;

impl Runtime for Sched<'_> {
    fn spawn(&self, action: &ActionId, launch: &Launch) -> Result<Spawned, Fail> {
        self.judge_doubts();
        let at = self.arrive(&launch.agent);
        self.gate.park(format!("spawn {}/{}", launch.agent, launch.generation), true);
        let before = self.effects();
        let out = self.rt.spawn(action, launch);
        self.on_spawn(&launch.agent, launch.generation, &at, before);
        if matches!(out, Err(Fail::Unreachable | Fail::Lost | Fail::NoConfirmation)) {
            self.doubted(&launch.agent, Doubt::Spawn(launch.generation));
        }
        self.count(action, self.new_effects(before).iter().filter(|e| matches!(e, Effect::Spawn { .. })).count());
        // A spawn may come back late.
        self.gate.park(format!("spawn {}/{} returns", launch.agent, launch.generation), false);
        out
    }

    fn prompt(&self, action: &ActionId, agent: &AgentId, generation: u32, text: &str) -> Result<Prompted, Fail> {
        self.judge_doubts();
        let at = self.arrive(agent);
        self.gate.park(format!("prompt {agent}/{generation}"), true);
        let running = self.rt.running(agent, generation);
        let now = self.arrive(agent);
        let before = self.effects();
        let out = self.rt.prompt(action, agent, generation, text);
        self.on_prompt(agent, generation, &at, &now, running, before);
        if (matches!(out, Err(Fail::Unreachable | Fail::Lost | Fail::NoConfirmation)) || matches!(out, Ok(Prompted::Busy)))
            && let Some(key) = action.delivery_key()
        {
            self.doubted(agent, Doubt::Delivery(key));
        }
        self.count(action, self.new_effects(before).iter().filter(|e| matches!(e, Effect::Prompt { .. })).count());
        self.gate.park(format!("prompt {agent}/{generation} returns"), false);
        out
    }

    fn interrupt(&self, action: &ActionId, agent: &AgentId, generation: u32, turn: u32) -> Result<(), Fail> {
        self.judge_doubts();
        self.gate.park(format!("interrupt {agent}/{generation}/{turn}"), true);
        let out = self.rt.interrupt(action, agent, generation, turn);
        if matches!(out, Err(Fail::Unreachable | Fail::Lost | Fail::NoConfirmation)) {
            self.doubted(agent, Doubt::Other);
        }
        self.gate.park(format!("interrupt {agent}/{generation}/{turn} returns"), false);
        out
    }

    fn close(&self, action: &ActionId, agent: &AgentId, generation: u32) -> Result<CloseOutcome, Fail> {
        self.judge_doubts();
        let at = self.arrive(agent);
        self.gate.park(format!("close {agent}/{generation}"), true);
        let before = self.effects();
        let out = self.rt.close(action, agent, generation);
        self.on_close(agent, generation, &at, before);
        if matches!(out, Err(Fail::Unreachable | Fail::Lost | Fail::NoConfirmation)) {
            self.doubted(agent, Doubt::Close(generation));
        }
        self.gate.park(format!("close {agent}/{generation} returns"), false);
        out
    }

    fn sweep(&self, action: &ActionId, processes: &[Process]) -> Result<Vec<(Process, ProcessOutcome)>, Fail> {
        self.gate.park("sweep".into(), true);
        self.rt.sweep(action, processes)
    }

    fn asked(&self, agent: &AgentId, generation: u32, action: &ActionId) -> Result<ActionState, Fail> {
        self.judge_doubts();
        self.gate.park(format!("asked {agent}/{generation} {action}"), false);
        let out = self.rt.asked(agent, generation, action);
        if out.is_err() {
            self.doubted(agent, Doubt::Other);
        }
        self.gate.park(format!("asked {agent}/{generation} {action} returns"), false);
        out
    }

    fn asked_sweep(&self, action: &ActionId) -> Result<ActionState, Fail> {
        self.gate.park(format!("asked {action}"), false);
        self.rt.asked_sweep(action)
    }

    fn live(&self, agent: &AgentId, generation: u32) -> Liveness {
        self.judge_doubts();
        self.gate.park(format!("live {agent}/{generation}"), false);
        let out = self.rt.live(agent, generation);
        self.gate.park(format!("live {agent}/{generation} returns {:?}", std::mem::discriminant(&out)), false);
        out
    }
}

/// A daemon: what it keeps in memory, gone when it dies.
#[derive(Default)]
pub(super) struct Daemon(Steps);

impl Daemon {
    pub(super) fn agents<'a>(&'a self, f: &'a Fix, sched: &'a Sched<'a>) -> Agents<'a, Sqlite> {
        Agents { b: f.n.b, here: &f.here, data: f.n.dir.path(), runtime: sched, chat: f.n.chat, others: f.n.stand, steps: &self.0 }
    }

    pub(super) fn waiting(&self) -> usize {
        self.0.waiting()
    }
}

/// A pass's targets each came to something; a failed one is a violation.
fn all<K: std::fmt::Display, T>(r: Result<Each<K, T>, Error>) -> Result<(), Error> {
    for (k, r) in r? {
        if let Err(e) = r {
            return Err(Error::Invalid(format!("{k}: {e}")));
        }
    }
    Ok(())
}

pub(super) fn launch_pass(ag: &Agents<'_, Sqlite>) -> Result<(), Error> {
    all(ag.spawn_claimed())
}

pub(super) fn closes_pass(ag: &Agents<'_, Sqlite>) -> Result<(), Error> {
    all(ag.carry_out_closes())
}

pub(super) fn hand_over_pass(ag: &Agents<'_, Sqlite>) -> Result<(), Error> {
    all(ag.hand_over())
}

pub(super) fn reconcile_pass(ag: &Agents<'_, Sqlite>) -> Result<(), Error> {
    all(ag.reconcile_deliveries())
}

pub(super) fn check_pass(ag: &Agents<'_, Sqlite>) -> Result<(), Error> {
    all(ag.check_running())
}

pub(super) fn recover_pass(ag: &Agents<'_, Sqlite>) -> Result<(), Error> {
    all(ag.recover())
}

/// X12's start and X24, as `node` runs them on the page machine.
pub(super) fn managers_pass(ag: &Agents<'_, Sqlite>, _: &Fix) -> Result<(), Error> {
    all(ag.remember_manager_closes())?;
    all(ag.start_managers())
}

pub(super) fn close_for_stopped(ag: &Agents<'_, Sqlite>, ids: &[AgentId]) -> Result<(), Error> {
    all(ag.close_for_stopped(ids))
}

pub(super) fn remind_pass(ag: &Agents<'_, Sqlite>, now: SystemTime) -> Result<(), Error> {
    ag.remind(now).map(drop)
}

/// T15; what it came to, as it says it.
pub(super) fn stop_turn(ag: &Agents<'_, Sqlite>, tl: &Calling, id: &AgentId, generation: u32, turn: u32) -> Result<String, Error> {
    ag.stop_turn(tl, id, generation, turn).map(|s| format!("{s:?}"))
}

pub(super) fn notice(ag: &Agents<'_, Sqlite>, c: &Calling, a: &AgentId, _: u32, n: &Notice) -> Result<Recorded, Error> {
    ag.notice(c, a, n)
}

/// The user's close as `inputs` will accept it; X24 follows from the row. It runs in a thread
/// of its own (`Run::user_closes`): a mechanism that orders it against a prompt may make it wait.
pub(super) fn user_close(_: &Agents<'_, Sqlite>, f: &Fix, id: &AgentId, generation: u32) -> Result<CloseAccepted, Error> {
    let me = f.n.me.clone();
    f.n.b.write(&Side::Machine(me.clone()), |u| agents::accept_close(f.n.b, u, &me, id, generation, By::Human))
}

pub(super) fn set_unreachable(rt: &StandIn, on: bool) {
    rt.unreachable(on);
}

/// The user's close took: the fence is the user's now.
pub(super) fn is_fenced(r: &Result<CloseAccepted, Error>) -> bool {
    matches!(r, Ok(CloseAccepted::Fenced))
}

/// `node`'s timer: the earliest deadline `agents` keeps.
pub(super) fn due(d: &Daemon) -> Option<SystemTime> {
    d.0.due()
}

pub(super) fn ask_again_pass(ag: &Agents<'_, Sqlite>, now: SystemTime) -> Result<(), Error> {
    all(ag.ask_again(now))
}

pub(super) fn due_for(d: &Daemon, agent: &AgentId) -> Option<SystemTime> {
    d.0.due_for(agent)
}
