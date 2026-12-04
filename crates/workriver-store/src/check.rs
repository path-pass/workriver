//! The check of data.md 5.2: one function for a local write (on its captured changeset,
//! before the commit), an increment and a whole content (on the received changeset, before
//! any row is changed).

use std::io::Read;

use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
use rusqlite::hooks::Action;
use rusqlite::session::{ChangesetItem, ChangesetIter};
use rusqlite::types::{ToSqlOutput, Value, ValueRef};
use rusqlite::{Connection, OptionalExtension};

use crate::error::{ChangeFault, ConflictKind, EnvelopeFault, Error, Result, label};
use crate::places::{Gathered, Text, gather, text};
use crate::registry::{OWNER, Streams, Table};
use crate::shape::check_table;
use crate::stream::Stream;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A local write's capture.
    Local,
    /// A received increment: at least one change.
    Increment,
    /// A whole content: inserts only; the caller checked every real table before.
    Whole,
}

pub(crate) struct Checked {
    pub(crate) tables: Vec<&'static str>,
    pub(crate) count: u64,
    /// What each table's changes tell of where its rows are, one for each of `tables`:
    /// gathered from the changeset (a whole content's are "anywhere"); `places::resolve`
    /// completes them after the change.
    pub(crate) rows: Vec<Gathered>,
}

/// Every change of `changeset`: a full changeset, not a patchset; its table is synced, may
/// be in this kind of stream, and is, in the database, as registered; its column count and
/// key places are the registered ones; an insert has a value for every column and its row
/// is the stream's; an update carries the old value of each column it changes, addresses a
/// row of the stream (read from the table by the key), and changes neither the owner nor the
/// key; nothing is deleted. Returns the change count, the tables touched, in order, and where
/// their changed rows are.
pub(crate) fn check_changeset(conn: &Connection, tables: &[Table], stream: &Stream, changeset: &[u8], mode: Mode) -> Result<Checked> {
    if changeset.first().is_some_and(|b| *b != b'T') {
        return Err(Error::Envelope(EnvelopeFault::Patchset));
    }
    let mut input: &[u8] = changeset;
    let input: &mut dyn Read = &mut input;
    let mut changes = ChangesetIter::start_strm(&input)?;
    let mut touched: Vec<(&Table, Vec<u8>, Gathered)> = Vec::new();
    let arrived = mode == Mode::Increment;
    let mut count = 0;
    while let Some(item) = changes.next()? {
        count += 1;
        let op = item.op()?;
        let Some(t) = tables.iter().find(|t| t.name == op.table_name()) else {
            return Err(Error::Change { table: label(op.table_name()), fault: ChangeFault::NotSynced });
        };
        let refuse = |fault| Err(Error::Change { table: t.name.to_string(), fault });
        if !touched.iter().any(|(seen, ..)| seen.name == t.name) {
            let allowed = match t.streams {
                Streams::Project => stream.is_project(),
                Streams::Machine => !stream.is_project(),
                Streams::Either => true,
            };
            if !allowed {
                return refuse(ChangeFault::WrongStream);
            }
            if mode != Mode::Whole {
                check_table(conn, "main", t)?;
            }
            touched.push((t, t.key_places(), Gathered::new(mode == Mode::Whole)));
        }
        let (_, places, rows) = touched.iter_mut().find(|(seen, ..)| seen.name == t.name).expect("just added");
        // The header holds each key column's place in the key, not a flag: compared exactly.
        if op.number_of_columns() as usize != t.columns.len() || item.pk()? != places.as_slice() {
            return refuse(ChangeFault::Shape);
        }
        let owner = t.column(OWNER);
        match op.code() {
            Action::SQLITE_INSERT => {
                for i in 0..t.columns.len() {
                    if !present(item.new_value(i))? {
                        return refuse(ChangeFault::MissingValue);
                    }
                }
                if !is(item.new_value(owner)?, stream.owner()) {
                    return refuse(ChangeFault::NotOwned);
                }
                gather(t, item, None, arrived, rows)?;
            }
            Action::SQLITE_UPDATE if mode == Mode::Whole => return refuse(ChangeFault::NotInsert),
            Action::SQLITE_UPDATE => {
                if present(item.new_value(owner))? {
                    return refuse(ChangeFault::OwnerChanged);
                }
                for k in t.key {
                    if present(item.new_value(t.column(k)))? {
                        return refuse(ChangeFault::KeyChanged);
                    }
                    if !present(item.old_value(t.column(k)))? {
                        return refuse(ChangeFault::MissingValue);
                    }
                }
                // A full changeset carries the old value of every column it changes; a
                // patchset does not, and a stale update would then overwrite.
                let columns = (0..t.columns.len()).map(|i| Ok((present(item.old_value(i))?, present(item.new_value(i))?)));
                if !complete_update(columns)? {
                    return refuse(ChangeFault::MissingValue);
                }
                match row(conn, t, item)? {
                    None => return Err(Error::Conflict { stream: stream.clone(), table: t.name.to_string(), kind: ConflictKind::NotFound }),
                    Some((owner, _)) if !is(ValueRef::from(&owner), stream.owner()) => return refuse(ChangeFault::NotOwned),
                    Some((_, places)) => gather(t, item, Some(&places), arrived, rows)?,
                }
            }
            _ => return refuse(ChangeFault::Delete),
        }
    }
    if mode == Mode::Increment && touched.is_empty() {
        return Err(Error::Envelope(EnvelopeFault::NoChange));
    }
    let (tables, rows) = touched.into_iter().map(|(t, _, rows)| (t.name, rows)).unzip();
    Ok(Checked { tables, count, rows })
}

