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
    /// The look at which the last KILL was given: it gets one look more.
    killed_at: Option<Instant>,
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
        Ending { since, term_at: since + term_after, kill_at: None, termed: false, killed: false, killed_at: None, held: true, leader: None, next_look: since }
    }

    /// An end with no leader to wait for: none was started, or it was reaped (2.8) before.
    pub fn without_leader(since: Instant) -> Ending {
        Ending { held: false, ..Ending::new(since, Duration::ZERO) }
    }

    /// Whether the leader has exited (or there is none).
    pub fn leader_gone(&self) -> bool {
        !self.held || self.leader.is_some()
    }

    /// The forced end's deadline: [`CLOSE_ALL`] after the end began (or after the close that
    /// joined it).
    pub fn deadline(&self) -> Instant {
        self.since + CLOSE_ALL
    }

    /// The leader exited (held unreaped), with how. It is looked at again at once.
    pub fn leader_exited(&mut self, status: String) {
        self.leader = Some(status);
        self.next_look = self.since.min(self.next_look);
    }

    /// A close taken at `since` joins this end (6.1: a close while the end of 2.8 runs adds
    /// to its set). What it added gets moments of its own, from then: TERM when the leader is
    /// gone or [`CLOSE_TERM`] after the close, KILL [`CLOSE_KILL`] after that, all within
    /// [`CLOSE_ALL`] of the close. The set gives each moment's signal to a process
    /// once, so what had it already does not have it again.
    pub fn join(&mut self, since: Instant) {
        let since = since.max(self.since);
        *self = Ending { held: self.held, leader: self.leader.take(), ..Ending::new(since, CLOSE_TERM) };
    }

    /// When the loop must call [`Ending::moment`] next, at the latest: an absolute time, the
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

    /// One look: the signals due at it, in order. The loop gives each (the set scanned again
    /// and signalled), and then asks [`Ending::finish`] with what it reads after them.
    pub fn moment(&mut self, now: Instant) -> Vec<libc::c_int> {
        let mut sigs = Vec::new();
        let deadline = self.deadline();
        self.next_look = now + TICK;
        if !self.termed && (self.leader_gone() || now >= self.term_at || now >= deadline) {
            self.termed = true;
            self.kill_at = Some((now + CLOSE_KILL).min(deadline));
            sigs.push(libc::SIGTERM);
        }
        if self.termed && !self.killed && self.kill_at.is_some_and(|k| now >= k) {
            self.killed = true;
            self.killed_at = Some(now);
            sigs.push(libc::SIGKILL);
        }
        sigs
    }

    /// Whether the end finishes at this look, `gone` read **after** its signals: when
    /// the leader and everything the set holds are gone and the output is closed; or past the
    /// deadline, except that a KILL given at this very look first gets the next one, so that
    /// what it ended is seen gone.
    pub fn finish(&mut self, now: Instant, gone: bool, stdout_closed: bool) -> Option<Finished> {
        let done = self.leader_gone() && gone && stdout_closed;
        if !done && (now < self.deadline() || self.killed_at == Some(now)) {
            return None;
        }
        Some(Finished { leader: self.leader.clone() })
    }
}

/// An end driven to its finish on one thread (a start that failed, 2.4): its
/// moments given to `set` on `table`, each with its rescan; `exited` asked at each look
/// whether the leader has exited (and how); `wait` sleeps up to the given time and gives the
/// time after it. It returns by the deadline, whatever the processes do: the outcome, and the
/// leader's exit if it was seen (only then is it to be reaped).
pub fn drive(table: &dyn crate::process::Table, set: &mut crate::process::set::Set, began: Instant, mut exited: impl FnMut() -> Option<String>, mut wait: impl FnMut(Duration) -> Instant) -> (crate::protocol::CloseOutcome, Option<String>) {
    let mut end = Ending::new(began, Duration::ZERO);
    let mut exit = None;
    let mut now = began;
    loop {
        if exit.is_none()
            && let Some(how) = exited()
        {
            end.leader_exited(how.clone());
            exit = Some(how);
        }
        for sig in end.moment(now) {
            set.rescan(table);
            set.signal(table, sig);
        }
        let gone = set.gone(table);
        if end.finish(now, gone, true).is_some() {
            return (set.outcome(table), exit);
        }
        now = wait(end.next_due().saturating_duration_since(now).min(TICK));
    }
}
