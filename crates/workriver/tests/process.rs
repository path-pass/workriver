//! N2.2's acceptance (docs/design/next/sidecar.md 14.1.1): the daemon put together by `node`,
//! its real runtime starting real sidecar processes over the real WebSocket, each running the
//! sidecar's loop with the fake harness. This binary has its own `main` and plays every role:
//! started as `--host [--hold <file>] <dir>` it is a sidecar (the fake adapter), as
//! `--fake-harness` the fake harness, as `--daemon <data> <port> [--world <text>]` a daemon
//! that runs until it is killed. With no role it runs each case in a process of its own
//! (`--case NAME`), free to change its signal actions and descriptor limit. Arguments that
//! are not flags choose cases by a part of their name.
//!
//! Runs are serial by default. Set PROCESS_JOBS to a positive integer to run that many
//! cases or link points at once. Each point keeps its control and cuts together.
//! The elapsed-time checks (--ignored) always run serially. On a Mac on 2026-12-17
//! the default set and --link all together took 29 min 20 s serially and 9 min 11 s with four.
//!
//! Link cases watch both services with one guard for a hung run. Every process a
//! case started (sidecars, harnesses, daemons) is ended by its guard, by pid and start time,
//! also when the case fails; ports are chosen by the system and never 47820.

mod node;
mod link;
#[path = "process/approval.rs"]
mod approval;
#[path = "process/old.rs"]
mod old;
#[path = "process/owner.rs"]
mod owner;
#[path = "process/runner.rs"]
mod runner;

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
use workriver::agents::{self, ActionId, AgentState, ChildId, Conn, Detected, Event, Fail, Handle, Killed, Launch, NewWorker, OBSERVE_AGAIN, Observed, Local, Runtime, SweepTarget, Timings, Unknown};
use workriver::delivery::{Delivery, Kind, State, reason};
use workriver::ids::{AgentId, IntentId, MessageId, ThingId};
use workriver::node::{self as daemon_node, Opened, Settings};
use workriver_chat::{Channel, Place, Places, Recipient, Scope, Who};
use workriver_sidecar::launch::HarnessFile;
use workriver_sidecar::protocol::{FromDaemon, PROTOCOL};
use workriver_sidecar::testing::program;
use workriver::store::{Sqlite, rusqlite::OptionalExtension as _};
use workriver_unit::Backend;

/// How long a case looks for what must not happen.
const LOOK: Duration = Duration::from_secs(1);
// The link tests have their own guard. Each other case runs in a fresh process.
// A guard can fail a hung case, never complete a step or release a hold.
const BOUND: Duration = Duration::from_secs(10);
const READ_BACK: Duration = Duration::from_secs(3);
static CASE_END: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(|| {
    let spent = std::env::var_os("CASE_SPENT").is_some();
    Instant::now() + if spent { Duration::ZERO } else { 4 * Bounds::default().launch }
});

// A lost connection takes Retry::Soon, including at most a quarter of the pause in jitter.
fn reconnect_deadline() -> Instant {
    let most = workriver_sidecar::host::RECONNECT_MOST;
    Instant::now() + most + most / 4 + READ_BACK
}

fn close_deadline() -> Instant {
    Instant::now() + workriver_sidecar::host::ending::CLOSE_ALL + READ_BACK
}

// sweep.rs:255–270, end: the set gets one TERM wait and one KILL wait.
fn marker_deadline(from: Instant) -> Instant {
    from + sidecars::AFTER_TERM + sidecars::AFTER_KILL + READ_BACK
}

// sweep.rs:720–726, of_agent: first free the identified sidecar's lock.
fn sidecar_deadline(from: Instant, bounds: Bounds) -> Instant {
    from + bounds.young + sidecars::LOCK_GRACE + sidecars::AFTER_KILL + READ_BACK
}

// Step 4 ends all remaining entries together, with one read-back in all.
fn carry_deadline(from: Instant, bounds: Bounds) -> Instant {
    sidecar_deadline(from, bounds) + sidecars::AFTER_TERM + sidecars::AFTER_KILL
}

fn remaining() -> Duration {
    CASE_END.checked_duration_since(Instant::now()).expect("the case hung")
}

/// This process's connection reports and the machine's sends to previous sidecars.
static CONNECTION_LOG: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// The writer of [`CONNECTION_LOG`].
struct ConnectionLog;

impl std::io::Write for ConnectionLog {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        CONNECTION_LOG.lock().unwrap_or_else(PoisonError::into_inner).extend_from_slice(b);
        Ok(b.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// [`CONNECTION_LOG`] as text.
fn connection_log() -> String {
    String::from_utf8_lossy(&CONNECTION_LOG.lock().unwrap_or_else(PoisonError::into_inner)).into_owned()
}

fn main() {
    runner::watch();
    if matches!(std::env::args().nth(1).as_deref(), Some("serve" | "machine" | "open")) {
        return approval::run().unwrap();
    }
    std::sync::LazyLock::force(&CASE_END);
    // SAFETY: one thread runs in this process yet. What it starts has a guard of its own.
    unsafe { std::env::remove_var("CASE_SPENT") };
    // `RUST_LOG` shows what the daemon logs (its failures among it), on standard error; what
    // it logs of its sidecars' connections is kept too (`CONNECTION_LOG`).
    {
        use tracing_subscriber::Layer as _;
        use tracing_subscriber::layer::SubscriberExt as _;
        use tracing_subscriber::util::SubscriberInitExt as _;
        let connections = tracing_subscriber::filter::Targets::new()
            .with_target("workriver::agents::sidecars::connection", tracing_subscriber::filter::LevelFilter::INFO)
            .with_target("workriver::agents::sidecars::processes", tracing_subscriber::filter::LevelFilter::WARN);
        let _ = tracing_subscriber::registry()
            .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr).with_filter(tracing_subscriber::EnvFilter::from_default_env()))
            .with(tracing_subscriber::fmt::layer().with_ansi(false).with_writer(|| ConnectionLog).with_filter(connections))
            .try_init();
    }
    let args: Vec<String> = std::env::args().collect();
    owner::register(args.get(1).is_some_and(|a| a == "--case"));
    let code = match args.get(1).map(String::as_str) {
        Some("-p") => claude(&args),
        Some("app-server") => codex(),
        Some("--fake-harness") => {
            // The case can hold the first launch before the harness answers its adapter.
            if let Some(end) = std::env::var_os("FAKE_END") {
                let end = Path::new(&end);
                let hold = end.with_file_name("hold-start");
                Fixture.until("release of the harness", End::Released, || (end.exists() || !hold.exists()).then_some(()));
            }
            // A harness that makes a file and a directory in its working directory, as a
            // harness does in the user's project, when the case asks for it there.
            if Path::new("make-here").is_file() {
                std::fs::write("made-file", "").unwrap();
                std::fs::create_dir("made-dir").unwrap();
            }
            let code = program::fake_harness();
            let down = std::env::var_os("FAKE_DOWN").is_some_and(|p| Path::new(&p).exists());
            assert!(code == 0 || (down && code == 1), "fake harness exited with {code}");
            code
        }
        Some("--host") => host(&args[2..]),
        Some("--shape") => program::shape(&args[2..]),
        Some("--output-cost") => link::cost::run(&args[2..]),
        Some("--output-files") => link::cost::files(&args[2..]),
        Some("--joining") => link::joining::measure(args[2].parse().unwrap()),
        Some("--output-day") => link::day::measure(args[2].parse().unwrap()),
        Some("--link") => link::cases(&args[2..], false),
        Some("--case") if args[2] == "--link" => link::cases(&args[3..], true),
        Some("--link-data-service") => link::data_service(&args[2..]),
        Some("--link-machine-service") => link::machine_service(&args[2..]),
        Some("--daemon") => daemon(&args[2..]),
        Some("--named") => named(&args[2..]),
        Some("--linger") => linger(Path::new(&args[2])),
        Some("--own") => i32::from(!owner::own(&args[2], args[3].parse().unwrap())),
        Some("--fault") => runner::fault(&args[2]),
        Some("--case") if args[2] == "--fault-cells" => runner::fault_cells(&args[3]),
        Some("--case") => {
            let (_, run) = CASES.iter().find(|(name, _)| *name == args[2]).expect("a named case");
            run();
            0
        }
        _ => cases(&args[1..]),
    };
    std::process::exit(code);
}

// ---- the roles ---------------------------------------------------------------------------

// A case may read a marker as soon as it appears. Give each writer its own
// temporary name beside the marker, so even concurrent reports publish whole.
fn written_marker(marker: &Path, contents: impl AsRef<[u8]>) -> std::io::Result<tempfile::NamedTempFile> {
    let mut file = tempfile::NamedTempFile::new_in(marker.parent().unwrap())?;
    file.write_all(contents.as_ref())?;
    Ok(file)
}

fn publish_marker(marker: PathBuf, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    written_marker(&marker, contents)?.persist(marker)?;
    Ok(())
}

