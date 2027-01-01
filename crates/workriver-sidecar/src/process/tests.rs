//! Commit 2's calls on real children (sidecar.md 14.1.2, P1), and the send and the set on a
//! scripted table (P2).
//!
//! A child here is this test binary in a role (an ignored test run with `--exact`), so that
//! its environment is readable on macOS (the system withholds its own binaries'), or a system
//! binary where the test needs one withheld. Each is ended by its handle, or, when it is not
//! this process's child (`far`), by a stop file it watches: no test signals a pid it only
//! remembers.

use crate::launch::MARKER;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use super::scripted::Scripted;
use super::ChildHold;
use super::set::{Daemon, Entry, Held, Look, Recorded, Sent, Set, send};
use super::table::{FileId, Holds, Identity, Row, Stat, System, Table, Var, read_stat};
use super::{Waited, wait_exit};

const ROLE_STOP: &str = "ROLE_STOP";
const ROLE_OUT: &str = "ROLE_OUT";

/// A role waits until its stop file exists, at most 30 s.
fn wait_for_stop() {
    let stop = std::env::var_os(ROLE_STOP).map(PathBuf::from);
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until && !stop.as_ref().is_some_and(|s| s.exists()) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "a role of the process tests"]
fn role_wait() {
    wait_for_stop();
}

#[test]
#[ignore = "a role of the process tests"]
fn role_setsid() {
    // SAFETY: a system call of this process's own.
    unsafe { libc::setsid() };
    wait_for_stop();
}

#[test]
#[ignore = "a role of the process tests"]
fn role_far() {
    let out = std::env::var(ROLE_OUT).unwrap();
    // SAFETY: setsid and fork are system calls; the children only write a file, wait and exit.
    unsafe {
        libc::setsid();
        if libc::fork() == 0 {
            if libc::fork() == 0 {
                std::fs::write(&out, std::process::id().to_string()).unwrap();
                wait_for_stop();
                libc::_exit(0);
            }
            libc::_exit(0);
        }
    }
    // The first fork's child is gone at once; this role waits for the stop too.
    wait_for_stop();
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "a role of the process tests"]
fn role_undumpable() {
    // SAFETY: a system call on this process's own attribute.
    unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
    if let Ok(out) = std::env::var(ROLE_OUT) {
        std::fs::write(out, "ready").unwrap();
    }
    wait_for_stop();
}

/// A process whose leader (its first thread) has exited while another of its threads runs:
/// forked from this role, so that its leader is the thread that forked; the other thread
/// ends the whole process once the stop file exists. Writes the process's pid to the out file.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a role of the process tests"]
fn role_leader_gone() {
    extern "C" fn run(stop: *mut libc::c_void) -> *mut libc::c_void {
        // SAFETY: a NUL-ended path this process owns; each call touches nothing else.
        unsafe {
            for _ in 0..1500 {
                if libc::access(stop.cast(), libc::F_OK) == 0 {
                    break;
                }
                libc::usleep(20_000);
            }
            libc::_exit(0)
        }
    }
    let out = std::env::var(ROLE_OUT).unwrap();
    let stop = std::ffi::CString::new(std::env::var(ROLE_STOP).unwrap()).unwrap();
    // SAFETY: after the fork the child makes one thread and ends its own (the leader) by the
    // thread's own exit; the parent writes a file and reaps it.
    unsafe {
        let child = libc::fork();
        if child == 0 {
            let mut t: libc::pthread_t = std::mem::zeroed();
            if libc::pthread_create(&mut t, std::ptr::null(), run, stop.as_ptr() as *mut libc::c_void) != 0 {
                libc::_exit(3);
            }
            libc::syscall(libc::SYS_exit, 0);
        }
        std::fs::write(&out, child.to_string()).unwrap();
        libc::waitpid(child, std::ptr::null_mut(), 0);
    }
}

/// A role that waits until its input ends.
#[test]
#[ignore = "a role of the process tests"]
fn role_stdin() {
    use std::io::Read;
    let mut all = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut all);
}

/// A process that lets the system reap its children (SIGCHLD ignored, and `SA_NOCLDWAIT`),
/// as a sidecar may be started: [`super::keep_children`] gives the action back, so a child
/// it makes stays waitable until it is reaped. Exits 0 when it does, 1 when not.
#[test]
#[ignore = "a role of the process tests"]
fn role_reaping() {
    // SAFETY: sets this process's own action for SIGCHLD; one thread runs here.
    unsafe {
        let mut a: libc::sigaction = std::mem::zeroed();
        a.sa_sigaction = libc::SIG_IGN;
        a.sa_flags = libc::SA_NOCLDWAIT;
        libc::sigaction(libc::SIGCHLD, &a, std::ptr::null_mut());
    }
    super::keep_children().unwrap();
    let child = Command::new("/usr/bin/true").spawn().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    // Exited and still waitable: its exit is seen held, never ECHILD.
    let held = super::exited(child.id()).is_ok_and(|e| e.is_some());
    std::process::exit(if held { 0 } else { 1 });
}

/// A child, killed and reaped when dropped.
struct Kid(Child);

impl Drop for Kid {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn role(name: &str) -> Command {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", &format!("process::tests::{name}"), "--ignored", "--nocapture", "--test-threads=1"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

fn until<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(t) = f() {
            return t;
        }
        assert!(Instant::now() < end, "{what}: not within 10 s");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn me() -> Row {
    System.row(std::process::id()).unwrap().unwrap()
}

/// P1: the table's row of a child, of one after `setsid`, of one after two forks.
#[test]
fn the_row_of_a_child_after_setsid_and_after_two_forks() {
    let dir = tempfile::tempdir().unwrap();
    let stop = dir.path().join("stop");
    let mine = me();
    let child = Kid(role("role_wait").env(ROLE_STOP, &stop).spawn().unwrap());
    let r = until("the child's row", || System.row(child.0.id()).unwrap());
    assert_eq!((r.parent, r.group, r.session, r.exited, r.mine), (mine.pid, mine.group, mine.session, false, true), "{r:?}");
    assert_eq!(Some(r.start), super::start(child.0.id()), "the start in the unit the merged code writes");
    assert!(System.list(None).unwrap().iter().any(|x| x == &r), "the list has it as the row does");

    let led = Kid(role("role_setsid").env(ROLE_STOP, &stop).spawn().unwrap());
    let r = until("the session's leader", || System.row(led.0.id()).unwrap().filter(|r| r.session == led.0.id()));
    assert_eq!((r.parent, r.group), (mine.pid, led.0.id()));

    let out = dir.path().join("far");
    let _middle = Kid(role("role_far").env(ROLE_STOP, &stop).env(ROLE_OUT, &out).spawn().unwrap());
    let far: u32 = until("the far process", || std::fs::read_to_string(&out).ok().and_then(|s| s.parse().ok()));
    let r = until("its parent gone", || System.row(far).unwrap().filter(|r| r.parent != _middle.0.id() && r.parent != mine.pid));
    if cfg!(target_os = "macos") {
        assert_eq!(r.parent, 1, "{r:?}");
    }
    assert_eq!(r.session, _middle.0.id(), "the session of the process that called setsid");
    std::fs::write(&stop, "").unwrap();
    until("the far process's end", || (System.row(far).unwrap().is_none_or(|r| r.exited)).then_some(()));
}

/// P1: one variable, four answers: there; not there in an environment with one unrelated
/// variable; not shown (a withheld or refused environment; on Linux one started with none);
/// of a process that went.
#[test]
fn one_variable_has_four_answers() {
    let dir = tempfile::tempdir().unwrap();
    let stop = dir.path().join("stop");
    let marked = Kid(role("role_wait").env(ROLE_STOP, &stop).env("WORKRIVER_AGENT", "a1/2/abc").spawn().unwrap());
    assert_eq!(until("the marker", || Some(System.var(marked.0.id(), "WORKRIVER_AGENT")).filter(|v| *v != Var::Unreadable)), Var::Value("a1/2/abc".into()));

    let other = Kid(role("role_wait").env_clear().env("UNRELATED", "1").spawn().unwrap());
    let seen = until("a readable environment", || Some(System.var(other.0.id(), "UNRELATED")).filter(|v| *v == Var::Value("1".into())));
    assert_eq!(seen, Var::Value("1".into()));
    assert_eq!(System.var(other.0.id(), "WORKRIVER_AGENT"), Var::Absent, "readable, and no such variable");

    // An environment with nothing in it: macOS's record shows its end, a complete read of no
    // variable; Linux's `environ` is empty, which an exec or an ending process shows too.
    let bare = Kid(role("role_wait").env_clear().spawn().unwrap());
    std::thread::sleep(Duration::from_millis(300));
    let want = if cfg!(target_os = "macos") { Var::Absent } else { Var::Unreadable };
    assert_eq!(System.var(bare.0.id(), "WORKRIVER_AGENT"), want, "an environment with nothing in it");

    #[cfg(target_os = "macos")]
    let withheld = Kid(Command::new("/bin/sleep").arg("30").env("WORKRIVER_AGENT", "a1/2/abc").spawn().unwrap());
    #[cfg(target_os = "linux")]
    let withheld = {
        let out = dir.path().join("undumpable");
        let k = Kid(role("role_undumpable").env(ROLE_STOP, &stop).env(ROLE_OUT, &out).env("WORKRIVER_AGENT", "a1/2/abc").spawn().unwrap());
        until("the role made not dumpable", || out.exists().then_some(()));
        // The refusal first: a reader that may read every process proves nothing here.
        let e = std::fs::read(format!("/proc/{}/environ", k.0.id())).expect_err("the kernel refuses this read (not as root)");
        assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied, "{e}");
        k
    };
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(System.var(withheld.0.id(), "WORKRIVER_AGENT"), Var::Unreadable, "withheld or refused");

    let mut gone = role("role_wait").env("WORKRIVER_AGENT", "x").spawn().unwrap();
    let pid = gone.id();
    gone.kill().unwrap();
    gone.wait().unwrap();
    assert_eq!(System.var(pid, "WORKRIVER_AGENT"), Var::Gone);
    std::fs::write(&stop, "").unwrap();
}

/// P1: a child stopped and continued has not exited; one that exited is held, then reaped,
/// and the two are told apart.
#[test]
fn a_stop_is_no_exit_and_held_is_not_reaped() {
    let mut child = role("role_wait").spawn().unwrap();
    let pid = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(wait_exit(pid, || ()).map(|w| matches!(w, Waited::Held(_))));
    });
    // SAFETY: this test's own child, unreaped.
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGSTOP) };
    std::thread::sleep(Duration::from_millis(300));
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGCONT) };
    std::thread::sleep(Duration::from_millis(300));
    assert!(rx.try_recv().is_err(), "a stop or a continue was taken for an exit");
    assert!(System.row(pid).unwrap().is_some_and(|r| !r.exited));
    child.kill().unwrap();
    let held = rx.recv_timeout(Duration::from_secs(10)).unwrap().unwrap();
    assert!(held, "its exit, held");
    assert!(System.row(pid).unwrap().is_some_and(|r| r.exited), "exited, still held: its pid is still its");
    child.wait().unwrap();
    assert!(System.row(pid).unwrap().is_none_or(|r| r.pid == pid && !r.exited && r.start != 0), "reaped: the pid names nothing of it");
}

/// P1: the boot is read twice the same, and it is not the boot time.
#[test]
fn the_boot_is_the_same_twice_and_not_a_time() {
    let a = super::boot().unwrap();
    let b = super::boot().unwrap();
    assert_eq!(a, b);
    assert_eq!(a.len(), 36, "a UUID: {a}");
    assert_eq!(a.matches('-').count(), 4, "a UUID: {a}");
    assert!(a.parse::<u64>().is_err() && !a.contains(' '), "not a time: {a}");
}

