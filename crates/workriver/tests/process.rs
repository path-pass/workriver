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
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use node::procs::{alive, unended};
use node::world::World;
use serde_json::json;
use workriver::access::{self, Bound, Role};
use workriver::agents::sidecars::{self, Attach, Authenticate, Bounds, Sidecars};
use workriver::agents::{self, ActionId, AgentState, ChildId, Conn, Detected, Event, Fail, Handle, Killed, Launch, NewWorker, OBSERVE_AGAIN, Observed, Runtime, SweepTarget, Timings};
use workriver::delivery::{Delivery, NewThing, Order, Origin, Reason, Sender, State};
use workriver::ids::{AgentId, IntentId, MessageId, ThingId};
use workriver::node::{self as daemon_node, Opened, Settings, Unbuilt};
use workriver::projects::PageMachine;
use workriver_chat::{AuthorTurn, Channel, Place, Places, Recipient, Routing, Scope, Who};
use workriver_sidecar::file::{Evidence, Notices};
use workriver_sidecar::launch::HarnessFile;
use workriver_sidecar::protocol::FromDaemon;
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
        Some("--fake-harness") => {
            // A harness that makes a file and a directory in its working directory, as a
            // harness does in the user's project, when the case asks for it there.
            if Path::new("make-here").is_file() {
                std::fs::write("made-file", "").unwrap();
                std::fs::create_dir("made-dir").unwrap();
            }
            program::fake_harness()
        }
        Some("--host") => host(&args[2..]),
        Some("--shape") => program::shape(&args[2..]),
        Some("--daemon") => daemon(&args[2..]),
        Some("--named") => named(&args[2..]),
        Some("--linger") => linger(Path::new(&args[2])),
        Some("--auto-reap") => auto_reap(&args[2..]),
        Some("--alone") => alone(),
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
    if let Some(start) = workriver_sidecar::process::start(me) {
        let _ = std::fs::write(dir.join("sidecar.pid"), format!("{me} {start}"));
    }
    let data = dir.parent().and_then(Path::parent).expect("the data directory").to_path_buf();
    let generation = serde_json::from_slice::<serde_json::Value>(&std::fs::read(dir.join("launch.json")).unwrap_or_default()).ok().and_then(|v| v["generation"].as_u64()).unwrap_or(0);
    // SAFETY: one thread runs in this process yet.
    unsafe {
        // The script `spawn` (sidecar.md 14.1.2): its shapes in `shapes`, what it started in
        // `spawned-<generation>`; another agent's marker for `both:agent` when the case names one.
        std::env::set_var("FAKE_SPAWN", dir.join("shapes"));
        std::env::set_var("FAKE_SPAWNED", dir.join(format!("spawned-{generation}")));
        if let Ok(other) = std::fs::read_to_string(data.join("other-agent")) {
            std::env::set_var("FAKE_OTHER_AGENT", other.trim());
        }
        // Its loop holds while `freeze-<generation>` exists (the case's `freeze`).
        std::env::set_var(workriver_sidecar::host::FAIL, "files");
        std::env::set_var("FAKE_END", data.join("end"));
        std::env::set_var("FAKE_LOG", dir.join("harness.log"));
        std::env::set_var("FAKE_RELEASE", dir.join("release"));
        std::env::set_var("FAKE_DOWN", dir.join("down"));
        std::env::set_var("FAKE_MUTE", dir.join("mute"));
    }
    // The case's channel to it: `die-<generation>` ends it as a crash would, `end` (the case's
    // cleanup) likewise. Never a signal from the case.
    let (die, end) = (dir.join(format!("die-{generation}")), data.join("end"));
    std::thread::spawn(move || {
        loop {
            if die.exists() || end.exists() {
                let _ = std::fs::remove_file(&die);
                // SAFETY: ends this very process at once, as a crash would.
                unsafe { libc::_exit(137) };
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    // A sentinel of the sidecar's own, held open across exec, when the case asks for one: its
    // harness must not inherit it.
    let sentinel = dir.parent().and_then(Path::parent).map(|d| d.join("sentinel")).filter(|p| p.exists());
    let _held = sentinel.map(|p| {
        let f = std::fs::OpenOptions::new().read(true).open(p).unwrap();
        // SAFETY: clears close-on-exec on a descriptor this role owns.
        assert_eq!(unsafe { libc::fcntl(f.as_raw_fd(), libc::F_SETFD, 0) }, 0);
        f
    });
    if let Some(i) = args.iter().position(|a| a == "--hold") {
        let hold = PathBuf::from(&args[i + 1]);
        let until = Instant::now() + Duration::from_secs(60);
        while hold.exists() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    program::host(&dir, program::lock_fd(args))
}

/// The runtime in a process that reaps its children by itself (`SA_NOCLDWAIT`): its spawn
/// must refuse, since a child it cannot keep waitable cannot be held (0), not start one (1).
fn auto_reap(args: &[String]) -> i32 {
    // SAFETY: one thread runs in this process yet; the action is read, changed and set.
    unsafe {
        let mut a: libc::sigaction = std::mem::zeroed();
        libc::sigaction(libc::SIGCHLD, std::ptr::null(), &mut a);
        a.sa_flags |= libc::SA_NOCLDWAIT;
        libc::sigaction(libc::SIGCHLD, &a, std::ptr::null_mut());
    }
    let data = PathBuf::from(&args[0]);
    let s = sidecars::Settings { data, port: 0, path: String::new(), tag: "test".into(), command: vec!["/usr/bin/true".into()], bounds: Bounds::default(), second: sidecars::Second::none() };
    let rt = Sidecars::new(s, Handle::new());
    let l = Launch {
        agent: AgentId::parse("01a23b33-16aa-7179-b98a-4ee841991f68").unwrap(),
        generation: 1,
        role: Role::Worker,
        project: workriver::ids::ProjectId::parse("01a23b33-16aa-7179-b98a-4ee841991f69").unwrap(),
        intent: None,
        name: "w".into(),
        harness: "codex".into(),
        harness_path: Some("/bin/echo".into()),
        model: None,
        dir: "/".into(),
        approvals: workriver::projects::Approvals::Ask,
        resume: None,
        agent_token: "a".into(),
        sidecar_token: "s".into(),
    };
    match rt.spawn(&l) {
        Err(Fail::Failed(why)) => {
            eprintln!("refused: {why}");
            0
        }
        other => {
            eprintln!("not refused: {other:?}");
            1
        }
    }
}

/// A daemon until it is killed. With `--world <texts>`: it makes the world first, then
/// posts each of the texts (`,` between them) to its worker when it is idle, or, with
/// `--to-lead`, from its worker to the lead; with `--starting` it starts its worker instead
/// with its sidecar held (the file `<data>.hold`) and posts nothing. Then it writes `ready` in
/// the data directory: the things posted, or the worker's id, a line each.
fn daemon(args: &[String]) -> i32 {
    let data = PathBuf::from(&args[0]);
    let port: u16 = args[1].parse().unwrap();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let hold = data.with_extension("hold");
    let o = Opts { hold: Some(hold.clone()), ..Opts::default() };
    let world = args.iter().position(|a| a == "--world").map(|i| args[i + 1].clone());
    let up = match open(&data, port, &o) {
        Ok(up) => up,
        Err(e) => {
            eprintln!("{e:#}");
            return 3;
        }
    };
    match world {
        Some(texts) => {
            let mut c = Case::build(up, data.clone(), port, None, false);
            let ready: Vec<String> = if flag("--starting") {
                std::fs::write(&hold, "").unwrap();
                let x = c.start_x_held();
                vec![x.as_str().to_owned()]
            } else if flag("--gated") {
                // N1: the worker's spawn held after its `launch.json` (until `<data>.go1`), its
                // child after its fork (until `<data>.go2`), its sidecar before its loop (the
                // hold file).
                std::fs::write(&hold, "").unwrap();
                let (written, go1) = (data.with_extension("written"), data.with_extension("go1"));
                let at_written: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                    std::fs::write(&written, "").unwrap();
                    let until = Instant::now() + Duration::from_secs(60);
                    while !go1.exists() && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                });
                c.rt.gate(sidecars::Gates { written: Some(at_written), forked: Some((data.with_extension("forked"), data.with_extension("go2"))), listing: None });
                vec![c.start_x_unwaited().as_str().to_owned()]
            } else {
                c.start_x();
                let x = c.x();
                let lead = c.names.lead.clone();
                texts
                    .split(',')
                    .filter(|t| !t.is_empty())
                    .map(|t| {
                        let m = if flag("--to-lead") { c.post_as(Who::Agent { id: x.clone(), role: Role::Worker }, Recipient::Agent(lead.clone()), t) } else { c.post(&x, t) };
                        thing(&m).as_str().to_owned()
                    })
                    .collect()
            };
            let tmp = data.join("ready.tmp");
            std::fs::write(&tmp, ready.join("\n")).unwrap();
            std::fs::rename(&tmp, data.join("ready")).unwrap();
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

/// What a daemon of its own wrote in `ready`, once it did.
fn ready(data: &Path) -> Vec<String> {
    let text = until("the daemon's world", || std::fs::read_to_string(data.join("ready")).ok());
    text.lines().map(str::to_owned).collect()
}

// ---- the daemon, as the cases put it together ------------------------------------------

#[derive(Clone)]
struct Opts {
    launch: Duration,
    bounds: Bounds,
    /// While this file exists a sidecar does not start its loop.
    hold: Option<PathBuf>,
    /// The pause before a deadline that was not settled comes again.
    again: Duration,
}

impl Default for Opts {
    fn default() -> Opts {
        Opts { launch: Duration::from_secs(120), bounds: Bounds { first: Duration::from_secs(2), ping: Duration::from_millis(500), silence: Duration::from_secs(3), ..Bounds::default() }, hold: None, again: OBSERVE_AGAIN }
    }
}

struct Up {
    opened: Opened,
    rt: Arc<Sidecars>,
    spy: Arc<Spy>,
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
    let spy = Arc::new(Spy::default());
    let mut command = vec![std::env::current_exe().unwrap().into_os_string(), "--host".into()];
    if let Some(h) = &o.hold {
        command.push("--hold".into());
        command.push(h.clone().into_os_string());
    }
    let settings = sidecars::Settings { data: data.to_path_buf(), port, path: std::env::var("PATH").unwrap_or_default(), tag: "test".into(), command, bounds: o.bounds, second: fake_second() };
    let opened = daemon_node::Node::open(
        Settings { data: data.to_path_buf(), port, me: me.clone(), timings: Timings { launch: o.launch, observe_again: o.again, ..Timings::default() }, before_listening: None },
        node::schema(),
        |b, chat| {
            let st = node::Node::stand(b, chat, data);
            stand = Some(st);
            Unbuilt { others: st, work: st, counter: st, here: node::Node::here_of(&me, &remembered, true) }
        },
        |h, _| {
            let r = Arc::new(Sidecars::new(settings, h.clone()));
            rt = Some(Arc::clone(&r));
            let _ = spy.queue.set(h.clone());
            Arc::new(Spied { inner: r, spy: Arc::clone(&spy), handle: h.clone() })
        },
    )?;
    Ok(Up { opened, rt: rt.unwrap(), spy, stand: stand.unwrap(), remembered })
}

/// The fake adapter's second marker (sidecar.md 6.2): what the fake harness starts carries
/// its session in `FAKE_SESSION`.
fn fake_second() -> sidecars::Second {
    sidecars::Second(Arc::new(|_, session| Some(("FAKE_SESSION".into(), session.into()))))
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
    spy: Arc<Spy>,
    node: Option<daemon_node::Node>,
    n: node::Node,
    names: Names,
    /// The case's directory and the owner of its processes, gone last.
    _owner: Option<Owner>,
}

impl Drop for Case {
    fn drop(&mut self) {
        // The daemon first: a running consumer would start the next generation of what the
        // guard ends.
        if let Some(mut n) = self.node.take() {
            n.stop();
        }
        // Its owner, when it has one, ends them as it goes (next).
        if self._owner.is_none() {
            end_all(&self.data);
        }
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
        let owner = Owner::new();
        let data = owner.data.clone();
        let port = free_port();
        let up = open(&data, port, &o).unwrap();
        Case::build(up, data, port, Some(owner), true)
    }

    /// The world over a daemon put together and not started, then started. `moves`: every
    /// change of a delivery's state is logged behind the module's back, by triggers the store
    /// will not open with again (a case whose daemon is started again has none).
    fn build(up: Up, data: PathBuf, port: u16, owner: Option<Owner>, moves: bool) -> Case {
        let parts = up.opened.parts();
        let n = node::Node::over(tempfile::tempdir_in(&data).unwrap(), node::mid(node::A), parts.b, parts.chat, up.stand, Arc::clone(&up.remembered));
        if moves {
            log_moves(&n);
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
        let manager = w.manager.id.clone();
        let page = w.n.remembered.lock().unwrap().clone().unwrap();
        let World { n, .. } = w;
        let node = up.opened.start().unwrap();
        let c = Case { data: data.clone(), port, rt: up.rt, spy: up.spy, node: Some(node), n, names: Names { intent, lead: lead.clone(), x: None, page }, _owner: owner };
        c.until("the lead is up", || c.state(&lead) == AgentState::Idle);
        // The manager closed by the user stays closed: no generation of it is claimed, so no
        // sidecar of it runs or holds a connection, whatever its directory is on this machine.
        let m = c.agent(&manager);
        assert_eq!((m.generation, m.state), (1, AgentState::Closed), "the user's close of the manager stands");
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

    /// The lead starts its worker `x` while sidecars are held (a hold file exists): it stays
    /// `starting`, its sidecar started and waiting before it takes its lock.
    fn start_x_held(&mut self) -> AgentId {
        let x = self.start_x_unwaited();
        self.until("its sidecar is started and holds", || sidecar_of(&self.dir(&x)).is_some());
        x
    }

    /// The lead starts its worker `x`; nothing is waited for.
    fn start_x_unwaited(&mut self) -> AgentId {
        let work = self.data.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let new = NewWorker { name: "x".into(), harness: "codex".into(), model: None, dir: Some(work.display().to_string()) };
        let x = self.parts().agents.start_worker(&self.tl(), &self.names.intent, &new).unwrap();
        self.names.x = Some(x.clone());
        self.names.write(&self.data);
        x
    }

    /// A daemon in this process on the directory and port a daemon of its own left: nothing is
    /// made, the names are read back. `moves`: as in `build` (no daemon opens it after).
    fn again(data: &Path, port: u16, owner: Option<Owner>, o: &Opts, moves: bool) -> Case {
        let up = open(data, port, o).unwrap_or_else(|e| panic!("{e:#}"));
        let names = Names::read(data);
        *up.remembered.lock().unwrap() = Some(names.page.clone());
        let parts = up.opened.parts();
        let n = node::Node::over(tempfile::tempdir_in(data).unwrap(), node::mid(node::A), parts.b, parts.chat, up.stand, Arc::clone(&up.remembered));
        if moves {
            log_moves(&n);
        }
        let node = up.opened.start().unwrap();
        Case { data: data.to_path_buf(), port, rt: up.rt, spy: up.spy, node: Some(node), n, names, _owner: owner }
    }

    /// A raw read of one number of the store.
    fn count(&self, sql: &str) -> i64 {
        self.n.raw().query_row(sql, [], |r| r.get(0)).unwrap()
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
        out.push_str(&format!("\nconnections held: {}; hellos: {:?}", self.rt.connections(), guard(&self.spy.hellos)));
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

/// Every change of a delivery's state, logged behind the module's back.
fn log_moves(n: &node::Node) {
    n.raw()
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS stand_moves(seq INTEGER PRIMARY KEY, thing TEXT NOT NULL, to_state TEXT NOT NULL);
             CREATE TRIGGER IF NOT EXISTS stand_moved_in AFTER INSERT ON delivery BEGIN INSERT INTO stand_moves(thing, to_state) VALUES (new.thing_id, new.state); END;
             CREATE TRIGGER IF NOT EXISTS stand_moved AFTER UPDATE OF state ON delivery WHEN old.state IS NOT new.state BEGIN INSERT INTO stand_moves(thing, to_state) VALUES (new.thing_id, new.state); END;",
        )
        .unwrap();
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

// ---- the runtime as a case sees it ------------------------------------------------------

/// What a case sees of the real runtime, and the few holds it puts on it: it calls the real
/// one for everything, and records or waits around the calls only.
#[derive(Default)]
struct Spy {
    /// Each spawn: the agent's name, its id, the generation, and how many passes had ended.
    spawns: Mutex<Vec<(String, AgentId, u32, u64)>>,
    /// Each observation and what it answered.
    observed: Mutex<Vec<(AgentId, u32, Observed)>>,
    kills: Mutex<Vec<(AgentId, u32)>>,
    sweeps: Mutex<Vec<Instant>>,
    /// The spawn of the agent of this name waits until `go`; `holding` once it does.
    hold: Mutex<Option<String>>,
    holding: AtomicBool,
    go: AtomicBool,
    /// The last spawn of these names waits until the runtime holds this many connections;
    /// `late_met` once it saw them.
    late: Mutex<Option<(Vec<String>, usize)>>,
    late_met: AtomicBool,
    /// `hang_up_all` panics.
    panic_hang_up: AtomicBool,
    /// The next kills the runtime cannot do now: refused as an owned child whose identity
    /// cannot be shown would be.
    kills_not_now: std::sync::atomic::AtomicU32,
    /// The next frame's authentication panics.
    panic_frame: AtomicBool,
    /// The next frame's authentication takes this long (ms), as a slow store read would.
    slow_frame: AtomicU64,
    /// Set while such a slow authentication runs.
    in_slow_frame: AtomicBool,
    /// Each `hello` the entry authenticated: its agent and connection.
    hellos: Mutex<Vec<(AgentId, Conn)>>,
    /// The daemon's queue.
    queue: std::sync::OnceLock<Handle>,
}

fn guard<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Spy {
    fn hellos_of(&self, a: &AgentId) -> Vec<Conn> {
        guard(&self.hellos).iter().filter(|h| &h.0 == a).map(|h| h.1).collect()
    }

    fn spawns_of(&self, a: &AgentId) -> usize {
        guard(&self.spawns).iter().filter(|s| &s.1 == a).count()
    }

    fn observed_of(&self, a: &AgentId, o: Observed) -> usize {
        guard(&self.observed).iter().filter(|s| &s.0 == a && s.2 == o).count()
    }

    fn kills_of(&self, a: &AgentId) -> usize {
        guard(&self.kills).iter().filter(|k| &k.0 == a).count()
    }
}

struct Spied {
    inner: Arc<Sidecars>,
    spy: Arc<Spy>,
    handle: Handle,
}

/// Waits for `f` at most `BOUND`; whether it came.
fn waits(mut f: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + BOUND;
    while !f() {
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

impl Runtime for Spied {
    fn spawn(&self, launch: &Launch) -> Result<ChildId, Fail> {
        if guard(&self.spy.hold).as_deref() == Some(launch.name.as_str()) {
            self.spy.holding.store(true, Ordering::SeqCst);
            waits(|| self.spy.go.load(Ordering::SeqCst));
        }
        let late = guard(&self.spy.late).clone();
        if let Some((names, n)) = late
            && names.contains(&launch.name)
            && guard(&self.spy.spawns).iter().filter(|s| names.contains(&s.0)).count() + 1 == names.len()
            && waits(|| self.inner.connections() >= n)
        {
            // Their `hello` read and put in the queue, as a reader does at once.
            std::thread::sleep(Duration::from_millis(200));
            self.spy.late_met.store(true, Ordering::SeqCst);
        }
        guard(&self.spy.spawns).push((launch.name.clone(), launch.agent.clone(), launch.generation, self.handle.passes()));
        self.inner.spawn(launch)
    }

    fn kill(&self, agent: &AgentId, generation: u32) -> Killed {
        guard(&self.spy.kills).push((agent.clone(), generation));
        if self.spy.kills_not_now.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok() {
            return Killed::NotNow("the test's runtime cannot show the child's identity now".into());
        }
        self.inner.kill(agent, generation)
    }

    fn publish(&self, to: Conn, frame: FromDaemon) -> bool {
        self.inner.publish(to, frame)
    }

    fn hang_up(&self, conn: Conn) {
        self.inner.hang_up(conn)
    }

    fn hang_up_all(&self) {
        if self.spy.panic_hang_up.load(Ordering::SeqCst) {
            panic!("the test's runtime panics in hang_up_all");
        }
        self.inner.hang_up_all()
    }

    fn observe(&self, agent: &AgentId, generation: u32) -> Observed {
        let o = self.inner.observe(agent, generation);
        guard(&self.spy.observed).push((agent.clone(), generation, o));
        o
    }

    fn evidence(&self, agent: &AgentId, generation: u32, action: &str) -> Evidence {
        self.inner.evidence(agent, generation, action)
    }

    fn notices(&self, agent: &AgentId, generation: u32, after: u64, limit: usize) -> Result<Notices, String> {
        self.inner.notices(agent, generation, after, limit)
    }

    fn second_marker(&self, harness: &str, session: &str) -> Option<(String, String)> {
        self.inner.second_marker(harness, session)
    }

    fn processes(&self, second: &[(String, String)]) -> Result<agents::Seen, String> {
        self.inner.processes(second)
    }

    fn sweep(&self, action: &ActionId, target: &SweepTarget) {
        guard(&self.spy.sweeps).push(Instant::now());
        self.inner.sweep(action, target)
    }
}

impl Attach for Spied {
    fn attach(&self, socket: axum::extract::ws::WebSocket, authenticate: Authenticate) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        let spy = Arc::clone(&self.spy);
        let counted: Authenticate = Box::new(move |conn, frame| {
            if spy.panic_frame.swap(false, Ordering::SeqCst) {
                panic!("the test's authentication panics");
            }
            let slow = spy.slow_frame.swap(0, Ordering::SeqCst);
            if slow > 0 {
                spy.in_slow_frame.store(true, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(slow));
                spy.in_slow_frame.store(false, Ordering::SeqCst);
            }
            let r = authenticate(conn, frame);
            if let Ok(Event::Connected { agent, .. }) = &r {
                guard(&spy.hellos).push((agent.clone(), conn));
            }
            r
        });
        self.inner.attach(socket, counted)
    }

    fn bounds(&self) -> Bounds {
        self.inner.bounds()
    }
}

// ---- a sidecar's connection, by hand -------------------------------------------------------

type Stream = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// A WebSocket to `/api/sidecar` that the case drives frame by frame.
struct Ws {
    rt: tokio::runtime::Runtime,
    s: Stream,
}

enum Next {
    Text(String),
    Closed,
    Nothing,
}

impl Ws {
    fn connect(port: u16, token: &str) -> Ws {
        use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mut req = format!("ws://127.0.0.1:{port}/api/sidecar").into_client_request().unwrap();
        req.headers_mut().insert("authorization", format!("Bearer {token}").parse().unwrap());
        let (s, _) = rt.block_on(async { tokio::time::timeout(BOUND, tokio_tungstenite::connect_async(req)).await }).expect("the upgrade in time").expect("the upgrade");
        Ws { rt, s }
    }

    fn send(&mut self, text: String) -> bool {
        use futures_util::SinkExt as _;
        let s = &mut self.s;
        self.rt.block_on(async { tokio::time::timeout(BOUND, s.send(tokio_tungstenite::tungstenite::Message::Text(text.into()))).await.is_ok_and(|r| r.is_ok()) })
    }

    /// The next text the daemon sent within `within`; pings and the like are passed over.
    fn next(&mut self, within: Duration) -> Next {
        use futures_util::StreamExt as _;
        use tokio_tungstenite::tungstenite::Message;
        let s = &mut self.s;
        self.rt.block_on(async {
            let end = tokio::time::Instant::now() + within;
            loop {
                match tokio::time::timeout_at(end, s.next()).await {
                    Err(_) => return Next::Nothing,
                    Ok(None | Some(Err(_)) | Some(Ok(Message::Close(_)))) => return Next::Closed,
                    Ok(Some(Ok(Message::Text(t)))) => return Next::Text(t.to_string()),
                    Ok(Some(Ok(_))) => {}
                }
            }
        })
    }

    /// Whether the daemon ended the connection within `within`, whatever it sent before.
    fn closed_within(&mut self, within: Duration) -> bool {
        let end = Instant::now() + within;
        loop {
            match self.next(end.saturating_duration_since(Instant::now())) {
                Next::Closed => return true,
                Next::Nothing => return false,
                Next::Text(_) => {}
            }
        }
    }

    /// Whether the daemon's end of the connection shows within `within` to a peer that uses it
    /// as a sidecar does: a ping now and then (a closed connection may show nothing to a peer
    /// that only waits to read, measured on macOS's loopback for more than 20 s). Only the
    /// peer's close, or a send the transport refuses, shows it: a send still waiting when the
    /// one bound runs out shows nothing, and the wait fails.
    fn closed_when_used(&mut self, within: Duration) -> bool {
        use futures_util::SinkExt as _;
        let end = Instant::now() + within;
        while Instant::now() < end {
            let s = &mut self.s;
            let left = end.saturating_duration_since(Instant::now());
            match self.rt.block_on(async { tokio::time::timeout(left, s.send(tokio_tungstenite::tungstenite::Message::Ping(Vec::new().into()))).await }) {
                // The transport refused the ping: the connection is closed.
                Ok(Err(_)) => return true,
                Ok(Ok(())) => {}
                // Still waiting when the bound ran out: no close was seen.
                Err(_) => return false,
            }
            if let Next::Closed = self.next(Duration::from_millis(200).min(end.saturating_duration_since(Instant::now()))) {
                return true;
            }
        }
        false
    }

    /// The first text within `within` that contains `what`.
    fn text_with(&mut self, what: &str, within: Duration) -> Option<String> {
        let end = Instant::now() + within;
        loop {
            match self.next(end.saturating_duration_since(Instant::now())) {
                Next::Text(t) if t.contains(what) => return Some(t),
                Next::Text(_) => {}
                Next::Closed | Next::Nothing => return None,
            }
        }
    }
}

impl Ws {
    /// Binds as a sidecar does: a `hello` naming `agent`'s generation `g` with one notice in
    /// its file, and at the daemon's `events` that notice (its harness up, idle) and the head.
    fn bind(&mut self, agent: &AgentId, g: u32) {
        assert!(self.send(hello(agent, g)));
        assert!(self.text_with("\"events\"", BOUND).is_some(), "the daemon's `events`");
        let state = json!({"jsonrpc": "2.0", "method": "state", "params": {"seq": 1, "state": "idle", "turn": 0, "session": "s-by-hand", "runs_model": "fake-1", "runs_version": "0.1"}});
        assert!(self.send(state.to_string()));
        assert!(self.send(json!({"jsonrpc": "2.0", "method": "head", "params": {"head": 1}}).to_string()));
    }
}

/// A `hello` for `agent`'s generation `g`, one notice in its file.
fn hello(agent: &AgentId, g: u32) -> String {
    json!({"jsonrpc": "2.0", "method": "hello", "params": {
        "protocol": 1, "agent": agent.as_str(), "generation": g, "harness": "codex", "state": "idle", "turn": 0,
        "session": "s-by-hand", "runs_model": "fake-1", "runs_version": "0.1",
        "carries": {"what": ["prompt", "stop", "answer", "close"], "answers": ["option", "form"]},
        "pending": [], "head": 1, "file": "by-hand"
    }})
    .to_string()
}

fn take() -> String {
    json!({"jsonrpc": "2.0", "method": "take", "params": {"free": true, "open": []}}).to_string()
}

// ---- processes ---------------------------------------------------------------------------

/// Sends `sig` to this case's own child through its handle, only while it is not reaped (an
/// unreaped child's pid cannot be another process's). False, and nothing sent, when it is.
fn signal_own(c: &mut Child, sig: i32) -> bool {
    // Not reaped (checked just before, and only this case waits for it): its pid is its own.
    if !matches!(c.try_wait(), Ok(None)) {
        return false;
    }
    // SAFETY: a signal to this process's own child that is not reaped.
    unsafe { libc::kill(c.id() as i32, sig) == 0 }
}

/// The sidecar of generation `g` in `dir` ends as a crash would (at once, its lock freed by
/// the system): through a file of the case's that its role watches, never a signal.
fn crash(dir: &Path, g: u32) {
    std::fs::write(dir.join(format!("die-{g}")), "").unwrap();
}

/// The loop of generation `g`'s sidecar in `dir` holds (it reads, writes and answers nothing;
/// its lock stays held) until [`thaw`]: the sidecar's fail point `files`.
fn freeze(dir: &Path, g: u32) {
    std::fs::write(dir.join(format!("freeze-{g}")), "").unwrap();
}

fn thaw(dir: &Path, g: u32) {
    std::fs::remove_file(dir.join(format!("freeze-{g}"))).unwrap();
}

/// A cleanup that could not be verified: said, never waited on without a bound. A panic
/// unless one is already under way.
fn report(what: String) {
    if std::thread::panicking() {
        eprintln!("{what}");
    } else {
        panic!("{what}");
    }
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

/// Every sidecar and harness under `data` ended through the case's own channel: the file
/// `end`, which every sidecar's role and every fake harness started on that directory watch;
/// no signal. The end is asked first, whatever can be read of them, and kept until each is
/// shown gone or the bound passes; what is not shown gone is reported.
fn end_all(data: &Path) {
    if !data.is_dir() {
        return;
    }
    let end_file = data.join("end");
    if let Err(e) = std::fs::write(&end_file, "") {
        return report(format!("the fixtures' end cannot be asked: {}: {e}", end_file.display()));
    }
    let dirs: Vec<PathBuf> = match std::fs::read_dir(data.join("agents")) {
        Ok(d) => d.flatten().map(|e| e.path()).collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return report(format!("the fixtures' ends cannot be verified: {e}")),
    };
    let until = Instant::now() + BOUND;
    loop {
        let left: Vec<String> = dirs.iter().flat_map(|d| unended(d)).collect();
        if left.is_empty() {
            let _ = std::fs::remove_file(&end_file);
            return;
        }
        if Instant::now() >= until {
            return report(format!("the cleanup is not verified within {BOUND:?}: {left:?}"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A case's directory and the owner of every process started under it: made before the first
/// spawn, it lives through every step that may fail, and when it goes it ends every sidecar
/// and harness its data directory names (by pid and start time), and only then removes the
/// directory that names them.
struct Owner {
    data: PathBuf,
    dir: Option<tempfile::TempDir>,
}

impl Owner {
    fn new() -> Owner {
        let dir = tempfile::tempdir().unwrap();
        Owner { data: dir.path().join("data"), dir: Some(dir) }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        end_all(&self.data);
        drop(self.dir.take());
    }
}

/// A daemon in a process of its own, ended by its guard.
struct DaemonProcess {
    child: Option<Child>,
}

impl DaemonProcess {
    fn spawn(data: &Path, port: u16, args: &[&str]) -> DaemonProcess {
        // The owner's alone, as the daemon requires of it.
        use std::os::unix::fs::DirBuilderExt;
        let _ = std::fs::DirBuilder::new().mode(0o700).create(data);
        let log = std::fs::OpenOptions::new().create(true).append(true).open(data.with_extension("daemon.log")).unwrap();
        let mut c = Command::new(std::env::current_exe().unwrap());
        c.arg("--daemon").arg(data).arg(port.to_string());
        c.args(args);
        // Its owner as soon as it exists: whatever fails after this ends it.
        DaemonProcess { child: Some(c.stdin(Stdio::null()).stdout(log.try_clone().unwrap()).stderr(log).spawn().unwrap()) }
    }

    /// Stops it (SIGSTOP, through its handle): it handles nothing until it is killed.
    fn pause(&mut self) {
        assert!(signal_own(self.child.as_mut().unwrap(), libc::SIGSTOP), "the daemon stopped");
    }

    /// Ends it through its handle (nothing is sent once it is reaped) and waits for it within
    /// the bound; a daemon that did not end is reported.
    fn kill(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let end = Instant::now() + BOUND;
            loop {
                match c.try_wait() {
                    Ok(Some(_)) => return,
                    Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
                    other => return report(format!("the daemon {} did not end within the bound: {other:?}", c.id())),
                }
            }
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
    file_rows(&c.dir(a))
}

/// The rows of the file in an instance directory.
fn file_rows(dir: &Path) -> Vec<workriver_sidecar::file::Row> {
    use workriver_sidecar::file::{Page, Read, Reader};
    let Ok(rd) = Reader::open(&dir.join("output.sqlite")) else { return Vec::new() };
    rd.read(&Read { raw: false, ..Read::page(Page::After(0), 500) }).map(|r| r.into_iter().filter_map(|i| i.row().cloned()).collect()).unwrap_or_default()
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
    let owner = Owner::new();
    let data = owner.data.clone();
    let port = free_port();
    let mut d = DaemonProcess::spawn(&data, port, &["--world", "hold"]);
    let m = ThingId::parse(&ready(&data)[0]).unwrap();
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
    let c = Case::again(&data, port, Some(owner), &Opts::default(), false);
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
    let mut d = DaemonProcess::spawn(&c.data, free_port(), &[]);
    // Polled where its owner keeps it: a failure here still ends it.
    let status = until("the second daemon's exit", || d.child.as_mut().unwrap().try_wait().unwrap());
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
    let before = [c.spy.hellos_of(&x), c.spy.hellos_of(&lead)];
    c.rt.hang_up_all();
    // Each says `hello` again, on a connection of its own that is new.
    c.until("both bound again, each on a new connection", || {
        [&x, &lead].iter().zip(&before).all(|(a, b)| c.spy.hellos_of(a).iter().any(|k| !b.contains(k) && k.0 > b.iter().map(|k| k.0).max().unwrap_or(0)))
            && c.rt.connections() == 2
    });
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
    let session = c.agent(&lead).session.expect("the harness's session");
    crash(&dir, g);
    c.until("the harness gone with its sidecar", || !alive(harness.0, harness.1) && !alive(sidecar.0, sidecar.1));
    c.until("the next generation up", || c.agent(&lead).generation == g + 1 && c.state(&lead) == AgentState::Idle);
    assert_eq!(c.spy.spawns_of(&lead), 2, "generation 2 spawned once");
    assert_eq!(launch_of(&dir)["resume"], session.as_str(), "it resumes the session");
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
    freeze(&c.dir(&x), g);
    c.until("the row lost", || c.state(&x) == AgentState::Lost);
    thaw(&c.dir(&x), g);
    c.until("bound again", || c.state(&x) == AgentState::Idle);
    assert_eq!(c.agent(&x).generation, g);
    assert!(alive(p.0, p.1));
    let m = thing(&c.post(&x, "reply"));
    c.until("the message's effect", || c.dstate(&m).0 == State::Effect);
}

/// What the runtime wrote in the instance directory for the present generation.
fn launch_of(dir: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(dir.join("launch.json")).unwrap()).unwrap()
}

/// The store of a data directory, read only, while a daemon of its own holds it.
fn ro(data: &Path) -> workriver_store::rusqlite::Connection {
    workriver_store::rusqlite::Connection::open_with_flags(data.join("workriver.sqlite"), workriver_store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn ro_state(data: &Path, t: &ThingId) -> Option<String> {
    ro(data).query_row("SELECT state FROM delivery WHERE thing_id = ?1", [t.as_str()], |r| r.get(0)).ok()
}

fn ro_agent(data: &Path, a: &AgentId) -> Option<(u32, String)> {
    ro(data).query_row("SELECT generation, state FROM agent WHERE id = ?1", [a.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).ok()
}

fn ro_position(data: &Path, a: &AgentId) -> Option<(u32, u64)> {
    ro(data).query_row("SELECT generation, seq FROM agent_position WHERE agent_id = ?1", [a.as_str()], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)? as u64))).ok()
}

fn head_of(dir: &Path) -> u64 {
    workriver_sidecar::file::Reader::open(&dir.join("output.sqlite")).unwrap().head().unwrap()
}

/// R2: as R1, and the turn ends while no daemon runs; then a second start with nothing new.
fn r2() {
    let owner = Owner::new();
    let data = owner.data.clone();
    let port = free_port();
    let mut d = DaemonProcess::spawn(&data, port, &["--world", "released"]);
    let m = ThingId::parse(&ready(&data)[0]).unwrap();
    let x = Names::read(&data).x.unwrap();
    let xdir = data.join("agents").join(x.as_str());
    until("the message taken", || (ro_state(&data, &m).as_deref() == Some("taken")).then_some(()));
    d.kill();
    std::fs::write(xdir.join("release"), "").unwrap();
    until("the turn's end in the file", || file_rows(&xdir).iter().any(|r| r.kind == "turn" && r.body["phase"] == "ended").then_some(()));
    let head = head_of(&xdir);
    let messages = |data: &Path| ro(data).query_row("SELECT COUNT(*) FROM message", [], |r| r.get::<_, i64>(0)).unwrap();
    let before = messages(&data);
    // The first start after it applies the end from the file.
    let mut d2 = DaemonProcess::spawn(&data, port, &[]);
    until("the message's effect", || (ro_state(&data, &m).as_deref() == Some("effect")).then_some(()));
    until("the position at the file's head", || (ro_position(&data, &x) == Some((1, head))).then_some(()));
    until("the worker idle", || (ro_agent(&data, &x).is_some_and(|a| a.1 == "idle")).then_some(()));
    let after = messages(&data);
    assert!(after - before <= 1, "one system message at most: {before} then {after}");
    d2.kill();
    // A second start with nothing new: nothing applied.
    let c = Case::again(&data, port, Some(owner), &Opts::default(), true);
    c.until("both sidecars bound", || c.rt.connections() == 2);
    c.settle();
    c.holds("nothing applied again", || {
        c.moves(&m).is_empty() && c.count("SELECT COUNT(*) FROM message") == after && c.position(&x) == Some((1, head)) && c.state(&x) == AgentState::Idle && c.agent(&x).turn == 1
    });
    assert_eq!(c.dstate(&m).0, State::Effect);
}

/// K1, the child's exit alone: the recovered agent's sidecar has no connection any more (it
/// was stopped past the silence bound: `lost`, looked at, not known) when it is killed; only
/// its exit can bring the next look.
fn k1x() {
    let c = Case::new();
    let lead = c.names.lead.clone();
    let g = c.agent(&lead).generation;
    let dir = c.dir(&lead);
    let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
    freeze(&dir, g);
    c.until("the row lost", || c.state(&lead) == AgentState::Lost);
    c.until("its connection ended by the silence bound", || c.rt.connections() == 1);
    c.until("looked at: not known, the runtime holds the child", || c.spy.observed_of(&lead, Observed::NotKnown) > 0);
    // A sidecar that hangs has not exited: the runtime still holds it, and its exit is the
    // event.
    assert_eq!(c.rt.child_pid(&lead, g), Some(sidecar.0), "a sidecar that hangs is still the runtime's child");
    crash(&dir, g);
    c.until("the harness gone with its sidecar", || !alive(harness.0, harness.1));
    c.until("the next generation up", || c.agent(&lead).generation == g + 1 && c.state(&lead) == AgentState::Idle);
}

/// K2: a worker's sidecar killed while a turn runs; its teamlead's resume.
fn k2() {
    let c = Case::new();
    let x = c.x();
    let g = c.agent(&x).generation;
    let first = thing(&c.post(&x, "hold"));
    c.until("the first is taken", || c.dstate(&first).0 == State::Taken);
    let second = thing(&c.post(&x, "reply"));
    c.settle();
    assert_eq!(c.dstate(&second).0, State::Waiting, "one message at a time");
    let session = c.agent(&x).session.expect("the harness's session");
    let dir = c.dir(&x);
    let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
    crash(&dir, g);
    c.until("the harness gone with its sidecar", || !alive(harness.0, harness.1) && !alive(sidecar.0, sidecar.1));
    c.until("the row stopped", || c.state(&x) == AgentState::Stopped);
    c.holds("no generation claimed before the resume", || c.agent(&x).generation == g && c.state(&x) == AgentState::Stopped && c.spy.spawns_of(&x) == 1);
    assert_eq!(c.dstate(&first).0, State::Unknown, "what was taken by the dead generation");
    assert_eq!(c.position(&x), Some((g, head_of(&dir))), "the dead generation's file read to its end");
    let g2 = c.parts().agents.resume(&c.tl(), &x).unwrap();
    assert_eq!(g2, g + 1);
    c.until("the next generation up", || c.agent(&x).generation == g2 && c.state(&x) == AgentState::Idle);
    assert_eq!(c.spy.spawns_of(&x), 2, "generation 2 spawned once");
    assert_eq!(launch_of(&dir)["resume"], session.as_str(), "it resumes the session");
    let action = c.delivery(&first).action();
    assert_eq!(c.prompts_of(&x, &action), 1, "not given again");
    c.until("the one that waited is given to the next", || c.dstate(&second).0 == State::Effect);
    let action = c.delivery(&second).action();
    assert_eq!(c.prompts_of(&x, &action), 1);
}

/// K3: the daemon restarted while a sidecar lives; that sidecar stopped past the silence
/// bound (`lost`: the lock held, not known), then killed.
fn k3() {
    let owner = Owner::new();
    let data = owner.data.clone();
    let port = free_port();
    let mut d = DaemonProcess::spawn(&data, port, &["--world", ""]);
    ready(&data);
    let x = Names::read(&data).x.unwrap();
    d.kill();
    let c = Case::again(&data, port, Some(owner), &Opts::default(), false);
    c.until("both bound again", || c.rt.connections() == 2 && c.state(&x) == AgentState::Idle);
    let (p, gx) = (sidecar_of(&c.dir(&x)).unwrap(), c.agent(&x).generation);
    freeze(&c.dir(&x), gx);
    c.until("the row lost", || c.state(&x) == AgentState::Lost);
    c.until("looked at: the lock held, not known", || c.spy.observed_of(&x, Observed::NotKnown) > 0);
    assert!(alive(p.0, p.1), "the same sidecar, holding its lock");
    crash(&c.dir(&x), gx);
    // No timer brings it within the bound: the consumer's own is 30 s (`OBSERVE_AGAIN`).
    c.until("stopped by itself", || c.state(&x) == AgentState::Stopped);
    assert!(c.spy.observed_of(&x, Observed::Dead) > 0);
    assert!(agents::OBSERVE_AGAIN > BOUND);
}

/// The world of a daemon of its own with its worker `x` started and its harness never up
/// (`mute`): its sidecar holds its lock and is bound; then that daemon killed. Returns the
/// worker, its directory, its sidecar and its harness.
fn starting_left(data: &Path, port: u16) -> (AgentId, PathBuf, (u32, u64), (u32, u64)) {
    let mut d = DaemonProcess::spawn(data, port, &["--world", "", "--starting"]);
    let x = AgentId::parse(&ready(data)[0]).unwrap();
    let xdir = data.join("agents").join(x.as_str());
    std::fs::write(xdir.join("mute"), "").unwrap();
    std::fs::remove_file(data.with_extension("hold")).unwrap();
    let harness = until("its harness started", || harness_of(&xdir));
    let sidecar = sidecar_of(&xdir).unwrap();
    assert_eq!(ro_agent(data, &x).map(|a| a.1).as_deref(), Some("starting"));
    d.kill();
    (x, xdir, sidecar, harness)
}

/// K4: real files: with no daemon running, a harness that exits before it is up; the
/// sidecar writes `stopped` and exits; a daemon starts.
fn k4() {
    let owner = Owner::new();
    let data = owner.data.clone();
    let port = free_port();
    let (x, xdir, sidecar, harness) = starting_left(&data, port);
    std::fs::write(xdir.join("down"), "").unwrap();
    until("the harness and its sidecar gone", || (!alive(harness.0, harness.1) && !alive(sidecar.0, sidecar.1)).then_some(()));
    let reason = file_rows(&xdir).iter().find(|r| r.kind == "stopped").and_then(|r| r.body["reason"].as_str().map(str::to_owned)).expect("the file's `stopped`");
    let c = Case::again(&data, port, Some(owner), &Opts::default(), false);
    c.until("the launch failed", || c.state(&x) == AgentState::Stopped);
    assert_eq!(c.agent(&x).start_error.as_deref(), Some(reason.as_str()), "the file's reason");
    assert_eq!(c.position(&x), Some((1, head_of(&xdir))), "its file read to its end");
    c.holds("no second launch", || c.agent(&x).generation == 1 && c.state(&x) == AgentState::Stopped && c.spy.spawns_of(&x) == 0);
}

/// B1 (`daemon_first`) and B2: the daemon and the recovered agent's sidecar both killed, in
/// either order (B2: the daemon stopped first, so it cannot handle the exit); a daemon
/// started.
fn both(daemon_first: bool) {
    let owner = Owner::new();
    let data = owner.data.clone();
    let port = free_port();
    let mut d = DaemonProcess::spawn(&data, port, &["--world", "hold,reply", "--to-lead"]);
    let r = ready(&data);
    let (first, second) = (ThingId::parse(&r[0]).unwrap(), ThingId::parse(&r[1]).unwrap());
    let lead = Names::read(&data).lead;
    let ldir = data.join("agents").join(lead.as_str());
    until("the first taken", || (ro_state(&data, &first).as_deref() == Some("taken")).then_some(()));
    let g = ro_agent(&data, &lead).unwrap().0;
    let (sidecar, harness) = (sidecar_of(&ldir).unwrap(), harness_of(&ldir).unwrap());
    if daemon_first {
        d.kill();
    } else {
        d.pause();
    }
    crash(&ldir, g);
    until("the harness gone with its sidecar", || (!alive(harness.0, harness.1)).then_some(()));
    d.kill();
    // A stopped daemon cannot reap its child: the sidecar is gone once it is.
    until("the sidecar gone", || (!alive(sidecar.0, sidecar.1)).then_some(()));
    let c = Case::again(&data, port, Some(owner), &Opts::default(), false);
    c.until("the next generation up", || c.agent(&lead).generation == g + 1 && c.state(&lead) == AgentState::Idle);
    assert!(c.spy.observed_of(&lead, Observed::Dead) > 0, "dead by the free lock and the harness that is gone");
    assert_eq!(c.spy.spawns_of(&lead), 1, "generation 2 spawned once");
    assert_eq!(c.dstate(&first).0, State::Unknown);
    let action = c.delivery(&first).action();
    assert_eq!(c.prompts_of(&lead, &action), 1, "not given again");
    c.until("the one that waited is given to the next", || c.dstate(&second).0 == State::Effect);
    let action = c.delivery(&second).action();
    assert_eq!(c.prompts_of(&lead, &action), 1);
}

fn b1() {
    both(true)
}

fn b2() {
    both(false)
}

/// S1: a pass that spawns eight agents, the first ones' `hello` already in the queue when it
/// ends.
fn s1() {
    let c = Case::lead(Opts::default());
    let work = c.data.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let new = |name: &str| NewWorker { name: name.into(), harness: "codex".into(), model: None, dir: Some(work.display().to_string()) };
    // A pass held in the spawn of `y` while the eight are made: the next pass meets them all.
    *guard(&c.spy.hold) = Some("y".into());
    c.parts().agents.start_worker(&c.tl(), &c.names.intent, &new("y")).unwrap();
    c.until("a pass held in a spawn", || c.spy.holding.load(Ordering::SeqCst));
    let names: Vec<String> = (0..8).map(|i| format!("w{i}")).collect();
    // The last of the eight spawns once the first ones are connected (the lead, `y` and two).
    *guard(&c.spy.late) = Some((names.clone(), 4));
    let ids: Vec<AgentId> = names.iter().map(|n| c.parts().agents.start_worker(&c.tl(), &c.names.intent, &new(n)).unwrap()).collect();
    c.spy.go.store(true, Ordering::SeqCst);
    for a in &ids {
        c.until(&format!("{a} up"), || c.state(a) == AgentState::Idle);
    }
    let spawns: Vec<_> = guard(&c.spy.spawns).iter().filter(|s| names.contains(&s.0)).cloned().collect();
    assert_eq!(spawns.len(), 8, "{spawns:?}");
    assert!(spawns.iter().all(|s| s.3 == spawns[0].3), "one pass spawned the eight: {spawns:?}");
    assert!(c.spy.late_met.load(Ordering::SeqCst), "the first ones' `hello` came before that pass ended");
    c.holds("no launch fails, no second generation", || {
        ids.iter().all(|a| {
            let r = c.agent(a);
            r.generation == 1 && r.start_error.is_none() && r.state == AgentState::Idle && c.spy.spawns_of(a) == 1
        })
    });
}

/// S2: an agent looked at again while its sidecar has not yet taken its lock: the consumer
/// begun again after a panic holds no child, the runtime does.
fn s2() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let dir = c.dir(&x);
    let p = sidecar_of(&dir).unwrap();
    assert!(!dir.join("output.sqlite").exists(), "the role has not begun its loop: no lock, no file");
    let h = c.node.as_ref().unwrap().handle().clone();
    let begun = h.begun();
    c.n.stand.panic_once.store(true, Ordering::SeqCst);
    c.until("the consumer begun again", || {
        h.changed();
        h.begun() > begun
    });
    c.until("looked at: not known", || c.spy.observed_of(&x, Observed::NotKnown) > 0);
    c.holds("no launch fails, nothing claimed", || c.state(&x) == AgentState::Starting && c.agent(&x).start_error.is_none() && c.spy.spawns_of(&x) == 1 && alive(p.0, p.1));
    std::fs::remove_file(&hold).unwrap();
    c.until("it comes up", || c.state(&x) == AgentState::Idle);
    assert_eq!((c.agent(&x).generation, c.spy.spawns_of(&x)), (1, 1));
    assert_eq!(sidecar_of(&dir), Some(p));
}

/// L2: a sidecar that says `hello` and whose harness never comes up.
fn l2() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), launch: Duration::from_secs(4), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let dir = c.dir(&x);
    std::fs::write(dir.join("mute"), "").unwrap();
    std::fs::remove_file(&hold).unwrap();
    let p = sidecar_of(&dir).unwrap();
    c.until("its sidecar bound", || c.rt.connections() == 2);
    let harness = until("its harness started", || harness_of(&dir));
    assert_eq!(c.state(&x), AgentState::Starting);
    c.until("the launch failed", || c.state(&x) == AgentState::Stopped);
    assert!(c.agent(&x).start_error.is_some(), "{:?}", c.agent(&x));
    assert_eq!(c.spy.kills_of(&x), 1, "the runtime killed its child at the deadline");
    c.until("the sidecar and the harness gone", || !alive(p.0, p.1) && !alive(harness.0, harness.1));
    c.holds("nothing of it runs", || c.agent(&x).generation == 1 && c.spy.spawns_of(&x) == 1);
}

/// L3: a row found `starting` at the daemon's start, its sidecar alive and silent.
fn l3() {
    let owner = Owner::new();
    let data = owner.data.clone();
    let port = free_port();
    let (x, xdir, sidecar, _harness) = starting_left(&data, port);
    freeze(&xdir, 1);
    let launch = Duration::from_secs(2);
    let c = Case::again(&data, port, Some(owner), &Opts { launch, ..Opts::default() }, false);
    c.until("its deadline came", || c.spy.kills_of(&x) > 0);
    c.holds("nothing signalled, the row stays starting", || c.state(&x) == AgentState::Starting && alive(sidecar.0, sidecar.1) && c.spy.spawns_of(&x) == 0);
    // Its next launch's harness comes up.
    std::fs::remove_file(xdir.join("mute")).unwrap();
    crash(&xdir, 1);
    c.until("the lock's look: dead", || c.spy.observed_of(&x, Observed::Dead) > 0);
    c.until("the launch claimed again, and up", || c.spy.spawns_of(&x) == 1 && c.state(&x) == AgentState::Idle);
    assert_eq!(c.agent(&x).generation, 2, "a new generation claimed");
}

/// L4: a close accepted while `starting`, and the sidecar never connects.
fn l4() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), launch: Duration::from_secs(2), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let (accepted, more) = c.parts().agents.close(&c.tl(), &x, 1).unwrap();
    assert_eq!(accepted, agents::CloseAccepted::Waits);
    c.more(more);
    let close = c.thing_of("close", &x);
    c.until("the sweep asked three times", || guard(&c.spy.sweeps).len() >= 3);
    let at = guard(&c.spy.sweeps).clone();
    for w in at.windows(2) {
        let gap = w[1] - w[0];
        assert!(gap >= agents::PASS_AGAIN.mul_f64(0.9), "asked again only at the pause, never two at once: {gap:?}");
    }
    assert_eq!(c.spy.kills_of(&x), 1, "its child killed at the deadline");
    assert_eq!(c.dstate(&close).0, State::Handed, "the daemon handed the close itself; in N2.2 it stays handed");
    assert!(!matches!(c.state(&x), AgentState::Idle | AgentState::Working | AgentState::Blocked), "{:?}", c.state(&x));
    assert_eq!(c.spy.spawns_of(&x), 1, "nothing starts the agent meanwhile");
    std::fs::remove_file(&hold).unwrap();
}

/// A2: the entry's refusals after the upgrade, frame by frame. Its agent's own sidecar is
/// held, so the test is the only one to speak for it.
fn a2() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let bounds = Bounds { frame: 64 * 1024, ..Opts::default().bounds };
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), bounds, ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let lead = c.names.lead.clone();
    let g = c.agent(&x).generation;
    let token = c.sidecar_token(&x);
    let first = c.rt.bounds().first;
    // A first frame that is not `hello`.
    let mut w = Ws::connect(c.port, &token);
    assert!(w.send(take()));
    assert!(w.closed_within(BOUND), "a first frame not hello: closed");
    c.until("nothing bound", || c.rt.connections() == 1);
    // None within the bound.
    let t = Instant::now();
    let mut w = Ws::connect(c.port, &token);
    assert!(w.closed_within(BOUND), "no first frame: closed");
    assert!(t.elapsed() >= first.mul_f64(0.9), "closed at the bound, not before: {:?}", t.elapsed());
    c.until("nothing bound", || c.rt.connections() == 1);
    // A first frame over the size bound.
    let mut w = Ws::connect(c.port, &token);
    let mut big: serde_json::Value = serde_json::from_str(&hello(&x, g)).unwrap();
    big["params"]["pad"] = json!("x".repeat(100 * 1024));
    w.send(big.to_string());
    assert!(w.closed_within(BOUND), "a frame over the bound: closed");
    c.until("nothing bound", || c.rt.connections() == 1);
    assert_eq!(c.state(&x), AgentState::Starting, "nothing bound for x");
    // A `hello` that names another agent: the binding is the token's agent. A message waits
    // for `x`; the connection that took it is `x`'s.
    let m = thing(&c.post(&x, "reply"));
    let mut w = Ws::connect(c.port, &token);
    w.bind(&lead, g);
    c.until("x bound by its token", || c.state(&x) == AgentState::Idle);
    assert!(w.send(take()));
    let action = c.delivery(&m).action();
    assert!(w.text_with(&action, BOUND).is_some(), "x's message handed on that connection");
    assert_eq!(c.state(&lead), AgentState::Idle, "the lead's own binding untouched");
    // A frame after its token was ended: the connection ended. Its tokens end the way they
    // do, when its close is accounted for: the lead closes x, the close is handed on this
    // connection, and it reports `closed`.
    let (_, more) = c.parts().agents.close(&c.tl(), &x, g).unwrap();
    c.more(more);
    assert!(w.send(take()));
    assert!(w.text_with("\"close\"", BOUND).is_some(), "the close handed on that connection");
    let closed = json!({"jsonrpc": "2.0", "method": "closed", "params": {"seq": 2, "outcome": {"ended": [], "alive": [], "unverifiable": []}}});
    assert!(w.send(closed.to_string()));
    assert!(w.send(json!({"jsonrpc": "2.0", "method": "head", "params": {"head": 2}}).to_string()));
    c.until("the close accounted for", || c.state(&x) == AgentState::Closed);
    assert!(!w.closed_within(LOOK), "the connection is not ended for its `closed` alone");
    assert!(w.send(take()));
    assert!(w.closed_within(BOUND), "a frame after its token ended: the connection ended");
    std::fs::remove_file(&hold).unwrap();
}

/// A3: more frames than the buffer holds to a sidecar that reads nothing.
fn a3() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let mut w = Ws::connect(c.port, &c.sidecar_token(&x));
    w.bind(&x, c.agent(&x).generation);
    c.until("x bound", || c.state(&x) == AgentState::Idle);
    // Its connection is the last one the runtime numbered: the highest that takes a frame.
    let conn = (1..64).rev().map(Conn).find(|k| c.rt.publish(*k, FromDaemon::More)).expect("a connection");
    // From here the test reads nothing on it. The frame that found it is the first one it
    // holds: the count starts at one.
    let end = Instant::now() + BOUND;
    let mut sent = 1u64;
    while c.rt.publish(conn, FromDaemon::More) {
        sent += 1;
        assert!(Instant::now() < end, "the buffer never filled after {sent} frames");
    }
    assert!(sent >= c.rt.bounds().buffer as u64, "{sent}");
    assert_eq!(c.rt.connections(), 1, "the connection it ended is gone at once");
    assert!(!c.rt.publish(conn, FromDaemon::More), "that connection is ended");
    c.until("that connection gone", || c.rt.connections() == 1);
    // Another agent's frames go on.
    let lead = c.names.lead.clone();
    let m = thing(&c.post_as(Who::Agent { id: x.clone(), role: Role::Worker }, Recipient::Agent(lead.clone()), "reply"));
    c.until("the lead's message's effect", || c.dstate(&m).0 == State::Effect);
    assert!(w.closed_within(BOUND), "the reader sees its end, after what was buffered");
    std::fs::remove_file(&hold).unwrap();
}

/// A4: the consumer's thread ended by a panic in the runtime's `hang_up_all` (begun again
/// after a panic, it hangs up every connection first): `node`'s `run` returns the error.
fn a4() {
    let mut c = Case::lead(Opts::default());
    c.spy.panic_hang_up.store(true, Ordering::SeqCst);
    c.n.stand.panic_once.store(true, Ordering::SeqCst);
    let mut node = c.node.take().unwrap();
    let h = node.handle().clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let runs = std::thread::spawn(move || {
        let r = node.run();
        let _ = tx.send(r);
        node
    });
    let end = Instant::now() + BOUND;
    let r = loop {
        h.changed();
        if let Ok(r) = rx.recv_timeout(Duration::from_millis(50)) {
            break r;
        }
        assert!(Instant::now() < end, "waited {BOUND:?} for: node's run to return");
    };
    let mut node = runs.join().unwrap();
    node.stop();
    let e = r.expect_err("the thread ended by a panic");
    assert!(e.contains("hang_up_all"), "{e}");
}

// ---- fix round 1 of the review --------------------------------------------------------------

/// X3: the data directory is the owner's alone: made so under umask 022, and an existing one
/// others may enter is refused before its lock or its store is opened.
fn private_data() {
    // SAFETY: umask only changes this process's mask; no case runs beside this one.
    let old = unsafe { libc::umask(0o022) };
    let owner = Owner::new();
    let made = open(&owner.data, free_port(), &Opts::default()).map(drop);
    let other = Owner::new();
    std::fs::create_dir_all(&other.data).unwrap();
    std::fs::set_permissions(&other.data, std::fs::Permissions::from_mode(0o755)).unwrap();
    let refused = open(&other.data, free_port(), &Opts::default()).map(drop);
    // SAFETY: as above.
    unsafe { libc::umask(old) };
    made.unwrap();
    let mode = std::fs::metadata(&owner.data).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700, "made under umask 022: {mode:o}");
    // What is in the directory is not refused for its own mode: the directory keeps others out.
    let in_it = Owner::new();
    std::fs::create_dir_all(&in_it.data).unwrap();
    std::fs::set_permissions(&in_it.data, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(in_it.data.join("workriver.sqlite"), "").unwrap();
    std::fs::set_permissions(in_it.data.join("workriver.sqlite"), std::fs::Permissions::from_mode(0o644)).unwrap();
    open(&in_it.data, free_port(), &Opts::default()).map(drop).expect("a store file of mode 644 in a private directory");
    // An owner-only directory that is not 700 keeps others out too: used, its mode kept.
    let owner_only = Owner::new();
    std::fs::create_dir_all(&owner_only.data).unwrap();
    std::fs::set_permissions(&owner_only.data, std::fs::Permissions::from_mode(0o300)).unwrap();
    let used = open(&owner_only.data, free_port(), &Opts::default()).map(drop);
    let kept = std::fs::metadata(&owner_only.data).unwrap().permissions().mode() & 0o777;
    // Readable again, so that its guard can list and remove it.
    std::fs::set_permissions(&owner_only.data, std::fs::Permissions::from_mode(0o700)).unwrap();
    used.expect("an owner-only data directory of mode 300");
    assert_eq!(kept, 0o300, "its mode is not changed: {kept:o}");
    let why = format!("{:#}", refused.expect_err("a data directory others may enter is refused"));
    assert!(why.contains("700"), "the refusal says how to fix it: {why}");
    assert!(!other.data.join("lock").exists() && !other.data.join("workriver.sqlite").exists(), "nothing opened in it");
}

/// W8's daemon: started by the user with an agent's marker in its environment, it does what
/// the development daemon's entry does first (the one place every `WORKRIVER_*` is removed),
/// opens `node` on `<data>` (which writes its identity into `<data>/lock`), reads the login
/// shell's PATH (`$SHELL`, the case's probe), and waits for `<data>.stop`.
fn named(args: &[String]) -> i32 {
    let data = PathBuf::from(&args[0]);
    // SAFETY: the first thing this process does; no other thread runs.
    if let Err(e) = unsafe { workriver::dev::serve::the_users_marker_consumed() } {
        eprintln!("{e:#}");
        return 3;
    }
    let _up = match open(&data, 0, &Opts::default()) {
        Ok(up) => up,
        Err(e) => {
            eprintln!("{e:#}");
            return 3;
        }
    };
    let path = daemon_node::login_path();
    std::fs::write(data.with_extension("path"), path).unwrap();
    let stop = data.with_extension("stop");
    let until = Instant::now() + Duration::from_secs(30);
    while !stop.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    0
}

/// A process that only waits, until the file `stop` exists (at most 60 s).
fn linger(stop: &Path) -> i32 {
    let until = Instant::now() + Duration::from_secs(60);
    while !stop.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    0
}

/// Another child of this process, started from a thread of its own: held after its fork and
/// before its exec (where it holds a copy of every descriptor this process had open at the
/// fork) until `go` or `stop` exists, it says so by making `at`; then it is `--linger` until
/// `stop`. Its handle comes on the channel once it has made its exec.
fn other_child(at: &Path, go: &Path, stop: &Path) -> std::sync::mpsc::Receiver<Child> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap();
    let (a, g, s) = (c(at), c(go), c(stop));
    let stop = stop.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.arg("--linger").arg(&stop).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // SAFETY: system calls on names made before the fork; nothing is allocated.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut cmd, move || {
                let f = libc::open(a.as_ptr(), libc::O_CREAT | libc::O_WRONLY | libc::O_CLOEXEC, 0o600 as libc::c_uint);
                if f >= 0 {
                    libc::close(f);
                }
                let pause = libc::timespec { tv_sec: 0, tv_nsec: 10_000_000 };
                for _ in 0..6000 {
                    if libc::access(g.as_ptr(), libc::F_OK) == 0 || libc::access(s.as_ptr(), libc::F_OK) == 0 {
                        break;
                    }
                    libc::nanosleep(&pause, std::ptr::null_mut());
                }
                Ok(())
            });
        }
        let _ = tx.send(cmd.spawn().unwrap());
    });
    rx
}

/// N1: born holding the lock (6.0, B1). (a) The worker's child held after its fork and
/// before its exec, the daemon's process killed: a daemon is refused by the data directory's
/// lock, which the child holds a copy of until its exec; the child released to its exec and
/// held before the sidecar's first instruction, a daemon started: it sees the lock held,
/// answers `NotKnown`, claims nothing and replaces no `launch.json`; released, the child
/// binds as the one generation. (b) An independent attempt on the lock at each point where
/// the gap was: after `launch.json`, after the fork, before the sidecar's first instruction:
/// each refused. (c) Another child of the daemon held between its fork and its exec (made
/// while the worker's spawn held the lock) while the sidecar is killed: the lock is held, by
/// nothing identified; released, it is free. (d) That other child after its exec, living on:
/// the lock is free as soon as the sidecar is gone.
fn n1() {
    use sidecars::Holding;
    use workriver_sidecar::host::lock::{Refused, try_once};
    let held = |d: &Path| matches!(try_once(d), Err(Refused::Held));
    {
        let owner = Owner::new();
        let data = owner.data.clone();
        let port = free_port();
        let mut d = DaemonProcess::spawn(&data, port, &["--world", "", "--gated"]);
        let x = AgentId::parse(&ready(&data)[0]).unwrap();
        let xdir = data.join("agents").join(x.as_str());
        until("the spawn after its launch.json", || data.with_extension("written").exists().then_some(()));
        assert!(xdir.join("launch.json").exists());
        assert!(held(&xdir), "(b) after launch.json");
        std::fs::write(data.with_extension("go1"), "").unwrap();
        until("the child after its fork", || data.with_extension("forked").exists().then_some(()));
        assert!(held(&xdir), "(b) after the fork");
        let launch = std::fs::read(xdir.join("launch.json")).unwrap();
        d.kill();
        // Before its exec the child holds a copy of every descriptor the daemon had, the data
        // directory's lock among them (2.1): a daemon started now is refused.
        match open(&data, port, &Opts::default()) {
            Err(e) => assert!(format!("{e:#}").contains("another daemon runs"), "{e:#}"),
            Ok(_) => panic!("(a) a daemon started while a child of the last one holds its lock"),
        }
        std::fs::write(data.with_extension("go2"), "").unwrap();
        let sidecar = until("the sidecar before its loop", || sidecar_of(&xdir));
        assert!(held(&xdir), "(b) before the sidecar's first instruction");
        let c = Case::again(&data, port, Some(owner), &Opts::default(), false);
        c.until("(a) the new daemon looked", || c.spy.observed_of(&x, Observed::NotKnown) > 0);
        assert!(matches!(sidecars::holding(&xdir), Holding::Nothing(_)), "(a) held, by nothing identified");
        c.holds("(a) nothing claimed", || c.agent(&x).generation == 1 && c.spy.spawns_of(&x) == 0 && held(&xdir));
        assert_eq!(std::fs::read(xdir.join("launch.json")).unwrap(), launch, "(a) no launch.json replaced");
        std::fs::remove_file(data.with_extension("hold")).unwrap();
        c.until("(a) the child binds as the one generation", || c.state(&x) == AgentState::Idle);
        assert_eq!((c.agent(&x).generation, c.spy.spawns_of(&x)), (1, 0));
        assert_eq!(sidecars::holding(&xdir), Holding::Sidecar(workriver_sidecar::process::Identity { pid: sidecar.0, start: sidecar.1, boot: workriver_sidecar::process::boot().unwrap() }));
    }
    for exec_first in [false, true] {
        let what = if exec_first { "(d)" } else { "(c)" };
        let mut c = Case::lead(Opts::default());
        let (at, go, stop) = (c.data.with_extension("other-forked"), c.data.with_extension("other-go"), c.data.with_extension("other-stop"));
        let other: Arc<Mutex<Option<std::sync::mpsc::Receiver<Child>>>> = Arc::default();
        let made = {
            let (at, go, stop, other) = (at.clone(), go.clone(), stop.clone(), Arc::clone(&other));
            Arc::new(move || {
                // While the worker's spawn holds its lock's descriptor.
                *other.lock().unwrap() = Some(other_child(&at, &go, &stop));
                until("the other child after its fork", || at.exists().then_some(()));
            })
        };
        c.rt.gate(sidecars::Gates { written: Some(made), forked: None, listing: None });
        c.start_x();
        c.rt.gate(sidecars::Gates::default());
        let x = c.x();
        let xdir = c.dir(&x);
        let sidecar = sidecar_of(&xdir).unwrap();
        let rx = other.lock().unwrap().take().unwrap();
        let mut child = None;
        if exec_first {
            std::fs::write(&go, "").unwrap();
            child = Some(rx.recv_timeout(BOUND).expect("the other child made its exec"));
        }
        crash(&xdir, 1);
        until("the sidecar gone", || (!alive(sidecar.0, sidecar.1)).then_some(()));
        if !exec_first {
            c.holds("(c) the lock held by the other child before its exec", || held(&xdir) && c.state(&x) != AgentState::Stopped);
            assert!(matches!(sidecars::holding(&xdir), Holding::Nothing(_)), "(c) held, by nothing identified");
            std::fs::write(&go, "").unwrap();
            child = Some(rx.recv_timeout(BOUND).expect("the other child made its exec"));
        }
        c.until(&format!("{what} the lock free"), || !held(&xdir));
        c.until(&format!("{what} the worker known dead"), || c.state(&x) == AgentState::Stopped);
        let mut child = child.unwrap();
        assert!(matches!(child.try_wait(), Ok(None)), "{what} the other child lives on");
        std::fs::write(&stop, "").unwrap();
        assert!(child.wait().unwrap().success());
    }
}

/// W8: the daemon started with the marker of an agent in its environment starts a process
/// (through the PATH read's shell) that does not show it. Its own, read by the table, still
/// shows what it was started with: the daemon is excluded by its identity in `<data>/lock`,
/// never by an environment.
fn daemon_hands_no_marker_on() {
    use workriver_sidecar::process::{System, Table, Var};
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(&data).unwrap();
    let probe = dir.path().join("probe.sh");
    let seen = dir.path().join("seen");
    std::fs::write(&probe, "#!/bin/sh\nenv > \"$PROBE\"\nexec /bin/sh \"$@\"\n").unwrap();
    std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("--named")
        .arg(&data)
        .env("WORKRIVER_USER", "1")
        .env_remove("WORKRIVER_TOKEN")
        .env("WORKRIVER_AGENT", "a1/1/abc")
        .env("SHELL", &probe)
        .env("PROBE", &seen)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    until("the login shell's PATH read", || data.with_extension("path").exists().then_some(()));
    let env = std::fs::read_to_string(&seen).unwrap();
    assert!(env.lines().any(|l| l.starts_with("PROBE=")), "the probe saw its environment: {env}");
    assert!(!env.lines().any(|l| l.starts_with("WORKRIVER_")), "a WORKRIVER_ variable was handed on: {env}");
    assert_eq!(System.var(pid, "WORKRIVER_AGENT"), Var::Value("a1/1/abc".into()), "the daemon's own still shows it");
    let named = workriver_sidecar::host::lock::Holder::read(&data.join("lock")).unwrap();
    let row = System.row(pid).unwrap().unwrap();
    assert_eq!((named.pid, named.start, named.boot.as_str(), named.generation), (pid, row.start, workriver_sidecar::process::boot().unwrap().as_str(), None));
    std::fs::write(data.with_extension("stop"), "").unwrap();
    let status = until("the daemon's end", || child.try_wait().unwrap());
    assert_eq!(status.code(), Some(0));
}

/// X1: a process that reaps its children by itself cannot hold a child: its spawn refuses.
fn auto_reaping() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap()).arg("--auto-reap").arg(dir.path()).stdin(Stdio::null()).spawn().unwrap();
    let status = until("the role's exit", || child.try_wait().unwrap());
    assert_eq!(status.code(), Some(0), "the spawn was not refused");
}