/// A sidecar: its pid and start time in its directory first (for the guard), the fake
/// harness's log and release file in its directory, then, while the hold file exists, nothing: a sidecar that has not yet connected.
fn host(args: &[String]) -> i32 {
    let dir = PathBuf::from(args.last().expect("the instance directory"));
    let me = std::process::id();
    if let Some(start) = workriver_sidecar::process::start(me) {
        let _ = publish_marker(dir.join("sidecar.pid"), format!("{me} {start}"));
    }
    let data = dir.parent().and_then(Path::parent).expect("the data directory").to_path_buf();
    let generation = serde_json::from_slice::<serde_json::Value>(&std::fs::read(dir.join("launch.json")).unwrap_or_default()).ok().and_then(|v| v["generation"].as_u64()).unwrap_or(0);
    if args.iter().any(|a| a == "--link-host") { link::host(&dir); }
    // SAFETY: one thread runs in this process yet.
    unsafe {
        // The case's harness executable is this binary (`claude`, `codex`). Use the real adapter.
        if data.join("real-adapters").exists() {
            std::env::set_var("FAKE_TABLE", "1");
        }
        // The script `spawn` (sidecar.md 14.1.2): its shapes in `shapes`, what it started in
        // `spawned-<generation>`; another agent's marker for `both:agent` when the case names one.
        std::env::set_var("FAKE_SPAWN", dir.join("shapes"));
        std::env::set_var("FAKE_SPAWNED", dir.join(format!("spawned-{generation}")));
        if let Ok(other) = std::fs::read_to_string(data.join("other-agent")) {
            std::env::set_var("FAKE_OTHER_AGENT", other.trim());
        }
        // Its loop holds while `freeze-<generation>` exists (the case's `freeze`).
        std::env::set_var(workriver_sidecar::host::FAIL, if data.parent().unwrap().join("fail-begun").exists() && generation==2 { "after:begun:2" } else if data.join("pause-close").exists() { "pause:close" } else { "files" });
        std::env::set_var("FAKE_END", data.join("end"));
        std::env::set_var("FAKE_LOG", dir.join("harness.log"));
        std::env::set_var("FAKE_RELEASE", dir.join("release"));
        std::env::set_var("FAKE_DOWN", dir.join("down"));
        std::env::set_var("FAKE_MUTE", dir.join("mute"));
        // Its harness ends by itself when `harness-stop` appears (V10).
        std::env::set_var("FAKE_STOP", dir.join("harness-stop"));
        // Its harness outlives its input while `linger` is there (H3).
        std::env::set_var("FAKE_LINGER", dir.join("linger"));
    }
    // The case's channel to it: `die-<generation>` ends it as a crash would, `end` (the case's
    // cleanup) likewise. Watch the case itself too, including during every hold.
    let (die, end) = (dir.join(format!("die-{generation}")), data.join("end"));
    let case_gone = owner::case_gone();
    std::thread::spawn(move || {
        loop {
            if die.exists() || end.exists() || case_gone() {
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
        while hold.try_exists().unwrap() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let code = program::host(&dir, program::lock_fd(args));
    // U2: the host has dropped the instance lock, but this process has not exited.
    let hold = dir.join("hold-after-unlock");
    Fixture.until("release after unlock", End::Released, || (!hold.try_exists().unwrap()).then_some(()));
    code
}

/// A daemon until it is killed. With `--world <texts>`: it makes the world first, then
/// posts each of the texts (`,` between them) to its worker when it is idle, or, with
/// `--to-lead`, from its worker to the lead; with `--starting` it starts its worker instead
/// with its sidecar held (the file `<data>.hold`) and posts nothing. Then it writes `ready` in
/// the data directory: the things posted, or the worker's id, a line each.
fn daemon(args: &[String]) -> i32 {
    let case_gone = owner::case_gone();
    std::thread::spawn(move || {
        while !case_gone() {
            std::thread::sleep(Duration::from_millis(10));
        }
        // SAFETY: end this process even if a daemon thread is held.
        unsafe { libc::_exit(137) };
    });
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
            let mut c = Case::build(up, data.clone(), port, None, false, true);
            let at = args.iter().position(|a| a == "--hold-at").map(|i| args[i + 1].clone());
            let ready: Vec<String> = if let Some(point) = at {
                // V4: the worker's launch held at `point` (a sweep's or the spawn's) for the test
                // to kill this daemon there: `<data>.at` made, then nothing more. `first`: its
                // first start's sweep, before any `launch.json`; else generation 1 runs with a
                // `far`, is stopped and resumed, and generation 2's launch is held.
                let reached = data.with_extension("at");
                let (want, first) = if point == "first" { ("lock".to_string(), true) } else { (point.clone(), false) };
                let hold: Arc<dyn Fn(&str, &ActionId) + Send + Sync> = Arc::new(move |p: &str, a: &ActionId| {
                    if p == want && a.0.starts_with("launch:") {
                        std::fs::write(&reached, "").unwrap();
                        loop {
                            std::thread::sleep(Duration::from_secs(60));
                        }
                    }
                });
                let gate = sidecars::Gates { sweep_at: Some(hold), ..sidecars::Gates::default() };
                if first {
                    c.local().gate(gate);
                    vec![c.start_x_unwaited().as_str().to_owned()]
                } else {
                    c.start_x();
                    let x = c.x();
                    let s = c.spawn_shapes(&x, 1, &["far"]);
                    // The test's guard reads the same list and ends it.
                    std::mem::forget(s);
                    c.stop_dead(&x, 1);
                    c.local().gate(gate);
                    assert_eq!(c.resume(&x), 2);
                    vec![x.as_str().to_owned()]
                }
            } else if let Some(script) = args.iter().position(|a| a == "--script").map(|i| args[i + 1].clone()) {
                // A case's world made by this daemon, then the daemon killed by the test.
                match script.as_str() {
                    "old" => {
                        c.start_x();
                        c.start_manager(&[]);
                        let x = c.x();
                        c.post(&x, "chatty");
                        c.until("the worker ignores TERM and the end of its input", End::TestAction, || (c.state(&x) == AgentState::Working).then_some(()));
                        vec![c.manager().to_string(), c.names.lead.to_string(), x.to_string()]
                    }
                    // W7 holds a close or a launch just after TERM. Publish the instant
                    // on the machine clock so the parent charges the file read to this hold.
                    "w7" | "w7-before" => {
                        c.start_x();
                        let x = c.x();
                        std::mem::forget(c.spawn_shapes(&x, 1, &["spawner"]));
                        c.stop_dead(&x, 1);
                        let reached = data.with_extension("at");
                        let prefix = if script == "w7" { "close:" } else { "launch:" };
                        let hold = Arc::new(move |p: &str, a: &ActionId| {
                            if p == "termed" && a.0.starts_with(prefix) {
                                publish_marker(reached.clone(), sidecars::clock().unwrap().to_string()).unwrap();
                                loop {
                                    std::thread::sleep(Duration::from_secs(60));
                                }
                            }
                        });
                        c.local().gate(sidecars::Gates { sweep_at: Some(hold), ..sidecars::Gates::default() });
                        if script == "w7" {
                            let asked = sidecars::clock().unwrap();
                            c.close(&x, 1);
                            vec![x.as_str().to_owned(), asked.to_string()]
                        } else {
                            assert_eq!(c.resume(&x), 2);
                            vec![x.as_str().to_owned()]
                        }
                    }
                    // V3: the lead with `far` (its sends refused), crashed, its next generation
                    // up with `second` and `far`.
                    "v3" => {
                        let lead = c.names.lead.clone();
                        let g = c.agent(&lead).generation;
                        let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
                        c.sweeps(&held, &taps, |_, _| {});
                        let s = c.spawn_shapes(&lead, g, &["far"]);
                        guard(&held.refuse).insert(s.pid("far"));
                        std::mem::forget(s);
                        // The lead is started again by itself: its `stopped` may be too short
                        // to be seen.
                        c.crash_gone(&lead, g);
                        c.up(&lead, g + 1);
                        std::mem::forget(c.spawn_shapes(&lead, g + 1, &["second", "far"]));
                        std::mem::forget((held, taps));
                        vec![lead.as_str().to_owned(), g.to_string()]
                    }
                    // U4: the worker's harness made a program whose environment the system does
                    // not show, its sidecar killed.
                    "u4" => {
                        c.start_x();
                        let x = c.x();
                        let dir = c.dir(&x);
                        c.post(&x, "hide");
                        c.until("the harness hidden", End::TestAction, || dir.join("harness-stop.fifo").exists().then_some(()));
                        let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
                        crash(&dir, 1);
                        c.until("the sidecar gone, its harness not", End::TestAction, || (!alive(sidecar.0, sidecar.1) && alive(harness.0, harness.1)).then_some(()));
                        // `lost` while its harness may still run.
                        c.until("the row not running", End::Event, || matches!(c.state(&x), AgentState::Stopped | AgentState::Lost).then_some(()));
                        vec![x.as_str().to_owned()]
                    }
                    other => panic!("no script {other}"),
                }
            } else if flag("--starting") {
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
                    while !go1.try_exists().unwrap() {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                });
                let case = std::fs::File::open(data.with_extension("case")).unwrap();
                c.local().gate(sidecars::Gates {
                    written: Some(at_written),
                    forked: Some((data.with_extension("forked"), data.with_extension("go2"), Arc::new(case))),
                    ..sidecars::Gates::default()
                });
                vec![c.start_x_unwaited().as_str().to_owned()]
            } else if let Some(shapes) = args.iter().position(|a| a == "--shapes").map(|i| args[i + 1].clone()) {
                // The worker up with these shapes of its harness; the test's guard reads the
                // same list (`spawned-1`) and ends them.
                c.start_x();
                let x = c.x();
                let shapes: Vec<&str> = shapes.split(',').collect();
                std::mem::forget(c.spawn_shapes(&x, 1, &shapes));
                vec![x.as_str().to_owned()]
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
            publish_marker(data.join("ready"), ready.join("\n")).unwrap();
            std::mem::forget(c);
        }
        None if flag("--sweep-held") => {
            // U4's replay: the daemon opened again; the worker in `<data>.order` (its action and
            // the worker, a line each) closed, its harness's entry taken from the list and
            // written to `<data>.entry`, and the order of it asked and held at
            // `possibly_issued`: `<data>.at` made, then nothing more (the test kills this
            // daemon there). 6.5's sends to the harness are refused by its table from the start.
            let text = std::fs::read_to_string(data.with_extension("order")).unwrap();
            let (action, x) = text.split_once('\n').unwrap();
            let x = AgentId::parse(x).unwrap();
            let held = Arc::new(Held::default());
            guard(&held.refuse).insert(harness_of(&data.join("agents").join(x.as_str())).unwrap().0);
            let table: Arc<dyn workriver_sidecar::process::Table + Send + Sync> = held;
            up.rt.as_ref().unwrap().gate(sidecars::Gates { table: Some(Arc::clone(&table)), ..sidecars::Gates::default() });
            let c = Case::from_up(up, &data, port);
            c.close(&x, 1);
            let e = entries_of(&c.list(), harness_of(&c.dir(&x)).unwrap()).remove(0).entry;
            let line = entry_line(&e);
            publish_marker(data.with_extension("entry"), &line).unwrap();
            let (want, reached) = (action.to_string(), data.with_extension("at"));
            let hold: Arc<dyn Fn(&str, &ActionId) + Send + Sync> = Arc::new(move |p: &str, a: &ActionId| {
                if p == "issued" && a.0 == want {
                    std::fs::write(&reached, "").unwrap();
                    loop {
                        std::thread::sleep(Duration::from_secs(60));
                    }
                }
            });
            c.local().gate(sidecars::Gates { sweep_at: Some(hold), table: Some(table), ..sidecars::Gates::default() });
            c.local().sweep(&ActionId(action.into()), &SweepTarget::Processes(vec![entry_from(&line)]));
            std::mem::forget(c);
        }
        None => {
            std::mem::forget(up.opened.start().unwrap());
        }
    }
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

impl DaemonProcess {
    fn ready(&mut self, data: &Path) -> Vec<String> {
        self.wait(data, "the daemon's world", End::TestAction, || match std::fs::read_to_string(data.join("ready")) {
            Ok(text) => Some(text.lines().map(str::to_owned).collect()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => panic!("reading ready: {e}"),
        })
    }

    /// The daemon can publish its world before the machine accepts the launch.
    /// Once accepted, even a restart spends what remains of that generation's time.
    fn launch_deadline(&mut self, data: &Path, a: &AgentId, g: u32) -> Instant {
        self.wait(data, "the daemon's launch record", End::BeforeLaunch, || {
            if let Some(time) = launch_time(data, a, g) {
                return Some(launch_end(&time));
            }
            let current = ro_agent(data, a);
            assert!(!matches!(&current, Some((generation, state)) if *generation >= g && matches!(state.as_str(), "stopped" | "closed")), "{a} start {g}: {current:?}");
            None
        })
    }

    fn wait<T>(&mut self, data: &Path, what: &str, by: End, f: impl Fn() -> Option<T>) -> T {
        Fixture.until(what, by, || {
            if let Some(status) = self.child.as_mut().unwrap().try_wait().unwrap() {
                let log = std::fs::read_to_string(data.with_extension("daemon.log")).unwrap();
                let tail: Vec<_> = log.lines().rev().take(40).collect();
                panic!("daemon exited {status} waiting for {what}:\n{}", tail.into_iter().rev().collect::<Vec<_>>().join("\n"));
            }
            f()
        })
    }
}

// ---- the daemon, as the cases put it together ------------------------------------------

#[derive(Clone)]
struct Opts {
    bounds: Bounds,
    /// While this file exists a sidecar does not start its loop.
    hold: Option<PathBuf>,
    /// The pause before a deadline that was not settled comes again.
    again: Duration,
}

impl Default for Opts {
    fn default() -> Opts {
        Opts { bounds: Bounds::default(), hold: None, again: OBSERVE_AGAIN }
    }
}

struct Up {
    opened: Opened,
    rt: Option<Arc<Sidecars>>,
    spy: Arc<Spy>,
}

impl Up {
    /// Supply M1's proof when the old launch is actually seen dead.
    fn previous(&self, id: &AgentId, generation: u32) {
        *guard(&self.spy.previous) = Some((self.opened.parts().agents, id.clone(), generation));
    }
}

/// `node`'s assembly over `data`, with the real runtime starting this executable as the
/// sidecar.
fn open(data: &Path, port: u16, o: &Opts) -> anyhow::Result<Up> {
    let me = node::mid(node::A);
    let mut rt = None;
    let spy = Arc::new(Spy::default());
    let mut command = vec![std::env::current_exe().unwrap().into_os_string(), "--host".into()];
    if let Some(h) = &o.hold {
        command.push("--hold".into());
        command.push(h.clone().into_os_string());
    }
    let tag = sidecars::read_tag(data).map_err(anyhow::Error::msg)?.unwrap_or_else(|| "test".into());
    let settings = sidecars::Settings { data: data.to_path_buf(), port, path: std::env::var("PATH").unwrap_or_default(), tag, command, bounds: o.bounds };
    let opened = daemon_node::Node::open(
        Settings { data: data.to_path_buf(), port, me: me.clone(), timings: Timings { observe_again: o.again, ..Timings::default() } },
        |h, _| {
            let r = Arc::new(Sidecars::new(settings, h.clone()));
            rt = Some(Arc::clone(&r));
            let _ = spy.queue.set(h.clone());
            Arc::new(Spied { inner: r, spy: Arc::clone(&spy) })
        },
    )?;
    Ok(Up { opened, rt, spy })
}

/// The ids a case needs, kept in the data directory for a daemon started on it again.
#[derive(Clone)]
struct Names {
    intent: IntentId,
    lead: AgentId,
    x: Option<AgentId>,
}

impl Names {
    fn write(&self, data: &Path) {
        let v = json!({"intent": self.intent.as_str(), "lead": self.lead.as_str(), "x": self.x.as_ref().map(|x| x.as_str().to_owned())});
        publish_marker(data.join("names.json"), v.to_string()).unwrap();
    }

    fn read(data: &Path) -> Names {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(data.join("names.json")).unwrap()).unwrap();
        let s = |k: &str| v[k].as_str().unwrap().to_owned();
        Names {
            intent: IntentId::parse(&s("intent")).unwrap(),
            lead: AgentId::parse(&s("lead")).unwrap(),
            x: v["x"].as_str().map(|x| AgentId::parse(x).unwrap()),
        }
    }
}

/// One case's daemon in this process, its world and its guard.
struct Case {
    data: PathBuf,
    port: u16,
    rt: Option<Arc<Sidecars>>,
    spy: Arc<Spy>,
    node: Option<daemon_node::Node>,
    n: node::Node,
    names: Names,
    /// What the world knows of the user, its project and its manager (a case built here,
    /// not one opened again): the user's start and close of the manager.
    users: Option<Users>,
    /// The case's directory and the owner of its processes, gone last.
    _owner: Option<Owner>,
}

struct Users {
    user: node::Calling,
    project: workriver::ids::ProjectId,
    repository: workriver::ids::RepositoryId,
    manager: AgentId,
}

impl Drop for Case {
    fn drop(&mut self) {
        // The daemon first: a running consumer would start the next generation of what the
        // guard ends.
        if let Some(mut n) = self.node.take() {
            n.stop();
        }
        if let Some(rt) = &self.rt {
            rt.release_record();
        }
        // Its owner, when it has one, ends them as it goes (next).
        if self._owner.is_none() {
            end_all(&self.data, report);
        }
    }
}

impl Case {
    fn local(&self) -> &Sidecars {
        self.rt.as_deref().expect("single-process case")
    }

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
        Case::build(up, data, port, Some(owner), true, true)
    }

    /// A daemon over a new data directory whose intent is a draft: no team, nothing started.
    fn draft() -> Case {
        let owner = Owner::new();
        let data = owner.data.clone();
        let port = free_port();
        let up = open(&data, port, &Opts::default()).unwrap();
        Case::build(up, data, port, Some(owner), true, false)
    }

    /// The world over a daemon put together and not started, then started. `moves`: every
    /// change of a delivery's state is logged behind the module's back, by triggers the store
    /// will not open with again (a case whose daemon is started again has none). `delegated`:
    /// the intent is delegated to this machine before the start, and the start brings its
    /// teamlead up; otherwise it stays a draft.
    fn build(up: Up, data: PathBuf, port: u16, owner: Option<Owner>, moves: bool, delegated: bool) -> Case {
        let parts = up.opened.parts();
        let n = node::Node::over(tempfile::tempdir_in(&data).unwrap(), node::mid(node::A), parts);
        if moves {
            log_moves(&n);
        }
        let w = World::on(n);
        let exe = std::env::current_exe().unwrap().display().to_string();
        let detected: Vec<Detected> = ["codex", "claude"].iter().map(|h| Detected { harness: (*h).into(), path: exe.clone(), version: Some("0.1".into()), models: None }).collect();
        agents::record_harnesses(w.n.b, &w.n.me, &detected).unwrap();
        let intent = w.intent("process");
        if delegated {
            w.work().delegate(&w.mc, &intent, &w.n.me, None, None).unwrap();
        }
        // X1 starts the team at the daemon's start, in its consumer's first pass: the
        // teamlead is the row made with the intent.
        let lead = w.n.b.read(|v| agents::role(w.n.b, v, &w.project, Some(&intent))).unwrap().expect("the teamlead's row").id;
        // The project's places on this machine, where its agents work: the teamlead's and the
        // manager's, which a start derives from this machine's data (runtime.md 7).
        std::fs::create_dir_all(workriver::projects::project_dir(&data, &w.project)).unwrap();
        std::fs::create_dir_all(workriver::projects::manager_dir(&data, &w.project)).unwrap();
        // Only the team runs here: the manager was closed by the user, and no request since
        // is newer than its close.
        w.n.set_life(&w.manager.id, "closed", true);
        let manager = w.manager.id.clone();
        let World { n, user, project, remote: repository, .. } = w;
        let users = Some(Users { user, project, repository, manager: manager.clone() });
        let node = up.opened.start().unwrap();
        let c = Case { data: data.clone(), port, rt: up.rt, spy: up.spy, node: Some(node), n, names: Names { intent, lead: lead.clone(), x: None }, users, _owner: owner };
        if delegated && c.rt.is_none() {
            link::up(&c, &lead, 1);
        } else if delegated {
            c.up(&lead, 1);
        }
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

    /// The machine panics at the next ask of a user's
    /// sweep, and one is written (W30) of a process that is not there, which the pass asks for.
    /// Begun again, the consumer asks it once more and the runtime ends it as it is.
    fn panic_next_pass(&self) {
        self.spy.panic_sweep.store(true, Ordering::SeqCst);
        let me = node::mid(node::A);
        let entry = agents::Entry { pid: 999_999, start: 1, boot: "not this boot".into(), found: agents::Found::Marker("WORKRIVER_AGENT=none".into()), agent: self.names.lead.clone(), sidecar: false, fence: None, command: "none".into() };
        let listed = agents::Listed { machine: me.clone(), entry, listed: agents::ListedAs::Leftover };
        workriver::inputs::sweep(self.n.b, &self.n.user_of(), &me, vec![listed]).unwrap();
    }

    // The first pass belongs to the restart. Its pause starts at the panic, not at the
    // request for a sweep that will provoke it.
    fn restart_consumer(&self) -> Instant {
        let h = self.node.as_ref().unwrap().handle();
        let begun = h.begun();
        self.panic_next_pass();
        let panic_at = self.until("the machine order panicked", End::TestAction, || self.spy.panicked_at.get().copied());
        let by = panic_at + Timings::default().begin_again + READ_BACK;
        self.until("the consumer begun again", End::By(by), || (h.begun() > begun).then_some(()));
        by
    }

    fn b(&self) -> &'static Sqlite {
        self.n.b
    }

    fn x(&self) -> AgentId {
        self.names.x.clone().expect("the worker is started")
    }

    /// The lead starts its worker `x` (T16); it comes up idle.
    fn start_x(&mut self) {
        let x = self.start_x_unwaited();
        self.up(&x, 1);
    }

    /// Only the latest connection's first give proves the binding. The
    /// reader can still authenticate an in-flight frame after the freeze.
    fn freeze_until_lost(&self, a: &AgentId, g: u32) -> (Conn, Instant) {
        let (conn, frames) = self.spy.binding(a).expect("bound before the freeze");
        let silence = self.local().bounds().silence;
        freeze(&self.dir(a), g);
        let frozen = Instant::now();
        let by = End::Silence { frozen, frames: &frames, silence };
        let last = self.until("the frozen connection ended and the row is lost", by, || {
            let row = self.agent(a);
            assert_eq!(row.generation, g);
            let frame = guard(&frames);
            let end = frame.ended?;
            assert!(end >= frame.last + silence, "early disconnect after {:?}", end.duration_since(frame.last));
            (row.state == AgentState::Lost).then_some(frame.last)
        });
        (conn, frozen.max(last) + silence + READ_BACK)
    }

    /// The previous generation may still be present before the claim. Once
    /// claimed, only this start can satisfy the wait. The machine already
    /// charged the sweep and any restart to the time it returns.
    fn starting(&self, a: &AgentId, g: u32, ready: impl Fn(&agents::Agent) -> bool) {
        let by = self.launch_deadline(&self.data, a, g);
        self.until(&format!("{a} start {g}"), End::By(by), || {
            ready(&self.start_row(a, g)?).then_some(())
        });
    }

    fn start_row(&self, a: &AgentId, g: u32) -> Option<agents::Agent> {
        let row = self.agent(a);
        if row.generation < g { return None }
        assert_eq!(row.generation, g, "{a} started again");
        if let Some(why) = &row.start_error { panic!("{a} start {g}: {why}") }
        assert!(!matches!(row.state, AgentState::Closed | AgentState::Stopped), "{a} start {g}: {:?}", row.state);
        Some(row)
    }

    /// Leave a real tail on the machine's recorded deadline. The queue must
    /// already have its own timer and must fire it without an event from us.
    fn advance_launch(&self, a: &AgentId, g: u32, tail: Duration) -> Instant {
        let recorded = recorded_time(&self.data, a, g);
        let by = launch_end(&recorded);
        let queue = self.spy.queue.get().unwrap();
        self.until("the launch timer armed", End::By(by), || {
            self.start_row(a, g)?;
            queue.advance_launch(a, g, || {
                let now = sidecars::clock().unwrap();
                assert!(now < recorded.1, "{a} start {g}: expired before the timer was armed");
                let left = Duration::from_nanos(recorded.1 - now);
                let offset = left.saturating_sub(tail);
                self.local().gate(sidecars::Gates { advance: Some((a.clone(), g, offset)), ..self.local().gates() });
                offset
            })
        });
        by - self.local().gates().offset(a, g)
    }

    /// First prove that the new daemon read the original time, while it
    /// still had time left. Only then move the timer it armed from that read.
    fn restart_deadline(&self, a: &AgentId, recorded: &(String, u64), tail: Option<Duration>) -> Instant {
        self.until("the restarted daemon read the launch", End::By(launch_end(recorded)), || {
            self.start_row(a, 1)?;
            let reads = guard(&self.spy.deadlines);
            let read = reads.iter().find(|d| &d.agent == a && d.generation == 1)?;
            assert!(read.left.as_ref().unwrap().is_some_and(|left| !left.is_zero()), "{read:?}");
            Some(())
        });
        assert_eq!(recorded_time(&self.data, a, 1), *recorded);
        self.spy.check_restart(a, 1, recorded);
        match tail {
            Some(tail) => self.advance_launch(a, 1, tail),
            None => launch_end(recorded),
        }
    }

    /// The launch must fail at the deadline, with this generation still current.
    fn expired_by(&self, a: &AgentId, g: u32, by: Instant) {
        self.until("the launch failed at its deadline", End::By(by), || {
            let row = self.agent(a);
            assert_eq!(row.generation, g);
            if row.state == AgentState::Starting { return None }
            assert_eq!(row.state, AgentState::Stopped, "{row:?}");
            assert!(row.start_error.is_some(), "{row:?}");
            assert_eq!(self.local().deadline(a, g).unwrap(), Some(Duration::ZERO), "early failure");
            Some(())
        });
    }

    fn up(&self, a: &AgentId, g: u32) {
        self.starting(a, g, |r| r.state == AgentState::Idle);
    }

    /// The lead starts its worker `x` while sidecars are held (a hold file exists): it stays
    /// `starting`, its sidecar started and waiting before it takes its lock.
    fn start_x_held(&mut self) -> AgentId {
        let x = self.start_x_unwaited();
        self.starting(&x, 1, |_| sidecar_of(&self.dir(&x)).is_some());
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
        let mut c = Case::from_up(up, data, port);
        if moves {
            log_moves(&c.n);
        }
        c._owner = owner;
        c
    }

    fn after_restart(data: &Path, port: u16, owner: Owner, id: &AgentId, g: u32) -> Case {
        let up = open(data, port, &Opts::default()).unwrap();
        up.previous(id, g);
        let mut c = Case::from_up(up, data, port);
        c._owner = Some(owner);
        c
    }

    /// The case over a daemon opened again on `data`, started.
    fn from_up(up: Up, data: &Path, port: u16) -> Case {
        let names = Names::read(data);
        let parts = up.opened.parts();
        let n = node::Node::over(tempfile::tempdir_in(data).unwrap(), node::mid(node::A), parts);
        let node = up.opened.start().unwrap();
        Case { data: data.to_path_buf(), port, rt: up.rt, spy: up.spy, node: Some(node), n, names, users: None, _owner: None }
    }

    /// A raw read of one number of the store.
    fn count(&self, sql: &str) -> i64 {
        self.n.raw().query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// The lead's resume of `a`, once the claim's own predicate holds (`agents::may_claim`, read
    /// as the claim reads it), never guessed from signs of it. A wait that runs out shows the row.
    fn resume(&self, a: &AgentId) -> u32 {
        let b = self.b();
        self.until(&format!("a claim of {a}"), End::BeforeLaunch, || {
            b.read(|v| agents::may_claim(b, v, &agents::agent(b, v, a)?.expect("the agent's row"))).unwrap().then_some(())
        });
        self.parts().agents.resume(&self.tl(), a).unwrap_or_else(|e| panic!("the resume of {a}: {e:?}, its row now {:?}", self.agent_row(a)))
    }

    /// `a`'s row, read only to show it when a wait runs out.
    fn agent_row(&self, a: &AgentId) -> agents::Agent {
        let b = self.b();
        b.read(|v| agents::agent(b, v, a)).unwrap().expect("the agent's row")
    }

    /// The lead's caller, for its present generation.
    fn tl(&self) -> node::Calling {
        self.n.caller_of(&self.n.stand_agent(&self.names.lead))
    }

    fn line(&self) -> workriver::ids::LineId {
        let new = node::world::new_line(&self.users.as_ref().unwrap().repository, "feat/x");
        self.parts().work.add_line(&self.tl(), &self.names.intent, &new).unwrap()
    }

    /// A task on a new line of the team, to add.
    fn new_task(&self, title: &str) -> workriver::work::NewTask {
        node::world::new_task_on(Some(self.line()), workriver::work::Kind::Implement, title)
    }

    /// Whether the daemon's queue holds a launch timer of `a`'s generation `g`.
    fn launch_pending(&self, a: &AgentId, g: u32) -> bool {
        self.spy.queue.get().expect("the daemon's queue").launch_pending(a, g)
    }

    fn agent(&self, a: &AgentId) -> agents::Agent {
        self.b().read(|v| agents::agent(self.b(), v, a)).unwrap().unwrap()
    }

    fn state(&self, a: &AgentId) -> AgentState {
        self.agent(a).state
    }

    /// The post or order writes its delivery in the same transaction.
    fn delivery(&self, t: &ThingId) -> Delivery {
        let d = self.parts().deliveries;
        self.b().read(|v| d.delivery(v, t)).unwrap().unwrap_or_else(|| panic!("missing delivery of {t}\n{}", self.dump()))
    }

    fn dstate(&self, t: &ThingId) -> (State, Option<String>) {
        let d = self.delivery(t);
        (d.state, d.reason)
    }

    /// An unexpected terminal result cannot change into the one we want.
    fn reached(&self, t: &ThingId, want: State) -> Option<Delivery> {
        let d = self.delivery(t);
        assert!(d.state == want || !d.state.ended(), "{t}: expected {want:?}, got {:?} ({:?})", d.state, d.reason);
        (d.state == want).then_some(d)
    }

    /// The fake harness echoes a restart notice and ends its turn without model output.
    fn restart_turn(&self, a: &AgentId, generation: u32, notice: &ThingId) -> agents::Agent {
        self.until("the restart turn ended", End::Input, || {
            let row = self.start_row(a, generation)?;
            let d = self.reached(notice, State::NotDone)?;
            assert_eq!(d.reason.as_deref(), Some(reason::NO_OUTPUT));
            assert_eq!((d.generation, d.turn), (Some(generation), Some(1)));
            (row.state == AgentState::Idle && row.ended_turn == Some(1)).then_some(row)
        })
    }

    fn in_state(&self, a: &AgentId, want: AgentState) -> Option<agents::Agent> {
        let row = self.agent(a);
        (row.state == want).then_some(row)
    }

    fn launch_deadline(&self, data: &Path, a: &AgentId, g: u32) -> Instant {
        self.until("the time of the launch recorded", End::BeforeLaunch, || {
            // The local runtime opens the record lazily. The machine service
            // opens it before listening.
            if self.rt.as_ref().is_none_or(|rt| rt.deadline(a, g).unwrap().is_some())
                && let Some(time) = launch_time(data, a, g)
            {
                return Some(launch_end(&time) - self.rt.as_ref().map_or(Duration::ZERO, |rt| rt.gates().offset(a, g)));
            }
            self.start_row(a, g)?;
            None
        })
    }

    /// This close is complete only with its own effect and the same start accounted for.
    fn closed(&self, a: &AgentId, g: u32, by: End) {
        let close = self.thing_of("close", a);
        self.until("the close accounted for", by, || {
            let effect = self.reached(&close, State::Effect).is_some();
            let row = self.agent(a);
            assert_eq!(row.generation, g, "another start during the close");
            (effect && row.state == AgentState::Closed && row.accounted()).then_some(())
        });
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
}

impl Wait for Case {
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
        if let Some(rt) = &self.rt {
            out.push_str(&format!("\nconnections held: {}; hellos: {:?}", rt.connections(), guard(&self.spy.hellos)));
        }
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
}

impl Case {
    /// The lead posts `text` to `to` in the team's channel (the worker's harness reads it as
    /// its script).
    fn post(&self, to: &AgentId, text: &str) -> MessageId {
        self.post_as(Who::Agent { id: self.names.lead.clone(), role: Role::Teamlead }, Recipient::Agent(to.clone()), text)
    }

    fn post_as(&self, who: Who, to: Recipient, text: &str) -> MessageId {
        let n = &self.n;
        let scope = Scope { who, read: Places::All, post: Places::All };
        let place = Place { channel: Channel::Intent(self.names.intent.clone()), root: None };
        // The row's write raises the agent; the node's listener puts its `more` after the commit.
        n.b.write(|u| {
            Ok::<_, access::Error>(node::post_to(n.chat, u, &scope, place.clone(), text, to.clone())?)
        })
        .unwrap()
    }

    /// The user's answer to request `request` of `a`, through W27.
    fn answer(&self, a: &AgentId, request: u64) -> ThingId {
        self.n.answer(a, self.agent(a).generation, request, "accept")
    }

    fn dir(&self, a: &AgentId) -> PathBuf {
        self.data.join("agents").join(a.as_str())
    }

    /// What the agent's harness read, one entry a line.
    fn received(&self, a: &AgentId) -> Vec<String> {
        std::fs::read_to_string(self.dir(a).join("harness.log")).unwrap_or_else(|e| {
            assert_eq!(e.kind(), std::io::ErrorKind::NotFound, "reading harness log: {e}");
            String::new()
        }).lines().map(str::to_owned).collect()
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
        raw.query_row("SELECT generation, seq FROM agent_position WHERE agent_id = ?1", [a.as_str()], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)? as u64))).optional().unwrap()
    }

    fn passes(&self) -> u64 {
        self.node.as_ref().unwrap().passes()
    }

    /// That `f` holds all the time the test looks (`LOOK`): what must not happen is looked
    /// for long enough for the daemon's `more`, the sidecar's `take` and a hand to go round.
    fn holds(&self, what: &str, mut f: impl FnMut() -> bool) {
        let end = Instant::now() + LOOK;
        loop {
            assert!(f(), "no longer so: {what}\n{}", self.dump());
            if Instant::now() >= end { break }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Let two passes finish after the events already in the queue.
    fn settle(&self) {
        let p = self.passes();
        self.node.as_ref().unwrap().handle().changed();
        self.until("two passes", End::Input, || {
            if self.passes() >= p + 2 { return Some(()) }
            self.node.as_ref().unwrap().handle().changed();
            None
        });
    }

    /// A sidecar token of `a`'s present generation (as a launch issues one).
    fn sidecar_token(&self, a: &AgentId) -> String {
        let bound = Bound::Sidecar { agent: a.clone(), generation: self.agent(a).generation };
        self.b().write(|u| access::issue(self.b(), u, &bound)).unwrap().expose().to_string()
    }

    fn agent_token(&self, a: &AgentId) -> String {
        self.n.agent_token(&self.n.stand_agent(a))
    }

    /// This in-process rig has no password command or data socket.
    fn user_token(&self) -> String {
        node::fixture_user(self.b()).unwrap().expose().to_string()
    }

    fn delegate(&self, user: &str) {
        self.ok("POST", &format!("/api/intents/{}/delegate", self.names.intent), user, Some(json!({"machine": node::mid(node::A).as_str()})));
    }

    /// Hold the harness before it can say it is up. The launch's own deadline still applies.
    fn delegate_held(&self, user: &str) -> PathBuf {
        let hold = self.data.join("hold-start");
        std::fs::write(&hold, "").unwrap();
        self.delegate(user);
        let lead = &self.names.lead;
        self.starting(lead, 1, |_| harness_of(&self.dir(lead)).is_some());
        hold
    }

    fn intent_line(&self, user: &str, ended: bool) -> serde_json::Value {
        let project = &self.users.as_ref().unwrap().project;
        let list = if ended { "intents?state=ended" } else { "sidebar" };
        let reply = self.ok("GET", &format!("/api/projects/{project}/{list}"), user, None);
        let line = &reply["items"][0];
        assert_eq!(line["id"], self.names.intent.as_str(), "{reply}");
        line.clone()
    }

    /// The intent's team as the user reads it.
    fn team(&self) -> workriver::work::Team {
        let user = self.n.user_of();
        self.b().read(|v| workriver::work::show_team(self.b(), v, &user, &self.names.intent)).unwrap().expect("the intent has a team")
    }

    fn task_state(&self, t: &str) -> workriver::work::TaskState {
        let (id, user) = (workriver::ids::TaskId::parse(t).unwrap(), self.n.user_of());
        self.b().read(|v| workriver::work::show_task(self.b(), v, self.n.others, &user, &id)).unwrap().task.state
    }

    /// The service's answer to `method path` with `body`, as `token`'s holder: (status, JSON).
    fn http(&self, method: &str, path: &str, token: &str, body: Option<serde_json::Value>) -> (u16, serde_json::Value) {
        Self::response(Self::request(self.port, method, path, token, body))
    }

    fn request(port: u16, method: &str, path: &str, token: &str, body: Option<serde_json::Value>) -> TcpStream {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(remaining())).unwrap();
        let body = body.map(|b| b.to_string()).unwrap_or_default();
        let request = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        s.write_all(request.as_bytes()).unwrap();
        s
    }

    fn response(mut s: TcpStream) -> (u16, serde_json::Value) {
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).unwrap();
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("an answer's head");
        let head = String::from_utf8_lossy(&raw[..split]).into_owned();
        let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        let mut rest = &raw[split + 4..];
        let mut out = Vec::new();
        if head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
            while let Some(end) = rest.windows(2).position(|w| w == b"\r\n") {
                let n = usize::from_str_radix(String::from_utf8_lossy(&rest[..end]).trim(), 16).unwrap();
                if n == 0 {
                    break;
                }
                out.extend_from_slice(&rest[end + 2..end + 2 + n]);
                rest = &rest[end + 2 + n + 2..];
            }
        } else {
            out = rest.to_vec();
        }
        (status, serde_json::from_slice(&out).unwrap_or(serde_json::Value::Null))
    }

    /// The same, answered 200: its JSON.
    fn ok(&self, method: &str, path: &str, token: &str, body: Option<serde_json::Value>) -> serde_json::Value {
        let (status, v) = self.http(method, path, token, body);
        assert_eq!(status, 200, "{method} {path}: {v}\n{}", self.dump());
        v
    }

    /// The closes of `a` workriver wrote (its own: by "workriver").
    fn closes_by_workriver(&self, a: &AgentId) -> i64 {
        self.n.raw().query_row(r#"SELECT count(*) FROM delivery WHERE kind = 'close' AND "by" = 'workriver' AND agent_id = ?1"#, [a.as_str()], |r| r.get(0)).unwrap()
    }

    /// Whether W12's notice was written to the teamlead's harness (its first turn).
    fn given_delegated(&self) -> bool {
        let m: String = self.n.raw().query_row("SELECT id FROM message WHERE text = 'This intent is delegated to you.'", [], |r| r.get(0)).unwrap();
        let action = workriver::delivery::prompt_id(&ThingId::parse(&m).unwrap(), &Recipient::Teamlead.code());
        self.prompts_of(&self.names.lead, &action) == 1
    }

    fn told(&self, text: &str) -> i64 {
        self.n.raw().query_row("SELECT count(*) FROM message WHERE text = ?1", [text], |r| r.get(0)).unwrap()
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

/// A product deadline or why only the case guard applies (sidecar.md 14.1.1).
#[derive(Clone, Copy, Debug)]
enum End<'a> {
    By(Instant),
    /// A frame already in flight at the freeze can restart the silence timer.
    Silence { frozen: Instant, frames: &'a Mutex<Frames>, silence: Duration },
    /// Waiting for a claim or the first record of the launch clock.
    BeforeLaunch,
    /// A work pass, input or a report with no completion deadline.
    Input,
    /// A look, exit, lock release or disconnect reported by an event.
    Event,
    TestAction,
    /// The sweep reads a recorded outcome.
    Recorded,
    /// The test releases a cancelled, expired or superseded worker.
    Released,
}

impl End<'_> {
    fn after(left: Duration) -> Self {
        Self::By(Instant::now() + left)
    }
}

/// The same wait before a Case is open, in another process and after teardown.
struct Fixture;

impl Wait for Fixture {
    fn dump(&self) -> String {
        connection_log()
    }
}

trait Wait {
    fn dump(&self) -> String;

    fn receive<T>(&self, what: &str, by: End, rx: &std::sync::mpsc::Receiver<T>) -> T {
        use std::sync::mpsc::TryRecvError;
        self.until(what, by, || match rx.try_recv() {
            Ok(value) => Some(value),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => panic!("channel disconnected before {what}"),
        })
    }

    fn guard_end(&self) -> Instant { *CASE_END }
    fn check(&self) {}

    fn until<T>(&self, what: &str, by: End, mut read: impl FnMut() -> Option<T>) -> T {
        let limit = self.guard_end();
        let started = Instant::now();
        loop {
            self.check();
            let result = read();
            let end = match by {
                End::By(at) => at.min(limit),
                End::Silence { frozen, frames, silence } => (frozen.max(guard(frames).last) + silence + READ_BACK).min(limit),
                _ => limit,
            };
            // A preceding step or the read itself may have used the whole allowance.
            if Instant::now() > end {
                let bound = end.saturating_duration_since(started);
                panic!("waited {bound:?} for: {what} ({by:?})\n{}", self.dump());
            }
            if let Some(value) = result {
                return value;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A port nothing listens on now, chosen by the system; never 47820.
fn free_port() -> u16 {
    loop {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        if p != 47820 {
            node::reserve(l);
            return p;
        }
    }
}

// ---- the runtime as a case sees it ------------------------------------------------------

/// The last authenticated frame and the end of this attachment.
#[derive(Debug)]
struct Frames {
    last: Instant,
    ended: Option<Instant>,
}

/// What a case sees of the real runtime, and the few holds it puts on it: it calls the real
/// one for everything, and records or waits around the calls only.
#[derive(Default)]
struct Spy {
    /// The same table watches 6.5 and any sweep that follows the crash.
    table: Mutex<Arc<Held>>,
    previous: Mutex<Option<(agents::Agents<'static, Sqlite>, AgentId, u32)>>,
    first_give: Mutex<std::collections::HashMap<Conn, Vec<String>>>,
    /// The spawns the machine made.
    spawns: Mutex<Vec<AgentId>>,
    /// Each observation, what it answered and when it started.
    observed: Mutex<Vec<(AgentId, u32, Observed, Instant)>>,
    kills: Mutex<Vec<(AgentId, u32, Instant)>>,
    sweeps: Mutex<Vec<Instant>>,
    /// Every sweep asked of the runtime, in order.
    /// When each was asked.
    asked_at: Mutex<Vec<(String, Instant)>>,
    asked: Mutex<Vec<(ActionId, SweepTarget)>>,

    /// Called just before each spawn is made.
    at_spawn: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// `hang_up_all` panics.
    panic_hang_up: AtomicBool,
    /// Y4 refuses the first kill and holds the retry until the refusal has been read.
    kill_retry: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// The authentication of the next frame on this connection panics; another connection's
    /// frames (the lead's own sidecar's among them) are judged as ever.
    panic_frame: Mutex<Option<Conn>>,
    /// The next ask of a user's sweep panics on the machine.
    panic_sweep: AtomicBool,
    panicked_at: std::sync::OnceLock<Instant>,
    /// Hold one authentication of this connection until the case releases the read.
    hold_frame: Mutex<Option<(Conn, Box<dyn FnOnce() + Send>)>>,
    /// Each `hello` the entry authenticated: its agent and connection.
    hellos: Mutex<Vec<(AgentId, Conn, Arc<Mutex<Frames>>)>>,
    /// The daemon's queue.
    queue: std::sync::OnceLock<Handle>,
    /// V8: what the consumer is told of a launch's deadline, from the true answer (the timer
    /// made late or early); each answer asked, true, with when.
    deadline_said: Mutex<Option<Box<dyn Fn(&ActionId, Duration) -> Duration + Send>>>,
    deadlines: Mutex<Vec<DeadlineRead>>,
    /// V8: hold the first ask after the claim but before the machine sees it.
    ask_late: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// V8 fails one deadline read. The next sees the real answer, even before the test reads it.
    fail_next_read: Mutex<Option<(AgentId, u32)>>,
    /// Each spawn's result.
    spawned: Mutex<Vec<(AgentId, u32, Result<(), String>)>>,
}

#[derive(Debug)]
struct DeadlineRead {
    agent: AgentId,
    generation: u32,
    left: Result<Option<Duration>, String>,
    read_at: Instant,
    before: u64,
    after: u64,
}

fn guard<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Spy {
    // Authentication precedes queueing the hello. Only a bound connection gets its first give.
    fn binding(&self, a: &AgentId) -> Option<(Conn, Arc<Mutex<Frames>>)> {
        let hellos = guard(&self.hellos);
        let (_, conn, frames) = hellos.iter().rev().find(|h| &h.0 == a)?;
        guard(&self.first_give).contains_key(conn).then(|| (*conn, frames.clone()))
    }

    fn bound(&self, a: &AgentId) -> Option<Conn> {
        self.binding(a).map(|(conn, _)| conn)
    }

    fn hellos_of(&self, a: &AgentId) -> Vec<Conn> {
        guard(&self.hellos).iter().filter(|h| &h.0 == a).map(|h| h.1).collect()
    }

    fn spawns_of(&self, a: &AgentId) -> usize {
        guard(&self.spawns).iter().filter(|s| *s == a).count()
    }

    fn observed_of(&self, a: &AgentId, o: Observed) -> usize {
        guard(&self.observed).iter().filter(|s| &s.0 == a && s.2 == o).count()
    }

    /// How many looks at `a` answered `NotKnown`, whatever they saw.
    fn not_known_of(&self, a: &AgentId) -> usize {
        guard(&self.observed).iter().filter(|s| &s.0 == a && matches!(s.2, Observed::NotKnown(_))).count()
    }

    fn kills_of(&self, a: &AgentId) -> usize {
        guard(&self.kills).iter().filter(|k| &k.0 == a).count()
    }

    /// The consumer may first hear about a normal launch very late.
    /// Add back only time actually spent since the machine was asked.
    fn full_window(&self, a: &AgentId, g: u32) {
        let action = ActionId::launch(a, g);
        let asked = guard(&self.asked_at).iter().find(|r| r.0 == action.0).unwrap().1;
        let reads = guard(&self.deadlines);
        let first = reads.iter().find(|d| &d.agent == a && d.generation == g && matches!(d.left, Ok(Some(_)))).unwrap();
        let left = first.left.clone().unwrap().unwrap();
        assert!(left + first.read_at.duration_since(asked) >= Bounds::default().launch, "{action} received only {left:?}");
    }

    fn check_restart(&self, a: &AgentId, g: u32, recorded: &(String, u64)) {
        assert_eq!(recorded.0, workriver_sidecar::process::boot().unwrap());
        let reads = guard(&self.deadlines);
        let mut seen = false;
        for d in reads.iter().filter(|d| &d.agent == a && d.generation == g) {
            let left = d.left.clone().unwrap().expect("the time was kept");
            let earliest = Duration::from_nanos(recorded.1.saturating_sub(d.after));
            let latest = Duration::from_nanos(recorded.1.saturating_sub(d.before));
            assert!((earliest..=latest).contains(&left), "{a}/{g}: {left:?} outside {earliest:?}..={latest:?}");
            seen = true;
        }
        assert!(seen, "the restarted daemon read no deadline for {a}/{g}");
    }
}

struct Spied {
    inner: Arc<Sidecars>,
    spy: Arc<Spy>,
}

impl Runtime for Spied {
    fn order(&'static self, order: agents::MachineOrder, pending: &mut Vec<Event>) {
        self.run_order(order, pending)
    }

    fn publish(&self, to: Conn, frame: FromDaemon) -> bool {
        if let FromDaemon::Give { deliveries } = &frame {
            guard(&self.spy.first_give).entry(to).or_insert_with(|| deliveries.iter().map(|d| d.id.clone()).collect());
        }
        self.inner.publish(to, frame)
    }

    fn hang_up(&self, conn: Conn) {
        self.inner.hang_up(conn)
    }

    fn hang_up_all(&self) {
        if self.spy.panic_hang_up.load(Ordering::SeqCst) {
            runner::inject("the test's runtime panics in hang_up_all");
        }
        self.inner.hang_up_all()
    }

    fn processes(&self) -> Result<agents::Seen, String> {
        self.inner.processes()
    }
}

impl Local for Spied {
    fn start(&'static self, launch: Launch, _: &mut Vec<Event>) {
        let action = ActionId::launch(&launch.agent, launch.generation);
        let target = SweepTarget::Before { agent: launch.agent.clone(), generation: launch.generation };
        if let Some(late) = guard(&self.spy.ask_late).take() {
            late();
        }
        guard(&self.spy.asked).push((action.clone(), target));
        guard(&self.spy.asked_at).push((action.0, Instant::now()));
        self.inner.start_with(launch, self);
    }

    fn spawn(&self, launch: &Launch) -> Result<ChildId, Fail> {
        guard(&self.spy.spawns).push(launch.agent.clone());
        if let Some(f) = guard(&self.spy.at_spawn).as_ref() {
            f();
        }
        let r = self.inner.spawn(launch);
        guard(&self.spy.spawned).push((launch.agent.clone(), launch.generation, r.as_ref().map(|_| ()).map_err(|e| format!("{e:?}"))));
        r
    }

    fn kill(&self, agent: &AgentId, generation: u32) -> Killed {
        guard(&self.spy.kills).push((agent.clone(), generation, Instant::now()));
        let retry = {
            let mut gate = guard(&self.spy.kill_retry);
            if gate.is_some() && self.spy.kills_of(agent) == 1 {
                return Killed::NotNow("the test's runtime cannot show the child's identity now".into());
            }
            gate.take()
        };
        if let Some(wait) = retry { wait(); }
        self.inner.kill(agent, generation)
    }

    fn observe(&self, agent: &AgentId, generation: u32) -> Observed {
        let at = Instant::now();
        let o = self.inner.observe(agent, generation);
        if o == Observed::Dead
            && let Some((ag, _, _)) = guard(&self.spy.previous).take_if(|(_, id, g)| id == agent && *g == generation)
        {
            ag.previous_start_dead(agent, generation).unwrap();
        }
        guard(&self.spy.observed).push((agent.clone(), generation, o, at));
        o
    }

    fn deadline(&self, agent: &AgentId, generation: u32) -> Result<Option<Duration>, String> {
        // Bracket the read on the launch clock so descheduling cannot change the verdict.
        let now = || sidecars::clock().unwrap() + self.inner.gates().offset(agent, generation).as_nanos() as u64;
        let before = now();
        let fail = guard(&self.spy.fail_next_read).take_if(|(a, g)| a == agent && *g == generation);
        let r = if fail.is_some() { Err("the test fails this read".to_string()) } else { self.inner.deadline(agent, generation) };
        let read = DeadlineRead { agent: agent.clone(), generation, left: r.clone(), read_at: Instant::now(), before, after: now() };
        guard(&self.spy.deadlines).push(read);
        match (&r, guard(&self.spy.deadline_said).as_ref()) {
            (Ok(Some(left)), Some(said)) => Ok(Some(said(&ActionId::launch(agent, generation), *left))),
            _ => r,
        }
    }

    fn sweep(&self, action: &ActionId, target: &SweepTarget) {
        if action.as_str().starts_with("order:") && self.spy.panic_sweep.swap(false, Ordering::SeqCst) {
            self.spy.panicked_at.set(Instant::now()).unwrap();
            runner::inject("the test's runtime panics at a user's sweep");
        }
        // L4 counts the asks of `Marker` alone (14.1.2, commit 7).
        // An action asked again is the same sweep (runtime.md 12.8): counted once.
        let again = guard(&self.spy.asked).iter().any(|(a, _)| a == action);
        if matches!(target, SweepTarget::Marker { .. }) && !again {
            guard(&self.spy.sweeps).push(Instant::now());
        }
        guard(&self.spy.asked).push((action.clone(), target.clone()));
        guard(&self.spy.asked_at).push((action.0.clone(), Instant::now()));
        self.inner.sweep(action, target)
    }
}

impl Attach for Spied {
    fn attach(&self, socket: axum::extract::ws::WebSocket, authenticate: Authenticate) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
        let spy = Arc::clone(&self.spy);
        let frames = Arc::new(Mutex::new(Frames { last: Instant::now(), ended: None }));
        let seen = frames.clone();
        let counted: Authenticate = Box::new(move |conn, frame| {
            let at = Instant::now();
            if guard(&spy.panic_frame).take_if(|c| *c == conn).is_some() {
                runner::inject("the test's authentication panics");
            }
            let held = guard(&spy.hold_frame).take_if(|(c, _)| *c == conn);
            if let Some((_, wait)) = held {
                wait();
            }
            let r = authenticate(conn, frame);
            if r.is_ok() {
                guard(&seen).last = at;
            }
            if let Ok(Event::Connected { agent, .. }) = &r {
                guard(&spy.hellos).push((agent.clone(), conn, seen.clone()));
            }
            r
        });
        let attached = self.inner.attach(socket, counted);
        Box::pin(async move {
            attached.await;
            guard(&frames).ended = Some(Instant::now());
        })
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
        let (s, _) = rt.block_on(async { tokio::time::timeout(remaining(), tokio_tungstenite::connect_async(req)).await }).expect("the upgrade in time").expect("the upgrade");
        Ws { rt, s }
    }

    fn send(&mut self, text: String) -> bool {
        use futures_util::SinkExt as _;
        let s = &mut self.s;
        self.rt.block_on(async { tokio::time::timeout(remaining(), s.send(tokio_tungstenite::tungstenite::Message::Text(text.into()))).await.is_ok_and(|r| r.is_ok()) })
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

    // Drain buffered frames in one read. A timeout only returns control to Wait.
    fn closed(&mut self) -> Option<()> {
        let end = Instant::now() + Duration::from_millis(20);
        while Instant::now() < end {
            match self.next(end.saturating_duration_since(Instant::now())) {
                Next::Closed => return Some(()),
                Next::Nothing => break,
                Next::Text(_) => {}
            }
        }
        None
    }

    // On macOS a passive peer need not see the close. Only a refused
    // ping or an observed close proves it, never a pending send.
    fn closed_when_used(&mut self) -> Option<()> {
        use futures_util::SinkExt as _;
        let s = &mut self.s;
        match self.rt.block_on(async { tokio::time::timeout(remaining(), s.send(tokio_tungstenite::tungstenite::Message::Ping(Vec::new().into()))).await }) {
            Ok(Err(_)) => Some(()),
            Ok(Ok(())) => matches!(self.next(Duration::from_millis(200)), Next::Closed).then_some(()),
            Err(_) => None,
        }
    }

    fn text(&mut self, what: &str) -> Option<()> {
        match self.next(Duration::from_millis(20)) {
            Next::Text(t) => t.contains(what).then_some(()),
            Next::Closed => panic!("connection closed before {what}"),
            Next::Nothing => None,
        }
    }

    /// Binds as a sidecar does: a `hello` naming `agent`'s generation `g` with one notice in
    /// its file, and at the daemon's `events` that notice (its harness up, idle) and the head.
    /// Returns the frames read before `events`: the `give` that answers the `hello`.
    fn bind(&mut self, agent: &AgentId, g: u32) -> Vec<String> {
        assert!(self.send(hello(agent, g)));
        let mut before = Vec::new();
        Fixture.until("events after hello", End::Input, || match self.next(Duration::from_millis(20)) {
            Next::Text(t) if t.contains("\"events\"") => Some(()),
            Next::Text(t) => {
                assert!(!t.contains("\"refused\""), "hello refused: {t}");
                before.push(t);
                None
            }
            Next::Closed => panic!("no events from the daemon"),
            Next::Nothing => None,
        });
        let state = json!({"jsonrpc": "2.0", "method": "state", "params": {"seq": 1, "state": "idle", "turn": 0, "session": "s-by-hand", "runs_model": "fake-1", "runs_version": "0.1"}});
        assert!(self.send(state.to_string()));
        assert!(self.send(json!({"jsonrpc": "2.0", "method": "head", "params": {"head": 1}}).to_string()));
        before
    }
}

/// A `hello` for `agent`'s generation `g`, one notice in its file.
fn hello(agent: &AgentId, g: u32) -> String {
    json!({"jsonrpc": "2.0", "method": "hello", "params": {
        "protocol": PROTOCOL, "agent": agent.as_str(), "generation": g, "harness": "codex", "state": "idle", "turn": 0,
        "session": "s-by-hand", "runs_model": "fake-1", "runs_version": "0.1",
        "head": 1, "file": "by-hand"
    }})
    .to_string()
}

/// A frame that is not `hello` and states nothing.
fn frame() -> String {
    json!({"jsonrpc": "2.0", "method": "head", "params": {"head": 1}}).to_string()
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
fn end_all(data: &Path, missing: fn(String)) {
    if !data.is_dir() {
        return;
    }
    let end_file = data.join("end");
    if let Err(e) = std::fs::write(&end_file, "") {
        return report(format!("the fixtures' end cannot be asked: {}: {e}", end_file.display()));
    }
    let dirs: Vec<PathBuf> = match std::fs::read_dir(data.join("agents")) {
        Ok(d) => d.flatten().map(|e| e.path()).filter(|p| node::procs::instance(p)).collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return report(format!("the fixtures' ends cannot be verified: {e}")),
    };
    // A harness that became a program that watches no `end` (U4) watches its `harness-stop`.
    for d in &dirs {
        let _ = std::fs::write(d.join("harness-stop"), "");
    }
    let until = *CASE_END;
    loop {
        let mut unknown = Vec::new();
        let left: Vec<String> = dirs.iter().flat_map(|d| unended(d, &mut unknown)).collect();
        if left.is_empty() {
            // A missing identity cannot be supplied once the sidecar is gone.
            if !unknown.is_empty() {
                return missing(format!("cleanup cannot be verified: {unknown:?}"));
            }
            let _ = std::fs::remove_file(&end_file);
            return;
        }
        if Instant::now() >= until {
            return report(format!("case hung during cleanup: {left:?}"));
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
    missing: fn(String),
}

impl Owner {
    fn new() -> Owner {
        let dir = workriver_sidecar::testing::output_dir();
        Owner { data: dir.path().join("data"), dir: Some(dir), missing: report }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        end_all(&self.data, self.missing);
        drop(self.dir.take());
    }
}

/// A daemon in a process of its own, ended by its guard.
struct DaemonProcess {
    data: PathBuf,
    port: u16,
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
        DaemonProcess { data: data.to_owned(), port, child: Some(c.stdin(Stdio::null()).stdout(log.try_clone().unwrap()).stderr(log).spawn().unwrap()) }
    }

    /// Stops it (SIGSTOP, through its handle): it handles nothing until it is killed.
    fn pause(&mut self) {
        assert!(signal_own(self.child.as_mut().unwrap(), libc::SIGSTOP), "the daemon stopped");
    }

    fn kill(&mut self) {
        if self.child.is_none() { return }
        self.reap();
        node::released(&self.data, node::DATA_LOCKS);
        node::released(&self.data, node::MACHINE_LOCK);
        node::reserve_released(self.port);
    }

    fn reap(&mut self) {
        if let Some(mut c) = self.child.take() {
            runner::stop(&mut c, "daemon");
        }
    }
}

impl Drop for DaemonProcess {
    fn drop(&mut self) {
        self.reap();
    }
}

/// The HTTP status `GET /api/sidecar` answers with this token, as an upgrade.
fn upgrade_status(port: u16, token: Option<&str>) -> u16 {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(remaining())).unwrap();
    let auth = token.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
    write!(s, "GET /api/sidecar HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Connection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n").unwrap();
    let mut buf = [0u8; 64];
    let n = s.read(&mut buf).unwrap();
    let head = String::from_utf8_lossy(&buf[..n]).into_owned();
    head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or_else(|| panic!("no status in {head:?}"))
}

// ---- the cases ---------------------------------------------------------------------------

/// X1 through the product: the user delegates a draft through the HTTP API; the daemon's pass
/// starts its team: the teamlead spawned once through a real sidecar, up, W12's notice its
/// first turn, the team working. The user closes it and starts it again (W13): the pass reads
/// the request (`start_try`) and starts it once more, and not again.
fn x1_delegated() {
    let c = Case::draft();
    let (lead, id) = (c.names.lead.clone(), c.names.intent.clone());
    let user = c.user_token();
    assert_eq!(access::authenticate(c.b(), &user).unwrap().bound(), &access::Bound::Session);
    c.settle();
    assert_eq!(c.spy.spawns_of(&lead), 0, "a draft starts nothing");
    let draft = c.intent_line(&user, false);
    let hold = c.delegate_held(&user);
    let waiting = c.intent_line(&user, false);
    std::fs::remove_file(hold).unwrap();
    c.up(&lead, 1);
    c.until("W12's notice was its first turn", End::Input, || c.given_delegated().then_some(()));
    assert_eq!((c.spy.spawns_of(&lead), c.team().state), (1, workriver::work::TeamState::Working));
    let working = c.intent_line(&user, false);
    let g = c.agent(&lead).generation;
    let by = close_deadline();
    c.ok("POST", &format!("/api/agents/{lead}/close"), &user, Some(json!({"generation": g})));
    c.until("the teamlead closed", End::By(by), || (c.state(&lead) == AgentState::Closed).then_some(()));
    let closed = c.intent_line(&user, false);
    let again = c.ok("POST", &format!("/api/intents/{id}/start-again"), &user, None);
    assert_eq!(again["start_try"], json!(1), "{again}");
    c.up(&lead, g + 1);
    c.settle();
    let team = c.team();
    assert_eq!(c.told("This intent is delegated to you."), 1);
    assert!(c.given_delegated(), "expected just one delegation prompt across both starts");
    assert_eq!((c.spy.spawns_of(&lead), team.state, team.tried), (2, workriver::work::TeamState::Working, 1), "one start for the one request");
    assert_eq!([&draft, &waiting, &working, &closed].map(|l| l["shown"]["word"].clone()),
        ["draft", "waiting_to_start", "under_way", "teamlead_closed"]);
    assert_eq!(closed["shown"]["by"]["kind"], "user");
    assert!(closed["acts"].as_array().unwrap().contains(&json!("start_again")));
}

/// W10 through the product: a teamlead that runs keeps its lead; closed, it is given another by
/// the user and started again. Another model of its harness goes on with its session; another
/// harness begins a new one, told as any start again to read where the work stands, and its
/// task is still its own.
fn w10_another_lead() {
    let c = Case::draft();
    let (lead, id, user) = (c.names.lead.clone(), c.names.intent.clone(), c.user_token());
    c.delegate(&user);
    c.up(&lead, 1);
    c.until("W12's notice was its first turn", End::Input, || c.given_delegated().then_some(()));
    let tl = c.agent_token(&lead);
    let line = json!({"title": "it", "repository": c.users.as_ref().unwrap().repository, "branch": "feat/it", "base": "main"});
    let line = c.ok("POST", &format!("/api/intents/{id}/lines"), &tl, Some(line))["line"]["id"].clone();
    let made = c.ok("POST", &format!("/api/intents/{id}/tasks"), &tl, Some(json!({"kind": "research", "title": "look", "text": "look", "line": line})));
    let task = made["task"]["id"].as_str().unwrap().to_string();
    c.ok("POST", &format!("/api/tasks/{task}/start"), &tl, None);
    let route = format!("/api/intents/{id}/lead");
    let offered = || c.intent_line(&user, false)["acts"].as_array().unwrap().contains(&json!("lead"));
    let first = launch_of(&c.dir(&lead));
    assert_eq!((&first["harness"], &first["model"], &first["resume"]), (&json!("codex"), &json!("gpt-lead"), &json!(null)));
    let mut session = c.agent(&lead).session.unwrap();
    for (g, harness, model) in [(1, "codex", json!("another")), (2, "claude", json!("opus")), (3, "codex", json!(null))] {
        let new = json!({"harness": harness, "model": model});
        let (status, why) = c.http("POST", &route, &user, Some(new.clone()));
        assert_eq!((status, &why["refused"]["code"], offered()), (422, &json!("work.lead_not_closed"), false), "{why}");
        let by = close_deadline();
        c.ok("POST", &format!("/api/agents/{lead}/close"), &user, Some(json!({"generation": g})));
        c.closed(&lead, g, End::By(by));
        assert!(offered(), "closed, it is offered");
        let goes_on = launch_of(&c.dir(&lead))["harness"] == json!(harness);
        c.ok("POST", &route, &user, Some(new));
        c.settle();
        assert_eq!(c.agent(&lead).generation, g, "it starts nothing");
        c.ok("POST", &format!("/api/intents/{id}/start-again"), &user, None);
        c.up(&lead, g + 1);
        let launch = launch_of(&c.dir(&lead));
        let resume = if goes_on { json!(session) } else { json!(null) };
        assert_eq!((&launch["harness"], &launch["model"], &launch["resume"]), (&json!(harness), &model, &resume));
        let now = c.agent(&lead).session.unwrap();
        assert_eq!(now == session, goes_on, "{session}, then {now}");
        session = now;
        c.until("it is told to read where the work stands", End::Input, || {
            let raw = c.n.raw();
            let mut told = raw.prepare("SELECT id FROM message WHERE text LIKE 'You were restarted: run `workriver brief`.%'").unwrap();
            let told: Vec<String> = told.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
            let given = |m: &String| c.prompts_of(&lead, &workriver::delivery::prompt_id(&ThingId::parse(m).unwrap(), &Recipient::Agent(lead.clone()).code())) == 1;
            (told.len() == g as usize && told.iter().all(given)).then_some(())
        });
        let task = c.ok("GET", &format!("/api/tasks/{task}"), &user, None);
        assert_eq!((&task["task"]["state"], &task["task"]["agent"]), (&json!("doing"), &json!(lead.as_str())), "{task}");
    }
    // One that is not on the machine is taken, as a manager's is; its start fails and says so,
    // and another can be given at once.
    let by = close_deadline();
    c.ok("POST", &format!("/api/agents/{lead}/close"), &user, Some(json!({"generation": 4})));
    c.closed(&lead, 4, End::By(by));
    c.ok("POST", &route, &user, Some(json!({"harness": "elsewhere"})));
    c.ok("POST", &format!("/api/intents/{id}/start-again"), &user, None);
    let failed = c.until("the start failed", End::BeforeLaunch, || c.in_state(&lead, AgentState::Stopped));
    let line = c.intent_line(&user, false);
    assert_eq!((failed.generation, &line["shown"]["word"], &line["shown"]["reason"]), (5, &json!("stuck"), &json!({"kind": "harness_not_added", "agent": "teamlead", "machine": "here", "harness": "elsewhere"})));
    assert!(offered());
}

fn x1_lost() {
    let c = Case::draft();
    let (lead, id, user) = (c.names.lead.clone(), c.names.intent.clone(), c.user_token());
    c.delegate(&user);
    c.up(&lead, 1);
    let g = c.agent(&lead).generation;
    // The lost lead is alive, so X10 cannot replace it. While frozen it cannot
    // account for the close either, and the two reads need no race with it.
    c.freeze_until_lost(&lead, g);
    let lost = c.intent_line(&user, false);
    let agent = c.ok("GET", &format!("/api/agents/{lead}"), &user, None);
    let (status, why) = c.http("POST", &format!("/api/intents/{id}/start-again"), &user, None);
    assert_eq!(status, 422, "{why}");
    assert_eq!(why["refused"]["code"], "work.teamlead_not_ended");
    c.ok("POST", &format!("/api/agents/{lead}/close"), &user, Some(json!({"generation": g})));
    let closing = c.intent_line(&user, false);
    let by = reconnect_deadline() + workriver_sidecar::host::ending::CLOSE_ALL;
    thaw(&c.dir(&lead), g);
    c.closed(&lead, g, End::By(by));
    assert_eq!([&lost["shown"]["word"], &closing["shown"]["word"]], ["stuck", "close_in_progress"]);
    assert_eq!(lost["shown"]["lead"], "lost");
    assert!(!lost["acts"].as_array().unwrap().contains(&json!("start_again")));
    assert_eq!(agent["agent"]["start_again"], false);
    assert!(closing["acts"].as_array().unwrap().contains(&json!("start_again")));
}

/// The harness exits before it says it is up. The first failure is the team's,
/// a failed restart of a working team leaves the lead stopped.
fn x1_failed_start() {
    let c = Case::draft();
    let (lead, id, user) = (&c.names.lead, &c.names.intent, c.user_token());
    let hold = c.delegate_held(&user);
    let down = c.dir(lead).join("down");
    let by = c.launch_deadline(&c.data, lead, 1);
    std::fs::write(&down, "").unwrap();
    std::fs::remove_file(&hold).unwrap();
    let failed = c.until("the first launch failed", End::By(by), || c.in_state(lead, AgentState::Stopped));
    let first = c.intent_line(&user, false);
    std::fs::remove_file(&down).unwrap();
    c.ok("POST", &format!("/api/intents/{id}/start-again"), &user, None);
    c.up(lead, 2);
    let by = close_deadline();
    c.ok("POST", &format!("/api/agents/{lead}/close"), &user, Some(json!({"generation": 2})));
    c.closed(lead, 2, End::By(by));
    std::fs::write(&hold, "").unwrap();
    std::fs::write(&down, "").unwrap();
    c.ok("POST", &format!("/api/intents/{id}/start-again"), &user, None);
    let by = c.launch_deadline(&c.data, lead, 3);
    std::fs::remove_file(hold).unwrap();
    let stopped = c.until("the restart failed", End::By(by), || c.in_state(lead, AgentState::Stopped));
    let last = c.intent_line(&user, false);
    assert_eq!([&first["shown"]["word"], &last["shown"]["word"]], ["start_failed", "stuck"]);
    assert_eq!(last["shown"]["lead"], "stopped");
    for (line, agent) in [(first, failed), (last, stopped)] {
        assert_eq!(line["shown"]["reason"], json!(workriver::work::Cause::of(&agent.start_error.unwrap())));
        assert!(line["acts"].as_array().unwrap().contains(&json!("start_again")));
    }
}

fn x1_quota() {
    let c = Case::draft();
    let (lead, id, user) = (&c.names.lead, &c.names.intent, c.user_token());
    c.delegate(&user);
    c.up(lead, 1);
    c.ok("POST", "/api/chat/post", &user, Some(json!({"place":format!("intent:{id}"), "to":"teamlead", "text":"quota"})));
    c.until("the quota report", End::Input, || (c.agent(lead).unusable_reason.as_deref() == Some("quota")).then_some(()));
    let agent = c.ok("GET", &format!("/api/agents/{lead}"), &user, None);
    let row = c.intent_line(&user, false);
    assert_eq!(row["shown"]["word"], "waiting_for_quota", "{row}");
    assert_eq!(row["shown"]["since_ms"].as_u64().unwrap(), agent["agent"]["unusable_since_ms"]);
}

/// X2 through the product: the user abandons the intent through the HTTP API; the pass stops
/// its team and closes its teamlead and its worker, each once, by workriver.
fn x2_abandoned() {
    let mut c = Case::draft();
    let user = c.user_token();
    c.delegate(&user);
    c.up(&c.names.lead, 1);
    c.start_x();
    let (lead, x, id) = (c.names.lead.clone(), c.x(), c.names.intent.clone());
    let by = close_deadline();
    c.ok("POST", &format!("/api/intents/{id}/abandon"), &user, None);
    c.until("the teamlead and the worker closed", End::By(by), || (c.state(&lead) == AgentState::Closed && c.state(&x) == AgentState::Closed).then_some(()));
    c.settle();
    assert_eq!(c.team().state, workriver::work::TeamState::Stopped);
    assert_eq!((c.closes_by_workriver(&lead), c.closes_by_workriver(&x)), (1, 1));
    assert_eq!(c.intent_line(&user, true)["shown"]["word"], "abandoned");
}

/// X17 and X3 through the product, by the routes the agents' commands use: the teamlead adds
/// a task and a gate after it, takes the task and delivers it; the pass makes the gate wait
/// and it is under "needs you". The user passes it; the teamlead finishes the team; once its
/// turn is over the pass closes it (workriver's own close) and tells the manager, once.
fn x17_x3_gate_and_finish() {
    let c = Case::draft();
    let (lead, id) = (c.names.lead.clone(), c.names.intent.clone());
    let user = c.user_token();
    c.delegate(&user);
    c.up(&lead, 1);
    let tl = c.agent_token(&lead);
    c.until("W12's notice was its first turn", End::Input, || c.given_delegated().then_some(()));
    let task_id = |v: serde_json::Value| v["task"]["id"].as_str().unwrap_or_else(|| panic!("{v}")).to_string();
    let line = json!({"title": "it", "repository": c.users.as_ref().unwrap().repository, "branch": "feat/it", "base": "main"});
    let line = c.ok("POST", &format!("/api/intents/{id}/lines"), &tl, Some(line))["line"]["id"].clone();
    let work = task_id(c.ok("POST", &format!("/api/intents/{id}/tasks"), &tl, Some(json!({"kind": "implement", "title": "build it", "text": "build it", "line": line}))));
    let gate = task_id(c.ok("POST", &format!("/api/intents/{id}/tasks"), &tl, Some(json!({"kind": "gate", "subkind": "test", "title": "try it", "text": "try it", "line": line, "after": [work]}))));
    c.settle();
    assert_eq!(c.task_state(&gate), workriver::work::TaskState::Todo, "its task is not delivered");
    c.ok("POST", &format!("/api/tasks/{work}/start"), &tl, None);
    c.ok("POST", &format!("/api/tasks/{work}/deliver"), &tl, Some(json!({"note": "built"})));
    c.until("the gate waits", End::Input, || (c.task_state(&gate) == workriver::work::TaskState::Waiting).then_some(()));
    let needs = c.ok("GET", "/api/needs", &user, None);
    assert!(needs.to_string().contains(&gate), "the gate is under needs you: {needs}");
    let waiting = c.intent_line(&user, false);
    assert_eq!(c.count(&format!("SELECT count(*) FROM message WHERE record_kind = 'gate' AND record_id = '{gate}'")), 1);
    c.ok("POST", &format!("/api/tasks/{gate}/answer"), &user, Some(json!({"result": "done"})));
    assert_eq!(c.told("The team is closed: the intent can be done."), 0);
    c.ok("POST", &format!("/api/lines/{}/close", line.as_str().unwrap()), &tl, Some(json!({"handoff": "what the line did"})));
    let by = close_deadline();
    c.ok("POST", &format!("/api/intents/{id}/finish"), &tl, Some(json!({"handoff": "what the team did"})));
    c.until("the teamlead closed", End::By(by), || (c.state(&lead) == AgentState::Closed).then_some(()));
    c.settle();
    assert_eq!(c.team().state, workriver::work::TeamState::Finished);
    assert_eq!((c.closes_by_workriver(&lead), c.told("The team is closed: the intent can be done.")), (1, 1));
    let to: String = c.n.raw().query_row("SELECT recipient FROM message WHERE text = 'The team is closed: the intent can be done.'", [], |r| r.get(0)).unwrap();
    assert_eq!(to, "manager");
    assert_eq!(c.told("This intent is delegated to you."), 1);
    assert_eq!(c.told("The user answered the gate: done."), 1);
    let finished = c.intent_line(&user, false);
    c.ok("POST", &format!("/api/intents/{id}/done"), &user, None);
    let done = c.intent_line(&user, true);
    assert_eq!([&waiting["shown"]["word"], &finished["shown"]["word"], &done["shown"]["word"]], ["needs_you", "finished", "done"]);
    assert!(finished["acts"].as_array().unwrap().contains(&json!("done")));
    assert_eq!(done["acts"], json!(["lead", "reopen"]));
}

/// E1: a message for a started agent.
fn e1() {
    let c = Case::new();
    let x = c.x();
    let m = thing(&c.post(&x, "reply"));
    let delivery = c.until("the message's effect", End::Input, || c.reached(&m, State::Effect));
    let action = delivery.action();
    assert_eq!(c.prompts_of(&x, &action), 1, "{:?}", c.received(&x));
    let moves = c.moves(&m);
    for s in ["begun", "effect"] {
        assert!(moves.iter().any(|m| m == s), "{moves:?}");
    }
    let idle = c.until("the worker idle again", End::Input, || c.in_state(&x, AgentState::Idle));
    assert_eq!(idle.turn, 1);
    // The positions are at the file's head.
    let head = workriver_sidecar::file::Reader::open(&c.dir(&x).join("output.sqlite")).unwrap().head().unwrap();
    c.until("the position at the file's head", End::Input, || (c.position(&x) == Some((1, head))).then_some(()));
}

/// R2, the product's wiring (services.md 11.3 step 4 (h)): a message the product's own
/// service posts, the lead's assignment, reaches the real sidecar. Nothing in this case puts
/// `more` on the queue: the node's listener does it after the commit, or the bound sidecar
/// is never told and never takes it.
fn e1s() {
    let c = Case::new();
    let x = c.x();
    let p = c.parts();
    let task = p.work.add_task(&c.tl(), &c.names.intent, &c.new_task("wired")).unwrap();
    p.work.assign(&c.tl(), &task, &x).unwrap();
    let m: String = c.n.raw().query_row("SELECT id FROM message WHERE record_kind = 'assigned' AND record_id = ?1", [task.as_str()], |r| r.get(0)).unwrap();
    let m = thing(&MessageId::parse(&m).unwrap());
    // The fake harness's turn for "Assigned to you." says nothing: the model gave no output.
    let assigned = c.until("the assignment ended", End::Input, || c.reached(&m, State::NotDone));
    assert_eq!(assigned.reason.as_deref(), Some(reason::NO_OUTPUT));
    assert_eq!(c.prompts_of(&x, &assigned.action()), 1, "{:?}", c.received(&x));
}

/// E2: an answer to a request the fake harness opened.
fn e2() {
    let c = Case::new();
    let x = c.x();
    let m = thing(&c.post(&x, "ask"));
    c.until("the request is open", End::Input, || (c.state(&x) == AgentState::Blocked).then_some(()));
    let request = request_of(&c, &x);
    let a = c.answer(&x, request);
    c.until("the answer's effect", End::Input, || c.reached(&a, State::Effect));
    assert_eq!(c.read_of(&x, "answer"), 1, "{:?}", c.received(&x));
    c.until("the worker idle again", End::Input, || (c.state(&x) == AgentState::Idle).then_some(()));
    assert!(settled(&c, &x, request), "the request is settled");
    c.until("the message's end", End::Input, || c.reached(&m, State::Effect));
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
    let path = dir.join("output.sqlite");
    let rd = Reader::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let page = rd.read(&Read { raw: false, ..Read::page(Page::After(0), 500) }).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    page.items.into_iter().filter_map(|i| i.row().cloned()).collect()
}

/// E3: a teamlead's stop of a turn that runs.
fn e3() {
    let c = Case::new();
    let x = c.x();
    let m = thing(&c.post(&x, "hold"));
    let a = c.until("the message begun, its turn running", End::Input, || {
        c.reached(&m, State::Begun)?;
        c.in_state(&x, AgentState::Working)
    });
    let stopping = c.parts().agents.stop_turn(&c.tl(), &x, a.generation, a.turn).unwrap();
    let s = c.thing_of("stop", &x);
    assert_eq!(stopping.0, c.delivery(&s).action(), "the stop waits under its row's id");
    c.until("the stop's effect", End::Input, || c.reached(&s, State::Effect));
    assert_eq!(c.read_of(&x, "stop"), 1, "{:?}", c.received(&x));
    c.until("the worker idle again", End::Input, || (c.state(&x) == AgentState::Idle).then_some(()));
    let ended = c.until("the message ended", End::Input, || {
        let state = c.dstate(&m);
        (state.0 != State::Begun).then_some(state)
    });
    assert_eq!(ended, (State::NotDone, Some(reason::NO_OUTPUT.to_string())), "its turn ended, stopped, with no output of the model");
}

/// E3a: a stop given before the harness has named its turn (decision 137).
fn e3a() {
    let c = Case::new();
    let x = c.x();
    let m = thing(&c.post(&x, "late"));
    let action = c.delivery(&m).action();
    c.until("the prompt is read", End::Input, || (c.prompts_of(&x, &action) == 1).then_some(()));
    let a = c.until("the worker is working", End::Input, || c.in_state(&x, AgentState::Working));
    assert_eq!(a.turn, 1, "the span began at the write");
    let stopping = c.parts().agents.stop_turn(&c.tl(), &x, a.generation, a.turn).unwrap();
    let s = c.thing_of("stop", &x);
    assert_eq!(stopping.0, c.delivery(&s).action(), "the stop waits under its row's id");
    // Before the release: the stop waits and nothing of it reached the harness.
    c.holds("the stop waits, never handed, the message handed, the row working", || {
        c.dstate(&s).0 == State::Waiting && !c.moves(&s).iter().any(|m| m == "begun") && c.read_of(&x, "stop") == 0 && c.dstate(&m).0 == State::Begun && c.state(&x) == AgentState::Working
    });
    // The harness names its turn: the stop is begun and carried out, once.
    std::fs::write(c.dir(&x).join("release"), "").unwrap();
    c.until("the stop's effect", End::Input, || c.reached(&s, State::Effect));
    assert_eq!(c.read_of(&x, "stop"), 1, "{:?}", c.received(&x));
    let ended = c.until("the message ended", End::Input, || {
        let state = c.dstate(&m);
        (state.0 != State::Begun).then_some(state)
    });
    assert_eq!(ended, (State::NotDone, Some(reason::NO_OUTPUT.to_string())), "its turn ended, stopped, with no output of the model");
}

/// E3b: the harness never answers (`silent`), a stop given, then a close.
fn e3b() {
    let c = Case::new();
    let x = c.x();
    let m = thing(&c.post(&x, "silent"));
    let action = c.delivery(&m).action();
    c.until("the prompt is read", End::Input, || (c.prompts_of(&x, &action) == 1).then_some(()));
    let a = c.until("the worker is working", End::Input, || c.in_state(&x, AgentState::Working));
    let _ = c.parts().agents.stop_turn(&c.tl(), &x, a.generation, a.turn).unwrap();
    let s = c.thing_of("stop", &x);
    c.holds("the stop waits and nothing is written", || c.dstate(&s).0 == State::Waiting && c.read_of(&x, "stop") == 0);
    let by = close_deadline();
    c.close(&x, a.generation);
    c.closed(&x, 1, End::By(by));
    assert_eq!(c.dstate(&s), (State::NotDone, Some(reason::TURN_ENDED.to_string())), "a stop of a start that is over");
    assert_eq!(c.dstate(&m).0, State::Unknown);
    assert_eq!(c.read_of(&x, "stop"), 0, "{:?}", c.received(&x));
}

/// E4: a teamlead's close of a running agent.
fn e4() {
    let c = Case::new();
    let x = c.x();
    let first = thing(&c.post(&x, "hold"));
    c.until("the first begun, its turn running", End::Input, || c.reached(&first, State::Begun));
    let second = thing(&c.post(&x, "reply"));
    c.settle();
    assert_eq!(c.dstate(&second).0, State::Waiting, "one message at a time");
    let dir = c.dir(&x);
    let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
    let token = c.sidecar_token(&x);
    assert_eq!(upgrade_status(c.port_of(), Some(&token)), 101, "the token's own generation is let in before the close");
    let g = c.agent(&x).generation;
    let by = close_deadline();
    c.close(&x, g);
    c.closed(&x, g, End::By(by));
    assert_eq!(c.dstate(&first), (State::Unknown, None), "begun, its harness ended with no evidence of it");
    assert_eq!(c.dstate(&second), (State::Waiting, None), "a to-do message stays to do");
    c.until("the sidecar and the harness gone", End::By(by), || (!alive(sidecar.0, sidecar.1) && !alive(harness.0, harness.1)).then_some(()));
    c.until("the instance lock free", End::By(by), || workriver_sidecar::host::lock::try_once(&dir).is_ok().then_some(()));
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
    c.starting(&x, 1, |_| sidecar_of(&c.dir(&x)).is_some());
    assert_eq!(c.state(&x), AgentState::Starting);
    let by = c.launch_deadline(&c.data, &x, 1);
    let accepted = c.parts().agents.close(&c.tl(), &x, c.agent(&x).generation).unwrap();
    assert_eq!(accepted, agents::CloseAccepted::Waits);
    std::fs::remove_file(&hold).unwrap();
    c.closed(&x, 1, End::By(by));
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
    let m = ThingId::parse(&d.ready(&data)[0]).unwrap();
    let names = Names::read(&data);
    let x = names.x.clone().unwrap();
    let xdir = data.join("agents").join(x.as_str());
    let raw = || workriver::store::rusqlite::Connection::open_with_flags(data.join("workriver.sqlite"), workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    d.wait(&data, "the message begun", End::Input, || (ro_state(&data, &m).as_deref() == Some("begun")).then_some(()));
    let (sidecar, harness) = (sidecar_of(&xdir).unwrap(), harness_of(&xdir).unwrap());
    let g: u32 = raw().query_row("SELECT generation FROM agent WHERE id = ?1", [x.as_str()], |r| r.get(0)).unwrap();
    d.kill();
    // A daemon on that directory and port.
    let c = Case::again(&data, port, Some(owner), &Opts::default(), false);
    let by = reconnect_deadline();
    c.until("both sidecars bound again", End::By(by), || (c.local().connections() == 2 && c.spy.bound(&x).is_some() && c.spy.bound(&c.names.lead).is_some() && c.state(&x) == AgentState::Working).then_some(()));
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
    assert_eq!(c.dstate(&m).0, State::Begun, "its turn runs on");
}

/// R3: a second daemon on the directory of a running one.
fn r3() {
    let c = Case::new();
    let mut d = DaemonProcess::spawn(&c.data, free_port(), &[]);
    // Polled where its owner keeps it: a failure here still ends it.
    let status = c.until("the second daemon's exit", End::TestAction, || d.child.as_mut().unwrap().try_wait().unwrap());
    assert_eq!(status.code(), Some(3));
    d.child.take();
    let log = std::fs::read_to_string(c.data.with_extension("daemon.log")).unwrap();
    assert!(log.contains("another daemon runs"), "{log}");
    // The first is untouched: its worker still takes a message.
    let m = thing(&c.post(&c.x(), "reply"));
    c.until("the message's effect", End::Input, || c.reached(&m, State::Effect));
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
    let by = reconnect_deadline();
    c.local().hang_up_all();
    // Each says `hello` again, on a connection of its own that is new.
    c.until("both bound again, each on a new connection", End::By(by), || {
        ([&x, &lead].iter().zip(&before).all(|(a, b)| c.spy.bound(a).is_some_and(|k| b.iter().all(|old| k.0 > old.0)))
            && c.local().connections() == 2).then_some(())
    });
    c.settle();
    for (a, g) in [(&x, gx), (&lead, gl)] {
        let r = c.agent(a);
        assert_eq!(r.generation, g, "no generation claimed");
        assert!(!matches!(r.state, AgentState::Stopped | AgentState::Closed), "{:?}", r.state);
    }
    assert!(alive(p.0, p.1));
    let m = thing(&c.post(&x, "reply"));
    let delivery = c.until("the message's effect", End::Input, || c.reached(&m, State::Effect));
    let action = delivery.action();
    assert_eq!(c.prompts_of(&x, &action), 1);
}

/// L1: a sidecar that never says `hello`: the launch deadline ends it.
fn l1() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    let accepted = Arc::new(std::sync::OnceLock::new());
    let lock = accepted.clone();
    c.local().gate(sidecars::Gates {
        sweep_at: Some(Arc::new(move |point, _| {
            if point == "lock" { lock.get_or_init(|| sidecars::clock().unwrap()); }
        })),
        ..Default::default()
    });
    std::fs::write(&hold, "").unwrap();
    let before = sidecars::clock().unwrap();
    let x = c.start_x_held();
    let p = sidecar_of(&c.dir(&x)).unwrap();
    assert!(alive(p.0, p.1) && c.spy.hellos_of(&x).is_empty());
    let recorded = recorded_time(&c.data, &x, 1);
    let from = recorded.1 - c.local().bounds().launch.as_nanos() as u64;
    assert!((before..=*accepted.get().unwrap()).contains(&from), "launch not timed from acceptance");
    let by = c.advance_launch(&x, 1, Duration::from_secs(2));
    c.expired_by(&x, 1, by);
    assert_eq!(recorded_time(&c.data, &x, 1), recorded);
    let kill = guard(&c.spy.kills).iter().find(|k| k.0 == x && k.1 == 1).unwrap().2;
    assert!(kill >= by - READ_BACK, "early kill");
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
    c.until("the first begun", End::Input, || c.reached(&first, State::Begun));
    let second = thing(&c.post_as(from_x(), Recipient::Agent(lead.clone()), "reply"));
    c.settle();
    assert_eq!(c.dstate(&second).0, State::Waiting, "one message at a time");
    let dir = c.dir(&lead);
    let session = c.agent(&lead).session.expect("the harness's session");
    c.crash_gone(&lead, g);
    c.up(&lead, g + 1);
    assert_eq!(c.spy.spawns_of(&lead), 2, "generation 2 spawned once");
    assert_eq!(launch_of(&dir)["resume"], session.as_str(), "it resumes the session");
    let delivery = c.until("the first stated unknown by the next start: begun, with no evidence of it", End::Input, || c.reached(&first, State::Unknown));
    assert_eq!(delivery.reason, None);
    let action = delivery.action();
    assert_eq!(c.prompts_of(&lead, &action), 1, "not given again");
    let delivery = c.until("the one that waited is given to the next", End::Input, || c.reached(&second, State::Effect));
    let action = delivery.action();
    assert_eq!(c.prompts_of(&lead, &action), 1);
}

/// C2: a sidecar stopped past the silence bound, then continued.
fn c2() {
    let c = Case::new();
    let x = c.x();
    let g = c.agent(&x).generation;
    let p = sidecar_of(&c.dir(&x)).unwrap();
    c.starting(&x, g, |_| c.spy.bound(&x).is_some());
    let (old, _) = c.freeze_until_lost(&x, g);
    let by = reconnect_deadline();
    thaw(&c.dir(&x), g);
    c.until("bound again", End::By(by), || {
        c.spy.bound(&x).filter(|conn| *conn != old && c.state(&x) == AgentState::Idle)
    });
    assert_eq!(c.agent(&x).generation, g);
    assert!(alive(p.0, p.1));
    let m = thing(&c.post(&x, "reply"));
    c.until("the message's effect", End::Input, || c.reached(&m, State::Effect));
}

/// What the runtime wrote in the instance directory for the present generation.
fn launch_of(dir: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(dir.join("launch.json")).unwrap()).unwrap()
}

/// The store of a data directory, read only, while a daemon of its own holds it.
fn ro(data: &Path) -> workriver::store::rusqlite::Connection {
    workriver::store::rusqlite::Connection::open_with_flags(data.join("workriver.sqlite"), workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn ro_state(data: &Path, t: &ThingId) -> Option<String> {
    ro(data).query_row("SELECT state FROM delivery WHERE thing_id = ?1", [t.as_str()], |r| r.get(0)).optional().unwrap()
}

fn ro_agent(data: &Path, a: &AgentId) -> Option<(u32, String)> {
    ro(data).query_row("SELECT generation, state FROM agent WHERE id = ?1", [a.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).optional().unwrap()
}

fn ro_position(data: &Path, a: &AgentId) -> Option<(u32, u64)> {
    ro(data).query_row("SELECT generation, seq FROM agent_position WHERE agent_id = ?1", [a.as_str()], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)? as u64))).optional().unwrap()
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
    let m = ThingId::parse(&d.ready(&data)[0]).unwrap();
    let x = Names::read(&data).x.unwrap();
    let xdir = data.join("agents").join(x.as_str());
    d.wait(&data, "the message begun", End::Input, || (ro_state(&data, &m).as_deref() == Some("begun")).then_some(()));
    d.kill();
    std::fs::write(xdir.join("release"), "").unwrap();
    Fixture.until("the turn's end in the file", End::Input, || file_rows(&xdir).iter().any(|r| r.kind == "turn" && r.body["phase"] == "ended").then_some(()));
    let head = head_of(&xdir);
    let messages = |data: &Path| ro(data).query_row("SELECT COUNT(*) FROM message", [], |r| r.get::<_, i64>(0)).unwrap();
    let before = messages(&data);
    // The first start after it reads the live sidecar's end of the turn from its position.
    let mut d2 = DaemonProcess::spawn(&data, port, &[]);
    d2.wait(&data, "the position at the file's head", End::Input, || (ro_position(&data, &x) == Some((1, head))).then_some(()));
    d2.wait(&data, "the worker idle", End::Input, || (ro_agent(&data, &x).is_some_and(|a| a.1 == "idle")).then_some(()));
    let after = messages(&data);
    assert!(after - before <= 1, "one system message at most: {before} then {after}");
    d2.kill();
    // A second start with nothing new: nothing applied.
    let c = Case::again(&data, port, Some(owner), &Opts::default(), true);
    let by = reconnect_deadline();
    c.until("both sidecars bound", End::By(by), || (c.local().connections() == 2 && c.spy.bound(&x).is_some() && c.spy.bound(&c.names.lead).is_some()).then_some(()));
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
    let mut c = Case::lead(Opts::default());
    let lead = c.names.lead.clone();
    let g = c.agent(&lead).generation;
    let dir = c.dir(&lead);
    let sidecar = sidecar_of(&dir).unwrap();
    c.starting(&lead, g, |_| c.spy.bound(&lead).is_some() && harness_of(&dir).is_some());
    c.start_x();
    let looks = c.spy.not_known_of(&lead);
    let (_, by) = c.freeze_until_lost(&lead, g);
    c.until("its connection ended by the silence bound", End::By(by), || (c.local().connections() == 1).then_some(()));
    c.until("looked at: not known, the runtime holds the child", End::By(by), || (c.spy.not_known_of(&lead) > looks).then_some(()));
    // A sidecar that hangs has not exited: the runtime still holds it, and its exit is the
    // event.
    assert_eq!(c.local().child_pid(&lead, g), Some(sidecar.0), "a sidecar that hangs is still the runtime's child");
    c.crash_gone(&lead, g);
    c.up(&lead, g + 1);
}

/// K2: a worker's sidecar killed while a turn runs; its teamlead's resume.
fn k2() {
    let c = Case::new();
    let x = c.x();
    let g = c.agent(&x).generation;
    let first = thing(&c.post(&x, "hold"));
    c.until("the first begun", End::Input, || c.reached(&first, State::Begun));
    let second = thing(&c.post(&x, "reply"));
    c.settle();
    assert_eq!(c.dstate(&second).0, State::Waiting, "one message at a time");
    let session = c.agent(&x).session.expect("the harness's session");
    let dir = c.dir(&x);
    c.crash_gone(&x, g);
    c.until("the row stopped", End::Event, || (c.state(&x) == AgentState::Stopped).then_some(()));
    c.holds("no generation claimed before the resume", || c.agent(&x).generation == g && c.state(&x) == AgentState::Stopped && c.spy.spawns_of(&x) == 1);
    assert_eq!(c.dstate(&first), (State::Begun, None), "nothing is written at a death: the next start states it");
    // Its rows with a notice: the echo is a raw frame's row, which has none and moves no position.
    let last_notice = file_rows(&dir).iter().filter(|r| workriver_sidecar::notice::notice_of(r).is_some()).map(|r| r.seq).max();
    assert_eq!(c.position(&x), last_notice.map(|s| (g, s)), "the dead generation's file read to its end");
    let g2 = c.resume(&x);
    assert_eq!(g2, g + 1);
    c.up(&x, g2);
    assert_eq!(c.spy.spawns_of(&x), 2, "generation 2 spawned once");
    assert_eq!(launch_of(&dir)["resume"], session.as_str(), "it resumes the session");
    let delivery = c.until("the first stated unknown by the next start: begun, with no evidence of it", End::Input, || c.reached(&first, State::Unknown));
    assert_eq!(delivery.reason, None);
    let action = delivery.action();
    assert_eq!(c.prompts_of(&x, &action), 1, "not given again");
    let delivery = c.until("the one that waited is given to the next", End::Input, || c.reached(&second, State::Effect));
    let action = delivery.action();
    assert_eq!(c.prompts_of(&x, &action), 1);
}

/// Claude's missing session (5B.2): one result before answering initialize, then exit 1.
/// New sessions complete each turn without model output.
fn claude(args: &[String]) -> i32 {
    let mut lines = std::io::stdin().lines();
    let init: serde_json::Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
    assert_eq!(init["request"]["subtype"], "initialize");
    if let Some(i) = args.iter().position(|a| a == "--resume") {
        println!("{}", json!({
            "type": "result", "subtype": "error_during_execution", "is_error": true,
            "errors": [format!("No conversation found with session ID: {}", args[i + 1])],
            "startup_failure_reason": "resume_target_not_found"
        }));
        return 1;
    }
    assert!(args.iter().any(|a| a == "--session-id"));
    println!("{}", json!({"type": "control_response", "response": {"subtype": "success", "request_id": init["request_id"]}}));
    for line in lines {
        let frame: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        println!("{}", json!({"type": "command_lifecycle", "state": "started", "command_uuid": frame["uuid"]}));
        println!("{}", json!({"type": "result", "subtype": "success", "is_error": false}));
    }
    0
}

/// Codex's app-server for one thread, which it finds again at a resume: it answers with the
/// model it was asked for and ends each turn at once. Its log is the thread calls it got.
fn codex() -> i32 {
    let mut turns = 0;
    let say = |v: serde_json::Value| println!("{v}");
    for line in std::io::stdin().lines() {
        let call: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        let method = call["method"].as_str().unwrap_or_default();
        let reply = |result: serde_json::Value| say(json!({"id": call["id"], "result": result}));
        match method {
            "initialize" => reply(json!({"userAgent": "workriver/0.1 (scripted)"})),
            "thread/start" | "thread/resume" => {
                let mut log = std::fs::OpenOptions::new().create(true).append(true).open(std::env::var_os("FAKE_LOG").unwrap()).unwrap();
                writeln!(log, "{}", json!([method, call["params"]["threadId"], call["params"]["model"]])).unwrap();
                reply(json!({"thread": {"id": "thread-1"}, "model": call["params"]["model"]}));
            }
            "turn/start" => {
                turns += 1;
                let turn = |status: &str| json!({"threadId": "thread-1", "turn": {"id": format!("turn-{turns}"), "items": [], "status": status}});
                reply(turn("inProgress"));
                say(json!({"method": "turn/started", "params": turn("inProgress")}));
                say(json!({"method": "turn/completed", "params": turn("completed")}));
            }
            _ => {}
        }
    }
    0
}

/// A manager on Codex, closed and started again with another model: Codex itself is asked to
/// resume its thread with that model. (A teamlead's start goes the same way: `w10_...`.)
fn w6_another_model_reaches_codex() {
    let c = Case::draft();
    std::fs::write(c.data.join("real-adapters"), "").unwrap();
    let (user, users) = (c.user_token(), c.users.as_ref().unwrap());
    let (project, m) = (&users.project, &users.manager);
    let start = |model: &str, g: u32| {
        c.ok("POST", &format!("/api/projects/{project}/edit"), &user, Some(json!({"manager": {"harness": "codex", "model": model}})));
        c.ok("POST", &format!("/api/projects/{project}/start-again"), &user, Some(json!({})));
        c.up(m, g);
    };
    start("first", 2);
    let by = close_deadline();
    c.ok("POST", &format!("/api/agents/{m}/close"), &user, Some(json!({"generation": 2})));
    c.closed(m, 2, End::By(by));
    start("second", 3);
    let calls: Vec<serde_json::Value> = std::fs::read_to_string(c.dir(m).join("harness.log")).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(calls, [json!(["thread/start", null, "first"]), json!(["thread/resume", "thread-1", "second"])]);
    let row = c.agent(m);
    assert_eq!((row.session.as_deref(), row.runs_model.as_deref()), (Some("thread-1"), Some("second")));
}

/// The failed resume has said `stopped` but still holds the lock. The automatic
/// start must wait for it and then start a new conversation without another resume.
fn claude_no_session() {
    let c = Case::lead(Opts::default());
    std::fs::write(c.data.join("real-adapters"), "").unwrap();
    let new = NewWorker { name: "x".into(), harness: "claude".into(), model: None, dir: None };
    let x = c.parts().agents.start_worker(&c.tl(), &c.names.intent, &new).unwrap();
    let prompt = |text| {
        let id = thing(&c.post(&x, text));
        let done = c.until("the session took input", End::Input, || c.reached(&id, State::NotDone));
        assert_eq!(done.reason.as_deref(), Some(reason::NO_OUTPUT));
    };
    c.up(&x, 1);
    let session = c.agent(&x).session.unwrap();
    prompt("first");
    c.stop_dead(&x, 1);

    let dir = c.dir(&x);
    let hold = dir.join("hold-exit");
    std::fs::write(&hold, "").unwrap();
    let taps = Arc::new(Taps::default());
    c.sweeps(&Arc::new(Held::default()), &taps, |_, _| {});
    assert_eq!(c.resume(&x), 2);
    c.until("the missing session starts another generation", End::BeforeLaunch, || {
        let row = c.agent(&x);
        assert!(row.start_error.is_none(), "{:?}", row.start_error);
        (row.generation == 3).then_some(())
    });
    let launch = ActionId::launch(&x, 3);
    c.starting(&x, 3, |_| taps.at_of("aside", &launch.0) > 0);
    assert_eq!(c.spy.spawns_of(&x), 2);
    assert_eq!(launch_of(&dir)["resume"], session);
    std::fs::remove_file(hold).unwrap();
    c.up(&x, 3);
    assert_eq!(c.spy.spawns_of(&x), 3);
    assert!(launch_of(&dir)["resume"].is_null());
    assert_ne!(c.agent(&x).session.unwrap(), session);
    prompt("next");
}

/// K3: the daemon restarted while a sidecar lives; that sidecar stopped past the silence
/// bound (`lost`: the lock held, not known), then killed.
fn k3() {
    let owner = Owner::new();
    let data = owner.data.clone();
    let port = free_port();
    let mut d = DaemonProcess::spawn(&data, port, &["--world", ""]);
    d.ready(&data);
    let x = Names::read(&data).x.unwrap();
    d.kill();
    let c = Case::again(&data, port, Some(owner), &Opts { again: remaining(), ..Opts::default() }, false);
    let by = reconnect_deadline();
    c.until("both bound again", End::By(by), || (c.local().connections() == 2 && c.spy.bound(&x).is_some() && c.spy.bound(&c.names.lead).is_some() && c.state(&x) == AgentState::Idle).then_some(()));
    let (p, gx) = (sidecar_of(&c.dir(&x)).unwrap(), c.agent(&x).generation);
    let looks = c.spy.not_known_of(&x);
    let (_, by) = c.freeze_until_lost(&x, gx);
    c.until("looked at: the lock held, not known", End::By(by), || (c.spy.not_known_of(&x) > looks).then_some(()));
    assert!(alive(p.0, p.1), "the same sidecar, holding its lock");
    crash(&c.dir(&x), gx);
    // The consumer's fallback timer is beyond the whole case. Only the lock can wake it.
    c.until("stopped by itself", End::Event, || (c.state(&x) == AgentState::Stopped).then_some(()));
    assert!(c.spy.observed_of(&x, Observed::Dead) > 0);
}

/// The world of a daemon of its own with its worker `x` started and its harness never up
/// (`mute`): its sidecar holds its lock and is bound; then that daemon killed. Returns the
/// worker, its directory, its sidecar and its harness.
fn starting_left(data: &Path, port: u16) -> (AgentId, PathBuf, (u32, u64), (u32, u64)) {
    let mut d = DaemonProcess::spawn(data, port, &["--world", "", "--starting"]);
    let x = AgentId::parse(&d.ready(data)[0]).unwrap();
    let xdir = data.join("agents").join(x.as_str());
    std::fs::write(xdir.join("mute"), "").unwrap();
    std::fs::remove_file(data.with_extension("hold")).unwrap();
    let by = d.launch_deadline(data, &x, 1);
    let harness = d.wait(data, "its harness started", End::By(by), || harness_of(&xdir));
    let sidecar = sidecar_of(&xdir).unwrap();
    assert_eq!(ro_agent(data, &x).map(|a| a.1).as_deref(), Some("starting"));
    d.kill();
    (x, xdir, sidecar, harness)
}

/// K4: real files: with no daemon running, a harness that exits before it is up; the
/// sidecar writes `stopped` and exits; a daemon starts and reads nothing of that file.
fn k4() {
    let owner = Owner::new();
    let data = owner.data.clone();
    let port = free_port();
    let (x, xdir, sidecar, harness) = starting_left(&data, port);
    let by = close_deadline();
    std::fs::write(xdir.join("down"), "").unwrap();
    Fixture.until("the harness and its sidecar gone", End::By(by), || (!alive(harness.0, harness.1) && !alive(sidecar.0, sidecar.1)).then_some(()));
    assert!(file_rows(&xdir).iter().any(|r| r.kind == "stopped"), "the file's `stopped`");
    let c = Case::after_restart(&data, port, owner, &x, 1);
    // Nothing is read of the dead start's file (delivery.md row 17): its `stopped` is not
    // read, so the launch is one observed dead and is claimed again (runtime.md 12.4). The
    // next start's harness goes down too, and its live `stopped` fails its launch.
    let stopped = c.until("the second launch failed", End::By(c.launch_deadline(&c.data, &x, 2)), || {
        c.in_state(&x, AgentState::Stopped).filter(|row| row.generation == 2)
    });
    assert!(stopped.start_error.is_some(), "the launch failed with a reason");
    c.holds("no third launch", || c.agent(&x).generation == 2 && c.state(&x) == AgentState::Stopped && c.spy.spawns_of(&x) == 1);
}

/// B1 (`daemon_first`) and B2: the daemon and the recovered agent's sidecar both killed, in
/// either order (B2: the daemon stopped first, so it cannot handle the exit); a daemon
/// started.
fn both(daemon_first: bool) {
    let owner = Owner::new();
    let data = owner.data.clone();
    let port = free_port();
    let mut d = DaemonProcess::spawn(&data, port, &["--world", "hold,reply", "--to-lead"]);
    let r = d.ready(&data);
    let (first, second) = (ThingId::parse(&r[0]).unwrap(), ThingId::parse(&r[1]).unwrap());
    let lead = Names::read(&data).lead;
    let ldir = data.join("agents").join(lead.as_str());
    d.wait(&data, "the first begun", End::Input, || (ro_state(&data, &first).as_deref() == Some("begun")).then_some(()));
    let g = ro_agent(&data, &lead).unwrap().0;
    let (sidecar, harness) = (sidecar_of(&ldir).unwrap(), harness_of(&ldir).unwrap());
    if daemon_first {
        d.kill();
    } else {
        d.pause();
    }
    crash(&ldir, g);
    Fixture.until("the harness gone with its sidecar", End::Event, || (!alive(harness.0, harness.1)).then_some(()));
    d.kill();
    // A stopped daemon cannot reap its child: the sidecar is gone once it is.
    Fixture.until("the sidecar gone", End::TestAction, || (!alive(sidecar.0, sidecar.1)).then_some(()));
    let c = Case::again(&data, port, Some(owner), &Opts::default(), false);
    c.up(&lead, g + 1);
    assert!(c.spy.observed_of(&lead, Observed::Dead) > 0, "dead by the free lock and the harness that is gone");
    assert_eq!(c.spy.spawns_of(&lead), 1, "generation 2 spawned once");
    let delivery = c.until("the first stated unknown by the next start: begun, with no evidence of it", End::Input, || c.reached(&first, State::Unknown));
    assert_eq!(delivery.reason, None);
    let action = delivery.action();
    assert_eq!(c.prompts_of(&lead, &action), 1, "not given again");
    let delivery = c.until("the one that waited is given to the next", End::Input, || c.reached(&second, State::Effect));
    let action = delivery.action();
    assert_eq!(c.prompts_of(&lead, &action), 1);
}

fn b1() {
    both(true)
}

fn b2() {
    both(false)
}

// Hold the consumer just after X25 commits. Blocking Local::start
// would hold the machine and leave the consumer free to drain its queue.
fn approvals(c: &Case) -> std::sync::mpsc::Receiver<std::sync::mpsc::Sender<()>> {
    let (tx, rx) = std::sync::mpsc::channel();
    access::watch(c.b(), Box::new(move |_| {
        if std::thread::current().name() == Some("agents-consumer") {
            let (go, wait) = std::sync::mpsc::channel();
            if tx.send(go).is_ok() {
                let _ = wait.recv();
            }
        }
    }));
    rx
}

/// S1: a pass that orders eight starts, the first ones' `hello` already in the queue when it
/// ends.
fn s1() {
    let c = Case::lead(Opts::default());
    let work = c.data.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let new = |name: &str| NewWorker { name: name.into(), harness: "codex".into(), model: None, dir: Some(work.display().to_string()) };
    let held = approvals(&c);
    c.parts().agents.start_worker(&c.tl(), &c.names.intent, &new("y")).unwrap();
    let go = c.receive("consumer held at approval", End::TestAction, &held);
    let ids: Vec<_> = (0..8).map(|i| c.parts().agents.start_worker(&c.tl(), &c.names.intent, &new(&format!("w{i}"))).unwrap()).collect();
    go.send(()).unwrap();
    let queue = c.spy.queue.get().unwrap();
    let mut go = c.receive("consumer held at approval", End::TestAction, &held);
    let pass = queue.passes();
    for _ in 1..ids.len() {
        go.send(()).unwrap();
        go = c.receive("consumer held at approval", End::TestAction, &held);
        assert_eq!(queue.passes(), pass, "one pass ordered all eight");
    }
    // The consumer is held within one pass. Use the earliest recorded start in it.
    let launches: Vec<_> = ids.iter().map(|a| ActionId::launch(a, 1).0).collect();
    let by = c.until("a launch time in the held pass", End::BeforeLaunch, || {
        machine(&c.data).into_iter().filter(|r| launches.contains(&r.id))
            .min_by_key(|r| r.deadline.unwrap())
            .map(|r| End::By(launch_end(&(r.boot.unwrap(), r.deadline.unwrap()))))
    });
    c.until("two workers' hellos in the queue before that pass ends", by, || {
        let queued = queue.waiting_hellos(&ids, 1);
        (queued.iter().any(|(a, c)| queued.iter().any(|(b, d)| a != b && c != d))).then_some(())
    });
    drop(held);
    go.send(()).unwrap();
    for a in &ids {
        c.up(a, 1);
    }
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
    let by = c.restart_consumer();
    c.until("looked at: not known", End::By(by), || (c.spy.not_known_of(&x) > 0).then_some(()));
    c.holds("no launch fails, nothing claimed", || c.state(&x) == AgentState::Starting && c.agent(&x).start_error.is_none() && c.spy.spawns_of(&x) == 1 && alive(p.0, p.1));
    std::fs::remove_file(&hold).unwrap();
    c.up(&x, 1);
    assert_eq!((c.agent(&x).generation, c.spy.spawns_of(&x)), (1, 1));
    assert_eq!(sidecar_of(&dir), Some(p));
}

/// L2: a sidecar that says `hello` and whose harness never comes up.
fn l2() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let dir = c.dir(&x);
    std::fs::write(dir.join("mute"), "").unwrap();
    let by = c.launch_deadline(&c.data, &x, 1);
    std::fs::remove_file(&hold).unwrap();
    let p = sidecar_of(&dir).unwrap();
    c.until("its sidecar bound", End::By(by), || (c.local().connections() == 2 && c.spy.bound(&x).is_some()).then_some(()));
    let harness = c.until("its harness started", End::By(by), || harness_of(&dir));
    assert_eq!(c.state(&x), AgentState::Starting);
    assert!(alive(harness.0, harness.1));
    let by = c.advance_launch(&x, 1, Duration::from_secs(4));
    c.expired_by(&x, 1, by);
    assert_eq!(c.spy.kills_of(&x), 1, "the runtime killed its child at the deadline");
    c.until("the sidecar and the harness gone", End::By(by), || (!alive(p.0, p.1) && !alive(harness.0, harness.1)).then_some(()));
    c.holds("nothing of it runs", || c.agent(&x).generation == 1 && c.spy.spawns_of(&x) == 1);
}

/// L3: a row found `starting` at the daemon's start, its sidecar alive and silent.
fn l3() {
    let owner = Owner::new();
    let data = owner.data.clone();
    let port = free_port();
    // The deadline is the one recorded with the launch (2.7), by the daemon that asked it.
    let (x, xdir, sidecar, _harness) = starting_left(&data, port);
    let recorded = recorded_time(&data, &x, 1);
    freeze(&xdir, 1);
    let c = Case::after_restart(&data, port, owner, &x, 1);
    let by = c.restart_deadline(&x, &recorded, Some(Duration::from_secs(2)));
    c.until("its deadline came", End::By(by), || (c.spy.kills_of(&x) > 0).then_some(()));
    assert_eq!(recorded_time(&data, &x, 1), recorded);
    c.spy.check_restart(&x, 1, &recorded);
    assert!(alive(sidecar.0, sidecar.1));
    // Its next launch's harness comes up.
    std::fs::remove_file(xdir.join("mute")).unwrap();
    crash(&xdir, 1);
    c.until("the lock's look: dead", End::Event, || (c.spy.observed_of(&x, Observed::Dead) > 0).then_some(()));
    c.up(&x, 2);
    assert_eq!(c.spy.spawns_of(&x), 1);
    assert_eq!(c.agent(&x).generation, 2, "a new generation claimed");
    c.spy.full_window(&x, 2);
}

/// L4: a close accepted while `starting`, and the sidecar never connects; as it now ends (W1,
/// sidecar.md 14.1.2): its child killed at the deadline, one sweep of its marker, the row
/// `closed`, the close `effect`. The spy counts the asks of `Marker` alone (commit 7).
fn l4() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let accepted = c.parts().agents.close(&c.tl(), &x, 1).unwrap();
    assert_eq!(accepted, agents::CloseAccepted::Waits);
    let close = c.thing_of("close", &x);
    let by = c.advance_launch(&x, 1, Duration::from_secs(2));
    c.closed(&x, 1, End::By(by));
    let kill = guard(&c.spy.kills).iter().find(|k| k.0 == x && k.1 == 1).unwrap().2;
    assert!(kill >= by - READ_BACK, "early kill");
    c.settle();
    assert_eq!(guard(&c.spy.sweeps).len(), 1, "one sweep");
    assert_eq!(c.spy.kills_of(&x), 1, "its child killed at the deadline");
    assert_eq!(c.dstate(&close).0, State::Effect, "the close carried out");
    assert_eq!(c.spy.spawns_of(&x), 1, "nothing starts the agent meanwhile");
    std::fs::remove_file(&hold).unwrap();
}

/// A2: the entry's refusals after the upgrade, frame by frame. Its agent's own sidecar is
/// held, so the test is the only one to speak for it.
fn a2() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let bounds = Bounds { frame: 64 * 1024, ..Bounds::default() };
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), bounds, ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let lead = c.names.lead.clone();
    let g = c.agent(&x).generation;
    let token = c.sidecar_token(&x);
    let first = c.local().bounds().first;
    // A first frame that is not `hello`.
    let mut w = Ws::connect(c.port, &token);
    let by = Instant::now() + sidecars::WRITE_OUT + READ_BACK;
    assert!(w.send(frame()));
    c.until("a first frame not hello: closed", End::By(by), || w.closed());
    c.until("nothing bound", End::By(by), || (c.local().connections() == 1).then_some(()));
    // None within the bound.
    let t = Instant::now();
    let mut w = Ws::connect(c.port, &token);
    let by = End::after(first + READ_BACK);
    c.until("no first frame: closed", by, || w.closed());
    assert!(t.elapsed() >= first, "early close after {:?}", t.elapsed());
    c.until("nothing bound", by, || (c.local().connections() == 1).then_some(()));
    // A first frame over the size bound.
    let mut w = Ws::connect(c.port, &token);
    let mut big: serde_json::Value = serde_json::from_str(&hello(&x, g)).unwrap();
    big["params"]["pad"] = json!("x".repeat(100 * 1024));
    let by = Instant::now() + sidecars::WRITE_OUT + READ_BACK;
    w.send(big.to_string());
    c.until("a frame over the bound: closed", End::By(by), || w.closed());
    c.until("nothing bound", End::By(by), || (c.local().connections() == 1).then_some(()));
    assert_eq!(c.state(&x), AgentState::Starting, "nothing bound for x");
    // A `hello` that names another agent: the binding is the token's agent. A message waits
    // for `x`; the connection that took it is `x`'s.
    let m = thing(&c.post(&x, "reply"));
    let mut w = Ws::connect(c.port, &token);
    let given = w.bind(&lead, g);
    c.up(&x, 1);
    let action = c.delivery(&m).action();
    assert!(given.iter().any(|t| t.contains(&action)), "x's message given on that connection at its `hello`: {given:?}");
    assert_eq!(c.state(&lead), AgentState::Idle, "the lead's own binding untouched");
    // A frame after its token was ended: the connection ended. Its tokens end the way they
    // do, when its close is accounted for: the lead closes x, the close is handed on this
    // connection, and it reports `closed`. Nothing follows `closed` until the close is
    // accounted for: a frame read after that is one after the token ended, whatever the case
    // meant it to be (each frame is judged when it is read, not after the one before it is
    // applied).
    let by = close_deadline();
    c.close(&x, g);
    assert!(w.send(frame()));
    c.until("the close handed on that connection", End::By(by), || w.text("\"close\""));
    let closed = json!({"jsonrpc": "2.0", "method": "closed", "params": {"seq": 2, "outcome": {"ended": [], "alive": [], "unverifiable": []}}});
    assert!(w.send(closed.to_string()));
    c.closed(&x, g, End::By(by));
    c.holds("the connection is not ended for its `closed` alone", || w.closed().is_none());
    assert!(w.send(frame()));
    c.until("a frame after its token ended: the connection ended", End::Event, || w.closed());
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
    c.up(&x, 1);
    // Its connection is the last one the runtime numbered: the highest that takes a frame.
    let conn = (1..64).rev().map(Conn).find(|k| c.local().publish(*k, FromDaemon::Give { deliveries: Vec::new() })).expect("a connection");
    // From here the test reads nothing on it. The frame that found it is the first one it
    // holds: the count starts at one.
    let end = *CASE_END;
    let mut sent = 1u64;
    while c.local().publish(conn, FromDaemon::Give { deliveries: Vec::new() }) {
        sent += 1;
        assert!(Instant::now() < end, "the buffer never filled after {sent} frames");
    }
    assert!(sent >= c.local().bounds().buffer as u64, "{sent}");
    assert_eq!(c.local().connections(), 1, "the connection it ended is gone at once");
    assert!(!c.local().publish(conn, FromDaemon::Give { deliveries: Vec::new() }), "that connection is ended");
    c.until("that connection gone", End::Event, || (c.local().connections() == 1).then_some(()));
    // Another agent's frames go on.
    let lead = c.names.lead.clone();
    let m = thing(&c.post_as(Who::Agent { id: x.clone(), role: Role::Worker }, Recipient::Agent(lead.clone()), "reply"));
    c.until("the lead's message's effect", End::Input, || c.reached(&m, State::Effect));
    c.until("the reader sees its end, after what was buffered", End::Event, || w.closed());
    std::fs::remove_file(&hold).unwrap();
}

/// X17 writes one gate at a time. Stop between the two commits of the
/// first pass, outside the writer lock, so closing the writer early is observable.
fn stop_during_pass() {
    let owner = Owner::new();
    let up = open(&owner.data, free_port(), &Opts::default()).unwrap();
    let w = World::on(node::Node::over(tempfile::tempdir_in(&owner.data).unwrap(), node::mid(node::A), up.opened.parts()));
    let team = w.team("stop");
    let gates = [(); 2].map(|_| w.task(&team, workriver::work::Kind::Gate, None));
    let handle = up.opened.handle().clone();
    let (held, first) = std::sync::mpsc::channel();
    let (report, failures) = std::sync::mpsc::channel();
    let once = Mutex::new(Some(report));
    w.n.b.on_commit(move |tables, _| {
        if tables.contains(&"task") && let Some(report) = guard(&once).take() {
            held.send(()).unwrap();
            handle.hold_until_stop(report);
        }
    });
    let mut node = up.opened.start().unwrap();
    first.recv_timeout(remaining()).expect("the first gate committed");
    node.stop();
    let errors = failures.try_recv().expect("the pass ended before stop returned");
    assert!(errors.is_empty(), "{errors:?}");
    // The store gives no read once it is closed: the file says what was committed.
    for id in gates {
        let state: String = w.n.raw().query_row("SELECT state FROM task WHERE id=?1", [id.as_str()], |r| r.get(0)).unwrap();
        assert_eq!(state, "waiting");
    }
    up.rt.unwrap().release_record();
}

/// A4: the consumer's thread ended by a panic in the runtime's `hang_up_all` (begun again
/// after a panic, it hangs up every connection first): `node`'s `run` returns the error.
fn a4() {
    use workriver_sidecar::process::{FileId, Holds, System, Table};
    let mut c = Case::lead(Opts::default());
    c.spy.panic_hang_up.store(true, Ordering::SeqCst);
    c.panic_next_pass();
    let mut node = c.node.take().unwrap();
    let h = node.handle().clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let runs = std::thread::spawn(move || {
        let r = node.run();
        let _ = tx.send(r);
        node
    });
    h.changed();
    let r = c.receive("node run returned", End::Event, &rx);
    let mut node = runs.join().unwrap();
    let writers = ["workriver", "output"].map(|name| {
        let file = std::fs::OpenOptions::new().write(true).open(c.data.join(format!("{name}.sqlite.writer"))).unwrap();
        assert!(matches!(file.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
        file
    });
    node.stop();
    for writer in writers {
        writer.try_lock().expect("the stopped node released its writer");
    }
    let record = FileId::at(&c.data.join("agents/machine.sqlite")).unwrap();
    let held = || System.holds(std::process::id(), record).unwrap();
    assert_eq!(held(), Holds::Yes);
    drop(c);
    assert_eq!(held(), Holds::No);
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
    unsafe { workriver::node::clear_environment() };
    let _up = match open(&data, 0, &Opts::default()) {
        Ok(up) => up,
        Err(e) => {
            eprintln!("{e:#}");
            return 3;
        }
    };
    let path = daemon_node::login_path();
    publish_marker(data.with_extension("path"), path).unwrap();
    let stop = data.with_extension("stop");
    while !stop.try_exists().unwrap() && stop.parent().unwrap().try_exists().unwrap() {
        std::thread::sleep(Duration::from_millis(10));
    }
    0
}

/// A process that only waits, until the file `stop` exists or the case removes its directory.
fn linger(stop: &Path) -> i32 {
    while !stop.try_exists().unwrap() && stop.parent().unwrap().try_exists().unwrap() {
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
    let case = std::process::id() as libc::pid_t;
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
                loop {
                    if libc::getppid() != case || libc::access(a.as_ptr(), libc::F_OK) != 0 {
                        libc::_exit(1);
                    }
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
        // A POSIX record lock ends with the case, even while the forked child
        // holds copies of the daemon's descriptors and the daemon is gone.
        let case = std::fs::File::create(data.with_extension("case")).unwrap();
        // SAFETY: a whole-file write lock on our own open descriptor.
        unsafe {
            let mut lock: libc::flock = std::mem::zeroed();
            lock.l_type = libc::F_WRLCK as _;
            assert_eq!(libc::fcntl(case.as_raw_fd(), libc::F_SETLK, &lock), 0);
        }
        let mut d = DaemonProcess::spawn(&data, port, &["--world", "", "--gated"]);
        let x = AgentId::parse(&d.ready(&data)[0]).unwrap();
        let xdir = data.join("agents").join(x.as_str());
        let by = d.launch_deadline(&data, &x, 1);
        d.wait(&data, "the spawn after its launch.json", End::By(by), || data.with_extension("written").exists().then_some(()));
        assert!(xdir.join("launch.json").exists());
        assert!(held(&xdir), "(b) after launch.json");
        std::fs::write(data.with_extension("go1"), "").unwrap();
        d.wait(&data, "the child after its fork", End::By(by), || data.with_extension("forked").exists().then_some(()));
        assert!(held(&xdir), "(b) after the fork");
        let launch = std::fs::read(xdir.join("launch.json")).unwrap();
        d.reap();
        // Before its exec the child holds a copy of every descriptor the daemon had, the data
        // directory's lock among them (2.1): a daemon started now is refused.
        match open(&data, port, &Opts::default()) {
            Err(e) => assert!(format!("{e:#}").contains("another daemon runs"), "{e:#}"),
            Ok(_) => panic!("(a) a daemon started while a child of the last one holds its lock"),
        }
        std::fs::write(data.with_extension("go2"), "").unwrap();
        let sidecar = Fixture.until("the sidecar before its loop", End::By(by), || sidecar_of(&xdir));
        node::reserve_again(port).unwrap(); // exec closed the inherited listener.
        assert!(held(&xdir), "(b) before the sidecar's first instruction");
        let c = Case::again(&data, port, Some(owner), &Opts::default(), false);
        c.until("(a) the new daemon looked", End::By(by), || (c.spy.not_known_of(&x) > 0).then_some(()));
        assert!(matches!(sidecars::holding(&xdir), Holding::Nothing(_)), "(a) held, by nothing identified");
        c.holds("(a) nothing claimed", || c.agent(&x).generation == 1 && c.spy.spawns_of(&x) == 0 && held(&xdir));
        assert_eq!(std::fs::read(xdir.join("launch.json")).unwrap(), launch, "(a) no launch.json replaced");
        std::fs::remove_file(data.with_extension("hold")).unwrap();
        c.up(&x, 1);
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
                Fixture.until("the other child after its fork", End::TestAction, || at.exists().then_some(()));
            })
        };
        c.local().gate(sidecars::Gates { written: Some(made), forked: None, listing: None, ..sidecars::Gates::default() });
        c.start_x();
        c.local().gate(sidecars::Gates::default());
        let x = c.x();
        let xdir = c.dir(&x);
        let sidecar = sidecar_of(&xdir).unwrap();
        let rx = other.lock().unwrap().take().unwrap();
        let mut child = None;
        if exec_first {
            std::fs::write(&go, "").unwrap();
            child = Some(c.receive("the other child made its exec", End::TestAction, &rx));
        }
        crash(&xdir, 1);
        c.until("the sidecar gone", End::TestAction, || (!alive(sidecar.0, sidecar.1)).then_some(()));
        if !exec_first {
            c.holds("(c) the lock held by the other child before its exec", || held(&xdir) && c.state(&x) != AgentState::Stopped);
            assert!(matches!(sidecars::holding(&xdir), Holding::Nothing(_)), "(c) held, by nothing identified");
            std::fs::write(&go, "").unwrap();
            child = Some(c.receive("the other child made its exec", End::TestAction, &rx));
        }
        c.until(&format!("{what} the lock free"), End::Event, || (!held(&xdir)).then_some(()));
        c.until(&format!("{what} the worker known dead"), End::Event, || (c.state(&x) == AgentState::Stopped).then_some(()));
        let mut child = child.unwrap();
        assert!(matches!(child.try_wait(), Ok(None)), "{what} the other child lives on");
        std::fs::write(&stop, "").unwrap();
        let status = c.until("the other child stopped", End::TestAction, || child.try_wait().unwrap());
        assert!(status.success());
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
    Fixture.until("the login shell's PATH read", End::TestAction, || data.with_extension("path").exists().then_some(()));
    let env = std::fs::read_to_string(&seen).unwrap();
    assert!(env.lines().any(|l| l.starts_with("PROBE=")), "the probe saw its environment: {env}");
    assert!(!env.lines().any(|l| l.starts_with("WORKRIVER_")), "a WORKRIVER_ variable was handed on: {env}");
    assert_eq!(System.var(pid, "WORKRIVER_AGENT"), Var::Value("a1/1/abc".into()), "the daemon's own still shows it");
    let named = workriver_sidecar::host::lock::Holder::read(&data.join("lock")).unwrap();
    let row = System.row(pid).unwrap().unwrap();
    assert_eq!((named.pid, named.start, named.boot.as_str(), named.generation), (pid, row.start, workriver_sidecar::process::boot().unwrap().as_str(), None));
    std::fs::write(data.with_extension("stop"), "").unwrap();
    let status = Fixture.until("the daemon's end", End::TestAction, || child.try_wait().unwrap());
    assert_eq!(status.code(), Some(0));
}

/// X1: a process that reaps its children by itself cannot hold a child: its spawn refuses.
fn auto_reaping() {
    let dir = tempfile::tempdir().unwrap();
    // SAFETY: one thread runs in this process yet; the action is read, changed and set.
    unsafe {
        let mut a: libc::sigaction = std::mem::zeroed();
        libc::sigaction(libc::SIGCHLD, std::ptr::null(), &mut a);
        a.sa_flags |= libc::SA_NOCLDWAIT;
        libc::sigaction(libc::SIGCHLD, &a, std::ptr::null_mut());
    }
    let data = dir.path().to_path_buf();
    let s = sidecars::Settings { data, port: 0, path: String::new(), tag: "test".into(), command: vec!["/usr/bin/true".into()], bounds: Bounds::default() };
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
        resume: None,
        agent_token: access::Secret::sample(),
        sidecar_token: access::Secret::sample(),
    };
    match rt.spawn(&l) {
        Err(Fail::Failed(why)) => eprintln!("refused: {why}"),
        other => panic!("the spawn was not refused: {other:?}"),
    }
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
    for _ in 0..20 {
        let mut w = Ws::connect(c.port, &token);
        assert!(w.send(hello_of(&x, g, 0)));
        c.until("refusal before the close", End::Input, || w.text("\"refused\""));
        c.until("closed after its refusal", End::Event, || w.closed());
    }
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
    c.up(&x, 1);
    let conn = *c.spy.hellos_of(&x).last().unwrap();
    let held = approvals(&c);
    let new = NewWorker { name: "y".into(), harness: "codex".into(), model: None, dir: Some(c.data.join("work").display().to_string()) };
    std::fs::create_dir_all(c.data.join("work")).unwrap();
    c.parts().agents.start_worker(&c.tl(), &c.names.intent, &new).unwrap();
    let go = c.receive("consumer held at approval", End::TestAction, &held);
    drop(held);
    // More than the connection's share: its reader waits for room.
    for n in 0..(agents::SHARE + 8) {
        assert!(w.send(json!({"jsonrpc": "2.0", "method": "head", "params": {"head": 2 + n}}).to_string()));
    }
    let queue = c.spy.queue.get().unwrap();
    c.until("this connection filled its share", End::TestAction, || {
        assert_eq!(queue.ends_waiting(conn), 0, "connection ended before backpressure");
        (queue.queued_share(conn) == agents::SHARE).then_some(())
    });
    let end = *CASE_END;
    while c.local().publish(conn, FromDaemon::Give { deliveries: Vec::new() }) {
        assert!(Instant::now() < end, "the buffer never filled");
    }
    // The daemon's own end first, while the consumer is still held: the connection takes no
    // more, and its end is in the queue, once.
    c.until("its end in the queue", End::Event, || (queue.ends_waiting(conn) > 0).then_some(()));
    assert!(!c.local().publish(conn, FromDaemon::Give { deliveries: Vec::new() }), "the connection is cut");
    // Then the peer, which sees the end once it uses the connection, as a sidecar does.
    c.until("the connection ends while its reader waits for room", End::Event, || w.closed_when_used());
    assert_eq!(queue.ends_waiting(conn), 1, "its end is in the queue once");
    go.send(()).unwrap();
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

fn connection_ended(c: &Case, x: &AgentId, w: &mut Ws, by: Instant) {
    c.until("the socket closes", End::By(by), || w.closed());
    c.until("its line gone", End::By(by), || (c.local().connections() == 1).then_some(()));
    c.until("its end told: the row lost", End::By(by), || (c.state(x) == AgentState::Lost).then_some(()));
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
    c.up(&x, 1);
    let conn = c.spy.bound(&x).expect("x's connection");
    *guard(&c.spy.panic_frame) = Some(conn);
    // Unwinding aborts the writer immediately. Only read-back takes time.
    let by = Instant::now() + READ_BACK;
    assert!(w.send(json!({"jsonrpc": "2.0", "method": "head", "params": {"head": 2}}).to_string()));
    connection_ended(&c, &x, &mut w, by);
    std::fs::remove_file(&hold).unwrap();
}

/// A sidecar's frame that does not decode is a program error (sidecar.md 3.2): the entry logs
/// one line and closes the connection, and nothing of it, nor of what came after it, is
/// applied: the binding ends as any connection's end does (the row lost), the `stopped` sent
/// behind it is not read, and the position does not move. What the frame held is not logged: a
/// background command's text is an agent's.
fn a_frame_that_does_not_decode_ends_the_connection() {
    let fixture = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../workriver-sidecar/tests/__fixtures__/frames/undecodable/to_daemon_unknown_state.json")).unwrap();
    not_decoded(fixture);
    let held = "a-command-no-log-holds";
    not_decoded(json!({"jsonrpc": "2.0", "method": "head", "params": {"head": 2, "background": {"text": held, "count": held}}}).to_string());
    assert!(!connection_log().contains(held), "{}", connection_log());
}

fn not_decoded(frame: String) {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let mut w = Ws::connect(c.port, &c.sidecar_token(&x));
    w.bind(&x, c.agent(&x).generation);
    c.up(&x, 1);
    let line = "a sidecar's frame does not decode: its connection is closed";
    let logged = connection_log().matches(line).count();
    let by = Instant::now() + sidecars::WRITE_OUT + READ_BACK;
    assert!(w.send(frame));
    assert!(w.send(json!({"jsonrpc": "2.0", "method": "stopped", "params": {"seq": 82, "reason": "after it"}}).to_string()));
    connection_ended(&c, &x, &mut w, by);
    c.holds("the frame after it not read", || c.state(&x) == AgentState::Lost);
    assert_eq!(c.count(&format!("SELECT count(*) FROM agent_position WHERE agent_id = '{x}' AND seq > 1")), 0, "no position moved past the bound one");
    assert_eq!(connection_log().matches(line).count(), logged + 1, "one line: {}", connection_log());
    std::fs::remove_file(&hold).unwrap();
}

/// A first `hello` of another protocol is refused readably whatever the rest of it is
/// (sidecar.md 3.2): its protocol is read before the frame is decoded as this build's. The
/// fixture is a hello of protocol 999 that does not decode here (a state this build has not,
/// `generation` renamed, a pending without its fields). The peer reads one frame, `refused`
/// `protocol`, then the close; no hello reaches the consumer, so nothing is bound or given and
/// the row stays as the observation says. Red: the reader's decode first (a closed connection
/// and no refusal, which a sidecar takes for a lost one and makes again).
fn a_hello_of_another_protocol_is_refused_whatever_its_shape() {
    let fixture = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../workriver-sidecar/tests/__fixtures__/frames/other_protocol/to_daemon_hello.json")).unwrap();
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let before = c.agent(&x);
    let mut w = Ws::connect(c.port, &c.sidecar_token(&x));
    assert!(w.send(fixture.trim().to_owned()));
    let mut read = Vec::new();
    c.until("closed after the protocol refusal", End::Event, || match w.next(Duration::from_millis(20)) {
        Next::Text(t) => {
            read.push(serde_json::from_str::<serde_json::Value>(&t).unwrap());
            None
        }
        Next::Closed => Some(()),
        Next::Nothing => None,
    });
    assert_eq!(read, vec![json!({"jsonrpc": "2.0", "method": "refused", "params": {"reason": "protocol"}})], "one refusal and nothing else");
    assert!(c.spy.hellos_of(&x).is_empty(), "no hello reached the consumer: nothing bound, nothing given");
    let after = c.agent(&x);
    assert_eq!((after.state, after.generation), (before.state, before.generation), "the row is what the observation says");
    std::fs::remove_file(&hold).unwrap();
}

/// Check speed targets separately on a quiet machine. The outcome and the
/// ordering of the events are required on every run.
fn timing() -> bool {
    std::env::args().any(|arg| arg == "--ignored")
}

/// Y3: a peer that reads nothing cannot hold up the end.
fn hang_up_writes_out_within_its_bound() {
    check_hang_up(false);
}

/// Z3: the writer's deadline runs even while authentication reads the store.
fn hang_up_bound_while_a_frame_is_read() {
    check_hang_up(true);
}

fn check_hang_up(reading: bool) {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let x = c.start_x_held();
    let mut w = Ws::connect(c.port, &c.sidecar_token(&x));
    w.bind(&x, 1);
    c.up(&x, 1);
    let conn = *c.spy.hellos_of(&x).last().unwrap();
    // More than the system buffers hold, to a peer that reads nothing.
    let big = "r".repeat(1 << 20);
    for _ in 0..48 {
        assert!(c.local().publish(conn, FromDaemon::Refused { reason: big.clone() }));
    }
    let (go, wait) = hold_until_released();
    if reading {
        let (tx, rx) = std::sync::mpsc::channel();
        guard(&c.spy.hold_frame).replace((conn, Box::new(move || {
            tx.send(()).unwrap();
            wait();
        })));
        assert!(w.send(json!({"jsonrpc": "2.0", "method": "head", "params": {"head": 2}}).to_string()));
        c.receive("this connection entered authentication", End::TestAction, &rx);
    }
    assert_eq!(sidecars::WRITE_OUT, Duration::from_secs(2), "the write-out bound in 3.1");
    let t = Instant::now();
    c.local().hang_up(conn);
    c.until("this connection ended while the peer was not reading", End::By(t + sidecars::WRITE_OUT + READ_BACK), || (c.state(&x) == AgentState::Lost).then_some(()));
    let took = t.elapsed();
    let log = connection_log();
    assert!(log.lines().any(|l| l.contains(&format!("conn={conn:?}")) && l.contains("could not be written out within its bound: cut")), "wrong end for {conn:?}: {log}");
    assert!(took >= sidecars::WRITE_OUT, "writer cut too early: {took:?}");
    if timing() {
        let target = Duration::from_millis(if reading { 2600 } else { 3000 });
        assert!(took < target, "cut after the hang-up: {took:?}");
    }
    if reading {
        go.send(()).expect("authentication was still held when the writer was cut");
    }
    std::fs::remove_file(&hold).unwrap();
}

/// Y4: a kill at the launch deadline that cannot be done now leaves the deadline owed: it
/// comes again after the pause and ends the launch.
fn deadline_kill_not_now() {
    let hold_dir = tempfile::tempdir().unwrap();
    let hold = hold_dir.path().join("hold");
    let again = Duration::from_secs(1);
    let mut c = Case::lead(Opts { hold: Some(hold.clone()), again, ..Opts::default() });
    std::fs::write(&hold, "").unwrap();
    let (go, wait) = hold_until_released();
    *guard(&c.spy.kill_retry) = Some(Box::new(wait));
    let x = c.start_x_held();
    let p = sidecar_of(&c.dir(&x)).unwrap();
    // Until the deadline comes again, the page's row 3: its machine cannot end the sidecar.
    let by = c.advance_launch(&x, 1, Duration::from_secs(2));
    c.until("noted: its machine cannot end it now", End::By(by), || (c.parts().agents.looks.of(&x, 1).cannot_end).then_some(()));
    let refused = guard(&c.spy.kills).iter().find(|k| k.0 == x && k.1 == 1).unwrap().2;
    let retry_by = refused + again + READ_BACK;
    drop(go);
    c.expired_by(&x, 1, retry_by);
    assert_eq!(c.spy.kills_of(&x), 2, "the first kill could not be done; the deadline came again");
    c.until("the sidecar gone", End::By(retry_by), || (!alive(p.0, p.1)).then_some(()));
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
    c.up(&x, 1);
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
    let mut c = Case::new();
    // Keep the stop files in place until we check the identities withheld from cleanup.
    let _dir = c._owner.as_mut().unwrap().dir.take();
    // Only the lost identities below should unwind without the panic hook.
    c._owner.as_mut().unwrap().missing = |why| {
        if std::thread::panicking() { report(why) } else { std::panic::resume_unwind(Box::new(why)) }
    };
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
    Fixture.until(&format!("every fixture ended: {named:?}"), End::TestAction, || {
        named.iter().all(|p| !alive(p.0, p.1)).then_some(())
    });
}

/// Z4: a descriptor held above the limit the daemon has when a worker starts (a supervisor
/// that lowered its limit after it opened one) is not inherited.
fn sentinel_above_the_limit() {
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
}

/// The cases, by name.
/// T7 (sidecar.md 14.1.2; 2.5): TERM to the sidecar of a running agent, no close given. It
/// is a close by hand: the harness, identified before, is gone, and the row is `closed` by
/// workriver (no close of anyone's).
fn t7() {
    let c = Case::new();
    let x = c.x();
    let dir = c.dir(&x);
    let (hp, hs) = c.until("its harness is recorded", End::By(c.launch_deadline(&c.data, &x, 1)), || harness_of(&dir));
    let (sp, ss) = sidecar_of(&dir).unwrap();
    assert!(alive(hp, hs) && alive(sp, ss));
    let by = close_deadline();
    assert!(workriver_sidecar::testing::signal_checked(sp, ss, libc::SIGTERM), "the sidecar went before the signal");
    c.until("the row is closed", End::By(by), || (c.state(&x) == AgentState::Closed).then_some(()));
    c.until("its harness is gone", End::By(by), || (!alive(hp, hs)).then_some(()));
    c.until("its sidecar is gone", End::By(by), || (!alive(sp, ss)).then_some(()));
    let r = c.agent(&x);
    assert_eq!(r.closed_generation, Some(r.generation), "{r:?}");
    let outcome: serde_json::Value = serde_json::from_str(r.close_outcome.as_deref().unwrap()).unwrap();
    assert!(outcome["ended"].as_array().unwrap().iter().any(|p| p["pid"] == hp), "{outcome}");
}

// ---- 14.1.2: the list (6.3) ---------------------------------------------------------------

use workriver::agents::{Entry, Found, ListedAs, Listed, Listing};
use workriver_sidecar::testing::shapes::{Shapes, WAIT as SHAPES_WAIT, left_made};

impl Case {
    /// The shapes `shapes` started by `a`'s harness of generation `g` (the script `spawn`),
    /// under their guard.
    fn spawn_shapes(&self, a: &AgentId, g: u32, shapes: &[&str]) -> Shapes {
        let dir = self.dir(a);
        std::fs::write(dir.join("shapes"), shapes.join("\n")).unwrap();
        let mut s = Shapes::new(&dir.join(format!("spawned-{g}")));
        let m = if a == &self.names.lead { thing(&self.post_as(Who::Human, Recipient::Agent(a.clone()), "spawn")) } else { thing(&self.post(a, "spawn")) };
        self.until("the spawn is taken", End::Input, || (self.dstate(&m).0 != State::Waiting).then_some(()));
        Fixture.until("the list of shapes", End::after(SHAPES_WAIT), || s.try_read());
        // A command's `tool` row is batched: in the file before anything ends the sidecar.
        let commands = shapes.iter().filter(|r| **r == "command").count() as i64;
        if commands > 0 {
            let q = format!("SELECT COUNT(*) FROM event WHERE generation = {g} AND kind = 'tool'");
            self.until("the commands' rows in the file", End::Input, || {
                (workriver::store::rusqlite::Connection::open(dir.join("output.sqlite")).and_then(|f| f.query_row(&q, [], |r| r.get::<_, i64>(0))).is_ok_and(|n| n >= commands)).then_some(())
            });
        }
        s
    }

    /// `a`'s sidecar of generation `g` crashes and its harness goes with it (an agent started
    /// again by itself: its `stopped` may be too short to be seen).
    fn crash_gone(&self, a: &AgentId, g: u32) {
        let dir = self.dir(a);
        let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
        let held = Arc::clone(&guard(&self.spy.table));
        self.local().gate(sidecars::Gates { table: Some(held.clone()), ..self.local().gates() });
        let bounds = self.local().bounds();
        let by = Instant::now() + bounds.harness_term + bounds.look_most + READ_BACK;
        crash(&dir, g);
        self.until("the harness gone with its sidecar", End::By(by), || {
            let gone = !alive(harness.0, harness.1) && !alive(sidecar.0, sidecar.1);
            assert_eq!(held.sends_to(harness.0), Vec::<i32>::new(), "the harness exits on EOF without help from 6.5");
            gone.then_some(())
        });
    }

    /// `a`'s sidecar of generation `g` crashes; its harness goes with it, the row is
    /// `stopped`.
    fn stop_dead(&self, a: &AgentId, g: u32) {
        self.crash_gone(a, g);
        self.until("the row stopped", End::Event, || (self.state(a) == AgentState::Stopped).then_some(()));
        self.given_settled(a);
    }

    /// What `a` was given is settled (no delivery `handed`): a new generation may be claimed
    /// beside the one that ended.
    fn given_settled(&self, a: &AgentId) {
        let in_progress = format!("SELECT COUNT(*) FROM delivery WHERE agent_id = '{}' AND state = 'handed'", a.as_str());
        self.until("what it was given is settled", End::Input, || (self.count(&in_progress) == 0).then_some(()));
    }

    fn list(&self) -> Listing {
        self.parts().agents.processes().unwrap()
    }

    /// The list once it leaves nothing open about `a`: to be read where a process of `a` has
    /// just lost its parent. The system may show such a process for a moment under the parent
    /// that is gone, and the list then says rightly that it does not know whose it is.
    fn list_whole(&self, a: &AgentId) -> Listing {
        let mut said = Vec::new();
        self.until("the list leaves nothing open about the agent", End::TestAction, || {
            let l = self.list();
            let of_none = l.incomplete.iter().filter(|(owner, _)| owner.as_ref() == Some(a)).map(|(_, why)| why);
            let open: Vec<String> = l.incomplete_by_agent.get(a).into_iter().flatten().chain(of_none).cloned().collect();
            if !open.is_empty() && open != said {
                eprintln!("the list of {a} is not whole yet: {open:?}");
                said = open.clone();
            }
            open.is_empty().then_some(l)
        })
    }

    /// The manager.
    fn manager(&self) -> AgentId {
        self.users.as_ref().expect("a case built here").manager.clone()
    }

    /// The user's start of the manager again (the project's start, `start_manager_again`),
    /// its shapes `shapes` started by its harness as it comes up; the generation claimed,
    /// once it is up, and the shapes' guard.
    fn start_manager(&self, shapes: &[&str]) -> (u32, Shapes) {
        let u = self.users.as_ref().expect("a case built here");
        let m = &u.manager;
        let before = self.agent(m).generation;
        let dir = self.dir(m);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("shapes"), shapes.join("\n")).unwrap();
        std::fs::write(dir.join("shapes.now"), "").unwrap();
        workriver::projects::start_manager_again(self.n.b, &u.user, &u.project, |_| Ok(true)).unwrap();
        let g = before + 1;
        let mut s = Shapes::new(&dir.join(format!("spawned-{g}")));
        self.up(m, g);
        if !shapes.is_empty() {
            Fixture.until("the list of shapes", End::after(SHAPES_WAIT), || s.try_read());
        }
        std::fs::remove_file(dir.join("shapes.now")).unwrap();
        (g, s)
    }

    /// The user's close of the manager, as the stand-in records it (the page's close is not
    /// built in this slice): closed by the human, the mark taken up to the present request.
    fn close_manager(&self) {
        let u = self.users.as_ref().expect("a case built here");
        self.n.set_life(&u.manager, "closed", true);
    }
}

/// The entries of `l` for the process `(pid, start)`.
fn entries_of(l: &Listing, (pid, start): (u32, u64)) -> Vec<Listed> {
    l.entries.iter().filter(|e| e.entry.pid == pid && e.entry.start == start).cloned().collect()
}

/// The entries a sweep carries, of what the list showed.
fn plain(l: &[Listed]) -> Vec<Entry> {
    l.iter().map(|e| e.entry.clone()).collect()
}

/// What the fixtures made and is still there, checked after a case.
fn none_left() {
    let left = left_made();
    if !left.is_empty() {
        // What each is, for the failure's message.
        let pids: Vec<&str> = left.iter().filter_map(|l| l.split_whitespace().next()).collect();
        let ps = Command::new("ps").args(["-o", "pid,ppid,command", "-p", &pids.join(",")]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        panic!("{left:?}\n{ps}");
    }
}

/// G1: the list of a running worker's `far` and of `both` in its two forms; `second`, which
/// carries no marker of ours, is never listed; again once the worker is `stopped`.
fn g1() {
    let mut c = Case::lead(Opts::default());
    let lead = c.names.lead.clone();
    std::fs::write(c.data.join("other-agent"), lead.as_str()).unwrap();
    c.start_x();
    let x = c.x();
    let boot = workriver_sidecar::process::boot().unwrap();
    {
        let s = c.spawn_shapes(&x, 1, &["far", "second", "both:agent", "both:tag"]);
        let l = c.list_whole(&x);
        let marker = format!("WORKRIVER_AGENT={}/1/test", x.as_str());
        let far = entries_of(&l, s.of("far"));
        assert_eq!(far.len(), 1, "{l:?}");
        assert_eq!((&far[0].entry.agent, &far[0].entry.found, far[0].listed, far[0].entry.fence, &far[0].entry.boot, far[0].entry.sidecar), (&x, &Found::Marker(marker.clone()), ListedAs::Generation, Some(1), &boot, false));
        // Nothing but our marker lists a process (sidecar.md 6.2).
        assert!(entries_of(&l, s.of("second")).is_empty(), "no marker of ours: not listed: {l:?}");
        // Under that agent, once, by its marker's generation (the worker's): the lead's
        // present one or a generation its row has left.
        let other = entries_of(&l, s.of("both:agent"));
        assert_eq!(other.len(), 1, "once: {l:?}");
        let as_lead = if c.agent(&lead).generation == 1 { ListedAs::Generation } else { ListedAs::Leftover };
        assert_eq!((&other[0].entry.agent, &other[0].entry.found, other[0].listed), (&lead, &Found::Marker(format!("WORKRIVER_AGENT={}/1/test", lead.as_str())), as_lead));
        assert!(entries_of(&l, s.of("both:tag")).is_empty(), "another directory's tag is not listed: {l:?}");
        // Its sidecar, marked as such; one entry of it marked.
        let (sp, st) = sidecar_of(&c.dir(&x)).unwrap();
        let marked: Vec<&Entry> = l.entries.iter().filter(|e| e.entry.agent == x && e.entry.sidecar).map(|e| &e.entry).collect();
        assert_eq!(marked.len(), 1, "{l:?}");
        assert_eq!((marked[0].pid, marked[0].start), (sp, st));
        // Stopped: both are leftovers, with the same fence.
        c.stop_dead(&x, 1);
        let l = c.list();
        let far = entries_of(&l, s.of("far"));
        assert_eq!((far.len(), far[0].listed, far[0].entry.fence), (1, ListedAs::Leftover, Some(1)), "{l:?}");
        assert!(entries_of(&l, s.of("second")).is_empty(), "{l:?}");
        assert!(entries_of(&l, s.of("both:tag")).is_empty(), "{l:?}");
        assert!(!l.entries.iter().any(|e| e.entry.agent == x && e.entry.sidecar), "no sidecar runs: none marked");
    }
    none_left();
}

/// The harness a dead sidecar left is an entry of the list whatever its environment shows,
/// found by `harness.json`, listed as such (sidecar.md 6.3): the lock free, the record naming
/// a live process of the generation `launch.json` names.
fn harness_left() {
    let c = Case::new();
    let x = c.x();
    let _ = c.post(&x, "chatty");
    // Taken, not only handed: as in H1, the harness outlives its input once it said the echo.
    c.until("the chatty turn runs", End::Input, || (c.state(&x) == AgentState::Working).then_some(()));
    let dir = c.dir(&x);
    let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
    eprintln!("the sidecar is process {}, its harness {}", sidecar.0, harness.0);
    crash(&dir, 1);
    c.until("the sidecar gone, the lock free", End::TestAction, || (!alive(sidecar.0, sidecar.1) && workriver_sidecar::host::lock::try_once(&dir).is_ok()).then_some(()));
    assert!(alive(harness.0, harness.1), "the harness outlives its sidecar");
    let l = c.list_whole(&x);
    let e = entries_of(&l, harness);
    assert_eq!(e.len(), 1, "one entry of {harness:?} (its sidecar was {sidecar:?}), whatever its marker shows: {l:?}");
    assert_eq!((&e[0].entry.agent, &e[0].entry.found, e[0].listed, e[0].entry.fence, e[0].entry.sidecar), (&x, &Found::Record, ListedAs::HarnessLeft, Some(1), false));
}

/// Dropping the sender releases the hold, including on a panic. No clock can release it.
fn hold_until_released() -> (std::sync::mpsc::Sender<()>, impl Fn() + Send + Sync) {
    let (release, wait) = std::sync::mpsc::channel();
    let wait = Mutex::new(wait);
    (release, move || { let _ = guard(&wait).recv(); })
}

/// G2: an entry is one fact. A stopped worker with a `far`; the list's read held between its
/// first fences and the table while the worker is resumed; released: the read is made again
/// and gives the entry as a leftover, with the new fence.
fn g2() {
    let c = Case::new();
    let x = c.x();
    {
        let s = c.spawn_shapes(&x, 1, &["far"]);
        c.stop_dead(&x, 1);
        let (go, wait) = hold_until_released();
        let calls = Arc::new(AtomicU64::new(0));
        let n = Arc::clone(&calls);
        let held: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            if n.fetch_add(1, Ordering::SeqCst) == 0 {
                wait();
            }
        });
        // `far` outlives the resume's own sweep (the table refuses it there).
        let table = Arc::new(Held::default());
        guard(&table.refuse).insert(s.pid("far"));
        let table: Arc<dyn workriver_sidecar::process::Table + Send + Sync> = table;
        c.local().gate(sidecars::Gates { written: None, forked: None, listing: Some(held), table: Some(table), ..sidecars::Gates::default() });
        let agents = c.parts().agents;
        let listed = std::thread::scope(|scope| {
            let h = scope.spawn(|| agents.processes().unwrap());
            c.until("the list's read is held", End::TestAction, || (calls.load(Ordering::SeqCst) > 0).then_some(()));
            assert_eq!(c.resume(&x), 2);
            c.up(&x, 2);
            drop(go);
            c.until("the released list read returned", End::Released, || h.is_finished().then_some(()));
            h.join().unwrap()
        });
        assert!(calls.load(Ordering::SeqCst) >= 2, "the read was made again");
        let e = entries_of(&listed, s.of("far"));
        assert_eq!(e.len(), 1, "{listed:?}");
        assert_eq!((&e[0].entry.agent, e[0].listed, e[0].entry.fence), (&x, ListedAs::Leftover, Some(2)), "never the old fence with the new rows: {listed:?}");
    }
    none_left();
}

// ---- commit 7: the hand and the sweep (sidecar.md 6.0, 6.4; 14.1.2 W, V) -----------------

/// The machine's table as a test holds it for the sweeps (14.1.2): sends to some pids refused,
/// the list made unreadable; every send it carried kept.
#[derive(Default)]
struct Held {
    /// U2: let the sidecar exit once its sweep reads it after TERM.
    release_on_read: Mutex<Option<(u32, PathBuf)>>,
    /// A live process omitted from the listing but readable by pid.
    omitted: Mutex<Option<u32>>,
    other_start: Mutex<Option<u32>>,
    markers: Mutex<std::collections::HashMap<u32, String>>,
    /// The listing shows this process under the machine service.
    descendant: Mutex<Option<u32>>,
    /// A signal accepted while the process stays alive.
    survives: Mutex<Option<u32>>,
    /// A marker that disappears between the listing and the send.
    change: Mutex<Option<(u32, bool)>>,
    refuse: Mutex<std::collections::HashSet<u32>>,
    /// Sends to these pids refused once each.
    refuse_once: Mutex<std::collections::HashSet<u32>>,
    unlistable: AtomicBool,
    /// No pid descriptor for these pids (U4: a system that gives none).
    no_descriptor: Mutex<std::collections::HashSet<u32>>,
    /// The boot cannot be read (H2).
    boot_fails: AtomicBool,
    sends: Mutex<Vec<(u32, i32)>>,
    /// Each send, when it was made.
    sent_at: Mutex<Vec<(u32, i32, Instant)>>,
    /// Each send refused.
    refused: Mutex<Vec<(u32, i32)>>,
    /// Each send, by the thread it was made on: each sweep runs on a worker of its own
    /// ([`Taps::thread`] names its action).
    sent_on: Mutex<Vec<(std::thread::ThreadId, u32, i32)>>,
    /// Called before each send the table makes, on the thread that makes it: what a test
    /// checks of the moment of a send, when that send is made (never a window it must catch).
    before: Mutex<Option<Box<dyn Fn(u32, i32) + Send>>>,
}

impl Held {
    fn sends_to(&self, pid: u32) -> Vec<i32> {
        guard(&self.sends).iter().filter(|s| s.0 == pid).map(|s| s.1).collect()
    }

    /// The sends to `pid` that the sweep `action` made, not another sweep running beside it.
    fn sends_of(&self, taps: &Taps, action: &str, pid: u32) -> Vec<i32> {
        guard(&self.sent_on).iter().filter(|s| s.1 == pid && taps.thread(s.0).as_deref() == Some(action)).map(|s| s.2).collect()
    }

    fn sent(&self, pid: u32, sig: i32) {
        if let Some(f) = guard(&self.before).as_ref() {
            f(pid, sig);
        }
        guard(&self.sends).push((pid, sig));
        guard(&self.sent_on).push((std::thread::current().id(), pid, sig));
    }
}

impl workriver_sidecar::process::Table for Held {
    fn boot(&self) -> std::io::Result<String> {
        if self.boot_fails.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("the test's table cannot read the boot"));
        }
        workriver_sidecar::process::System.boot()
    }
    fn list(&self, by: Option<Instant>) -> std::io::Result<Vec<workriver_sidecar::process::Row>> {
        if self.unlistable.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("the test's table cannot be listed"));
        }
        let mut rows = workriver_sidecar::process::System.list(by)?;
        if let Some(pid) = *guard(&self.omitted) {
            rows.retain(|r| r.pid != pid);
        }
        if let Some(pid) = *guard(&self.other_start) {
            rows.iter_mut().find(|r| r.pid == pid).unwrap().start += 1;
        }
        if let Some(pid) = *guard(&self.descendant) {
            rows.iter_mut().find(|r| r.pid == pid).unwrap().parent = std::process::id();
        }
        Ok(rows)
    }
    fn row(&self, pid: u32) -> std::io::Result<Option<workriver_sidecar::process::Row>> {
        let row = workriver_sidecar::process::System.row(pid)?;
        if let Some((_, hold)) = guard(&self.release_on_read).take_if(|(p, _)| {
            *p == pid && guard(&self.sent_on).contains(&(std::thread::current().id(), pid, libc::SIGTERM))
        }) {
            assert!(row.as_ref().is_some_and(|r| !r.exited), "held after unlock: {row:?}");
            std::fs::remove_file(hold)?;
        }
        Ok(row)
    }
    fn env(&self, pid: u32, names: &[&str]) -> workriver_sidecar::process::Env {
        if let Some(marker) = guard(&self.markers).get(&pid) {
            return workriver_sidecar::process::Env::Values(names.iter().map(|&n| (n == workriver_sidecar::launch::MARKER).then(|| marker.clone())).collect());
        }
        if let Some((who, read)) = guard(&self.change).as_mut()
            && *who == pid && std::mem::replace(read, true)
        {
            return workriver_sidecar::process::Env::Values(vec![None]);
        }
        workriver_sidecar::process::System.env(pid, names)
    }
    fn holds(&self, pid: u32, file: workriver_sidecar::process::FileId) -> std::io::Result<workriver_sidecar::process::Holds> {
        workriver_sidecar::process::System.holds(pid, file)
    }
    fn hold(&self, pid: u32) -> Result<workriver_sidecar::process::table::Hold, workriver_sidecar::process::table::NoHold> {
        if guard(&self.no_descriptor).contains(&pid) {
            return Err(workriver_sidecar::process::table::NoHold::NoDescriptor);
        }
        workriver_sidecar::process::System.hold(pid)
    }
    fn signal(&self, hold: &workriver_sidecar::process::table::Hold, sig: i32) -> std::io::Result<bool> {
        if guard(&self.refuse).contains(&hold.pid) || guard(&self.refuse_once).remove(&hold.pid) {
            guard(&self.refused).push((hold.pid, sig));
            return Err(std::io::Error::other("the test's table refuses this send"));
        }
        self.sent(hold.pid, sig);
        guard(&self.sent_at).push((hold.pid, sig, Instant::now()));
        if *guard(&self.survives) == Some(hold.pid) {
            return Ok(true);
        }
        workriver_sidecar::process::System.signal(hold, sig)
    }
    fn signal_child(&self, pid: u32, sig: i32) -> std::io::Result<bool> {
        self.sent(pid, sig);
        workriver_sidecar::process::System.signal_child(pid, sig)
    }
}

