//! `agents` through its outward functions over the real SQLite backend, with N1's stand-in
//! runtime (README 9.1): T14-T17, X8, X10-X14, X18, X25 and `agents`' part of X2 and of a
//! close's fence; R12 and R3's harness rows. Every effect outside the database is counted on
//! the stand-in, never inferred from action ids (code.md checklist row 14), and each kill the
//! stand-in offers is followed by a "restart" (a new [`UnderWay`]) that finds the work again
//! in the rows: no effect twice, none lost.

mod node;

use std::time::{Duration, SystemTime};

use node::world::*;
use node::*;
use workriver::access::chat::{Channel, Place};
use workriver::access::{self, Caller, Connection, Error};
use workriver::agents::stand_in::{Effect, Fault, StandIn};
use workriver::agents::{self, *};
use workriver::ids::{AgentId, IntentId, TaskId};
use workriver::projects::{self, Approvals};
use workriver::work::{self, Kind, NewTask, TeamState, Work};
use workriver_chat::{Message, Outcome, Posts, Progress, Reason};
use workriver_store::Sqlite;
use workriver_unit::{Backend, Side};

fn not_allowed<T: std::fmt::Debug>(r: Result<T, Error>) {
    assert!(matches!(r, Err(Error::NotAllowed(_))), "{r:?}");
}

fn invalid<T: std::fmt::Debug>(r: Result<T, Error>, says: &str) {
    match r {
        Err(Error::Invalid(why)) => assert!(why.contains(says), "{why:?} does not say {says:?}"),
        other => panic!("{other:?} is not refused as invalid"),
    }
}

fn det(name: &str) -> Detected {
    Detected { harness: name.into(), path: format!("/usr/local/bin/{name}"), version: Some("1.0".into()), models: None }
}

/// A page machine that is its own team's machine, with the stand-in runtime and `work`
/// posting through the real chat, as `node` will put them together.
struct Rig {
    w: World,
    rt: StandIn,
    uw: UnderWay,
    posts: work::ChatPosts<'static, Sqlite>,
}

/// A team started through the real path: X1's claim, X25's spawn, X11.
struct Crew {
    intent: IntentId,
    lead: AgentId,
    tl: Calling,
}

impl Rig {
    fn new() -> Rig {
        let w = World::new();
        agents::record_harnesses(w.n.b, &w.n.me, &[det("claude"), det("codex")]).unwrap();
        let posts = work::ChatPosts { b: w.n.b, chat: w.n.chat, counter: w.n.stand };
        Rig { w, rt: StandIn::new(), uw: UnderWay::default(), posts }
    }

    fn ag(&self) -> Agents<'_, Sqlite> {
        Agents { b: self.w.n.b, here: &self.w.here, data: self.w.n.dir.path(), runtime: &self.rt, chat: self.w.n.chat, others: self.w.n.stand, under_way: &self.uw }
    }

    /// The same daemon's `agents` after a restart (`uw` new): nothing of the earlier one's
    /// memory.
    fn with<'a>(&'a self, uw: &'a UnderWay) -> Agents<'a, Sqlite> {
        Agents { under_way: uw, ..self.ag() }
    }

    fn work(&self) -> Work<'_, Sqlite> {
        Work { b: self.w.n.b, here: &self.w.here, others: self.w.n.stand, posts: &self.posts }
    }

    fn row(&self, a: &AgentId) -> Agent {
        self.w.n.b.read(|v| agents::agent(self.w.n.b, v, a)).unwrap().unwrap()
    }

    /// The agent's own caller, with the token its launch was given.
    fn caller(&self, a: &AgentId) -> Calling {
        let token = self.rt.agent_token(a, self.row(a).generation).expect("the launch's token");
        Caller::new(access::authenticate(self.w.n.b, &token).unwrap(), Connection::default(), self.w.n.stand)
    }

    /// The sidecar's caller for that generation, on its hello connection.
    fn sidecar(&self, a: &AgentId, generation: u32) -> Calling {
        let token = self.rt.sidecar_token(a, generation).expect("the launch's sidecar token");
        Caller::new(access::authenticate(self.w.n.b, &token).unwrap(), Connection { on_hello: true, peer: None }, self.w.n.stand)
    }

    /// Hands the sidecars' notices to `agents`, as the entry would.
    fn pump(&self) -> Vec<Recorded> {
        self.rt.take_notices().into_iter().map(|(a, g, n)| self.ag().notice(&self.sidecar(&a, g), &a, &n).unwrap()).collect()
    }

    fn crew(&self, title: &str) -> Crew {
        let intent = self.w.intent(title);
        self.work().delegate(&self.w.mc, &intent, &self.w.n.me, None, None).unwrap();
        let lead = self.work().start_team(&Caller::workriver(), &intent).unwrap().expect("X1 claims the teamlead");
        assert_eq!(self.row(&lead).state, AgentState::Starting);
        assert_eq!(self.ag().spawn_claimed().unwrap(), vec![(lead.clone(), Launched::Up)]);
        let tl = self.caller(&lead);
        Crew { intent, lead, tl }
    }

    /// A worker started by the teamlead and spawned.
    fn worker(&self, c: &Crew, name: &str) -> AgentId {
        let id = self.ag().start_worker(&c.tl, &c.intent, &new_worker(name, "claude", Some("opus"))).unwrap();
        assert_eq!(self.ag().spawn_claimed().unwrap(), vec![(id.clone(), Launched::Up)]);
        id
    }

    fn team_state(&self, intent: &IntentId) -> TeamState {
        self.w.n.b.read(|v| work::team(self.w.n.b, v, intent, &self.w.n.me)).unwrap().unwrap().state
    }

    fn task(&self, c: &Crew) -> TaskId {
        self.work().add_task(&c.tl, &c.intent, &NewTask { ..new_task(Kind::Implement, "a task") }).unwrap()
    }

    /// Every message of a place as the user reads it.
    fn messages(&self, place: &Place) -> Vec<Message> {
        let n = &self.w.n;
        let scope = n.b.read(|v| access::chat::scope(n.b, v, &self.w.user.principal(v)?)).unwrap();
        n.b.read(|v| n.chat.read(v, &scope, place.clone(), None, 200, scope.hub.clone())).unwrap().messages
    }
}

