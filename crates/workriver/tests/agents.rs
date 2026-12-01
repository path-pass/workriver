//! `agents` against permissions.md T14-T17, X2's part, X8, X10-X14, X18, X24, X25 and
//! runtime.md section 12, with the stand-in playing each sidecar. The tests drive both sides
//! one step at a time (runtime.md 12.8): the daemon's side is its one queue, which the test
//! holds, and the real consumer; the stand-in's side is each sidecar's steps and its harness. Each case of
//! 12.7 and of the reviews has its own test.

mod node;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

use node::world::*;
use node::*;
use workriver::access::chat::{Channel, Place};
use workriver::access::{self, Caller, Connection, Error};
use workriver::agents::stand_in::{Effect, Fault, Out, StandIn};
use workriver::agents::{self, *};
use workriver::ids::{AgentId, IntentId, TaskId};
use workriver::projects::{self, Approvals};
use workriver::work::{self, Kind, NewTask, TeamState, Work};
use workriver_chat::{DeliveryKey, Message, Outcome, Posts, Progress, Reason};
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

/// A pass's targets, each of which came to something (a fault for one fails the test).
fn done<K: std::fmt::Debug, T: std::fmt::Debug>(each: Each<K, T>) -> Vec<(K, T)> {
    each.into_iter().map(|(k, r)| (k, r.unwrap_or_else(|e| panic!("a target failed: {e}")))).collect()
}

/// The targets a pass acted on.
fn yes<K: std::fmt::Debug>(each: Result<Each<K, bool>, Error>) -> Vec<K> {
    done(each.unwrap()).into_iter().filter(|(_, y)| *y).map(|(k, _)| k).collect()
}

/// The managers X12 claimed.
fn started(each: Result<Each<workriver::ids::ProjectId, Option<AgentId>>, Error>) -> Vec<AgentId> {
    done(each.unwrap()).into_iter().filter_map(|(_, a)| a).collect()
}

fn det(name: &str) -> Detected {
    Detected { harness: name.into(), path: format!("/usr/local/bin/{name}"), version: Some("1.0".into()), models: None }
}

/// The daemon's one queue, as the test holds it, in front of the real consumer.
#[derive(Default)]
struct Daemon {
    consumer: Consumer,
    queue: VecDeque<Event>,
    /// A "rows changed" waits in the queue.
    changed: bool,
    /// The agents whose deadline the consumer set and that has not fired.
    deadlines: Vec<AgentId>,
}

/// A page machine that is its own team's machine, with the stand-in runtime and `work`
/// posting through the real chat, as `node` will put them together.
struct Rig {
    w: World,
    /// Leaked, as `node` keeps it for the daemon's consumer.
    rt: &'static StandIn,
    d: RefCell<Daemon>,
    posts: work::ChatPosts<'static, Sqlite>,
}

/// A team started through the real path: X1's claim, the spawn, X11.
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
        let mut r = Rig { w, rt: Box::leak(Box::new(StandIn::new())), d: RefCell::default(), posts };
        // The world's manager is a row only: it is launched for real, and the manager calls
        // with the token its launch was given.
        let m = r.w.manager.id.clone();
        r.w.n.set_life(&m, "starting", false, None);
        r.run();
        assert_eq!(r.row(&m).state, AgentState::Idle);
        r.w.mc = r.caller(&m);
        r
    }

    fn ag(&self) -> Agents<'_, Sqlite> {
        Agents { b: self.w.n.b, here: &self.w.here, data: self.w.n.dir.path(), runtime: self.rt, chat: self.w.n.chat, others: self.w.n.stand }
    }

    fn work(&self) -> Work<'_, Sqlite> {
        Work { b: self.w.n.b, here: &self.w.here, others: self.w.n.stand, posts: &self.posts }
    }

    fn row(&self, a: &AgentId) -> Agent {
        self.w.n.b.read(|v| agents::agent(self.w.n.b, v, a)).unwrap().unwrap()
    }

    /// Every agent of this machine.
    fn agents(&self) -> Vec<AgentId> {
        let raw = self.w.n.raw();
        let mut st = raw.prepare("SELECT id FROM agent WHERE owner = ?1 ORDER BY rowid").unwrap();
        st.query_map([self.w.n.me.as_str()], |r| r.get::<_, String>(0)).unwrap().map(|s| AgentId::parse(&s.unwrap()).unwrap()).collect()
    }

    /// The agent's own caller, with the token its launch was given.
    fn caller(&self, a: &AgentId) -> Calling {
        let token = self.rt.agent_token(a, self.row(a).generation).expect("the launch's token");
        Caller::new(access::authenticate(self.w.n.b, &token).unwrap(), Connection::default(), self.w.n.stand)
    }

    // --- the daemon's side ---

    /// An event goes into the one queue; "rows changed" only when none waits.
    fn tell(&self, e: Event) {
        let mut d = self.d.borrow_mut();
        if e == Event::Changed {
            if d.changed {
                return;
            }
            d.changed = true;
        }
        d.queue.push_back(e);
    }

    /// The store's change notice after a commit: "rows changed", naming no agent.
    fn changed(&self) {
        self.tell(Event::Changed);
    }

    /// The consumer handles the next event of the queue, if one waits: what it left.
    fn handle(&self) -> Option<Handled> {
        let mut d = self.d.borrow_mut();
        let e = d.queue.pop_front()?;
        if e == Event::Changed {
            d.changed = false;
        }
        let mut consumer = std::mem::take(&mut d.consumer);
        drop(d);
        let h = consumer.handle(&self.ag(), e);
        self.d.borrow_mut().consumer = consumer;
        self.after(&h);
        Some(h)
    }

    /// What a handling asked of the shell: deadlines, a walk that goes on; the sweeps it
    /// started complete as events.
    fn after(&self, h: &Handled) {
        self.d.borrow_mut().deadlines.extend(h.deadlines.iter().cloned());
        if h.walk_on || h.pass_again {
            self.changed();
        }
        for s in self.rt.take_swept() {
            self.tell(Event::Swept(s));
        }
    }

    /// Every event waiting, handled.
    fn daemon(&self) -> bool {
        let mut any = false;
        while self.handle().is_some() {
            any = true;
        }
        any
    }

    /// The deadline of `a` fires, if the consumer set one: its event goes into the queue.
    fn deadline(&self, a: &AgentId) -> bool {
        let mut d = self.d.borrow_mut();
        let Some(at) = d.deadlines.iter().position(|x| x == a) else { return false };
        d.deadlines.remove(at);
        d.queue.push_back(Event::Deadline { agent: a.clone() });
        true
    }

    /// The connection bound now for `a`.
    fn bound(&self, a: &AgentId) -> Option<(Conn, u32)> {
        self.d.borrow().consumer.bound(a)
    }

    /// The daemon dies and starts again: the queue and the consumer's memory are gone, every
    /// connection with them; a new consumer begins as at the daemon's start.
    fn restart(&self) {
        self.rt.daemon_gone();
        let (consumer, h) = Consumer::begin(&self.ag()).unwrap();
        *self.d.borrow_mut() = Daemon { consumer, ..Daemon::default() };
        self.after(&h);
    }

    // --- the sidecars' side ---

    /// One thing `a`'s sidecar of generation `g` sent arrives at the daemon, through the
    /// entry; whether something did.
    fn deliver(&self, a: &AgentId, g: u32) -> bool {
        let Some(out) = self.rt.send(a, g) else { return false };
        let event = match out {
            Out::Hello { conn, token, hello } => self.frame(&token, conn, Frame::Hello(hello)),
            Out::Notice { conn, token, notice } => self.frame(&token, conn, Frame::Notice(notice)),
            Out::Hangup { conn } => Some(Event::Disconnected { conn }),
            Out::Exit { agent: who, generation, child, error } => Some(Event::ChildExited { agent: who, child, generation, error }),
        };
        if let Some(e) = event {
            self.tell(e);
        }
        true
    }

    /// The entry's half: a frame authenticated with the sidecar's token, else refused.
    fn frame(&self, token: &str, conn: Conn, frame: Frame) -> Option<Event> {
        let credential = access::authenticate(self.w.n.b, token).ok()?;
        let c = Caller::new(credential, Connection { on_hello: true, peer: None }, self.w.n.stand);
        self.ag().frame(&c, conn, frame).ok().map(|(_, e)| e)
    }

    /// One step of a sidecar: connect, send, read, or its own work.
    fn step(&self, a: &AgentId, g: u32) -> bool {
        self.rt.connect(a, g) || self.deliver(a, g) || self.rt.read(a, g) || self.rt.work(a, g)
    }

    /// Both sides run until nothing more happens: a commit's "rows changed", the harnesses
    /// confirm what they were given; no turn ends by itself.
    fn run(&self) {
        self.changed();
        self.settle(true);
    }

    fn settle(&self, confirm: bool) {
        for _ in 0..1000 {
            let mut any = self.daemon();
            for (a, g) in self.rt.sidecars() {
                while self.step(&a, g) {
                    any = true;
                    self.daemon();
                }
                if confirm && self.rt.confirm(&a, g) {
                    any = true;
                }
            }
            if !any {
                return;
            }
        }
        panic!("the two sides never settled");
    }

    /// A team's claim, X1's, with nothing run: its teamlead's id.
    fn crew_claim(&self) -> AgentId {
        let intent = self.w.intent("held");
        self.work().delegate(&self.w.mc, &intent, &self.w.n.me, None, None).unwrap();
        self.work().start_team(&Caller::workriver(), &intent).unwrap().expect("X1 claims the teamlead")
    }

    /// A team started through the real daemon.
    fn crew_live(&self, l: &Real, title: &str) -> Crew {
        let intent = self.w.intent(title);
        self.work().delegate(&self.w.mc, &intent, &self.w.n.me, None, None).unwrap();
        let lead = self.work().start_team(&Caller::workriver(), &intent).unwrap().expect("X1 claims the teamlead");
        l.d.changed();
        l.until("the teamlead is up", || self.row(&lead).state == AgentState::Idle);
        let tl = self.caller(&lead);
        Crew { intent, lead, tl }
    }

    /// Whether `a`'s sidecar holds a connection now (to whichever daemon).
    fn bound_live(&self, a: &AgentId) -> bool {
        self.rt.conn(a, self.row(a).generation).is_some()
    }

    fn crew(&self, title: &str) -> Crew {
        let intent = self.w.intent(title);
        self.work().delegate(&self.w.mc, &intent, &self.w.n.me, None, None).unwrap();
        let lead = self.work().start_team(&Caller::workriver(), &intent).unwrap().expect("X1 claims the teamlead");
        assert_eq!(self.row(&lead).state, AgentState::Starting);
        self.run();
        assert_eq!(self.row(&lead).state, AgentState::Idle);
        let tl = self.caller(&lead);
        Crew { intent, lead, tl }
    }

    /// A worker started by the teamlead, up and idle.
    fn worker(&self, c: &Crew, name: &str) -> AgentId {
        let id = self.ag().start_worker(&c.tl, &c.intent, &new_worker(name, "claude", Some("opus"))).unwrap();
        self.run();
        assert_eq!(self.row(&id).state, AgentState::Idle);
        id
    }

    /// What X10 recovered.
    fn recover(&self) -> Vec<AgentId> {
        yes(self.ag().recover())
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

    fn spawns_of(&self, a: &AgentId) -> usize {
        self.rt.count(|e| matches!(e, Effect::Spawn { agent: x, .. } if x == a))
    }

    fn closes_of(&self, a: &AgentId) -> usize {
        self.rt.count(|e| matches!(e, Effect::Close { agent: x, .. } if x == a))
    }

    fn close_outcome(&self, a: &AgentId, g: u32) -> Option<String> {
        self.w.n.b.read(|v| agents::close_outcome(self.w.n.b, v, a, g)).unwrap()
    }

    fn user_close(&self, a: &AgentId, g: u32) -> CloseAccepted {
        let me = self.w.n.me.clone();
        self.w.n.b.write(&Side::Machine(me.clone()), |u| agents::accept_close(self.w.n.b, u, &me, a, g, By::Human)).unwrap()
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
    // With any model it starts; the harness's error for an unknown model comes back as it is.
    r.rt.refuse_model("no-such-model", "model no-such-model is not available");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "codex", Some("no-such-model"))).unwrap();
    r.run();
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
    r.run();
    let h = r.w.n.b.read(|v| agents::harnesses(r.w.n.b, v, &r.w.user, &r.w.n.me)).unwrap();
    assert!(!h.iter().find(|h| h.harness == "codex").unwrap().installed());
    let row = r.row(&w);
    assert_eq!((row.state, row.start_error.as_deref()), (AgentState::Stopped, Some("the harness is not installed on this machine")));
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
    r.ag().close(&c.tl, &w, 1).unwrap();
    r.run();
    r.work().finish_team(&c.tl, &c.intent, "the handoff").unwrap();
    invalid(r.ag().start_worker(&c.tl, &c.intent, &new_worker("x", "claude", None)), "not working");
}