/// The runtime's table is `held` and its sweeps are tapped into `taps` (and held by `hold`):
/// [`Case::sweeps`], or before a daemon's consumer starts.
fn gate_sweeps(rt: &Sidecars, held: &Arc<Held>, taps: &Arc<Taps>, hold: impl Fn(&str, &ActionId) + Send + Sync + 'static) {
    let t = Arc::clone(taps);
    let table: Arc<dyn workriver_sidecar::process::Table + Send + Sync> = held.clone();
    rt.gate(sidecars::Gates {
        table: Some(table),
        sweep_at: Some(Arc::new(move |point: &str, action: &ActionId| {
            match point.strip_prefix("swept:") {
                Some(failed) => guard(&t.swept).push((action.0.clone(), failed == "failed", Instant::now())),
                None => guard(&t.at).push((point.to_string(), action.0.clone())),
            }
            // A sweep's worker comes to `lock` before its first send; the point is never
            // reached on the thread that asked for the sweep.
            if point == "lock" {
                guard(&t.threads).insert(std::thread::current().id(), action.0.clone());
            }
            hold(point, action);
        })),
        ..sidecars::Gates::default()
    });
}

fn recorded_time(data: &Path, agent: &AgentId, g: u32) -> (String, u64) {
    launch_time(data, agent, g).expect("recorded launch")
}