/// Lets the held spawns go when a test ends, also when it fails: a scoped thread is joined.
struct Release<'a>(&'a StandIn);

impl Drop for Release<'_> {
    fn drop(&mut self) {
        self.0.release();
    }
}

fn new_worker(name: &str, harness: &str, model: Option<&str>) -> NewWorker {
    NewWorker { name: name.into(), harness: harness.into(), model: model.map(str::to_string), dir: None }
}

fn channel(intent: &IntentId) -> Place {
    Place::main(Channel::Intent(intent.clone()))
}

// --- harnesses (X13, R3) and T14 ---

#[test]
fn the_daemon_s_start_writes_the_machine_s_harnesses_and_one_no_longer_found_is_not_installed() {
    let r = Rig::new();
    let (b, me) = (r.w.n.b, &r.w.n.me);
    let read = || b.read(|v| agents::harnesses(b, v, &r.w.user, me)).unwrap();
    assert_eq!(read().iter().map(|h| (h.harness.as_str(), h.installed())).collect::<Vec<_>>(), vec![("claude", true), ("codex", true)]);
    let (p, m) = r.w.n.packets();
    agents::record_harnesses(b, me, &[det("claude")]).unwrap();
    assert_eq!(read().iter().map(|h| (h.harness.as_str(), h.installed())).collect::<Vec<_>>(), vec![("claude", true), ("codex", false)]);
    // Observed on this machine: one packet of its own stream, none of the project's.
    assert_eq!(r.w.n.packets(), (p, m + 1));
}

#[test]
fn agent_start_refuses_only_a_harness_the_machine_lacks_and_lists_what_it_has() {
    let r = Rig::new();
    let c = r.crew("one");
    invalid(r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "gemini", None)), "not installed on this machine; installed: claude, codex");
    // With any model it starts; the stand-in's error for an unknown model comes back as it is.
    r.rt.refuse_model("no-such-model", "model no-such-model is not available");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "codex", Some("no-such-model"))).unwrap();
    assert_eq!(r.ag().spawn_claimed().unwrap(), vec![(w.clone(), Launched::Failed("model no-such-model is not available".into()))]);
    let row = r.w.n.b.read(|v| agents::show_agent(r.w.n.b, v, &c.tl, &w)).unwrap();
    assert_eq!((row.state, row.start_error.as_deref()), (AgentState::Stopped, Some("model no-such-model is not available")));
    // The name is taken in the intent.
    invalid(r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "codex", None)), "taken");
}

#[test]
fn a_start_that_fails_for_a_missing_harness_updates_its_row() {
    let r = Rig::new();
    let c = r.crew("one");
    r.rt.missing("codex");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "codex", None)).unwrap();
    assert!(matches!(&r.ag().spawn_claimed().unwrap()[0].1, Launched::Failed(_)));
    let h = r.w.n.b.read(|v| agents::harnesses(r.w.n.b, v, &r.w.user, &r.w.n.me)).unwrap();
    assert!(!h.iter().find(|h| h.harness == "codex").unwrap().installed());
    assert_eq!(r.row(&w).state, AgentState::Stopped);
    invalid(r.ag().start_worker(&c.tl, &c.intent, &new_worker("w2", "codex", None)), "installed: claude");
}

#[test]
fn only_the_teamlead_starts_a_worker_and_only_while_its_team_works() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.worker(&c, "w");
    not_allowed(r.ag().start_worker(&r.caller(&w), &c.intent, &new_worker("x", "claude", None)));
    not_allowed(r.ag().start_worker(&r.w.user, &c.intent, &new_worker("x", "claude", None)));
    not_allowed(r.ag().start_worker(&r.w.mc, &c.intent, &new_worker("x", "claude", None)));
    let other = r.crew("two");
    not_allowed(r.ag().start_worker(&other.tl, &c.intent, &new_worker("x", "claude", None)));
    // The fence: after the team finished, a start is refused.
    r.ag().close(&c.tl, &w, 1).unwrap();
    r.ag().carry_out_closes().unwrap();
    r.work().finish_team(&c.tl, &c.intent, "the handoff").unwrap();
    invalid(r.ag().start_worker(&c.tl, &c.intent, &new_worker("x", "claude", None)), "not working");
}

// --- X25 and X11 ---

#[test]
fn a_launch_is_spawned_once_with_its_tokens_and_the_approval_mode_and_comes_up_idle() {
    let r = Rig::new();
    let c = r.crew("one");
    projects::set_machine_approvals(r.w.n.b, &r.w.here, &r.w.user, &r.w.project, &r.w.n.me, Some(Approvals::Auto)).unwrap();
    r.rt.reports("opus", "opus-2026");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", Some("opus"))).unwrap();
    let row = r.row(&w);
    assert_eq!((row.state, row.generation, row.started_by.clone()), (AgentState::Starting, 1, By::Agent(c.lead.clone())));
    assert_eq!(r.ag().spawn_claimed().unwrap(), vec![(w.clone(), Launched::Up)]);
    assert_eq!(r.ag().spawn_claimed().unwrap(), vec![], "run again: nothing claimed");
    assert_eq!(r.rt.spawns_of(&w), 1);
    let row = r.row(&w);
    assert_eq!((row.state, row.runs_model.as_deref()), (AgentState::Idle, Some("opus-2026")));
    let launch = r.rt.launch(&w, 1).unwrap();
    assert_eq!((launch.approvals, launch.dir.clone()), (Approvals::Auto, projects::project_dir(r.w.n.dir.path(), &r.w.project).display().to_string()));
    // The agent's token is the worker's principal through the real entry.
    let wc = r.caller(&w);
    assert_eq!(r.w.n.bind(&wc).unwrap(), access::Who::Worker);
    // The teamlead's launch made the team work.
    assert_eq!(r.team_state(&c.intent), TeamState::Working);
}