/// Whether process `pid` holds a descriptor of the file at `path`: the product's read
/// (sidecar.md 14.1.2, commit 2), by the file's device and inode.
fn holds_file(pid: u32, path: &Path) -> bool {
    use workriver_sidecar::process::{FileId, Holds, System, Table};
    System.holds(pid, FileId::at(path).unwrap()).unwrap() == Holds::Yes
}

/// X3: a sidecar and its harness inherit only their standard streams, not a descriptor the
/// daemon's process holds open across exec.
fn sentinel_fd() {
    let dir = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(dir.path()).unwrap().join("sentinel");
    let f = std::fs::File::create(&path).unwrap();
    // SAFETY: clears close-on-exec on a descriptor this case owns.
    assert_eq!(unsafe { libc::fcntl(f.as_raw_fd(), libc::F_SETFD, 0) }, 0);
    assert!(holds_file(std::process::id(), &path), "the check sees it in this process");
    let mut c = Case::lead(Opts::default());
    // The worker's sidecar holds a sentinel of its own across exec.
    let inside = std::fs::canonicalize(&c.data).unwrap().join("sentinel");
    std::fs::write(&inside, "").unwrap();
    c.start_x();
    for a in [c.names.lead.clone(), c.x()] {
        let dir = c.dir(&a);
        let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
        assert!(!holds_file(sidecar.0, &path), "the sidecar of {a} inherited it");
        assert!(!holds_file(harness.0, &path), "the harness of {a} inherited it");
    }
    let dir = c.dir(&c.x());
    let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
    assert!(holds_file(sidecar.0, &inside), "the check sees the worker's sidecar's own");
    assert!(!holds_file(harness.0, &inside), "the worker's harness inherited its sidecar's");
    drop(c);
    drop(f);
}