/// Whether a process holds a descriptor of a file: this one of a file it opened; a child
/// that inherited it; one that did not; one that is gone.
#[test]
fn a_descriptor_of_a_file_is_found_by_its_device_and_inode() {
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("held");
    let f = std::fs::File::create(&path).unwrap();
    let id = FileId::of(&f).unwrap();
    assert_eq!(id, FileId::at(&path).unwrap());
    assert_eq!(System.holds(std::process::id(), id).unwrap(), Holds::Yes);
    let fd = f.as_raw_fd();
    let mut c = role("role_wait");
    // SAFETY: fcntl on a descriptor of this process, between fork and exec.
    unsafe {
        c.pre_exec(move || {
            if libc::fcntl(fd, libc::F_SETFD, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let inherits = Kid(c.spawn().unwrap());
    let not = Kid(role("role_wait").spawn().unwrap());
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(System.holds(inherits.0.id(), id).unwrap(), Holds::Yes);
    assert_eq!(System.holds(not.0.id(), id).unwrap(), Holds::No);
    let other = FileId::at(Path::new("/")).unwrap();
    assert_eq!(System.holds(inherits.0.id(), other).unwrap(), Holds::No, "another file");
    let pid = not.0.id();
    drop(not);
    assert_eq!(System.holds(pid, id).unwrap(), Holds::Gone);
}

// --- P2: the send and the set, on a scripted table ---------------------------------------

const BOOT: &str = "11111111-2222-3333-4444-555555555555";
const ME: u32 = 100;
const HARNESS: u32 = 200;
const DAEMON: u32 = 300;
const M: &str = "a1/1/abc";

/// The sidecar `ME`, its harness `HARNESS` (held, session and group of its own, the marker),
/// a child of the harness, and the daemon `DAEMON` above the sidecar.
fn world() -> Scripted {
    let t = Scripted::new(BOOT);
    t.add(DAEMON, 1, DAEMON, DAEMON, 5, Some(&[("HOME", "/h")]));
    t.add(ME, DAEMON, ME, ME, 10, Some(&[("WORKRIVER_AGENT", M)]));
    t.add(HARNESS, ME, HARNESS, HARNESS, 20, Some(&[("WORKRIVER_AGENT", M)]));
    t.add(201, HARNESS, HARNESS, HARNESS, 21, Some(&[("WORKRIVER_AGENT", M)]));
    t
}

fn daemon_id() -> Identity {
    Identity { pid: DAEMON, start: 5, boot: BOOT.into() }
}

fn look() -> Look {
    Look {
        me: ME,
        daemon: Daemon::fixed(Ok(daemon_id())),
        within: vec![ME],
        held: Some(Held { child: ChildHold::new(HARNESS), start: Some(20), tree: true, session: true, group: false }),
        markers: vec![M.into()],
        by_marker: true,
        sessions: Vec::new(),
        by: None,
    }
}

fn pids(v: &[crate::protocol::Process]) -> Vec<u32> {
    v.iter().map(|p| p.pid).collect()
}

/// The acting process carries the marker looked for: it is in no set and gets nothing; the
/// child beside it is signalled once a moment.
#[test]
fn the_acting_process_is_never_signalled() {
    let t = world();
    let mut set = Set::read(&t, look()).unwrap();
    assert!(set.entries.iter().all(|e| e.id().pid != ME));
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(ME).is_empty());
    assert_eq!(t.sends_to(201), vec![libc::SIGTERM]);
    assert_eq!(t.sends_to(HARNESS), vec![libc::SIGTERM], "the held leader, through its hold");
    assert_eq!(send(&t, &look(), BOOT, &Some(Ok(daemon_id())), &mut Entry::taken(Identity { pid: ME, start: 10, boot: BOOT.into() }), libc::SIGTERM, &mut None), Sent::Unverifiable("it is the process that acts".into()));
    assert!(t.sends_to(ME).is_empty());
}

/// The daemon's identity among the candidates, by each tie: by its parent, its session, our
/// marker; and a process under it. None is in the set or gets a send.
#[test]
fn the_daemon_is_in_no_set_by_any_tie() {
    for tie in ["parent", "session", "marker"] {
        let t = world();
        // The daemon process as the test makes it stand: its identity is the one named.
        t.remove(DAEMON);
        let (parent, session) = match tie {
            "parent" => (HARNESS, 400),
            "session" => (1, HARNESS),
            _ => (1, 400),
        };
        let env: Vec<(&str, &str)> = match tie {
            "marker" => vec![("WORKRIVER_AGENT", M)],
            _ => vec![("HOME", "/h")],
        };
        t.add(DAEMON, parent, 400, session, 5, Some(&env));
        t.add(301, DAEMON, 400, session, 6, Some(&[("WORKRIVER_AGENT", M)]));
        let mut set = Set::read(&t, look()).unwrap();
        assert!(set.entries.iter().all(|e| e.id().pid != DAEMON && e.id().pid != 301), "{tie}: {:?}", set.entries);
        set.signal(&t, libc::SIGTERM);
        set.signal(&t, libc::SIGKILL);
        assert!(t.sends_to(DAEMON).is_empty() && t.sends_to(301).is_empty(), "{tie}: {:?}", t.sends());
        let o = set.outcome(&t);
        assert!(!pids(&o.ended).contains(&DAEMON) && !pids(&o.alive).contains(&DAEMON) && !pids(&o.unverifiable).contains(&DAEMON), "{tie}: in no list");
        assert_eq!(send(&t, &look(), BOOT, &Some(Ok(daemon_id())), &mut Entry::taken(daemon_id()), libc::SIGTERM, &mut None), Sent::Unverifiable("it is the daemon".into()));
    }
}

/// An identity that names another start at the read before the signal; Linux with no pid
/// descriptor: `unverifiable`, and no send. A process that survives KILL: `alive`. One gone:
/// `ended`.
#[test]
fn what_the_read_before_a_signal_finds() {
    let t = world();
    t.add(202, HARNESS, HARNESS, HARNESS, 22, None);
    t.add(203, HARNESS, HARNESS, HARNESS, 23, None);
    t.add(204, HARNESS, HARNESS, HARNESS, 24, None);
    t.edit(203, |p| p.dies_at = None);
    let mut set = Set::read(&t, look()).unwrap();
    t.after_hold(Box::new(|procs, pid| {
        if pid == 201 {
            procs.get_mut(&201).unwrap().row.start = 99;
        }
    }));
    t.remove(204);
    set.signal(&t, libc::SIGTERM);
    set.signal(&t, libc::SIGKILL);
    let o = set.outcome(&t);
    assert!(t.sends_to(201).is_empty(), "another start at the read: {:?}", t.sends());
    assert!(pids(&o.unverifiable).contains(&201), "{o:?}");
    assert_eq!(t.sends_to(203), vec![libc::SIGTERM, libc::SIGKILL]);
    assert_eq!(pids(&o.alive), vec![203], "{o:?}");
    assert!(t.sends_to(204).is_empty() && pids(&o.ended).contains(&204), "{o:?}");
    assert!(pids(&o.ended).contains(&202) && pids(&o.ended).contains(&HARNESS), "{o:?}");
    assert_eq!(o.ended[0].pid, HARNESS, "the leader first");
    for pid in [202, HARNESS] {
        assert!(o.ended.iter().find(|p| p.pid == pid).unwrap().marker.is_empty(), "tied without a read of its environment: listed with no marker");
    }

    let t = world();
    let mut set = Set::read(&t, look()).unwrap();
    t.no_descriptor(true);
    set.signal(&t, libc::SIGTERM);
    let o = set.outcome(&t);
    assert!(t.sends_to(201).is_empty());
    assert_eq!(o.unverifiable.iter().map(|p| (p.pid, p.why.clone().unwrap())).collect::<Vec<_>>(), vec![(201, "the system gives no pid descriptor".to_string())]);
    assert_eq!(t.sends_to(HARNESS), vec![libc::SIGTERM], "a held child needs no descriptor");
}

/// The same pid and start under another boot names nothing: a recorded identity of it is
/// sent nothing, and never called ended on that (a boot not known, or another, is no
/// evidence of an exit); a daemon recorded under it does not shield the process that has
/// its numbers now. The boot's read failing: nothing compares, nothing but the held child is
/// signalled.
#[test]
fn another_boot_names_nothing_and_no_boot_compares_nothing() {
    let t = world();
    for boot in ["another", ""] {
        let old = Identity { pid: 201, start: 21, boot: boot.into() };
        assert!(matches!(send(&t, &look(), BOOT, &Some(Ok(daemon_id())), &mut Entry::taken(old), libc::SIGTERM, &mut None), Sent::Unverifiable(_)), "{boot:?}");
    }
    assert!(t.sends().is_empty());
    let mut l = look();
    l.daemon = Daemon::fixed(Ok(Identity { pid: 201, start: 21, boot: "another".into() }));
    let set = Set::read(&t, l).unwrap();
    assert!(set.entries.iter().any(|e| e.id().pid == 201), "a daemon of another boot names nothing here");

    t.boot_is(Err("no boot"));
    let why = Set::read(&t, look()).expect_err("no boot");
    let mut set = Set::held_only(look(), why);
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends(), vec![(HARNESS, libc::SIGTERM)]);
    let o = set.outcome(&t);
    assert!(!o.incomplete.is_empty() && o.ended.iter().map(|p| p.pid).eq([HARNESS]), "{o:?}");
}

/// The daemon's identity cannot be read: only the held child is signalled, the rest is
/// `unverifiable`, the outcome `incomplete`.
#[test]
fn with_no_daemon_identity_only_the_held_child_is_signalled() {
    let t = world();
    let mut l = look();
    l.daemon = Daemon::fixed(Err("<data>/lock cannot be read".into()));
    let mut set = Set::read(&t, l).unwrap();
    set.signal(&t, libc::SIGTERM);
    set.signal(&t, libc::SIGKILL);
    assert_eq!(t.sends().into_iter().map(|(p, _)| p).collect::<Vec<_>>(), vec![HARNESS], "{:?}", t.sends());
    let o = set.outcome(&t);
    assert_eq!(pids(&o.unverifiable), vec![201]);
    assert_eq!(o.incomplete.len(), 1, "{o:?}");
}

/// The table that cannot be listed: no set, and the reason.
#[test]
fn a_table_that_cannot_be_listed_gives_no_set() {
    let t = world();
    t.unlist(true);
    assert!(Set::read(&t, look()).unwrap_err().contains("cannot be listed"));
}

/// A recorded command's session (6.4): its members are taken when its leader is the same
/// process at the read, with no read of their environment; with the leader gone they are shown and never signalled; a leader's
/// pid with another start, another boot: nothing.
#[test]
fn a_recorded_session_is_taken_only_with_its_leader() {
    let rec = |sid, leader, boot: &str| Recorded { sid, leader, boot: boot.into() };
    let crash = |sessions| Look { held: None, within: Vec::new(), sessions, ..look() };
    let t = Scripted::new(BOOT);
    t.add(DAEMON, 1, DAEMON, DAEMON, 5, Some(&[("HOME", "/h")]));
    t.add(500, 1, 500, 500, 50, None);
    t.add(501, 500, 500, 500, 51, None);
    t.add(502, 1, 502, 500, 52, Some(&[("WORKRIVER_AGENT", "a9/1/abc")]));
    let set = Set::read(&t, crash(vec![rec(500, 50, BOOT)])).unwrap();
    let taken: Vec<u32> = set.entries.iter().map(|e| e.id().pid).collect();
    assert_eq!(taken, vec![500, 501, 502], "the leader and its members, whatever marker one shows (decision 154)");
    for (r, what) in [(rec(500, 49, BOOT), "another start"), (rec(500, 50, "other"), "another boot")] {
        assert!(Set::read(&t, crash(vec![r])).unwrap().entries.is_empty(), "{what}");
    }
    t.remove(500);
    let mut set = Set::read(&t, crash(vec![rec(500, 50, BOOT)])).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends().is_empty());
    assert_eq!(pids(&set.outcome(&t).unverifiable), vec![501, 502]);
}

/// What the scripted table gives is what the product reads; the real table answers the
/// same questions of this process.
#[test]
fn the_real_table_reads_this_process() {
    let r = me();
    assert!(r.mine && !r.exited && r.start > 0);
    assert!(System.list(None).unwrap().iter().any(|x| x.pid == r.pid));
    let _: &dyn Table = &System;
}

// The one send, in one order (6.0 A1's last paragraph, A2, A3), and what each P1 of the
// review found it did not do. Each test here failed on the send before it was made one order.

/// A table and its daemon source, the daemon's reads noted in the table's trace.
fn traced(t: &Scripted) -> Daemon {
    let t = t.clone();
    Daemon::read(move || {
        t.note("daemon");
        Ok(daemon_id())
    })
}

fn look_on(t: &Scripted) -> Look {
    Look { daemon: traced(t), ..look() }
}

/// The order of one send (A1, A2, A3): the daemon read again; the hold (Linux: the pid
/// descriptor, before anything is read); for a process a marker admitted, its environment;
/// and last, adjacent to the signal, its row. A process the tree ties is never asked for its
/// environment. Moving or dropping any step changes this trace.
#[test]
fn the_one_send_is_one_order() {
    let t = world();
    t.add(202, 201, HARNESS, HARNESS, 22, Some(&[("WORKRIVER_AGENT", M)]));
    t.add(400, 1, 400, 400, 40, Some(&[("WORKRIVER_AGENT", M)]));
    let mut set = Set::read(&t, look_on(&t)).unwrap();
    set.entries.retain(|e| e.id().pid == 202);
    t.clear_trace();
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.trace(), ["daemon", "hold 202", "row 202", "signal 202"], "{:?}", t.trace());
    assert_eq!(t.sends_to(202), vec![libc::SIGTERM]);

    let mut set = Set::read(&t, look_on(&t)).unwrap();
    set.entries.retain(|e| e.id().pid == 400);
    t.clear_trace();
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.trace(), ["daemon", "hold 400", "env 400", "row 400", "signal 400"], "{:?}", t.trace());
    assert_eq!(t.sends_to(400), vec![libc::SIGTERM]);
}

/// The held child's pid is its own only while it is held. Reaped, it is never sent to,
/// whatever process has its number now.
#[test]
fn a_reaped_child_is_never_sent_to() {
    let t = world();
    let l = look();
    let child = l.held.as_ref().unwrap().child.clone();
    let mut set = Set::read(&t, l).unwrap();
    *child.lock() = super::ChildState::Reaped;
    t.remove(HARNESS);
    t.add(HARNESS, 1, 77, 77, 99, Some(&[("HOME", "/h")]));
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(HARNESS).is_empty(), "{:?}", t.sends());
    assert!(pids(&set.outcome(&t).ended).contains(&HARNESS));
}

/// The candidate becomes another process after it is held: its identity is read last, and
/// nothing is sent.
#[test]
fn the_identity_is_read_last() {
    let t = world();
    t.add(202, 201, HARNESS, HARNESS, 22, Some(&[("WORKRIVER_AGENT", M)]));
    let mut set = Set::read(&t, look()).unwrap();
    set.entries.retain(|e| e.id().pid == 202);
    t.at("hold 202", Box::new(|procs, _| procs.get_mut(&202).unwrap().row.start = 99));
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(202).is_empty(), "{:?}", t.sends());
    assert!(pids(&set.outcome(&t).unverifiable).contains(&202));
}

/// The daemon is named again before each send. A process that has become the daemon of
/// this data directory since the set was read gets nothing; a lock that cannot be read at a
/// moment leaves the held child alone signalled, and says so.
#[test]
fn the_daemon_is_read_again_before_each_send() {
    let named = std::sync::Arc::new(std::sync::Mutex::new(Ok(daemon_id())));
    let source = named.clone();
    let l = Look { daemon: Daemon::read(move || source.lock().unwrap().clone()), ..look() };
    let t = world();
    let mut set = Set::read(&t, l.clone()).unwrap();
    *named.lock().unwrap() = Ok(Identity { pid: 201, start: 21, boot: BOOT.into() });
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(201).is_empty(), "{:?}", t.sends());
    assert_eq!(t.sends_to(HARNESS), vec![libc::SIGTERM]);

    *named.lock().unwrap() = Ok(daemon_id());
    let t = world();
    let mut set = Set::read(&t, l).unwrap();
    *named.lock().unwrap() = Err("<data>/lock is cut short".into());
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends(), vec![(HARNESS, libc::SIGTERM)]);
    let o = set.outcome(&t);
    assert!(pids(&o.unverifiable).contains(&201), "{o:?}");
    assert!(o.incomplete.iter().any(|w| w.contains("cut short")), "{o:?}");
}

/// A process the tree alone could tie, whose parent chain to the harness is longer than its
/// bound or cannot be read, is shown `unverifiable`, with why, and sent nothing.
#[test]
fn a_chain_to_the_harness_that_cannot_be_read_is_no_permission() {
    let t = world();
    t.add(600, HARNESS, 600, 600, 3, None);
    for pid in 601..=665 {
        t.add(pid, pid - 1, pid, pid, pid as u64, None);
    }
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(665).is_empty(), "{:?}", t.sends());
    let o = set.outcome(&t);
    assert!(o.unverifiable.iter().any(|p| p.pid == 665 && p.why.as_deref().is_some_and(|w| w.contains("links"))), "{o:?}");

    let t = world();
    t.add(204, HARNESS, 204, 204, 24, None);
    t.add(205, 204, 205, 205, 25, None);
    t.unreadable_row(204);
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(205).is_empty(), "{:?}", t.sends());
    assert!(set.outcome(&t).unverifiable.iter().any(|p| p.pid == 205 && p.why.as_deref().is_some_and(|w| w.contains("under the harness"))));
}

/// A link of the parent chain is the parent as read with its child. A process whose
/// parent's number came to name a child of the harness after the list was read is not
/// under the harness.
#[test]
fn a_link_is_the_parent_read_with_its_child() {
    let t = world();
    // 250 is a child of the harness by the list; 300 was listed under 250, but under the
    // 250 of before, which exited: read again, 300's parent is init.
    t.add(250, HARNESS, 250, 250, 50, Some(&[("HOME", "/h")]));
    t.add(300, 250, 300, 300, 30, Some(&[("HOME", "/h")]));
    t.at("list", Box::new(|procs, _| procs.get_mut(&300).unwrap().row.parent = 1));
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(300).is_empty(), "{:?}", t.sends());
    assert!(set.entries.iter().all(|e| e.id().pid != 300), "{:?}", set.entries);
}

/// The held harness is the agent's whatever its environment shows (decision 154): another
/// start's marker, at the read or at the send, takes nothing from it; its environment is not
/// read.
#[test]
fn the_held_harness_is_ended_whatever_its_environment_shows() {
    let other = || Some([("WORKRIVER_AGENT".to_string(), "a9/1/abc".to_string())].into());
    let t = world();
    t.edit(HARNESS, |p| p.env = other());
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends_to(HARNESS), vec![libc::SIGTERM], "{:?}", t.sends());

    let t = world();
    let mut set = Set::read(&t, look()).unwrap();
    t.edit(HARNESS, |p| p.env = other());
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends_to(HARNESS), vec![libc::SIGTERM], "{:?}", t.sends());
    assert!(!t.trace().iter().any(|c| c == &format!("env {HARNESS}")), "{:?}", t.trace());
}


/// A Linux `stat` whose name holds spaces, brackets, a state's letter, numbers and bytes that
/// are not UTF-8 is read (the fields after its last closing bracket), the count of threads
/// with it.
#[test]
fn a_stat_line_is_read_whatever_the_name_holds() {
    let stat = |pid, bytes: &[u8]| read_stat(pid, bytes, || panic!("ordinary stat"));
    let mut line = b"4242 (a) Z 1 2 3 Threads:\t9 (\xff".to_vec();
    line.extend_from_slice(&[0xff, 0xfe, b')', b')']);
    line.extend_from_slice(b" S 7 8 9 0 -1 4194560 0 0 0 0 1 2 0 0 20 0 3 0 12345 0 0");
    assert_eq!(stat(4242, &line).unwrap(), Some(Stat { ticks: 12345, parent: 7, group: 8, session: 9, state: 'S', threads: 3 }));
    let zombie = stat(5, b"5 (x) Z 1 5 5 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 99 0 0").unwrap().unwrap();
    assert_eq!((zombie.state, zombie.threads), ('Z', 1));
}

// A record read while Linux was releasing a task, with a name containing a closing bracket.
const RELEASE: &str = "17 (a) b) Z 0 -1 -1 0 -1 4227148 36 0 0 0 0 0 0 0 20 0 0 0 20622 0 0 0 0 0 0 0 0 0 0 0 0 1 0 0 17 3 0 0 0 0 0 0 0 0 0 0 0 0 0\n";

#[test]
fn a_released_task_is_gone_only_when_its_process_directory_is_gone() {
    use std::io;

    for state in ["X", "Z", "R"] {
        let line = RELEASE.replace('Z', state);
        for errno in [libc::ENOENT, libc::ESRCH] {
            let row = read_stat(17, line.as_bytes(), || Err(io::Error::from_raw_os_error(errno)));
            assert!(matches!(row, Ok(None)), "{state}, errno {errno}: {row:?}");
        }
    }
}

// A non-leader exec can release the old leader while the process continues.
#[test]
fn a_released_task_does_not_prove_an_exit() {
    for state in ["X", "Z", "R"] {
        let line = RELEASE.replace('Z', state);
        assert!(read_stat(17, line.as_bytes(), || Ok(())).is_err());
        let denied = read_stat(17, line.as_bytes(), || Err(std::io::ErrorKind::PermissionDenied.into()));
        assert_eq!(denied.unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
    }
}

#[test]
fn a_malformed_stat_with_a_missing_process_directory_means_gone() {
    let ok = "5 (x) S 1 5 5 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 99 0 0";
    assert!(read_stat(5, ok.as_bytes(), || panic!()).unwrap().is_some());
    for bad in [
        ok.replace("99 0 0", "? 0 0").as_bytes(),
        ok.replace("S 1", "SS 1").as_bytes(),
        ok.replace("S 1 5 5", "S -1 5 5").as_bytes(),
        ok.replace("S 1 5 5", "S 1 -1 5").as_bytes(),
        ok.replace("S 1 5 5", "S 1 5 -1").as_bytes(),
        ok.replace("20 0 1 0", "20 0 ? 0").as_bytes(),
        &ok.as_bytes()[..ok.len() - 7],
        b"5 x S 1 5 5",
        b"5 (x) \xff",
    ] {
        let error = read_stat(5, bad, || Ok(())).unwrap_err();
        assert_eq!(error.to_string(), "/proc/5/stat makes no sense");
        let row = read_stat(5, bad, || Err(std::io::ErrorKind::NotFound.into()));
        assert_eq!(row.unwrap(), None, "{bad:?}");
    }
}

#[test]
fn an_ordinary_zombie_needs_no_directory_check() {
    for (threads, exited) in [(1, true), (2, false)] {
        let zombie = format!("17 (x) Z 1 5 5 0 -1 0 0 0 0 0 0 0 0 0 20 0 {threads} 0 99 0 0");
        let row = read_stat(17, zombie.as_bytes(), || panic!("ordinary zombie")).unwrap().unwrap();
        assert_eq!(row.exited(), exited);
    }
}

/// A recorded command's leader that has exited and is not reaped yet is gone as a
/// leader: its members are shown `unverifiable`, never signalled, as with a leader no longer
/// there; a leader's pid with another start is still neither.
#[test]
fn an_exited_recorded_leader_does_not_hide_its_members() {
    let crash = |sessions| Look { held: None, within: Vec::new(), sessions, ..look() };
    let rec = |leader| vec![Recorded { sid: 500, leader, boot: BOOT.into() }];
    let t = Scripted::new(BOOT);
    t.add(DAEMON, 1, DAEMON, DAEMON, 5, Some(&[("HOME", "/h")]));
    t.add(500, 1, 500, 500, 50, None);
    t.add(501, 1, 500, 500, 51, Some(&[("HOME", "/h")]));
    t.edit(500, |p| p.row.exited = true);
    let mut set = Set::read(&t, crash(rec(50))).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends().is_empty(), "{:?}", t.sends());
    assert_eq!(pids(&set.outcome(&t).unverifiable), vec![501]);
    assert!(Set::read(&t, crash(rec(49))).unwrap().entries.is_empty(), "another start of that pid");
}

// --- Primitives that answer only what they know ------------------------------------------

/// The look a close takes of the harness `child` (its start 20), as the host takes it.
fn close_look(child: &ChildHold, moment: crate::host::tied::Moment) -> Look {
    crate::host::tied::look_for(ME, Daemon::fixed(Ok(daemon_id())), M, Some((child.clone(), Some(20))), moment)
}

/// The harness was reaped and its number came round: a new session and group of that number,
/// a member unmarked. The old leader's pid ties nothing now, by session, group or tree, and
/// nothing of that new session is sent to.
#[test]
fn a_reaped_leader_ties_nothing_new() {
    use crate::host::tied::Moment;
    for moment in [Moment::Close { leader_lives: true }, Moment::Close { leader_lives: false }, Moment::Died] {
        let t = world();
        t.remove(201);
        t.remove(HARNESS);
        t.add(HARNESS, 1, HARNESS, HARNESS, 99, Some(&[("HOME", "/h")]));
        t.add(401, HARNESS, HARNESS, HARNESS, 98, Some(&[("HOME", "/h")]));
        let child = ChildHold::new(HARNESS);
        *child.lock() = super::ChildState::Reaped;
        let mut set = Set::read(&t, close_look(&child, moment)).unwrap();
        assert!(set.entries().iter().all(|e| e.id().pid != 401), "{moment:?}: {:?}", set.entries());
        set.signal(&t, libc::SIGTERM);
        set.signal(&t, libc::SIGKILL);
        assert!(t.sends().is_empty(), "{moment:?}: {:?}", t.sends());
    }
}

