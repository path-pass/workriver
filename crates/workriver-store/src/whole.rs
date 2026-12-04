//! The whole content of a stream (data.md 5.4): everything its owner currently owns, as one
//! changeset of inserts tied to a watermark; same format and same check as an increment.

use rusqlite::Connection;
use rusqlite::session::Session;

use crate::apply::apply_changeset;
use crate::check::{Mode, check_changeset};
use crate::error::{EnvelopeFault, Error, Result};
use crate::guard::Mode as Guarded;
use crate::local::{self, Commit, Mark};
use crate::places::Rows;
use crate::read::ReadHandle;
use crate::registry::OWNER;
use crate::shape::check_table;
use crate::store::Store;
use crate::stream::Stream;

/// Everything a stream's owner owns at a watermark. No watermark: the stream has no packet,
/// and then no row either.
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
    /// Replaces this copy of another's stream by a whole content, in one transaction and
    /// without capture: the watermark; the check over the whole changeset; the delete of that
    /// owner's rows; the inserts, their change count checked, any conflict rolling back everything;
    /// every derived table emptied ([`crate::Schema::with_derived`]); the content epoch
    /// advanced ([`crate::View::content_epoch`]); the derived tables derived anew
    /// ([`crate::Part::derive`]); the stream's packets dropped; the progress set to the watermark and based on the present schema. Like
    /// [`Store::apply`], it does not bound what it is given.
    pub fn apply_whole(&self, w: &Whole, replace: Replace) -> Result<Commit> {
        self.apply_whole_with(w, replace, || Ok::<(), Error>(()))
    }

    /// [`Store::apply_whole`], then `verify` on the result inside the same transaction.
    pub fn apply_whole_verified<E: From<Error>>(&self, w: &Whole, replace: Replace, verify: impl FnOnce(&Connection) -> Result<(), E>) -> Result<Commit, E> {
        self.apply_whole_with(w, replace, || self.guard.around(&self.conn, Guarded::Read, || verify(&self.conn)))
    }

    fn apply_whole_with<E: From<Error>>(&self, w: &Whole, replace: Replace, verify: impl FnOnce() -> Result<(), E>) -> Result<Commit, E> {
        if w.stream == self.me {
            return Err(Error::OwnStream(w.stream.clone()).into());
        }
        let tx = local::begin(&self.conn)?;
        let commit = self.replace(w, replace)?;
        verify()?;
        tx.commit().map_err(Error::from)?;
        Ok(commit)
    }

    fn replace(&self, w: &Whole, replace: Replace) -> Result<Commit> {
        let conn = &self.conn;
        if w.schema != self.version {
            return Err(Error::SchemaMismatch { got: w.schema, here: self.version });
        }
        match &w.mark {
            Some(m) => m.check()?,
            None if !w.changeset.is_empty() => return Err(Error::Envelope(EnvelopeFault::RowsWithoutMark)),
            None => {}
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
        for t in self.tables.iter() {
            check_table(conn, "main", t)?;
        }
        let checked = check_changeset(conn, &self.tables, &w.stream, &w.changeset, Mode::Whole)?;
        let mut deleted_tables = Vec::new();
        for t in self.tables.iter() {
            let deleted = conn.execute(&format!("DELETE FROM main.\"{}\" WHERE \"{OWNER}\" = ?1", t.name), [w.stream.owner()])?;
            if deleted > 0 && !checked.tables.contains(&t.name) {
                deleted_tables.push(t.name);
            }
        }
        apply_changeset(conn, &checked, &w.stream, &w.changeset)?;
        // What was derived from rows that may have gone, come back in another order, or come
        // from another history: none of it is kept.
        for d in self.derived.iter() {
            conn.execute(&format!("DELETE FROM main.\"{d}\""), [])?;
        }
        // Every row of the stream came again, after the rest: the order rows came to this copy
        // in, and their local rowids, are another epoch's, and what was derived is derived
        // anew, in this unit.
        local::advance_epoch(conn)?;
        crate::store::derive(conn, &self.derive)?;
        let mut tables = checked.tables;
        tables.extend(deleted_tables);
        local::delete_packets(conn, &w.stream, i64::MAX)?;
        local::reset(conn, &w.stream, w.mark.as_ref(), self.version)?;
        // A whole content may remove or move any row of the stream: "anywhere".
        let rows = tables.iter().map(|_| Rows::Anywhere).collect();
        Ok(Commit { stream: w.stream.clone(), mark: w.mark.clone(), tables, rows })
    }
}

impl ReadHandle {
    /// Builds the whole content of `stream` from one read transaction on a connection of its
    /// own, so its rows and its watermark agree while the store goes on writing. A copy that
    /// is not based on the present schema is not forwarded.
    pub fn build_whole(&self, stream: &Stream) -> Result<Whole> {
        self.build_whole_with(stream, || {})
    }

