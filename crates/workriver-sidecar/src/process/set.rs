//! Rule A's set and its one send (sidecar.md 6.0): the processes an execution may signal,
//! each taken by a fact read when it was true, built from one read of the table, and
//! signalled one by one, each after its identity and what it was taken by are read again.
//! **What the tree or a held session ties is never asked for its environment** (decision
//! 154): what speaks against a process is its identity alone, the daemon `<data>/lock` names
//! with what stands under it, and the acting process. An environment is read only to admit a
//! process nothing structural ties, and only a complete, unambiguous read that shows the value
//! admits ([`Env::Values`]). The outcome is the three lists and `incomplete`.
//!
//! [`send`] is the only place of this crate and the daemon's that signals a process, the held
//! child included: one order at every moment. **No group is ever a target** (A5).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::launch::MARKER;
use crate::protocol::{CloseOutcome, Process};

use super::{ChildHold, ChildState, Live};
use super::table::{Brief, Env, Identity, LATE, Linked, Listed, NoHold, Row, Table};

/// A parent chain is followed no further than this (the tie of the tree, [`under`]).
const STEPS: usize = 64;

/// A fact that took a process into a set (6.0, A1's table).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tie {
    /// The child the reader holds unreaped.
    Held,
    /// The parent chain down from the held leader, each link read again after its child.
    Parent,
    /// The held leader's session.
    Session,
    /// The held leader's process group (2.8: the harness died and no close was asked).
    Group,
    /// Our marker, one of the exact values looked for.
    Marker(String),
    /// The session of a recorded command, its leader the same process at the read.
    Command(u32),
    /// Its maker's record (`harness.json`, the harness a dead sidecar left, 6.3): checked
    /// again by that record, under the agent's lock, by whoever signals it.
    Record,
}

impl Tie {
    /// A fact of the process's own, which it shows whoever holds what: its marker, its
    /// recorded command's session. Not the held child, nor what the held leader's pid gave
    /// (its tree, session, group), which are facts only while it is held.
    fn own(&self) -> bool {
        matches!(self, Tie::Marker(_) | Tie::Command(_) | Tie::Record)
    }

    /// A fact an environment showed: the only tie for which one is read (R2).
    fn shown(&self) -> bool {
        matches!(self, Tie::Marker(_))
    }
}

/// The part of what is left of the close's time that one read of the daemon's identity may
/// take (6.0, A2): a quarter. A read that has not answered by then is one that could not be
/// read, so the close keeps the rest of its time for its sends.
const DAEMON_SHARE: u32 = 4;

/// Where the daemon's identity is read (6.0, A2: at the scan and again before each send),
/// never kept from an earlier read. **One reader per end**: clones share it, and a close that
/// joins an end already under way reads by that end's reader (`host::tied::reader`), so a read
/// still hanging is never joined by a second one of the same file.
#[derive(Clone)]
pub struct Daemon {
    read: Arc<dyn Fn() -> Result<Identity, String> + Send + Sync>,
    /// A read is under way: one that ran out of its share and has not ended yet. No other is
    /// started while it runs, so a hung file costs one thread, not one a send.
    busy: Arc<AtomicBool>,
    /// A test's step of the caller between starting the reader and waiting for it, given the
    /// cutoff it waits by (a caller descheduled there; what the wait was given).
    #[cfg(test)]
    stall: Arc<dyn Fn(Instant) + Send + Sync>,
    /// A test's completed read: the time it ended, with the answer queued before the caller waits.
    #[cfg(test)]
    pub(super) completed_at: Option<Instant>,
}

impl Daemon {
    /// Read by `read` each time it is asked.
    pub fn read(read: impl Fn() -> Result<Identity, String> + Send + Sync + 'static) -> Daemon {
        Daemon {
            read: Arc::new(read),
            busy: Arc::new(AtomicBool::new(false)),
            #[cfg(test)]
            stall: Arc::new(|_| {}),
            #[cfg(test)]
            completed_at: None,
        }
    }

    /// The same answer each time (a test's).
    pub fn fixed(answer: Result<Identity, String>) -> Daemon {
        Daemon::read(move || answer.clone())
    }

    /// This reader, its caller given to `step` with the cutoff after the reader is started (a
    /// test's).
    #[cfg(test)]
    pub(crate) fn stalled(self, step: impl Fn(Instant) + Send + Sync + 'static) -> Daemon {
        Daemon { stall: Arc::new(step), ..self }
    }

    /// Whether a read is under way (a test's: it waits for a read to have ended).
    #[cfg(test)]
    pub(crate) fn reading(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    /// The daemon as it is named now, with no bound on the read.
    pub fn now(&self) -> Result<Identity, String> {
        (self.read)()
    }

    /// The daemon as it is named now, the read given the earlier of [`DAEMON_SHARE`] of what is
    /// left before `by` and a look's bound `until` (6.1.1: the first look keeps its 0.5 s), as
    /// [`cutoff`] computes it once, now. None when the look's bound came first, or an earlier
    /// read has not ended, with the close's time still running: no answer yet, which a later
    /// look asks again.
    pub fn now_within(&self, by: Option<Instant>, until: Option<Instant>) -> Option<Result<Identity, String>> {
        self.within_at(Instant::now(), by, until)
    }

    /// The same, asked at `asked`.
    pub(crate) fn within_at(&self, asked: Instant, by: Option<Instant>, until: Option<Instant>) -> Option<Result<Identity, String>> {
        let cut = cutoff(asked, by, until);
        if until.is_some() && cut != Cutoff::Late && self.busy.load(Ordering::SeqCst) {
            return None;
        }
        match cut {
            Cutoff::Unbounded => Some(self.now()),
            Cutoff::Late => Some(Err(LATE.into())),
            Cutoff::Cut => None,
            // An answer is taken only when the read ended by then: one that ends later, however
            // soon it is received, is a daemon that could not be read.
            Cutoff::Share(c) => Some(self.read_by(c).map_err(|e| e.unwrap_or_else(|| format!("the daemon's identity was not read within its share of the close's time ({} ms)", (c - asked).as_millis())))),
            Cutoff::Look(c) => match self.read_by(c) {
                Ok(d) => Some(Ok(d)),
                Err(Some(why)) => Some(Err(why)),
                Err(None) => None,
            },
        }
    }

    /// The daemon as it is named now, the read given [`DAEMON_SHARE`] of what is left before
    /// `by` (none: no bound); a read still under way keeps a second from starting.
    pub fn now_by(&self, by: Option<Instant>) -> Result<Identity, String> {
        self.within_at(Instant::now(), by, None).unwrap_or_else(|| Err(LATE.into()))
    }

    /// One read, its answer taken only when it ended by `cutoff`: why not (none: it ran out).
    /// The read runs on a thread of its own; no other is started while it runs.
    fn read_by(&self, cutoff: Instant) -> Result<Identity, Option<String>> {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(Some("an earlier read of the daemon's identity has not ended".into()));
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (read, busy) = (Arc::clone(&self.read), Arc::clone(&self.busy));
        #[cfg(test)]
        let completed_at = self.completed_at;
        let spawned = std::thread::Builder::new().name("daemon-identity".into()).spawn(move || {
            let r = read();
            let ended = Instant::now();
            #[cfg(test)]
            let ended = completed_at.unwrap_or(ended);
            busy.store(false, Ordering::SeqCst);
            let _ = tx.send((r, ended));
        });
        if let Err(e) = spawned {
            self.busy.store(false, Ordering::SeqCst);
            return Err(Some(format!("the daemon's identity cannot be read: {e}")));
        }
        #[cfg(test)]
        {
            if completed_at.is_some() {
                spawned.unwrap().join().unwrap();
            }
            (self.stall)(cutoff);
        }
        match rx.recv_timeout(cutoff.saturating_duration_since(Instant::now())) {
            Ok((r, ended)) if ended <= cutoff => r.map_err(Some),
            _ => Err(None),
        }
    }
}

/// When one read of the daemon's identity asked at `asked` must have ended (6.0, A2; 6.1.1),
/// **computed once, from that one moment**: [`DAEMON_SHARE`] of what is left before the close's
/// deadline `by`, or a look's bound `until` when that is earlier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cutoff {
    /// No deadline and no look's bound: the read is not bounded.
    Unbounded,
    /// The close's time is up: nothing is read.
    Late,
    /// The look's bound has passed, the close's time still running: not read yet.
    Cut,
    /// Its share of what is left of the close.
    Share(Instant),
    /// The look's bound, earlier than the share.
    Look(Instant),
}