// --- X25 and X11: the launch (runtime.md 12.1 item 5) ---

#[test]
fn a_launch_is_spawned_once_with_its_tokens_and_the_approval_mode_and_comes_up_idle() {
    let r = Rig::new();
    let c = r.crew("one");
    projects::set_machine_approvals(r.w.n.b, &r.w.here, &r.w.user, &r.w.project, &r.w.n.me, Some(Approvals::Auto)).unwrap();
    r.rt.reports("opus", "opus-2026");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", Some("opus"))).unwrap();
    let row = r.row(&w);
    assert_eq!((row.state, row.generation, row.started_by.clone()), (AgentState::Starting, 1, By::Agent(c.lead.clone())));
    r.run();
    r.run();
    assert_eq!(r.spawns_of(&w), 1, "one spawn, however often it is told");
    let row = r.row(&w);
    assert_eq!((row.state, row.runs_model.as_deref(), row.runs_version.as_deref()), (AgentState::Idle, Some("opus-2026"), Some("stand-in 1")));
    assert_eq!(row.session, Some(format!("session-{w}-1")));
    let launch = r.rt.launch(&w, 1).unwrap();
    assert_eq!((launch.approvals, launch.dir.clone()), (Approvals::Auto, projects::project_dir(r.w.n.dir.path(), &r.w.project).display().to_string()));
    // The agent's token is the worker's principal through the real entry.
    let wc = r.caller(&w);
    assert_eq!(r.w.n.bind(&wc).unwrap(), access::Who::Worker);
    assert_eq!(r.team_state(&c.intent), TeamState::Working);
}

#[test]
fn the_first_hello_leaves_the_row_starting_and_the_launch_completes_on_the_harness_up_report() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.changed();
    r.daemon();
    assert_eq!(r.spawns_of(&w), 1);
    // Its hello: bound, still starting, and `owed` is published to it.
    assert!(r.rt.connect(&w, 1) && r.deliver(&w, 1));
    r.daemon();
    assert!(r.bound(&w).is_some());
    assert_eq!(r.row(&w).state, AgentState::Starting);
    // Nothing is started before `owed` is read.
    assert!(!r.rt.harness_up(&w, 1));
    assert!(!r.rt.read(&w, 1), "an empty `owed`: nothing to read");
    assert!(r.rt.work(&w, 1));
    assert!(r.rt.harness_up(&w, 1));
    assert_eq!(r.row(&w).state, AgentState::Starting, "not until the sidecar reports it up");
    assert!(r.rt.work(&w, 1) && r.deliver(&w, 1));
    r.daemon();
    assert_eq!(r.row(&w).state, AgentState::Idle);
}

#[test]
fn a_close_committed_between_the_spawn_and_the_first_owed_starts_no_harness() {
    // runtime.md 12.1 item 5: a fence (here X2's, for a stopped team) committed after the
    // tokens' unit goes first in the first `owed`; S7 accounts for the close.
    let r = Rig::new();
    let intent = r.w.intent("late");
    r.work().delegate(&r.w.mc, &intent, &r.w.n.me, None, None).unwrap();
    let lead = r.work().start_team(&Caller::workriver(), &intent).unwrap().unwrap();
    r.changed();
    r.daemon();
    assert_eq!(r.spawns_of(&lead), 1);
    r.work().abandon(&r.w.mc, &intent, None).unwrap();
    let named = r.work().stop_team(&Caller::workriver(), &intent).unwrap();
    assert_eq!(named, vec![lead.clone()]);
    r.ag().close_for_stopped(&named).map(done).unwrap();
    assert_eq!(r.row(&lead).state, AgentState::Starting, "the fence writes nothing of what is so");
    r.run();
    assert!(!r.rt.harness_up(&lead, 1));
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Start { agent: x, .. } if x == &lead)), 0, "no harness started");
    let row = r.row(&lead);
    assert_eq!((row.state, row.close_outcome.is_some()), (AgentState::Closed, true));
    assert_eq!(r.team_state(&intent), TeamState::Stopped);
    assert_eq!(r.work().stop_team(&Caller::workriver(), &intent).unwrap(), vec![], "X2 names nothing more");
}

#[test]
fn a_fenced_claim_never_spawned_is_closed_with_nothing_started() {
    let r = Rig::new();
    let intent = r.w.intent("never");
    r.work().delegate(&r.w.mc, &intent, &r.w.n.me, None, None).unwrap();
    let lead = r.work().start_team(&Caller::workriver(), &intent).unwrap().unwrap();
    r.work().abandon(&r.w.mc, &intent, None).unwrap();
    let named = r.work().stop_team(&Caller::workriver(), &intent).unwrap();
    r.ag().close_for_stopped(&named).map(done).unwrap();
    r.run();
    assert_eq!((r.spawns_of(&lead), r.row(&lead).state), (0, AgentState::Closed));
}

#[test]
fn a_child_that_exits_before_its_harness_is_up_fails_the_launch() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.changed();
    r.daemon();
    assert!(r.rt.exit_early(&w, 1));
    r.settle(true);
    let row = r.row(&w);
    assert_eq!((row.state, row.start_error.as_deref()), (AgentState::Stopped, Some("the sidecar exited before its harness came up")));
}

#[test]
fn a_sidecar_that_dies_after_starting_its_harness_does_not_fail_a_launch_whose_harness_lives() {
    // Found by the invariants test at seed 42 of 1..101: the child's exit before the
    // harness-up report arrives is not "known dead" while the harness lives (runtime.md 12.2).
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.changed();
    r.daemon();
    assert!(r.rt.connect(&w, 1) && r.deliver(&w, 1));
    r.daemon();
    assert!(r.rt.work(&w, 1), "the harness starts");
    assert!(r.rt.work(&w, 1), "its report is written, not yet sent");
    assert!(r.rt.die_alone(&w, 1));
    r.settle(true);
    assert_eq!(r.row(&w).state, AgentState::Starting, "not known dead: the launch stands");
    assert!(r.d.borrow().deadlines.contains(&w));
    r.rt.revive(&w, 1);
    r.run();
    let row = r.row(&w);
    assert_eq!((row.state, row.generation, r.spawns_of(&w)), (AgentState::Idle, 1, 1));
}

#[test]
fn a_silent_child_leaves_the_row_starting_and_claims_nothing_more() {
    // runtime.md 12.2: silence alone neither fails the launch nor permits a second claim.
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.changed();
    r.daemon();
    r.rt.silent(&w, 1, true);
    r.run();
    r.restart();
    r.run();
    assert!(r.d.borrow().deadlines.contains(&w), "not known: observed again at its deadline");
    assert!(r.deadline(&w), "its deadline was set");
    r.run();
    let row = r.row(&w);
    assert_eq!((row.state, row.generation, r.spawns_of(&w)), (AgentState::Starting, 1, 1));
    // It speaks: the launch completes.
    r.rt.silent(&w, 1, false);
    r.run();
    assert_eq!(r.row(&w).state, AgentState::Idle);
}

#[test]
fn a_kill_between_the_claim_and_the_spawn_claims_again_and_spawns_once() {
    // The daemon died after the claim committed: the next one does not know whether a spawn
    // was made, observes it dead and claims a new generation (runtime.md 12.2, 12.4).
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.restart();
    r.run();
    let row = r.row(&w);
    assert_eq!((row.state, row.generation, r.spawns_of(&w)), (AgentState::Idle, 2, 1));
}

#[test]
fn a_restart_after_the_spawn_finds_the_sidecar_by_its_hello_and_spawns_nothing() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.changed();
    r.daemon();
    r.restart();
    r.run();
    let row = r.row(&w);
    assert_eq!((row.state, row.generation, r.spawns_of(&w)), (AgentState::Idle, 1, 1));
}

#[test]
fn a_teamlead_s_failed_start_fails_a_starting_team_and_leaves_a_working_one_working() {
    let r = Rig::new();
    r.rt.refuse_model("gpt-lead", "no such model");
    let intent = r.w.intent("fails");
    r.work().delegate(&r.w.mc, &intent, &r.w.n.me, None, None).unwrap();
    let lead = r.work().start_team(&Caller::workriver(), &intent).unwrap().unwrap();
    r.run();
    let team = r.w.n.b.read(|v| work::team(r.w.n.b, v, &intent, &r.w.n.me)).unwrap().unwrap();
    assert_eq!((team.state, team.fail_reason.as_deref()), (TeamState::Failed, Some("no such model")));
    assert_eq!(r.row(&lead).state, AgentState::Stopped);
    // X10 leaves a teamlead whose start failed to `intent start-again`.
    assert_eq!(r.recover(), vec![]);
}

// --- closes (T16, X2, the fence) ---

#[test]
fn a_close_is_for_its_generation_only() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.worker(&c, "w");
    // Generation 1 dies; the teamlead resumes it as generation 2.
    r.rt.die(&w, 1);
    r.run();
    assert_eq!(r.row(&w).state, AgentState::Stopped);
    assert_eq!(r.ag().resume(&c.tl, &w).unwrap(), 2);
    r.run();
    assert_eq!(r.rt.launch(&w, 2).unwrap().resume.as_deref(), Some(format!("session-{w}-1").as_str()), "a resume resumes the session");
    invalid(r.ag().close(&c.tl, &w, 1), "has moved to generation 2");
    assert_eq!((r.closes_of(&w), r.row(&w).state), (0, AgentState::Idle));
    r.ag().close(&c.tl, &w, 2).unwrap();
    r.run();
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Close { generation: 2, .. })), 1);
    assert_eq!(r.row(&w).state, AgentState::Closed);
    // Its tokens ended with it.
    let ended = access::authenticate(r.w.n.b, &r.rt.agent_token(&w, 2).unwrap());
    assert!(matches!(&ended, Err(Error::NotAuthenticated(why)) if why.contains("closed")), "{ended:?}");
    let old = access::authenticate(r.w.n.b, &r.rt.agent_token(&w, 1).unwrap());
    assert!(matches!(&old, Err(Error::NotAuthenticated(why)) if why.contains("generation 2")), "{old:?}");
    r.run();
    assert_eq!(r.closes_of(&w), 1, "nothing ended twice");
    assert_eq!(r.ag().close(&c.tl, &w, 2).unwrap(), CloseAccepted::AlreadyClosed);
}