/// What the leader's pid took while it was held stays taken, by its own identity: a member
/// of its session, read while the leader was held, is still sent to after the leader is
/// reaped (and the member given another parent).
#[test]
fn what_was_taken_while_held_stays_taken() {
    use crate::host::tied::Moment;
    let t = world();
    t.edit(201, |p| p.env = Some([("HOME".to_string(), "/h".to_string())].into()));
    let child = ChildHold::new(HARNESS);
    let mut set = Set::read(&t, close_look(&child, Moment::Close { leader_lives: true })).unwrap();
    assert!(set.entries().iter().any(|e| e.id().pid == 201), "{:?}", set.entries());
    *child.lock() = super::ChildState::Reaped;
    t.remove(HARNESS);
    t.edit(201, |p| p.row.parent = 1);
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends_to(201), vec![libc::SIGTERM]);
    assert!(t.sends_to(HARNESS).is_empty());
}

/// A read of an environment that failed is no answer: a process nothing structural ties is
/// not admitted by it and the outcome says it was not looked at; one a marker admitted, whose
/// read before a send fails or is not complete, is sent nothing and is `unverifiable`.
#[test]
fn a_failed_environment_read_is_no_answer() {
    let t = world();
    t.add(500, 1, 500, 500, 50, Some(&[("WORKRIVER_AGENT", M)]));
    t.failing_env(500);
    let set = Set::read(&t, look()).unwrap();
    assert!(set.entries.iter().all(|e| e.id().pid != 500), "{:?}", set.entries);
    assert!(set.incomplete.iter().any(|w| w.contains("process 500")), "{:?}", set.incomplete);

    for how in ["failed", "not complete"] {
        let t = world();
        t.add(500, 1, 500, 500, 50, Some(&[("WORKRIVER_AGENT", M)]));
        let mut set = Set::read(&t, look()).unwrap();
        assert!(set.entries.iter().any(|e| e.id().pid == 500), "admitted by its marker");
        if how == "failed" {
            t.failing_env(500);
        } else {
            t.edit(500, |p| p.env = None);
        }
        set.signal(&t, libc::SIGTERM);
        assert!(t.sends_to(500).is_empty(), "{how}: {:?}", t.sends());
        assert!(pids(&set.outcome(&t).unverifiable).contains(&500), "{how}");
    }
}

/// The reader's errors, by the system's own errno: what the system gives for a process it
/// will not or cannot show now is no read (refused); only "no such process" may be gone;
/// anything else is a failed read.
#[test]
fn only_the_systems_refusal_is_a_refusal() {
    use super::table::{Refusal, refusal};
    let t = || "e".to_string();
    #[cfg(target_os = "linux")]
    {
        assert_eq!(refusal(Some(libc::EACCES), t()), Refusal::Refused);
        assert_eq!(refusal(Some(libc::EPERM), t()), Refusal::Refused);
        assert_eq!(refusal(Some(libc::ENOENT), t()), Refusal::NotThere(t()));
        assert_eq!(refusal(Some(libc::ESRCH), t()), Refusal::NotThere(t()));
        assert_eq!(refusal(Some(libc::EINVAL), t()), Refusal::Failed(t()));
        assert_eq!(refusal(Some(libc::EIO), t()), Refusal::Failed(t()));
    }
    #[cfg(target_os = "macos")]
    {
        assert_eq!(refusal(Some(libc::EINVAL), t()), Refusal::Refused);
        assert_eq!(refusal(Some(libc::EIO), t()), Refusal::Refused);
        assert_eq!(refusal(Some(libc::EPERM), t()), Refusal::Failed(t()));
        assert_eq!(refusal(Some(libc::ESRCH), t()), Refusal::NotThere(t()));
        assert_eq!(refusal(Some(libc::EACCES), t()), Refusal::Failed(t()));
    }
    for e in [libc::ENOMEM, libc::EMFILE, libc::EFAULT, libc::EINTR] {
        assert_eq!(refusal(Some(e), t()), Refusal::Failed(t()), "errno {e}");
    }
    assert_eq!(refusal(None, t()), Refusal::Failed(t()));
}

/// The close's one deadline bounds every check: what is not checked or sent by then is
/// `unverifiable`, nothing is sent after it, and the outcome says the time ran out.
#[test]
fn the_closes_deadline_bounds_every_check() {
    // Past it before the read: nothing is listed or read, the leader alone is known, by its
    // hold, and nothing is sent.
    let t = world();
    let late = Look { by: Some(std::time::Instant::now()), ..look() };
    let why = Set::read(&t, late.clone()).unwrap_err();
    assert!(why.contains("time ran out"), "{why}");
    assert!(t.trace().is_empty(), "{:?}", t.trace());
    let mut set = Set::held_only(late, why);
    set.signal(&t, libc::SIGTERM);
    let o = set.outcome(&t);
    assert!(t.sends().is_empty(), "{:?}", t.sends());
    assert!(pids(&o.unverifiable).contains(&HARNESS), "{o:?}");
    assert!(o.incomplete.iter().any(|w| w.contains("time ran out")), "{o:?}");

    let t = world();
    let soon = Look { by: Some(std::time::Instant::now() + Duration::from_millis(30)), ..look() };
    let mut set = Set::read(&t, soon).unwrap();
    std::thread::sleep(Duration::from_millis(40));
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(201).is_empty(), "{:?}", t.sends());
    let o = set.outcome(&t);
    assert!(o.unverifiable.iter().any(|p| p.pid == 201 && p.why.as_deref().is_some_and(|w| w.contains("time ran out"))), "{o:?}");
}

/// What the tree might tie and could not be shown to: listed `unverifiable` with why, unless
/// its own marker admits it (R2), which needs no chain.
#[test]
fn an_unread_chain_hides_nothing_a_marker_admits() {
    let t = world();
    t.add(600, HARNESS, 600, 600, 60, None);
    t.add(601, 600, 601, 601, 61, Some(&[("WORKRIVER_AGENT", M)]));
    t.add(602, 600, 602, 602, 62, None);
    t.unreadable_row(600);
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    let o = set.outcome(&t);
    assert_eq!(t.sends_to(601), vec![libc::SIGTERM], "{o:?}");
    assert!(o.unverifiable.iter().any(|p| p.pid == 602 && p.why.is_some()), "{o:?}");
    assert!(t.sends_to(602).is_empty(), "{:?}", t.sends());
}

/// A held leader whose wait failed is lost: never sent to as the held child, its pid ties
/// nothing, and its end is not known: `unverifiable`, never `ended`. (One that carries the
/// marker is taken by it, as any process is: by its own identity, never by the hold.)
#[test]
fn a_lost_leader_is_never_ended() {
    // Lost before the read, and unmarked: nothing but its hold names it, and that is no
    // longer a fact.
    let t = world();
    t.edit(HARNESS, |p| p.env = Some([("HOME".to_string(), "/h".to_string())].into()));
    let l = look();
    let child = l.held.as_ref().unwrap().child.clone();
    *child.lock() = super::ChildState::Lost;
    let mut set = Set::read(&t, l).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(HARNESS).is_empty(), "{:?}", t.sends());
    set.gone(&t);
    let o = set.outcome(&t);
    assert!(pids(&o.unverifiable).contains(&HARNESS) && !pids(&o.ended).contains(&HARNESS), "{o:?}");

    // Lost after the read, unmarked: the same.
    let t = world();
    t.edit(HARNESS, |p| p.env = Some([("HOME".to_string(), "/h".to_string())].into()));
    let l = look();
    let child = l.held.as_ref().unwrap().child.clone();
    let mut set = Set::read(&t, l).unwrap();
    *child.lock() = super::ChildState::Lost;
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(HARNESS).is_empty(), "{:?}", t.sends());
    set.gone(&t);
    let o = set.outcome(&t);
    assert!(pids(&o.unverifiable).contains(&HARNESS) && !pids(&o.ended).contains(&HARNESS), "{o:?}");
}

/// A sidecar keeps its children waitable before it starts anything (A3): from a process
/// that let the system reap them, a child it then makes is still held when it exits.
#[test]
fn children_are_kept_waitable() {
    let status = role("role_reaping").status().unwrap();
    assert_eq!(status.code(), Some(0), "a child made after keep_children was reaped by the system");
}

/// The deadline is asked before each row's reads: a scan that runs out reads no further row
/// and lets the leader's lock go, and says how much it did not look at.
#[test]
fn a_scan_past_its_deadline_reads_nothing_more() {
    let t = world();
    for pid in 400..408 {
        t.add(pid, 1, pid, pid, 40, None);
        t.at(&format!("env {pid}"), Box::new(|_, _| std::thread::sleep(Duration::from_millis(5))));
    }
    let by = std::time::Instant::now() + Duration::from_millis(12);
    let l = Look { by: Some(by), ..look() };
    let child = l.held.as_ref().unwrap().child.clone();
    let set = Set::read(&t, l).unwrap();
    let reads = |t: &Scripted| t.trace().iter().filter(|s| s.starts_with("env 40")).count();
    assert!(reads(&t) <= 3, "{} reads of rows past the deadline: {:?}", reads(&t), t.trace());
    assert!(set.incomplete.iter().any(|w| w.contains("were not looked at")), "{:?}", set.incomplete);
    // The lock was let go: the leader can be reaped now.
    assert!(child.live().is_some());
}

/// The macOS record of `KERN_PROCARGS2`: values only from a record that holds the
/// environment's end (R2); a record cut after its arguments (the system's withheld
/// environment), inside its environment, or right after a variable shows nothing; a record
/// short of its frame is a failed read. The path is padded to the process's pointer size, and
/// only a record that fits no such padding is read every way, showing values only when every
/// reading gives the same complete environment.
#[test]
fn only_a_complete_record_shows_an_environment() {
    use super::table::{Refusal, procargs};
    /// A record as the system makes it: the path, its NUL, the NULs that pad it to
    /// `pointer`, the arguments each with its NUL, then `rest`.
    fn record(pointer: usize, path: &str, args: &[&str], rest: &[u8]) -> Vec<u8> {
        let mut b = (args.len() as i32).to_ne_bytes().to_vec();
        b.extend_from_slice(path.as_bytes());
        b.push(0);
        while (b.len() - 4) % pointer != 0 {
            b.push(0);
        }
        for a in args {
            b.extend_from_slice(a.as_bytes());
            b.push(0);
        }
        b.extend_from_slice(rest);
        b
    }
    fn raw(argc: i32, body: &[u8]) -> Vec<u8> {
        let mut b = argc.to_ne_bytes().to_vec();
        b.extend_from_slice(body);
        b
    }
    let room = 1 << 20;
    let env = b"HOME=/h\0WORKRIVER_AGENT=m\0\0\0ptr_munge=\0";
    let vars = vec![&b"HOME=/h"[..], &b"WORKRIVER_AGENT=m"[..]];
    // Measured on macOS 26: /bin/sleep 30 read by another process of its account (five NULs
    // pad its path), cut after its arguments.
    let withheld = raw(2, b"/bin/sleep\0\0\0\0\0\0/bin/sleep\x0030\0");
    assert_eq!(withheld, record(8, "/bin/sleep", &["/bin/sleep", "30"], b""));
    assert_eq!(procargs(&withheld, room, 8), Err(Refusal::Refused));
    // An empty environment (env -i): its end alone, then the rest of the strings.
    assert_eq!(procargs(&record(8, "./x", &["x"], b"\0\0ptr_munge=\0"), room, 8), Ok(Vec::new()));
    // Cut inside the environment, or right after a variable, before the environment's end.
    for rest in [&b"HOME=/h\0WORKRIVER_AG"[..], b"HOME=/h\0WORKRIVER_AGENT=m\0", b"HOME=/h\0WORKRIVER_AGENT=m"] {
        assert_eq!(procargs(&record(8, "./x", &["x"], rest), room, 8), Err(Refusal::Refused), "{rest:?}");
    }
    // Every length of path, so every count of padding (none at all included), each with its
    // first argument empty and not: one reading, the variables all there.
    for len in 1..=16 {
        let path = format!("/{}", "p".repeat(len - 1));
        for pointer in [8, 4] {
            for args in [&["", "x"][..], &["x", "y"], &[""], &["", ""]] {
                let r = record(pointer, &path, args, env);
                assert_eq!(procargs(&r, room, pointer), Ok(vars.clone()), "{path} {pointer} {args:?}");
                let cut = record(pointer, &path, args, b"");
                assert_eq!(procargs(&cut, room, pointer), Err(Refusal::Refused), "{path} {pointer} {args:?} cut");
            }
        }
    }
    // A record that fits no padding (fewer NULs than the alignment asks), with one reading (no
    // argument, so no empty one): its values; with readings that differ: nothing.
    let agree = raw(0, b"/bin/sleep\0\0HOME=/h\0\0");
    assert_eq!(procargs(&agree, room, 8), Ok(vec![&b"HOME=/h"[..]]));
    let differ = raw(2, b"/bin/sleep\0\0x\0WORKRIVER_AGENT=m\0\0\0ptr_munge=\0");
    assert_eq!(procargs(&differ, room, 8), Err(Refusal::Refused));
    assert_eq!(procargs(&raw(2, b"/bin/sleep\0\x0030\0"), room, 8), Err(Refusal::Refused));
    for (what, bytes) in [
        ("a count and nothing more", raw(3, b"")),
        ("no count", vec![1, 0]),
        ("a path without its end", raw(1, b"/bin/sl")),
        ("an argument without its end", raw(2, b"/bin/sleep\0\0\0\0\0\0/bin/sleep\x003")),
        ("fewer arguments than counted", raw(3, b"/bin/sleep\0\0\0\0\0\0/bin/sleep\x0030\0")),
        ("a negative count", raw(-1, b"/bin/sleep\0")),
    ] {
        assert!(matches!(procargs(&bytes, room, 8), Err(Refusal::Failed(_))), "{what}: {:?}", procargs(&bytes, room, 8));
    }
    // A record that filled its buffer may have lost its start.
    let shown = record(8, "./x", &["x"], env);
    assert!(matches!(procargs(&shown, shown.len(), 8), Err(Refusal::Failed(_))));
}

/// A process started with an empty first argument and one variable (macOS: the record's
/// empty argument right after the path's padding) shows that variable, read as it is.
#[test]
fn an_empty_first_argument_hides_no_variable() {
    use std::os::unix::process::CommandExt;
    let mut c = role("role_stdin");
    c.arg0("").env_clear().env(MARKER, "a8/1/abc").stdin(Stdio::piped());
    let k = Kid(c.spawn().unwrap());
    let seen = until("its environment", || Some(System.var(k.0.id(), MARKER)).filter(|v| !matches!(v, Var::Failed(_) | Var::Unreadable)));
    assert_eq!(seen, Var::Value("a8/1/abc".into()));
}

/// A held leader whose wait failed after it was taken, and that its own marker took too, is
/// read again as any process is (its marker, its identity, a hold of its own),
/// never sent to as the child it was; the same proof a fresh read would use.
#[test]
fn a_lost_leader_is_still_what_its_own_marker_took() {
    let t = world();
    let l = look();
    let child = l.held.as_ref().unwrap().child.clone();
    let mut set = Set::read(&t, l).unwrap();
    *child.lock() = super::ChildState::Lost;
    set.rescan(&t);
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends_to(HARNESS), vec![libc::SIGTERM], "{:?}", set.outcome(&t));
    assert!(t.trace().iter().any(|s| s == &format!("signal {HARNESS}")), "sent through a hold of its own: {:?}", t.trace());
    assert!(!t.trace().iter().any(|s| s == &format!("child {HARNESS}")), "never as the child: {:?}", t.trace());

    // Lost with an unknown start: not read as any process (its identity is not known).
    let t = world();
    let mut l = look();
    l.held.as_mut().unwrap().start = None;
    let child = l.held.as_ref().unwrap().child.clone();
    let mut set = Set::read(&t, l).unwrap();
    *child.lock() = super::ChildState::Lost;
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(HARNESS).is_empty(), "{:?}", t.sends());
}

/// A join that reopens a placeholder (a held leader listed by its hold when the table or the
/// boot could not be read) takes the identity, boot included, of the read that proved it:
/// the live process is signalled and never written ended.
#[test]
fn a_placeholder_reopened_by_a_join_is_never_ended_unsignalled() {
    let t = world();
    t.edit(HARNESS, |p| p.dies_at = None);
    let l = look();
    let child = l.held.as_ref().unwrap().child.clone();
    *child.lock() = super::ChildState::Lost;
    let mut set = Set::held_only(l.clone(), "the processes cannot be listed".into());
    let fresh = Set::read(&t, l).unwrap();
    set.join(fresh);
    set.signal(&t, libc::SIGTERM);
    let o = set.outcome(&t);
    assert_eq!(t.sends_to(HARNESS), vec![libc::SIGTERM], "{o:?}");
    assert!(!pids(&o.ended).contains(&HARNESS), "{o:?}");
    assert!(pids(&o.alive).contains(&HARNESS), "{o:?}");
}

/// A zombie of our own (exited, not reaped) gives no answer of its environment but "gone"
/// (Linux: the kernel refuses its environ as it does a not dumpable one's).
#[test]
fn a_zombies_environment_is_gone() {
    let mut z = role("role_wait").env("WORKRIVER_AGENT", "x").spawn().unwrap();
    let pid = z.id();
    z.kill().unwrap();
    until("the zombie", || System.row(pid).unwrap().is_some_and(|r| r.exited).then_some(()));
    assert_eq!(System.var(pid, "WORKRIVER_AGENT"), Var::Gone);
    z.wait().unwrap();
}

#[cfg(target_os = "linux")]
fn zombie_leader(pid: u32) -> Option<Stat> {
    let bytes = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    read_stat(pid, &bytes, || panic!("the leader is still held")).unwrap().filter(|s| s.state == 'Z')
}

