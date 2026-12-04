//! Where a commit's changed rows are (code.md 4.5, "Notices that say where"): the values of
//! the columns a table registers as its rows' place, of each changed row before and after,
//! taken from the transaction's changeset, a local write's and an apply's alike; completed by
//! the owner's lookup in the same transaction, after the change. The store reads no business
//! rule from them: the owner's adapter turns the values into its notice's places.

use std::collections::BTreeSet;

use rusqlite::Connection;
use rusqlite::hooks::Action;
use rusqlite::session::ChangesetItem;
use rusqlite::types::{Value, ValueRef};
use workriver_unit::{Place, Where};

use crate::check::present;
use crate::error::Result;
use crate::registry::Table;

/// Past this many distinct lists of values, a table's changed rows are "anywhere": a notice
/// says "everywhere" past as many places.
pub const MOST_ROWS: usize = workriver_unit::MOST_PLACES;

/// What a table registers of where its rows are.
#[derive(Clone, Copy, Debug)]
pub enum Places {
    /// Nothing: every change of the table is "anywhere". Where each owner starts.
    Anywhere,
    /// These columns' values, of each changed row before and after the change.
    Columns(&'static [&'static str]),
    /// These columns' values, each list then given to the owner's lookup, which reads its
    /// own tables in the transaction that changed the row, after the change.
    Lookup(&'static [&'static str], Lookup),
}

/// An owner's lookup: from the values of a changed row's place columns, the values its place
/// is made of; none when the row it reads is not there. Its own tables only, reads only.
pub type Lookup = fn(&Connection, &[Option<String>]) -> rusqlite::Result<Option<Vec<Option<String>>>>;

/// The same registration: the same columns, and a lookup by the same function.
impl PartialEq for Places {
    fn eq(&self, other: &Places) -> bool {
        match (self, other) {
            (Places::Anywhere, Places::Anywhere) => true,
            (Places::Columns(a), Places::Columns(b)) => a == b,
            (Places::Lookup(a, f), Places::Lookup(b, g)) => a == b && std::ptr::fn_addr_eq(*f, *g),
            _ => false,
        }
    }
}

impl Eq for Places {}

impl Places {
    pub(crate) fn columns(&self) -> &'static [&'static str] {
        match self {
            Places::Anywhere => &[],
            Places::Columns(c) | Places::Lookup(c, _) => c,
        }
    }
}

/// Where the changed rows of one table are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rows {
    /// Each distinct list of values, once: of the registered columns, in their order, or what
    /// the table's lookup made of them. A text column's value, or none for `NULL`.
    At(BTreeSet<Vec<Option<String>>>),
    /// Not known row by row: a whole content, a local table, a table that registers no
    /// place, past [`MOST_ROWS`], or a lookup that found nothing or failed.
    Anywhere,
}

impl Rows {
    /// The places these rows are in, `place` making one of each list of values: everywhere
    /// when they are "anywhere", or when `place` makes none of a list (a notice says more,
    /// never fewer).
    pub fn places(&self, place: impl Fn(&[Option<String>]) -> Option<Place>) -> Where {
        let Rows::At(set) = self else { return Where::Everywhere };
        let mut w = Where::default();
        for values in set {
            match place(values) {
                Some(p) => w.add(p),
                None => return Where::Everywhere,
            }
        }
        w
    }

    pub(crate) fn none() -> Rows {
        Rows::At(BTreeSet::new())
    }

    fn add(&mut self, values: Vec<Option<String>>) {
        if let Rows::At(set) = self {
            set.insert(values);
            if set.len() > MOST_ROWS {
                *self = Rows::Anywhere;
            }
        }
    }
}

/// One table a commit changed, as an `on_commit` listener receives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changed<'a> {
    pub table: &'a str,
    pub rows: &'a Rows,
}

/// Adds where the row of one change was and is to `rows`: an insert's new values, a delete's
/// old ones, an update's old and new. A column an update leaves out did not change: its value
/// is `row`'s, the row read by its key in the same transaction (before an apply changes it,
/// after a local write did: the same value either way). A value that is neither text nor
/// `NULL` makes the table "anywhere".
pub(crate) fn gather(t: &Table, item: &ChangesetItem, row: Option<&[Value]>, rows: &mut Rows) -> Result<()> {
    let columns = t.places.columns();
    if matches!(rows, Rows::Anywhere) || columns.is_empty() {
        *rows = Rows::Anywhere;
        return Ok(());
    }
    let op = item.op()?;
    let mut old = Vec::with_capacity(columns.len());
    let mut new = Vec::with_capacity(columns.len());
    for (i, c) in columns.iter().enumerate() {
        let at = t.column(c);
        let (before, after) = match op.code() {
            Action::SQLITE_INSERT => (None, Some(text(item.new_value(at)?))),
            Action::SQLITE_DELETE => (Some(text(item.old_value(at)?)), None),
            _ => {
                let before = if present(item.old_value(at))? { text(item.old_value(at)?) } else { row.map_or(Err(()), |r| text(ValueRef::from(&r[i]))) };
                let after = if present(item.new_value(at))? { text(item.new_value(at)?) } else { before.clone() };
                (Some(before), Some(after))
            }
        };
        if let Some(v) = before {
            old.push(v);
        }
        if let Some(v) = after {
            new.push(v);
        }
    }
    for values in [old, new] {
        if values.is_empty() {
            continue;
        }
        match values.into_iter().collect::<std::result::Result<Vec<_>, ()>>() {
            Ok(values) => rows.add(values),
            Err(()) => *rows = Rows::Anywhere,
        }
    }
    Ok(())
}

