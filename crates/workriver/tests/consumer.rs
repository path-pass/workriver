//! The daemon's consumer over the real delivery module, `agents`' rows and chat, with the
//! real sidecar core over a real file (the fake harness) in each sidecar's place: the frames
//! go both ways as the daemon's queue and its connections would carry them.
//!
//! A table with one case per row of delivery.md 5.1 that a frame drives (frame → entry →
//! row); one test per kind from its post to its end; the daemon's restart and a sidecar's
//! death in the middle; a held frame that waits for a stream; a superseded connection.

mod node;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use node::deliver::{Crew, Keeper, thing};
use serde_json::{Value, json};
use workriver::access::Role;
use workriver::agents::{self, ActionId, AgentObjects, AgentState, Agents, ChildId, Consumer, Conn, Event, Fail, Handled, Launch, Observed, Runtime, SweepTarget, Swept};
use workriver::delivery::{self, Deliveries, Delivery, NewThing, Order, Origin, Reason, Sender, State};
use workriver::ids::{AgentId, MessageId, ThingId};
use workriver_chat::{Recipient, Who};
use workriver_sidecar::core::{Effect, Input};
use workriver_sidecar::file::{Evidence, Notices, Reader};
use workriver_sidecar::protocol::{self as p, Decoded, FromDaemon, ToDaemon};
use workriver_sidecar::testing::Rig;
use workriver_store::Sqlite;
use workriver_unit::{Backend, Side};

// ---- the machine: what the runtime does, as the test holds it ----------------------------

/// What the consumer asked of the runtime, in order: the test carries each out.
#[derive(Debug)]
enum Out {
    Publish(Conn, FromDaemon),
    HangUp(Conn),
    Sweep(ActionId, SweepTarget),
    Spawn(AgentId, u32, ChildId),
}

/// The runtime: it keeps what the consumer asks, and answers from the files and what the
/// test says of the machine.
#[derive(Default)]
struct Machine {
    out: Mutex<Vec<Out>>,
    /// The generations this machine shows dead.
    dead: Mutex<HashSet<(AgentId, u32)>>,
    /// Each generation's file.
    files: Mutex<HashMap<(AgentId, u32), PathBuf>>,
    children: AtomicU64,
}

impl Runtime for Machine {
    fn spawn(&self, launch: &Launch) -> Result<ChildId, Fail> {
        let child = ChildId(self.children.fetch_add(1, Ordering::SeqCst));
        self.out.lock().unwrap().push(Out::Spawn(launch.agent.clone(), launch.generation, child));
        Ok(child)
    }

    fn publish(&self, to: Conn, frame: FromDaemon) -> bool {
        self.out.lock().unwrap().push(Out::Publish(to, frame));
        true
    }

    fn hang_up(&self, conn: Conn) {
        self.out.lock().unwrap().push(Out::HangUp(conn));
    }

    fn hang_up_all(&self) {}

    fn observe(&self, agent: &AgentId, generation: u32) -> Observed {
        if self.dead.lock().unwrap().contains(&(agent.clone(), generation)) { Observed::Dead } else { Observed::NotKnown }
    }

    fn evidence(&self, agent: &AgentId, generation: u32, action: &str) -> Evidence {
        match self.files.lock().unwrap().get(&(agent.clone(), generation)) {
            Some(path) => Reader::evidence_at(path, generation, action),
            None => Evidence::Unreadable,
        }
    }

    fn notices(&self, agent: &AgentId, generation: u32, after: u64, limit: usize) -> Result<Notices, String> {
        let path = self.files.lock().unwrap().get(&(agent.clone(), generation)).cloned().ok_or("no file")?;
        Reader::open(&path).and_then(|r| r.notices(generation, after, limit)).map_err(|e| e.to_string())
    }

    fn sweep(&self, action: &ActionId, target: &SweepTarget) {
        self.out.lock().unwrap().push(Out::Sweep(action.clone(), target.clone()));
    }
}

/// One agent's sidecar: the real core over its file, with the fake harness.
struct Car {
    r: Rig,
    g: u32,
    conn: Option<Conn>,
    /// Frames of `r.sent` already put in the queue, and effects already looked at.
    seen: usize,
    looked: usize,
    /// Dead: killed, or exited.
    gone: bool,
    /// Reconnects by itself when its connection ends.
    reconnects: bool,
    /// The child the daemon spawned for it, if it did.
    child: Option<ChildId>,
}

// ---- the world ---------------------------------------------------------------------------

struct T {
    k: &'static Keeper,
    crew: &'static Crew,
    m: &'static Machine,
    d: &'static Deliveries<'static, Sqlite>,
    consumer: RefCell<Consumer>,
    queue: RefCell<VecDeque<Event>>,
    cars: RefCell<HashMap<AgentId, Car>>,
    conns: AtomicU64,
    /// The store said "rows changed" since the last look.
    changed: Arc<AtomicBool>,
    dir: tempfile::TempDir,
    /// Every handling's failures.
    failures: RefCell<Vec<String>>,
    deadlines: RefCell<Vec<AgentId>>,
    /// Every frame the consumer published, by agent.
    published: RefCell<Vec<(AgentId, FromDaemon)>>,
    /// Every write to a harness that carried an action, over all generations.
    writes: RefCell<HashMap<String, usize>>,
}

impl T {
    fn new() -> T {
        let k: &'static Keeper = Box::leak(Box::new(Keeper::new()));
        let crew: &'static Crew = Box::leak(Box::new(k.crew()));
        let m: &'static Machine = Box::leak(Box::default());
        let n = &k.w.n;
        let objects: &'static AgentObjects<'static, Sqlite> = Box::leak(Box::new(AgentObjects { b: n.b, me: &k.w.n.me, others: n.stand }));
        let d: &'static Deliveries<'static, Sqlite> = Box::leak(Box::new(Deliveries { b: n.b, chat: n.chat, objects, notices: k.notices, facts: n.stand }));
        let changed = Arc::new(AtomicBool::new(false));
        let c = Arc::clone(&changed);
        agents::wake_on_commits(n.b, d, Arc::new(move || c.store(true, Ordering::SeqCst)));
        let t = T {
            k,
            crew,
            m,
            d,
            consumer: RefCell::new(Consumer::default()),
            queue: RefCell::default(),
            cars: RefCell::default(),
            conns: AtomicU64::new(1),
            changed,
            dir: tempfile::tempdir().unwrap(),
            failures: RefCell::default(),
            deadlines: RefCell::default(),
            published: RefCell::default(),
            writes: RefCell::default(),
        };
        t.begin();
        t
    }

