//! One client per account (client.md 2): a second start brings the running window forward and
//! does nothing else. Not the single-instance plugin, whose endpoint is a socket in `/tmp`
//! named by the application's identifier alone (shared by every account and every test run) to
//! which a second start sends its directory and arguments: here a lock and a pipe in a
//! directory only the account may enter, the application's own under the account's home
//! (`~/Library/Application Support/<identifier>`, so a test with its own home has its own), and
//! a second start sends one byte that means "come forward" and nothing of its own.
//!
//! - `instance.lock`: held (an exclusive `flock`) by the running client for its whole life.
//! - `raise`: a named pipe the running client reads; each byte brings its window forward.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The application's identifier (tauri.conf.json).
pub const IDENTIFIER: &str = "dev.workriver.desktop";

/// What a start of the client is.
#[derive(Debug)]
pub enum Start {
    /// The first: it holds the lock.
    First(Held),
    /// A second: the running client was told to come forward (or was not running any more by
    /// the time it was told); this start ends.
    Second,
}

/// The lock, held for the client's life, and the pipe it reads.
#[derive(Debug)]
pub struct Held {
    _lock: File,
    pipe: PathBuf,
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
    // SAFETY: getuid cannot fail.
    let me = unsafe { libc::getuid() };
    if !m.is_dir() || m.uid() != me || m.mode() & 0o077 != 0 {
        return Err(format!("{} must be a directory of this account that only it may enter", dir.display()));
    }
    Ok(())
}

/// Takes the lock in `dir`, or, when another client holds it, tells that one to come forward.
pub fn claim(dir: &Path) -> Result<Start, String> {
    private(dir)?;
    let lock_path = dir.join("instance.lock");
    let lock = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&lock_path).map_err(|e| format!("{} cannot be opened: {e}", lock_path.display()))?;
    let pipe = dir.join("raise");
    match lock.try_lock() {
        Ok(()) => {
            // The pipe made anew by the holder alone, the account's only.
            let _ = std::fs::remove_file(&pipe);
            let c = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
            // SAFETY: a valid path; mkfifo creates nothing else.
            if unsafe { libc::mkfifo(c.as_ptr(), 0o600) } != 0 {
                return Err(format!("{} cannot be made: {}", pipe.display(), std::io::Error::last_os_error()));
            }
            Ok(Start::First(Held { _lock: lock, pipe }))
        }
        Err(std::fs::TryLockError::WouldBlock) => {
            raise(&pipe);
            Ok(Start::Second)
        }
        Err(std::fs::TryLockError::Error(e)) => Err(format!("{} cannot be locked: {e}", lock_path.display())),
    }
}

/// Writes one byte to the running client's pipe, when it is the account's own pipe and someone
/// reads it; nothing else is sent.
fn raise(pipe: &Path) {
    let Ok(mut f) = OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW).open(pipe) else { return };
    // SAFETY: getuid cannot fail.
    let me = unsafe { libc::getuid() };
    if f.metadata().is_ok_and(|m| m.file_type().is_fifo() && m.uid() == me && m.permissions().mode() & 0o077 == 0) {
        let _ = f.write_all(b"r");
    }
}

impl Held {
    /// Reads the pipe on a thread of its own for the client's life: each byte calls `raise`;
    /// what the byte is, is not read.
    pub fn listen(&self, raise: impl Fn() + Send + 'static) -> Result<(), String> {
        // Opened for writing too, so that the reading waits for a writer instead of ending.
        let mut f = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open(&self.pipe).map_err(|e| format!("{} cannot be opened: {e}", self.pipe.display()))?;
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
    use std::time::Duration;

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
}
