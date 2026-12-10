//! The read side, handed out by the store: what may run beside a write, from another thread.
//! It holds only what is fixed once the store is open.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

use super::error::Result;

/// How long any connection waits for a lock before it gives up.
pub(crate) const BUSY: Duration = Duration::from_secs(5);

/// Reads of one database, beside its write connection. `Send + Clone`, no lock inside.
#[derive(Clone, Debug)]
pub struct ReadHandle {
    pub(crate) path: Arc<Path>,
}

impl ReadHandle {
    /// A read connection: every connection but the store's own is opened read-only, and a
    /// write on it fails in SQLite. The store's own, and the tests' under `stand-in`.
    #[cfg(not(feature = "stand-in"))]
    pub(super) fn reader(&self) -> Result<Connection> {
        self.open()
    }

    #[cfg(feature = "stand-in")]
    pub fn reader(&self) -> Result<Connection> {
        self.open()
    }

    fn open(&self) -> Result<Connection> {
        let conn = Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(BUSY)?;
        Ok(conn)
    }
}