/// The hello of `agent`'s generation `g` with protocol `p`.
fn hello_of(agent: &AgentId, g: u32, p: u32) -> String {
    let mut v: serde_json::Value = serde_json::from_str(&hello(agent, g)).unwrap();
    v["params"]["protocol"] = json!(p);
    v.to_string()
}

/// X4: a terminal refusal is written before its connection is closed: 20 of 20.
fn refused_then_closed() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let (token, g) = (c.sidecar_token(&x), c.agent(&x).generation);
    let mut got = 0;
    for _ in 0..20 {
        let mut w = Ws::connect(c.port, &token);
        assert!(w.send(hello_of(&x, g, 0)));
        if w.text_with("\"refused\"", BOUND).is_some_and(|t| t.contains("\"then\":\"close\"")) {
            got += 1;
        }
        assert!(w.closed_within(BOUND), "closed after its refusal");
    }
    assert_eq!(got, 20, "refusals read before the close");
    std::fs::remove_file(&hold).unwrap();
}

/// X4: a connection whose reader waits for room in the queue (the consumer held) still ends
/// when its buffer overflows, and its end is in the queue exactly once.
fn ends_under_backpressure() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let mut w = Ws::connect(c.port, &c.sidecar_token(&x));
    w.bind(&x, c.agent(&x).generation);
    c.until("x bound", || c.state(&x) == AgentState::Idle);
    let conn = *c.spy.hellos_of(&x).last().unwrap();
    // The consumer held in a spawn.
    *guard(&c.spy.hold) = Some("y".into());
    let new = NewWorker { name: "y".into(), harness: "codex".into(), model: None, dir: Some(c.data.join("work").display().to_string()) };
    std::fs::create_dir_all(c.data.join("work")).unwrap();
    c.parts().agents.start_worker(&c.tl(), &c.names.intent, &new).unwrap();
    c.until("the consumer held", || c.spy.holding.load(Ordering::SeqCst));
    // More than the connection's share: its reader waits for room.
    for n in 0..(agents::SHARE + 8) {
        assert!(w.send(json!({"jsonrpc": "2.0", "method": "head", "params": {"head": 2 + n}}).to_string()));
    }
    std::thread::sleep(LOOK);
    let end = Instant::now() + BOUND;
    while c.rt.publish(conn, FromDaemon::More) {
        assert!(Instant::now() < end, "the buffer never filled");
    }
    // The daemon's own end first, while the consumer is still held: the connection takes no
    // more, and its end is in the queue, once.
    let queue = c.spy.queue.get().unwrap();
    until("its end in the queue", || (queue.ends_waiting(conn) > 0).then_some(()));
    assert!(!c.rt.publish(conn, FromDaemon::More), "the connection is cut");
    c.holds("its end is in the queue once", || queue.ends_waiting(conn) == 1);
    // Then the peer, which sees the end once it uses the connection, as a sidecar does.
    assert!(w.closed_when_used(BOUND), "the connection ends while its reader waits for room");
    c.spy.go.store(true, Ordering::SeqCst);
    std::fs::remove_file(&hold).unwrap();
}

