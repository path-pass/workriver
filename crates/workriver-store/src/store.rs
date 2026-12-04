//! The store: the database file, its one write connection, and the read handle it gives out.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::Connection;

use crate::error::{Error, Result, SchemaFault};
use crate::guard::Guard;
use crate::local::{self, MACHINE_KEY, VERSION_KEY};
use crate::read::{BUSY, ReadHandle};
use crate::registry::{Schema, Step, Table};
use crate::shape::{check_database, trigger_on};
use crate::stream::{MachineId, Stream};

/// One machine's main database, open for writing. There is one per database file: a second
/// open while this one lives is refused. It writes; reads that run beside it go through its
/// [`ReadHandle`].
pub struct Store {
    pub(crate) conn: Connection,
    pub(crate) me: Stream,
    pub(crate) version: i64,
    pub(crate) tables: Arc<[Table]>,
    /// Local tables derived from synced rows, emptied by every whole-content apply.
    pub(crate) derived: Arc<[&'static str]>,
    /// The parts' steps that bring those tables up to the synced rows, run inside every unit
    /// that changes synced rows ([`crate::Part::derive`]).
    pub(crate) derive: Arc<[Step]>,
    pub(crate) guard: Guard,
    read: ReadHandle,
    /// Held for the store's life: the one write connection's claim on the file.
    _writer: File,
}

impl Store {
    /// Opens (creating it if new) the database of machine `machine` at `path`, migrates it
    /// to the newest version of `schema`, and refuses it when its real schema breaks a rule
    /// (data.md 4.8): before a migration, after each step, and at the newest version.
    pub fn open(path: &Path, machine: &MachineId, schema: &Schema) -> Result<Store> {
        let me = Stream::machine(machine);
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
        match local::meta(&conn, MACHINE_KEY)? {
            None => local::set_meta(&conn, MACHINE_KEY, machine.as_str())?,
            Some(stored) if stored != machine.as_str() => return Err(Error::WrongMachine { stored, given: machine.as_str().to_string() }),
            Some(_) => {}
        }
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
            migrate(&conn, &guard, schema, n, &me)?;
        }
        if stored == schema.latest() {
            at_open(&conn, &guard, schema)?;
        }
        let tables: Arc<[Table]> = schema.version(schema.latest()).tables.clone().into();
        let read = ReadHandle { path: path.into(), tables: Arc::clone(&tables), version: schema.latest() };
        Ok(Store { conn, me, version: schema.latest(), tables, derived: schema.derived().into(), derive: schema.derive().into(), guard, read, _writer: writer })
    }

    /// This machine's own stream.
    pub fn machine(&self) -> &Stream {
        &self.me
    }

    pub fn schema_version(&self) -> i64 {
        self.version
    }

    /// The read side, for reads and builds that run beside the writes.
    pub fn read_handle(&self) -> ReadHandle {
        self.read.clone()
    }

    /// The page machine's own project stream stays based on itself after a migration
    /// (data.md 5.5). Only the caller knows whether this machine is the page machine: `sync`
    /// calls this at every start of the page service, when the newest `hub` row names this
    /// machine and it remembers no higher one (sync.md 5.1), before the first write of P or
    /// any forwarding. A write of P before it is refused as not based.
    pub fn rebase_own_project(&self) -> Result<()> {
        local::rebase(&self.conn, &Stream::PROJECT, self.version)
    }

    /// Deletes the packets of `stream` that every registered peer has (`peers`: the seq each
    /// has applied, offline ones included), and those beyond the `keep` newest for a peer
    /// that stays away: past the limit that peer is sent the whole content. Returns how many
    /// were deleted.
    pub fn trim(&self, stream: &Stream, peers: &[i64], keep: u32) -> Result<usize> {
        let Some(here) = local::progress(&self.conn, "main", stream)? else { return Ok(0) };
        let all_have = peers.iter().copied().min().unwrap_or(here.mark.seq);
        local::delete_packets(&self.conn, stream, all_have.max(here.mark.seq.saturating_sub(i64::from(keep))))
    }
}

/// Version `n`'s step, local and not captured, in one transaction with the version's change
/// and the check of the real schema. After it every packet is deleted; this machine's own
/// stream stays based on itself; every other copy keeps its lower base, so no increment is
/// applied to it and it is not forwarded until a whole content from its writer replaced it.
/// The step that reaches the newest version also does, before its commit, what every open
/// does ([`at_open`]): so a failure there, a derive's too, leaves the store at the version
/// before, its rows and packets as they were.
fn migrate(conn: &Connection, guard: &Guard, schema: &Schema, n: i64, me: &Stream) -> Result<()> {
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
        // Before the commit: what every open makes (a derived table a part makes there and not
        // in a version's step), the derive steps, and the check that every derived table is
        // there. A failure in any of them leaves the version before.
        open_steps(conn, guard, schema)?;
    }
    local::delete_all_packets(conn)?;
    local::rebase(conn, me, n)?;
    Ok(tx.commit()?)
}

/// What every open does, in one local transaction that is not captured (an open that migrates
/// does it in the transaction of its last migration instead): the parts' steps of every open
/// ([`crate::Part::at_open`]), then their derive steps ([`crate::Part::derive`]), then the
/// check that every derived table is there. Any failure rolls all of it back and refuses the
/// open with its reason.
fn at_open(conn: &Connection, guard: &Guard, schema: &Schema) -> Result<()> {
    let tx = local::begin(conn)?;
    open_steps(conn, guard, schema)?;
    Ok(tx.commit()?)
}

/// The parts' open steps, then their derive steps, then the check of the derived tables, in the
/// caller's transaction ([`at_open`], or the migration that reaches the newest version).
fn open_steps(conn: &Connection, guard: &Guard, schema: &Schema) -> Result<()> {
    guard.without_rollback(|| schema.at_open().iter().chain(schema.derive()).try_for_each(|step| step(conn)).map_err(Error::from))?;
    if conn.is_autocommit() {
        return Err(Error::TransactionLost);
    }
    check_derived(conn, schema.derived())
}

/// The parts' derive steps, in the caller's transaction, after it changed synced rows.
pub(crate) fn derive(conn: &Connection, steps: &[Step]) -> Result<()> {
    Ok(steps.iter().try_for_each(|step| step(conn))?)
}

/// Every derived table is a table of `main` with no trigger on it, so that the delete of a
/// whole-content apply empties it.
fn check_derived(conn: &Connection, derived: &[&'static str]) -> Result<()> {
    for d in derived {
        let here: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM main.sqlite_master WHERE type = 'table' AND name = ?1)", [d], |r| r.get(0))?;
        if !here {
            return Err(Error::Schema { table: d.to_string(), fault: SchemaFault::Missing });
        }
        if let Some(t) = trigger_on(conn, d)? {
            return Err(Error::Schema { table: d.to_string(), fault: SchemaFault::Trigger(t) });
        }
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