#[test]
fn each_kill_of_a_spawn_is_found_again_from_the_rows_with_one_effect() {
    for fault in [Fault::DieBeforeMark, Fault::DieAfterMark, Fault::DieAfterWrite, Fault::DieAfterOutcome, Fault::LoseConfirmation] {
        let r = Rig::new();
        let c = r.crew("one");
        let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
        r.rt.fail_next(fault);
        assert_eq!(r.ag().spawn_claimed().unwrap(), vec![(w.clone(), Launched::InDoubt)], "{fault:?}");
        assert_eq!(r.row(&w).state, AgentState::Starting, "{fault:?}: the claim stays");
        // The daemon restarts: what is claimed is found again, and the runtime is asked first.
        let uw = UnderWay::default();
        for _ in 0..3 {
            r.with(&uw).spawn_claimed().unwrap();
        }
        let row = r.row(&w);
        assert_eq!(row.state, AgentState::Idle, "{fault:?}");
        assert_eq!(r.rt.spawns_of(&w), 1, "{fault:?}: no spawn twice, none lost");
        assert_eq!(r.rt.up(&w), vec![row.generation], "{fault:?}");
        // A spawn that may have been made and is not up is claimed again as a new generation.
        let expected = if fault == Fault::DieAfterMark { 2 } else { 1 };
        assert_eq!(row.generation, expected, "{fault:?}");
    }
}

#[test]
fn a_kill_between_the_claim_and_the_spawn_spawns_once_after_the_restart() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    // The daemon died after the claim committed: nothing was asked of the runtime.
    let uw = UnderWay::default();
    assert_eq!(r.with(&uw).spawn_claimed().unwrap(), vec![(w.clone(), Launched::Up)]);
    assert_eq!(r.rt.spawns_of(&w), 1);
}

#[test]
fn an_unreachable_runtime_leaves_the_claim_for_later() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.rt.unreachable(true);
    assert_eq!(r.ag().spawn_claimed().unwrap(), vec![(w.clone(), Launched::InDoubt)]);
    assert_eq!((r.row(&w).state, r.rt.spawns_of(&w)), (AgentState::Starting, 0));
    r.rt.unreachable(false);
    assert_eq!(r.ag().spawn_claimed().unwrap(), vec![(w.clone(), Launched::Up)]);
    assert_eq!(r.rt.spawns_of(&w), 1);
}

#[test]
fn a_close_accepted_while_starting_takes_the_claim_and_the_late_spawn_is_ended_before_it_counts() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.rt.hold_spawns(true);
    std::thread::scope(|s| {
        let spawning = s.spawn(|| r.ag().spawn_claimed().unwrap());
        let _release = Release(&r.rt);
        while r.rt.held() == 0 {
            assert!(!spawning.is_finished(), "the spawn returned without being held");
            std::thread::yield_now();
        }
        // A second run while the first is under way spawns nothing.
        assert_eq!(r.ag().spawn_claimed().unwrap(), vec![(w.clone(), Launched::UnderWay)]);
        assert_eq!(r.ag().close(&c.tl, &w, 1).unwrap(), CloseAccepted::Fenced { manager_closed: None });
        assert_eq!(r.row(&w).state, AgentState::Closed, "the claim is gone at once");
        // Not accounted for while the spawn is under way: the close is not confirmed.
        assert_eq!(r.ag().carry_out_closes().unwrap(), vec![]);
        assert_eq!(r.w.n.b.read(|v| agents::close_outcome(r.w.n.b, v, &w, 1)).unwrap(), None);
        r.rt.release();
        assert_eq!(spawning.join().unwrap(), vec![(w.clone(), Launched::Ended)]);
    });
    assert_eq!((r.rt.spawns_of(&w), r.rt.closes_of(&w), r.rt.up(&w)), (1, 1, vec![]));
    let outcome = r.w.n.b.read(|v| agents::close_outcome(r.w.n.b, v, &w, 1)).unwrap().expect("accounted for");
    assert!(outcome.contains("ended"), "{outcome}");
    assert_eq!(r.ag().spawn_claimed().unwrap(), vec![]);
}

#[test]
fn a_teamlead_whose_launch_comes_back_after_its_team_stopped_leaves_the_team_stopped() {
    let r = Rig::new();
    let intent = r.w.intent("late");
    r.work().delegate(&r.w.mc, &intent, &r.w.n.me, None, None).unwrap();
    let lead = r.work().start_team(&Caller::workriver(), &intent).unwrap().unwrap();
    r.rt.hold_spawns(true);
    std::thread::scope(|s| {
        let spawning = s.spawn(|| r.ag().spawn_claimed().unwrap());
        let _release = Release(&r.rt);
        while r.rt.held() == 0 {
            assert!(!spawning.is_finished(), "the spawn returned without being held");
            std::thread::yield_now();
        }
        r.work().abandon(&r.w.mc, &intent, None).unwrap();
        let named = r.work().stop_team(&Caller::workriver(), &intent).unwrap();
        assert_eq!(named, vec![lead.clone()]);
        r.ag().close_for_stopped(&named).unwrap();
        r.rt.release();
        assert_eq!(spawning.join().unwrap(), vec![(lead.clone(), Launched::Ended)]);
    });
    assert_eq!(r.team_state(&intent), TeamState::Stopped);
    assert_eq!((r.row(&lead).state, r.rt.up(&lead)), (AgentState::Closed, vec![]));
    assert_eq!(r.work().stop_team(&Caller::workriver(), &intent).unwrap(), vec![], "X2 names nothing more");
}