// ---- fix round 2 of the review --------------------------------------------------------------

/// Y1: the entry answers 401 only for "not authenticated" and "not a sidecar's token"; a store
/// that cannot be read answers 503, which a sidecar takes for a connection that failed.
fn store_fault_is_not_refused() {
    let c = Case::lead(Opts::default());
    let token = c.sidecar_token(&c.names.lead);
    c.n.raw().execute_batch("ALTER TABLE token RENAME TO token_away").unwrap();
    let status = upgrade_status(c.port_of(), Some(&token));
    c.n.raw().execute_batch("ALTER TABLE token_away RENAME TO token").unwrap();
    assert_eq!(status, 503, "a store fault is not a refusal");
    assert_eq!(upgrade_status(c.port_of(), Some(&token)), 101, "the same token, the store read again");
    assert_eq!(upgrade_status(c.port_of(), Some("not-a-token")), 401);
}

/// Y2: a daemon whose port is taken starts nothing: the listener is bound before anything
/// that could act.
fn taken_port() {
    let taken = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let owner = Owner::new();
    let why = match open(&owner.data, port, &Opts::default()) {
        Ok(_) => panic!("a daemon opened on a port another holds"),
        Err(e) => format!("{e:#}"),
    };
    assert!(why.contains(&port.to_string()), "{why}");
    drop(taken);
}

