//! The instance directory and its lock (sidecar.md 2.3, D3): taken before anything else and
//! held for the life of the process, so a machine has at most one sidecar and one harness of
//! an agent.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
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
    crate::dir::private(dir, crate::dir::Policy::Exact).map_err(|r| match r {
        crate::dir::Refused::Unread(e) => Refused::Directory(format!("{}: {e}", dir.display())),
        crate::dir::Refused::Other(why) => Refused::Directory(why),
    })?;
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

/// Who holds a lock, written into the lock's file by its holder (2.1: the daemon's
/// `<data>/lock`; 2.3: a sidecar's instance lock, with its generation): truncated and written
/// whole, the holder its only writer. The one record by which anything else may call a
/// process the daemon, or the sidecar of an agent (6.0, A1).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Holder {
    pub pid: u32,
    pub start: u64,
    pub boot: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u32>,
}

/// A lock's file is a few numbers: one larger than this is not read.
const HOLDER_MOST: u64 = 4096;

impl Holder {
    /// This process, read from the system; an error when its start or the boot cannot be read.
    pub fn me(generation: Option<u32>) -> io::Result<Holder> {
        let pid = std::process::id();
        let start = crate::process::start(pid).ok_or_else(|| io::Error::other("this process's start cannot be read"))?;
        Ok(Holder { pid, start, boot: crate::process::boot()?, generation })
    }

    /// The identity it names.
    pub fn identity(&self) -> crate::process::Identity {
        crate::process::Identity { pid: self.pid, start: self.start, boot: self.boot.clone() }
    }

    /// Writes it into the lock's open file, whole, in place of what was there.
    pub fn write(&self, file: &File) -> io::Result<()> {
        use std::os::unix::fs::FileExt;
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        file.set_len(0)?;
        file.write_all_at(&bytes, 0)?;
        file.sync_data()
    }

    /// The holder `path` names; why not, when it cannot be read, is cut short or makes no
    /// sense (an empty file among them: nothing is named). Opened without a wait and without
    /// following a link.
    pub fn read(path: &Path) -> Result<Holder, String> {
        use std::io::Read as _;
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW).open(path).map_err(|e| format!("{} cannot be opened: {e}", path.display()))?;
        let meta = file.metadata().map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
        if !meta.is_file() || meta.len() > HOLDER_MOST {
            return Err(format!("{} is not a lock's file", path.display()));
        }
        let mut bytes = Vec::new();
        file.take(HOLDER_MOST).read_to_end(&mut bytes).map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
        if bytes.is_empty() {
            return Err(format!("{} names nobody", path.display()));
        }
        serde_json::from_slice(&bytes).map_err(|e| format!("{} is cut short or makes no sense: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A holder written and read back; an empty, cut short or unreadable file names nobody.
    #[test]
    fn a_holder_is_read_back_whole_or_not_at_all() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("lock");
        let f = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path).unwrap();
        assert!(Holder::read(&path).is_err(), "an empty file names nobody");
        let me = Holder::me(Some(3)).unwrap();
        std::fs::write(&path, "x".repeat(100)).unwrap();
        me.write(&f).unwrap();
        assert_eq!(Holder::read(&path).unwrap(), me, "written whole over what was longer");
        let text = std::fs::read(&path).unwrap();
        std::fs::write(&path, &text[..text.len() / 2]).unwrap();
        assert!(Holder::read(&path).is_err(), "cut short");
        assert!(Holder::read(&tmp.path().join("missing")).is_err());
    }

    /// The lock is taken only in an instance directory that is there with mode 700: a
    /// missing one is refused and not made, an owner-only one of another mode is refused
    /// and not changed.
    #[test]
    fn the_lock_wants_its_directory_there_with_mode_700_and_changes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("missing");
        match try_once(&missing) {
            Err(Refused::Directory(why)) => assert_eq!(why.split_once(": ").map(|(d, _)| d), Some(missing.to_str().unwrap()), "{why}"),
            Ok(_) => panic!("a lock in a missing directory"),
            Err(r) => panic!("{r:?}"),
        }
        assert!(!missing.exists(), "the directory was made");
        let owner_only = tmp.path().join("owner-only");
        std::fs::create_dir(&owner_only).unwrap();
        std::fs::set_permissions(&owner_only, std::fs::Permissions::from_mode(0o300)).unwrap();
        let r = try_once(&owner_only);
        let mode = std::fs::metadata(&owner_only).unwrap().permissions().mode() & 0o7777;
        std::fs::set_permissions(&owner_only, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(r, Err(Refused::Directory(_))), "an owner-only directory of mode 300 is refused");
        assert_eq!(mode, 0o300, "its mode is not changed");
        assert!(!owner_only.join("lock").exists(), "nothing is made in it");
    }
}