/// A text value, none for `NULL`; anything else cannot name a place.
fn text(v: ValueRef<'_>) -> std::result::Result<Option<String>, ()> {
    match v {
        ValueRef::Null => Ok(None),
        ValueRef::Text(t) => Ok(Some(String::from_utf8_lossy(t).into_owned())),
        _ => Err(()),
    }
}

/// Runs each table's lookup over its gathered values, in the transaction, after the change:
/// a lookup that finds nothing or fails makes its table "anywhere" (a notice says more; the
/// commit is not refused for it).
pub(crate) fn resolve(conn: &Connection, tables: &[Table], changed: &[&'static str], rows: &mut [Rows]) {
    for (name, rows) in changed.iter().zip(rows.iter_mut()) {
        let Some(Places::Lookup(_, lookup)) = tables.iter().find(|t| t.name == *name).map(|t| t.places) else { continue };
        let Rows::At(set) = rows else { continue };
        let mut done = Rows::none();
        for values in set.iter() {
            match lookup(conn, values) {
                Ok(Some(found)) => done.add(found),
                Ok(None) | Err(_) => {
                    done = Rows::Anywhere;
                    break;
                }
            }
        }
        *rows = done;
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use rusqlite::Connection;
    use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
    use rusqlite::session::{ChangesetIter, Session};

    use super::*;
    use crate::registry::Streams;

    const NOTE: Table = Table {
        name: "note",
        columns: &["id", "owner", "intent_id", "text"],
        key: &["id"],
        streams: Streams::Either,
        places: Places::Columns(&["intent_id"]),
    };

    /// What `sql` changes on a table with `before` in it, as `gather` reports it.
    fn gathered(before: &str, sql: &str) -> Rows {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, intent_id TEXT, text TEXT)").unwrap();
        conn.execute_batch(before).unwrap();
        let mut s = Session::new(&conn).unwrap();
        s.attach(Some("note")).unwrap();
        conn.execute_batch(sql).unwrap();
        let mut cs = Vec::new();
        s.changeset_strm(&mut cs).unwrap();
        drop(s);
        let mut input: &[u8] = &cs;
        let input: &mut dyn Read = &mut input;
        let mut items = ChangesetIter::start_strm(&input).unwrap();
        let mut rows = Rows::none();
        while let Some(item) = items.next().unwrap() {
            let id: String = match item.op().unwrap().code() {
                Action::SQLITE_INSERT => item.new_value(0).unwrap().as_str().unwrap().into(),
                _ => item.old_value(0).unwrap().as_str().unwrap().into(),
            };
            let row: Option<Vec<Value>> = conn.query_row("SELECT intent_id FROM note WHERE id = ?1", [id], |r| Ok(vec![r.get::<_, Value>(0)?])).ok();
            gather(&NOTE, item, row.as_deref(), &mut rows).unwrap();
        }
        rows
    }

    fn at(values: &[Option<&str>]) -> Rows {
        Rows::At(values.iter().map(|v| vec![v.map(str::to_string)]).collect())
    }

    /// Synced rows are never deleted through a stream (data.md 1; the check refuses a
    /// delete), so a removal reaches a notice only as a whole content ("anywhere"); what the
    /// store gathers of a removed row is still the place it was in.
    #[test]
    fn a_removed_row_names_where_it_was() {
        assert_eq!(gathered("INSERT INTO note VALUES ('a', 'o', 'i1', 'x')", "DELETE FROM note WHERE id = 'a'"), at(&[Some("i1")]));
    }

    #[test]
    fn an_update_that_leaves_the_place_out_names_the_rows_place() {
        assert_eq!(gathered("INSERT INTO note VALUES ('a', 'o', 'i1', 'x')", "UPDATE note SET text = 'y'"), at(&[Some("i1")]));
        assert_eq!(gathered("", "INSERT INTO note VALUES ('a', 'o', NULL, 'x')"), at(&[None]));
    }

    #[test]
    fn a_value_that_is_no_text_is_anywhere() {
        assert_eq!(gathered("", "INSERT INTO note VALUES ('a', 'o', x'07', 'x')"), Rows::Anywhere);
    }
}