/// Linux: a process whose leader has exited (a zombie) while another of its threads runs has
/// not exited: it is listed, and not as ended; once its last thread ends, it has.
#[cfg(target_os = "linux")]
#[test]
fn a_leader_gone_while_a_thread_runs_is_no_end() {
    let dir = tempfile::tempdir().unwrap();
    let (stop, out) = (dir.path().join("stop"), dir.path().join("out"));
    let _k = Kid(role("role_leader_gone").env(ROLE_STOP, &stop).env(ROLE_OUT, &out).spawn().unwrap());
    let pid: u32 = until("the process", || std::fs::read_to_string(&out).ok().and_then(|t| t.parse().ok()));
    // What the case is: its leader a zombie, two threads counted.
    let s = until("its leader's exit", || zombie_leader(pid));
    assert_eq!(s.threads, 2, "{s:?}");
    let status = String::from_utf8(std::fs::read(format!("/proc/{pid}/status")).unwrap()).unwrap();
    assert!(status.lines().any(|l| l.split_whitespace().eq(["Threads:", "2"])), "the same count as status gives: {status}");
    let r = System.row(pid).unwrap().expect("it is there");
    assert!(!r.exited, "a leader gone while a thread runs taken for the process's end: {r:?}");
    assert!(System.list(None).unwrap().iter().any(|x| x.pid == pid && !x.exited), "listed as it is");
    std::fs::write(&stop, "").unwrap();
    until("its end", || System.row(pid).unwrap().is_none_or(|r| r.exited).then_some(()));
}

/// Whether a process runs has one reading, the table's (6.0, rule A): this process runs; one
/// reaped has not; another account's live process is not known, never dead; and on Linux a
/// process whose leader exited while another thread runs runs.
#[test]
fn whether_a_process_runs_is_the_tables_reading() {
    let me = me();
    assert_eq!(super::runs(&System, me.pid, me.start), Ok(true));
    assert_eq!(super::runs(&System, me.pid, me.start + 1), Ok(false), "its pid with another start");
    let mut gone = Command::new("/usr/bin/true").spawn().unwrap();
    let id = (gone.id(), super::start(gone.id()).unwrap());
    gone.wait().unwrap();
    assert_eq!(super::runs(&System, id.0, id.1), Ok(false), "reaped");
    // pid 1 is the system's, another account's, and runs.
    let init = System.row(1).unwrap().expect("pid 1 is listed");
    assert!(!init.mine && !init.exited, "{init:?}");
    assert!(super::runs(&System, 1, init.start).is_err(), "another account's live process: not known, never dead");
    #[cfg(target_os = "linux")]
    {
        let dir = tempfile::tempdir().unwrap();
        let (stop, out) = (dir.path().join("stop"), dir.path().join("out"));
        let _k = Kid(role("role_leader_gone").env(ROLE_STOP, &stop).env(ROLE_OUT, &out).spawn().unwrap());
        let pid: u32 = until("the process", || std::fs::read_to_string(&out).ok().and_then(|t| t.parse().ok()));
        until("its leader's exit", || zombie_leader(pid));
        let start = System.row(pid).unwrap().unwrap().start;
        assert_eq!(super::runs(&System, pid, start), Ok(true), "a leader gone while a thread runs");
        std::fs::write(&stop, "").unwrap();
        until("its end", || (super::runs(&System, pid, start) == Ok(false)).then_some(()));
    }
    // A row that cannot be read: an error, never "not running".
    let t = Scripted::new("b1");
    t.add(70, 1, 70, 70, 5, None);
    t.unreadable_row(70);
    assert!(super::runs(&t, 70, 5).is_err(), "a failed read is never dead");
}

/// A process has ended when it is `X`, or `Z` with no other thread; a `Z` leader with another
/// thread lives.
#[test]
fn a_zombie_leader_ends_the_process_only_alone() {
    let z = Stat { ticks: 1, parent: 1, group: 1, session: 1, state: 'Z', threads: 1 };
    assert!(z.exited());
    assert!(!Stat { threads: 2, ..z.clone() }.exited());
    assert!(Stat { state: 'X', threads: 0, ..z.clone() }.exited());
    assert!(!Stat { state: 'S', ..z.clone() }.exited());
}

/// The close's one deadline bounds every read: whatever moment it passes at, no call of the
/// table begins after it: not the listing, the daemon's read, an environment, the parent
/// chain's links, a send's last read or its signal, a later moment's scan, nor the end's last
/// looks.
#[test]
fn no_read_begins_after_the_close_deadline() {
    let slow = Duration::from_millis(3);
    for d in (0..120).step_by(3) {
        let t = world();
        // Under the harness, three deep, each in a session of its own: the parent chain.
        t.add(210, HARNESS, 210, 210, 30, Some(&[(MARKER, M)]));
        t.add(211, 210, 211, 211, 31, Some(&[(MARKER, M)]));
        t.add(212, 211, 212, 212, 32, Some(&[(MARKER, M)]));
        // Tied by nothing but their marker.
        for p in 220..230 {
            t.add(p, 1, p, p, 40, Some(&[(MARKER, M)]));
        }
        // In the harness's session.
        t.add(230, HARNESS, HARNESS, HARNESS, 50, Some(&[(MARKER, M)]));
        t.slow(slow);
        let mut look = look();
        let by = Instant::now() + Duration::from_millis(d);
        look.by = Some(by);
        if let Ok(mut set) = Set::read(&t, look) {
            set.signal(&t, libc::SIGTERM);
            set.rescan(&t);
            set.signal(&t, libc::SIGKILL);
            let _ = set.gone(&t);
            let _ = set.outcome(&t);
        }
        // Each call's start is stamped before its latency: none began after the deadline,
        // beyond the gap between the product's last look at the clock and its call.
        let late = t.calls_begun_after(by + Duration::from_millis(1));
        assert!(late.is_empty(), "deadline at {d} ms: {late:?}");
    }
    // The system's own listing stops between rows.
    assert!(System.list(Some(Instant::now())).is_err());
}

/// Past the deadline the end's last looks read nothing: what is still open is shown
/// unverifiable, with why; what was already known stays.
#[test]
fn the_last_looks_past_the_deadline_read_nothing() {
    let t = Scripted::new(BOOT);
    t.add(DAEMON, 1, DAEMON, DAEMON, 5, None);
    let mut look = look();
    look.held = None;
    look.within = vec![ME];
    for pid in 200..208 {
        t.add(pid, 1, pid, pid, 1, Some(&[(MARKER, M)]));
    }
    let by = Instant::now() + Duration::from_millis(100);
    look.by = Some(by);
    let mut set = Set::read(&t, look).unwrap();
    assert_eq!(set.entries().len(), 8);
    // One is seen gone before the deadline.
    t.edit(200, |p| p.row.exited = true);
    assert!(!set.gone(&t));
    std::thread::sleep(by.saturating_duration_since(Instant::now()));
    let n = t.trace().len();
    assert!(set.gone(&t), "nothing more to wait for");
    let o = set.outcome(&t);
    assert!(t.trace()[n..].iter().all(|c| !c.starts_with("row ")), "{:?}", &t.trace()[n..]);
    assert_eq!(pids(&o.ended), vec![200], "{o:?}");
    assert_eq!(o.unverifiable.len(), 7, "{o:?}");
    assert!(o.unverifiable.iter().all(|p| p.why.as_deref().is_some_and(|w| w.contains("time ran out"))), "{o:?}");
    assert!(t.sends().is_empty());
}

/// The outcome alone, past the deadline, reads nothing either.
#[test]
fn the_outcome_past_the_deadline_reads_nothing() {
    let t = Scripted::new(BOOT);
    t.add(DAEMON, 1, DAEMON, DAEMON, 5, None);
    let mut look = look();
    look.held = None;
    for pid in 200..204 {
        t.add(pid, 1, pid, pid, 1, Some(&[(MARKER, M)]));
    }
    let by = Instant::now() + Duration::from_millis(50);
    look.by = Some(by);
    let set = Set::read(&t, look).unwrap();
    std::thread::sleep(by.saturating_duration_since(Instant::now()));
    let n = t.trace().len();
    let o = set.outcome(&t);
    assert_eq!(&t.trace()[n..], &[] as &[String]);
    assert_eq!(o.unverifiable.len(), 4, "{o:?}");
}

/// The deadline passing in a send, at its environment's read: neither its last read nor the
/// signal is made.
#[test]
fn a_send_that_runs_late_sends_nothing() {
    let t = world();
    t.add(300, 1, 300, 300, 40, Some(&[(MARKER, M)]));
    let mut look = look();
    look.held = None;
    let by = Instant::now() + Duration::from_millis(300);
    look.by = Some(by);
    // The scan reads its environment once, the send once more: the deadline passes there.
    for k in 0..2 {
        t.at("env 300", Box::new(move |_, _| {
            if k == 1 {
                std::thread::sleep((by + Duration::from_millis(5)).saturating_duration_since(Instant::now()));
            }
        }));
    }
    let mut set = Set::read(&t, look).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(300).is_empty(), "{:?}", t.sends());
    let late = t.calls_begun_after(by);
    assert!(!late.iter().any(|c| c.ends_with(" 300")), "{late:?}");
}

/// The daemon is not read once the listing has used up the close's time (the review's P2-2):
/// no read of `<data>/lock` begins after the deadline, and nothing but the held child is sent
/// to. The machine's table under a deadline gives no answer past it.
#[test]
fn the_daemon_is_not_read_past_the_deadline() {
    let t = world();
    let by = Instant::now() + Duration::from_millis(100);
    t.at("list", Box::new(move |_, _| std::thread::sleep((by + Duration::from_millis(5)).saturating_duration_since(Instant::now()))));
    let look = Look { by: Some(by), ..look_on(&t) };
    let mut set = Set::read(&t, look).unwrap();
    assert!(!t.trace().iter().any(|c| c == "daemon"), "{:?}", t.trace());
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends().iter().all(|(p, _)| *p == HARNESS), "{:?}", t.sends());

    let past = super::table::Until(Instant::now());
    assert!(past.list(None).is_err());
    #[cfg(target_os = "macos")]
    assert!(matches!(past.env(std::process::id(), &["HOME"]), super::table::Env::Failed(_)));
}

// --- Decision 154: what the tree or a held session ties is the agent's -------------------

/// What the tree or the held session ties is never asked for its environment: a process under
/// the harness, one under that, and one in the harness's session alone, each with an
/// environment that cannot be read, is empty, or changes between reads, are ended with **no
/// read of any environment**, at the scan or at a send.
#[test]
fn what_the_tree_or_session_ties_is_ended_with_no_environment_read() {
    for shape in ["unreadable", "empty", "changing"] {
        let t = Scripted::new(BOOT);
        t.add(DAEMON, 1, DAEMON, DAEMON, 5, Some(&[("HOME", "/h")]));
        t.add(ME, DAEMON, ME, ME, 10, Some(&[(MARKER, M)]));
        let tied = [HARNESS, 210, 211, 212];
        for (pid, parent, group, session, start) in [(HARNESS, ME, HARNESS, HARNESS, 20), (210, HARNESS, 210, 210, 30), (211, 210, 210, 210, 31), (212, 1, 212, HARNESS, 32)] {
            let env: Option<&[(&str, &str)]> = match shape {
                "unreadable" => None,
                "empty" => Some(&[]),
                _ => Some(&[(MARKER, "a9/1/abc")]),
            };
            t.add(pid, parent, group, session, start, env);
            if shape == "changing" {
                for call in ["list", "hold", "row"] {
                    let call = if call == "list" { call.to_string() } else { format!("{call} {pid}") };
                    t.at(&call, Box::new(move |procs, _| {
                        let p = procs.get_mut(&pid).unwrap();
                        let next = if p.env.as_ref().is_some_and(|e| e.get(MARKER).is_some_and(|v| v == M)) { "a9/1/abc" } else { M };
                        p.env = Some([(MARKER.to_string(), next.to_string())].into());
                    }));
                }
            }
        }
        let mut set = Set::read(&t, look()).unwrap();
        set.signal(&t, libc::SIGTERM);
        set.signal(&t, libc::SIGKILL);
        let o = set.outcome(&t);
        let reads: Vec<String> = t.trace().into_iter().filter(|c| c.starts_with("env ")).collect();
        assert!(reads.is_empty(), "{shape}: environments read: {reads:?}");
        for pid in tied {
            assert_eq!(t.sends_to(pid), vec![libc::SIGTERM], "{shape}: {pid}: {:?}", t.sends());
            assert!(pids(&o.ended).contains(&pid), "{shape}: {pid}: {o:?}");
        }
    }
}

/// A daemon of another data directory that the agent started under its harness is the
/// agent's: it, its sidecar, its harness and what that started (each with the other
/// directory's marker) are ended by the close; this directory's daemon is still never
/// signalled.
#[test]
fn another_directorys_daemon_under_the_harness_is_ended_with_what_it_started() {
    let t = world();
    let other = "a1/1/fff";
    t.add(210, HARNESS, HARNESS, HARNESS, 30, Some(&[("HOME", "/h")]));
    t.add(211, 210, 211, 211, 31, Some(&[(MARKER, other)]));
    t.add(212, 211, 212, 212, 32, Some(&[(MARKER, other)]));
    t.add(213, 212, 212, 212, 33, Some(&[(MARKER, other), ("FAKE_SESSION", "s1")]));
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    set.signal(&t, libc::SIGKILL);
    let o = set.outcome(&t);
    for pid in 210..=213 {
        assert_eq!(t.sends_to(pid), vec![libc::SIGTERM], "{pid}: {:?}", t.sends());
        assert!(pids(&o.ended).contains(&pid), "{pid}: {o:?}");
    }
    assert!(t.sends_to(DAEMON).is_empty() && t.sends_to(ME).is_empty(), "{:?}", t.sends());
}

/// A record whose readings differ (one takes the marker for an argument, the other shows it)
/// is no read: nothing is admitted by it.
#[test]
fn an_ambiguous_record_shows_nothing() {
    use super::table::{Refusal, procargs};
    let mut b = 2i32.to_ne_bytes().to_vec();
    b.extend_from_slice(b"/bin/sleep\0\0x\0WORKRIVER_AGENT=m\0\0\0ptr_munge=\0");
    assert_eq!(procargs(&b, 1 << 20, 8), Err(Refusal::Refused));
}

/// A process nothing structural ties, whose one read gives our marker under one reading only,
/// is not admitted: in no list, and sent nothing.
#[test]
fn a_marker_only_process_with_an_ambiguous_read_is_not_admitted() {
    let t = world();
    // What the table gives of a record whose readings differ (above): no complete read.
    t.add(400, 1, 400, 400, 40, None);
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    let o = set.outcome(&t);
    assert!(t.sends_to(400).is_empty(), "{:?}", t.sends());
    assert!(![&o.ended, &o.alive, &o.unverifiable].iter().any(|l| pids(l).contains(&400)), "{o:?}");
}

// --- The fix round after decision 154: unknown is never "outside the daemon" ------------

/// A parent that is not in the listing leaves the walk to the daemon unknown, and unknown is
/// never "outside": a candidate tied by the held session, one admitted by our marker, and one
/// a later moment's scan finds by its marker are each listed `unverifiable` with why, and
/// sent nothing. The held child alone is exempt.
#[test]
fn a_parent_missing_from_the_listing_leaves_it_unknown_never_outside_the_daemon() {
    let t = world();
    // 701 is not in the listing (another account's, or gone between two reads).
    t.add(702, 701, 702, HARNESS, 72, None);
    t.add(703, 701, 703, 703, 73, Some(&[(MARKER, M)]));
    let mut set = Set::read(&t, look()).unwrap();
    t.add(704, 701, 704, 704, 74, Some(&[(MARKER, M)]));
    for sig in [libc::SIGTERM, libc::SIGKILL] {
        set.rescan(&t);
        set.signal(&t, sig);
    }
    let o = set.outcome(&t);
    for pid in [702, 703, 704] {
        assert!(t.sends_to(pid).is_empty(), "{pid}: {:?}", t.sends());
        let p = o.unverifiable.iter().find(|p| p.pid == pid).unwrap_or_else(|| panic!("{pid} is not listed unverifiable: {o:?}"));
        assert!(p.why.as_deref().is_some_and(|w| w.contains("701")), "{pid}: {:?}", p.why);
    }
    assert_eq!(t.sends_to(HARNESS), [libc::SIGTERM], "the held child alone is exempt");
}

/// A parent row that started after its child is not that child's parent: the chain changed
/// between two reads of the listing, and the answer is unknown.
#[test]
fn a_parent_that_started_after_its_child_leaves_it_unknown() {
    let t = world();
    t.add(710, 1, 710, 710, 90, None);
    t.add(711, 710, 711, HARNESS, 80, None);
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(711).is_empty(), "{:?}", t.sends());
    assert!(pids(&set.outcome(&t).unverifiable).contains(&711));
}

/// The daemon is found by its identity whatever its pid: as pid 1 (a container's init) a
/// direct child of it with our marker stays out of the set. A pid 1 that is not this daemon
/// is the root, and a direct child of it is admitted by its marker as before.
#[test]
fn the_daemon_is_found_by_its_identity_even_as_pid_1() {
    let t = Scripted::new(BOOT);
    let init = Identity { pid: 1, start: 5, boot: BOOT.into() };
    t.add(1, 0, 1, 1, 5, None);
    t.add(ME, 1, ME, ME, 10, None);
    t.add(HARNESS, ME, HARNESS, HARNESS, 20, None);
    t.add(810, 1, 810, 810, 81, Some(&[(MARKER, M)]));
    let set = Set::read(&t, Look { daemon: Daemon::fixed(Ok(init)), ..look() }).unwrap();
    assert!(set.entries().iter().all(|e| e.id().pid != 810), "a direct child of the daemon as pid 1 is in the set");

    let t = world();
    t.add(811, 1, 811, 811, 82, Some(&[(MARKER, M)]));
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends_to(811), [libc::SIGTERM]);
}

/// A process first seen at a later moment that the held harness ties by its parent or its
/// session is taken by that tie, never asked for its environment, and signalled.
#[test]
fn a_child_born_after_the_snapshot_is_taken_by_its_tie_and_never_asked() {
    let t = world();
    let mut set = Set::read(&t, look()).unwrap();
    t.add(720, HARNESS, 720, 720, 71, None);
    t.add(721, 1, 721, HARNESS, 72, None);
    t.clear_trace();
    set.rescan(&t);
    set.signal(&t, libc::SIGTERM);
    for pid in [720, 721] {
        assert!(!t.trace().contains(&format!("env {pid}")), "{pid}: {:?}", t.trace());
        assert_eq!(t.sends_to(pid), [libc::SIGTERM], "{pid}: {:?}", t.sends());
    }
    let ties = |pid| set.entries().iter().find(|e| e.id().pid == pid).unwrap().ties().to_vec();
    assert!(ties(720).contains(&super::set::Tie::Parent));
    assert!(ties(721).contains(&super::set::Tie::Session));
}

