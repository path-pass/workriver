//! The runtime's one read of this machine's processes for the list (sidecar.md 6.3): every
//! process whose marker has this data directory's tag; with what each instance directory
//! shows: its fence, the sidecar its lock's file names, the harness a dead
//! sidecar left. **These are one fact** (6.3): the fences are read before and after the rest,
//! and the read is made again while they differ. The rows' half of that fact is
//! `Agents::processes`'s, around this read. The list sends nothing. At the machine service's
//! start only, `end_old_sidecars` sends KILL to the sidecars of before (2.1).

use std::path::Path;
use std::time::Instant;

use workriver_sidecar::host::lock::Holder;
use workriver_sidecar::launch::{self as wl, HarnessFile};
use workriver_sidecar::process::set::{Against, Ancestry, Index, Kept, Set, Tie, index};
use workriver_sidecar::process::{Env, Identity, Row, Table};

use super::hand::Tried;
use super::{Holding, Sidecars, holding, sweep};
#[cfg(feature = "stand-in")]
use super::lock as guard;
use crate::agents::runtime::{DirSeen, Seen, SeenBy};
use crate::ids::AgentId;

/// A read whose fences moved under it is made again at most this many times; then the list
/// is not given (its fact could not be read as one).
const TRIES: usize = 5;

#[derive(Default)]
struct Failures {
    lines: Vec<String>,
    owners: Vec<Option<AgentId>>,
}

impl Failures {
    fn push(&mut self, owner: Option<&AgentId>, why: String) {
        self.lines.push(why);
        self.owners.push(owner.cloned());
    }
}

/// The fence of the instance directory `dir` (6.0, B5): the generation `launch.json` names, 0
/// with none; why not, when it is there and cannot be read.
pub(super) fn fence(dir: &Path) -> Result<u32, String> {
    match std::fs::symlink_metadata(dir.join(wl::LAUNCH_FILE)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(format!("{} cannot be looked at: {e}", wl::LAUNCH_FILE)),
        Ok(_) => wl::Launch::read(dir).map(|l| l.generation),
    }
}

/// The marker's value as the sidecar writes it (`<agent id>/<generation>/<tag>`, 6.2), split;
/// none for anything else.
pub(super) fn marker(value: &str) -> Option<(AgentId, u32, &str)> {
    let mut w = value.splitn(3, '/');
    let agent = AgentId::parse(w.next()?).ok()?;
    let generation = w.next()?.parse().ok()?;
    Some((agent, generation, w.next()?))
}

