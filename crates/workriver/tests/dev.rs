//! A0 (docs/design/next/page.md 21.3, 21.7): the development build's executable,
//! `workriver-next`, run as a process: `serve` on a data directory with the fake harness, and
//! `seed`'s profiles (perf.md 1, 5) with their writers (data.md 2). Every case runs the
//! executable on a temporary directory of its own and takes its port from the system; the
//! seeded source of ids and times is set only inside those processes, never in this one.

mod node;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use node::TestFacts;
use tempfile::TempDir;
use workriver::access::{self, Caller, Connection, Standing};
use workriver::ids::IntentId;
use workriver::dev::seed::profile::{self, Profile};
use workriver::projects::{self, Approvals, Here, How, Model, NewProject, PageMachine};
use workriver_chat::{Channel, Chat, Place};
use workriver_store::Sqlite;
use workriver_store::rusqlite::{self, OpenFlags};
use workriver_unit::Backend;

const EXE: &str = env!("CARGO_BIN_EXE_workriver-next");

/// A port nothing listens on now, chosen by the system; never 47820.
fn free_port() -> u16 {
    loop {
        let p = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        if p != 47820 {
            return p;
        }
    }
}

/// A `serve` process, held from its spawn: dropping it ends and reaps it, and never panics;
/// once it served (or while it still runs) its sidecars and harnesses are ended first (the end
/// file) and waited for, with its port. One that ended by itself (a refused start) is only
/// reaped: the end file would end another daemon's agents. [`Serve::end`] is the same, and
/// fails when anything is left.
struct Serve {
    child: Child,
    data: PathBuf,
    port: u16,
    /// What it wrote to stderr, beside the data directory.
    log: PathBuf,
    serving: bool,
    stopped: bool,
}

impl Serve {
    /// `serve` on `data`, once it said it serves; or what it said when it ended first.
    fn start(data: &Path) -> Result<Serve, String> {
        Serve::on(data, free_port(), &[])
    }

    /// `serve` on `data` and `port` (0: the system's), with `env` beside `RUST_LOG`.
    fn on(data: &Path, port: u16, env: &[(&str, &str)]) -> Result<Serve, String> {
        let log = data.with_extension(format!("serve-{port}-{}.log", std::process::id()));
        let mut cmd = Command::new(EXE);
        cmd.args(["serve", "--data"]).arg(data).args(["--port", &port.to_string()]).env("RUST_LOG", "info").env("WORKRIVER_USER", "1").env_remove("WORKRIVER_TOKEN").envs(env.iter().copied());
        Serve::spawn(cmd, data, port, &log, Duration::from_secs(60))
    }

    /// `cmd`, which is to say "serving <data> on <addr>" within `deadline`. The guard holds the
    /// child from its spawn: a deadline missed is a panic that still ends it.
    fn spawn(mut cmd: Command, data: &Path, port: u16, log: &Path, deadline: Duration) -> Result<Serve, String> {
        let child = cmd.stdout(Stdio::piped()).stderr(std::fs::File::create(log).unwrap()).spawn().unwrap();
        let mut s = Serve { child, data: data.to_path_buf(), port, log: log.to_path_buf(), serving: false, stopped: false };
        let out = BufReader::new(s.child.stdout.take().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
        let until = Instant::now() + deadline;
        loop {
            if let Ok(line) = rx.recv_timeout(Duration::from_millis(50))
                && line.starts_with("serving ")
            {
                s.serving = true;
                // The port it serves on, the system's when it was given 0.
                s.port = line.rsplit(':').next().and_then(|p| p.trim().parse().ok()).expect("serving names its address");
                return Ok(s);
            }
            if let Some(status) = s.child.try_wait().unwrap() {
                return Err(format!("{status}: {}", std::fs::read_to_string(&s.log).unwrap()));
            }
            assert!(Instant::now() < until, "serve did not start in time");
        }
    }

    fn log(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap()
    }
}

impl Serve {
    /// Ends it, as dropping it does, and fails when a process of its directory is left or its
    /// port still listens.
    fn end(mut self) {
        if let Err(e) = self.stop() {
            panic!("{e}");
        }
    }

