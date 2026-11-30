//! Applying a received increment (data.md 5.3). Not captured: no session exists on the
//! write connection outside a local write.

use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use rusqlite::session::ConflictAction;

use crate::check::{Mode, check_changeset};
use crate::error::{Error, Result};
use crate::guard::Guard;
use crate::local::{self, Mark, Packet};
use crate::store::Store;
use crate::stream::Stream;

/// What an increment did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    Applied,
    /// At or below the progress here, with the id here: skipped.
    Repeat,
    /// Below the progress here and no longer retained, so it cannot be compared; it can
    /// change nothing and is passed over.
    PassedOver,
}

impl Store {
    /// Applies one packet of another's stream, in one transaction: the schema and the base;
    /// the place in the chain; the check; the changeset, any conflict aborting; the packet
    /// stored and the progress moved; then `verify`, which reads the result and may refuse
    /// it (sync.md 5.2 rule 1: the `hub` row applied must be the one announced). A refusal
    /// changes nothing.
    pub fn apply<E: From<Error>>(&self, p: &Packet, verify: impl FnOnce(&Connection) -> Result<(), E>) -> Result<Applied, E> {
        if p.stream == self.me {
            return Err(Error::OwnStream(p.stream.clone()).into());
        }
        local::immediate(&self.conn, || {
            let applied = self.increment(p)?;
            if applied == Applied::Applied {
                read_only(&self.conn, &self.guard, verify)?;
            }
            Ok(applied)
        })
    }

    fn increment(&self, p: &Packet) -> Result<Applied> {
        let conn = &self.conn;
        if p.schema != self.version {
            return Err(Error::SchemaMismatch { got: p.schema, here: self.version });
        }
        let here = local::progress(conn, "main", &p.stream)?;
        if here.as_ref().is_some_and(|h| h.base_schema != self.version) {
            return Err(Error::NotBased(p.stream.clone()));
        }
        let (seq, id) = here.map_or((0, None), |h| (h.mark.seq, Some(h.mark.id)));
        if p.seq < 1 {
            return Err(Error::Gap { stream: p.stream.clone(), have: seq, got: p.seq });
        }
        if p.seq <= seq {
            let known = if p.seq == seq { id } else { local::retained_id(conn, &p.stream, p.seq)? };
            return match known {
                Some(k) if k == p.id => Ok(Applied::Repeat),
                Some(_) => Err(Error::Diverged { stream: p.stream.clone(), seq: p.seq }),
                None => Ok(Applied::PassedOver),
            };
        }
        if p.seq != seq + 1 {
            return Err(Error::Gap { stream: p.stream.clone(), have: seq, got: p.seq });
        }
        if p.prev != id {
            return Err(Error::Diverged { stream: p.stream.clone(), seq: p.seq });
        }
        check_changeset(conn, &self.tables, &p.stream, &p.changeset, Mode::Rows)?;
        apply_changeset(conn, &p.stream, &p.changeset)?;
        local::insert_packet(conn, p)?;
        local::advance(conn, &p.stream, &Mark { seq: p.seq, id: p.id.clone(), at: p.at.clone() }, self.version)?;
        Ok(Applied::Applied)
    }
}

/// Runs the caller's verification of an apply on the write connection with writes turned
/// off, and the guard on: what it might write would not be captured.
pub(crate) fn read_only<E: From<Error>>(conn: &Connection, guard: &Guard, verify: impl FnOnce(&Connection) -> Result<(), E>) -> Result<(), E> {
    conn.pragma_update(None, "query_only", true).map_err(Error::from)?;
    let out = guard.around(|| verify(conn));
    conn.pragma_update(None, "query_only", false).map_err(Error::from)?;
    out
}

/// Applies a checked changeset; the first conflict of any kind aborts it.
pub(crate) fn apply_changeset(conn: &Connection, stream: &Stream, changeset: &[u8]) -> Result<()> {
    let conflict = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&conflict);
    let mut input: &[u8] = changeset;
    let applied = conn.apply_strm(&mut input, None::<fn(&str) -> bool>, move |kind, _| {
        *seen.lock().expect("the conflict record") = Some(format!("{kind:?}"));
        ConflictAction::SQLITE_CHANGESET_ABORT
    });
    match (applied, conflict.lock().expect("the conflict record").take()) {
        (Ok(()), _) => Ok(()),
        (Err(_), Some(kind)) => Err(Error::Conflict { stream: stream.clone(), kind }),
        (Err(e), None) => Err(e.into()),
    }
}