    fn ag(&self) -> Agents<'_, Sqlite> {
        let n = &self.k.w.n;
        Agents { b: n.b, here: &self.k.w.here, data: n.dir.path(), runtime: self.m, chat: n.chat, others: n.stand, delivery: self.d }
    }

    fn x(&self) -> AgentId {
        self.crew.x.id.clone()
    }

    fn me(&self) -> Side {
        self.k.me()
    }

    /// A consumer begun as at the daemon's start: its queue empty.
    fn begin(&self) {
        let (c, h) = Consumer::begin(&self.ag()).unwrap();
        *self.consumer.borrow_mut() = c;
        self.queue.borrow_mut().clear();
        self.after(h);
    }

    fn after(&self, h: Handled) {
        self.failures.borrow_mut().extend(h.failures);
        self.deadlines.borrow_mut().extend(h.deadlines);
        if h.walk_on || h.pass_again {
            self.changed.store(true, Ordering::SeqCst);
        }
    }

    fn tell(&self, e: Event) {
        self.queue.borrow_mut().push_back(e);
    }

    /// The agent's sidecar of generation `g` comes up: a fresh core over its file, which
    /// connects.
    fn sidecar(&self, a: &AgentId, g: u32) {
        let path = self.dir.path().join(format!("{a}.sqlite"));
        self.m.files.lock().unwrap().insert((a.clone(), g), path.clone());
        let r = Rig::on(&path, g);
        self.cars.borrow_mut().insert(a.clone(), Car { r, g, conn: None, seen: 0, looked: 0, gone: false, reconnects: true, child: None });
        self.connect(a);
    }

    fn connect(&self, a: &AgentId) {
        let conn = Conn(self.conns.fetch_add(1, Ordering::SeqCst));
        let mut cars = self.cars.borrow_mut();
        let car = cars.get_mut(a).unwrap();
        car.conn = Some(conn);
        car.r.step(Input::Connected);
    }

    /// Everything waiting is done: the queue, what the consumer asked, what each sidecar
    /// sent, the store's "rows changed". Bounded: a loop that does not settle fails.
    fn run(&self) {
        for _ in 0..5000 {
            self.carry_out();
            self.collect();
            if self.changed.swap(false, Ordering::SeqCst) && !self.queue.borrow().contains(&Event::Changed) {
                self.tell(Event::Changed);
            }
            let Some(e) = self.queue.borrow_mut().pop_front() else { return };
            let h = self.consumer.borrow_mut().handle(&self.ag(), e);
            self.after(h);
        }
        panic!("the daemon does not settle");
    }

    /// What the consumer asked of the runtime, carried out.
    fn carry_out(&self) {
        let out = std::mem::take(&mut *self.m.out.lock().unwrap());
        for o in out {
            match o {
                Out::Publish(conn, f) => {
                    let mut cars = self.cars.borrow_mut();
                    if let Some((a, car)) = cars.iter_mut().find(|(_, c)| c.conn == Some(conn) && !c.gone) {
                        self.published.borrow_mut().push((a.clone(), f.clone()));
                        car.r.frame(f);
                    }
                }
                Out::HangUp(conn) => {
                    let mut cars = self.cars.borrow_mut();
                    if let Some(car) = cars.values_mut().find(|c| c.conn == Some(conn)) {
                        car.conn = None;
                        if !car.gone {
                            car.r.step(Input::Disconnected);
                        }
                    }
                    drop(cars);
                    self.tell(Event::Disconnected { conn });
                }
                Out::Sweep(action, target) => {
                    let close = match &target {
                        SweepTarget::Marker { agent, generation } => Some((agent.clone(), *generation)),
                        _ => None,
                    };
                    self.tell(Event::Swept(Swept { close, action, outcome: Vec::new() }));
                }
                Out::Spawn(a, g, child) => {
                    self.sidecar(&a, g);
                    self.cars.borrow_mut().get_mut(&a).unwrap().child = Some(child);
                }
            }
        }
        // A sidecar whose connection ended says `hello` again.
        let again: Vec<AgentId> = self.cars.borrow().iter().filter(|(_, c)| c.conn.is_none() && !c.gone && c.reconnects && c.r.exited.is_none()).map(|(a, _)| a.clone()).collect();
        for a in again {
            self.connect(&a);
        }
    }

    /// What each sidecar sent, into the queue as its connection carries it; its harness
    /// started, and ended when its sidecar ends it.
    fn collect(&self) {
        let mut cars = self.cars.borrow_mut();
        for (a, car) in cars.iter_mut() {
            if car.gone {
                continue;
            }
            loop {
                let effects: Vec<Effect> = car.r.effects[car.looked..].to_vec();
                car.looked = car.r.effects.len();
                if effects.is_empty() {
                    break;
                }
                for e in effects {
                    match e {
                        Effect::Write { action: Some(action), .. } => *self.writes.borrow_mut().entry(action).or_default() += 1,
                        Effect::StartHarness(_) => {
                            car.r.step(Input::Spawned { pid: 1, start: 1, pgid: 1, sid: 1 });
                            car.r.harness(json!({"t": "up", "session": format!("s{}", car.g), "model": "m", "version": "v"}));
                        }
                        Effect::EndHarness => {
                            car.r.step(Input::Ended { reason: Some("ended".into()), group: p::CloseOutcome::default(), unlisted: false, left: Duration::ZERO });
                        }
                        _ => {}
                    }
                }
            }
            let Some(conn) = car.conn else {
                car.seen = car.r.sent.len();
                continue;
            };
            for f in &car.r.sent[car.seen..] {
                let e = match f {
                    ToDaemon::Hello(h) => Event::Connected { conn, agent: a.clone(), generation: car.g, hello: Box::new(h.clone()) },
                    f => Event::Frame { conn, frame: Decoded::Known(f.clone()) },
                };
                self.queue.borrow_mut().push_back(e);
            }
            car.seen = car.r.sent.len();
            if car.r.exited.is_some() {
                car.gone = true;
            }
        }
    }

    /// A line of the agent's harness.
    fn line(&self, a: &AgentId, v: Value) {
        self.cars.borrow_mut().get_mut(a).unwrap().r.harness(v);
        self.run();
    }

    /// The agent's sidecar is killed: its connection ends, and the machine shows its
    /// generation dead.
    fn kill(&self, a: &AgentId) {
        let mut cars = self.cars.borrow_mut();
        let car = cars.get_mut(a).unwrap();
        car.gone = true;
        let g = car.g;
        let conn = car.conn.take();
        let child = car.child;
        drop(cars);
        self.m.dead.lock().unwrap().insert((a.clone(), g));
        if let Some(conn) = conn {
            self.tell(Event::Disconnected { conn });
        }
        if let Some(child) = child {
            self.tell(Event::ChildExited { agent: a.clone(), child, generation: g, error: None });
        }
        self.run();
    }

    /// The daemon dies and starts again: its queue and memory are gone, and every connection
    /// with them; the sidecars that live say `hello` to the new one.
    fn restart(&self) {
        let mut cars = self.cars.borrow_mut();
        for car in cars.values_mut() {
            if car.conn.take().is_some() && !car.gone {
                car.r.step(Input::Disconnected);
            }
        }
        drop(cars);
        self.m.out.lock().unwrap().clear();
        self.begin();
        self.run();
    }

    /// The deadline the consumer set for `a`, fired.
    fn deadline(&self, a: &AgentId) {
        self.deadlines.borrow_mut().retain(|d| d != a);
        self.tell(Event::Deadline { agent: a.clone() });
        self.run();
    }

    fn rig<R>(&self, a: &AgentId, f: impl FnOnce(&Rig) -> R) -> R {
        f(&self.cars.borrow()[a].r)
    }

    fn post(&self, who: Who, to: &AgentId, text: &str) -> ThingId {
        let m = self.k.post(self.crew, who, Recipient::Agent(to.clone()), text);
        self.run();
        thing(&m)
    }

    fn lead(&self) -> Who {
        Who::Agent { id: self.crew.team.lead.id.clone(), role: Role::Teamlead }
    }

    /// An order arrives as its owner (`inputs`) would arrive it, and the agent is told.
    fn order(&self, a: &AgentId, g: u32, order: Order) -> ThingId {
        let new = NewThing { order, thing: ThingId::new(), origin: Origin::Row, by: Sender::User, project: self.k.w.project.clone(), intent: Some(self.crew.team.intent.clone()), agent: a.clone(), generation: g };
        let done = self.k.w.n.b.write(&self.me(), |u| self.d.arrive(u, &new)).unwrap();
        self.tell(Event::More { agents: done.more.into_iter().collect() });
        self.run();
        new.thing
    }

    fn card(&self) -> MessageId {
        self.k.post(self.crew, Who::System, Recipient::Human, "approve?")
    }

    fn row(&self, thing: &ThingId) -> Delivery {
        self.k.w.n.b.read(|v| self.d.delivery(v, &self.me(), thing)).unwrap().unwrap_or_else(|| panic!("no delivery of {thing}"))
    }

    fn state(&self, thing: &ThingId) -> (State, Option<Reason>) {
        let d = self.row(thing);
        (d.state, d.reason)
    }

    fn agent(&self, a: &AgentId) -> agents::Agent {
        self.k.w.n.b.read(|v| agents::agent(self.k.w.n.b, v, a)).unwrap().unwrap()
    }

    /// The `seq` of the last request the agent's harness opened.
    fn request(&self, a: &AgentId) -> u64 {
        self.rig(a, |r| r.sent.iter().rev().find_map(|f| match f {
            ToDaemon::PendingAdded(x) => Some(x.seq),
            _ => None,
        }))
        .expect("a request is open")
    }

    fn position(&self, a: &AgentId) -> Option<(u32, u64)> {
        let raw = self.k.w.n.raw();
        raw.query_row("SELECT generation, seq FROM agent_position WHERE agent_id = ?1", [a.as_str()], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)? as u64))).ok()
    }

    fn no_failures(&self) {
        assert!(self.failures.borrow().is_empty(), "{:?}", self.failures.borrow());
    }
}

