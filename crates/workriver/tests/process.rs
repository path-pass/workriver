//! N2.2's acceptance (docs/design/next/sidecar.md 14.1.1): the daemon put together by `node`,
//! its real runtime starting real sidecar processes over the real WebSocket, each running the
//! sidecar's loop with the fake harness. This binary has its own `main` and plays every role:
//! started as `--host [--hold <file>] <dir>` it is a sidecar (the fake adapter), as
//! `--fake-harness` the fake harness, as `--daemon <data> <port> [--world <text>]` a daemon
//! that runs until it is killed. With no role it runs the cases; arguments that are not flags
//! choose cases by a part of their name.
//!
//! Every wait has a bound (10 s, with what was waited for in the failure); every process a
//! case started (sidecars, harnesses, daemons) is ended by its guard, by pid and start time,
//! also when the case fails; ports are chosen by the system and never 47820.

mod node;

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use node::world::World;
use serde_json::json;
use workriver::access::{self, Bound, Role};
use workriver::agents::sidecars::{self, Bounds, Sidecars};
use workriver::agents::{self, AgentState, Detected, Event, NewWorker, Runtime as _, Timings};
use workriver::delivery::{Delivery, NewThing, Order, Origin, Reason, Sender, State};
use workriver::ids::{AgentId, IntentId, MessageId, ThingId};
use workriver::node::{self as daemon_node, Opened, Settings, Unbuilt};
use workriver::projects::PageMachine;
use workriver_chat::{AuthorTurn, Channel, Place, Places, Recipient, Routing, Scope, Who};
use workriver_sidecar::launch::HarnessFile;
use workriver_sidecar::testing::program;
use workriver_store::Sqlite;
use workriver_unit::{Backend, Side};

/// How long a case looks for what must not happen.
const LOOK: Duration = Duration::from_secs(1);
const BOUND: Duration = Duration::from_secs(10);

fn main() {
    // `RUST_LOG` shows what the daemon logs (its failures among it), on standard error.
    let _ = tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).with_writer(std::io::stderr).try_init();
    let args: Vec<String> = std::env::args().collect();
    let code = match args.get(1).map(String::as_str) {
        Some("--fake-harness") => program::fake_harness(),
        Some("--host") => host(&args[2..]),
        Some("--daemon") => daemon(&args[2..]),
        _ => cases(&args[1..]),
    };
    std::process::exit(code);
}

// ---- the roles ---------------------------------------------------------------------------