#[test]
fn a_close_lost_on_its_way_is_carried_out_again_and_ends_once() {
    for fault in [Fault::DieBeforeMark, Fault::DieAfterMark, Fault::DieAfterWrite, Fault::DieAfterOutcome, Fault::LoseConfirmation] {
        let r = Rig::new();
        let c = r.crew("one");
        let w = r.worker(&c, "w");
        r.ag().close(&c.tl, &w, 1).unwrap();
        r.rt.fail_next(fault);
        r.run();
        // A sidecar that died with its harness alive comes back to it.
        r.rt.revive(&w, 1);
        r.run();
        assert_eq!((r.closes_of(&w), r.rt.up(&w), r.row(&w).state), (1, vec![], AgentState::Closed), "{fault:?}");
        assert!(r.close_outcome(&w, 1).is_some(), "{fault:?}");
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
    // The daemon died after `stopped` committed and before the closes: the consumer's first
    // pass finds them (X2's part is in every pass), and passes again fence none twice.
    r.restart();
    r.run();
    r.ag().close_for_stopped(&named).map(done).unwrap();
    r.run();
    assert_eq!(r.work().stop_team(&Caller::workriver(), &c.intent).unwrap(), vec![]);
    for a in [&c.lead, &w1, &w2] {
        assert_eq!((r.closes_of(a), r.row(a).state, r.row(a).closed_by.clone()), (1, AgentState::Closed, Some(By::Workriver)));
    }
}

// --- X10, X12, the user's close ---

#[test]
fn a_dead_teamlead_of_a_working_team_is_recovered_and_of_a_finished_team_or_closed_is_not() {
    let r = Rig::new();
    let c = r.crew("one");
    r.rt.die(&c.lead, 1);
    r.run();
    assert_eq!(r.row(&c.lead).state, AgentState::Stopped);
    assert_eq!(r.recover(), vec![c.lead.clone()]);
    r.run();
    assert_eq!((r.row(&c.lead).generation, r.row(&c.lead).state), (2, AgentState::Idle));
    // A worker is not recovered: its teamlead decides.
    let tl = r.caller(&c.lead);
    let w = r.ag().start_worker(&tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.run();
    r.rt.die(&w, 1);
    r.run();
    assert_eq!(r.recover(), vec![]);
    // The user closes the teamlead: it stays closed, also when it is found dead first.
    r.rt.silent(&c.lead, 2, true);
    assert_eq!(r.user_close(&c.lead, 2), CloseAccepted::Fenced);
    r.rt.die(&c.lead, 2);
    r.run();
    assert_eq!(r.recover(), vec![]);
    let row = r.row(&c.lead);
    assert_eq!((row.state, row.closed_by), (AgentState::Closed, Some(By::Human)));
    // A finished team's dead teamlead is not recovered.
    let d = r.crew("two");
    r.work().finish_team(&d.tl, &d.intent, "done").unwrap();
    r.rt.die(&d.lead, 1);
    r.run();
    assert_eq!(r.recover(), vec![]);
}

#[test]
fn the_page_machine_starts_each_open_project_s_manager_and_one_the_user_closed_stays_closed() {
    let r = Rig::new();
    // The world's manager runs (a fixture): one manager per project, nothing more is started.
    let m = r.w.manager.id.clone();
    assert_eq!(started(r.ag().start_managers()), vec![]);
    let new = projects::NewProject { title: "two".into(), manager: model("claude", None), lead: model("codex", None), approvals: Approvals::Ask };
    let two = projects::add_project(r.w.n.b, &r.w.here, &r.w.user, &new).unwrap();
    let two_m = started(r.ag().start_managers());
    assert_eq!(two_m.len(), 1);
    assert_eq!(started(r.ag().start_managers()), vec![], "run again: nothing more");
    r.run();
    assert_eq!(r.row(&two_m[0]).dir, projects::manager_dir(r.w.n.dir.path(), &two).display().to_string());
    // The page service stops: the managers are closed by workriver, and start with the service.
    assert_eq!(yes(r.ag().stop_managers(true)).len(), 2);
    r.run();
    assert_eq!((r.row(&m).state, r.row(&m).closed_by.clone()), (AgentState::Closed, Some(By::Workriver)));
    assert_eq!(started(r.ag().start_managers()), vec![m.clone(), two_m[0].clone()]);
    r.run();
    assert_eq!(r.row(&m).generation, 2);
    projects::archive_project(r.w.n.b, &r.w.here, &r.w.user, &two).unwrap();
    assert_eq!(yes(r.ag().stop_managers(false)), vec![two_m[0].clone()]);
    r.run();
    // The user closes it: X24 remembers it in the project; a restart of the page service does
    // not start it.
    assert_eq!(r.user_close(&m, 2), CloseAccepted::Fenced);
    assert_eq!(done(r.ag().remember_manager_closes().unwrap()).len(), 1);
    assert_eq!(rd::project(&r.w.n, &r.w.project).manager_closed_try, Some(0));
    assert!(done(r.ag().remember_manager_closes().unwrap()).is_empty(), "run again: nothing more");
    r.run();
    yes(r.ag().stop_managers(true));
    assert_eq!(started(r.ag().start_managers()), vec![]);
    assert_eq!(r.recover(), vec![]);
    // Only the user's newer start brings it back.
    projects::start_manager_again(r.w.n.b, &r.w.here, &r.w.user, &r.w.project, |_| Ok(true)).unwrap();
    assert_eq!(started(r.ag().start_managers()), vec![m.clone()]);
}

#[test]
fn an_archived_project_s_manager_is_closed() {
    let r = Rig::new();
    let m = r.w.manager.id.clone();
    assert_eq!(yes(r.ag().stop_managers(false)), vec![], "an open project's manager stays");
    projects::archive_project(r.w.n.b, &r.w.here, &r.w.user, &r.w.project).unwrap();
    assert_eq!(yes(r.ag().stop_managers(false)), vec![m.clone()]);
    r.run();
    // Its sidecar closes it and the close is accounted for.
    assert_eq!((r.row(&m).state, r.row(&m).close_outcome.is_some()), (AgentState::Closed, true));
    assert_eq!(started(r.ag().start_managers()), vec![], "an archived project gets no manager");
}

#[test]
fn a_manager_whose_launch_failed_waits_for_the_user_s_start_again() {
    let r = Rig::new();
    let new = projects::NewProject { title: "two".into(), manager: model("claude", Some("bad")), lead: model("codex", None), approvals: Approvals::Ask };
    let two = projects::add_project(r.w.n.b, &r.w.here, &r.w.user, &new).unwrap();
    r.rt.refuse_model("bad", "no model bad");
    let m = started(r.ag().start_managers());
    assert_eq!(m.len(), 1);
    r.run();
    assert_eq!(r.row(&m[0]).state, AgentState::Stopped);
    for _ in 0..3 {
        assert_eq!(started(r.ag().start_managers()), vec![]);
        assert_eq!(r.recover(), vec![]);
        r.run();
    }
    assert_eq!(r.spawns_of(&m[0]), 1, "not tried again by itself");
    projects::start_manager_again(r.w.n.b, &r.w.here, &r.w.user, &two, |_| Ok(true)).unwrap();
    assert_eq!(started(r.ag().start_managers()), m);
    r.run();
    assert_eq!((r.spawns_of(&m[0]), r.row(&m[0]).generation), (2, 2));
}

#[test]
fn while_the_teamlead_s_close_is_owed_or_it_is_lost_nothing_starts_it_and_the_request_is_kept() {
    // runtime.md 12.4.
    let r = Rig::new();
    let c = r.crew("one");
    r.rt.silent(&c.lead, 1, true);
    r.user_close(&c.lead, 1);
    r.run();
    let facts = r.w.n.facts_of(&c.lead);
    assert_eq!((facts.life, facts.close_owed(), facts.closed_by_human().is_some()), (work::Life::Running, true, true));
    r.work().start_team_again(&r.w.user, &c.intent).unwrap();
    assert_eq!(r.work().start_team(&Caller::workriver(), &c.intent).unwrap(), None);
    let tried = |r: &Rig| r.w.n.b.read(|v| work::team(r.w.n.b, v, &c.intent, &r.w.n.me)).unwrap().unwrap().tried;
    assert_eq!(tried(&r), 0, "the request is kept");
    // Lost: no start either.
    r.rt.drop_conn(&c.lead, 1);
    r.run();
    assert_eq!(r.row(&c.lead).state, AgentState::Lost);
    assert_eq!(r.work().start_team(&Caller::workriver(), &c.intent).unwrap(), None);
    r.rt.silent(&c.lead, 1, false);
    r.run();
    assert_eq!(r.row(&c.lead).state, AgentState::Closed);
    assert_eq!(r.work().start_team(&Caller::workriver(), &c.intent).unwrap(), Some(c.lead.clone()));
    assert_eq!(r.row(&c.lead).generation, 2);
}

#[test]
fn the_close_of_a_generation_is_read_after_a_later_one_was_claimed() {
    let r = Rig::new();
    let c = r.crew("one");
    r.user_close(&c.lead, 1);
    r.run();
    r.work().start_team_again(&r.w.user, &c.intent).unwrap();
    assert_eq!(r.work().start_team(&Caller::workriver(), &c.intent).unwrap(), Some(c.lead.clone()));
    assert_eq!(r.row(&c.lead).generation, 2);
    assert!(r.close_outcome(&c.lead, 1).is_some_and(|o| o.contains("ended")));
    assert_eq!(r.close_outcome(&c.lead, 2), None);
}

// --- X8: a delivery is a row; the sidecar writes it (runtime.md 12.5) ---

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

/// The delivery of the assigned notice, accepted by X8 and not yet published.
fn accept(r: &Rig, w: &AgentId) -> DeliveryKey {
    match r.ag().hand_one(w).unwrap() {
        Handed::Accepted(key) => key,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_idle_agent_is_given_one_message_in_its_form_and_a_busy_one_is_never_interrupted() {
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    accept(&r, &w);
    assert_eq!(r.rt.prompts_of(&w).len(), 0, "accepting writes nothing to the harness");
    r.run();
    let prompts = r.rt.prompts_of(&w);
    assert_eq!(prompts.len(), 1);
    assert!(prompts[0].contains("Assigned to you.") && prompts[0].contains("workriver"), "{}", prompts[0]);
    assert_eq!(r.row(&w).state, AgentState::Working);
    assert_eq!(receipt_of_assigned(&r, &c, &t).outcome, Some(Outcome::Handed));
    // A second message waits while the turn runs: nothing is accepted, nothing interrupts.
    let t2 = r.task(&c);
    r.work().assign(&c.tl, &t2, &w).unwrap();
    assert_eq!(r.ag().hand_one(&w).unwrap(), Handed::Nothing);
    // The turn ends: its delivery is settled, and the next message goes.
    assert_eq!(r.rt.end_turn(&w, 1, Ended::Finished, Posts::Unknown), Some(1));
    r.run();
    let receipt = receipt_of_assigned(&r, &c, &t);
    assert_eq!((receipt.progress, receipt.outcome, receipt.turn), (Progress::Confirmed, Some(Outcome::Ended), Some(1)));
    accept(&r, &w);
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 2);
    assert_eq!(r.ag().hand_over().map(done).unwrap().iter().filter(|(a, _)| a == &w).count(), 0, "working: not idle");
}

#[test]
fn each_kill_of_a_prompt_ends_in_one_outcome_and_never_a_second_effect() {
    use Fault::*;
    // (fault, prompts written, the receipt's end)
    let cases = [
        (DieBeforeMark, 1, (Progress::Confirmed, None)),
        (DieAfterMark, 0, (Progress::Unconfirmed, Some(Reason::NoEcho))),
        // In doubt (`no_echo`), then the turn's end that names it confirms it (inputs.md 1.4).
        (DieAfterWrite, 1, (Progress::Confirmed, None)),
        (DieAfterOutcome, 1, (Progress::Confirmed, None)),
        (LoseConfirmation, 1, (Progress::Unconfirmed, Some(Reason::NoEcho))),
    ];
    for (fault, prompts, end) in cases {
        let r = Rig::new();
        let (c, w, t) = assigned(&r);
        accept(&r, &w);
        r.rt.fail_next(fault);
        r.run();
        // The sidecar comes back to its harness; a lost confirmation is known lost at the
        // turn's end.
        r.rt.revive(&w, 1);
        r.run();
        r.rt.end_turn(&w, 1, Ended::Finished, Posts::Unknown);
        r.run();
        assert_eq!(r.rt.prompts_of(&w).len(), prompts, "{fault:?}: effects counted");
        let receipt = receipt_of_assigned(&r, &c, &t);
        assert_eq!((receipt.progress, receipt.reason), end, "{fault:?}");
    }
}

#[test]
fn a_deduplicating_harness_gets_a_prompt_of_an_earlier_life_once_and_never_twice() {
    for fault in [Fault::DieAfterMark, Fault::DieAfterWrite] {
        let r = Rig::new();
        let (c, w, t) = assigned(&r);
        r.rt.dedupes_prompts(true);
        accept(&r, &w);
        r.rt.fail_next(fault);
        r.run();
        r.rt.revive(&w, 1);
        r.run();
        assert_eq!(r.rt.prompts_of(&w).len(), 1, "{fault:?}");
        assert_eq!(receipt_of_assigned(&r, &c, &t).progress, Progress::Confirmed, "{fault:?}");
    }
}

#[test]
fn a_sidecar_waiting_for_its_own_confirmation_writes_nothing_more_across_a_reconnect() {
    // runtime.md 12.5 (review P2-4): no "in doubt" for its own write.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    accept(&r, &w);
    r.changed();
    r.settle(false);
    assert_eq!(r.rt.prompts_of(&w).len(), 1);
    r.rt.drop_conn(&w, 1);
    r.changed();
    r.settle(false);
    // And the daemon restarts.
    r.restart();
    r.settle(false);
    let receipt = receipt_of_assigned(&r, &c, &t);
    assert_eq!((receipt.progress, receipt.reason), (Progress::Accepted, None), "in progress, never in doubt");
    assert!(r.rt.confirm(&w, 1));
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 1);
    assert_eq!(receipt_of_assigned(&r, &c, &t).outcome, Some(Outcome::Handed));
}

#[test]
fn a_request_committed_before_a_restart_and_never_published_is_carried_by_owed() {
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    accept(&r, &w);
    r.restart();
    r.run();
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 1);
    assert_eq!(receipt_of_assigned(&r, &c, &t).progress, Progress::Confirmed);
}

#[test]
fn a_prompt_possibly_given_to_an_agent_now_gone_ends_agent_gone_and_one_never_given_not_issued() {
    // runtime.md 12.7: the sidecar with its harness; the "gone" branch from the agent's file.
    for (fault, reason) in [(Fault::DieAfterWrite, Reason::AgentGone), (Fault::DieAfterMark, Reason::AgentGone), (Fault::DieBeforeMark, Reason::NotIssued)] {
        let r = Rig::new();
        let (c, w, t) = assigned(&r);
        accept(&r, &w);
        r.rt.fail_next(fault);
        r.run();
        r.rt.die(&w, 1);
        // Not known when its sidecar died, its harness living: lost, observed again at its
        // deadline, which finds it dead (a pass observes nothing, runtime.md 12.1 item 4).
        assert!(r.deadline(&w), "{fault:?}");
        r.run();
        assert_eq!(r.row(&w).state, AgentState::Stopped, "{fault:?}");
        assert_eq!(receipt_of_assigned(&r, &c, &t).reason, Some(reason), "{fault:?}");
    }
    // An unreadable file decides nothing: in progress.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    accept(&r, &w);
    r.rt.fail_next(Fault::DieAfterWrite);
    r.run();
    r.rt.unreadable(&w, 1);
    r.rt.die(&w, 1);
    r.run();
    let receipt = receipt_of_assigned(&r, &c, &t);
    assert_eq!((receipt.progress, receipt.reason), (Progress::Accepted, None));
}

#[test]
fn a_prompt_to_a_harness_that_began_a_turn_by_itself_is_kept_and_written_when_the_turn_ends() {
    // runtime.md 12.5: `busy`, kept by the sidecar; the daemon does not retry.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    r.rt.own_turn(&w, 1);
    accept(&r, &w);
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 0);
    assert!(r.rt.holds(&w, 1), "the sidecar keeps it");
    assert_eq!(receipt_of_assigned(&r, &c, &t).progress, Progress::Accepted);
    let published = r.rt.published();
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 0);
    r.rt.end_turn(&w, 1, Ended::Finished, Posts::Unknown);
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 1);
    assert_eq!(receipt_of_assigned(&r, &c, &t).turn, Some(2));
    assert!(r.rt.published() >= published, "what is owed may be published again; it is written once");
}

