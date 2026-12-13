//! The two moments of an end (sidecar.md 2.8, 6.1 steps 5 and 7): TERM at the leader's exit
//! or a moment after the input was closed, KILL a moment after that, all within the forced
//! end. A machine of its own, given the time and whether what it ends is gone, so a test can
//! run it on a clock of its own; the loop performs what it returns, **on the set of
//! processes `tied.rs` took, one process a signal: no group is a target** (6.0, A5).
//!
//! **Its deadlines are absolute** ([`Ending::next_due`]): they are set when the end begins
//! and when it signals, and do not move however much the harness writes meanwhile. The end
//! begins when the close was taken, not when it is first looked at, so the commits before it
//! count. **The forced end's deadline is the sidecar's one deadline and never moves**: a close
//! that joins an end gives what it added moments of its own, inside what is left of it, and
//! the end finishes at the deadline whatever is still there. **A look that comes late does
//! what is overdue**: TERM and then KILL are given at the first look at or after their time,
//! KILL due a look before the deadline at the latest; both due at one look, each process has
//! both in turn, the leader first ([`give`]). With no leader to wait for (none was
//! started, or it was reaped before the close) TERM is due at once.

use std::time::{Duration, Instant};

/// A close's forced end (6.1, decision 87): 5 s in all...
pub const CLOSE_ALL: Duration = Duration::from_secs(5);
/// ...TERM at the leader's exit or 1 s after the input was closed...
pub const CLOSE_TERM: Duration = Duration::from_secs(1);
/// ...KILL 2 s after that.
pub const CLOSE_KILL: Duration = Duration::from_secs(2);
/// How often what is ended is looked at.
pub const TICK: Duration = Duration::from_millis(50);
/// The first snapshot of a close looks for processes for at most this long from the close
/// (6.1.1, 14.5: the design's own number), so that the harness is asked to exit in its own way
/// within the first second however slow the table is.
pub const FIRST_LOOK: Duration = Duration::from_millis(500);

/// How the end was left; what it ended is the set's to say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Finished {
    /// The leader's exit, if it exited: then it is to be reaped.
    pub leader: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Ending {
    since: Instant,
    /// The forced end's deadline: set when the end begins, never later.
    limit: Instant,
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
        Ending { since, limit: since + CLOSE_ALL, term_at: since + term_after, kill_at: None, termed: false, killed: false, held: true, leader: None, next_look: since }
    }

    /// The same end, finished by `by` at the latest (the sidecar's own deadline, when it is
    /// earlier than the end's).
    pub fn within(mut self, by: Instant) -> Ending {
        self.limit = self.limit.min(by);
        self
    }

    /// An end with no leader to wait for: none was started, or it was reaped (2.8) before.
    pub fn without_leader(since: Instant) -> Ending {
        Ending { held: false, ..Ending::new(since, Duration::ZERO) }
    }

    /// Whether the wait for the leader is over: none is held, or its wait returned (its exit
    /// seen, or a wait that failed). It decides only when TERM is due and when the end may
    /// finish; whether the leader is **known gone** is its hold's alone
    /// ([`crate::process::ChildHold::known_gone`]).
    pub fn waited(&self) -> bool {
        !self.held || self.leader.is_some()
    }

    /// Whether a moment of it said signal: from then on its deadline has come for `leave`
    /// (6.1 step 4).
    pub fn signalled(&self) -> bool {
        self.termed
    }

    /// The forced end's deadline: [`CLOSE_ALL`] after the end began, or the sidecar's own if
    /// earlier; a close that joins it does not move it.
    pub fn deadline(&self) -> Instant {
        self.limit
    }

    /// The leader exited (held unreaped), with how. It is looked at again at once.
    pub fn leader_exited(&mut self, status: String) {
        self.leader = Some(status);
        self.next_look = self.since.min(self.next_look);
    }

    /// A close taken at `since` joins this end (6.1: a close while the end of 2.8 runs adds
    /// to its set). What it added gets moments of its own, from then: TERM when the leader is
    /// gone or [`CLOSE_TERM`] after the close, KILL [`CLOSE_KILL`] after that, **all within
    /// this end's deadline, which the join does not move**. The set gives each moment's
    /// signal to a process once, so what had it already does not have it again.
    pub fn join(&mut self, since: Instant) {
        let since = since.max(self.since);
        *self = Ending { held: self.held, leader: self.leader.take(), limit: self.limit, ..Ending::new(since, CLOSE_TERM) };
    }

    /// When the loop must call [`Ending::moment`] next, at the latest: an absolute time, the
    /// same however often it is asked.
    pub fn next_due(&self) -> Instant {
        let mut due = self.next_look.min(self.limit);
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
        if !self.termed && (self.waited() || now >= self.term_at || now >= deadline.checked_sub(TICK).unwrap_or(deadline)) {
            self.termed = true;
            // A look before the deadline, so that what it ends is seen gone by then.
            self.kill_at = Some((now + CLOSE_KILL).min(deadline.checked_sub(TICK).unwrap_or(deadline)));
            sigs.push(libc::SIGTERM);
        }
        if self.termed && !self.killed && self.kill_at.is_some_and(|k| now >= k) {
            self.killed = true;
            sigs.push(libc::SIGKILL);
        }
        sigs
    }

    /// When the next signal is due: TERM's time before TERM, KILL's after it; none after KILL.
    /// What a moment's signals are given to yields to it ([`give`]), and so do the reads between
    /// the moments.
    pub fn next_signal(&self) -> Option<Instant> {
        match (self.termed, self.killed) {
            (false, _) => Some(self.term_at),
            (true, false) => self.kill_at,
            (true, true) => None,
        }
    }

    /// Until when a scan at this look may look for new processes (6.1.1): the next signal's
    /// due time (KILL, after TERM), or the last look before the deadline; a look before that,
    /// so that what it adds is signalled and the due signal is not kept waiting.
    pub fn scan_until(&self) -> Instant {
        let last = self.limit.checked_sub(TICK).unwrap_or(self.limit);
        let next = match self.kill_at {
            Some(k) if !self.killed => k,
            _ => last,
        };
        next.checked_sub(TICK).unwrap_or(next)
    }

    /// A look's work after its [`Ending::moment`], the same at every end (6.1 step 5; 6.1.1):
    /// its signals `sigs` given to `set` on `table` ([`give`]), then whether everything the set
    /// holds is gone, read after them; each yielding to the next signal.
    pub fn act(&self, set: &mut crate::process::set::Set, table: &dyn crate::process::Table, sigs: &[libc::c_int]) -> bool {
        if !sigs.is_empty() {
            give(set, table, sigs, self.scan_until(), self.next_signal());
        }
        set.gone_until(table, self.next_signal())
    }

    /// Read `gone` **after** sending signals. Finish when the leader and everything the set
    /// holds are gone, both pipes have been read to the end and the loop has taken every
    /// line. At the deadline, finish regardless and list any survivors as `alive`.
    pub fn finish(&mut self, now: Instant, gone: bool, drained: bool) -> Option<Finished> {
        let done = self.waited() && gone && drained;
        if !done && now < self.limit {
            return None;
        }
        Some(Finished { leader: self.leader.clone() })
    }
}