/// A data directory whose lock is a link to another file. The daemon opens its lock
/// without following a link, so it neither locks nor writes the file the link names: that
/// file is as it was, and the daemon does not open.
fn lock_link() {
    use std::os::unix::fs::DirBuilderExt;
    let owner = Owner::new();
    std::fs::DirBuilder::new().mode(0o700).create(&owner.data).unwrap();
    let elsewhere = owner.data.with_extension("elsewhere");
    std::fs::write(&elsewhere, "not a lock").unwrap();
    std::os::unix::fs::symlink(&elsewhere, owner.data.join("lock")).unwrap();
    let why = match open(&owner.data, free_port(), &Opts::default()) {
        Ok(_) => "it opened".to_string(),
        Err(e) => format!("{e:#}"),
    };
    assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), "not a lock", "{why}");
    assert_ne!(why, "it opened");
}

/// A data directory whose lock is a second name of another file (a hard link, as a restore
/// may leave): the daemon writes its identity into no file of two names, so the other
/// name's contents stay whole, and the daemon does not open.
fn lock_hardlink() {
    use std::os::unix::fs::DirBuilderExt;
    let owner = Owner::new();
    std::fs::DirBuilder::new().mode(0o700).create(&owner.data).unwrap();
    let other = owner.data.with_extension("other");
    std::fs::write(&other, "someone's data").unwrap();
    std::fs::hard_link(&other, owner.data.join("lock")).unwrap();
    let why = match open(&owner.data, free_port(), &Opts::default()) {
        Ok(_) => "it opened".to_string(),
        Err(e) => format!("{e:#}"),
    };
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "someone's data", "{why}");
    assert_ne!(why, "it opened");
}

