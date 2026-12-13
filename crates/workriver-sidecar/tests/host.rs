//! The loop's own parts, on a clock of their own: the forced end of what a close ended and
//! the harness's input (sidecar.md 6.1).

use std::fs::File;
use std::io::Read as _;
use std::os::fd::{AsRawFd, FromRawFd};
use std::time::{Duration, Instant};

use workriver_sidecar::host::ending::{CLOSE_ALL, CLOSE_KILL, CLOSE_TERM, Ending, FIRST_LOOK, TICK};
use workriver_sidecar::host::input::Pipe;

/// One look as the loop takes it, `gone` being what is read after its signals: the signals,
/// and whether the end finished.
fn look(e: &mut Ending, now: Instant, gone: bool, closed: bool) -> (Vec<i32>, bool) {
    let sigs = e.moment(now);
    let done = e.finish(now, gone, closed).is_some();
    (sigs, done)
}

fn signals(acts: &(Vec<i32>, bool)) -> Vec<i32> {
    acts.0.clone()
}

fn finished(acts: &(Vec<i32>, bool)) -> bool {
    acts.1
}

/// 6.1.1, the bounds a close's scans and sends are given, as absolute times of its end: the
/// first look's 0.5 s (14.5); before TERM a scan looks until a look before the last look;
/// after TERM until a look before KILL is due, and what TERM is given to yields at KILL's
/// time; after KILL, until a look before the last look, nothing to yield to. A late look gives
/// TERM and KILL at once, KILL's time a look before the deadline. A close that joins gets its
/// own moments, within the deadline the join does not move.
#[test]
fn the_scan_bounds_are_the_designs_times() {
    let t0 = Instant::now();
    let last_scan = t0 + CLOSE_ALL - TICK - TICK;
    assert_eq!(FIRST_LOOK, Duration::from_millis(500));
    let mut e = Ending::new(t0, CLOSE_TERM);
    assert_eq!((e.scan_until(), e.next_signal()), (last_scan, Some(t0 + CLOSE_TERM)));
    assert_eq!(e.moment(t0 + CLOSE_TERM), [libc::SIGTERM]);
    let kill = t0 + CLOSE_TERM + CLOSE_KILL;
    assert_eq!((e.scan_until(), e.due_after(libc::SIGTERM), e.next_signal()), (kill - TICK, Some(kill), Some(kill)));
    assert_eq!(e.moment(kill), [libc::SIGKILL]);
    assert_eq!((e.scan_until(), e.due_after(libc::SIGKILL), e.next_signal()), (last_scan, None, None));

    let mut late = Ending::new(t0, CLOSE_TERM);
    assert_eq!(late.moment(t0 + CLOSE_ALL - TICK / 2), [libc::SIGTERM, libc::SIGKILL]);
    assert_eq!(late.due_after(libc::SIGTERM), Some(t0 + CLOSE_ALL - TICK));

    let mut joined = Ending::new(t0, CLOSE_TERM);
    assert_eq!(joined.moment(t0 + CLOSE_TERM), [libc::SIGTERM]);
    joined.join(t0 + Duration::from_secs(2));
    assert_eq!(joined.deadline(), t0 + CLOSE_ALL);
    assert_eq!(joined.next_signal(), Some(t0 + Duration::from_secs(2) + CLOSE_TERM));
    assert_eq!(joined.moment(t0 + Duration::from_secs(3)), [libc::SIGTERM]);
    let kill = t0 + CLOSE_ALL - TICK;
    assert_eq!((joined.scan_until(), joined.due_after(libc::SIGTERM)), (kill - TICK, Some(kill)));
}

/// The loop was busy: its first look comes after the deadline. What is overdue is done, and
/// the end finishes there: the deadline is the sidecar's own and is never passed.
#[test]
fn a_late_first_look_gives_what_is_overdue_and_keeps_the_deadline() {
    let t0 = Instant::now();
    let mut e = Ending::new(t0, CLOSE_TERM);
    let late = t0 + CLOSE_ALL + Duration::from_millis(1);
    let acts = look(&mut e, late, false, false);
    assert_eq!(signals(&acts), vec![libc::SIGTERM, libc::SIGKILL]);
    assert!(finished(&acts), "past the deadline it finishes at once");
}