/// A sidecar: its pid and start time in its directory first (for the guard), the fake
/// harness's log and release file in its directory, then, while the hold file exists (at
/// most 60 s), nothing: a sidecar that has not yet connected.
fn host(args: &[String]) -> i32 {
    let dir = PathBuf::from(args.last().expect("the instance directory"));
    let me = std::process::id();
    let start = workriver_sidecar::process::start(me).unwrap_or(0);
    let _ = std::fs::write(dir.join("sidecar.pid"), format!("{me} {start}"));
    // SAFETY: one thread runs in this process yet.
    unsafe {
        std::env::set_var("FAKE_LOG", dir.join("harness.log"));
        std::env::set_var("FAKE_RELEASE", dir.join("release"));
    }
    if let Some(i) = args.iter().position(|a| a == "--hold") {
        let hold = PathBuf::from(&args[i + 1]);
        let until = Instant::now() + Duration::from_secs(60);
        while hold.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    program::host(&dir)
}

/// A daemon until it is killed. With `--world <text>`: it makes the world first, and when
/// its worker is idle it posts `<text>` to it and writes `ready` in the data directory.
fn daemon(args: &[String]) -> i32 {
    let data = PathBuf::from(&args[0]);
    let port: u16 = args[1].parse().unwrap();
    let o = Opts::default();
    let world = args.iter().position(|a| a == "--world").map(|i| args[i + 1].clone());
    let up = match open(&data, port, &o) {
        Ok(up) => up,
        Err(e) => {
            eprintln!("{e:#}");
            return 3;
        }
    };
    match world {
        Some(text) => {
            let mut c = Case::build(up, data.clone(), port, None, false);
            c.start_x();
            let m = c.post(&c.x(), &text);
            std::fs::write(data.join("ready"), thing(&m).as_str()).unwrap();
            std::mem::forget(c);
        }
        None => {
            let names = Names::read(&data);
            *up.remembered.lock().unwrap() = Some(names.page.clone());
            std::mem::forget(up.opened.start().unwrap());
        }
    }
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

// ---- the daemon, as the cases put it together ------------------------------------------

#[derive(Clone)]
struct Opts {
    launch: Duration,
    bounds: Bounds,
    /// While this file exists a sidecar does not start its loop.
    hold: Option<PathBuf>,
}

impl Default for Opts {
    fn default() -> Opts {
        Opts { launch: Duration::from_secs(120), bounds: Bounds { first: Duration::from_secs(2), ping: Duration::from_millis(500), silence: Duration::from_secs(3), ..Bounds::default() }, hold: None }
    }
}

struct Up {
    opened: Opened,
    rt: Arc<Sidecars>,
    stand: &'static node::Stand,
    remembered: Arc<Mutex<Option<PageMachine>>>,
}

/// `node`'s assembly over `data`, with the real runtime starting this executable as the
/// sidecar.
fn open(data: &Path, port: u16, o: &Opts) -> anyhow::Result<Up> {
    let me = node::mid(node::A);
    let remembered: Arc<Mutex<Option<PageMachine>>> = Arc::default();
    let mut stand = None;
    let mut rt = None;
    let mut command = vec![std::env::current_exe().unwrap().into_os_string(), "--host".into()];
    if let Some(h) = &o.hold {
        command.push("--hold".into());
        command.push(h.clone().into_os_string());
    }
    let settings = sidecars::Settings { data: data.to_path_buf(), port, path: std::env::var("PATH").unwrap_or_default(), tag: "test".into(), command, bounds: o.bounds };
    let opened = daemon_node::Node::open(
        Settings { data: data.to_path_buf(), port, me: me.clone(), timings: Timings { launch: o.launch, ..Timings::default() } },
        node::schema(),
        |b, chat| {
            let st = node::Node::stand(b, chat, data);
            stand = Some(st);
            Unbuilt { others: st, counter: st, here: node::Node::here_of(&me, &remembered, true) }
        },
        |h| {
            let r = Arc::new(Sidecars::new(settings, h.clone()));
            rt = Some(Arc::clone(&r));
            r
        },
    )?;
    Ok(Up { opened, rt: rt.unwrap(), stand: stand.unwrap(), remembered })
}

/// The ids a case needs, kept in the data directory for a daemon started on it again.
#[derive(Clone)]
struct Names {
    intent: IntentId,
    lead: AgentId,
    x: Option<AgentId>,
    page: PageMachine,
}

impl Names {
    fn write(&self, data: &Path) {
        let v = json!({"intent": self.intent.as_str(), "lead": self.lead.as_str(), "x": self.x.as_ref().map(|x| x.as_str().to_owned()), "page": self.page.n, "page_machine": self.page.machine.as_str()});
        std::fs::write(data.join("names.json"), v.to_string()).unwrap();
    }

    fn read(data: &Path) -> Names {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(data.join("names.json")).unwrap()).unwrap();
        let s = |k: &str| v[k].as_str().unwrap().to_owned();
        Names {
            intent: IntentId::parse(&s("intent")).unwrap(),
            lead: AgentId::parse(&s("lead")).unwrap(),
            x: v["x"].as_str().map(|x| AgentId::parse(x).unwrap()),
            page: PageMachine { n: v["page"].as_i64().unwrap(), machine: node::mid(&s("page_machine")) },
        }
    }
}

/// One case's daemon in this process, its world and its guard.
struct Case {
    data: PathBuf,
    port: u16,
    rt: Arc<Sidecars>,
    node: Option<daemon_node::Node>,
    n: node::Node,
    names: Names,
    /// The case's own directory, removed last.
    _dir: Option<tempfile::TempDir>,
}

impl Drop for Case {
    fn drop(&mut self) {
        // The daemon first: a running consumer would start the next generation of what the
        // guard ends.
        if let Some(mut n) = self.node.take() {
            n.stop();
        }
        end_all(&self.data);
    }
}

impl Case {
    /// A daemon in this process over a new data directory, its team's lead up and its worker
    /// `x` started by the lead and idle.
    fn new() -> Case {
        Case::with(Opts::default())
    }

    fn with(o: Opts) -> Case {
        let mut c = Case::lead(o.clone());
        c.start_x();
        c
    }

    /// The same, before the worker: the lead up.
    fn lead(o: Opts) -> Case {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let port = free_port();
        let up = open(&data, port, &o).unwrap();
        Case::build(up, data, port, Some(dir), true)
    }

    /// The world over a daemon put together and not started, then started. `moves`: every
    /// change of a delivery's state is logged behind the module's back, by triggers the store
    /// will not open with again (a case whose daemon is started again has none).
    fn build(up: Up, data: PathBuf, port: u16, dir: Option<tempfile::TempDir>, moves: bool) -> Case {
        let parts = up.opened.parts();
        let n = node::Node::over(tempfile::tempdir_in(&data).unwrap(), node::mid(node::A), parts.b, parts.chat, up.stand, Arc::clone(&up.remembered));
        if moves {
            n.raw()
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS stand_moves(seq INTEGER PRIMARY KEY, thing TEXT NOT NULL, to_state TEXT NOT NULL);
                 CREATE TRIGGER IF NOT EXISTS stand_moved_in AFTER INSERT ON delivery BEGIN INSERT INTO stand_moves(thing, to_state) VALUES (new.thing_id, new.state); END;
                 CREATE TRIGGER IF NOT EXISTS stand_moved AFTER UPDATE OF state ON delivery WHEN old.state IS NOT new.state BEGIN INSERT INTO stand_moves(thing, to_state) VALUES (new.thing_id, new.state); END;",
            )
            .unwrap();
        }
        let w = World::on(n);
        let exe = std::env::current_exe().unwrap().display().to_string();
        let detected: Vec<Detected> = ["codex", "claude"].iter().map(|h| Detected { harness: (*h).into(), path: exe.clone(), version: Some("0.1".into()), models: None }).collect();
        agents::record_harnesses(w.n.b, &w.n.me, &detected).unwrap();
        let intent = w.intent("process");
        w.work().delegate(&w.mc, &intent, &w.n.me, None, None).unwrap();
        let lead = w.work().start_team(&node::Calling::workriver(), &intent).unwrap().expect("X1 starts the team");
        // The project's place on this machine, where its agents work.
        std::fs::create_dir_all(workriver::projects::project_dir(&data, &w.project)).unwrap();
        // Only the team runs here: the manager was closed by the user, at a try no start
        // since has passed.
        w.n.set_life(&w.manager.id, "closed", true, Some(i64::from(u32::MAX)));
        let page = w.n.remembered.lock().unwrap().clone().unwrap();
        let World { n, .. } = w;
        let node = up.opened.start().unwrap();
        let c = Case { data: data.clone(), port, rt: up.rt, node: Some(node), n, names: Names { intent, lead: lead.clone(), x: None, page }, _dir: dir };
        c.until("the lead is up", || c.state(&lead) == AgentState::Idle);
        c.names.write(&data);
        c
    }

    fn parts(&self) -> daemon_node::Parts {
        self.node.as_ref().unwrap().parts()
    }

    fn b(&self) -> &'static Sqlite {
        self.n.b
    }

    fn side(&self) -> Side {
        Side::Machine(self.n.me.clone())
    }

    fn x(&self) -> AgentId {
        self.names.x.clone().expect("the worker is started")
    }

    /// The lead starts its worker `x` (T16); it comes up idle.
    fn start_x(&mut self) {
        let work = self.data.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let new = NewWorker { name: "x".into(), harness: "codex".into(), model: None, dir: Some(work.display().to_string()) };
        let x = self.parts().agents.start_worker(&self.tl(), &self.names.intent, &new).unwrap();
        self.names.x = Some(x.clone());
        self.names.write(&self.data);
        self.until("the worker is up", || self.state(&x) == AgentState::Idle);
    }

    /// The lead's caller, for its present generation.
    fn tl(&self) -> node::Calling {
        self.n.caller_of(&self.n.stand_agent(&self.names.lead))
    }

    fn agent(&self, a: &AgentId) -> agents::Agent {
        self.b().read(|v| agents::agent(self.b(), v, a)).unwrap().unwrap()
    }

    fn state(&self, a: &AgentId) -> AgentState {
        self.agent(a).state
    }

    /// The delivery of `t`, once it arrived (a message arrives at the consumer's pass).
    fn delivery(&self, t: &ThingId) -> Delivery {
        let d = self.parts().deliveries;
        until(&format!("the delivery of {t}"), || self.b().read(|v| d.delivery(v, &self.side(), t)).unwrap())
    }

    fn dstate(&self, t: &ThingId) -> (State, Option<Reason>) {
        let d = self.delivery(t);
        (d.state, d.reason)
    }

    /// The states a delivery went through, in order.
    fn moves(&self, t: &ThingId) -> Vec<String> {
        let raw = self.n.raw();
        let mut st = raw.prepare("SELECT to_state FROM stand_moves WHERE thing = ?1 ORDER BY seq").unwrap();
        st.query_map([t.as_str()], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    }

    /// The one delivery of `kind` for agent `a`.
    fn thing_of(&self, kind: &str, a: &AgentId) -> ThingId {
        let raw = self.n.raw();
        let t: String = raw.query_row("SELECT thing_id FROM delivery WHERE kind = ?1 AND agent_id = ?2", [kind, a.as_str()], |r| r.get(0)).unwrap();
        ThingId::parse(&t).unwrap()
    }

    fn until(&self, what: &str, mut f: impl FnMut() -> bool) {
        let end = Instant::now() + BOUND;
        while !f() {
            if Instant::now() > end {
                panic!("waited {BOUND:?} for: {what}\n{}", self.dump());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// What a failed wait shows: every agent's row and the tail of its sidecar's log.
    fn dump(&self) -> String {
        let raw = self.n.raw();
        let mut st = raw.prepare("SELECT id, role, generation, turn, state, start_error FROM agent").unwrap();
        let rows: Vec<String> = st
            .query_map([], |r| Ok(format!("{} {} g{} t{} {} {:?}", r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?, r.get::<_, Option<String>>(5)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let mut out = rows.join("\n");
        let mut st = raw.prepare("SELECT thing_id, kind, state, reason, agent_id, generation FROM delivery").unwrap();
        let ds: Vec<String> = st
            .query_map([], |r| Ok(format!("{} {} {} {:?} {:?} {:?}", r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, Option<i64>>(5)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        out.push_str(&format!("\ndeliveries:\n{}", ds.join("\n")));
        if let Ok(dirs) = std::fs::read_dir(self.data.join("agents")) {
            for d in dirs.flatten() {
                let harness = std::fs::read_to_string(d.path().join("harness.log")).unwrap_or_default();
                out.push_str(&format!("\n--- harness read:\n{harness}"));
                let log = std::fs::read_to_string(d.path().join("sidecar.log")).unwrap_or_default();
                let tail: Vec<&str> = log.lines().rev().take(15).collect();
                out.push_str(&format!("\n--- {}\n{}", d.path().display(), tail.into_iter().rev().collect::<Vec<_>>().join("\n")));
            }
        }
        out
    }

    /// The lead posts `text` to `to` in the team's channel (the worker's harness reads it as
    /// its script).
    fn post(&self, to: &AgentId, text: &str) -> MessageId {
        self.post_as(Who::Agent { id: self.names.lead.clone(), role: Role::Teamlead }, Recipient::Agent(to.clone()), text)
    }

    fn post_as(&self, who: Who, to: Recipient, text: &str) -> MessageId {
        let n = &self.n;
        let hub = n.b.read(|v| access::chat::hub(n.b, v)).unwrap();
        let scope = Scope { who, read: Places::All, post: Places::All, hub };
        let place = Place { channel: Channel::Intent(self.names.intent.clone()), root: None };
        let side = self.side();
        let routing = Routing { side: (to != Recipient::Human).then(|| side.clone()), recipient: Some(to), ord: None };
        n.b.write(&side, |u| n.chat.post(u, &scope, place.clone(), text, routing.clone(), AuthorTurn(None), None).map_err(access::Error::from)).unwrap()
    }

    /// The handle's `More`, as a route puts it after it recorded an order.
    fn more(&self, agents: impl IntoIterator<Item = AgentId>) {
        self.node.as_ref().unwrap().handle().put(Event::More { agents: agents.into_iter().collect() });
    }

    /// An answer to request `request` of `a`, as `inputs` will arrive it.
    fn answer(&self, a: &AgentId, request: u64) -> ThingId {
        let card = self.post_as(Who::System, Recipient::Human, "approve?");
        let new = NewThing {
            order: Order::Answer { request, card },
            thing: ThingId::new(),
            origin: Origin::Row,
            by: Sender::User,
            project: self.agent(a).project,
            intent: Some(self.names.intent.clone()),
            agent: a.clone(),
            generation: self.agent(a).generation,
        };
        let d = self.parts().deliveries;
        let done = self.b().write(&self.side(), |u| d.arrive(u, &new)).unwrap();
        self.more(done.more);
        new.thing
    }

    fn dir(&self, a: &AgentId) -> PathBuf {
        self.data.join("agents").join(a.as_str())
    }

    /// What the agent's harness read, one entry a line.
    fn received(&self, a: &AgentId) -> Vec<String> {
        std::fs::read_to_string(self.dir(a).join("harness.log")).unwrap_or_default().lines().map(str::to_owned).collect()
    }

    fn read_of(&self, a: &AgentId, t: &str) -> usize {
        self.received(a).iter().filter(|l| l.starts_with("whole") && l.contains(&format!("\"t\":\"{t}\""))).count()
    }

    fn prompts_of(&self, a: &AgentId, action: &str) -> usize {
        self.received(a).iter().filter(|l| l.starts_with("whole") && l.contains("\"t\":\"prompt\"") && l.contains(action)).count()
    }

    /// How far the daemon applied the agent's file: (generation, seq).
    fn position(&self, a: &AgentId) -> Option<(u32, u64)> {
        let raw = self.n.raw();
        raw.query_row("SELECT generation, seq FROM agent_position WHERE agent_id = ?1", [a.as_str()], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)? as u64))).ok()
    }

    fn passes(&self) -> u64 {
        self.node.as_ref().unwrap().passes()
    }

    /// Two passes of the consumer more than now: what was in the queue was handled.
    /// That `f` holds all the time the test looks (`LOOK`): what must not happen is looked
    /// for long enough for the daemon's `more`, the sidecar's `take` and a hand to go round.
    fn holds(&self, what: &str, mut f: impl FnMut() -> bool) {
        let end = Instant::now() + LOOK;
        while Instant::now() < end {
            assert!(f(), "no longer so: {what}\n{}", self.dump());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn settle(&self) {
        let p = self.passes();
        self.node.as_ref().unwrap().handle().changed();
        self.until("two passes", || self.passes() >= p + 2 || {
            self.node.as_ref().unwrap().handle().changed();
            false
        });
    }

    /// A sidecar token of `a`'s present generation (as a launch issues one).
    fn sidecar_token(&self, a: &AgentId) -> String {
        let bound = Bound::Sidecar { agent: a.clone(), generation: self.agent(a).generation };
        self.b().write(&self.side(), |u| access::issue(self.b(), u, &bound)).unwrap().expose().to_string()
    }

    fn agent_token(&self, a: &AgentId) -> String {
        self.n.agent_token(&self.n.stand_agent(a))
    }
}

fn thing(m: &MessageId) -> ThingId {
    ThingId::parse(m.as_str()).unwrap()
}

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + BOUND;
    loop {
        if let Some(t) = f() {
            return t;
        }
        if Instant::now() > end {
            panic!("waited {BOUND:?} for: {what}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A port nothing listens on now, chosen by the system; never 47820.
fn free_port() -> u16 {
    loop {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        if p != 47820 {
            return p;
        }
    }
}

// ---- processes ---------------------------------------------------------------------------

/// A process named by its pid and start time, alive with that start time.
fn alive(pid: u32, start: u64) -> bool {
    workriver_sidecar::process::start(pid) == Some(start)
}

/// The sidecar of `dir` and its start time, as its role wrote them.
fn sidecar_of(dir: &Path) -> Option<(u32, u64)> {
    let t = std::fs::read_to_string(dir.join("sidecar.pid")).ok()?;
    let mut p = t.split_whitespace();
    Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?))
}

/// The harness of `dir`, as its sidecar recorded it.
fn harness_of(dir: &Path) -> Option<(u32, u64)> {
    let h = HarnessFile::read(dir)?;
    Some((h.pid?, h.start?))
}

/// Every sidecar and harness under `data`, ended by pid and start time (each read again just
/// before the signal), and waited for.
fn end_all(data: &Path) {
    let Ok(dirs) = std::fs::read_dir(data.join("agents")) else { return };
    let mut ended = Vec::new();
    for d in dirs.flatten() {
        for p in [sidecar_of(&d.path()), harness_of(&d.path())].into_iter().flatten() {
            if alive(p.0, p.1) {
                // SAFETY: a signal to a process this case started, named by pid and start time.
                unsafe { libc::kill(p.0 as i32, libc::SIGKILL) };
                ended.push(p);
            }
        }
    }
    let end = Instant::now() + BOUND;
    while ended.iter().any(|p| alive(p.0, p.1)) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    let left: Vec<_> = ended.iter().filter(|p| alive(p.0, p.1)).collect();
    assert!(left.is_empty(), "processes left behind: {left:?}");
}

/// A daemon in a process of its own, ended by its guard.
struct DaemonProcess {
    child: Option<Child>,
    start: u64,
}

impl DaemonProcess {
    fn spawn(data: &Path, port: u16, world: Option<&str>) -> DaemonProcess {
        std::fs::create_dir_all(data).unwrap();
        let log = std::fs::OpenOptions::new().create(true).append(true).open(data.with_extension("daemon.log")).unwrap();
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.arg("--daemon").arg(data).arg(port.to_string());
        if let Some(w) = world {
            c.args(["--world", w]);
        }
        let child = c.stdin(Stdio::null()).stdout(log.try_clone().unwrap()).stderr(log).spawn().unwrap();
        let start = until("the daemon's start time", || workriver_sidecar::process::start(child.id()));
        DaemonProcess { child: Some(child), start }
    }

    fn kill(&mut self) {
        if let Some(mut c) = self.child.take() {
            if alive(c.id(), self.start) {
                // SAFETY: the child this guard started, named by pid and start time.
                unsafe { libc::kill(c.id() as i32, libc::SIGKILL) };
            }
            let _ = c.wait();
        }
    }
}

impl Drop for DaemonProcess {
    fn drop(&mut self) {
        self.kill();
    }
}

/// The HTTP status `GET /api/sidecar` answers with this token, as an upgrade.
fn upgrade_status(port: u16, token: Option<&str>) -> u16 {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(BOUND)).unwrap();
    let auth = token.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
    write!(s, "GET /api/sidecar HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n").unwrap();
    let mut buf = [0u8; 64];
    let n = s.read(&mut buf).unwrap();
    let head = String::from_utf8_lossy(&buf[..n]).into_owned();
    head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or_else(|| panic!("no status in {head:?}"))
}

// ---- the cases ---------------------------------------------------------------------------

/// E1: a message for a started agent.
fn e1() {
    let c = Case::new();
    let x = c.x();
    let m = thing(&c.post(&x, "reply"));
    c.until("the message's effect", || c.dstate(&m).0 == State::Effect);
    let action = c.delivery(&m).action();
    assert_eq!(c.prompts_of(&x, &action), 1, "{:?}", c.received(&x));
    let moves = c.moves(&m);
    for s in ["handed", "taken", "effect"] {
        assert!(moves.iter().any(|m| m == s), "{moves:?}");
    }
    c.until("the worker idle again", || c.state(&x) == AgentState::Idle);
    assert_eq!(c.agent(&x).turn, 1);
    // The positions are at the file's head.
    let head = workriver_sidecar::file::Reader::open(&c.dir(&x).join("output.sqlite")).unwrap().head().unwrap();
    c.until("the position at the file's head", || c.position(&x) == Some((1, head)));
}

/// E2: an answer to a request the fake harness opened.
fn e2() {
    let c = Case::new();
    let x = c.x();
    let m = thing(&c.post(&x, "ask"));
    c.until("the request is open", || c.state(&x) == AgentState::Blocked);
    let request = request_of(&c, &x);
    let a = c.answer(&x, request);
    c.until("the answer's effect", || c.dstate(&a).0 == State::Effect);
    assert_eq!(c.read_of(&x, "answer"), 1, "{:?}", c.received(&x));
    c.until("the worker idle again", || c.state(&x) == AgentState::Idle);
    assert!(settled(&c, &x, request), "the request is settled");
    c.until("the message's end", || c.dstate(&m).0 == State::Effect);
}

/// The `seq` of the last request the agent's harness opened, from its file.
fn request_of(c: &Case, a: &AgentId) -> u64 {
    rows(c, a).iter().rev().find(|r| r.kind == "request").map(|r| r.seq).expect("a request row")
}

fn settled(c: &Case, a: &AgentId, request: u64) -> bool {
    rows(c, a).iter().any(|r| r.kind == "settled" && r.body["request"] == request)
}

fn rows(c: &Case, a: &AgentId) -> Vec<workriver_sidecar::file::Row> {
    use workriver_sidecar::file::{Page, Read, Reader};
    let rd = Reader::open(&c.dir(a).join("output.sqlite")).unwrap();
    rd.read(&Read { raw: false, ..Read::page(Page::After(0), 500) }).unwrap().into_iter().filter_map(|i| i.row().cloned()).collect()
}

/// E3: a teamlead's stop of a turn that runs.
fn e3() {
    let c = Case::new();
    let x = c.x();
    let m = thing(&c.post(&x, "hold"));
    c.until("the message is taken", || c.dstate(&m).0 == State::Taken);
    let a = c.agent(&x);
    let (stopping, more) = c.parts().agents.stop_turn(&c.tl(), &x, a.generation, a.turn).unwrap();
    assert!(matches!(stopping, agents::Stopping::Waits(_)), "{stopping:?}");
    c.more(more);
    let s = c.thing_of("stop", &x);
    c.until("the stop's effect", || c.dstate(&s).0 == State::Effect);
    assert_eq!(c.read_of(&x, "stop"), 1, "{:?}", c.received(&x));
    c.until("the message's end", || c.dstate(&m).0 == State::NoEffect);
    assert_eq!(c.dstate(&m).1, Some(Reason::Stopped));
    c.until("the worker idle again", || c.state(&x) == AgentState::Idle);
}

/// E3a: a stop given before the harness has named its turn (decision 137).
fn e3a() {
    let c = Case::new();
    let x = c.x();
    let m = thing(&c.post(&x, "late"));
    let action = c.delivery(&m).action();
    c.until("the prompt is read", || c.prompts_of(&x, &action) == 1);
    c.until("the worker is working", || c.state(&x) == AgentState::Working);
    let a = c.agent(&x);
    assert_eq!(a.turn, 1, "the span began at the write");
    let (stopping, more) = c.parts().agents.stop_turn(&c.tl(), &x, a.generation, a.turn).unwrap();
    assert!(matches!(stopping, agents::Stopping::Waits(_)), "{stopping:?}");
    c.more(more);
    let s = c.thing_of("stop", &x);
    // Before the release: the stop waits and nothing of it reached the harness.
    c.holds("the stop waits, never handed, the message handed, the row working", || {
        c.dstate(&s).0 == State::Waiting && !c.moves(&s).iter().any(|m| m == "handed") && c.read_of(&x, "stop") == 0 && c.dstate(&m).0 == State::Handed && c.state(&x) == AgentState::Working
    });
    // The harness names its turn: the stop is handed and carried out, once.
    std::fs::write(c.dir(&x).join("release"), "").unwrap();
    c.until("the stop's effect", || c.dstate(&s).0 == State::Effect);
    assert_eq!(c.read_of(&x, "stop"), 1, "{:?}", c.received(&x));
    c.until("the message's end", || c.dstate(&m).0 == State::NoEffect);
    assert_eq!(c.dstate(&m).1, Some(Reason::Stopped));
    assert!(c.moves(&m).iter().any(|s| s == "taken"), "{:?}", c.moves(&m));
}

/// E3b: the harness never answers (`silent`), a stop given, then a close.
fn e3b() {
    let c = Case::new();
    let x = c.x();
    let m = thing(&c.post(&x, "silent"));
    let action = c.delivery(&m).action();
    c.until("the prompt is read", || c.prompts_of(&x, &action) == 1);
    c.until("the worker is working", || c.state(&x) == AgentState::Working);
    let a = c.agent(&x);
    let (_, more) = c.parts().agents.stop_turn(&c.tl(), &x, a.generation, a.turn).unwrap();
    c.more(more);
    let s = c.thing_of("stop", &x);
    c.holds("the stop waits and nothing is written", || c.dstate(&s).0 == State::Waiting && c.read_of(&x, "stop") == 0);
    let (_, more) = c.parts().agents.close(&c.tl(), &x, a.generation).unwrap();
    c.more(more);
    c.until("the row closed", || c.state(&x) == AgentState::Closed);
    assert_eq!(c.dstate(&s), (State::Moot, Some(Reason::AgentClosed)));
    assert_eq!(c.dstate(&m).0, State::Unknown);
    assert_eq!(c.read_of(&x, "stop"), 0, "{:?}", c.received(&x));
}

/// E4: a teamlead's close of a running agent.
fn e4() {
    let c = Case::new();
    let x = c.x();
    let first = thing(&c.post(&x, "hold"));
    c.until("the first is taken", || c.dstate(&first).0 == State::Taken);
    let second = thing(&c.post(&x, "reply"));
    c.settle();
    assert_eq!(c.dstate(&second).0, State::Waiting, "one message at a time");
    let dir = c.dir(&x);
    let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
    let token = c.sidecar_token(&x);
    assert_eq!(upgrade_status(c.port_of(), Some(&token)), 101, "the token's own generation is let in before the close");
    let g = c.agent(&x).generation;
    let (_, more) = c.parts().agents.close(&c.tl(), &x, g).unwrap();
    c.more(more);
    c.until("the row closed", || c.state(&x) == AgentState::Closed);
    assert!(c.agent(&x).accounted(), "the close's outcome is recorded");
    let close = c.thing_of("close", &x);
    c.until("the close's effect", || c.dstate(&close).0 == State::Effect);
    assert_eq!(c.dstate(&second), (State::Moot, Some(Reason::AgentClosed)));
    c.until("the sidecar and the harness gone", || !alive(sidecar.0, sidecar.1) && !alive(harness.0, harness.1));
    c.until("the instance lock free", || workriver_sidecar::host::lock::try_once(&dir).is_ok());
    assert_eq!(upgrade_status(c.port_of(), Some(&token)), 401);
}

/// E5: a close that arrived while the agent was `starting`.
fn e5() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let work = c.data.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let new = NewWorker { name: "x".into(), harness: "codex".into(), model: None, dir: Some(work.display().to_string()) };
    let x = c.parts().agents.start_worker(&c.tl(), &c.names.intent, &new).unwrap();
    c.names.x = Some(x.clone());
    c.until("its sidecar is started and holds", || sidecar_of(&c.dir(&x)).is_some());
    assert_eq!(c.state(&x), AgentState::Starting);
    let (accepted, more) = c.parts().agents.close(&c.tl(), &x, c.agent(&x).generation).unwrap();
    assert_eq!(accepted, agents::CloseAccepted::Waits);
    c.more(more);
    std::fs::remove_file(&hold).unwrap();
    c.until("the row closed", || c.state(&x) == AgentState::Closed);
    assert!(harness_of(&c.dir(&x)).is_none(), "no harness was started");
    assert!(c.received(&x).is_empty(), "{:?}", c.received(&x));
}

impl Case {
    fn port_of(&self) -> u16 {
        self.port
    }
}

/// R1: the daemon's process killed while a turn runs, and a daemon started on that directory
/// and port.
fn r1() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let port = free_port();
    let mut d = DaemonProcess::spawn(&data, port, Some("hold"));
    let ready = data.join("ready");
    let m = until("the first daemon's world and its message", || std::fs::read_to_string(&ready).ok().filter(|s| !s.is_empty()));
    let m = ThingId::parse(&m).unwrap();
    let names = Names::read(&data);
    let x = names.x.clone().unwrap();
    let xdir = data.join("agents").join(x.as_str());
    let raw = || workriver_store::rusqlite::Connection::open_with_flags(data.join("workriver.sqlite"), workriver_store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let state_of = |t: &ThingId| raw().query_row("SELECT state FROM delivery WHERE thing_id = ?1", [t.as_str()], |r| r.get::<_, String>(0)).ok();
    until("the message taken", || (state_of(&m).as_deref() == Some("taken")).then_some(()));
    let (sidecar, harness) = (sidecar_of(&xdir).unwrap(), harness_of(&xdir).unwrap());
    let g: u32 = raw().query_row("SELECT generation FROM agent WHERE id = ?1", [x.as_str()], |r| r.get(0)).unwrap();
    d.kill();
    // A daemon on that directory and port.
    let up = open(&data, port, &Opts::default()).unwrap_or_else(|e| panic!("{e:#}"));
    *up.remembered.lock().unwrap() = Some(names.page.clone());
    let parts = up.opened.parts();
    let n = node::Node::over(tempfile::tempdir_in(&data).unwrap(), node::mid(node::A), parts.b, parts.chat, up.stand, Arc::clone(&up.remembered));
    let node = up.opened.start().unwrap();
    let c = Case { data: data.clone(), port, rt: up.rt, node: Some(node), n, names, _dir: Some(dir) };
    c.until("both sidecars bound again", || c.rt.connections() == 2 && c.state(&x) == AgentState::Working);
    let until_t = Instant::now() + Duration::from_millis(500);
    while Instant::now() < until_t {
        let a = c.agent(&x);
        assert!(!matches!(a.state, AgentState::Stopped | AgentState::Closed), "{:?}", a.state);
        assert_eq!(a.generation, g);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(alive(sidecar.0, sidecar.1) && alive(harness.0, harness.1), "the same processes");
    assert_eq!(sidecar_of(&xdir), Some(sidecar));
    let action = c.delivery(&m).action();
    assert_eq!(c.prompts_of(&x, &action), 1);
    assert_eq!(c.dstate(&m).0, State::Taken);
}

/// R3: a second daemon on the directory of a running one.
fn r3() {
    let c = Case::new();
    let mut d = DaemonProcess::spawn(&c.data, free_port(), None);
    let mut child = d.child.take().unwrap();
    let status = until("the second daemon's exit", || child.try_wait().unwrap());
    assert_eq!(status.code(), Some(3));
    let log = std::fs::read_to_string(c.data.with_extension("daemon.log")).unwrap();
    assert!(log.contains("another daemon runs"), "{log}");
    // The first is untouched: its worker still takes a message.
    let m = thing(&c.post(&c.x(), "reply"));
    c.until("the message's effect", || c.dstate(&m).0 == State::Effect);
}

/// A1: the entry's refusals before the upgrade.
fn a1() {
    let c = Case::new();
    let x = c.x();
    assert_eq!(upgrade_status(c.port_of(), None), 401);
    assert_eq!(upgrade_status(c.port_of(), Some("not-a-token")), 401);
    assert_eq!(upgrade_status(c.port_of(), Some(&c.agent_token(&x))), 401, "an agent's token");
    // The control: a sidecar's token of a live generation is upgraded.
    assert_eq!(upgrade_status(c.port_of(), Some(&c.sidecar_token(&x))), 101);
}

/// C1: every connection cut, no process killed.
fn c1() {
    let c = Case::new();
    let x = c.x();
    let lead = c.names.lead.clone();
    let (gx, gl) = (c.agent(&x).generation, c.agent(&lead).generation);
    let p = sidecar_of(&c.dir(&x)).unwrap();
    c.rt.hang_up_all();
    c.until("both bound again", || c.rt.connections() == 2);
    c.settle();
    for (a, g) in [(&x, gx), (&lead, gl)] {
        let r = c.agent(a);
        assert_eq!(r.generation, g, "no generation claimed");
        assert!(!matches!(r.state, AgentState::Stopped | AgentState::Closed), "{:?}", r.state);
    }
    assert!(alive(p.0, p.1));
    let m = thing(&c.post(&x, "reply"));
    c.until("the message's effect", || c.dstate(&m).0 == State::Effect);
    let action = c.delivery(&m).action();
    assert_eq!(c.prompts_of(&x, &action), 1);
}

/// L1: a sidecar that never says `hello`: the launch deadline ends it.
fn l1() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), launch: Duration::from_secs(2), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let work = c.data.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let new = NewWorker { name: "x".into(), harness: "codex".into(), model: None, dir: Some(work.display().to_string()) };
    let x = c.parts().agents.start_worker(&c.tl(), &c.names.intent, &new).unwrap();
    c.names.x = Some(x.clone());
    c.until("its sidecar is started", || sidecar_of(&c.dir(&x)).is_some());
    let p = sidecar_of(&c.dir(&x)).unwrap();
    c.until("the launch failed", || c.state(&x) == AgentState::Stopped);
    assert!(c.agent(&x).start_error.is_some(), "{:?}", c.agent(&x));
    assert!(!alive(p.0, p.1), "the runtime killed it");
    assert_eq!(c.agent(&x).generation, 1, "nothing claimed again");
    std::fs::remove_file(&hold).unwrap();
}

/// K1: a sidecar killed while a turn runs, of an agent workriver recovers (the teamlead).
fn k1() {
    let c = Case::new();
    let lead = c.names.lead.clone();
    let x = c.x();
    let g = c.agent(&lead).generation;
    let from_x = || Who::Agent { id: x.clone(), role: Role::Worker };
    let first = thing(&c.post_as(from_x(), Recipient::Agent(lead.clone()), "hold"));
    c.until("the first is taken", || c.dstate(&first).0 == State::Taken);
    let second = thing(&c.post_as(from_x(), Recipient::Agent(lead.clone()), "reply"));
    c.settle();
    assert_eq!(c.dstate(&second).0, State::Waiting, "one message at a time");
    let dir = c.dir(&lead);
    let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
    // SAFETY: the sidecar this case's daemon started, named by pid and start time.
    assert!(alive(sidecar.0, sidecar.1));
    unsafe { libc::kill(sidecar.0 as i32, libc::SIGKILL) };
    c.until("the harness gone with its sidecar", || !alive(harness.0, harness.1));
    c.until("the next generation up", || c.agent(&lead).generation == g + 1 && c.state(&lead) == AgentState::Idle);
    assert_eq!(c.dstate(&first).0, State::Unknown, "what was taken by the dead generation");
    let action = c.delivery(&first).action();
    assert_eq!(c.prompts_of(&lead, &action), 1, "not given again");
    c.until("the one that waited is given to the next", || c.dstate(&second).0 == State::Effect);
    let action = c.delivery(&second).action();
    assert_eq!(c.prompts_of(&lead, &action), 1);
}

/// C2: a sidecar stopped past the silence bound, then continued.
fn c2() {
    let c = Case::new();
    let x = c.x();
    let g = c.agent(&x).generation;
    let p = sidecar_of(&c.dir(&x)).unwrap();
    // SAFETY: the sidecar this case's daemon started, named by pid and start time.
    unsafe { libc::kill(p.0 as i32, libc::SIGSTOP) };
    c.until("the row lost", || c.state(&x) == AgentState::Lost);
    unsafe { libc::kill(p.0 as i32, libc::SIGCONT) };
    c.until("bound again", || c.state(&x) == AgentState::Idle);
    assert_eq!(c.agent(&x).generation, g);
    assert!(alive(p.0, p.1));
    let m = thing(&c.post(&x, "reply"));
    c.until("the message's effect", || c.dstate(&m).0 == State::Effect);
}

/// The cases, by name.
const CASES: &[(&str, fn())] = &[("e1", e1), ("e2", e2), ("e3", e3), ("e3a", e3a), ("e3b", e3b), ("e4", e4), ("e5", e5), ("r1", r1), ("r3", r3), ("a1", a1), ("c1", c1), ("c2", c2), ("k1", k1), ("l1", l1)];

fn cases(args: &[String]) -> i32 {
    let filters: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    let chosen: Vec<_> = CASES.iter().filter(|(n, _)| filters.is_empty() || filters.iter().any(|f| n.contains(f.as_str()))).collect();
    println!("running {} cases", chosen.len());
    let mut failed = Vec::new();
    for (name, f) in chosen {
        let t = Instant::now();
        let r = std::panic::catch_unwind(f);
        println!("test {name} ... {} ({:.1} s)", if r.is_ok() { "ok" } else { "FAILED" }, t.elapsed().as_secs_f64());
        if r.is_err() {
            failed.push(*name);
        }
    }
    println!("\ntest result: {}. {} failed: {failed:?}", if failed.is_empty() { "ok" } else { "FAILED" }, failed.len());
    i32::from(!failed.is_empty())
}
