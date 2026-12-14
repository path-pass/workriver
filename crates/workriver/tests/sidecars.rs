//! The real runtime's own rules, without a daemon: what `observe` answers (sidecar.md 2.6),
//! what `spawn` touches before the child exists (2.2) and the login shell's PATH (2.1).

use std::fs;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use workriver::access::Role;
use workriver::agents::sidecars::{Bounds, Settings, Sidecars};
use workriver::agents::{ActionId, Fail, Handle, Killed, Launch, Observed, Local, SweepTarget, Unknown};
use workriver::ids::{AgentId, Fresh, ProjectId};
use workriver::node::login_path_of;

/// Taken by every test here: they fork, and a child forked by one test's thread keeps a copy
/// of every descriptor until its exec, an instance lock another test just let go among them
/// (an `flock` is the open file's), which that test's next look would then find held.
static FORKS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    FORKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn runtime(data: &Path) -> (Sidecars, Handle) {
    runtime_with(data, "/usr/bin/true")
}

/// A runtime whose sidecar is `command` (given the instance directory).
fn runtime_with(data: &Path, command: &str) -> (Sidecars, Handle) {
    let s = Settings { data: data.to_owned(), port: 0, path: String::new(), tag: "test".into(), command: vec![command.into()], bounds: Bounds::default() };
    let h = Handle::new();
    (Sidecars::new(s, h.clone()), h)
}

