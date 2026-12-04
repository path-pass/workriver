//! The runtime's one read of this machine's processes for the list (sidecar.md 6.3): every
//! process whose marker has this data directory's tag, and every one with a readable
//! environment, no marker of ours and one of the second markers asked for; with what each
//! instance directory shows: its fence, the sidecar its lock's file names, the harness a dead
//! sidecar left. **These are one fact** (6.3): the fences are read before and after the rest,
//! and the read is made again while they differ. The rows' half of that fact is
//! `Agents::processes`'s, around this read. Nothing is signalled here.

use std::path::Path;

use workriver_sidecar::host::lock;
use workriver_sidecar::launch::{self as wl, HarnessFile};
use workriver_sidecar::process::{self, Env, Identity, System, Table};

use super::{Holding, Sidecars, holding, lock as guard};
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
    /// and that holds it; or, with its lock free (taken without a wait and let go at once),
    /// the live harness `harness.json` names of the generation `launch.json` names.
    fn dir_seen(&self, agent: &AgentId, fence: Result<u32, String>, boot: &str) -> DirSeen {
        let dir = self.dir(agent);
        let mut seen = DirSeen { agent: agent.clone(), fence, sidecar: None, left: None };
        match lock::try_once(&dir) {
            Err(lock::Refused::Held) => {
                if let Holding::Sidecar(id) = holding(&dir) {
                    seen.sidecar = Some(id);
                }
            }
            Err(_) => {}
            Ok(_held) => {
                let named = HarnessFile::read_checked(&dir).ok().flatten().filter(|h| seen.fence.as_ref().is_ok_and(|g| *g == h.generation)).and_then(|h| h.identity());
                seen.left = named.filter(|id| id.boot == boot && process::running(id.pid, id.start) == Ok(true));
            }
        }
        seen
    }

    /// [`crate::agents::Runtime::processes`]: the read, made again while its fences moved.
    pub(super) fn read_processes(&self, second: &[(String, String)]) -> Result<Seen, String> {
        for _ in 0..TRIES {
            let agents = self.instance_dirs()?;
            let before: Vec<Result<u32, String>> = agents.iter().map(|a| self.exec.fence(a)).collect();
            let boot = process::boot().map_err(|e| format!("the boot cannot be read: {e}"))?;
            let dirs: Vec<DirSeen> = agents.iter().zip(before.iter()).map(|(a, f)| self.dir_seen(a, f.clone(), &boot)).collect();
            #[cfg(feature = "stand-in")]
            {
                // Taken out first: the gates' lock is not held while the test holds the read.
                let listing = guard(&self.exec.gates).listing.clone();
                if let Some(held) = listing {
                    held();
                }
            }
            let (procs, incomplete) = self.table(&System, &boot, second)?;
            let after: Vec<Result<u32, String>> = agents.iter().map(|a| self.exec.fence(a)).collect();
            if before == after && self.instance_dirs()? == agents {
                return Ok(Seen { boot, procs, dirs, incomplete });
            }
        }
        Err(format!("the agents' starts changed under {TRIES} reads of the processes in a row"))
    }

    /// The processes of one listing of `table` that the list takes, by marker or by second
    /// marker; what could not be looked at, by name.
    #[allow(clippy::type_complexity)]
    fn table(&self, table: &dyn Table, boot: &str, second: &[(String, String)]) -> Result<(Vec<(Identity, SeenBy)>, Vec<String>), String> {
        let rows = table.list(None).map_err(|e| format!("the processes cannot be listed: {e}"))?;
        let mut names: Vec<&str> = vec![wl::MARKER];
        for (n, _) in second {
            if !names.contains(&n.as_str()) {
                names.push(n);
            }
        }
        let me = std::process::id();
        let (mut procs, mut incomplete) = (Vec::new(), Vec::new());
        for r in rows.iter().filter(|r| r.mine && !r.exited && r.pid != me) {
            let values = match table.env(r.pid, &names) {
                Env::Values(v) => v,
                Env::Failed(e) => {
                    incomplete.push(format!("the environment of {} could not be read: {e}", r.pid));
                    continue;
                }
                Env::Unreadable | Env::Gone => continue,
            };
            let id = Identity { pid: r.pid, start: r.start, boot: boot.to_string() };
            match values.first().cloned().flatten() {
                // Ours by its tag; a marker of another directory's tag is another start's,
                // which the second marker does not overrule (6.2).
                Some(v) => {
                    let ours = marker(&v).filter(|(_, _, tag)| *tag == self.s.tag).map(|(a, g, _)| (a, g));
                    if let Some((agent, generation)) = ours {
                        procs.push((id, SeenBy::Marker { agent, generation, value: v }));
                    }
                }
                None => {
                    let shown = |n: &str| names.iter().position(|x| *x == n).and_then(|i| values.get(i).cloned().flatten());
                    if let Some(i) = second.iter().position(|(n, v)| shown(n).as_ref() == Some(v)) {
                        procs.push((id, SeenBy::Second(i)));
                    }
                }
            }
        }
        Ok((procs, incomplete))
    }
}
