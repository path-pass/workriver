//! The daemon's one queue in front of the real consumer, over the real delivery module,
//! `agents`' rows and chat, with the real sidecar core over a real file (the fake harness)
//! in each sidecar's place: the frames go both ways as the daemon's queue and its
//! connections would carry them. `tests/consumer.rs` and `tests/sidecar_delivery.rs` drive
//! it.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::deliver::{Crew, Keeper, thing};
use serde_json::{Value, json};
use workriver::access::Role;
use workriver::agents::{self, ActionId, AgentState, Agents, ChildId, Consumer, Conn, Event, Fail, Handled, Killed, Launch, Observed, Local, Runtime, SweepTarget, Swept};
use workriver::delivery::{self, Deliveries, Delivery, Kind, New, Order, Origin, Sender, State};
use workriver::ids::{AgentId, MessageId, ThingId};
use workriver::projects::Here;
use workriver_chat::{Recipient, Who};
use workriver_sidecar::core::{Effect, Input};
use workriver_sidecar::file::EntryWrite;
use workriver_sidecar::protocol::{self as p, FromDaemon, ToDaemon};
use workriver_sidecar::testing::Rig;
use workriver::store::Sqlite;
use workriver_unit::Backend;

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
    pub links: std::sync::OnceLock<[workriver::ids::MachineId; 2]>,
    pub out: Mutex<Vec<Out>>,
    /// The generations this machine shows dead.
    pub dead: Mutex<HashSet<(AgentId, u32)>>,
    /// What it shows of a generation that is not dead, when the test says (else nothing that
    /// says which).
    pub shows: Mutex<HashMap<(AgentId, u32), workriver::agents::Unknown>>,
    /// Each generation's file.
    pub files: Mutex<HashMap<(AgentId, u32), PathBuf>>,
    pub processes: Mutex<Option<workriver::agents::Seen>>,
    pub children: AtomicU64,
    pub panic_observe: Mutex<Option<AgentId>>,
    /// The next look at the machines connected panics, once.
    pub panic_connected: std::sync::atomic::AtomicBool,
    pub reads: Mutex<Option<std::sync::mpsc::Sender<(&'static str, std::thread::ThreadId)>>>,
    pub last_launch: Mutex<Option<Launch>>,
    pub spawn_error: Mutex<Option<Fail>>,
    pub left: Mutex<Option<Result<Duration, String>>>,
    pub cannot_kill: AtomicBool,
    /// The sweeps running, by action id: one asked again while it runs starts nothing
    /// (sidecar.md 6.0, B4), as the real runtime's.
    pub running: Mutex<HashSet<String>>,
    /// A connection whose hang-up panics: the unit of its frame panics, every time.
    pub poison: Mutex<Option<Conn>>,
    /// When every connection was hung up (a consumer's restart), in order.
    pub all_hung_up: Mutex<Vec<Instant>>,
    /// The bindings (an `events` published to a connection) and the restarts, on one timeline
    /// as the consumer made them.
    pub marks: Mutex<Vec<Mark>>,
}

/// One step of [`Machine::marks`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Bound(Conn),
    AllHungUp,
}

impl Machine {
    fn reading(&self, what: &'static str) {
        if let Some(send) = self.reads.lock().unwrap().as_ref() {
            send.send((what, std::thread::current().id())).unwrap();
        }
    }
}

impl agents::reads::Machines for Machine {
    fn connected(&self) -> Vec<workriver::ids::MachineId> {
        if self.panic_connected.swap(false, Ordering::SeqCst) {
            panic!("the test's machine was told to panic as the machines connected are read");
        }
        self.links.get().unwrap().to_vec()
    }
    fn data(&self, _: &workriver::ids::MachineId) -> Option<PathBuf> { None }
    fn order_on(&self, _: &workriver::ids::MachineId, _: agents::MachineOrder) { unreachable!() }
    fn ask(&self, _: &workriver::ids::MachineId, _: agents::reads::Ask) -> Result<agents::reads::Answer, workriver::access::Error> { unreachable!() }
}

