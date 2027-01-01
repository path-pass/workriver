//! The read side, handed out by the store: what may run beside a write, from another thread.
//! It holds only what is fixed once the store is open.

use std::ffi::OsStr;
use std::ops::DerefMut;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

use super::error::{Error, Result};

/// How long any connection waits for a lock before it gives up, and a read for a connection.
pub(crate) const BUSY: Duration = Duration::from_secs(5);

/// The most read connections of one database: as many as the trial kept whose measurements
/// this follows; other numbers were not tried. Each holds up to 2 MB of pages.
pub const READERS: u32 = 8;

/// Reads of one database, beside its write connection: connections kept from one read to the
/// next, opened as they are needed and closed after ten minutes unused. `Send + Clone`; a clone
/// shares them.
#[derive(Clone)]
pub struct ReadHandle(Arc<RwLock<Option<r2d2::Pool<Reads>>>>);

impl ReadHandle {
    pub(super) fn new(path: PathBuf) -> Result<ReadHandle> {
        let pool = r2d2::Pool::builder().max_size(READERS).min_idle(Some(0)).connection_timeout(BUSY).build(Reads(path))?;
        Ok(ReadHandle(Arc::new(RwLock::new(Some(pool)))))
    }

    /// Closes the connections no read is using, and gives out no more.
    pub(super) fn close(&self) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// A read connection: every connection but the store's own is opened read-only, and a
    /// write on it fails in SQLite. With all of them in use it waits, at most [`BUSY`]. The
    /// store's own, and the tests' under `stand-in`.
    #[cfg(not(feature = "stand-in"))]
    pub(super) fn reader(&self) -> Result<impl DerefMut<Target = Connection> + use<>> {
        self.kept()
    }

    #[cfg(feature = "stand-in")]
    pub fn reader(&self) -> Result<impl DerefMut<Target = Connection> + use<>> {
        self.kept()
    }

    fn kept(&self) -> Result<r2d2::PooledConnection<Reads>> {
        let pool = self.0.read().unwrap_or_else(PoisonError::into_inner).clone();
        Ok(pool.ok_or(Error::Closed)?.get()?)
    }
}

pub(super) fn read_only(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    conn.busy_timeout(BUSY)?;
    Ok(conn)
}

/// The database at `path` as its file alone has it, for one that nobody has open: nothing is
/// written beside it, where [`read_only`] makes the log's two files. In a URI, which alone can ask
/// for it, three characters of a path are not their own.
pub(super) fn immutable(path: &Path) -> rusqlite::Result<Connection> {
    let mut uri = b"file:".to_vec();
    for &b in path.as_os_str().as_bytes() {
        match b {
            b'%' | b'?' | b'#' => uri.extend(format!("%{b:02X}").bytes()),
            _ => uri.push(b),
        }
    }
    uri.extend(b"?immutable=1");
    Connection::open_with_flags(OsStr::from_bytes(&uri), OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_URI)
}

/// How the pool opens a read connection of the database at this path, and which it keeps.
struct Reads(PathBuf);

impl r2d2::ManageConnection for Reads {
    type Connection = Connection;
    type Error = rusqlite::Error;

    fn connect(&self) -> rusqlite::Result<Connection> {
        read_only(&self.0)
    }

    fn is_valid(&self, _: &mut Connection) -> rusqlite::Result<()> {
        Ok(())
    }

    /// One left inside a transaction would show its next reader what was there when it began.
    fn has_broken(&self, conn: &mut Connection) -> bool {
        !conn.is_autocommit()
    }
}