fn launch_time(data: &Path, agent: &AgentId, g: u32) -> Option<(String, u64)> {
    let id = ActionId::launch(agent, g);
    let row = machine(data).into_iter().find(|r| r.id == id.0 && r.generation == g)?;
    Some((row.boot.unwrap(), row.deadline.unwrap()))
}

// Translate the recorded boot time even when it is in the past. A late
// first read must not start a fresh read-back allowance.
fn launch_end((boot, at): &(String, u64)) -> Instant {
    assert_eq!(boot, &workriver_sidecar::process::boot().unwrap());
    Instant::now() + Duration::from_nanos(*at) + READ_BACK - Duration::from_nanos(sidecars::clock().unwrap())
}

/// One row of `machine.sqlite`: the action, its generation, kind, state and outcome.
#[derive(Debug, Clone)]
struct Action {
    id: String,
    generation: u32,
    kind: String,
    state: String,
    outcome: Option<serde_json::Value>,
    marked: bool,
    boot: Option<String>,
    deadline: Option<u64>,
}

fn machine(data: &Path) -> Vec<Action> {
    let path = data.join("agents").join("machine.sqlite");
    let c = workriver::store::rusqlite::Connection::open_with_flags(path, workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut q = c.prepare("SELECT a.id, a.generation, a.kind, a.state, a.outcome, b.may_have_run, b.boot, b.deadline FROM action a LEFT JOIN beside b ON b.id = a.id ORDER BY a.rowid").unwrap();
    q.query_map([], |r| {
        Ok(Action {
            id: r.get(0)?,
            generation: r.get(1)?,
            kind: r.get(2)?,
            state: r.get(3)?,
            outcome: r.get::<_, Option<String>>(4)?.map(|o| serde_json::from_str(&o).unwrap()),
            marked: r.get::<_, Option<i64>>(5)?.unwrap_or(0) != 0,
            boot: r.get(6)?,
            deadline: r.get::<_, Option<i64>>(7)?.map(|t| u64::try_from(t).unwrap()),
        })
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// The pids an outcome lists under `key` (`ended`, `alive`, `unverifiable`).
fn pids(outcome: &serde_json::Value, key: &str) -> Vec<u32> {
    outcome[key].as_array().map(|a| a.iter().map(|p| p["pid"].as_u64().unwrap() as u32).collect()).unwrap_or_default()
}

/// What the sweeps told the queue, as the test's tap saw them: the action and `failed`.
#[derive(Default)]
struct Taps {
    swept: Mutex<Vec<(String, bool, Instant)>>,
    at: Mutex<Vec<(String, String)>>,
    /// Each sweep's worker thread, and its action.
    threads: Mutex<std::collections::HashMap<std::thread::ThreadId, String>>,
}

impl Taps {
    fn swept_of(&self, prefix: &str) -> Vec<bool> {
        guard(&self.swept).iter().filter(|s| s.0.starts_with(prefix)).map(|s| s.1).collect()
    }

    fn failed_at(&self, prefix: &str) -> Option<Instant> {
        guard(&self.swept).iter().find(|s| s.0.starts_with(prefix) && s.1).map(|s| s.2)
    }

    /// The action of the sweep whose worker `thread` is.
    fn thread(&self, thread: std::thread::ThreadId) -> Option<String> {
        guard(&self.threads).get(&thread).cloned()
    }

    fn at_of(&self, point: &str, prefix: &str) -> usize {
        guard(&self.at).iter().filter(|a| a.0 == point && a.1.starts_with(prefix)).count()
    }
}

impl Case {
    /// The sweeps' table and points held by the test: `held`'s table, every point and `Swept`
    /// kept in `taps`, and `hold` called at each point (it may wait or panic).
    fn sweeps(&self, held: &Arc<Held>, taps: &Arc<Taps>, hold: impl Fn(&str, &ActionId) + Send + Sync + 'static) {
        *guard(&self.spy.table) = Arc::clone(held);
        gate_sweeps(self.local(), held, taps, hold);
    }

    fn asked_of(&self, prefix: &str) -> usize {
        guard(&self.spy.asked).iter().filter(|a| a.0.0.starts_with(prefix)).count()
    }

    /// The lead's close of `a`'s generation `g`, put in the queue as the route does.
    fn close(&self, a: &AgentId, g: u32) {
        let _ = self.parts().agents.close(&self.tl(), a, g).unwrap();
    }
}

/// W2: a stopped worker's `far`, `second`, `command` and `both` in its two forms; its
/// teamlead's close. `far` is ended by our marker; nothing else is looked for (sidecar.md
/// 6.2; nothing is read of the dead generation's rows, delivery.md row 17): `second` (no
/// marker of ours), the command's processes (found before by the sessions its rows
/// recorded) and both `both` live and got no send; the action is `done` in `machine.sqlite`. Returns the case, the shapes and the action, for W4.
fn w2_world() -> (Case, Shapes, Arc<Held>, Arc<Taps>) {
    let mut c = Case::lead(Opts::default());
    std::fs::write(c.data.join("other-agent"), c.names.lead.as_str()).unwrap();
    c.start_x();
    let x = c.x();
    let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
    c.sweeps(&held, &taps, |_, _| {});
    let s = c.spawn_shapes(&x, 1, &["far", "second", "command", "both:agent", "both:tag"]);
    c.stop_dead(&x, 1);
    let by = marker_deadline(Instant::now());
    c.close(&x, 1);
    c.closed(&x, 1, End::By(by));
    (c, s, held, taps)
}

fn w2() {
    {
        let (c, s, held, _taps) = w2_world();
        assert!(!s.alive("far"), "far ended");
        for role in ["second", "command", "command-quiet", "command-agent", "command-tag", "both:agent", "both:tag"] {
            assert!(s.alive(role), "{role} lives");
            assert!(held.sends_to(s.pid(role)).is_empty(), "{role} got no send");
        }
        let marker: Vec<Action> = machine(&c.data).into_iter().filter(|a| a.kind == "marker").collect();
        assert_eq!(marker.len(), 1, "{marker:?}");
        assert_eq!(marker[0].state, "done");
        let ended = pids(marker[0].outcome.as_ref().unwrap(), "ended");
        assert_eq!(ended, vec![s.pid("far")], "far alone in the outcome: {marker:?}");
    }
    none_left();
}

/// W4: W2's action asked again, a new process of that marker started between: the recorded
/// outcome; no send.
fn w4() {
    {
        let (c, s, held, taps) = w2_world();
        let x = c.x();
        let action = machine(&c.data).into_iter().find(|a| a.kind == "marker").unwrap();
        let recorded = action.outcome.clone().unwrap();
        let sends = guard(&held.sends).len();
        // A new process of that marker: the worker's generation 1, under this directory's tag.
        let mut n = Shapes::new(&c.data.join("again"));
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--shape", "child"])
            .arg(&n.stop)
            .arg(c.data.join("again.0"))
            .env(workriver_sidecar::launch::MARKER, format!("{}/1/test", x.as_str()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        c.until("the new process is up", End::TestAction, || std::fs::read_to_string(c.data.join("again.0")).ok().filter(|t| !t.is_empty()).map(drop));
        let start = workriver_sidecar::process::start(child.id()).unwrap();
        n.procs.insert("child".into(), (child.id(), start));
        let before = taps.swept_of(&action.id).len();
        c.local().sweep(&ActionId(action.id.clone()), &SweepTarget::Marker { agent: x.clone(), generation: 1 });
        c.until("its Swept", End::Recorded, || (taps.swept_of(&action.id).len() > before).then_some(()));
        assert_eq!(taps.swept_of(&action.id).last(), Some(&false));
        assert_eq!(guard(&held.sends).len(), sends, "no send");
        assert!(alive(child.id(), start), "the new process lives");
        let again = machine(&c.data).into_iter().find(|a| a.id == action.id).unwrap();
        assert_eq!(again.outcome.unwrap(), recorded, "the recorded outcome");
        drop(n);
        let status = child.wait().unwrap();
        assert!(status.success(), "shape exited with {status}");
        drop(s);
    }
    none_left();
}

/// W5: three failures, each alone (the worker's thread cannot be started; a panic inside it;
/// a table that cannot be listed): exactly one `Swept`, `failed`; the action's record has no
/// `done`; no row changes; one retry after the pause; never two workers of the action.
fn w5() {
    for failure in ["no_thread", "panic", "unlistable"] {
        let c = Case::new();
        let x = c.x();
        let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
        let (go, wait) = hold_until_released();
        let panicked = Arc::new(AtomicBool::new(false));
        let inside = Arc::new(std::sync::atomic::AtomicI32::new(0));
        let most = Arc::new(std::sync::atomic::AtomicI32::new(0));
        {
            let (p, i, m, f) = (Arc::clone(&panicked), Arc::clone(&inside), Arc::clone(&most), failure);
            let seen = Arc::clone(&taps);
            c.sweeps(&held, &taps, move |point, action| {
                // Leave the first failure visible even if the retry has already arrived.
                if point == "guarded" && action.0.starts_with("close:") && seen.at_of(point, "close:") == 2 {
                    wait();
                }
                if point == "lock" {
                    let now = i.fetch_add(1, Ordering::SeqCst) + 1;
                    m.fetch_max(now, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(100));
                    i.fetch_sub(1, Ordering::SeqCst);
                    if f == "panic" && !p.swap(true, Ordering::SeqCst) {
                        runner::inject("the test's panic inside the sweep");
                    }
                }
            });
        }
        if failure == "no_thread" {
            let mut g = c.local().gates();
            g.no_thread = true;
            c.local().gate(g);
        }
        if failure == "unlistable" {
            held.unlistable.store(true, Ordering::SeqCst);
        }
        c.stop_dead(&x, 1);
        let by = marker_deadline(Instant::now());
        c.close(&x, 1);
        let close = c.thing_of("close", &x);
        let swept = c.until("one Swept, failed", End::By(by), || {
            let answers = taps.swept_of("close:");
            (answers.len() == 1).then_some(answers)
        });
        assert_eq!(swept, vec![true], "{failure}");
        assert_eq!(c.state(&x), AgentState::Stopped, "{failure}: no row changes");
        assert_eq!(c.dstate(&close).0, State::Waiting, "{failure}");
        assert!(machine(&c.data).iter().filter(|a| a.kind == "marker").all(|a| a.state != "done"), "{failure}: {:?}", machine(&c.data));
        let failed = taps.failed_at("close:").unwrap();
        let second = || guard(&c.spy.asked_at).iter().filter(|a| a.0.starts_with("close:")).nth(1).map(|a| a.1);
        let again = c.until("asked once more", End::By(failed + agents::PASS_AGAIN + READ_BACK), second);
        assert!(again.duration_since(failed) >= agents::PASS_AGAIN, "{failure}: after the pause: {:?}", again.duration_since(failed));
        held.unlistable.store(false, Ordering::SeqCst);
        let mut g = c.local().gates();
        g.no_thread = false;
        c.local().gate(g);
        let by = marker_deadline(Instant::now());
        drop(go);
        c.closed(&x, 1, End::By(by));
        assert_eq!(taps.swept_of("close:"), [true, false], "one retry");
        assert!(most.load(Ordering::SeqCst) <= 1, "{failure}: never two workers");
        assert_eq!(c.dstate(&close).0, State::Effect, "{failure}");
    }
    // For `Before` as well: the table unreadable, no spawn; asked again; at the deadline the
    // launch fails.
    let c = Case::new();
    let x = c.x();
    let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
    c.sweeps(&held, &taps, |_, _| {});
    c.stop_dead(&x, 1);
    held.unlistable.store(true, Ordering::SeqCst);
    assert_eq!(c.resume(&x), 2);
    let action = ActionId::launch(&x, 2);
    c.until("Before failed and was tried again", End::By(c.launch_deadline(&c.data, &x, 2)), || {
        c.start_row(&x, 2)?;
        let failed = taps.swept_of(action.as_str());
        assert!(failed.iter().all(|f| *f), "unexpected success: {failed:?}");
        (failed.len() >= 2).then_some(())
    });
    let by = c.advance_launch(&x, 2, Duration::from_secs(4));
    c.expired_by(&x, 2, by);
    // The deadline takes the launch back. A retry that comes to the lock just then is superseded:
    // it reads no table and starts nothing. The tap calls that done too; the record tells it from
    // a sweep that succeeded.
    let failed = taps.swept_of(action.as_str());
    let record = machine(&c.data).into_iter().find(|a| a.id == action.0).unwrap();
    let superseded = record.outcome.as_ref().is_some_and(|o| o["superseded"] == true);
    let (last, before) = failed.split_last().unwrap();
    assert!(before.iter().all(|f| *f) && (*last || superseded), "a success with the table unreadable: {failed:?}, {record:?}");
    assert_eq!(c.spy.spawns_of(&x), 1, "no spawn of generation 2");
}

/// A sweep can see the exit before the parent reaps the process.
fn exited_before_reaping() {
    use workriver_sidecar::process;
    let mut child = Command::new("/bin/cat").stdin(std::process::Stdio::piped()).spawn().unwrap();
    let pid = child.id();
    let start = process::start(pid).unwrap();
    let running = alive(pid, start);
    drop(child.stdin.take());
    let exit = process::wait_exit(pid, || ()).unwrap();
    let after = alive(pid, start);
    let status = child.wait().unwrap();
    assert!(status.success(), "cat exited with {status}");
    assert!(matches!(exit, process::Waited::Held(_)));
    assert!(running);
    assert!(!after, "the child has exited even while its parent has yet to reap it");
}

/// V1: the lead with `far`, `second`, `command` and `both` in its two forms; its sidecar
/// killed. The sweep is asked before generation 2's spawn; `far` is gone when the spawn is
/// made; `second` and `command` (no marker of ours to find them by) and both `both` live and
/// got no send; generation 2 reports generation 1's
/// session.
fn v1() {
    {
        let c = Case::lead(Opts::default());
        let lead = c.names.lead.clone();
        let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
        c.sweeps(&held, &taps, |_, _| {});
        // The lead's generation as it came up (its first claim is known dead at the start).
        let g = c.agent(&lead).generation;
        let s = c.spawn_shapes(&lead, g, &["far", "second", "command", "both:agent", "both:tag"]);
        let session = c.agent(&lead).session.expect("its session");
        let gone = Arc::new(Mutex::new(None));
        {
            let (gone, procs) = (Arc::clone(&gone), s.procs.clone());
            guard(&c.spy.at_spawn).replace(Box::new(move || {
                let role_alive = |r: &str| procs.get(r).is_some_and(|(p, st)| alive(*p, *st));
                *guard(&gone) = Some(["far", "second", "command"].map(|r| (r, role_alive(r))));
            }));
        }
        c.crash_gone(&lead, g);
        c.up(&lead, g + 1);
        assert!(c.asked_of(&format!("launch:{}/{}", lead.as_str(), g + 1)) >= 1, "the sweep before the next generation");
        assert_eq!(machine(&c.data).iter().filter(|a| a.id == format!("launch:{}/{}", lead.as_str(), g + 1)).count(), 1);
        assert_eq!(*guard(&gone), Some([("far", false), ("second", true), ("command", true)]), "far alone gone at the spawn");
        for role in ["second", "command", "both:agent", "both:tag"] {
            assert!(s.alive(role) && held.sends_to(s.pid(role)).is_empty(), "{role}");
        }
        assert_eq!(c.agent(&lead).session.as_deref(), Some(session.as_str()), "generation 2 reports generation 1's session");
        assert_eq!(launch_of(&c.dir(&lead))["resume"], session.as_str());
    }
    none_left();
}

/// V2: as V1, the table refusing every send to `far`: the next generation is spawned all the
/// same. `far` a leftover by the dead generation's exact marker (6.3).
fn v2() {
    let refused = "far";
    {
        {
            let c = Case::lead(Opts::default());
            let lead = c.names.lead.clone();
            let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
            c.sweeps(&held, &taps, |_, _| {});
            let g = c.agent(&lead).generation;
            let s = c.spawn_shapes(&lead, g, &["far", "second"]);
            guard(&held.refuse).insert(s.pid(refused));
            c.crash_gone(&lead, g);
            c.up(&lead, g + 1);
            assert!(s.alive(refused), "{refused}: refused, alive");
            let rec = machine(&c.data).into_iter().find(|a| a.id == format!("launch:{}/{}", lead.as_str(), g + 1)).unwrap();
            let outcome = rec.outcome.unwrap();
            assert!(pids(&outcome, "alive").contains(&s.pid(refused)) || pids(&outcome, "unverifiable").contains(&s.pid(refused)), "{refused}: in the sweep's set, not ended: {outcome}");
            let l = c.list();
            let e = entries_of(&l, s.of(refused));
            assert_eq!((e.len(), e[0].listed, &e[0].entry.found), (1, ListedAs::Leftover, &Found::Marker(format!("WORKRIVER_AGENT={}/{g}/test", lead.as_str()))), "{l:?}");
        }
        none_left();
    }
}

/// V6: 14.1.1's K2 with a `far`: the teamlead's resume waits for the same sweep; `far` is gone
/// at the spawn.
fn v6() {
    {
        let c = Case::new();
        let x = c.x();
        let s = c.spawn_shapes(&x, 1, &["far"]);
        let at_spawn = Arc::new(Mutex::new(None));
        {
            let (a, far) = (Arc::clone(&at_spawn), s.of("far"));
            guard(&c.spy.at_spawn).replace(Box::new(move || {
                guard(&a).get_or_insert(alive(far.0, far.1));
            }));
        }
        c.stop_dead(&x, 1);
        let before = guard(&c.spy.asked).len();
        assert_eq!(c.resume(&x), 2);
        c.up(&x, 2);
        let launch = format!("launch:{}/", x.as_str());
        let befores: Vec<String> = guard(&c.spy.asked)[before..].iter().filter(|a| a.0.0.starts_with(&launch)).map(|a| a.0.0.clone()).collect();
        assert!(!befores.is_empty() && befores.iter().all(|a| *a == format!("{launch}2")), "the same sweep: {befores:?}");
        let records: Vec<_> = machine(&c.data).into_iter().filter(|a| a.id == format!("{launch}2")).collect();
        assert_eq!(records.len(), 1, "one execution's record");
        assert_eq!(records[0].state, "done");
        assert!(pids(records[0].outcome.as_ref().unwrap(), "ended").contains(&s.pid("far")), "{records:?}");
        assert_eq!(*guard(&at_spawn), Some(false), "far gone at the spawn");
        assert_eq!(c.spy.spawns_of(&x), 2);
    }
    none_left();
}

/// V7: the claim keeps its owner. A look handled before the `Swept` that waits to be handled
/// (held as it is made); a look after a `Swept` that failed, before its retry; the consumer
/// begun again while the sweep runs. In each the runtime answers `NotStarted` for the
/// generation, no generation is claimed and the generation is spawned once. And the sweep
/// before the spawn whose record cannot be written (`machine.sqlite` refuses that row): the
/// launch is pending from its ask, so the look says `NotStarted`, never dead, and nothing is
/// claimed; once the record can be written, the generation is spawned once.
fn v7() {
    for case in ["look", "after_failed", "consumer_again"] {
        {
            let c = Case::new();
            let x = c.x();
            let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
            let (go, wait) = hold_until_released();
            let first = Arc::new(AtomicBool::new(true));
            {
                let first = Arc::clone(&first);
                let at = if case == "look" { "swept:done" } else { "lock" };
                c.sweeps(&held, &taps, move |point, action| {
                    if point == at && action.0.starts_with("launch:") {
                        if case == "after_failed" && first.swap(false, Ordering::SeqCst) {
                            runner::inject("the test's panic: this sweep fails once");
                        }
                        // In after_failed, keep the retry from finishing before the look.
                        wait();
                    }
                });
            }
            c.stop_dead(&x, 1);
            assert_eq!(c.resume(&x), 2);
            let launch = format!("launch:{}/2", x.as_str());
            let by = c.launch_deadline(&c.data, &x, 2);
            match case {
                "after_failed" => c.until("the failed Swept", End::By(by), || (taps.swept_of(&launch) == vec![true]).then_some(())),
                "look" => c.until("the Swept made", End::By(by), || (taps.swept_of(&launch) == vec![false]).then_some(())),
                _ => c.until("the sweep held", End::By(by), || (taps.at_of("lock", &launch) >= 1).then_some(())),
            }
            let h = c.node.as_ref().unwrap().handle().clone();
            let looked = c.spy.observed_of(&x, Observed::NotStarted);
            if case == "consumer_again" {
                let by = c.restart_consumer();
                c.until("looked at: not started", End::By(by), || (c.spy.observed_of(&x, Observed::NotStarted) > looked).then_some(()));
            }
            // What a look finds now; then a look handled (a look asks the sweep again: one
            // done is answered from its record, B4).
            assert_eq!(c.local().observe(&x, 2), Observed::NotStarted, "{case}: the runtime's answer");
            h.put(Event::Look { agent: x.clone() });
            c.settle();
            assert!(c.spy.observed.lock().unwrap().iter().all(|o| o.0 != x || o.1 != 2 || o.2 == Observed::NotStarted), "{case}: never another answer");
            assert_eq!(c.agent(&x).generation, 2, "{case}: no generation claimed");
            drop(go);
            c.up(&x, 2);
            c.settle();
            assert_eq!((c.agent(&x).generation, c.spy.spawns_of(&x)), (2, 2), "{case}: generation 2 spawned once");
        }
        none_left();
    }
    {
        let c = Case::with(Opts { again: Duration::from_secs(1), ..Opts::default() });
        let x = c.x();
        let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
        c.sweeps(&held, &taps, |_, _| {});
        c.stop_dead(&x, 1);
        let launch = format!("launch:{}/2", x.as_str());
        let db = workriver::store::rusqlite::Connection::open(c.data.join("agents").join("machine.sqlite")).unwrap();
        db.execute_batch(&format!("CREATE TRIGGER v7_refuse BEFORE INSERT ON action WHEN NEW.id = '{launch}' BEGIN SELECT RAISE(ABORT, 'the test refuses this record'); END;")).unwrap();
        assert_eq!(c.resume(&x), 2);
        // No launch time exists while the trigger refuses the record.
        let failed = c.until("the first failed Swept", End::BeforeLaunch, || taps.failed_at(&launch));
        c.until("asked again after a failed Swept, failed again", End::By(failed + agents::PASS_AGAIN + READ_BACK), || (taps.swept_of(&launch).iter().filter(|f| **f).count() >= 2).then_some(()));
        assert_eq!(c.local().observe(&x, 2), Observed::NotStarted, "unwritten: the runtime's answer");
        c.settle();
        assert!(c.spy.observed.lock().unwrap().iter().all(|o| o.0 != x || o.1 != 2 || o.2 == Observed::NotStarted), "unwritten: never another answer");
        assert_eq!((c.agent(&x).generation, c.state(&x)), (2, AgentState::Starting), "unwritten: nothing claimed, the launch not failed");
        assert!(machine(&c.data).iter().all(|a| a.id != launch), "unwritten: no record");
        db.execute_batch("DROP TRIGGER v7_refuse").unwrap();
        c.up(&x, 2);
        c.settle();
        assert_eq!((c.agent(&x).generation, c.spy.spawns_of(&x)), (2, 2), "unwritten: generation 2 spawned once");
    }
    none_left();
}

/// V10: a sidecar that said `stopped` and has not exited (held by the test before its exit),
/// a `far` of its generation alive; the recovery asked. The sweep is put aside while the lock
/// is held and nothing is spawned; at the sidecar's exit it runs, `far` is gone, then the
/// spawn; its record is not `done` before the exit. Put aside, then: a close of that agent
/// accepted and the user's force-end of the old sidecar carried out (not blocked), after
/// which Before ends far and the second sidecar receives the close in its first give.
/// It starts no harness. In another run the look answers `NotStarted` and the deadline
/// fails it on time.
fn v10() {
    for case in ["exit", "close", "deadline"] {
        {
            let c = Case::new();
            let x = c.x();
            let dir = c.dir(&x);
            let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
            c.sweeps(&held, &taps, |_, _| {});
            let s = c.spawn_shapes(&x, 1, &["far"]);
            let sidecar = sidecar_of(&dir).unwrap();
            std::fs::write(dir.join("hold-exit"), "").unwrap();
            std::fs::write(dir.join("harness-stop"), "").unwrap();
            c.until("the row stopped", End::Event, || (c.state(&x) == AgentState::Stopped).then_some(()));
            // The next harness of this directory is not told to stop.
            std::fs::remove_file(dir.join("harness-stop")).unwrap();
            assert!(alive(sidecar.0, sidecar.1), "the sidecar has not exited");
            assert_eq!(c.resume(&x), 2);
            let launch = format!("launch:{}/2", x.as_str());
            let by = c.launch_deadline(&c.data, &x, 2);
            c.until("put aside for the lock", End::By(by), || (taps.at_of("aside", &launch) >= 1).then_some(()));
            assert_eq!(c.spy.spawns_of(&x), 1);
            assert!(machine(&c.data).iter().any(|a| a.id == launch && a.state != "done"));
            match case {
                "exit" => {
                    std::fs::remove_file(dir.join("hold-exit")).unwrap();
                    c.up(&x, 2);
                    assert!(!s.alive("far"), "far gone");
                    let rec = machine(&c.data).into_iter().find(|a| a.id == launch).unwrap();
                    assert!(pids(rec.outcome.as_ref().unwrap(), "ended").contains(&s.pid("far")), "{rec:?}");
                }
                "close" => {
                    let log = std::fs::read(dir.join("harness.log")).unwrap();
                    c.close(&x, 2);
                    let close: String = c.n.raw().query_row("SELECT thing_id FROM delivery WHERE kind='close' AND agent_id=?1 AND generation=2", [x.as_str()], |r| r.get(0)).unwrap();
                    let close = ThingId::parse(&close).unwrap();
                    assert_eq!(c.dstate(&close).0, State::Waiting);
                    assert!(alive(sidecar.0, sidecar.1));
                    // The user's force-end of the old sidecar: its entry from the list.
                    let l = c.list();
                    let side: Vec<Entry> = l.entries.iter().filter(|e| e.entry.agent == x && e.entry.sidecar).map(|e| e.entry.clone()).collect();
                    assert_eq!(side.len(), 1, "{l:?}");
                    let action = ActionId("order:v10".into());
                    let sweep_by = sidecar_deadline(Instant::now(), c.local().bounds());
                    c.local().sweep(&action, &SweepTarget::Processes(side));
                    // Its whole part: TERM, `young` and a second, KILL, up to 3 s (6.4).
                    c.until("the force-end carried out", End::By(sweep_by), || (!taps.swept_of("order:v10").is_empty()).then_some(()));
                    assert_eq!(taps.swept_of("order:v10"), [false]);
                    assert_eq!(held.sends_of(&taps, "order:v10", sidecar.0), [libc::SIGTERM, libc::SIGKILL]);
                    std::fs::remove_file(dir.join("hold-exit")).ok();
                    c.until("the one put aside ended", End::By(by), || (!taps.swept_of(&launch).is_empty()).then_some(()));
                    c.until("the close accounted", End::By(by), || {
                        assert!(c.agent(&x).start_error.is_none(), "the start failed");
                        (c.state(&x) == AgentState::Closed && c.dstate(&close).0 == State::Effect).then_some(())
                    });
                    let rec = machine(&c.data).into_iter().find(|a| a.id == launch).unwrap();
                    assert!(pids(rec.outcome.as_ref().unwrap(), "ended").contains(&s.pid("far")), "Before ended far");
                    assert!(!s.alive("far"));
                    assert_eq!((c.agent(&x).generation, c.spy.spawns_of(&x)), (2, 2));
                    let conn = *c.spy.hellos_of(&x).last().unwrap();
                    assert_eq!(guard(&c.spy.first_give)[&conn].first(), Some(&c.delivery(&close).action()));
                    assert_eq!(std::fs::read(dir.join("harness.log")).unwrap(), log, "no new harness or prompt");
                    assert_eq!(c.moves(&close).iter().filter(|s| *s == "effect").count(), 1);
                    assert!(c.agent(&x).accounted());
                }
                _ => {
                    assert!(alive(sidecar.0, sidecar.1));
                    let by = c.advance_launch(&x, 2, Duration::from_secs(4));
                    c.expired_by(&x, 2, by);
                    assert!(c.spy.observed_of(&x, Observed::NotStarted) > 0);
                    assert_eq!(c.spy.spawns_of(&x), 1);
                    std::fs::remove_file(dir.join("hold-exit")).unwrap();
                }
            }
            c.until("the old sidecar gone", End::TestAction, || (!alive(sidecar.0, sidecar.1)).then_some(()));
        }
        none_left();
    }
}

/// What a recorded outcome could not read, by name (none written when it read everything).
fn incomplete_of(outcome: &serde_json::Value) -> Vec<String> {
    outcome.get("incomplete").and_then(|i| i.as_array()).map(|a| a.iter().map(|i| i.as_str().unwrap().to_string()).collect()).unwrap_or_default()
}

/// V4: the fence, and the mark, at each point a daemon can stop. The daemon's process killed:
/// while the sweep before generation 2 is held; after generation 2's `launch.json` is renamed
/// and before its record is marked; after the mark and before the fork; and, for a first
/// start, before any `launch.json`. A daemon started. Each time the lock is free, the next
/// generation is claimed, no child of the stopped start exists; generation 2 is not marked in
/// the first two (never ran: complete),
/// and marked with no row in the third (`incomplete`); what generation 1 left is gone before
/// the spawn.
fn v4() {
    for (point, stopped) in [("lock", 2), ("launch_written", 2), ("marked", 2), ("first", 1)] {
        let owner = Owner::new();
        let data = owner.data.clone();
        let port = free_port();
        let mut d = DaemonProcess::spawn(&data, port, &["--world", "", "--hold-at", point]);
        let x = AgentId::parse(&d.ready(&data)[0]).unwrap();
        let xdir = data.join("agents").join(x.as_str());
        let by = d.launch_deadline(&data, &x, stopped);
        d.wait(&data, "the launch held at its point", End::By(by), || data.with_extension("at").exists().then_some(()));
        let mut far = (point != "first").then(|| {
            let mut s = Shapes::new(&xdir.join("spawned-1"));
            Fixture.until("the list of shapes", End::after(SHAPES_WAIT), || s.try_read());
            s
        });
        d.kill();
        {
            let c = Case::after_restart(&data, port, owner, &x, stopped);
            c.until("the lock free", End::Event, || workriver_sidecar::host::lock::try_once(&xdir).is_ok().then_some(()));
            assert!(sidecar_of(&xdir).is_none_or(|(p, s)| !alive(p, s)), "{point}: no child of the stopped start");
            // Found `starting` and not started: known dead, the next generation claimed (12.4).
            let next = stopped + 1;
            c.up(&x, next);
            let rec = machine(&data).into_iter().find(|a| a.id == format!("launch:{}/{stopped}", x.as_str()));
            let marked = rec.as_ref().is_some_and(|r| r.marked);
            assert_eq!(marked, point == "marked", "{point}: the stopped start's mark: {rec:?}");
            let before = machine(&data).into_iter().find(|a| a.id == format!("launch:{}/{next}", x.as_str())).expect("the next sweep");
            let outcome = before.outcome.clone().unwrap();
            // Nothing of what it wrote is read, and nothing is said of it (delivery.md row 17).
            assert!(!incomplete_of(&outcome).iter().any(|i| i.contains(&format!("generation {stopped}"))), "{point}: {outcome}");
            if let Some(s) = &far {
                assert!(!s.alive("far"), "{point}: what generation 1 left is gone");
                assert!(pids(&outcome, "ended").contains(&s.pid("far")) || point != "lock", "{point}: {outcome}");
            }
            far.take();
        }
        none_left();
    }
    // Controls: `launch.json` removed while a marked record of the generation is there: the
    // fence cannot be read, the list gives no entry of that generation as an old one's, and the
    // user's sweep of it, which needs the fence, sends nothing; the marker sweep of that
    // generation needs no fence (its exact marker names it) and ends it. Removed where no
    // record is marked: 0.
    for marked in [true, false] {
        {
            let c = Case::new();
            let x = c.x();
            let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
            c.sweeps(&held, &taps, |_, _| {});
            let s = c.spawn_shapes(&x, 1, &["far"]);
            c.stop_dead(&x, 1);
            if !marked {
                let m = workriver::store::rusqlite::Connection::open(c.data.join("agents").join("machine.sqlite")).unwrap();
                m.execute("DELETE FROM beside WHERE agent = ?1", [x.as_str()]).unwrap();
            }
            std::fs::remove_file(c.dir(&x).join("launch.json")).unwrap();
            let l = c.list();
            let far = entries_of(&l, s.of("far"));
            let action = ActionId(format!("marker:control-{marked}"));
            if marked {
                assert!(far.len() == 1 && far[0].entry.fence.is_none(), "listed with no fence: {l:?}");
                // No entry of that generation treated as an old one's: the user's sweep of it
                // needs the fence, and sends nothing.
                let order = ActionId("order:control".into());
                let sweep_by = marker_deadline(Instant::now());
                c.local().sweep(&order, &SweepTarget::Processes(plain(&far)));
                c.until("the order's Swept", End::By(sweep_by), || (!taps.swept_of(&order.0).is_empty()).then_some(()));
                let rec = machine(&c.data).into_iter().find(|a| a.id == order.0).unwrap();
                let outcome = rec.outcome.unwrap();
                assert!(pids(&outcome, "unverifiable").contains(&s.pid("far")) && outcome.to_string().contains("fence cannot be read"), "{outcome}");
                assert!(guard(&held.sends).is_empty(), "nothing sent");
                assert!(s.alive("far"));
            }
            let sweep_by = marker_deadline(Instant::now());
            c.local().sweep(&action, &SweepTarget::Marker { agent: x.clone(), generation: 1 });
            c.until("its Swept", End::By(sweep_by), || (!taps.swept_of(&action.0).is_empty()).then_some(()));
            assert_eq!(taps.swept_of(&action.0), vec![false], "the marker sweep needs no fence");
            assert!(!s.alive("far"), "ended by its exact marker");
            if !marked {
                assert!(far.iter().all(|e| e.entry.fence == Some(0)), "{l:?}");
                let rec = machine(&c.data).into_iter().find(|a| a.id == action.0).unwrap();
                assert_eq!(rec.state.as_str(), "done", "{rec:?}");
            }
        }
        none_left();
    }
}

/// W6: a worker held between `possibly_issued` and `done`, and the consumer begun again (a
/// panic made by the test): the new consumer asks for the action and no second worker starts;
/// released, one outcome, applied once. Then the same with the worker ended and its `Swept`
/// lost (the test's panic as it goes, before the queue has it): the consumer begun again asks
/// for the action, and the outcome recorded is given by that ask alone and applied.
fn w6() {
    for lost in [false, true] {
        {
            let c = Case::new();
            let x = c.x();
            let s = c.spawn_shapes(&x, 1, &["far"]);
            c.stop_dead(&x, 1);
            let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
            let (go, wait) = hold_until_released();
            let at = c.data.join("w6-at");
            {
                let at = at.clone();
                let point = if lost { "swept:done" } else { "issued" };
                c.sweeps(&held, &taps, move |p, a| {
                    if p == point && a.0.starts_with("close:") && !at.exists() {
                        std::fs::write(&at, "").unwrap();
                        if lost {
                            runner::inject("the test's panic: the first end of the close is lost");
                        }
                        wait();
                    }
                });
            }
            let by = marker_deadline(Instant::now());
            c.close(&x, 1);
            let close = c.thing_of("close", &x);
            c.until("the worker held", End::By(by), || at.exists().then_some(()));
            let by = c.restart_consumer();
            c.until("the action asked again", End::By(by), || (c.asked_of("close:") >= 2).then_some(()));
            let by = if lost {
                End::Recorded // The second ask reads the recorded outcome.
            } else {
                c.settle();
                assert_eq!(c.dstate(&close).0, State::Waiting, "nothing applied while it runs");
                let by = marker_deadline(Instant::now());
                drop(go);
                End::By(by)
            };
            c.closed(&x, 1, by);
            c.settle();
            assert_eq!(taps.at_of("lock", "close:"), 1, "lost {lost}: never a second worker");
            // Lost: the first end went no further than the test's panic; the one applied is the
            // second ask's.
            assert_eq!(taps.swept_of("close:"), if lost { vec![false, false] } else { vec![false] }, "lost {lost}: the ends sent");
            assert_eq!(c.dstate(&close).0, State::Effect);
            let rec: Vec<Action> = machine(&c.data).into_iter().filter(|a| a.kind == "marker").collect();
            assert_eq!(rec.len(), 1);
            let outcome = c.agent(&x).close_outcome.unwrap();
            assert!(outcome.contains(&format!("\"pid\":{}", s.pid("far"))), "lost {lost}: the outcome applied: {outcome}");
            assert_eq!(held.sends_to(s.pid("far")).iter().filter(|s| **s == libc::SIGTERM).count(), 1, "one TERM");
        }
        none_left();
    }
}


/// An entry as one line (a daemon of its own hands the test the entries its list gave).
fn entry_line(e: &Entry) -> String {
    let found = match &e.found {
        Found::Marker(m) => format!("marker:{m}"),
        Found::Record => "record".into(),
    };
    let fence = e.fence.map_or("-".to_string(), |f| f.to_string());
    format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", e.agent.as_str(), e.pid, e.start, e.boot, e.sidecar, fence, e.command, found)
}

fn entry_from(line: &str) -> Entry {
    let f: Vec<&str> = line.splitn(8, '\t').collect();
    let found = match f[7].strip_prefix("marker:") {
        Some(m) => Found::Marker(m.to_string()),
        None => Found::Record,
    };
    Entry {
        agent: AgentId::parse(f[0]).unwrap(),
        pid: f[1].parse().unwrap(),
        start: f[2].parse().unwrap(),
        boot: f[3].to_string(),
        sidecar: f[4] == "true",
        fence: (f[5] != "-").then(|| f[5].parse().unwrap()),
        command: f[6].to_string(),
        found,
    }
}

/// A daemon of its own whose worker runs with `shapes`, killed: the worker, its directory and
/// the shapes (the test's guard of them).
fn world_left(data: &Path, port: u16, shapes: &str) -> (AgentId, PathBuf, Shapes) {
    let mut d = DaemonProcess::spawn(data, port, &["--world", "", "--shapes", shapes]);
    let x = AgentId::parse(&d.ready(data)[0]).unwrap();
    let xdir = data.join("agents").join(x.as_str());
    let mut s = Shapes::new(&xdir.join("spawned-1"));
    Fixture.until("the list of shapes", End::after(SHAPES_WAIT), || s.try_read());
    d.kill();
    (x, xdir, s)
}

/// The lock's file of `dir` rewritten in place to name `who` (a test's damage, U1).
fn name_in_lock(dir: &Path, (pid, start): (u32, u64)) {
    let h = workriver_sidecar::host::lock::Holder { pid, start, boot: workriver_sidecar::process::boot().unwrap(), generation: Some(1) };
    std::fs::write(dir.join("lock"), serde_json::to_vec(&h).unwrap()).unwrap();
}

/// U1: a worker's sidecar stopped past the silence bound (its loop frozen), the daemon
/// restarted (no child handle), the harness and a `far` showing the sidecar's marker; a close
/// accepted; the list read; the user's sweep of it. Before the sweep nothing is sent. The
/// sweep: TERM to the entry marked as the sidecar, then KILL; only with the lock are the other
/// entries checked and ended. After: `Dead`, the close carried out once, the row `closed`; a
/// whole pass of recovery claims no generation. Controls, each made after the list was read:
/// the sidecar's entry left out of the order; the lock's file rewritten to name a process that
/// is gone; rewritten to name the `far`. And one made before: the lock's file names the `far`.
/// Each: "sidecar not identified", no send to anything, every entry `unverifiable` and still
/// listed; in the last the list marks no entry as the sidecar. **A process the harness starts
/// after the list was read** (the `spawner`'s, at the TERM of step 4) gets nothing under the
/// sweep and is not in its receipt; the one with the marker is ended by the close's own sweep.
fn u1() {
    for case in ["sweep", "left_out", "gone", "far_after", "far_before"] {
        {
            let owner = Owner::new();
            let data = owner.data.clone();
            let port = free_port();
            let (x, xdir, s) = world_left(&data, port, "far,spawner");
            let sidecar = sidecar_of(&xdir).unwrap();
            let harness = harness_of(&xdir).unwrap();
            freeze(&xdir, 1);
            let c = Case::again(&data, port, Some(owner), &Opts::default(), false);
            let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
            c.sweeps(&held, &taps, |_, _| {});
            c.until("the row lost", End::Event, || (c.state(&x) == AgentState::Lost).then_some(()));
            c.close(&x, 1);
            if case == "far_before" {
                name_in_lock(&xdir, s.of("far"));
            }
            let l = c.list();
            let mut mine: Vec<Entry> = l.entries.iter().filter(|e| e.entry.agent == x).map(|e| e.entry.clone()).collect();
            assert!(mine.iter().any(|e| (e.pid, e.start) == harness) && mine.iter().any(|e| (e.pid, e.start) == s.of("far")), "{l:?}");
            match case {
                "far_before" => assert!(!mine.iter().any(|e| e.sidecar), "no entry marked as the sidecar: {l:?}"),
                _ => assert!(mine.iter().any(|e| e.sidecar && (e.pid, e.start) == sidecar), "{l:?}"),
            }
            match case {
                "left_out" => mine.retain(|e| !e.sidecar),
                "gone" => name_in_lock(&xdir, (u32::MAX - 7, 1)),
                "far_after" => name_in_lock(&xdir, s.of("far")),
                _ => {}
            }
            assert!(guard(&held.sends).is_empty(), "{case}: nothing sent before the sweep");
            let action = ActionId(format!("order:u1-{case}"));
            let asked = Instant::now();
            let sweep_by = if case == "sweep" { carry_deadline(asked, c.local().bounds()) } else { marker_deadline(asked) };
            c.local().sweep(&action, &SweepTarget::Processes(mine.clone()));
            c.until("the sweep's Swept", End::By(sweep_by), || (!taps.swept_of(&action.0).is_empty()).then_some(()));
            let by = marker_deadline(Instant::now());
            let rec = machine(&c.data).into_iter().find(|a| a.id == action.0).unwrap();
            let outcome = rec.outcome.clone().unwrap();
            if case == "sweep" {
                assert_eq!(held.sends_of(&taps, &action.0, sidecar.0), vec![libc::SIGTERM, libc::SIGKILL], "TERM, then KILL, to the sidecar, by this sweep");
                // This checks signal order. The spawner needs time after TERM, so reading
                // its file without waiting after Swept is what checks the TERM interval.
                assert_eq!(held.sends_of(&taps, &action.0, s.pid("far")), [libc::SIGTERM], "far exits on TERM before the carry sends KILL");
                let late = late_of(&xdir, 1).expect("the spawner wrote both children before the sweep ended");
                // The close's own sweep (below) may already have ended `late-marked`, on a
                // worker of its own: only this sweep's sends are its.
                for p in late.values() {
                    assert!(held.sends_of(&taps, &action.0, p.0).is_empty(), "{p:?}: nothing under the sweep: {:?}", guard(&held.sends));
                    assert!(!outcome.to_string().contains(&format!("\"pid\":{}", p.0)), "{p:?}: not in the receipt: {outcome}");
                }
                let first_other = guard(&held.sends).iter().position(|s| s.0 != sidecar.0);
                let kill = guard(&held.sends).iter().position(|s| *s == (sidecar.0, libc::SIGKILL));
                assert!(first_other.is_none_or(|o| kill.is_some_and(|k| o > k)), "the others only with the lock: {:?}", guard(&held.sends));
                for p in [harness, s.of("far")] {
                    assert!(!alive(p.0, p.1));
                }
                c.closed(&x, 1, End::By(by));
                let marked = late["late-marked"];
                c.until("the late one with the marker ended", End::By(by), || (!alive(marked.0, marked.1)).then_some(()));
                let close = c.agent(&x).close_outcome.unwrap();
                assert!(close.contains(&format!("\"pid\":{}", marked.0)), "the close's own sweep ended it: {close}");
                c.settle();
                assert_eq!(c.agent(&x).generation, 1, "no generation claimed");
                assert_eq!(c.spy.spawns_of(&x), 0);
            } else {
                assert!(guard(&held.sends).is_empty(), "{case}: no send to anything: {:?}", guard(&held.sends));
                let unverifiable = pids(&outcome, "unverifiable");
                for e in &mine {
                    assert!(unverifiable.contains(&e.pid), "{case}: {} unverifiable: {outcome}", e.pid);
                }
                assert!(outcome.to_string().contains("not identified"), "{case}: {outcome}");
                let again = c.list();
                for e in &mine {
                    assert!(!entries_of(&again, (e.pid, e.start)).is_empty(), "{case}: still listed");
                }
                thaw(&xdir, 1);
            }
            drop(s);
        }
        none_left();
    }
}

/// U2: a sidecar that cannot connect (the daemon started again on another port); a close
/// accepted; the user's sweep of its entries. The daemon's sends: one TERM, to the sidecar.
/// The sidecar's: its harness (and what is its). Hold the sidecar after it drops the lock
/// until the sweep sees it still running. Step 4 finds every entry gone.
/// The `closed` row the dead sidecar wrote is not read (delivery.md row 17). **A process the
/// harness starts after the list was read** (the `spawner`'s, at the sidecar's TERM) is ended
/// by the sidecar, or, when it came too late for the sidecar's last look, by the agent's close,
/// which looks for the marker once it has the lock; it is not in this sweep's receipt.
fn u2() {
    sweep_after_unlock(true);
}

/// The sidecar remains running after unlocking until the sweep ends it.
fn sidecar_held_after_unlock() {
    sweep_after_unlock(false);
}

/// The machine takes the lock while the sidecar is still running, but it can no longer
/// read the fence. The sidecar and the other entries get the same refusal.
fn sidecar_unreadable_fence_after_unlock() {
    {
        let owner = Owner::new();
        let data = owner.data.clone();
        let (x, dir, shapes) = world_left(&data, free_port(), "far");
        let sidecar = sidecar_of(&dir).unwrap();
        let peer = shapes.pid("far");
        let c = Case::again(&data, free_port(), Some(owner), &Opts::default(), false);
        let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
        let action = ActionId("order:unreadable-fence".into());
        let launch = dir.join("launch.json");
        let permissions = std::fs::metadata(&launch).unwrap().permissions();
        let (target, file) = (action.clone(), launch.clone());
        c.sweeps(&held, &taps, move |point, asked| {
            if point == "issued" && asked == &target {
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
            }
        });
        c.close(&x, 1);
        let entries = c.list().entries.into_iter().map(|e| e.entry).filter(|e| e.agent == x).collect();
        let hold = dir.join("hold-after-unlock");
        std::fs::write(&hold, "").unwrap();
        let by = carry_deadline(Instant::now(), c.local().bounds());
        c.local().sweep(&action, &SweepTarget::Processes(entries));
        c.until("the sweep's receipt", End::By(by), || (!taps.swept_of(&action.0).is_empty()).then_some(()));
        let running = alive(sidecar.0, sidecar.1);
        let sends = held.sends_of(&taps, &action.0, sidecar.0);
        std::fs::remove_file(hold).unwrap();
        c.until("the released sidecar exited", End::Released, || (!alive(sidecar.0, sidecar.1)).then_some(()));
        std::fs::set_permissions(launch, permissions).unwrap();
        let outcome = machine(&data).into_iter().find(|a| a.id == action.0).unwrap().outcome.unwrap();
        let refused = outcome["unverifiable"].as_array().unwrap();
        let why = |pid: u32| refused.iter().find(|p| p["pid"] == pid).and_then(|p| p["why"].as_str());
        let peer_reason = why(peer).expect("the listed peer's refusal");
        assert!(peer_reason.contains("the fence cannot be read"), "{outcome}");
        assert_eq!(sends, vec![libc::SIGTERM], "{outcome}");
        assert!(running, "the sidecar must live until released: {outcome}");
        assert_eq!(why(sidecar.0), Some(peer_reason), "{outcome}");
    }
    none_left();
}

fn sweep_after_unlock(release_on_read: bool) {
    {
        let owner = Owner::new();
        let data = owner.data.clone();
        let (x, xdir, s) = world_left(&data, free_port(), "far,spawner");
        let sidecar = sidecar_of(&xdir).unwrap();
        let c = Case::again(&data, free_port(), Some(owner), &Opts::default(), false);
        let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
        c.sweeps(&held, &taps, |_, _| {});
        c.close(&x, 1);
        let l = c.list();
        let mine: Vec<Entry> = l.entries.iter().filter(|e| e.entry.agent == x).map(|e| e.entry.clone()).collect();
        let action = ActionId("order:u2".into());
        let hold = xdir.join("hold-after-unlock");
        std::fs::write(&hold, "").unwrap();
        if release_on_read {
            *guard(&held.release_on_read) = Some((sidecar.0, hold));
        }
        let sweep_by = carry_deadline(Instant::now(), c.local().bounds());
        c.local().sweep(&action, &SweepTarget::Processes(mine.clone()));
        c.until("the sweep's Swept", End::By(sweep_by), || (!taps.swept_of(&action.0).is_empty()).then_some(()));
        let by = marker_deadline(Instant::now());
        let late = late_of(&xdir, 1).expect("the spawner wrote both children before the sweep ended");
        assert!(file_rows(&xdir).iter().any(|r| r.kind == "closed"), "the sidecar's closed row");
        let rec = machine(&c.data).into_iter().find(|a| a.id == action.0).unwrap();
        let outcome = rec.outcome.unwrap();
        let running = alive(sidecar.0, sidecar.1);
        let mut expected = vec![(sidecar.0, libc::SIGTERM)];
        if !release_on_read {
            expected.push((sidecar.0, libc::SIGKILL));
        }
        // By the action that made it: the agent's own close, a sweep beside this one, may come first.
        let sends: Vec<_> = guard(&held.sent_on).iter().map(|&(on, pid, sig)| (taps.thread(on).unwrap_or_default(), pid, sig)).collect();
        let (this, others): (Vec<_>, Vec<_>) = sends.into_iter().partition(|s| s.0 == action.0);
        assert_eq!(this.iter().map(|s| (s.1, s.2)).collect::<Vec<_>>(), expected, "receipt: {outcome}, sidecar still running: {running}");
        assert!(others.iter().all(|s| s.0.starts_with("close:") && s.1 == late["late-marked"].0), "sent beside the sweep: {others:?}, {late:?}");
        assert!(!running, "receipt: {outcome}, sidecar still running: {running}");
        assert!(pids(&outcome, "unverifiable").is_empty() && pids(&outcome, "alive").is_empty(), "every entry gone: {outcome}");
        assert!(guard(&held.release_on_read).is_none());
        let ended = pids(&outcome, "ended");
        assert!(mine.iter().all(|e| ended.contains(&e.pid)), "{outcome}");
        assert!(!s.alive("far"));
        c.closed(&x, 1, End::By(by));
        let marked = late["late-marked"];
        assert!(!alive(marked.0, marked.1), "ended by the sidecar or the close");
        assert!(!outcome.to_string().contains(&format!("\"pid\":{}", marked.0)), "not in the receipt: {outcome}");
        drop(s);
    }
    none_left();
}

/// A process of the test's own with `marker` (`name=value`) in its environment, made by the
/// shape `outside` (under nothing the daemon runs) and ended by its guard's stop channel: the
/// guard, the process's identity.
fn marked_process(dir: &Path, name: &str, marker: (&str, &str)) -> (Shapes, (u32, u64)) {
    let mut n = Shapes::new(&dir.join(name));
    let out = dir.join(format!("{name}.0"));
    // Made by a shape that exits at once: the process stands under nothing the test (here the
    // daemon) runs, as a process the user started does (6.0, A2).
    let mut maker = Command::new(std::env::current_exe().unwrap())
        .args(["--shape", "outside"])
        .arg(&n.stop)
        .arg(&out)
        .env(marker.0, marker.1)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let status = Fixture.until(&format!("the maker of {name} exited"), End::TestAction, || maker.try_wait().unwrap());
    assert!(status.success(), "the maker of {name}");
    let line = std::fs::read_to_string(&out).unwrap();
    let f: Vec<&str> = line.trim().split(' ').collect();
    assert_eq!(f.first(), Some(&"outside"), "{line}");
    let id: (u32, u64) = (f[1].parse().unwrap(), f[2].parse().unwrap());
    n.procs.insert("child".into(), id);
    (n, id)
}

/// The processes the shape `spawner` started at its first TERM, by role (`late-marked`,
/// `late-bare`), once it named them.
fn late_of(dir: &Path, g: u32) -> Option<std::collections::BTreeMap<String, (u32, u64)>> {
    let prefix = format!("spawned-{g}.");
    let file = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".late")))?;
    let text = std::fs::read_to_string(file).ok()?;
    let mut out = std::collections::BTreeMap::new();
    for l in text.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        out.insert(w[0].to_string(), (w[1].parse().ok()?, w[2].parse().ok()?));
    }
    (out.len() == 2).then_some(out)
}

/// W7: the daemon's process killed after the first TERM of a sweep and before `done`; a
/// process that ignores TERM in the set (`spawner`); a new process of that marker started
/// before the daemon comes back. **An action is never carried on** (B4): its id is answered
/// with the outcome written beside its mark, and nothing is sent under it after the restart.
/// (a) A close's marker sweep: the row closes, nothing at all is sent, the survivor is
/// `unverifiable`, "interrupted", and stays, beside the newcomer and the child the survivor
/// started with the marker, in the next list; the one with no marker is not found. (b) The
/// sweep before generation 2: the next generation is claimed, and its sweep, reading the
/// machine afresh, ends the survivor (TERM, KILL) and the newcomer; the one with no marker is
/// not found.
fn w7() {
    for script in ["w7", "w7-before"] {
        {
            let owner = Owner::new();
            let data = owner.data.clone();
            let port = free_port();
            let mut d = DaemonProcess::spawn(&data, port, &["--world", "", "--script", script]);
            let ready = d.ready(&data);
            let x = AgentId::parse(&ready[0]).unwrap();
            let xdir = data.join("agents").join(x.as_str());
            let mut s = Shapes::new(&xdir.join("spawned-1"));
            Fixture.until("the list of shapes", End::after(SHAPES_WAIT), || s.try_read());
            let instant = |stamp: &str| {
                let now = Instant::now();
                now - Duration::from_nanos(sidecars::clock().unwrap() - stamp.parse::<u64>().unwrap())
            };
            let by = if script == "w7" { marker_deadline(instant(&ready[1])) } else { d.launch_deadline(&data, &x, 2) };
            let at = data.with_extension("at");
            let held = d.wait(&data, "held after the first TERM", End::By(by), || {
                at.try_exists().unwrap().then(|| instant(&std::fs::read_to_string(&at).unwrap()))
            });
            let by = held + sidecars::AFTER_TERM + READ_BACK;
            let late = d.wait(&data, "what the survivor started at the TERM", End::By(by), || late_of(&xdir, 1));
            d.kill();
            let (n, newcomer) = marked_process(&data, "newcomer", (workriver_sidecar::launch::MARKER, &format!("{}/1/test", x.as_str())));
            // The counting table in place before the consumer starts (as U4): no early send is
            // missed.
            let up = open(&data, port, &Opts::default()).unwrap_or_else(|e| panic!("{e:#}"));
            let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
            gate_sweeps(up.rt.as_ref().unwrap(), &held, &taps, |_, _| {});
            if script == "w7-before" { up.previous(&x, 2); }
            let mut c = Case::from_up(up, &data, port);
            c._owner = Some(owner);
            let spawner = s.pid("spawner");
            if script == "w7" {
                c.closed(&x, 1, End::Recorded); // Recovery reads the interrupted outcome.
                assert!(guard(&held.sends).is_empty(), "nothing sent after the restart: {:?}", guard(&held.sends));
                assert!(s.alive("spawner"), "the survivor stays until the user ends it");
                let l = c.list();
                for p in [s.of("spawner"), newcomer, late["late-marked"]] {
                    let e = entries_of(&l, p);
                    assert_eq!((e.len(), e[0].listed), (1, ListedAs::Leftover), "{p:?}: {l:?}");
                }
                assert!(entries_of(&l, late["late-bare"]).is_empty(), "no marker: not found: {l:?}");
            } else {
                c.up(&x, 3);
                assert_eq!(held.sends_to(spawner), vec![libc::SIGTERM, libc::SIGKILL], "the survivor: ended by the next sweep");
                assert!(!s.alive("spawner") && !alive(newcomer.0, newcomer.1), "the newcomer read afresh, ended");
                assert!(held.sends_to(late["late-bare"].0).is_empty() && alive(late["late-bare"].0, late["late-bare"].1), "no marker: not found");
                let next = machine(&c.data).into_iter().find(|a| a.id == format!("launch:{}/3", x.as_str())).unwrap();
                assert!(pids(next.outcome.as_ref().unwrap(), "ended").contains(&spawner), "{next:?}");
            }
            // The cut action: a close's one record, done; the launch of generation 2, never
            // asked again once the next is claimed. Either way its outcome is the mark's.
            let cut: Vec<Action> = machine(&c.data).into_iter().filter(|a| if script == "w7" { a.kind == "marker" } else { a.id == format!("launch:{}/2", x.as_str()) }).collect();
            assert_eq!(cut.len(), 1, "{cut:?}");
            if script == "w7" {
                assert_eq!(cut[0].state, "done", "{cut:?}");
            }
            let outcome = cut[0].outcome.clone().unwrap();
            let why = outcome["unverifiable"].as_array().unwrap().iter().find(|p| p["pid"] == spawner).cloned();
            assert!(why.is_some_and(|p| p["why"].as_str().unwrap().contains("interrupted")), "the outcome beside the mark: {outcome}");
            assert!(incomplete_of(&outcome).iter().any(|i| i.contains("interrupted")), "{outcome}");
            // Their stop channels are in the data directory, which the case's owner removes.
            drop((n, s));
        }
        none_left();
    }
}

/// Whether a sweep's target names `agent`: its own (a marker sweep, the sweep before a
/// spawn), or an entry of it (the user's).
fn names(t: &SweepTarget, agent: &AgentId) -> bool {
    match t {
        SweepTarget::Marker { agent: a, .. } | SweepTarget::Before { agent: a, .. } => a == agent,
        SweepTarget::Processes(entries) => entries.iter().any(|e| &e.agent == agent),
    }
}

/// V3: generation 2 of V1 (here the lead's next generation) starts a `second` and a `far`; the
/// daemon is restarted; then the user's sweep of a leftover the dead generation left, by its
/// exact marker. No automatic sweep is asked for the agent after the restart; the user's sweep
/// is carried out and sends to that one leftover and to nothing of the live generation.
fn v3() {
    {
        let owner = Owner::new();
        let data = owner.data.clone();
        let port = free_port();
        let mut d = DaemonProcess::spawn(&data, port, &["--world", "", "--script", "v3"]);
        let r = d.ready(&data);
        let (lead, g) = (AgentId::parse(&r[0]).unwrap(), r[1].parse::<u32>().unwrap());
        let ldir = data.join("agents").join(lead.as_str());
        let mut old = Shapes::new(&ldir.join(format!("spawned-{g}")));
        Fixture.until("the list of shapes", End::after(SHAPES_WAIT), || old.try_read());
        let mut new = Shapes::new(&ldir.join(format!("spawned-{}", g + 1)));
        Fixture.until("the list of shapes", End::after(SHAPES_WAIT), || new.try_read());
        d.kill();
        let c = Case::again(&data, port, Some(owner), &Opts::default(), false);
        let by = reconnect_deadline();
        let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
        c.sweeps(&held, &taps, |_, _| {});
        c.until("the lead bound again", End::By(by), || (c.local().connections() >= 1 && c.spy.bound(&lead).is_some() && c.state(&lead).running()).then_some(()));
        c.holds("no sweep asked for the agent", || guard(&c.spy.asked).iter().all(|(_, t)| !names(t, &lead)));
        let l = c.list();
        let far = entries_of(&l, old.of("far"));
        assert_eq!((far.len(), far[0].listed), (1, ListedAs::Leftover), "{l:?}");
        let order = ActionId("order:v3".into());
        let sweep_by = marker_deadline(Instant::now());
        c.local().sweep(&order, &SweepTarget::Processes(plain(&far)));
        c.until("its Swept", End::By(sweep_by), || (!taps.swept_of(&order.0).is_empty()).then_some(()));
        assert!(!old.alive("far"), "the leftover ended");
        assert!(guard(&held.sends).iter().all(|s| s.0 == old.pid("far")), "to nothing else: {:?}", guard(&held.sends));
        assert!(new.alive("second") && new.alive("far"), "the live generation's live");
        // Their stop channels are in the data directory, which the case's owner removes.
        drop((old, new));
    }
    none_left();
}

/// U3: an entry's path at the act: by how it was found and what the machine shows when the
/// sweep runs, never by how it was listed. (c) a `far` listed as the live generation's, beside
/// a close accepted: the order of the agent's entries ends it. (d) an entry found by
/// generation 1's exact marker, listed while `launch.json` named 2, swept after generation 3
/// started: ended, the receipt `ended`. (e) an entry found by generation 1's exact marker,
/// listed while generation 1 ran, swept while generation 2 is up and holds the lock: the
/// marker read again, ended without the lock. (f) the same, swept once generation 2 has
/// stopped: ended. (g) a `far` listed as the live generation's, swept alone (the order names
/// no sidecar) while that generation runs: the lock is tried once, never waited for: at once,
/// nothing sent, "its sidecar holds the agent", the process alive. An entry superseded (found
/// by no exact marker, listed under another fence) is the unit test
/// `an_entry_found_by_its_record_under_another_fence_is_superseded`.
fn u3() {
    for case in ["c", "d", "e", "f", "g"] {
        {
            let c = Case::new();
            let x = c.x();
            let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
            c.sweeps(&held, &taps, |_, _| {});
            let order = ActionId(format!("order:u3{case}"));
            match case {
                "c" => {
                    let s = c.spawn_shapes(&x, 1, &["far"]);
                    let l = c.list_whole(&x);
                    let mine: Vec<Entry> = l.entries.iter().filter(|e| e.entry.agent == x).map(|e| e.entry.clone()).collect();
                    let e = entries_of(&l, s.of("far"));
                    assert_eq!((e.len(), e[0].listed, e[0].entry.fence), (1, ListedAs::Generation, Some(1)), "{l:?}");
                    let by = close_deadline();
                    c.close(&x, 1);
                    let sweep_by = carry_deadline(Instant::now(), c.local().bounds());
                    c.local().sweep(&order, &SweepTarget::Processes(mine));
                    c.closed(&x, 1, End::By(by));
                    c.until("its Swept", End::By(sweep_by), || (!taps.swept_of(&order.0).is_empty()).then_some(()));
                    c.until("ended", End::By(sweep_by), || (!s.alive("far")).then_some(()));
                    let rec = machine(&c.data).into_iter().find(|a| a.id == order.0).unwrap();
                    let outcome = rec.outcome.unwrap();
                    assert!(outcome["superseded"] == false && !outcome["unverifiable"].to_string().contains("superseded"), "{outcome}");
                }
                "g" => {
                    let s = c.spawn_shapes(&x, 1, &["far"]);
                    let l = c.list_whole(&x);
                    let e = entries_of(&l, s.of("far"));
                    assert_eq!((e.len(), e[0].listed, e[0].entry.fence, e[0].entry.sidecar), (1, ListedAs::Generation, Some(1), false), "{l:?}");
                    let sends = guard(&held.sends).len();
                    let sweep_by = marker_deadline(Instant::now());
                    c.local().sweep(&order, &SweepTarget::Processes(plain(&e)));
                    c.until("its Swept, at once, generation 1 up", End::By(sweep_by), || (!taps.swept_of(&order.0).is_empty()).then_some(()));
                    assert_eq!(guard(&held.sends).len(), sends, "nothing sent: {:?}", guard(&held.sends));
                    let rec = machine(&c.data).into_iter().find(|a| a.id == order.0).unwrap();
                    let outcome = rec.outcome.unwrap();
                    assert!(outcome["unverifiable"].to_string().contains("its sidecar holds the agent"), "{outcome}");
                    assert!(s.alive("far"), "alive");
                    assert_eq!(c.agent(&x).generation, 1, "generation 1 runs on");
                }
                "e" | "f" => {
                    let s = c.spawn_shapes(&x, 1, &["far"]);
                    let l = c.list_whole(&x);
                    let e = entries_of(&l, s.of("far"));
                    assert_eq!((e.len(), e[0].listed, e[0].entry.fence), (1, ListedAs::Generation, Some(1)), "{l:?}");
                    guard(&held.refuse).insert(s.pid("far"));
                    c.stop_dead(&x, 1);
                    assert_eq!(c.resume(&x), 2);
                    c.up(&x, 2);
                    if case == "f" {
                        c.stop_dead(&x, 2);
                    }
                    guard(&held.refuse).clear();
                    let sweep_by = marker_deadline(Instant::now());
                    c.local().sweep(&order, &SweepTarget::Processes(plain(&e)));
                    c.until("its Swept", End::By(sweep_by), || (!taps.swept_of(&order.0).is_empty()).then_some(()));
                    c.until("far ended", End::By(sweep_by), || (!s.alive("far")).then_some(()));
                    let rec = machine(&c.data).into_iter().find(|a| a.id == order.0).unwrap();
                    assert!(pids(rec.outcome.as_ref().unwrap(), "ended").contains(&s.pid("far")), "{case}: {rec:?}");
                }
                _ => {
                    let s = c.spawn_shapes(&x, 1, &["far"]);
                    guard(&held.refuse).insert(s.pid("far"));
                    c.stop_dead(&x, 1);
                    assert_eq!(c.resume(&x), 2);
                    c.up(&x, 2);
                    let l = c.list();
                    let e = entries_of(&l, s.of("far"));
                    assert_eq!((e.len(), e[0].listed, e[0].entry.fence), (1, ListedAs::Leftover, Some(2)), "{l:?}");
                    c.stop_dead(&x, 2);
                    assert_eq!(c.resume(&x), 3);
                    c.up(&x, 3);
                    guard(&held.refuse).clear();
                    let sweep_by = marker_deadline(Instant::now());
                    c.local().sweep(&order, &SweepTarget::Processes(plain(&e)));
                    c.until("its Swept", End::By(sweep_by), || (!taps.swept_of(&order.0).is_empty()).then_some(()));
                    assert!(!s.alive("far"));
                    let rec = machine(&c.data).into_iter().find(|a| a.id == order.0).unwrap();
                    assert!(pids(rec.outcome.as_ref().unwrap(), "ended").contains(&s.pid("far")), "{rec:?}");
                }
            }
        }
        none_left();
    }
}

/// Hold this launch at its sweep's lock until the case drops the sender.
fn hold_launch(c: &Case, held: &Arc<Held>, taps: &Arc<Taps>, launch: String) -> std::sync::mpsc::Sender<()> {
    let (go, wait) = hold_until_released();
    c.sweeps(held, taps, move |point, action| {
        if point == "lock" && action.0 == launch {
            wait();
        }
    });
    go
}

/// V9: a start after a recorded close (decision 144), on the manager (a worker's start is the
/// page's, N4). The manager runs with `far`; its sidecar crashes and its recovery's launch is
/// held; the user's close is recorded (the page's close is not built in this slice: the
/// stand-in records it) and the launch released while the table refuses the send to `far`:
/// the row `closed`, `far` left alive. Then the user starts it
/// again, once with the refusal lifted and once kept. Lifted: the sweep before the new
/// generation names the closed one and `far` is gone at the spawn. Kept: the spawn is made,
/// `far` is a leftover.
fn v9() {
    for kept in [false, true] {
        {
            let c = Case::lead(Opts::default());
            let m = c.manager();
            let (g, s) = c.start_manager(&["far"]);
            let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));

            let recovery = format!("launch:{}/{}", m.as_str(), g + 1);
            let go = hold_launch(&c, &held, &taps, recovery.clone());
            guard(&held.refuse).insert(s.pid("far"));
            c.crash_gone(&m, g);
            c.until("the recovery's launch held", End::By(c.launch_deadline(&c.data, &m, g + 1)), || (taps.at_of("lock", &recovery) >= 1).then_some(()));
            c.close_manager();
            c.until("the row closed", End::Released, || (c.state(&m) == AgentState::Closed).then_some(()));
            drop(go);
            c.until("the held launch ended", End::Released, || (!taps.swept_of(&recovery).is_empty()).then_some(()));
            assert!(s.alive("far"), "left alive by the close");
            if !kept {
                guard(&held.refuse).clear();
            }
            let at_spawn = Arc::new(Mutex::new(None));
            {
                let (a, far) = (Arc::clone(&at_spawn), s.of("far"));
                guard(&c.spy.at_spawn).replace(Box::new(move || {
                    guard(&a).get_or_insert(alive(far.0, far.1));
                }));
            }
            let (g2, _s2) = c.start_manager(&[]);
            let rec = machine(&c.data).into_iter().find(|a| a.id == format!("launch:{}/{g2}", m.as_str())).expect("the sweep before the new generation");
            assert_eq!((rec.generation, rec.state.as_str()), (g2, "done"), "{rec:?}");
            let outcome = rec.outcome.clone().unwrap();
            let marker = format!("WORKRIVER_AGENT={}/{g}/test", m.as_str());
            if kept {
                assert_eq!(*guard(&at_spawn), Some(true), "the spawn made, far alive");
                let l = c.list();
                let e = entries_of(&l, s.of("far"));
                assert_eq!((e.len(), e[0].listed, &e[0].entry.found), (1, ListedAs::Leftover, &Found::Marker(marker)), "{l:?}");
            } else {
                assert_eq!(*guard(&at_spawn), Some(false), "far gone at the spawn");
                let ended = outcome["ended"].as_array().unwrap();
                assert!(ended.iter().any(|p| p["pid"] == s.pid("far") && p["marker"] == marker.as_str()), "by the closed generation's marker: {outcome}");
            }
            drop(s);
        }
        none_left();
    }
}