impl Runtime for Machine {
    fn machines(&self) -> Option<&dyn agents::reads::Machines> {
        self.links.get().map(|_| self as &dyn agents::reads::Machines)
    }

    fn order(&'static self, order: agents::MachineOrder, pending: &mut Vec<Event>) {
        self.run_order(order, pending);
    }

    fn publish(&self, to: Conn, frame: FromDaemon) -> bool {
        if matches!(frame, FromDaemon::Events { .. }) {
            self.marks.lock().unwrap().push(Mark::Bound(to));
        }
        self.out.lock().unwrap().push(Out::Publish(to, frame));
        true
    }

    fn hang_up(&self, conn: Conn) {
        self.reading("hang_up");
        if *self.poison.lock().unwrap() == Some(conn) {
            panic!("the test's machine was told to panic as connection {conn:?} is hung up");
        }
        self.out.lock().unwrap().push(Out::HangUp(conn));
    }

    fn hang_up_all(&self) {
        self.marks.lock().unwrap().push(Mark::AllHungUp);
        self.all_hung_up.lock().unwrap().push(Instant::now());
    }

    fn processes(&self) -> Result<workriver::agents::Seen, String> {
        self.reading("processes");
        self.processes.lock().unwrap().clone().ok_or_else(|| "the test's machine lists no processes".into())
    }
}

impl Local for Machine {
    fn spawn(&self, launch: &Launch) -> Result<ChildId, Fail> {
        *self.last_launch.lock().unwrap() = Some(launch.clone());
        if let Some(error) = self.spawn_error.lock().unwrap().take() {
            return Err(error);
        }
        let child = ChildId(self.children.fetch_add(1, Ordering::SeqCst));
        self.out.lock().unwrap().push(Out::Spawn(launch.agent.clone(), launch.generation, child));
        Ok(child)
    }

    fn kill(&self, agent: &AgentId, generation: u32) -> Killed {
        self.out.lock().unwrap().push(Out::Kill(agent.clone(), generation));
        if self.cannot_kill.load(Ordering::SeqCst) { Killed::NotNow("held".into()) } else { Killed::Signalled }
    }

    fn observe(&self, agent: &AgentId, generation: u32) -> Observed {
        self.reading("observe");
        if self.panic_observe.lock().unwrap().take_if(|a| a == agent).is_some() {
            panic!("one machine order panics");
        }
        let key = (agent.clone(), generation);
        if self.dead.lock().unwrap().contains(&key) {
            return Observed::Dead;
        }
        Observed::NotKnown(self.shows.lock().unwrap().get(&key).copied().unwrap_or(workriver::agents::Unknown::Unsure))
    }