/// A world whose worker `x` has its sidecar bound, its harness up and idle.
fn up() -> T {
    let t = T::new();
    t.sidecar(&t.x(), 1);
    t.run();
    assert!(t.consumer.borrow().bound(&t.x()).is_some(), "the sidecar is bound");
    assert_eq!(t.agent(&t.x()).state, AgentState::Idle);
    t
}

/// A message from the teamlead to `x`, handed and written.
fn message(t: &T, text: &str) -> ThingId {
    let m = t.post(t.lead(), &t.x(), text);
    assert_eq!(t.state(&m).0, State::Handed, "a message to an idle agent is handed at once");
    assert_eq!(t.rig(&t.x(), |r| r.prompt_writes(&t.row(&m).action())), 1);
    m
}

fn started(t: &T, h: &str) {
    t.line(&t.x(), json!({"t": "started", "turn": h}));
}

// ---- frame → entry → row: one case per row of delivery.md 5.1 ------------------------------

#[test]
fn row_11_an_echo_makes_a_message_taken_in_its_turn() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    assert_eq!(t.state(&m).0, State::Taken);
    assert_eq!(t.row(&m).taken_in, Some(1));
    assert_eq!(t.agent(&t.x()).state, AgentState::Working, "the same frame says the agent works");
    t.no_failures();
}