/// V5: a launch's worker held, then released after a later start of the same agent, on the
/// manager. The sweep before its recovery's generation is held before it takes the lock; the
/// launch deadline passes: the launch fails once, on time, its worker still held. Then:
/// - the user starts it again; the next generation resumes the session that took the
///   restart notice. O2 has already told the old worker off. Released beside
///   the live start it ends superseded without waiting for the lock. Nothing is sent,
///   its Swept changes no row and starts nothing, and the new processes live;
/// - a close accepted in place of the new start, before the release and after it: the row
///   `closed`, nothing sent.
fn v5() {
    let launch = Duration::from_secs(3);
    for case in ["start", "close_first", "release_first"] {
        {
            let c = Case::lead(Opts::default());
            let m = c.manager();
            let (g, _s) = c.start_manager(&[]);
            c.spy.full_window(&m, g);
            // The manager was closed at generation 1. Each restart gets a turn (sidecar.md 9).
            let restarted = |generation| {
                let notice = c.n.restarts(&m).pop().expect("a restart notice");
                c.restart_turn(&m, generation, &thing(&notice.id))
            };
            let session = restarted(g).session.expect("its session");
            let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
            let (go, wait) = hold_until_released();
            let (go_next, wait_next) = hold_until_released();
            let old = ActionId::launch(&m, g + 1).0;
            {
                let old = old.clone();
                let first_of_m = format!("launch:{}/", m.as_str());
                c.sweeps(&held, &taps, move |point, action| {
                    if point == "lock" && action.0 == old {
                        wait();
                    } else if point == "lock" && action.0.starts_with(&first_of_m) && !action.0.ends_with(&format!("/{}", g + 2)) {
                        wait_next();
                    }
                });
            }
            c.crash_gone(&m, g);
            let by = c.launch_deadline(&c.data, &m, g + 1);
            c.until("the old launch held", End::By(by), || (taps.at_of("lock", &old) >= 1).then_some(()));
            let by = c.advance_launch(&m, g + 1, launch);
            c.expired_by(&m, g + 1, by);
            if timing() {
                assert!(Instant::now() <= by - READ_BACK + Duration::from_secs(2), "{case}: late failure");
            }
            assert!(taps.swept_of(&old).is_empty(), "{case}: its worker still held");
            let sends = guard(&held.sends).len();
            match case {
                "start" => {
                    let (g3, s3) = c.start_manager(&["far", "second"]);
                    assert_eq!(g3, g + 2);
                    c.spy.full_window(&m, g3);
                    // The restart prompt made this session resumable (sidecar.md 5.1).
                    let row = restarted(g3);
                    assert_eq!(row.session.as_ref(), Some(&session));
                    let up = rows(&c, &m).into_iter().find(|r| r.kind == "launch" && r.generation == g3).map(|r| r.body);
                    assert_eq!(up.as_ref().map(|b| (&b["session"], &b["resumed"])), Some((&json!(session), &json!(true))), "its launch row: {up:?}");
                    let spawns = c.spy.spawns_of(&m);
                    let (pid, born) = sidecar_of(&c.dir(&m)).unwrap();
                    drop(go);
                    let action = ActionId(old.clone());
                    c.until("the superseded sweep taken while start 3 lives", End::Released, || {
                        assert_eq!(taps.at_of("aside", &old), 0, "O2 already ended the wait");
                        (taps.at_of("reported", &old) > 0 && !c.node.as_ref().unwrap().handle().swept_waiting(&action)).then_some(())
                    });
                    c.settle();
                    assert_eq!(taps.swept_of(&old), [false]);
                    let rec = machine(&c.data).into_iter().find(|a| a.id == old).unwrap();
                    assert_eq!(rec.state, "done");
                    assert_eq!(rec.outcome.unwrap()["superseded"], true);
                    assert_eq!(guard(&held.sends).len(), sends, "nothing sent");
                    assert_eq!(c.agent(&m), row);
                    assert_eq!(c.spy.spawns_of(&m), spawns);
                    assert!(alive(pid, born) && s3.alive("far") && s3.alive("second"));
                    c.crash_gone(&m, g3);
                    drop(go_next);
                    c.up(&m, g3 + 1);
                }
                _ => {
                    if case == "close_first" {
                        c.close_manager();
                        c.until("the row closed", End::Released, || (c.state(&m) == AgentState::Closed).then_some(()));
                        drop(go);
                    } else {
                        drop(go);
                        c.until("the old worker's end", End::Released, || (!taps.swept_of(&old).is_empty()).then_some(()));
                        c.close_manager();
                    }
                    c.until("the old worker's end", End::Released, || (!taps.swept_of(&old).is_empty()).then_some(()));
                    c.until("the row closed", End::Released, || (c.state(&m) == AgentState::Closed).then_some(()));
                    assert_eq!(guard(&held.sends).len(), sends, "{case}: nothing sent");
                    let spawns = c.spy.spawns_of(&m);
                    c.settle();
                    assert_eq!((c.spy.spawns_of(&m), c.state(&m)), (spawns, AgentState::Closed), "{case}");
                }
            }
        }
        none_left();
    }
}

