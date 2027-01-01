//! What is tied to this launch when its processes are ended (sidecar.md 6.1 step 3; 2.8;
//! 6.0, rule A): one read of the table, taken with the ties that are certain at that moment,
//! and the daemon's identity as `<data>/lock` names it. The set it gives is ended one process
//! a signal by the ending machine (`ending.rs`); no group is a target.

use std::time::Instant;

use crate::launch::Launch;
use crate::process::{ChildHold, Table, Until};
use crate::process::set::{Daemon, Held, Look, Set};

/// The moment the snapshot is taken at, and so which ties it asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// A close (6.1 step 3), or a start that failed, which is ended as a close is (2.4): the
    /// parent chain while the leader lives, its session while it is held, and this
    /// generation's marker.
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
pub fn look(launch: &Launch, daemon: Daemon, leader: Option<(ChildHold, Option<u64>)>, moment: Moment, by: Instant) -> Look {
    Look { by: Some(by), ..look_for(std::process::id(), daemon, &launch.marker, leader, moment) }
}

/// What a set is looked for by: `me`, the sidecar; `leader`, the harness and its start, whose
/// pid ties anything only while it is held (the set reads it under its lock, [`Held`]);
/// `marker`, this generation's. No deadline: [`look`] gives the close's.
pub fn look_for(me: u32, daemon: Daemon, marker: &str, leader: Option<(ChildHold, Option<u64>)>, moment: Moment) -> Look {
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
        sessions: Vec::new(),
        by: None,
    }
}

/// The table an end of this launch reads and signals through, each of its reads within the
/// close's one deadline `by` ([`Until`]). A test of this crate may put a table of its own in
/// its place, by the launch's home ([`tests::table_by`]); with the `testing` feature, the fail
/// point `files` refuses every signal to the held harness while a file
/// `unkillable-<generation>` is in the instance directory `dir` ([`Unkillable`]). Nothing of
/// that is in a build of the product.
pub fn table(launch: &Launch, dir: &std::path::Path, by: Instant) -> Box<dyn Table> {
    #[cfg(any(test, feature = "testing"))]
    if let Some(make) = tests::table_for(&launch.home) {
        return make(by);
    }
    #[cfg(feature = "testing")]
    if super::fail_point().as_deref() == Some("files") && dir.join(format!("unkillable-{}", launch.generation)).exists() {
        return Box::new(Unkillable(Until(by)));
    }
    let _ = (launch, dir);
    Box::new(Until(by))
}

/// The table as it is, but a signal to the held child is refused as the system refuses one it
/// does not permit: a harness the sidecar cannot end (the fail point of [`table`]).
#[cfg(feature = "testing")]
struct Unkillable(Until);

#[cfg(feature = "testing")]
impl Table for Unkillable {
    fn boot(&self) -> std::io::Result<String> {
        self.0.boot()
    }
    fn list(&self, by: Option<Instant>) -> std::io::Result<Vec<crate::process::Row>> {
        self.0.list(by)
    }
    fn listing(&self, by: Option<Instant>) -> std::io::Result<crate::process::Listed> {
        self.0.listing(by)
    }
    fn row(&self, pid: u32) -> std::io::Result<Option<crate::process::Row>> {
        self.0.row(pid)
    }
    fn env(&self, pid: u32, names: &[&str]) -> crate::process::Env {
        self.0.env(pid, names)
    }
    fn holds(&self, pid: u32, file: crate::process::FileId) -> std::io::Result<crate::process::Holds> {
        self.0.holds(pid, file)
    }
    fn hold(&self, pid: u32) -> Result<crate::process::table::Hold, crate::process::table::NoHold> {
        self.0.hold(pid)
    }
    fn signal(&self, hold: &crate::process::table::Hold, sig: libc::c_int) -> std::io::Result<bool> {
        self.0.signal(hold, sig)
    }
    fn signal_child(&self, _: u32, _: libc::c_int) -> std::io::Result<bool> {
        Err(std::io::Error::from_raw_os_error(libc::EPERM))
    }
}

/// The set of one read of `table`, looking for processes no later than `until` (6.1.1): a
/// table that cannot be listed by then gives the held leader alone, and why (6.0, A4), under
/// the boot when that is read, so that a later moment lists it again.
pub fn snapshot(table: &dyn Table, look: Look, until: Option<Instant>) -> Set {
    Set::snapshot(table, look, until)
}

#[cfg(feature = "testing")]
pub use tests::table_by;

#[cfg(any(test, feature = "testing"))]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    #[cfg(test)]
    use crate::process::Identity;

    #[cfg(test)]
    type Read = Arc<dyn Fn() -> Result<Identity, String> + Send + Sync>;

    /// Makes the table of an end, given the end's deadline.
    pub(crate) type MakeTable = Arc<dyn Fn(std::time::Instant) -> Box<dyn crate::process::Table> + Send + Sync>;

    /// The tables tests put in place of the machine's, by the launch's home (tests run in
    /// parallel: each names its own).
    static TABLES: Mutex<Vec<(PathBuf, MakeTable)>> = Mutex::new(Vec::new());

    /// From now on an end of a launch whose home is `home` reads and signals through the table
    /// `make` gives.
    pub fn table_by(home: &Path, make: MakeTable) {
        TABLES.lock().unwrap().push((home.to_path_buf(), make));
    }

    pub(super) fn table_for(home: &Path) -> Option<MakeTable> {
        TABLES.lock().unwrap().iter().find(|(p, _)| p == home).map(|(_, m)| Arc::clone(m))
    }

    /// What a test reads in place of a lock's file, by the file's path (tests run in parallel:
    /// each names its own directory's).
    #[cfg(test)]
    static READS: Mutex<Vec<(PathBuf, Read)>> = Mutex::new(Vec::new());

    /// From now on the file `lock` is read by `read` (only the file's read is replaced: the
    /// reader and its guard are the product's).
    #[cfg(test)]
    pub(crate) fn read_file_by(lock: &Path, read: Read) {
        READS.lock().unwrap().push((lock.to_path_buf(), read));
    }

    #[cfg(test)]
    pub(super) fn file_read(lock: &Path) -> Option<Read> {
        READS.lock().unwrap().iter().find(|(p, _)| p == lock).map(|(_, r)| Arc::clone(r))
    }
}
