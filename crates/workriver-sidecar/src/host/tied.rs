//! What is tied to this launch when its processes are ended (sidecar.md 6.1 step 3; 2.8;
//! 6.0, rule A): one read of the table, taken with the ties that are certain at that moment,
//! and the daemon's identity as `<data>/lock` names it. The set it gives is ended one process
//! a signal by the ending machine (`ending.rs`); no group is a target.

use std::time::Instant;

use crate::launch::Launch;
use crate::process::{ChildHold, System, Until};
use crate::process::set::{Daemon, Held, Look, Set};

/// The moment the snapshot is taken at, and so which ties it asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// A close (6.1 step 3), or a start that failed, which is ended as a close is (2.4): the
    /// parent chain while the leader lives, its session while it is held, this generation's
    /// marker and the second marker.
    Close { leader_lives: bool },
    /// The harness died and no close was asked (2.8): the members of its group alone, each
    /// by a signal of its own; no marker sweep.
    Died,
}

/// The one reader of the daemon's identity of an end (6.0, A2): the reader of the end already
/// under way (`under_way`, its set), whose read still hanging no other joins; else a new one
/// that reads `<data>/lock` again each time it is asked, at the scan and before each send
/// (A2, A3), each of its calls within the close's deadline `by`.
pub fn reader(under_way: Option<&Set>, launch: &Launch, by: Instant) -> Daemon {
    if let Some(set) = under_way {
        return set.daemon().clone();
    }
    let lock = launch.home.join("lock");
    #[cfg(test)]
    if let Some(read) = tests::file_read(&lock) {
        return Daemon::read(move || read());
    }
    Daemon::read(move || crate::host::lock::Holder::read_by(&lock, Some(by)).map(|h| h.identity()))
}

/// What a set of this launch is looked for by, the daemon read by `daemon` (the end's one
/// [`reader`]), within the close's one deadline `by`.
pub fn look(launch: &Launch, daemon: Daemon, leader: Option<(ChildHold, Option<u64>)>, moment: Moment, second: Option<(String, String)>, by: Instant) -> Look {
    Look { by: Some(by), ..look_for(std::process::id(), daemon, &launch.marker, leader, moment, second) }
}

/// What a set is looked for by: `me`, the sidecar; `leader`, the harness and its start, whose
/// pid ties anything only while it is held (the set reads it under its lock, [`Held`]);
/// `marker`, this generation's. No deadline: [`look`] gives the close's.
pub fn look_for(me: u32, daemon: Daemon, marker: &str, leader: Option<(ChildHold, Option<u64>)>, moment: Moment, second: Option<(String, String)>) -> Look {
    let held = leader.map(|(child, start)| match moment {
        Moment::Close { leader_lives } => Held { child, start, tree: leader_lives, session: true, group: false },
        Moment::Died => Held { child, start, tree: false, session: false, group: true },
    });
    let close = matches!(moment, Moment::Close { .. });
    Look {
        me,
        daemon,
        within: vec![me],
        held,
        markers: vec![marker.to_string()],
        by_marker: close,
        second: second.filter(|_| close),
        sessions: Vec::new(),
        by: None,
    }
}

/// The set of one read of the real table, each of its reads bounded by the look's deadline
/// ([`Until`]): a table that cannot be read gives the held leader alone, and why (6.0, A4).
pub fn snapshot(look: Look) -> Set {
    let read = match look.by {
        Some(by) => Set::read(&Until(by), look.clone()),
        None => Set::read(&System, look.clone()),
    };
    read.unwrap_or_else(|why| Set::held_only(look, why))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    use crate::process::Identity;

    type Read = Arc<dyn Fn() -> Result<Identity, String> + Send + Sync>;

    /// What a test reads in place of a lock's file, by the file's path (tests run in parallel:
    /// each names its own directory's).
    static READS: Mutex<Vec<(PathBuf, Read)>> = Mutex::new(Vec::new());

    /// From now on the file `lock` is read by `read` (only the file's read is replaced: the
    /// reader and its guard are the product's).
    pub(crate) fn read_file_by(lock: &Path, read: Read) {
        READS.lock().unwrap().push((lock.to_path_buf(), read));
    }

    pub(super) fn file_read(lock: &Path) -> Option<Read> {
        READS.lock().unwrap().iter().find(|(p, _)| p == lock).map(|(_, r)| Arc::clone(r))
    }
}
