//! The sweep (sidecar.md 6.4): one execution of rule B (6.0) for `Marker`, `Before` and
//! `Processes`, in a thread of its own. **It ends in exactly one `Swept`**: the function
//! that registers the action as running owns a [`Guard`] that sends `failed` if it is dropped
//! without an end (a thread that could not be started, an error, a panic). Its record in
//! `machine.sqlite` goes `accepted` (with the launch's deadline, for `Before`; with the
//! entries, for `Processes`), then `possibly_issued` with what was decided before the first
//! signal, then `done`. **The record is what a replay executes** (B4): each agent's part as it
//! was decided, every entry with where it stood (open, or unverifiable and why), what could
//! not be read, the fence and whether the lock was had; a record cut short goes on with it and
//! reconstructs nothing, and a list's sweep acts on the entries it was first asked with. One
//! that is `done` is answered from the record. TERM, up to 2 s, KILL, up to 3 s.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use workriver_sidecar::file::Reader;
use workriver_sidecar::host::lock::{Holder, Lock};
use workriver_sidecar::launch as wl;
use workriver_sidecar::process::set::{Daemon, Kept, Look, Recorded, Set, State, Tie};
use workriver_sidecar::process::{Identity, System, Table};
use workriver_sidecar::protocol::{CloseOutcome, Process};

use super::hand::{Hands, Tried, Turn};
use super::record::{Deadline, Record, Stage};
use super::{Settings, lock as guard};
use crate::agents::daemon::Handle;
use crate::agents::runtime::{ActionId, Entry, Event, Found, ListedAs, SweepTarget, Swept};
use crate::ids::AgentId;

/// TERM, then this long for the set to go, then KILL (6.4).
const AFTER_TERM: Duration = Duration::from_secs(2);
/// After KILL, this long before what is left is `alive`.
const AFTER_KILL: Duration = Duration::from_secs(3);
/// How often the set is read while it is waited for.
const POLL: Duration = Duration::from_millis(50);

/// What owns a running action's one `Swept` (B7).
pub(super) struct Guard {
    queue: Handle,
    running: Arc<Mutex<HashSet<String>>>,
    of: Option<(AgentId, u32)>,
    action: ActionId,
    ended: bool,
    /// A test's tap, told `swept:done` or `swept:failed` as the `Swept` goes.
    #[cfg(feature = "stand-in")]
    tap: Option<Arc<dyn Fn(&str, &ActionId) + Send + Sync>>,
}

impl Guard {
    fn swept(&self, outcome: CloseOutcome, superseded: bool, failed: Option<String>) -> Swept {
        let outcome = crate::agents::seam::close_outcome(&outcome);
        let mut processes = Vec::new();
        for p in outcome.ended {
            processes.push((p, crate::agents::runtime::ProcessOutcome::Ended));
        }
        for p in outcome.alive {
            processes.push((p, crate::agents::runtime::ProcessOutcome::Alive));
        }
        for p in outcome.unverifiable {
            processes.push((p, crate::agents::runtime::ProcessOutcome::Unverifiable));
        }
        Swept { of: self.of.clone(), action: self.action.clone(), outcome: processes, incomplete: outcome.incomplete, superseded, failed }
    }

    /// Its one `Swept`, the action no longer running.
    fn send(&mut self, s: Swept) {
        self.ended = true;
        guard(&self.running).remove(&self.action.0);
        #[cfg(feature = "stand-in")]
        if let Some(tap) = &self.tap {
            tap(if s.failed.is_some() { "swept:failed" } else { "swept:done" }, &self.action);
        }
        self.queue.put(Event::Swept(s));
    }

    /// Its one end.
    fn end(mut self, outcome: CloseOutcome, superseded: bool) {
        let s = self.swept(outcome, superseded, None);
        self.send(s);
    }

    fn fail(mut self, why: String) {
        tracing::warn!(action = %self.action, why, "a sweep failed");
        let s = self.swept(CloseOutcome::default(), false, Some(why));
        self.send(s);
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if self.ended {
            return;
        }
        let why = if std::thread::panicking() { "the sweep's worker panicked" } else { "the sweep ended without its end" };
        let s = self.swept(CloseOutcome::default(), false, Some(why.into()));
        self.send(s);
    }
}

/// What a sweep's worker acts with: the runtime's parts it shares.
pub(super) struct Exec {
    pub s: Settings,
    pub queue: Handle,
    pub hands: Arc<Hands>,
    /// Opened at its first use; one that cannot be is said by every execution that needs it
    /// (each fails, B7), never taken for empty, and opened again at the next.
    pub record: Mutex<Option<Arc<Record>>>,
    pub running: Arc<Mutex<HashSet<String>>>,
    #[cfg(feature = "stand-in")]
    pub gates: Arc<Mutex<super::Gates>>,
}

/// A tie as the record writes it.
fn tie_code(t: &Tie) -> String {
    match t {
        Tie::Held => "held".into(),
        Tie::Parent => "parent".into(),
        Tie::Session => "session".into(),
        Tie::Group => "group".into(),
        Tie::Marker(v) => format!("marker:{v}"),
        Tie::Second => "second".into(),
        Tie::Command(s) => format!("command:{s}"),
        Tie::Record => "record".into(),
    }
}

fn tie_of(s: &str) -> Option<Tie> {
    Some(match s {
        "held" => Tie::Held,
        "parent" => Tie::Parent,
        "session" => Tie::Session,
        "group" => Tie::Group,
        "second" => Tie::Second,
        "record" => Tie::Record,
        _ => match s.split_once(':')? {
            ("marker", v) => Tie::Marker(v.to_string()),
            ("command", n) => Tie::Command(n.parse().ok()?),
            _ => return None,
        },
    })
}