/// U4: the harness without its sidecar, and the daemon without a handle. A worker's harness
/// that has become a program whose environment the system does not show (macOS `/bin/sh`,
/// Linux not dumpable), its sidecar killed, the daemon restarted with 6.5's sends refused by
/// the table (each daemon that looks at it: the harness is the user's sweep's); a close
/// accepted; the entry
/// taken from the real list, written and read back; the user's sweep of it. The list has it
/// as the harness its sidecar left, found by `harness.json` (no marker). The lock is free, so
/// at once: ended (TERM ignored, then KILL), `Dead`, the row `closed`. With no pid descriptor:
/// nothing sent, the receipt names the pid as unverifiable; the test ends it, and the next look
/// is `Dead`. Interrupted: the same order held at `possibly_issued` in a daemon killed there,
/// the daemon started again and the order asked again: nothing sent, its outcome the one
/// written beside the mark ("interrupted"); then the user's sweep of the list read again, under
/// a new id: the same end.
fn u4() {
    for case in ["sweep", "no_descriptor", "interrupted"] {
        {
            let owner = Owner::new();
            let data = owner.data.clone();
            let port = free_port();
            let mut d = DaemonProcess::spawn(&data, port, &["--world", "", "--script", "u4"]);
            let x = AgentId::parse(&d.ready(&data)[0]).unwrap();
            d.kill();
            let xdir = data.join("agents").join(x.as_str());
            let harness = harness_of(&xdir).unwrap();
            assert!(alive(harness.0, harness.1), "{case}: the harness outlives its sidecar");
            let mut order = ActionId(format!("order:u4-{case}"));
            let mut replayed = None;
            if case == "interrupted" {
                // The close, the entry as the list gives it and the order held, in a daemon of
                // its own.
                publish_marker(data.with_extension("order"), format!("{}\n{}", order.0, x.as_str())).unwrap();
                let mut d = DaemonProcess::spawn(&data, port, &["--sweep-held"]);
                d.wait(&data, "the order held at possibly_issued", End::TestAction, || data.with_extension("at").exists().then_some(()));
                d.kill();
                let rec = machine(&data).into_iter().find(|a| a.id == order.0).unwrap();
                assert_eq!(rec.state, "possibly_issued", "{rec:?}");
                replayed = Some(entry_from(&std::fs::read_to_string(data.with_extension("entry")).unwrap()));
            }
            // The daemon opened again with 6.5's sends to the harness refused by its table, in
            // place before the consumer starts; lifted once 6.5 tried its TERM (nothing more is
            // tried then), so the user's sweep is what ends it.
            let up = open(&data, port, &Opts::default()).unwrap_or_else(|e| panic!("{e:#}"));
            let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
            guard(&held.refuse).insert(harness.0);
            gate_sweeps(up.rt.as_ref().unwrap(), &held, &taps, |_, _| {});
            let mut c = Case::from_up(up, &data, port);
            c._owner = Some(owner);
            let seen = c.until("the first look at the surviving harness", End::Event, || {
                guard(&c.spy.observed).iter().find(|o| o.0 == x && o.2 == Observed::NotKnown(Unknown::Runs)).map(|o| o.3)
            });
            let bounds = c.local().bounds();
            let by = seen + bounds.harness_term + bounds.look_most + READ_BACK;
            c.until("6.5's TERM refused", End::By(by), || (guard(&held.refused).contains(&(harness.0, libc::SIGTERM))).then_some(()));
            // Nothing more is tried (6.5): the refusal kept through several of the looks that
            // follow, and nothing else asked of the table.
            let until = Instant::now() + 3 * Bounds::default().look_first * 8;
            while Instant::now() < until {
                assert_eq!(*guard(&held.refused), vec![(harness.0, libc::SIGTERM)], "{case}: one try, refused");
                std::thread::sleep(Duration::from_millis(20));
            }
            guard(&held.refuse).remove(&harness.0);
            if case != "interrupted" {
                c.close(&x, 1);
            }
            let l = c.list();
            let e = entries_of(&l, harness);
            assert_eq!(e.len(), 1, "{case}: {l:?}");
            assert_eq!((&e[0].entry.agent, &e[0].entry.found, e[0].listed, e[0].entry.sidecar), (&x, &Found::Record, ListedAs::HarnessLeft, false), "{case}: found by harness.json, no marker");
            let read_back = entry_from(&entry_line(&e[0].entry));
            assert_eq!(read_back, e[0].entry, "{case}: written and read back");
            if let Some(first) = replayed {
                // Asked again under its id: nothing is sent, the outcome is the mark's.
                c.local().sweep(&order, &SweepTarget::Processes(vec![first]));
                c.until("the interrupted order's Swept", End::Recorded, || (!taps.swept_of(&order.0).is_empty()).then_some(()));
                assert!(guard(&held.sends).is_empty(), "nothing sent under that id: {:?}", guard(&held.sends));
                let rec = machine(&c.data).into_iter().find(|a| a.id == order.0).unwrap();
                let outcome = rec.outcome.clone().unwrap();
                assert_eq!(rec.state, "done", "{rec:?}");
                let p = outcome["unverifiable"].as_array().unwrap().iter().find(|p| p["pid"] == harness.0).cloned();
                assert!(p.is_some_and(|p| p["why"].as_str().unwrap().contains("interrupted")), "{outcome}");
                assert!(alive(harness.0, harness.1), "it stays until the user ends it");
                // The user sweeps the list read again, under a new id.
                order = ActionId("order:u4-again".into());
            }
            if case == "no_descriptor" {
                guard(&held.no_descriptor).insert(harness.0);
            }
            let sweep_by = marker_deadline(Instant::now());
            c.local().sweep(&order, &SweepTarget::Processes(vec![read_back]));
            c.until("the sweep's Swept", End::By(sweep_by), || (!taps.swept_of(&order.0).is_empty()).then_some(()));
            let swept = Instant::now();
            let rec = machine(&c.data).into_iter().find(|a| a.id == order.0).unwrap();
            let outcome = rec.outcome.clone().unwrap();
            let by = if case == "no_descriptor" {
                assert!(guard(&held.sends).is_empty(), "nothing sent: {:?}", guard(&held.sends));
                let unverifiable = outcome["unverifiable"].as_array().unwrap();
                assert!(unverifiable.iter().any(|u| u.to_string().contains(&harness.0.to_string())), "the pid to end by hand: {outcome}");
                assert!(alive(harness.0, harness.1));
                // Ended by hand, through its own stop channel.
                std::fs::write(xdir.join("harness-stop"), "").unwrap();
                c.until("ended by hand", End::TestAction, || (!alive(harness.0, harness.1)).then_some(()));
                marker_deadline(Instant::now())
            } else {
                assert_eq!(held.sends_to(harness.0), vec![libc::SIGTERM, libc::SIGKILL], "{case}: TERM, then KILL");
                assert!(!alive(harness.0, harness.1), "{case}: ended");
                let ended = outcome["ended"].as_array().unwrap();
                assert!(ended.iter().any(|p| p["pid"] == harness.0), "{case}: {outcome}");
                marker_deadline(swept)
            };
            c.until("the next look: Dead", End::By(by), || (c.local().observe(&x, 1) == Observed::Dead).then_some(()));
            c.closed(&x, 1, End::By(by));
        }
        none_left();
    }
}