/// On time, KILL is due a look before the deadline, so that what it ended is seen gone by
/// then.
#[test]
fn kill_is_due_a_look_before_the_deadline() {
    let t0 = Instant::now();
    let mut e = Ending::new(t0, CLOSE_TERM);
    assert_eq!(signals(&look(&mut e, t0 + Duration::from_millis(4000), false, false)), vec![libc::SIGTERM]);
    let kill = t0 + CLOSE_ALL - TICK;
    assert!(signals(&look(&mut e, kill - Duration::from_millis(1), false, false)).is_empty());
    let acts = look(&mut e, kill, false, false);
    assert_eq!(signals(&acts), vec![libc::SIGKILL]);
    assert!(!finished(&acts));
    assert!(finished(&look(&mut e, t0 + CLOSE_ALL, false, false)));
}

#[test]
fn a_close_already_past_its_deadline_kills_at_its_first_look() {
    let now = Instant::now();
    let mut e = Ending::new(now.checked_sub(Duration::from_secs(6)).unwrap(), CLOSE_TERM);
    assert!(e.next_due() <= now);
    let acts = look(&mut e, now, false, false);
    assert_eq!(signals(&acts), vec![libc::SIGTERM, libc::SIGKILL]);
    let acts = look(&mut e, now + TICK, false, false);
    assert!(finished(&acts));
}

#[test]
fn a_term_late_in_the_end_is_followed_by_kill_by_the_deadline() {
    let t0 = Instant::now();
    let mut e = Ending::new(t0, CLOSE_TERM);
    let acts = look(&mut e, t0 + Duration::from_millis(4500), false, false);
    assert_eq!(signals(&acts), vec![libc::SIGTERM]);
    assert!(e.next_due() <= t0 + CLOSE_ALL);
    let acts = look(&mut e, t0 + CLOSE_ALL, false, false);
    assert_eq!(signals(&acts), vec![libc::SIGKILL]);
}

/// The review's probe, on the machine's calls: a close that joins an end whose KILL is
/// past gets moments of its own from when it joined: TERM, then KILL, before it finishes,
/// **and all of it within the first end's deadline**: a join never moves the sidecar's own.
#[test]
fn a_close_that_joins_an_end_gets_its_own_moments() {
    let t0 = Instant::now();
    let mut e = Ending::new(t0, Duration::ZERO);
    e.leader_exited("exited with status 0".into());
    assert_eq!(signals(&look(&mut e, t0, false, false)), vec![libc::SIGTERM]);
    assert_eq!(signals(&look(&mut e, t0 + CLOSE_KILL, false, false)), vec![libc::SIGKILL]);
    let joined = t0 + CLOSE_KILL + Duration::from_millis(50);
    e.join(joined);
    let mut sigs = Vec::new();
    let mut now = joined;
    let done = loop {
        let acts = look(&mut e, now, false, true);
        sigs.extend(signals(&acts));
        if finished(&acts) {
            break now;
        }
        now = e.next_due().max(now + TICK);
    };
    assert_eq!(sigs, vec![libc::SIGTERM, libc::SIGKILL], "the joined close's own moments");
    assert_eq!(done, t0 + CLOSE_ALL, "the first end's deadline, not one from the join");
}

/// The re-review's probe: an end begun at 0 that a close joins at 4 s finishes at 5 s, the
/// deadline it had, whatever is still there.
#[test]
fn a_joined_end_settles_within_the_original_shutdown_deadline() {
    let start = Instant::now();
    let mut end = Ending::new(start, Duration::ZERO);
    end.leader_exited("done".into());
    end.moment(start);
    end.moment(start + Duration::from_secs(2));
    end.join(start + Duration::from_secs(4));
    assert_eq!(end.moment(start + Duration::from_secs(4)), vec![libc::SIGTERM], "the joined close's TERM");
    assert_eq!(end.moment(start + CLOSE_ALL), vec![libc::SIGKILL], "its KILL, overdue, given at the last look");
    assert!(end.finish(start + CLOSE_ALL, false, true).is_some());
    assert_eq!(end.deadline(), start + CLOSE_ALL);
}