/// One set as the record keeps it (B4): every entry with its identity, its ties and where it
/// stood (open, ended, or unverifiable and why); what it could not read (`incomplete`); and
/// what its look needs again: the markers, the second marker, the sessions and where a chain
/// stops short of the daemon.
fn set_json(set: &Set) -> Value {
    let entries: Vec<Value> = set
        .entries()
        .iter()
        .map(|e| {
            let k = e.kept();
            let state = match &k.state {
                State::Open => json!("open"),
                State::Ended => json!("ended"),
                State::Unverifiable(why) => json!({"unverifiable": why}),
            };
            json!({"pid": k.id.pid, "start": k.id.start, "boot": k.id.boot, "ties": k.ties.iter().map(tie_code).collect::<Vec<_>>(), "listed": k.listed, "state": state})
        })
        .collect();
    let look = set.look();
    let sessions: Vec<Value> = look.sessions.iter().map(|r| json!({"sid": r.sid, "leader": r.leader, "boot": r.boot})).collect();
    json!({"entries": entries, "markers": look.markers, "second": look.second, "sessions": sessions, "within": look.within, "incomplete": set.incomplete})
}

/// A set as the record kept it, read back whole; made into a set again by [`KeptSet::set`].
struct KeptSet {
    entries: Vec<Kept>,
    markers: Vec<String>,
    second: Option<(String, String)>,
    sessions: Vec<Recorded>,
    within: Vec<u32>,
    incomplete: Vec<String>,
}

const UNREADABLE: &str = "the recorded set cannot be read";

fn strings(v: Option<&Value>) -> Result<Vec<String>, String> {
    v.and_then(Value::as_array).ok_or(UNREADABLE)?.iter().map(|m| m.as_str().map(str::to_string).ok_or_else(|| UNREADABLE.to_string())).collect()
}

impl KeptSet {
    /// Why not, when any of it cannot be read (then nothing is sent).
    fn read(v: &Value) -> Result<KeptSet, String> {
        let bad = || UNREADABLE.to_string();
        let mut entries = Vec::new();
        for e in v.get("entries").and_then(Value::as_array).ok_or_else(bad)? {
            let n = |k: &str| e.get(k).and_then(Value::as_u64).ok_or_else(bad);
            let ties = e.get("ties").and_then(Value::as_array).ok_or_else(bad)?.iter().map(|t| t.as_str().and_then(tie_of).ok_or_else(bad)).collect::<Result<Vec<_>, _>>()?;
            let id = Identity { pid: u32::try_from(n("pid")?).map_err(|_| bad())?, start: n("start")?, boot: e.get("boot").and_then(Value::as_str).ok_or_else(bad)?.to_string() };
            let state = match e.get("state").ok_or_else(bad)? {
                Value::String(s) if s == "open" => State::Open,
                Value::String(s) if s == "ended" => State::Ended,
                v => State::Unverifiable(v.get("unverifiable").and_then(Value::as_str).ok_or_else(bad)?.to_string()),
            };
            entries.push(Kept { id, ties, listed: e.get("listed").and_then(Value::as_str).ok_or_else(bad)?.to_string(), state });
        }
        let second = match v.get("second") {
            None | Some(Value::Null) => None,
            Some(s) => {
                let a = s.as_array().filter(|a| a.len() == 2).ok_or_else(bad)?;
                Some((a[0].as_str().ok_or_else(bad)?.to_string(), a[1].as_str().ok_or_else(bad)?.to_string()))
            }
        };
        let mut sessions = Vec::new();
        for r in v.get("sessions").and_then(Value::as_array).ok_or_else(bad)? {
            let n = |k: &str| r.get(k).and_then(Value::as_u64).ok_or_else(bad);
            sessions.push(Recorded { sid: u32::try_from(n("sid")?).map_err(|_| bad())?, leader: n("leader")?, boot: r.get("boot").and_then(Value::as_str).ok_or_else(bad)?.to_string() });
        }
        let within = v.get("within").and_then(Value::as_array).ok_or_else(bad)?.iter().map(|p| p.as_u64().and_then(|p| u32::try_from(p).ok()).ok_or_else(bad)).collect::<Result<Vec<_>, _>>()?;
        Ok(KeptSet { entries, markers: strings(v.get("markers"))?, second, sessions, within, incomplete: strings(v.get("incomplete"))? })
    }

    /// What is still open is not sent to, and why (B5: the right is gone).
    fn close(&mut self, why: &str) {
        for k in &mut self.entries {
            if k.state == State::Open {
                k.state = State::Unverifiable(why.to_string());
            }
        }
    }

    /// The set again, as it stood, with what it could not read.
    fn set(self, table: &dyn Table, s: &Settings) -> Set {
        let mut l = look(s, self.markers, self.second, self.sessions);
        l.within = self.within;
        let mut set = Set::recorded(table, l, self.entries);
        for i in self.incomplete {
            if !set.incomplete.contains(&i) {
                set.incomplete.push(i);
            }
        }
        set
    }
}

/// One agent's part of an execution, as the record keeps it, written before the first signal
/// of that part (B4): the agent; the fence it read (B5); whether it held the agent's lock;
/// whether it is the sequence's signal to the sidecar (6.4 step 2), which is not acted on again
/// from the record (the three that must agree are read again before each signal to it); and
/// its sets.
#[derive(Clone)]
struct Part {
    agent: AgentId,
    fence: Option<u32>,
    lock: bool,
    sidecar: bool,
    sets: Vec<Value>,
}

fn parts_json(parts: &[Part]) -> String {
    let parts: Vec<Value> = parts.iter().map(|p| json!({"agent": p.agent.as_str(), "fence": p.fence, "lock": p.lock, "sidecar": p.sidecar, "sets": p.sets})).collect();
    json!({ "parts": parts }).to_string()
}

fn parts_of(text: &str) -> Result<Vec<Part>, String> {
    let bad = || UNREADABLE.to_string();
    let v: Value = serde_json::from_str(text).map_err(|_| bad())?;
    let mut out = Vec::new();
    for p in v.get("parts").and_then(Value::as_array).ok_or_else(bad)? {
        let agent = p.get("agent").and_then(Value::as_str).and_then(|a| AgentId::parse(a).ok()).ok_or_else(bad)?;
        let fence = match p.get("fence") {
            Some(Value::Null) => None,
            Some(f) => Some(f.as_u64().and_then(|f| u32::try_from(f).ok()).ok_or_else(bad)?),
            None => return Err(bad()),
        };
        let flag = |k: &str| p.get(k).and_then(Value::as_bool).ok_or_else(bad);
        let sets = p.get("sets").and_then(Value::as_array).ok_or_else(bad)?.clone();
        out.push(Part { agent, fence, lock: flag("lock")?, sidecar: flag("sidecar")?, sets });
    }
    Ok(out)
}