#[test]
fn a_close_read_by_the_sidecar_goes_first_and_what_it_holds_is_not_written() {
    // runtime.md 12.1 item 3, 12.5: a held prompt is "not written (closed)"; a prompt and a
    // close both owed: the close goes first and the prompt is never written.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    r.rt.own_turn(&w, 1);
    accept(&r, &w);
    r.run();
    assert!(r.rt.holds(&w, 1));
    r.ag().close(&c.tl, &w, 1).unwrap();
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 0);
    let receipt = receipt_of_assigned(&r, &c, &t);
    assert_eq!((receipt.progress, receipt.reason), (Progress::Unconfirmed, Some(Reason::NotIssued)));
    assert_eq!(r.row(&w).state, AgentState::Closed);

    // Accepted and not yet published; the connection drops and the close is accepted: the
    // next `owed` carries both, and the sidecar reads the close first.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    accept(&r, &w);
    r.rt.drop_conn(&w, 1);
    r.ag().close(&c.tl, &w, 1).unwrap();
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 0, "the close was read first");
    assert_eq!(r.row(&w).state, AgentState::Closed);
    assert_eq!(receipt_of_assigned(&r, &c, &t).reason, Some(Reason::NotIssued));
}

#[test]
fn a_prompt_read_before_the_close_may_be_written_and_the_close_ends_its_turn() {
    let r = Rig::new();
    let (c, w, _) = assigned(&r);
    accept(&r, &w);
    r.changed();
    r.daemon();
    // The sidecar reads the prompt and writes it; then the close is accepted.
    while r.rt.read(&w, 1) {}
    assert_eq!(r.rt.prompts_of(&w).len(), 1);
    r.ag().close(&c.tl, &w, 1).unwrap();
    r.run();
    assert_eq!((r.closes_of(&w), r.row(&w).state, r.rt.up(&w)), (1, AgentState::Closed, vec![]));
    assert!(r.rt.effects().iter().all(|e| !matches!(e, Effect::Prompt { after_close: true, .. })));
}

#[test]
fn messages_written_in_p_are_accepted_in_ord_across_agents() {
    let r = Rig::new();
    let c = r.crew("one");
    let a = r.worker(&c, "a");
    let b = r.worker(&c, "b");
    user_post(&r, &c.intent, workriver_chat::Recipient::Agent(b.clone()));
    user_post(&r, &c.intent, workriver_chat::Recipient::Agent(a.clone()));
    let accepted: Vec<AgentId> = r.ag().hand_over().map(done).unwrap().into_iter().filter(|(_, h)| matches!(h, Handed::Accepted(_))).map(|(id, _)| id).collect();
    assert_eq!(accepted, vec![b, a]);
}

#[test]
fn a_voided_input_does_not_hold_back_its_recipient_s_next_one() {
    let r = Rig::new();
    let c = r.crew("one");
    let a = r.worker(&c, "a");
    let b = r.worker(&c, "b");
    user_post(&r, &c.intent, workriver_chat::Recipient::Agent(a.clone()));
    user_post(&r, &c.intent, workriver_chat::Recipient::Agent(a.clone()));
    user_post(&r, &c.intent, workriver_chat::Recipient::Agent(b.clone()));
    let first = r.messages(&channel(&c.intent)).into_iter().find(|m| m.recipient == Some(workriver_chat::Recipient::Agent(a.clone()))).unwrap().id;
    let n = &r.w.n;
    n.b.write(&Side::Project, |u| {
        let scope = workriver::access::chat::scope(n.b, Sqlite::view(u), &r.w.user.principal(Sqlite::view(u))?)?;
        Ok::<_, Error>(n.chat.request_void(u, &scope, first.clone())?)
    })
    .unwrap();
    r.ag().hand_over().map(done).unwrap();
    r.run();
    assert_eq!((r.rt.prompts_of(&a).len(), r.rt.prompts_of(&b).len()), (1, 1));
}

#[test]
fn an_earlier_turn_s_end_or_idle_does_not_move_the_row() {
    let r = Rig::new();
    let (c, w, _) = assigned(&r);
    accept(&r, &w);
    r.run();
    r.rt.end_turn(&w, 1, Ended::Finished, Posts::Unknown);
    r.run();
    let t2 = r.task(&c);
    r.work().assign(&c.tl, &t2, &w).unwrap();
    accept(&r, &w);
    r.run();
    assert_eq!((r.row(&w).state, r.row(&w).turn), (AgentState::Working, 2));
    // Turn 1's end and idle once more, late, on the bound connection: the row stays on 2.
    let (conn, _) = r.bound(&w).unwrap();
    let late = [
        Notice::TurnEnded { turn: 1, how: Ended::Finished, by_action: None, stopped_by: None, posts: Posts::Unknown },
        Notice::State { state: Live::Idle, turn: 1, session: None, runs_model: None, runs_version: None },
    ];
    for n in late {
        r.tell(Event::Notice { conn, notice: n });
    }
    r.daemon();
    let row = r.row(&w);
    assert_eq!((row.state, row.turn), (AgentState::Working, 2));
}

// --- X18: notices, bindings and failures (runtime.md 12.3) ---

#[test]
fn a_notice_is_applied_only_from_the_connection_bound_now_and_of_the_present_generation() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.worker(&c, "w");
    let (old, _) = r.bound(&w).unwrap();
    let state = Notice::State { state: Live::Working, turn: 7, session: None, runs_model: None, runs_version: None };
    // A frame with the agent's own token, or no token of a sidecar, is refused at the entry.
    let wc = r.caller(&w);
    assert!(r.ag().frame(&wc, old, Frame::Notice(state.clone())).is_err());
    let token = r.rt.sidecar_token(&w, 1).unwrap();
    let elsewhere = Caller::new(access::authenticate(r.w.n.b, &token).unwrap(), Connection::default(), r.w.n.stand);
    assert!(r.ag().frame(&elsewhere, old, Frame::Notice(state.clone())).is_err(), "not on the hello's connection");
    // A later hello takes the binding: a notice of the old connection is dropped.
    r.rt.drop_conn(&w, 1);
    r.run();
    let (new, _) = r.bound(&w).unwrap();
    assert_ne!(old, new);
    r.tell(Event::Notice { conn: old, notice: state.clone() });
    r.daemon();
    assert_eq!(r.row(&w).state, AgentState::Idle);
    r.tell(Event::Notice { conn: new, notice: state });
    r.daemon();
    assert_eq!((r.row(&w).state, r.row(&w).turn), (AgentState::Working, 7));
    // Generation 1's sidecar token after generation 2 began is refused at the entry.
    r.rt.die(&w, 1);
    r.run();
    r.ag().resume(&c.tl, &w).unwrap();
    r.run();
    let old_token = access::authenticate(r.w.n.b, &token);
    assert!(old_token.is_err(), "{old_token:?}");
}

#[test]
fn a_write_that_fails_while_a_notice_is_applied_ends_the_binding_and_hello_recovers_the_outcome() {
    // runtime.md 12.3 (review P2-3): the receipt's update fails; the binding ends; the
    // sidecar says hello again, `owed` carries the request, and it reports its outcome again.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    accept(&r, &w);
    r.run();
    r.rt.end_turn(&w, 1, Ended::Finished, Posts::Unknown);
    let t2 = {
        r.run();
        let t2 = r.task(&c);
        r.work().assign(&c.tl, &t2, &w).unwrap();
        t2
    };
    accept(&r, &w);
    r.changed();
    r.daemon();
    while r.rt.read(&w, 1) {}
    assert!(r.rt.confirm(&w, 1));
    r.w.n.raw().execute_batch("CREATE TRIGGER fail_receipt BEFORE UPDATE ON chat_delivery BEGIN SELECT RAISE(ABORT, 'injected'); END;").unwrap();
    let mut failed = false;
    while r.deliver(&w, 1) {
        while let Some(h) = r.handle() {
            failed |= h.deadlines.contains(&w);
        }
    }
    assert!(failed, "the unit failed");
    assert_eq!(r.bound(&w), None, "the binding ended");
    r.w.n.raw().execute_batch("DROP TRIGGER fail_receipt;").unwrap();
    r.run();
    let receipt = receipt_of_assigned(&r, &c, &t2);
    assert_eq!((receipt.progress, receipt.outcome), (Progress::Confirmed, Some(Outcome::Handed)));
    assert_eq!(r.rt.prompts_of(&w).len(), 2);
    let _ = t;
}

#[test]
fn quota_exhausted_is_recorded_and_shown_and_nothing_else() {
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    r.work().start_task(&r.caller(&w), &t).unwrap();
    r.rt.quota(&w, 1, Some("2026-12-02T09:00:00Z"));
    // The notice is applied before any pass hands the agent a message.
    while r.deliver(&w, 1) {}
    r.daemon();
    let row = r.row(&w);
    assert_eq!((row.state, row.quota_until.as_deref()), (AgentState::WaitingQuota, Some("2026-12-02T09:00:00Z")));
    let h = r.w.n.b.read(|v| agents::harnesses(r.w.n.b, v, &r.w.user, &r.w.n.me)).unwrap();
    assert_eq!(h.iter().find(|h| h.harness == "claude").unwrap().quota, Quota::Exhausted);
    let root = r.w.n.b.read(|v| work::show_task(r.w.n.b, v, r.w.n.stand, &r.w.user, &t)).unwrap().task.thread_root;
    let notes: Vec<Message> = r.messages(&Place::thread(Channel::Intent(c.intent.clone()), root)).into_iter().filter(|m| m.text.contains("waiting for quota")).collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].recipient, Some(workriver_chat::Recipient::Teamlead));
    assert_eq!((r.spawns_of(&w), r.closes_of(&w)), (1, 0));
}

#[test]
fn a_later_quota_notice_fills_the_time_and_a_teamlead_s_own_goes_to_the_manager_in_its_task() {
    let r = Rig::new();
    let c = r.crew("one");
    let t = r.task(&c);
    r.work().start_task(&c.tl, &t).unwrap();
    r.rt.quota(&c.lead, 1, None);
    r.rt.quota(&c.lead, 1, Some("tomorrow"));
    r.run();
    assert_eq!(r.row(&c.lead).quota_until.as_deref(), Some("tomorrow"));
    let root = r.w.n.b.read(|v| work::show_task(r.w.n.b, v, r.w.n.stand, &r.w.user, &t)).unwrap().task.thread_root;
    let notes: Vec<Message> = r.messages(&Place::thread(Channel::Intent(c.intent.clone()), root)).into_iter().filter(|m| m.text.contains("waiting for quota")).collect();
    assert_eq!(notes.len(), 1, "one message for one exhaustion");
    assert_eq!(notes[0].recipient, Some(workriver_chat::Recipient::Manager));
}

