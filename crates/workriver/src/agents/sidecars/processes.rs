//! The runtime's one read of this machine's processes for the list (sidecar.md 6.3): every
//! process whose marker has this data directory's tag, and every one with a readable
//! environment, no marker of ours and one of the second markers asked for; with what each
//! instance directory shows: its fence, the sidecar its lock's file names, the harness a dead
//! sidecar left. **These are one fact** (6.3): the fences are read before and after the rest,
//! and the read is made again while they differ. The rows' half of that fact is
//! `Agents::processes`'s, around this read. Nothing is signalled here; the lock is tried
//! through the hand, a candidate is admitted by a scan's one check, and what cannot be read is
//! said.

use std::path::Path;

use workriver_sidecar::launch::{self as wl, HarnessFile};
use workriver_sidecar::process::set::{Against, Ancestry};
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
fn marker(value: &str) -> Option<(AgentId, u32, &str)> {
    let mut w = value.splitn(3, '/');
    let agent = AgentId::parse(w.next()?).ok()?;
    let generation = w.next()?.parse().ok()?;
    Some((agent, generation, w.next()?))
}

impl Sidecars {
    /// The instance directories under `<data>/agents/`, by agent: none when there is no such
    /// directory yet; why, when it cannot be read. A name that is not an agent's id is not an
    /// instance directory.
    fn instance_dirs(&self) -> Result<Vec<AgentId>, String> {
        let agents = self.s.data.join("agents");
        let entries = match std::fs::read_dir(&agents) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("{} cannot be read: {e}", agents.display())),
        };
        let mut out = Vec::new();
        for e in entries {
            let e = e.map_err(|e| format!("{} cannot be read: {e}", agents.display()))?;
            if let Some(id) = e.file_name().to_str().and_then(|n| AgentId::parse(n).ok()) {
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
    fn dir_seen(&self, agent: &AgentId, fence: Result<u32, String>, boot: &str, table: &dyn Table, incomplete: &mut Vec<String>) -> DirSeen {
        let dir = self.dir(agent);
        let mut seen = DirSeen { agent: agent.clone(), fence, sidecar: None, left: None };
        const ACTS: &str = "an execution of the daemon acts on it: its lock and its harness were not read";
        // A reader's turn: after another reader's; none while an execution has the agent.
        let Some(mut turn) = self.exec.hands.read(agent, false) else {
            incomplete.push(format!("agent {agent}: {ACTS}"));
            return seen;
        };
        match turn.try_lock(&dir) {
            Tried::Failed(e) => incomplete.push(format!("agent {agent}: its instance lock cannot be tried: {e}")),
            Tried::Held { waiting } => match holding(&dir) {
                Holding::Sidecar(id) => seen.sidecar = Some(id),
                // The lock's waiter ran at the try: the holder may be its, for an instant.
                Holding::Nothing(_) if waiting => incomplete.push(format!("agent {agent}: {ACTS}")),
                Holding::Nothing(why) => incomplete.push(format!("agent {agent}: its instance lock is held, by nothing identified: {why}")),
            },
            Tried::Taken => {
                let h = match HarnessFile::read_checked(&dir) {
                    Ok(h) => h,
                    Err(why) => {
                        incomplete.push(format!("agent {agent}: {why}"));
                        return seen;
                    }
                };
                let Some(h) = h.filter(|h| seen.fence.as_ref().is_ok_and(|g| *g == h.generation)) else { return seen };
                let Some(id) = h.identity() else {
                    incomplete.push(format!("agent {agent}: its harness record of generation {} is not whole: the harness it names, if any, is not known", h.generation));
                    return seen;
                };
                if id.boot != boot {
                    return seen;
                }
                match table.row(id.pid) {
                    Ok(Some(r)) if r.start == id.start && !r.exited && r.mine => seen.left = Some((id, r.name)),
                    Ok(Some(r)) if r.start == id.start && !r.exited => incomplete.push(format!("agent {agent}: the harness its record names ({}) is another account's", id.pid)),
                    Ok(_) => {}
                    Err(e) => incomplete.push(format!("agent {agent}: the harness its record names ({}) cannot be read: {e}", id.pid)),
                }
            }
        }
        seen
    }

    /// [`crate::agents::Runtime::processes`]: the read, made again while its fences moved.
    pub(super) fn read_processes(&self, second: &[(String, String)]) -> Result<Seen, String> {
        let table = self.exec.table();
        for _ in 0..TRIES {
            let agents = self.instance_dirs()?;
            let before: Vec<Result<u32, String>> = agents.iter().map(|a| self.exec.fence(a)).collect();
            let boot = table.boot().map_err(|e| format!("the boot cannot be read: {e}"))?;
            let mut incomplete = Vec::new();
            let dirs: Vec<DirSeen> = agents.iter().zip(before.iter()).map(|(a, f)| self.dir_seen(a, f.clone(), &boot, &*table, &mut incomplete)).collect();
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
            let daemon = sweep::look(&self.s, Vec::new(), None, Vec::new()).daemon.now();
            let ancestry = Ancestry::new(&rows, daemon, &boot, stops);
            let procs = self.table(&*table, &rows, &ancestry, &boot, second, &mut incomplete);
            let mut dirs = dirs;
            for d in &mut dirs {
                // The harness a record names enters the list by the check every entry passes.
                let Some((id, _)) = &d.left else { continue };
                let admitted = match rows.iter().find(|r| r.pid == id.pid && r.start == id.start) {
                    Some(r) => admit(&ancestry, r, &mut incomplete),
                    // Gone since its row was read.
                    None => false,
                };
                if !admitted {
                    d.left = None;
                }
            }
            let after: Vec<Result<u32, String>> = agents.iter().map(|a| self.exec.fence(a)).collect();
            if before == after && self.instance_dirs()? == agents {
                return Ok(Seen { boot, procs, dirs, incomplete });
            }
        }
        Err(format!("the agents' starts changed under {TRIES} reads of the processes in a row"))
    }

    /// The processes of one listing (`rows`) that the list takes, by marker or by second
    /// marker, each with its command's name; what could not be looked at, by name. **A
    /// candidate is admitted as a scan admits one** ([`admit`]).
    fn table(&self, table: &dyn Table, rows: &[Row], ancestry: &Ancestry, boot: &str, second: &[(String, String)], incomplete: &mut Vec<String>) -> Vec<(Identity, SeenBy, String)> {
        let mut names: Vec<&str> = vec![wl::MARKER];
        for (n, _) in second {
            if !names.contains(&n.as_str()) {
                names.push(n);
            }
        }
        let me = std::process::id();
        let mut procs = Vec::new();
        for r in rows.iter().filter(|r| r.mine && !r.exited && r.pid != me) {
            let values = match table.env(r.pid, &names) {
                Env::Values(v) => v,
                Env::Failed(e) => {
                    incomplete.push(format!("the environment of {} could not be read: {e}", r.pid));
                    continue;
                }
                // Withheld by the system, or gone: it shows nothing (6.0, A4), as at a scan.
                Env::Unreadable | Env::Gone => continue,
            };
            let by = match values.first().cloned().flatten() {
                // Ours by its tag; a marker of another directory's tag is another start's,
                // which the second marker does not overrule (6.2).
                Some(v) => marker(&v).filter(|(_, _, tag)| *tag == self.s.tag).map(|(agent, generation, _)| SeenBy::Marker { agent, generation, value: v.clone() }),
                None => {
                    let shown = |n: &str| names.iter().position(|x| *x == n).and_then(|i| values.get(i).cloned().flatten());
                    second.iter().position(|(n, v)| shown(n).as_ref() == Some(v)).map(SeenBy::Second)
                }
            };
            if let Some(by) = by.filter(|_| admit(ancestry, r, incomplete)) {
                procs.push((Identity { pid: r.pid, start: r.start, boot: boot.to_string() }, by, r.name.clone()));
            }
        }
        procs
    }
}

/// The admission's one check (6.0, A2) for a candidate of the list: the daemon `<data>/lock`
/// names and what stands under it are never listed, a chain stopping at the sidecars the
/// directories showed; one of which that is not known is said, not listed.
fn admit(ancestry: &Ancestry, r: &Row, incomplete: &mut Vec<String>) -> bool {
    match ancestry.of(r) {
        Against::Nothing => true,
        Against::Daemon => false,
        Against::Unknown(why) => {
            incomplete.push(format!("process {} is not listed: {why}", r.pid));
            false
        }
    }
}