/// A daemon read that takes the close's time starts no hold: what comes after it is
/// unverifiable, and nothing is sent.
#[test]
fn a_slow_daemon_read_starts_no_hold() {
    let t = world();
    let deadline = Instant::now() + Duration::from_millis(300);
    let look = Look { by: Some(deadline), ..look_on(&t) };
    let mut set = Set::read(&t, look).unwrap();
    set.entries.retain(|e| e.id().pid == 201);
    t.clear_trace();
    t.at("daemon", Box::new(move |_, _| std::thread::sleep((deadline + Duration::from_millis(10)).saturating_duration_since(Instant::now()))));
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends().is_empty());
    assert!(!t.trace().contains(&"hold 201".into()), "{:?}", t.trace());
}

/// The daemon's identity read has a share of the close's time: one that does not answer in
/// it is "cannot be read" (only the held child is sent to), and a later read while it still
/// hangs answers at once the same, so the close keeps its time for its sends.
#[test]
fn the_daemon_read_has_a_share_of_the_close_s_time() {
    let t = world();
    let by = Instant::now() + Duration::from_millis(800);
    let gate = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let g = gate.clone();
    let daemon = Daemon::read(move || {
        // Hangs until the test is done with it (2 s at most, so that a red run ends).
        let hung = Instant::now();
        while !g.load(std::sync::atomic::Ordering::SeqCst) && hung.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(daemon_id())
    });
    let began = Instant::now();
    let mut set = Set::read(&t, Look { by: Some(by), daemon, ..look() }).unwrap();
    set.signal(&t, libc::SIGTERM);
    let spent = began.elapsed();
    gate.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(spent < Duration::from_millis(500), "the daemon's read took {spent:?} of the close's 800 ms");
    assert_eq!(t.sends(), [(HARNESS, libc::SIGTERM)]);
    let o = set.outcome(&t);
    assert!(pids(&o.unverifiable).contains(&201), "{o:?}");
    assert!(!o.incomplete.is_empty(), "{o:?}");
}

/// A complete environment that shows a requested name twice with two values shows no value
/// for it: nothing is admitted by it (a real child, its environment made so by `execve`).
#[test]
fn two_values_of_one_name_show_none() {
    let stop = tempfile::tempdir().unwrap();
    let stop_file = stop.path().join("stop");
    let child = Kid(role("role_two_colors").env(ROLE_STOP, &stop_file).spawn().unwrap());
    let pid = child.0.id();
    until("the child's own image", || (System.var(pid, "OTHER") == Var::Value("ok".into())).then_some(()));
    let env = System.env(pid, &["COLOR", "OTHER"]);
    assert!(!matches!(env.var(0), Var::Value(_)), "two values of COLOR read as {env:?}");
    std::fs::write(&stop_file, "").unwrap();
}

/// Execs this binary again as `role_wait` with an environment that names `COLOR` twice.
#[test]
#[ignore = "a role of the process tests"]
fn role_two_colors() {
    use std::ffi::CString;
    let exe = CString::new(std::env::current_exe().unwrap().into_os_string().into_encoded_bytes()).unwrap();
    let stop = CString::new(format!("{ROLE_STOP}={}", std::env::var(ROLE_STOP).unwrap())).unwrap();
    let args: Vec<CString> = ["x", "--exact", "process::tests::role_wait", "--ignored", "--test-threads=1"].iter().map(|a| CString::new(*a).unwrap()).collect();
    let env = [c"COLOR=blue".to_owned(), c"COLOR=green".to_owned(), c"OTHER=ok".to_owned(), stop];
    let mut argv: Vec<*const libc::c_char> = args.iter().map(|a| a.as_ptr()).collect();
    argv.push(std::ptr::null());
    let mut envp: Vec<*const libc::c_char> = env.iter().map(|a| a.as_ptr()).collect();
    envp.push(std::ptr::null());
    // SAFETY: NUL-ended strings and lists this function owns until the call replaces it.
    unsafe { libc::execve(exe.as_ptr(), argv.as_ptr(), envp.as_ptr()) };
    std::process::exit(9);
}

// --- Part 1's last three: the daemon's one reader and its allowance ------------------------------------

/// An answer is taken only if the read ended within its allowance, one point in time taken
/// before the reader started (6.0, A2): a caller descheduled between starting the reader and
/// waiting for it takes no answer that ended late, and does take one that ended in time.
#[test]
fn an_answer_is_taken_only_if_its_read_ended_within_the_allowance() {
    for limit in [400, 100] {
        let slow = Daemon::read(|| {
            std::thread::sleep(Duration::from_millis(135));
            Ok(daemon_id())
        })
        .stalled(|_| std::thread::sleep(Duration::from_millis(185)));
        let asked = Instant::now();
        let answer = slow.now_by(Some(asked + Duration::from_millis(limit)));
        assert!(answer.is_err(), "limit {limit} ms: an answer that ended at 135 ms was taken at {} ms", asked.elapsed().as_millis());
    }
    // The caller resumes 185 ms after asking. Only the read's end at 10 ms counts.
    let ms = Duration::from_millis;
    let asked = Instant::now() - ms(185);
    let mut quick = Daemon::fixed(Ok(daemon_id())).stalled(move |cutoff| {
        assert_eq!(cutoff, asked + ms(100));
        assert!(Instant::now() > cutoff);
    });
    quick.completed_at = Some(asked + ms(10));
    assert_eq!(quick.within_at(asked, Some(asked + ms(400)), None), Some(Ok(daemon_id())), "a read that ended in time");
}

// --- The ancestry walk reads every account's rows -------------------------------------

/// The listing holds every account's rows for the walk to the daemon (6.0, A2), and nothing
/// else of another account's process is read: a candidate whose chain passes another
/// account's process (`login`, `sshd`, `sudo`) has a known answer, outside the daemon or under
/// it; a process of another account is never a candidate, never asked for its environment,
/// never held, never signalled.
#[test]
fn another_accounts_parent_in_the_chain_gives_a_known_answer() {
    let t = world();
    // Outside the daemon: under a login of another account, itself under init (not listed).
    t.foreign(900, 1, 1);
    t.add(901, 900, 901, HARNESS, 91, None);
    t.add(902, 900, 902, 902, 92, Some(&[(MARKER, M)]));
    // Under it: the daemon ran `sudo`, which runs a process of this account.
    t.foreign(910, DAEMON, 6);
    t.add(911, 910, 911, HARNESS, 93, None);
    t.add(912, 910, 912, 912, 94, Some(&[(MARKER, M)]));
    // Another account's process in the held session: never a candidate.
    t.foreign(920, 1, 7);
    t.edit(920, |p| p.row.session = HARNESS);
    // The harness ran `sudo`, which runs a process of this account in a session of its own:
    // the parent chain follows it through the row of `sudo` (6.1 step 3).
    t.foreign(930, HARNESS, 25);
    t.add(931, 930, 931, 931, 96, None);
    let mut set = Set::read(&t, look()).unwrap();
    t.add(903, 900, 903, 903, 95, Some(&[(MARKER, M)]));
    for sig in [libc::SIGTERM, libc::SIGKILL] {
        set.rescan(&t);
        set.signal(&t, sig);
    }
    let o = set.outcome(&t);
    for pid in [901, 902, 903, 931] {
        assert_eq!(t.sends_to(pid), [libc::SIGTERM], "{pid} stands outside the daemon: {o:?}");
    }
    let ties = |pid| set.entries().iter().find(|e| e.id().pid == pid).unwrap().ties().to_vec();
    assert_eq!(ties(931), [super::set::Tie::Parent]);
    assert!(!t.trace().contains(&"env 931".to_owned()), "a process the tree ties is never asked");
    for pid in [911, 912, 920, 900, 910, 930] {
        assert!(t.sends_to(pid).is_empty(), "{pid}: {:?}", t.sends());
        assert!(![&o.ended, &o.alive, &o.unverifiable].iter().any(|l| pids(l).contains(&pid)), "{pid} is in the outcome: {o:?}");
    }
    for pid in [900, 910, 920, 930] {
        let read: Vec<_> = t.trace().into_iter().filter(|c| c == &format!("env {pid}") || c == &format!("hold {pid}")).collect();
        assert!(read.is_empty(), "{pid}, another account's: {read:?}");
    }
    assert!(o.incomplete.is_empty(), "{o:?}");
}

/// Where the system shows no row of another account (a sandbox that refuses the whole table,
/// `hidepid`), the answer stays unknown: listed `unverifiable` with why, sent nothing.
#[test]
fn hidden_rows_of_another_account_leave_the_answer_unknown() {
    let t = world();
    t.foreign(900, 1, 1);
    t.add(901, 900, 901, HARNESS, 91, None);
    t.add(902, 900, 902, 902, 92, Some(&[(MARKER, M)]));
    t.hide_foreign();
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    let o = set.outcome(&t);
    for pid in [901, 902] {
        assert!(t.sends_to(pid).is_empty(), "{pid}: {:?}", t.sends());
        let p = o.unverifiable.iter().find(|p| p.pid == pid).unwrap_or_else(|| panic!("{pid} is not listed unverifiable: {o:?}"));
        assert!(p.why.as_deref().is_some_and(|w| w.contains("900")), "{pid}: {:?}", p.why);
    }
}

/// The walk from this test process over the rows this system shows (6.0, A2): where the chain
/// reaches its root through visible rows, the root named as the daemon is above it (known:
/// under) and an identity of no process of the chain is not (known: outside); where a parent's
/// row is not shown, the answer is unknown, never outside (pid 1 not shown is the root, as
/// the walk has it). No assumption that pid 1 is shown, or of another account.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn walk_over(rows: &[Row], what: &str) {
    let by_pid: std::collections::HashMap<u32, Row> = rows.iter().map(|r| (r.pid, r.clone())).collect();
    let boot = System.boot().unwrap();
    let me = by_pid.get(&std::process::id()).unwrap_or_else(|| panic!("{what}: this process is listed")).clone();
    let mut chain = vec![me.pid];
    let mut x = me.clone();
    let missing = loop {
        if x.parent == 0 {
            break None;
        }
        match by_pid.get(&x.parent) {
            Some(p) => {
                assert!(p.start <= x.start, "{what}: {} started after its child {}", p.pid, x.pid);
                x = p.clone();
                chain.push(x.pid);
            }
            None => break Some(x.parent),
        }
    };
    let nobody = Identity { pid: u32::MAX - 1, start: 1, boot: boot.clone() };
    let outside = super::set::under_daemon(&by_pid, &me, &nobody, &boot, &[]);
    match missing {
        None => {
            let root = Identity { pid: x.pid, start: x.start, boot: boot.clone() };
            assert_eq!(super::set::under_daemon(&by_pid, &me, &root, &boot, &[]), Ok(true), "{what}: the chain {chain:?}");
            assert_eq!(outside, Ok(false), "{what}: the chain {chain:?}");
        }
        Some(1) => assert_eq!(outside, Ok(false), "{what}: pid 1 not shown is the root (the chain {chain:?})"),
        Some(p) => assert!(outside.as_ref().is_err_and(|w| w.contains(&p.to_string())), "{what}: {p} not shown leaves it unknown: {outside:?} (the chain {chain:?})"),
    }
}

/// The listing this system gives, walked as it is.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn the_walk_from_this_process_goes_by_the_rows_shown() {
    walk_over(&System.list(None).unwrap(), "the listing");
}

/// macOS, the whole table allowed: the chain is read to pid 1 whatever accounts its ancestors
/// run as; refused (a sandbox), this account's rows alone are walked, and a parent of another
/// account leaves the answer unknown.
#[cfg(target_os = "macos")]
#[test]
fn the_whole_table_and_this_accounts_alone_are_walked_apart() {
    if let Ok(all) = super::table::records(None) {
        let rows = super::table::listed(None, Ok(all), &|_| panic!("no fallback when the table is read")).unwrap();
        assert!(rows.iter().any(|r| r.pid == 1), "the whole table shows pid 1");
        walk_over(&rows, "the whole table");
    }
    let refused = super::table::listed(None, Err(std::io::Error::from_raw_os_error(libc::EPERM)), &|by| super::table::own(by)).unwrap();
    assert!(refused.iter().all(|r| r.mine), "this account's rows alone");
    walk_over(&refused, "this account's rows alone");
}

/// A row of another account says its pid, parent and start and nothing else (6.0, A2), in the
/// listing and when one row is read again: no group, no session, no state.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_row_of_another_account_is_pid_parent_and_start_alone() {
    let rows = System.list(None).unwrap();
    let foreign: Vec<&Row> = rows.iter().filter(|r| !r.mine).collect();
    for r in &foreign {
        assert_eq!((r.group, r.session, r.exited), (0, 0, false), "{r:?}");
        if let Ok(Some(again)) = System.row(r.pid) {
            if !again.mine && again.start == r.start {
                assert_eq!((again.group, again.session, again.exited), (0, 0, false), "read again: {again:?}");
            }
        }
    }
    if unsafe { libc::geteuid() } != 0 {
        if let Ok(Some(init)) = System.row(1) {
            if !init.mine {
                assert_eq!((init.group, init.session, init.exited), (0, 0, false), "{init:?}");
            }
        }
    }
}

// --- The decisions on the ancestry slice's review ---------------------------------------

/// A process of this account whose only tie would be the harness's tree, below a parent whose
/// row is not shown, is unknown, never absent: listed `unverifiable` with why. One that
/// started before the harness cannot stand under it, and is not listed.
#[test]
fn a_tree_child_below_a_hidden_parent_is_listed_unverifiable() {
    let t = world();
    t.foreign(930, HARNESS, 25);
    t.add(931, 930, 931, 931, 96, None);
    t.foreign(940, 1, 2);
    t.add(941, 940, 941, 941, 15, None);
    t.hide_foreign();
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    let o = set.outcome(&t);
    assert!(t.sends_to(931).is_empty(), "{:?}", t.sends());
    let p = o.unverifiable.iter().find(|p| p.pid == 931).unwrap_or_else(|| panic!("931 is absent: {o:?}"));
    assert!(p.why.as_deref().is_some_and(|w| w.contains("930")), "{:?}", p.why);
    assert!(![&o.ended, &o.alive, &o.unverifiable].iter().any(|l| pids(l).contains(&941)), "a process older than the harness is not under it: {o:?}");
}

/// An entry a later moment's listing shows as another account's (the same pid and start, its
/// account changed) is never held, read or signalled again: the account is the first thing
/// asked of a row.
#[test]
fn an_entry_that_turned_another_accounts_is_never_held_read_or_signalled() {
    let t = world();
    t.add(950, 1, 950, 950, 95, Some(&[(MARKER, M)]));
    let mut set = Set::read(&t, look()).unwrap();
    assert!(set.entries().iter().any(|e| e.id().pid == 950));
    t.edit(950, |p| {
        p.row = Row { mine: false, group: 0, session: 0, ..p.row.clone() };
        p.env = None;
    });
    t.clear_trace();
    set.rescan(&t);
    set.signal(&t, libc::SIGTERM);
    for call in ["hold 950", "env 950", "signal 950", "row 950"] {
        assert!(!t.trace().contains(&call.to_owned()), "{call}: {:?}", t.trace());
    }
    assert!(t.sends_to(950).is_empty());
    let o = set.outcome(&t);
    let p = o.unverifiable.iter().find(|p| p.pid == 950).unwrap_or_else(|| panic!("950: {o:?}"));
    assert!(p.why.as_deref().is_some_and(|w| w.contains("account")), "{:?}", p.why);
}

/// macOS: only a refusal for permission of the whole table's read takes this account's rows
/// alone; any other failure of it is the listing's failure, never an answer. The fallback is a
/// new read: it is not begun past the deadline.
#[cfg(target_os = "macos")]
#[test]
fn only_a_refused_table_falls_back_to_this_accounts_rows() {
    use std::cell::Cell;
    use std::io::Error;
    let called = Cell::new(0);
    let own = |_: Option<Instant>| {
        called.set(called.get() + 1);
        Ok(vec![Row { pid: 7, start: 1, parent: 1, group: 7, session: 7, exited: false, mine: true, name: String::new() }])
    };
    for errno in [libc::EPERM, libc::EACCES] {
        assert_eq!(super::table::listed(None, Err(Error::from_raw_os_error(errno)), &own).unwrap().len(), 1, "refused ({errno})");
    }
    assert_eq!(called.get(), 2);
    for e in [Error::from_raw_os_error(libc::EIO), Error::other("the process table kept growing while it was read")] {
        assert!(super::table::listed(None, Err(e), &own).is_err(), "a failed read is no answer");
    }
    assert_eq!(called.get(), 2, "no fallback for a failure");
    let past = Instant::now();
    assert!(super::table::listed(Some(past), Err(Error::from_raw_os_error(libc::EPERM)), &own).is_err());
    assert_eq!(called.get(), 2, "no fallback begun past the deadline");
}

/// macOS: the whole table's read asked again because the table grew is a new read: none is
/// begun past the deadline. (Its two calls, the size and the rows, are one read.)
#[cfg(target_os = "macos")]
#[test]
fn no_retry_of_the_whole_table_begins_past_the_deadline() {
    let by = Instant::now() + Duration::from_millis(30);
    let mut tries = 0;
    let mut attempt = || {
        tries += 1;
        std::thread::sleep(by.saturating_duration_since(Instant::now()) + Duration::from_millis(1));
        Ok(None)
    };
    assert!(super::table::records_by(Some(by), &mut attempt).is_err());
    assert_eq!(tries, 1, "a retry begun past the deadline");
}

/// One read of a row gives its account, its fields and whether it is gone together: a row of
/// another account that cannot be read is a hole, whatever became of the process after; one of
/// this account that cannot be read fails the listing; a gone one is no row; a read past the
/// deadline is begun for none.
#[test]
fn an_unreadable_row_of_another_account_is_a_hole() {
    use super::table::{Unread, gather};
    let mine = |pid| Row { pid, start: 1, parent: 1, group: pid, session: pid, exited: false, mine: true, name: String::new() };
    let read = |pid: u32| match pid {
        10 => Ok(Some(mine(10))),
        11 => Err(Unread { foreign: true, error: std::io::Error::from_raw_os_error(libc::EACCES) }),
        12 => Ok(None),
        13 => Ok(Some(mine(13))),
        _ => Err(Unread { foreign: false, error: std::io::Error::from_raw_os_error(libc::EIO) }),
    };
    let rows = gather(&[10, 11, 12, 13], None, &read).unwrap();
    assert_eq!(rows.iter().map(|r| r.pid).collect::<Vec<_>>(), [10, 13]);
    assert!(gather(&[10, 14, 13], None, &read).is_err(), "this account's failed read is no answer");
    assert!(gather(&[10], Some(Instant::now()), &read).is_err(), "past the deadline");
}