/// The sets of every part a record holds, read back.
fn kept_sets(parts: &[Part]) -> Result<Vec<KeptSet>, String> {
    parts.iter().flat_map(|p| p.sets.iter()).map(KeptSet::read).collect()
}

/// The boot's own clock now, in nanoseconds (2.7: Linux `CLOCK_BOOTTIME`, macOS
/// `CLOCK_MONOTONIC`: it goes on while the machine sleeps, and no setting of the calendar
/// moves it).
pub(super) fn clock() -> Result<u64, String> {
    #[cfg(target_os = "linux")]
    let id = libc::CLOCK_BOOTTIME;
    #[cfg(not(target_os = "linux"))]
    let id = libc::CLOCK_MONOTONIC;
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: a valid clock id and a timespec to write into.
    if unsafe { libc::clock_gettime(id, &mut t) } != 0 {
        return Err(format!("the boot's clock cannot be read: {}", std::io::Error::last_os_error()));
    }
    Ok(t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64)
}

/// What is left before `d`: zero once it has passed, and under another boot (nothing of that
/// launch runs any more).
pub(super) fn left(d: &Deadline) -> Result<Duration, String> {
    let boot = workriver_sidecar::process::boot().map_err(|e| format!("the boot cannot be read: {e}"))?;
    if boot != d.boot {
        return Ok(Duration::ZERO);
    }
    Ok(Duration::from_nanos(d.at.saturating_sub(clock()?)))
}

/// What a set is looked for by in the daemon: it acts itself, and is named by `<data>/lock`
/// (2.1), read again at each send.
pub(super) fn look(s: &Settings, markers: Vec<String>, second: Option<(String, String)>, sessions: Vec<Recorded>) -> Look {
    let lock = s.data.join("lock");
    let daemon = Daemon::read(move || Holder::read(&lock).map(|h| h.identity()));
    Look { me: std::process::id(), daemon, within: Vec::new(), held: None, markers, by_marker: true, second, sessions, by: None }
}

impl Exec {
    fn record(&self) -> Result<Arc<Record>, String> {
        let mut r = guard(&self.record);
        if let Some(r) = &*r {
            return Ok(Arc::clone(r));
        }
        let agents = self.s.data.join("agents");
        workriver_sidecar::dir::private(&agents, workriver_sidecar::dir::Policy::Repair).map_err(|e| format!("{}: {e}", agents.display()))?;
        let opened = Arc::new(Record::open(&self.s.data).inspect_err(|why| tracing::error!(why, "the record of the executions cannot be opened"))?);
        *r = Some(Arc::clone(&opened));
        Ok(opened)
    }

    /// The table a sweep, and 6.5, reads and signals by: the machine's, or a test's.
    pub(super) fn table(&self) -> Arc<dyn Table + Send + Sync> {
        #[cfg(feature = "stand-in")]
        if let Some(t) = guard(&self.gates).table.clone() {
            return t;
        }
        Arc::new(System)
    }

    /// A test's hold of a worker at a named point.
    pub(super) fn at(&self, _point: &str, _action: &ActionId) {
        #[cfg(feature = "stand-in")]
        {
            let at = guard(&self.gates).sweep_at.clone();
            if let Some(at) = at {
                at(_point, _action);
            }
        }
    }

    /// The fence of `agent` (6.0, B5): the generation `launch.json` names; 0 with none and
    /// no launch record of the agent marked; why not, otherwise.
    pub fn fence(&self, agent: &AgentId) -> Result<u32, String> {
        match super::processes::fence(&self.s.data.join("agents").join(agent.as_str()))? {
            0 if self.record()?.any_marked(agent)? => Err(format!("{} is missing beside a marked launch record: the fence cannot be read", wl::LAUNCH_FILE)),
            f => Ok(f),
        }
    }

    /// The turn and the lock of `agent`, the instance directory made first (2.2 step 1): put
    /// aside while a sidecar holds it, holding nothing (B6); given the lock in its order, it
    /// asks `wanted` again and, no longer wanted, lets it go: none.
    fn hand(&self, agent: &AgentId, action: &ActionId, wanted: &dyn Fn() -> bool) -> Result<Option<(Turn, Lock)>, String> {
        let dir = self.s.data.join("agents").join(agent.as_str());
        let repair = |p: &std::path::Path| workriver_sidecar::dir::private(p, workriver_sidecar::dir::Policy::Repair).map_err(|r| r.to_string()).map(drop);
        repair(&self.s.data.join("agents")).and_then(|()| repair(&dir)).map_err(|e| format!("the instance directory: {e}"))?;
        self.at("lock", action);
        let turn = self.hands.turn(agent);
        match self.hands.try_lock(agent, &dir) {
            Tried::Taken(l) => Ok(Some((turn, l))),
            Tried::Ours => Err("the lock is kept for a spawn of this agent".into()),
            Tried::Failed(e) => Err(format!("the instance lock: {e}")),
            Tried::Held => {
                tracing::info!(agent = %agent, action = %action, "the instance lock is held: the execution is put aside for it");
                let rx = self.hands.aside(turn, dir);
                let Ok(l) = rx.recv() else { return Err("the wait for the instance lock ended without it".into()) };
                if !wanted() {
                    return Ok(None);
                }
                let turn = self.hands.turn(agent);
                Ok(Some((turn, l)))
            }
        }
    }

