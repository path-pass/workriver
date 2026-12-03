//! The two moments of an end (sidecar.md 2.8, 6.1 steps 5 and 7): TERM at the leader's exit
//! or a moment after the input was closed, KILL a moment after that, all within the forced
//! end. A machine of its own, given the time and whether what it ends is gone, so a test can
//! run it on a clock of its own; the loop performs what it returns, **on the set of
//! processes `tied.rs` took, one process a signal: no group is a target** (6.0, A5).
//!
//! **Its deadlines are absolute** ([`Ending::next_due`]): they are set when the end begins
//! and when it signals, and do not move however much the harness writes meanwhile. The end
//! begins when the close was taken, not when it is first looked at, so the commits before it
//! count. **A look that comes late does what is overdue**: TERM and then KILL are given at the
//! first look at or after their time, KILL no later than the deadline itself, and a KILL given
//! at a look past the deadline gets one look more before the end finishes. With no leader to
//! wait for (none was started, or it was reaped before the close) TERM is due at once.

use std::time::{Duration, Instant};

/// A close's forced end (6.1, decision 87): 5 s in all...
pub const CLOSE_ALL: Duration = Duration::from_secs(5);
/// ...TERM at the leader's exit or 1 s after the input was closed...
pub const CLOSE_TERM: Duration = Duration::from_secs(1);
/// ...KILL 2 s after that.
pub const CLOSE_KILL: Duration = Duration::from_secs(2);
/// How often what is ended is looked at.
pub const TICK: Duration = Duration::from_millis(50);

/// What the loop does for the machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// A moment: the set scanned again for its markers and signalled, one process a signal.
    Signal(libc::c_int),
    /// The end: reap the leader if it exited, and report.
    Finish(Finished),
}

/// How the end was left; what it ended is the set's to say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Finished {
    /// The leader's exit, if it exited: then it is to be reaped.
    pub leader: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Ending {
    since: Instant,
    term_at: Instant,
    kill_at: Option<Instant>,
    termed: bool,
    killed: bool,
    /// Whether there is a leader to wait for.
    held: bool,
    leader: Option<String>,
    /// The next look.
    next_look: Instant,
}

impl Ending {
    /// An end begun at `since` (when the close was taken, or the leader's exit seen); TERM is
    /// due `term_after` later at the latest.
    pub fn new(since: Instant, term_after: Duration) -> Ending {
        Ending { since, term_at: since + term_after, kill_at: None, termed: false, killed: false, held: true, leader: None, next_look: since }
    }

    /// An end with no leader to wait for: none was started, or it was reaped (2.8) before.
    pub fn without_leader(since: Instant) -> Ending {
        Ending { held: false, ..Ending::new(since, Duration::ZERO) }
    }

    /// Whether the leader has exited (or there is none).
    pub fn leader_gone(&self) -> bool {
        !self.held || self.leader.is_some()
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

    /// One look: `gone` says whether everything the set holds is gone, as read now, before
    /// what this look signals.
    pub fn tick(&mut self, now: Instant, gone: bool, stdout_closed: bool) -> Vec<Act> {
        let mut acts = Vec::new();
        let deadline = self.deadline();
        self.next_look = now + TICK;
        if !self.termed && (self.leader_gone() || now >= self.term_at || now >= deadline) {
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
        let done = self.leader_gone() && gone && stdout_closed;
        // Past the deadline the end finishes; a KILL given at this very look first gets the
        // next one, so that what it ended is seen gone.
        if !done && (now < deadline || killed_now) {
            return acts;
        }
        let f = Finished { leader: self.leader.clone() };
        acts.push(Act::Finish(f));
        acts
    }
}