#[test]
fn row_21_used_in_the_echoed_turn_is_effect() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    t.line(&t.x(), json!({"t": "output", "turn": "h1", "text": "ok"}));
    assert_eq!(t.state(&m).0, State::Effect);
    t.no_failures();
}

#[test]
fn row_22_a_turn_that_finished_without_used_is_no_effect_no_output() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(t.state(&m), (State::NoEffect, Some(Reason::NoOutput)));
    assert_eq!(t.agent(&t.x()).state, AgentState::Idle, "the turn's end makes the agent idle");
    t.no_failures();
}

#[test]
fn row_14_a_refused_message_is_no_effect_refused() {
    let t = up();
    let m = message(&t, "one");
    t.line(&t.x(), json!({"t": "refused", "id": t.row(&m).action(), "error": "no"}));
    assert_eq!(t.state(&m), (State::NoEffect, Some(Reason::Refused)));
    t.no_failures();
}

#[test]
fn row_13_an_answer_the_harness_took_is_effect() {
    let t = up();
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "request", "req": 1, "turn": "h1", "kind": "command", "options": ["accept", "decline"]}));
    let seq = t.request(&t.x());
    let a = t.order(&t.x(), 1, Order::Answer { request: seq, card: t.card() });
    assert_eq!(t.state(&a).0, State::Handed);
    t.line(&t.x(), json!({"t": "proved", "req": 1}));
    assert_eq!(t.state(&a).0, State::Effect);
    t.no_failures();
}

#[test]
fn row_9_a_request_that_settled_makes_the_answer_that_waits_for_it_moot() {
    let t = up();
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "request", "req": 1, "turn": "h1", "kind": "command", "options": ["accept", "decline"]}));
    let seq = t.request(&t.x());
    // The connection is gone: the answer arrives and waits.
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    {
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(&t.x()).unwrap();
        car.conn = None;
        car.reconnects = false;
        car.r.step(Input::Disconnected);
        // The harness settles the request by itself meanwhile.
        car.r.harness(json!({"t": "resolved", "req": 1}));
    }
    t.tell(Event::Disconnected { conn });
    let a = t.order(&t.x(), 1, Order::Answer { request: seq, card: t.card() });
    assert_eq!(t.state(&a).0, State::Waiting);
    // It says `hello` again; its `pending_settled` comes from the position.
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = true;
    t.run();
    assert_eq!(t.state(&a), (State::Moot, Some(Reason::RequestEnded)));
    t.no_failures();
}

#[test]
fn row_9_an_answer_to_a_request_not_open_waits_until_its_generation_ends() {
    let t = up();
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "request", "req": 1, "turn": "h1", "kind": "command", "options": ["accept", "decline"]}));
    let seq = t.request(&t.x());
    t.line(&t.x(), json!({"t": "resolved", "req": 1}));
    let a = t.order(&t.x(), 1, Order::Answer { request: seq, card: t.card() });
    assert_eq!(t.state(&a).0, State::Waiting, "its request is not open: no take hands it (B1)");
    t.kill(&t.x());
    assert_eq!(t.state(&a), (State::Moot, Some(Reason::RequestEnded)), "the harness of its generation is gone");
    t.no_failures();
}

#[test]
fn row_11_and_21_a_stop_interrupts_its_turn_and_is_effect() {
    let t = up();
    started(&t, "h1");
    assert_eq!(t.agent(&t.x()).turn, 1);
    let tl = &t.crew.team.tl;
    let (stopping, more) = t.ag().stop_turn(tl, &t.x(), 1, 1).unwrap();
    assert!(matches!(stopping, agents::Stopping::Waits(_)), "{stopping:?}");
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.run();
    let s = t.k.w.n.b.read(|v| {
        let mut st = v.conn().prepare("SELECT thing_id FROM delivery WHERE kind = 'stop'").unwrap();
        let s: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        Ok::<_, workriver_unit::Fault>(s)
    });
    let s = ThingId::parse(&s.unwrap()[0]).unwrap();
    t.line(&t.x(), json!({"t": "interrupted", "turn": "h1"}));
    assert_eq!(t.state(&s).0, State::Taken, "the interrupt was written");
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    assert_eq!(t.state(&s).0, State::Effect);
    t.no_failures();
}

#[test]
fn row_13_a_close_ends_by_closed_and_closes_the_row() {
    let t = up();
    let (accepted, more) = t.ag().close(&t.crew.team.tl, &t.x(), 1).unwrap();
    assert_eq!(accepted, agents::CloseAccepted::Fenced);
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.run();
    let raw = t.k.w.n.raw();
    let c: String = raw.query_row("SELECT thing_id FROM delivery WHERE kind = 'close'", [], |r| r.get(0)).unwrap();
    assert_eq!(t.state(&ThingId::parse(&c).unwrap()).0, State::Effect);
    let a = t.agent(&t.x());
    assert_eq!(a.state, AgentState::Closed);
    assert!(a.accounted(), "the close's outcome is recorded");
    t.no_failures();
}

#[test]
fn row_16_and_9_a_message_waiting_when_a_close_arrives_is_moot_agent_closed() {
    let t = up();
    let first = message(&t, "one");
    let second = t.post(t.lead(), &t.x(), "two");
    assert_eq!(t.state(&second).0, State::Waiting, "one message at a time");
    let (_, more) = t.ag().close(&t.crew.team.tl, &t.x(), 1).unwrap();
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.run();
    assert_eq!(t.state(&second), (State::Moot, Some(Reason::AgentClosed)));
    assert!(matches!(t.state(&first).0, State::Unknown | State::NoEffect | State::Moot), "{:?}", t.state(&first));
    t.no_failures();
}