    /// TERM to the set, up to 2 s for it to go, KILL, up to 3 s (6.4): its outcome.
    fn end(&self, table: &dyn Table, action: &ActionId, sets: &mut [Set]) -> CloseOutcome {
        let wait = |sets: &mut [Set], d: Duration| {
            let by = Instant::now() + d;
            while !sets.iter_mut().all(|s| s.gone(table)) && Instant::now() < by {
                std::thread::sleep(POLL);
            }
        };
        for s in sets.iter_mut() {
            s.signal(table, libc::SIGTERM);
        }
        self.at("termed", action);
        wait(sets, AFTER_TERM);
        for s in sets.iter_mut() {
            s.signal(table, libc::SIGKILL);
        }
        wait(sets, AFTER_KILL);
        let mut out = CloseOutcome::default();
        for s in sets.iter() {
            let o = s.outcome(table);
            out.ended.extend(o.ended);
            out.alive.extend(o.alive);
            out.unverifiable.extend(o.unverifiable);
            for i in o.incomplete {
                if !out.incomplete.contains(&i) {
                    out.incomplete.push(i);
                }
            }
        }
        out
    }
}

/// What a sweep looks for: the exact markers, the second marker, the recorded sessions, and
/// what it could not look by.
#[derive(Default)]
struct By {
    markers: Vec<String>,
    second: Option<(String, String)>,
    sessions: Vec<Recorded>,
    incomplete: Vec<String>,
}

impl Exec {
    /// What the marker sweep takes of `agent`'s generation `h` (6.4): its exact marker; and,
    /// when `bound` (the lock held and the fence `h`), the second marker of its session and
    /// the sessions of its recorded commands, read from its rows. **Whether there is anything
    /// to look by is asked of the launch's record first**: not marked, nothing ran and
    /// nothing is looked for; marked and no row of it, or no launch record: `incomplete`.
    fn by_generation(&self, agent: &AgentId, h: u32, bound: bool, by: &mut By) -> Result<(), String> {
        const UNREAD: &str = "its record could not be read: what carries no marker of ours was not looked for";
        let marker = format!("{}/{h}/{}", agent.as_str(), self.s.tag);
        match self.record()?.marked(agent, h)? {
            Some(false) => return Ok(()),
            None => {
                by.markers.push(marker);
                by.incomplete.push(format!("generation {h} has no launch record: {UNREAD}"));
                return Ok(());
            }
            Some(true) => by.markers.push(marker),
        }
        if !bound {
            return Ok(());
        }
        let file = self.s.data.join("agents").join(agent.as_str()).join(wl::OUTPUT_FILE);
        let rows = Reader::open(&file).and_then(|r| Ok((r.launched(h)?, r.stopped(h)?, r.commands(h)?)));
        match rows {
            Ok((Some(l), _, commands)) => {
                let Some(boot) = l.boot else {
                    by.incomplete.push(format!("generation {h}'s launch row names no boot: what it recorded ties nothing"));
                    return Ok(());
                };
                if !l.session.is_empty() {
                    by.second = (self.s.second.0)(&l.harness, &l.session);
                }
                by.sessions.extend(commands.ran.iter().map(|r| Recorded { sid: r.sid, leader: r.leader, boot: boot.clone() }));
                by.incomplete.extend(commands.incomplete);
            }
            // It ended before it came up: it ran no command, and its marker is all it left.
            Ok((None, true, _)) => {}
            Ok((None, false, _)) | Err(_) => by.incomplete.push(format!("generation {h}: {UNREAD}")),
        }
        Ok(())
    }

    /// The record's sets acted on again (B4): each entry as it stood, the sequence once more
    /// for each recorded open that is still the same process; nothing reconstructed, no new
    /// scan.
    fn again(&self, table: &dyn Table, action: &ActionId, sets: Vec<KeptSet>) -> CloseOutcome {
        let mut sets: Vec<Set> = sets.into_iter().map(|k| k.set(table, &self.s)).collect();
        self.end(table, action, &mut sets)
    }

    /// One scan of what `by` names, recorded `possibly_issued` with `fence` as `agent`'s part,
    /// then the sequence.
    fn sweep(&self, table: &dyn Table, agent: &AgentId, generation: u32, action: &ActionId, fence: u32, by: By) -> Result<CloseOutcome, String> {
        let look = look(&self.s, by.markers, by.second, by.sessions);
        let mut set = if look.markers.is_empty() && look.second.is_none() && look.sessions.is_empty() {
            Set::recorded(table, look, Vec::new())
        } else {
            Set::read(table, look)?
        };
        for i in by.incomplete {
            set.incomplete.push(i);
        }
        let part = Part { agent: agent.clone(), fence: Some(fence), lock: true, sidecar: false, sets: vec![set_json(&set)] };
        self.record()?.issued(&action.0, generation, &parts_json(&[part]), Some(fence))?;
        self.at("issued", action);
        Ok(self.end(table, action, std::slice::from_mut(&mut set)))
    }

    fn done(&self, id: &str, generation: u32, outcome: &CloseOutcome, superseded: bool) -> Result<(), String> {
        let mut v = serde_json::to_value(outcome).map_err(|e| e.to_string())?;
        v["superseded"] = json!(superseded);
        self.record()?.done(id, generation, &v.to_string())
    }
}

/// An outcome the record kept: the outcome, and whether it was superseded.
fn kept_outcome(text: &str) -> Result<(CloseOutcome, bool), String> {
    let mut v: Value = serde_json::from_str(text).map_err(|_| "the recorded outcome cannot be read".to_string())?;
    let superseded = v.as_object_mut().and_then(|o| o.remove("superseded")).and_then(|s| s.as_bool()).ok_or("the recorded outcome cannot be read")?;
    let o = serde_json::from_value(v).map_err(|_| "the recorded outcome cannot be read".to_string())?;
    Ok((o, superseded))
}

