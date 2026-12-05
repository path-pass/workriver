//! The sweep (sidecar.md 6.4): one execution of rule B (6.0) for `Marker`, `Before` and
//! `Processes`, in a thread of its own. **It ends in exactly one `Swept`**: the function
//! that registers the action as running owns a [`Guard`] that sends `failed` if it is dropped
//! without an end (a thread that could not be started, an error, a panic). Its record in
//! `machine.sqlite` is the action (the target it was first asked with, never the request's):
//! `accepted`, then `possibly_issued` before the first signal, then `done`. **One worker ever
//! passes an action's `possibly_issued`** (B4): the mark is written once, with the outcome the
//! action has if its worker is never heard of again; one found marked with no worker of it
//! running sends nothing and is done with that outcome. `accepted` is carried out by whoever
//! is asked; `done` is answered from the record. Who still wants the effect asks under a new
//! id, which reads the machine afresh. TERM, up to 2 s, KILL, up to 3 s.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use workriver_sidecar::file::Reader;
use workriver_sidecar::host::lock::{Holder, Lock};
use workriver_sidecar::launch as wl;
use workriver_sidecar::process::set::{Daemon, Kept, Look, Recorded, Set, State, Tie};
use workriver_sidecar::process::Row;
use workriver_sidecar::process::{Identity, System, Table};
use workriver_sidecar::protocol::{CloseOutcome, Process};

use super::hand::{Hands, Tried, Turn};
use super::record::{Deadline, Rec, Record, Stage};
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

/// What an entry an execution was about to signal is, when that execution is never heard of
/// again (B4).
pub(super) const INTERRUPTED_ENTRY: &str = "interrupted: it may have been signalled";
/// What such an execution says in `incomplete`.
pub(super) const INTERRUPTED: &str = "interrupted: workriver stopped during this sweep; what it was about to signal is not confirmed ended: read the list again";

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
            add(&mut out, s.outcome(table));
        }
        self.at("ended", action);
        out
    }

    /// The mark before the first signal (B4), written once: the outcome if the worker is never
    /// heard of again: what was decided so far, `now` (what is about to be signalled) and the
    /// entries still to be decided, each "interrupted".
    fn issue(&self, m: &mut Mark, now: CloseOutcome) -> Result<(), String> {
        if m.written {
            return Ok(());
        }
        let mut o = m.out.clone();
        add(&mut o, now);
        o.unverifiable.extend(m.later.iter().cloned());
        o.incomplete.push(INTERRUPTED.to_string());
        self.record()?.issued(&m.action.0, m.generation, &outcome_json(&o, false)?)?;
        m.written = true;
        self.at("issued", m.action);
        Ok(())
    }

    /// An execution's record before anything is read or sent (B4): `done`, its outcome; marked
    /// and no worker of it running (one that runs is not asked again: its end comes), done now
    /// with the outcome written beside its mark, nothing read or sent; `accepted`: none, it is
    /// carried out.
    fn answered(&self, action: &ActionId, generation: u32, rec: &Rec) -> Result<Option<(CloseOutcome, bool)>, String> {
        let kept = || kept_outcome(rec.outcome.as_deref().unwrap_or_default()).map(Some);
        match rec.stage {
            Stage::Accepted => Ok(None),
            Stage::Done => kept(),
            Stage::Issued => {
                self.record()?.interrupted(&action.0, generation)?;
                tracing::warn!(action = %action, "{INTERRUPTED}: ended with the outcome written beside its mark; nothing is sent");
                kept()
            }
        }
    }
}

/// One execution's mark (B4): whether it is written, and what it is made of: the outcome
/// decided so far (`out`) and the entries not decided yet (`later`, each "interrupted").
struct Mark<'a> {
    action: &'a ActionId,
    generation: u32,
    written: bool,
    out: CloseOutcome,
    later: Vec<Process>,
}

