//! One backup, in its order (runtime.md 6.2). The rule it holds at every stop: what is in the
//! folder's `database/` has all its attachments in `attachments/`. And of the data directory: it
//! is read, and one copy is made in it, which has no name there any more once it is made. What a
//! kill left before that is gone at the next start.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use super::folder::{Folder, Go, Step};
use super::runner::Pulse;
use super::store::{Backup, Counts, Disk, Failed};
use super::{JobsStore, O, Place};
use crate::files;

/// The copy while it is made, beside the database.
fn scratch(data: &Path) -> PathBuf {
    data.join("backup.part")
}

/// Removes the copy a stopped run left in the data directory.
pub(super) fn clear(data: &Path) -> io::Result<()> {
    match std::fs::remove_file(scratch(data)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The name of the copy in the data directory: gone when this is dropped, however that comes.
struct Scratch<'a>(&'a Path);

impl Drop for Scratch<'_> {
    fn drop(&mut self) {
        if let Err(e) = clear(self.0) {
            tracing::warn!(error = %e, "the backup's copy in the data directory cannot be removed");
        }
    }
}

fn unmade(e: io::Error) -> Failed {
    tracing::warn!(error = %e, "the backup's copy in the data directory");
    match e.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Failed::DiskFull { disk: Disk::Data },
        kind => Failed::Copy { error: format!("{kind:?}") },
    }
}

/// Whether the data directory's disk has room for the copy, for SQLite's second one while it
/// rewrites that (in the system's temporary directory, mostly on the same disk, and without a
/// name), and for as much again: the full disk is not to be met by the live database.
fn room(data: &Path) -> Result<(), Failed> {
    let size: u64 = ["workriver.sqlite", "workriver.sqlite-wal"].iter().filter_map(|f| data.join(f).metadata().ok()).map(|m| m.len()).sum();
    let disk = rustix::fs::statvfs(data).map_err(|e| unmade(e.into()))?;
    if disk.f_bavail.saturating_mul(disk.f_frsize) < size.saturating_mul(3) { Err(Failed::DiskFull { disk: Disk::Data }) } else { Ok(()) }
}

/// Carries out the backup `what` that began at `begun`. `go` is asked before each step.
pub(super) fn run<B: JobsStore>(b: &B, place: Place<'_>, what: &Backup, begun: SystemTime, pulse: &Arc<Pulse>, go: Go<'_>) -> Result<Counts, Failed> {
    // Looked at before the work of the copy, and not changed before it is made.
    let folder = Folder::open(what, place.me)?;
    clear(place.data).map_err(unmade)?;
    room(place.data)?;
    let path = scratch(place.data);
    let name = Scratch(place.data);
    OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path).map_err(unmade)?;
    let named = b.copy(O, &path, pulse)?;
    // Read from its handle from here on: a kill in all that follows leaves nothing in the data
    // directory.
    let mut made = File::open(&path).map_err(unmade)?;
    drop(name);
    go(Step::Copied)?;
    let (attachments, copies) = (folder.attachments(go)?, folder.copies(go)?);

    let store = files::dir(place.data);
    let mut written = 0;
    for a in &named {
        let lost = |e: io::Error| {
            tracing::warn!(error = %e, sha256 = a.sha256, "an attachment cannot be backed up");
            Failed::Attachment { name: a.name.clone() }
        };
        written += u32::from(attachments.put(&a.sha256, a.size, || File::open(store.join(&a.sha256)), lost, go)?);
    }
    let copy = copies.put(begun, &mut made, unmade, go)?;
    let (left, bytes) = copies.keep(what.copies, &copy, go)?;
    Ok(Counts { copy, copies: left, attachments: named.len() as u32, written, bytes: bytes + attachments.bytes()? })
}

#[cfg(test)]
mod tests;
