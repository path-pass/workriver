//! The check of data.md 5.2: one function for a local write (on its captured changeset,
//! before the commit), an increment and a whole content (on the received changeset, before
//! any row is changed).

use std::io::Read;

use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
use rusqlite::hooks::Action;
use rusqlite::session::{ChangesetItem, ChangesetIter};
use rusqlite::types::{ToSqlOutput, Value, ValueRef};
use rusqlite::{Connection, OptionalExtension};

use crate::error::{ChangeFault, Error, Result};
use crate::registry::Table;
use crate::shape::check_table;
use crate::stream::Stream;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A local write or an increment: inserts and updates of the stream's own rows.
    Rows,
    /// A whole content: inserts only.
    Whole,
}

/// Every change of `changeset`: its table is synced and is, in the database, as registered;
/// its column count and key places are the registered ones; an insert's row is the stream's;
/// an update addresses a row of the stream (read from the table by the key) and changes
/// neither the owner nor the key; nothing is deleted.
pub(crate) fn check_changeset(conn: &Connection, tables: &[Table], stream: &Stream, changeset: &[u8], mode: Mode) -> Result<()> {
    let mut input: &[u8] = changeset;
    let input: &mut dyn Read = &mut input;
    let mut changes = ChangesetIter::start_strm(&input)?;
    let mut checked: Vec<&str> = Vec::new();
    while let Some(item) = changes.next()? {
        let op = item.op()?;
        let refuse = |fault| Err(Error::Change { table: op.table_name().to_string(), fault });
        let Some(t) = tables.iter().find(|t| t.name == op.table_name()) else {
            return refuse(ChangeFault::NotSynced);
        };
        if !checked.contains(&t.name) {
            check_table(conn, "main", t)?;
            checked.push(t.name);
        }
        // The header holds each key column's place in the key, not a flag: compared exactly.
        if op.number_of_columns() as usize != t.columns.len() || item.pk()? != t.key_places().as_slice() {
            return refuse(ChangeFault::Shape);
        }
        let owner = t.column(t.owner);
        match op.code() {
            Action::SQLITE_INSERT => {
                if !is(item.new_value(owner)?, stream.owner()) {
                    return refuse(ChangeFault::NotOwned);
                }
            }
            Action::SQLITE_UPDATE if mode == Mode::Whole => return refuse(ChangeFault::NotInsert),
            Action::SQLITE_UPDATE => {
                // An update carries a new value only for a column it changes.
                if present(item, owner)? {
                    return refuse(ChangeFault::OwnerChanged);
                }
                for k in t.key {
                    if present(item, t.column(k))? {
                        return refuse(ChangeFault::KeyChanged);
                    }
                }
                match row_owner(conn, t, item)? {
                    None => return Err(Error::Conflict { stream: stream.clone(), kind: format!("an update of {} addresses no row here", t.name) }),
                    Some(o) if !is(ValueRef::from(&o), stream.owner()) => return refuse(ChangeFault::NotOwned),
                    Some(_) => {}
                }
            }
            _ => return refuse(ChangeFault::Delete),
        }
    }
    Ok(())
}

/// The owner of the row an update addresses, read from the table by the update's key.
fn row_owner(conn: &Connection, t: &Table, item: &ChangesetItem) -> Result<Option<Value>> {
    let mut key = Vec::with_capacity(t.key.len());
    for k in t.key {
        key.push(ToSqlOutput::Borrowed(item.old_value(t.column(k))?));
    }
    let filter: Vec<String> = t.key.iter().enumerate().map(|(i, k)| format!("\"{k}\" = ?{}", i + 1)).collect();
    let sql = format!("SELECT \"{}\" FROM main.\"{}\" WHERE {}", t.owner, t.name, filter.join(" AND "));
    Ok(conn.prepare_cached(&sql)?.query_row(rusqlite::params_from_iter(key), |r| r.get(0)).optional()?)
}

fn present(item: &ChangesetItem, col: usize) -> Result<bool> {
    match item.new_value(col) {
        Ok(_) => Ok(true),
        Err(rusqlite::Error::InvalidColumnIndex(_)) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn is(v: ValueRef, owner: &str) -> bool {
    matches!(v, ValueRef::Text(t) if t == owner.as_bytes())
}