/// Y3: a connection whose frame's handling panics still ends: its line goes, its writer ends
/// (the socket closes) and its end is told.
fn frame_panic_ends_the_connection() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let mut w = Ws::connect(c.port, &c.sidecar_token(&x));
    w.bind(&x, c.agent(&x).generation);
    c.until("x bound", || c.state(&x) == AgentState::Idle);
    c.spy.panic_frame.store(true, Ordering::SeqCst);
    assert!(w.send(json!({"jsonrpc": "2.0", "method": "head", "params": {"head": 2}}).to_string()));
    assert!(w.closed_within(BOUND), "the socket closes");
    c.until("its line gone", || c.rt.connections() == 1);
    c.until("its end told: the row lost", || c.state(&x) == AgentState::Lost);
    std::fs::remove_file(&hold).unwrap();
}

/// Y3: at a hang-up the writer has 2 s from that moment to write what was published, then it
/// is cut: a peer that reads nothing does not hold the end up.
fn hang_up_writes_out_within_its_bound() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let mut w = Ws::connect(c.port, &c.sidecar_token(&x));
    w.bind(&x, c.agent(&x).generation);
    c.until("x bound", || c.state(&x) == AgentState::Idle);
    let conn = *c.spy.hellos_of(&x).last().unwrap();
    // More than the system's buffers hold, to a peer that reads nothing: the writer waits.
    let big = "r".repeat(1 << 20);
    for _ in 0..48 {
        assert!(c.rt.publish(conn, FromDaemon::Refused { reason: big.clone(), speaks: None, then: None }));
    }
    std::thread::sleep(LOOK);
    let t = Instant::now();
    c.rt.hang_up(conn);
    c.until("its end told: the row lost", || c.state(&x) == AgentState::Lost);
    let took = t.elapsed();
    assert!(took < Duration::from_millis(3000), "cut 2 s after the hang-up: {took:?}");
    std::fs::remove_file(&hold).unwrap();
}

