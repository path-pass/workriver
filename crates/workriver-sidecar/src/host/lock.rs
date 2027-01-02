//! The instance directory and its lock (sidecar.md 2.2, 2.3, D3; 6.0, rule B1). The daemon
//! takes it before it writes `launch.json` and the sidecar is born holding it: it inherits
//! that one descriptor, checks that it is its directory's lock, and locks it again with the
//! call it has. Held for the life of the process, so a machine has at most one sidecar and
//! one harness of an agent. Nothing here tries twice.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

/// The instance lock, held while this value lives. Dropping it closes this descriptor and
/// never unlocks: a copy held by another process (a sidecar it was handed to) keeps it.
pub struct Lock {
    file: File,
}

impl Lock {
    /// The lock's open file: what its holder writes who it is into ([`Holder::write`]), and
    /// what the daemon hands to the sidecar it starts.
    pub fn file(&self) -> &File {
        &self.file
    }
}

/// Why the lock was not taken.
#[derive(Debug)]
pub enum Refused {
    /// Another holder has it.
    Held,
    /// The directory is not this account's with mode 700, or the file cannot be opened.
    Directory(String),
    /// The descriptor handed over is not this directory's lock (2.3).
    NotTheLock(String),
}

fn open(dir: &Path) -> Result<File, Refused> {
    crate::dir::private(dir, crate::dir::Policy::Exact).map_err(|r| match r {
        crate::dir::Refused::Unread(e) => Refused::Directory(format!("{}: {e}", dir.display())),
        crate::dir::Refused::Other(why) => Refused::Directory(why),
    })?;
    open_file(&dir.join("lock")).map_err(|e| Refused::Directory(format!("the lock cannot be opened: {e}")))
}

/// A lock's file, opened to be locked and to have its holder written into it (the daemon's
/// `<data>/lock`, an agent's instance lock): made if missing, never truncated here, **never
/// through a link** (a link would have the holder written into the file it names), **never
/// with a wait** (a FIFO there is opened without one, and refused), and a regular file. The
/// one way such a file is opened, by the daemon and by whatever takes a data directory before
/// it (the development build's `claim`).
pub fn open_file(path: &Path) -> io::Result<File> {
    open_or_make(path, true)
}

/// Whether another holds the lock at `path`, tried once and let go at once. It makes nothing: a
/// file that is not there is held by nobody. What cannot be tried is an error, never "free".
pub fn held(path: &Path) -> io::Result<bool> {
    let file = match open_or_make(path, false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        file => file?,
    };
    match file.try_lock() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

fn open_or_make(path: &Path, make: bool) -> io::Result<File> {
    let file = OpenOptions::new().read(true).write(true).create(make).truncate(false).mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK).open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other(format!("{} is not a regular file", path.display())));
    }
    // SAFETY: fcntl on the descriptor `file` owns: the flags it has, without O_NONBLOCK.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

/// One try, never a wait: what the daemon's `observe` and `spawn` do (2.2, 2.6), and a
/// sidecar started by hand with no descriptor (2.3). `Held` if another holds it. The file is
/// opened to close at an exec, from its opening.
pub fn try_once(dir: &Path) -> Result<Lock, Refused> {
    let file = open(dir)?;
    once(file)
}

fn once(file: File) -> Result<Lock, Refused> {
    // SAFETY: `file` owns the descriptor for the whole call.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        return Ok(Lock { file });
    }
    let e = io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::EWOULDBLOCK) || e.kind() == io::ErrorKind::Interrupted {
        Err(Refused::Held)
    } else {
        Err(Refused::Directory(format!("the lock cannot be taken: {e}")))
    }
}

