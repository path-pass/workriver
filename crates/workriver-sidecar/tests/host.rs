//! The loop's own parts, on a clock of their own: the forced end of what a close ended and
//! the harness's input (sidecar.md 6.1).

use std::fs::File;
use std::io::Read as _;
use std::os::fd::{AsRawFd, FromRawFd};
use std::time::{Duration, Instant};

use workriver_sidecar::host::ending::{Act, CLOSE_ALL, CLOSE_TERM, Ending, TICK};
use workriver_sidecar::host::input::Pipe;

fn signals(acts: &[Act]) -> Vec<i32> {
    acts.iter().filter_map(|a| if let Act::Signal(s) = a { Some(*s) } else { None }).collect()
}

fn finished(acts: &[Act]) -> bool {
    acts.iter().any(|a| matches!(a, Act::Finish(_)))
}

#[test]
fn a_late_first_look_kills_before_the_end_finishes() {
    let t0 = Instant::now();
    let mut e = Ending::new(t0, CLOSE_TERM);
    // The loop was busy: its first look comes after the deadline. What is overdue is done.
    let late = t0 + CLOSE_ALL + Duration::from_millis(1);
    let acts = e.tick(late, false, false);
    assert_eq!(signals(&acts), vec![libc::SIGTERM, libc::SIGKILL]);
    assert!(!finished(&acts), "it finished at the look that sent KILL");
    e.leader_exited("ended by signal 9".into());
    let acts = e.tick(late + TICK, true, true);
    assert!(finished(&acts));
}

#[test]
fn a_close_already_past_its_deadline_kills_at_its_first_look() {
    let now = Instant::now();
    let mut e = Ending::new(now.checked_sub(Duration::from_secs(6)).unwrap(), CLOSE_TERM);
    assert!(e.next_due() <= now);
    let acts = e.tick(now, false, false);
    assert_eq!(signals(&acts), vec![libc::SIGTERM, libc::SIGKILL]);
    let acts = e.tick(now + TICK, false, false);
    assert!(finished(&acts));
}

#[test]
fn a_term_late_in_the_end_is_followed_by_kill_by_the_deadline() {
    let t0 = Instant::now();
    let mut e = Ending::new(t0, CLOSE_TERM);
    let acts = e.tick(t0 + Duration::from_millis(4500), false, false);
    assert_eq!(signals(&acts), vec![libc::SIGTERM]);
    assert!(e.next_due() <= t0 + CLOSE_ALL);
    let acts = e.tick(t0 + CLOSE_ALL, false, false);
    assert_eq!(signals(&acts), vec![libc::SIGKILL]);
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
    let mut p = Pipe::new(wr, Box::new(|_| {})).unwrap();
    p.write(vec![b'x'; 300_000]);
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
    p.write(b"after\n".to_vec());
    p.end();
    assert_eq!(rd.read(&mut buf).unwrap(), 0, "nothing after the fence, then the input's end");
}

/// T2, pure (sidecar.md 14.1.2): the same set on a scripted table. A close's two moments send
/// to single processes only, the harness and `child`; `other` (another start's marker, in the
/// harness's group) and the unmarked process under it get nothing.
#[test]
fn t2_the_close_sends_to_single_processes_only() {
    use workriver_sidecar::host::tied::{Moment, look_for};
    use workriver_sidecar::process::Identity;
    use workriver_sidecar::process::scripted::Scripted;
    use workriver_sidecar::process::set::Set;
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
    let look = look_for(sidecar, Ok(Identity { pid: daemon, start: 1, boot: "b".into() }), MARK, Some((harness, Some(1))), Moment::Close { leader_lives: true }, None);
    let mut set = Set::read(&t, look).unwrap();
    for sig in [libc::SIGTERM, libc::SIGKILL] {
        set.rescan(&t);
        set.signal(&t, sig);
    }
    for (pid, _) in t.sends() {
        assert!(pid == harness || pid == child, "a send to {pid}: {:?}", t.sends());
    }
    assert_eq!(t.sends_to(child), vec![libc::SIGTERM, libc::SIGKILL]);
    assert!(t.sends_to(other).is_empty() && t.sends_to(under).is_empty());
    let o = set.outcome(&t);
    assert!(![&o.ended, &o.alive, &o.unverifiable].iter().any(|l| l.iter().any(|p| p.pid == other || p.pid == under)), "{o:?}");
}