    /// Ends and reaps the child, whatever else fails; once it served (or while it still runs)
    /// ends its sidecars and harnesses first (the end file) and waits for them and its port.
    /// What is left, or a listing that failed, is the error; it never panics. Run again, it
    /// does nothing.
    fn stop(&mut self) -> Result<(), String> {
        if self.stopped {
            return Ok(());
        }
        self.stopped = true;
        let running = matches!(self.child.try_wait(), Ok(None));
        let end = workriver::dev::end_file(&self.data);
        if self.serving || running {
            // A directory that is not there has no sidecar to end: not an error here.
            let _ = std::fs::write(&end, b"");
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if !(self.serving || running) {
            return Ok(());
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        let r = loop {
            let left = match listing(&self.data) {
                Ok(left) => left,
                Err(e) => break Err(e),
            };
            let open = self.port != 0 && listens(self.port);
            if left.is_empty() && !open {
                break Ok(());
            }
            if Instant::now() >= deadline {
                break Err(format!("left after serve: {left:?}, listening on {}: {open}", self.port));
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let _ = std::fs::remove_file(&end);
        r
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        if let Err(e) = self.stop() {
            eprintln!("serve on {}: {e}", self.data.display());
        }
    }
}

/// The sidecars and harnesses of `data` still running ([`node::procs::left`]): what a stopped
/// daemon must not leave. A directory that cannot be read is a failure, never an empty list.
fn left(data: &Path) -> Vec<String> {
    listing(data).unwrap_or_else(|e| panic!("{e}"))
}

/// [`left`], or why it could not be read.
fn listing(data: &Path) -> Result<Vec<String>, String> {
    node::procs::left(data)
}

fn listens(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_err()
}

/// `seed`, and what it reported.
fn seed(data: &Path, profile: &str, seed: u64) -> serde_json::Value {
    let out = Command::new(EXE).args(["seed", "--data"]).arg(data).args(["--profile", profile, "--seed", &seed.to_string()]).output().unwrap();
    assert!(out.status.success(), "seed {profile}: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

/// A read-only connection to a data directory's store (while `serve` may be running).
fn peek(data: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open_with_flags(data.join("workriver.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn one<T: rusqlite::types::FromSql>(c: &rusqlite::Connection, sql: &str) -> T {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// The store of a stopped data directory, with the user's caller over `facts`.
fn open(data: &Path) -> (workriver::ids::MachineId, Sqlite) {
    let me = workriver::dev::machine_of(data).unwrap().expect("a data directory names its machine");
    let b = Sqlite::open(&data.join("workriver.sqlite"), &me, &workriver::dev::schema()).unwrap();
    (me, b)
}

fn user<'a>(b: &Sqlite, me: &workriver::ids::MachineId, facts: &'a TestFacts) -> Caller<'a, Sqlite> {
    let secret = access::standing(b, me, Standing::User).unwrap();
    Caller::new(access::authenticate(b, secret.expose()).unwrap(), Connection::default(), facts)
}

/// A data directory not made yet: `serve` makes it.
fn private(data: &Path) -> PathBuf {
    data.join("data")
}

// ---- serve ------------------------------------------------------------------------------

#[test]
fn serve_holds_the_data_directory_and_a_second_serve_is_refused() {
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    let first = Serve::start(&data).unwrap();
    // The directory is the daemon's alone: private, and locked against a second daemon.
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
    let second = Serve::start(&data).err().expect("a second serve on the same directory is refused");
    assert!(second.contains("another daemon"), "{second}");
    // The first still serves.
    assert!(first.child.id() > 0 && listens(first.port));
    first.end();
    // Once it is stopped, the directory can be served again.
    Serve::start(&data).unwrap().end();
}

/// `status` names the start that serves (client.md 3): two starts on one directory and one port
/// have two tags, each the one `status` gives while it serves.
#[test]
fn status_tells_one_start_from_the_next() {
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    let port = free_port();
    let tag = || -> String {
        let out = Command::new(EXE).args(["status", "--data"]).arg(&data).output().unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        v["instance"].as_str().unwrap().to_string()
    };
    let first = Serve::on(&data, port, &[]).unwrap();
    let a = tag();
    first.end();
    let second = Serve::on(&data, port, &[]).unwrap();
    let b = tag();
    second.end();
    assert!(a.len() == 32 && b.len() == 32 && a != b, "{a} {b}");
}

/// A start's record is invalid until that start writes it (client.md 3): while a second start
/// on the same directory and port holds the lock and does not serve yet (here, held in the
/// login shell it reads PATH from), `status` says it is starting and names no port and no tag,
/// never the first start's; once it serves, its own tag.
#[test]
fn status_names_no_earlier_start_while_the_next_one_starts() {
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    let port = free_port();
    let status = || -> serde_json::Value {
        let out = Command::new(EXE).args(["status", "--data"]).arg(&data).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let first = Serve::on(&data, port, &[]).unwrap();
    let a = status()["instance"].as_str().unwrap().to_string();
    first.end();
    // A login shell that says it was entered, then waits for the test.
    let (entered, go) = (tmp.path().join("entered"), tmp.path().join("go"));
    let shell = tmp.path().join("login-sh");
    std::fs::write(&shell, "#!/bin/sh\ntouch \"$ENTERED\"\nwhile [ ! -f \"$GO\" ]; do /bin/sleep 0.05; done\nexec /bin/sh -c \"$3\"\n").unwrap();
    std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let env = [("SHELL", shell.to_str().unwrap().to_string()), ("ENTERED", entered.to_str().unwrap().to_string()), ("GO", go.to_str().unwrap().to_string())];
    let second = {
        let (data, env) = (data.clone(), env.clone());
        std::thread::spawn(move || Serve::on(&data, port, &env.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>()))
    };
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while !entered.exists() {
        assert!(std::time::Instant::now() < until, "the second start never read its login shell");
        std::thread::sleep(Duration::from_millis(10));
    }
    let early = status();
    std::fs::write(&go, "").unwrap();
    let second = second.join().unwrap().unwrap();
    let late = status();
    second.end();
    assert_eq!((early["serving"].clone(), early["starting"].clone(), early["address"].clone(), early["instance"].clone()), (serde_json::json!(false), serde_json::json!(true), serde_json::Value::Null, serde_json::Value::Null), "{early}");
    let b = late["instance"].as_str().unwrap();
    assert!(late["serving"] == serde_json::json!(true) && late["starting"] == serde_json::json!(false) && b != a, "{late}");
}

/// `status` never makes a start fail (client.md 3: the client asks for it while it starts the
/// daemon): with two threads asking what a directory says of its daemon as fast as they can,
/// before each start's claim and all through it, every start on a fresh directory serves; and
/// while it serves, `status` says so.
#[test]
fn status_in_a_tight_loop_never_makes_a_start_fail() {
    let tmp = TempDir::new().unwrap();
    for n in 0..24 {
        let base = tmp.path().join(n.to_string());
        std::fs::create_dir(&base).unwrap();
        let data = private(&base);
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let askers: Vec<_> = (0..2)
            .map(|_| {
                let (data, stop) = (data.clone(), Arc::clone(&stop));
                std::thread::spawn(move || {
                    let mut asked = 0u64;
                    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                        // The directory may not be there yet, or be being made.
                        let _ = workriver::dev::user::daemon(&data);
                        asked += 1;
                    }
                    asked
                })
            })
            .collect();
        // Asked before the start's claim as well as during it.
        std::thread::sleep(Duration::from_millis(20));
        let served = Serve::start(&data);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let asked: u64 = askers.into_iter().map(|a| a.join().unwrap()).sum();
        let served = served.unwrap_or_else(|e| panic!("start {n} failed while status was asked {asked} times: {e}"));
        assert!(matches!(workriver::dev::user::daemon(&data).unwrap(), workriver::dev::user::Daemon::Serving { port, .. } if port == served.port));
        served.end();
        assert_eq!(workriver::dev::user::daemon(&data).unwrap(), workriver::dev::user::Daemon::None);
    }
}

#[test]
fn a_new_directory_takes_the_page_machines_role() {
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    Serve::start(&data).unwrap().end();
    let hub = {
        let (me, b) = open(&data);
        let hub = b.read(|v| projects::newest_hub(&b, v)).unwrap().expect("the page machine's role is taken");
        assert_eq!(hub.machine, me, "this machine holds it");
        assert_eq!(hub.how, How::First);
        hub
    };
    // Served again, it keeps the role: no second claim.
    Serve::start(&data).unwrap().end();
    let (_, b) = open(&data);
    let again = b.read(|v| projects::newest_hub(&b, v)).unwrap().unwrap();
    assert_eq!((again.id, again.n), (hub.id, hub.n));
    assert_eq!(one::<i64>(&peek(&data), "SELECT COUNT(*) FROM hub"), 1);
}

/// A project added by the user to a stopped data directory: its manager is what the daemon
/// starts when it starts.
fn add_project(data: &Path) {
    let (me, b) = open(data);
    let facts = TestFacts::default();
    let user = user(&b, &me, &facts);
    let hub = b.read(|v| projects::newest_hub(&b, v)).unwrap().unwrap();
    let page = PageMachine { n: hub.n, machine: hub.machine };
    let here = Here { me: me.clone(), service_runs: true, remembered: Box::new(move |_| Ok(Some(page.clone()))) };
    let new = NewProject { title: "harbor".into(), manager: Model { harness: "claude".into(), model: None }, lead: Model { harness: "codex".into(), model: None }, approvals: Approvals::Ask };
    projects::add_project(&b, &here, &user, &new).unwrap();
}

/// The manager's id, once its row is `idle`.
fn manager_up(data: &Path, serve: &Serve) -> String {
    let c = peek(data);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let row: Option<(String, String, Option<String>)> = c.query_row("SELECT id, state, start_error FROM agent WHERE role = 'manager'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).ok();
        if let Some((id, state, _)) = &row
            && state == "idle"
        {
            return id.clone();
        }
        if Instant::now() >= deadline {
            panic!("the manager did not come up: {row:?}\n{}", serve.log());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_fake_agent_starts_and_its_sidecar_connects() {
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    Serve::start(&data).unwrap().end();
    add_project(&data);
    let serve = Serve::start(&data).unwrap();
    let id = manager_up(&data, &serve);
    // Its sidecar connected and wrote its output: the state it reported is in the file.
    let output = data.join("agents").join(&id).join("output.sqlite");
    let states: i64 = rusqlite::Connection::open_with_flags(&output, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap().query_row("SELECT COUNT(*) FROM event WHERE kind = 'state'", [], |r| r.get(0)).unwrap();
    assert!(states > 0, "no state in {}", output.display());
    serve.end();
    assert!(left(&data).is_empty());
}

#[test]
fn serve_on_port_0_tells_its_sidecars_the_port_it_took() {
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    Serve::start(&data).unwrap().end();
    add_project(&data);
    let serve = Serve::on(&data, 0, &[]).unwrap();
    assert!(serve.port != 0 && listens(serve.port));
    let id = manager_up(&data, &serve);
    // The sidecar connected (the manager is up), to the port in its launch settings.
    let launch = std::fs::read_to_string(data.join("agents").join(&id).join("launch.json")).unwrap();
    assert!(launch.contains(&format!("127.0.0.1:{}/", serve.port)), "{launch}");
}

#[test]
fn a_start_that_loses_the_directory_changes_nothing_in_it() {
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    // The directory's lock held, as a daemon holds it, and no machine named yet.
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(&data).unwrap();
    let held = std::fs::File::options().write(true).create(true).truncate(false).open(data.join("lock")).unwrap();
    held.try_lock().unwrap();
    let names = || -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&data).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    };
    let refused = Serve::start(&data).err().expect("a second start is refused");
    assert!(refused.contains("another daemon"), "{refused}");
    let out = Command::new(EXE).args(["seed", "--data"]).arg(&data).args(["--profile", "demo"]).output().unwrap();
    assert!(!out.status.success());
    // Nothing written: no store, no machine named.
    assert_eq!(names(), vec!["lock".to_string()]);
    // Let go, the directory is served, and its machine named once.
    drop(held);
    Serve::start(&data).unwrap().end();
    let me = workriver::dev::machine_of(&data).unwrap().expect("named");
    Serve::start(&data).unwrap().end();
    assert_eq!(workriver::dev::machine_of(&data).unwrap(), Some(me));
}

#[test]
fn a_seeded_directory_moved_elsewhere_is_refused_with_one_line() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let moved = tmp.path().join("moved");
    std::fs::rename(&data, &moved).unwrap();
    // What the directory holds, each file with its size and time.
    let held = || -> Vec<(String, u64, std::time::SystemTime)> {
        let mut v: Vec<_> = std::fs::read_dir(&moved).unwrap().map(|e| e.unwrap()).map(|e| { let m = e.metadata().unwrap(); (e.file_name().to_string_lossy().into_owned(), m.len(), m.modified().unwrap()) }).collect();
        v.sort();
        v
    };
    let before = held();
    let port = free_port();
    let refused = Serve::on(&moved, port, &[]).err().expect("a moved seeded directory is refused");
    let line = refused.lines().filter(|l| l.contains("was seeded at")).collect::<Vec<_>>();
    assert_eq!(line.len(), 1, "{refused}");
    let made = std::fs::canonicalize(tmp.path()).unwrap().join("demo");
    assert!(line[0].contains(&made.display().to_string()) && line[0].contains("used where it was made"), "{refused}");
    // Nothing started, nothing listening, nothing written.
    assert!(left(&moved).is_empty() && !listens(port));
    assert_eq!(held(), before);
    // Back where it was made, it serves.
    std::fs::rename(&moved, &data).unwrap();
    Serve::start(&data).unwrap().end();
}

#[test]
fn a_serve_that_never_says_it_serves_is_ended_by_its_guard() {
    // A child that lives and says nothing, and tells its pid; its start time is read while it
    // surely runs (well before the deadline), so that its end is shown by pid and start time.
    // Once with the directory there, once before it is made.
    for made in [true, false] {
        let tmp = TempDir::new().unwrap();
        let data = tmp.path().join("quiet");
        if made {
            std::fs::create_dir(&data).unwrap();
        }
        let told = tmp.path().join("pid");
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c").arg("echo $$ > \"$1.part\" && mv \"$1.part\" \"$1\" && exec /bin/sleep 30").arg("sh").arg(&told);
        let log = tmp.path().join("quiet.log");
        let watched = std::thread::spawn({
            let told = told.clone();
            move || -> Option<(u32, u64)> {
                let until = Instant::now() + Duration::from_millis(1500);
                while Instant::now() < until {
                    if let Some(pid) = std::fs::read_to_string(&told).ok().and_then(|t| t.trim().parse().ok()) {
                        return workriver_sidecar::process::start(pid).map(|start| (pid, start));
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                None
            }
        });
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Serve::spawn(cmd, &data, 0, &log, Duration::from_secs(2)).map(|_| ())));
        assert!(r.is_err(), "the deadline is a failure");
        let (pid, start) = watched.join().unwrap().expect("the child told its pid while it ran");
        assert!(!node::procs::alive(pid, start), "made {made}: the guard left its child {pid} running");
        assert!(left(&data).is_empty(), "made {made}: {:?}", left(&data));
    }
}

/// The check sees what it is to see: an instance directory whose lock is held and whose
/// harness record names a process that runs, as a running sidecar and harness leave it.
#[test]
fn the_check_sees_a_held_sidecar_and_a_live_harness() {
    use std::os::unix::fs::DirBuilderExt;
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    let dir = data.join("agents").join(<workriver::ids::AgentId as workriver::ids::Fresh>::new().as_str());
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).unwrap();
    assert!(left(&data).is_empty(), "{:?}", left(&data));
    let mut child = Command::new("/bin/sleep").arg("15").spawn().unwrap();
    let start = workriver_sidecar::process::start(child.id()).expect("a child that runs has a start");
    let record = workriver_sidecar::launch::HarnessFile { generation: 1, pid: Some(child.id()), start: Some(start), pgid: None, sid: None, boot: Some(workriver_sidecar::process::boot().unwrap()) };
    std::fs::write(dir.join(workriver_sidecar::launch::HARNESS_FILE), serde_json::to_vec(&record).unwrap()).unwrap();
    let held = workriver_sidecar::host::lock::try_once(&dir).unwrap();
    let seen = left(&data);
    drop(held);
    let after_lock = left(&data);
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(after_lock.len(), 1, "{after_lock:?}");
    assert!(left(&data).is_empty(), "{:?}", left(&data));
}

// ---- seed -------------------------------------------------------------------------------

/// One value of a row, by its type: a row is a list of them, so no separator in a text can
/// make two rows alike.
#[derive(Debug, PartialEq)]
enum Val {
    Null,
    Int(i64),
    Real(u64),
    Text(String),
    Blob(Vec<u8>),
}

/// Every synced row of a store (the tables with an owner), every row of every output file and
/// the machine the directory names, ids and times included, each table's rows in the order of
/// all their columns, under keys that cannot meet: `store/<table>`, `file/<agent>/<table>`,
/// `machine-file`. The data directory's own path, which the records name (the agents' places
/// are under it), is written `<data>`: two runs write two directories.
fn generated(data: &Path) -> BTreeMap<String, Vec<Vec<Val>>> {
    // As the records write it: one separator between parts, whatever the temporary
    // directory's own spelling (`$TMPDIR` may end in one).
    let at = data.components().collect::<PathBuf>().display().to_string();
    let dump = |c: &rusqlite::Connection, tables: &[String], prefix: &str, into: &mut BTreeMap<String, Vec<Vec<Val>>>| {
        for t in tables {
            let n = c.query_row(&format!("SELECT COUNT(*) FROM pragma_table_info('{t}')"), [], |r| r.get::<_, i64>(0)).unwrap() as usize;
            let order: Vec<String> = (1..=n).map(|i| i.to_string()).collect();
            let mut st = c.prepare(&format!("SELECT * FROM \"{t}\" ORDER BY {}", order.join(","))).unwrap();
            let rows = st
                .query_map([], |r| {
                    Ok((0..n)
                        .map(|i| match r.get_ref(i).unwrap() {
                            rusqlite::types::ValueRef::Null => Val::Null,
                            rusqlite::types::ValueRef::Integer(v) => Val::Int(v),
                            rusqlite::types::ValueRef::Real(v) => Val::Real(v.to_bits()),
                            rusqlite::types::ValueRef::Text(v) => Val::Text(String::from_utf8_lossy(v).replace(&at, "<data>")),
                            rusqlite::types::ValueRef::Blob(v) => Val::Blob(v.to_vec()),
                        })
                        .collect())
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            into.insert(format!("{prefix}{t}"), rows);
        }
    };
    let mut out = BTreeMap::new();
    let c = peek(data);
    let synced: Vec<String> = c
        .prepare("SELECT m.name FROM sqlite_master m WHERE m.type = 'table' AND EXISTS (SELECT 1 FROM pragma_table_info(m.name) p WHERE p.name = 'owner') ORDER BY m.name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(synced.len() > 20 && synced.iter().any(|t| t == "machine"), "{synced:?}");
    dump(&c, &synced, "store/", &mut out);
    let mut files: Vec<PathBuf> = std::fs::read_dir(data.join("agents")).unwrap().map(|e| e.unwrap().path()).filter(|p| node::procs::instance(p)).map(|p| p.join("output.sqlite")).collect();
    files.sort();
    for f in files {
        let c = rusqlite::Connection::open_with_flags(&f, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        // Every table but `meta`, which holds the file's own identity (random, made by the
        // sidecar crate's writer) and its format: not a row of the output.
        let tables: Vec<String> = c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name <> 'meta' ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        let name = f.parent().unwrap().file_name().unwrap().to_string_lossy().to_string();
        dump(&c, &tables, &format!("file/{name}/"), &mut out);
    }
    out.insert("machine-file".into(), vec![vec![Val::Text(std::fs::read_to_string(data.join("machine")).unwrap())]]);
    out
}

#[test]
fn seed_twice_with_one_seed_generates_the_same_rows() {
    let tmp = TempDir::new().unwrap();
    let (a, b, c) = (tmp.path().join("a"), tmp.path().join("b"), tmp.path().join("c"));
    seed(&a, "demo", 7);
    seed(&b, "demo", 7);
    seed(&c, "demo", 8);
    let (ga, gb, gc) = (generated(&a), generated(&b), generated(&c));
    let rows: usize = ga.values().map(Vec::len).sum();
    assert!(rows > 1000 && ga.keys().any(|k| k.ends_with("/event")) && ga["store/machine"].len() == 2, "{rows} rows");
    for (k, v) in &ga {
        assert_eq!(Some(v), gb.get(k), "{k} differs between two runs of one seed");
    }
    assert_eq!(ga.len(), gb.len());
    // The comparison can tell: another seed gives other rows.
    assert_ne!(ga, gc);
}

#[test]
fn the_comparison_of_two_runs_sees_one_changed_value_of_any_synced_table() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let before = generated(&data);
    assert_eq!(before, generated(&data));
    let writer = rusqlite::Connection::open(data.join("workriver.sqlite")).unwrap();
    // A machine's name, the machine table being one of the synced ones like any other.
    assert_eq!(writer.execute("UPDATE machine SET name = 'renamed' WHERE name = 'desk'", []).unwrap(), 1);
    assert_ne!(before, generated(&data), "a machine's name changed");
    // A text that would join two columns into the same words.
    let after = generated(&data);
    assert_eq!(writer.execute("UPDATE machine SET name = 'desk|x' WHERE name = 'renamed'", []).unwrap(), 1);
    assert_ne!(after, generated(&data));
}

/// What [`earlier_rows`] leaves out: the kinds of records the generator came to write after
/// the rows it pins were made, and the columns added since. A slice that adds a kind adds
/// its rows here (a whole table, or a filter on a table that existed) and its new columns;
/// the pinned digests never change.
const LATER_TABLES: &[&str] = &["todo"];
const LATER_COLUMNS: &[(&str, &str)] = &[
    ("intent", "size"),
    // An agent's and a project's machine as columns (data.md 2; services.md 11.3 step 1).
    ("agent", "machine_id"),
    ("project", "machine_id"),
];
const LATER_ROWS: &[(&str, &str)] = &[
    // A started to-do's draft, its record card and the card's place in the order.
    ("intent", "id NOT IN (SELECT intent_id FROM todo WHERE intent_id IS NOT NULL)"),
    ("message", "record_kind IS NOT 'todo'"),
    ("chat_order", "message_id NOT IN (SELECT id FROM message WHERE record_kind = 'todo')"),
    // Each machine's harnesses, which a blind review's worker is made with (T6a).
    ("machine_harness", "0"),
];

/// A digest of each synced table's rows (and of each output file's tables, by agent) of a
/// data directory, leaving out what [`LATER_TABLES`], [`LATER_COLUMNS`] and [`LATER_ROWS`]
/// name: the rows a profile had before those kinds were generated. The directory's path is
/// written `<data>`.
fn earlier_rows(data: &Path) -> BTreeMap<String, String> {
    use sha2::{Digest, Sha256};
    let at = data.components().collect::<PathBuf>().display().to_string();
    let digest = |c: &rusqlite::Connection, t: &str| -> String {
        let cols: Vec<String> = c
            .prepare(&format!("SELECT name FROM pragma_table_info('{t}') ORDER BY cid"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .filter(|n: &String| !LATER_COLUMNS.contains(&(t, n.as_str())))
            .collect();
        let filter: Vec<&str> = LATER_ROWS.iter().filter(|(x, _)| *x == t).map(|(_, f)| *f).collect();
        let filter = if filter.is_empty() { String::new() } else { format!(" WHERE {}", filter.join(" AND ")) };
        let list = cols.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", ");
        let mut st = c.prepare(&format!("SELECT {list} FROM \"{t}\"{filter}")).unwrap();
        let mut rows: Vec<Vec<u8>> = st
            .query_map([], |r| {
                let mut b = Vec::new();
                for i in 0..cols.len() {
                    let (tag, bytes): (u8, Vec<u8>) = match r.get_ref(i).unwrap() {
                        rusqlite::types::ValueRef::Null => (0, Vec::new()),
                        rusqlite::types::ValueRef::Integer(v) => (1, v.to_be_bytes().to_vec()),
                        rusqlite::types::ValueRef::Real(v) => (2, v.to_bits().to_be_bytes().to_vec()),
                        rusqlite::types::ValueRef::Text(v) => (3, String::from_utf8_lossy(v).replace(&at, "<data>").into_bytes()),
                        rusqlite::types::ValueRef::Blob(v) => (4, v.to_vec()),
                    };
                    b.push(tag);
                    b.extend((bytes.len() as u64).to_be_bytes());
                    b.extend(bytes);
                }
                Ok(b)
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        rows.sort();
        let mut h = Sha256::new();
        h.update(cols.join(",").as_bytes());
        for r in &rows {
            h.update((r.len() as u64).to_be_bytes());
            h.update(r);
        }
        format!("{} {}", rows.len(), h.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>())
    };
    let mut out = BTreeMap::new();
    let c = peek(data);
    let synced: Vec<String> = c
        .prepare("SELECT m.name FROM sqlite_master m WHERE m.type = 'table' AND EXISTS (SELECT 1 FROM pragma_table_info(m.name) p WHERE p.name = 'owner') ORDER BY m.name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for t in synced.iter().filter(|t| !LATER_TABLES.contains(&t.as_str())) {
        out.insert(format!("store/{t}"), digest(&c, t));
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(data.join("agents")).unwrap().map(|e| e.unwrap().path()).filter(|p| node::procs::instance(p)).map(|p| p.join("output.sqlite")).collect();
    files.sort();
    for f in files {
        let c = rusqlite::Connection::open_with_flags(&f, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        // `meta` holds the file's own identity, random: not a row of the output.
        let tables: Vec<String> = c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name <> 'meta' ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        let name = f.parent().unwrap().file_name().unwrap().to_string_lossy().to_string();
        for t in tables {
            out.insert(format!("file/{name}/{t}"), digest(&c, &t));
        }
    }
    out
}


/// The rows of `demo` seed 17 as the generator wrote them before it wrote to-dos (at
/// 4a86edf): [`earlier_rows`]' digest of each table and output file, by this same function
/// run on that tree. Pinned again once, for `message`, `chat_order` and `delivery`, when a
/// blind review's worker came to be made by T6a's one unit: its "Assigned to you" message is
/// written in the claim's unit, before the generator's own write of the worker's row, so the
/// two such messages of this profile take another id from the run's stream; compared row by
/// row with the generator before it, every other value of those three tables is the same.
const DEMO_17_BEFORE_TODOS: &[(&str, &str)] = &[
    ("file/019b76df-1027-7006-9c85-649b41efeb30/action", "5 9ad79003ad24aed70514d64485db0b3fca6ddeeea7e7eb94842d0ab56aaa3c92"),
    ("file/019b76df-1027-7006-9c85-649b41efeb30/event", "77 cd64947a31a9a10306555b09a89d016d17c5129dba7a0d53025edfbe64c898f7"),
    ("file/019b76df-1027-7006-9c85-649b41efeb30/sqlite_sequence", "1 4e387af2c336d47abd9f4c58c9182cd7b89b5a0b204606c886494fcb0a004d23"),
    ("file/019b76e3-5ea2-7008-b8fc-45bd26158ada/action", "5 9a9700a3d2941df12857cec3607b6be55fee088dc8169a95e36d4a625c89ddbb"),
    ("file/019b76e3-5ea2-7008-b8fc-45bd26158ada/event", "75 cc215c291525b3231455ac318b15809837a9f8bb5d34351ce8a45e820de3d7b6"),
    ("file/019b76e3-5ea2-7008-b8fc-45bd26158ada/sqlite_sequence", "1 0efaa76dc465553484f06a0dfcf52ed8f455fac0614b72cf7180763348ab90b7"),
    ("file/019b7724-5759-7002-9d04-e3fc8a498873/action", "7 41f0081d18d0e05662a6e6d710e63f407f4225caa614a7a940fbc1e951510d45"),
    ("file/019b7724-5759-7002-9d04-e3fc8a498873/event", "91 9f3af0751f17dd0f7e8d733766f305d011f26c3345fc9d2099b4a9f79941985f"),
    ("file/019b7724-5759-7002-9d04-e3fc8a498873/sqlite_sequence", "1 a76b6616087b4e6e3e5a40b890f675fa090290bf82cb44576e6d58ebea248e6c"),
    ("file/019b888c-5e60-7002-88fc-e62ab679dc35/action", "8 e51e9bf6946e58f7bc6a873716f4f2c906c28640364305d40adbc15dca826d21"),
    ("file/019b888c-5e60-7002-88fc-e62ab679dc35/event", "118 27c4aae16913358d3596a558044e3e018f65e69341a2a3a76ba4057e3f0350fc"),
    ("file/019b888c-5e60-7002-88fc-e62ab679dc35/sqlite_sequence", "1 5eb1bf3c7e2be8a7381095e4512f00c32014e9c7d80470ada69cfa398d8fd1b9"),
    ("file/019b888c-5e60-7006-a71d-5e55cf691525/action", "5 557b32ae94be9f915c9ece3543f713df37c99e78d621955d129346f0824ceaed"),
    ("file/019b888c-5e60-7006-a71d-5e55cf691525/event", "80 fe87dc22674789c7c57470804623ff9c635838fe0d5a9846ea33f37eb1fd4135"),
    ("file/019b888c-5e60-7006-a71d-5e55cf691525/sqlite_sequence", "1 164ae874403ec54898a3e4632b2437b6fbb607b2605c6c43d13e327a96ca1a0b"),
    ("file/019b9164-84d9-7002-8ba7-be66fd6d3d9e/action", "8 d0246e3b2f0ec84c9c2515c650978d93779879028b112d3e6fd02c800a81cd2b"),
    ("file/019b9164-84d9-7002-8ba7-be66fd6d3d9e/event", "121 d1e83ac52169c1acf4f29f103aaa35c670a987d6e328ca2bc3161910043682eb"),
    ("file/019b9164-84d9-7002-8ba7-be66fd6d3d9e/sqlite_sequence", "1 0539f31744736ebd8002e61b7ab5318c0b1872ac87d7e308150e8760576279d7"),
    ("file/019b9164-84d9-7006-a657-dd100db356f6/action", "5 95238511ec5cb54a4edebd09ebd7f533a567a1f63eac71a0c4e225cd2469ea9b"),
    ("file/019b9164-84d9-7006-a657-dd100db356f6/event", "78 0e042a27726bb057bb46a450b7531077da6470f49c5c0da4468159ead531ca04"),
    ("file/019b9164-84d9-7006-a657-dd100db356f6/sqlite_sequence", "1 39316f6b0799356f0362ed3b91a12162892cd099cd645ac75e4f337382721785"),
    ("store/agent", "30 d76756860f3cb35d84c7681cd51bcdcb69353016b6b48bf05cada7f107f6421b"),
    ("store/chat_order", "400 2bf3ee312a152729a934d65db018dca1bcf6de681add2f46f45e6fa288908f60"),
    ("store/chat_read", "2 5546d4e50984ba0313e88ad9afa56facdbffb79652ab7e17ad78f0962f26af96"),
    ("store/counter", "3 1e16989375c0bd56cc8042530abe920052d15be6fff2487a056d7b9b140e13a4"),
    ("store/delivery", "155 8921c0d89788d8b59ce8c692a60fa3a9577e0f01e90414982e3c59df6374e193"),
    ("store/delivery_attempt", "0 b874ab03a84f31a14fd2b9edef5929b73af4db777eca364c575869bc60846564"),
    ("store/delivery_seen", "3 a12134cd203c0fbcf9eb48c2f2cdd8e00eb6abe69a77587c0426050c89b40817"),
    ("store/evidence", "16 b8eabb075570df113c87a174a3115b1bf8f8e33b0a906e8ea7d296c1787df362"),
    ("store/finding", "50 b88f3f337379a32e88fe99bd93e77b28e9c3ed139377e7b78b7c98a2ddc92913"),
    ("store/hub", "1 d3e7f300e6c3328eb35505ec90eae46d0334995e926a8861b0ce07a174af2145"),
    ("store/intent", "8 0cd880d28aef24cccf147bfb04df344b03907efa5ed366c9dfd950926cecce57"),
    ("store/line", "14 544561f08c72977280948e6356c40edad69d58abc0c74e791e44b7a38d7a9423"),
    ("store/machine", "2 85865b680d1463f7f7ba935e34e9a4356456ad65172b2ea7287e1abdbd2cef07"),
    ("store/machine_harness", "0 39b868d46a8d660cf7d9b92e5e10a73326f1dbfec1b994e634554bb45e786d3d"),
    ("store/merge", "4 959c78dedb011cdd53913fa7a0c7a179695b57d07a4a51b455fae0c9292391af"),
    ("store/merge_request", "4 8f19b2038abc92d0d239f21744504f115f83bd49f2bdc771ec1e30729d6c5c7d"),
    ("store/merge_result", "4 476289c911696b625eb7d993d5709bc9c73943ce6083f459df9cea180056923b"),
    ("store/message", "400 a767e341e63c58c430ded751a067dc36f452e6b36a98dad5e5520ba2861d28ec"),
    ("store/note", "0 df4d546d31418fc94545cdadce8fde450a536ebcd0027bd2b72171417fef7359"),
    ("store/project", "2 c15735a6a3fbf11ba4a81fc646d61a56162fdfe4a94e0f2028da893ec6b46d8b"),
    ("store/project_machine", "0 8ed4cff40eeddf5051e1a558568a1b17968d1fe993de0b3732ce6dc6f20065c7"),
    ("store/reminder", "0 23ccd2ce88b0c112bc591c02a555790367016b7ee1b7e649401aaf643ace0fdf"),
    ("store/repository", "5 02737d904b949f340628b7f3fa55edb2ec6fe4b1b1f91a379a7a8e2706aa7652"),
    ("store/task", "60 c777a4358564bac68f56a94c95b01e2f3a1e876cbc231d8abba8d7910ff15bcc"),
    ("store/task_dep", "28 a43394a23e116853853287dab306dfa073278acfd0e60bf558eb7d752efca092"),
    ("store/team", "6 7e5305e56b5fb6c3020d006615614ad7765eb2a702f6a179dfc4e9b8e525740d"),
];

/// A kind added to the generator moves no row of the kinds before it (the module's rule):
/// `demo` seed 17 has the rows it had before the to-dos, beside the to-dos' own.
#[test]
fn a_kind_added_to_the_generator_moves_no_earlier_row() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 17);
    let now = earlier_rows(&data);
    let before: BTreeMap<String, String> = DEMO_17_BEFORE_TODOS.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let differ: Vec<String> = before.keys().chain(now.keys()).collect::<std::collections::BTreeSet<_>>().into_iter().filter(|k| before.get(*k) != now.get(*k)).map(|k| format!("{k}: {:?} then, {:?} now", before.get(k), now.get(k))).collect();
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    // The to-dos are there beside them, with their drafts and cards.
    let c = peek(&data);
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM todo"), 9);
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM message WHERE record_kind = 'todo'"), 2);
}

/// The shapes perf.md 1 asks of a profile, for A0's tables: the one check of a profile's
/// shape, given the numbers to meet.
struct Shape {
    projects: usize,
    machines: usize,
    intents: usize,
    lines: usize,
    tasks: usize,
    findings: usize,
    messages: usize,
    agents: usize,
    /// The longest channel at least, then the next ones each over.
    longest_channel: usize,
    channels_over: (usize, usize),
    longest_thread: usize,
    threads_over: (usize, usize),
    /// Hundredths of the messages that are 2 to 20 KB.
    long_messages: usize,
    live: usize,
    live_agents: usize,
    needing_you: usize,
    /// Lines, tasks and findings of the largest intent.
    large: Option<(usize, usize, usize)>,
    /// The to-dos: open, archived, started.
    todos: (usize, usize, usize),
    /// The days from the first message to the last, at most.
    days: u64,
}

/// The year of perf.md 1, its numbers written here: never read from the generator's profile.
const YEAR: Shape = Shape {
    projects: 6,
    machines: 4,
    intents: 1500,
    lines: 3500,
    tasks: 30_000,
    findings: 45_000,
    messages: 500_000,
    agents: 12_000,
    longest_channel: 60_000,
    channels_over: (5, 10_000),
    longest_thread: 800,
    threads_over: (20, 300),
    long_messages: 5,
    live: 60,
    live_agents: 200,
    needing_you: 30,
    large: Some((120, 1500, 4000)),
    // perf.md names none: the generator's own numbers (profile.rs).
    todos: (120, 60, 20),
    // 26 times today's two weeks.
    days: 364,
};

impl Shape {
    /// What a profile declares, as the generator's parameters say: for a profile perf.md gives
    /// no numbers to (the year scaled down), whose check is only that the generator does what
    /// it is asked, on the year's shapes. DERIVED from the profile under test, so it cannot
    /// catch a change of the profile itself: [`YEAR`] does.
    fn declared(p: &Profile) -> Shape {
        Shape {
            projects: p.projects,
            machines: p.machines,
            intents: p.intents,
            lines: p.lines,
            tasks: p.tasks,
            findings: p.findings,
            messages: p.messages,
            agents: p.agents,
            longest_channel: p.long_channels[0],
            channels_over: (p.long_channels.len() - 1, p.long_channels[1..].iter().copied().min().unwrap_or(0).saturating_sub(1)),
            longest_thread: p.long_threads[0],
            threads_over: (p.long_threads.len() - 1, p.long_threads[1..].iter().copied().min().unwrap_or(0).saturating_sub(1)),
            long_messages: p.long_messages,
            live: p.live,
            live_agents: p.live_agents,
            needing_you: p.needing_you,
            large: p.large,
            todos: (p.open_todos, p.archived_todos, p.started_todos),
            days: p.days,
        }
    }
}

/// The counts and shapes of `want` in the seeded directory `data`.
fn has_shape(data: &Path, want: &Shape) {
    let c = peek(data);
    let n = |sql: &str| one::<i64>(&c, sql) as usize;
    let list = |sql: &str| -> Vec<usize> { c.prepare(sql).unwrap().query_map([], |r| r.get::<_, i64>(0)).unwrap().map(|x| x.unwrap() as usize).collect() };
    // The counts.
    assert_eq!(n("SELECT COUNT(*) FROM project"), want.projects);
    assert_eq!(n("SELECT COUNT(*) FROM machine"), want.machines);
    // The intents and messages perf.md counts; a started to-do's draft and card come beside
    // them (`todos` below).
    assert_eq!(n("SELECT COUNT(*) FROM intent"), want.intents + want.todos.2);
    assert_eq!(n("SELECT COUNT(*) FROM intent WHERE id NOT IN (SELECT intent_id FROM todo WHERE intent_id IS NOT NULL)"), want.intents);
    assert_eq!(n("SELECT COUNT(*) FROM line"), want.lines);
    assert_eq!(n("SELECT COUNT(*) FROM task"), want.tasks);
    assert_eq!(n("SELECT COUNT(*) FROM finding"), want.findings);
    assert_eq!(n("SELECT COUNT(*) FROM message"), want.messages + want.todos.2);
    assert_eq!(n("SELECT COUNT(*) FROM message WHERE record_kind IS NOT 'todo'"), want.messages);
    assert_eq!(n("SELECT COUNT(*) FROM agent"), want.agents);
    // Long channels and threads, the longest first.
    let (more, over) = want.channels_over;
    let channels = list(&format!("SELECT COUNT(*) AS k FROM chat_order WHERE intent_id <> '' AND thread_root = '' GROUP BY intent_id ORDER BY k DESC LIMIT {}", more + 1));
    assert!(channels.len() == more + 1 && channels[0] >= want.longest_channel && channels[1..].iter().all(|k| *k > over), "channels {channels:?}");
    let (more, over) = want.threads_over;
    let threads = list(&format!("SELECT COUNT(*) AS k FROM chat_order WHERE thread_root <> '' GROUP BY thread_root ORDER BY k DESC LIMIT {}", more + 1));
    assert!(threads.len() == more + 1 && threads[0] >= want.longest_thread && threads[1..].iter().all(|k| *k > over), "threads {threads:?}");
    // Long messages (2 to 20 KB): their share, within a point.
    let long = n("SELECT COUNT(*) FROM message WHERE length(text) BETWEEN 2048 AND 20480");
    let share = long as f64 * 100.0 / want.messages as f64;
    assert!((share - want.long_messages as f64).abs() <= 1.0, "{long} long messages: {share:.2}%");
    // Many at once: the intents under way, on every machine they can be, the live agent rows,
    // the intents with a gate waiting for the user.
    assert_eq!(n("SELECT COUNT(*) FROM intent WHERE state = 'delegated'"), want.live);
    assert_eq!(n("SELECT COUNT(DISTINCT machine_id) FROM intent WHERE state = 'delegated'"), want.live.min(want.machines));
    assert_eq!(n("SELECT COUNT(*) FROM agent WHERE state <> 'closed'"), want.live_agents);
    assert_eq!(n("SELECT COUNT(DISTINCT intent_id) FROM task WHERE kind = 'gate' AND state = 'waiting'"), want.needing_you);
    // The large intent.
    if let Some(large) = want.large {
        let have: (i64, i64, i64) = c
            .query_row(
                "SELECT (SELECT COUNT(*) FROM line l WHERE l.intent_id = i.id), (SELECT COUNT(*) FROM task t WHERE t.intent_id = i.id),
                        (SELECT COUNT(*) FROM finding f JOIN task t ON t.id = f.task_id WHERE t.intent_id = i.id)
                 FROM intent i ORDER BY 2 DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((have.0 as usize, have.1 as usize, have.2 as usize), large);
    }
    // The to-dos in each state; a started one names a draft of its title, with its card.
    let todos = (n("SELECT COUNT(*) FROM todo WHERE state = 'open'"), n("SELECT COUNT(*) FROM todo WHERE state = 'archived'"), n("SELECT COUNT(*) FROM todo WHERE state = 'started'"));
    assert_eq!(todos, want.todos);
    let begun = n("SELECT COUNT(*) FROM todo t JOIN intent i ON i.id = t.intent_id AND i.title = t.title AND i.state = 'draft' AND i.size IS t.size
                   WHERE t.state = 'started' AND EXISTS (SELECT 1 FROM message m WHERE m.record_kind = 'todo' AND m.record_id = t.id AND coalesce(m.intent_id, '') = '')");
    assert_eq!(begun, want.todos.2);
    has_days(data, want.days);
}

/// The records span the profile's days: from the first message to the last, at most that
/// many and more than nine tenths of them.
fn has_days(data: &Path, days: u64) {
    let c = peek(data);
    let (first, last): (String, String) = c.query_row("SELECT MIN(created_at), MAX(created_at) FROM message", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let t = |s: &str| humantime::parse_rfc3339(s).unwrap();
    let span = t(&last).duration_since(t(&first)).unwrap().as_secs_f64() / 86_400.0;
    assert!(span <= days as f64 && span > days as f64 * 0.9, "{span:.2} days from {first} to {last}, for {days}");
}

/// The year itself takes minutes in a release build and about an hour in a debug one: run it
/// with `cargo test --release -p workriver --test dev -- --ignored seed_year_has_perfs_shapes`.
/// The default suite runs the same generator and the same check on the year scaled down.
#[test]
#[ignore = "the year profile: run in a release build (see the comment)"]
fn seed_year_has_perfs_shapes() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("year");
    let report = seed(&data, "year", 1);
    has_shape(&data, &YEAR);
    eprintln!("year: {report}");
}

#[test]
fn seed_year_scaled_down_has_perfs_shapes() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("year-10");
    seed(&data, "year/10", 1);
    has_shape(&data, &Shape::declared(&profile::named("year/10").unwrap()));
}

/// The demo's to-dos, for the page: some in each state, sizes on to-dos and intents, a
/// restored one among the open ones, the order not the order they were added in.
#[test]
fn the_demo_has_to_dos_in_each_state_and_sizes() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let c = peek(&data);
    let n = |sql: &str| one::<i64>(&c, sql);
    for (state, want) in [("open", 5), ("archived", 2), ("started", 2)] {
        assert_eq!(n(&format!("SELECT COUNT(*) FROM todo WHERE state = '{state}'")), want, "{state}");
    }
    assert!(n("SELECT COUNT(DISTINCT project_id) FROM todo WHERE state = 'open'") >= 2, "in every project");
    assert!(n("SELECT COUNT(DISTINCT size) FROM todo") == 3 && n("SELECT COUNT(*) FROM todo WHERE size IS NULL") > 0, "every size, and none");
    assert!(n("SELECT COUNT(DISTINCT size) FROM intent") == 3 && n("SELECT COUNT(*) FROM intent WHERE size IS NULL") > 0, "every size, and none");
    assert!(n("SELECT COUNT(*) FROM todo WHERE added_by = 'human'") > 0 && n("SELECT COUNT(*) FROM todo WHERE added_by <> 'human'") > 0, "by the user and by a manager");
    // Restored: open, last written after a later one was added.
    assert!(n("SELECT COUNT(*) FROM todo t WHERE t.state = 'open' AND EXISTS (SELECT 1 FROM todo u WHERE u.created_at > t.created_at AND u.rank < t.rank AND u.project_id = t.project_id AND u.state = 'open')") > 0, "an order that is not the order of adding");
}

#[test]
fn a_scale_that_cannot_keep_the_years_shapes_is_refused() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("year-1500");
    let out = Command::new(EXE).args(["seed", "--data"]).arg(&data).args(["--profile", "year/1500"]).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && said.contains("year/1500"), "{} {said}", out.status);
    // Refused before anything is made.
    assert!(!data.exists());
}

#[test]
fn every_seeded_row_is_in_its_writers_stream() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("small");
    seed(&data, "small", 3);
    let c = peek(&data);
    let page: String = std::fs::read_to_string(data.join("machine")).unwrap();
    // The team's machine of an intent; a row of a team's record must be on it.
    let team = "(SELECT machine_id FROM intent WHERE id = x.intent_id)";
    let of_task = "(SELECT i.machine_id FROM task t JOIN intent i ON i.id = t.intent_id WHERE t.id = x.task_id)";
    let agent_side = "(SELECT CASE WHEN a.role = 'manager' THEN 'hub' ELSE a.owner END FROM agent a WHERE a.id = x.agent_id)";
    // data.md 2, table by table: the stream each row must be in.
    let rules: Vec<(&str, String)> = vec![
        ("hub", "'hub'".into()),
        ("machine", "'hub'".into()),
        ("project", "'hub'".into()),
        ("repository", "'hub'".into()),
        ("project_machine", "'hub'".into()),
        ("intent", "'hub'".into()),
        ("todo", "'hub'".into()),
        ("merge", "'hub'".into()),
        ("chat_read", "'hub'".into()),
        ("team", team.into()),
        ("line", team.into()),
        ("task", team.into()),
        ("merge_request", team.into()),
        ("note", team.into()),
        ("task_dep", of_task.into()),
        ("evidence", of_task.into()),
        ("finding", of_task.into()),
        ("merge_result", "(SELECT i.machine_id FROM merge_request r JOIN intent i ON i.id = r.intent_id WHERE r.id = x.request_id)".into()),
        // Every agent's row, the manager's too, on the machine it runs on: a manager on the
        // page machine, a team's agents on the team's machine.
        ("agent", format!("CASE WHEN x.role = 'manager' THEN '{page}' ELSE {team} END")),
        // A delivery to a manager on P, to a teamlead or worker on its machine; its tries
        // with it.
        ("delivery", format!("COALESCE({agent_side}, CASE WHEN x.recipient = 'manager' THEN 'hub' ELSE {team} END)")),
        ("delivery_attempt", agent_side.into()),
        // The project channel ordered by P, an intent's channel by its team's machine (P while
        // it has none).
        ("chat_order", format!("CASE WHEN x.intent_id = '' THEN 'hub' ELSE COALESCE({team}, 'hub') END")),
        // A manager's or the user's words on P, a teamlead's or worker's on its machine, a
        // system message in the stream of the record it shows.
        (
            "message",
            format!(
                "CASE WHEN x.author = 'human' THEN 'hub'
                      WHEN x.author = 'system' THEN CASE WHEN x.record_kind IN ('merge', 'intent', 'todo', '') THEN 'hub' ELSE {team} END
                      ELSE (SELECT CASE WHEN a.role = 'manager' THEN 'hub' ELSE a.owner END FROM agent a WHERE a.id = x.author) END"
            ),
        ),
        // The arrival numbers in the stream of the deliveries they number; what a side has
        // arrived, by that side.
        ("counter", "x.owner".into()),
        ("delivery_seen", "x.owner".into()),
        ("machine_harness", "x.machine_id".into()),
        ("reminder", "x.owner".into()),
    ];
    let synced: Vec<String> = c
        .prepare("SELECT m.name FROM sqlite_master m WHERE m.type = 'table' AND EXISTS (SELECT 1 FROM pragma_table_info(m.name) p WHERE p.name = 'owner')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for t in &synced {
        assert!(rules.iter().any(|(r, _)| r == t), "no writer rule for table {t}");
    }
    let mut checked = 0;
    for (t, want) in &rules {
        let rows = one::<i64>(&c, &format!("SELECT COUNT(*) FROM \"{t}\""));
        let wrong: Vec<String> = c
            .prepare(&format!("SELECT x.owner || ' <> ' || COALESCE({want}, 'NULL') FROM \"{t}\" x WHERE x.owner IS NOT {want} LIMIT 5"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(wrong.is_empty(), "{t}: rows in the wrong stream: {wrong:?}");
        checked += rows;
    }
    // Both kinds of stream are written: P, the page machine's and the other machine's.
    let owners: i64 = one(&c, "SELECT COUNT(DISTINCT owner) FROM message");
    assert_eq!(owners, 3);
    // Every row a machine's or P's: what the packets of each stream carried.
    for stream in ["hub".to_string(), page.trim().to_string()] {
        assert!(one::<i64>(&c, &format!("SELECT COUNT(*) FROM agent WHERE owner = '{stream}'")) + one::<i64>(&c, &format!("SELECT COUNT(*) FROM intent WHERE owner = '{stream}'")) > 0);
    }
    assert!(checked > 5000, "{checked}");
    // Today's two weeks (perf.md 1).
    has_days(&data, 14);
}

#[test]
fn the_store_opens_what_seed_wrote() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 5);
    // The owners' reads read it.
    {
        let (me, b) = open(&data);
        let facts = TestFacts::default();
        let user = user(&b, &me, &facts);
        let projects = b.read(|v| Ok::<_, workriver_unit::Fault>(projects::open_projects(&b, v, &user))).unwrap().unwrap();
        assert_eq!(projects.len(), 2);
        let longest: String = one(&peek(&data), "SELECT intent_id FROM chat_order WHERE intent_id <> '' AND thread_root = '' GROUP BY intent_id ORDER BY COUNT(*) DESC LIMIT 1");
        let intent = IntentId::parse(&longest).unwrap();
        let shown = b.read(|v| workriver::work::intent(&b, v, &intent)).unwrap().expect("its intent");
        assert_eq!(shown.id, intent);
        let b = Arc::new(b);
        let chat = Chat::new(Arc::clone(&b), |b: &Sqlite, v: &workriver_store::View<'_>, i: &IntentId| workriver::work::team_of(b, v, i));
        let page = b
            .read(|v| {
                let scope = access::chat::scope(&*b, v, &user.principal(v).unwrap()).unwrap();
                Ok::<_, workriver_unit::Fault>(chat.read(v, &scope, Place { channel: Channel::Intent(intent.clone()), root: None }, None, 50, scope.hub.clone()).unwrap())
            })
            .unwrap();
        assert_eq!(page.messages.len(), 50);
        assert!(page.older.is_some());
    }
    // The daemon opens it, and serves.
    let serve = Serve::start(&data).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(listens(serve.port));
    serve.end();
}

/// `seed` with the file mode mask `mask` in its process.
fn seed_masked(data: &Path, profile: &str, seed: u64, mask: libc::mode_t) {
    let mut cmd = Command::new(EXE);
    cmd.args(["seed", "--data"]).arg(data).args(["--profile", profile, "--seed", &seed.to_string()]);
    masked(&mut cmd, mask);
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "seed {profile}: {}", String::from_utf8_lossy(&out.stderr));
}

fn masked(cmd: &mut Command, mask: libc::mode_t) {
    use std::os::unix::process::CommandExt;
    // SAFETY: umask touches nothing but the child's own mask, and is safe after a fork.
    unsafe {
        cmd.pre_exec(move || {
            libc::umask(mask);
            Ok(())
        })
    };
}

/// The agent rows not closed, grouped: (on this machine, role, state, generation, how many).
fn agents_now(data: &Path) -> Vec<(bool, String, String, i64, i64)> {
    let me = workriver::dev::machine_of(data).unwrap().unwrap();
    let c = peek(data);
    let mut st = c
        .prepare("SELECT owner = ?1, role, state, generation, COUNT(*) FROM agent WHERE state <> 'closed' GROUP BY 1, 2, 3, 4 ORDER BY 1 DESC, 2, 3, 4")
        .unwrap();
    st.query_map([me.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap().map(Result::unwrap).collect()
}

/// Every agent row whole, for telling whether any changed.
fn agent_rows(data: &Path) -> Vec<Vec<Val>> {
    let c = peek(data);
    let n = c.query_row("SELECT COUNT(*) FROM pragma_table_info('agent')", [], |r| r.get::<_, i64>(0)).unwrap() as usize;
    let mut st = c.prepare("SELECT * FROM agent ORDER BY id").unwrap();
    st.query_map([], |r| {
        Ok((0..n)
            .map(|i| match r.get_ref(i).unwrap() {
                rusqlite::types::ValueRef::Null => Val::Null,
                rusqlite::types::ValueRef::Integer(v) => Val::Int(v),
                rusqlite::types::ValueRef::Real(v) => Val::Real(v.to_bits()),
                rusqlite::types::ValueRef::Text(v) => Val::Text(String::from_utf8_lossy(v).into_owned()),
                rusqlite::types::ValueRef::Blob(v) => Val::Blob(v.to_vec()),
            })
            .collect())
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// What `serve` makes of the demo (`dev::seed::profile`, "After serve"): the page machine's
/// managers and live teamleads started again as generation 2, one teamlead at work on the
/// message its harness holds a turn open on, the others idle; its live workers stopped; the
/// other machine's agents as that machine's stream left them (two teamleads idle, a worker
/// working, one lost); twenty closed.
fn after_serve_on_demo() -> Vec<(bool, String, String, i64, i64)> {
    let row = |here: bool, role: &str, state: &str, generation: i64, n: i64| (here, role.to_string(), state.to_string(), generation, n);
    vec![
        row(true, "manager", "idle", 2, 2),
        row(true, "teamlead", "idle", 2, 1),
        row(true, "teamlead", "working", 2, 1),
        row(true, "worker", "stopped", 1, 2),
        row(false, "teamlead", "idle", 1, 2),
        row(false, "worker", "lost", 1, 1),
        row(false, "worker", "working", 1, 1),
    ]
}

/// A seeded directory is a daemon's directory after it stopped: `serve` on it does what the
/// product does at a start, and it succeeds, whatever the file mode mask the seed and the
/// daemon ran with; then nothing changes.
#[test]
fn serve_on_a_seeded_demo_starts_its_agents_again_and_settles() {
    for mask in [0o022, 0o077] {
        let tmp = TempDir::new().unwrap();
        let data = tmp.path().join("demo");
        seed_masked(&data, "demo", 1, mask);
        let mut cmd = Command::new(EXE);
        let port = free_port();
        cmd.args(["serve", "--data"]).arg(&data).args(["--port", &port.to_string()]).env("RUST_LOG", "info").env("WORKRIVER_USER", "1").env_remove("WORKRIVER_TOKEN");
        masked(&mut cmd, mask);
        let mut serve = Serve::spawn(cmd, &data, port, &tmp.path().join("serve.log"), Duration::from_secs(60)).unwrap();
        // The states it comes to, once the agents started again have taken what waited for
        // them (a second of no change to any row).
        let want = after_serve_on_demo();
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut rows = agent_rows(&data);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let now = agent_rows(&data);
            if now == rows && agents_now(&data) == want {
                break;
            }
            rows = now;
            assert!(Instant::now() < deadline, "mask {mask:o}: {:?}\n{}", agents_now(&data), serve.log());
        }
        assert_eq!(one::<i64>(&peek(&data), "SELECT COUNT(*) FROM agent WHERE state = 'closed'"), 20);
        // Settled: no agent row changes for five seconds more, nothing is refused or retried.
        std::thread::sleep(Duration::from_secs(5));
        assert!(rows == agent_rows(&data), "mask {mask:o}: an agent row changed\n{}", serve.log());
        let log = serve.log();
        assert!(!log.contains("WARN") && !log.contains("ERROR"), "mask {mask:o}:\n{log}");
        // The daemon runs, with a sidecar and a harness for each of the four agents it started.
        assert!(matches!(serve.child.try_wait(), Ok(None)), "the daemon runs");
        assert_eq!(left(&data).len(), 8, "{:?}", left(&data));
        serve.end();
    }
}

/// The user's marker is consumed by the one process it was given to (page.md 21.2 rule 2
/// point 3): `serve` on a seeded demo, started with the marker and a stray `WORKRIVER_*`,
/// removes both from its own environment before it starts anything. Each process tells its
/// own environment's names (none is read from another process): the login shell `serve`
/// reads PATH from (a child of the daemon, so the daemon's environment as it starts
/// children) holds no `WORKRIVER_*`; a sidecar exactly its two tokens and the agent's marker;
/// a harness exactly its token, the marker, `WORKRIVER_HOME` and `WORKRIVER_PORT`.
#[test]
fn the_users_marker_reaches_no_process_serve_starts() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let names = tmp.path().join("names");
    std::fs::create_dir(&names).unwrap();
    // A login shell that tells its environment's names, then does what it was asked.
    let shell = tmp.path().join("login-shell");
    std::fs::write(&shell, "#!/bin/sh\nenv | sed 's/=.*//' > \"$FAKE_ENV_NAMES/login-$$.part\" && mv \"$FAKE_ENV_NAMES/login-$$.part\" \"$FAKE_ENV_NAMES/login-$$\"\nshift 2\nexec /bin/sh -c \"$1\"\n").unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    let port = free_port();
    let mut cmd = Command::new(EXE);
    cmd.args(["serve", "--data"]).arg(&data).args(["--port", &port.to_string()]).env("RUST_LOG", "info").env("WORKRIVER_USER", "1").env("WORKRIVER_STRAY", "1").env_remove("WORKRIVER_TOKEN");
    cmd.env(workriver::dev::ENV_NAMES, &names).env("SHELL", &shell);
    let serve = Serve::spawn(cmd, &data, port, &tmp.path().join("serve.log"), Duration::from_secs(60)).unwrap();
    // Each role's files, once the four agents the demo starts again have a sidecar and a
    // harness each.
    let told = |role: &str| -> Vec<Vec<String>> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(&names).unwrap() {
            let n = e.unwrap().file_name().to_string_lossy().into_owned();
            if n.starts_with(&format!("{role}-")) && !n.ends_with(".part") {
                let text = std::fs::read_to_string(names.join(&n)).unwrap();
                v.push(text.lines().filter(|l| l.starts_with("WORKRIVER_")).map(str::to_owned).collect::<std::collections::BTreeSet<_>>().into_iter().collect());
            }
        }
        v
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while told("login").is_empty() || told("host").len() < 4 || told("harness").len() < 4 {
        assert!(Instant::now() < deadline, "login {:?} host {:?} harness {:?}\n{}", told("login"), told("host"), told("harness"), serve.log());
        std::thread::sleep(Duration::from_millis(100));
    }
    for l in told("login") {
        assert!(l.is_empty(), "the login shell was given {l:?}");
    }
    for h in told("host") {
        assert_eq!(h, ["WORKRIVER_AGENT", "WORKRIVER_AGENT_TOKEN", "WORKRIVER_SIDECAR_TOKEN"], "a sidecar");
    }
    for h in told("harness") {
        assert_eq!(h, ["WORKRIVER_AGENT", "WORKRIVER_HOME", "WORKRIVER_PORT", "WORKRIVER_TOKEN"], "a harness");
    }
    serve.end();
}

/// A seeded fact is written once and everything that shows it agrees: an agent's row and its
/// output file tell the same generation, session and turns; the file has the kinds of
/// sidecar.md 4.3 such a history has, a closed agent's its close; a closed agent's tokens are
/// ended and its close carried out on the side that keeps its deliveries.
#[test]
fn an_agents_row_and_its_output_file_tell_one_history() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 2);
    let c = peek(&data);
    let mut files = 0;
    let mut closed_files = 0;
    for e in std::fs::read_dir(data.join("agents")).unwrap() {
        let dir = e.unwrap().path();
        if !node::procs::instance(&dir) {
            continue;
        }
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700, "{}", dir.display());
        let id = dir.file_name().unwrap().to_string_lossy().into_owned();
        let (generation, session, turn, ended, state): (i64, String, i64, Option<i64>, String) =
            c.query_row("SELECT generation, session, turn, ended_turn, state FROM agent WHERE id = ?1", [&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap();
        let f = rusqlite::Connection::open_with_flags(dir.join("output.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let q = |sql: &str| -> Vec<String> { f.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect() };
        // One generation, the row's; launched in the row's session.
        let gens: Vec<i64> = f.prepare("SELECT DISTINCT generation FROM event").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(gens, vec![generation]);
        assert_eq!(q("SELECT json_extract(body, '$.session') FROM event WHERE kind = 'launch'"), vec![session.clone()]);
        assert_eq!(q("SELECT json_extract(body, '$.session') FROM event WHERE kind = 'state' ORDER BY seq LIMIT 1"), vec![session]);
        // Its turns: the last started is the row's turn, the last ended its ended turn.
        let last: i64 = f.query_row("SELECT MAX(turn) FROM event WHERE kind = 'turn'", [], |r| r.get(0)).unwrap();
        let last_ended: Option<i64> = f.query_row("SELECT MAX(turn) FROM event WHERE kind = 'turn' AND json_extract(body, '$.phase') = 'ended'", [], |r| r.get(0)).unwrap();
        assert_eq!((last, last_ended), (turn, ended), "agent {id}");
        // The kinds of such a history.
        let kinds = q("SELECT DISTINCT kind FROM event ORDER BY kind");
        for k in ["launch", "state", "prompt", "outcome", "turn", "reasoning", "delta", "message", "used", "tool", "notice", "compacted", "frame", "other"] {
            assert!(kinds.iter().any(|x| x == k), "agent {id}: no {k} in {kinds:?}");
        }
        // Each ended turn with its usage and whole diff; a file's change with its diff.
        assert_eq!(one::<i64>(&f, "SELECT COUNT(*) FROM event WHERE kind = 'turn' AND json_extract(body, '$.phase') = 'ended' AND (json_extract(body, '$.diff') IS NULL OR json_extract(body, '$.usage') IS NULL)"), 0);
        assert!(one::<i64>(&f, "SELECT COUNT(*) FROM event WHERE kind = 'tool' AND json_extract(body, '$.tool') = 'file' AND json_extract(body, '$.diff') IS NOT NULL") > 0);
        // Each prompt's action has its outcome's row.
        assert_eq!(one::<i64>(&f, "SELECT COUNT(*) FROM action a WHERE a.kind = 'prompt' AND NOT EXISTS (SELECT 1 FROM event e WHERE e.seq = a.seq AND e.kind = 'outcome')"), 0);
        // How it ended.
        let end = q("SELECT kind FROM event ORDER BY seq DESC LIMIT 1").remove(0);
        match state.as_str() {
            "closed" => {
                closed_files += 1;
                assert_eq!(end, "closed", "agent {id}");
                // Its close: the action's outcome is the closed row, and the close's delivery
                // is carried out on the side that keeps it.
                let action: String = f.query_row("SELECT a.id FROM action a JOIN event e ON e.seq = a.seq WHERE a.kind = 'close' AND e.kind = 'closed'", [], |r| r.get(0)).unwrap();
                let thing = action.strip_prefix("close:").unwrap();
                assert_eq!(one::<String>(&c, &format!("SELECT state FROM delivery WHERE thing_id = '{thing}' AND agent_id = '{id}' AND kind = 'close'")), "effect");
            }
            "stopped" => assert_eq!(end, "stopped", "agent {id}"),
            _ => assert!(end == "state" || end == "used" || end == "delta", "agent {id} {state}: ends with {end}"),
        }
        files += 1;
    }
    assert!(files >= 7 && closed_files >= 1, "{files} files, {closed_files} closed");
    // A closed agent's tokens are ended, as its close ended them.
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM token t JOIN agent a ON a.id = t.agent_id WHERE a.state = 'closed' AND t.ended_at IS NULL"), 0);
    assert!(one::<i64>(&c, "SELECT COUNT(*) FROM token t JOIN agent a ON a.id = t.agent_id WHERE a.state = 'closed'") > 0);
}

/// A marker's tag is the data directory's own (sidecar.md 6.2): made once, kept in it, never a
/// constant and never of the machine id (two seeds of one seed name one machine). Two
/// directories seeded alike have the same agent and generation and two markers, so a daemon
/// of one never admits a process of the other's by its marker; a directory keeps its tag.
#[test]
fn each_data_directory_has_a_tag_of_its_own_and_keeps_it() {
    let t = TempDir::new().unwrap();
    let mut seen = Vec::new();
    for dir in ["a", "b"] {
        let d = t.path().join(dir);
        seed(&d, "demo", 7);
        let (id, generation): (String, i64) =
            peek(&d).query_row("SELECT id, generation FROM agent WHERE role = 'manager' ORDER BY id LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let tag = workriver::agents::sidecars::read_tag(&d).unwrap().expect("a seeded directory has its tag");
        let claim = workriver::dev::claim(&d).unwrap();
        assert_eq!(claim.tag, tag, "the tag is kept in its directory");
        let settings = workriver::dev::sidecar_settings(&d, 12345, Path::new(EXE), claim.tag.clone());
        assert_eq!(settings.tag, tag);
        seen.push((id, generation, tag));
    }
    assert_eq!((&seen[0].0, seen[0].1), (&seen[1].0, seen[1].1), "the two seeds name one agent and generation");
    assert_ne!(seen[0].2, seen[1].2, "two data directories have one tag");
}

/// The dev entry opens `<data>/lock` as `node` does, by the one function: a lock that is a FIFO
/// is refused at once (no wait for a writer's reader), one that is a link is refused and what
/// it names is not made, and nothing of the directory (its machine) is written before.
#[test]
fn a_lock_that_is_no_regular_file_is_refused_at_once_with_nothing_written() {
    use std::os::unix::fs::DirBuilderExt;
    let t = TempDir::new().unwrap();
    let fifo = t.path().join("fifo");
    std::fs::DirBuilder::new().mode(0o700).create(&fifo).unwrap();
    assert!(Command::new("mkfifo").arg(fifo.join("lock")).status().unwrap().success());
    let (tx, rx) = std::sync::mpsc::channel();
    let d = fifo.clone();
    std::thread::spawn(move || tx.send(workriver::dev::claim(&d).map(|_| ()).map_err(|e| e.to_string())));
    let r = rx.recv_timeout(Duration::from_secs(5));
    if r.is_err() {
        // Let the waiting open go, so the thread ends.
        let _ = std::fs::File::open(fifo.join("lock"));
    }
    assert!(matches!(r, Ok(Err(_))), "a FIFO lock: {r:?}");
    assert!(!fifo.join("machine").exists(), "the machine was written");

    let link = t.path().join("link");
    std::fs::DirBuilder::new().mode(0o700).create(&link).unwrap();
    std::os::unix::fs::symlink(link.join("elsewhere"), link.join("lock")).unwrap();
    assert!(workriver::dev::claim(&link).is_err(), "a lock that is a link was taken");
    assert!(!link.join("elsewhere").exists(), "what the link names was made");
    assert!(!link.join("machine").exists(), "the machine was written");
}

/// A3a's measurement (page.md 21.3, 21.7): chat's reads on the longest channel of a seeded
/// directory, each the median of 7 runs in one process: the first page, a page around a
/// message in the middle, catching up 1,000 newer by `read_after`, catching up with nothing
/// new, the user's unread rows, and a page of long threads (page.md 21.2 item 1): the
/// longest thread's root and twenty roots of 320 placed replies each, with their counts. The
/// profile gives each long thread its own intent, so that page is made for the measurement,
/// last, on the directory itself: the twenty roots and their replies are written into the
/// longest thread's channel right after its root, and the page is read around that root.
/// Then the review's two schedules (60,000 order rows whose bodies have not come) and the
/// record derived anew, as a whole content derives it. `A3A_SEEDED` names a seeded directory to read and change so (it gets the
/// user's standing token); without it `year/10` is seeded into a temporary one. Run in a release build: `A3A_SEEDED=<dir> cargo test --release -p
/// workriver --test dev -- --ignored --nocapture chats_reads_on_the_longest_channel`.
#[test]
#[ignore = "a measurement: run in a release build (see the comment)"]
fn chats_reads_on_the_longest_channel() {
    use workriver_chat::{Cursor, Scope, Within};
    let tmp = TempDir::new().unwrap();
    let data = match std::env::var_os("A3A_SEEDED") {
        Some(d) => PathBuf::from(d),
        None => {
            let d = tmp.path().join("year-10");
            seed(&d, "year/10", 1);
            d
        }
    };
    let c = peek(&data);
    let longest: String = one(&c, "SELECT intent_id FROM chat_order WHERE intent_id <> '' AND thread_root = '' GROUP BY intent_id ORDER BY COUNT(*) DESC LIMIT 1");
    let messages: i64 = c.query_row("SELECT count(*) FROM message WHERE intent_id = ?1", [&longest], |r| r.get(0)).unwrap();
    let main: i64 = c.query_row("SELECT count(*) FROM chat_order WHERE intent_id = ?1 AND thread_root = ''", [&longest], |r| r.get(0)).unwrap();
    let (thread_root, replies): (String, i64) = c.query_row("SELECT thread_root, count(*) FROM chat_order WHERE thread_root <> '' GROUP BY thread_root ORDER BY 2 DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let thread_intent: String = c.query_row("SELECT intent_id FROM message WHERE id = ?1", [&thread_root], |r| r.get(0)).unwrap();
    drop(c);
    let (me, b) = open(&data);
    let facts = TestFacts::default();
    let user = user(&b, &me, &facts);
    let b = Arc::new(b);
    let chat = Chat::new(Arc::clone(&b), |b: &Sqlite, v: &workriver_store::View<'_>, i: &IntentId| workriver::work::team_of(b, v, i));
    let scope: Scope = b.read(|v| Ok::<_, workriver_unit::Fault>(access::chat::scope(&*b, v, &user.principal(v).unwrap()).unwrap())).unwrap();
    let hub = scope.hub.clone();
    let place = Place { channel: Channel::Intent(IntentId::parse(&longest).unwrap()), root: None };
    let median = |f: &dyn Fn() -> usize| -> (Duration, usize) {
        let mut runs: Vec<(Duration, usize)> = (0..7)
            .map(|_| {
                let t = Instant::now();
                let n = f();
                (t.elapsed(), n)
            })
            .collect();
        runs.sort();
        runs[3]
    };
    let read = |f: &dyn Fn(&workriver_store::View<'_>) -> workriver_chat::Result<usize>| -> usize { b.read(|v| f(v)).unwrap() };
    eprintln!("longest channel: {messages} messages, {main} on its main line; longest thread: {replies} replies");
    let first = median(&|| read(&|v| Ok(chat.read(v, &scope, place.clone(), None, 50, hub.clone())?.messages.len())));
    eprintln!("first page (read from the newest, 50): {:?} for {} messages", first.0, first.1);
    let middle: workriver_chat::MessageId = b
        .read(|v| {
            let mut p = chat.read(v, &scope, place.clone(), None, 200, hub.clone())?;
            for _ in 0..(main / 2 / 200) {
                p = chat.read(v, &scope, place.clone(), p.older.clone(), 200, hub.clone())?;
            }
            Ok::<_, workriver_chat::Error>(p.messages[0].id.clone())
        })
        .unwrap();
    let around = median(&|| read(&|v| Ok(chat.read_around(v, &scope, place.clone(), middle.clone(), 50, hub.clone())?.messages.len())));
    eprintln!("around a message in the middle (50): {:?} for {} messages", around.0, around.1);
    // 1,000 back from the newest, then forward to the end, 50 a page.
    let from = b
        .read(|v| {
            let mut p = chat.read(v, &scope, place.clone(), None, 200, hub.clone())?;
            for _ in 0..4 {
                p = chat.read(v, &scope, place.clone(), p.older.clone(), 200, hub.clone())?;
            }
            Ok::<_, workriver_chat::Error>(chat.read_around(v, &scope, place.clone(), p.messages[0].id.clone(), 1, hub.clone())?.upto)
        })
        .unwrap();
    let pages = std::cell::Cell::new(0);
    let slowest = std::cell::Cell::new(Duration::ZERO);
    let catch = median(&|| {
        let mut seen = 0;
        let mut at = from.clone();
        let mut n = 0;
        loop {
            let t = Instant::now();
            let p = b.read(|v| chat.read_after(v, &scope, place.clone(), at.clone(), 50, hub.clone())).unwrap();
            slowest.set(slowest.get().max(t.elapsed()));
            seen += p.messages.len();
            n += 1;
            match p.newer {
                Some(c) => at = c,
                None => break,
            }
        }
        pages.set(n);
        seen
    });
    eprintln!("catching up {} newer: {:?} in {} pages of 50 ({:?} a page, the slowest {:?})", catch.1, catch.0, pages.get(), catch.0 / pages.get(), slowest.get());
    let upto = b.read(|v| Ok::<_, workriver_chat::Error>(chat.read(v, &scope, place.clone(), None, 1, hub.clone())?.upto)).unwrap();
    let at_end = median(&|| read(&|v| Ok(chat.read_after(v, &scope, place.clone(), upto.clone(), 50, hub.clone())?.messages.len())));
    eprintln!("catching up with nothing new (after the first page's upto): {:?}", at_end.0);
    for (what, within) in [("all", Within::All), ("the longest channel", Within::Place(place.clone()))] {
        let rows = median(&|| read(&|v| Ok(chat.unread_messages(v, &scope, within.clone(), None, 50, hub.clone())?.messages.len())));
        eprintln!("unread rows, first page of 50, {what}: {:?} for {} rows", rows.0, rows.1);
    }
    // The longest thread: its newest page, then all of it forward from its root.
    let root = workriver_chat::MessageId::parse(&thread_root).unwrap();
    let thread = Place { channel: Channel::Intent(IntentId::parse(&thread_intent).unwrap()), root: Some(root.clone()) };
    let newest = median(&|| read(&|v| Ok(chat.read(v, &scope, thread.clone(), None, 50, hub.clone())?.messages.len())));
    eprintln!("the longest thread, its newest page (50): {:?} for {} messages", newest.0, newest.1);
    let whole = median(&|| {
        read(&|v| {
            let mut p = chat.read_around(v, &scope, thread.clone(), root.clone(), 50, hub.clone())?;
            let mut seen = p.messages.len();
            while let Some(at) = p.newer.clone() {
                p = chat.read_after(v, &scope, thread.clone(), at, 50, hub.clone())?;
                seen += p.messages.len();
            }
            Ok(seen)
        })
    });
    eprintln!("the longest thread forward from its root, 50 a page: {:?} for {} messages", whole.0, whole.1);
    // The review's worst cases (chat.md 4: each read a seek and the page), with positions
    // written as the service writes them: a page back from a tail position of a reading that
    // began when only 1 was placed, and a page forward from the channel's first arrival at
    // `pos` 1, through the order and at the end (every later message came placed past it).
    let hex = |plain: String| plain.bytes().map(|b| format!("{b:02x}")).collect::<String>();
    let epoch = b.read(|v| v.content_epoch()).unwrap();
    let (first_at, first_id, newest_id, newest_at): (i64, String, String, String) = {
        let c = peek(&data);
        let (a, i): (i64, String) = c.query_row("SELECT rowid, id FROM message WHERE intent_id = ?1 AND thread_root IS NULL ORDER BY rowid LIMIT 1", [&longest], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let (n, t): (String, String) = c.query_row("SELECT id, created_at FROM message WHERE intent_id = ?1 AND thread_root IS NULL ORDER BY rowid DESC LIMIT 1", [&longest], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        (a, i, n, t)
    };
    let old_top = Cursor::from_text(&hex(format!("{epoch}|r|1|{newest_id}|{newest_at}"))).unwrap();
    let back_old = median(&|| read(&|v| Ok(chat.read(v, &scope, place.clone(), Some(old_top.clone()), 50, hub.clone())?.messages.len())));
    eprintln!("worst case: a page back from a tail position whose reading began with 1 placed (50): {:?} for {} messages", back_old.0, back_old.1);
    for (what, mark) in [("through the order", format!("a|1|{first_at}.{first_id}|-")), ("at the end", format!("n|1|{first_at}.{first_id}"))] {
        let at = Cursor::from_text(&hex(format!("{epoch}|{mark}"))).unwrap();
        let late = median(&|| read(&|v| Ok(chat.read_after(v, &scope, place.clone(), at.clone(), 50, hub.clone())?.messages.len())));
        eprintln!("worst case: a page forward from the first arrival at pos 1, {what} (50): {:?} for {} messages", late.0, late.1);
    }
    // The page of long threads, on the store opened again after it is written (chat looks at
    // what came when it opens, as it does in the unit that writes).
    drop(chat);
    drop(b);
    long_threads_beside(&data, &thread_root, 20, 320);
    let (_, b) = open(&data);
    let b = Arc::new(b);
    let chat = Chat::new(Arc::clone(&b), |b: &Sqlite, v: &workriver_store::View<'_>, i: &IntentId| workriver::work::team_of(b, v, i));
    let thread_place = Place { channel: Channel::Intent(IntentId::parse(&thread_intent).unwrap()), root: None };
    let page = median(&|| {
        b.read(|v| {
            let p = chat.read_around(v, &scope, thread_place.clone(), root.clone(), 50, hub.clone())?;
            let counts: Vec<u32> = p.messages.iter().filter_map(|m| m.replies).filter(|&n| n > 0).collect();
            assert_eq!(counts.iter().filter(|&&n| n == 320).count(), 20, "twenty of 320 on the page: {counts:?}");
            assert!(counts.contains(&(replies as u32)), "the longest thread's root: {counts:?}");
            Ok::<_, workriver_chat::Error>(counts.iter().sum::<u32>() as usize)
        })
        .unwrap()
    });
    eprintln!("a page around the longest thread's root, with twenty of 320 after it (50): {:?}, {} replies counted", page.0, page.1);
    // The review's two schedules: the ordering machine's stream came whole before the other
    // stream's bodies, so 60,000 order rows lie past the channel's top with no message here.
    // The newest page goes back past them, and the page forward from the `upto` read before
    // them goes on past them to the end: each seeks what it can show (chat.md 4).
    let before = b.read(|v| Ok::<_, workriver_chat::Error>(chat.read(v, &scope, place.clone(), None, 1, hub.clone())?.upto)).unwrap();
    drop(chat);
    drop(b);
    let t = Instant::now();
    orders_without_bodies(&data, &longest, 60_000);
    let (_, b) = open(&data);
    eprintln!("60,000 order rows without their bodies written and noted at the open: {:?}", t.elapsed());
    let b = Arc::new(b);
    let chat = Chat::new(Arc::clone(&b), |b: &Sqlite, v: &workriver_store::View<'_>, i: &IntentId| workriver::work::team_of(b, v, i));
    let read = |f: &dyn Fn(&workriver_store::View<'_>) -> workriver_chat::Result<usize>| -> usize { b.read(|v| f(v)).unwrap() };
    let newest = median(&|| read(&|v| Ok(chat.read(v, &scope, place.clone(), None, 50, hub.clone())?.messages.len())));
    eprintln!("bodies behind 60,000 orders: the newest page (50): {:?} for {} messages", newest.0, newest.1);
    let onward = median(&|| read(&|v| Ok(chat.read_after(v, &scope, place.clone(), before.clone(), 50, hub.clone())?.messages.len())));
    eprintln!("bodies behind 60,000 orders: forward from the upto read before them (50): {:?} for {} messages", onward.0, onward.1);
    // The worst case of a whole content: the record emptied and derived anew from every
    // message, which a whole content's unit does (here: emptied, then the open's derive step),
    // and the newest page right after it.
    drop(chat);
    drop(b);
    {
        let w = rusqlite::Connection::open(data.join("workriver.sqlite")).unwrap();
        w.execute_batch("DELETE FROM chat_unplaced; DELETE FROM chat_late; DELETE FROM chat_placed; DELETE FROM chat_noted;").unwrap();
    }
    let t = Instant::now();
    let (_, b) = open(&data);
    eprintln!("worst case: the record derived anew from every message (an open after it was emptied): {:?}", t.elapsed());
    let b = Arc::new(b);
    let chat = Chat::new(Arc::clone(&b), |b: &Sqlite, v: &workriver_store::View<'_>, i: &IntentId| workriver::work::team_of(b, v, i));
    let read = |f: &dyn Fn(&workriver_store::View<'_>) -> workriver_chat::Result<usize>| -> usize { b.read(|v| f(v)).unwrap() };
    let after = median(&|| read(&|v| Ok(chat.read(v, &scope, place.clone(), None, 50, hub.clone())?.messages.len())));
    eprintln!("worst case: the newest page right after the record was derived anew (50): {:?} for {} messages", after.0, after.1);
}

/// Writes `roots` roots of `each` placed replies into the channel of the thread `root`, by
/// the orderer that placed it, right after `root` on the main line: every row of the channel
/// above `root` moves up by `roots`, so the order stays whole. The replies go after the
/// channel's last row.
fn long_threads_beside(data: &Path, root: &str, roots: u32, each: u32) {
    let w = rusqlite::Connection::open(data.join("workriver.sqlite")).unwrap();
    // A directory measured before has them.
    if w.query_row("SELECT EXISTS (SELECT 1 FROM message WHERE id LIKE '0193ffff-%')", [], |r| r.get(0)).unwrap() {
        return;
    }
    w.execute_batch("BEGIN").unwrap();
    let (at, top): (i64, i64) = w
        .query_row(
            "SELECT r.pos, (SELECT max(o.pos) FROM chat_order o WHERE o.project_id = r.project_id AND o.intent_id = r.intent_id AND o.owner = r.owner)
               FROM chat_order r WHERE r.message_id = ?1 AND r.thread_root = ''",
            [root],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    w.execute(
        "UPDATE chat_order SET pos = pos + ?2
          WHERE pos > ?3 AND (project_id, intent_id, owner) = (SELECT project_id, intent_id, owner FROM chat_order WHERE message_id = ?1 AND thread_root = '')",
        rusqlite::params![root, roots, at],
    )
    .unwrap();
    w.execute(
        "WITH RECURSIVE k(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM k WHERE n < ?2)
         INSERT INTO message(id, owner, created_at, project_id, intent_id, thread_root, author, kind, text)
         SELECT printf('0193ffff-0000-7000-8000-%012d', n), m.owner, m.created_at, m.project_id, m.intent_id, NULL, m.author, m.kind, 'a long thread'
           FROM message m, k WHERE m.id = ?1",
        rusqlite::params![root, roots],
    )
    .unwrap();
    w.execute(
        "WITH RECURSIVE k(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM k WHERE n < ?2), j(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM j WHERE n < ?3)
         INSERT INTO message(id, owner, created_at, project_id, intent_id, thread_root, author, kind, text)
         SELECT printf('0193ffff-0000-7000-9000-%06x%06x', k.n, j.n), m.owner, m.created_at, m.project_id, m.intent_id,
                printf('0193ffff-0000-7000-8000-%012d', k.n), m.author, m.kind, 'a reply'
           FROM message m, k, j WHERE m.id = ?1",
        rusqlite::params![root, roots, each],
    )
    .unwrap();
    // The roots at `at` + 1 to `at` + `roots`; the replies after the channel's last row, in the
    // order they were written.
    w.execute(
        "INSERT INTO chat_order(message_id, owner, created_at, project_id, intent_id, thread_root, pos, at_human)
         SELECT m.id, r.owner, m.created_at, r.project_id, r.intent_id, coalesce(m.thread_root, ''),
                CASE WHEN m.thread_root IS NULL THEN ?2 + CAST(substr(m.id, 25) AS INTEGER)
                     ELSE ?3 + ?4 + row_number() OVER (PARTITION BY m.thread_root IS NULL ORDER BY m.rowid) END, 0
           FROM message m, chat_order r WHERE r.message_id = ?1 AND r.thread_root = '' AND m.id LIKE '0193ffff-%'",
        rusqlite::params![root, at, top, roots],
    )
    .unwrap();
    // The rows above `root` moved in place, which no unit does (an order row is written once):
    // chat's derived record is emptied, as a whole content empties it, and the next open
    // derives it anew.
    w.execute_batch("DELETE FROM chat_unplaced; DELETE FROM chat_late; DELETE FROM chat_placed; DELETE FROM chat_noted; COMMIT").unwrap();
}

/// Writes `n` order rows of the longest channel's orderer past its highest `pos`, whose
/// messages are not here: the ordering machine's stream came whole before the other stream's
/// bodies (the review's two schedules). Answers the highest `pos` before them.
fn orders_without_bodies(data: &Path, intent: &str, n: u32) -> i64 {
    let w = rusqlite::Connection::open(data.join("workriver.sqlite")).unwrap();
    let (top, owner, project): (i64, String, String) = w
        .query_row("SELECT pos, owner, project_id FROM chat_order WHERE intent_id = ?1 ORDER BY pos DESC LIMIT 1", [intent], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap();
    w.execute(
        "WITH RECURSIVE k(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM k WHERE n < ?5)
         INSERT INTO chat_order(message_id, owner, created_at, project_id, intent_id, thread_root, pos, at_human)
         SELECT printf('0193fffe-0000-7000-8000-%012d', n), ?2, '2026-12-31T00:00:00.000Z', ?3, ?1, '', ?4 + n, 0 FROM k",
        rusqlite::params![intent, owner, project, top, n],
    )
    .unwrap();
    top
}
