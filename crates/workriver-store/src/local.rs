//! The store's own local, unsynced tables (data.md 5.1 and 6.3): `meta`, `packet`,
//! `stream_progress`. Every statement on them is here.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::error::{EnvelopeFault, Error, Result};
use crate::places::{Changed, Rows};
use crate::stream::Stream;

pub(crate) const OWN_TABLES: [&str; 3] = ["meta", "packet", "stream_progress"];

pub(crate) const TABLES: &str = "
CREATE TABLE IF NOT EXISTS meta(key TEXT NOT NULL PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS packet(
    stream TEXT NOT NULL,
    seq INTEGER NOT NULL,
    id TEXT NOT NULL,
    prev TEXT,
    schema INTEGER NOT NULL,
    at TEXT NOT NULL,
    changeset BLOB NOT NULL,
    PRIMARY KEY (stream, seq));
CREATE TABLE IF NOT EXISTS stream_progress(
    stream TEXT NOT NULL PRIMARY KEY,
    seq INTEGER NOT NULL,
    id TEXT NOT NULL,
    at TEXT NOT NULL,
    base_schema INTEGER NOT NULL);
";

pub(crate) const MACHINE_KEY: &str = "machine_id";
pub(crate) const VERSION_KEY: &str = "schema_version";
/// The content epoch: how many whole contents this copy applied (data.md 5.4). A row's local
/// rowid, and so the order rows came to this copy in, holds only within one epoch.
pub(crate) const EPOCH_KEY: &str = "content_epoch";

/// This copy's content epoch; 0 before its first whole-content apply.
pub(crate) fn epoch(conn: &Connection) -> Result<i64> {
    match meta(conn, EPOCH_KEY)? {
        None => Ok(0),
        Some(v) => v.parse::<i64>().ok().filter(|v| *v >= 0).ok_or(Error::BadMeta(EPOCH_KEY)),
    }
}

/// The next content epoch, in the caller's transaction: only a whole-content apply calls it.
pub(crate) fn advance_epoch(conn: &Connection) -> Result<()> {
    let next = epoch(conn)?.checked_add(1).ok_or(Error::BadMeta(EPOCH_KEY))?;
    set_meta(conn, EPOCH_KEY, &next.to_string())
}

/// A point in a stream: a packet's seq, id and time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub seq: i64,
    pub id: String,
    pub at: String,
}

impl Mark {
    /// A seq of at least 1, an id and a time.
    pub(crate) fn check(&self) -> Result<()> {
        if self.seq < 1 || self.id.is_empty() || self.at.is_empty() {
            return Err(Error::Envelope(EnvelopeFault::BadMark));
        }
        Ok(())
    }
}

/// How far this copy of a stream is: the last packet applied (or written, for one's own),
/// and the schema the copy was last based on (data.md 5.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    pub mark: Mark,
    pub base_schema: i64,
}

/// One transaction of one stream (data.md 5.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub stream: Stream,
    pub seq: i64,
    pub id: String,
    /// The id of seq - 1 in this stream; none for seq 1.
    pub prev: Option<String>,
    /// The schema version it was written at.
    pub schema: i64,
    pub at: String,
    pub changeset: Vec<u8>,
}

impl Packet {
    pub(crate) fn mark(&self) -> Mark {
        Mark { seq: self.seq, id: self.id.clone(), at: self.at.clone() }
    }
}

/// A write transaction, rolled back when it is dropped without a commit: also when the
/// caller's code panics.
pub(crate) fn begin(conn: &Connection) -> Result<Transaction<'_>> {
    Ok(Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?)
}