/// The sidecar's first act (2.3, item 1): the descriptor `fd` it was handed (`--lock-fd`) is
/// used only if it is `<dir>/lock` (the same device and file as that name, a regular file),
/// never the name opened in its place; it is locked with one try, which succeeds for the
/// open file the daemon locked, and marked to close at an exec again. Anything else is a
/// refusal, and nothing is tried twice.
pub fn adopt(dir: &Path, fd: RawFd) -> Result<Lock, Refused> {
    // SAFETY: fcntl on a number: an error if no descriptor of this process has it.
    if fd < 0 || unsafe { libc::fcntl(fd, libc::F_GETFD) } < 0 {
        return Err(Refused::NotTheLock(format!("no descriptor {fd} was handed over")));
    }
    // SAFETY: the descriptor is open (just checked) and handed to this process to own; nothing
    // else of this process uses it.
    let file = unsafe { File::from_raw_fd(fd) };
    crate::dir::private(dir, crate::dir::Policy::Exact).map_err(|r| match r {
        crate::dir::Refused::Unread(e) => Refused::Directory(format!("{}: {e}", dir.display())),
        crate::dir::Refused::Other(why) => Refused::Directory(why),
    })?;
    let given = file.metadata().map_err(|e| Refused::NotTheLock(format!("descriptor {fd} cannot be read: {e}")))?;
    let named = std::fs::symlink_metadata(dir.join("lock")).map_err(|e| Refused::NotTheLock(format!("the lock cannot be looked at: {e}")))?;
    if !given.is_file() || !named.is_file() || (given.dev(), given.ino()) != (named.dev(), named.ino()) {
        return Err(Refused::NotTheLock(format!("descriptor {fd} is not {}", dir.join("lock").display())));
    }
    // SAFETY: fcntl on the descriptor `file` owns.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
        return Err(Refused::Directory(format!("the lock cannot be marked to close at an exec: {}", io::Error::last_os_error())));
    }
    once(file)
}