#[test]
fn a_teamlead_s_failed_start_fails_a_starting_team_and_leaves_a_working_one_working() {
    let r = Rig::new();
    r.rt.refuse_model("gpt-lead", "no such model");
    let intent = r.w.intent("fails");
    r.work().delegate(&r.w.mc, &intent, &r.w.n.me, None, None).unwrap();
    let lead = r.work().start_team(&Caller::workriver(), &intent).unwrap().unwrap();
    assert!(matches!(&r.ag().spawn_claimed().unwrap()[0].1, Launched::Failed(_)));
    let team = r.w.n.b.read(|v| work::team(r.w.n.b, v, &intent, &r.w.n.me)).unwrap().unwrap();
    assert_eq!((team.state, team.fail_reason.as_deref()), (TeamState::Failed, Some("no such model")));
    assert_eq!(r.row(&lead).state, AgentState::Stopped);
    // X10 leaves a teamlead whose start failed to `intent start-again`.
    assert_eq!(r.ag().recover().unwrap(), vec![]);
}

// --- closes (T16, X2, the fence) ---

#[test]
fn a_close_is_for_its_generation_only() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.worker(&c, "w");
    // Generation 1 dies; the teamlead resumes it as generation 2.
    r.rt.die(&w, 1);
    r.pump();
    assert_eq!(r.row(&w).state, AgentState::Stopped);
    assert_eq!(r.ag().resume(&c.tl, &w).unwrap(), 2);
    r.ag().spawn_claimed().unwrap();
    assert_eq!(r.rt.launch(&w, 2).unwrap().resume.as_deref(), Some(format!("session-{w}-1").as_str()), "a resume resumes the session");
    invalid(r.ag().close(&c.tl, &w, 1), "has moved to generation 2");
    assert_eq!((r.rt.closes_of(&w), r.row(&w).state), (0, AgentState::Idle));
    r.ag().close(&c.tl, &w, 2).unwrap();
    assert_eq!(r.ag().carry_out_closes().unwrap().len(), 1);
    assert_eq!(r.rt.effects().iter().filter(|e| matches!(e, Effect::Close { generation: 2, .. })).count(), 1);
    assert_eq!(r.row(&w).state, AgentState::Closed);
    // Its tokens ended with it.
    let ended = access::authenticate(r.w.n.b, &r.rt.agent_token(&w, 2).unwrap());
    assert!(matches!(&ended, Err(Error::NotAuthenticated(why)) if why.contains("closed")), "{ended:?}");
    let old = access::authenticate(r.w.n.b, &r.rt.agent_token(&w, 1).unwrap());
    assert!(matches!(&old, Err(Error::NotAuthenticated(why)) if why.contains("generation 2")), "{old:?}");
    // Run again: nothing more is owed, nothing ended twice.
    assert_eq!(r.ag().carry_out_closes().unwrap(), vec![]);
    assert_eq!(r.ag().close(&c.tl, &w, 2).unwrap(), CloseAccepted::AlreadyClosed);
}

#[test]
fn a_close_lost_on_its_way_is_carried_out_again_from_the_row_and_ends_once() {
    for fault in [Fault::DieBeforeMark, Fault::DieAfterMark, Fault::DieAfterWrite, Fault::DieAfterOutcome, Fault::LoseConfirmation] {
        let r = Rig::new();
        let c = r.crew("one");
        let w = r.worker(&c, "w");
        r.ag().close(&c.tl, &w, 1).unwrap();
        r.rt.fail_next(fault);
        assert_eq!(r.ag().carry_out_closes().unwrap(), vec![(w.clone(), Closing::InDoubt)], "{fault:?}");
        let uw = UnderWay::default();
        assert!(matches!(&r.with(&uw).carry_out_closes().unwrap()[..], [(_, Closing::Closed(_))]), "{fault:?}");
        assert_eq!((r.rt.closes_of(&w), r.rt.up(&w), r.row(&w).state), (1, vec![], AgentState::Closed), "{fault:?}");
    }
}

#[test]
fn a_stopped_team_s_agents_are_found_again_after_a_kill_and_closed_once_each() {
    let r = Rig::new();
    let c = r.crew("one");
    let w1 = r.worker(&c, "w1");
    let w2 = r.worker(&c, "w2");
    r.work().abandon(&r.w.mc, &c.intent, None).unwrap();
    let named = r.work().stop_team(&Caller::workriver(), &c.intent).unwrap();
    assert_eq!(named.len(), 3);
    // The daemon died after `stopped` committed and before the closes: at its start X2 names
    // every agent still to close.
    let again: Vec<IntentId> = r.work().teams_to_stop().unwrap();
    assert_eq!(again, vec![c.intent.clone()]);
    let named = r.work().stop_team(&Caller::workriver(), &c.intent).unwrap();
    r.ag().close_for_stopped(&named[..1]).unwrap();
    r.ag().carry_out_closes().unwrap();
    // After one closes, X2 names only the rest.
    let rest = r.work().stop_team(&Caller::workriver(), &c.intent).unwrap();
    assert_eq!(rest.len(), 2);
    r.ag().close_for_stopped(&rest).unwrap();
    r.ag().close_for_stopped(&rest).unwrap();
    r.ag().carry_out_closes().unwrap();
    assert_eq!(r.work().stop_team(&Caller::workriver(), &c.intent).unwrap(), vec![]);
    for a in [&c.lead, &w1, &w2] {
        assert_eq!((r.rt.closes_of(a), r.row(a).state, r.row(a).closed_by.clone()), (1, AgentState::Closed, Some(By::Workriver)));
    }
}

// --- X10, X12, the user's close ---

