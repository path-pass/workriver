//! Ending the harness's group (sidecar.md 2.8, 6.1 step 4): TERM at the leader's exit or a
//! moment after the input was closed, KILL a moment after that, all within the forced end.
//! A machine of its own, with the time and the process table given to it, so a test can run
//! it on a clock of its own; the loop performs what it returns.
//!
//! **Its deadlines are absolute** ([`Ending::next_due`]): they are set when the end begins
//! and when it signals, and do not move however much the harness writes meanwhile. The end
//! begins when the close was taken, not when its group is first looked at, so the commits
//! before it count. **A look that comes late does what is overdue**: TERM and then KILL are
//! given at the first look at or after their time, KILL no later than the deadline itself,
//! and a KILL given at a look past the deadline gets one look more before the end finishes.
//! A group that cannot be listed is not taken for an empty one: the end goes on to its
//! deadline and then says so ([`Finished::unlisted`]).

use std::io;
use std::time::{Duration, Instant};

use crate::protocol::{CloseOutcome, Process};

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
    /// The group could not be listed when it was last looked at: what is in `alive` was
    /// seen before and is not known to be gone.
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
    /// The next look at the group.
    next_look: Instant,
    /// The last listing; none when it failed.
    last: Option<Vec<u32>>,
}

impl Ending {
    /// An end begun at `since` (when the close was taken, or the leader's exit seen); TERM is
    /// due `term_after` later at the latest.
    pub fn new(since: Instant, term_after: Duration) -> Ending {
        Ending { since, term_at: since + term_after, kill_at: None, termed: false, killed: false, leader: None, seen: Vec::new(), next_look: since, last: Some(Vec::new()) }
    }

    /// The forced end's deadline: [`CLOSE_ALL`] after the end began.
    pub fn deadline(&self) -> Instant {
        self.since + CLOSE_ALL
    }

    /// The leader exited (held unreaped), with how. It is looked at again at once.
    pub fn leader_exited(&mut self, status: String) {
        self.leader = Some(status);
        self.next_look = self.since.min(self.next_look);
    }

    /// When the loop must call [`Ending::tick`] next, at the latest: an absolute time, the
    /// same however often it is asked.
    pub fn next_due(&self) -> Instant {
        let mut due = self.next_look.min(self.since + CLOSE_ALL);
        if !self.termed {
            due = due.min(self.term_at);
        }
        if let Some(k) = self.kill_at.filter(|_| !self.killed) {
            due = due.min(k);
        }
        due
    }

    /// One look at the group (`leader`'s), with its members as the system lists them now.
    pub fn tick(&mut self, now: Instant, leader: u32, members: io::Result<Vec<u32>>, stdout_closed: bool) -> Vec<Act> {
        let mut acts = Vec::new();
        let deadline = self.deadline();
        self.next_look = now + TICK;
        if !self.termed && (self.leader.is_some() || now >= self.term_at || now >= deadline) {
            self.termed = true;
            self.kill_at = Some((now + CLOSE_KILL).min(deadline));
            acts.push(Act::Signal(libc::SIGTERM));
        }
        let mut killed_now = false;
        if self.termed && !self.killed && self.kill_at.is_some_and(|k| now >= k) {
            self.killed = true;
            killed_now = true;
            acts.push(Act::Signal(libc::SIGKILL));
        }
        // A listing that fails is not an empty group: the last one stands, marked unknown.
        self.last = members.ok().map(|m| m.into_iter().filter(|m| !(*m == leader && self.leader.is_some())).collect());
        if let Some(members) = &self.last {
            for m in members {
                if !self.seen.contains(m) {
                    self.seen.push(*m);
                }
            }
        }
        let done = self.leader.is_some() && self.last.as_ref().is_some_and(Vec::is_empty) && stdout_closed;
        // Past the deadline the end finishes; a KILL given at this very look first gets the
        // next one, so that what it ended is seen gone.
        if !done && (now < deadline || killed_now) {
            return acts;
        }
        let mut f = Finished { leader: self.leader.clone(), unlisted: self.last.is_none(), ..Finished::default() };
        for m in self.seen.iter().filter(|m| **m != leader) {
            match &self.last {
                Some(members) if !members.contains(m) => f.ended.push(*m),
                _ => f.alive.push(*m),
            }
        }
        acts.push(Act::Finish(f));
        acts
    }
}

/// What a finished end reports (6.1 step 7): the group's members, and the leader (`leader`,
/// started at `leader_start`), in the outcome's three lists. `start_of` reads a member's start
/// now. The loop and the tests use this one conversion.
pub fn outcome(f: &Finished, leader: u32, leader_start: Option<u64>, marker: &str, start_of: &dyn Fn(u32) -> Option<u64>) -> CloseOutcome {
    let proc_of = |pid: u32, start: Option<u64>| Process { pid, start: start.map(|s| s.to_string()).unwrap_or_default(), marker: marker.to_owned(), why: None };
    // A group that could not be listed at the end: what was seen and not known gone cannot
    // be told, so it is unverifiable, never "ended".
    let (alive, unverifiable) = if f.unlisted { (Vec::new(), f.alive.clone()) } else { (f.alive.clone(), Vec::new()) };
    let mut group = CloseOutcome {
        alive: alive.iter().map(|m| proc_of(*m, start_of(*m))).collect(),
        ended: f.ended.iter().map(|m| proc_of(*m, None)).collect(),
        unverifiable: unverifiable.iter().map(|m| proc_of(*m, start_of(*m))).collect(),
        incomplete: Vec::new(),
    };
    if f.leader.is_some() {
        group.ended.insert(0, proc_of(leader, leader_start));
    } else {
        group.alive.insert(0, proc_of(leader, leader_start));
    }
    group
}