#[test]
fn a_harness_that_dies_while_its_sidecar_lives_settles_every_request_before_stopped() {
    // runtime.md 12.3 (review P2-7): a held prompt is not written; the agent is stopped.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    r.rt.own_turn(&w, 1);
    accept(&r, &w);
    r.run();
    assert!(r.rt.harness_dies(&w, 1));
    r.run();
    let receipt = receipt_of_assigned(&r, &c, &t);
    assert_eq!((receipt.progress, receipt.reason), (Progress::Unconfirmed, Some(Reason::NotIssued)));
    assert_eq!((r.row(&w).state, r.rt.up(&w)), (AgentState::Stopped, vec![]));
    // A prompt written and not yet confirmed: in doubt, the harness gone.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    accept(&r, &w);
    r.changed();
    r.settle(false);
    assert!(r.rt.harness_dies(&w, 1));
    r.settle(false);
    assert_eq!(receipt_of_assigned(&r, &c, &t).reason, Some(Reason::AgentGone));
}

// --- T15 and liveness ---

#[test]
fn a_stop_is_a_receipt_answered_at_once_and_the_sidecar_says_whether_its_turn_ran() {
    let r = Rig::new();
    let (c, w, _) = assigned(&r);
    accept(&r, &w);
    r.run();
    not_allowed(r.ag().stop_turn(&r.w.mc, &w, 1, 1));
    // Not the running turn: accepted; the sidecar says it had ended.
    let Stopping::Accepted(other) = r.ag().stop_turn(&c.tl, &w, 1, 2).unwrap() else { panic!() };
    let Stopping::Accepted(this) = r.ag().stop_turn(&c.tl, &w, 1, 1).unwrap() else { panic!() };
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Interrupt { .. })), 0, "answered from the receipt, nothing sent yet");
    r.run();
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Interrupt { .. })), 1);
    let orders = r.w.n.orders();
    let of = |a: &ActionId| orders.iter().find(|(x, ..)| x == a).unwrap().2.clone();
    assert_eq!(of(&other).as_deref(), Some("Done(AlreadyEnded)"));
    assert_eq!(of(&this).as_deref(), Some("stopped"), "the turn's end names it");
    assert_eq!(r.row(&w).state, AgentState::Idle);
    // A generation known dead, or closed and accounted for: `already_ended` at acceptance.
    r.rt.die(&w, 1);
    r.run();
    assert_eq!(r.ag().stop_turn(&c.tl, &w, 1, 1).unwrap(), Stopping::AlreadyEnded);
}

#[test]
fn a_stop_of_a_lost_agent_reaches_its_turn_when_it_says_hello() {
    let r = Rig::new();
    let (c, w, _) = assigned(&r);
    accept(&r, &w);
    r.run();
    r.rt.silent(&w, 1, true);
    r.rt.drop_conn(&w, 1);
    r.run();
    assert_eq!(r.row(&w).state, AgentState::Lost);
    assert!(matches!(r.ag().stop_turn(&c.tl, &w, 1, 1).unwrap(), Stopping::Accepted(_)), "a lost row may still run its turn");
    r.run();
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Interrupt { .. })), 0, "with no sidecar connected it waits as its row");
    r.rt.silent(&w, 1, false);
    r.run();
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Interrupt { .. })), 1);
}

#[test]
fn at_the_daemon_s_start_an_agent_with_no_sidecar_is_stopped_and_one_not_heard_from_is_lost() {
    let r = Rig::new();
    let c = r.crew("one");
    let w = r.worker(&c, "w");
    r.rt.die(&w, 1);
    r.rt.silent(&c.lead, 1, true);
    r.restart();
    r.run();
    assert_eq!(r.row(&w).state, AgentState::Stopped);
    assert_eq!(r.row(&c.lead).state, AgentState::Lost);
    assert!(r.d.borrow().deadlines.contains(&c.lead));
    // Not known leaves it as it is; its hello says what is so.
    assert!(r.deadline(&c.lead), "its deadline was set");
    r.run();
    assert_eq!(r.row(&c.lead).state, AgentState::Lost);
    r.rt.silent(&c.lead, 1, false);
    r.run();
    assert_eq!(r.row(&c.lead).state, AgentState::Idle);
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
    r.ag().dispatch_sweep(&action, &[p1, p2, p3]).unwrap();
    let swept = r.rt.take_swept();
    assert_eq!(swept.len(), 1);
    assert_eq!(swept[0].outcome.iter().map(|(_, o)| *o).collect::<Vec<_>>(), vec![ProcessOutcome::Ended, ProcessOutcome::Unverifiable, ProcessOutcome::Unverifiable]);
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
    let first = r.ag().remind(at(5)).unwrap();
    assert!(first.sent.iter().all(|s| s.agent != w));
    assert!(first.next.is_some_and(|n| n <= at(10)));
    let sent = r.ag().remind(at(11)).unwrap().sent;
    assert!(sent.contains(&Sent { subject: t.to_string(), agent: w.clone(), kind: "task", stage: 1 }));
    assert!(sent.contains(&Sent { subject: c.lead.to_string(), agent: c.lead.clone(), kind: "lead", stage: 1 }));
    assert!(r.ag().remind(at(12)).unwrap().sent.iter().all(|s| s.agent != w), "once per idle period");
    let sent = r.ag().remind(at(31)).unwrap().sent;
    assert!(sent.contains(&Sent { subject: t.to_string(), agent: w.clone(), kind: "task", stage: 2 }));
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
    assert!(r.ag().remind(later).unwrap().sent.iter().all(|s| s.agent != w));
    r.w.n.flag(&format!("waits:{w}"), false);
    assert!(r.ag().remind(later).unwrap().sent.contains(&Sent { subject: w.to_string(), agent: w.clone(), kind: "free", stage: 1 }));
    let to_lead: Vec<Message> = r.messages(&channel(&c.intent)).into_iter().filter(|m| m.text.contains("idle agents hold memory")).collect();
    assert_eq!(to_lead.len(), 1);
    assert_eq!(to_lead[0].recipient, Some(workriver_chat::Recipient::Teamlead));
}

#[test]
fn reminders_name_each_doing_task_and_leave_a_worker_holding_a_todo_alone() {
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    let later = SystemTime::now() + Duration::from_secs(11 * 60);
    assert!(r.ag().remind(later).unwrap().sent.iter().all(|s| s.agent != w), "a todo assigned: no reminder");
    let t2 = r.task(&c);
    r.work().assign(&c.tl, &t2, &w).unwrap();
    r.work().start_task(&r.caller(&w), &t).unwrap();
    r.work().start_task(&r.caller(&w), &t2).unwrap();
    let at = r.row(&w).state_since + Duration::from_secs(11 * 60);
    let mine: Vec<String> = r.ag().remind(at).unwrap().sent.into_iter().filter(|s| s.agent == w).map(|s| s.subject).collect();
    assert_eq!(mine.len(), 2);
    assert!(mine.contains(&t.to_string()) && mine.contains(&t2.to_string()));
    // A close accepted for it: no reminder.
    let x = r.worker(&c, "x");
    r.rt.silent(&x, 1, true);
    r.ag().close(&c.tl, &x, 1).unwrap();
    let at = r.row(&x).state_since + Duration::from_secs(11 * 60);
    assert!(r.ag().remind(at).unwrap().sent.iter().all(|s| s.agent != x));
}

// --- R12, T16, T17 ---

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
    not_allowed(r.ag().close(&r.caller(&w2), &w, 1));
    not_allowed(r.ag().close(&other.tl, &w, 1));
    not_allowed(r.ag().close(&r.w.user, &w, 1));
    not_allowed(r.ag().close(&c.tl, &c.lead, 1));
    not_allowed(r.ag().resume(&r.w.mc, &w));
    not_allowed(r.ag().resume(&other.tl, &w));
    invalid(r.ag().resume(&c.tl, &w), "not stopped");
    r.rt.die(&w, 1);
    r.run();
    r.ag().close(&c.tl, &w, 1).unwrap();
    invalid(r.ag().resume(&c.tl, &w), "closed");
    r.run();
    r.rt.die(&w2, 1);
    r.run();
    r.ag().close(&c.tl, &w2, 1).unwrap();
    r.run();
    r.work().finish_team(&c.tl, &c.intent, "done").unwrap();
    invalid(r.ag().resume(&c.tl, &w2), "not working");
    assert_eq!(r.spawns_of(&w), 1);
}

#[test]
fn an_agent_stopped_recovered_or_closed_is_told_to_whom_decides() {
    let r = Rig::new();
    let c = r.crew("one");
    r.rt.die(&c.lead, 1);
    r.run();
    assert_eq!(r.recover(), vec![c.lead.clone()]);
    let to_manager: Vec<String> = r.messages(&channel(&c.intent)).into_iter().filter(|m| m.recipient == Some(workriver_chat::Recipient::Manager) && m.record.as_ref().is_some_and(|x| x.kind == "agent")).map(|m| m.text).collect();
    assert_eq!(to_manager.len(), 2, "{to_manager:?}");
    assert!(to_manager[0].contains("stopped") && to_manager[1].contains("started again"));
}

#[test]
fn a_new_generation_reports_only_what_its_own_harness_said() {
    let r = Rig::new();
    let c = r.crew("one");
    r.rt.reports("opus", "opus-1");
    let w = r.worker(&c, "w");
    assert_eq!(r.row(&w).runs_model.as_deref(), Some("opus-1"));
    r.rt.die(&w, 1);
    r.run();
    r.ag().resume(&c.tl, &w).unwrap();
    let row = r.row(&w);
    assert_eq!((row.runs_model, row.runs_version, row.session.is_some()), (None, None, true));
    r.rt.reports("opus", "opus-2");
    r.run();
    assert_eq!(r.row(&w).runs_model.as_deref(), Some("opus-2"));
    assert_eq!(r.rt.launch(&w, 2).unwrap().resume.as_deref(), Some(format!("session-{w}-1").as_str()));
}

#[test]
fn the_model_is_passed_to_the_harness_as_it_is() {
    let r = Rig::new();
    let c = r.crew("one");
    r.rt.refuse_model(" ", "a blank model is no model");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", Some(" "))).unwrap();
    r.run();
    assert_eq!(r.row(&w).start_error.as_deref(), Some("a blank model is no model"));
}

// --- the fix round after the rebuild's reviews: the stand-in as the sidecar, and the
// rules of the text ---

#[test]
fn a_deduplicating_retry_of_an_earlier_life_waits_while_a_turn_runs_or_a_request_is_open() {
    // runtime.md 12.5: the recovery of a mark from before the sidecar's own start consults the
    // harness's state like any prompt.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    r.rt.dedupes_prompts(true);
    accept(&r, &w);
    r.rt.fail_next(Fault::DieAfterMark);
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 0, "it died before the write");
    assert!(r.rt.revive(&w, 1));
    assert_eq!(r.rt.own_turn(&w, 1), Some(1));
    assert!(r.rt.request(&w, 1, true));
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 0, "kept behind the running turn and its open request");
    assert!(r.rt.holds(&w, 1));
    assert_eq!(r.rt.running(&w, 1), Some(1));
    assert!(r.rt.request(&w, 1, false));
    r.rt.end_turn(&w, 1, Ended::Finished, Posts::Unknown);
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 1);
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Prompt { busy: true, .. })), 0);
    assert_eq!(r.rt.running(&w, 1), Some(2));
    assert_eq!(receipt_of_assigned(&r, &c, &t).progress, Progress::Confirmed);
}

#[test]
fn a_new_connection_acts_on_nothing_published_on_the_old_one() {
    // runtime.md 12.1 item 2: the inbox is the binding's; the new connection's `owed` is the
    // only source of what is asked.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    accept(&r, &w);
    r.changed();
    r.daemon();
    assert!(r.rt.pending(&w, 1).1 > 0, "published, not read yet");
    assert!(r.rt.drop_conn(&w, 1) && r.deliver(&w, 1));
    r.daemon();
    assert_eq!(r.user_close(&w, 1), CloseAccepted::Fenced);
    assert!(r.rt.connect(&w, 1));
    assert!(!r.rt.read(&w, 1), "nothing to read before this connection's own `owed`");
    r.run();
    assert_eq!(r.rt.prompts_of(&w).len(), 0);
    assert_eq!(r.row(&w).state, AgentState::Closed);
    assert_eq!(receipt_of_assigned(&r, &c, &t).reason, Some(Reason::NotIssued));
}

