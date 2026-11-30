//! Applying a received increment (data.md 5.3). Not captured: no session exists on the
//! write connection outside a local write.

use std::io::Read;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
use rusqlite::hooks::Action;
use rusqlite::session::{ChangesetIter, ConflictAction, ConflictType};
use rusqlite::types::ToSqlOutput;

use crate::check::{Mode, check_changeset};
use crate::error::{ConflictKind, Error, Result, label};
use crate::guard::Mode as Guarded;
use crate::local::{self, Commit, Packet};
use crate::registry::Table;
use crate::store::Store;

/// What an increment did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    Applied(Commit),
    /// At or below the progress here, with the id here: skipped.
    Repeat,
    /// Below the progress here and no longer retained, so it cannot be compared; it can
    /// change nothing and is passed over (sync.md 4 tells it apart from a repeat).
    PassedOver,
}

impl Store {
    /// Applies one packet of another's stream, in one transaction: the schema and the base;
    /// the place in the chain; the check; the changeset, any conflict aborting, and the
    /// check that every change is now in its table; the packet stored and the progress
    /// moved. A refusal changes nothing.
    ///
    /// The store does not bound what it is given: the caller (the exchange) bounds the size
    /// of a packet before it passes it on.
    pub fn apply(&self, p: &Packet) -> Result<Applied> {
        self.apply_verified(p, |_| Ok::<(), Error>(()))
    }

    /// [`Store::apply`], then `verify` on the result inside the same transaction, which may
    /// refuse it: the page machine's `hub` row of sync.md 5.2 rule 1. It reads only.
    pub fn apply_verified<E: From<Error>>(&self, p: &Packet, verify: impl FnOnce(&Connection) -> Result<(), E>) -> Result<Applied, E> {
        if p.stream == self.me {
            return Err(Error::OwnStream(p.stream.clone()).into());
        }
        let tx = local::begin(&self.conn)?;
        let applied = self.increment(p)?;
        if matches!(applied, Applied::Applied(_)) {
            self.guard.around(&self.conn, Guarded::Read, || verify(&self.conn))?;
        }
        tx.commit().map_err(Error::from)?;
        Ok(applied)
    }

    fn increment(&self, p: &Packet) -> Result<Applied> {
        let conn = &self.conn;
        if p.schema != self.version {
            return Err(Error::SchemaMismatch { got: p.schema, here: self.version });
        }
        p.mark().check()?;
        let here = local::progress(conn, "main", &p.stream)?;
        if here.as_ref().is_some_and(|h| h.base_schema != self.version) {
            return Err(Error::NotBased(p.stream.clone()));
        }
        let (seq, id) = here.map_or((0, None), |h| (h.mark.seq, Some(h.mark.id)));
        if p.seq <= seq {
            let known = if p.seq == seq { id } else { local::retained_id(conn, &p.stream, p.seq)? };
            return match known {
                Some(k) if k == p.id => Ok(Applied::Repeat),
                Some(_) => Err(Error::Diverged { stream: p.stream.clone(), seq: p.seq }),
                None => Ok(Applied::PassedOver),
            };
        }
        // p.seq > seq here, so seq < i64::MAX and seq + 1 cannot overflow.
        if p.seq != seq + 1 {
            return Err(Error::Gap { stream: p.stream.clone(), have: seq, got: p.seq });
        }
        if p.prev != id {
            return Err(Error::Diverged { stream: p.stream.clone(), seq: p.seq });
        }
        let tables = check_changeset(conn, &self.tables, &p.stream, &p.changeset, Mode::Increment)?;
        apply_changeset(conn, &self.tables, &p.stream, &p.changeset)?;
        local::insert_packet(conn, p)?;
        local::advance(conn, &p.stream, &p.mark(), self.version)?;
        Ok(Applied::Applied(Commit { stream: p.stream.clone(), mark: Some(p.mark()), tables }))
    }
}

