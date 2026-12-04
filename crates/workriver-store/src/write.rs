//! A local write (data.md 4.1-4.3): one transaction, one stream, one packet. A session is
//! made for the transaction on the write connection, attached to every registered table, and
//! dropped at its end; what it captured becomes the stream's next packet in the same commit.

use rusqlite::Connection;
use rusqlite::session::Session;

use crate::check::{Mode, check_changeset};
use crate::error::{EnvelopeFault, Error, Result};
use crate::guard::Mode as Guarded;
use crate::local::{self, Commit, Mark, Packet, Progress};
use crate::places::resolve;
use crate::store::Store;
use crate::stream::Stream;

/// The open write transaction the caller's SQL runs in.
pub struct WriteTx<'a> {
    conn: &'a Connection,
    stream: &'a Stream,
    version: i64,
}

impl WriteTx<'_> {
    /// The write connection, inside the store's transaction. What the caller's SQL may not
    /// do on it is listed in the store's guard: no transaction control, no schema change, no
    /// write to the store's own tables.
    pub fn conn(&self) -> &Connection {
        self.conn
    }

    pub fn stream(&self) -> &Stream {
        self.stream
    }

    /// The owner every row this transaction writes must carry.
    pub fn owner(&self) -> &str {
        self.stream.owner()
    }

    /// How far this copy of `stream` is, as this transaction sees it.
    pub fn progress(&self, stream: &Stream) -> Result<Option<Progress>> {
        local::progress(self.conn, "main", stream)
    }

    /// Whether this copy of `stream` is based on the present schema (data.md 5.5).
    pub fn is_based(&self, stream: &Stream) -> Result<bool> {
        Ok(self.progress(stream)?.is_none_or(|p| p.base_schema == self.version))
    }
}

impl Store {
    /// Runs `f` in one write transaction of `stream`, which must be this machine's own
    /// stream or the project stream, and based on the present schema. When `f` succeeds and
    /// its net change to the synced tables is not nothing, that change is checked (data.md
    /// 5.2) and stored as the stream's next packet, and what it recorded is returned beside
    /// `f`'s value. A failure anywhere, a panic included, rolls back everything.
    pub fn write<T, E: From<Error>>(&self, stream: &Stream, f: impl FnOnce(&WriteTx) -> Result<T, E>) -> Result<(T, Option<Commit>), E> {
        if *stream != Stream::PROJECT && *stream != self.me {
            return Err(Error::NotOwnStream(stream.clone()).into());
        }
        let conn = &self.conn;
        let tx = local::begin(conn)?;
        let last = local::progress(conn, "main", stream)?;
        if last.as_ref().is_some_and(|p| p.base_schema != self.version) {
            return Err(Error::NotBased(stream.clone()).into());
        }
        let mut session = Session::new(conn).map_err(Error::from)?;
        for t in self.tables.iter() {
            session.attach(Some(t.name)).map_err(Error::from)?;
        }
        let out = self.guard.around(conn, Guarded::Write, || f(&WriteTx { conn, stream, version: self.version }))?;
        if conn.is_autocommit() {
            return Err(Error::TransactionLost.into());
        }
        let mut changeset = Vec::new();
        session.changeset_strm(&mut changeset).map_err(Error::from)?;
        drop(session);
        let commit = if changeset.is_empty() { None } else { Some(self.seal(stream, last.map(|p| p.mark), changeset)?) };
        if commit.is_some() {
            // What the parts derive from the rows it changed, in the same unit.
            crate::store::derive(conn, &self.derive)?;
        }
        tx.commit().map_err(Error::from)?;
        Ok((out, commit))
    }

    /// Checks the captured changeset and stores it as the stream's next packet.
    fn seal(&self, stream: &Stream, last: Option<Mark>, changeset: Vec<u8>) -> Result<Commit> {
        let conn = &self.conn;
        // Checked after the closure wrote: a lookup reads the rows as this transaction left them.
        let checked = check_changeset(conn, &self.tables, stream, &changeset, Mode::Local)?;
        let rows = resolve(conn, &self.tables, &checked.tables, checked.rows);
        let seq = last.as_ref().map_or(Some(1), |m| m.seq.checked_add(1)).ok_or(Error::Envelope(EnvelopeFault::SeqOutOfRange))?;
        let mark = Mark { seq, id: workriver_unit::new_id(), at: local::now(conn)? };
        let packet = Packet { stream: stream.clone(), seq, id: mark.id.clone(), prev: last.map(|m| m.id), schema: self.version, at: mark.at.clone(), changeset };
        local::insert_packet(conn, &packet)?;
        local::advance(conn, stream, &mark, self.version)?;
        Ok(Commit { stream: stream.clone(), mark: Some(mark), tables: checked.tables, rows })
    }
}
