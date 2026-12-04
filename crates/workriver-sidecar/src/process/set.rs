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
use std::time::Instant;

use crate::launch::MARKER;
use crate::protocol::{CloseOutcome, Process};

use super::{ChildHold, ChildState, Live};
use super::table::{Env, Identity, LATE, NoHold, Row, Table};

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
    /// The second marker (6.2).
    Second,
    /// The session of a recorded command, its leader the same process at the read.
    Command(u32),
}

impl Tie {
    /// A fact of the process's own, which it shows whoever holds what: its marker, the second
    /// marker, its recorded command's session. Not the held child, nor what the held leader's
    /// pid gave (its tree, session, group), which are facts only while it is held.
    fn own(&self) -> bool {
        matches!(self, Tie::Marker(_) | Tie::Second | Tie::Command(_))
    }

    /// A fact an environment showed: the only ties for which one is read (R2).
    fn shown(&self) -> bool {
        matches!(self, Tie::Marker(_) | Tie::Second)
    }
}

/// Where the daemon's identity is read (6.0, A2: at the scan and again before each send),
/// never kept from an earlier read.
#[derive(Clone)]
pub struct Daemon(Arc<dyn Fn() -> Result<Identity, String> + Send + Sync>);

impl Daemon {
    /// Read by `read` each time it is asked.
    pub fn read(read: impl Fn() -> Result<Identity, String> + Send + Sync + 'static) -> Daemon {
        Daemon(Arc::new(read))
    }

    /// The same answer each time (a test's).
    pub fn fixed(answer: Result<Identity, String>) -> Daemon {
        Daemon::read(move || answer.clone())
    }

    /// The daemon as it is named now.
    pub fn now(&self) -> Result<Identity, String> {
        (self.0)()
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
    /// Whether the markers (and the second marker) take a process nothing structural ties,
    /// here and at each later moment. Not in 2.8, which runs no marker sweep.
    pub by_marker: bool,
    /// The second marker, `(name, value)` (6.2).
    pub second: Option<(String, String)>,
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

/// Where an entry stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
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
        Entry { id, ties, listed, state: State::Open, sends: 0, given: Vec::new() }
    }