#[test]
fn a_dead_teamlead_of_a_working_team_is_recovered_and_of_a_finished_team_or_closed_is_not() {
    let r = Rig::new();
    let c = r.crew("one");
    r.rt.die(&c.lead, 1);
    r.pump();
    assert_eq!(r.ag().recover().unwrap(), vec![c.lead.clone()]);
    assert_eq!(r.ag().spawn_claimed().unwrap(), vec![(c.lead.clone(), Launched::Up)]);
    assert_eq!(r.row(&c.lead).generation, 2);
    // A worker is not recovered: its teamlead decides.
    let tl = r.caller(&c.lead);
    let w = r.ag().start_worker(&tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.ag().spawn_claimed().unwrap();
    r.rt.die(&w, 1);
    r.pump();
    assert_eq!(r.ag().recover().unwrap(), vec![]);
    // The user closes the teamlead: it stays closed, also when it is found dead later.
    let me = r.w.n.me.clone();
    let accepted = r.w.n.b.write(&Side::Machine(me.clone()), |u| agents::accept_close(r.w.n.b, u, &me, &c.lead, 2, By::Human)).unwrap();
    assert_eq!(accepted, CloseAccepted::Fenced { manager_closed: None });
    r.rt.die(&c.lead, 2);
    r.pump();
    assert_eq!(r.ag().recover().unwrap(), vec![]);
    r.ag().carry_out_closes().unwrap();
    assert_eq!(r.row(&c.lead).closed_by, Some(By::Human));
    // A finished team's dead teamlead is not recovered.
    let d = r.crew("two");
    r.work().finish_team(&d.tl, &d.intent, "done").unwrap();
    r.rt.die(&d.lead, 1);
    r.pump();
    assert_eq!(r.ag().recover().unwrap(), vec![]);
}

#[test]
fn the_page_machine_starts_each_open_project_s_manager_and_one_the_user_closed_stays_closed() {
    let r = Rig::new();
    // The world's manager runs (a fixture): one manager per project, nothing more is started.
    let m = r.w.manager.id.clone();
    assert_eq!(r.ag().start_managers().unwrap(), vec![]);
    // A project made while the page runs gets its manager.
    let new = projects::NewProject { title: "two".into(), manager: model("claude", None), lead: model("codex", None), approvals: Approvals::Ask };
    let two = projects::add_project(r.w.n.b, &r.w.here, &r.w.user, &new).unwrap();
    let started = r.ag().start_managers().unwrap();
    assert_eq!(started.len(), 1);
    assert_eq!(r.ag().start_managers().unwrap(), vec![], "run again: nothing more");
    r.ag().spawn_claimed().unwrap();
    assert_eq!(r.row(&started[0]).dir, projects::manager_dir(r.w.n.dir.path(), &two).display().to_string());
    // The page service stops: the managers are closed by workriver, and start with the service.
    assert_eq!(r.ag().stop_managers(true).unwrap().len(), 2);
    r.ag().carry_out_closes().unwrap();
    assert_eq!((r.row(&m).state, r.row(&m).closed_by.clone()), (AgentState::Closed, Some(By::Workriver)));
    assert_eq!(r.ag().start_managers().unwrap(), vec![m.clone(), started[0].clone()]);
    r.ag().spawn_claimed().unwrap();
    assert_eq!(r.row(&m).generation, 2);
    projects::archive_project(r.w.n.b, &r.w.here, &r.w.user, &two).unwrap();
    assert_eq!(r.ag().stop_managers(false).unwrap(), vec![started[0].clone()]);
    r.ag().carry_out_closes().unwrap();
    // The user closes it: X24 remembers it in the project; a restart of the page service does
    // not start it.
    let me = r.w.n.me.clone();
    let accepted = r.w.n.b.write(&Side::Machine(me.clone()), |u| agents::accept_close(r.w.n.b, u, &me, &m, 2, By::Human)).unwrap();
    let CloseAccepted::Fenced { manager_closed: Some((project, at)) } = accepted else { panic!("{accepted:?}") };
    projects::remember_manager_closed(r.w.n.b, &r.w.here, &Caller::workriver(), &project, at).unwrap();
    r.ag().carry_out_closes().unwrap();
    r.ag().stop_managers(true).unwrap();
    assert_eq!(r.ag().start_managers().unwrap(), vec![]);
    assert_eq!(r.ag().recover().unwrap(), vec![]);
    // Only the user's newer start brings it back.
    projects::start_manager_again(r.w.n.b, &r.w.here, &r.w.user, &r.w.project, |_| Ok(true)).unwrap();
    assert_eq!(r.ag().start_managers().unwrap(), vec![m.clone()]);
}

#[test]
fn an_archived_project_s_manager_is_closed() {
    let r = Rig::new();
    let m = r.w.manager.id.clone();
    assert_eq!(r.ag().stop_managers(false).unwrap(), vec![], "an open project's manager stays");
    projects::archive_project(r.w.n.b, &r.w.here, &r.w.user, &r.w.project).unwrap();
    assert_eq!(r.ag().stop_managers(false).unwrap(), vec![m.clone()]);
    r.ag().carry_out_closes().unwrap();
    // The fixture had no sidecar up: the close found nothing to end and is accounted for.
    assert_eq!((r.row(&m).state, r.row(&m).close_outcome.is_some()), (AgentState::Closed, true));
    assert_eq!(r.ag().start_managers().unwrap(), vec![], "an archived project gets no manager");
}

// --- X8: hand-over, and the delivery's action record ---

/// A worker of a team with a task assigned: "assigned to you" waits for it.
fn assigned(r: &Rig) -> (Crew, AgentId, TaskId) {
    let c = r.crew("one");
    let w = r.worker(&c, "w");
    let t = r.task(&c);
    r.work().assign(&c.tl, &t, &w).unwrap();
    (c, w, t)
}

fn receipt_of_assigned(r: &Rig, c: &Crew, t: &TaskId) -> workriver_chat::Receipt {
    let root = r.w.n.b.read(|v| work::show_task(r.w.n.b, v, r.w.n.stand, &r.w.user, t)).unwrap().task.thread_root;
    let thread = Place::thread(Channel::Intent(c.intent.clone()), root);
    let m = r.messages(&thread).into_iter().find(|m| m.text == "Assigned to you.").expect("the notice");
    m.receipt.expect("its receipt")
}

#[test]
fn an_idle_agent_is_handed_one_message_in_its_form_and_a_busy_one_is_never_interrupted() {
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    let h = r.ag().hand_one(&w).unwrap();
    let Handed::Confirmed(turn) = h else { panic!("{h:?}") };
    let prompts = r.rt.prompts_of(&w);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("Assigned to you.") && prompts[0].contains("workriver"), "{}", prompts[0]);
    r.pump();
    assert_eq!(r.row(&w).state, AgentState::Working);
    // A second message waits while the turn runs: nothing is handed over, nothing interrupts.
    let t2 = r.task(&c);
    r.work().assign(&c.tl, &t2, &w).unwrap();
    assert_eq!(r.ag().hand_one(&w).unwrap(), Handed::Nothing);
    assert_eq!(r.rt.prompts_of(&w).len(), 1);
    // The turn ends: its delivery is settled, and the next message is handed over.
    assert_eq!(r.rt.end_turn(&w, 1, How::Finished, None, Posts::Unknown), Some(turn));
    r.pump();
    let receipt = receipt_of_assigned(&r, &c, &t);
    assert_eq!((receipt.progress, receipt.outcome, receipt.turn), (Progress::Confirmed, Some(Outcome::Ended), Some(turn)));
    assert!(matches!(r.ag().hand_one(&w).unwrap(), Handed::Confirmed(_)));
    assert_eq!(r.rt.prompts_of(&w).len(), 2);
    assert_eq!(r.ag().hand_over().unwrap().iter().filter(|(a, _)| a == &w).count(), 0, "working: not idle");
}