/// Z3: the writer's 2 s are counted from the hang-up, whatever the reader is doing: an
/// authentication that is still reading the store does not hold the end up.
fn hang_up_bound_while_a_frame_is_read() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let mut w = Ws::connect(c.port, &c.sidecar_token(&x));
    w.bind(&x, c.agent(&x).generation);
    c.until("x bound", || c.state(&x) == AgentState::Idle);
    let conn = *c.spy.hellos_of(&x).last().unwrap();
    // A writer that cannot write out (the peer reads nothing) ...
    let big = "r".repeat(1 << 20);
    for _ in 0..48 {
        assert!(c.rt.publish(conn, FromDaemon::Refused { reason: big.clone(), speaks: None, then: None }));
    }
    // ... and a frame whose authentication is still reading when the hang-up comes.
    c.spy.slow_frame.store(4000, Ordering::SeqCst);
    assert!(w.send(json!({"jsonrpc": "2.0", "method": "head", "params": {"head": 2}}).to_string()));
    c.until("the slow authentication runs", || c.spy.in_slow_frame.load(Ordering::SeqCst));
    let t = Instant::now();
    c.rt.hang_up(conn);
    c.until("its end told: the row lost", || c.state(&x) == AgentState::Lost);
    let took = t.elapsed();
    assert!(took < Duration::from_millis(2600), "cut 2 s after the hang-up, not after the read: {took:?}");
    c.until("the slow authentication ended", || !c.spy.in_slow_frame.load(Ordering::SeqCst));
    std::fs::remove_file(&hold).unwrap();
}

/// Y4: a kill at the launch deadline that cannot be done now leaves the deadline owed: it
/// comes again after the pause and ends the launch.
fn deadline_kill_not_now() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), launch: Duration::from_secs(2), again: Duration::from_secs(1), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    c.spy.kills_not_now.store(1, Ordering::SeqCst);
    let work = c.data.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let new = NewWorker { name: "x".into(), harness: "codex".into(), model: None, dir: Some(work.display().to_string()) };
    let x = c.parts().agents.start_worker(&c.tl(), &c.names.intent, &new).unwrap();
    c.names.x = Some(x.clone());
    c.until("its sidecar is started", || sidecar_of(&c.dir(&x)).is_some());
    let p = sidecar_of(&c.dir(&x)).unwrap();
    c.until("the launch failed", || c.state(&x) == AgentState::Stopped);
    assert_eq!(c.spy.kills_of(&x), 2, "the first kill could not be done; the deadline came again");
    c.until("the sidecar gone", || !alive(p.0, p.1));
    std::fs::remove_file(&hold).unwrap();
}

/// Z1: what the harness makes in the user's project keeps the caller's mask: the daemon sets
/// no mask of its own (its records are kept private by their directory).
fn harness_keeps_the_callers_mask() {
    // SAFETY: umask only changes this process's mask; no case runs beside this one.
    let old = unsafe { libc::umask(0o022) };
    let work = tempfile::tempdir().unwrap();
    std::fs::write(work.path().join("make-here"), "").unwrap();
    let mode = |n: &str| std::fs::metadata(work.path().join(n)).map(|m| m.permissions().mode() & 0o777);
    let c = Case::lead(Opts::default());
    assert!(!work.path().starts_with(&c.data));
    let new = NewWorker { name: "x".into(), harness: "codex".into(), model: None, dir: Some(work.path().display().to_string()) };
    let x = c.parts().agents.start_worker(&c.tl(), &c.names.intent, &new).unwrap();
    c.until("x idle", || c.state(&x) == AgentState::Idle);
    let made = (mode("made-file").unwrap(), mode("made-dir").unwrap());
    drop(c);
    // SAFETY: as above.
    unsafe { libc::umask(old) };
    assert_eq!(made, (0o644, 0o755), "a file and a directory the harness made under the caller's mask 022");
}

/// Z4: the cleanup asks every fixture's end whatever can be read of them: with every record
/// of their identities gone, the sidecars and harnesses still end, and the harnesses it can
/// no longer check are reported.
fn cleanup_without_identities() {
    let c = Case::new();
    let x = c.x();
    let dirs = [c.dir(&c.names.lead), c.dir(&x)];
    let named: Vec<(u32, u64)> = dirs.iter().flat_map(|d| [sidecar_of(d).unwrap(), harness_of(d).unwrap()]).collect();
    for d in &dirs {
        std::fs::remove_file(d.join("sidecar.pid")).unwrap();
        std::fs::remove_file(d.join("harness.json")).unwrap();
    }
    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || drop(c)));
    let why = ended.expect_err("a cleanup it could not verify is reported");
    let why = why.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(why.contains("identity cannot be read"), "{why}");
    let until = Instant::now() + BOUND;
    while named.iter().any(|p| alive(p.0, p.1)) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(named.iter().all(|p| !alive(p.0, p.1)), "every fixture ended: {named:?}");
}

