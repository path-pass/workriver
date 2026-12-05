//! The daemon's one queue in front of the real consumer, over the real delivery module,
//! `agents`' rows and chat, with the real sidecar core over a real file (the fake harness)
//! in each sidecar's place: the frames go both ways as the daemon's queue and its
//! connections would carry them. `tests/consumer.rs` and `tests/sidecar_delivery.rs` drive
//! it.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::deliver::{Crew, Keeper, thing};
use serde_json::{Value, json};
use workriver::access::Role;
use workriver::agents::{self, ActionId, AgentObjects, AgentState, Agents, ChildId, Consumer, Conn, Event, Fail, Handled, Killed, Launch, Observed, Runtime, SweepTarget, Swept};
use workriver::delivery::{self, Deliveries, Delivery, NewThing, Order, Origin, Reason, Sender, State};
use workriver::ids::{AgentId, MessageId, ThingId};
use workriver_chat::{Recipient, Who};
use workriver_sidecar::core::{Effect, Input};
use workriver_sidecar::file::{Evidence, Notices, Reader, Step};
use workriver_sidecar::protocol::{self as p, Decoded, FromDaemon, ToDaemon};
use workriver_sidecar::testing::Rig;
use workriver_store::Sqlite;
use workriver_unit::{Backend, Side};

// ---- the machine: what the runtime does, as the test holds it ----------------------------

/// What the consumer asked of the runtime, in order: the test carries each out.
#[derive(Debug)]
pub enum Out {
    Publish(Conn, FromDaemon),
    HangUp(Conn),
    Sweep(ActionId, SweepTarget),
    Spawn(AgentId, u32, ChildId),
    Kill(AgentId, u32),
}

/// The runtime: it keeps what the consumer asks, and answers from the files and what the
/// test says of the machine.
#[derive(Default)]
pub struct Machine {
    pub out: Mutex<Vec<Out>>,
    /// The generations this machine shows dead.
    pub dead: Mutex<HashSet<(AgentId, u32)>>,
    /// Each generation's file.
    pub files: Mutex<HashMap<(AgentId, u32), PathBuf>>,
    pub children: AtomicU64,
    /// The sweeps running, by action id: one asked again while it runs starts nothing
    /// (sidecar.md 6.0, B4), as the real runtime's.
    pub running: Mutex<HashSet<String>>,
    /// S3 (sidecar.md 14.1.3): the second marker `FAKE_SESSION=<session>` named for the
    /// version [`MEASURED`] alone; off, none for any.
    pub one_version: AtomicBool,
    /// The processes standing by, each carrying only a second marker: (variable, value, pid).
    pub standing: Mutex<Vec<(String, String, u32)>>,
    /// Run once inside the next read of the processes, between the list's two reads of the
    /// rows.
    pub during: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

/// The version the tests' function of second markers names one for.
pub const MEASURED: &str = "1.0";

impl Runtime for Machine {
    fn spawn(&self, launch: &Launch) -> Result<ChildId, Fail> {
        let child = ChildId(self.children.fetch_add(1, Ordering::SeqCst));
        self.out.lock().unwrap().push(Out::Spawn(launch.agent.clone(), launch.generation, child));
        Ok(child)
    }

