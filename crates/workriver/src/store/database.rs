//! The store: the database file, its one write connection, and the read handle it gives out.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::error::{Error, Result};
use super::guard::Guard;
use super::local::{self, VERSION_KEY};
use super::read::{BUSY, ReadHandle};
use super::registry::Schema;
use super::shape::check_database;

/// Both writers wait for the commit. On macOS the disk must flush at checkpoints too
/// (machines.md 3.3).
pub(super) fn flush_settings(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("PRAGMA synchronous = FULL;")?;
    #[cfg(target_os = "macos")]
    conn.execute_batch("PRAGMA fullfsync = ON; PRAGMA checkpoint_fullfsync = ON;")?;
    #[cfg(feature = "stand-in")]
    if let Some(observe) = super::OBSERVE_FLUSH.get() {
        // A separate connection would have its own synchronous and flush settings.
        let path = conn.path().ok_or_else(|| rusqlite::Error::InvalidPath(PathBuf::new()))?;
        let get = |key| conn.pragma_query_value(None, key, |r| r.get::<_, i64>(0));
        observe(Path::new(path), &super::FlushSettings {
            journal_mode: conn.pragma_query_value(None, "journal_mode", |r| r.get(0))?,
            synchronous: get("synchronous")?,
            fullfsync: get("fullfsync")?,
            checkpoint_fullfsync: get("checkpoint_fullfsync")?,
        });
    }
    Ok(())
}

/// One writer per database file. Reads beside it use connections of their own ([`ReadHandle`]).
pub(crate) struct Store {
    writer: Option<Writer>,
    version: i64,
    read: ReadHandle,
}

struct Writer {
    conn: Connection,
    guard: Guard,
    // Release the claim only after the connection closes.
    _lock: File,
}

impl Store {
    /// The reads' connections first: the last to close, the writer folds the log into the file.
    pub(super) fn close(&mut self) {
        self.read.close();
        self.writer = None;
    }

    #[cfg(any(test, feature = "stand-in"))]
    pub(super) fn measured_connection(&self) -> &Connection { &self.writer.as_ref().unwrap().conn }

    /// Opens (creating it if new) the database at `path`, migrates it to the newest version
    /// of `schema`, and refuses it when its real tables are not the registered ones: before a
    /// migration, after each step, and at the newest version.
    pub(crate) fn open(path: &Path, schema: &Schema, durable: bool) -> Result<Store> {
        let path = std::path::absolute(path)?;
        let writer = claim(&path)?;
        let mut conn = Connection::open(&path)?;
        conn.busy_timeout(BUSY)?;
        // Readers see a committed snapshot while the writer goes on.
        let mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(Error::NotWal(mode));
        }
        if durable {
            flush_settings(&conn)?;
        }
        let guard = Guard::install(&mut conn)?;
        let tx = local::begin(&conn)?;
        conn.execute_batch(local::TABLES)?;
        tx.commit()?;
        let stored = stored(&conn, schema)?;
        for n in stored + 1..=schema.latest() {
            migrate(&conn, &guard, schema, n)?;
        }
        let read = ReadHandle::new(path)?;
        let writer = Some(Writer { conn, guard, _lock: writer });
        Ok(Store { writer, version: schema.latest(), read })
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
    pub(crate) fn write<T, E: From<Error>>(
        &self,
        #[cfg(feature = "stand-in")] commit_us: Option<&mut u128>,
        f: impl FnOnce(&Connection) -> Result<T, E>,
    ) -> Result<(T, Vec<String>), E> {
        let Writer { conn, guard, .. } = self.writer.as_ref().ok_or(Error::Closed)?;
        let tx = local::begin(conn)?;
        let out = guard.around(|| f(conn))?;
        if conn.is_autocommit() {
            return Err(Error::TransactionLost.into());
        }
        let changed = guard.take_changed();
        #[cfg(feature = "stand-in")]
        let timing = commit_us.map(|us| (us, std::time::Instant::now()));
        tx.commit().map_err(Error::from)?;
        #[cfg(feature = "stand-in")]
        if let Some((us, start)) = timing { *us = start.elapsed().as_micros(); }
        Ok((out, changed))
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        self.close();
    }
}

