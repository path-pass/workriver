//! What a machine's card says of the code (machines.md 5.7 and 8): which git its service runs, and
//! what the copies take where they are. Both are found out as the card is read, by nothing else, and
//! neither holds it up: a git or a disk may take its time, or never answer.
use std::ffi::OsStr;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use workriver_scan::{GitHere, REQUIRED};

use super::Disk;
use crate::ids::RepositoryId;

/// The longest that a card waits for either.
pub const CARD_WITHIN: Duration = Duration::from_secs(2);
/// The longest that either goes on after that. A walk of a cold disk that a card did not wait for
/// has read it into memory for the next one.
const ENDS_WITHIN: Duration = Duration::from_secs(30);

/// What the copies take on their disk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(export_to = "wire.ts", rename = "CodeCopies")]
pub enum Taken {
    Measured { bytes: u64 },
    /// Not within [`CARD_WITHIN`]: a slow disk, or very many files.
    Unfinished,
    /// Their directory is away or cannot be read; the log says why.
    Unreadable,
}

/// The git on the `PATH` of a machine's service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Git {
    Found { version: String },
    /// There, and no code is read or copied with it.
    TooOld { version: String, required: String },
    Missing,
}

/// Something found out on a thread of its own, **one at a time**: who asks meanwhile gets what
/// that one finds and waits no longer than its first asker does. So what never answers holds one
/// thread, and a card that is read again and again waits for it once.
pub(super) struct Asked<T>(pub(super) Mutex<Option<Asking<T>>>);

/// Since when, the thread, and what it found.
type Asking<T> = (Instant, JoinHandle<()>, Found<T>);
type Found<T> = Arc<(Mutex<Option<T>>, Condvar)>;

impl<T: Clone + Send + 'static> Asked<T> {
    pub(super) const fn new() -> Self { Self(Mutex::new(None)) }

    /// None: it was not found out `within` that time.
    pub(super) fn get(&self, within: Duration, find: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let mut now = self.0.lock().unwrap();
        if now.as_ref().is_none_or(|(_, finds, _)| finds.is_finished()) {
            let found = Found::default();
            let tell = Arc::clone(&found);
            let finds = std::thread::spawn(move || {
                let got = find();
                *tell.0.lock().unwrap() = Some(got);
                tell.1.notify_all();
            });
            *now = Some((Instant::now(), finds, found));
        }
        let (since, _, found) = now.as_ref().expect("just put there");
        let (left, found) = (within.saturating_sub(since.elapsed()), found.clone());
        drop(now);
        found.1.wait_timeout_while(found.0.lock().unwrap(), left, |got| got.is_none()).unwrap().0.clone()
    }
}

impl Git {
    /// Asked now. None: it is not known, and the log says why.
    pub fn here(within: Duration) -> Option<Git> {
        static ASKED: Asked<Option<Git>> = Asked::new();
        ASKED.get(within, || match workriver_scan::git_version(ENDS_WITHIN) {
            Ok(found) => Some(match found {
                Some(GitHere { version, reads: true }) => Git::Found { version },
                Some(GitHere { version, reads: false }) => Git::TooOld { version, required: REQUIRED.into() },
                None => Git::Missing,
            }),
            Err(error) => {
                tracing::warn!(%error, "git did not say which version it is");
                None
            }
        })?
    }

    /// Once, as a service starts; `without` is what is not done then.
    pub fn say_if_missing(without: &str) {
        if Git::here(ENDS_WITHIN) == Some(Git::Missing) {
            tracing::warn!("git was not found on this service's PATH, or is there without its tools: {without}");
        }
    }
}

impl Disk {
    /// What the copies take, those of repositories that were removed too. Nothing is kept from
    /// one asking to the next.
    pub fn taken(self: &Arc<Self>) -> Taken {
        let disk = self.clone();
        self.card.get(CARD_WITHIN, move || disk.measure(Instant::now() + ENDS_WITHIN)).unwrap_or(Taken::Unfinished)
    }

    pub(super) fn measure(&self, until: Instant) -> Taken {
        if self.checked().is_err() { return Taken::Unreadable }
        match on_disk(&self.root, until) {
            Ok(Some(bytes)) => Taken::Measured { bytes },
            Ok(None) => Taken::Unfinished,
            Err(error) => {
                tracing::warn!(%error, "what the copies of the code take on their disk cannot be read");
                Taken::Unreadable
            }
        }
    }
}

/// What the copies in `root` take on its disk, as `du` counts it; None when `until` came first.
/// Whatever has not the name of a copy is the user's. No link is followed in there, and what git
/// takes away meanwhile is not there.
fn on_disk(root: &Path, until: Instant) -> std::io::Result<Option<u64>> {
    use std::os::unix::fs::MetadataExt;
    let gone = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    let copy = |name: &OsStr| name.to_str().and_then(|n| n.strip_suffix(".git")).is_some_and(|id| RepositoryId::parse(id).is_ok());
    let (mut bytes, mut dirs) = (0, vec![root.to_owned()]);
    while let Some(dir) = dirs.pop() {
        let top = dir == root;
        let entries = match std::fs::read_dir(&dir) {
            Err(e) if gone(&e) && !top => continue,
            entries => entries?,
        };
        for entry in entries {
            if Instant::now() >= until { return Ok(None) }
            let entry = entry?;
            if top && !copy(&entry.file_name()) { continue }
            let found = match entry.metadata() {
                Err(e) if gone(&e) => continue,
                found => found?,
            };
            bytes += found.blocks() * 512;
            if found.is_dir() { dirs.push(entry.path()) }
        }
    }
    Ok(Some(bytes))
}
