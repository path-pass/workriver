//! What a daemon's data directory still has running, shown the same way on every system: for
//! each instance directory, its sidecar (the instance lock, which only a running sidecar
//! holds) and its harness (the pid and start time its sidecar recorded, read again through
//! the sidecar's process table, `workriver_sidecar::process`). No process is listed by name,
//! arguments or environment, no system tool is run, and nothing is signalled.

use std::path::Path;

use workriver_sidecar::launch::HarnessFile;

/// A process that has exited no longer runs, even before its parent reaps it.
pub fn alive(pid: u32, start: u64) -> bool {
    workriver_sidecar::process::runs(&workriver_sidecar::process::System, pid, start).unwrap()
}

/// What of the instance directory `dir` is not shown to have ended: its sidecar while its
/// instance lock is held (or cannot be tried); its harness while its record names a process
/// that runs. Where a fake harness logged that it ran (`harness.log`, the process tests'
/// fixtures), a record that names no process whole is not shown ended either.
pub fn unended(dir: &Path, unknown: &mut Vec<String>) -> Vec<String> {
    let mut left = Vec::new();
    if workriver_sidecar::host::lock::try_once(dir).is_err() {
        left.push(format!("the sidecar of {}: its lock is held or cannot be tried", dir.display()));
    }
    match HarnessFile::read_checked(dir) {
        Ok(Some(HarnessFile { pid: Some(pid), start: Some(start), .. })) if start > 0 => {
            if alive(pid, start) {
                left.push(format!("the harness {pid} of {}", dir.display()));
            }
        }
        other if dir.join("harness.log").exists() => unknown.push(format!("the harness of {}: its identity cannot be read ({other:?})", dir.display())),
        _ => {}
    }
    left
}

/// [`unended`] of every instance directory of the data directory `data` (`<data>/agents/*`):
/// what a stopped daemon must not leave. A directory with no `agents/` has started nothing;
/// one that cannot be read is an error, never an empty list.
pub fn left(data: &Path) -> Result<Vec<String>, String> {
    let agents = data.join("agents");
    let entries = match std::fs::read_dir(&agents) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{} cannot be read: {e}", agents.display())),
    };
    let mut left = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("{} cannot be read: {e}", agents.display()))?;
        if instance(&entry.path()) {
            let running = unended(&entry.path(), &mut left);
            left.extend(running);
        }
    }
    Ok(left)
}

/// Whether an entry of `<data>/agents/` is an agent's instance directory: its name an agent's
/// id (the runtime's record, `machine.sqlite`, sits beside them).
pub fn instance(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| workriver::ids::AgentId::parse(n).is_ok())
}
