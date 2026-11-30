//! The store: the database file, its one write connection, and what is opened from it.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::error::{Error, Result};
use crate::guard::Guard;
use crate::local::{self, Packet, Progress};
use crate::migrate::{VERSION_KEY, migrate};
use crate::registry::{Schema, Table};
use crate::shape::check_database;
use crate::stream::Stream;

const MACHINE_KEY: &str = "machine_id";

/// One machine's main database, open for writing. There is one per database file: a second
/// open while this one lives is refused.
pub struct Store {
    pub(crate) conn: Connection,
    pub(crate) path: PathBuf,
    pub(crate) me: Stream,
    pub(crate) version: i64,
    pub(crate) tables: Vec<Table>,
    pub(crate) guard: Guard,
    /// Held for the store's life: the one write connection's claim on the file.
    _writer: File,
}

impl Store {
    /// Opens (creating it if new) the database of machine `machine_id` at `path`, migrates
    /// it to the newest version of `schema`, and refuses it when its real schema breaks a
    /// rule (data.md 4.8): before a migration, after each, and at the newest version.
    pub fn open(path: &Path, machine_id: &str, schema: &Schema) -> Result<Store> {
        let me = Stream::machine(machine_id)?;
        let path = std::path::absolute(path)?;
        let writer = claim(&path)?;
        let mut conn = Connection::open(&path)?;
        let guard = Guard::install(&mut conn)?;
        // Readers see a committed snapshot while the writer goes on.
        conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get::<_, String>(0))?;
        let stored = local::immediate(&conn, || {
            conn.execute_batch(local::TABLES)?;
            match local::meta(&conn, MACHINE_KEY)? {
                None => local::set_meta(&conn, MACHINE_KEY, machine_id)?,
                Some(stored) if stored != machine_id => return Err(Error::WrongMachine { stored, given: machine_id.to_string() }),
                Some(_) => {}
            }
            local::meta(&conn, VERSION_KEY)?.map_or(Ok(0), |v| v.parse::<i64>()).map_err(|_| Error::Registry(format!("{VERSION_KEY} is not a number")))
        })?;
        if stored > schema.latest() {
            return Err(Error::SchemaTooNew { stored, known: schema.latest() });
        }
        if stored > 0 {
            check_database(&conn, &schema.version(stored).tables)?;
        }
        migrate(&conn, schema, stored, &me)?;
        let tables = schema.version(schema.latest()).tables.clone();
        Ok(Store { conn, path, me, version: schema.latest(), tables, guard, _writer: writer })
    }

    /// This machine's own stream.
    pub fn machine(&self) -> &Stream {
        &self.me
    }

    pub fn schema_version(&self) -> i64 {
        self.version
    }

    /// A read connection: every connection but the store's own is opened read-only, and a
    /// write on it fails in SQLite.
    pub fn reader(&self) -> Result<Connection> {
        Ok(Connection::open_with_flags(&self.path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?)
    }

    /// How far this copy of `stream` is; none before its first packet.
    pub fn progress(&self, stream: &Stream) -> Result<Option<Progress>> {
        local::progress(&self.conn, "main", stream)
    }

    /// Whether this copy of `stream` is based on the present schema (data.md 5.5). A copy
    /// that is not may be shown, marked stale; nothing that must be sure of the stream's
    /// state may use it.
    pub fn is_based(&self, stream: &Stream) -> Result<bool> {
        Ok(self.progress(stream)?.is_none_or(|p| p.base_schema == self.version))
    }

    /// The page machine's own project stream stays based on itself after a migration
    /// (data.md 5.5). Only the caller knows whether this machine is the page machine.
    pub fn rebase_own_project(&self) -> Result<()> {
        self.conn.execute("UPDATE stream_progress SET base_schema = ?1 WHERE stream = ?2", rusqlite::params![self.version, Stream::Project.name()])?;
        Ok(())
    }

    /// Every packet of `stream` after `seq`, when all of them are still retained; none when
    /// some are not (the receiver is sent the whole content). A copy that is not based on
    /// the present schema is not forwarded.
    pub fn packets_after(&self, stream: &Stream, seq: i64) -> Result<Option<Vec<Packet>>> {
        let Some(here) = self.progress(stream)? else { return Ok(Some(Vec::new())) };
        if here.base_schema != self.version {
            return Err(Error::NotBased(stream.clone()));
        }
        let packets = local::packets_after(&self.conn, stream, seq)?;
        Ok((packets.len() as i64 == (here.mark.seq - seq).max(0)).then_some(packets))
    }

    /// Deletes the packets of `stream` that every registered peer has (`peers`: the seq each
    /// has applied), and those beyond the `keep` newest for a peer that stays away: past the
    /// limit that peer is sent the whole content. Returns how many were deleted.
    pub fn trim(&self, stream: &Stream, peers: &[i64], keep: u32) -> Result<usize> {
        let Some(here) = self.progress(stream)? else { return Ok(0) };
        let all_have = peers.iter().copied().min().unwrap_or(here.mark.seq);
        local::delete_packets(&self.conn, stream, all_have.max(here.mark.seq - i64::from(keep)))
    }
}

/// The lock beside the database that makes its write connection the only one.
fn claim(path: &Path) -> Result<File> {
    let mut lock = path.as_os_str().to_owned();
    lock.push(".writer");
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(PathBuf::from(lock))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::WriterHeld),
        Err(TryLockError::Error(e)) => Err(Error::Lock(e)),
    }
}