/// A sidecar whose own deadline is earlier than the end's: the end finishes by it.
#[test]
fn an_end_finishes_by_the_sidecars_own_deadline() {
    let t0 = Instant::now();
    let by = t0 + Duration::from_secs(3);
    let mut e = Ending::new(t0, CLOSE_TERM).within(by);
    assert_eq!(e.deadline(), by);
    assert!(e.finish(by, false, false).is_some());
}

/// The end decides it is over on what it reads after a look's
/// signals. A rescan at TERM that finds a process which survives TERM keeps the end open.
#[test]
fn the_end_is_decided_after_the_signals() {
    use workriver_sidecar::process::scripted::Scripted;
    use workriver_sidecar::process::set::{Daemon, Look, Set};
    use workriver_sidecar::process::Identity;
    let table = Scripted::new("test");
    let l = Look {
        me: 500,
        daemon: Daemon::fixed(Ok(Identity { pid: 501, start: 1, boot: "test".into() })),
        within: vec![500],
        held: None,
        markers: vec!["ours".into()],
        by_marker: true,
        sessions: vec![],
        by: None,
    };
    let mut set = Set::read(&table, l).unwrap();
    let start = Instant::now();
    let mut end = Ending::without_leader(start);
    table.add(520, 1, 520, 520, 8, Some(&[("WORKRIVER_AGENT", "ours")]));
    table.edit(520, |p| p.dies_at = Some(libc::SIGKILL));
    for sig in end.moment(start) {
        set.rescan(&table);
        set.signal(&table, sig);
    }
    let gone = set.gone(&table);
    assert_eq!(table.sends_to(520), vec![libc::SIGTERM]);
    assert!(end.finish(start, gone, true).is_none(), "finished with a surviving TERM recipient");
}

/// T6's second claim made able to fail: a close while the leader has exited and is held
/// does not ask the parent chain. On a scripted table a process stays listed under the exited
/// leader (a real one is moved to another parent when its parent exits, so T6 on real
/// processes cannot see the tree asked): with the leader exited it is not taken; the control,
/// with the leader alive, takes it by the parent.
#[test]
fn an_exited_leader_ties_by_its_session_not_its_tree() {
    use workriver_sidecar::host::tied::{Moment, look_for};
    use workriver_sidecar::process::scripted::Scripted;
    use workriver_sidecar::process::set::{Daemon, Set, Tie};
    use workriver_sidecar::process::{ChildHold, Identity};
    const MARK: &str = "a1/1/000000000001";
    let t = Scripted::new("b");
    t.add(40, 1, 40, 40, 1, Some(&[("HOME", "/h")]));
    t.add(50, 40, 50, 50, 1, Some(&[("WORKRIVER_AGENT", MARK)]));
    t.add(100, 50, 100, 100, 1, Some(&[("WORKRIVER_AGENT", MARK)]));
    t.add(101, 100, 101, 101, 2, Some(&[("HOME", "/h")]));
    t.add(102, 1, 102, 100, 3, None);
    let taken = |leader_lives: bool| {
        let look = look_for(50, Daemon::fixed(Ok(Identity { pid: 40, start: 1, boot: "b".into() })), MARK, Some((ChildHold::new(100), Some(1))), Moment::Close { leader_lives });
        Set::read(&t, look).unwrap().entries().iter().map(|e| (e.id().pid, e.ties().to_vec())).collect::<Vec<_>>()
    };
    let alive = taken(true);
    assert!(alive.iter().any(|(p, ties)| *p == 101 && ties.contains(&Tie::Parent)), "the control: {alive:?}");
    // The table still lists the leader running (its exit seen by the wait, not yet by this
    // read): what decides is the moment the close was taken at, not the table.
    let exited = taken(false);
    assert!(exited.iter().all(|(p, _)| *p != 101), "the tree asked of an exited leader: {exited:?}");
    assert!(exited.iter().any(|(p, ties)| *p == 102 && ties.contains(&Tie::Session)), "{exited:?}");
}