#[test]
fn each_kill_of_a_prompt_ends_in_one_receipt_and_never_a_second_effect() {
    use Fault::*;
    // (fault, prompts counted, the receipt's end)
    let cases = [
        (DieBeforeMark, 1, (Progress::Confirmed, None)),
        (DieAfterMark, 0, (Progress::Unconfirmed, Some(Reason::NoEcho))),
        (DieAfterWrite, 1, (Progress::Unconfirmed, Some(Reason::NoEcho))),
        (DieAfterOutcome, 1, (Progress::Confirmed, None)),
        (LoseConfirmation, 1, (Progress::Unconfirmed, Some(Reason::NoEcho))),
    ];
    for (fault, prompts, end) in cases {
        let r = Rig::new();
        let (c, w, t) = assigned(&r);
        r.rt.fail_next(fault);
        assert_eq!(r.ag().hand_one(&w).unwrap(), Handed::Unconfirmed, "{fault:?}");
        let receipt = receipt_of_assigned(&r, &c, &t);
        assert_eq!((receipt.progress, receipt.reason), (Progress::Unconfirmed, None), "{fault:?}: being reconciled");
        let uw = UnderWay::default();
        r.with(&uw).reconcile_deliveries().unwrap();
        r.with(&uw).reconcile_deliveries().unwrap();
        assert_eq!(r.rt.prompts_of(&w).len(), prompts, "{fault:?}: effects counted");
        let receipt = receipt_of_assigned(&r, &c, &t);
        assert_eq!((receipt.progress, receipt.reason), end, "{fault:?}");
    }
}

#[test]
fn a_possibly_issued_prompt_given_again_would_be_a_second_effect() {
    // The control of the rule: issuing a `possibly_issued` prompt again, as a new action, is
    // a second effect; the rule above never does.
    let r = Rig::new();
    let (_, w, _) = assigned(&r);
    r.rt.fail_next(Fault::DieAfterWrite);
    r.ag().hand_one(&w).unwrap();
    r.rt.end_turn(&w, 1, How::Finished, None, Posts::Unknown);
    let again = r.rt.prompt(&ActionId::order("control"), &w, 1, "the same text");
    assert!(again.is_ok());
    assert_eq!(r.rt.prompts_of(&w).len(), 2);
}

#[test]
fn a_kill_after_the_acceptance_gives_the_prompt_once_after_the_restart() {
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    r.rt.unreachable(true);
    assert_eq!(r.ag().hand_one(&w).unwrap(), Handed::InProgress);
    let receipt = receipt_of_assigned(&r, &c, &t);
    assert_eq!(receipt.progress, Progress::Accepted, "in progress while the sidecar does not answer");
    let uw = UnderWay::default();
    assert!(matches!(r.with(&uw).reconcile_deliveries().unwrap()[..], [(_, Handed::InProgress)]));
    r.rt.unreachable(false);
    assert!(matches!(r.with(&uw).reconcile_deliveries().unwrap()[..], [(_, Handed::Confirmed(_))]));
    assert_eq!(r.rt.prompts_of(&w).len(), 1);
    assert_eq!(r.with(&uw).reconcile_deliveries().unwrap(), vec![]);
}

#[test]
fn a_prompt_possibly_given_to_an_agent_now_gone_ends_agent_gone_and_one_never_given_not_issued() {
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    r.rt.fail_next(Fault::DieAfterWrite);
    r.ag().hand_one(&w).unwrap();
    r.rt.die(&w, 1);
    r.ag().reconcile_deliveries().unwrap();
    assert_eq!(receipt_of_assigned(&r, &c, &t).reason, Some(Reason::AgentGone));

    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    r.rt.fail_next(Fault::DieAfterMark);
    r.ag().hand_one(&w).unwrap();
    r.rt.die(&w, 1);
    r.ag().reconcile_deliveries().unwrap();
    // Marked and never written: the record says possibly given; nothing shows it, it is gone.
    assert_eq!(receipt_of_assigned(&r, &c, &t).reason, Some(Reason::AgentGone));
    assert_eq!(r.rt.prompts_of(&w).len(), 0);

    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    r.rt.fail_next(Fault::DieBeforeMark);
    r.ag().hand_one(&w).unwrap();
    r.rt.die(&w, 1);
    r.ag().reconcile_deliveries().unwrap();
    assert_eq!(receipt_of_assigned(&r, &c, &t).reason, Some(Reason::NotIssued));
}

// --- X18 and T15 ---