#[test]
fn a_close_reports_what_carried_its_marker_whether_its_sidecar_closed_it_or_it_was_dead() {
    for dead in [false, true] {
        let r = Rig::new();
        let c = r.crew("c");
        let w = r.worker(&c, "w");
        let p = Process { pid: 93, start: "marker-process-93".into(), marker: format!("{w}/1") };
        r.rt.leave(p.clone(), true);
        if dead {
            r.rt.die(&w, 1);
            r.run();
            assert_eq!(r.row(&w).state, AgentState::Stopped);
        }
        assert_eq!(r.user_close(&w, 1), CloseAccepted::Fenced);
        r.run();
        assert!(r.close_outcome(&w, 1).unwrap().contains("marker-process-93"), "dead: {dead}");
        assert_eq!(r.rt.count(|e| matches!(e, Effect::Signal { process } if process.pid == 93)), 1);
        // A later sweep finds nothing left to signal.
        r.ag().dispatch_sweep(&ActionId::order("later"), &[p]).unwrap();
        assert_eq!(r.rt.count(|e| matches!(e, Effect::Signal { process } if process.pid == 93)), 1);
    }
    // A close recorded before its sidecar died keeps what it ended.
    let r = Rig::new();
    let c = r.crew("c");
    let w = r.worker(&c, "w");
    r.user_close(&w, 1);
    r.rt.fail_next(Fault::DieAfterOutcome);
    r.run();
    assert_eq!(r.closes_of(&w), 1);
    assert!(r.row(&w).accounted());
    let report: serde_json::Value = serde_json::from_str(&r.close_outcome(&w, 1).unwrap()).unwrap();
    assert_eq!(report["ended"].as_array().unwrap().len(), 1, "the harness it ended: {report}");
}

#[test]
fn an_answer_settles_only_the_request_it_names_and_meets_each_fault() {
    let answer = |request: &str| Request { action: ActionId::order("reply"), generation: 1, what: Asked::Answer { request: request.into(), answer: "yes".into() } };
    let answers = |r: &Rig, w: &AgentId| r.rt.count(|e| matches!(e, Effect::Answer { agent: x, .. } if x == w));
    let blocked = |r: &Rig| {
        let c = r.crew("c");
        let w = r.worker(&c, "w");
        r.rt.own_turn(&w, 1);
        assert!(r.rt.request(&w, 1, true));
        w
    };
    // An answer naming a request that ended does not settle the one open.
    let r = Rig::new();
    let w = blocked(&r);
    let open = r.rt.open_request_id(&w, 1).unwrap();
    assert!(r.rt.publish(r.bound(&w).unwrap().0, Publish::Owed(vec![answer("an-ended-request")])));
    assert!(r.rt.read(&w, 1));
    assert_eq!(answers(&r, &w), 0);
    assert_eq!(r.rt.open_request_id(&w, 1), Some(open));
    assert_eq!(r.rt.record(&w, 1, &ActionId::order("reply")), Some(Recorded::Done(How::NotWritten(Unwritten::RequestEnded))));
    // The one it names, with each fault after the write.
    for (fault, left) in [(Fault::DieAfterWrite, Recorded::PossiblyIssued), (Fault::DieAfterOutcome, Recorded::Done(How::Done(Done::Answered)))] {
        let r = Rig::new();
        let w = blocked(&r);
        let open = r.rt.open_request_id(&w, 1).unwrap();
        r.rt.fail_next(fault);
        assert!(r.rt.publish(r.bound(&w).unwrap().0, Publish::Owed(vec![answer(&open)])));
        assert!(r.rt.read(&w, 1));
        assert_eq!(answers(&r, &w), 1);
        assert!(!r.rt.alive(&w, 1), "{fault:?}: it died there");
        assert!(!r.rt.open_request(&w, 1));
        assert_eq!(r.rt.record(&w, 1, &ActionId::order("reply")), Some(left));
    }
}

#[test]
fn a_stop_written_before_its_sidecar_died_is_recovered_as_having_stopped_its_turn() {
    // inputs.md 1.4: the sole stop issued for that exact turn, whose end names it.
    let r = Rig::new();
    let c = r.crew("s");
    let w = r.worker(&c, "w");
    r.rt.own_turn(&w, 1);
    r.run();
    let Stopping::Accepted(action) = r.ag().stop_turn(&c.tl, &w, 1, 1).unwrap() else { panic!() };
    r.rt.fail_next(Fault::DieAfterWrite);
    r.run();
    assert!(r.rt.revive(&w, 1));
    r.run();
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Interrupt { action: a, .. } if a == &action)), 1);
    let orders = r.w.n.orders();
    let row = orders.iter().find(|(a, ..)| a == &action).unwrap();
    assert_eq!(row.2.as_deref(), Some("Done(Interrupted { turn: 1 })"));
}

#[test]
fn a_child_s_exit_before_its_harness_was_up_fails_the_launch_once_the_generation_is_dead() {
    // runtime.md 12.1 item 5 and X11: the exit is kept while the generation is not known
    // dead, and the launch fails with it then; nothing is launched again.
    let r = Rig::new();
    let c = r.crew("c");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.changed();
    r.daemon();
    assert!(r.rt.connect(&w, 1) && r.deliver(&w, 1));
    r.daemon();
    assert!(r.rt.work(&w, 1), "its harness starts");
    assert!(r.rt.die_alone(&w, 1));
    r.settle(false);
    assert_eq!(r.row(&w).state, AgentState::Starting, "not known: its harness lives");
    assert!(r.rt.die(&w, 1));
    assert!(r.deadline(&w), "its deadline was set");
    r.settle(true);
    let row = r.row(&w);
    assert_eq!((row.state, row.generation, r.spawns_of(&w)), (AgentState::Stopped, 1, 1));
    assert_eq!(row.start_error.as_deref(), Some("the sidecar died"));
}

#[test]
fn a_prompt_written_before_its_recipient_s_scope_narrowed_is_settled_by_its_sidecar() {
    // chat.md 3.2 and 5: the scope is asked once, at acceptance; publication never asks it
    // again, so a prompt already written is never ended `not_issued` by a later change.
    for issued in [false, true] {
        let r = Rig::new();
        let (c, w, t) = assigned(&r);
        if issued {
            accept(&r, &w);
            r.changed();
            r.settle(false);
            assert_eq!(r.rt.prompts_of(&w).len(), 1, "written, its confirmation still to come");
        }
        let task = r.work().add_task(&c.tl, &c.intent, &NewTask { blind: true, reviews: Some(t.clone()), ..new_task(Kind::Review, "blind") }).unwrap();
        r.work().assign(&c.tl, &task, &w).unwrap();
        if issued {
            r.run();
            assert_eq!(r.rt.prompts_of(&w).len(), 1);
            assert_eq!(receipt_of_assigned(&r, &c, &t).progress, Progress::Confirmed);
        } else {
            r.ag().hand_over().map(done).unwrap();
            assert_eq!(receipt_of_assigned(&r, &c, &t).reason, Some(Reason::NotVisible), "asked at acceptance");
            assert!(r.rt.prompts_of(&w).is_empty());
        }
    }
}

#[test]
fn a_close_while_starting_is_accepted_and_carried_out_first_with_nothing_written() {
    // The user's decision 86: a close of a row `starting` is accepted, the teamlead's and the
    // user's alike, and waits for the sidecar: first in its `owed`, it starts no harness.
    let r = Rig::new();
    let c = r.crew("c");
    let starts = |w: &AgentId| r.rt.count(|e| matches!(e, Effect::Start { agent: x, .. } if x == w));
    // Spawned, its sidecar not heard from yet: the teamlead's close.
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.changed();
    r.daemon();
    assert_eq!((r.spawns_of(&w), r.row(&w).state), (1, AgentState::Starting));
    assert_eq!(r.ag().close(&c.tl, &w, 1).unwrap(), CloseAccepted::Fenced);
    r.run();
    let row = r.row(&w);
    assert_eq!((row.state, row.accounted(), starts(&w), r.rt.prompts_of(&w).len()), (AgentState::Closed, true, 0, 0));
    // Claimed and not spawned yet: the user's close; it is never spawned.
    let w2 = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w2", "claude", None)).unwrap();
    assert_eq!(r.user_close(&w2, 1), CloseAccepted::Fenced);
    r.run();
    assert_eq!((r.row(&w2).state, r.row(&w2).accounted(), r.spawns_of(&w2)), (AgentState::Closed, true, 0));
    // A sidecar that never says `hello`: the close stays owed, and is accounted for when its
    // launch fails and the generation is known dead.
    let w3 = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w3", "claude", None)).unwrap();
    r.changed();
    r.daemon();
    r.rt.silent(&w3, 1, true);
    assert_eq!(r.user_close(&w3, 1), CloseAccepted::Fenced);
    r.run();
    assert!(r.row(&w3).close_owed(), "owed while it is not known dead");
    assert!(r.rt.die(&w3, 1));
    r.run();
    let row = r.row(&w3);
    assert_eq!((row.state, row.accounted(), starts(&w3)), (AgentState::Closed, true, 0));
}

#[test]
fn a_receipt_in_progress_of_an_agent_whose_close_is_accounted_for_is_settled_after_a_restart() {
    // runtime.md 12.1 item 4: the pass also takes agents with a receipt in progress, even
    // after their close was accounted for. The daemon stops between accounting for a dead
    // worker's close and settling its accepted delivery.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    accept(&r, &w);
    assert_eq!(r.user_close(&w, 1), CloseAccepted::Fenced);
    r.rt.die(&w, 1);
    let raw = r.w.n.raw();
    raw.execute_batch("CREATE TRIGGER stop_here BEFORE UPDATE ON chat_delivery BEGIN SELECT RAISE(ABORT, 'the daemon stops here'); END;").unwrap();
    r.run();
    assert!(r.row(&w).accounted(), "the close is accounted for");
    assert_eq!(receipt_of_assigned(&r, &c, &t).progress, Progress::Accepted, "its receipt is not settled");
    raw.execute_batch("DROP TRIGGER stop_here;").unwrap();
    r.restart();
    r.run();
    assert_eq!(receipt_of_assigned(&r, &c, &t).reason, Some(Reason::NotIssued));
}

#[test]
fn what_a_dead_generation_left_is_settled_while_the_next_one_is_bound() {
    // A delivery published to generation 1 and never read: its harness dies; the pass
    // recovers the teamlead as generation 2, which binds before generation 1's connection
    // end arrives (that end then changes nothing). Generation 1's receipt is still settled
    // from its file, by a pass, while generation 2 is bound.
    let r = Rig::new();
    let c = r.crew("c");
    user_post(&r, &c.intent, workriver_chat::Recipient::Teamlead);
    r.changed();
    r.daemon();
    let receipt = || r.messages(&channel(&c.intent)).into_iter().find(|m| m.recipient == Some(workriver_chat::Recipient::Teamlead)).and_then(|m| m.receipt).unwrap();
    assert_eq!(receipt().progress, Progress::Accepted, "published, not read");
    assert!(r.rt.harness_dies(&c.lead, 1));
    // Its notices, up to `stopped`; its connection's end and its exit wait (the last two).
    while r.rt.pending(&c.lead, 1).0 > 2 {
        assert!(r.deliver(&c.lead, 1));
    }
    r.daemon();
    assert_eq!(r.row(&c.lead).state, AgentState::Stopped);
    // The pass recovers it; generation 2 says hello and is bound.
    r.changed();
    r.daemon();
    assert_eq!(r.row(&c.lead).generation, 2);
    while r.step(&c.lead, 2) {
        r.daemon();
    }
    assert_eq!(r.bound(&c.lead).map(|(_, g)| g), Some(2));
    // Generation 1's end arrives late, and a commit's pass follows.
    while r.deliver(&c.lead, 1) {}
    r.run();
    assert_eq!(receipt().reason, Some(Reason::NotIssued));
}

#[test]
fn hand_over_passes_that_overlap_accept_inputs_in_ord() {
    // One pass reads A1, B2, A3; another takes up A1 (voided) before the first goes on. The
    // first must not accept A3 in A1's place before B2.
    let r = Rig::new();
    let c = r.crew("o");
    let a = r.worker(&c, "a");
    let b = r.worker(&c, "b");
    use workriver_chat::Recipient::Agent as ToAgent;
    for id in [&a, &b, &a] {
        user_post(&r, &c.intent, ToAgent(id.clone()));
    }
    let first = r.messages(&channel(&c.intent)).into_iter().find(|m| m.recipient == Some(ToAgent(a.clone()))).unwrap().id;
    let n = &r.w.n;
    n.b.write(&Side::Project, |u| {
        let v = Sqlite::view(u);
        let scope = workriver::access::chat::scope(n.b, v, &r.w.user.principal(v)?)?;
        Ok::<_, Error>(n.chat.request_void(u, &scope, first.clone())?)
    })
    .unwrap();
    let read = n.b.read(|v| r.ag().waiting_inputs(v)).unwrap();
    assert_eq!(read.iter().map(|w| w.agent.clone()).collect::<Vec<_>>(), [a.clone(), b.clone(), a.clone()]);
    let other = done(r.ag().hand_inputs(&read[..1]));
    assert_eq!(other, [(a.clone(), Handed::Refused)]);
    let accepted: Vec<AgentId> = done(r.ag().hand_inputs(&read)).into_iter().filter(|(_, h)| matches!(h, Handed::Accepted(_))).map(|(id, _)| id).collect();
    assert_eq!(accepted, [b, a]);
}