impl Exec {
    /// A sweep asked (runtime.md 12.8): one execution per action id, its end the one `Swept`.
    /// One running already starts nothing: its end comes. For `Before`, the generation is not
    /// started from here (2.2), and the launch's deadline is written now, when it is first
    /// asked (2.7).
    pub fn ask(self: &Arc<Exec>, action: &ActionId, target: &SweepTarget) {
        let of = match target {
            SweepTarget::Marker { agent, generation } | SweepTarget::Before { agent, generation } => Some((agent.clone(), *generation)),
            SweepTarget::Processes(_) => None,
        };
        if !guard(&self.running).insert(action.0.clone()) {
            return;
        }
        let g = Guard {
            queue: self.queue.clone(),
            running: Arc::clone(&self.running),
            of,
            action: action.clone(),
            ended: false,
            #[cfg(feature = "stand-in")]
            tap: guard(&self.gates).sweep_at.clone(),
        };
        if let SweepTarget::Before { agent, generation } = target {
            self.hands.asked(agent, *generation);
            if let Err(why) = self.accept_launch(agent, *generation, action) {
                return g.fail(why);
            }
        }
        let (me, action, target) = (Arc::clone(self), action.clone(), target.clone());
        #[cfg(feature = "stand-in")]
        if guard(&self.gates).no_thread {
            return drop(g);
        }
        // The guard goes with the closure: a thread that cannot start drops it, `failed`.
        let started = super::helper("sidecar-sweep", move || me.run(&action, &target, g));
        if let Err(e) = started {
            tracing::error!(error = %e, "a sweep's worker cannot start");
        }
    }

    /// The launch's record, made with its deadline when it has none (2.7: asked again, the
    /// record keeps the time it has).
    fn accept_launch(&self, agent: &AgentId, generation: u32, action: &ActionId) -> Result<(), String> {
        let boot = workriver_sidecar::process::boot().map_err(|e| format!("the boot cannot be read: {e}"))?;
        let at = clock()? + self.s.bounds.launch.as_nanos() as u64;
        let target = json!({"before": {"agent": agent.as_str(), "generation": generation}}).to_string();
        self.record()?.accept(&action.0, generation, "launch", &target, agent, Some(&Deadline { boot, at }))?;
        Ok(())
    }

    fn run(&self, action: &ActionId, target: &SweepTarget, g: Guard) {
        let r = match target {
            SweepTarget::Before { agent, generation } => self.before(action, agent, *generation),
            SweepTarget::Marker { agent, generation } => self.marker(action, agent, *generation),
            SweepTarget::Processes(entries) => self.processes(action, entries),
        };
        match r {
            Ok((outcome, superseded)) => g.end(outcome, superseded),
            Err(why) => g.fail(why),
        }
    }

    /// The sweep before the spawn of `agent`'s generation `g` (section 9; 6.4): every
    /// generation below it, the lock taken and **kept for the spawn** (B3). Put aside while
    /// a sidecar holds the lock; a launch told off meanwhile ends there, superseded. With the
    /// lock, a fence at or above `g` is a start since: nothing is sent, superseded.
    fn before(&self, action: &ActionId, agent: &AgentId, g: u32) -> Result<(CloseOutcome, bool), String> {
        let rec = self.record()?.read(&action.0, g)?.ok_or("the launch's record is not there")?;
        if rec.stage == Stage::Done {
            return kept_outcome(rec.outcome.as_deref().unwrap_or_default());
        }
        let wanted = || !self.hands.is_told_off(agent, g);
        let Some((turn, lock)) = self.hand(agent, action, &wanted)? else {
            return Ok((CloseOutcome::default(), true));
        };
        if !wanted() {
            return Ok((CloseOutcome::default(), true));
        }
        let fence = self.fence(agent)?;
        let table = self.table();
        let outcome = match rec.stage {
            Stage::Issued if rec.fence != Some(fence) => {
                self.done(&action.0, g, &CloseOutcome::default(), true)?;
                return Ok((CloseOutcome::default(), true));
            }
            Stage::Issued => self.again(&*table, action, kept_sets(&parts_of(rec.entries.as_deref().unwrap_or_default())?)?),
            _ if fence >= g => {
                self.done(&action.0, g, &CloseOutcome::default(), true)?;
                return Ok((CloseOutcome::default(), true));
            }
            _ => {
                let mut by = By::default();
                for h in 1..g {
                    self.by_generation(agent, h, h == fence, &mut by)?;
                }
                self.sweep(&*table, agent, g, action, fence, by)?
            }
        };
        self.done(&action.0, g, &outcome, false)?;
        if !wanted() {
            // Told off while it ran: the lock goes, nothing is kept.
            return Ok((outcome, false));
        }
        turn.keep(g, lock);
        Ok((outcome, false))
    }

    /// The marker sweep of a dead generation `g`'s close (6.4): its exact marker; with the lock
    /// and the fence `g`, its session's second marker and its recorded commands' sessions.
    fn marker(&self, action: &ActionId, agent: &AgentId, g: u32) -> Result<(CloseOutcome, bool), String> {
        let target = json!({"marker": {"agent": agent.as_str(), "generation": g}}).to_string();
        let rec = self.record()?.accept(&action.0, g, "marker", &target, agent, None)?;
        if rec.stage == Stage::Done {
            return kept_outcome(rec.outcome.as_deref().unwrap_or_default());
        }
        let Some((_turn, _lock)) = self.hand(agent, action, &|| true)? else {
            return Ok((CloseOutcome::default(), true));
        };
        let fence = self.fence(agent)?;
        let table = self.table();
        let outcome = match rec.stage {
            Stage::Issued if rec.fence != Some(fence) => {
                self.done(&action.0, g, &CloseOutcome::default(), true)?;
                return Ok((CloseOutcome::default(), true));
            }
            Stage::Issued => self.again(&*table, action, kept_sets(&parts_of(rec.entries.as_deref().unwrap_or_default())?)?),
            _ => {
                let mut by = By::default();
                self.by_generation(agent, g, fence == g, &mut by)?;
                self.sweep(&*table, agent, g, action, fence, by)?
            }
        };
        self.done(&action.0, g, &outcome, false)?;
        Ok((outcome, false))
    }
}