/// V8: the deadline is a time kept with the launch (2.7, B8), on a worker's resume (its
/// generation 2). Only the two launches that must expire before spawn get 3 s.
/// - `swept_late`: the `Swept` handled after the deadline and before the timer (the consumer
///   told a later time, so its timer comes late): the spawn is asked and refuses, no child;
///   the launch fails.
/// - `spawn_held`: the `Swept` handled before it and the spawn held at its last step until
///   after it: no child; the launch fails.
/// - `ask_late`: the first ask held after the claim's commit. The recorded time starts
///   between releasing the ask and reaching the lock. The worker has its full launch
///   window to spawn and come up.
/// - `timer_early`: the timer fired while the recorded clock says not yet (the consumer told
///   an earlier time once; the sweep held past that): it is armed again, nothing fails, the
///   worker comes up.
/// - `restart`: the daemon restarted with a recorded deadline, its worker's sidecar alive and not up
///   (held before its loop): the deadline is the recorded one, not a new one: it has passed
///   when the record says so; nothing is killed that the daemon does not hold (the row stays
///   `starting`, no new start claimed, and once released the sidecar binds and the worker
///   comes up).
/// - `restart` with `machine.sqlite` lost: no time is kept and none is made (the deadline's
///   read only reads, and makes no record): no launch timer in the queue, the launch is not
///   failed past `T_launch`, the sidecar's late `up` completes it; the sweep before the next
///   generation checks the exact marker without inventing a record for the first.
/// - `read_failed`: the first read of the deadline fails while the launch's record cannot be
///   written; then the reads come back (no time yet), then the record is written and its sweep
///   held at the lock: the launch is met once a time is read, and fails at that deadline.
fn v8() {
    let launch = Duration::from_secs(3);
    for case in ["swept_late", "spawn_held", "ask_late", "timer_early"] {
        {
            let c = Case::new();
            let x = c.x();
            c.stop_dead(&x, 1);
            let action = ActionId::launch(&x, 2);
            let (go, wait) = hold_until_released();
            let (reached, held) = std::sync::mpsc::channel();
            let pause = move || {
                reached.send(sidecars::clock().unwrap()).unwrap();
                wait();
            };
            let accepted = Arc::new(std::sync::OnceLock::new());
            if case == "ask_late" {
                guard(&c.spy.ask_late).replace(Box::new(pause));
                // Before takes the lock after acceptance, before it can ask for a spawn.
                let accepted = Arc::clone(&accepted);
                c.local().gate(sidecars::Gates {
                    sweep_at: Some(Arc::new(move |point, id| {
                        if point == "lock" && id == &action { accepted.get_or_init(|| sidecars::clock().unwrap()); }
                    })),
                    ..sidecars::Gates::default()
                });
            } else {
                if case == "timer_early" {
                    let once = AtomicBool::new(false);
                    guard(&c.spy.deadline_said).replace(Box::new(move |id, left| {
                        if id == &action && !once.swap(true, Ordering::SeqCst) { Duration::from_millis(1) } else { left }
                    }));
                } else {
                    // Defer the consumer's timer. The machine's own final check still
                    // sees the true deadline.
                    guard(&c.spy.deadline_said).replace(Box::new(|_, _| remaining()));
                }
                let mut gates = sidecars::Gates::default();
                if case == "spawn_held" {
                    gates.written = Some(Arc::new(pause));
                } else {
                    let action = ActionId::launch(&x, 2);
                    gates.sweep_at = Some(Arc::new(move |point, id| {
                        if point == "swept:done" && id == &action { pause(); }
                    }));
                }
                c.local().gate(gates);
            }
            assert_eq!(c.resume(&x), 2);
            let gate_by = if case == "ask_late" { End::BeforeLaunch } else { End::By(c.launch_deadline(&c.data, &x, 2)) };
            let at_gate = c.receive("the intended launch gate", gate_by, &held);
            let mut expiry = None;
            match case {
                "ask_late" => {
                    assert_eq!(c.local().deadline(&x, 2).unwrap(), None);
                }
                "timer_early" => c.starting(&x, 2, |_| {
                    let reads = guard(&c.spy.deadlines);
                    let again = reads.iter().filter(|d| d.agent == x && d.generation == 2 && d.left.as_ref().is_ok_and(|t| t.is_some_and(|v| !v.is_zero()))).nth(1).is_some();
                    again && c.launch_pending(&x, 2)
                }),
                _ => {
                    let recorded = recorded_time(&c.data, &x, 2);
                    assert!(at_gate < recorded.1, "the hold must precede expiry");
                    let by = c.advance_launch(&x, 2, launch);
                    expiry = Some(by);
                    c.until("the recorded launch expired", End::By(by), || {
                        c.local().deadline(&x, 2).unwrap().unwrap().is_zero().then_some(())
                    });
                }
            }
            let released = sidecars::clock().unwrap();
            drop(go);
            let spawned = |c: &Case| guard(&c.spy.spawned).iter().find(|s| s.0 == x && s.1 == 2).map(|s| s.2.clone());
            match case {
                "swept_late" | "spawn_held" => {
                    let r = c.until("the spawn asked", End::Released, || spawned(&c));
                    assert!(r.as_ref().is_err_and(|e| e.contains("too_late")), "{case}: no child: {r:?}");
                    c.expired_by(&x, 2, expiry.unwrap());
                }
                _ => {
                    let r = c.until("the spawn made", End::By(c.launch_deadline(&c.data, &x, 2)), || spawned(&c));
                    assert!(r.is_ok(), "{case}: {r:?}");
                    c.up(&x, 2);
                    if case == "ask_late" {
                        let from = recorded_time(&c.data, &x, 2).1 - c.local().bounds().launch.as_nanos() as u64;
                        let by = *accepted.get().expect("the sweep reached the lock");
                        assert!((released..=by).contains(&from), "launch counted from {from}, outside the ask {released}..={by}");
                    } else {
                        let answers: Vec<Duration> = guard(&c.spy.deadlines).iter().filter(|d| d.agent == x && d.generation == 2).filter_map(|d| d.left.clone().ok().flatten()).collect();
                        assert!(answers.len() >= 2 && answers[1] > Duration::ZERO, "the timer fired early and was armed again: {answers:?}");
                        assert!(!guard(&c.spy.kills).iter().any(|k| k.0 == x && k.1 == 2), "nothing killed");
                    }
                }
            }
        }
        none_left();
    }
    // The restart, its record kept, then lost.
    for lost in [false, true] {
        {
            let launch = Bounds::default().launch;
            let owner = Owner::new();
            let data = owner.data.clone();
            let port = free_port();
            let before = Instant::now();
            let mut d = DaemonProcess::spawn(&data, port, &["--world", "", "--starting"]);
            let x = AgentId::parse(&d.ready(&data)[0]).unwrap();
            let readied = Instant::now();
            let sidecar = sidecar_of(&data.join("agents").join(x.as_str())).unwrap();
            let recorded = recorded_time(&data, &x, 1);
            d.kill();
            if lost {
                for f in ["machine.sqlite", "machine.sqlite-wal", "machine.sqlite-shm"] {
                    let _ = std::fs::remove_file(data.join("agents").join(f));
                }
            }
            let c = Case::again(&data, port, Some(owner), &Opts::default(), false);
            assert!(alive(sidecar.0, sidecar.1));
            if lost {
                c.until("the restarted daemon found no launch time", End::By(launch_end(&recorded)), || {
                    c.start_row(&x, 1)?;
                    let reads = guard(&c.spy.deadlines);
                    let read = reads.iter().find(|d| d.agent == x && d.generation == 1)?;
                    assert_eq!(read.left, Ok(None));
                    Some(())
                });
                // Cross the former deadline on this clock only. There must
                // be no timer for the lost launch to advance or wake.
                assert!(!c.launch_pending(&x, 1), "lost: no launch timer");
                let offset = Duration::from_nanos(recorded.1.saturating_sub(sidecars::clock().unwrap()));
                c.local().gate(sidecars::Gates { advance: Some((x.clone(), 1, offset)), ..c.local().gates() });
                c.settle();
                assert!(sidecars::clock().unwrap() + c.local().gates().offset(&x, 1).as_nanos() as u64 >= recorded.1);
                assert_eq!(c.local().deadline(&x, 1), Ok(None));
                assert!(c.state(&x) == AgentState::Starting && c.agent(&x).generation == 1, "lost: the launch is not failed");
                assert!(!c.launch_pending(&x, 1), "lost: no launch timer");
                for d in guard(&c.spy.deadlines).iter().filter(|d| d.agent == x) {
                    assert_eq!(d.left, Ok(None), "lost: no time kept: {d:?}");
                }
                let launch1 = format!("launch:{}/1", x.as_str());
                assert!(machine(&data).iter().all(|a| a.id != launch1), "lost: no record made by the read");
            } else {
                let tail = (!timing()).then_some(Duration::from_secs(6));
                let by = c.restart_deadline(&x, &recorded, tail);
                let zero = c.until("the deadline passed", End::By(by), || {
                    guard(&c.spy.deadlines).iter().find(|d| d.agent == x && d.generation == 1 && d.left == Ok(Some(Duration::ZERO))).map(|d| d.read_at)
                });
                assert_eq!(recorded_time(&data, &x, 1), recorded, "the original deadline survived restart");
                c.spy.check_restart(&x, 1, &recorded);
                if timing() {
                    assert!(zero >= before + launch && zero <= readied + launch + Duration::from_secs(2), "when the record says: {:?}", zero.duration_since(before));
                }
                let killed = c.until("the expired launch's kill attempted", End::By(by), || {
                    guard(&c.spy.kills).iter().find(|k| k.0 == x && k.1 == 1).map(|k| k.2)
                });
                assert!(killed >= by - READ_BACK, "early kill");
                c.holds("nothing ends it: starting, no new start claimed", || c.state(&x) == AgentState::Starting && c.agent(&x).generation == 1);
                assert!(alive(sidecar.0, sidecar.1));
            }
            std::fs::remove_file(data.with_extension("hold")).unwrap();
            // The record is lost or the kill was refused after expiry. Only release lets it finish.
            c.until("the released worker idle", End::Released, || {
                (c.start_row(&x, 1)?.state == AgentState::Idle).then_some(())
            });
            if lost {
                c.stop_dead(&x, 1);
                assert_eq!(c.resume(&x), 2);
                c.up(&x, 2);
                let launch2 = format!("launch:{}/2", x.as_str());
                let rec = machine(&data).into_iter().find(|a| a.id == launch2).unwrap();
                // Generation 1 is looked for by its exact marker; nothing is judged of its record
                // (the W9 judgement is gone): the sweep is complete.
                assert_eq!(rec.state, "done", "lost: {rec:?}");
                assert!(incomplete_of(rec.outcome.as_ref().unwrap()).is_empty(), "lost: nothing said of generation 1: {rec:?}");
            }
        }
        none_left();
    }
    // read_failed.
    {
        let again = Duration::from_secs(1);
        let c = Case::with(Opts { again, ..Opts::default() });
        let x = c.x();
        let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
        let launch = format!("launch:{}/2", x.as_str());

        let go = hold_launch(&c, &held, &taps, launch.clone());
        c.stop_dead(&x, 1);
        let db = workriver::store::rusqlite::Connection::open(c.data.join("agents").join("machine.sqlite")).unwrap();
        db.execute_batch(&format!("CREATE TRIGGER v8_refuse BEFORE INSERT ON action WHEN NEW.id = '{launch}' BEGIN SELECT RAISE(ABORT, 'the test refuses this record'); END;")).unwrap();
        *guard(&c.spy.fail_next_read) = Some((x.clone(), 2));
        assert_eq!(c.resume(&x), 2);
        let failed = c.until("a read of its deadline failed", End::BeforeLaunch, || {
            guard(&c.spy.deadlines).iter().find(|d| d.agent == x && d.generation == 2 && d.left.is_err()).map(|d| d.read_at)
        });
        c.until("a read that found no time", End::By(failed + again + READ_BACK), || {
            (guard(&c.spy.deadlines).iter().any(|d| d.agent == x && d.generation == 2 && d.left == Ok(None))).then_some(())
        });
        let by = Instant::now() + agents::MOST_PAUSE + READ_BACK;
        db.execute_batch("DROP TRIGGER v8_refuse").unwrap();
        c.until("its record written", End::By(by), || (machine(&c.data).iter().any(|a| a.id == launch)).then_some(()));
        c.until("the accepted launch held at the lock", End::By(c.launch_deadline(&c.data, &x, 2)), || {
            (taps.at_of("lock", &launch) > 0).then_some(())
        });
        let by = c.advance_launch(&x, 2, Duration::from_secs(4));
        c.expired_by(&x, 2, by);
        assert_eq!(c.spy.spawns_of(&x), 1, "nothing spawned for generation 2");
        drop(go);
        c.until("its sweep ended", End::Released, || (taps.swept_of(&launch).contains(&false)).then_some(()));
    }
    none_left();
}