#[test]
fn a_failed_unit_ends_the_binding_and_the_task_observes_again() {
    // runtime.md 12.3: a failed unit ends the binding; the task's loop observes again at its
    // deadline after any failure (daemon.rs), so nothing is left with no event to wake it.
    let r = Rig::new();
    let (c, w, t) = assigned(&r);
    accept(&r, &w);
    assert!(r.rt.drop_conn(&w, 1) && r.deliver(&w, 1));
    r.daemon();
    assert!(r.rt.connect(&w, 1) && r.deliver(&w, 1));
    let raw = r.w.n.raw();
    raw.execute_batch("ALTER TABLE chat_delivery RENAME TO hidden_delivery;").unwrap();
    assert!(r.handle().unwrap().deadlines.contains(&w), "the first `owed` cannot be read: its deadline is set");
    raw.execute_batch("ALTER TABLE hidden_delivery RENAME TO chat_delivery;").unwrap();
    assert_eq!(r.bound(&w), None, "the binding is ended");
    assert_eq!(r.rt.conn(&w, 1), None, "and its connection hung up");
    r.settle(true);
    assert_eq!(r.rt.prompts_of(&w).len(), 1, "its next `hello` gets the `owed` again");
    assert_eq!(receipt_of_assigned(&r, &c, &t).progress, Progress::Confirmed);

    // A notice that cannot be applied, from a sidecar that then falls silent and dies: the
    // deadline the loop keeps after the failure finds it dead.
    let r = Rig::new();
    let (_c, w, _) = assigned(&r);
    accept(&r, &w);
    r.changed();
    r.settle(false);
    assert!(r.rt.confirm(&w, 1));
    let raw = r.w.n.raw();
    raw.execute_batch("CREATE TRIGGER miss BEFORE UPDATE ON chat_delivery BEGIN SELECT RAISE(ABORT, 'fault'); END;").unwrap();
    while r.deliver(&w, 1) {
        if r.handle().is_some_and(|h| h.deadlines.contains(&w)) {
            break;
        }
    }
    raw.execute_batch("DROP TRIGGER miss;").unwrap();
    assert_eq!(r.bound(&w), None);
    r.rt.silent(&w, 1, true);
    assert!(r.rt.die(&w, 1));
    while r.deliver(&w, 1) {}
    r.daemon();
    assert!(r.deadline(&w), "its deadline was set");
    r.daemon();
    assert_eq!(r.row(&w).state, AgentState::Stopped);
}

// --- the real thread and queue (runtime.md 12.8, README 9.1) ---

/// The real daemon: its thread, its one queue and its consumer, over a rig whose sidecars
/// this thread steps; what they send is told to the daemon as the entry would.
struct Real {
    r: &'static Rig,
    d: std::sync::Arc<agents::Daemon>,
}

impl Real {
    /// A rig's machine handed to a real daemon: the rig's own queue and consumer are gone, as
    /// at a restart, and the sidecars connect to the daemon. The owners' commit notices put
    /// "rows changed" in its queue, wired as `node` wires them.
    fn new(timings: Timings) -> Real {
        let r: &'static Rig = Box::leak(Box::new(Rig::new()));
        r.rt.daemon_gone();
        let ag: Agents<'static, Sqlite> = Agents { b: r.w.n.b, here: &r.w.here, data: r.w.n.dir.path(), runtime: r.rt, chat: r.w.n.chat, others: r.w.n.stand };
        let l = Real { r, d: std::sync::Arc::new(agents::Daemon::start_with(ag, timings)) };
        // The owners' notices after a commit, as `node` connects them.
        let d = l.d.clone();
        agents::wake_on_commits(r.w.n.b, std::sync::Arc::new(move || d.changed()));
        l.until("the daemon begins", || l.d.begun() == 1);
        l
    }