    fn kill(&self, agent: &AgentId, generation: u32) -> Killed {
        self.out.lock().unwrap().push(Out::Kill(agent.clone(), generation));
        Killed::Signalled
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

    fn second_marker(&self, _: &str, version: Option<&str>, session: &str) -> Option<(String, String)> {
        (self.one_version.load(Ordering::SeqCst) && version == Some(MEASURED)).then(|| ("FAKE_SESSION".to_string(), session.to_string()))
    }

    fn processes(&self, second: &[(String, String)]) -> Result<workriver::agents::Seen, String> {
        if !self.one_version.load(Ordering::SeqCst) {
            return Err("the test's machine lists no processes".into());
        }
        if let Some(f) = self.during.lock().unwrap().take() {
            f();
        }
        let standing = self.standing.lock().unwrap();
        let procs = second
            .iter()
            .enumerate()
            .flat_map(|(i, pair)| standing.iter().filter(move |(n, v, _)| (n, v) == (&pair.0, &pair.1)).map(move |(_, _, pid)| (workriver_sidecar::process::Identity { pid: *pid, start: 1, boot: "b".into() }, workriver::agents::SeenBy::Second(i), "standing".to_string())))
            .collect();
        Ok(workriver::agents::Seen { boot: "b".into(), procs, dirs: Vec::new(), incomplete: Vec::new() })
    }

    fn deadline(&self, _: &AgentId, _: u32) -> Result<Option<Duration>, String> {
        Ok(Some(Duration::from_secs(120)))
    }

    fn sweep(&self, action: &ActionId, target: &SweepTarget) {
        if self.running.lock().unwrap().insert(action.0.clone()) {
            self.out.lock().unwrap().push(Out::Sweep(action.clone(), target.clone()));
        }
    }
}

/// One agent's sidecar: the real core over its file, with the fake harness.
pub struct Car {
    pub r: Rig,
    pub g: u32,
    pub conn: Option<Conn>,
    /// Frames of `r.sent` already put in the queue, and effects already looked at.
    pub seen: usize,
    pub looked: usize,
    /// Dead: killed, or exited.
    pub gone: bool,
    /// Reconnects by itself when its connection ends.
    pub reconnects: bool,
    /// The child the daemon spawned for it, if it did.
    pub child: Option<ChildId>,
}

// ---- the world ---------------------------------------------------------------------------

pub struct T {
    pub k: &'static Keeper,
    pub crew: &'static Crew,
    pub m: &'static Machine,
    pub d: &'static Deliveries<'static, Sqlite>,
    pub consumer: RefCell<Consumer>,
    pub queue: RefCell<VecDeque<Event>>,
    pub cars: RefCell<HashMap<AgentId, Car>>,
    pub conns: AtomicU64,
    /// The store said "rows changed" since the last look.
    pub changed: Arc<AtomicBool>,
    pub dir: tempfile::TempDir,
    /// Every handling's failures.
    pub failures: RefCell<Vec<String>>,
    pub deadlines: RefCell<Vec<AgentId>>,
    /// Every frame the consumer published, by agent.
    pub published: RefCell<Vec<(AgentId, FromDaemon)>>,
    /// Every write to a harness that carried an action, over all generations.
    pub writes: RefCell<HashMap<String, usize>>,
    /// While set, an `ask` the consumer publishes is kept instead of given (a frame on its
    /// way, or lost): [`T::deliver`] gives what was kept.
    pub hold: Cell<bool>,
    pub held: RefCell<Vec<(AgentId, p::Request)>>,
    /// The harness ends at once when its sidecar ends it; off, the test says when
    /// ([`T::harness_ends`]).
    pub auto_end: Cell<bool>,
    /// The actions whose mark (`possibly_issued`) a sidecar committed.
    pub marked: RefCell<HashSet<String>>,
    /// Every sweep the consumer started: under which action id, of what.
    pub sweeps: RefCell<Vec<(ActionId, SweepTarget)>>,
    /// The sweeps before a spawn asked, in order.
    pub befores: RefCell<Vec<ActionId>>,
    /// How many handlings panicked (each caught as the daemon's loop catches it).
    pub panics: Cell<usize>,
    /// The page the consumer is begun with.
    pub page: Cell<u32>,
    /// The version each agent's harness reports when it comes up (none: no version); not
    /// named, `v`.
    pub versions: RefCell<HashMap<AgentId, Option<String>>>,
    /// The session each agent's harness reports, every generation; not named, `s<generation>`.
    pub sessions: RefCell<HashMap<AgentId, String>>,
    /// While set, a harness started is not up until the test says it ([`T::harness_up`]).
    pub defer_up: Cell<bool>,
}

impl T {
    pub fn new() -> T {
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
            hold: Cell::new(false),
            held: RefCell::default(),
            auto_end: Cell::new(true),
            marked: RefCell::default(),
            sweeps: RefCell::default(),
            befores: RefCell::default(),
            panics: Cell::new(0),
            page: Cell::new(agents::MOST_PER_PAGE),
            versions: RefCell::default(),
            sessions: RefCell::default(),
            defer_up: Cell::new(false),
        };
        // Every change of a delivery's state, logged behind the module's back.
        t.k.w.n.raw().execute_batch(
            "CREATE TABLE IF NOT EXISTS stand_moves(seq INTEGER PRIMARY KEY, thing TEXT NOT NULL, kind TEXT NOT NULL, from_state TEXT, to_state TEXT NOT NULL);
             CREATE TRIGGER IF NOT EXISTS stand_moved_in AFTER INSERT ON delivery BEGIN
               INSERT INTO stand_moves(thing, kind, from_state, to_state) VALUES (new.thing_id, new.kind, NULL, new.state); END;
             CREATE TRIGGER IF NOT EXISTS stand_moved AFTER UPDATE OF state ON delivery WHEN old.state IS NOT new.state BEGIN
               INSERT INTO stand_moves(thing, kind, from_state, to_state) VALUES (new.thing_id, new.kind, old.state, new.state); END;",
        )
        .unwrap();
        t.begin();
        t
    }

