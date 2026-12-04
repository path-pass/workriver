//! Rule A's set and its one send (sidecar.md 6.0): the processes an execution may signal,
//! each taken by a fact read when it was true, built from one read of the table with what
//! item 2 drops, and signalled one by one, each after its identity and what it was taken by
//! are read again. The outcome is the three lists and `incomplete`.
//!
//! [`send`] is the only place of this crate and the daemon's that signals a process, the held
//! child included: one order at every moment. **No group is ever a target** (A5).

use std::collections::HashMap;
use std::sync::Arc;

use crate::launch::MARKER;
use crate::protocol::{CloseOutcome, Process};

use super::ChildHold;
use super::table::{Env, Identity, NoHold, Row, Table, Var};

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

/// Where the daemon's identity is read (6.0, A2: "at the scan and again at each of its
/// moments"): asked again before every send, never kept from an earlier read.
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

/// The leader the reader holds unreaped, and which of its ties are asked.
#[derive(Clone, Debug)]
pub struct Held {
    /// The child, and whether its pid is still its own.
    pub child: ChildHold,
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
    pub daemon: Daemon,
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
    /// The signals it has had: each moment's signal reaches a process once (6.1).
    given: Vec<libc::c_int>,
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

/// What a walk from a candidate up to the launch's own processes found (6.0, A2).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Walk {
    /// Nothing speaks against it; its row and its environment as the walk read them, the
    /// environment between two reads of the row that give the same process.
    Clear(Row, Env),
    /// It, or an ancestor, is another's: in no set.
    Against(String),
    /// It is gone, or its pid names another process now.
    Gone,
    /// It changed under the read: its pid now names another start.
    Other,
    /// The walk could not be finished: a read failed, or it went on too long. Never
    /// permission.
    Unfinished(String),
    /// A link or an ancestor moved while it was read: the walk may be tried again.
    Moved(String),
}

/// The variables one read of an environment is asked for: the marker, and the second
/// marker's name when there is one (both from one image).
fn names(look: &Look) -> Vec<&str> {
    std::iter::once(MARKER).chain(look.second.as_ref().map(|(n, _)| n.as_str())).collect()
}

/// The walk of A2 from `id` up, each process read with its environment between two reads of
/// its row, each link read as the parent between two reads of its child, until the
/// launch's own sidecar or harness, or init. `start`: whether `id.start` is known (a held
/// leader's may not be). What speaks against is the daemon `daemon` names (when it can be
/// read) and another start's marker.
fn walk(table: &dyn Table, look: &Look, daemon: Option<&Identity>, boot: &str, id: &Identity, start: bool) -> Walk {
    let names = names(look);
    let read = |pid: u32| table.row(pid);
    let mut row = match read(id.pid) {
        Ok(Some(r)) if !r.exited => r,
        Ok(_) => return Walk::Gone,
        Err(e) => return Walk::Unfinished(format!("it cannot be read again: {e}")),
    };
    if start && row.start != id.start {
        return Walk::Other;
    }
    if !row.mine {
        return Walk::Unfinished("it is not this account's".into());
    }
    let mut own: Option<(Row, Env)> = None;
    for step in 0..STEPS {
        let p = row.pid;
        let what = if step == 0 { "it" } else { "an ancestor" };
        let env = table.env(p, &names);
        if daemon.is_some_and(|d| d.pid == p && d.start == row.start && d.boot == boot) {
            return Walk::Against(format!("{what} is the daemon"));
        }
        if let Var::Value(v) = env.var(0)
            && !look.markers.contains(&v)
        {
            return Walk::Against(format!("{what} shows another start's marker"));
        }
        let q = row.parent;
        // Above the launch's own sidecar or harness, or init, nothing more is asked: the
        // environment is bound to this process by one more read of its row.
        let last = q <= 1 || look.within.contains(&q);
        let parent = if last {
            None
        } else {
            match read(q) {
                Ok(Some(r)) if !r.exited => Some(r),
                Ok(_) => return Walk::Moved("an ancestor went while it was read".into()),
                Err(e) => return Walk::Unfinished(format!("an ancestor cannot be read: {e}")),
            }
        };
        let back = match read(p) {
            Ok(Some(r)) if !r.exited && r.start == row.start => r,
            Ok(Some(r)) if step == 0 && !r.exited => return Walk::Other,
            Ok(_) if step == 0 => return Walk::Gone,
            Ok(_) => return Walk::Moved("an ancestor went while it was read".into()),
            Err(e) => return Walk::Unfinished(format!("{what} cannot be read again: {e}")),
        };
        if back.parent != q {
            return Walk::Moved("a link moved while it was read".into());
        }
        if step == 0 {
            own = Some((back, env));
        }
        match parent {
            None => {
                let (r, e) = own.expect("the candidate is read first");
                return Walk::Clear(r, e);
            }
            Some(r) => row = r,
        }
    }
    Walk::Unfinished(format!("its ancestors go on beyond {STEPS} links"))
}