    /// An entry shown and never signalled, and why.
    fn unverifiable(id: Identity, ties: Vec<Tie>, listed: String, why: String) -> Entry {
        Entry { id, ties, listed, state: State::Unverifiable(why), sends: 0, given: Vec::new() }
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

    fn process(&self, why: Option<String>) -> Process {
        Process { pid: self.id.pid, start: self.id.start.to_string(), marker: self.listed.clone(), why }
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

/// The variables one read of an environment is asked for: the marker, and the second
/// marker's name when there is one (both from one read).
fn names(look: &Look) -> Vec<&str> {
    std::iter::once(MARKER).chain(look.second.as_ref().map(|(n, _)| n.as_str())).collect()
}

/// What one read of an environment admits (6.0, A1's table; R2), and how it is then listed:
/// nothing but from a complete, unambiguous read ([`Env::Values`]); there our marker, one of
/// the exact values looked for; and the second marker when the same read shows no other
/// value of our marker (the one place another start still counts).
fn admits(look: &Look, env: &Env) -> (Vec<Tie>, String) {
    let Env::Values(v) = env else { return (Vec::new(), String::new()) };
    if !look.by_marker {
        return (Vec::new(), String::new());
    }
    let marker = v.first().cloned().flatten();
    let (mut ties, mut listed) = (Vec::new(), String::new());
    if let Some(m) = marker.as_ref().filter(|m| look.markers.contains(m)) {
        listed = format!("{MARKER}={m}");
        ties.push(Tie::Marker(m.clone()));
    }
    if let Some((name, value)) = &look.second
        && v.get(1).cloned().flatten().as_ref() == Some(value)
        && marker.as_ref().is_none_or(|m| look.markers.contains(m))
    {
        if listed.is_empty() {
            listed = format!("{name}={value}");
        }
        ties.push(Tie::Second);
    }
    (ties, listed)
}

/// Whether row `r` is the daemon `d`, or stands under it in the read `by_pid` (6.0, A2): its
/// parent chain in those rows reaches the daemon before it reaches the launch's own sidecar,
/// the held leader while it is held (`stops`), or init. Nothing is read: a process enters no
/// subtree after its start (it is only ever given to init), so what this read shows of the
/// identity stands. None: the chain in the rows does not end.
fn under_daemon(by_pid: &HashMap<u32, Row>, r: &Row, d: &Identity, boot: &str, stops: &[u32]) -> Option<bool> {
    if d.boot != boot {
        // An identity under another boot names nothing.
        return Some(false);
    }
    let mut x = r;
    for _ in 0..=by_pid.len() {
        if x.pid == d.pid && x.start == d.start {
            return Some(true);
        }
        let p = x.parent;
        if p <= 1 || stops.contains(&p) {
            return Some(false);
        }
        match by_pid.get(&p) {
            Some(next) => x = next,
            None => return Some(false),
        }
    }
    None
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
            Tie::Held | Tie::Parent => true,
            Tie::Session => Some(row.session) == held,
            Tie::Group => Some(row.group) == held,
            Tie::Command(s) => row.session == *s,
            Tie::Marker(_) | Tie::Second => shown.contains(t),
        };
        if holds {
            return Ok(());
        }
        missing.push(match t {
            Tie::Session | Tie::Command(_) => "its session",
            Tie::Group => "its group",
            Tie::Marker(_) => "its marker",
            Tie::Second => "its second marker",
            Tie::Held | Tie::Parent => "",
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
/// it): the held child is the one its tie names, the proof the entry's own ties.
pub(super) fn send(table: &dyn Table, look: &Look, boot: &str, named: Option<&Identity>, e: &Entry, sig: libc::c_int, missing: &mut Option<String>) -> Sent {
    let id = &e.id;
    if id.pid == look.me || id.pid <= 1 {
        return Sent::Unverifiable("it is the process that acts".into());
    }
    let mut child = look.held.as_ref().filter(|h| e.held() && h.pid() == id.pid);
    let mut ties = e.ties.clone();
    if look.late() {
        return Sent::Unverifiable(LATE.into());
    }
    let named_now = match look.daemon.now() {
        Ok(d) if d == *id => return Sent::Unverifiable("it is the daemon".into()),
        Ok(d) if Some(&d) == named => None,
        Ok(_) => Some("the daemon <data>/lock names is not the one the read named".to_string()),
        Err(why) => Some(why),
    };
    if let Some(why) = &named_now {
        *missing = Some(why.clone());
        if child.is_none() {
            return Sent::Unverifiable(format!("the daemon is not named: {why}"));
        }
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
        Some(table.env(id.pid, &names(look)))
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

/// Said of what was still open when the close's time ran out, not read again.
const LATE_END: &str = "the close's time ran out before it was seen ended";

/// Said of a held child whose wait failed.
const LOST: &str = "its exit could not be observed: a wait for it failed";

/// Said of what the read's own rows give no end of a parent chain for.
const ENDLESS: &str = "its parent chain in the read does not end";

/// The processes an execution signals.
#[derive(Clone, Debug)]
pub struct Set {
    look: Look,
    /// The boot of the read; empty when it could not be read (nothing compares).
    boot: String,
    /// The daemon as the read named it: what it excluded by, and what each send must read
    /// again; why not, when it could not be read.
    named: Result<Identity, String>,
    pub(crate) entries: Vec<Entry>,
    /// What it needed and could not read, by name.
    pub incomplete: Vec<String>,
}

impl Set {
    /// The set of one read of `table` (6.1 step 3; 6.4). Why not, when the boot or the table
    /// as a whole cannot be read: nothing compares then, and nothing but a held child may be
    /// signalled ([`Set::held_only`]).
    pub fn read(table: &dyn Table, look: Look) -> Result<Set, String> {
        if look.late() {
            return Err(format!("{LATE}: the processes were not listed"));
        }
        let boot = table.boot().map_err(|e| format!("the boot cannot be read: {e}"))?;
        if look.late() {
            return Err(format!("{LATE}: the processes were not listed"));
        }
        let rows = table.list(look.by).map_err(|e| format!("the processes cannot be listed: {e}"))?;
        let by_pid: HashMap<u32, Row> = rows.iter().map(|r| (r.pid, r.clone())).collect();
        // The daemon, asked for only while time remains (a listing may have taken it all).
        let named = if look.late() { Err(LATE.to_string()) } else { look.daemon.now() };
        let mut set = Set { look, boot, named, entries: Vec::new(), incomplete: Vec::new() };
        if let Err(why) = &set.named {
            set.note(format!("the daemon's identity: {why}"));
        }
        // The recorded commands' sessions whose leader is the same process now, and those
        // whose leader is gone or has exited (decision 145: their members are shown, never
        // signalled). A leader's pid with another start is neither.
        let mut live_sessions = Vec::new();
        let mut lost = Vec::new();
        for r in &set.look.sessions {
            if r.boot != set.boot {
                continue;
            }
            match by_pid.get(&r.sid) {
                Some(l) if l.start == r.leader && !l.exited => live_sessions.push(r.sid),
                Some(l) if l.start == r.leader => lost.push(r.sid),
                Some(_) => {}
                None => lost.push(r.sid),
            }
        }
        let mut edges: HashMap<u32, Result<bool, String>> = HashMap::new();
        let owned: Vec<String> = names(&set.look).into_iter().map(String::from).collect();
        let names: Vec<&str> = owned.iter().map(String::as_str).collect();
        let held = set.look.held.clone();
        // The leader's pid is a fact for this whole read, or for none of it: its lock is had
        // until every candidate is taken (no reap meanwhile).
        let live = held.as_ref().and_then(|h| h.child.live());
        let mut stops = set.look.within.clone();
        stops.extend(live.as_ref().map(Live::pid));
        let mut late = false;
        let mut looked = 0;
        for r in &rows {
            // The deadline is asked before each row's reads: past it, nothing more is read, and
            // the leader's lock is let go.
            if set.look.late() {
                break;
            }
            looked += 1;
            let leader_row = live.as_ref().is_some_and(|l| l.pid() == r.pid);
            if r.pid == set.look.me || (r.exited && !leader_row) {
                continue;
            }
            // The daemon and what stands under it: in no set and in no list, whatever ties it.
            let daemon = set.named.as_ref().ok().map(|d| under_daemon(&by_pid, r, d, &set.boot, &stops));
            if daemon == Some(Some(true)) {
                continue;
            }
            let mut ties = Vec::new();
            let mut unknown = None;
            if let (Some(h), Some(l)) = (&held, &live) {
                if leader_row {
                    ties.push(Tie::Held);
                } else {
                    if h.tree {
                        match under(&by_pid, table, &mut edges, r.pid, l, h.start, set.look.by) {
                            Ok(true) => ties.push(Tie::Parent),
                            Ok(false) => {}
                            Err(why) => unknown = Some(format!("whether it is under the harness could not be read: {why}")),
                        }
                    }
                    if h.session && r.session == l.pid() {
                        ties.push(Tie::Session);
                    }
                    if h.group && r.group == l.pid() {
                        ties.push(Tie::Group);
                    }
                }
            }
            if live_sessions.contains(&r.session) {
                ties.push(Tie::Command(r.session));
            }
            let endless = daemon == Some(None);
            let id = Identity { pid: r.pid, start: r.start, boot: set.boot.clone() };
            let mut listed = String::new();
            if ties.is_empty() {
                // Nothing structural ties it: only a complete read of its environment that
                // shows our marker, or the second marker, admits it (R2).
                if set.look.by_marker {
                    if set.look.late() {
                        late = true;
                    } else {
                        let env = table.env(r.pid, &names);
                        if let Env::Failed(e) = &env {
                            set.note(format!("process {} could not be looked at for a marker: {e}", r.pid));
                        }
                        (ties, listed) = admits(&set.look, &env);
                    }
                }
                if ties.is_empty() {
                    // A recorded command's session whose shell is gone, and a parent chain that
                    // could not be read to its end, are shown, never signalled.
                    if lost.contains(&r.session) {
                        let why = "could not be confirmed as this agent's: its recorded command's shell is gone".to_string();
                        set.entries.push(Entry::unverifiable(id, Vec::new(), listed, why));
                    } else if let Some(why) = unknown {
                        set.entries.push(Entry::unverifiable(id, Vec::new(), listed, why));
                    }
                    continue;
                }
            }
            let (first, more) = (ties[0].clone(), ties[1..].to_vec());
            set.entries.push(match &set.named {
                Err(why) if !leader_row => Entry::unverifiable(id, ties, listed, format!("the daemon is not named: {why}")),
                _ if endless && !leader_row => Entry::unverifiable(id, ties, listed, ENDLESS.into()),
                _ => Entry::open(id, first, more, listed),
            });
        }
        drop(live);
        if late {
            set.note(format!("{LATE}: what nothing structural ties was not looked at for a marker"));
        }
        if looked < rows.len() {
            set.note(format!("{LATE}: {} of the {} processes listed were not looked at", rows.len() - looked, rows.len()));
        }
        // The held leader first, whatever the order of the read; one that is not listed (gone
        // from the table, or its read raced) is still held. One no longer held is listed by
        // its hold: ended once reaped, unverifiable when its wait failed.
        if let Some(h) = &held
            && !set.entries.iter().any(|e| e.held() || (e.id.pid == h.pid() && Some(e.id.start) == h.start))
        {
            set.entries.push(Set::leader(h, set.boot.clone()));
        }
        set.entries.sort_by_key(|e| !e.held());
        Ok(set)
    }

    /// The held leader's own entry, by its hold.
    fn leader(h: &Held, boot: String) -> Entry {
        let id = Identity { pid: h.pid(), start: h.start.unwrap_or_default(), boot };
        let mut e = Entry::open(id, Tie::Held, Vec::new(), String::new());
        match h.child.state() {
            ChildState::Running | ChildState::Exited => {}
            ChildState::Reaped => e.state = State::Ended,
            ChildState::Lost => e.state = State::Unverifiable(LOST.into()),
        }
        e
    }

    /// When nothing could be read: the held child alone, and why (6.0, A4).
    pub fn held_only(look: Look, why: String) -> Set {
        let entries = look.held.iter().map(|h| Set::leader(h, String::new())).collect();
        Set { look, boot: String::new(), named: Err(why.clone()), entries, incomplete: vec![why] }
    }

    /// A new scan at a moment (6.1 step 6): what a complete read of its environment admits
    /// (R2) and is not in the set yet, what stands under the daemon the read named left out.
    pub fn rescan(&mut self, table: &dyn Table) {
        if self.boot.is_empty() || !self.look.by_marker {
            return;
        }
        if self.look.late() {
            self.note(format!("{LATE}: a later moment's processes were not listed"));
            return;
        }
        let rows = match table.list(self.look.by) {
            Ok(r) => r,
            Err(e) => {
                self.note(format!("the processes could not be listed at a later moment: {e}"));
                return;
            }
        };
        let by_pid: HashMap<u32, Row> = rows.iter().map(|r| (r.pid, r.clone())).collect();
        let owned: Vec<String> = names(&self.look).into_iter().map(String::from).collect();
        let names: Vec<&str> = owned.iter().map(String::as_str).collect();
        let held = self.look.held.clone();
        // Whether the leader's wait failed, asked before its lock is had for the scan (the
        // lock is the child's state's own).
        let lost = held.as_ref().is_some_and(|h| h.child.state() == ChildState::Lost);
        let live = held.as_ref().and_then(|h| h.child.live());
        let mut stops = self.look.within.clone();
        stops.extend(live.as_ref().map(Live::pid));
        let named = self.named.clone();
        let mut looked = 0;
        for r in &rows {
            if self.look.late() {
                break;
            }
            looked += 1;
            // What is in the set already is not looked for again; but a held leader whose wait
            // failed, taken by nothing of its own, is: a marker it shows now takes it as any
            // process (A1), never as the child it was.
            let existing = self.entries.iter().position(|e| e.id.pid == r.pid && e.id.start == r.start);
            if r.pid == self.look.me || r.exited || existing.is_some_and(|k| !(lost && self.bare(&self.entries[k]))) {
                continue;
            }
            if let Ok(d) = &named
                && under_daemon(&by_pid, r, d, &self.boot, &stops) != Some(false)
            {
                continue;
            }
            let env = table.env(r.pid, &names);
            if let Env::Failed(e) = &env {
                self.note(format!("process {} could not be looked at for a marker: {e}", r.pid));
            }
            let (ties, listed) = admits(&self.look, &env);
            let Some((first, more)) = ties.split_first().map(|(f, m)| (f.clone(), m.to_vec())) else { continue };
            let id = Identity { pid: r.pid, start: r.start, boot: self.boot.clone() };
            if let Some(k) = existing {
                if named.is_ok() {
                    let e = &mut self.entries[k];
                    e.id = id;
                    for t in ties {
                        if !e.ties.contains(&t) {
                            e.ties.push(t);
                        }
                    }
                    if e.listed.is_empty() {
                        e.listed = listed;
                    }
                    if matches!(e.state, State::Unverifiable(_)) {
                        e.state = State::Open;
                    }
                }
                continue;
            }
            self.entries.push(match &named {
                Ok(_) => Entry::open(id, first, more, listed),
                Err(why) => Entry::unverifiable(id, ties, listed, format!("the daemon is not named: {why}")),
            });
        }
        drop(live);
        if looked < rows.len() {
            self.note(format!("{LATE}: {} of the {} processes listed at a later moment were not looked at", rows.len() - looked, rows.len()));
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
        let mut missing = None;
        let mut late = false;
        for i in 0..self.entries.len() {
            let e = &self.entries[i];
            if e.state != State::Open || e.given.contains(&sig) {
                continue;
            }
            if self.look.late() {
                late = true;
                self.entries[i].state = State::Unverifiable(format!("the close's time ran out before it was sent signal {sig}"));
                continue;
            }
            let result = send(table, &self.look, &self.boot, self.named.as_ref().ok(), e, sig, &mut missing);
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
        if let Some(why) = missing {
            self.note(format!("the daemon's identity: {why}"));
        }
        if late {
            self.note("the close's time ran out before every signal was sent: what is listed unverifiable for it".into());
        }
    }

    /// Whether every entry that is not settled is gone: the end need not wait.
    pub fn gone(&mut self, table: &dyn Table) -> bool {
        let mut all = true;
        for i in 0..self.entries.len() {
            if self.entries[i].state != State::Open {
                continue;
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
    /// reads named: one that differs between them names none.
    pub fn join(&mut self, later: Set) {
        for e in later.entries {
            if let Some(mine) = self.entries.iter_mut().find(|m| m.id.pid == e.id.pid && m.id.start == e.id.start) {
                for t in e.ties {
                    if !mine.ties.contains(&t) {
                        mine.ties.push(t);
                    }
                }
                if mine.listed.is_empty() {
                    mine.listed = e.listed;
                }
                // Proved by the later read: its identity is that read's, the boot included (a
                // placeholder of a read that failed knew none).
                if e.state == State::Open {
                    mine.id = e.id;
                    if matches!(mine.state, State::Unverifiable(_)) {
                        mine.state = State::Open;
                    }
                }
            } else {
                self.entries.push(e);
            }
        }
        for why in later.incomplete {
            self.note(why);
        }
        if self.boot.is_empty() {
            self.boot = later.boot;
        }
        self.named = match (&self.named, later.named) {
            (Ok(a), Ok(b)) if *a != b => Err("the daemon <data>/lock names changed between two reads".into()),
            (_, b) => b,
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

/// Whether the listed process `pid` stands under the held leader `top` (had [`Live`], its
/// start `top_start`): each link the parent as read with its child, that is the parent read
/// again, then the child read again with the same start and still that parent. `edges`
/// keeps what each child's link gave. A read that failed, or a chain longer than its bound,
/// is no answer: why.
fn under(by_pid: &HashMap<u32, Row>, table: &dyn Table, edges: &mut HashMap<u32, Result<bool, String>>, pid: u32, top: &Live, top_start: Option<u64>, by: Option<Instant>) -> Result<bool, String> {
    let Some(mut x) = by_pid.get(&pid) else { return Ok(false) };
    let late = || by.is_some_and(|b| Instant::now() >= b);
    for _ in 0..STEPS {
        let y = x.parent;
        if y <= 1 {
            return Ok(false);
        }
        let leader = y == top.pid();
        let want = if leader { top_start } else { by_pid.get(&y).map(|r| r.start) };
        let Some(want) = want.or(leader.then_some(0)) else { return Ok(false) };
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
                    Ok(Some(r)) => Ok(!r.exited && r.start == child.start && r.parent == y),
                    Ok(None) => Ok(false),
                    Err(e) => Err(format!("a process of the chain cannot be read again: {e}")),
                }
            })
            .clone();
        if !edge? {
            return Ok(false);
        }
        if leader {
            return Ok(true);
        }
        let Some(next) = by_pid.get(&y) else { return Ok(false) };
        x = next;
    }
    Err(format!("its ancestors go on beyond {STEPS} links"))
}
