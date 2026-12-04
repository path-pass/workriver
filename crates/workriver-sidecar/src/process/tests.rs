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
use super::table::{FileId, Holds, Identity, Row, System, Table, Var};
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
/// variable; cannot be read (a withheld or refused environment, and one started with none);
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

    let bare = Kid(role("role_wait").env_clear().spawn().unwrap());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(System.var(bare.0.id(), "WORKRIVER_AGENT"), Var::Unreadable, "an environment with nothing in it");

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
        second: Some(("FAKE_SESSION".into(), "s1".into())),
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
    assert_eq!(send(&t, &look(), BOOT, &Entry::taken(Identity { pid: ME, start: 10, boot: BOOT.into() }), libc::SIGTERM, &mut None), Sent::Unverifiable("it is the process that acts".into()));
    assert!(t.sends_to(ME).is_empty());
}

/// The daemon's identity among the candidates, by each tie: by its parent, its session, our
/// marker, the second marker; and a process under it. None is in the set or gets a send.
#[test]
fn the_daemon_is_in_no_set_by_any_tie() {
    for tie in ["parent", "session", "marker", "second"] {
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
            "second" => vec![("FAKE_SESSION", "s1")],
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
        assert_eq!(send(&t, &look(), BOOT, &Entry::taken(daemon_id()), libc::SIGTERM, &mut None), Sent::Unverifiable("it is the daemon".into()));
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
    assert!(o.ended.iter().find(|p| p.pid == 202).unwrap().marker.is_empty(), "tied without a marker: listed with none");
    assert_eq!(o.ended.iter().find(|p| p.pid == HARNESS).unwrap().marker, format!("WORKRIVER_AGENT={M}"));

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
        assert!(matches!(send(&t, &look(), BOOT, &Entry::taken(old), libc::SIGTERM, &mut None), Sent::Unverifiable(_)), "{boot:?}");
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
/// process at the read; with the leader gone they are shown and never signalled; a leader's
/// pid with another start, another boot: nothing.
#[test]
fn a_recorded_session_is_taken_only_with_its_leader() {
    let rec = |sid, leader, boot: &str| Recorded { sid, leader, boot: boot.into() };
    let crash = |sessions| Look { held: None, within: Vec::new(), second: None, sessions, ..look() };
    let t = Scripted::new(BOOT);
    t.add(DAEMON, 1, DAEMON, DAEMON, 5, Some(&[("HOME", "/h")]));
    t.add(500, 1, 500, 500, 50, None);
    t.add(501, 500, 500, 500, 51, None);
    t.add(502, 1, 502, 500, 52, Some(&[("WORKRIVER_AGENT", "a9/1/abc")]));
    let set = Set::read(&t, crash(vec![rec(500, 50, BOOT)])).unwrap();
    let taken: Vec<u32> = set.entries.iter().map(|e| e.id().pid).collect();
    assert_eq!(taken, vec![500, 501], "the leader and its member; not one of another start");
    for (r, what) in [(rec(500, 49, BOOT), "another start"), (rec(500, 50, "other"), "another boot")] {
        assert!(Set::read(&t, crash(vec![r])).unwrap().entries.is_empty(), "{what}");
    }
    t.remove(500);
    let mut set = Set::read(&t, crash(vec![rec(500, 50, BOOT)])).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends().is_empty());
    assert_eq!(pids(&set.outcome(&t).unverifiable), vec![501]);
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

/// The order of one send to a process two links under the harness (A1, A2, A3): the daemon
/// read again; the hold (Linux: the pid descriptor, before anything is read); each process
/// from the candidate up to the harness with its one environment read between two reads of
/// its row, and each link a read of the child, of the parent, and of the child again; and
/// last, adjacent to the signal, the candidate's identity. Moving or dropping any step
/// changes this trace.
#[test]
fn the_one_send_is_one_order() {
    let t = world();
    t.add(202, 201, HARNESS, HARNESS, 22, Some(&[("WORKRIVER_AGENT", M)]));
    let mut set = Set::read(&t, look_on(&t)).unwrap();
    set.entries.retain(|e| e.id().pid == 202);
    t.clear_trace();
    set.signal(&t, libc::SIGTERM);
    // 202 read, its environment, its parent 201 read, 202 again (the environment and the link
    // bound to 202's identity); 201's environment and 201 again (above it the harness); then
    // 202 last, and the signal.
    let want = ["daemon", "hold 202", "row 202", "env 202", "row 201", "row 202", "env 201", "row 201", "row 202", "signal 202"];
    assert_eq!(t.trace(), want, "{:?}", t.trace());
    assert_eq!(t.sends_to(202), vec![libc::SIGTERM]);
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

/// The candidate becomes another process while its ancestors are read: its identity is
/// read last, after the walk, and nothing is sent.
#[test]
fn the_identity_is_read_after_the_walk() {
    let t = world();
    t.add(202, 201, HARNESS, HARNESS, 22, Some(&[("WORKRIVER_AGENT", M)]));
    let mut set = Set::read(&t, look()).unwrap();
    set.entries.retain(|e| e.id().pid == 202);
    t.at("env 201", Box::new(|procs, _| procs.get_mut(&202).unwrap().row.start = 99));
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

/// A walk that cannot be finished (too many links, or a row that cannot be read) is no
/// permission: no send, `unverifiable`, and why. (The review's probe asked that the member be
/// in no set; it is listed `unverifiable` instead, which A1 asks of what cannot be read.)
#[test]
fn an_unfinished_walk_is_no_permission() {
    let t = Scripted::new(BOOT);
    t.add(DAEMON, 1, DAEMON, DAEMON, 5, Some(&[("HOME", "/h")]));
    t.add(ME, DAEMON, ME, ME, 10, Some(&[("WORKRIVER_AGENT", M)]));
    t.add(HARNESS, ME, HARNESS, HARNESS, 20, None);
    t.add(600, HARNESS, HARNESS, HARNESS, 3, Some(&[("WORKRIVER_AGENT", "a9/1/abc")]));
    for pid in 601..=665 {
        t.add(pid, pid - 1, HARNESS, HARNESS, pid as u64, None);
    }
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(665).is_empty(), "a walk cut short admitted a member under another start");
    let o = set.outcome(&t);
    assert!(o.unverifiable.iter().any(|p| p.pid == 665 && p.why.as_deref().is_some_and(|w| w.contains("ancestors"))), "{o:?}");

    let t = world();
    t.add(202, 201, HARNESS, HARNESS, 22, None);
    let mut set = Set::read(&t, look()).unwrap();
    t.unreadable_row(201);
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(202).is_empty(), "{:?}", t.sends());
    assert!(pids(&set.outcome(&t).unverifiable).contains(&202));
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

/// Evidence that a process is another's beats every tie, the held one included: a held
/// harness that shows another start's marker is in no set; one that is the daemon, too.
#[test]
fn evidence_against_beats_the_held_tie() {
    let t = world();
    t.edit(HARNESS, |p| p.env = Some([("WORKRIVER_AGENT".to_string(), "a9/1/abc".to_string())].into()));
    let mut set = Set::read(&t, look()).unwrap();
    assert!(set.entries.iter().all(|e| e.id().pid != HARNESS), "{:?}", set.entries);
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(HARNESS).is_empty());

    // Taken into the set, it shows another start's marker before the send: nothing is sent.
    let t = world();
    let mut set = Set::read(&t, look()).unwrap();
    t.edit(HARNESS, |p| p.env = Some([("WORKRIVER_AGENT".to_string(), "a9/1/abc".to_string())].into()));
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(HARNESS).is_empty(), "{:?}", t.sends());
    assert!(pids(&set.outcome(&t).unverifiable).contains(&HARNESS));
}

/// Both markers come from one read of the environment. A process taken by the second
/// marker whose environment, between two reads of it, went from neither marker to both (an
/// exec) has no image in which a send was allowed: nothing is sent.
#[test]
fn both_markers_come_from_one_image() {
    let t = world();
    t.add(210, 1, 210, 210, 30, Some(&[("FAKE_SESSION", "s1")]));
    let mut set = Set::read(&t, look()).unwrap();
    assert!(set.entries.iter().any(|e| e.id().pid == 210), "taken by the second marker");
    t.edit(210, |p| p.env = Some([("HOME".to_string(), "/h".to_string())].into()));
    t.at(
        "env 210",
        Box::new(|procs, _| {
            procs.get_mut(&210).unwrap().env = Some([("WORKRIVER_AGENT".to_string(), "a9/1/abc".to_string()), ("FAKE_SESSION".to_string(), "s1".to_string())].into());
        }),
    );
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(210).is_empty(), "{:?}", t.sends());
}

