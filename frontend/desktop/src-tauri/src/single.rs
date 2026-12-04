//! One client per account (client.md 2): a second start brings the running window forward and
//! does nothing else. Not the single-instance plugin, whose endpoint is a socket in `/tmp`
//! named by the application's identifier alone (shared by every account and every test run) to
//! which a second start sends its directory and arguments: here a lock and a pipe in a
//! directory only the account may enter, the application's own under the account's home
//! (`~/Library/Application Support/<identifier>`, so a test with its own home has its own), and
//! a second start sends one byte that means "come forward" and nothing of its own.
//!
//! - `instance.lock`: held (an exclusive `flock`) by the running client for its whole life.
//! - `raise`: a named pipe the running client reads from the moment it holds the lock; each
//!   byte brings its window forward. A second start waits a bounded time for it.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The application's identifier (tauri.conf.json).
pub const IDENTIFIER: &str = "dev.workriver.desktop";

/// How long a second start waits for the running client to read its request to come forward.
pub const RAISE_WITHIN: Duration = Duration::from_secs(5);

/// What a start of the client is.
#[derive(Debug)]
pub enum Start {
    /// The first: it holds the lock.
    First(Held),
    /// A second: the running client was told to come forward (the byte is in its pipe, which it
    /// reads from the moment it holds the lock); this start ends.
    Second,
}

/// The lock, held for the client's life, and the pipe, open for reading from the moment the
/// lock is held, so that a second start's byte waits there for [`Held::listen`].
#[derive(Debug)]
pub struct Held {
    _lock: File,
    reader: File,
}

/// The client's private directory under `home`.
pub fn dir(home: &Path) -> PathBuf {
    home.join("Library").join("Application Support").join(IDENTIFIER)
}

/// `dir`, made private if it is not there; refused when it is not a directory this account
/// owns that only it may enter (a link included).
pub fn private(dir: &Path) -> Result<(), String> {
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{} cannot be made: {e}", parent.display()))?;
    }
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("{} cannot be made: {e}", dir.display())),
    }
    let m = std::fs::symlink_metadata(dir).map_err(|e| format!("{} cannot be read: {e}", dir.display()))?;
    if !m.is_dir() || m.uid() != me() || m.mode() & 0o077 != 0 {
        return Err(format!("{} must be a directory of this account that only it may enter", dir.display()));
    }
    Ok(())
}

fn me() -> u32 {
    // SAFETY: getuid cannot fail.
    unsafe { libc::getuid() }
}

/// Takes the lock in `dir`, or, when another client holds it, tells that one to come forward,
/// waiting at most [`RAISE_WITHIN`] for it to read the request.
pub fn claim(dir: &Path) -> Result<Start, String> {
    claim_within(dir, RAISE_WITHIN)
}

/// [`claim`], a second start waiting at most `wait` for the running client's pipe (P3-2): until
/// its byte is in the pipe (the running client reads it from the moment it holds the lock), it
/// tries again, and takes the lock itself when the running client ended meanwhile; past `wait`
/// it says so. `instance.lock` is opened without following a link or waiting, and must be a
/// regular file of this account (P3-7).
pub fn claim_within(dir: &Path, wait: Duration) -> Result<Start, String> {
    private(dir)?;
    let lock_path = dir.join("instance.lock");
    let lock = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC).open(&lock_path).map_err(|e| format!("{} cannot be opened: {e}", lock_path.display()))?;
    let m = lock.metadata().map_err(|e| format!("{} cannot be read: {e}", lock_path.display()))?;
    if !m.is_file() || m.uid() != me() {
        return Err(format!("{} is not a file of this account", lock_path.display()));
    }
    let pipe = dir.join("raise");
    let until = Instant::now() + wait;
    loop {
        match lock.try_lock() {
            Ok(()) => return first(lock, &pipe),
            Err(std::fs::TryLockError::WouldBlock) => {}
            Err(std::fs::TryLockError::Error(e)) => return Err(format!("{} cannot be locked: {e}", lock_path.display())),
        }
        if raise(&pipe)? {
            return Ok(Start::Second);
        }
        if Instant::now() >= until {
            return Err(format!("the running client did not take the request to come forward within {} s", wait.as_secs_f32()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The holder of the lock makes the pipe anew, the account's only, and opens it for reading at
/// once (for writing too, so that a writer's end is no end of the reading).
fn first(lock: File, pipe: &Path) -> Result<Start, String> {
    let _ = std::fs::remove_file(pipe);
    let c = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: a valid path; mkfifo creates nothing else.
    if unsafe { libc::mkfifo(c.as_ptr(), 0o600) } != 0 {
        return Err(format!("{} cannot be made: {}", pipe.display(), std::io::Error::last_os_error()));
    }
    let reader = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC).open(pipe).map_err(|e| format!("{} cannot be opened: {e}", pipe.display()))?;
    if !reader.metadata().is_ok_and(|m| m.file_type().is_fifo() && m.uid() == me()) {
        return Err(format!("{} is not the pipe this client made", pipe.display()));
    }
    Ok(Start::First(Held { _lock: lock, reader }))
}

/// Writes one byte to the running client's pipe, when it is the account's own pipe that only it
/// may read: `true` when the byte is in it (or the pipe is full of earlier ones), `false` when
/// there is no pipe or no reader yet. Nothing else is sent.
fn raise(pipe: &Path) -> Result<bool, String> {
    let mut f = match OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_CLOEXEC).open(pipe) {
        Ok(f) => f,
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ENXIO)) => return Ok(false),
        Err(e) => return Err(format!("{} cannot be opened: {e}", pipe.display())),
    };
    if !f.metadata().is_ok_and(|m| m.file_type().is_fifo() && m.uid() == me() && m.permissions().mode() & 0o077 == 0) {
        return Err(format!("{} is not the running client's pipe", pipe.display()));
    }
    match f.write(b"r") {
        Ok(1) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(true),
        Ok(_) => Ok(false),
        Err(e) => Err(format!("{} cannot be written: {e}", pipe.display())),
    }
}