#[test]
fn a_frame_below_the_position_changes_nothing_and_the_position_moves_with_each_entry() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    let (g, at) = t.position(&t.x()).expect("a position");
    assert_eq!(g, 1);
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    let (_, after) = t.position(&t.x()).unwrap();
    assert!(after > at, "the echo's event moved the position: {at} → {after}");
    // The same frames again (a sidecar that sends from an earlier position): nothing moves.
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    let again: Vec<ToDaemon> = t.rig(&t.x(), |r| r.sent.iter().filter(|f| f.seq().is_some()).cloned().collect());
    for f in again {
        t.tell(Event::Frame { conn, frame: Decoded::Known(f) });
    }
    t.run();
    assert_eq!(t.state(&m).0, State::Taken);
    assert_eq!(t.position(&t.x()).unwrap().1, after);
    t.no_failures();
}

#[test]
fn a_frame_of_a_superseded_connection_changes_nothing() {
    let t = up();
    let old = t.consumer.borrow().bound(&t.x()).unwrap().0;
    // The sidecar connects again: the new connection takes the binding.
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().r.step(Input::Disconnected);
    t.connect(&t.x());
    t.run();
    let new = t.consumer.borrow().bound(&t.x()).unwrap().0;
    assert_ne!(old, new);
    let m = message(&t, "one");
    let action = t.row(&m).action();
    t.tell(Event::Frame { conn: old, frame: Decoded::Known(ToDaemon::Outcome { seq: 10_000, action, how: p::How::Refused, again: false }) });
    t.run();
    assert_eq!(t.state(&m).0, State::Handed, "a frame of the old connection is no report");
    assert_eq!(t.consumer.borrow().bound(&t.x()).unwrap().0, new);
}

#[test]
fn an_unknown_frame_moves_the_position_only() {
    let t = up();
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    let at = t.position(&t.x()).map_or(0, |p| p.1);
    t.tell(Event::Frame { conn, frame: Decoded::Unknown { method: Some("later".into()), seq: Some(at + 1) } });
    t.run();
    assert_eq!(t.position(&t.x()), Some((1, at + 1)));
    t.no_failures();
}

// ---- one test per kind, from its post to its end -----------------------------------------

#[test]
fn a_message_from_its_post_to_effect() {
    let t = up();
    let m = message(&t, "do the thing");
    let written = t.rig(&t.x(), |r| r.written.iter().find(|(v, _)| v["t"] == "prompt").map(|(v, _)| v["text"].as_str().unwrap().to_string())).unwrap();
    assert!(written.ends_with("do the thing"), "{written}");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    t.line(&t.x(), json!({"t": "output", "turn": "h1", "text": "done"}));
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(t.state(&m).0, State::Effect);
    // The next message goes once the first is taken.
    let n = message(&t, "and the next");
    assert_eq!(t.state(&n).0, State::Handed);
    t.no_failures();
}

#[test]
fn messages_wait_while_one_is_in_progress_and_more_hands_the_next() {
    let t = up();
    let first = message(&t, "one");
    let second = t.post(t.lead(), &t.x(), "two");
    assert_eq!(t.state(&second).0, State::Waiting);
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&first).action(), "turn": "h1"}));
    t.line(&t.x(), json!({"t": "output", "turn": "h1", "text": "ok"}));
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(t.state(&first).0, State::Effect);
    assert_eq!(t.state(&second).0, State::Handed, "the sidecar's next take hands the second");
    t.no_failures();
}

// ---- restart and reconnect in the middle -------------------------------------------------

#[test]
fn the_daemon_restarts_while_the_sidecar_lives_and_the_message_is_not_written_twice() {
    let t = up();
    let m = message(&t, "one");
    t.restart();
    assert!(t.consumer.borrow().bound(&t.x()).is_some(), "the sidecar bound the new daemon");
    let action = t.row(&m).action();
    assert_eq!(t.rig(&t.x(), |r| r.prompt_writes(&action)), 1, "owed again, never written twice");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": action, "turn": "h1"}));
    t.line(&t.x(), json!({"t": "output", "turn": "h1", "text": "ok"}));
    assert_eq!(t.state(&m).0, State::Effect);
    t.no_failures();
}

#[test]
fn frames_sent_while_the_daemon_was_down_are_applied_from_the_position() {
    let t = up();
    let m = message(&t, "one");
    // The daemon is gone; the harness goes on.
    {
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(&t.x()).unwrap();
        car.conn = None;
        car.reconnects = false;
        car.r.step(Input::Disconnected);
        let action = t.row(&m).action();
        car.r.harness(json!({"t": "started", "turn": "h1"}));
        car.r.harness(json!({"t": "echo", "id": action, "turn": "h1"}));
        car.r.harness(json!({"t": "output", "turn": "h1", "text": "ok"}));
    }
    t.m.out.lock().unwrap().clear();
    t.begin();
    t.run();
    assert_eq!(t.state(&m).0, State::Handed, "nothing is known before the sidecar binds");
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = true;
    t.run();
    assert_eq!(t.state(&m).0, State::Effect, "the events above the position are sent and applied");
    t.no_failures();
}

#[test]
fn the_sidecar_dies_with_a_message_written_and_echoed_its_file_decides() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    t.kill(&t.x());
    assert_eq!(t.agent(&t.x()).state, AgentState::Stopped);
    assert_eq!(t.state(&m).0, State::Unknown, "the echo and no used: not knowable (row 23)");
    t.no_failures();
}

#[test]
fn the_sidecar_dies_with_frames_it_never_sent_and_they_are_read_from_its_file() {
    let t = up();
    let m = message(&t, "one");
    {
        // The daemon's connection is gone first; the harness goes on, then the sidecar dies.
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(&t.x()).unwrap();
        car.reconnects = false;
        car.r.step(Input::Disconnected);
        let action = t.row(&m).action();
        car.r.harness(json!({"t": "started", "turn": "h1"}));
        car.r.harness(json!({"t": "echo", "id": action, "turn": "h1"}));
        car.r.harness(json!({"t": "output", "turn": "h1", "text": "ok"}));
    }
    t.kill(&t.x());
    assert_eq!(t.state(&m).0, State::Effect, "the notices above the position were applied (5.2 step 1)");
    t.no_failures();
}