    fn deadline(&self, _: &AgentId, _: u32) -> Result<Option<Duration>, String> {
        self.reading("deadline");
        self.left.lock().unwrap().clone().unwrap_or(Ok(Duration::from_secs(120))).map(Some)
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
    /// What the consumer noted of each start's looks.
    pub looks: &'static workriver::agents::looks::Looks,
    /// What a daemon's consumer keeps failing at.
    pub failing: &'static workriver::agents::failing::Failing,
    /// `work` on this world's machine: the pass runs its reactions.
    pub work: &'static workriver::work::Work<'static, Sqlite>,
    /// The other machine whose daemon this is by now, with its `work` ([`T::goes_on_as`]).
    there: Cell<Option<(&'static Here, &'static workriver::work::Work<'static, Sqlite>)>>,
    pub consumer: RefCell<Consumer>,
    /// The loop's time each event is handled at: moved by the test alone ([`T::handle`]).
    pub clock: Cell<Instant>,
    pub queue: RefCell<VecDeque<Event>>,
    // Reconnects and queued frames follow the same agent order on every seed replay.
    pub cars: RefCell<BTreeMap<AgentId, Car>>,
    pub conns: AtomicU64,
    /// Whose sidecar each connection was.
    pub owners: RefCell<HashMap<Conn, AgentId>>,
    /// The store said "rows changed" since the last look.
    pub changed: Arc<AtomicBool>,
    /// What the committed units raised, as the product's one listener puts it on the queue
    /// (`agents::tell_on_commits`), not yet moved onto [`T::queue`].
    pub told: Arc<std::sync::Mutex<VecDeque<Event>>>,
    _writers: workriver::node::Writers,
    pub dir: tempfile::TempDir,
    /// Every handling's failures.
    pub failures: RefCell<Vec<String>>,
    pub deadlines: RefCell<Vec<AgentId>>,
    /// How many handlings said a look moved an agent's line (the kind `agents`).
    pub agents_told: Cell<usize>,
    /// The looks the handlings asked of the queue's look timer, with their waits.
    pub looks_asked: RefCell<Vec<(AgentId, std::time::Duration)>>,
    /// Every frame the consumer published, by agent.
    pub published: RefCell<Vec<(AgentId, FromDaemon)>>,
    /// Every write to a harness that carried an entry, over all generations.
    pub writes: RefCell<HashMap<String, usize>>,
    /// While set, a `give` the consumer publishes is kept instead of given (a frame on its
    /// way, or lost): [`T::deliver`] gives what was kept.
    pub hold: Cell<bool>,
    pub held: RefCell<Vec<(AgentId, FromDaemon)>>,
    /// The harness ends at once when its sidecar ends it; off, the test says when
    /// ([`T::harness_ends`]).
    pub auto_end: Cell<bool>,
    /// The entries a sidecar committed `begun`.
    pub marked: RefCell<HashSet<String>>,
    /// Every sweep the consumer started: under which action id, of what.
    pub sweeps: RefCell<Vec<(ActionId, SweepTarget)>>,
    /// How many handlings panicked (each caught as the daemon's loop catches it).
    pub panics: Cell<usize>,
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
        // The consumer borrows the keeper for the life of the process. Keep its
        // files under the directory owned by this test, which does get dropped.
        let dir = tempfile::tempdir().unwrap();
        let node = super::Node::in_dir(super::A, tempfile::tempdir_in(&dir).unwrap());
        let mut kept = Keeper::over(super::world::World::on(node));
        // The real daemon borrows the keeper on its thread. Keep the writer
        // here so it closes before the fixture removes its directory.
        let writers = kept.w.n.writers.take().unwrap();
        let n = &kept.w.n;
        let d: &'static Deliveries<'static, Sqlite> = Box::leak(Box::new(Deliveries { b: n.b, chat: n.chat, things: kept.things, notices: kept.notices, facts: n.access }));
        let k: &'static Keeper = Box::leak(Box::new(kept));
        let crew: &'static Crew = Box::leak(Box::new(k.crew()));
        let m: &'static Machine = Box::leak(Box::default());
        let n = &k.w.n;
        let changed = Arc::new(AtomicBool::new(false));
        let c = Arc::clone(&changed);
        agents::wake_on_commits(n.b, d, Arc::new(move || c.store(true, Ordering::SeqCst)));
        let told = Arc::new(std::sync::Mutex::new(VecDeque::new()));
        let tl = Arc::clone(&told);
        agents::tell_on_commits(d, Arc::new(move |e| tl.lock().unwrap().push_back(e)));
        let t = T {
            k,
            crew,
            m,
            d,
            looks: Box::leak(Box::default()),
            failing: Box::leak(Box::default()),
            work: Box::leak(Box::new(k.w.work())),
            there: Cell::new(None),
            consumer: RefCell::new(Consumer::default()),
            clock: Cell::new(Instant::now()),
            queue: RefCell::default(),
            cars: RefCell::default(),
            conns: AtomicU64::new(1),
            owners: RefCell::default(),
            changed,
            told,
            _writers: writers,
            dir,
            failures: RefCell::default(),
            agents_told: Cell::new(0),
            looks_asked: RefCell::default(),
            deadlines: RefCell::default(),
            published: RefCell::default(),
            writes: RefCell::default(),
            hold: Cell::new(false),
            held: RefCell::default(),
            auto_end: Cell::new(true),
            marked: RefCell::default(),
            sweeps: RefCell::default(),
            panics: Cell::new(0),
            versions: RefCell::default(),
            sessions: RefCell::default(),
            defer_up: Cell::new(false),
        };
        // The harnesses its agents run with are installed here, as X13 records them: a launch
        // reads its harness's path from that row, so a running agent's harness has one.
        k.w.installed(&["claude", "codex"]);
        k.watch_moves();
        t.begin();
        t
    }

    /// `agents` over this world; all of it lives as long as the test, so a daemon's thread
    /// can be given it.
    pub fn ag(&self) -> Agents<'static, Sqlite> {
        let k: &'static Keeper = self.k;
        let n = &k.w.n;
        let (here, work) = self.there.get().unwrap_or((&k.w.here, self.work));
        Agents { b: n.b, here, data: n.dir.path(), runtime: self.m, chat: n.chat, delivery: self.d, looks: self.looks, failing: self.failing, work }
    }