/// The sweep before the spawn of `agent`'s first generation, ended: the lock kept for the
/// spawn (sidecar.md 6.0, B3), as the consumer has it before every spawn.
fn before(rt: &Sidecars, h: &Handle, agent: &AgentId) {
    let action = ActionId::launch(agent, 1);
    rt.sweep(&action, &SweepTarget::Before { agent: agent.clone(), generation: 1 });
    let until = Instant::now() + Duration::from_secs(10);
    while !h.swept_waiting(&action) {
        assert!(Instant::now() < until, "the sweep before the spawn did not end");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn launch(agent: &AgentId) -> Launch {
    Launch {
        agent: agent.clone(),
        generation: 1,
        role: Role::Worker,
        project: ProjectId::new(),
        intent: None,
        name: "w".into(),
        harness: "codex".into(),
        harness_path: Some("/bin/echo".into()),
        model: None,
        dir: "/".into(),
        resume: None,
        agent_token: workriver::access::Secret::sample(),
        sidecar_token: workriver::access::Secret::sample(),
    }
}

fn private(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
}

fn mode(p: &Path) -> u32 {
    fs::metadata(p).unwrap().permissions().mode() & 0o7777
}

/// A child of this process that has exited and is not reaped yet, and its start time.
fn exited_unreaped() -> (std::process::Child, u32, u64) {
    let child = std::process::Command::new("/usr/bin/true").spawn().unwrap();
    let pid = child.id();
    let start = workriver_sidecar::process::start(pid).expect("its start time while it may run");
    // SAFETY: waits for this test's own child without reaping it.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { libc::waitid(libc::P_PID, pid, &mut info, libc::WEXITED | libc::WNOWAIT) }, 0);
    (child, pid, start)
}

/// Dead only on positive evidence: absent, another generation, a recorded process gone or
/// exited. A file that cannot be read or makes no sense, and a directory that cannot be
/// looked at, are not evidence: `NotKnown`.
#[test]
fn observe_answers_dead_only_on_evidence() {
    let _one = one_at_a_time();
    let data = tempfile::tempdir().unwrap();
    let (rt, _) = runtime(data.path());
    let agent = AgentId::new();
    let dir = rt.dir(&agent);
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "no directory: nothing was spawned");
    private(&dir);
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "no harness.json");
    // The start every record here is of: `launch.json` names generation 1 (the fence, 6.5).
    let l = workriver_sidecar::launch::Launch { protocol: 1, agent: agent.as_str().into(), generation: 1, role: "worker".into(), name: "w".into(), harness: "codex".into(), harness_path: "/bin/echo".into(), model: None, dir: "/".into(), resume: None, daemon: "ws://127.0.0.1:0/api/sidecar".into(), home: "/".into(), port: 0, path: String::new(), marker: String::new(), guide: None };
    fs::write(dir.join("launch.json"), serde_json::to_vec(&l).unwrap()).unwrap();
    // The daemon's identity in its lock's file, as the daemon writes it (2.1): the process that
    // runs this runtime. A look that reads the processes leaves out what stands under it.
    let lock = data.path().join("lock");
    let held = workriver_sidecar::host::lock::open_file(&lock).unwrap();
    workriver_sidecar::host::lock::Holder::me(None).unwrap().write(&held, &lock).unwrap();
    let file = dir.join("harness.json");
    fs::write(&file, r#"{"generation":2}"#).unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "another generation's");
    fs::write(&file, r#"{"generation":1}"#).unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::NotKnown(Unknown::Unsure), "a young file with no process yet");
    fs::write(&file, b"{").unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::NotKnown(Unknown::Unsure), "a damaged file is no evidence");
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::NotKnown(Unknown::Unsure), "a file that cannot be read is no evidence");
    fs::remove_dir(&file).unwrap();
    // A whole identity is everything the sidecar records: pid, start, pgid, sid and boot. Anything
    // less, or the start an older sidecar wrote when it could not read one (0), identifies
    // nothing: not known, however the process it names stands.
    let me = std::process::id();
    let my_start = workriver_sidecar::process::start(me).unwrap();
    // SAFETY: getpgid and getsid of this process, which runs.
    let (pgid, sid) = unsafe { (libc::getpgid(0) as u32, libc::getsid(0) as u32) };
    for (body, what) in [
        (serde_json::json!({"generation": 1, "pid": me, "start": 0, "pgid": pgid, "sid": sid}), "a running process recorded with the unknown start 0"),
        (serde_json::json!({"generation": 1, "pid": me, "start": my_start + 1}), "a pid and a start that does not match, no group or session"),
        (serde_json::json!({"generation": 1, "pid": me, "start": my_start, "pgid": pgid}), "no session"),
    ] {
        fs::write(&file, body.to_string()).unwrap();
        age(&file);
        assert_eq!(rt.observe(&agent, 1), Observed::NotKnown(Unknown::Unsure), "{what}");
    }
    let boot = workriver_sidecar::process::boot().unwrap();
    fs::write(&file, serde_json::json!({"generation": 1, "pid": me, "start": my_start, "pgid": pgid, "sid": sid}).to_string()).unwrap();
    age(&file);
    assert_eq!(rt.observe(&agent, 1), Observed::NotKnown(Unknown::Unsure), "no boot: not whole (2.6)");
    fs::write(&file, serde_json::json!({"generation": 1, "pid": me, "start": my_start, "pgid": pgid, "sid": sid, "boot": "another"}).to_string()).unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "the same numbers under another boot name nothing");
    fs::write(&file, serde_json::json!({"generation": 1, "pid": me, "start": my_start, "pgid": pgid, "sid": sid, "boot": boot}).to_string()).unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::NotKnown(Unknown::Runs), "a whole identity of a process that runs");
    let (mut child, pid, start) = exited_unreaped();
    fs::write(&file, serde_json::json!({"generation": 1, "pid": pid, "start": start, "pgid": pid, "sid": pid, "boot": boot}).to_string()).unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "a recorded process that exited, not reaped yet, is not running");
    assert!(child.wait().unwrap().success());
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "reaped");
    // An identity that is only half there, however old the file: not known (Dead only on
    // evidence); only the record made before the harness's start (its generation alone) ages
    // into Dead.
    for (body, what) in [(serde_json::json!({"generation": 1, "pid": 1}), "a pid with no start"), (serde_json::json!({"generation": 1, "start": 5}), "a start with no pid")] {
        fs::write(&file, body.to_string()).unwrap();
        age(&file);
        assert_eq!(rt.observe(&agent, 1), Observed::NotKnown(Unknown::Unsure), "{what}");
    }
    fs::write(&file, r#"{"generation":1}"#).unwrap();
    age(&file);
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "the record before the start, older than a close's end");
    // Not a small regular file: never read.
    fs::write(&file, format!("{{\"generation\":1{}}}", " ".repeat(1 << 20))).unwrap();
    age(&file);
    assert_eq!(rt.observe(&agent, 1), Observed::NotKnown(Unknown::Unsure), "a file too large for what it is");
    fs::remove_file(&file).unwrap();
    fifo(&file);
    assert_eq!(within(Duration::from_secs(3), &file, || rt.observe(&agent, 1)), Some(Observed::NotKnown(Unknown::Unsure)), "a named pipe: no wait");
    fs::remove_file(&file).unwrap();
    // A directory that cannot be looked into: its parent shut.
    let agents = dir.parent().unwrap().to_owned();
    fs::set_permissions(&agents, fs::Permissions::from_mode(0o000)).unwrap();
    let seen = rt.observe(&agent, 1);
    fs::set_permissions(&agents, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(seen, Observed::NotKnown(Unknown::Unsure), "a directory that cannot be looked at is no evidence");
}

