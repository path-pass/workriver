//! The instance directory and its lock (sidecar.md 2.3, D3): taken before anything else and
//! held for the life of the process, so a machine has at most one sidecar and one harness of
//! an agent.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

/// The lock is tried again this often...
pub const RETRY: Duration = Duration::from_millis(50);
/// ...for this long (**[two-way]**), for a holder about to let go.
pub const FOR: Duration = Duration::from_secs(2);

/// The instance lock, held while this value lives.
pub struct Lock {
    _file: File,
}

/// Why the lock was not taken.
#[derive(Debug)]
pub enum Refused {
    /// Another holder kept it for [`FOR`].
    Held,
    /// The directory is not this account's with mode 700, or the file cannot be opened.
    Directory(String),
}

fn open(dir: &Path) -> Result<File, Refused> {
    let meta = std::fs::symlink_metadata(dir).map_err(|e| Refused::Directory(format!("{}: {e}", dir.display())))?;
    // SAFETY: geteuid has no arguments or failure mode.
    if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o777 != 0o700 {
        return Err(Refused::Directory(format!("{} must be a directory of this account with mode 700", dir.display())));
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join("lock"))
        .map_err(|e| Refused::Directory(format!("the lock cannot be opened: {e}")))
}

/// One try, never a wait: what the daemon's `observe` does (2.6). `Held` if another holds it.
pub fn try_once(dir: &Path) -> Result<Lock, Refused> {
    let file = open(dir)?;
    // SAFETY: `file` owns the descriptor for the whole call.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Lock { _file: file });
    }
    let e = io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::EWOULDBLOCK) || e.kind() == io::ErrorKind::Interrupted {
        Err(Refused::Held)
    } else {
        Err(Refused::Directory(format!("the lock cannot be taken: {e}")))
    }
}

/// Waits, blocked, until the lock is free, and takes it: the thread of 2.6 that hears when
/// a sidecar the daemon did not spawn is gone. Its caller releases it at once.
pub fn wait(dir: &Path) -> Result<Lock, Refused> {
    let file = open(dir)?;
    loop {
        // SAFETY: `file` owns the descriptor for the whole call.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
            return Ok(Lock { _file: file });
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(Refused::Directory(format!("the lock cannot be taken: {e}")));
        }
    }
}

/// Takes `<dir>/lock`, trying again every [`RETRY`] for [`FOR`] (2.3). `waiting` is called
/// once, at the first try that finds it held.
pub fn take(dir: &Path, mut waiting: impl FnMut()) -> Result<Lock, Refused> {
    let until = Instant::now() + FOR;
    let mut first = true;
    loop {
        match try_once(dir) {
            Err(Refused::Held) => {}
            other => return other,
        }
        if first {
            first = false;
            waiting();
        }
        if Instant::now() >= until {
            return Err(Refused::Held);
        }
        std::thread::sleep(RETRY);
    }
}