impl Held {
    /// Reads the pipe on a thread of its own for the client's life: each byte calls `raise`;
    /// what the byte is, is not read. Bytes written before it was called are read first.
    pub fn listen(&self, raise: impl Fn() + Send + 'static) -> Result<(), String> {
        let mut f = self.reader.try_clone().map_err(|e| format!("the pipe cannot be read: {e}"))?;
        std::thread::Builder::new()
            .name("raise".into())
            .spawn(move || {
                let mut b = [0u8; 64];
                while let Ok(n) = f.read(&mut b) {
                    if n == 0 {
                        break;
                    }
                    raise();
                }
            })
            .map(|_| ())
            .map_err(|e| format!("the reader of the second starts cannot start: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn a_second_start_raises_the_first_and_sends_nothing_else() {
        let home = tempfile::tempdir().unwrap();
        let d = dir(home.path());
        let Start::First(held) = claim(&d).unwrap() else { panic!("the first start") };
        assert_eq!(std::fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700);
        let (tx, rx) = channel();
        held.listen(move || tx.send(()).unwrap()).unwrap();
        assert!(matches!(claim(&d).unwrap(), Start::Second));
        rx.recv_timeout(Duration::from_secs(5)).expect("raised");
        assert!(matches!(claim(&d).unwrap(), Start::Second));
        rx.recv_timeout(Duration::from_secs(5)).expect("raised again");
        // Another home is another client.
        let other = tempfile::tempdir().unwrap();
        assert!(matches!(claim(&dir(other.path())).unwrap(), Start::First(_)));
        drop(held);
        assert!(matches!(claim(&d).unwrap(), Start::First(_)), "the lock ends with its holder");
    }

    #[test]
    fn a_directory_others_may_enter_is_refused() {
        let home = tempfile::tempdir().unwrap();
        let d = dir(home.path());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(claim(&d).unwrap_err().contains("only it may enter"));
        let link = home.path().join("link");
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::os::unix::fs::symlink(&d, &link).unwrap();
        assert!(claim(&link).is_err(), "a link is not the directory");
    }

    /// A second start that comes before the first listens is not lost (P3-2): the first reads
    /// the pipe from the moment it holds the lock, and the byte waits there for its listener.
    #[test]
    fn a_second_start_before_the_first_listens_is_delivered() {
        let home = tempfile::tempdir().unwrap();
        let d = dir(home.path());
        let Start::First(held) = claim(&d).unwrap() else { panic!("the first start") };
        assert!(matches!(claim(&d).unwrap(), Start::Second));
        let (tx, rx) = channel();
        held.listen(move || tx.send(()).unwrap()).unwrap();
        rx.recv_timeout(Duration::from_secs(5)).expect("raised by the start that came before the listener");
    }

    /// A start that finds the lock held and no reader waits a bounded time, then says so; one
    /// whose first client ended meanwhile becomes the first (P3-2).
    #[test]
    fn a_second_start_with_no_reader_waits_a_bounded_time() {
        let home = tempfile::tempdir().unwrap();
        let d = dir(home.path());
        private(&d).unwrap();
        let holder = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(d.join("instance.lock")).unwrap();
        holder.try_lock().unwrap();
        let t = std::time::Instant::now();
        let e = claim_within(&d, Duration::from_millis(400)).unwrap_err();
        assert!(e.contains("did not take"), "{e}");
        assert!(t.elapsed() >= Duration::from_millis(400) && t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
        let late = std::thread::spawn({
            let d = d.clone();
            move || claim_within(&d, Duration::from_secs(5))
        });
        std::thread::sleep(Duration::from_millis(200));
        drop(holder);
        assert!(matches!(late.join().unwrap().unwrap(), Start::First(_)));
    }

    /// A special file where the lock is is refused at once, not waited on (P3-7).
    #[test]
    fn a_pipe_where_the_lock_is_is_refused_at_once() {
        let home = tempfile::tempdir().unwrap();
        let d = dir(home.path());
        private(&d).unwrap();
        let c = std::ffi::CString::new(d.join("instance.lock").as_os_str().as_encoded_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(claim(&d).map(|_| ())));
        let got = rx.recv_timeout(Duration::from_secs(3)).expect("the start was not held");
        assert!(got.unwrap_err().contains("instance.lock"));
    }
}