/// The version the database is at, 0 for none yet. It is refused when it is newer than `schema`, or
/// when its real tables are not those registered at that version.
pub(super) fn stored(conn: &Connection, schema: &Schema) -> Result<i64> {
    let stored = match local::meta(conn, VERSION_KEY)? {
        None => 0,
        Some(v) => v.parse::<i64>().ok().filter(|v| *v >= 1).ok_or(Error::BadMeta(VERSION_KEY))?,
    };
    if stored > schema.latest() {
        return Err(Error::SchemaTooNew { stored, known: schema.latest() });
    }
    if stored > 0 {
        check_database(conn, &schema.version(stored).tables)?;
    }
    Ok(stored)
}

/// Version `n`'s step, in one transaction with the version's change and the check of the
/// real schema.
fn migrate(conn: &Connection, guard: &Guard, schema: &Schema, n: i64) -> Result<()> {
    let version = schema.version(n);
    let tx = local::begin(conn)?;
    guard.without_rollback(|| (version.step)(conn).map_err(Error::from))?;
    if conn.is_autocommit() {
        return Err(Error::TransactionLost);
    }
    local::set_meta(conn, VERSION_KEY, &n.to_string())?;
    check_database(conn, &version.tables)?;
    Ok(tx.commit()?)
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

#[cfg(any(test, feature = "stand-in"))]
pub(super) fn assert_flush_settings(c: &Connection, fullfsync: bool) {
    assert_eq!(c.pragma_query_value(None, "journal_mode", |r| r.get::<_, String>(0)).unwrap(), "wal");
    let get = |key| c.pragma_query_value(None, key, |r| r.get::<_, i64>(0)).unwrap();
    let on = i64::from(fullfsync);
    assert_eq!((get("synchronous"), get("fullfsync"), get("checkpoint_fullfsync")), (2, on, on));
}

#[cfg(test)]
pub(super) fn limit_pages(c: &Connection) -> rusqlite::Error {
    let pages: i64 = c.pragma_query_value(None, "page_count", |r| r.get(0)).unwrap();
    c.pragma_update(None, "max_page_count", pages).unwrap();
    let full = c.execute_batch("CREATE TABLE probe(x)").unwrap_err();
    assert_eq!(full.sqlite_error_code(), Some(rusqlite::ErrorCode::DiskFull));
    full
}

#[test]
fn main_flush_settings() {
    if crate::alone::in_parent() { return }
    use workriver_unit::{Backend, Fault};

    let dir = tempfile::tempdir().unwrap();
    let check = |db: super::Sqlite, fullfsync| {
        db.write(|u| {
            assert_flush_settings(u.conn(), fullfsync);
            Ok::<_, Fault>(())
        }).unwrap();
    };
    check(super::Sqlite::open_main(dir.path()).unwrap(), cfg!(target_os = "macos"));
    check(super::Sqlite::open(&dir.path().join("workriver.sqlite"), &super::schema()).unwrap(), false);
}

/// machines.md 11 item 12. Change one row in each transaction, time only COMMIT.
/// Alternate which setting goes first in a pair. The first pair warms both.
#[cfg(test)]
pub(super) fn measure_commits(machine: &Connection) {
    let dir = tempfile::tempdir().unwrap();
    let main = Store::open(&dir.path().join("main.sqlite"), &super::schema(), true).unwrap();
    for (name, c) in [("main", main.measured_connection()), ("machine.sqlite", machine)] {
        c.execute_batch("CREATE TABLE sample(n INTEGER); INSERT INTO sample VALUES (0);").unwrap();
        let mut times = [Vec::new(), Vec::new()];
        for i in 0..=201 {
            for on in [i % 2 == 0, i % 2 != 0] {
                c.pragma_update(None, "fullfsync", on).unwrap();
                c.pragma_update(None, "checkpoint_fullfsync", on).unwrap();
                assert_flush_settings(c, on);
                let tx = local::begin(c).unwrap();
                assert_eq!(tx.execute("UPDATE sample SET n = n + 1", []).unwrap(), 1);
                let start = std::time::Instant::now();
                tx.commit().unwrap();
                if i > 0 {
                    times[on as usize].push(start.elapsed());
                }
            }
        }
        for (on, mut samples) in times.into_iter().enumerate() {
            samples.sort_unstable();
            println!("{name} fullfsync=checkpoint_fullfsync={on} n={} median={:?} p95={:?}", samples.len(), samples[100], samples[190]);
        }
    }
}