/// The owner of the row an update addresses, and its place columns' values, read from the
/// table by the update's key. The owner is the check's: an error reading it fails the change.
/// The places are only for the report: one that cannot be decoded is `Err` and makes the
/// table "anywhere" (`gather`), never an error here.
fn row(conn: &Connection, t: &Table, item: &ChangesetItem) -> Result<Option<(Value, Vec<Text>)>> {
    let mut key: Vec<ToSqlOutput> = Vec::with_capacity(t.key.len());
    for k in t.key {
        key.push(ToSqlOutput::Borrowed(item.old_value(t.column(k))?));
    }
    let filter: Vec<String> = t.key.iter().enumerate().map(|(i, k)| format!("\"{k}\" = ?{}", i + 1)).collect();
    let read: Vec<String> = std::iter::once(OWNER).chain(t.places.columns().iter().copied()).map(|c| format!("\"{c}\"")).collect();
    let sql = format!("SELECT {} FROM main.\"{}\" WHERE {}", read.join(", "), t.name, filter.join(" AND "));
    let n = read.len();
    let found = |r: &rusqlite::Row| Ok((r.get(0)?, (1..n).map(|i| r.get_ref(i).map(text)).collect::<rusqlite::Result<_>>()?));
    Ok(conn.prepare_cached(&sql)?.query_row(rusqlite::params_from_iter(key), found).optional()?)
}

/// Whether a value is in the change: SQLite reports an undefined one as absent.
pub(crate) fn present(v: rusqlite::Result<ValueRef>) -> Result<bool> {
    match v {
        Ok(_) => Ok(true),
        Err(rusqlite::Error::InvalidColumnIndex(_)) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn is(v: ValueRef, owner: &str) -> bool {
    matches!(v, ValueRef::Text(t) if t == owner.as_bytes())
}

/// Checks the presence of old and new values across an update's columns.
fn complete_update(columns: impl Iterator<Item = Result<(bool, bool)>>) -> Result<bool> {
    let mut changed = false;
    for column in columns {
        let (old, new) = column?;
        changed |= new;
        if new && !old {
            return Ok(false);
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::complete_update;

    #[test]
    fn an_update_requires_at_least_one_new_value() {
        let check = |columns: &[(bool, bool)]| complete_update(columns.iter().copied().map(Ok)).unwrap();
        assert!(check(&[(true, false), (true, true)]));
        assert!(!check(&[(true, false), (false, false)]));
    }
}