/// V5 (b), B5 for `Before` alone: a sweep before generation 1's spawn asked after generation 2
/// started (no launch of it told off: only the fence can say so). Put aside while generation 2
/// holds the lock; generation 2 stopped: with the lock, `launch.json` names 2, a start since:
/// nothing sent, `superseded`, no lock kept (the agent is resumed after it).
fn v5b() {
    {
        let c = Case::new();
        let x = c.x();
        c.stop_dead(&x, 1);
        assert_eq!(c.resume(&x), 2);
        c.up(&x, 2);
        let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
        c.sweeps(&held, &taps, |_, _| {});
        let action = ActionId("order:v5b".into());
        c.local().sweep(&action, &SweepTarget::Before { agent: x.clone(), generation: 1 });
        c.holds("put aside while generation 2 holds the lock", || taps.swept_of(&action.0).is_empty());
        c.stop_dead(&x, 2);
        c.until("its Swept", End::Released, || (!taps.swept_of(&action.0).is_empty()).then_some(()));
        assert!(guard(&held.sends).is_empty(), "nothing sent: {:?}", guard(&held.sends));
        let rec = machine(&c.data).into_iter().find(|a| a.id == action.0).unwrap();
        assert_eq!(rec.outcome.as_ref().map(|o| o["superseded"].clone()), Some(serde_json::json!(true)), "{rec:?}");
        assert_eq!(c.resume(&x), 3);
        c.up(&x, 3);
    }
    none_left();
}

/// H1 (6.5): the script `chatty` (it ignores its closed input and TERM), its sidecar killed, a
/// process of the test's own beside it. The harness is the same process after its sidecar is
/// gone; the table's sends are TERM and then KILL, to it alone, the TERM at least 6.5's grace
/// after the sidecar was told to die (no sighting is earlier) and within the looks that
/// follow, the KILL likewise after the TERM; the other process lives; then `Dead`.
fn h1() {
    let b = Bounds::default();
    assert_eq!((b.harness_term, b.harness_kill), (Duration::from_secs(1), Duration::from_secs(5)), "the two intervals in 6.5");
    {
        let c = Case::new();
        let x = c.x();
        let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
        c.sweeps(&held, &taps, |_, _| {});
        let _ = c.post(&x, "chatty");
        // Taken: the harness said the prompt's echo, so it ignores TERM and outlives its input.
        // Handed is not enough: the sidecar may not have written the prompt yet, and a harness
        // that reads only its input's end exits by itself.
        c.until("the chatty turn runs", End::Input, || (c.state(&x) == AgentState::Working).then_some(()));
        let dir = c.dir(&x);
        let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
        let mut other = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let theirs = (other.id(), workriver_sidecar::process::start(other.id()).unwrap());
        let told = Instant::now();
        crash(&dir, 1);
        c.until("the sidecar gone, the lock free", End::TestAction, || (!alive(sidecar.0, sidecar.1) && workriver_sidecar::host::lock::try_once(&dir).is_ok()).then_some(()));
        assert_eq!(harness_of(&dir), Some(harness), "the same record");
        assert!(alive(harness.0, harness.1), "the harness is the same process after its sidecar is gone");
        c.until("the harness ended", End::after(b.harness_term + b.harness_kill + 2 * b.look_most + READ_BACK), || (!alive(harness.0, harness.1)).then_some(()));
        let by = Instant::now() + b.look_most + READ_BACK;
        let sends = guard(&held.sent_at).clone();
        assert_eq!(sends.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>(), vec![(harness.0, libc::SIGTERM), (harness.0, libc::SIGKILL)], "TERM, then KILL, to it alone");
        let (term, kill) = (sends[0].2 - told, sends[1].2 - sends[0].2);
        assert!(term >= b.harness_term && term < b.harness_term + b.look_most + Duration::from_secs(2), "the TERM {term:?} after the sidecar's end");
        assert!(kill >= b.harness_kill && kill < b.harness_kill + b.look_most + Duration::from_secs(2), "the KILL {kill:?} after the TERM");
        assert!(alive(theirs.0, theirs.1), "the other process lives");
        // The test's own child, through its handle.
        runner::stop(&mut other, "sleep");
        c.until("then Dead", End::By(by), || (c.spy.observed_of(&x, Observed::Dead) > 0).then_some(()));
    }
    none_left();
}

/// H2 (6.5, 2.6), the daemon's half: a record that does not prove proves nothing. The
/// worker's sidecar and harness gone, its `harness.json` written to name a live process of the
/// test's with another start; the same numbers under another boot; no `boot`; a generation
/// other than `launch.json`'s; the daemon itself; and the process whole, with the boot's read
/// failing. Each looked at past 6.5's grace: no send in any; `Dead`, `Dead`, `NotKnown`,
/// `Dead`, `NotKnown`, `NotKnown`.
fn h2() {
    use workriver_sidecar::launch::{HARNESS_FILE, HarnessFile};
    {
        let c = Case::new();
        let x = c.x();
        c.stop_dead(&x, 1);
        let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
        c.sweeps(&held, &taps, |_, _| {});
        let dir = c.dir(&x);
        let mut child = Command::new("/bin/sleep").arg("60").spawn().unwrap();
        let (pid, start) = (child.id(), workriver_sidecar::process::start(child.id()).unwrap());
        let me = std::process::id();
        let my_start = workriver_sidecar::process::start(me).unwrap();
        let boot = workriver_sidecar::process::boot().unwrap();
        let recorded = std::fs::read(dir.join(HARNESS_FILE)).unwrap();
        let file = |generation: u32, pid: u32, start: u64, boot: Option<&str>| HarnessFile { generation, pid: Some(pid), start: Some(start), pgid: Some(pid), sid: Some(pid), boot: boot.map(str::to_owned) };
        let cases = [
            ("a live process with another start", 1, file(1, pid, start + 1, Some(&boot)), false, Observed::Dead),
            ("the same numbers under another boot", 1, file(1, pid, start, Some("another boot")), false, Observed::Dead),
            ("no boot", 1, file(1, pid, start, None), false, Observed::NotKnown(Unknown::Unsure)),
            ("a generation other than launch.json's", 2, file(2, pid, start, Some(&boot)), false, Observed::Dead),
            ("the daemon itself", 1, file(1, me, my_start, Some(&boot)), false, Observed::NotKnown(Unknown::Runs)),
            ("the boot's read failing", 1, file(1, pid, start, Some(&boot)), true, Observed::NotKnown(Unknown::Unsure)),
        ];
        for (what, g, h, boot_fails, answer) in cases {
            held.boot_fails.store(boot_fails, Ordering::SeqCst);
            std::fs::write(dir.join(HARNESS_FILE), serde_json::to_vec(&h).unwrap()).unwrap();
            // Looked at past 6.5's grace, as the daemon's repeated looks would.
            let until = Instant::now() + c.local().bounds().harness_term + Duration::from_millis(500);
            let mut seen = Vec::new();
            while Instant::now() < until {
                seen.push(c.local().observe(&x, g));
                std::thread::sleep(Duration::from_millis(100));
            }
            assert!(seen.iter().all(|o| *o == answer), "{what}: {seen:?}, not {answer:?}");
            assert!(guard(&held.sends).is_empty() && guard(&held.refused).is_empty(), "{what}: nothing sent: {:?}", guard(&held.sends));
        }
        // The record as the stopped generation left it, naming none of these, before the boot
        // reads again.
        std::fs::write(dir.join(HARNESS_FILE), recorded).unwrap();
        held.boot_fails.store(false, Ordering::SeqCst);
        assert!(alive(pid, start), "the test's process lives");
        runner::stop(&mut child, "sleep");
    }
    none_left();
}

/// H3 (2.6, 6.5): a start that left no record of its harness. The worker resumed with its
/// sidecar killed between the harness's start and the second write of `harness.json` (the
/// hook `unrecorded-2`), the harness alive and showing its marker (it lingers while `linger`
/// is there). Past the grace the look stays `NotKnown` for as long as that process shows the
/// marker, and no generation is claimed; after the test ends it (`linger` removed), `Dead`.
fn h3() {
    {
        let c = Case::new();
        let x = c.x();
        c.stop_dead(&x, 1);
        let dir = c.dir(&x);
        std::fs::write(dir.join("unrecorded-2"), "").unwrap();
        std::fs::write(dir.join("linger"), "").unwrap();
        let spawns = c.spy.spawns_of(&x);
        assert_eq!(c.resume(&x), 2);
        c.until("the sidecar killed before the record named it", End::By(c.launch_deadline(&c.data, &x, 2)), || {
            (workriver_sidecar::host::lock::try_once(&dir).is_ok() && workriver_sidecar::launch::HarnessFile::read(&dir).is_some_and(|h| h.generation == 2 && h.before_start())).then_some(())
        });
        // With its sidecar gone, what shows the marker is its harness.
        let marker = Found::Marker(format!("{}={}/2/test", workriver_sidecar::launch::MARKER, x.as_str()));
        let harness = c.until("the harness, unrecorded, showing its marker", End::TestAction, || {
            let l = c.list();
            let e: Vec<_> = l.entries.iter().filter(|e| e.entry.found == marker).collect();
            (e.len() == 1).then(|| (e[0].entry.pid, e[0].entry.start))
        });
        let dead_2 = || guard(&c.spy.observed).iter().filter(|o| o.0 == x && o.1 == 2 && o.2 == Observed::Dead).count();
        let written = std::fs::metadata(dir.join(workriver_sidecar::launch::HARNESS_FILE)).unwrap().modified().unwrap();
        // Past the grace (`young`).
        let past = written + Bounds::default().young + Duration::from_millis(500);
        std::thread::sleep(past.duration_since(std::time::SystemTime::now()).unwrap_or_default());
        c.holds("NotKnown while it shows its marker, no generation claimed", || {
            let now = (alive(harness.0, harness.1), c.local().observe(&x, 2), dead_2(), c.agent(&x).generation, c.spy.spawns_of(&x));
            let want = (true, Observed::NotKnown(Unknown::Runs), 0, 2, spawns + 1);
            if now != want {
                eprintln!("H3: {now:?}, not {want:?}");
            }
            now == want
        });
        std::fs::remove_file(dir.join("linger")).unwrap();
        c.until("the harness ended by the test", End::TestAction, || (!alive(harness.0, harness.1)).then_some(()));
        c.until("then Dead", End::By(Instant::now() + c.local().bounds().look_most + READ_BACK), || (dead_2() > 0).then_some(()));
        // The record its start never wrote, naming the harness the test saw end, so that the
        // cleanup checks it as any other.
        let boot = workriver_sidecar::process::boot().unwrap();
        let h = workriver_sidecar::launch::HarnessFile { generation: 2, pid: Some(harness.0), start: Some(harness.1), pgid: Some(harness.0), sid: Some(harness.0), boot: Some(boot) };
        std::fs::write(dir.join(workriver_sidecar::launch::HARNESS_FILE), serde_json::to_vec(&h).unwrap()).unwrap();
    }
    none_left();
}

/// A close whose harness its sidecar cannot end (sidecar.md 6.1.1, 14.1.2): the sidecar's
/// signals to its harness are refused (the fail point's `unkillable-<generation>`) and the
/// harness outlives its input (`linger`). The sidecar, its leader not known gone at its forced
/// end, writes neither `closed` nor `stopped` but a warning that the exit was not confirmed,
/// and exits at once; the daemon sees it gone, shows the row `lost`, ends the harness itself
/// (6.5) and then closes the row by one sweep, the close's outcome recorded and the close
/// `effect` once. What each send of the daemon met is taken when the send is made (the row
/// `lost`, the harness alive), never by catching a window; every send is the harness's, and
/// one sweep of the close is made. Each wait is bounded by the step's own deadline and a
/// margin, and ends at once on a failed end of the close.
fn close_unconfirmed() {
    let b = Bounds::default();
    let c = Case::new();
    let x = c.x();
    let g = c.agent(&x).generation;
    let dir = c.dir(&x);
    let (sidecar, harness) = (sidecar_of(&dir).unwrap(), harness_of(&dir).unwrap());
    let (held, taps) = (Arc::new(Held::default()), Arc::new(Taps::default()));
    c.sweeps(&held, &taps, |_, _| {});
    let at_send = Arc::new(Mutex::new(Vec::new()));
    {
        let (store, x, seen) = (c.b(), x.clone(), Arc::clone(&at_send));
        *guard(&held.before) = Some(Box::new(move |pid, sig| {
            let state = store.read(|v| agents::agent(store, v, &x)).unwrap().unwrap().state;
            guard(&seen).push((pid, sig, state, alive(harness.0, harness.1)));
        }));
    }
    std::fs::write(dir.join(format!("unkillable-{g}")), "").unwrap();
    std::fs::write(dir.join("linger"), "").unwrap();
    let _ = c.parts().agents.close(&c.tl(), &x, g).unwrap();
    let close = c.thing_of("close", &x);
    let not_failed = |what: &str| {
        let (state, reason) = c.dstate(&close);
        assert!(matches!(state, State::Waiting | State::Begun | State::Effect), "{what}: the close ended {state:?} ({reason:?})");
    };
    c.until("the sidecar gone, by its forced end", End::By(close_deadline()), || {
        not_failed("before the sidecar's end");
        (!alive(sidecar.0, sidecar.1)).then_some(())
    });
    let rows = file_rows(&dir);
    let kinds: Vec<&str> = rows.iter().map(|r| r.kind.as_str()).collect();
    assert!(!kinds.iter().any(|k| *k == "closed" || *k == "stopped"), "the sidecar said its harness gone: {kinds:?}");
    let said = rows.iter().any(|r| r.kind == "notice" && r.body["level"] == "warning" && r.body["text"].as_str().is_some_and(|t| t.contains("not confirmed")));
    assert!(said, "the sidecar did not say the exit was not confirmed: {kinds:?}");
    // 6.5: TERM at the first look `harness_term` after the harness was first seen, KILL at
    // the first look `harness_kill` after it, looks at most `look_most` apart.
    c.until("the harness ended by the daemon", End::after(b.harness_term + b.harness_kill + 2 * b.look_most + READ_BACK), || {
        not_failed("before the harness's end");
        (!alive(harness.0, harness.1)).then_some(())
    });
    c.until("the close's effect", End::By(marker_deadline(Instant::now())), || {
        not_failed("before its effect");
        (c.dstate(&close).0 == State::Effect).then_some(())
    });
    assert_eq!(c.state(&x), AgentState::Closed);
    assert!(c.agent(&x).accounted(), "the close's outcome is recorded");
    let seen = guard(&at_send).clone();
    assert!(!seen.is_empty(), "the daemon sent nothing");
    assert!(seen.iter().all(|s| s.0 == harness.0), "a send to another process than the harness: {seen:?}");
    assert_eq!((seen[0].2, seen[0].3), (AgentState::Lost, true), "the daemon's first send: the row lost and the harness alive: {seen:?}");
    assert_eq!(taps.swept_of(""), vec![false], "one sweep, done: {:?}", guard(&taps.swept));
    assert_eq!(c.moves(&close).iter().filter(|m| *m == "effect").count(), 1, "{:?}", c.moves(&close));
    std::fs::remove_file(dir.join("linger")).unwrap();
}

// Each entry runs one control before its cuts.
// Keep the three launch deadline cases behind --link.
macro_rules! link_case {
    ($name:literal $(, $other:literal)*) => {
        ($name, || assert_eq!(link::cases(&[$name.into() $(, $other.into())*], true), 0))
    };
}

const CASES: &[(&str, fn())] = &[
    ("claude_no_session", claude_no_session),
    ("w6_another_model_reaches_codex", w6_another_model_reaches_codex),
    link_case!("link_start_confirmation_lost", "D-Start", "link_start_redispatched"),
    link_case!("link_end_confirmation_lost", "D-End"),
    link_case!("link_sweep_confirmation_lost", "D-Sweep", "link_sweep_redispatched"),
    ("link_late_holder", link::late_holder),
    ("link_restart_rows", link::restart_rows),
    ("link_joining_long", link::joining::long),
    ("link_restart_cut", link::restart_cut),
    ("link_post_files_reply", link::post_files_reply),
    ("link_older", link::older),
    ("link_output_boundary", link::output_boundary),
    ("link_output_question", link::output_question),
    ("link_output_unreadable", link::unreadable_output),
    ("link_output_empty", link::empty_output),
    ("link_output_without_identity", link::output_without_identity),
    ("link_output_backlog", link::cost::backlog),
    ("link_output_cut_keep", || link::interrupted_start("keep")),
    ("link_output_cut_launch_written", || link::interrupted_start("launch_written")),
    ("link_output_cut_marked", || link::interrupted_start("marked")),
    ("link_output_cut_child", || link::interrupted_start("child")),
    ("link_output_cut_row", || link::interrupted_start("row")),
    ("link_output_cut_round", || link::interrupted_start("round")),
    ("link_output_cut_stored", || link::interrupted_start("stored")),
    ("link_output_refused_batch", || link::batch_failure(400)),
    ("link_output_unavailable_batch", || link::batch_failure(503)),
    ("link_output_ended", link::ended),
    ("link_output_turns", link::turns),
    ("link_output_live", link::live_rows),
    ("link_output_stopped", link::stopped_machine),
    ("read_the_right_machine", link::reads::read_the_right_machine),
    ("read_the_right_machine_bounds_unanswered_reads", link::reads::read_the_right_machine_bounds_unanswered_reads),
    ("read_the_right_machine_binding", link::reads::read_the_right_machine_binding),
    ("process_target_reconnect", link::reads::process_target_reconnect),
    ("process_target", link::reads::process_target),
    ("link_raw_source", link::raw_source),
    ("link_approval_from_earlier_start", link::approval_from_earlier_start),
    ("link_approval_output", link::approval_output),
    ("output_notices", output_notices),
    ("link_output_pages", link::output_pages),
    ("link_output_opening", link::opening_output),
    ("link_output_retry", link::retry_output),
    ("link_outcome_other_machine", link::outcome_other_machine),
    ("link_outcome_other_table", link::outcome_other_table),
    ("link_outcome_failed_commit", link::outcome_failed_commit),
    ("link_processes_other_table", link::processes_other_table),
    ("link_processes_retry", || link::processes_retry(503)),
    ("link_processes_confirmation_lost", || link::processes_retry(200)),
    ("read_the_right_machine_refused_body", || link::processes_retry(413)),
    ("link_first_opening", link::first_opening),
    ("link_two_links_one_cut", link::two_links_one_cut),
    ("link_other_protocol", link::other_protocol),
    ("link_reports_belong_to_the_machine", link::reports_belong_to_the_machine),
    ("link_removed_machine", link::removed_machine),
    ("link_different_command_table", link::different_command_table),
    ("link_hello_uses_the_token", link::hello_uses_the_token),
    ("link_disconnect", link::disconnect),
    ("link_wait_fails_on_a_failed_start", link::wait_failure),
    ("machine_start_reads_the_command_table_before_listening", old::command_table),
    ("old_three", old::three),
    ("old_bad_mode", || old::damaged(old::Damage::BadMode)),
    ("old_no_holder", || old::damaged(old::Damage::NoHolder)),
    ("old_cut_short", || old::damaged(old::Damage::CutShort)),
    ("old_omitted", old::omitted),
    ("old_changed_mode", old::changed_mode),
    ("old_other_start", old::other_start),
    ("old_other_machine", old::other_machine),
    ("old_unproved", old::unproved),
    ("old_unlisted", old::unlisted),
    ("old_scope", old::scope),
    ("old_held", old::held),
    ("old_surviving", old::surviving),
    ("w10_another_lead", w10_another_lead),
    ("x1_lost", x1_lost),
    ("x1_failed_start", x1_failed_start),
    ("x1_quota", x1_quota),
    ("exited_before_reaping", exited_before_reaping),
    ("sidecar_held_after_unlock", sidecar_held_after_unlock),
    ("sidecar_unreadable_fence_after_unlock", sidecar_unreadable_fence_after_unlock),
    ("killed_while_held", owner::killed_while_held),
    ("two_lanes_take_each_item_once_and_keep_all_failures", runner::two_lanes_take_each_item_once_and_keep_all_failures),
    link_case!("D-A1"), link_case!("D-A2"), link_case!("D-A3"), link_case!("D-A4"), link_case!("D-A5"), link_case!("M-A6"),
    link_case!("M-A1"), link_case!("M-A2"), link_case!("M-A3"), link_case!("M-A4"), link_case!("M-A5"),
    link_case!("M-P1"), link_case!("M-P2"),
    link_case!("M-C1"), link_case!("M-C2"), link_case!("M-C3"), link_case!("M-C4"), link_case!("M-C5"),
    link_case!("D-P1"), link_case!("D-P2"),
    link_case!("D-C1"), link_case!("D-C2"), link_case!("D-C3"), link_case!("D-C4"), link_case!("D-C5"),
    ("e1", e1), ("e1s", e1s), ("e2", e2), ("e3", e3), ("e3a", e3a), ("e3b", e3b), ("e4", e4), ("e5", e5), ("r1", r1), ("r3", r3), ("a1", a1), ("c1", c1), ("c2", c2), ("k1", k1), ("l1", l1), ("r2", r2), ("k1x", k1x), ("k2", k2), ("k3", k3), ("k4", k4), ("b1", b1), ("b2", b2), ("s1", s1), ("s2", s2), ("l2", l2), ("l3", l3), ("w1", l4), ("a2", a2), ("a3", a3), ("a4", a4), ("stop_during_pass", stop_during_pass), ("private_data", private_data), ("auto_reaping", auto_reaping), ("sentinel_fd", sentinel_fd), ("refused_then_closed", refused_then_closed), ("ends_under_backpressure", ends_under_backpressure), ("store_fault_is_not_refused", store_fault_is_not_refused), ("taken_port", taken_port), ("frame_panic_ends_the_connection", frame_panic_ends_the_connection), ("a_frame_that_does_not_decode_ends_the_connection", a_frame_that_does_not_decode_ends_the_connection), ("a_hello_of_another_protocol_is_refused_whatever_its_shape", a_hello_of_another_protocol_is_refused_whatever_its_shape), ("hang_up_writes_out_within_its_bound", hang_up_writes_out_within_its_bound), ("deadline_kill_not_now", deadline_kill_not_now), ("harness_keeps_the_callers_mask", harness_keeps_the_callers_mask), ("hang_up_bound_while_a_frame_is_read", hang_up_bound_while_a_frame_is_read), ("sentinel_above_the_limit", sentinel_above_the_limit), ("cleanup_without_identities", cleanup_without_identities), ("w8", daemon_hands_no_marker_on), ("n1", n1), ("t7", t7), ("lock_link", lock_link), ("lock_hardlink", lock_hardlink), ("g1", g1), ("g2", g2), ("harness_left", harness_left), ("w2", w2), ("w4", w4), ("w5", w5), ("v1", v1), ("v2", v2), ("v4", v4), ("v6", v6), ("v7", v7), ("v10", v10), ("w6", w6), ("w7", w7), ("v3", v3), ("u1", u1), ("u2", u2), ("u3", u3), ("v5", v5), ("v9", v9), ("u4", u4), ("v8", v8), ("v5b", v5b), ("h1", h1), ("h2", h2), ("h3", h3), ("x1_delegated", x1_delegated), ("x2_abandoned", x2_abandoned), ("x17_x3_gate_and_finish", x17_x3_gate_and_finish), ("close_unconfirmed", close_unconfirmed)];

fn output_notices() {
    let mut c = Case::lead(Opts::default());
    let node = c.node.as_ref().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let events = log.clone();
    assert!(node.output_notice.set(Box::new(move || guard(&events).push("output"))).is_ok());
    let queue = node.handle().clone();
    c.start_x();
    let x = c.x();
    let conn = c.spy.bound(&x).unwrap();
    let last = head_of(&c.dir(&x));
    assert!(last > 0);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    assert!(rt.block_on(queue.head_handled(conn, last)));
    guard(&log).push("handled");
    assert_eq!(*guard(&log), ["handled"], "hello and head before any copy");
}

fn cases(args: &[String]) -> i32 {
    let named = workriver_sidecar::testing::chosen(args);
    let ignored = args.iter().any(|a| a == "--ignored");
    let chosen: Vec<_> = CASES.iter().map(|&(name, _)| name).filter(|n| {
        (!ignored || n.starts_with("hang_up_") || matches!(*n, "v5" | "v8" | "v10")) && named(n)
    }).collect();
    println!("running {} cases", chosen.len());
    // Each case can change its own signal actions and descriptor limit.
    let exe = std::env::current_exe().unwrap();
    let jobs = runner::jobs();
    let failed = runner::failures(&chosen, jobs, |&name| {
        let t = Instant::now();
        let mut cmd = if name.starts_with("link_") || name.starts_with("M-") || name.starts_with("D-") {
            let mut cmd = Command::new(&exe);
            cmd.args(["--case", name]);
            cmd
        } else {
            owner::command(name, ignored)
        };
        runner::run(name, &mut cmd, jobs, Some(t))
    });
    println!("\ntest result: {}. {} failed: {failed:?}", if failed.is_empty() { "ok" } else { "FAILED" }, failed.len());
    i32::from(!failed.is_empty())
}

/// The id a delivery is given under: a message's names its recipient, here always the agent.
trait GivenAs {
    fn action(&self) -> String;
}

impl GivenAs for Delivery {
    fn action(&self) -> String {
        match self.kind {
            Kind::Message => workriver::delivery::prompt_id(&self.thing, &Recipient::Agent(self.agent.clone()).code()),
            Kind::Answer | Kind::Stop => workriver::delivery::order_id(&self.thing),
            Kind::Close => workriver::delivery::close_id(&self.thing),
        }
    }
}
