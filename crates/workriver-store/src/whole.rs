//! The whole content of a stream (data.md 5.4): everything its owner currently owns, as one
//! changeset of inserts tied to a watermark; same format and same check as an increment.

use std::path::Path;

use rusqlite::Connection;
use rusqlite::session::Session;

use crate::apply::{apply_changeset, read_only};
use crate::check::{Mode, check_changeset};
use crate::error::{Error, Result};
use crate::local::{self, Mark};
use crate::registry::Table;
use crate::shape::check_table;
use crate::store::Store;
use crate::stream::Stream;

/// Everything a stream's owner owns at a watermark. No watermark: the stream has no packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whole {
    pub stream: Stream,
    pub mark: Option<Mark>,
    pub schema: i64,
    pub changeset: Vec<u8>,
}

/// What a whole content may replace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replace {
    /// Not a copy whose progress is ahead of the watermark, nor one at the same seq with
    /// another id: a disagreement is never overwritten.
    Ordinary,
    /// Whatever the progress here: the user's explicit repair (sync.md 4), or the project
    /// stream from a page machine with a higher number (sync.md 5.2). The caller has
    /// established which.
    Regardless,
}

impl Store {
    /// Builds the whole content of `stream` from one read transaction on a connection of its
    /// own, so its rows and its watermark agree while the write connection goes on writing.
    /// A copy that is not based on the present schema is not forwarded.
    pub fn build_whole(&self, stream: &Stream) -> Result<Whole> {
        Snapshot::take(&self.path, &self.tables, self.version, stream)?.build()
    }

    /// Replaces this copy of another's stream by a whole content, in one transaction and
    /// without capture: the check over the whole changeset; the delete of that owner's rows;
    /// the inserts, any conflict rolling back everything; the stream's packets dropped; the
    /// progress set to the watermark and based on the present schema; then `verify`.
    pub fn apply_whole<E: From<Error>>(&self, w: &Whole, replace: Replace, verify: impl FnOnce(&Connection) -> Result<(), E>) -> Result<(), E> {
        if w.stream == self.me {
            return Err(Error::OwnStream(w.stream.clone()).into());
        }
        local::immediate(&self.conn, || {
            self.replace(w, replace)?;
            read_only(&self.conn, &self.guard, verify)
        })
    }

    fn replace(&self, w: &Whole, replace: Replace) -> Result<()> {
        let conn = &self.conn;
        if w.schema != self.version {
            return Err(Error::SchemaMismatch { got: w.schema, here: self.version });
        }
        if replace == Replace::Ordinary
            && let Some(here) = local::progress(conn, "main", &w.stream)?
        {
            let got = w.mark.as_ref().map_or(0, |m| m.seq);
            if got < here.mark.seq {
                return Err(Error::Stale { stream: w.stream.clone(), have: here.mark.seq, got });
            }
            if got == here.mark.seq && w.mark.as_ref().map(|m| &m.id) != Some(&here.mark.id) {
                return Err(Error::Diverged { stream: w.stream.clone(), seq: got });
            }
        }
        for t in &self.tables {
            check_table(conn, "main", t)?;
        }
        check_changeset(conn, &self.tables, &w.stream, &w.changeset, Mode::Whole)?;
        for t in &self.tables {
            conn.execute(&format!("DELETE FROM main.\"{}\" WHERE \"{}\" = ?1", t.name, t.owner), [w.stream.owner()])?;
        }
        if !w.changeset.is_empty() {
            apply_changeset(conn, &w.stream, &w.changeset)?;
        }
        local::delete_packets(conn, &w.stream, i64::MAX)?;
        local::reset(conn, &w.stream, w.mark.as_ref(), self.version)
    }
}

/// A read transaction on the database file, attached read-only to an in-memory connection
/// that holds two scratch copies of the synced tables: one receives the stream's rows, the
/// other stays empty, and a session's diff between them is the whole content.
pub(crate) struct Snapshot {
    conn: Connection,
    stream: Stream,
    tables: Vec<Table>,
    schema: i64,
    mark: Option<Mark>,
}