/// Z4: a descriptor held above the limit the daemon has when a worker starts (a supervisor
/// that lowered its limit after it opened one) is not inherited. In a process of its own, so
/// that the limit it lowers is no other case's.
fn sentinel_above_the_limit() {
    let mut child = Command::new(std::env::current_exe().unwrap()).arg("--alone").stdin(Stdio::null()).spawn().unwrap();
    let until = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if Instant::now() >= until {
            // This case's own child, not reaped: its handle ends it.
            let _ = child.kill();
            let _ = child.wait();
            panic!("the case's process did not end within 60 s");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(status.success(), "the case in its own process: {status}");
}

/// The process of `sentinel_above_the_limit`: a free descriptor taken above 1500 (the soft
/// limit raised to reach it, within the hard one), then the soft limit lowered to 1024, below
/// it, and a worker started.
fn alone() -> i32 {
    let dir = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(dir.path()).unwrap().join("high");
    let file = std::fs::File::create(&path).unwrap();
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: reads this process's limit into a local struct.
    assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) }, 0);
    let floor: libc::c_int = 1500;
    assert!(limit.rlim_max > 2048, "a hard descriptor limit above 2048 is needed: {}", limit.rlim_max);
    let raised = libc::rlimit { rlim_cur: limit.rlim_cur.max(2048), rlim_max: limit.rlim_max };
    // SAFETY: this process's own limit, within its hard limit.
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raised) }, 0);
    // SAFETY: the lowest free descriptor from `floor` on, a copy of one this process owns;
    // F_DUPFD leaves close-on-exec clear on it.
    let high = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD, floor) };
    assert!(high >= floor, "a free descriptor above {floor}: {high}");
    let lowered = libc::rlimit { rlim_cur: 1024, rlim_max: limit.rlim_max };
    // SAFETY: this process's own soft limit, below the descriptor it holds.
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &lowered) }, 0);
    assert!(holds_file(std::process::id(), &path), "the check sees it in this process");
    let mut c = Case::lead(Opts::default());
    c.start_x();
    let xdir = c.dir(&c.x());
    for p in [sidecar_of(&xdir).unwrap(), harness_of(&xdir).unwrap()] {
        assert!(!holds_file(p.0, &path), "a descriptor above the limit was inherited by {}", p.0);
    }
    drop(c);
    0
}

/// The cases, by name.
/// T7 (sidecar.md 14.1.2; 2.5): TERM to the sidecar of a running agent, no close given. It
/// is a close by hand: the harness, identified before, is gone, and the row is `closed` by
/// workriver (no close of anyone's).
fn t7() {
    let c = Case::new();
    let x = c.x();
    let dir = c.dir(&x);
    c.until("its harness is recorded", || harness_of(&dir).is_some());
    let (hp, hs) = harness_of(&dir).unwrap();
    let (sp, ss) = sidecar_of(&dir).unwrap();
    assert!(alive(hp, hs) && alive(sp, ss));
    assert!(workriver_sidecar::testing::signal_checked(sp, ss, libc::SIGTERM), "the sidecar went before the signal");
    c.until("the row is closed", || c.state(&x) == AgentState::Closed);
    c.until("its harness is gone", || !alive(hp, hs));
    c.until("its sidecar is gone", || !alive(sp, ss));
    let r = c.agent(&x);
    assert_eq!(r.closed_generation, Some(r.generation), "{r:?}");
    let outcome: serde_json::Value = serde_json::from_str(r.close_outcome.as_deref().unwrap()).unwrap();
    assert!(outcome["ended"].as_array().unwrap().iter().any(|p| p["pid"] == hp), "{outcome}");
}

// ---- 14.1.2: the list (6.3) ---------------------------------------------------------------

use workriver::agents::{Entry, Found, ListedAs, Listing};
use workriver_sidecar::testing::shapes::{Shapes, left_made};

impl Case {
    /// The shapes `shapes` started by `a`'s harness of generation `g` (the script `spawn`),
    /// under their guard.
    fn spawn_shapes(&self, a: &AgentId, g: u32, shapes: &[&str]) -> Shapes {
        let dir = self.dir(a);
        std::fs::write(dir.join("shapes"), shapes.join("\n")).unwrap();
        let mut s = Shapes::new(&dir.join(format!("spawned-{g}")));
        let m = thing(&self.post(a, "spawn"));
        self.until("the spawn is taken", || self.dstate(&m).0 != State::Waiting);
        s.read();
        s
    }

    /// `a`'s sidecar of generation `g` crashes; its harness goes with it, the row is
    /// `stopped` and the dead generation's file is read to its end (as K2 waits for it).
    fn stop_dead(&self, a: &AgentId, g: u32) {
        let dir = self.dir(a);
        let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
        crash(&dir, g);
        self.until("the harness gone with its sidecar", || !alive(harness.0, harness.1) && !alive(sidecar.0, sidecar.1));
        self.until("the row stopped", || self.state(a) == AgentState::Stopped);
        self.until("the dead generation's file read to its end", || self.position(a) == Some((g, head_of(&dir))));
        let in_progress = format!("SELECT COUNT(*) FROM delivery WHERE agent_id = '{}' AND state IN ('handed', 'taken')", a.as_str());
        self.until("what it was given is settled", || self.count(&in_progress) == 0);
    }

    fn list(&self) -> Listing {
        self.parts().agents.processes().unwrap()
    }
}

/// The entries of `l` for the process `(pid, start)`.
fn entries_of(l: &Listing, (pid, start): (u32, u64)) -> Vec<Entry> {
    l.entries.iter().filter(|e| e.pid == pid && e.start == start).cloned().collect()
}

/// What the fixtures made and is still there, checked after a case.
fn none_left() {
    let left = left_made();
    assert!(left.is_empty(), "{left:?}");
}

/// G1: the list of a running worker's `far` and `second`, and of `both` in its two forms; again
/// once the worker is `stopped`.
fn g1() {
    let mut c = Case::lead(Opts::default());
    let lead = c.names.lead.clone();
    std::fs::write(c.data.join("other-agent"), lead.as_str()).unwrap();
    c.start_x();
    let x = c.x();
    let boot = workriver_sidecar::process::boot().unwrap();
    {
        let s = c.spawn_shapes(&x, 1, &["far", "second", "both:agent", "both:tag"]);
        let session = c.agent(&x).session.expect("its session");
        let l = c.list();
        let marker = format!("WORKRIVER_AGENT={}/1/test", x.as_str());
        let far = entries_of(&l, s.of("far"));
        assert_eq!(far.len(), 1, "{l:?}");
        assert_eq!((&far[0].agent, &far[0].found, far[0].listed, far[0].fence, &far[0].boot, far[0].sidecar), (&x, &Found::Marker(marker.clone()), ListedAs::Generation, Some(1), &boot, false));
        let second = entries_of(&l, s.of("second"));
        assert_eq!(second.len(), 1, "{l:?}");
        assert_eq!((&second[0].agent, &second[0].found, second[0].listed, second[0].fence, &second[0].boot), (&x, &Found::Marker(format!("FAKE_SESSION={session}")), ListedAs::Generation, Some(1), &boot));
        // Under that agent, once, by its marker's generation (the worker's): the lead's
        // present one or a generation its row has left.
        let other = entries_of(&l, s.of("both:agent"));
        assert_eq!(other.len(), 1, "once: {l:?}");
        let as_lead = if c.agent(&lead).generation == 1 { ListedAs::Generation } else { ListedAs::Leftover };
        assert_eq!((&other[0].agent, &other[0].found, other[0].listed), (&lead, &Found::Marker(format!("WORKRIVER_AGENT={}/1/test", lead.as_str())), as_lead));
        assert!(entries_of(&l, s.of("both:tag")).is_empty(), "another directory's tag is not listed: {l:?}");
        // Its sidecar, marked as such; one entry of it marked.
        let (sp, st) = sidecar_of(&c.dir(&x)).unwrap();
        let marked: Vec<&Entry> = l.entries.iter().filter(|e| e.agent == x && e.sidecar).collect();
        assert_eq!(marked.len(), 1, "{l:?}");
        assert_eq!((marked[0].pid, marked[0].start), (sp, st));
        // Stopped: both are leftovers, with the same fence.
        c.stop_dead(&x, 1);
        let l = c.list();
        let far = entries_of(&l, s.of("far"));
        assert_eq!((far.len(), far[0].listed, far[0].fence), (1, ListedAs::Leftover, Some(1)), "{l:?}");
        let second = entries_of(&l, s.of("second"));
        assert_eq!((second.len(), second[0].listed, second[0].fence), (1, ListedAs::LeftoverBySecond, Some(1)), "{l:?}");
        assert!(entries_of(&l, s.of("both:tag")).is_empty(), "{l:?}");
        assert!(!l.entries.iter().any(|e| e.agent == x && e.sidecar), "no sidecar runs: none marked");
    }
    none_left();
}

/// The harness a dead sidecar left is an entry of the list whatever its environment shows,
/// found by `harness.json`, listed as such (sidecar.md 6.3): the lock free, the record naming
/// a live process of the generation `launch.json` names.
fn harness_left() {
    let c = Case::new();
    let x = c.x();
    let m = thing(&c.post(&x, "chatty"));
    c.until("the chatty turn runs", || c.dstate(&m).0 != State::Waiting);
    let dir = c.dir(&x);
    let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
    crash(&dir, 1);
    c.until("the sidecar gone, the lock free", || !alive(sidecar.0, sidecar.1) && workriver_sidecar::host::lock::try_once(&dir).is_ok());
    assert!(alive(harness.0, harness.1), "the harness outlives its sidecar");
    let l = c.list();
    let e = entries_of(&l, harness);
    assert_eq!(e.len(), 1, "one entry, whatever its marker shows: {l:?}");
    assert_eq!((&e[0].agent, &e[0].found, e[0].listed, e[0].fence, e[0].sidecar), (&x, &Found::Record, ListedAs::HarnessLeft, Some(1), false));
}

/// G2: an entry is one fact. A stopped worker with a `second`; the list's read held between its
/// first fences and the table while the worker is resumed; released: the read is made again
/// and gives the entry as the live generation's, with the new fence.
fn g2() {
    let c = Case::new();
    let x = c.x();
    {
        let s = c.spawn_shapes(&x, 1, &["second"]);
        c.stop_dead(&x, 1);
        let (reached, go) = (c.data.join("list-reached"), c.data.join("list-go"));
        let calls = Arc::new(AtomicU64::new(0));
        let (r, g, n) = (reached.clone(), go.clone(), Arc::clone(&calls));
        let held: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if n.fetch_add(1, Ordering::SeqCst) == 0 {
                std::fs::write(&r, "").unwrap();
                let until = Instant::now() + BOUND;
                while !g.exists() && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        });
        c.rt.gate(sidecars::Gates { written: None, forked: None, listing: Some(held) });
        let agents = c.parts().agents;
        let listed = std::thread::scope(|scope| {
            let h = scope.spawn(|| agents.processes().unwrap());
            c.until("the list's read is held", || reached.exists());
            assert_eq!(c.parts().agents.resume(&c.tl(), &x).unwrap(), 2);
            c.until("generation 2 is up", || c.state(&x) == AgentState::Idle && c.agent(&x).generation == 2);
            std::fs::write(&go, "").unwrap();
            h.join().unwrap()
        });
        assert!(calls.load(Ordering::SeqCst) >= 2, "the read was made again");
        let e = entries_of(&listed, s.of("second"));
        assert_eq!(e.len(), 1, "{listed:?}");
        assert_eq!((&e[0].agent, e[0].listed, e[0].fence), (&x, ListedAs::Generation, Some(2)), "never the old attribution with the new fence: {listed:?}");
    }
    none_left();
}

const CASES: &[(&str, fn())] = &[("e1", e1), ("e2", e2), ("e3", e3), ("e3a", e3a), ("e3b", e3b), ("e4", e4), ("e5", e5), ("r1", r1), ("r3", r3), ("a1", a1), ("c1", c1), ("c2", c2), ("k1", k1), ("l1", l1), ("r2", r2), ("k1x", k1x), ("k2", k2), ("k3", k3), ("k4", k4), ("b1", b1), ("b2", b2), ("s1", s1), ("s2", s2), ("l2", l2), ("l3", l3), ("l4", l4), ("a2", a2), ("a3", a3), ("a4", a4), ("private_data", private_data), ("auto_reaping", auto_reaping), ("sentinel_fd", sentinel_fd), ("refused_then_closed", refused_then_closed), ("ends_under_backpressure", ends_under_backpressure), ("store_fault_is_not_refused", store_fault_is_not_refused), ("taken_port", taken_port), ("frame_panic_ends_the_connection", frame_panic_ends_the_connection), ("hang_up_writes_out_within_its_bound", hang_up_writes_out_within_its_bound), ("deadline_kill_not_now", deadline_kill_not_now), ("harness_keeps_the_callers_mask", harness_keeps_the_callers_mask), ("hang_up_bound_while_a_frame_is_read", hang_up_bound_while_a_frame_is_read), ("sentinel_above_the_limit", sentinel_above_the_limit), ("cleanup_without_identities", cleanup_without_identities), ("w8", daemon_hands_no_marker_on), ("n1", n1), ("t7", t7), ("lock_link", lock_link), ("lock_hardlink", lock_hardlink), ("g1", g1), ("g2", g2), ("harness_left", harness_left)];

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