    /// From here on this is the daemon of machine `me` over the same store, as it starts: it
    /// has none of the first one's sidecars, and its own have files of their own.
    pub fn goes_on_as(&self, me: workriver::ids::MachineId) {
        let k: &'static Keeper = self.k;
        let here: &'static Here = Box::leak(Box::new(Here { me }));
        let work: &'static workriver::work::Work<'static, Sqlite> = Box::leak(Box::new(workriver::work::Work { here, ..k.w.work() }));
        self.there.set(Some((here, work)));
        self.cars.borrow_mut().clear();
        self.begin();
    }

    pub fn x(&self) -> AgentId {
        self.crew.x.id.clone()
    }

    /// A consumer begun as at the daemon's start: its queue empty.
    pub fn begin(&self) {
        let (c, h) = Consumer::begin(&self.ag(), self.clock.get()).unwrap();
        *self.consumer.borrow_mut() = c;
        self.queue.borrow_mut().clear();
        self.told.lock().unwrap().clear();
        self.after(h);
    }

    pub fn after(&self, h: Handled) {
        self.queue.borrow_mut().extend(h.reports);
        self.failures.borrow_mut().extend(h.failures);
        self.deadlines.borrow_mut().extend(h.deadlines);
        self.agents_told.set(self.agents_told.get() + usize::from(h.agents));
        self.looks_asked.borrow_mut().extend(h.looks);
        if h.pass_again {
            self.changed.store(true, Ordering::SeqCst);
        }
    }

