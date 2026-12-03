//! Rule A's set and its one send (sidecar.md 6.0): the processes an execution may signal,
//! each taken by a fact read when it was true, built from one read of the table with what
//! item 2 drops, and signalled one by one, each after its identity and what it was taken by
//! are read again. The outcome is the three lists and `incomplete`.
//!
//! [`send`] is the only place of this crate and the daemon's that signals a process the
//! caller does not hold as a child. A held child is signalled through its hold alone
//! ([`Table::signal_child`]). **No group is ever a target** (A5).

use std::collections::HashMap;

use crate::launch::MARKER;
use crate::protocol::{CloseOutcome, Process};

use super::table::{Identity, NoHold, Row, Table, Var};

/// An ancestor walk goes no further than this.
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

/// The leader the reader holds unreaped, and which of its ties are asked.
#[derive(Clone, Debug)]
pub struct Held {
    pub pid: u32,
    /// Its start, as read when it was started; none when it could not be read.
    pub start: Option<u64>,
    /// The parent chain down from it is asked: it lives (6.1 step 3).
    pub tree: bool,
    /// Its session is asked: it is held, so the number is its pid.
    pub session: bool,
    /// Its group is asked (2.8): it is held, so the number is its pid.
    pub group: bool,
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
    /// The daemon as `<data>/lock` names it; why not, when that could not be read: then only
    /// a held child is signalled, the rest is `unverifiable`, the outcome `incomplete`.
    pub daemon: Result<Identity, String>,
    /// The launch's own sidecar and harness: an ancestor walk (A2) stops below them.
    pub within: Vec<u32>,
    pub held: Option<Held>,
    /// The exact values of [`MARKER`] that are this set's; any other readable value of it is
    /// another start's, and evidence against (A2).
    pub markers: Vec<String>,
    /// Whether the markers (and the second marker) take a process into the set, here and at
    /// each later moment. Not in 2.8, which runs no marker sweep: there they only drop.
    pub by_marker: bool,
    /// The second marker, `(name, value)` (6.2).
    pub second: Option<(String, String)>,
    pub sessions: Vec<Recorded>,
}

/// Where an entry stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum State {
    /// To be signalled (again) at the next moment.
    Open,
    Ended,
    Unverifiable(String),
}

/// A process of the set: its identity and its ties.
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: Identity,
    pub ties: Vec<Tie>,
    /// As it is listed: `name=value` of the marker it was found by, or empty.
    pub listed: String,
    state: State,
    /// Signals sent to it.
    pub sends: u32,
}

