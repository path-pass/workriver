//! A local write (data.md 4.1-4.3): one transaction, one stream, one packet. A session is
//! made for the transaction on the write connection, attached to every registered table, and
//! dropped at its end; what it captured becomes the stream's next packet in the same commit.

use rusqlite::Connection;
use rusqlite::session::Session;

use crate::check::{Mode, check_changeset};
use crate::error::{Error, Result};
use crate::local::{self, Mark, Packet};
use crate::store::Store;
use crate::stream::Stream;

/// The open write transaction the caller's SQL runs in.
pub struct WriteTx<'a> {
    conn: &'a Connection,
    stream: &'a Stream,
}

impl WriteTx<'_> {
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
}

impl Store {
    /// Runs `f` in one write transaction of `stream`, which must be this machine's own
    /// stream or the project stream. When `f` succeeds and its net change to the synced
    /// tables is not nothing, that change is checked (data.md 5.2) and stored as the
    /// stream's next packet; a failure anywhere rolls back everything. While `f` runs, a
    /// statement that would end the transaction, change the schema, attach a database or
    /// set a pragma is refused by SQLite.
    pub fn write<T, E: From<Error>>(&self, stream: &Stream, f: impl FnOnce(&WriteTx) -> Result<T, E>) -> Result<T, E> {
        if *stream != Stream::Project && *stream != self.me {
            return Err(Error::NotOwnStream(stream.clone()).into());
        }
        let conn = &self.conn;
        local::immediate(conn, || {
            let mut session = Session::new(conn).map_err(Error::from)?;
            for t in &self.tables {
                session.attach(Some(t.name)).map_err(Error::from)?;
            }
            let out = self.guard.around(|| f(&WriteTx { conn, stream }))?;
            let mut changeset = Vec::new();
            session.changeset_strm(&mut changeset).map_err(Error::from)?;
            drop(session);
            if !changeset.is_empty() {
                self.seal(stream, changeset)?;
            }
            Ok(out)
        })
    }

    /// Checks the captured changeset and stores it as the stream's next packet.
    fn seal(&self, stream: &Stream, changeset: Vec<u8>) -> Result<()> {
        let conn = &self.conn;
        check_changeset(conn, &self.tables, stream, &changeset, Mode::Rows)?;
        let last = local::progress(conn, "main", stream)?.map(|p| p.mark);
        let mark = Mark { seq: last.as_ref().map_or(1, |m| m.seq + 1), id: local::new_id(conn)?, at: local::now(conn)? };
        let packet = Packet {
            stream: stream.clone(),
            seq: mark.seq,
            id: mark.id.clone(),
            prev: last.map(|m| m.id),
            schema: self.version,
            at: mark.at.clone(),
            changeset,
        };
        local::insert_packet(conn, &packet)?;
        local::advance(conn, stream, &mark, self.version)
    }
}