/// The file's time set an hour back.
fn age(p: &Path) {
    let c = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).unwrap();
    let t = libc::timeval { tv_sec: (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() - 3600) as libc::time_t, tv_usec: 0 };
    // SAFETY: a NUL-terminated path and two timevals.
    assert_eq!(unsafe { libc::utimes(c.as_ptr(), [t, t].as_ptr()) }, 0);
}

/// A named pipe at `p`.
fn fifo(p: &Path) {
    let c = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
}

/// What `f` answers within `bound`, or none. A call that waits on the named pipe at `pipe`
/// is let go after the bound (the pipe opened from the other side), so no thread is left.
fn within<T: Send + 'static>(bound: Duration, pipe: &Path, f: impl FnOnce() -> T + Send) -> Option<T> {
    std::thread::scope(|s| {
        let (tx, rx) = std::sync::mpsc::channel();
        s.spawn(move || {
            let _ = tx.send(f());
        });
        let got = rx.recv_timeout(bound).ok();
        if got.is_none() {
            // Both ends opened once, so whatever waits on the pipe goes on.
            let _r = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(pipe);
            let _w = fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(pipe);
            let _ = rx.recv_timeout(bound);
        }
        got
    })
}

/// An instance directory that is a link is refused before anything is changed or written
/// where it points.
#[test]
fn a_linked_instance_directory_is_refused_before_anything_is_changed() {
    let _one = one_at_a_time();
    let data = tempfile::tempdir().unwrap();
    let (rt, _) = runtime(data.path());
    let agent = AgentId::new();
    let elsewhere = data.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o755)).unwrap();
    let dir = rt.dir(&agent);
    private(dir.parent().unwrap());
    symlink(&elsewhere, &dir).unwrap();
    assert!(matches!(rt.spawn(&launch(&agent)), Err(Fail::Failed(_))));
    assert_eq!(mode(&elsewhere), 0o755, "its mode is not changed");
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0, "nothing is written there");
}

/// An instance directory that is there and others may enter is made the owner's alone by
/// the spawn (2.2), through its handle.
#[test]
fn a_spawn_makes_an_open_instance_directory_private() {
    let _one = one_at_a_time();
    let data = tempfile::tempdir().unwrap();
    let (rt, h) = runtime(data.path());
    let agent = AgentId::new();
    let dir = rt.dir(&agent);
    private(dir.parent().unwrap());
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    before(&rt, &h, &agent);
    rt.spawn(&launch(&agent)).expect("a spawn in an instance directory of mode 755");
    assert_eq!(mode(&dir), 0o700);
}

/// The temporary launch file and the log are never followed through a link left in the
/// instance directory.
#[test]
fn files_in_the_instance_directory_are_not_followed_through_links() {
    let _one = one_at_a_time();
    let data = tempfile::tempdir().unwrap();
    // A sidecar that writes to its log: `echo` of its instance directory.
    let (rt, h) = runtime_with(data.path(), "/bin/echo");
    let agent = AgentId::new();
    let dir = rt.dir(&agent);
    private(&dir);
    let victims: Vec<PathBuf> = ["one", "two"].iter().map(|n| data.path().join(n)).collect();
    for v in &victims {
        fs::write(v, "untouched").unwrap();
    }
    symlink(&victims[0], dir.join("launch.json.tmp")).unwrap();
    symlink(&victims[1], dir.join("sidecar.log")).unwrap();
    before(&rt, &h, &agent);
    let r = rt.spawn(&launch(&agent));
    // The echo has written to the log, and exited.
    let until = Instant::now() + Duration::from_secs(10);
    while rt.held() > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    for v in &victims {
        assert_eq!(fs::read_to_string(v).unwrap(), "untouched", "{} was written through a link ({r:?})", v.display());
    }
    assert!(fs::symlink_metadata(dir.join("sidecar.log")).unwrap().is_file(), "the log is a file of its own");
    assert!(fs::read_to_string(dir.join("sidecar.log")).unwrap().contains(dir.to_str().unwrap()), "and the sidecar wrote to it");
}