/// A Linux `stat` whose name holds spaces, brackets and bytes that are not UTF-8 is read
/// (the fields after its last closing bracket); one cut short is no answer.
#[test]
fn a_stat_line_is_read_whatever_the_name_holds() {
    let mut line = b"4242 (a) b (\\xff".to_vec();
    line.extend_from_slice(&[0xff, 0xfe, b')', b')']);
    line.extend_from_slice(b" S 7 8 9 0 -1 4194560 0 0 0 0 1 2 0 0 20 0 1 0 12345 0 0");
    let s = super::table::stat(&line).expect("read");
    assert_eq!(s, super::table::Stat { ticks: 12345, parent: 7, group: 8, session: 9, exited: false, ending: false, kernel: false, env: (0, 0) });
    let zombie = b"5 (x) Z 1 5 5 0 -1 0 0 0 0 0 0 0 0 0 20 0 1 0 99 0 0";
    assert!(super::table::stat(zombie).unwrap().exited);
    assert_eq!(super::table::stat(b"5 (x) S 1 5"), None, "cut short");
    assert_eq!(super::table::stat(b"5 x S 1 5 5"), None, "no name");
}

/// A recorded command's leader that has exited and is not reaped yet is gone as a
/// leader: its members are shown `unverifiable`, never signalled, as with a leader no longer
/// there; a leader's pid with another start is still neither.
#[test]
fn an_exited_recorded_leader_does_not_hide_its_members() {
    let crash = |sessions| Look { held: None, within: Vec::new(), second: None, sessions, ..look() };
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
    crate::host::tied::look_for(ME, Daemon::fixed(Ok(daemon_id())), M, Some((child.clone(), Some(20))), moment, None)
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

/// A reaped leader bounds no walk: a marked process under the process that has the old
/// leader's number now is walked through it, and that process's marker, another start's,
/// drops it.
#[test]
fn a_reaped_leader_bounds_no_walk() {
    use crate::host::tied::Moment;
    let t = world();
    t.remove(201);
    t.remove(HARNESS);
    t.add(HARNESS, 1, HARNESS, HARNESS, 99, Some(&[("WORKRIVER_AGENT", "a9/1/fff")]));
    t.add(402, HARNESS, HARNESS, HARNESS, 98, Some(&[("WORKRIVER_AGENT", M)]));
    let child = ChildHold::new(HARNESS);
    *child.lock() = super::ChildState::Reaped;
    let mut set = Set::read(&t, close_look(&child, Moment::Close { leader_lives: false })).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(402).is_empty(), "{:?}", t.sends());
    assert!(set.entries().iter().all(|e| e.id().pid != 402), "{:?}", set.entries());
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

/// A read of an environment that failed is no answer: not the system's refusal, which is
/// an answer (an environment withheld), but nothing. The candidate's, or an ancestor's: the
/// walk is unfinished, nothing is sent, and why is said.
#[test]
fn a_failed_environment_read_is_no_answer() {
    for failing in [201, 202] {
        let t = world();
        t.add(202, 201, HARNESS, HARNESS, 22, Some(&[("HOME", "/h")]));
        let mut set = Set::read(&t, look()).unwrap();
        set.entries.retain(|e| e.id().pid == 202);
        t.failing_env(failing);
        set.signal(&t, libc::SIGTERM);
        assert!(t.sends_to(202).is_empty(), "{failing}: {:?}", t.sends());
        let o = set.outcome(&t);
        assert!(o.unverifiable.iter().any(|p| p.pid == 202 && p.why.as_deref().is_some_and(|w| w.contains("cannot be read"))), "{failing}: {o:?}");
    }
    // A process nothing structural ties, whose environment cannot be read at the scan: it may
    // carry the marker, and the outcome says it was not looked at.
    let t = world();
    t.add(500, 1, 500, 500, 50, Some(&[("WORKRIVER_AGENT", M)]));
    t.failing_env(500);
    let set = Set::read(&t, look()).unwrap();
    assert!(set.incomplete.iter().any(|w| w.contains("process 500")), "{:?}", set.incomplete);
}

/// The reader's errors, by the system's own errno: only the documented refusal is a refusal,
/// only "no such process" may be gone, anything else is a failed read.
#[test]
fn only_the_systems_refusal_is_a_refusal() {
    use super::table::{Refusal, refusal};
    let t = || "e".to_string();
    #[cfg(target_os = "linux")]
    {
        // Not a refusal by itself: an ending process gives it too (environ_look decides).
        assert_eq!(refusal(Some(libc::EACCES), t()), Refusal::Unavailable(t()));
        assert_eq!(refusal(Some(libc::EPERM), t()), Refusal::Unavailable(t()));
        assert_eq!(refusal(Some(libc::ENOENT), t()), Refusal::NotThere(t()));
        assert_eq!(refusal(Some(libc::ESRCH), t()), Refusal::NotThere(t()));
        assert_eq!(refusal(Some(libc::EINVAL), t()), Refusal::Failed(t()));
    }
    // macOS: no errno is a refusal (the withheld environment is a record's shape, not an
    // error); EINVAL and EIO are also given while an exec or an exit makes the process
    // unavailable, so they are "not now", read again, never a refusal.
    #[cfg(target_os = "macos")]
    {
        assert_eq!(refusal(Some(libc::EINVAL), t()), Refusal::Unavailable(t()));
        assert_eq!(refusal(Some(libc::EIO), t()), Refusal::Unavailable(t()));
        assert_eq!(refusal(Some(libc::EPERM), t()), Refusal::Failed(t()));
        assert_eq!(refusal(Some(libc::ESRCH), t()), Refusal::NotThere(t()));
        assert_eq!(refusal(Some(libc::EACCES), t()), Refusal::Failed(t()));
    }
    #[cfg(target_os = "linux")]
    assert_eq!(refusal(Some(libc::EIO), t()), Refusal::Failed(t()));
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

/// A process that warranted a walk and whose walk could not be finished is listed
/// `unverifiable`, with why: one the first read saw carry the marker, and one whose parent
/// chain to the harness could not be read to its end. Neither is sent anything.
#[test]
fn what_warranted_a_walk_is_listed_when_the_walk_fails() {
    let t = world();
    t.add(600, 1, 600, 600, 60, None);
    t.add(601, 600, 601, 601, 61, Some(&[("WORKRIVER_AGENT", M)]));
    t.add(204, HARNESS, 204, 204, 24, None);
    t.add(205, 204, 205, 205, 25, None);
    t.unreadable_row(600);
    t.unreadable_row(204);
    let mut set = Set::read(&t, look()).unwrap();
    let o = set.outcome(&t);
    for pid in [601, 205] {
        assert!(o.unverifiable.iter().any(|p| p.pid == pid && p.why.is_some()), "{pid}: {o:?}");
    }
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(601).is_empty() && t.sends_to(205).is_empty(), "{:?}", t.sends());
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

/// macOS's "could not be shown now" (EINVAL, EIO for a listed process, as in an exec or an
/// exit) is no answer: read again while the process is the same and time remains; then
/// the answer it gives. Still so: a failed read, and what a structural tie alone took is
/// unverifiable, never signalled.
#[test]
fn an_environment_not_shown_now_is_read_again_and_never_a_refusal() {
    let t = world();
    t.unavailable_env(201, 2);
    let mut set = Set::read(&t, look()).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends_to(201), vec![libc::SIGTERM], "{:?}", set.outcome(&t));

    // It stays so: an ancestor's and the candidate's.
    for ancestor in [false, true] {
        let t = world();
        t.add(202, 201, HARNESS, HARNESS, 22, Some(&[("HOME", "/h")]));
        t.edit(201, |p| p.env = Some([("HOME".to_string(), "/h".to_string())].into()));
        t.unavailable_env(if ancestor { 201 } else { 202 }, usize::MAX);
        let mut set = Set::read(&t, look()).unwrap();
        set.signal(&t, libc::SIGTERM);
        let o = set.outcome(&t);
        assert!(t.sends_to(202).is_empty(), "{:?}", t.sends());
        assert!(o.unverifiable.iter().any(|p| p.pid == 202 && p.why.as_deref().is_some_and(|w| w.contains("stayed"))), "{o:?}");
    }
}

/// The macOS record of `KERN_PROCARGS2`: only a whole record cut right after its arguments
/// (the system's withheld environment) or with no variable is a refusal; values from a whole
/// record; anything short of the whole frame a failed read. The path is padded to the
/// process's pointer size, and only a record that fits no such padding is read every way.
#[test]
fn only_a_whole_record_shows_a_withheld_environment() {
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
    let vars = vec![vec![&b"HOME=/h"[..], &b"WORKRIVER_AGENT=m"[..]]];
    // Measured on macOS 26: /bin/sleep 30 read by another process of its account (five NULs
    // pad its path).
    let withheld = raw(2, b"/bin/sleep\0\0\0\0\0\0/bin/sleep\x0030\0");
    assert_eq!(withheld, record(8, "/bin/sleep", &["/bin/sleep", "30"], b""));
    assert_eq!(procargs(&withheld, room, 8), Err(Refusal::Refused));
    // A whole record of an empty environment (env -i): the rest of the strings, no variable.
    assert_eq!(procargs(&record(8, "./x", &["x"], b"\0\0ptr_munge=\0"), room, 8), Err(Refusal::Refused));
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
    // A record that fits no padding (fewer NULs than the alignment asks): every count of
    // leading empty arguments the NULs may hold is a reading. Here one reading takes the
    // marker for an argument, the other shows it.
    let unaligned = raw(2, b"/bin/sleep\0\0x\0WORKRIVER_AGENT=m\0\0\0ptr_munge=\0");
    let readings = procargs(&unaligned, room, 8).unwrap();
    assert_eq!(readings.len(), 2, "{readings:?}");
    assert!(readings.contains(&vec![&b"WORKRIVER_AGENT=m"[..]]) && readings.contains(&Vec::new()), "{readings:?}");
    // ...and one whose every reading is cut is withheld.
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

/// One read whose readings differ: a value is a tie only under every reading, and evidence
/// against under any; a process a marker of ours takes under some reading only is shown,
/// never signalled; one under the harness that shows another start's marker under any
/// reading is in no set.
#[test]
fn a_record_read_two_ways_ties_only_what_both_show() {
    use super::table::Env;
    let two = Env::Readings(vec![vec![Some("a1/1/abc".into())], vec![None]]);
    assert!(matches!(two.var(0), Var::Failed(_)), "{:?}", two.var(0));
    assert_eq!(two.seen(0), vec!["a1/1/abc".to_string()]);
    let same = Env::Readings(vec![vec![Some("x".into()), None], vec![Some("x".into()), Some("y".into())]]);
    assert_eq!(same.var(0), Var::Value("x".into()));
    let (t, look) = (world(), look());
    // Ours under one reading, nothing under the other; no structural tie.
    t.add(400, 1, 400, 400, 40, None);
    t.readings(400, &[&[(MARKER, M)], &[]]);
    // Under the harness, in its session: another start's marker under one reading.
    t.add(401, HARNESS, HARNESS, HARNESS, 41, None);
    t.readings(401, &[&[(MARKER, M)], &[(MARKER, "a8/1/abc")]]);
    let mut set = Set::read(&t, look).unwrap();
    set.signal(&t, libc::SIGTERM);
    let o = set.outcome(&t);
    assert!(t.sends_to(400).is_empty() && t.sends_to(401).is_empty(), "{:?}", t.sends());
    assert!(o.unverifiable.iter().any(|p| p.pid == 400 && p.marker == format!("{MARKER}={M}")), "{o:?}");
    assert!(!pids(&o.ended).contains(&401) && !pids(&o.alive).contains(&401) && !pids(&o.unverifiable).contains(&401), "{o:?}");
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
/// read again as any process is (its marker, its identity, the walk, a hold of its own),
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

/// Linux's `/proc/<pid>/environ`, by the shapes measured on Linux 7.0 (each with the `stat`
/// read before and after it): only a refusal of a process that is not ending is a refusal;
/// only an empty read whose `stat` shows the environment set and of no length is an empty
/// environment (an exec shows that too for a moment: A4's stated limit); whatever else an
/// exec or an ending process can give is "not now".
#[test]
fn linux_environ_is_an_answer_only_in_its_shape() {
    use super::table::{EnvironLook, Stat, environ_look};
    let live = |env: (u64, u64)| Stat { ticks: 50, parent: 1, group: 2, session: 3, exited: false, ending: false, kernel: false, env };
    let empty: std::io::Result<Vec<u8>> = Ok(Vec::new());
    let err = |e: i32| -> std::io::Result<Vec<u8>> { Err(std::io::Error::from_raw_os_error(e)) };
    let set = live((1000, 1000));
    let ending = Stat { ending: true, ..set.clone() };
    let zombie = Stat { exited: true, ending: true, env: (0, 0), ..set.clone() };
    let kernel = Stat { kernel: true, env: (0, 0), ..set.clone() };
    let other = Stat { ticks: 51, ..set.clone() };
    // (a) its variables.
    assert_eq!(environ_look(&Ok(b"A=1\0".to_vec()), Some(&set), Some(&live((1000, 1004)))), EnvironLook::Values);
    // (b) env -i: empty, the fields set and equal.
    assert_eq!(environ_look(&empty, Some(&set), Some(&set)), EnvironLook::Empty);
    // (d) an exec before its tables (fields 0), and an empty read seen with the new tables.
    assert!(matches!(environ_look(&empty, Some(&set), Some(&live((0, 0)))), EnvironLook::NotNow(_)));
    assert!(matches!(environ_look(&empty, Some(&set), Some(&live((1000, 1400)))), EnvironLook::NotNow(_)));
    // (e) ending, a zombie; and a row that changed or went.
    for after in [&ending, &zombie, &other] {
        assert!(matches!(environ_look(&empty, Some(&set), Some(after)), EnvironLook::NotNow(_)), "{after:?}");
    }
    assert!(matches!(environ_look(&empty, Some(&set), None), EnvironLook::NotNow(_)));
    // (c) not dumpable: refused, the process not ending.
    for e in [libc::EACCES, libc::EPERM] {
        assert_eq!(environ_look(&err(e), Some(&live((0, 0))), Some(&live((0, 0)))), EnvironLook::Refused);
    }
    // (e), (f): the same errno for an ending process, a zombie, a kernel thread, another row.
    for after in [&ending, &zombie, &kernel, &other] {
        assert!(matches!(environ_look(&err(libc::EACCES), Some(&set), Some(after)), EnvironLook::NotNow(_)), "{after:?}");
    }
    assert!(matches!(environ_look(&err(libc::EACCES), Some(&set), None), EnvironLook::NotNow(_)));
    // Gone, and anything else.
    assert!(matches!(environ_look(&err(libc::ENOENT), None, None), EnvironLook::NotThere(_)));
    assert!(matches!(environ_look(&err(libc::ESRCH), None, None), EnvironLook::NotThere(_)));
    assert!(matches!(environ_look(&err(libc::EIO), Some(&set), Some(&set)), EnvironLook::Failed(_)));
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
    until("its leader's exit", || std::fs::read(format!("/proc/{pid}/stat")).ok().and_then(|b| super::table::stat(&b)).filter(|s| s.exited).map(|_| ()));
    let status = std::fs::read(format!("/proc/{pid}/status")).unwrap();
    assert_eq!(super::table::threads(&status), Some(2), "{}", String::from_utf8_lossy(&status));
    let r = System.row(pid).unwrap().expect("it is there");
    assert!(!r.exited, "a leader gone while a thread runs taken for the process's end: {r:?}");
    assert!(System.list(None).unwrap().iter().any(|x| x.pid == pid && !x.exited), "listed as it is");
    std::fs::write(&stop, "").unwrap();
    until("its end", || System.row(pid).unwrap().is_none_or(|r| r.exited).then_some(()));
}

/// The count of threads, and a zombie leader as the process's end only with no other thread.
#[test]
fn a_zombie_leader_ends_the_process_only_alone() {
    use super::table::{Stat, exited, threads};
    assert_eq!(threads(b"Name:\tx\nState:\tZ (zombie)\nThreads:\t2\n"), Some(2));
    assert_eq!(threads(b"Name:\tx\n"), None);
    let z = Stat { ticks: 1, parent: 1, group: 1, session: 1, exited: true, ending: true, kernel: false, env: (0, 0) };
    assert!(exited(&z, Some(1)));
    assert!(!exited(&z, Some(2)));
    assert!(!exited(&Stat { exited: false, ..z.clone() }, None));
}

/// The close's one deadline bounds every read: whatever moment it passes at, no call of the
/// table begins after it: not the listing, a walk's reads or the environment's after their
/// pauses, the parent chain's links, a send's last read or its signal, a later moment's
/// scan, nor the end's last looks.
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
        // In the harness's session, its environment never shown.
        t.add(230, HARNESS, HARNESS, HARNESS, 50, Some(&[(MARKER, M)]));
        t.unavailable_env(230, usize::MAX);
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
        // A call that began after the deadline ended more than its own time after it.
        let late = t.calls_after(by + slow + Duration::from_millis(2));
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

/// The deadline passing in a send's walk, before its last read: neither that read nor the
/// signal is made.
#[test]
fn a_send_whose_walk_ends_late_sends_nothing() {
    let t = world();
    t.add(300, 1, 300, 300, 40, Some(&[(MARKER, M)]));
    let mut look = look();
    look.held = None;
    let by = Instant::now() + Duration::from_millis(300);
    look.by = Some(by);
    // The scan reads its row twice, the send's walk twice: the deadline passes at the walk's
    // last read.
    for k in 0..4 {
        t.at("row 300", Box::new(move |_, _| {
            if k == 3 {
                std::thread::sleep((by + Duration::from_millis(5)).saturating_duration_since(Instant::now()));
            }
        }));
    }
    let mut set = Set::read(&t, look).unwrap();
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(300).is_empty(), "{:?}", t.sends());
    let late = t.calls_after(by);
    assert!(!late.iter().any(|c| c.ends_with(" 300")), "{late:?}");
}

/// The deadline passing in the pause between two reads of an environment not shown now: it
/// is not read again.
#[test]
fn an_environment_is_not_read_again_after_its_pause_ran_late() {
    let t = world();
    t.add(230, HARNESS, HARNESS, HARNESS, 50, Some(&[(MARKER, M)]));
    t.unavailable_env(230, usize::MAX);
    let mut look = look();
    let by = Instant::now() + Duration::from_millis(300);
    look.by = Some(by);
    // Its row is read by the parent chain, by the walk, then between the environment's two
    // reads: that read returns just before the deadline, and the pause after it crosses it.
    for k in 0..3 {
        t.at("row 230", Box::new(move |_, _| {
            if k == 2 {
                std::thread::sleep(by.saturating_duration_since(Instant::now() + Duration::from_millis(2)));
            }
        }));
    }
    let _ = Set::read(&t, look);
    let late = t.calls_after(by);
    assert!(!late.iter().any(|c| c == "env 230"), "{late:?}");
}