impl Snapshot {
    /// Begins the read transaction and reads the watermark: the rows read later are of the
    /// same moment.
    pub(crate) fn take(path: &Path, tables: &[Table], schema: i64, stream: &Stream) -> Result<Snapshot> {
        let conn = Connection::open_in_memory()?;
        conn.execute("ATTACH ?1 AS live", [read_only_uri(path)])?;
        conn.execute_batch("ATTACH ':memory:' AS empty")?;
        for t in tables {
            let columns: Vec<String> = t.columns.iter().map(|c| format!("\"{c}\"")).collect();
            let key: Vec<String> = t.key.iter().map(|c| format!("\"{c}\"")).collect();
            for db in ["main", "empty"] {
                conn.execute_batch(&format!("CREATE TABLE {db}.\"{}\"({}, PRIMARY KEY({}))", t.name, columns.join(", "), key.join(", ")))?;
            }
        }
        conn.execute_batch("BEGIN")?;
        let here = local::progress(&conn, "live", stream)?;
        if here.as_ref().is_some_and(|h| h.base_schema != schema) {
            return Err(Error::NotBased(stream.clone()));
        }
        Ok(Snapshot { conn, stream: stream.clone(), tables: tables.to_vec(), schema, mark: here.map(|h| h.mark) })
    }

    pub(crate) fn build(self) -> Result<Whole> {
        let conn = &self.conn;
        let mut session = Session::new(conn)?;
        for t in &self.tables {
            check_table(conn, "live", t)?;
            let columns: Vec<String> = t.columns.iter().map(|c| format!("\"{c}\"")).collect();
            let columns = columns.join(", ");
            conn.execute(
                &format!("INSERT INTO main.\"{0}\"({1}) SELECT {1} FROM live.\"{0}\" WHERE \"{2}\" = ?1", t.name, columns, t.owner),
                [self.stream.owner()],
            )?;
            session.attach(Some(t.name))?;
            session.diff("empty", t.name)?;
        }
        let mut changeset = Vec::new();
        session.changeset_strm(&mut changeset)?;
        drop(session);
        conn.execute_batch("COMMIT")?;
        Ok(Whole { stream: self.stream, mark: self.mark, schema: self.schema, changeset })
    }
}

/// `file:<path>?mode=ro`, the path percent-encoded where a URI needs it.
fn read_only_uri(path: &Path) -> String {
    let mut uri = String::from("file:");
    for b in path.as_os_str().as_encoded_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => uri.push(*b as char),
            _ => uri.push_str(&format!("%{b:02X}")),
        }
    }
    uri.push_str("?mode=ro");
    uri
}

#[cfg(test)]
mod tests {
    use rusqlite::{Connection, params};

    use super::*;
    use crate::registry::{Schema, Version};

    const NOTE: Table = Table { name: "note", columns: &["id", "owner", "text"], key: &["id"], owner: "owner" };
    const A: &str = "0193a000-0000-7000-8000-00000000000a";
    const B: &str = "0193a000-0000-7000-8000-00000000000b";

    fn create(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT)")
    }

    fn note(s: &Store, id: &str) {
        s.write(&Stream::Project, |tx| {
            tx.conn().execute("INSERT INTO note VALUES (?1, ?2, 'x')", params![id, tx.owner()])?;
            Ok::<_, Error>(())
        })
        .unwrap();
    }

    fn count(s: &Store) -> i64 {
        s.reader().unwrap().query_row("SELECT count(*) FROM note", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn built_while_the_write_connection_writes_its_rows_and_its_watermark_agree() {
        let schema = Schema::new(vec![Version { tables: vec![NOTE], step: create }]).unwrap();
        let (da, db) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
        let a = Store::open(&da.path().join("main.sqlite"), A, &schema).unwrap();
        let b = Store::open(&db.path().join("main.sqlite"), B, &schema).unwrap();
        note(&a, "n1");
        let snapshot = Snapshot::take(&a.path, &a.tables, a.version, &Stream::Project).unwrap();
        // The write connection commits a packet while the whole content is being built.
        note(&a, "n2");
        let w = snapshot.build().unwrap();
        assert_eq!(w.mark.as_ref().map(|m| m.seq), Some(1));
        b.apply_whole(&w, Replace::Ordinary, |_| Ok::<_, Error>(())).unwrap();
        assert_eq!(count(&b), 1, "the rows are of the watermark's moment");
        // So the increments after the watermark continue it without a conflict.
        for p in a.packets_after(&Stream::Project, 1).unwrap().unwrap() {
            b.apply(&p, |_| Ok::<_, Error>(())).unwrap();
        }
        assert_eq!(count(&b), 2);
    }
}