    /// One step of every sidecar that can take one; what it sent goes to the daemon.
    fn pump(&self) -> bool {
        let r = self.r;
        let mut any = false;
        for (a, g) in r.rt.sidecars() {
            any |= r.rt.connect(&a, g) || r.rt.read(&a, g) || r.rt.work(&a, g) || r.rt.confirm(&a, g);
            while let Some(out) = r.rt.send(&a, g) {
                any = true;
                let e = match out {
                    Out::Hello { conn, token, hello } => r.frame(&token, conn, Frame::Hello(hello)),
                    Out::Notice { conn, token, notice } => r.frame(&token, conn, Frame::Notice(notice)),
                    Out::Hangup { conn } => Some(Event::Disconnected { conn }),
                    Out::Exit { agent: who, generation, child, error } => Some(Event::ChildExited { agent: who, child, generation, error }),
                };
                let Some(mut e) = e else { continue };
                // The reader waits while its connection's share is full.
                while let Err(back) = self.d.try_tell(e) {
                    e = back;
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
        }
        for s in r.rt.take_swept() {
            any = true;
            self.d.put(Event::Swept(s));
        }
        any
    }

    /// Both sides run until `done` holds; it fails the test after a while.
    fn until(&self, what: &str, done: impl Fn() -> bool) {
        for _ in 0..3000 {
            self.pump();
            if done() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("never: {what}");
    }

    /// Both sides run until nothing moves for a while.
    fn quiet(&self) {
        let seen = || (self.r.rt.effects().len(), self.r.rt.published(), self.r.agents().into_iter().map(|a| self.r.row(&a)).collect::<Vec<_>>(), self.d.passes());
        let mut last = seen();
        let mut same = 0;
        for _ in 0..3000 {
            let moved = self.pump();
            std::thread::sleep(Duration::from_millis(3));
            let now = seen();
            if !moved && now == last {
                same += 1;
                if same >= 10 {
                    return;
                }
            } else {
                same = 0;
                last = now;
            }
        }
        panic!("the two sides never became quiet");
    }
}

#[test]
fn the_real_daemon_spawns_a_generation_once_whatever_its_first_events_and_names_none() {
    let l = Real::new(Timings::default());
    l.quiet();
    let c = l.r.crew_live(&l, "one");
    for round in 0..5 {
        let w = l.r.ag().start_worker(&c.tl, &c.intent, &new_worker(&format!("w{round}"), "claude", None)).unwrap();
        // Three first events for the new agent, told at once from three threads, none naming
        // the claim but the deadline (a commit's notice names no agent).
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
        let threads: Vec<_> = (0..3)
            .map(|k| {
                let (d, b, w) = (l.d.clone(), barrier.clone(), w.clone());
                std::thread::spawn(move || {
                    b.wait();
                    if k == 2 { d.put(Event::Deadline { agent: w }) } else { d.changed() }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        l.until("the worker is up", || l.r.row(&w).state == AgentState::Idle);
        l.quiet();
        assert_eq!(l.r.spawns_of(&w), 1, "round {round}");
    }
}

#[test]
fn the_store_s_notices_coalesce_while_one_waits_and_a_commit_during_a_pass_gives_another() {
    let l = Real::new(Timings::default());
    l.quiet();
    let before = l.d.passes();
    // A claim; its commit's notice starts a pass, which the stand-in holds in the spawn.
    l.r.rt.hold_spawns(true);
    let c = l.r.crew_claim();
    l.until("the pass waits in the spawn", || l.r.rt.spawns_waiting() == 1);
    // Five commits while it waits: one "rows changed" waits for them all.
    for _ in 0..5 {
        agents::record_harnesses(l.r.w.n.b, &l.r.w.n.me, &[det("claude"), det("codex")]).unwrap();
    }
    assert_eq!(l.d.passes(), before, "the pass is still under way");
    l.r.rt.hold_spawns(false);
    l.until("the teamlead is up", || l.r.row(&c).state == AgentState::Idle);
    l.quiet();
    let passes = l.d.passes() - before;
    // The held pass, and one for the five commits during it; then the sidecar's own notices
    // (its launch completing) commit, and each pass that commits may give one more.
    assert!(passes >= 2, "{passes} passes");
    assert!(passes <= 6, "the five commits during the pass gave one pass, not five: {passes}");
}

#[test]
fn a_full_share_of_one_connection_leaves_room_for_another_s_frames() {
    let l = Real::new(Timings::default());
    l.quiet();
    // The consumer is held in a pass, so nothing is taken from the queue.
    l.r.rt.hold_spawns(true);
    let _c = l.r.crew_claim();
    l.d.changed();
    l.until("the pass waits in the spawn", || l.r.rt.spawns_waiting() == 1);
    let notice = |conn: u64| Event::Notice { conn: Conn(conn), notice: Notice::Busy { action: ActionId::order("x") } };
    for _ in 0..SHARE {
        assert!(l.d.try_tell(notice(900_001)).is_ok());
    }
    assert!(l.d.try_tell(notice(900_001)).is_err(), "its share is full: its reader waits");
    assert!(l.d.try_tell(notice(900_002)).is_ok(), "another connection still enqueues");
    l.r.rt.hold_spawns(false);
    l.quiet();
}

#[test]
fn a_timer_puts_its_deadline_in_the_queue_and_the_consumer_observes_again() {
    let l = Real::new(Timings { observe_again: Duration::from_millis(50), ..Timings::default() });
    l.quiet();
    let m = l.r.w.manager.id.clone();
    assert_eq!(l.r.row(&m).state, AgentState::Idle);
    // Its connection drops while its sidecar lives, silent: not known, so lost, and a deadline.
    l.r.rt.silent(&m, 1, true);
    l.r.rt.drop_conn(&m, 1);
    l.until("the manager is lost", || l.r.row(&m).state == AgentState::Lost);
    // It dies meanwhile, quietly: only the deadline can find it dead.
    assert!(l.r.rt.die(&m, 1));
    while l.r.rt.send(&m, 1).is_some() {}
    l.until("the deadline found it dead", || l.r.row(&m).state != AgentState::Lost);
    assert!(matches!(l.r.row(&m).state, AgentState::Stopped | AgentState::Starting), "{:?}", l.r.row(&m).state);
}

#[test]
fn a_panic_in_a_unit_or_in_publish_begins_the_consumer_again_and_the_store_still_writes() {
    let l = Real::new(Timings { begin_again: Duration::from_millis(10), ..Timings::default() });
    l.quiet();
    let c = l.r.crew_live(&l, "one");
    let w = l.r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    l.d.changed();
    l.until("the worker is up", || l.r.row(&w).state == AgentState::Idle);
    l.quiet();
    // In a unit: X8's accepting unit asks `Others::current`, which panics once.
    l.r.w.n.stand.panic_once.store(true, std::sync::atomic::Ordering::SeqCst);
    user_post(l.r, &c.intent, workriver_chat::Recipient::Agent(w.clone()));
    l.until("the consumer begins again", || l.d.begun() == 2);
    l.until("the message is written", || l.r.rt.prompts_of(&w).len() == 1);
    l.quiet();
    assert_eq!(l.r.row(&w).state, AgentState::Working);
    // In publish: the next `owed`, at the worker's next hello.
    l.r.rt.panic_next_publish();
    l.r.rt.drop_conn(&w, 1);
    l.until("the consumer begins again", || l.d.begun() == 3);
    l.quiet();
    assert!(l.r.bound_live(&w), "its sidecar says hello again and is bound");
    // The store still writes, and the consumer still spawns.
    let w2 = l.r.ag().start_worker(&c.tl, &c.intent, &new_worker("w2", "claude", None)).unwrap();
    l.d.changed();
    l.until("the second worker is up", || l.r.row(&w2).state == AgentState::Idle);
    assert_eq!(l.r.spawns_of(&w2), 1);
}

// --- helpers ---

/// A message by the user to `to` in the intent's channel, written in P with its `ord`.
fn user_post(r: &Rig, intent: &IntentId, to: workriver_chat::Recipient) {
    use workriver::access::chat::{self as ac, PlaceFacts};
    use workriver::inputs::Counter;
    let n = &r.w.n;
    let place = channel(intent);
    n.b.write(&Side::Project, |u| {
        let view = Sqlite::view(u);
        let by = ac::scope(n.b, view, &r.w.user.principal(view)?)?;
        let team = work::team_of(n.b, view, intent)?;
        let named = match &to {
            workriver_chat::Recipient::Agent(id) => agents::agent(n.b, view, id)?.map(|a| agents::reference(&a)),
            _ => None,
        };
        let mut routing = ac::routing(&by, &place, Some(&to), &PlaceFacts { team }, named.as_ref())?;
        routing.ord = Some(n.stand.next_ord(u)?);
        n.chat.post(u, &by, place.clone(), "from the user", routing, workriver_chat::AuthorTurn(None), None)?;
        Ok::<_, Error>(())
    })
    .unwrap();
}

// --- the fix round after the review of the one-consumer rebuild: its probes, each the
// smallest history of one finding ---

#[test]
fn a_child_s_exit_whose_launch_failure_could_not_be_written_fails_the_launch_at_its_deadline() {
    let r = Rig::new();
    let c = r.crew("early death");
    let w = r.ag().start_worker(&c.tl, &c.intent, &new_worker("w", "claude", None)).unwrap();
    r.changed(); r.daemon();
    assert!(r.rt.exit_early(&w, 1));
    assert!(r.deliver(&w, 1));
    let raw = r.w.n.raw();
    raw.execute_batch("CREATE TRIGGER review_fail BEFORE UPDATE ON agent WHEN new.state='stopped' BEGIN SELECT RAISE(ABORT,'transient write fault'); END;").unwrap();
    let h = r.handle().unwrap();
    assert!(h.deadlines.contains(&w) && !h.failures.is_empty(), "{h:?}");
    raw.execute_batch("DROP TRIGGER review_fail;").unwrap();
    assert!(r.deadline(&w)); r.daemon(); r.run();
    for _ in 0..2 { if !r.deadline(&w) { break } r.daemon(); r.run(); }
    assert_eq!((r.row(&w).state, r.row(&w).start_error.as_deref()), (AgentState::Stopped, Some("the sidecar exited before its harness came up")));
}

#[test]
fn a_close_read_at_reconnect_keeps_the_interrupt_an_earlier_life_wrote() {
    let r = Rig::new();
    let c = r.crew("stop"); let w = r.worker(&c, "w");
    r.rt.own_turn(&w, 1); r.run();
    let Stopping::Accepted(action) = r.ag().stop_turn(&c.tl, &w, 1, 1).unwrap() else { panic!() };
    r.rt.fail_next(Fault::DieAfterWrite);
    r.run();
    assert_eq!(r.rt.count(|e| matches!(e, Effect::Interrupt{action:a, ..} if a == &action)), 1);
    assert_eq!(r.user_close(&w, 1), CloseAccepted::Fenced);
    assert!(r.rt.revive(&w, 1)); r.run();
    assert_eq!(r.row(&w).state, AgentState::Closed);
    let orders=r.w.n.orders();
    assert_eq!(orders.iter().find(|(a,..)| a==&action).unwrap().2.as_deref(), Some("Done(Interrupted { turn: 1 })"));
}

#[test]
fn a_dead_generation_s_close_names_each_process_once() {
    let r = Rig::new(); let c=r.crew("close"); let w=r.worker(&c,"w");
    let p=Process{pid:93,start:"leftover".into(), marker:format!("{w}/1")};
    r.rt.leave(p, false); r.user_close(&w,1);
    r.rt.fail_next(Fault::DieAfterOutcome); r.run();
    let v: serde_json::Value=serde_json::from_str(&r.close_outcome(&w,1).unwrap()).unwrap();
    assert_eq!(v["unverifiable"].as_array().unwrap().len(), 1, "{v}");
}

#[test]
fn an_agent_that_becomes_idle_between_pages_gets_its_oldest_input_first() {
    use workriver_chat::Recipient::Agent as ToAgent;
    let r = Rig::new(); let c=r.crew("order");
    let a=r.worker(&c,"older"); let b=r.worker(&c,"later");
    r.rt.own_turn(&a,1); r.run(); assert_eq!(r.row(&a).state,AgentState::Working);
    for _ in 0..agents::MOST_PER_PAGE {user_post(&r,&c.intent,ToAgent(a.clone()));}
    user_post(&r,&c.intent,ToAgent(b.clone()));
    let inputs=r.w.n.b.read(|v| r.ag().waiting_inputs(v)).unwrap();
    let (first_a,only_b)=(inputs[0].key.clone(),inputs.last().unwrap().key.clone());
    r.rt.end_turn(&a,1,Ended::Finished,Posts::Unknown).unwrap();
    r.changed(); while r.deliver(&a,1) {}
    let h=r.handle().unwrap(); assert!(h.walk_on && h.accepted.is_empty(),"{h:?}");
    let mut accepted=Vec::new();
    while let Some(h)=r.handle(){accepted.extend(h.accepted);}
    assert_eq!(r.row(&a).state,AgentState::Idle);
    // Each recipient's first acceptance is its oldest waiting input (chat.md 3, hand-over per
    // agent). Across the two agents the walk passed over the older one while it was busy:
    // the text revisits it in the walk's next round, not on its becoming idle.
    let of=|w:&AgentId| accepted.iter().find(|(x,_)| x==w).map(|(_,k)| k.clone());
    assert_eq!((of(&a),of(&b)),(Some(first_a),Some(only_b)),"{accepted:?}");
}

#[test]
fn a_chat_only_commit_wakes_the_real_consumer() {
    let l=Real::new(Timings::default()); l.quiet();
    let c=l.r.crew_live(&l,"chat"); l.quiet();
    let before=l.d.passes();
    user_post(l.r, &c.intent, workriver_chat::Recipient::Teamlead);
    l.quiet();
    assert!(l.d.passes()>before, "no pass after a chat-only commit");
    assert_eq!(l.r.rt.prompts_of(&c.lead).len(),1);
}

#[test]
fn a_recipient_busy_while_a_page_passed_gets_its_oldest_input_first() {
    use workriver_chat::Recipient::Agent as ToAgent;
    let r=Rig::new(); let c=r.crew("order"); let a=r.worker(&c,"w");
    r.rt.own_turn(&a,1); r.run();
    for _ in 0..=agents::MOST_PER_PAGE {user_post(&r,&c.intent,ToAgent(a.clone()));}
    let inputs=r.w.n.b.read(|v| r.ag().waiting_inputs(v)).unwrap();
    assert_eq!(inputs.len(),201);
    r.rt.end_turn(&a,1,Ended::Finished,Posts::Unknown).unwrap();
    r.changed(); while r.deliver(&a,1) {}
    let h=r.handle().unwrap(); assert!(h.walk_on && h.accepted.is_empty());
    let mut accepted=Vec::new();
    while let Some(h)=r.handle(){accepted.extend(h.accepted.into_iter().map(|(_,key)|key));}
    assert_eq!(accepted.len(),1);
    let index=inputs.iter().position(|w|w.key==accepted[0]).unwrap()+1;
    assert_eq!(index,1,"index of first message accepted");
}

#[test]
fn a_damaged_row_of_a_closed_agent_stops_no_pass_for_the_others() {
    let r=Rig::new(); let c=r.crew("history"); let old=r.worker(&c,"old");
    r.user_close(&old,1); r.run(); assert!(r.row(&old).accounted());
    r.w.n.raw().execute("UPDATE agent SET state_since='malformed' WHERE id=?1",[old.as_str()]).unwrap();
    let w=r.ag().start_worker(&c.tl,&c.intent,&new_worker("healthy","claude",None)).unwrap();
    r.changed(); let h=r.handle().unwrap();
    assert_eq!(r.spawns_of(&w),1,"unrelated closed row blocked pass: {h:?}");
}

#[test]
fn a_missing_harness_whose_failure_could_not_be_written_fails_the_launch_at_its_deadline() {
    let r=Rig::new(); let c=r.crew("missing"); r.rt.missing("codex");
    let w=r.ag().start_worker(&c.tl,&c.intent,&new_worker("w","codex",None)).unwrap();
    let raw=r.w.n.raw();
    raw.execute_batch("CREATE TRIGGER review_fail BEFORE UPDATE ON agent WHEN new.state='stopped' BEGIN SELECT RAISE(ABORT,'temporary'); END;").unwrap();
    r.changed(); let h=r.handle().unwrap(); assert!(h.deadlines.contains(&w),"{h:?}");
    raw.execute_batch("DROP TRIGGER review_fail;").unwrap();
    assert!(r.deadline(&w)); r.daemon(); r.run();
    for _ in 0..2 { if !r.deadline(&w) { break } r.daemon(); r.run(); }
    assert_eq!((r.row(&w).state,r.row(&w).start_error.as_deref()),(AgentState::Stopped,Some("the harness is not installed on this machine")));
}

#[test]
fn a_failed_acceptance_is_reported_and_tried_again() {
    let r=Rig::new(); let c=r.crew("x8"); let w=r.worker(&c,"w");
    user_post(&r,&c.intent,workriver_chat::Recipient::Agent(w.clone()));
    let raw=r.w.n.raw();
    raw.execute_batch("CREATE TRIGGER review_fail BEFORE INSERT ON chat_delivery BEGIN SELECT RAISE(ABORT,'temporary receipt failure'); END;").unwrap();
    r.changed(); let h=r.handle().unwrap();
    assert!(h.accepted.is_empty());
    raw.execute_batch("DROP TRIGGER review_fail;").unwrap();
    assert!(h.pass_again || h.walk_on || h.deadlines.contains(&w),"pass did not arrange a retry: {h:?}");
}

#[test]
fn closed_workers_leave_the_consumer_s_memory() {
    let r=Rig::new(); let c=r.crew("memory"); let mut ids=Vec::new();
    for n in 0..12 {
        let w=r.worker(&c,&format!("worker{n}"));
        r.user_close(&w,1); r.run(); assert!(r.row(&w).accounted());
        assert!(r.bound(&w).is_none()); ids.push(w);
    }
    let state=format!("{:?}",r.d.borrow().consumer);
    let kept=ids.iter().filter(|id|state.contains(id.as_str())).count();
    assert_eq!(kept,0,"closed workers left in the consumer after disconnect and exit");
}

#[test]
fn a_sweep_of_a_reused_pid_answers_unverifiable() {
    let r=Rig::new();
    let old=Process{pid:10,start:"old".into(),marker:"worker/1".into()};
    r.rt.leave(Process{start:"new".into(),..old.clone()},true);
    r.ag().dispatch_sweep(&ActionId::order("s"), &[old]).unwrap();
    let swept=r.rt.take_swept();
    assert_eq!(r.rt.count(|e|matches!(e,Effect::Signal{..})),0);
    assert_eq!(swept[0].outcome[0].1,ProcessOutcome::Unverifiable);
}

#[test]
fn a_panic_as_the_consumer_begins_hangs_up_its_connections() {
    let r: &'static Rig = Box::leak(Box::new(Rig::new()));
    let m=r.w.manager.id.clone();
    r.rt.daemon_gone();
    assert!(r.rt.connect(&m, r.row(&m).generation));
    let g=r.row(&m).generation;
    let conn=r.rt.conn(&m,g).unwrap();
    let got=r.rt.send(&m,g).unwrap();
    let Out::Hello{token, hello, ..}=got else {panic!("expected a hello")};
    let event=r.frame(&token,conn,Frame::Hello(hello)).unwrap();
    r.w.n.stand.panic_once.store(true,std::sync::atomic::Ordering::SeqCst);
    let ag=Agents{b:r.w.n.b,here:&r.w.here,data:r.w.n.dir.path(),runtime:r.rt,chat:r.w.n.chat,others:r.w.n.stand};
    let d=agents::Daemon::start_with(ag,Timings{begin_again:Duration::from_millis(50),..Timings::default()});
    assert!(d.try_tell(event).is_ok());
    for _ in 0..500 {
        if d.begun()>0 {break}
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(d.begun(),1);
    assert!(!r.w.n.stand.panic_once.load(std::sync::atomic::Ordering::SeqCst));
    assert!(r.rt.conn(&m,g).is_none(),"pre-panic connection survived the reset");
}

#[test]
fn a_sidecar_that_drops_two_connections_in_a_row_reports_both_ends() {
    // Found by the randomized test once it drove the real queue: the second drop lost the
    // first connection's end, and the daemon kept a binding to a connection that was gone.
    let r = Rig::new();
    let c = r.crew("ends");
    let w = r.worker(&c, "w");
    let first = r.rt.conn(&w, 1).unwrap();
    r.rt.drop_conn(&w, 1);
    assert!(r.rt.connect(&w, 1));
    let second = r.rt.conn(&w, 1).unwrap();
    r.rt.drop_conn(&w, 1);
    let mut ends = Vec::new();
    while let Some(o) = r.rt.send(&w, 1) {
        if let Out::Hangup { conn } = o {
            ends.push(conn);
        }
    }
    assert_eq!(ends, vec![first, second]);
}