pub(crate) fn cutoff(asked: Instant, by: Option<Instant>, until: Option<Instant>) -> Cutoff {
    if by.is_some_and(|b| asked >= b) {
        return Cutoff::Late;
    }
    let share = by.map(|b| asked + (b - asked) / DAEMON_SHARE);
    match until.filter(|u| share.is_none_or(|s| *u < s)) {
        Some(u) if asked >= u => Cutoff::Cut,
        Some(u) => Cutoff::Look(u),
        None => share.map_or(Cutoff::Unbounded, Cutoff::Share),
    }
}

impl std::fmt::Debug for Daemon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Daemon")
    }
}

/// The leader the reader holds, and which of its ties are asked. **Its pid ties anything
/// only while it is held**: each of the three is read under its [`Live`], at the scan; once
/// it is reaped or lost it ties nothing new. What it took while it was held stays taken, each
/// by its own identity (A1's last paragraph).
#[derive(Clone, Debug)]
pub struct Held {
    /// The child, and whether its pid is still its own.
    pub child: ChildHold,
    /// Its start, as read when it was started; none when it could not be read.
    pub start: Option<u64>,
    /// The parent chain down from it is asked: it lives (6.1 step 3).
    pub tree: bool,
    /// Its session is asked: it is held, so the number is its pid.
    pub session: bool,
    /// Its group is asked (2.8): it is held, so the number is its pid.
    pub group: bool,
}

impl Held {
    pub fn pid(&self) -> u32 {
        self.child.pid()
    }
}

/// A recorded command's session (4.3, 6.4): its number, its leader's start, under a boot.
#[derive(Clone, Debug)]
pub struct Recorded {
    pub sid: u32,
    pub leader: u64,
    pub boot: String,
}

/// What a set is looked for by.
#[derive(Clone, Debug)]
pub struct Look {
    /// The process that acts: never in a set, never sent anything.
    pub me: u32,
    /// The daemon as `<data>/lock` names it: it and what stands under it are in no set. Why
    /// not, when that could not be read: then only a held child is signalled, the rest is
    /// `unverifiable`, the outcome `incomplete`.
    pub daemon: Daemon,
    /// The launch's own sidecar: what stands under it, or under the held leader while it is
    /// held, is this launch's and not under the daemon (A2).
    pub within: Vec<u32>,
    pub held: Option<Held>,
    /// The exact values of [`MARKER`] that are this set's.
    pub markers: Vec<String>,
    /// Whether the markers take a process nothing structural ties, here and at each later
    /// moment. Not in 2.8, which runs no marker sweep.
    pub by_marker: bool,
    pub sessions: Vec<Recorded>,
    /// The close's one deadline (6.1: the forced end): what is not checked by then is
    /// `unverifiable`, and the outcome says the time ran out. None: no deadline (a test's).
    pub by: Option<Instant>,
}

impl Look {
    /// Whether the close's time is up.
    fn late(&self) -> bool {
        self.by.is_some_and(|b| Instant::now() >= b)
    }
}

/// Where an entry stands: what an execution's record keeps of it with its identity and ties
/// (6.0, B4), so that what is acted on again is what was decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// To be signalled (again) at the next moment.
    Open,
    Ended,
    Unverifiable(String),
}

/// A process of the set: its identity and its ties. **Made only here** (its fields private):
/// an entry that may be signalled is made by [`Entry::open`], which takes its first tie
/// apart from the rest, so none is open without a fact that took it; the held child is
/// told by its tie, never handed in.
#[derive(Clone, Debug)]
pub struct Entry {
    id: Identity,
    ties: Vec<Tie>,
    /// As it is listed: `name=value` of the marker it was admitted by, or empty.
    listed: String,
    state: State,
    /// Signals sent to it.
    sends: u32,
    /// The signals it has had: each moment's signal reaches a process once (6.1).
    given: Vec<libc::c_int>,
    /// Its identity is its hold's alone, its start not read ([`Set::leader`]; 0 stands for
    /// none): a placeholder, which a whole identity completes and which never replaces one.
    placeholder: bool,
}

impl Entry {
    /// An entry to be signalled, taken by `first` and `more`.
    fn open(id: Identity, first: Tie, more: Vec<Tie>, listed: String) -> Entry {
        let mut ties = vec![first];
        for t in more {
            if !ties.contains(&t) {
                ties.push(t);
            }
        }
        Entry { id, ties, listed, state: State::Open, sends: 0, given: Vec::new(), placeholder: false }
    }

    /// An entry shown and never signalled, and why.
    fn unverifiable(id: Identity, ties: Vec<Tie>, listed: String, why: String) -> Entry {
        Entry { id, ties, listed, state: State::Unverifiable(why), sends: 0, given: Vec::new(), placeholder: false }
    }

    pub fn id(&self) -> &Identity {
        &self.id
    }

    pub fn ties(&self) -> &[Tie] {
        &self.ties
    }

    pub fn listed(&self) -> &str {
        &self.listed
    }

    /// Signals sent to it.
    pub fn sends(&self) -> u32 {
        self.sends
    }

    /// An open entry taken by the tree, made by a test of this module to call [`send`] on.
    #[cfg(test)]
    pub(super) fn taken(id: Identity) -> Entry {
        Entry::open(id, Tie::Parent, Vec::new(), String::new())
    }

    fn held(&self) -> bool {
        self.ties.contains(&Tie::Held)
    }

    /// As the outcome lists it: a placeholder's start, never read, is empty (not known).
    fn process(&self, why: Option<String>) -> Process {
        let start = if self.placeholder { String::new() } else { self.id.start.to_string() };
        Process { pid: self.id.pid, start, marker: self.listed.clone(), why }
    }
}

/// An entry already taken, as [`Set::recorded`] is given it: its identity, its ties, as it is
/// listed, and where it stands (open, or shown and not signalled, with why).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub id: Identity,
    pub ties: Vec<Tie>,
    pub listed: String,
    pub state: State,
}

impl Kept {
    /// An entry to be signalled, taken by `tie`.
    pub fn open(id: Identity, tie: Tie, listed: String) -> Kept {
        Kept { id, ties: vec![tie], listed, state: State::Open }
    }
}

/// What one send did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Sent,
    /// The process is gone (or its identity names nothing in this boot).
    Ended,
    /// It could not be checked again, or a check did not hold: nothing was sent.
    Unverifiable(String),
    /// The send itself failed.
    Refused(String),
}

/// What one read of an environment admits (6.0, A1's table; R2), and how it is then listed:
/// nothing but from a complete, unambiguous read ([`Env::Values`]); there our marker, one of
/// the exact values looked for.
fn admits(look: &Look, env: &Env) -> (Vec<Tie>, String) {
    let Env::Values(v) = env else { return (Vec::new(), String::new()) };
    if !look.by_marker {
        return (Vec::new(), String::new());
    }
    match v.first().cloned().flatten().filter(|m| look.markers.contains(m)) {
        Some(m) => (vec![Tie::Marker(m.clone())], format!("{MARKER}={m}")),
        None => (Vec::new(), String::new()),
    }
}

/// Whether row `r` is the daemon `d`, or stands under it, in the rows of one listing
/// `by_pid` (6.0, A2): its parent chain, row by row, reaches the daemon **by its identity**,
/// whatever its pid (pid 1 included), before it reaches the launch's own sidecar or the held
/// leader while it is held (`stops`), or the root (pid 0; or pid 1 when it is not in the
/// listing and the daemon is not pid 1). The listing holds every account's rows the system
/// shows ([`Table::list`]), so a chain through `login`, `sshd` or `sudo` is read to its end.
/// **Unknown is never "outside"**: a parent that is not in the listing (the system shows no
/// row of it), one whose row started after its child's (the chain changed between two
/// reads of the listing), or a chain that does not end, is why it is not known. Nothing is
/// read: at most as many steps as the listing has rows, each a lookup in it. A process enters
/// no subtree after its start (an orphan goes to an ancestor), so what the listing shows of an
/// identity stands.
pub(super) fn under_daemon<L: Linked>(by_pid: &HashMap<u32, L>, r: &L, d: &Identity, boot: &str, stops: &[u32]) -> Result<bool, String> {
    if d.boot != boot {
        // An identity under another boot names nothing.
        return Ok(false);
    }
    // A stop is where a chain ends short of the daemon, the stop's own row too.
    if stops.contains(&r.pid()) {
        return Ok(false);
    }
    let mut x = r;
    for _ in 0..=by_pid.len() {
        if x.pid() == d.pid && x.start() == d.start {
            return Ok(true);
        }
        let p = x.parent();
        if p == 0 || stops.contains(&p) {
            return Ok(false);
        }
        match by_pid.get(&p) {
            Some(next) if next.start() <= x.start() => x = next,
            Some(_) => return Err(format!("its ancestor {p} in the listing started after {}: the chain changed between two reads", x.pid())),
            None if p == 1 && d.pid != 1 => return Ok(false),
            None => return Err(format!("its ancestor {p} is not in the listing")),
        }
    }
    Err(ENDLESS.into())
}