/// A start that failed, on a scripted table: the harness (held), a member of its session,
/// and the sidecar `50` above it.
fn failed_start() -> (workriver_sidecar::process::scripted::Scripted, workriver_sidecar::process::set::Set) {
    use workriver_sidecar::host::tied::{Moment, look_for};
    use workriver_sidecar::process::scripted::Scripted;
    use workriver_sidecar::process::set::{Daemon, Set};
    use workriver_sidecar::process::{ChildHold, Identity};
    const MARK: &str = "a1/1/000000000001";
    let t = Scripted::new("b");
    t.add(40, 1, 40, 40, 1, Some(&[("HOME", "/h")]));
    t.add(50, 40, 50, 50, 1, Some(&[("WORKRIVER_AGENT", MARK)]));
    t.add(100, 50, 100, 100, 1, Some(&[("WORKRIVER_AGENT", MARK)]));
    t.add(101, 1, 101, 100, 2, None);
    let look = look_for(50, Daemon::fixed(Ok(Identity { pid: 40, start: 1, boot: "b".into() })), MARK, Some((ChildHold::new(100), Some(1))), Moment::Close { leader_lives: true });
    let set = Set::read(&t, look).unwrap();
    (t, set)
}

/// A start that failed is ended as every end is: TERM first, to the harness and to
/// what its launch ties beside it, then KILL only to what is still there.
#[test]
fn a_failed_start_gives_term_first() {
    let (t, mut set) = failed_start();
    t.edit(101, |p| p.dies_at = Some(libc::SIGKILL));
    let t0 = Instant::now();
    let mut now = t0;
    let probe = t.clone();
    let (out, exit) = workriver_sidecar::host::ending::drive(&t, &mut set, t0, || (!probe.alive(100)).then(|| "ended by signal 15".to_string()), |d| {
        now += d.max(Duration::from_millis(1));
        now
    });
    assert_eq!(t.sends_to(100), vec![libc::SIGTERM]);
    assert_eq!(t.sends_to(101), vec![libc::SIGTERM, libc::SIGKILL], "TERM first, KILL after it did not end it");
    assert!(exit.is_some() && out.alive.is_empty(), "{out:?}");
}

/// 6.1.1: at each moment what the set already holds has its signal before the table is
/// listed again for what is new, so a slow listing never comes between a held process and
/// its signal; and each of the two moments lists the table exactly once. The harness and a
/// member of its session, both held from the snapshot, get TERM before the TERM's listing and
/// KILL before the KILL's; a new member of the session that appears at each moment's first
/// signal is found by that moment's listing and given that moment's signal there (102: TERM
/// then KILL; 103: KILL alone).
#[test]
fn at_each_moment_what_is_held_is_signalled_before_the_table_is_listed() {
    use workriver_sidecar::process::Row;
    use workriver_sidecar::process::scripted::Proc;
    let (t, mut set) = failed_start();
    for pid in [100, 101] {
        t.edit(pid, |p| p.dies_at = Some(libc::SIGKILL));
    }
    let member = |pid: u32| Proc { row: Row { pid, start: 3, parent: 1, group: pid, session: 100, exited: false, mine: true, name: String::new() }, env: None, files: Vec::new(), dies_at: Some(libc::SIGKILL) };
    t.at("child 100", Box::new(move |p, _| {
        p.insert(102, member(102));
    }));
    t.at("child 100", Box::new(move |p, _| {
        p.insert(103, member(103));
    }));
    t.clear_trace();
    let t0 = Instant::now();
    let mut now = t0;
    let probe = t.clone();
    workriver_sidecar::host::ending::drive(&t, &mut set, t0, || (!probe.alive(100)).then(|| "ended by signal 9".to_string()), |d| {
        now += d.max(Duration::from_millis(1));
        now
    });
    let trace = t.trace();
    let lists: Vec<usize> = trace.iter().enumerate().filter(|(_, c)| *c == "list").map(|(i, _)| i).collect();
    assert_eq!(lists.len(), 2, "one listing a moment: {trace:?}");
    let sends = |what: &str| trace.iter().enumerate().filter(|(_, c)| *c == what).map(|(i, _)| i).collect::<Vec<_>>();
    let (leader, member) = (sends("child 100"), sends("signal 101"));
    assert_eq!((leader.len(), member.len()), (2, 2), "{trace:?}");
    for (moment, list) in lists.iter().enumerate() {
        assert!(leader[moment] < member[moment] && member[moment] < *list, "moment {moment}: the leader, then the member, then the listing: {trace:?}");
    }
    assert_eq!(t.sends_to(102), [libc::SIGTERM, libc::SIGKILL], "{trace:?}");
    assert_eq!(t.sends_to(103), [libc::SIGKILL], "{trace:?}");
    let (term102, kill103) = (sends("signal 102")[0], sends("signal 103")[0]);
    assert!(lists[0] < term102 && term102 < leader[1], "102's TERM at the TERM's listing: {trace:?}");
    assert!(lists[1] < kill103, "103's KILL at the KILL's listing: {trace:?}");
}