/// How often a walk is tried while a link moves under it, and the pause between: an ancestor
/// that is exiting (one the moment just signalled) has its children given another parent by
/// the system within that time.
const TRIES: usize = 5;
const SETTLE: std::time::Duration = std::time::Duration::from_millis(10);

/// The walk, tried again while a link moves under it; still moving, it is unfinished.
fn walk_settled(table: &dyn Table, look: &Look, daemon: Option<&Identity>, boot: &str, id: &Identity, start: bool) -> Walk {
    let mut w = walk(table, look, daemon, boot, id, start);
    for _ in 1..TRIES {
        if !matches!(w, Walk::Moved(_)) {
            break;
        }
        std::thread::sleep(SETTLE);
        w = walk(table, look, daemon, boot, id, start);
    }
    w
}

/// Whether the candidate still shows one of the facts it was taken by that are its own (A1's
/// last paragraph), on the row and the one environment the walk read.
fn shows(look: &Look, ties: &[Tie], row: &Row, env: &Env) -> Result<(), String> {
    let held = look.held.as_ref().map(|h| h.pid);
    let mut missing = Vec::new();
    for t in ties {
        let holds = match t {
            Tie::Held | Tie::Parent => true,
            Tie::Session => Some(row.session) == held,
            Tie::Group => Some(row.group) == held,
            Tie::Command(s) => row.session == *s,
            Tie::Marker(v) => env.var(0) == Var::Value(v.clone()),
            Tie::Second => look.second.as_ref().is_some_and(|(_, v)| env.var(1) == Var::Value(v.clone())),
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
    if ties.is_empty() {
        return Ok(());
    }
    Err(format!("what it was taken by no longer shows: {}", missing.join(", ")))
}

/// The one send (6.0, A1's last paragraph, A2, A3), the same at every moment, in one order:
/// never the acting process; the daemon named again, and with none named nothing but the
/// held child is sent to (`missing` says why); the hold (Linux: the pid descriptor, before
/// anything is read); the walk of A2 with each process's environment read once, a walk that
/// cannot be finished no permission; what it was taken by (`ties`); and last, adjacent to
/// the signal, its identity, or for the held child (`child`) whether it is still held, under
/// the lock every reap takes.
pub fn send(table: &dyn Table, look: &Look, boot: &str, id: &Identity, child: Option<(&ChildHold, bool)>, ties: &[Tie], sig: libc::c_int, missing: &mut Option<String>) -> Sent {
    if id.pid == look.me || id.pid <= 1 {
        return Sent::Unverifiable("it is the process that acts".into());
    }
    if id.boot != boot {
        return Sent::Ended;
    }
    let daemon = look.daemon.now();
    let daemon = match &daemon {
        Ok(d) if d == id => return Sent::Unverifiable("it is the daemon".into()),
        Ok(d) => Some(d),
        Err(why) => {
            *missing = Some(why.clone());
            if child.is_none() {
                return Sent::Unverifiable(format!("the daemon is not named: {why}"));
            }
            None
        }
    };
    if child.is_some_and(|(c, _)| !c.held()) {
        return Sent::Ended;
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
    let start = child.is_none_or(|(_, known)| known);
    let (row, env) = match walk_settled(table, look, daemon, boot, id, start) {
        Walk::Clear(r, e) => (r, e),
        Walk::Gone => return Sent::Ended,
        Walk::Other => return Sent::Unverifiable("its pid names another process now".into()),
        Walk::Against(why) | Walk::Unfinished(why) | Walk::Moved(why) => return Sent::Unverifiable(why),
    };
    if let Err(why) = shows(look, ties, &row, &env) {
        return Sent::Unverifiable(why);
    }
    let result = match (child, hold) {
        (Some((c, _)), _) => {
            // Under the lock every reap takes: a child reaped meanwhile is never sent to.
            let state = c.lock();
            if *state != super::ChildState::Running {
                return Sent::Ended;
            }
            table.signal_child(id.pid, sig)
        }
        (None, Some(hold)) => {
            match table.row(id.pid) {
                Ok(Some(r)) if !r.exited && r.start == id.start && r.mine => {}
                Ok(Some(r)) if !r.exited && r.start != id.start => return Sent::Unverifiable("its pid names another process now".into()),
                Ok(Some(r)) if !r.exited => return Sent::Unverifiable("it is not this account's".into()),
                Ok(_) => return Sent::Ended,
                Err(e) => return Sent::Unverifiable(format!("it cannot be read again: {e}")),
            }
            table.signal(&hold, sig)
        }
        (None, None) => unreachable!("a hold is taken for every process that is not a held child"),
    };
    match result {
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

impl Set {
    /// The set of one read of `table` (6.1 step 3; 6.4). Why not, when the boot or the table
    /// as a whole cannot be read: nothing compares then, and nothing but a held child may be
    /// signalled ([`Set::held_only`]).
    pub fn read(table: &dyn Table, look: Look) -> Result<Set, String> {
        let boot = table.boot().map_err(|e| format!("the boot cannot be read: {e}"))?;
        let rows = table.list().map_err(|e| format!("the processes cannot be listed: {e}"))?;
        let by_pid: HashMap<u32, Row> = rows.iter().map(|r| (r.pid, r.clone())).collect();
        let mut set = Set { look, boot, entries: Vec::new(), incomplete: Vec::new() };
        let daemon = set.look.daemon.now();
        if let Err(why) = &daemon {
            set.incomplete.push(format!("the daemon's identity: {why}"));
        }
        // The recorded commands' sessions whose leader is the same process now, and those
        // whose leader is gone or has exited (decision 145: their members are shown, never
        // signalled). A leader's pid with another start is neither.
        let mut live = Vec::new();
        let mut lost = Vec::new();
        for r in &set.look.sessions {
            if r.boot != set.boot {
                continue;
            }
            match by_pid.get(&r.sid) {
                Some(l) if l.start == r.leader && !l.exited => live.push(r.sid),
                Some(l) if l.start == r.leader => lost.push(r.sid),
                Some(_) => {}
                None => lost.push(r.sid),
            }
        }
        let mut edges: HashMap<u32, bool> = HashMap::new();
        let names = names(&set.look);
        let held = set.look.held.clone();
        let mut held_dropped = false;
        for r in &rows {
            if r.pid == set.look.me || (r.exited && held.as_ref().is_none_or(|h| h.pid != r.pid)) {
                continue;
            }
            let mut ties = Vec::new();
            if let Some(h) = &held {
                if r.pid == h.pid {
                    ties.push(Tie::Held);
                } else {
                    if h.tree && under(&by_pid, table, &mut edges, r.pid, h) {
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
            if live.contains(&r.session) {
                ties.push(Tie::Command(r.session));
            }
            let lost_member = ties.is_empty() && lost.contains(&r.session);
            // What nothing structural ties is walked only if it shows a marker now; the walk's
            // own read of its environment then says what it shows.
            if ties.is_empty() && !lost_member && (!set.look.by_marker || set.mark(&mut Vec::new(), &table.env(r.pid, &names)).is_empty()) {
                continue;
            }
            let id = Identity { pid: r.pid, start: r.start, boot: set.boot.clone() };
            let child = held.as_ref().filter(|h| h.pid == r.pid);
            let start = child.is_none_or(|h| h.start.is_some());
            let (_, env) = match walk_settled(table, &set.look, daemon.as_ref().ok(), &set.boot, &id, start) {
                Walk::Clear(row, env) => (row, env),
                Walk::Against(_) => {
                    // In no set and in no list.
                    held_dropped |= child.is_some();
                    continue;
                }
                Walk::Gone | Walk::Other => continue,
                Walk::Unfinished(why) | Walk::Moved(why) => {
                    if !ties.is_empty() || lost_member {
                        set.entries.push(Entry { id, ties, listed: String::new(), state: State::Unverifiable(why), sends: 0, given: Vec::new() });
                    }
                    continue;
                }
            };
            let listed = set.mark(&mut ties, &env);
            if ties.is_empty() {
                if lost_member {
                    let why = "could not be confirmed as this agent's: its recorded command's shell is gone".to_string();
                    set.entries.push(Entry { id, ties, listed, state: State::Unverifiable(why), sends: 0, given: Vec::new() });
                }
                continue;
            }
            let state = match &daemon {
                Err(why) if child.is_none() => State::Unverifiable(format!("the daemon is not named: {why}")),
                _ => State::Open,
            };
            set.entries.push(Entry { id, ties, listed, state, sends: 0, given: Vec::new() });
        }
        // The held leader first, whatever the order of the read; one that is not listed (gone
        // from the table, or its read raced) is still held, unless what was read of it
        // speaks against it.
        if let Some(h) = &held
            && !held_dropped
            && !set.entries.iter().any(|e| e.id.pid == h.pid)
        {
            let id = Identity { pid: h.pid, start: h.start.unwrap_or_default(), boot: set.boot.clone() };
            set.entries.push(Entry { id, ties: vec![Tie::Held], listed: String::new(), state: State::Open, sends: 0, given: Vec::new() });
        }
        set.entries.sort_by_key(|e| !e.held());
        Ok(set)
    }

    /// The markers of one environment read that take the process (6.0, A1's table: ours,
    /// exactly; the second marker), added to `ties`; how it is listed.
    fn mark(&self, ties: &mut Vec<Tie>, env: &Env) -> String {
        let mut listed = String::new();
        if let Var::Value(v) = env.var(0)
            && self.look.markers.contains(&v)
        {
            listed = format!("{MARKER}={v}");
            if self.look.by_marker {
                ties.push(Tie::Marker(v));
            }
        }
        if let Some((name, value)) = self.look.second.as_ref().filter(|_| self.look.by_marker)
            && env.var(1) == Var::Value(value.clone())
        {
            if listed.is_empty() {
                listed = format!("{name}={value}");
            }
            ties.push(Tie::Second);
        }
        listed
    }

    /// When nothing could be read: the held child alone, and why (6.0, A4).
    pub fn held_only(look: Look, why: String) -> Set {
        let entries = look
            .held
            .iter()
            .map(|h| Entry { id: Identity { pid: h.pid, start: h.start.unwrap_or_default(), boot: String::new() }, ties: vec![Tie::Held], listed: String::new(), state: State::Open, sends: 0, given: Vec::new() })
            .collect();
        Set { look, boot: String::new(), entries, incomplete: vec![why] }
    }

    /// A new scan at a moment (6.1 step 6): what carries one of the two markers and is not in
    /// the set yet, with what A2 drops dropped, the daemon named again.
    pub fn rescan(&mut self, table: &dyn Table) {
        if self.boot.is_empty() || !self.look.by_marker {
            return;
        }
        let rows = match table.list() {
            Ok(r) => r,
            Err(e) => {
                self.note(format!("the processes could not be listed at a later moment: {e}"));
                return;
            }
        };
        let daemon = self.look.daemon.now();
        if let Err(why) = &daemon {
            self.note(format!("the daemon's identity: {why}"));
        }
        let names = names(&self.look);
        for r in &rows {
            if r.pid == self.look.me || r.exited || self.entries.iter().any(|e| e.id.pid == r.pid && e.id.start == r.start) {
                continue;
            }
            // Only what shows a marker now is walked.
            let mut ties = Vec::new();
            if self.mark(&mut ties, &table.env(r.pid, &names)).is_empty() {
                continue;
            }
            let id = Identity { pid: r.pid, start: r.start, boot: self.boot.clone() };
            let (state, ties, listed) = match walk_settled(table, &self.look, daemon.as_ref().ok(), &self.boot, &id, true) {
                Walk::Clear(_, env) => {
                    let mut ties = Vec::new();
                    let listed = self.mark(&mut ties, &env);
                    if ties.is_empty() {
                        continue;
                    }
                    let state = match &daemon {
                        Ok(_) => State::Open,
                        Err(why) => State::Unverifiable(format!("the daemon is not named: {why}")),
                    };
                    (state, ties, listed)
                }
                Walk::Against(_) | Walk::Gone | Walk::Other => continue,
                Walk::Unfinished(why) | Walk::Moved(why) => (State::Unverifiable(why), ties, String::new()),
            };
            self.entries.push(Entry { id, ties, listed, state, sends: 0, given: Vec::new() });
        }
    }

    fn note(&mut self, why: String) {
        if !self.incomplete.contains(&why) {
            self.incomplete.push(why);
        }
    }

    /// The held child of entry `e`, and whether its start is known.
    fn child_of(&self, e: &Entry) -> Option<(&ChildHold, bool)> {
        self.look.held.as_ref().filter(|h| e.held() && h.pid == e.id.pid).map(|h| (&h.child, h.start.is_some()))
    }

    /// One moment (6.1 step 5): `sig` to every entry still open that has not had it, one
    /// process a signal, each through [`send`].
    pub fn signal(&mut self, table: &dyn Table, sig: libc::c_int) {
        let mut missing = None;
        for i in 0..self.entries.len() {
            let e = &self.entries[i];
            if e.state != State::Open || e.given.contains(&sig) {
                continue;
            }
            let result = send(table, &self.look, &self.boot, &e.id, self.child_of(e), &e.ties, sig, &mut missing);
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
    }

    /// Whether every entry that is not settled is gone: the end need not wait.
    pub fn gone(&mut self, table: &dyn Table) -> bool {
        let mut all = true;
        for i in 0..self.entries.len() {
            if self.entries[i].state != State::Open {
                continue;
            }
            let released = self.child_of(&self.entries[i]).is_some_and(|(c, _)| !c.held());
            let e = &mut self.entries[i];
            if released {
                e.state = State::Ended;
                continue;
            }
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
                State::Open if self.child_of(e).is_some_and(|(c, _)| !c.held()) => out.ended.push(e.process(None)),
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
            self.note(why);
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

/// Whether the listed process `pid` stands under the held leader `top`: each link the parent
/// as read with its child, that is the parent read again, then the child read again
/// with the same start and still that parent. `edges` keeps what each child's link gave.
fn under(by_pid: &HashMap<u32, Row>, table: &dyn Table, edges: &mut HashMap<u32, bool>, pid: u32, top: &Held) -> bool {
    let Some(mut x) = by_pid.get(&pid) else { return false };
    for _ in 0..STEPS {
        let y = x.parent;
        if y <= 1 {
            return false;
        }
        let want = if y == top.pid { top.start } else { by_pid.get(&y).map(|r| r.start) };
        let Some(want) = want.or((y == top.pid).then_some(0)) else { return false };
        let known = y != top.pid || top.start.is_some();
        let ok = *edges.entry(x.pid).or_insert_with(|| {
            matches!(table.row(y), Ok(Some(r)) if !r.exited && (!known || r.start == want))
                && matches!(table.row(x.pid), Ok(Some(r)) if !r.exited && r.start == x.start && r.parent == y)
        });
        if !ok {
            return false;
        }
        if y == top.pid {
            return true;
        }
        let Some(next) = by_pid.get(&y) else { return false };
        x = next;
    }
    false
}