/// What speaks against a row of a listing as a candidate (6.0, A2): **the one check of every
/// admission**, a read's ([`admit`]), an entry taken already ([`Set::recorded`]) and the
/// list's ([`Ancestry`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Against {
    /// Nothing: it may be a candidate.
    Nothing,
    /// It is the daemon the read named, or stands under it: in no set and in no list.
    Daemon,
    /// Why that is not known: the daemon not named, or its chain not read to an end. Never
    /// "outside".
    Unknown(String),
}

/// One listing, indexed by pid once (A2: shared by an execution's sets, never rebuilt per
/// entry); why not, when it failed.
pub type Index = Result<HashMap<u32, Row>, String>;

/// The index of one listing.
pub fn index(rows: Result<Vec<Row>, String>) -> Index {
    rows.map(|rows| rows.into_iter().map(|r| (r.pid, r)).collect())
}

/// What a set knows of the daemon `<data>/lock` names (6.0, A2), **one value**: none, not
/// named yet (no listing was read into the set: its next scan that lists names it); a read
/// that could not name it, and why; or the daemon a read named. A later read that lists
/// nothing changes none of it ([`Set::join`]).
pub type Named = Option<Result<Identity, String>>;

/// Said of a set that has not named the daemon, its listing not read yet.
const UNNAMED: &str = "no listing has named the daemon yet";

fn against<L: Linked>(by_pid: &HashMap<u32, L>, r: &L, named: &Named, boot: &str, stops: &[u32]) -> Against {
    match named {
        None => Against::Unknown(format!("the daemon is not named: {UNNAMED}")),
        Some(Err(why)) => Against::Unknown(format!("the daemon is not named: {why}")),
        Some(Ok(d)) => match under_daemon(by_pid, r, d, boot, stops) {
            Ok(true) => Against::Daemon,
            Ok(false) => Against::Nothing,
            Err(why) => Against::Unknown(format!("whether it stands under the daemon is not known: {why}")),
        },
    }
}

/// One listing's rows and the daemon a read named, for a caller that finds its candidates
/// itself (the list, sidecar.md 6.3): each row asked [`Against`] by the one check, with
/// `stops` where a chain ends short of the daemon (the sidecars the caller identified).
pub struct Ancestry {
    by_pid: HashMap<u32, Row>,
    named: Named,
    boot: String,
    stops: Vec<u32>,
}

impl Ancestry {
    pub fn new(rows: &[Row], named: Result<Identity, String>, boot: &str, stops: Vec<u32>) -> Ancestry {
        Ancestry { by_pid: rows.iter().map(|r| (r.pid, r.clone())).collect(), named: Some(named), boot: boot.to_string(), stops }
    }

    pub fn of(&self, r: &Row) -> Against {
        against(&self.by_pid, r, &self.named, &self.boot, &self.stops)
    }
}

/// Whether the candidate still shows one of the facts it was taken by that are its own (A1's
/// last paragraph), on its row read again and, for what an environment admitted, the one
/// environment read again for it.
fn shows(look: &Look, ties: &[Tie], row: &Row, env: Option<&Env>) -> Result<(), String> {
    if ties.is_empty() {
        // Not made by this module's entries ([`Entry::open`]); refused all the same.
        return Err("nothing took it".into());
    }
    let held = look.held.as_ref().map(Held::pid);
    let shown = env.map(|e| admits(look, e).0).unwrap_or_default();
    let mut missing = Vec::new();
    for t in ties {
        let holds = match t {
            Tie::Held | Tie::Parent | Tie::Record => true,
            Tie::Session => Some(row.session) == held,
            Tie::Group => Some(row.group) == held,
            Tie::Command(s) => row.session == *s,
            Tie::Marker(_) => shown.contains(t),
        };
        if holds {
            return Ok(());
        }
        missing.push(match t {
            Tie::Session | Tie::Command(_) => "its session",
            Tie::Group => "its group",
            Tie::Marker(_) => "its marker",
            Tie::Held | Tie::Parent | Tie::Record => "",
        });
    }
    Err(format!("what it was taken by no longer shows: {}", missing.join(", ")))
}

/// The one send (6.0, A1's last paragraph, A2, A3), the same at every moment, in one order:
/// never the acting process; the daemon named again, the one the read named (`named`), or
/// nothing but the held child is sent to (`missing` says why); the held leader's lock, had
/// from here to the signal, so that its pid is a fact throughout or ties nothing; the hold
/// (Linux: the pid descriptor, before anything is read); for a process an environment
/// admitted, that environment read again and admitting it by the same standard (R2); and
/// last, adjacent to the signal, its row: its identity, its account, and what of its own it
/// was taken by, or for the held child whether it still runs. A process the tree or a
/// session ties is never asked for its environment (R1). The deadline is asked before each
/// of these. **Only an entry of a set is sent to** (private: a test of this module calls
/// it): the held child is the one its tie names, the proof the entry's own ties. A held
/// child's placeholder is completed by the row read here under its lock (6.1.1).
pub(super) fn send(table: &dyn Table, look: &Look, boot: &str, named: &Named, e: &mut Entry, sig: libc::c_int, missing: &mut Option<String>) -> Sent {
    let id = &e.id;
    if id.pid == look.me || id.pid <= 1 {
        return Sent::Unverifiable("it is the process that acts".into());
    }
    let mut child = look.held.as_ref().filter(|h| e.held() && h.pid() == id.pid);
    let mut ties = e.ties.clone();
    if look.late() {
        return Sent::Unverifiable(LATE.into());
    }
    let named_now = match (look.daemon.now_by(look.by), named) {
        (Ok(d), _) if d == *id => return Sent::Unverifiable("it is the daemon".into()),
        (Ok(d), Some(Ok(n))) if d == *n => None,
        (Ok(_), Some(Ok(_))) => Some("the daemon <data>/lock names is not the one the read named".to_string()),
        (Ok(_), Some(Err(why))) => Some(format!("the read could not name it: {why}")),
        (Ok(_), None) => Some(UNNAMED.to_string()),
        (Err(why), _) => Some(why),
    };
    if let Some(why) = &named_now {
        *missing = Some(why.clone());
        if child.is_none() {
            return Sent::Unverifiable(format!("the daemon is not named: {why}"));
        }
    }
    // The daemon's read may have taken what was left: no hold is started after the time.
    if look.late() {
        return Sent::Unverifiable(LATE.into());
    }
    let live = look.held.as_ref().and_then(|h| h.child.live());
    if let Some(c) = child
        && live.is_none()
    {
        // No longer held: its pid is no fact of ours. Lost (its wait failed), it is still
        // what a fact of its own took (its marker, its command's session), read as any
        // process is, its start known; never sent to as the child it was.
        if !(c.child.state() == ChildState::Lost && c.start.is_some() && ties.iter().any(Tie::own)) {
            return released(&c.child);
        }
        if let Some(why) = named_now {
            return Sent::Unverifiable(format!("the daemon is not named: {why}"));
        }
        ties.retain(|t| *t != Tie::Held);
        child = None;
    }
    // An identity is compared only under the boot it was read in (A3): one not known, or
    // another, is no evidence that the process ended.
    if child.is_none() && (id.boot.is_empty() || id.boot != boot) {
        return Sent::Unverifiable(format!("its identity was not read under this boot ({:?}, the set's {boot:?})", id.boot));
    }
    let hold = match child {
        Some(_) => None,
        None => match table.hold(id.pid) {
            Ok(h) => Some(h),
            Err(NoHold::Gone) => return Sent::Ended,
            Err(NoHold::NoDescriptor) => return Sent::Unverifiable("the system gives no pid descriptor".into()),
            Err(NoHold::Failed(e)) => return Sent::Unverifiable(format!("it cannot be held: {e}")),
        },
    };
    // Only what nothing structural took is asked for its environment.
    let env = if ties.iter().all(Tie::shown) {
        if look.late() {
            return Sent::Unverifiable(LATE.into());
        }
        Some(table.env(id.pid, &[MARKER]))
    } else {
        None
    };
    if look.late() {
        return Sent::Unverifiable(LATE.into());
    }
    let row = match table.row(id.pid) {
        Ok(Some(r)) if !r.exited => r,
        Ok(_) => return Sent::Ended,
        Err(e) => return Sent::Unverifiable(format!("it cannot be read again: {e}")),
    };
    if child.is_none_or(|c| c.start.is_some()) && row.start != id.start {
        return Sent::Unverifiable("its pid names another process now".into());
    }
    if !row.mine {
        return Sent::Unverifiable("it is not this account's".into());
    }
    if let Err(why) = shows(look, &ties, &row, env.as_ref()) {
        return Sent::Unverifiable(why);
    }
    if look.late() {
        return Sent::Unverifiable(LATE.into());
    }
    let result = match (child, hold) {
        // Under the lock every reap takes, had since before the reads: a child reaped
        // meanwhile is never sent to.
        (Some(_), _) if !live.as_ref().is_some_and(Live::running) => return Sent::Ended,
        (Some(_), _) => table.signal_child(id.pid, sig),
        (None, Some(hold)) => table.signal(&hold, sig),
        (None, None) => unreachable!("a hold is taken for every process that is not a held child"),
    };
    if child.is_some() && e.placeholder {
        // The held child's own row, read and proved under its lock: its start, no second read.
        e.id.start = row.start;
        e.placeholder = false;
    }
    drop(live);
    match result {
        Ok(true) => Sent::Sent,
        Ok(false) => Sent::Ended,
        Err(e) => Sent::Refused(e.to_string()),
    }
}