/// A moment whose scan bound has passed lists nothing: what is held has its signal, and the
/// outcome says the later moment's processes were not listed.
#[test]
fn a_moment_past_its_scan_bound_lists_nothing() {
    let (t, mut set) = failed_start();
    t.clear_trace();
    workriver_sidecar::host::ending::give(&mut set, &t, libc::SIGTERM, Instant::now(), None);
    let trace = t.trace();
    assert!(!trace.iter().any(|c| c == "list"), "{trace:?}");
    assert!(trace.iter().any(|c| c == "child 100"), "{trace:?}");
    assert!(set.incomplete.iter().any(|w| w.contains("a later moment's processes were not listed")), "{:?}", set.incomplete);
}

/// What cannot be ended does not hold the failed start past its forced end: it returns
/// by the deadline with what is still there `alive`, and no exit seen (nothing to reap yet).
#[test]
fn a_failed_start_ends_by_its_deadline() {
    let (t, mut set) = failed_start();
    t.refuse(100);
    t.refuse(101);
    let t0 = Instant::now();
    let mut now = t0;
    let (out, exit) = workriver_sidecar::host::ending::drive(&t, &mut set, t0, || None, |d| {
        now += d.max(Duration::from_millis(1));
        now
    });
    assert!(now <= t0 + CLOSE_ALL + TICK, "{:?}", now - t0);
    assert!(exit.is_none());
    let alive: Vec<u32> = out.alive.iter().map(|p| p.pid).collect();
    assert_eq!(alive, vec![100, 101], "{out:?}");
}

fn os_pipe() -> (File, File) {
    let mut fds = [0; 2];
    // SAFETY: pipe fills two descriptors, each then owned by one file.
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    // SAFETY: the descriptors are fresh.
    unsafe { (File::from_raw_fd(fds[0]), File::from_raw_fd(fds[1])) }
}

