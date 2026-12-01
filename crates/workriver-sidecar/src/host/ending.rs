//! Ending the harness's group (sidecar.md 2.8, 6.1 step 4): TERM at the leader's exit or a
//! moment after the input was closed, KILL a moment after that, all within the forced end.
//! A machine of its own, with the time and the process table given to it, so a test can run
//! it on a clock of its own; the loop performs what it returns.

use std::io;
use std::time::{Duration, Instant};

/// A close's forced end (6.1, decision 87): 5 s in all...
pub const CLOSE_ALL: Duration = Duration::from_secs(5);
/// ...TERM at the leader's exit or 1 s after the input was closed...
pub const CLOSE_TERM: Duration = Duration::from_secs(1);
/// ...KILL 2 s after that.
pub const CLOSE_KILL: Duration = Duration::from_secs(2);
/// How often the group is looked at while it is ended.
pub const TICK: Duration = Duration::from_millis(50);

/// What the loop does for the machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Signal the harness's group.
    Signal(libc::c_int),
    /// The end: reap the leader if it exited, and report.
    Finish(Finished),
}

/// How the group was left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Finished {
    /// The leader's exit, if it exited: then it is to be reaped.
    pub leader: Option<String>,
    /// Members seen and gone.
    pub ended: Vec<u32>,
    /// Members still there.
    pub alive: Vec<u32>,
    /// The group could not be listed when it was last looked at.
    pub unlisted: bool,
}

#[derive(Clone, Debug)]
pub struct Ending {
    since: Instant,
    term_at: Instant,
    kill_at: Option<Instant>,
    termed: bool,
    killed: bool,
    leader: Option<String>,
    seen: Vec<u32>,
}

impl Ending {
    /// An end begun at `now`; TERM is due `term_after` later at the latest.
    pub fn new(now: Instant, term_after: Duration) -> Ending {
        Ending { since: now, term_at: now + term_after, kill_at: None, termed: false, killed: false, leader: None, seen: Vec::new() }
    }

    /// The leader exited (held unreaped), with how.
    pub fn leader_exited(&mut self, status: String) {
        self.leader = Some(status);
    }

    /// When the loop must call [`Ending::tick`] next, at the latest.
    pub fn next_due(&self, now: Instant) -> Instant {
        now + TICK
    }

    /// One look at the group (`leader`'s), with its members as the system lists them now.
    pub fn tick(&mut self, now: Instant, leader: u32, members: io::Result<Vec<u32>>, stdout_closed: bool) -> Vec<Act> {
        let mut acts = Vec::new();
        if !self.termed && (self.leader.is_some() || now >= self.term_at) {
            self.termed = true;
            self.kill_at = Some(now + CLOSE_KILL);
            acts.push(Act::Signal(libc::SIGTERM));
        }
        if self.termed && !self.killed && self.kill_at.is_some_and(|k| now >= k) {
            self.killed = true;
            acts.push(Act::Signal(libc::SIGKILL));
        }
        let members: Vec<u32> = members.unwrap_or_default().into_iter().filter(|m| !(*m == leader && self.leader.is_some())).collect();
        for m in &members {
            if !self.seen.contains(m) {
                self.seen.push(*m);
            }
        }
        let done = self.leader.is_some() && members.is_empty() && stdout_closed;
        if !done && now < self.since + CLOSE_ALL {
            return acts;
        }
        let mut f = Finished { leader: self.leader.clone(), ..Finished::default() };
        for m in self.seen.iter().filter(|m| **m != leader) {
            if members.contains(m) {
                f.alive.push(*m);
            } else {
                f.ended.push(*m);
            }
        }
        acts.push(Act::Finish(f));
        acts
    }
}