impl Entry {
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

/// The one send (A3): to the process `id` names, after its identity is read again through
/// a hold taken before the read; never the acting process (`me`), never the daemon, and
/// nothing when the daemon's identity is not known. `also` is what the caller reads again of
/// the candidate (its ties, A2) on the row just read.
pub fn send(table: &dyn Table, me: u32, daemon: Result<&Identity, &str>, boot: &str, id: &Identity, also: impl FnOnce(&Row) -> Result<(), String>, sig: libc::c_int) -> Sent {
    if id.pid == me || id.pid <= 1 {
        return Sent::Unverifiable("it is the process that acts".into());
    }
    if id.boot != boot {
        return Sent::Ended;
    }
    let daemon = match daemon {
        Ok(d) => d,
        Err(why) => return Sent::Unverifiable(format!("the daemon is not named: {why}")),
    };
    if daemon == id {
        return Sent::Unverifiable("it is the daemon".into());
    }
    let hold = match table.hold(id.pid) {
        Ok(h) => h,
        Err(NoHold::Gone) => return Sent::Ended,
        Err(NoHold::NoDescriptor) => return Sent::Unverifiable("the system gives no pid descriptor".into()),
        Err(NoHold::Failed(e)) => return Sent::Unverifiable(format!("it cannot be held: {e}")),
    };
    let row = match table.row(id.pid) {
        Ok(Some(r)) if !r.exited => r,
        Ok(_) => return Sent::Ended,
        Err(e) => return Sent::Unverifiable(format!("it cannot be read again: {e}")),
    };
    if row.start != id.start {
        return Sent::Unverifiable("its pid names another process now".into());
    }
    if !row.mine {
        return Sent::Unverifiable("it is not this account's".into());
    }
    if let Err(why) = also(&row) {
        return Sent::Unverifiable(why);
    }
    match table.signal(&hold, sig) {
        Ok(true) => Sent::Sent,
        Ok(false) => Sent::Ended,
        Err(e) => Sent::Refused(e.to_string()),
    }
}

/// The processes an execution signals.
#[derive(Clone, Debug)]
pub struct Set {
    look: Look,
    /// The boot of the read; empty when it could not be read (nothing compares).
    boot: String,
    pub entries: Vec<Entry>,
    /// What it needed and could not read, by name.
    pub incomplete: Vec<String>,
}

/// Why `pid`, or one of its ancestors as `rows` gives them, is another's (A2): another
/// start's marker, or the daemon. The walk stops below the launch's own sidecar and harness.
fn against(table: &dyn Table, look: &Look, boot: &str, pid: u32, row_of: &dyn Fn(u32) -> Option<Row>) -> Option<String> {
    let mut p = pid;
    for step in 0..STEPS {
        if p <= 1 || (step > 0 && look.within.contains(&p)) {
            return None;
        }
        let row = row_of(p)?;
        let what = if step == 0 { "it" } else { "an ancestor" };
        if let Ok(d) = &look.daemon
            && d.pid == row.pid
            && d.start == row.start
            && d.boot == boot
        {
            return Some(format!("{what} is the daemon"));
        }
        if let Var::Value(v) = table.var(p, MARKER)
            && !look.markers.contains(&v)
        {
            return Some(format!("{what} shows another start's marker"));
        }
        if look.within.contains(&p) {
            return None;
        }
        p = row.parent;
    }
    None
}

impl Set {
    /// The set of one read of `table` (6.1 step 3; 6.4). Why not, when the boot or the table
    /// as a whole cannot be read: nothing compares then, and nothing but a held child may be
    /// signalled ([`Set::held_only`]).
    pub fn read(table: &dyn Table, look: Look) -> Result<Set, String> {
        let boot = table.boot().map_err(|e| format!("the boot cannot be read: {e}"))?;
        let rows = table.list().map_err(|e| format!("the processes cannot be listed: {e}"))?;
        let by_pid: HashMap<u32, Row> = rows.iter().map(|r| (r.pid, r.clone())).collect();
        let mut set = Set { look, boot, entries: Vec::new(), incomplete: Vec::new() };
        if let Err(why) = &set.look.daemon {
            set.incomplete.push(format!("the daemon's identity: {why}"));
        }
        // The recorded commands' sessions whose leader is the same process now, and those
        // whose leader is gone (decision 145: their members are shown, never signalled).
        let mut live = Vec::new();
        let mut lost = Vec::new();
        for r in &set.look.sessions {
            if r.boot != set.boot {
                continue;
            }
            match by_pid.get(&r.sid) {
                Some(l) if l.start == r.leader && !l.exited => live.push(r.sid),
                Some(_) => {}
                None => lost.push(r.sid),
            }
        }
        // The links of each parent chain read again, after the list: the same process still.
        let mut again: HashMap<u32, bool> = HashMap::new();
        let held = set.look.held.clone();
        for r in &rows {
            if r.pid == set.look.me || (r.exited && held.as_ref().is_none_or(|h| h.pid != r.pid)) {
                continue;
            }
            let mut ties = Vec::new();
            let mut listed = String::new();
            if let Some(h) = &held {
                if r.pid == h.pid {
                    ties.push(Tie::Held);
                } else {
                    if h.tree && set.under(&by_pid, table, &mut again, r.pid, h.pid) {
                        ties.push(Tie::Parent);
                    }
                    if h.session && r.session == h.pid {
                        ties.push(Tie::Session);
                    }
                    if h.group && r.group == h.pid {
                        ties.push(Tie::Group);
                    }
                }
            }
            if let Var::Value(v) = table.var(r.pid, MARKER)
                && set.look.markers.contains(&v)
            {
                listed = format!("{MARKER}={v}");
                if set.look.by_marker {
                    ties.push(Tie::Marker(v));
                }
            }
            if let Some((name, value)) = set.look.second.as_ref().filter(|_| set.look.by_marker)
                && table.var(r.pid, name) == Var::Value(value.clone())
            {
                if listed.is_empty() {
                    listed = format!("{name}={value}");
                }
                ties.push(Tie::Second);
            }
            if live.contains(&r.session) {
                ties.push(Tie::Command(r.session));
            }
            let id = Identity { pid: r.pid, start: r.start, boot: set.boot.clone() };
            if ties.is_empty() {
                if lost.contains(&r.session) && against(table, &set.look, &set.boot, r.pid, &|p| by_pid.get(&p).cloned()).is_none() {
                    let why = "could not be confirmed as this agent's: its recorded command's shell is gone".to_string();
                    set.entries.push(Entry { id, ties, listed, state: State::Unverifiable(why), sends: 0 });
                }
                continue;
            }
            let state = if ties.contains(&Tie::Held) {
                State::Open
            } else if against(table, &set.look, &set.boot, r.pid, &|p| by_pid.get(&p).cloned()).is_some() {
                // In no set and in no list.
                continue;
            } else if let Err(why) = &set.look.daemon {
                State::Unverifiable(format!("the daemon is not named: {why}"))
            } else {
                State::Open
            };
            set.entries.push(Entry { id, ties, listed, state, sends: 0 });
        }
        // The held leader first, whatever the order of the read; one that is not listed (gone
        // from the table, or its read raced) is still held.
        if let Some(h) = &held
            && !set.entries.iter().any(|e| e.id.pid == h.pid)
        {
            let id = Identity { pid: h.pid, start: h.start.unwrap_or_default(), boot: set.boot.clone() };
            set.entries.push(Entry { id, ties: vec![Tie::Held], listed: String::new(), state: State::Open, sends: 0 });
        }
        set.entries.sort_by_key(|e| !e.held());
        Ok(set)
    }