    /// One event handled as the daemon's loop handles it: a panic is caught, every connection
    /// hung up and a new consumer begun (runtime.md 12.7).
    pub fn handle(&self, e: Event) {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.consumer.borrow_mut().handle(&self.ag(), e, self.clock.get())));
        match r {
            Ok(h) => self.after(h),
            Err(_) => {
                self.panics.set(self.panics.get() + 1);
                self.restart_quiet();
            }
        }
    }

    pub fn tell(&self, e: Event) {
        self.queue.borrow_mut().push_back(e);
    }

    /// What the committed units raised, onto the queue in the order it came.
    pub fn told(&self) {
        let told: Vec<Event> = self.told.lock().unwrap().drain(..).collect();
        self.queue.borrow_mut().extend(told);
    }

    /// The agent's sidecar of generation `g` comes up: a fresh core over its file, which
    /// connects.
    pub fn sidecar(&self, a: &AgentId, g: u32) {
        let on = self.there.get().map_or("", |(here, _)| here.me.as_str());
        let path = self.dir.path().join(format!("{a}{on}.sqlite"));
        self.m.files.lock().unwrap().insert((a.clone(), g), path.clone());
        let r = Rig::on(&path, g);
        self.cars.borrow_mut().insert(a.clone(), Car { r, g, conn: None, seen: 0, looked: 0, gone: false, reconnects: true, child: None });
        self.connect(a);
    }

    pub fn connect(&self, a: &AgentId) {
        let conn = Conn(self.conns.fetch_add(1, Ordering::SeqCst));
        self.owners.borrow_mut().insert(conn, a.clone());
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
            self.told();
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
            self.told();
            if self.changed.swap(false, Ordering::SeqCst) && !self.queue.borrow().contains(&Event::Changed) {
                self.tell(Event::Changed);
            }
            let Some(e) = self.queue.borrow_mut().pop_front() else { return };
            self.handle(e);
        }
    }

    /// As [`T::run`], up to the first event `p` takes, which is taken off the queue and
    /// returned unhandled: what the units before it left, looked at before it is handled.
    pub fn run_to(&self, p: impl Fn(&Event) -> bool) -> Event {
        for _ in 0..5000 {
            self.carry_out();
            self.collect();
            self.told();
            if self.changed.swap(false, Ordering::SeqCst) && !self.queue.borrow().contains(&Event::Changed) {
                self.tell(Event::Changed);
            }
            let at = self.queue.borrow().iter().position(&p);
            if let Some(at) = at {
                return self.queue.borrow_mut().remove(at).unwrap();
            }
            let Some(e) = self.queue.borrow_mut().pop_front() else { panic!("the daemon settled before the event looked for") };
            self.handle(e);
        }
        panic!("the daemon does not settle");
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
                        if let FromDaemon::Give { deliveries } = &f {
                            self.given(a, deliveries);
                        }
                        match f {
                            f @ FromDaemon::Give { .. } if self.hold.get() => self.held.borrow_mut().push((a.clone(), f)),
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
                    let of = match &target {
                        SweepTarget::Marker { agent, generation } | SweepTarget::Before { agent, generation } => Some((agent.clone(), *generation)),
                        SweepTarget::Processes(_) => None,
                    };
                    self.sweeps.borrow_mut().push((action.clone(), target));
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
                            marked.extend(tx.entries.iter().filter_map(|x| match x {
                                EntryWrite::Begin { id, .. } => Some(id.clone()),
                                _ => None,
                            }));
                        }
                        Effect::Write { entry: Some(id), .. } => {
                            assert!(self.marked.borrow().contains(&id), "[record] {id} written before its `begun` was committed");
                            *self.writes.borrow_mut().entry(id.clone()).or_default() += 1;
                            // The writer writes it whole at once.
                            car.r.step(Input::Written { entry: id });
                        }
                        Effect::StartHarness(_) => {
                            car.r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
                            if !self.defer_up.get() {
                                car.r.harness(self.up_line(a, car.g));
                            }
                        }
                        Effect::EndHarness { .. } if self.auto_end.get() => {
                            car.r.step(Input::Ended { reason: Some("ended".into()), group: p::CloseOutcome::default(), unlisted: false, left: Duration::ZERO, leader_gone: true });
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
                    f => Event::Frame { conn, frame: f.clone() },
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

    /// Agent `a`'s harness runs turn `h` for the prompt written last, and completes it.
    pub fn turn_done(&self, a: &AgentId, h: &str) {
        self.cars.borrow_mut().get_mut(a).unwrap().r.runs(h);
        self.line(a, json!({"t": "ended", "turn": h, "how": "completed"}));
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

    /// What must hold of a `give` the consumer published, when it published it: each delivery
    /// in it has its row, not ended, of that agent (delivery.md R2).
    fn given(&self, a: &AgentId, deliveries: &[p::Given]) {
        let raw = self.k.w.n.raw();
        for g in deliveries {
            let thing = delivery::thing_of(&g.id).unwrap_or_else(|| panic!("[record] {} names no thing", g.id));
            let (state, agent): (String, String) = raw
                .query_row("SELECT state, agent_id FROM delivery WHERE thing_id = ?1", [thing.as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap_or_else(|e| panic!("[record] {} given with no delivery row: {e}", g.id));
            assert!(state == "waiting" || state == "begun", "[record] {} given {state}", g.id);
            assert_eq!(agent, a.as_str(), "[record] {} given to another agent", g.id);
        }
    }

    /// Gives the `give`s that were kept, to the sidecars that still live.
    pub fn deliver(&self) {
        let held = std::mem::take(&mut *self.held.borrow_mut());
        for (a, f) in held {
            let mut cars = self.cars.borrow_mut();
            let car = cars.get_mut(&a).unwrap();
            if !car.gone && car.r.exited.is_none() && car.conn.is_some() {
                car.r.frame(f);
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
            car.r.step(Input::Ended { reason: Some("exited".into()), group: p::CloseOutcome::default(), unlisted: false, left: Duration::ZERO, leader_gone: true });
        }
        self.run();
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
        let m = self.send(who, Recipient::Agent(to.clone()), text);
        self.run();
        thing(&m)
    }

    /// A message posted in the crew's intent channel with its delivery row; its `give` is
    /// raised by the row's write and comes onto the queue after the commit.
    pub fn send(&self, who: Who, to: Recipient, text: &str) -> MessageId {
        self.k.post_at(&self.crew.team.intent, None, who, to, text)
    }

    pub fn lead(&self) -> Who {
        Who::Agent { id: self.crew.team.lead.id.clone(), role: Role::Teamlead }
    }

    /// The user's order, written as its owner writes it, and given: an answer through W27
    /// (`inputs`, option `accept`, its request stated first if it was not), a stop or a close
    /// as the user's delivery row.
    pub fn order(&self, a: &AgentId, g: u32, order: Order) -> ThingId {
        let thing = match order {
            Order::Answer { request } => self.k.w.n.answer(a, g, request, "accept"),
            Order::Stop { .. } | Order::Close => {
                let new = New { order, thing: ThingId::new(), origin: Origin::Row, by: Sender::User, agent: a.clone(), generation: g };
                self.k.w.n.b.write(|u| self.d.write(u, &new)).unwrap();
                new.thing
            }
        };
        self.run();
        thing
    }

    pub fn card(&self) -> MessageId {
        self.k.post(self.crew, Who::System, Recipient::Human, "approve?")
    }

    pub fn row(&self, thing: &ThingId) -> Delivery {
        self.k.w.n.b.read(|v| self.d.delivery(v, thing)).unwrap().unwrap_or_else(|| panic!("no delivery of {thing}"))
    }

    pub fn state(&self, thing: &ThingId) -> (State, Option<String>) {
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

/// The id of the frames of a message to `x`.
pub fn prompt_id(t: &T, m: &ThingId) -> String {
    delivery::prompt_id(m, &Recipient::Agent(t.x()).code())
}

/// A message from the teamlead to `x`, begun and written.
pub fn message(t: &T, text: &str) -> ThingId {
    let m = t.post(t.lead(), &t.x(), text);
    assert_eq!(t.state(&m).0, State::Begun, "a message to an idle agent is begun at once");
    assert_eq!(t.rig(&t.x(), |r| r.prompt_writes(&prompt_id(t, &m))), 1);
    m
}

/// The harness runs turn `h` for the prompt written last, which its echo names (5.2).
pub fn started(t: &T, h: &str) {
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().r.runs(h);
    t.run();
}

/// The id a delivery is given under: a message's names its recipient, here always the agent.
pub trait Action {
    fn action(&self) -> String;
}

impl Action for Delivery {
    fn action(&self) -> String {
        match self.kind {
            Kind::Message => delivery::prompt_id(&self.thing, &Recipient::Agent(self.agent.clone()).code()),
            Kind::Answer | Kind::Stop => delivery::order_id(&self.thing),
            Kind::Close => delivery::close_id(&self.thing),
        }
    }
}

/// An `entry` frame that ends `id` with `result`.
pub fn ended(id: String, result: p::EntryResult, reason: Option<&str>, turn: Option<u32>) -> ToDaemon {
    ToDaemon::Entry(p::Entry { id, state: p::EntryState::Ended { result, reason: reason.map(str::to_string) }, generation: Some(1), turn })
}