impl Sidecars {
    /// Once, with the machine lock held, before this start takes orders. The opening
    /// names only sidecars we could not prove gone. None means the start is unknown.
    /// Ordinary looks handle any harness left behind (6.5).
    pub fn end_old_sidecars(&self) -> Result<Vec<(AgentId, Option<u32>)>, String> {
        let table = self.exec.table();
        let me = Holder::me(None).map_err(|e| format!("the machine service cannot identify itself: {e}"))?;
        if sweep::look(&self.s, vec![]).daemon.now()? != me.identity() {
            return Err(format!("{} names another process", self.s.data.join("lock").display()));
        }
        let rows = index(Ok(table.list(None).map_err(|e| format!("the processes cannot be listed: {e}"))?));
        let mut pending = self.instance_dirs()?;
        tracing::info!(count = pending.len(), "instance directories at machine start");
        let mut left = Vec::new();
        let mut keep = |agent: &AgentId, generation: Option<u32>, why: &str| {
            tracing::warn!(%agent, ?generation, why, "previous sidecar not confirmed gone");
            left.push((agent.clone(), generation));
        };

        // A child inherits the lock at fork and writes its Holder after exec.
        // Check those locks together. A free lock proves that no sidecar can
        // still act for that agent (B1). Its process may still be exiting.
        let mut sent = Vec::new();
        let by = Instant::now() + self.s.bounds.look_most;
        loop {
            let last = Instant::now() >= by;
            let mut ready = Vec::new();
            pending.retain(|agent| {
                let dir = self.dir(agent);
                let mut turn = self.exec.hands.turn(agent);
                let lock = turn.try_lock(&dir);
                if matches!(lock, Tried::Taken) {
                    return false;
                }
                let generation = match self.exec.fence(agent) {
                    Ok(n) if n > 0 => n,
                    fence => {
                        // The lock's file alone may name a start, never a signal target.
                        let n = Holder::read(&dir.join(wl::LOCK_FILE)).ok().and_then(|h| h.generation).filter(|n| *n > 0);
                        let why = match lock {
                            Tried::Failed(why) => why,
                            _ => fence.err().unwrap_or_else(|| "no launch number".into()),
                        };
                        keep(agent, n, &why);
                        return false;
                    }
                };
                match holding(&dir) {
                    Holding::Sidecar(id) => ready.push((agent.clone(), generation, id, turn)),
                    Holding::Nothing(why) if last => keep(agent, Some(generation), &why),
                    Holding::Nothing(_) => return true,
                }
                false
            });
            for (agent, generation, id, _turn) in ready {
                match self.kill_old(&*table, &rows, &agent, generation, &id) {
                    Ok(()) => sent.push((agent, generation)),
                    Err(why) => keep(&agent, Some(generation), &why),
                }
            }
            if pending.is_empty() {
                break;
            }
            std::thread::sleep(self.s.bounds.look_first.min(by.saturating_duration_since(Instant::now())));
        }

        // One deadline for all the locks. Once free, each proves that the
        // sidecar can no longer act for its agent, even if it is still exiting (B1).
        let by = Instant::now() + sweep::AFTER_KILL;
        for (agent, generation) in sent {
            let mut turn = self.exec.hands.turn(&agent);
            if !self.exec.free_within(&mut turn, &self.dir(&agent), by.saturating_duration_since(Instant::now())) {
                keep(&agent, Some(generation), "the instance lock could not be taken after KILL");
            }
        }
        Ok(left)
    }

    /// `holding` found a descriptor of the lock's file. The send checks the exact
    /// marker in the process's own environment. Neither proves who owns the lock.
    fn kill_old(&self, table: &dyn Table, rows: &Index, agent: &AgentId, generation: u32, id: &Identity) -> Result<(), String> {
        let expected = format!("{agent}/{generation}/{}", self.s.tag);
        // recorded_on checks ancestry only for a row in this listing.
        if rows.as_ref().ok().and_then(|rows| rows.get(&id.pid)).is_none_or(|r| r.start != id.start) {
            return Err(format!("process {} with start {} is absent from the listing", id.pid, id.start));
        }
        let look = sweep::look(&self.s, vec![expected.clone()]);
        let entry = Kept::open(id.clone(), Tie::Marker(expected), String::new());
        let mut set = Set::recorded_on(table, look, vec![entry], rows);
        set.signal(table, libc::SIGKILL);
        let sent = set.entries()[0].sends() != 0;
        let outcome = if sent {
            Ok(())
        } else {
            let result = set.outcome(table);
            if let Some(p) = result.unverifiable.into_iter().next() {
                Err(p.why.unwrap_or_else(|| "the process could not be verified".into()))
            } else if !result.ended.is_empty() {
                Err("the named process was gone without a send".into())
            } else {
                Err("KILL was refused".into())
            }
        };
        tracing::warn!(%agent, generation, pid = id.pid, start = id.start, sig = libc::SIGKILL, sent, ?outcome, "ending a previous sidecar");
        outcome
    }