impl<'a> Mark<'a> {
    fn new(action: &'a ActionId, generation: u32) -> Mark<'a> {
        Mark { action, generation, written: false, out: CloseOutcome::default(), later: Vec::new() }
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

    /// One scan of what `by` names, the mark written, then the sequence.
    fn sweep(&self, table: &dyn Table, generation: u32, action: &ActionId, by: By) -> Result<CloseOutcome, String> {
        let look = look(&self.s, by.markers, by.second, by.sessions);
        let mut set = if look.markers.is_empty() && look.second.is_none() && look.sessions.is_empty() {
            Set::recorded(table, look, Vec::new())
        } else {
            Set::read(table, look)?
        };
        for i in by.incomplete {
            set.incomplete.push(i);
        }
        self.issue(&mut Mark::new(action, generation), set.interrupted(INTERRUPTED_ENTRY))?;
        Ok(self.end(table, action, std::slice::from_mut(&mut set)))
    }

    fn done(&self, id: &str, generation: u32, outcome: &CloseOutcome, superseded: bool) -> Result<(), String> {
        self.record()?.done(id, generation, &outcome_json(outcome, superseded)?)
    }
}

/// An outcome as the record keeps it, with whether it was superseded.
fn outcome_json(outcome: &CloseOutcome, superseded: bool) -> Result<String, String> {
    let mut v = serde_json::to_value(outcome).map_err(|e| e.to_string())?;
    v["superseded"] = json!(superseded);
    Ok(v.to_string())
}

/// The agent and the generation the record of a marker sweep or a launch names (`kind`): the
/// action is its record's, never the request's.
fn named(text: &str, kind: &str) -> Result<(AgentId, u32), String> {
    let bad = || "the record's target cannot be read".to_string();
    let v: Value = serde_json::from_str(text).map_err(|_| bad())?;
    let t = v.get(kind).ok_or_else(bad)?;
    let agent = t.get("agent").and_then(Value::as_str).and_then(|a| AgentId::parse(a).ok()).ok_or_else(bad)?;
    let generation = t.get("generation").and_then(Value::as_u64).and_then(|g| u32::try_from(g).ok()).ok_or_else(bad)?;
    Ok((agent, generation))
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
            SweepTarget::Before { generation, .. } => self.before(action, *generation),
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
    pub(super) fn before(&self, action: &ActionId, g: u32) -> Result<(CloseOutcome, bool), String> {
        let rec = self.record()?.read(&action.0, g)?.ok_or("the launch's record is not there")?;
        let (agent, g) = named(&rec.target, "before")?;
        if let Some((outcome, superseded)) = self.answered(action, g, &rec)? {
            // A spawn only with the lock kept since this sweep (B3): with none, as superseded.
            return Ok((outcome, superseded || !self.hands.keeps(&agent, g)));
        }
        let wanted = || !self.hands.is_told_off(&agent, g);
        let Some((turn, lock)) = self.hand(&agent, action, &wanted)? else {
            return Ok((CloseOutcome::default(), true));
        };
        if !wanted() {
            return Ok((CloseOutcome::default(), true));
        }
        let fence = self.fence(&agent)?;
        if fence >= g {
            self.done(&action.0, g, &CloseOutcome::default(), true)?;
            return Ok((CloseOutcome::default(), true));
        }
        let mut by = By::default();
        for h in 1..g {
            self.by_generation(&agent, h, h == fence, &mut by)?;
        }
        let outcome = self.sweep(&*self.table(), g, action, by)?;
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
        let (agent, g) = named(&rec.target, "marker")?;
        if let Some(answer) = self.answered(action, g, &rec)? {
            return Ok(answer);
        }
        let Some((_turn, _lock)) = self.hand(&agent, action, &|| true)? else {
            return Ok((CloseOutcome::default(), true));
        };
        let fence = self.fence(&agent)?;
        let mut by = By::default();
        self.by_generation(&agent, g, fence == g, &mut by)?;
        let outcome = self.sweep(&*self.table(), g, action, by)?;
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

/// The one listing an execution reads, shared by its entries (A2); why not, when it failed.
type Rows = Result<Vec<Row>, String>;

/// One outcome added to another.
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
    /// as every entry already taken is, by the admission's one check on the execution's one
    /// listing (`rows`, [`Set::recorded_on`]), a chain stopping at `stops`. With `why`: shown,
    /// never signalled.
    fn entry_set(&self, table: &dyn Table, rows: &Rows, e: &Entry, stops: &[u32], why: Option<String>) -> Set {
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
        Set::recorded_on(table, l, vec![kept], rows)
    }

    /// Sets decided: the mark, once, then the sequence.
    fn carry(&self, table: &dyn Table, m: &mut Mark, mut sets: Vec<Set>) -> Result<CloseOutcome, String> {
        let mut now = CloseOutcome::default();
        for s in &sets {
            add(&mut now, s.interrupted(INTERRUPTED_ENTRY));
        }
        self.issue(m, now)?;
        Ok(self.end(table, m.action, &mut sets))
    }

    /// Every entry of `mine` shown and not signalled, with why: nothing is sent or marked.
    fn none_of(&self, table: &dyn Table, rows: &Rows, mine: &[&Entry], why: &str) -> CloseOutcome {
        let mut out = CloseOutcome::default();
        for e in mine {
            add(&mut out, self.entry_set(table, rows, e, &[], Some(why.to_string())).outcome(table));
        }
        out
    }

    /// The user's sweep of entries as `Agents::processes()` gave them (6.4), agent by agent,
    /// each one's lock let go before the next is taken. Each is ended only by what it was
    /// listed as. **The entries are the record's** (B4): the request's make a record that is
    /// not there, and nothing more.
    fn processes(&self, action: &ActionId, entries: &[Entry]) -> Result<(CloseOutcome, bool), String> {
        let rec = match self.record()?.read(&action.0, 0)? {
            Some(rec) => rec,
            None => {
                let Some(first) = entries.first() else { return Ok((CloseOutcome::default(), false)) };
                let target = Value::Array(entries.iter().map(entry_json).collect()).to_string();
                self.record()?.accept(&action.0, 0, "processes", &target, &first.agent, None)?
            }
        };
        if let Some(answer) = self.answered(action, 0, &rec)? {
            return Ok(answer);
        }
        let recorded = target_of(&rec.target)?;
        let mut agents: Vec<&AgentId> = Vec::new();
        for e in &recorded {
            if !agents.contains(&&e.agent) {
                agents.push(&e.agent);
            }
        }
        let table = self.table();
        // One listing for the whole execution, shared by its entries (A2).
        let rows = table.list(None).map_err(|e| e.to_string());
        let mut m = Mark::new(action, 0);
        m.later = recorded.iter().map(|e| unverifiable(e, INTERRUPTED_ENTRY)).collect();
        for agent in agents {
            let mine: Vec<&Entry> = recorded.iter().filter(|e| &e.agent == agent).collect();
            m.later.retain(|p| !mine.iter().any(|e| e.pid == p.pid && e.start.to_string() == p.start));
            let o = self.of_agent(&*table, &rows, &mut m, agent, &mine)?;
            add(&mut m.out, o);
        }
        self.done(&action.0, 0, &m.out, false)?;
        Ok((m.out, false))
    }

    /// The entries of one agent, decided now, then carried.
    fn of_agent(&self, table: &dyn Table, rows: &Rows, m: &mut Mark, agent: &AgentId, mine: &[&Entry]) -> Result<CloseOutcome, String> {
        // A generation listed as running, or the lock's holder itself in the order: the lock
        // comes only by ending its holder, 6.4's sequence (B1), never by waiting for it.
        if mine.iter().any(|e| e.listed == ListedAs::Generation || e.sidecar) {
            return self.not_answering(table, rows, m, agent, mine);
        }
        // Only a leftover by our exact marker of a generation `launch.json` does not name is
        // ended without the lock (6.0, B2); never without the agent's turn (B4).
        let fence_now = self.fence(agent);
        let free = |e: &Entry| e.listed == ListedAs::Leftover && matches!(&e.found, Found::Marker(m) if m.split_once('=').and_then(|(_, v)| generation_of(v)).is_some_and(|g| fence_now.as_ref().is_ok_and(|f| *f != g)));
        let (no_lock, with_lock): (Vec<&Entry>, Vec<&Entry>) = mine.iter().copied().partition(|e| free(e));
        let held = if with_lock.is_empty() { None } else { self.hand(agent, m.action, &|| true)? };
        let turn = if held.is_none() { Some(self.hands.turn(agent)) } else { None };
        let mut sets: Vec<Set> = no_lock.iter().map(|e| self.entry_set(table, rows, e, &[], None)).collect();
        if !with_lock.is_empty() {
            let (fence, why_all) = match (&held, self.fence(agent)) {
                (None, _) => (None, Some("the agent's lock was not had".to_string())),
                (Some(_), Err(why)) => (None, Some(format!("the fence cannot be read: {why}"))),
                (Some(_), Ok(f)) => (Some(f), None),
            };
            for e in with_lock {
                let lock_bound = matches!(e.listed, ListedAs::LeftoverBySecond | ListedAs::HarnessLeft);
                let why = match &why_all {
                    Some(why) => Some(why.clone()),
                    None if lock_bound && e.fence != fence => Some("superseded: the agent was started again since it was listed".to_string()),
                    None if e.listed == ListedAs::HarnessLeft && !self.left_by(agent, e, fence.unwrap_or_default()) => Some("its sidecar's record no longer names it".to_string()),
                    None => None,
                };
                sets.push(self.entry_set(table, rows, e, &[], why));
            }
        }
        let o = self.carry(table, m, sets);
        // The lock before the turn: while the turn is held, nothing reads the lock as a stranger's.
        if let Some((turn, lock)) = held {
            drop(lock);
            drop(turn);
        }
        drop(turn);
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
    /// `unverifiable`. (4) With the lock, the fence, then each entry left checked again. The
    /// mark is written before the first of these signals.
    fn not_answering(&self, table: &dyn Table, rows: &Rows, m: &mut Mark, agent: &AgentId, mine: &[&Entry]) -> Result<CloseOutcome, String> {
        let dir = self.s.data.join("agents").join(agent.as_str());
        let mut out = CloseOutcome::default();
        let turn = self.hands.turn(agent);
        let mut lock = match self.hands.try_lock(agent, &dir) {
            Tried::Taken(l) => Some(l),
            Tried::Held => None,
            Tried::Ours => return Ok(self.none_of(table, rows, mine, "the lock is kept for a spawn of this agent")),
            Tried::Failed(e) => return Ok(self.none_of(table, rows, mine, &format!("the instance lock: {e}"))),
        };
        let mut sidecar_settled = None;
        if lock.is_none() {
            let Some(marked) = mine.iter().find(|e| e.sidecar) else {
                return Ok(self.none_of(table, rows, mine, "sidecar not identified: the list marked no entry as the sidecar"));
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
                return Ok(self.none_of(table, rows, mine, &format!("sidecar not identified: {why}")));
            }
            let mut set = self.entry_set(table, rows, marked, &[marked.pid], None);
            // What this sequence may signal, the sidecar and every entry after it.
            self.issue(m, CloseOutcome { unverifiable: mine.iter().map(|e| unverifiable(e, INTERRUPTED_ENTRY)).collect(), ..CloseOutcome::default() })?;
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
            sets.push(self.entry_set(table, rows, e, &[], why));
        }
        let o = self.carry(table, m, sets)?;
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