/// W3 (sidecar.md 14.1.2): the recorded sessions of a marker sweep (6.4). The members are taken
/// when the leader is the same process; when the command does not lead its session and its
/// leader lives; and with a member born after the command's row. With the leader gone at the
/// read, in both histories (the recorded session's own orphans; a number that came round,
/// whose new leader has exited), nothing is sent and the members are `unverifiable`. With the
/// leader gone between TERM and KILL, the member already in the set gets KILL and one that
/// appears after gets nothing: the tie is asked once, at the read (A1). And what is read again
/// on the candidate: a member that called `setsid` after it was taken, and one taken by its
/// marker whose new image shows none, get no send and are each `unverifiable` with which.
#[test]
fn w3_the_recorded_sessions() {
    let rec = |sid, leader| Recorded { sid, leader, boot: BOOT.into() };
    let crash = |sessions| Look { held: None, within: Vec::new(), sessions, ..look() };
    let base = || {
        let t = Scripted::new(BOOT);
        t.add(DAEMON, 1, DAEMON, DAEMON, 5, Some(&[("HOME", "/h")]));
        t
    };
    let taken = |t: &Scripted, sessions| -> Vec<u32> { Set::read(t, crash(sessions)).unwrap().entries.iter().map(|e| e.id().pid).collect() };

    // The leader the same process.
    let t = base();
    t.add(500, 1, 500, 500, 50, None);
    t.add(501, 500, 500, 500, 51, None);
    assert_eq!(taken(&t, vec![rec(500, 50)]), vec![500, 501]);
    // A command that does not lead its session, its leader alive.
    let t = base();
    t.add(590, 1, 590, 590, 59, None);
    t.add(600, 590, 600, 590, 60, None);
    t.add(601, 600, 600, 590, 61, None);
    assert_eq!(taken(&t, vec![rec(590, 59)]), vec![590, 600, 601]);
    // A member born after the command's row.
    let t = base();
    t.add(500, 1, 500, 500, 50, None);
    t.add(509, 500, 500, 500, 99, None);
    assert_eq!(taken(&t, vec![rec(500, 50)]), vec![500, 509]);

    // The leader gone at the read: its own orphans; a number that came round whose new
    // leader has exited.
    for history in ["orphans", "came round"] {
        // Came round: the number 500 led a new session (start 77) whose members are these,
        // and that leader has exited and is gone. The table shows the same either way.
        let born = if history == "came round" { 78 } else { 51 };
        let t = base();
        t.add(501, 1, 500, 500, born, None);
        t.add(502, 1, 500, 500, born + 1, Some(&[("HOME", "/h")]));
        let mut set = Set::read(&t, crash(vec![rec(500, 50)])).unwrap();
        set.signal(&t, libc::SIGTERM);
        set.signal(&t, libc::SIGKILL);
        assert!(t.sends().is_empty(), "{history}: {:?}", t.sends());
        assert_eq!(pids(&set.outcome(&t).unverifiable), vec![501, 502], "{history}");
    }

    // The leader gone between TERM and KILL: the member in the set gets KILL, one that
    // appears after gets nothing.
    let t = base();
    t.add(500, 1, 500, 500, 50, None);
    t.add(501, 500, 500, 500, 51, None);
    t.edit(501, |p| p.dies_at = Some(libc::SIGKILL));
    let mut set = Set::read(&t, crash(vec![rec(500, 50)])).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(!t.alive(500), "the leader went at the TERM");
    t.add(503, 1, 500, 500, 53, None);
    set.signal(&t, libc::SIGKILL);
    assert_eq!(t.sends_to(501), vec![libc::SIGTERM, libc::SIGKILL]);
    assert!(t.sends_to(503).is_empty(), "{:?}", t.sends());
    set.gone(&t);
    assert_eq!(pids(&set.outcome(&t).ended), vec![500, 501]);

    // A leader's pid with another start; another boot: nothing.
    let t = base();
    t.add(500, 1, 500, 500, 50, None);
    t.add(501, 500, 500, 500, 51, None);
    assert!(taken(&t, vec![rec(500, 49)]).is_empty(), "another start");
    assert!(taken(&t, vec![Recorded { sid: 500, leader: 50, boot: "another".into() }]).is_empty(), "another boot");

    // Read again on the candidate: `setsid` after it was taken; a new image without the marker.
    let t = base();
    t.add(500, 1, 500, 500, 50, None);
    t.add(501, 500, 500, 500, 51, None);
    t.add(700, 1, 700, 700, 70, Some(&[(MARKER, M)]));
    let mut set = Set::read(&t, crash(vec![rec(500, 50)])).unwrap();
    assert_eq!(set.entries.iter().map(|e| e.id().pid).collect::<Vec<_>>(), vec![500, 501, 700]);
    t.edit(501, |p| {
        p.row.session = 501;
        p.row.group = 501;
    });
    t.edit(700, |p| p.env = Some([("HOME".to_string(), "/h".to_string())].into()));
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(501).is_empty() && t.sends_to(700).is_empty(), "{:?}", t.sends());
    let o = set.outcome(&t);
    for pid in [501, 700] {
        let p = o.unverifiable.iter().find(|p| p.pid == pid).unwrap_or_else(|| panic!("{pid} unverifiable: {o:?}"));
        assert!(p.why.as_deref().is_some_and(|w| !w.is_empty()), "{pid}: with which: {p:?}");
    }
}

/// A row carries its command's name from the same read: this process's is its
/// executable's file name, as long as the system keeps it (macOS 16 bytes, Linux 15); the
/// name of a Linux record is all between its first `(` and its last `)`, brackets among it.
#[test]
fn a_row_carries_its_commands_name() {
    let me = System.row(std::process::id()).unwrap().unwrap();
    let exe = std::env::current_exe().unwrap();
    let file = exe.file_name().unwrap().to_string_lossy().into_owned();
    assert!(!me.name.is_empty() && file.starts_with(&me.name) && me.name.len() >= file.len().min(15), "{:?} of {file}", me.name);
    let listed = System.list(None).unwrap().into_iter().find(|r| r.pid == std::process::id()).unwrap();
    assert_eq!(listed.name, me.name, "listed as read");
    assert_eq!(super::table::comm(b"12 (a) (b) c) S 1 12 12 0"), "a) (b) c");
    assert_eq!(super::table::comm(b"12 () S 1"), "");
}

// ---- the one read of the whole table (sidecar.md 6.1.1) ----------------------------------

/// [`world`] listed as macOS lists the whole table in one read, with no session in it: the
/// harness's child `250` in a session of its own and that child's child `251`, under the
/// harness by the tree alone, with no marker.
fn whole_world() -> Scripted {
    let t = world();
    t.whole();
    t.add(250, HARNESS, 250, 250, 50, Some(&[("HOME", "/h")]));
    t.add(251, 250, 250, 250, 51, Some(&[("HOME", "/h")]));
    t
}

/// The set read from `t` and given TERM: the sends to `pid`, and whether the set has it.
fn term_of(t: &Scripted, pid: u32) -> (Vec<libc::c_int>, bool) {
    let mut set = Set::read(t, look()).unwrap();
    set.signal(t, libc::SIGTERM);
    (t.sends_to(pid), set.entries().iter().any(|e| e.id().pid == pid))
}

/// The control: on the one read, the child and its child are taken by the tree, each read
/// whole as itself and its links proved, and sent TERM; nothing of theirs is asked for its
/// environment.
#[test]
fn the_whole_table_gives_the_tree_by_its_links_proved() {
    let t = whole_world();
    for pid in [250, 251] {
        let (sends, _) = term_of(&t, pid);
        assert_eq!(sends, [libc::SIGTERM], "{pid}: {:?}", t.trace());
    }
    assert!(!t.trace().iter().any(|c| c == "env 250" || c == "env 251"), "{:?}", t.trace());
}

/// The eight places where what the one read shows is no longer so when it is proved, each
/// changed right after the listing: no signal without proof (6.0, A1, A2).
#[test]
fn what_the_whole_table_shows_is_proved_before_any_signal() {
    // 1. The parent is gone before its link is proved (its child given to init).
    let t = whole_world();
    t.at("list", Box::new(|p, _| {
        p.remove(&250);
        p.get_mut(&251).unwrap().row.parent = 1;
    }));
    assert_eq!(term_of(&t, 251).0, [] as [libc::c_int; 0], "a parent gone before the proof: {:?}", t.trace());

    // 2. The parent's pid is another process's now.
    let t = whole_world();
    t.at("list", Box::new(|p, _| {
        let mut again = p[&250].clone();
        again.row.start = 59;
        again.row.parent = 1;
        p.insert(250, again);
    }));
    assert_eq!(term_of(&t, 251).0, [] as [libc::c_int; 0], "a parent's pid reused: {:?}", t.trace());
    assert_eq!(t.sends_to(250), [] as [libc::c_int; 0], "the new owner of the parent's pid: {:?}", t.trace());

    // 3. The child's pid is another process's now.
    let t = whole_world();
    t.at("list", Box::new(|p, _| {
        let mut again = p[&251].clone();
        again.row.start = 58;
        again.row.parent = 1;
        p.insert(251, again);
    }));
    assert_eq!(term_of(&t, 251).0, [] as [libc::c_int; 0], "a child's pid reused: {:?}", t.trace());

    // 4. The child has another parent when it is read again.
    let t = whole_world();
    t.at("list", Box::new(|p, _| p.get_mut(&251).unwrap().row.parent = 1));
    assert_eq!(term_of(&t, 251).0, [] as [libc::c_int; 0], "a new parent before the proof: {:?}", t.trace());

    // 5. The tree proved, and the parent lost after: the proof stands.
    let t = whole_world();
    let mut set = Set::read(&t, look()).unwrap();
    t.remove(250);
    t.edit(251, |p| p.row.parent = 1);
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends_to(251), [libc::SIGTERM], "a link proved before the parent exited: {:?}", t.trace());

    // 6. A member of the harness's session, another group, changes its session before the
    // send: what it was taken by no longer shows.
    let t = whole_world();
    t.add(260, 1, 260, HARNESS, 60, Some(&[("HOME", "/h")]));
    let mut set = Set::read(&t, look()).unwrap();
    assert!(set.entries().iter().any(|e| e.id().pid == 260), "{:?}", set.entries());
    t.edit(260, |p| p.row.session = 260);
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends_to(260), [] as [libc::c_int; 0], "a session member that changed session: {:?}", t.trace());

    // 7. The daemon's own branch, though it is in the harness's session and has our marker.
    let t = whole_world();
    t.add(270, DAEMON, 270, HARNESS, 70, Some(&[(MARKER, M)]));
    let (sends, state) = term_of(&t, 270);
    assert_eq!((sends, state), (vec![], false), "the daemon's branch: {:?}", t.trace());

    // 8. A process the listing shows under the daemon, read again under the harness: A2 is
    // judged on its row of the listing, never on the later read.
    let t = whole_world();
    t.add(280, DAEMON, 280, HARNESS, 80, Some(&[(MARKER, M)]));
    t.at("list", Box::new(|p, _| p.get_mut(&280).unwrap().row.parent = HARNESS));
    let (sends, state) = term_of(&t, 280);
    assert_eq!((sends, state), (vec![], false), "a member that changed parent later: {:?}", t.trace());
}

/// Each check of the proof on the whole table alone (code review P2-6): one change each, with
/// nothing else that would refuse the candidate, so that each case fails when its one check is
/// removed. None of them is asked for its environment.
#[test]
fn each_check_of_the_whole_tables_proof_holds_alone() {
    // `unread`: its pid names another process, so nothing of it is read again (its marker
    // included); a child whose link alone is not proved is still asked for its own marker.
    let not_taken = |t: &Scripted, pid: u32, what: &str, unread: bool| {
        let mut set = Set::read(t, look()).unwrap();
        set.signal(t, libc::SIGTERM);
        assert!(!set.entries().iter().any(|e| e.id().pid == pid), "{what}: {pid} taken: {:?}", t.trace());
        assert_eq!(t.sends_to(pid), [] as [libc::c_int; 0], "{what}: {:?}", t.trace());
        assert!(!unread || !t.trace().iter().any(|c| *c == format!("env {pid}")), "{what}: {pid} asked for its environment: {:?}", t.trace());
    };
    // Calls on 251's way (whole_world): `row 251` (its row), then its link: `row 250` (the
    // parent read with it) and `row 251` (itself again). 250's own link was proved before:
    // `row 200`, `row 250`.

    // The parent exists: 250 is gone once its own link was proved, its child's row still
    // naming it.
    let t = whole_world();
    t.at("row 250", Box::new(|_, _| {}));
    t.at("row 250", Box::new(|p, _| {
        p.remove(&250);
    }));
    not_taken(&t, 251, "a parent gone between its link and its child's", false);

    // The parent's start: 250's pid is another process's once its own link was proved, its
    // child's row still naming it.
    let t = whole_world();
    t.at("row 250", Box::new(|_, _| {}));
    t.at("row 250", Box::new(|p, _| p.get_mut(&250).unwrap().row.start = 59));
    not_taken(&t, 251, "a parent's pid reused between its link and its child's", false);

    // The row's start: 251, listed outside the harness's tree and session, has its pid taken,
    // before its row is read whole, by a process the daemon started in the harness's session
    // (a tie of its own if its row were taken; and A2 is judged on the listing's row).
    let t = whole_world();
    t.edit(251, |p| p.row.parent = 1);
    t.at("list", Box::new(|p, _| {
        let r = &mut p.get_mut(&251).unwrap().row;
        r.start = 58;
        r.parent = DAEMON;
        r.session = HARNESS;
    }));
    not_taken(&t, 251, "a child's pid reused before its row was read", true);

    // The child's start at its link: 251's pid is another process's once its row was read,
    // under the same parent, and that process shows our marker (a tie of its own if it were
    // asked).
    let t = whole_world();
    t.at("row 251", Box::new(|p, _| {
        let q = p.get_mut(&251).unwrap();
        q.row.start = 58;
        q.env = Some([(MARKER.to_string(), M.to_string())].into());
    }));
    not_taken(&t, 251, "a child's pid reused between its row and its link", true);
}

/// [`whole_world`] with 40 processes of this account after it in the listing (400 to 439),
/// each a session of its own, our marker in each: nothing structural ties them, so a scan
/// reads each row whole for its session and then asks it for its marker.
fn crowded() -> Scripted {
    let t = whole_world();
    for pid in 400..440 {
        t.add(pid, 1, pid, pid, 40, Some(&[(MARKER, M)]));
    }
    t
}

/// The calls of `t` that read `what` (`row` or `env`) of the 40 processes after the world.
fn of_the_crowd(t: &Scripted, what: &str) -> Vec<u32> {
    t.trace().iter().filter_map(|c| c.strip_prefix(&format!("{what} "))?.parse().ok()).filter(|p| (400..440).contains(p)).collect()
}

/// A first look of `t`, by the product's snapshot, cut at the first call `call` at the latest
/// ([`cut_at`]): the set when the table was listed. When the cut fell before the listing (the
/// boot's read was the slow one), none: then nothing was read after the boot, the held leader
/// alone is kept, the cut is said, and the leader's lock is free.
fn snapshot_cut_at(t: &Scripted, call: &str) -> Option<Set> {
    let lk = look();
    let child = lk.held.as_ref().unwrap().child.clone();
    let set = crate::host::tied::snapshot(t, lk, Some(cut_at(t, call)));
    assert!(child.live().is_some(), "the held leader's lock is still had");
    if t.trace().iter().any(|c| c == "list") {
        return Some(set);
    }
    assert_eq!(t.trace(), ["boot"], "something was read after the cut");
    assert_eq!(set.entries().iter().map(|e| e.id().pid).collect::<Vec<_>>(), [HARNESS]);
    assert!(set.incomplete.iter().any(|w| w.contains("this look's time ran out: the processes were not listed")), "{:?}", set.incomplete);
    None
}

/// A first look cut at its listing (its bound passes as the boot is read): nothing is listed,
/// no row is read, the held leader alone is kept, and the cut is said.
#[test]
fn a_scan_cut_at_its_listing_reads_nothing() {
    assert!(snapshot_cut_at(&crowded(), "boot").is_none(), "listed after the cut");
}

/// A scan cut while it reads the rows nothing structural ties (its bound passes as 410, the
/// 11th of them, is read, at the latest). Wherever the cut fell: the rows read of the 40 are a
/// prefix of them, 410 at most; the count not looked at is the rest; none was asked for its
/// marker (each count said); none has an entry; the listing is read once; the tree, which
/// comes first, was taken once any of the 40 was read; the leader's lock is free.
#[test]
fn a_scan_cut_in_its_rows_says_what_it_did_not_read() {
    let t = crowded();
    let Some(set) = snapshot_cut_at(&t, "row 410") else { return };
    let read = of_the_crowd(&t, "row");
    let k = read.len() as u32;
    assert!(k <= 11 && read.iter().copied().eq(400..400 + k), "rows read past the cut: {read:?}");
    assert_eq!(of_the_crowd(&t, "env"), [] as [u32; 0], "asked for a marker after the cut: {:?}", t.trace());
    assert_eq!(t.trace().iter().filter(|c| *c == "list").count(), 1);
    if k > 0 {
        assert!(set.incomplete.iter().any(|w| w.contains(&format!(": {} of the", 40 - k)) && w.contains("were not looked at")), "{:?}", set.incomplete);
        assert!(set.incomplete.iter().any(|w| w.contains(&format!(": {k} processes nothing structural ties were not looked at for a marker"))), "{:?}", set.incomplete);
    }
    let pids: Vec<u32> = set.entries().iter().map(|e| e.id().pid).collect();
    assert!(k == 0 || (pids.contains(&250) && pids.contains(&251)), "the tree not taken first: {pids:?}");
    assert!(!pids.iter().any(|p| (400..440).contains(p)), "an entry made after the cut: {pids:?}");
}