/// An entry as the record keeps the target it was asked with (6.3: whole).
fn entry_json(e: &Entry) -> Value {
    let found = match &e.found {
        Found::Marker(m) => json!({"marker": m}),
        Found::Record => json!("record"),
    };
    let listed = match e.listed {
        ListedAs::Generation => "generation",
        ListedAs::Leftover => "leftover",
        ListedAs::LeftoverBySecond => "leftover_by_second",
        ListedAs::HarnessLeft => "harness_left",
    };
    json!({"pid": e.pid, "start": e.start, "boot": e.boot, "found": found, "listed": listed, "agent": e.agent.as_str(), "sidecar": e.sidecar, "fence": e.fence, "command": e.command})
}

/// An entry of a target the record kept; why not, when it cannot be read.
fn entry_of(v: &Value) -> Result<Entry, String> {
    let bad = || "the recorded entries cannot be read".to_string();
    let n = |k: &str| v.get(k).and_then(Value::as_u64).ok_or_else(bad);
    let text = |k: &str| v.get(k).and_then(Value::as_str).ok_or_else(bad);
    let found = match v.get("found").ok_or_else(bad)? {
        Value::String(s) if s == "record" => Found::Record,
        f => Found::Marker(f.get("marker").and_then(Value::as_str).ok_or_else(bad)?.to_string()),
    };
    let listed = match text("listed")? {
        "generation" => ListedAs::Generation,
        "leftover" => ListedAs::Leftover,
        "leftover_by_second" => ListedAs::LeftoverBySecond,
        "harness_left" => ListedAs::HarnessLeft,
        _ => return Err(bad()),
    };
    let fence = match v.get("fence") {
        Some(Value::Null) => None,
        Some(f) => Some(f.as_u64().and_then(|f| u32::try_from(f).ok()).ok_or_else(bad)?),
        None => return Err(bad()),
    };
    Ok(Entry {
        pid: u32::try_from(n("pid")?).map_err(|_| bad())?,
        start: n("start")?,
        boot: text("boot")?.to_string(),
        found,
        listed,
        agent: AgentId::parse(text("agent")?).map_err(|_| bad())?,
        sidecar: v.get("sidecar").and_then(Value::as_bool).ok_or_else(bad)?,
        fence,
        command: text("command")?.to_string(),
    })
}

/// The entries a list's sweep was first asked with, as its record keeps them.
fn target_of(text: &str) -> Result<Vec<Entry>, String> {
    let v: Value = serde_json::from_str(text).map_err(|_| "the recorded entries cannot be read".to_string())?;
    v.as_array().ok_or("the recorded entries cannot be read")?.iter().map(entry_of).collect()
}

/// Why an entry is not acted on, as the outcome lists it.
fn unverifiable(e: &Entry, why: impl Into<String>) -> Process {
    Process { pid: e.pid, start: e.start.to_string(), marker: listed(e), why: Some(why.into()) }
}

fn listed(e: &Entry) -> String {
    match &e.found {
        Found::Marker(m) => m.clone(),
        Found::Record => String::new(),
    }
}

/// The generation an exact marker names, when it is ours (`<agent>/<generation>/<tag>`).
fn generation_of(value: &str) -> Option<u32> {
    value.split('/').nth(1)?.parse().ok()
}

/// The outcome of one part, added to the execution's.
fn add(out: &mut CloseOutcome, o: CloseOutcome) {
    out.ended.extend(o.ended);
    out.alive.extend(o.alive);
    out.unverifiable.extend(o.unverifiable);
    for i in o.incomplete {
        if !out.incomplete.contains(&i) {
            out.incomplete.push(i);
        }
    }
}

impl Exec {
    /// One entry as a set of its own, by what it was found by (6.4's table): its exact marker,
    /// the second marker, or its maker's record (checked by the caller, under the lock). Taken
    /// as every entry already taken is, by the admission's one check ([`Set::recorded`]),
    /// a chain stopping at the sidecars the list marked (`stops`). With `why`: shown, never
    /// signalled.
    fn entry_set(&self, table: &dyn Table, e: &Entry, stops: &[u32], why: Option<String>) -> Set {
        let id = Identity { pid: e.pid, start: e.start, boot: e.boot.clone() };
        let (tie, markers, second) = match &e.found {
            Found::Marker(m) => match m.split_once('=') {
                Some((n, v)) if n == wl::MARKER => (Tie::Marker(v.to_string()), vec![v.to_string()], None),
                Some((n, v)) => (Tie::Second, Vec::new(), Some((n.to_string(), v.to_string()))),
                None => (Tie::Second, Vec::new(), None),
            },
            Found::Record => (Tie::Record, Vec::new(), None),
        };
        let mut kept = Kept::open(id, tie, listed(e));
        if let Some(why) = why {
            kept.state = State::Unverifiable(why);
        }
        let mut l = look(&self.s, markers, second, Vec::new());
        l.within = stops.to_vec();
        Set::recorded(table, l, vec![kept])
    }

    /// `agent`'s part, recorded before its first signal (B4): the record holds every part
    /// decided so far.
    fn issue(&self, action: &ActionId, parts: &mut Vec<Part>, part: Part) -> Result<(), String> {
        let first = parts.is_empty();
        parts.push(part);
        self.record()?.issued(&action.0, 0, &parts_json(parts), None)?;
        if first {
            self.at("issued", action);
        }
        Ok(())
    }

    /// A part decided, recorded, then carried out: the sequence for its sets.
    #[allow(clippy::too_many_arguments)]
    fn carry(&self, table: &dyn Table, action: &ActionId, parts: &mut Vec<Part>, agent: &AgentId, fence: Option<u32>, lock: bool, mut sets: Vec<Set>) -> Result<CloseOutcome, String> {
        let part = Part { agent: agent.clone(), fence, lock, sidecar: false, sets: sets.iter().map(set_json).collect() };
        self.issue(action, parts, part)?;
        Ok(self.end(table, action, &mut sets))
    }

    /// Every entry of `mine` shown and not signalled, with why: a part of its own, recorded.
    fn none_of(&self, table: &dyn Table, action: &ActionId, parts: &mut Vec<Part>, agent: &AgentId, mine: &[&Entry], why: &str) -> Result<CloseOutcome, String> {
        let sets = mine.iter().map(|e| self.entry_set(table, e, &[], Some(why.to_string()))).collect();
        self.carry(table, action, parts, agent, None, false, sets)
    }