/// Waits, blocked, until the lock is free, and takes it: the thread of 2.6 that hears when
/// a sidecar the daemon did not spawn is gone. Its caller releases it at once.
pub fn wait(dir: &Path) -> Result<Lock, Refused> {
    let file = open(dir)?;
    loop {
        // SAFETY: `file` owns the descriptor for the whole call.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == 0 {
            return Ok(Lock { file });
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(Refused::Directory(format!("the lock cannot be taken: {e}")));
        }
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

    /// Writes it into the lock's open file `file`, whole, in place of what was there: the one
    /// way a holder is written, by the daemon and by a sidecar. **Exactly one file is
    /// written**: `file` is a regular file with one name (one link: a second name would have
    /// its contents cut too), and that name is `path`, itself no link, before the write and
    /// after it. Otherwise nothing is cut or written, or, when the name was replaced while it
    /// was written, the write is an error: a live lock's name is never replaced (a data
    /// directory is restored only with its daemon and sidecars stopped), and one that was is
    /// said, never taken as written. What is cut is cut through the open descriptor, after
    /// the checks.
    pub fn write(&self, file: &File, path: &Path) -> io::Result<()> {
        self.write_checked(file, path, || {})
    }

    fn write_checked(&self, file: &File, path: &Path, between: impl FnOnce()) -> io::Result<()> {
        use std::os::unix::fs::FileExt;
        let given = file.metadata()?;
        let named = std::fs::symlink_metadata(path)?;
        if !given.is_file() || !named.is_file() || (given.dev(), given.ino()) != (named.dev(), named.ino()) {
            return Err(io::Error::other(format!("the open file is not {}", path.display())));
        }
        if given.nlink() != 1 {
            return Err(io::Error::other(format!("{} has {} names: another name's file would be cut too", path.display(), given.nlink())));
        }
        between();
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        file.set_len(0)?;
        file.write_all_at(&bytes, 0)?;
        file.sync_data()?;
        let after = std::fs::symlink_metadata(path)?;
        if !after.is_file() || (after.dev(), after.ino()) != (given.dev(), given.ino()) || file.metadata()?.nlink() != 1 {
            return Err(io::Error::other(format!("{} was replaced while its holder was written into it", path.display())));
        }
        Ok(())
    }

    /// The holder `path` names; why not, when it cannot be read, is cut short or makes no
    /// sense (an empty file among them: nothing is named). Opened without a wait and without
    /// following a link.
    pub fn read(path: &Path) -> Result<Holder, String> {
        Holder::read_by(path, None)
    }

    /// [`Holder::read`] within a deadline `by`: asked before each of its calls (the open, its
    /// kind, the read) and after the last of them, and past it an error, never an answer
    /// (sidecar.md 6.1 step 5).
    pub fn read_by(path: &Path, by: Option<std::time::Instant>) -> Result<Holder, String> {
        Holder::read_within(path, by, || {})
    }

    /// [`Holder::read_by`], with `after` called once its last file call has returned (a test's
    /// pause there).
    fn read_within(path: &Path, by: Option<std::time::Instant>, after: impl FnOnce()) -> Result<Holder, String> {
        let late = || {
            if by.is_some_and(|b| std::time::Instant::now() >= b) { Err(crate::process::table::LATE.to_owned()) } else { Ok(()) }
        };
        let why = |e| format!("{} {e}", path.display());
        let bytes = crate::launch::read_file(path, HOLDER_MOST, false, late).map_err(why)?.ok_or_else(|| format!("{} is missing", path.display()))?;
        after();
        // The read may have taken what was left: what it gave past the deadline is no answer.
        late().map_err(why)?;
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
        let f = open_file(&path).unwrap();
        assert!(Holder::read(&path).is_err(), "an empty file names nobody");
        let me = Holder::me(Some(3)).unwrap();
        std::fs::write(&path, "x".repeat(100)).unwrap();
        me.write(&f, &path).unwrap();
        assert_eq!(Holder::read(&path).unwrap(), me, "written whole over what was longer");
        let text = std::fs::read(&path).unwrap();
        std::fs::write(&path, &text[..text.len() / 2]).unwrap();
        assert!(Holder::read(&path).is_err(), "cut short");
        assert!(Holder::read(&tmp.path().join("missing")).is_err());
    }

    /// A holder read past its deadline is an error, never an answer; a FIFO where a lock's file
    /// should be is refused at once, never waited on.
    #[test]
    fn a_holder_is_read_within_its_deadline_and_a_fifo_is_no_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("lock");
        let f = open_file(&path).unwrap();
        Holder::me(None).unwrap().write(&f, &path).unwrap();
        assert!(Holder::read_by(&path, Some(std::time::Instant::now() + std::time::Duration::from_secs(5))).is_ok());
        assert!(Holder::read_by(&path, Some(std::time::Instant::now())).is_err(), "read past its deadline");
        // The deadline passes during the last file call: what it read is no answer.
        let by = std::time::Instant::now() + std::time::Duration::from_millis(50);
        let after = || std::thread::sleep(by.saturating_duration_since(std::time::Instant::now()));
        assert!(Holder::read_within(&path, Some(by), after).is_err(), "an answer read past its deadline");
        let fifo = tmp.path().join("fifo");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        assert!(open_file(&fifo).is_err(), "a FIFO opened as a lock's file");
    }

    /// A lock's name that is a link is not opened, and a holder is written only into
    /// the file the name itself is: the file a link names is never touched.
    #[test]
    fn a_holder_is_never_written_through_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let elsewhere = tmp.path().join("elsewhere");
        std::fs::write(&elsewhere, "not a lock").unwrap();
        let path = tmp.path().join("lock");
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        assert!(open_file(&path).is_err(), "opened through a link");
        let followed = OpenOptions::new().read(true).write(true).open(&path).unwrap();
        assert!(Holder::me(None).unwrap().write(&followed, &path).is_err());
        assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), "not a lock");
        // Another regular file than the one the name is: refused too.
        let other = tmp.path().join("other");
        std::fs::write(&other, "").unwrap();
        let real = tmp.path().join("real");
        let f = open_file(&real).unwrap();
        assert!(Holder::me(None).unwrap().write(&f, &other).is_err());
    }

    /// A lock's file with a second name (a hard link) is never written: the other name's
    /// contents stay whole.
    #[test]
    fn a_holder_is_never_written_into_a_file_of_two_names() {
        let tmp = tempfile::tempdir().unwrap();
        let other = tmp.path().join("other");
        std::fs::write(&other, "someone's data").unwrap();
        let path = tmp.path().join("lock");
        std::fs::hard_link(&other, &path).unwrap();
        let f = open_file(&path).unwrap();
        assert!(Holder::me(None).unwrap().write(&f, &path).is_err(), "written into a file of two names");
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "someone's data");
    }

    /// A name replaced while the holder was written: the write is an error, never taken as
    /// done, and the file now at the name is not touched.
    #[test]
    fn a_name_replaced_while_written_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("lock");
        let f = open_file(&path).unwrap();
        let new = tmp.path().join("new");
        std::fs::write(&new, "restored").unwrap();
        let r = Holder::me(None).unwrap().write_checked(&f, &path, || std::fs::rename(&new, &path).unwrap());
        assert!(r.is_err(), "a replaced name taken as written");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "restored");
    }

    /// Asked of a lock that is held, free, not there, and no lock at all: nothing is made, and
    /// what cannot be tried is never free.
    #[test]
    fn whether_a_lock_is_held_is_asked_without_making_it() {
        if crate::alone::in_parent() { return }
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("lock");
        assert!(!held(&path).unwrap() && !path.exists(), "made by the question");
        let f = open_file(&path).unwrap();
        assert!(!held(&path).unwrap());
        f.try_lock().unwrap();
        assert!(held(&path).unwrap());
        drop(f);
        assert!(!held(&path).unwrap() && !held(&path).unwrap(), "kept by the question");
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        for not in [link, tmp.path().to_path_buf(), path.join("lock")] {
            assert!(held(&not).is_err(), "{}", not.display());
        }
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