    /// When nothing could be read: the held child alone, and why (6.0, A4).
    pub fn held_only(look: Look, why: String) -> Set {
        let entries = look
            .held
            .iter()
            .map(|h| Entry { id: Identity { pid: h.pid, start: h.start.unwrap_or_default(), boot: String::new() }, ties: vec![Tie::Held], listed: String::new(), state: State::Open, sends: 0 })
            .collect();
        Set { look, boot: String::new(), entries, incomplete: vec![why] }
    }

    /// Whether `pid` stands under `top` in this read, each link read again after it.
    fn under(&self, by_pid: &HashMap<u32, Row>, table: &dyn Table, again: &mut HashMap<u32, bool>, pid: u32, top: u32) -> bool {
        let mut chain = Vec::new();
        let mut p = by_pid.get(&pid).map(|r| r.parent);
        while let Some(q) = p {
            if q == top {
                // Each link between them is still the process the list read.
                return chain.iter().all(|l: &Row| *again.entry(l.pid).or_insert_with(|| matches!(table.row(l.pid), Ok(Some(r)) if r.start == l.start && !r.exited)));
            }
            if q <= 1 || chain.len() >= STEPS {
                return false;
            }
            let Some(r) = by_pid.get(&q) else { return false };
            chain.push(r.clone());
            p = Some(r.parent);
        }
        false
    }

    /// A new scan at a moment (6.1 step 6): what carries one of the two markers and is not in
    /// the set yet, with what A2 drops dropped.
    pub fn rescan(&mut self, table: &dyn Table) {
        if self.boot.is_empty() || !self.look.by_marker {
            return;
        }
        let rows = match table.list() {
            Ok(r) => r,
            Err(e) => {
                let why = format!("the processes could not be listed at a later moment: {e}");
                if !self.incomplete.contains(&why) {
                    self.incomplete.push(why);
                }
                return;
            }
        };
        let by_pid: HashMap<u32, Row> = rows.iter().map(|r| (r.pid, r.clone())).collect();
        for r in &rows {
            if r.pid == self.look.me || r.exited || self.entries.iter().any(|e| e.id.pid == r.pid && e.id.start == r.start) {
                continue;
            }
            let mut ties = Vec::new();
            let mut listed = String::new();
            if let Var::Value(v) = table.var(r.pid, MARKER)
                && self.look.markers.contains(&v)
            {
                listed = format!("{MARKER}={v}");
                ties.push(Tie::Marker(v));
            }
            if let Some((name, value)) = &self.look.second
                && table.var(r.pid, name) == Var::Value(value.clone())
            {
                if listed.is_empty() {
                    listed = format!("{name}={value}");
                }
                ties.push(Tie::Second);
            }
            if ties.is_empty() || against(table, &self.look, &self.boot, r.pid, &|p| by_pid.get(&p).cloned()).is_some() {
                continue;
            }
            let state = match &self.look.daemon {
                Ok(_) => State::Open,
                Err(why) => State::Unverifiable(format!("the daemon is not named: {why}")),
            };
            self.entries.push(Entry { id: Identity { pid: r.pid, start: r.start, boot: self.boot.clone() }, ties, listed, state, sends: 0 });
        }
    }