/// A scan cut in its marker search (its bound passes as 410's environment is read, at the
/// latest). Wherever the cut fell: the rows read of the 40 are a prefix of them, and so are
/// those asked for their marker, 410 at most, asked only once every row was read; what was
/// asked has its entry by its marker and nothing else of the 40 has one; the count not asked
/// is the rows read less those asked; the listing is read once. A complete rescan
/// finds every missing marker and keeps the earlier record of the cut.
#[test]
fn a_scan_cut_in_its_marker_search_says_what_it_did_not_ask() {
    let t = crowded();
    let Some(mut set) = snapshot_cut_at(&t, "env 410") else { return };
    let (rows, envs) = (of_the_crowd(&t, "row"), of_the_crowd(&t, "env"));
    let (kr, ke) = (rows.len() as u32, envs.len() as u32);
    assert!(rows.iter().copied().eq(400..400 + kr), "{rows:?}");
    assert!(ke <= 11 && envs.iter().copied().eq(400..400 + ke), "asked past the cut: {envs:?}");
    assert!(ke == 0 || kr == 40, "a marker asked before every row was read: {:?}", t.trace());
    assert_eq!(t.trace().iter().filter(|c| *c == "list").count(), 1);
    if kr > ke {
        assert!(set.incomplete.iter().any(|w| w.contains(&format!(": {} processes nothing structural ties were not looked at for a marker", kr - ke))), "{:?}", set.incomplete);
    }
    let taken: Vec<u32> = set.entries().iter().map(|e| e.id().pid).filter(|p| (400..440).contains(p)).collect();
    assert_eq!(taken, envs);

    let cut = set.incomplete.clone();
    assert!(!cut.is_empty());
    t.clear_trace();
    set.rescan(&t);
    assert!(of_the_crowd(&t, "env").into_iter().eq(400 + ke..440), "{:?}", t.trace());
    assert!(set.entries().iter().map(|e| e.id().pid).filter(|p| (400..440).contains(p)).eq(400..440));
    assert_eq!(set.outcome(&t).incomplete, cut);
}

// ---- the daemon a set named, kept as one value (code review P1-2) -----------------------

/// A close that joins the end of a death (2.8) with its own snapshot cut short (nothing
/// listed) keeps what the death's read named of the daemon: the group member that had TERM
/// gets KILL, and a member of the harness's session that came after is found by the next
/// scan and given both. Control: the joining snapshot not cut.
#[test]
fn a_join_cut_short_keeps_the_daemon_its_end_named() {
    use crate::host::tied::{Moment, look_for};
    for cut in [false, true] {
        let t = world();
        t.edit(201, |p| p.dies_at = Some(libc::SIGKILL));
        t.edit(HARNESS, |p| p.row.exited = true);
        let child = ChildHold::new(HARNESS);
        *child.lock() = super::ChildState::Exited;
        let daemon = Daemon::fixed(Ok(daemon_id()));
        let died = look_for(ME, daemon.clone(), M, Some((child.clone(), Some(20))), Moment::Died);
        let mut set = Set::read(&t, died).unwrap();
        set.signal(&t, libc::SIGTERM);
        assert_eq!(t.sends_to(201), [libc::SIGTERM], "the death's TERM: {:?}", t.trace());
        t.add(281, 1, 281, HARNESS, 81, Some(&[("HOME", "/h")]));
        t.edit(281, |p| p.dies_at = Some(libc::SIGKILL));
        let close = look_for(ME, daemon, M, Some((child.clone(), Some(20))), Moment::Close { leader_lives: false });
        let until = if cut { Some(Instant::now()) } else { None };
        let snap = crate::host::tied::snapshot(&t, close, until);
        set.join(snap);
        for sig in [libc::SIGTERM, libc::SIGKILL] {
            crate::host::ending::give(&mut set, &t, &[sig], Instant::now() + Duration::from_secs(3600), None);
        }
        let out = set.outcome(&t);
        assert_eq!(t.sends_to(201), [libc::SIGTERM, libc::SIGKILL], "cut {cut}: the member that had TERM: {out:?}");
        assert_eq!(t.sends_to(281), [libc::SIGTERM, libc::SIGKILL], "cut {cut}: the member that came after: {out:?}");
    }
}

/// Security P3-2: a set of the held leader alone, its first listing cut, says at its first
/// signal that no listing has named the daemon yet, not that the daemon differs from one a
/// read named (none had).
#[test]
fn a_set_not_listed_yet_says_so_of_the_daemon() {
    let t = world();
    let mut set = crate::host::tied::snapshot(&t, look(), Some(Instant::now()));
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends_to(HARNESS), [libc::SIGTERM], "{:?}", t.trace());
    assert!(!set.incomplete.iter().any(|w| w.contains("not the one the read named")), "{:?}", set.incomplete);
    assert!(set.incomplete.iter().any(|w| w.contains("no listing has named the daemon yet")), "{:?}", set.incomplete);
}

// ---- a moment's sends yield to the next signal (code review P1-3, P2-4; re-check P2-1, P2-2)

/// Members of the held leader's session, each its own group under pid 1, none ending at TERM:
/// `1000` and on.
const MEMBER: u32 = 1000;

/// [`world`] on the whole table, the held leader ignoring TERM, and `n` [`MEMBER`]s.
fn with_members(n: u32) -> Scripted {
    let t = world();
    t.whole();
    t.edit(HARNESS, |p| p.dies_at = Some(libc::SIGKILL));
    for pid in MEMBER..MEMBER + n {
        t.add(pid, 1, pid, HARNESS, 90, Some(&[("HOME", "/h")]));
        t.edit(pid, |p| p.dies_at = Some(libc::SIGKILL));
    }
    t
}

/// A close's snapshot of `t`, its held leader living: the set, and the leader's hold. The set
/// has no deadline of its own (a slow machine does not make a send `unverifiable`).
fn closing(t: &Scripted) -> (Set, ChildHold) {
    use crate::host::tied::{Moment, look_for};
    let child = ChildHold::new(HARNESS);
    let lk = look_for(ME, Daemon::fixed(Ok(daemon_id())), M, Some((child.clone(), Some(20))), Moment::Close { leader_lives: true });
    (crate::host::tied::snapshot(t, lk, None), child)
}

/// The real end of a close (`ending::drive`, TERM due `term_after` from its start, KILL 2 s
/// after the look that gives TERM) on `t`, begun before its snapshot ([`closing`]), its held
/// leader exited once the table has it gone: the outcome. The end's own deadline stays. `wait`
/// as the loop's.
fn close_on(t: &Scripted, term_after: Duration, wait: impl FnMut(Duration) -> Instant) -> crate::protocol::CloseOutcome {
    let began = Instant::now();
    let (mut set, child) = closing(t);
    let exited = || {
        let gone = !t.alive(HARNESS);
        if gone {
            *child.lock() = super::ChildState::Exited;
        }
        gone.then(|| "killed".to_string())
    };
    crate::host::ending::drive(t, &mut set, began, term_after, exited, wait).0
}

/// The loop's wait: a sleep, and the time after it.
fn sleep(d: Duration) -> Instant {
    std::thread::sleep(d);
    Instant::now()
}

/// The first call `at` of `t` after the held leader's TERM and after the call `gate` (none: no
/// gate) waits until KILL is due: it waits for that fact, 2 s after the leader's TERM was
/// sent (the look that gave TERM came before it), wherever the call falls.
fn kill_due_at(t: &Scripted, at: &str, gate: Option<&str>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    let term: Arc<Mutex<Option<Instant>>> = Arc::default();
    let seen = Arc::clone(&term);
    t.at(&format!("child {HARNESS}"), Box::new(move |_, _| *seen.lock().unwrap() = Some(Instant::now())));
    let open = Arc::new(AtomicBool::new(gate.is_none()));
    if let Some(gate) = gate {
        let open = Arc::clone(&open);
        t.at(gate, Box::new(move |_, _| open.store(true, Ordering::SeqCst)));
    }
    // Each call `at` has a hook of its own (the scripted table spends one a call): the first
    // past the TERM and the gate waits, a later one finds KILL due already. Enough for every
    // look before TERM, one each 50 ms for 1 s, to read the row.
    for _ in 0..64 {
        let (term, open) = (Arc::clone(&term), Arc::clone(&open));
        t.at(at, Box::new(move |_, _| {
            if let Some(kill) = term.lock().unwrap().filter(|_| open.load(Ordering::SeqCst)).map(|t| t + crate::host::ending::CLOSE_KILL) {
                std::thread::sleep(kill.saturating_duration_since(Instant::now()));
            }
        }));
    }
}

/// The members `t` sent `sig` before the held leader's KILL, in order.
fn before_the_leaders_kill(t: &Scripted, sig: libc::c_int) -> Vec<u32> {
    let sends = t.sends();
    let kill = sends.iter().position(|s| *s == (HARNESS, libc::SIGKILL)).unwrap_or_else(|| panic!("the held leader had no KILL: {sends:?}"));
    sends[..kill].iter().filter(|(p, s)| *p >= MEMBER && *s == sig).map(|(p, _)| *p).collect()
}

/// Control: one member, the close's own times. Each of the two has TERM and KILL, the leader
/// first, and both are `ended`.
#[test]
fn one_member_at_a_close_has_term_and_kill_after_the_leader() {
    let t = with_members(1);
    let out = close_on(&t, crate::host::ending::CLOSE_TERM, sleep);
    assert_eq!(t.sends_to(HARNESS), [libc::SIGTERM, libc::SIGKILL]);
    assert_eq!(t.sends_to(MEMBER), [libc::SIGTERM, libc::SIGKILL]);
    assert!(pids(&out.ended).contains(&HARNESS) && pids(&out.ended).contains(&MEMBER), "{out:?}");
}

/// A close's TERM to 40 members: once KILL is due (here when the send to the fifth has been
/// made) the TERMs stop before the next process, and the held leader has KILL next (code
/// review P2-4: [`Set::signal_until`]'s yield alone). The members held at the snapshot, and a
/// batch that joins after it (re-check P2-2: given TERM by the TERM's rescan, with the same
/// yield). What had TERM is a prefix of the members, the fifth at most, wherever KILL fell
/// due; none has TERM after the leader's KILL; and the members not reached are `ended` by
/// their KILL in the outcome.
#[test]
fn a_closes_term_stops_where_kill_is_due() {
    for joined in [false, true] {
        let t = with_members(40);
        if joined {
            // Out of the table until the snapshot's listing has been read.
            let mut batch = Vec::new();
            for pid in MEMBER..MEMBER + 40 {
                t.edit(pid, |p| batch.push(p.clone()));
                t.remove(pid);
            }
            t.at("list", Box::new(move |procs, _| procs.extend(batch.drain(..).map(|p| (p.row.pid, p)))));
        }
        kill_due_at(&t, &format!("signal {}", MEMBER + 4), None);
        let out = close_on(&t, crate::host::ending::CLOSE_TERM, sleep);
        let termed = before_the_leaders_kill(&t, libc::SIGTERM);
        assert!(termed.len() <= 5 && termed.iter().copied().eq(MEMBER..MEMBER + termed.len() as u32), "joined {joined}: TERM before the leader's KILL: {termed:?}");
        assert_eq!(t.sends_to(HARNESS), [libc::SIGTERM, libc::SIGKILL]);
        let after: Vec<u32> = t.sends().into_iter().skip_while(|s| *s != (HARNESS, libc::SIGKILL)).filter(|(_, s)| *s == libc::SIGTERM).map(|(p, _)| p).collect();
        assert_eq!(after, [] as [u32; 0], "TERM after the leader's KILL");
        for pid in MEMBER..MEMBER + 40 {
            assert!(pids(&out.ended).contains(&pid), "joined {joined}: {pid} not ended: {out:?}");
        }
    }
}

/// The same for what is read between the moments (code review P2-4: [`Set::gone_until`]'s
/// yield alone): every member had TERM; once KILL is due (here as the fifth member's row is
/// read after its TERM) no further row is read, and the held leader has KILL next. The rows
/// read after the last TERM and before the leader's KILL are a prefix of the members, the
/// fifth at most.
#[test]
fn a_closes_look_between_its_moments_stops_where_kill_is_due() {
    let t = with_members(40);
    // The fifth member's row read after its TERM was sent: by the look.
    kill_due_at(&t, &format!("row {}", MEMBER + 4), Some(&format!("signal {}", MEMBER + 4)));
    close_on(&t, crate::host::ending::CLOSE_TERM, sleep);
    let trace = t.trace();
    let kill = trace.iter().enumerate().filter(|(_, c)| **c == format!("child {HARNESS}")).nth(1).map(|(i, _)| i).expect("the leader's KILL");
    let last_term = trace[..kill].iter().rposition(|c| c.starts_with("signal ")).expect("a member's TERM");
    let read: Vec<u32> = trace[last_term..kill].iter().filter_map(|c| c.strip_prefix("row ")?.parse().ok()).filter(|p| *p >= MEMBER).collect();
    assert!(read.len() <= 5 && read.iter().copied().eq(MEMBER..MEMBER + read.len() as u32), "rows read before the leader's KILL: {read:?}");
    assert_eq!(t.sends_to(HARNESS), [libc::SIGTERM, libc::SIGKILL]);
}

/// A look that comes late, TERM and KILL both due (re-check P2-1): each process has both in
/// turn, the held leader first, as 6.1 orders them, and no member has its TERM before the
/// leader's KILL. The look is the end's own, at its deadline less half a look.
#[test]
fn a_late_look_gives_term_and_kill_in_turn_the_leader_first() {
    use crate::host::ending::{CLOSE_TERM, Ending, TICK};
    let t = with_members(3);
    let (mut set, _child) = closing(&t);
    let mut end = Ending::new(Instant::now(), CLOSE_TERM);
    let sigs = end.moment(end.deadline() - TICK / 2);
    end.act(&mut set, &t, &sigs);
    let (term, kill) = (libc::SIGTERM, libc::SIGKILL);
    let order: Vec<(u32, libc::c_int)> = t.sends().into_iter().filter(|(p, _)| *p == HARNESS || *p >= MEMBER).collect();
    assert_eq!(order, [(HARNESS, term), (HARNESS, kill), (MEMBER, term), (MEMBER, kill), (MEMBER + 1, term), (MEMBER + 1, kill), (MEMBER + 2, term), (MEMBER + 2, kill)]);
}

// ---- a close on a slow table (sidecar.md 6.1.1), on a clock of the test's own -------------

/// The harness's child in a session of its own, that child's child, and the one the harness
/// forks after the snapshot.
const CHILD: u32 = 250;
const GRANDCHILD: u32 = 251;
const LATE: u32 = 260;
/// Processes of this account that nothing ties, below and above ours in the listing.
const UNRELATED: [std::ops::Range<u32>; 2] = [110..190, 400..480];

/// [`world`] on the whole table with the harness, its child and that one's child, each ended by
/// KILL alone, and [`UNRELATED`]. [`LATE`] is forked as the harness's TERM is sent: after the
/// snapshot and before the TERM's listing, whatever the machine's speed.
fn slow_table() -> Scripted {
    let t = world();
    t.whole();
    t.remove(201);
    for pid in UNRELATED.into_iter().flatten() {
        t.add(pid, 1, pid, pid, 40, Some(&[("HOME", "/h")]));
    }
    t.add(CHILD, HARNESS, CHILD, CHILD, 50, Some(&[("HOME", "/h")]));
    t.add(GRANDCHILD, CHILD, CHILD, CHILD, 51, Some(&[("HOME", "/h")]));
    t.add(LATE, HARNESS, LATE, LATE, 60, Some(&[("HOME", "/h")]));
    for pid in [HARNESS, CHILD, GRANDCHILD, LATE] {
        t.edit(pid, |p| p.dies_at = Some(libc::SIGKILL));
    }
    let mut late = None;
    t.edit(LATE, |p| late = Some(p.clone()));
    t.remove(LATE);
    t.at(&format!("child {HARNESS}"), Box::new(move |procs, _| procs.extend(late.take().map(|p| (LATE, p)))));
    t
}

/// The end of a close as its host runs it, a look at a time ([`Ending`] is told the time of each
/// look): the harness, its child and its child's child have a moment's signal before that
/// moment's listing; the one forked late has it as soon as the listing shows it, before any
/// process that nothing ties is read, so however long those take keeps no signal; each has
/// TERM once and KILL once, at their times and no earlier; all four are `ended`.
///
/// The end begins an hour ahead of the machine's clock, so the bounds it sets are never reached
/// by a stall of the machine: only the test moves its time.
#[test]
fn a_slow_table_does_not_keep_the_signals_from_what_the_close_holds() {
    use crate::host::ending::{CLOSE_KILL, CLOSE_TERM, Ending};
    let t = slow_table();
    let (mut set, _child) = closing(&t);
    let start = Instant::now() + Duration::from_secs(3600);
    let mut end = Ending::new(start, CLOSE_TERM);
    let (soon, term, kill) = (Duration::from_millis(1), libc::SIGTERM, libc::SIGKILL);
    for (at, due, left) in [
        (start, vec![], true),
        (start + CLOSE_TERM - soon, vec![], true),
        (start + CLOSE_TERM, vec![term], true),
        (start + CLOSE_TERM + CLOSE_KILL - soon, vec![], true),
        (start + CLOSE_TERM + CLOSE_KILL, vec![kill], false),
    ] {
        let sigs = end.moment(at);
        assert_eq!(sigs, due, "{:?} after the close", at - start);
        assert_eq!(end.act(&mut set, &t, &sigs), !left, "{:?} after the close: all gone", at - start);
        if left {
            assert_eq!(end.finish(at, false, true), None);
        }
    }
    end.leader_exited("killed".into());
    assert!(end.finish(start + CLOSE_TERM + CLOSE_KILL, true, true).is_some());

    let trace = t.trace();
    let lists: Vec<usize> = trace.iter().enumerate().filter(|(_, c)| *c == "list").map(|(i, _)| i).collect();
    assert_eq!(lists.len(), 3, "the snapshot's listing, the TERM's and the KILL's: {trace:?}");
    let sent = |pid: u32| -> Vec<usize> {
        let name = if pid == HARNESS { format!("child {pid}") } else { format!("signal {pid}") };
        trace.iter().enumerate().filter(|(_, c)| **c == name).map(|(i, _)| i).collect()
    };
    let out = set.outcome(&t);
    for pid in [HARNESS, CHILD, GRANDCHILD, LATE] {
        assert_eq!(t.sends_to(pid), [term, kill], "{pid}: {trace:?}");
        assert!(pids(&out.ended).contains(&pid), "{pid}: {out:?}");
        assert!(sent(pid)[1] < lists[2], "{pid}'s KILL after the KILL's listing: {trace:?}");
        assert_eq!(sent(pid)[0] < lists[1], pid != LATE, "{pid}'s TERM and the TERM's listing: {trace:?}");
    }
    let unrelated = |c: &String| c.split_once(' ').and_then(|(_, p)| p.parse().ok()).is_some_and(|p: u32| UNRELATED.iter().any(|r| r.contains(&p)));
    let first = lists[1] + trace[lists[1]..].iter().position(unrelated).expect("the TERM's scan reads what nothing ties");
    assert!(sent(LATE)[0] < first, "the late one's TERM after a process nothing ties: {trace:?}");
}