pub(crate) fn meta(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

pub(crate) fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute("INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [key, value])?;
    Ok(())
}

pub(crate) fn progress(conn: &Connection, db: &str, stream: &Stream) -> Result<Option<Progress>> {
    let sql = format!("SELECT seq, id, at, base_schema FROM {db}.stream_progress WHERE stream = ?1");
    Ok(conn
        .prepare_cached(&sql)?
        .query_row([stream.name()], |r| Ok(Progress { mark: Mark { seq: r.get(0)?, id: r.get(1)?, at: r.get(2)? }, base_schema: r.get(3)? }))
        .optional()?)
}

/// Moves the stream's progress to `mark`. A new progress row is based on `schema`; an
/// existing one keeps its base.
pub(crate) fn advance(conn: &Connection, stream: &Stream, mark: &Mark, schema: i64) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO stream_progress(stream, seq, id, at, base_schema) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(stream) DO UPDATE SET seq = excluded.seq, id = excluded.id, at = excluded.at",
    )?
    .execute(params![stream.name(), mark.seq, mark.id, mark.at, schema])?;
    Ok(())
}

/// Sets the stream's progress to `mark`, based on `schema`; no mark, no progress.
pub(crate) fn reset(conn: &Connection, stream: &Stream, mark: Option<&Mark>, schema: i64) -> Result<()> {
    conn.execute("DELETE FROM stream_progress WHERE stream = ?1", [stream.name()])?;
    if let Some(m) = mark {
        conn.execute(
            "INSERT INTO stream_progress(stream, seq, id, at, base_schema) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![stream.name(), m.seq, m.id, m.at, schema],
        )?;
    }
    Ok(())
}

/// Marks this copy of the stream as based on `schema`.
pub(crate) fn rebase(conn: &Connection, stream: &Stream, schema: i64) -> Result<()> {
    conn.execute("UPDATE stream_progress SET base_schema = ?1 WHERE stream = ?2", params![schema, stream.name()])?;
    Ok(())
}

pub(crate) fn insert_packet(conn: &Connection, p: &Packet) -> Result<()> {
    conn.prepare_cached("INSERT INTO packet(stream, seq, id, prev, schema, at, changeset) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?
        .execute(params![p.stream.name(), p.seq, p.id, p.prev, p.schema, p.at, p.changeset])?;
    Ok(())
}

/// The id of a retained packet.
pub(crate) fn retained_id(conn: &Connection, stream: &Stream, seq: i64) -> Result<Option<String>> {
    Ok(conn.prepare_cached("SELECT id FROM packet WHERE stream = ?1 AND seq = ?2")?.query_row(params![stream.name(), seq], |r| r.get(0)).optional()?)
}

/// The retained packets of a stream after `seq`, in order.
pub(crate) fn packets_after(conn: &Connection, stream: &Stream, seq: i64) -> Result<Vec<Packet>> {
    let mut st = conn.prepare_cached("SELECT seq, id, prev, schema, at, changeset FROM packet WHERE stream = ?1 AND seq > ?2 ORDER BY seq")?;
    let rows = st.query_map(params![stream.name(), seq], |r| {
        Ok(Packet { stream: stream.clone(), seq: r.get(0)?, id: r.get(1)?, prev: r.get(2)?, schema: r.get(3)?, at: r.get(4)?, changeset: r.get(5)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn delete_packets(conn: &Connection, stream: &Stream, upto: i64) -> Result<usize> {
    Ok(conn.execute("DELETE FROM packet WHERE stream = ?1 AND seq <= ?2", params![stream.name(), upto])?)
}

/// After a migration: no packet of any stream is kept.
pub(crate) fn delete_all_packets(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM packet", [])?;
    Ok(())
}

/// The present time in UTC, RFC 3339 with milliseconds.
pub(crate) fn now(conn: &Connection) -> Result<String> {
    Ok(conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |r| r.get(0))?)
}

/// What a committed transaction recorded in a stream: for the notices the layers above send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub stream: Stream,
    /// The stream's progress after it; none for a whole content of a stream with no packet.
    pub mark: Option<Mark>,
    /// The synced tables whose rows changed, in the order first touched.
    pub tables: Vec<&'static str>,
    /// Where each table's changed rows are, one for each of `tables`, in their order
    /// (code.md 4.5, "Notices that say where").
    pub rows: Vec<Rows>,
}

impl Commit {
    /// Each changed table with where its rows are.
    pub fn changed(&self) -> impl Iterator<Item = Changed<'_>> {
        self.tables.iter().zip(&self.rows).map(|(table, rows)| Changed { table, rows })
    }
}