#[test]
fn a_notice_is_dropped_unless_it_is_from_the_present_generation_s_sidecar_on_its_connection() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.worker(&c, "w");
    let state = Notice::State { state: Live::Working, turn: 7 };
    // Not the connection that sent hello.
    let token = r.rt.sidecar_token(&w, 1).unwrap();
    let elsewhere = Caller::new(access::authenticate(r.w.n.b, &token).unwrap(), Connection::default(), r.w.n.stand);
    assert!(matches!(r.ag().notice(&elsewhere, &w, &state).unwrap(), Recorded::Dropped(_)));
    // The agent's own token is not a sidecar's.
    assert!(matches!(r.ag().notice(&r.caller(&w), &w, &state).unwrap(), Recorded::Dropped(_)));
    // Another agent's sidecar.
    assert!(matches!(r.ag().notice(&r.sidecar(&c.lead, 1), &w, &state).unwrap(), Recorded::Dropped(_)));
    assert_eq!(r.row(&w).state, AgentState::Idle);
    // Generation 1's sidecar after generation 2 began.
    let old = r.sidecar(&w, 1);
    r.rt.die(&w, 1);
    r.pump();
    r.ag().resume(&c.tl, &w).unwrap();
    r.ag().spawn_claimed().unwrap();
    assert!(matches!(r.ag().notice(&old, &w, &state).unwrap(), Recorded::Dropped(_)));
    assert!(matches!(r.ag().notice(&r.sidecar(&w, 2), &w, &state).unwrap(), Recorded::Written { .. }));
    assert_eq!((r.row(&w).state, r.row(&w).turn), (AgentState::Working, 7));
    // A closed agent's.
    let live = r.sidecar(&w, 2);
    r.ag().close(&c.tl, &w, 2).unwrap();
    r.ag().carry_out_closes().unwrap();
    assert!(matches!(r.ag().notice(&live, &w, &state).unwrap(), Recorded::Dropped(_)));
}

#[test]
fn quota_exhausted_is_recorded_and_shown_and_nothing_else() {
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    r.work().start_task(&r.caller(&w), &t).unwrap();
    r.rt.quota(&w, 1, Some("2026-12-02T09:00:00Z"));
    r.pump();
    let row = r.row(&w);
    assert_eq!((row.state, row.quota_until.as_deref()), (AgentState::WaitingQuota, Some("2026-12-02T09:00:00Z")));
    let h = r.w.n.b.read(|v| agents::harnesses(r.w.n.b, v, &r.w.user, &r.w.n.me)).unwrap();
    assert_eq!(h.iter().find(|h| h.harness == "claude").unwrap().quota, Quota::Exhausted);
    let root = r.w.n.b.read(|v| work::show_task(r.w.n.b, v, r.w.n.stand, &r.w.user, &t)).unwrap().task.thread_root;
    let notes: Vec<Message> = r.messages(&Place::thread(Channel::Intent(c.intent.clone()), root)).into_iter().filter(|m| m.text.contains("waiting for quota")).collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].recipient, Some(workriver_chat::Recipient::Teamlead));
    // Nothing else: no spawn, no close.
    assert_eq!((r.rt.spawns_of(&w), r.rt.closes_of(&w)), (1, 0));
}

#[test]
fn a_stop_names_its_turn_and_the_turn_s_end_is_its_evidence() {
    let r = Rig::new();
    let (c, w, _) = assigned(&r);
    let Handed::Confirmed(turn) = r.ag().hand_one(&w).unwrap() else { panic!() };
    r.pump();
    // Not the running turn: nothing is sent.
    assert_eq!(r.ag().stop_turn(&c.tl, &w, 1, turn + 1).unwrap(), Stopping::AlreadyEnded);
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Interrupt { .. })), 0);
    not_allowed(r.ag().stop_turn(&r.w.mc, &w, 1, turn));
    let Stopping::Issued(action) = r.ag().stop_turn(&c.tl, &w, 1, turn).unwrap() else { panic!() };
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Interrupt { .. })), 1);
    let recorded = r.pump();
    let evidence: Vec<&Notice> = recorded.iter().flat_map(|r| r.evidence()).collect();
    assert!(evidence.iter().any(|n| matches!(n, Notice::TurnEnded { how: How::Interrupted, stopped_by: Some(a), turn: t, .. } if *a == action && *t == turn)));
    assert_eq!(r.row(&w).state, AgentState::Idle);
}

#[test]
fn at_the_daemon_s_start_an_agent_with_no_sidecar_is_stopped_and_one_not_answered_for_is_lost() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.worker(&c, "w");
    r.rt.die(&w, 1);
    r.rt.take_notices();
    let uw = UnderWay::default();
    let checked = r.with(&uw).check_running().unwrap();
    assert!(checked.contains(&(w.clone(), AgentState::Stopped)));
    assert_eq!(r.row(&c.lead).state, AgentState::Idle);
    r.rt.unreachable(true);
    let checked = r.with(&uw).check_running().unwrap();
    assert!(checked.contains(&(c.lead.clone(), AgentState::Lost)));
    r.rt.unreachable(false);
    assert!(r.with(&uw).check_running().unwrap().contains(&(c.lead.clone(), AgentState::Idle)));
}

#[test]
fn a_sweep_signals_only_what_it_names_and_still_matches() {
    let r = Rig::new();
    let p1 = Process { pid: 10, start: "t1".into(), marker: "a/1/x".into() };
    let p2 = Process { pid: 11, start: "t2".into(), marker: "a/1/y".into() };
    let p3 = Process { pid: 12, start: "t3".into(), marker: "?".into() };
    r.rt.leave(p1.clone(), true);
    r.rt.leave(Process { start: "later".into(), ..p2.clone() }, true);
    r.rt.leave(p3.clone(), false);
    invalid(r.ag().dispatch_sweep(&ActionId::order("s0"), &[]), "no \"all\"");
    let action = ActionId::order("s1");
    let out = r.ag().dispatch_sweep(&action, &[p1.clone(), p2.clone(), p3.clone()]).unwrap().unwrap();
    assert_eq!(out.iter().map(|(_, o)| *o).collect::<Vec<_>>(), vec![ProcessOutcome::Ended, ProcessOutcome::Alive, ProcessOutcome::Unverifiable]);
    // Run again after a crash: the recorded outcome; nothing signalled twice.
    assert_eq!(r.ag().dispatch_sweep(&action, &[p1.clone(), p2, p3]).unwrap().unwrap(), out);
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Signal { .. })), 1);
}

