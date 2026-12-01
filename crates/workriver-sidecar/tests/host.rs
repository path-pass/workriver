//! The loop's own parts, on a clock of their own: the forced end of the harness's group and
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
    let acts = e.tick(late, 100, Ok(vec![100]), false);
    assert_eq!(signals(&acts), vec![libc::SIGTERM, libc::SIGKILL]);
    assert!(!finished(&acts), "it finished at the look that sent KILL");
    e.leader_exited("ended by signal 9".into());
    let acts = e.tick(late + TICK, 100, Ok(vec![]), true);
    assert!(finished(&acts));
}

#[test]
fn a_close_already_past_its_deadline_kills_at_its_first_look() {
    let now = Instant::now();
    let mut e = Ending::new(now.checked_sub(Duration::from_secs(6)).unwrap(), CLOSE_TERM);
    assert!(e.next_due() <= now);
    let acts = e.tick(now, 100, Ok(vec![100, 101]), false);
    assert_eq!(signals(&acts), vec![libc::SIGTERM, libc::SIGKILL]);
    let acts = e.tick(now + TICK, 100, Ok(vec![100, 101]), false);
    assert!(finished(&acts));
}

#[test]
fn a_term_late_in_the_end_is_followed_by_kill_by_the_deadline() {
    let t0 = Instant::now();
    let mut e = Ending::new(t0, CLOSE_TERM);
    let acts = e.tick(t0 + Duration::from_millis(4500), 100, Ok(vec![100]), false);
    assert_eq!(signals(&acts), vec![libc::SIGTERM]);
    assert!(e.next_due() <= t0 + CLOSE_ALL);
    let acts = e.tick(t0 + CLOSE_ALL, 100, Ok(vec![100]), false);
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