    pub fn ag(&self) -> Agents<'_, Sqlite> {
        let n = &self.k.w.n;
        Agents { b: n.b, here: &self.k.w.here, data: n.dir.path(), runtime: self.m, chat: n.chat, others: n.stand, delivery: self.d }
    }

    pub fn x(&self) -> AgentId {
        self.crew.x.id.clone()
    }

    pub fn me(&self) -> Side {
        self.k.me()
    }

    /// A consumer begun as at the daemon's start: its queue empty.
    pub fn begin(&self) {
        let (c, h) = Consumer::begin_paged(&self.ag(), self.page.get()).unwrap();
        *self.consumer.borrow_mut() = c;
        self.queue.borrow_mut().clear();
        self.after(h);
    }

    pub fn after(&self, h: Handled) {
        self.failures.borrow_mut().extend(h.failures);
        self.deadlines.borrow_mut().extend(h.deadlines);
        if h.pass_again {
            self.changed.store(true, Ordering::SeqCst);
        }
        if h.walk_on && !self.queue.borrow().contains(&Event::WalkOn) {
            self.queue.borrow_mut().push_back(Event::WalkOn);
        }
    }

    /// One event handled as the daemon's loop handles it: a panic is caught, the consumer
    /// told what it was doing (`Consumer::panicked`), every connection hung up and a new
    /// consumer begun (runtime.md 12.7).
    pub fn handle(&self, e: Event) {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.consumer.borrow_mut().handle(&self.ag(), e)));
        match r {
            Ok(h) => self.after(h),
            Err(_) => {
                self.panics.set(self.panics.get() + 1);
                self.consumer.borrow().panicked(&self.ag());
                self.restart_quiet();
            }
        }
    }

    /// The `Swept` of the sweep before `a`'s generation `g`, waiting in the queue, handled; what
    /// it asked carried out.
    pub fn before_answered(&self, a: &AgentId, g: u32) {
        let action = ActionId::launch(a, g);
        let at = self.queue.borrow().iter().position(|e| matches!(e, Event::Swept(s) if s.action == action)).expect("the sweep before the spawn answered");
        let e = self.queue.borrow_mut().remove(at).unwrap();
        self.handle(e);
        self.carry_out();
    }

    pub fn tell(&self, e: Event) {
        self.queue.borrow_mut().push_back(e);
    }

    /// The agent's sidecar of generation `g` comes up: a fresh core over its file, which
    /// connects.
    pub fn sidecar(&self, a: &AgentId, g: u32) {
        let path = self.dir.path().join(format!("{a}.sqlite"));
        self.m.files.lock().unwrap().insert((a.clone(), g), path.clone());
        let r = Rig::on(&path, g);
        self.cars.borrow_mut().insert(a.clone(), Car { r, g, conn: None, seen: 0, looked: 0, gone: false, reconnects: true, child: None });
        self.connect(a);
    }

    pub fn connect(&self, a: &AgentId) {
        let conn = Conn(self.conns.fetch_add(1, Ordering::SeqCst));
        let mut cars = self.cars.borrow_mut();
        let car = cars.get_mut(a).unwrap();
        car.conn = Some(conn);
        car.r.step(Input::Connected);
    }

    /// Everything waiting is done: the queue, what the consumer asked, what each sidecar
    /// sent, the store's "rows changed". Bounded: a loop that does not settle fails.
    pub fn run(&self) {
        for _ in 0..5000 {
            self.carry_out();
            self.collect();
            if self.changed.swap(false, Ordering::SeqCst) && !self.queue.borrow().contains(&Event::Changed) {
                self.tell(Event::Changed);
            }
            let Some(e) = self.queue.borrow_mut().pop_front() else { return };
            self.handle(e);
        }
        panic!("the daemon does not settle");
    }

    /// As [`T::run`], for at most `n` events: while a test holds a store fault, every pass
    /// fails and asks for another (the daemon's loop pauses between them; this stops).
    pub fn run_for(&self, n: usize) {
        for _ in 0..n {
            self.carry_out();
            self.collect();
            if self.changed.swap(false, Ordering::SeqCst) && !self.queue.borrow().contains(&Event::Changed) {
                self.tell(Event::Changed);
            }
            let Some(e) = self.queue.borrow_mut().pop_front() else { return };
            self.handle(e);
        }
    }

    /// What the consumer asked of the runtime, carried out.
    pub fn carry_out(&self) {
        let out = std::mem::take(&mut *self.m.out.lock().unwrap());
        for o in out {
            match o {
                Out::Publish(conn, f) => {
                    let mut cars = self.cars.borrow_mut();
                    if let Some((a, car)) = cars.iter_mut().find(|(_, c)| c.conn == Some(conn) && !c.gone) {
                        self.published.borrow_mut().push((a.clone(), f.clone()));
                        if let FromDaemon::Ask { request } = &f {
                            self.handed(request);
                        }
                        match f {
                            FromDaemon::Ask { request } if self.hold.get() => self.held.borrow_mut().push((a.clone(), request)),
                            FromDaemon::Ask { request } => {
                                car.r.ask(request.clone());
                                asked(car, &request);
                            }
                            f => {
                                car.r.frame(f);
                            }
                        }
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
                    // The sweep before a spawn is answered at once, as for a first generation
                    // (it names nothing); the others are what the tests look at.
                    let of = match &target {
                        SweepTarget::Marker { agent, generation } | SweepTarget::Before { agent, generation } => Some((agent.clone(), *generation)),
                        SweepTarget::Processes(_) => None,
                    };
                    if matches!(target, SweepTarget::Before { .. }) {
                        self.befores.borrow_mut().push(action.clone());
                    } else {
                        self.sweeps.borrow_mut().push((action.clone(), target.clone()));
                    }
                    self.m.running.lock().unwrap().remove(&action.0);
                    self.tell(Event::Swept(Swept { of, action, outcome: Vec::new(), incomplete: Vec::new(), superseded: false, failed: None }));
                }
                // The launch timer is the shell's: this queue sets none, so nothing asks it.
                Out::Kill(..) => {}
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
    pub fn collect(&self) {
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
                        Effect::Commit(tx) => {
                            let mut marked = self.marked.borrow_mut();
                            marked.extend(tx.actions.iter().filter(|x| x.state == Step::PossiblyIssued).map(|x| x.id.clone()));
                        }
                        Effect::Write { action: Some(action), .. } => {
                            assert!(self.marked.borrow().contains(&action), "[record] {action} written before its mark was committed");
                            *self.writes.borrow_mut().entry(action).or_default() += 1;
                        }
                        Effect::StartHarness(_) => {
                            car.r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
                            if !self.defer_up.get() {
                                car.r.harness(self.up_line(a, car.g));
                            }
                        }
                        Effect::EndHarness { .. } if self.auto_end.get() => {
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

    /// The line by which `a`'s harness of generation `g` says it is up.
    fn up_line(&self, a: &AgentId, g: u32) -> Value {
        let session = self.sessions.borrow().get(a).cloned().unwrap_or_else(|| format!("s{g}"));
        let version = self.versions.borrow().get(a).cloned().unwrap_or_else(|| Some("v".into()));
        json!({"t": "up", "session": session, "model": "m", "version": version})
    }

    /// `a`'s harness, started while [`T::defer_up`] held, says it is up.
    pub fn harness_up(&self, a: &AgentId) {
        let g = self.cars.borrow()[a].g;
        let up = self.up_line(a, g);
        self.line(a, up);
    }

    /// `a`'s sidecar loses its connection and does not connect again until [`T::connect`].
    pub fn cut(&self, a: &AgentId) {
        let mut cars = self.cars.borrow_mut();
        let car = cars.get_mut(a).unwrap();
        car.reconnects = false;
        let conn = car.conn.take().expect("connected");
        car.r.step(Input::Disconnected);
        drop(cars);
        self.tell(Event::Disconnected { conn });
        self.run();
    }

    /// A line of the agent's harness.
    pub fn line(&self, a: &AgentId, v: Value) {
        self.cars.borrow_mut().get_mut(a).unwrap().r.harness(v);
        self.run();
    }

    /// The agent's sidecar is killed: its connection ends, and the machine shows its
    /// generation dead.
    pub fn kill(&self, a: &AgentId) {
        let mut cars = self.cars.borrow_mut();
        let car = cars.get_mut(a).unwrap();
        car.gone = true;
        let g = car.g;
        let conn = car.conn.take();
        let child = car.child;
        drop(cars);
        self.m.dead.lock().unwrap().insert((a.clone(), g));
        match conn {
            Some(conn) => self.tell(Event::Disconnected { conn }),
            // Its connection was gone already: the machine's word is the look the runtime owes
            // (the lock's thread, sidecar.md 2.6).
            None => self.tell(Event::Look { agent: a.clone() }),
        }
        if let Some(child) = child {
            self.tell(Event::ChildExited { agent: a.clone(), child, generation: g, error: None });
        }
        self.run();
    }

    /// What must hold of a request the consumer published, when it published it: its
    /// delivery is recorded handed before it is given, and a message is the first by (order
    /// number, arrival number) among the agent's messages that wait and may be attempted in
    /// this generation (delivery.md 6).
    fn handed(&self, request: &p::Request) {
        let thing = request.action.split_once(':').map(|(_, rest)| rest.split('/').next().unwrap_or(rest)).unwrap();
        let raw = self.k.w.n.raw();
        let state: String = raw
            .query_row("SELECT state FROM delivery WHERE thing_id = ?1 AND agent_id IS NOT NULL", [thing], |r| r.get(0))
            .unwrap_or_else(|e| panic!("[record] {} given with no delivery row: {e}", request.action));
        assert_eq!(state, "handed", "[record] {} given before handed", request.action);
        let earlier: Vec<String> = raw
            .prepare(
                "SELECT w.thing_id FROM delivery w JOIN delivery h ON h.owner = w.owner AND h.agent_id = w.agent_id
                 WHERE h.thing_id = ?1 AND h.kind = 'message' AND w.kind = 'message' AND w.state = 'waiting'
                   AND (w.order_no < h.order_no OR (w.order_no = h.order_no AND w.arrival_no < h.arrival_no))
                   AND NOT EXISTS (SELECT 1 FROM delivery_attempt a WHERE a.thing_id = w.thing_id AND a.owner = w.owner AND a.agent_id = w.agent_id AND a.generation = ?2)",
            )
            .unwrap()
            .query_map(workriver_store::rusqlite::params![thing, request.generation], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(earlier.is_empty(), "[order] {} handed before the earlier {earlier:?}", request.action);
    }

    /// Gives the `ask`s that were kept, to the sidecars that still live.
    pub fn deliver(&self) {
        let held = std::mem::take(&mut *self.held.borrow_mut());
        for (a, request) in held {
            let mut cars = self.cars.borrow_mut();
            let car = cars.get_mut(&a).unwrap();
            if !car.gone && car.r.exited.is_none() && car.conn.is_some() {
                car.r.ask(request.clone());
                asked(car, &request);
            }
        }
        self.run();
    }

    /// The agent's harness ends, by itself or as its sidecar ends it.
    pub fn harness_ends(&self, a: &AgentId) {
        {
            let mut cars = self.cars.borrow_mut();
            let car = cars.get_mut(a).unwrap();
            if car.gone || car.r.exited.is_some() {
                return;
            }
            car.r.step(Input::Ended { reason: Some("exited".into()), group: p::CloseOutcome::default(), unlisted: false, left: Duration::ZERO });
        }
        self.run();
    }

    /// Every change of a delivery's state so far: (thing, kind, from, to), in order.
    pub fn moves(&self) -> Vec<(String, delivery::Kind, Option<State>, State)> {
        let raw = self.k.w.n.raw();
        let mut st = raw.prepare("SELECT thing, kind, from_state, to_state FROM stand_moves ORDER BY seq").unwrap();
        st.query_map([], |r| {
            let from: Option<String> = r.get(2)?;
            Ok((r.get::<_, String>(0)?, delivery::Kind::from_code(&r.get::<_, String>(1)?).unwrap(), from.map(|f| State::from_code(&f).unwrap()), State::from_code(&r.get::<_, String>(3)?).unwrap()))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    /// The daemon dies and starts again: its queue and memory are gone, and every connection
    /// with them; the sidecars that live say `hello` to the new one.
    pub fn restart(&self) {
        self.restart_quiet();
        self.run();
    }

    /// As [`T::restart`], without running what follows.
    pub fn restart_quiet(&self) {
        let mut cars = self.cars.borrow_mut();
        for car in cars.values_mut() {
            if car.conn.take().is_some() && !car.gone {
                car.r.step(Input::Disconnected);
            }
        }
        drop(cars);
        self.m.out.lock().unwrap().clear();
        // A new runtime: no sweep of the last one runs in it.
        self.m.running.lock().unwrap().clear();
        self.begin();
    }

    /// The deadline the consumer set for `a`, fired.
    pub fn deadline(&self, a: &AgentId) {
        self.deadlines.borrow_mut().retain(|d| d != a);
        self.tell(Event::Look { agent: a.clone() });
        self.run();
    }

    pub fn rig<R>(&self, a: &AgentId, f: impl FnOnce(&Rig) -> R) -> R {
        f(&self.cars.borrow()[a].r)
    }

    pub fn post(&self, who: Who, to: &AgentId, text: &str) -> ThingId {
        let m = self.k.post(self.crew, who, Recipient::Agent(to.clone()), text);
        self.run();
        thing(&m)
    }

    pub fn lead(&self) -> Who {
        Who::Agent { id: self.crew.team.lead.id.clone(), role: Role::Teamlead }
    }

    /// An order arrives as its owner (`inputs`) would arrive it, and the agent is told.
    pub fn order(&self, a: &AgentId, g: u32, order: Order) -> ThingId {
        self.order_of(a, g, order, ThingId::new())
    }

    /// The same, for a thing the test named before.
    pub fn order_of(&self, a: &AgentId, g: u32, order: Order, thing: ThingId) -> ThingId {
        let new = NewThing { order, thing, origin: Origin::Row, by: Sender::User, project: self.k.w.project.clone(), intent: Some(self.crew.team.intent.clone()), agent: a.clone(), generation: g };
        let done = self.k.w.n.b.write(&self.me(), |u| self.d.arrive(u, &new)).unwrap();
        self.tell(Event::More { agents: done.more.into_iter().collect() });
        self.run();
        new.thing
    }

    pub fn card(&self) -> MessageId {
        self.k.post(self.crew, Who::System, Recipient::Human, "approve?")
    }

    pub fn row(&self, thing: &ThingId) -> Delivery {
        self.k.w.n.b.read(|v| self.d.delivery(v, &self.me(), thing)).unwrap().unwrap_or_else(|| panic!("no delivery of {thing}"))
    }

    pub fn state(&self, thing: &ThingId) -> (State, Option<Reason>) {
        let d = self.row(thing);
        (d.state, d.reason)
    }

    pub fn agent(&self, a: &AgentId) -> agents::Agent {
        self.k.w.n.b.read(|v| agents::agent(self.k.w.n.b, v, a)).unwrap().unwrap()
    }

    /// The `seq` of the last request the agent's harness opened.
    pub fn request(&self, a: &AgentId) -> u64 {
        self.rig(a, |r| r.sent.iter().rev().find_map(|f| match f {
            ToDaemon::PendingAdded(x) => Some(x.seq),
            _ => None,
        }))
        .expect("a request is open")
    }

    pub fn position(&self, a: &AgentId) -> Option<(u32, u64)> {
        let raw = self.k.w.n.raw();
        raw.query_row("SELECT generation, seq FROM agent_position WHERE agent_id = ?1", [a.as_str()], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)? as u64))).ok()
    }

    pub fn no_failures(&self) {
        assert!(self.failures.borrow().is_empty(), "{:?}", self.failures.borrow());
    }
}

/// A world whose worker `x` has its sidecar bound, its harness up and idle.
pub fn up() -> T {
    let t = T::new();
    t.sidecar(&t.x(), 1);
    t.run();
    assert!(t.consumer.borrow().bound(&t.x()).is_some(), "the sidecar is bound");
    assert_eq!(t.agent(&t.x()).state, AgentState::Idle);
    t
}

/// A message from the teamlead to `x`, handed and written.
pub fn message(t: &T, text: &str) -> ThingId {
    let m = t.post(t.lead(), &t.x(), text);
    assert_eq!(t.state(&m).0, State::Handed, "a message to an idle agent is handed at once");
    assert_eq!(t.rig(&t.x(), |r| r.prompt_writes(&t.row(&m).action())), 1);
    m
}

pub fn started(t: &T, h: &str) {
    t.line(&t.x(), json!({"t": "started", "turn": h}));
}

/// An `ask` given to a sidecar that lives ends in an outcome or a recorded mark of the
/// generation asked: never in a row that waits, and never in another generation's row.
fn asked(car: &Car, request: &p::Request) {
    if car.r.exited.is_some() {
        return;
    }
    let conn = workriver_store::rusqlite::Connection::open(&car.r.path).unwrap();
    let (state, outcome): (String, Option<String>) = conn
        .query_row("SELECT state, outcome FROM action WHERE id = ?1 AND generation = ?2", workriver_store::rusqlite::params![request.action, car.g], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap_or_else(|e| panic!("[ask] {} has no row of generation {}: {e}", request.action, car.g));
    assert!(state != "accepted" || outcome.is_some(), "[ask] {} was read and is held: no outcome, no mark", request.action);
}