    /// The build, with `between` run after the watermark is read and before the rows are.
    ///
    /// The rows of one owner go into a scratch copy of the synced tables in memory, with a
    /// session attached: what it captures is one insert per row (the session has no row
    /// filter of its own).
    pub(crate) fn build_whole_with(&self, stream: &Stream, between: impl FnOnce()) -> Result<Whole> {
        let conn = Connection::open_in_memory()?;
        conn.busy_timeout(crate::read::BUSY)?;
        conn.execute("ATTACH ?1 AS live", [self.uri()])?;
        for t in self.tables.iter() {
            let columns: Vec<String> = t.columns.iter().map(|c| format!("\"{c}\"")).collect();
            let key: Vec<String> = t.key.iter().map(|c| format!("\"{c}\"")).collect();
            conn.execute_batch(&format!("CREATE TABLE main.\"{}\"({}, PRIMARY KEY({}))", t.name, columns.join(", "), key.join(", ")))?;
        }
        conn.execute_batch("BEGIN")?;
        let here = local::progress(&conn, "live", stream)?;
        if here.as_ref().is_some_and(|h| h.base_schema != self.version) {
            return Err(Error::NotBased(stream.clone()));
        }
        between();
        let mut session = Session::new(&conn)?;
        for t in self.tables.iter() {
            session.attach(Some(t.name))?;
            let columns: Vec<String> = t.columns.iter().map(|c| format!("\"{c}\"")).collect();
            conn.execute(
                &format!("INSERT INTO main.\"{0}\"({1}) SELECT {1} FROM live.\"{0}\" WHERE \"{OWNER}\" = ?1", t.name, columns.join(", ")),
                [stream.owner()],
            )?;
        }
        let mut changeset = Vec::new();
        session.changeset_strm(&mut changeset)?;
        drop(session);
        conn.execute_batch("COMMIT")?;
        Ok(Whole { stream: stream.clone(), mark: here.map(|h| h.mark), schema: self.version, changeset })
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::{Connection, params};

    use crate::places::Places;
    use crate::registry::{Schema, Streams, Table, Version};
    use crate::{Error, MachineId, Replace, Store, Stream};

    const NOTE: Table = Table { name: "note", columns: &["id", "owner", "text"], key: &["id"], streams: Streams::Either, places: Places::Anywhere };

    fn create(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT)")
    }

    fn open(dir: &tempfile::TempDir, id: &str) -> Store {
        let schema = Schema::new(vec![Version { tables: vec![NOTE], step: create }]).unwrap();
        Store::open(&dir.path().join("main.sqlite"), &MachineId::parse(id).unwrap(), &schema).unwrap()
    }

    fn note(s: &Store, id: &str) {
        s.write(&Stream::PROJECT, |tx| Ok::<_, Error>(tx.conn().execute("INSERT INTO note VALUES (?1, ?2, 'x')", params![id, tx.owner()])?)).unwrap();
    }

    #[test]
    fn built_while_the_write_connection_writes_its_rows_and_its_watermark_agree() {
        let (da, db) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
        let a = open(&da, "0193a000-0000-7000-8000-00000000000a");
        let b = open(&db, "0193a000-0000-7000-8000-00000000000b");
        note(&a, "n1");
        // The write connection commits a packet after the watermark is read.
        let w = a.read_handle().build_whole_with(&Stream::PROJECT, || note(&a, "n2")).unwrap();
        assert_eq!(w.mark.as_ref().map(|m| m.seq), Some(1));
        b.apply_whole(&w, Replace::Ordinary).unwrap();
        let count = |s: &Store| -> i64 { s.read_handle().reader().unwrap().query_row("SELECT count(*) FROM note", [], |r| r.get(0)).unwrap() };
        assert_eq!(count(&b), 1, "the rows are of the watermark's moment");
        // So the increments after the watermark continue it without a conflict.
        for p in a.read_handle().packets_after(&Stream::PROJECT, 1).unwrap().unwrap() {
            b.apply(&p).unwrap();
        }
        assert_eq!(count(&b), 2);
    }

    #[test]
    fn plain_apply_preserves_the_statement_cache() {
        use rusqlite::StatementStatus;

        let (da, db) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
        let a = open(&da, "0193a000-0000-7000-8000-00000000000a");
        let b = open(&db, "0193a000-0000-7000-8000-00000000000b");
        note(&a, "n1");
        let sql = "SELECT 'cached'";
        b.conn.prepare_cached(sql).unwrap().query_row([], |_| Ok(())).unwrap();
        let run_count = || b.conn.prepare_cached(sql).unwrap().get_status(StatementStatus::Run);
        let packet = a.read_handle().packets_after(&Stream::PROJECT, 0).unwrap().unwrap().remove(0);
        b.apply(&packet).unwrap();
        let after_increment = run_count();
        let whole = a.read_handle().build_whole(&Stream::PROJECT).unwrap();
        b.apply_whole(&whole, Replace::Ordinary).unwrap();
        assert_eq!((after_increment, run_count()), (1, 1));
    }
}