/// An end driven to its finish on one thread (a start that failed, 2.4, with TERM due at once):
/// begun at `began`, before its snapshot was taken (the snapshot counts against the deadline),
/// TERM due `term_after` later at the latest; its first look at the time after the snapshot, so
/// the snapshot takes nothing of the time between TERM and KILL; its moments given to `set` on
/// `table`, each with its rescan; `exited` asked at each look whether the leader has exited
/// (and how); `wait` sleeps up to the given time and gives the time after it. Each look's
/// finish and its wait are decided on the time after its work (a later time `wait` gave kept).
/// It returns by the deadline, whatever the processes do: the outcome, and the leader's exit if
/// it was seen (only then is it to be reaped).
pub fn drive(table: &dyn crate::process::Table, set: &mut crate::process::set::Set, began: Instant, term_after: Duration, mut exited: impl FnMut() -> Option<String>, mut wait: impl FnMut(Duration) -> Instant) -> (crate::protocol::CloseOutcome, Option<String>) {
    let mut end = Ending::new(began, term_after);
    let mut exit = None;
    let mut now = Instant::now().max(began);
    loop {
        if exit.is_none()
            && let Some(how) = exited()
        {
            end.leader_exited(how.clone());
            exit = Some(how);
        }
        let sigs = end.moment(now);
        let gone = end.act(set, table, &sigs);
        let after = Instant::now().max(now);
        if end.finish(after, gone, true).is_some() {
            return (set.outcome(table), exit);
        }
        now = wait(end.next_due().saturating_duration_since(after).min(TICK));
    }
}

/// One moment's signals `sigs` (6.1 step 5; 6.1.1), the same at every end: what the set holds
/// first, the held leader first, so no listing comes between a process already proved and its
/// signals; then the table listed for what is new, no later than `until`, each process it adds
/// given the same. Each process has a moment's signals in turn (TERM and KILL both due at a
/// late look: each process both, the leader first), and each signal at most once. **Every
/// send yields to the next signal** (`due`, [`Ending::next_signal`] after the moment): before
/// each process, once it is due, the moment returns, and what was not reached is left for that
/// signal and the outcome.
pub fn give(set: &mut crate::process::set::Set, table: &dyn crate::process::Table, sigs: &[libc::c_int], until: Instant, due: Option<Instant>) {
    set.signal_until(table, sigs, due);
    set.rescan_within(table, Some(until), Some((sigs, due)));
}
