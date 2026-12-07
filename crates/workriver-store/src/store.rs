//! The store: the database file, its one write connection, and the read handle it gives out.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::error::{Error, Result};
use crate::guard::Guard;
use crate::local::{self, VERSION_KEY};
use crate::read::{BUSY, ReadHandle};
use crate::registry::Schema;
use crate::shape::check_database;

/// The main database, open for writing. There is one per database file: a second open while
/// this one lives is refused. It writes; reads that run beside it go through its
/// [`ReadHandle`].
pub(crate) struct Store {
    conn: Connection,
    version: i64,
    guard: Guard,
    read: ReadHandle,
    /// Held for the store's life: the one write connection's claim on the file.
    _writer: File,
}

impl Store {
    /// Opens (creating it if new) the database at `path`, migrates it to the newest version
    /// of `schema`, and refuses it when its real tables are not the registered ones: before a
    /// migration, after each step, and at the newest version.
    pub(crate) fn open(path: &Path, schema: &Schema) -> Result<Store> {
        let path = std::path::absolute(path)?;
        let writer = claim(&path)?;
        let mut conn = Connection::open(&path)?;
        conn.busy_timeout(BUSY)?;
        // Readers see a committed snapshot while the writer goes on.
        let mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(Error::NotWal(mode));
        }
        let guard = Guard::install(&mut conn)?;
        let tx = local::begin(&conn)?;
        conn.execute_batch(local::TABLES)?;
        let stored = match local::meta(&conn, VERSION_KEY)? {
            None => 0,
            Some(v) => v.parse::<i64>().ok().filter(|v| *v >= 1).ok_or(Error::BadMeta(VERSION_KEY))?,
        };
        tx.commit()?;
        if stored > schema.latest() {
            return Err(Error::SchemaTooNew { stored, known: schema.latest() });
        }
        if stored > 0 {
            check_database(&conn, &schema.version(stored).tables)?;
        }
        // The migration that reaches the newest version does what every open does in its own
        // transaction; with nothing to migrate the open does it in one of its own.
        for n in stored + 1..=schema.latest() {
            migrate(&conn, &guard, schema, n)?;
        }
        if stored == schema.latest() {
            at_open(&conn, &guard, schema)?;
        }
        let read = ReadHandle { path: path.into() };
        Ok(Store { conn, version: schema.latest(), guard, read, _writer: writer })
    }

    pub(crate) fn schema_version(&self) -> i64 {
        self.version
    }

    /// The read side, for reads that run beside the writes.
    pub(crate) fn read_handle(&self) -> ReadHandle {
        self.read.clone()
    }

    /// Runs `f` in one write transaction and commits it when `f` succeeds, returning beside
    /// `f`'s value the tables whose rows it changed. A failure anywhere, a panic included,
    /// rolls back everything.
    pub(crate) fn write<T, E: From<Error>>(&self, f: impl FnOnce(&Connection) -> Result<T, E>) -> Result<(T, Vec<String>), E> {
        let conn = &self.conn;
        let tx = local::begin(conn)?;
        let out = self.guard.around(|| f(conn))?;
        if conn.is_autocommit() {
            return Err(Error::TransactionLost.into());
        }
        let changed = self.guard.take_changed();
        tx.commit().map_err(Error::from)?;
        Ok((out, changed))
    }
}

/// Version `n`'s step, in one transaction with the version's change and the check of the
/// real schema. The step that reaches the newest version also does, before its commit, what
/// every open does ([`at_open`]): so a failure there leaves the store at the version before.
fn migrate(conn: &Connection, guard: &Guard, schema: &Schema, n: i64) -> Result<()> {
    let version = schema.version(n);
    let tx = local::begin(conn)?;
    guard.without_rollback(|| {
        (version.step)(conn)?;
        schema.part_steps(n).iter().try_for_each(|step| step(conn))
    }.map_err(Error::from))?;
    if conn.is_autocommit() {
        return Err(Error::TransactionLost);
    }
    local::set_meta(conn, VERSION_KEY, &n.to_string())?;
    check_database(conn, &version.tables)?;
    if n == schema.latest() {
        open_steps(conn, guard, schema)?;
    }
    Ok(tx.commit()?)
}

/// What every open does, in one transaction (an open that migrates does it in the
/// transaction of its last migration instead): the parts' steps of every open
/// ([`crate::Part::at_open`]). Any failure rolls all of it back and refuses the open with its
/// reason.
fn at_open(conn: &Connection, guard: &Guard, schema: &Schema) -> Result<()> {
    let tx = local::begin(conn)?;
    open_steps(conn, guard, schema)?;
    Ok(tx.commit()?)
}

/// The parts' open steps, in the caller's transaction ([`at_open`], or the migration that
/// reaches the newest version).
fn open_steps(conn: &Connection, guard: &Guard, schema: &Schema) -> Result<()> {
    guard.without_rollback(|| schema.at_open().iter().try_for_each(|step| step(conn)).map_err(Error::from))?;
    if conn.is_autocommit() {
        return Err(Error::TransactionLost);
    }
    Ok(())
}

/// The lock beside the database that makes its write connection the only one.
fn claim(path: &Path) -> Result<File> {
    let mut lock = path.as_os_str().to_owned();
    lock.push(".writer");
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(PathBuf::from(lock))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::WriterHeld),
        Err(TryLockError::Error(e)) => Err(Error::Io(e)),
    }
}