#[test]
fn a_message_never_written_goes_back_to_waiting_when_its_generation_dies() {
    let t = up();
    // Hand it, but the sidecar dies before the ask arrives.
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = false;
    let m = t.k.post(t.crew, t.lead(), Recipient::Agent(t.x()), "one");
    let m = thing(&m);
    // The arrival and the take happen; the ask is published to a sidecar that is killed now.
    t.kill(&t.x());
    let (s, _) = t.state(&m);
    assert!(matches!(s, State::Waiting | State::Handed), "{s:?}");
    t.run();
    assert_eq!(t.state(&m).0, State::Waiting, "no mark in a readable file: back to waiting (row 17, B4)");
    t.no_failures();
}

#[test]
fn both_die_the_daemon_and_the_sidecar_and_the_new_daemon_settles_the_dead_generation() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    {
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(&t.x()).unwrap();
        car.gone = true;
        car.conn = None;
    }
    t.m.dead.lock().unwrap().insert((t.x(), 1));
    t.m.out.lock().unwrap().clear();
    t.begin();
    t.run();
    assert_eq!(t.agent(&t.x()).state, AgentState::Stopped);
    assert_eq!(t.state(&m).0, State::Unknown);
    t.no_failures();
}

#[test]
fn a_close_of_a_generation_that_died_is_the_daemons_and_ends_when_swept() {
    let t = up();
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = false;
    t.kill(&t.x());
    let (accepted, more) = t.ag().close(&t.crew.team.tl, &t.x(), 1).unwrap();
    assert_eq!(accepted, agents::CloseAccepted::Fenced);
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.tell(Event::Deadline { agent: t.x() });
    t.run();
    let raw = t.k.w.n.raw();
    let c: String = raw.query_row("SELECT thing_id FROM delivery WHERE kind = 'close'", [], |r| r.get(0)).unwrap();
    assert_eq!(t.state(&ThingId::parse(&c).unwrap()).0, State::Effect, "row 18 then 18a");
    let a = t.agent(&t.x());
    assert_eq!(a.state, AgentState::Closed);
    assert!(a.accounted());
    t.no_failures();
}

#[test]
fn a_deadline_of_an_agent_with_no_sidecar_observes_it() {
    let t = up();
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = false;
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().conn = None;
    t.tell(Event::Disconnected { conn });
    t.run();
    assert_eq!(t.agent(&t.x()).state, AgentState::Lost, "not known: lost");
    t.m.dead.lock().unwrap().insert((t.x(), 1));
    t.deadline(&t.x());
    assert_eq!(t.agent(&t.x()).state, AgentState::Stopped);
    t.no_failures();
}

#[test]
fn a_frame_whose_entry_waits_for_a_stream_is_held_with_those_after_it_until_the_store_changes() {
    let t = up();
    let y = t.crew.y.id.clone();
    let m = t.post(Who::Agent { id: y.clone(), role: Role::Worker }, &t.x(), "from y");
    assert_eq!(t.state(&m).0, State::Handed);
    // The sender's row is not here: the stream that brings it is behind (data.md 5.5).
    let raw = t.k.w.n.raw();
    raw.execute_batch("CREATE TABLE IF NOT EXISTS stand_away AS SELECT * FROM agent WHERE 0").unwrap();
    raw.execute("INSERT INTO stand_away SELECT * FROM agent WHERE id = ?1", [y.as_str()]).unwrap();
    raw.execute("DELETE FROM agent WHERE id = ?1", [y.as_str()]).unwrap();
    let at = t.position(&t.x());
    let before = t.agent(&t.x());
    // Refused: its notice to the sender cannot be written yet, so the entry rolls back.
    t.line(&t.x(), json!({"t": "refused", "id": t.row(&m).action(), "error": "no"}));
    let held = t.consumer.borrow().held(&t.x());
    assert!(held >= 1);
    assert_eq!(t.state(&m).0, State::Handed);
    assert_eq!(t.position(&t.x()), at, "the position did not move");
    // A frame after it waits behind it, what it says of the agent too.
    started(&t, "h1");
    assert!(t.consumer.borrow().held(&t.x()) > held);
    let during = t.agent(&t.x());
    assert_eq!((during.state, during.turn), (before.state, before.turn), "nothing of a held frame is applied");
    // The row comes; the store's notice runs a pass, which applies them in order.
    raw.execute("INSERT INTO agent SELECT * FROM stand_away WHERE id = ?1", [y.as_str()]).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.consumer.borrow().held(&t.x()), 0);
    assert_eq!(t.state(&m), (State::NoEffect, Some(Reason::Refused)));
    let after = t.agent(&t.x());
    assert_eq!((after.state, after.turn), (AgentState::Working, before.turn + 1), "the turn's end, then the next turn, in order");
    assert!(t.position(&t.x()).unwrap().1 > at.unwrap().1);
    t.no_failures();
}

// ---- random histories through the consumer -----------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// One delivery row as the store holds it, read behind the module's back.
#[derive(Clone, Debug, PartialEq)]
struct Snap {
    kind: delivery::Kind,
    state: State,
    agent: Option<String>,
    generation: Option<u32>,
    turn: Option<u32>,
    request: Option<i64>,
    handed_to: Option<u32>,
}