/// Applies a checked changeset; the first conflict of any kind aborts it. Then every insert
/// and update is looked up in its table: SQLite's success is not taken on its word.
pub(crate) fn apply_changeset(conn: &Connection, tables: &[Table], stream: &crate::stream::Stream, changeset: &[u8]) -> Result<()> {
    // The handler must be `Send + 'static`, hence the shared cell.
    let conflict = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&conflict);
    let mut input: &[u8] = changeset;
    let applied = conn.apply_strm(&mut input, None::<fn(&str) -> bool>, move |kind, item| {
        let kind = match kind {
            ConflictType::SQLITE_CHANGESET_DATA => ConflictKind::Data,
            ConflictType::SQLITE_CHANGESET_NOTFOUND => ConflictKind::NotFound,
            ConflictType::SQLITE_CHANGESET_CONFLICT => ConflictKind::Conflict,
            ConflictType::SQLITE_CHANGESET_FOREIGN_KEY => ConflictKind::ForeignKey,
            _ => ConflictKind::Constraint,
        };
        let table = item.op().map(|op| label(op.table_name())).unwrap_or_default();
        *seen.lock().expect("the conflict record") = Some((table, kind));
        ConflictAction::SQLITE_CHANGESET_ABORT
    });
    match (applied, conflict.lock().expect("the conflict record").take()) {
        (Ok(()), _) => confirm(conn, tables, stream, changeset),
        (Err(_), Some((table, kind))) => Err(Error::Conflict { stream: stream.clone(), table, kind }),
        (Err(e), None) => Err(e.into()),
    }
}

/// Every insert is in its table with all its values, every update with its new values.
fn confirm(conn: &Connection, tables: &[Table], stream: &crate::stream::Stream, changeset: &[u8]) -> Result<()> {
    let mut input: &[u8] = changeset;
    let input: &mut dyn Read = &mut input;
    let mut changes = ChangesetIter::start_strm(&input)?;
    while let Some(item) = changes.next()? {
        let op = item.op()?;
        let t = tables.iter().find(|t| t.name == op.table_name()).expect("checked before");
        let mut filter = Vec::new();
        let mut values: Vec<ToSqlOutput> = Vec::new();
        for (i, c) in t.columns.iter().enumerate() {
            let v = match op.code() {
                Action::SQLITE_UPDATE if t.key.contains(c) => item.old_value(i),
                _ => item.new_value(i),
            };
            match v {
                Ok(v) => {
                    values.push(ToSqlOutput::Borrowed(v));
                    filter.push(format!("\"{c}\" IS ?{}", values.len()));
                }
                Err(rusqlite::Error::InvalidColumnIndex(_)) => {}
                Err(e) => return Err(e.into()),
            }
        }
        let sql = format!("SELECT count(*) FROM main.\"{}\" WHERE {}", t.name, filter.join(" AND "));
        let n: i64 = conn.prepare_cached(&sql)?.query_row(rusqlite::params_from_iter(values), |r| r.get(0))?;
        if n != 1 {
            return Err(Error::NotApplied { stream: stream.clone(), table: t.name.to_string() });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;
    use rusqlite::session::Session;

    use super::apply_changeset;
    use crate::error::Error;
    use crate::registry::{Streams, Table};
    use crate::stream::Stream;

    const NOTE: Table = Table { name: "note", columns: &["id", "owner", "text"], key: &["id"], streams: Streams::Either };

    #[test]
    fn what_sqlite_skipped_without_a_conflict_is_found_after_the_apply() {
        // A table that ignores a taken key (the store refuses to open one; here it is made
        // directly, to show that the check after the apply would still see it).
        let here = Connection::open_in_memory().unwrap();
        here.execute_batch("CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY ON CONFLICT IGNORE, owner TEXT NOT NULL, text TEXT); INSERT INTO note VALUES ('x', 'other', 'theirs');").unwrap();
        let sender = Connection::open_in_memory().unwrap();
        sender.execute_batch("CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT)").unwrap();
        let mut s = Session::new(&sender).unwrap();
        s.attach(None::<&str>).unwrap();
        sender.execute_batch("INSERT INTO note VALUES ('x', 'hub', 'ours')").unwrap();
        let mut cs = Vec::new();
        s.changeset_strm(&mut cs).unwrap();
        let r = apply_changeset(&here, &[NOTE], &Stream::PROJECT, &cs);
        assert!(matches!(r, Err(Error::NotApplied { .. })), "{r:?}");
    }
}