/// A private directory of stub login shells, each printing what `body` prints.
fn shell(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
    p
}

const BOTH: &str = r"printf '\n__workriver_path__\n/review/fake\n__workriver_path__\n'";

/// 2.1: both markers, a successful exit, within 5 s for the whole read; else no PATH.
#[test]
fn the_login_path_needs_both_markers_a_successful_exit_and_the_bound() {
    let _one = one_at_a_time();
    let dir = tempfile::tempdir().unwrap();
    let good = shell(dir.path(), "good", BOTH);
    assert_eq!(login_path_of(&good).as_deref(), Ok("/review/fake"));
    let failed = shell(dir.path(), "failed", &format!("{BOTH}; exit 1"));
    assert!(login_path_of(&failed).is_err(), "an exit that is not a success");
    let half = shell(dir.path(), "half", r"printf '\n__workriver_path__\n/review/fake'");
    assert!(login_path_of(&half).is_err(), "no second marker");
    // Its background job keeps the output open for 6.5 s after the shell exits, and then
    // exits by itself.
    let holds = shell(dir.path(), "holds", &format!("/bin/sleep 6.5 & {BOTH}"));
    let t = Instant::now();
    let r = login_path_of(&holds);
    let took = t.elapsed();
    assert!(took < Duration::from_millis(5500), "the whole read is bounded: {took:?} ({r:?})");
    // One marker, then the shell holds the output open past the bound: the read ends at it.
    let stalls = shell(dir.path(), "stalls", r"printf '\n__workriver_path__\n/review/fake'; exec /bin/sleep 6.5");
    let t = Instant::now();
    let r = login_path_of(&stalls);
    let took = t.elapsed();
    assert!(r.is_err(), "{r:?}");
    assert!(took < Duration::from_millis(5500), "the read that stalls is bounded: {took:?}");
}

/// A child's entry goes once its exit is recorded: the entries do not grow with every launch
/// of an always-on daemon.
#[test]
fn an_exited_childs_entry_goes() {
    let _one = one_at_a_time();
    let data = tempfile::tempdir().unwrap();
    let (rt, h) = runtime(data.path());
    let agent = AgentId::new();
    // The sidecar command here is `true`: it exits at once.
    before(&rt, &h, &agent);
    rt.spawn(&launch(&agent)).unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while rt.held() > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(rt.held(), 0, "the exited child's entry is still held");
    assert_eq!(rt.child_pid(&agent, 1), None);
}

/// Y5: a log that is not a regular file refuses the spawn, with no wait.
#[test]
fn a_log_that_is_not_a_file_refuses_the_spawn() {
    let _one = one_at_a_time();
    let data = tempfile::tempdir().unwrap();
    let (rt, h) = runtime(data.path());
    let agent = AgentId::new();
    let dir = rt.dir(&agent);
    private(&dir);
    let log = dir.join("sidecar.log");
    fifo(&log);
    before(&rt, &h, &agent);
    let r = within(Duration::from_secs(3), &log, || rt.spawn(&launch(&agent)));
    assert!(matches!(r, Some(Err(Fail::Failed(_)))), "{r:?}");
    assert_eq!(rt.held(), 0, "no child");
}

/// Y4: what a kill did: no child held (an agent never launched: a kill is final for its
/// generation, 2.2), or the held child signalled.
#[test]
fn a_kill_says_what_it_did() {
    let _one = one_at_a_time();
    let data = tempfile::tempdir().unwrap();
    let s = Settings { data: data.path().to_owned(), port: 0, path: String::new(), tag: "test".into(), command: vec!["/bin/sh".into(), "-c".into(), "exec /bin/sleep 30".into(), "sh".into()], bounds: Bounds::default() };
    let h = Handle::new();
    let rt = Sidecars::new(s, h.clone());
    assert_eq!(rt.kill(&AgentId::new(), 1), Killed::NoChild);
    let agent = AgentId::new();
    before(&rt, &h, &agent);
    rt.spawn(&launch(&agent)).unwrap();
    assert_eq!(rt.kill(&agent, 1), Killed::Signalled);
    let until = Instant::now() + Duration::from_secs(10);
    while rt.held() > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(rt.held(), 0, "it exited, and its entry went");
    assert_eq!(rt.kill(&agent, 1), Killed::NoChild);
}