fn snapshot(t: &T) -> std::collections::BTreeMap<(String, String), Snap> {
    let raw = t.k.w.n.raw();
    let mut st = raw.prepare("SELECT thing_id, owner, kind, state, agent_id, generation, turn, request, handed_to FROM delivery").unwrap();
    st.query_map([], |r| {
        Ok((
            (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
            Snap {
                kind: delivery::Kind::from_code(&r.get::<_, String>(2)?).unwrap(),
                state: State::from_code(&r.get::<_, String>(3)?).unwrap(),
                agent: r.get(4)?,
                generation: r.get(5)?,
                turn: r.get(6)?,
                request: r.get(7)?,
                handed_to: r.get(8)?,
            },
        ))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// The object a delivery's exclusion is about (B1): a message's agent; an answer's request,
/// a stop's turn, a close's generation, each of its agent.
type Object = (Option<String>, delivery::Kind, Option<u32>, Option<u32>, Option<i64>);

fn is_end(s: State) -> bool {
    matches!(s, State::Effect | State::NoEffect | State::Unknown | State::TakenBack | State::Moot)
}

fn in_progress(s: State) -> bool {
    matches!(s, State::Handed | State::Taken)
}

/// Whether section 4's rows lead from `from` to `to` for `kind`, in at most three rows (one
/// handling may apply several entries).
fn reachable(doc: &[node::doc::DocRow], kind: delivery::Kind, from: Option<State>, to: State) -> bool {
    let mut here = vec![from];
    for _ in 0..4 {
        let next: Vec<Option<State>> = doc
            .iter()
            .filter(|row| row.kinds.contains(&kind) && here.iter().any(|h| row.from.contains(h)))
            .flat_map(|row| row.to.iter().copied().flatten().map(Some))
            .collect();
        if next.contains(&Some(to)) {
            return true;
        }
        here.extend(next);
        here.sort_by_key(|s| format!("{s:?}"));
        here.dedup();
    }
    false
}

/// What the test plays of one agent's harness.
#[derive(Default)]
struct Play {
    /// The harness turn running, by its name's number.
    turn: u32,
    running: bool,
    /// Requests the harness opened and did not settle: (its id, the sidecar's `seq`).
    open: Vec<(u64, u64)>,
    req: u64,
}

struct History {
    t: T,
    rng: Rng,
    doc: Vec<node::doc::DocRow>,
    play: HashMap<(AgentId, u32), Play>,
    before: std::collections::BTreeMap<(String, String), Snap>,
    log: Vec<String>,
}

impl History {
    fn agents(&self) -> Vec<AgentId> {
        vec![self.t.crew.x.id.clone(), self.t.crew.y.id.clone()]
    }

    fn live(&self, a: &AgentId) -> Option<u32> {
        self.t.cars.borrow().get(a).filter(|c| !c.gone && c.r.exited.is_none()).map(|c| c.g)
    }

    fn line(&mut self, a: &AgentId, v: Value) {
        self.log.push(format!("{a}: {v}"));
        self.t.line(a, v);
    }

    fn step(&mut self) {
        let agents = self.agents();
        let a = agents[self.rng.below(agents.len())].clone();
        let t = &self.t;
        match self.rng.below(18) {
            0..=2 => {
                self.log.push(format!("post to {a}"));
                t.post(t.lead(), &a, "work");
            }
            3..=10 => {
                let Some(g) = self.live(&a) else { return };
                let p = self.play.entry((a.clone(), g)).or_default();
                let unechoed: Vec<String> = t.rig(&a, |r| {
                    r.written.iter().filter(|(v, _)| v["t"] == "prompt").map(|(v, _)| v["id"].as_str().unwrap().to_string()).filter(|id| !r.sent.iter().any(|f| matches!(f, ToDaemon::Outcome { action, .. } if action == id))).collect()
                });
                let turn = |p: &Play| format!("h{}", p.turn);
                let v = match self.rng.below(8) {
                    // The harness takes the first prompt written: a turn, then its echo.
                    0 | 1 if !unechoed.is_empty() => {
                        if !p.running {
                            p.turn += 1;
                            p.running = true;
                            let v = json!({"t": "started", "turn": turn(p)});
                            self.line(&a, v);
                        }
                        let p = self.play.get_mut(&(a.clone(), g)).unwrap();
                        json!({"t": "echo", "id": unechoed[0], "turn": turn(p)})
                    }
                    0 if !p.running => {
                        p.turn += 1;
                        p.running = true;
                        json!({"t": "started", "turn": turn(p)})
                    }
                    2 if p.running => json!({"t": "output", "turn": turn(p), "text": "ok"}),
                    3 | 4 if p.running => {
                        p.running = false;
                        p.open.clear();
                        let how = if self.rng.chance(70) { "completed" } else { "interrupted" };
                        json!({"t": "ended", "turn": turn(p), "how": how})
                    }
                    5 if !unechoed.is_empty() => json!({"t": "refused", "id": unechoed[0], "error": "no"}),
                    6 if p.running => {
                        p.req += 1;
                        let (req, h) = (p.req, turn(p));
                        let v = json!({"t": "request", "req": req, "turn": h, "kind": "command", "options": ["accept", "decline"]});
                        self.line(&a, v);
                        let seq = self.t.request(&a);
                        self.play.get_mut(&(a.clone(), g)).unwrap().open.push((req, seq));
                        return;
                    }
                    7 if !p.open.is_empty() => {
                        let (req, _) = p.open.remove(0);
                        if self.rng.chance(50) { json!({"t": "proved", "req": req}) } else { json!({"t": "resolved", "req": req}) }
                    }
                    _ => return,
                };
                self.line(&a, v);
            }
            11 => {
                // An answer to an open request, as `inputs` arrives it.
                let Some(g) = self.live(&a) else { return };
                let Some(&(_, seq)) = self.play.get(&(a.clone(), g)).and_then(|p| p.open.first()) else { return };
                self.log.push(format!("answer {a} {seq}"));
                let card = t.card();
                t.order(&a, g, Order::Answer { request: seq, card });
            }
            12 => {
                let row = t.agent(&a);
                if !matches!(row.state, AgentState::Working | AgentState::Blocked) {
                    return;
                }
                self.log.push(format!("stop {a} turn {}", row.turn));
                if let Ok((_, more)) = t.ag().stop_turn(&t.crew.team.tl, &a, row.generation, row.turn) {
                    t.tell(Event::More { agents: more.into_iter().collect() });
                    t.run();
                }
            }
            13 if self.rng.chance(30) => {
                let row = t.agent(&a);
                self.log.push(format!("close {a} g{}", row.generation));
                if let Ok((_, more)) = t.ag().close(&t.crew.team.tl, &a, row.generation) {
                    t.tell(Event::More { agents: more.into_iter().collect() });
                    t.run();
                }
            }
            14 => {
                if self.live(&a).is_some() && self.rng.chance(40) {
                    self.log.push(format!("kill {a}"));
                    t.kill(&a);
                } else if t.agent(&a).state == AgentState::Stopped {
                    self.log.push(format!("resume {a}"));
                    if t.ag().resume(&t.crew.team.tl, &a).is_ok() {
                        t.tell(Event::Changed);
                        t.run();
                    }
                }
            }
            15 => {
                // The connection drops; the sidecar says `hello` again.
                let conn = t.consumer.borrow().bound(&a).map(|b| b.0);
                let Some(conn) = conn else { return };
                self.log.push(format!("drop {a}"));
                {
                    let mut cars = t.cars.borrow_mut();
                    let car = cars.get_mut(&a).unwrap();
                    car.conn = None;
                    car.r.step(Input::Disconnected);
                }
                t.tell(Event::Disconnected { conn });
                t.run();
            }
            16 if self.rng.chance(40) => {
                self.log.push("restart".into());
                t.restart();
            }
            _ => {
                self.log.push(format!("deadline {a}"));
                t.deadline(&a);
            }
        }
    }

    fn check(&mut self) {
        let t = &self.t;
        let now = snapshot(t);
        let fail = |what: String| -> ! {
            for l in &self.log {
                eprintln!("{l}");
            }
            panic!("{what}");
        };
        for (key, row) in &now {
            let was = self.before.get(key);
            let from = was.map(|w| w.state);
            if from != Some(row.state) {
                // 6: no transition outside section 4's table.
                if !reachable(&self.doc, row.kind, from, row.state) {
                    fail(format!("[table] {key:?} {:?}: {from:?} → {:?}", row.kind, row.state));
                }
                // 1: what is known only grows.
                if let Some(f) = from.filter(|f| is_end(*f))
                    && !(f == State::Unknown && row.state == State::Effect)
                {
                    fail(format!("[grows] {key:?}: {f:?} → {:?}", row.state));
                }
            }
        }
        // 4: among the deliveries of one kind on one object at most one is in progress.
        let mut busy: HashMap<Object, usize> = HashMap::new();
        for r in now.values().filter(|r| in_progress(r.state)) {
            let o = match r.kind {
                delivery::Kind::Message => (r.agent.clone(), r.kind, None, None, None),
                delivery::Kind::Answer => (r.agent.clone(), r.kind, r.generation, None, r.request),
                delivery::Kind::Stop => (r.agent.clone(), r.kind, r.generation, r.turn, None),
                delivery::Kind::Close => (r.agent.clone(), r.kind, r.generation, None, None),
            };
            *busy.entry(o.clone()).or_default() += 1;
            if busy[&o] > 1 {
                fail(format!("[exclusion] {o:?}"));
            }
        }
        // 2: nothing is written to a harness twice, whatever the generation.
        if let Some((a, n)) = t.writes.borrow().iter().find(|(_, n)| **n > 1) {
            fail(format!("[once] {a} written {n} times"));
        }
        // No handling failed.
        if !t.failures.borrow().is_empty() {
            fail(format!("[failures] {:?}", t.failures.borrow()));
        }
        // 10: a generation known dead and settled holds nothing in progress.
        for a in self.agents() {
            let row = t.agent(&a);
            if t.consumer.borrow().bound(&a).is_none()
                && matches!(row.state, AgentState::Stopped | AgentState::Closed)
                && let Some((k, r)) = now.iter().find(|(_, r)| r.agent.as_deref() == Some(a.as_str()) && in_progress(r.state) && r.handed_to == Some(row.generation))
            {
                fail(format!("[dead] {k:?} {r:?} in progress for the dead generation {} of {a}", row.generation));
            }
            // Liveness: a bound, idle agent with nothing in progress takes the first message
            // that waits for it.
            if t.consumer.borrow().bound(&a).is_some_and(|(_, g)| g == row.generation) && row.state == AgentState::Idle {
                let mine = |r: &&Snap| r.agent.as_deref() == Some(a.as_str()) && r.kind == delivery::Kind::Message;
                if !now.values().filter(mine).any(|r| in_progress(r.state)) && now.values().filter(mine).any(|r| r.state == State::Waiting) {
                    fail(format!("[live] a message waits for the idle agent {a}"));
                }
            }
        }
        self.before = now;
    }
}

fn history(seed: u64, steps: usize) {
    let t = up();
    t.sidecar(&t.crew.y.id, 1);
    t.run();
    let mut h = History { t, rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1), doc: node::doc::rows(), play: HashMap::new(), before: Default::default(), log: Vec::new() };
    h.log.push(format!("seed {seed}"));
    h.check();
    for _ in 0..steps {
        h.step();
        h.check();
    }
    if std::env::var("CONSUMER_TALLY").is_ok() {
        let mut tally: std::collections::BTreeMap<String, usize> = Default::default();
        for r in h.before.values() {
            *tally.entry(format!("{:?} {:?}", r.kind, r.state)).or_default() += 1;
        }
        let kinds: std::collections::BTreeMap<String, usize> = h.log.iter().fold(Default::default(), |mut m, l| {
            *m.entry(l.split_whitespace().next().unwrap_or("").to_string()).or_default() += 1;
            m
        });
        eprintln!("seed {seed}: {tally:?}\n  steps {kinds:?}\n  generations x={} y={}", h.t.agent(&h.t.crew.x.id).generation, h.t.agent(&h.t.crew.y.id).generation);
    }
}

fn env(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

/// `CONSUMER_SEED=<n>` replays one history; `CONSUMER_SEEDS`, `CONSUMER_STEPS` set how many
/// and how long.
#[test]
fn random_histories_through_the_consumer_keep_the_invariants() {
    if let Some(seed) = std::env::var("CONSUMER_SEED").ok().and_then(|v| v.parse().ok()) {
        return history(seed, env("CONSUMER_STEPS", 80));
    }
    for seed in 1..=env("CONSUMER_SEEDS", 8) as u64 {
        history(seed, env("CONSUMER_STEPS", 80));
    }
}