    /// The user's sweep of entries as `Agents::processes()` gave them (6.4), agent by agent,
    /// each one's lock let go before the next is taken. Each is ended only by what it was
    /// listed as. **It acts on the entries it was first asked with** (B4): asked again with
    /// others, those are shown and not acted on; cut short, each agent's part the record holds
    /// is carried out again as it was decided, and an agent with none is decided now.
    fn processes(&self, action: &ActionId, entries: &[Entry]) -> Result<(CloseOutcome, bool), String> {
        let Some(first) = entries.first() else { return Ok((CloseOutcome::default(), false)) };
        let target = Value::Array(entries.iter().map(entry_json).collect()).to_string();
        let rec = self.record()?.accept(&action.0, 0, "processes", &target, &first.agent, None)?;
        if rec.stage == Stage::Done {
            return kept_outcome(rec.outcome.as_deref().unwrap_or_default());
        }
        let recorded = target_of(&rec.target)?;
        let mut out = CloseOutcome::default();
        for e in entries.iter().filter(|e| !recorded.contains(e)) {
            out.unverifiable.push(unverifiable(e, "not this action's: its record names other entries"));
        }
        let mut parts = match rec.stage {
            Stage::Issued => parts_of(rec.entries.as_deref().unwrap_or_default())?,
            _ => Vec::new(),
        };
        let mut agents: Vec<&AgentId> = Vec::new();
        for e in &recorded {
            if !agents.contains(&&e.agent) {
                agents.push(&e.agent);
            }
        }
        let table = self.table();
        for agent in agents {
            let mine: Vec<&Entry> = recorded.iter().filter(|e| &e.agent == agent).collect();
            let decided = parts.iter().rev().find(|p| &p.agent == agent && !p.sidecar).cloned();
            let o = match decided {
                Some(part) => self.replay(&*table, action, &part)?,
                None => self.of_agent(&*table, action, agent, &mine, &mut parts)?,
            };
            add(&mut out, o);
        }
        self.done(&action.0, 0, &out, false)?;
        Ok((out, false))
    }

    /// An agent's part the record holds, carried out again as it was decided (B4): in the
    /// agent's turn; with its lock when the part had it, and then under the fence it recorded
    /// (B5), or its open entries are `superseded`.
    fn replay(&self, table: &dyn Table, action: &ActionId, part: &Part) -> Result<CloseOutcome, String> {
        let mut sets = part.sets.iter().map(KeptSet::read).collect::<Result<Vec<_>, _>>()?;
        let held = if part.lock { self.hand(&part.agent, action, &|| true)? } else { None };
        let turn = if held.is_none() { Some(self.hands.turn(&part.agent)) } else { None };
        if part.lock {
            let why = match (&held, self.fence(&part.agent)) {
                (None, _) => Some("the agent's lock was not had".to_string()),
                (Some(_), Err(why)) => Some(format!("the fence cannot be read: {why}")),
                (Some(_), Ok(f)) if Some(f) != part.fence => Some("superseded: the agent was started again since its set was recorded".to_string()),
                _ => None,
            };
            if let Some(why) = why {
                for k in &mut sets {
                    k.close(&why);
                }
            }
        }
        let o = self.again(table, action, sets);
        drop((held, turn));
        Ok(o)
    }

    /// The entries of one agent, decided now: its part recorded before its first signal.
    fn of_agent(&self, table: &dyn Table, action: &ActionId, agent: &AgentId, mine: &[&Entry], parts: &mut Vec<Part>) -> Result<CloseOutcome, String> {
        // A generation listed as running, or the lock's holder itself in the order: the lock
        // comes only by ending its holder, 6.4's sequence (B1), never by waiting for it.
        if mine.iter().any(|e| e.listed == ListedAs::Generation || e.sidecar) {
            return self.not_answering(table, action, agent, mine, parts);
        }
        // Only a leftover by our exact marker of a generation `launch.json` does not name is
        // ended without the lock (6.0, B2); never without the agent's turn (B4).
        let fence_now = self.fence(agent);
        let free = |e: &Entry| e.listed == ListedAs::Leftover && matches!(&e.found, Found::Marker(m) if m.split_once('=').and_then(|(_, v)| generation_of(v)).is_some_and(|g| fence_now.as_ref().is_ok_and(|f| *f != g)));
        let (no_lock, with_lock): (Vec<&Entry>, Vec<&Entry>) = mine.iter().copied().partition(|e| free(e));
        let held = if with_lock.is_empty() { None } else { self.hand(agent, action, &|| true)? };
        let turn = if held.is_none() { Some(self.hands.turn(agent)) } else { None };
        let mut sets: Vec<Set> = no_lock.iter().map(|e| self.entry_set(table, e, &[], None)).collect();
        let fence = if with_lock.is_empty() { None } else { self.fence(agent).ok() };
        if !with_lock.is_empty() {
            let why_all = match (&held, self.fence(agent)) {
                (None, _) => Some("the agent's lock was not had".to_string()),
                (Some(_), Err(why)) => Some(format!("the fence cannot be read: {why}")),
                (Some(_), Ok(_)) => None,
            };
            for e in with_lock {
                let lock_bound = matches!(e.listed, ListedAs::LeftoverBySecond | ListedAs::HarnessLeft);
                let why = match &why_all {
                    Some(why) => Some(why.clone()),
                    None if lock_bound && e.fence != fence => Some("superseded: the agent was started again since it was listed".to_string()),
                    None if e.listed == ListedAs::HarnessLeft && !self.left_by(agent, e, fence.unwrap_or_default()) => Some("its sidecar's record no longer names it".to_string()),
                    None => None,
                };
                sets.push(self.entry_set(table, e, &[], why));
            }
        }
        let o = self.carry(table, action, parts, agent, fence, held.is_some(), sets);
        drop((held, turn));
        o
    }