#[test]
fn closing_the_pipe_stops_every_write_and_keeps_the_input_open_until_its_end() {
    let (mut rd, wr) = os_pipe();
    let (tx, done) = std::sync::mpsc::channel();
    let mut p = Pipe::new(wr, Box::new(|_| {}), Box::new(move |e| tx.send(e).unwrap())).unwrap();
    p.write(vec![b'x'; 300_000], Some("prompt:m1/human".into()));
    // The write fills the pipe and blocks there, the harness reading nothing.
    let until = Instant::now() + Duration::from_secs(5);
    while p.written() == 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(1));
    }
    p.close();
    let written = p.written();
    assert!(written > 0 && written < 300_000, "{written}");
    // The harness reads what was in its pipe and nothing more; its input is still open.
    // SAFETY: sets a flag of a descriptor this test owns.
    unsafe { libc::fcntl(rd.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
    let mut got = 0;
    let mut buf = vec![0; 1 << 16];
    let open = loop {
        match rd.read(&mut buf) {
            Ok(0) => break false,
            Ok(k) => got += k as u64,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break true,
            Err(e) => panic!("{e}"),
        }
    };
    assert!(open, "the input ended at the fence");
    assert_eq!(got, written);
    p.write(b"after\n".to_vec(), None);
    p.end();
    assert_eq!(rd.read(&mut buf).unwrap(), 0, "nothing after the fence, then the input's end");
    // A write cut by the fence was never written whole: nothing says it was.
    assert_eq!(done.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
}

/// `Input::Written` (sidecar.md 14.1.3, "The removal", *Added*): a write that names an entry
/// is reported once it is written whole, in order; one that names none is not.
#[test]
fn a_write_that_names_an_entry_is_reported_when_it_is_written_whole() {
    let (mut rd, wr) = os_pipe();
    let (tx, done) = std::sync::mpsc::channel();
    let mut p = Pipe::new(wr, Box::new(|_| {}), Box::new(move |e| tx.send(e).unwrap())).unwrap();
    p.write(b"one\n".to_vec(), Some("order:s1".into()));
    p.write(b"two\n".to_vec(), None);
    p.write(vec![b'x'; 300_000], Some("order:a1".into()));
    assert_eq!(done.recv_timeout(Duration::from_secs(5)), Ok("order:s1".to_owned()));
    // The large one fills the pipe: not reported until the harness has read it all.
    assert_eq!(done.recv_timeout(Duration::from_millis(200)), Err(std::sync::mpsc::RecvTimeoutError::Timeout));
    let mut buf = vec![0; 1 << 16];
    let mut got = 0;
    while got < 8 + 300_000 {
        got += rd.read(&mut buf).unwrap();
    }
    assert_eq!(done.recv_timeout(Duration::from_secs(5)), Ok("order:a1".to_owned()));
    p.end();
    assert_eq!(done.recv_timeout(Duration::from_secs(5)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
}

/// T2, pure (sidecar.md 14.1.2): the same set on a scripted table. A close's two moments send
/// to single processes only: the harness, `child`, `other` (another start's marker, in the
/// harness's group) and the unmarked process under it, all the agent's by the tree; never the
/// daemon or the sidecar.
#[test]
fn t2_the_close_sends_to_single_processes_only() {
    use workriver_sidecar::host::tied::{Moment, look_for};
    use workriver_sidecar::process::scripted::Scripted;
    use workriver_sidecar::process::set::{Daemon, Set};
    use workriver_sidecar::process::{ChildHold, Identity};
    const MARK: &str = "a1/1/000000000001";
    let (daemon, sidecar, harness, child, other, under) = (40, 50, 100, 101, 102, 103);
    let t = Scripted::new("b");
    t.add(daemon, 1, daemon, daemon, 1, Some(&[("HOME", "/h")]));
    t.add(sidecar, daemon, sidecar, sidecar, 1, Some(&[("WORKRIVER_AGENT", MARK)]));
    t.add(harness, sidecar, harness, harness, 1, Some(&[("WORKRIVER_AGENT", MARK)]));
    t.add(child, harness, harness, harness, 2, Some(&[("WORKRIVER_AGENT", MARK)]));
    t.add(other, harness, harness, harness, 3, Some(&[("WORKRIVER_AGENT", "a1/1/ffffffffffff")]));
    t.add(under, other, harness, harness, 4, Some(&[("FAKE_UNRELATED", "1")]));
    for pid in [child, other, under] {
        t.edit(pid, |p| p.dies_at = None);
    }
    let look = look_for(sidecar, Daemon::fixed(Ok(Identity { pid: daemon, start: 1, boot: "b".into() })), MARK, Some((ChildHold::new(harness), Some(1))), Moment::Close { leader_lives: true });
    let mut set = Set::read(&t, look).unwrap();
    for sig in [libc::SIGTERM, libc::SIGKILL] {
        set.rescan(&t);
        set.signal(&t, sig);
    }
    for (pid, _) in t.sends() {
        assert!([harness, child, other, under].contains(&pid), "a send to {pid}: {:?}", t.sends());
    }
    for pid in [child, other, under] {
        assert_eq!(t.sends_to(pid), vec![libc::SIGTERM, libc::SIGKILL], "{pid}");
    }
    let o = set.outcome(&t);
    assert!([other, under].iter().all(|p| o.alive.iter().any(|x| x.pid == *p)), "{o:?}");
}

/// The look of the re-review's probes: the sidecar 50, the daemon 52, no leader.
fn probe_look() -> workriver_sidecar::process::set::Look {
    use workriver_sidecar::process::Identity;
    use workriver_sidecar::process::set::{Daemon, Look};
    Look {
        me: 50,
        daemon: Daemon::fixed(Ok(Identity { pid: 52, start: 1, boot: "b".into() })),
        within: vec![50],
        held: None,
        markers: vec!["ours".into()],
        by_marker: true,
        sessions: vec![],
        by: None,
    }
}

/// The re-review's probe, as decision 154 answers it: a candidate a complete read shows to
/// carry the marker, whose ancestor cannot be read, is admitted by its own marker; no ancestor
/// is read for it, at the scan or at the send.
#[test]
fn a_marked_candidate_needs_no_read_of_its_ancestors() {
    use workriver_sidecar::process::scripted::Scripted;
    use workriver_sidecar::process::set::Set;
    let t = Scripted::new("b");
    t.add(200, 1, 200, 200, 1, None);
    t.add(201, 200, 201, 201, 2, Some(&[("WORKRIVER_AGENT", "ours")]));
    t.unreadable_row(200);
    let mut s = Set::read(&t, probe_look()).unwrap();
    s.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends_to(201), vec![libc::SIGTERM], "{:?}", s.outcome(&t));
    // 200 is read once, as a candidate of its own; never as 201's ancestor.
    let of_200: Vec<String> = t.trace().into_iter().filter(|c| c.ends_with(" 200")).collect();
    assert_eq!(of_200, ["env 200"], "{:?}", t.trace());
}

/// The re-review's probe: a member a first read could not verify (the daemon's lock cut
/// short) and that a joined close proves is open again: it gets the close's moments.
#[test]
fn join_uses_positive_evidence_that_replaces_a_transient_lookup_error() {
    use workriver_sidecar::host::tied::{Moment, look_for};
    use workriver_sidecar::process::scripted::Scripted;
    use workriver_sidecar::process::set::{Daemon, Set};
    use workriver_sidecar::process::{ChildHold, ChildState};
    let t = Scripted::new("b");
    t.add(100, 50, 100, 100, 1, None);
    t.edit(100, |p| p.row.exited = true);
    t.add(201, 1, 100, 100, 2, Some(&[("WORKRIVER_AGENT", "ours")]));
    let child = ChildHold::new(100);
    *child.lock() = ChildState::Exited;
    let first = look_for(50, Daemon::fixed(Err("temporarily unreadable".into())), "ours", Some((child.clone(), Some(1))), Moment::Died);
    let mut old = Set::read(&t, first).unwrap();
    assert_eq!(old.outcome(&t).unverifiable.len(), 1);
    let later = look_for(50, probe_look().daemon, "ours", Some((child, Some(1))), Moment::Close { leader_lives: false });
    let new = Set::read(&t, later).unwrap();
    assert_eq!(new.outcome(&t).alive.len(), 1);
    old.join(new);
    assert_eq!(old.outcome(&t).alive.len(), 1);
    old.signal(&t, libc::SIGTERM);
    assert_eq!(t.sends_to(201), vec![libc::SIGTERM], "the joined close's moment reaches it");
}

/// The tests' fail points exist only with the `testing` feature: in this crate's
/// sources the variable is read in one place, a function compiled only with that feature, and
/// every use of a fail point goes through it. A product build reads no such variable.
#[test]
fn the_fail_point_is_read_only_with_the_tests_controls() {
    fn sources(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                sources(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push((p.display().to_string(), std::fs::read_to_string(&p).unwrap()));
            }
        }
    }
    let mut all = Vec::new();
    sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
    let read = concat!("env::var(", "FAIL)");
    let named = concat!("\"WORKRIVER_", "SIDECAR_FAIL\"");
    let mut reads = Vec::new();
    for (file, text) in &all {
        let lines: Vec<&str> = text.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            if l.contains(read) {
                reads.push((file.clone(), i));
            }
            if l.contains(named) {
                assert!(l.trim_start().starts_with("pub const FAIL"), "{file}:{}: the variable named outside its constant: {l}", i + 1);
            }
        }
    }
    assert_eq!(reads.len(), 1, "one read of the fail point: {reads:?}");
    let (file, i) = &reads[0];
    let text = &all.iter().find(|(f, _)| f == file).unwrap().1;
    let lines: Vec<&str> = text.lines().collect();
    let head = lines[..*i].iter().rev().find(|l| l.trim_start().starts_with("fn ") || l.contains(" fn ")).expect("in a function");
    let at = lines[..*i].iter().rposition(|l| l == head).unwrap();
    assert!(lines[at.saturating_sub(3)..at].iter().any(|l| l.trim() == "#[cfg(feature = \"testing\")]") || lines[at + 1..*i].iter().any(|l| l.trim() == "#[cfg(feature = \"testing\")]"), "{file}: the read is compiled only with `testing`:\n{}", lines[at..=*i].join("\n"));
}
