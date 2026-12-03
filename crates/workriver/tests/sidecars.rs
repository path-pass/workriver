//! The real runtime's own rules, without a daemon: what `observe` answers (sidecar.md 2.6),
//! what `spawn` touches before the child exists (2.2) and the login shell's PATH (2.1).

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use workriver::access::Role;
use workriver::agents::sidecars::{Bounds, Settings, Sidecars, login_path_of};
use workriver::agents::{Fail, Handle, Launch, Observed, Runtime};
use workriver::ids::{AgentId, Fresh, ProjectId};
use workriver::projects::Approvals;

/// Taken by every test here: they fork, and a child forked by one test's thread keeps a copy
/// of every descriptor until its exec, an instance lock another test just let go among them
/// (an `flock` is the open file's), which that test's next look would then find held.
static FORKS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    FORKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn runtime(data: &Path) -> Sidecars {
    runtime_with(data, "/usr/bin/true")
}

/// A runtime whose sidecar is `command` (given the instance directory).
fn runtime_with(data: &Path, command: &str) -> Sidecars {
    let s = Settings { data: data.to_owned(), port: 0, path: String::new(), tag: "test".into(), command: vec![command.into()], bounds: Bounds::default() };
    Sidecars::new(s, Handle::new())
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
        approvals: Approvals::Ask,
        resume: None,
        agent_token: "agent-token".into(),
        sidecar_token: "sidecar-token".into(),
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
    let rt = runtime(data.path());
    let agent = AgentId::new();
    let dir = rt.dir(&agent);
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "no directory: nothing was spawned");
    private(&dir);
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "no harness.json");
    let file = dir.join("harness.json");
    fs::write(&file, r#"{"generation":2}"#).unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "another generation's");
    fs::write(&file, r#"{"generation":1}"#).unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::NotKnown, "a young file with no process yet");
    fs::write(&file, b"{").unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::NotKnown, "a damaged file is no evidence");
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::NotKnown, "a file that cannot be read is no evidence");
    fs::remove_dir(&file).unwrap();
    let (mut child, pid, start) = exited_unreaped();
    fs::write(&file, serde_json::json!({"generation": 1, "pid": pid, "start": start}).to_string()).unwrap();
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "a recorded process that exited, not reaped yet, is not running");
    assert!(child.wait().unwrap().success());
    assert_eq!(rt.observe(&agent, 1), Observed::Dead, "reaped");
    // A directory that cannot be looked into: its parent shut.
    let agents = dir.parent().unwrap().to_owned();
    fs::set_permissions(&agents, fs::Permissions::from_mode(0o000)).unwrap();
    let seen = rt.observe(&agent, 1);
    fs::set_permissions(&agents, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(seen, Observed::NotKnown, "a directory that cannot be looked at is no evidence");
}

/// An instance directory that is a link is refused before anything is changed or written
/// where it points.
#[test]
fn a_linked_instance_directory_is_refused_before_anything_is_changed() {
    let _one = one_at_a_time();
    let data = tempfile::tempdir().unwrap();
    let rt = runtime(data.path());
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

/// The temporary launch file and the log are never followed through a link left in the
/// instance directory.
#[test]
fn files_in_the_instance_directory_are_not_followed_through_links() {
    let _one = one_at_a_time();
    let data = tempfile::tempdir().unwrap();
    // A sidecar that writes to its log: `echo` of its instance directory.
    let rt = runtime_with(data.path(), "/bin/echo");
    let agent = AgentId::new();
    let dir = rt.dir(&agent);
    private(&dir);
    let victims: Vec<PathBuf> = ["one", "two"].iter().map(|n| data.path().join(n)).collect();
    for v in &victims {
        fs::write(v, "untouched").unwrap();
    }
    symlink(&victims[0], dir.join("launch.json.tmp")).unwrap();
    symlink(&victims[1], dir.join("sidecar.log")).unwrap();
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

/// Ends the `sleep` whose pid the stub wrote at `bg`, only if that pid is a `sleep` of this
/// account that started after `since` (its start time read just before the signal).
fn end_sleep(bg: &Path, since: Instant) {
    let Some(pid) = fs::read_to_string(bg).ok().and_then(|t| t.trim().parse::<u32>().ok()) else { return };
    let me = workriver_sidecar::process::start(std::process::id()).unwrap();
    let Some(start) = workriver_sidecar::process::start(pid) else { return };
    let name = std::process::Command::new("/bin/ps").args(["-o", "comm=", "-p", &pid.to_string()]).output().unwrap();
    let ours = start >= me && since.elapsed() < Duration::from_secs(6) && String::from_utf8_lossy(&name.stdout).trim().ends_with("sleep");
    if ours && workriver_sidecar::process::start(pid) == Some(start) {
        // SAFETY: the stub's own `sleep`, just checked by its name and start time.
        unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
    }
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
    // Its background job keeps the output open for 6.5 s after the shell exits.
    let bg = dir.path().join("bg");
    let holds = shell(dir.path(), "holds", &format!("/bin/sleep 6.5 & echo $! > '{}'; {BOTH}", bg.display()));
    let t = Instant::now();
    let r = login_path_of(&holds);
    let took = t.elapsed();
    end_sleep(&bg, t);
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
    let rt = runtime(data.path());
    let agent = AgentId::new();
    // The sidecar command here is `true`: it exits at once.
    rt.spawn(&launch(&agent)).unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while rt.held() > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(rt.held(), 0, "the exited child's entry is still held");
    assert_eq!(rt.child_pid(&agent, 1), None);
}