    /// Whether `harness.json` still names the entry, of the generation `fence` (6.5's
    /// evidence), read with the lock held.
    fn left_by(&self, agent: &AgentId, e: &Entry, fence: u32) -> bool {
        let dir = self.s.data.join("agents").join(agent.as_str());
        workriver_sidecar::launch::HarnessFile::read_checked(&dir)
            .ok()
            .flatten()
            .filter(|h| h.generation == fence)
            .and_then(|h| h.identity())
            .is_some_and(|id| id.pid == e.pid && id.start == e.start && id.boot == e.boot)
    }
}

impl Exec {
    /// Ending a generation that does not answer (6.4): one sequence, one hand at each step.
    /// (1) The lock tried: free, the daemon is the hand: (4). (2) Held: the sidecar is, and the
    /// daemon's whole part is one signal to it, sent only when the entry the list marked as the
    /// sidecar, the identity in the lock's file and that process's descriptor of it agree;
    /// otherwise "sidecar not identified" and nothing is sent. (3) Still held a second after a
    /// close's forced end: KILL to it, read again; still held 3 s later, what is not settled is
    /// `unverifiable`. (4) With the lock, the fence, then each entry left checked again. Each
    /// step's part is recorded before its signal; the signal to the sidecar is decided again
    /// whenever it is sent, so a replay with no later part goes through the sequence again.
    fn not_answering(&self, table: &dyn Table, action: &ActionId, agent: &AgentId, mine: &[&Entry], parts: &mut Vec<Part>) -> Result<CloseOutcome, String> {
        let dir = self.s.data.join("agents").join(agent.as_str());
        let mut out = CloseOutcome::default();
        let turn = self.hands.turn(agent);
        let mut lock = match self.hands.try_lock(agent, &dir) {
            Tried::Taken(l) => Some(l),
            Tried::Held => None,
            Tried::Ours => return self.none_of(table, action, parts, agent, mine, "the lock is kept for a spawn of this agent"),
            Tried::Failed(e) => return self.none_of(table, action, parts, agent, mine, &format!("the instance lock: {e}")),
        };
        let mut sidecar_settled = None;
        if lock.is_none() {
            let Some(marked) = mine.iter().find(|e| e.sidecar) else {
                return self.none_of(table, action, parts, agent, mine, "sidecar not identified: the list marked no entry as the sidecar");
            };
            let agrees = |marked: &Entry| -> Result<(), String> {
                let fence = self.fence(agent)?;
                if marked.fence != Some(fence) {
                    return Err(format!("the entry was listed under {:?}; {} names {fence}", marked.fence, wl::LAUNCH_FILE));
                }
                match super::holding(&dir) {
                    super::Holding::Sidecar(id) if id.pid == marked.pid && id.start == marked.start && id.boot == marked.boot => Ok(()),
                    super::Holding::Sidecar(_) => Err("the lock's file names another process".into()),
                    super::Holding::Nothing(why) => Err(why),
                }
            };
            if let Err(why) = agrees(marked) {
                return self.none_of(table, action, parts, agent, mine, &format!("sidecar not identified: {why}"));
            }
            let mut set = self.entry_set(table, marked, &[marked.pid], None);
            self.issue(action, parts, Part { agent: agent.clone(), fence: marked.fence, lock: false, sidecar: true, sets: vec![set_json(&set)] })?;
            set.signal(table, libc::SIGTERM);
            lock = self.free_within(agent, &dir, self.s.bounds.young + Duration::from_secs(1));
            if lock.is_none() {
                if agrees(marked).is_ok() {
                    set.signal(table, libc::SIGKILL);
                }
                lock = self.free_within(agent, &dir, AFTER_KILL);
            }
            sidecar_settled = Some(marked.pid);
            add(&mut out, set.outcome(table));
        }
        let rest: Vec<&Entry> = mine.iter().copied().filter(|e| Some(e.pid) != sidecar_settled).collect();
        let (fence, why_all) = match (&lock, self.fence(agent)) {
            (None, _) => (None, Some("its sidecar still holds the agent".to_string())),
            (Some(_), Ok(f)) => (Some(f), None),
            (Some(_), Err(why)) => (None, Some(format!("the fence cannot be read: {why}"))),
        };
        let mut sets = Vec::new();
        for e in rest {
            let why = match &why_all {
                Some(why) => Some(why.clone()),
                None if e.fence != fence => Some("superseded: the agent was started again since it was listed".to_string()),
                None if e.listed == ListedAs::HarnessLeft && !self.left_by(agent, e, fence.unwrap_or_default()) => Some("its sidecar's record no longer names it".to_string()),
                None => None,
            };
            sets.push(self.entry_set(table, e, &[], why));
        }
        let o = self.carry(table, action, parts, agent, fence, lock.is_some(), sets)?;
        drop((lock, turn));
        add(&mut out, o);
        Ok(out)
    }

    /// The lock of `agent`, taken once it comes free within `d`; none if it does not.
    fn free_within(&self, agent: &AgentId, dir: &std::path::Path, d: Duration) -> Option<Lock> {
        let by = Instant::now() + d;
        loop {
            if let Tried::Taken(l) = self.hands.try_lock(agent, dir) {
                return Some(l);
            }
            if Instant::now() >= by {
                return None;
            }
            std::thread::sleep(POLL);
        }
    }
}

impl Exec {
    /// What is left of the launch's deadline of `agent`'s `generation` (2.7): read from its
    /// record; a launch with none gets one now (a row found `starting` whose record was lost).
    pub fn launch_left(&self, agent: &AgentId, generation: u32) -> Result<Duration, String> {
        let d = match self.record()?.deadline(agent, generation)? {
            Some(d) => d,
            None => {
                self.accept_launch(agent, generation, &ActionId::launch(agent, generation))?;
                self.record()?.deadline(agent, generation)?.ok_or("the launch's deadline is not there after it was written")?
            }
        };
        left(&d)
    }

    /// The launch of `agent`'s `generation` may have run (2.2).
    pub fn mark(&self, agent: &AgentId, generation: u32) -> Result<(), String> {
        self.record()?.mark(agent, generation)
    }
}
