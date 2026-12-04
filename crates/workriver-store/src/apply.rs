//! Applying a received increment (data.md 5.3). Not captured: no session exists on the
//! write connection outside a local write.

use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use rusqlite::session::{ConflictAction, ConflictType};

use crate::check::{Checked, Mode, check_changeset};
use crate::error::{ConflictKind, Error, Result, label};
use crate::guard::Mode as Guarded;
use crate::local::{self, Commit, Packet};
use crate::places::resolve;
use crate::store::Store;
use crate::stream::Stream;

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
    /// check that SQLite made the expected number of changes; the packet stored and the progress
    /// moved. A refusal changes nothing.
    ///
    /// The store does not bound what it is given: the caller (the exchange) bounds the size
    /// of a packet before it passes it on.
    pub fn apply(&self, p: &Packet) -> Result<Applied> {
        self.apply_with(p, || Ok::<(), Error>(()))
    }

    /// [`Store::apply`], then `verify` on the result inside the same transaction, which may
    /// refuse it: the page machine's `hub` row of sync.md 5.2 rule 1. It reads only.
    pub fn apply_verified<E: From<Error>>(&self, p: &Packet, verify: impl FnOnce(&Connection) -> Result<(), E>) -> Result<Applied, E> {
        self.apply_with(p, || self.guard.around(&self.conn, Guarded::Read, || verify(&self.conn)))
    }

    fn apply_with<E: From<Error>>(&self, p: &Packet, verify: impl FnOnce() -> Result<(), E>) -> Result<Applied, E> {
        if p.stream == self.me {
            return Err(Error::OwnStream(p.stream.clone()).into());
        }
        let tx = local::begin(&self.conn)?;
        let applied = self.increment(p)?;
        if matches!(applied, Applied::Applied(_)) {
            verify()?;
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
        let checked = check_changeset(conn, &self.tables, &p.stream, &p.changeset, Mode::Increment)?;
        apply_changeset(conn, &checked, &p.stream, &p.changeset)?;
        // What the parts derive from the rows it changed, in the same unit.
        crate::store::derive(conn, &self.derive)?;
        // After the change, as a local write's lookup runs: the same rows give the same places.
        let rows = resolve(conn, &self.tables, &checked.tables, checked.rows);
        local::insert_packet(conn, p)?;
        local::advance(conn, &p.stream, &p.mark(), self.version)?;
        Ok(Applied::Applied(Commit { stream: p.stream.clone(), mark: Some(p.mark()), tables: checked.tables, rows }))
    }
}

/// Applies a checked changeset. A conflict or a change count mismatch aborts the transaction.
pub(crate) fn apply_changeset(conn: &Connection, checked: &Checked, stream: &Stream, changeset: &[u8]) -> Result<()> {
    // The handler must be `Send + 'static`, hence the shared cell.
    let conflict = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&conflict);
    let mut input: &[u8] = changeset;
    let before = conn.total_changes();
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
        (Ok(()), _) if conn.total_changes() - before == checked.count => Ok(()),
        (Ok(()), _) => Err(Error::NotApplied { stream: stream.clone(), table: checked.tables.join(", ") }),
        (Err(_), Some((table, kind))) => Err(Error::Conflict { stream: stream.clone(), table, kind }),
        (Err(e), None) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;
    use rusqlite::session::Session;

    use super::apply_changeset;
    use crate::error::Error;
    use crate::check::Checked;
    use crate::stream::Stream;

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
        let r = apply_changeset(&here, &Checked { tables: vec!["note"], count: 1, rows: Vec::new() }, &Stream::PROJECT, &cs);
        assert!(matches!(r, Err(Error::NotApplied { .. })), "{r:?}");
    }

    #[test]
    fn applying_checked_inserts_does_not_query_the_rows_again() {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

        let ddl = "CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT)";
        let sender = Connection::open_in_memory().unwrap();
        sender.execute_batch(ddl).unwrap();
        let mut session = Session::new(&sender).unwrap();
        session.attach(Some("note")).unwrap();
        sender.execute_batch("INSERT INTO note VALUES ('a','hub','one'), ('b','hub','two')").unwrap();
        let mut cs = Vec::new();
        session.changeset_strm(&mut cs).unwrap();

        let mut here = Connection::open_in_memory().unwrap();
        here.execute_batch(ddl).unwrap();
        // The apply itself needs no aggregate query over the rows.
        here.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
            AuthAction::Function { function_name: "count" } => Authorization::Deny,
            _ => Authorization::Allow,
        })).unwrap();
        apply_changeset(&here, &Checked { tables: vec!["note"], count: 2, rows: Vec::new() }, &Stream::PROJECT, &cs).unwrap();
        assert_eq!(here.total_changes(), 2);
    }
}