// --- X14 ---

#[test]
fn idle_reminders_go_once_per_idle_period_to_whom_runtime_md_names() {
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    r.work().start_task(&r.caller(&w), &t).unwrap();
    let idle = r.row(&w).state_since;
    let at = |m: u64| idle + Duration::from_secs(m * 60);
    // Before the first threshold nothing; the deadline is its time.
    let first = r.ag().remind(at(5)).unwrap();
    assert!(first.sent.iter().all(|s| s.subject != w));
    assert!(first.next.is_some_and(|n| n <= at(10)));
    let sent = r.ag().remind(at(11)).unwrap().sent;
    assert!(sent.contains(&Sent { subject: w.clone(), kind: "task", stage: 1 }));
    // The teamlead, idle longer while its team works, in the intent's channel.
    assert!(sent.contains(&Sent { subject: c.lead.clone(), kind: "lead", stage: 1 }));
    assert!(r.ag().remind(at(12)).unwrap().sent.iter().all(|s| s.subject != w), "once per idle period");
    let sent = r.ag().remind(at(31)).unwrap().sent;
    assert!(sent.contains(&Sent { subject: w.clone(), kind: "task", stage: 2 }));
    let root = r.w.n.b.read(|v| work::show_task(r.w.n.b, v, r.w.n.stand, &r.w.user, &t)).unwrap().task.thread_root;
    let thread: Vec<Message> = r.messages(&Place::thread(Channel::Intent(c.intent.clone()), root)).into_iter().filter(|m| m.record.as_ref().is_some_and(|x| x.kind == "agent")).collect();
    let to: Vec<_> = thread.iter().map(|m| m.recipient.clone()).collect();
    assert_eq!(to, vec![Some(workriver_chat::Recipient::Agent(w.clone())), Some(workriver_chat::Recipient::Teamlead)]);
    assert!(r.messages(&channel(&c.intent)).iter().any(|m| m.recipient == Some(workriver_chat::Recipient::Agent(c.lead.clone()))));
}

#[test]
fn no_reminder_while_the_agent_waits_on_the_user_and_a_worker_with_no_task_is_left_to_its_teamlead() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.worker(&c, "w");
    let later = SystemTime::now() + Duration::from_secs(11 * 60);
    r.w.n.flag(&format!("waits:{w}"), true);
    assert!(r.ag().remind(later).unwrap().sent.iter().all(|s| s.subject != w));
    r.w.n.flag(&format!("waits:{w}"), false);
    assert!(r.ag().remind(later).unwrap().sent.contains(&Sent { subject: w.clone(), kind: "free", stage: 1 }));
    let to_lead: Vec<Message> = r.messages(&channel(&c.intent)).into_iter().filter(|m| m.text.contains("idle agents hold memory")).collect();
    assert_eq!(to_lead.len(), 1);
    assert_eq!(to_lead[0].recipient, Some(workriver_chat::Recipient::Teamlead));
}

// --- R12 ---

#[test]
fn an_agent_s_state_is_read_within_its_project_or_intent() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.worker(&c, "w");
    let other = r.crew("two");
    let read = |by: &Calling, id: &AgentId| r.w.n.b.read(|v| agents::show_agent(r.w.n.b, v, by, id).map(|a| a.id));
    assert_eq!(read(&r.w.user, &w).unwrap(), w);
    assert_eq!(read(&r.w.mc, &w).unwrap(), w);
    assert_eq!(read(&r.caller(&w), &c.lead).unwrap(), c.lead);
    not_allowed(read(&other.tl, &w));
    let list = r.w.n.b.read(|v| agents::list_agents(r.w.n.b, v, &c.tl, &r.w.project, Some(&c.intent), None, 10)).unwrap();
    assert_eq!(list.iter().map(|a| a.id.clone()).collect::<Vec<_>>(), vec![c.lead.clone(), w.clone()]);
    not_allowed(r.w.n.b.read(|v| agents::list_agents(r.w.n.b, v, &other.tl, &r.w.project, Some(&c.intent), None, 10)));
    // An agent's rows are this machine's stream.
    let owner: String = r.w.n.raw().query_row("SELECT owner FROM agent WHERE id = ?1", [w.as_str()], |x| x.get(0)).unwrap();
    assert_eq!(owner, r.w.n.me.as_str());
}

#[test]
fn close_and_resume_are_the_teamlead_s_for_its_own_workers_and_resume_only_a_stopped_one_of_a_working_team() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.worker(&c, "w");
    let w2 = r.worker(&c, "w2");
    let other = r.crew("two");
    // T16, T17: the teamlead of the worker's intent only.
    not_allowed(r.ag().close(&r.caller(&w2), &w, 1));
    not_allowed(r.ag().close(&other.tl, &w, 1));
    not_allowed(r.ag().close(&r.w.user, &w, 1));
    not_allowed(r.ag().close(&c.tl, &c.lead, 1));
    not_allowed(r.ag().resume(&r.w.mc, &w));
    not_allowed(r.ag().resume(&other.tl, &w));
    // Resume needs the agent stopped and not closed.
    invalid(r.ag().resume(&c.tl, &w), "not stopped");
    r.rt.die(&w, 1);
    r.pump();
    r.ag().close(&c.tl, &w, 1).unwrap();
    invalid(r.ag().resume(&c.tl, &w), "closed");
    // A finished team resumes nothing.
    r.ag().carry_out_closes().unwrap();
    r.rt.die(&w2, 1);
    r.pump();
    r.ag().close(&c.tl, &w2, 1).unwrap();
    r.ag().carry_out_closes().unwrap();
    r.work().finish_team(&c.tl, &c.intent, "done").unwrap();
    invalid(r.ag().resume(&c.tl, &w2), "not working");
    assert_eq!(r.rt.spawns_of(&w), 1);
}