    /// What is read again on the candidate before a signal, beyond its identity (A1's last
    /// paragraph): nothing of A2 against it or its ancestors as this moment gives them, and
    /// one of the facts it was taken by that are its own.
    fn recheck(&self, table: &dyn Table, e: &Entry, row: &Row) -> Result<(), String> {
        let fresh = |p: u32| table.row(p).ok().flatten();
        if let Some(why) = against(table, &self.look, &self.boot, row.pid, &fresh) {
            return Err(why);
        }
        let held = self.look.held.as_ref().map(|h| h.pid);
        let mut missing = Vec::new();
        for t in &e.ties {
            let holds = match t {
                Tie::Held | Tie::Parent => true,
                Tie::Session => Some(row.session) == held,
                Tie::Group => Some(row.group) == held,
                Tie::Command(s) => row.session == *s,
                Tie::Marker(v) => table.var(row.pid, MARKER) == Var::Value(v.clone()),
                Tie::Second => self.look.second.as_ref().is_some_and(|(n, v)| table.var(row.pid, n) == Var::Value(v.clone())),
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

    /// One moment (6.1 step 5): `sig` to every entry still open, one process a signal.
    pub fn signal(&mut self, table: &dyn Table, sig: libc::c_int) {
        for i in 0..self.entries.len() {
            if self.entries[i].state != State::Open {
                continue;
            }
            let e = self.entries[i].clone();
            let result = if e.held() {
                // Held unreaped: its pid names nothing else. One that has exited is ended.
                match table.row(e.id.pid) {
                    Ok(Some(r)) if r.exited => Sent::Ended,
                    // Reaped: never signalled after that.
                    Ok(None) => Sent::Ended,
                    _ => match table.signal_child(e.id.pid, sig) {
                        Ok(true) => Sent::Sent,
                        Ok(false) => Sent::Ended,
                        Err(x) => Sent::Refused(x.to_string()),
                    },
                }
            } else {
                let daemon = self.look.daemon.as_ref().map_err(String::as_str);
                send(table, self.look.me, daemon, &self.boot, &e.id, |row| self.recheck(table, &e, row), sig)
            };
            let entry = &mut self.entries[i];
            match result {
                Sent::Sent => entry.sends += 1,
                Sent::Ended => entry.state = State::Ended,
                Sent::Unverifiable(why) => entry.state = State::Unverifiable(why),
                // Still there and not ended: it is `alive` at the end unless it goes.
                Sent::Refused(_) => {}
            }
        }
    }

    /// Whether every entry that is not settled is gone: the end need not wait.
    pub fn gone(&mut self, table: &dyn Table) -> bool {
        let mut all = true;
        for e in self.entries.iter_mut().filter(|e| e.state == State::Open) {
            match table.row(e.id.pid) {
                Ok(Some(r)) if !r.exited && (r.start == e.id.start || e.held()) => all = false,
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
                State::Open => match table.row(e.id.pid) {
                    Ok(Some(r)) if !r.exited && (r.start == e.id.start || e.held()) => out.alive.push(e.process(None)),
                    Ok(_) => out.ended.push(e.process(None)),
                    Err(x) => out.unverifiable.push(e.process(Some(format!("it cannot be read: {x}")))),
                },
            }
        }
        out
    }

    /// What a later read takes beside this set (a close asked while the end of 2.8 runs,
    /// 6.1): its entries not here yet, by identity, and what it could not read. From then on
    /// this set is looked for by the later read's look.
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
            } else {
                self.entries.push(e);
            }
        }
        for why in later.incomplete {
            if !self.incomplete.contains(&why) {
                self.incomplete.push(why);
            }
        }
        if self.boot.is_empty() {
            self.boot = later.boot;
        }
        self.look = later.look;
    }

    /// The boot this set compares under; empty when it could not be read.
    pub fn boot(&self) -> &str {
        &self.boot
    }
}