/// What a held child that is no longer held is: ended once reaped; unverifiable when a wait
/// for it failed, its end not known (A4).
fn released(child: &ChildHold) -> Sent {
    match child.state() {
        ChildState::Lost => Sent::Unverifiable(LOST.into()),
        _ => Sent::Ended,
    }
}

/// Said of what a scan did not look at by its bound (6.1.1: the next signal's due time, the
/// last look, the first snapshot's 0.5 s, or the close's deadline itself).
const CUT: &str = "this look's time ran out";

/// The earlier of two bounds; none when neither is.
fn nearer(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// Said of what was still open when the close's time ran out, not read again.
const LATE_END: &str = "the close's time ran out before it was seen ended";

/// Said of a held child whose wait failed.
const LOST: &str = "its exit could not be observed: a wait for it failed";

/// Said of a candidate a read showed another account's (6.0, A2): it is never taken, by any
/// tie, in that scan.
const FOREIGN: &str = "it is not this account's";

/// Said of a candidate whose pid, read again, names another process or none: the process
/// listed is gone, and nothing more is read of it in that scan.
const GONE: &str = "its pid names another process now";

/// Said of what the read's own rows give no end of a parent chain for.
const ENDLESS: &str = "its parent chain in the listing does not end";

/// The processes an execution signals.
#[derive(Clone, Debug)]
pub struct Set {
    look: Look,
    /// The boot of the read; empty when it could not be read (nothing compares).
    boot: String,
    /// The daemon as a read named it: what it excluded by, and what each send must read
    /// again; why not, when it could not be read; none before a listing was read into it.
    named: Named,
    pub(crate) entries: Vec<Entry>,
    /// What it needed and could not read, by name.
    pub incomplete: Vec<String>,
}

impl Set {
    /// The set of one read of `table` (6.1 step 3; 6.4). Why not, when the boot or the table
    /// as a whole cannot be read: nothing compares then, and nothing but a held child may be
    /// signalled ([`Set::held_only`]).
    pub fn read(table: &dyn Table, look: Look) -> Result<Set, String> {
        Set::read_within(table, look, None)
    }

    /// The same, looking for processes no later than `until` (6.1.1: the first snapshot's
    /// nearer bound), the close's own deadline kept for everything else.
    pub fn read_within(table: &dyn Table, look: Look, until: Option<Instant>) -> Result<Set, String> {
        Set::first(table, look, until).map_err(|(_, why)| why)
    }

    /// A close's first set (6.1.1), looking for processes no later than `until`: one read of
    /// `table`, or, when its listing fails or runs out of time, the held leader alone under the
    /// boot that read gave ([`Set::held_only`], its boot none when that could not be read), so
    /// that a later moment lists the table again and names the daemon then.
    pub fn snapshot(table: &dyn Table, look: Look, until: Option<Instant>) -> Set {
        match Set::first(table, look.clone(), until) {
            Ok(set) => set,
            Err((boot, why)) => {
                let mut set = Set::held_only(look, why);
                if let Some(boot) = boot {
                    for e in &mut set.entries {
                        e.id.boot = boot.clone();
                    }
                    set.boot = boot;
                }
                set
            }
        }
    }

    /// [`Set::read_within`], or why not and the boot when it was read.
    fn first(table: &dyn Table, look: Look, until: Option<Instant>) -> Result<Set, (Option<String>, String)> {
        let until = nearer(until, look.by);
        if look.late() {
            return Err((None, format!("{LATE}: the processes were not listed")));
        }
        let boot = table.boot().map_err(|e| (None, format!("the boot cannot be read: {e}")))?;
        if look.late() || until.is_some_and(|b| Instant::now() >= b) {
            return Err((Some(boot), format!("{CUT}: the processes were not listed")));
        }
        let rows = match Rows::of(table, until) {
            Ok(r) => r,
            Err(e) => return Err((Some(boot), format!("the processes cannot be listed: {e}"))),
        };
        let mut set = Set { look, boot, named: None, entries: Vec::new(), incomplete: Vec::new() };
        // The daemon named first; a scan judges no row against a daemon not named yet.
        if set.name(until) {
            set.scan(table, rows, until, None);
        }
        // The held leader first, whatever the order of the read; one that is not listed (gone
        // from the table, or its read raced) is still held. One no longer held is listed by
        // its hold: ended once reaped, unverifiable when its wait failed.
        if let Some(h) = set.look.held.clone()
            && !set.entries.iter().any(|e| e.held() || (e.id.pid == h.pid() && Some(e.id.start) == h.start))
        {
            set.entries.push(Set::leader(&h, set.boot.clone()));
        }
        set.entries.sort_by_key(|e| !e.held());
        Ok(set)
    }

    /// The daemon named by a read now, with a listing read into the set (A2), asked only while
    /// the close's time remains (a listing may have taken it all), within the earlier of its
    /// share of what is left and this look's bound `until`; what could not be read is noted.
    /// False when this look's bound came first (or an earlier read has not ended), the close's
    /// time still running: it is not named yet, and the next scan that lists asks again.
    fn name(&mut self, until: Option<Instant>) -> bool {
        let named = if self.look.late() { Some(Err(LATE.to_string())) } else { self.look.daemon.now_within(self.look.by, until) };
        let Some(named) = named else {
            self.note(format!("{CUT}: the daemon was not named, and the processes listed were not looked at"));
            return false;
        };
        if let Err(why) = &named {
            self.note(format!("the daemon's identity: {why}"));
        }
        self.named = Some(named);
        true
    }

    /// The held leader's own entry, by its hold.
    fn leader(h: &Held, boot: String) -> Entry {
        let id = Identity { pid: h.pid(), start: h.start.unwrap_or_default(), boot };
        let mut e = Entry::open(id, Tie::Held, Vec::new(), String::new());
        e.placeholder = h.start.is_none();
        match h.child.state() {
            ChildState::Running | ChildState::Exited => {}
            ChildState::Reaped => e.state = State::Ended,
            ChildState::Lost => e.state = State::Unverifiable(LOST.into()),
        }
        e
    }

    /// The reader of the daemon's identity this set is looked for by: the end's one reader,
    /// which a close that joins this end reads by too (6.0, A2).
    pub fn daemon(&self) -> &Daemon {
        &self.look.daemon
    }

    /// A set of entries already taken (6.4: the entries of the user's sweep, each by what it
    /// was listed as; 6.5: the harness a record names), with no new scan: each as given, an
    /// open one by its ties, under the boot it was read in, and checked again at each send as
    /// every entry is. **An open one passes the admission's one check first** ([`Against`],
    /// on one listing read now): the daemon or what stands under it is `unverifiable`, and so
    /// is one of which that is not known; a pid the listing does not show with that start is
    /// left to the send, which finds it gone. The boot and the daemon are read now; when the
    /// boot cannot be, nothing compares and nothing is sent.
    pub fn recorded(table: &dyn Table, look: Look, entries: Vec<Kept>) -> Set {
        let rows = if entries.iter().any(|k| k.state == State::Open) { table.list(look.by).map_err(|e| e.to_string()) } else { Ok(Vec::new()) };
        Set::recorded_on(table, look, entries, &index(rows))
    }

    /// [`Set::recorded`] on a listing the caller read and indexed once for all its sets (6.0,
    /// A2: one listing per execution, shared by its entries, [`index`]).
    pub fn recorded_on(table: &dyn Table, look: Look, entries: Vec<Kept>, rows: &Index) -> Set {
        let boot = match table.boot() {
            Ok(b) => b,
            Err(e) => {
                let why = format!("the boot cannot be read: {e}");
                let entries = entries.into_iter().map(|k| Entry::unverifiable(k.id, k.ties, k.listed, why.clone())).collect();
                return Set { look, boot: String::new(), named: Some(Err(why.clone())), entries, incomplete: vec![why] };
            }
        };
        let mut set = Set { look, boot, named: None, entries: Vec::new(), incomplete: Vec::new() };
        set.name(None);
        let open = entries.iter().any(|k| k.state == State::Open);
        let none = HashMap::new();
        let by_pid = rows.as_ref().unwrap_or(&none);
        let unlisted = match rows {
            Err(e) if open => Some(format!("the processes cannot be listed: whether it stands under the daemon is not known: {e}")),
            _ => None,
        };
        if let Some(why) = &unlisted {
            set.note(why.clone());
        }
        for k in entries {
            let Kept { id, ties, listed, state } = k;
            let entry = match state {
                State::Ended => Entry { id, ties, listed, state: State::Ended, sends: 0, given: Vec::new(), placeholder: false },
                State::Unverifiable(why) => Entry::unverifiable(id, ties, listed, why),
                State::Open => {
                    let row = by_pid.get(&id.pid).filter(|r| r.start == id.start && id.boot == set.boot);
                    let against = match (&unlisted, row) {
                        (Some(why), _) => Against::Unknown(why.clone()),
                        (None, Some(r)) => against(by_pid, r, &set.named, &set.boot, &set.look.within),
                        (None, None) => Against::Nothing,
                    };
                    let mut ties = ties.into_iter();
                    match (ties.next(), against) {
                        // A held child is none of this process's: the record names no child it holds.
                        (None | Some(Tie::Held), _) => Entry::unverifiable(id, Vec::new(), listed, "nothing this process holds took it".into()),
                        (Some(first), Against::Daemon) => Entry::unverifiable(id, std::iter::once(first).chain(ties).collect(), listed, "it is the daemon or stands under it".into()),
                        (Some(first), Against::Unknown(why)) => Entry::unverifiable(id, std::iter::once(first).chain(ties).collect(), listed, why),
                        (Some(first), Against::Nothing) => Entry::open(id, first, ties.collect(), listed),
                    }
                }
            };
            set.entries.push(entry);
        }
        set
    }

    /// When nothing could be read: the held child alone, and why (6.0, A4).
    pub fn held_only(look: Look, why: String) -> Set {
        let entries = look.held.iter().map(|h| Set::leader(h, String::new())).collect();
        Set { look, boot: String::new(), named: None, entries, incomplete: vec![why] }
    }

    /// A new scan at a moment (6.1 step 6): what is not in the set yet, taken by [`admit`],
    /// the scan's one admission: what the held harness still ties by its tree or its session
    /// is taken by that tie and never asked for its environment; what nothing structural ties,
    /// by a complete read of its environment (R2); what stands under the daemon the read named
    /// left out, and what is not known to stand outside it listed `unverifiable`.
    pub fn rescan(&mut self, table: &dyn Table) {
        self.rescan_within(table, None, None);
    }

    /// The same, looking for processes no later than `until` (6.1.1: the next signal's due
    /// time, or the last look), the close's own deadline kept for its sends; with `give`, a
    /// moment's signals and when the next one is due, the processes it adds are given them (each
    /// once) before it returns, as [`Set::signal_until`] gives them.
    pub fn rescan_within(&mut self, table: &dyn Table, until: Option<Instant>, give: Option<(&[libc::c_int], Option<Instant>)>) {
        let until = nearer(until, self.look.by);
        if self.boot.is_empty() || !self.look.by_marker {
            return;
        }
        if until.is_some_and(|b| Instant::now() >= b) {
            self.note(format!("{CUT}: a later moment's processes were not listed"));
            return;
        }
        let rows = match Rows::of(table, until) {
            Ok(r) => r,
            Err(e) => {
                self.note(format!("the processes could not be listed at a later moment: {e}"));
                return;
            }
        };
        // A set that had no listing names the daemon now, at its first scan that lists (A2).
        if self.named.is_none() && !self.name(until) {
            return;
        }
        self.scan(table, rows, until, give);
    }

    /// One scan of one listing (6.0, A1, A2; 6.1 step 3 and step 6; 6.1.1), each row looked at
    /// no later than `until`, in the order that finds the agent's own processes first however
    /// slow the reads one by one are: the held leader and what stands under it in the listing
    /// (walked in memory from the leader, so a child in the last row comes before the first
    /// unrelated process), then the members of its group, then every other row for what its
    /// session ties, and last, among what nothing structural ties, the markers. The walk only
    /// chooses the order: each row passes the one admission ([`admit`]), A2 judged on its row
    /// of this listing. With `give`, what each step proved has that signal before the next step
    /// looks further. The held leader's lock is had for each step's reads and let go before
    /// its signals, which take it themselves (A3). What is in the set already is not looked for
    /// again, but a held leader whose wait failed, taken by nothing of its own, is: a fact of
    /// its own it shows now takes it as any process (A1), never as the child it was.
    fn scan(&mut self, table: &dyn Table, rows: Rows, until: Option<Instant>, give: Option<(&[libc::c_int], Option<Instant>)>) {
        let late = || until.is_some_and(|b| Instant::now() >= b);
        let held = self.look.held.clone();
        // Whether the leader's wait failed, asked before its lock is had (the lock is the
        // child's state's own).
        let lost = held.as_ref().is_some_and(|h| h.child.state() == ChildState::Lost);
        let (mut l, top) = {
            let live = held.as_ref().and_then(|h| h.child.live());
            (Listing::new(rows, &self.look, &self.boot, live.as_ref()), live.as_ref().map(Live::pid))
        };
        // The entries already taken, indexed once ([`Ids`]): the held leader's row is its entry's,
        // a placeholder completed from the row, never a second one.
        let ids = self.ids();
        let mut pending = std::collections::HashSet::new();
        let mut merge = HashMap::new();
        for b in &l.order {
            let existing = ids.of(&self.entries, b.pid, b.start, top == Some(b.pid));
            let completes = existing.is_some_and(|k| self.entries[k].placeholder);
            // The account first (6.0, A2): another account's row is never a candidate, and an
            // entry it shows is held, read and signalled no more.
            if !b.mine {
                if let Some(k) = existing
                    && self.entries[k].state == State::Open
                {
                    self.entries[k].state = State::Unverifiable("it is not this account's".into());
                }
                continue;
            }
            if existing.is_some_and(|k| !completes && !(lost && self.bare(&self.entries[k]))) {
                continue;
            }
            if let Some(k) = existing {
                merge.insert(b.pid, k);
            }
            pending.insert(b.pid);
        }
        let total = pending.len();
        // The steps: the walk in its own order, then the group and the rest in the listing's.
        // The rest is read only when the look asks something a row could be tied by there (the
        // held leader's session, a recorded command's session, a marker): a death's look (2.8)
        // asks its group alone, and reads no other row.
        let tree = held.as_ref().is_some_and(|h| h.tree);
        let walk: Vec<u32> = top.map(|t| l.below(t, tree)).unwrap_or_default().into_iter().filter(|p| pending.remove(p)).collect();
        let asks_rest = self.look.by_marker || !self.look.sessions.is_empty() || (top.is_some() && held.as_ref().is_some_and(|h| h.session));
        let (group, rest): (Vec<u32>, Vec<u32>) = l.order.iter().map(|b| b.pid).filter(|p| pending.contains(p)).partition(|p| top.is_some_and(|t| l.by_pid[p].group == t));
        let rest = if asks_rest { rest } else { Vec::new() };
        let mut notes = Vec::new();
        let mut untied = Vec::new();
        for (step, pids) in [(Step::Tree, walk), (Step::Group, group), (Step::Rest, rest)] {
            let live = held.as_ref().and_then(|h| h.child.live());
            let mut unread = 0;
            for pid in pids {
                if late() {
                    unread += 1;
                    continue;
                }
                match admit(&self.look, &self.boot, &self.named, table, &mut l, live.as_ref(), pid, until, &mut notes) {
                    Admitted::Entry(e) => self.take(e, merge.get(&pid).copied()),
                    Admitted::Untied(unknown) => untied.push((pid, unknown)),
                    Admitted::Unread => unread += 1,
                    Admitted::Out => {}
                }
            }
            drop(live);
            if unread > 0 {
                notes.push(match step {
                    Step::Tree => format!("{CUT}: {unread} processes the listing shows under the harness were not read"),
                    Step::Group | Step::Rest => format!("{CUT}: {unread} of the {total} processes listed were not looked at"),
                });
            }
            if let Some((sigs, due)) = give {
                self.signal_until(table, sigs, due);
            }
        }
        // Last, what nothing structural ties: a complete read of its environment that shows
        // our marker admits it (R2); none is asked whose structural ties were not read. One this
        // look's bound leaves unread while the close's time remains is no entry: the next
        // moment reads it.
        let mut unread = 0;
        for (pid, unknown) in untied {
            let env = if !self.look.by_marker {
                None
            } else if late() {
                unread += 1;
                if !self.look.late() {
                    continue;
                }
                None
            } else {
                Some(table.env(pid, &[MARKER]))
            };
            if let Some(e) = marked(&self.look, &self.boot, &self.named, &l, pid, env, unknown, &mut notes) {
                self.take(e, merge.get(&pid).copied());
            }
        }
        if unread > 0 {
            notes.push(format!("{CUT}: {unread} processes nothing structural ties were not looked at for a marker"));
        }
        if let Some((sigs, due)) = give {
            self.signal_until(table, sigs, due);
        }
        for why in notes {
            self.note(why);
        }
    }

    /// An entry a scan found: a new one, or what it proves of `existing` (a held leader whose
    /// wait failed, now taken by a fact of its own; or the held leader whose start was not
    /// read, its identity now the row's), its signals had kept.
    fn take(&mut self, found: Entry, existing: Option<usize>) {
        let Some(k) = existing else {
            self.entries.push(found);
            return;
        };
        if found.state == State::Open {
            let e = &mut self.entries[k];
            e.id = found.id;
            e.placeholder = false;
            for t in found.ties.into_iter().filter(Tie::own) {
                if !e.ties.contains(&t) {
                    e.ties.push(t);
                }
            }
            if e.listed.is_empty() {
                e.listed = found.listed;
            }
            if matches!(e.state, State::Unverifiable(_)) {
                e.state = State::Open;
            }
        }
    }

    /// The entries by identity, and the held leader's own ([`Ids`]).
    fn ids(&self) -> Ids {
        let held = self.look.held.as_ref().filter(|h| h.child.held()).map(Held::pid);
        Ids {
            by_id: self.entries.iter().enumerate().map(|(k, e)| ((e.id.pid, e.id.start), k)).collect(),
            leader: held.and_then(|p| self.entries.iter().position(|e| e.held() && e.id.pid == p)),
        }
    }

    /// A held leader's entry that nothing of its own took.
    fn bare(&self, e: &Entry) -> bool {
        self.child_of(e).is_some() && !e.ties.iter().any(Tie::own)
    }

    /// The state of the held child entry `e` is judged by: its hold's, unless its wait failed
    /// and a fact of its own took it, its start known; then none, and it is judged as any
    /// process is, by its row under its identity.
    fn by_hold(&self, e: &Entry) -> Option<ChildState> {
        let c = self.child_of(e)?;
        let own = e.ties.iter().any(Tie::own) && self.look.held.as_ref().is_some_and(|h| h.start.is_some());
        match c.state() {
            ChildState::Lost if own => None,
            s => Some(s),
        }
    }

    fn note(&mut self, why: String) {
        if !self.incomplete.contains(&why) {
            self.incomplete.push(why);
        }
    }

    /// The held child of entry `e`.
    fn child_of(&self, e: &Entry) -> Option<&ChildHold> {
        self.look.held.as_ref().filter(|h| e.held() && h.pid() == e.id.pid).map(|h| &h.child)
    }

    /// One moment (6.1 step 5): `sig` to every entry still open that has not had it, one
    /// process a signal, each through [`send`]. What the close's time runs out on is
    /// `unverifiable`, and the outcome says so.
    pub fn signal(&mut self, table: &dyn Table, sig: libc::c_int) {
        self.signal_until(table, &[sig], None);
    }

    /// The same for a moment's signals `sigs`, in their order, each process given them in turn
    /// (a late look's TERM and KILL: the held leader has both before the next process has any,
    /// 6.1 step 5), yielding to the next signal (6.1.1): before each process, once `due` (when
    /// the next signal is due) has come, the rest are left as they stand, open and without
    /// them, so that the moment returns and the next signal reaches the held leader and what is
    /// known first; what was not reached has that signal, and the outcome reads it.
    pub fn signal_until(&mut self, table: &dyn Table, sigs: &[libc::c_int], due: Option<Instant>) {
        let mut missing = None;
        let mut late = false;
        for i in 0..self.entries.len() {
            let e = &self.entries[i];
            if e.state != State::Open || sigs.iter().all(|s| e.given.contains(s)) {
                continue;
            }
            if due.is_some_and(|d| Instant::now() >= d) {
                break;
            }
            for &sig in sigs {
                let e = &mut self.entries[i];
                if e.state != State::Open || e.given.contains(&sig) {
                    continue;
                }
                if self.look.late() {
                    late = true;
                    e.state = State::Unverifiable(format!("the close's time ran out before it was sent signal {sig}"));
                    break;
                }
                let result = send(table, &self.look, &self.boot, &self.named, e, sig, &mut missing);
                let entry = &mut self.entries[i];
                match result {
                    Sent::Sent => {
                        entry.sends += 1;
                        entry.given.push(sig);
                    }
                    Sent::Ended => entry.state = State::Ended,
                    Sent::Unverifiable(why) => entry.state = State::Unverifiable(why),
                    // Still there and not ended: it is `alive` at the end unless it goes.
                    Sent::Refused(_) => entry.given.push(sig),
                }
            }
        }
        if let Some(why) = missing {
            self.note(format!("the daemon's identity: {why}"));
        }
        if late {
            self.note("the close's time ran out before every signal was sent: what is listed unverifiable for it".into());
        }
    }

    /// Whether every entry that is not settled is gone: the end need not wait.
    pub fn gone(&mut self, table: &dyn Table) -> bool {
        self.gone_until(table, None)
    }

    /// The same, yielding to the next signal as [`Set::signal_until`] does: once `due` has
    /// come, what is not read yet is not known gone.
    pub fn gone_until(&mut self, table: &dyn Table, due: Option<Instant>) -> bool {
        let mut all = true;
        for i in 0..self.entries.len() {
            if self.entries[i].state != State::Open {
                continue;
            }
            if due.is_some_and(|d| Instant::now() >= d) {
                return false;
            }
            let released = self.by_hold(&self.entries[i]);
            let e = &mut self.entries[i];
            match released {
                Some(ChildState::Reaped) => {
                    e.state = State::Ended;
                    continue;
                }
                Some(ChildState::Lost) => {
                    e.state = State::Unverifiable(LOST.into());
                    continue;
                }
                _ => {}
            }
            // Past the close's deadline nothing more is read: what is still open is shown
            // unverifiable, with why.
            if self.look.late() {
                e.state = State::Unverifiable(LATE_END.into());
                continue;
            }
            match table.row(e.id.pid) {
                Ok(Some(r)) if !r.exited && (r.start == e.id.start || released.is_some()) => all = false,
                Ok(_) => e.state = State::Ended,
                Err(_) => all = false,
            }
        }
        all
    }

    /// The outcome: the three lists, and `incomplete`.
    /// The outcome this set has if what acts on it is never heard of again (6.0, B4: written
    /// before its first signal): an open entry `unverifiable` with `why`, the others as they
    /// stand. Nothing is read.
    pub fn interrupted(&self, why: &str) -> CloseOutcome {
        let mut out = CloseOutcome { incomplete: self.incomplete.clone(), ..CloseOutcome::default() };
        for e in &self.entries {
            match &e.state {
                State::Ended => out.ended.push(e.process(None)),
                State::Unverifiable(w) => out.unverifiable.push(e.process(Some(w.clone()))),
                State::Open => out.unverifiable.push(e.process(Some(why.to_string()))),
            }
        }
        out
    }

    pub fn outcome(&self, table: &dyn Table) -> CloseOutcome {
        let mut out = CloseOutcome { incomplete: self.incomplete.clone(), ..CloseOutcome::default() };
        for e in &self.entries {
            match &e.state {
                State::Ended => out.ended.push(e.process(None)),
                State::Unverifiable(why) => out.unverifiable.push(e.process(Some(why.clone()))),
                State::Open => match self.by_hold(e) {
                    Some(ChildState::Reaped) => out.ended.push(e.process(None)),
                    Some(ChildState::Lost) => out.unverifiable.push(e.process(Some(LOST.into()))),
                    _ if self.look.late() => out.unverifiable.push(e.process(Some(LATE_END.into()))),
                    by => match table.row(e.id.pid) {
                        Ok(Some(r)) if !r.exited && (r.start == e.id.start || by.is_some()) => out.alive.push(e.process(None)),
                        Ok(_) => out.ended.push(e.process(None)),
                        Err(x) => out.unverifiable.push(e.process(Some(format!("it cannot be read: {x}")))),
                    },
                },
            }
        }
        out
    }

    /// What a later read takes beside this set (a close asked while the end of 2.8 runs,
    /// 6.1): its entries not here yet, by identity, and what it could not read. An entry
    /// here that was `unverifiable` and that the later read proves is open again, its
    /// signals had kept: the later read's proof is read afresh, never the earlier doubt.
    /// From then on this set is looked for by the later read's look, and by the daemon both
    /// reads named: one that differs between them names none; a later read that listed
    /// nothing, or could not name it, leaves what an earlier read named ([`Named`]).
    pub fn join(&mut self, later: Set) {
        let mut ids = self.ids();
        for e in later.entries {
            let Some(k) = ids.of(&self.entries, e.id.pid, e.id.start, e.held()) else {
                ids.by_id.insert((e.id.pid, e.id.start), self.entries.len());
                self.entries.push(e);
                continue;
            };
            let mine = &mut self.entries[k];
            for t in e.ties {
                if !mine.ties.contains(&t) {
                    mine.ties.push(t);
                }
            }
            if mine.listed.is_empty() {
                mine.listed = e.listed;
            }
            // Proved by the later read: what its identity knows completes what this one does not
            // (a placeholder's start, a boot a read that failed knew none of), and never replaces
            // what this one read.
            if e.state == State::Open {
                if mine.placeholder && !e.placeholder {
                    mine.id.start = e.id.start;
                    mine.placeholder = false;
                    ids.by_id.insert((mine.id.pid, mine.id.start), k);
                }
                if mine.id.boot.is_empty() {
                    mine.id.boot = e.id.boot;
                }
                if matches!(mine.state, State::Unverifiable(_)) {
                    mine.state = State::Open;
                }
            }
        }
        for why in later.incomplete {
            self.note(why);
        }
        if self.boot.is_empty() {
            self.boot = later.boot;
        }
        self.named = match (self.named.take(), later.named) {
            (Some(Ok(a)), Some(Ok(b))) if a != b => Some(Err("the daemon <data>/lock names changed between two reads".into())),
            // A later read that could not name it, or listed nothing, is no evidence that it
            // changed: what a read named stands, and each send reads it again.
            (Some(Ok(a)), _) => Some(Ok(a)),
            (mine, None) => mine,
            (_, later) => later,
        };
        self.look = later.look;
    }

    /// The entries, the held leader first.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The boot this set compares under; empty when it could not be read.
    pub fn boot(&self) -> &str {
        &self.boot
    }
}

/// A set's entries indexed once, for a scan and for a join (6.1.1): by identity, and the held
/// leader's own entry while it is held, whatever each read knew of its start (its pid is the
/// child's). Once the leader is reaped or lost, an identity is compared whole.
struct Ids {
    by_id: HashMap<(u32, u64), usize>,
    leader: Option<usize>,
}

impl Ids {
    /// Where the process `pid` started at `start` is in `entries`; `leader`: it is (or is the
    /// row of) the held leader.
    fn of(&self, entries: &[Entry], pid: u32, start: u64, leader: bool) -> Option<usize> {
        self.by_id.get(&(pid, start)).copied().or(self.leader.filter(|&k| leader && entries[k].id.pid == pid))
    }
}

/// One listing as a scan reads it ([`Table::listing`]): what it gives of each process, and the
/// rows it gives whole (the row-by-row listing's, Linux and where the whole table is refused);
/// none of [`Brief`]'s.
struct Rows {
    order: Vec<Brief>,
    whole: HashMap<u32, Row>,
}

impl Rows {
    /// The table listed once, no row of it begun past `until`.
    fn of(table: &dyn Table, until: Option<Instant>) -> std::io::Result<Rows> {
        let rows = match table.listing(until)? {
            Listed::Whole(order) => return Ok(Rows { order, whole: HashMap::new() }),
            Listed::Rows(rows) => rows,
        };
        Ok(Rows { order: rows.iter().map(Brief::from).collect(), whole: rows.into_iter().map(|r| (r.pid, r)).collect() })
    }
}

/// The steps of a scan ([`Set::scan`]).
#[derive(Clone, Copy)]
enum Step {
    Tree,
    Group,
    Rest,
}

/// One listing and what its admissions share: what it gives of each process, by pid and in
/// its order; each process's row whole, the listing's or read in this scan; the children of
/// each pid in it; where a parent chain stops short of the daemon (the launch's own sidecar,
/// the held leader while it is held); the recorded commands' sessions whose leader is the same
/// process in it, and those whose leader is gone or has exited (decision 145: their members
/// are shown, never signalled; a leader's pid with another start is neither); and what each
/// child's link to the harness gave.
struct Listing {
    order: Vec<Brief>,
    by_pid: HashMap<u32, Brief>,
    rows: HashMap<u32, Row>,
    children: HashMap<u32, Vec<u32>>,
    stops: Vec<u32>,
    live_sessions: Vec<u32>,
    lost: Vec<u32>,
    edges: HashMap<u32, Result<bool, String>>,
}

impl Listing {
    fn new(rows: Rows, look: &Look, boot: &str, live: Option<&Live>) -> Listing {
        let by_pid: HashMap<u32, Brief> = rows.order.iter().map(|r| (r.pid, r.clone())).collect();
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for r in rows.order.iter().filter(|r| r.parent != r.pid) {
            children.entry(r.parent).or_default().push(r.pid);
        }
        let mut stops = look.within.clone();
        stops.extend(live.map(Live::pid));
        let (mut live_sessions, mut lost) = (Vec::new(), Vec::new());
        for r in look.sessions.iter().filter(|r| r.boot == boot) {
            match by_pid.get(&r.sid) {
                Some(l) if l.start == r.leader && !l.exited => live_sessions.push(r.sid),
                Some(l) if l.start == r.leader => lost.push(r.sid),
                Some(_) => {}
                None => lost.push(r.sid),
            }
        }
        Listing { order: rows.order, by_pid, rows: rows.whole, children, stops, live_sessions, lost, edges: HashMap::new() }
    }

    /// `top` and, with `tree`, what stands under it in this listing, nearest first: the order
    /// of the walk, nothing read (another account's rows walked through, never taken).
    fn below(&self, top: u32, tree: bool) -> Vec<u32> {
        let mut out = vec![top];
        if !tree {
            return out;
        }
        let mut seen: std::collections::HashSet<u32> = out.iter().copied().collect();
        let mut i = 0;
        while i < out.len() {
            for &c in self.children.get(&out[i]).into_iter().flatten() {
                if seen.insert(c) {
                    out.push(c);
                }
            }
            i += 1;
        }
        out
    }

    /// The row of `pid` whole: the listing's, or read now as the same process (its start in
    /// the listing) of this account; none when it is gone or its pid names another process.
    fn row(&mut self, table: &dyn Table, pid: u32, notes: &mut Vec<String>) -> Option<Row> {
        if let Some(r) = self.rows.get(&pid) {
            return Some(r.clone());
        }
        let start = self.by_pid.get(&pid)?.start;
        match table.row(pid) {
            Ok(Some(r)) if r.start == start && r.mine => {
                self.rows.insert(pid, r.clone());
                Some(r)
            }
            Ok(_) => None,
            Err(e) => {
                notes.push(format!("process {pid} could not be read: {e}"));
                None
            }
        }
    }
}

/// What the admission makes of a row.
enum Admitted {
    /// Its entry: open, or shown and never signalled, with why.
    Entry(Entry),
    /// Nothing structural ties it: its marker is asked last ([`marked`]); why its chain to the
    /// harness is not known, if it is not.
    Untied(Option<String>),
    /// It is not the set's: the acting process, one that exited or is gone, the daemon and
    /// what stands under it.
    Out,
    /// This look's bound came before it was proved, the close's time still running: no entry,
    /// so the next moment's scan reads it (only the close's deadline makes one `unverifiable`
    /// for lack of time).
    Unread,
}

/// What row `pid` of a listing is to the set (6.0, A1, A2; 6.1 step 6): **the one admission of
/// the scan and of every later moment's**, for what is structural. Out when it is not the
/// set's: the acting process, one that exited, the daemon and what stands under it (judged on
/// its row of this listing, whatever a later read shows). Else its entry: taken by what the
/// held leader ties while it is held (its tree, its session, its group) and by a recorded
/// command's live session, none of them ever asked for an environment; open, or
/// `unverifiable` with why when whether it stands under the daemon is not known (the held
/// child alone is exempt: the sidecar made it). Untied when nothing of that ties it, its
/// marker asked last. Its row is read whole first (macOS: the whole table's listing gives no
/// session), as the same process of this account.
#[allow(clippy::too_many_arguments)]
fn admit(look: &Look, boot: &str, named: &Named, table: &dyn Table, l: &mut Listing, live: Option<&Live>, pid: u32, until: Option<Instant>, notes: &mut Vec<String>) -> Admitted {
    let leader_row = live.is_some_and(|lv| lv.pid() == pid);
    let Some(b) = l.by_pid.get(&pid).cloned() else { return Admitted::Out };
    if !b.mine || pid == look.me || (b.exited && !leader_row) {
        return Admitted::Out;
    }
    // The daemon and what stands under it: in no set and in no list, whatever ties it.
    let daemon = against(&l.by_pid, &b, named, boot, &l.stops);
    if daemon == Against::Daemon {
        return Admitted::Out;
    }
    let Some(r) = l.row(table, pid, notes) else { return Admitted::Out };
    if r.exited && !leader_row {
        return Admitted::Out;
    }
    let mut ties = Vec::new();
    let mut unknown = None;
    if let (Some(h), Some(lv)) = (&look.held, live) {
        if leader_row {
            ties.push(Tie::Held);
        } else {
            if h.tree {
                match under(&l.by_pid, table, &mut l.edges, pid, lv, h.start, until) {
                    Ok(true) => ties.push(Tie::Parent),
                    Ok(false) => {}
                    Err(why) if why == LATE && !look.late() => return Admitted::Unread,
                    Err(why) if why == FOREIGN || why == GONE => return Admitted::Out,
                    Err(why) => unknown = Some(format!("whether it is under the harness could not be read: {why}")),
                }
            }
            if h.session && r.session == lv.pid() {
                ties.push(Tie::Session);
            }
            if h.group && r.group == lv.pid() {
                ties.push(Tie::Group);
            }
        }
    }
    if l.live_sessions.contains(&r.session) {
        ties.push(Tie::Command(r.session));
    }
    if ties.is_empty() {
        return Admitted::Untied(unknown);
    }
    let id = Identity { pid, start: r.start, boot: boot.to_string() };
    let (first, more) = (ties[0].clone(), ties[1..].to_vec());
    Admitted::Entry(match daemon {
        _ if leader_row => Entry::open(id, first, more, String::new()),
        Against::Unknown(why) => Entry::unverifiable(id, ties, String::new(), why),
        _ => Entry::open(id, first, more, String::new()),
    })
}

/// What row `pid`, which nothing structural ties ([`Admitted::Untied`]), is to the set by what
/// one complete read of its environment shows (`env`; none: not read): our marker admits it
/// (R2), open or `unverifiable` as the admission says. Else a recorded command's session whose
/// shell is gone, and a parent chain that could not be read to its end (`unknown`), are shown,
/// never signalled.
#[allow(clippy::too_many_arguments)]
fn marked(look: &Look, boot: &str, named: &Named, l: &Listing, pid: u32, env: Option<Env>, unknown: Option<String>, notes: &mut Vec<String>) -> Option<Entry> {
    let (b, r) = (l.by_pid.get(&pid)?, l.rows.get(&pid)?);
    let id = Identity { pid, start: r.start, boot: boot.to_string() };
    let (ties, listed) = match &env {
        Some(env) => {
            if let Env::Failed(e) = env {
                notes.push(format!("process {pid} could not be looked at for a marker: {e}"));
            }
            admits(look, env)
        }
        None => (Vec::new(), String::new()),
    };
    if ties.is_empty() {
        return if l.lost.contains(&r.session) {
            Some(Entry::unverifiable(id, Vec::new(), listed, "could not be confirmed as this agent's: its recorded command's shell is gone".into()))
        } else {
            unknown.map(|why| Entry::unverifiable(id, Vec::new(), listed, why))
        };
    }
    let (first, more) = (ties[0].clone(), ties[1..].to_vec());
    Some(match against(&l.by_pid, b, named, boot, &l.stops) {
        Against::Unknown(why) => Entry::unverifiable(id, ties, listed, why),
        _ => Entry::open(id, first, more, listed),
    })
}

/// Whether the listed process `pid` stands under the held leader `top` (had [`Live`], its
/// start `top_start`): each link the parent as read with its child, that is the parent read
/// again, then the child read again with the same start and still that parent. `edges`
/// keeps what each child's link gave. A read that failed, a parent whose row the listing does
/// not show, or a chain longer than its bound, is no answer: why (unknown is never absent). A
/// process that started before the leader cannot stand under it, and nothing below it can
/// reach the leader through it (an ancestor never started after its child).
fn under(by_pid: &HashMap<u32, Brief>, table: &dyn Table, edges: &mut HashMap<u32, Result<bool, String>>, pid: u32, top: &Live, top_start: Option<u64>, by: Option<Instant>) -> Result<bool, String> {
    let Some(mut x) = by_pid.get(&pid) else { return Ok(false) };
    let late = || by.is_some_and(|b| Instant::now() >= b);
    for _ in 0..STEPS {
        if top_start.is_some_and(|t| x.start < t) {
            return Ok(false);
        }
        let y = x.parent;
        if y <= 1 {
            return Ok(false);
        }
        let leader = y == top.pid();
        let want = if leader { top_start } else { by_pid.get(&y).map(|r| r.start) };
        let Some(want) = want.or(leader.then_some(0)) else { return Err(format!("its ancestor {y} is not in the listing")) };
        let known = !leader || top_start.is_some();
        let child = x.clone();
        let edge = edges
            .entry(x.pid)
            .or_insert_with(|| {
                if late() {
                    return Err(LATE.into());
                }
                match table.row(y) {
                    Ok(Some(r)) if !r.exited && (!known || r.start == want) => {}
                    Ok(_) => return Ok(false),
                    Err(e) => return Err(format!("an ancestor cannot be read: {e}")),
                }
                if late() {
                    return Err(LATE.into());
                }
                match table.row(child.pid) {
                    // The candidate itself shown another account's: final (A2), whatever else
                    // would take it. An ancestor's row of another account is walked through.
                    Ok(Some(r)) if child.pid == pid && !r.mine && r.start == child.start => Err(FOREIGN.into()),
                    // The candidate's pid names another process now, or none: the row listed is
                    // gone, and nothing is read of what has its pid.
                    Ok(Some(r)) if child.pid == pid && r.start != child.start => Err(GONE.into()),
                    Ok(None) if child.pid == pid => Err(GONE.into()),
                    Ok(Some(r)) => Ok(!r.exited && r.start == child.start && r.parent == y),
                    Ok(None) => Ok(false),
                    Err(e) => Err(format!("a process of the chain cannot be read again: {e}")),
                }
            })
            .clone();
        // What the candidate's own read gave is its alone: for a process below it, a link
        // through a process read as another account's is not known.
        let edge = match edge {
            Err(why) if why == FOREIGN && x.pid != pid => Err(format!("its ancestor {} was read as another account's", x.pid)),
            Err(why) if why == GONE && x.pid != pid => Ok(false),
            edge => edge,
        };
        if !edge? {
            return Ok(false);
        }
        if leader {
            return Ok(true);
        }
        let Some(next) = by_pid.get(&y) else { return Err(format!("its ancestor {y} is not in the listing")) };
        x = next;
    }
    Err(format!("its ancestors go on beyond {STEPS} links"))
}