    /// The instance directories under `<data>/agents/`, by agent: none when there is no such
    /// directory yet; why, when it cannot be read. A name that is not an agent's id is not an
    /// instance directory.
    pub(crate) fn instance_dirs(&self) -> Result<Vec<AgentId>, String> {
        let agents = self.s.data.join("agents");
        let directory = |path: &Path| crate::agents::output::directory(path).map_err(|e| e.to_string());
        if !directory(&agents)? { return Ok(Vec::new()) }
        let entries = match std::fs::read_dir(&agents) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("{} cannot be read: {e}", agents.display())),
        };
        let mut out = Vec::new();
        for e in entries {
            let e = e.map_err(|e| format!("{} cannot be read: {e}", agents.display()))?;
            if let Some(id) = e.file_name().to_str().and_then(|n| AgentId::parse(n).ok()) && directory(&e.path())? {
                out.push(id);
            }
        }
        out.sort();
        Ok(out)
    }

    /// What the directory of `agent` shows beside its fence: the sidecar its lock's file names
    /// and that holds it; or, with its lock free (taken in a reader's turn, without a wait, and
    /// let go with it), the live harness `harness.json` names of the generation `launch.json`
    /// names, by the table's reading. **What it cannot read is said** in `incomplete`, never
    /// taken for nothing: a lock held by nothing identified, one that cannot be tried, an
    /// execution of this runtime acting on the agent (its turn, or a lock held by nothing
    /// identified while the lock's waiter runs: its instant), a `harness.json` that cannot be read or
    /// is not whole, a harness whose running cannot be read. The harness is admitted after,
    /// with every entry ([`Ancestry`]).
    fn dir_seen(&self, agent: &AgentId, fence: Result<u32, String>, boot: &str, table: &dyn Table, failures: &mut Failures) -> DirSeen {
        let dir = self.dir(agent);
        let mut seen = DirSeen { agent: agent.clone(), fence, sidecar: None, left: None };
        let mut report = |why: &str| failures.push(Some(agent), format!("agent {agent}: {why}"));
        const ACTS: &str = "an execution of the daemon acts on it: its lock and its harness were not read";
        // A reader's turn: after another reader's; none while an execution has the agent.
        let Some(mut turn) = self.exec.hands.read(agent, false) else {
            report(ACTS);
            return seen;
        };
        match turn.try_lock(&dir) {
            Tried::Failed(e) => report(&format!("its instance lock cannot be tried: {e}")),
            Tried::Held { waiting } => match holding(&dir) {
                Holding::Sidecar(id) => seen.sidecar = Some(id),
                // The lock's waiter ran at the try: the holder may be its, for an instant.
                Holding::Nothing(_) if waiting => report(ACTS),
                Holding::Nothing(why) => report(&format!("its instance lock is held, by nothing identified: {why}")),
            },
            Tried::Taken => {
                let h = match HarnessFile::read_checked(&dir) {
                    Ok(h) => h,
                    Err(why) => {
                        report(&why);
                        return seen;
                    }
                };
                let Some(h) = h.filter(|h| seen.fence.as_ref().is_ok_and(|g| *g == h.generation)) else { return seen };
                let Some(id) = h.identity() else {
                    report(&format!("its harness record of generation {} is not whole: the harness it names, if any, is not known", h.generation));
                    return seen;
                };
                if id.boot != boot {
                    return seen;
                }
                match table.row(id.pid) {
                    Ok(Some(r)) if r.start == id.start && !r.exited && r.mine => seen.left = Some((id, r.name)),
                    Ok(Some(r)) if r.start == id.start && !r.exited => report(&format!("the harness its record names ({}) is another account's", id.pid)),
                    Ok(_) => {}
                    Err(e) => report(&format!("the harness its record names ({}) cannot be read: {e}", id.pid)),
                }
            }
        }
        seen
    }

    /// [`crate::agents::Runtime::processes`]: the read, made again while its fences moved.
    pub(super) fn read_processes(&self) -> Result<Seen, String> {
        let table = self.exec.table();
        for _ in 0..TRIES {
            let agents = self.instance_dirs()?;
            let before: Vec<Result<u32, String>> = agents.iter().map(|a| self.exec.fence(a)).collect();
            let boot = table.boot().map_err(|e| format!("the boot cannot be read: {e}"))?;
            let mut failures = Failures::default();
            let dirs: Vec<DirSeen> = agents.iter().zip(before.iter()).map(|(a, f)| self.dir_seen(a, f.clone(), &boot, &*table, &mut failures)).collect();
            #[cfg(feature = "stand-in")]
            {
                // Taken out first: the gates' lock is not held while the test holds the read.
                let listing = guard(&self.exec.gates).listing.clone();
                if let Some(held) = listing {
                    held();
                }
            }
            let stops: Vec<u32> = dirs.iter().filter_map(|d| d.sidecar.as_ref().map(|id| id.pid)).collect();
            let rows = table.list(None).map_err(|e| format!("the processes cannot be listed: {e}"))?;
            let daemon = sweep::look(&self.s, Vec::new()).daemon.now();
            let ancestry = Ancestry::new(&rows, daemon, &boot, stops);
            let procs = self.table(&*table, &rows, &ancestry, &boot, &mut failures);
            let mut dirs = dirs;
            for d in &mut dirs {
                // The harness a record names enters the list by the check every entry passes.
                let Some((id, _)) = &d.left else { continue };
                let admitted = match rows.iter().find(|r| r.pid == id.pid && r.start == id.start) {
                    Some(r) => admit(&ancestry, r, &d.agent, &mut failures),
                    // Gone since its row was read.
                    None => false,
                };
                if !admitted {
                    d.left = None;
                }
            }
            let after: Vec<Result<u32, String>> = agents.iter().map(|a| self.exec.fence(a)).collect();
            if before == after && self.instance_dirs()? == agents {
                return Ok(Seen { boot, procs, dirs, incomplete: failures.lines, owners: failures.owners, git: None });
            }
        }
        Err(format!("the agents' starts changed under {TRIES} reads of the processes in a row"))
    }

    /// The processes of one listing (`rows`) that the list takes, by our marker, each with
    /// its command's name; what could not be looked at, by name. **A candidate is admitted as
    /// a scan admits one** ([`admit`]).
    fn table(&self, table: &dyn Table, rows: &[Row], ancestry: &Ancestry, boot: &str, failures: &mut Failures) -> Vec<(Identity, SeenBy, String)> {
        let names = [wl::MARKER];
        let me = std::process::id();
        let mut procs = Vec::new();
        for r in rows.iter().filter(|r| r.mine && !r.exited && r.pid != me) {
            let values = match table.env(r.pid, &names) {
                Env::Values(v) => v,
                Env::Failed(e) => {
                    failures.push(None, format!("the environment of {} could not be read: {e}", r.pid));
                    continue;
                }
                // Withheld by the system, or gone: it shows nothing (6.0, A4), as at a scan.
                Env::Unreadable | Env::Gone => continue,
            };
            // Ours by its tag; a marker of another directory's tag is another start's (6.2).
            let by = values.first().cloned().flatten().and_then(|v| marker(&v).filter(|(_, _, tag)| *tag == self.s.tag).map(|(agent, generation, _)| SeenBy { agent, generation, value: v.clone() }));
            if let Some(by) = by.filter(|by| admit(ancestry, r, &by.agent, failures)) {
                procs.push((Identity { pid: r.pid, start: r.start, boot: boot.to_string() }, by, r.name.clone()));
            }
        }
        procs
    }
}

/// The admission's one check (6.0, A2) for a candidate of the list: the daemon `<data>/lock`
/// names and what stands under it are never listed, a chain stopping at the sidecars the
/// directories showed; one of which that is not known is said, not listed.
fn admit(ancestry: &Ancestry, r: &Row, agent: &AgentId, failures: &mut Failures) -> bool {
    match ancestry.of(r) {
        Against::Nothing => true,
        Against::Daemon => false,
        Against::Unknown(why) => {
            failures.push(Some(agent), format!("process {} is not listed: {why}", r.pid));
            false
        }
    }
}
