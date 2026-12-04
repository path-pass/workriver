//! Commit 2's calls on real children (sidecar.md 14.1.2, P1), and the send and the set on a
//! scripted table (P2).
//!
//! A child here is this test binary in a role (an ignored test run with `--exact`), so that
//! its environment is readable on macOS (the system withholds its own binaries'), or a system
//! binary where the test needs one withheld. Each is ended by its handle, or, when it is not
//! this process's child (`far`), by a stop file it watches: no test signals a pid it only
//! remembers.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use super::scripted::Scripted;
use super::ChildHold;
use super::set::{Daemon, Held, Look, Recorded, Sent, Set, send};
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
    assert!(System.list().unwrap().iter().any(|x| x == &r), "the list has it as the row does");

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
        within: vec![ME, HARNESS],
        held: Some(Held { child: ChildHold::new(HARNESS), pid: HARNESS, start: Some(20), tree: true, session: true, group: false }),
        markers: vec![M.into()],
        by_marker: true,
        second: Some(("FAKE_SESSION".into(), "s1".into())),
        sessions: Vec::new(),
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
    assert!(set.entries.iter().all(|e| e.id.pid != ME));
    set.signal(&t, libc::SIGTERM);
    assert!(t.sends_to(ME).is_empty());
    assert_eq!(t.sends_to(201), vec![libc::SIGTERM]);
    assert_eq!(t.sends_to(HARNESS), vec![libc::SIGTERM], "the held leader, through its hold");
    assert_eq!(send(&t, &look(), BOOT, &Identity { pid: ME, start: 10, boot: BOOT.into() }, None, &[], libc::SIGTERM, &mut None), Sent::Unverifiable("it is the process that acts".into()));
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
        assert!(set.entries.iter().all(|e| e.id.pid != DAEMON && e.id.pid != 301), "{tie}: {:?}", set.entries);
        set.signal(&t, libc::SIGTERM);
        set.signal(&t, libc::SIGKILL);
        assert!(t.sends_to(DAEMON).is_empty() && t.sends_to(301).is_empty(), "{tie}: {:?}", t.sends());
        let o = set.outcome(&t);
        assert!(!pids(&o.ended).contains(&DAEMON) && !pids(&o.alive).contains(&DAEMON) && !pids(&o.unverifiable).contains(&DAEMON), "{tie}: in no list");
        assert_eq!(send(&t, &look(), BOOT, &daemon_id(), None, &[], libc::SIGTERM, &mut None), Sent::Unverifiable("it is the daemon".into()));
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
/// gone, and a daemon recorded under it does not shield the process that has its numbers
/// now. The boot's read failing: nothing compares, nothing but the held child is signalled.
#[test]
fn another_boot_names_nothing_and_no_boot_compares_nothing() {
    let t = world();
    let old = Identity { pid: 201, start: 21, boot: "another".into() };
    assert_eq!(send(&t, &look(), BOOT, &old, None, &[], libc::SIGTERM, &mut None), Sent::Ended);
    assert!(t.sends().is_empty());
    let mut l = look();
    l.daemon = Daemon::fixed(Ok(Identity { pid: 201, start: 21, boot: "another".into() }));
    let set = Set::read(&t, l).unwrap();
    assert!(set.entries.iter().any(|e| e.id.pid == 201), "a daemon of another boot names nothing here");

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
    let taken: Vec<u32> = set.entries.iter().map(|e| e.id.pid).collect();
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
    assert!(System.list().unwrap().iter().any(|x| x.pid == r.pid));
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
    set.entries.retain(|e| e.id.pid == 202);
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
    set.entries.retain(|e| e.id.pid == 202);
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
    assert!(set.entries.iter().all(|e| e.id.pid != 300), "{:?}", set.entries);
}

/// Evidence that a process is another's beats every tie, the held one included: a held
/// harness that shows another start's marker is in no set; one that is the daemon, too.
#[test]
fn evidence_against_beats_the_held_tie() {
    let t = world();
    t.edit(HARNESS, |p| p.env = Some([("WORKRIVER_AGENT".to_string(), "a9/1/abc".to_string())].into()));
    let mut set = Set::read(&t, look()).unwrap();
    assert!(set.entries.iter().all(|e| e.id.pid != HARNESS), "{:?}", set.entries);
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
    assert!(set.entries.iter().any(|e| e.id.pid == 210), "taken by the second marker");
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
    assert_eq!(s, super::table::Stat { ticks: 12345, parent: 7, group: 8, session: 9, exited: false });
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