/// The close's deadline passes while the late one's KILL is sent, before any is seen gone: the
/// end finishes at its deadline and not before, and says of none that it is `ended`, the late
/// one too, though all are: it was not read, so it is `unverifiable`, the time having run out.
/// On a machine so slow that the deadline passed earlier, the same holds of what it had found,
/// and `incomplete` says that it did not look at the rest.
#[test]
fn a_deadline_that_passes_at_the_last_kill_claims_no_end() {
    use crate::host::ending::{CLOSE_ALL, CLOSE_KILL, CLOSE_TERM, Ending};
    use crate::host::tied::{Moment, look_for, snapshot};
    let t = slow_table();
    let by = Instant::now() + FAR;
    let held = Some((ChildHold::new(HARNESS), Some(20)));
    let lk = Look { by: Some(by), ..look_for(ME, Daemon::fixed(Ok(daemon_id())), M, held, Moment::Close { leader_lives: true }) };
    let mut set = snapshot(&t, lk, None);
    let start = Instant::now() + Duration::from_secs(3600);
    let mut end = Ending::new(start, CLOSE_TERM);
    for at in [start + CLOSE_TERM, start + CLOSE_TERM + CLOSE_KILL] {
        let sigs = end.moment(at);
        assert_eq!(sigs.len(), 1);
        if sigs == [libc::SIGKILL] {
            t.at(&format!("signal {LATE}"), Box::new(move |_, _| std::thread::sleep(by.saturating_duration_since(Instant::now()))));
        }
        end.act(&mut set, &t, &sigs);
    }
    std::thread::sleep(by.saturating_duration_since(Instant::now()));
    assert_eq!(end.finish(start + CLOSE_ALL - Duration::from_millis(1), false, true), None, "before its deadline");
    assert!(end.finish(start + CLOSE_ALL, false, true).is_some(), "at its deadline");
    let out = set.outcome(&t);
    assert_eq!((pids(&out.ended), pids(&out.alive)), (vec![], vec![]), "{out:?}");
    assert!(out.unverifiable.iter().all(|p| p.why.is_some()), "{out:?}");
    if t.sends_to(LATE) == [libc::SIGTERM, libc::SIGKILL] {
        assert!(!t.alive(LATE));
        assert!(out.unverifiable.iter().any(|p| p.pid == LATE && p.why.as_deref().is_some_and(|w| w.contains("time ran out"))), "{out:?}");
    } else {
        assert!(pids(&out.unverifiable).contains(&LATE) || !out.incomplete.is_empty(), "{out:?}");
    }
}

/// A failed start's end (TERM due at once) whose snapshot took until half a look before its
/// deadline (re-check P1-1): its first look is at the time after the snapshot, TERM and KILL
/// both due there, and the leader has the two, in turn. The snapshot's boot waits for that
/// fact, wherever the end began.
#[test]
fn a_failed_starts_end_entered_late_gives_term_then_kill() {
    use crate::host::ending::{CLOSE_ALL, TICK};
    let t = with_members(0);
    let late = Instant::now() + CLOSE_ALL - TICK / 2;
    t.at("boot", Box::new(move |_, _| std::thread::sleep(late.saturating_duration_since(Instant::now()))));
    close_on(&t, Duration::ZERO, sleep);
    assert_eq!(t.sends_to(HARNESS), [libc::SIGTERM, libc::SIGKILL]);
}

/// A failed start's end (TERM due at once) whose first TERM takes until KILL is due (re-check
/// P2-2): the loop does not sleep after that work, it gives KILL at once: its wait is computed
/// from the time after the work, not from the look's.
#[test]
fn an_end_whose_work_reached_kills_time_does_not_sleep() {
    let t = with_members(0);
    // The TERM's send, the end's first look: it returns once KILL is due (2 s after that look,
    // which came before it).
    t.at(&format!("child {HARNESS}"), Box::new(|_, _| std::thread::sleep(crate::host::ending::CLOSE_KILL)));
    let mut asked = Vec::new();
    close_on(&t, Duration::ZERO, |d| {
        asked.push(d);
        sleep(d)
    });
    assert_eq!(asked.first(), Some(&Duration::ZERO), "the first wait: {asked:?}");
    assert_eq!(t.sends_to(HARNESS), [libc::SIGTERM, libc::SIGKILL]);
}

// ---- a cut by a look's bound leaves the row unread (security P2-1) -----------------------

/// A look's bound, from when a test sets it: on an ordinary machine the scripted calls before
/// the named one ([`cut_at`]) come nowhere near it, so the cut falls there. On a slower one it
/// may fall before; no test asserts where it fell, only what holds wherever it did (what was
/// read is a prefix of the order, the rest is counted, nothing unread is taken).
const FAR: Duration = Duration::from_secs(2);

/// A look's bound that passes at the first call `call` of `t`, at the latest: that call waits
/// for the fact that it has passed.
fn cut_at(t: &Scripted, call: &str) -> Instant {
    let until = Instant::now() + FAR;
    t.at(call, Box::new(move |_, _| std::thread::sleep(until.saturating_duration_since(Instant::now()))));
    until
}

/// The first look's bound passes while the harness's child 250 is proved (after its own row,
/// before its link, at the latest), 250 a member of the harness's session as well (security
/// P2-1, re-check P2-8: a proof cut is no entry, whatever else would take it): wherever the cut
/// fell, 250 has no entry at that look, and the tree's step counts each process under the
/// harness it did not prove (re-check P2-5: 250 and its child 251 when the cut fell at 250);
/// the next moment reads it again, proves it and gives it TERM. Only the close's deadline makes
/// an entry `unverifiable` for lack of time.
#[test]
fn a_proof_cut_by_a_looks_bound_is_read_again_at_the_next_moment() {
    let t = whole_world();
    t.edit(250, |p| p.row.session = HARNESS);
    let Some(mut set) = snapshot_cut_at(&t, "row 250") else { return };
    assert!(!set.entries().iter().any(|e| e.id().pid == 250), "250 was given an entry at the look that could not prove it: {:?}", set.entries());
    // The tree's step, walked from the harness itself, ran unless the cut fell before the daemon
    // was named; what it proved has its row read and an entry.
    let trace = t.trace();
    let unproved = [HARNESS, 201, 250, 251].iter().filter(|p| !(trace.contains(&format!("row {p}")) && set.entries().iter().any(|e| e.id().pid == **p))).count();
    let walked = !set.incomplete.iter().any(|w| w.contains("the daemon was not named"));
    assert!(!walked || set.incomplete.iter().any(|w| w.contains(&format!("this look's time ran out: {unproved} processes the listing shows under the harness were not read"))), "{unproved} not proved: {:?} {:?}", set.incomplete, t.trace());
    crate::host::ending::give(&mut set, &t, &[libc::SIGTERM], Instant::now() + Duration::from_secs(3600), None);
    assert_eq!(t.sends_to(250), [libc::SIGTERM], "{:?}", set.outcome(&t));
}

/// A process nothing structural ties, whose link to the harness could not be read (its
/// parent's row cannot be), carrying our marker (re-check P2-8): the look's bound passes in the
/// rows, before the marker search (as 410 is read, at the latest), so its marker is not asked.
/// It has no entry then, not one lastingly `unverifiable` for what was not read: the next
/// moment asks its marker and gives it TERM.
#[test]
fn a_marker_not_asked_for_a_looks_bound_is_asked_at_the_next_moment() {
    let t = crowded();
    t.unreadable_row(250);
    t.edit(251, |p| p.env = Some([(MARKER.to_string(), M.to_string())].into()));
    let Some(mut set) = snapshot_cut_at(&t, "row 410") else { return };
    assert!(!set.entries().iter().any(|e| e.id().pid == 251), "251 has an entry for a marker not asked: {:?}", set.entries());
    t.clear_trace();
    crate::host::ending::give(&mut set, &t, &[libc::SIGTERM], Instant::now() + Duration::from_secs(3600), None);
    assert_eq!(t.sends_to(251), [libc::SIGTERM], "{:?} {:?}", set.outcome(&t), t.trace());
}

// ---- a look reads only what it can use (code review P2-9, security P3-1) -----------------

/// The harness died by itself (2.8): the death's look asks its group alone (no session, no
/// recorded command, no marker), so on the whole table it reads the rows of the leader and its
/// group's members and no other: none of the 60 unrelated rows is read, and the member the
/// listing shows at once is given TERM.
#[test]
fn a_deaths_look_reads_no_row_it_cannot_use() {
    use crate::host::tied::{Moment, look_for};
    let t = world();
    t.whole();
    for pid in 400..460 {
        t.add(pid, 1, pid, pid, 40, Some(&[("HOME", "/h")]));
    }
    t.edit(HARNESS, |p| p.row.exited = true);
    let child = ChildHold::new(HARNESS);
    *child.lock() = super::ChildState::Exited;
    let lk = look_for(ME, Daemon::fixed(Ok(daemon_id())), M, Some((child, Some(20))), Moment::Died);
    let mut set = Set::read(&t, lk).unwrap();
    set.signal(&t, libc::SIGTERM);
    let unrelated: Vec<String> = t.trace().into_iter().filter(|c| c.starts_with("row 4") || c.starts_with("env 4")).collect();
    assert!(unrelated.is_empty(), "rows a death's look cannot use were read: {unrelated:?}");
    assert_eq!(t.sends_to(201), [libc::SIGTERM], "{:?}", t.trace());
}

/// Code review P3-3, macOS: a scan's listing makes one attempt at the whole table; where it is
/// refused, this account's rows are read once, the whole table not asked again; any other
/// failure is the listing's.
#[cfg(target_os = "macos")]
#[test]
fn a_scans_listing_asks_the_whole_table_once() {
    use std::cell::Cell;
    use std::io::Error;
    let own_rows = |_: Option<Instant>| Ok(vec![Row { pid: 7, start: 1, parent: 1, group: 7, session: 7, exited: false, mine: true, name: String::new() }]);
    let (whole, own) = (Cell::new(0), Cell::new(0));
    let counted = |_: Option<Instant>| {
        own.set(own.get() + 1);
        own_rows(None)
    };
    for errno in [libc::EPERM, libc::EACCES] {
        let mut refused = |_: Option<Instant>| {
            whole.set(whole.get() + 1);
            Err(Error::from_raw_os_error(errno))
        };
        let got = super::table::listing_by(None, &mut refused, &counted).unwrap();
        assert!(matches!(got, super::table::Listed::Rows(ref r) if r.len() == 1), "refused ({errno}): {got:?}");
    }
    assert_eq!((whole.get(), own.get()), (2, 2), "one attempt at the whole table and one fallback, each time");
    let mut failed = |_: Option<Instant>| Err(Error::from_raw_os_error(libc::EIO));
    assert!(super::table::listing_by(None, &mut failed, &counted).is_err(), "a failed read is no answer");
    assert_eq!(own.get(), 2, "no fallback for a failure");
}

// ---- another account seen on a candidate's own row is final (code review P2-3) -----------

/// On the whole table, 251 (under the harness by the tree, and with our marker) is this
/// account's when its row is first read, another account's when it is read again to prove its
/// link, and this account's again before the send: what that read showed stands, and neither
/// its tree nor its marker takes it (6.0, A2). Control: no change, and it is given TERM.
#[test]
fn a_candidate_seen_as_another_accounts_is_not_sent_to() {
    for change in [false, true] {
        let t = whole_world();
        t.edit(251, |p| p.env = Some([(MARKER.to_string(), M.to_string())].into()));
        if change {
            t.at("row 251", Box::new(|p, _| p.get_mut(&251).unwrap().row.mine = false));
            t.at("row 251", Box::new(|p, _| p.get_mut(&251).unwrap().row.mine = true));
        }
        let (sends, _) = term_of(&t, 251);
        let want: &[libc::c_int] = if change { &[] } else { &[libc::SIGTERM] };
        assert_eq!(sends, want, "change {change}: {:?}", t.trace());
    }
}

// ---- the held leader is one entry, its start read or not (code review P2-1) -------------

/// The held leader's start could not be read at its start: until a listing shows its row its
/// entry is a placeholder. A first listing that failed, then a later one (the next moment's, or
/// a joining close's) that shows its row: that is the same child while it is held, its entry
/// completed from the row, never a second entry; a join's completes it as it returns (re-check
/// P2-7). And the other way (code review P1-1): a first listing read its start, then a joining
/// close's listing failed: its placeholder never replaces the start read. And no listing ever
/// (re-check P1-2): the row its first send reads and proves completes it; before that, the
/// outcome says its start is not known, never 0. Each way TERM and KILL once, and one line of
/// it in the outcome, with the start the row gave. Control: its start known.
#[test]
fn a_held_leader_without_its_start_is_one_entry() {
    for (known, first_listed, joined, listed) in [(true, false, false, true), (false, false, false, true), (false, false, true, true), (false, true, true, true), (false, false, false, false)] {
        let case = format!("known {known}, first listed {first_listed}, joined {joined}, listed later {listed}");
        let t = world();
        t.edit(HARNESS, |p| p.dies_at = Some(libc::SIGKILL));
        t.unlist(!first_listed);
        let mut lk = look();
        lk.held.as_mut().unwrap().start = known.then_some(20);
        let mut set = crate::host::tied::snapshot(&t, lk.clone(), None);
        t.unlist(first_listed);
        if joined {
            // A close that joins: its own read lists the leader's row, or fails.
            set.join(crate::host::tied::snapshot(&t, lk, None));
            let starts: Vec<u64> = set.entries().iter().filter(|e| e.id().pid == HARNESS).map(|e| e.id().start).collect();
            assert_eq!(starts, [20], "{case}: as the join returns");
        }
        if !listed {
            let before = set.interrupted("");
            assert_eq!(before.unverifiable.iter().filter(|p| p.pid == HARNESS).map(|p| p.start.as_str()).collect::<Vec<_>>(), [""], "{case}: {before:?}");
        }
        t.unlist(!listed);
        for sig in [libc::SIGTERM, libc::SIGKILL] {
            crate::host::ending::give(&mut set, &t, &[sig], Instant::now() + Duration::from_secs(3600), None);
        }
        let out = set.outcome(&t);
        assert_eq!(t.sends_to(HARNESS), [libc::SIGTERM, libc::SIGKILL], "{case}: {:?}", t.trace());
        let lines: Vec<&crate::protocol::Process> = out.ended.iter().chain(&out.alive).chain(&out.unverifiable).filter(|p| p.pid == HARNESS).collect();
        assert_eq!(lines.len(), 1, "{case}: {out:?}");
        assert_eq!(lines[0].start, "20", "{case}: {out:?}");
    }
}

// ---- the first look keeps its bound (code review P2-2) -----------------------------------

/// A snapshot whose listing fails builds the held leader's set under the boot it already
/// read: the boot is read once.
#[test]
fn a_failed_listing_reads_the_boot_once() {
    let t = world();
    t.unlist(true);
    let set = crate::host::tied::snapshot(&t, look(), None);
    assert_eq!(set.boot(), BOOT);
    assert_eq!(t.trace(), ["boot", "list"], "the boot read again");
}

/// The daemon's identity read at the first look is bounded by that look's bound too (code
/// review P2-2, re-check P2-6): the cutoff of a read is computed once, at the moment it is
/// asked, the earlier of its share of the close's time (a quarter of what is left) and the
/// look's bound; that value is what is asserted, and it is the one the read waits by (re-check
/// P2-4: seen where the caller has started the reader). A read asked before the look's bound
/// starts its reader, and is cut at that bound: the daemon not named yet, no second reader
/// started while it runs; once it has ended, the next read is a fresh one. And at the snapshot: a set
/// whose read was cut judges no row against a daemon not named, and the next moment names it.
#[test]
fn the_daemons_read_at_the_first_look_ends_with_the_looks_bound() {
    use super::set::{Cutoff, cutoff};
    use std::sync::Mutex;
    use std::sync::mpsc::channel;
    let (t0, ms) = (Instant::now(), Duration::from_millis);
    let close = Some(t0 + ms(8000));
    assert_eq!(cutoff(t0, close, Some(t0 + ms(50))), Cutoff::Look(t0 + ms(50)));
    assert_eq!(cutoff(t0, close, Some(t0 + ms(3000))), Cutoff::Share(t0 + ms(2000)));
    assert_eq!(cutoff(t0, close, None), Cutoff::Share(t0 + ms(2000)));
    assert_eq!(cutoff(t0 + ms(4000), close, None), Cutoff::Share(t0 + ms(5000)));
    assert_eq!(cutoff(t0, None, Some(t0 + ms(50))), Cutoff::Look(t0 + ms(50)));
    assert_eq!(cutoff(t0, None, None), Cutoff::Unbounded);
    assert_eq!(cutoff(t0 + ms(50), close, Some(t0 + ms(50))), Cutoff::Cut);
    assert_eq!(cutoff(t0 + ms(8000), close, Some(t0 + ms(50))), Cutoff::Late);

    // A reader that says it started, and answers once it is let go.
    let (started, has_started) = channel();
    let (release, go) = channel::<()>();
    let go = Mutex::new(go);
    let started = Mutex::new(started);
    let (waits, waited_by) = channel();
    let waits = Mutex::new(waits);
    let daemon = Daemon::read(move || {
        let _ = started.lock().unwrap().send(());
        let _ = go.lock().unwrap().recv();
        Ok(daemon_id())
    })
    .stalled(move |c| waits.lock().unwrap().send(c).unwrap());
    assert_eq!(daemon.within_at(t0, close, Some(t0 + ms(50))), None, "a read cut by the look's bound names nothing yet");
    assert_eq!(waited_by.try_recv(), Ok(t0 + ms(50)), "the cutoff the read waited by");
    has_started.recv().expect("the reader was started");
    assert!(daemon.reading());
    assert_eq!(daemon.now_within(Some(Instant::now() + ms(8000)), Some(Instant::now() + ms(3_600_000))), None, "a second read while the first runs");
    assert!(has_started.try_recv().is_err(), "a second reader was started");

    // At the snapshot, the same reader still hanging.
    let t = world();
    let lk = Look { daemon: daemon.clone(), by: Some(Instant::now() + ms(8000)), ..look() };
    let mut set = crate::host::tied::snapshot(&t, lk, Some(Instant::now() + ms(50)));
    assert!(!set.entries().iter().any(|e| e.id().pid == 201), "201 judged against a daemon not named: {:?}", set.entries());
    drop(release);
    while daemon.reading() {
        std::thread::yield_now();
    }
    assert_eq!(daemon.now_by(Some(Instant::now() + ms(8000))), Ok(daemon_id()), "a fresh read once the first has ended");
    crate::host::ending::give(&mut set, &t, &[libc::SIGTERM], Instant::now() + Duration::from_secs(3600), None);
    assert_eq!(t.sends_to(201), [libc::SIGTERM], "{:?} {:?}", set.incomplete, t.trace());
}
