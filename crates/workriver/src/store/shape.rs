//! The real tables, as SQLite reports them, against the registry: checked when the store
//! opens, before a migration and after each step. Each check is here for its own reason,
//! written beside it.

use rusqlite::{Connection, OptionalExtension};

use super::error::{Error, Result, SchemaFault};
use super::registry::Table;

/// Every registered table of `main`:
/// - has the registered name exactly, exactly the registered columns in order, and the
///   registered key in order. It is what refuses a directory made by another build (the
///   schema version cannot: a version's step may be edited until it is in the branch `main`);
/// - is not `WITHOUT ROWID`: SQLite's update hook, from which the store notes what a write
///   changed, is not called for such a table, so its changes would send no notice.
pub(crate) fn check_database(conn: &Connection, tables: &[Table]) -> Result<()> {
    for t in tables {
        let fault = |fault| Err(Error::Schema { table: t.name.to_string(), fault });
        let found: Option<bool> = conn
            .query_row("SELECT wr FROM main.sqlite_master m JOIN pragma_table_list l ON l.schema = 'main' AND l.name = m.name WHERE m.type = 'table' AND m.name = ?1", [t.name], |r| r.get(0))
            .optional()?;
        let Some(without_rowid) = found else { return fault(SchemaFault::Missing) };
        let mut st = conn.prepare_cached("SELECT name, pk FROM pragma_table_xinfo(?1, 'main') ORDER BY cid")?;
        let real: Vec<(String, i64)> = st.query_map([t.name], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        if !real.iter().map(|(n, _)| n.as_str()).eq(t.columns.iter().copied()) {
            return fault(SchemaFault::Columns { registered: strings(t.columns), real: real.iter().map(|(n, _)| n.clone()).collect() });
        }
        let mut key: Vec<(i64, &str)> = real.iter().filter(|(_, place)| *place > 0).map(|(n, place)| (*place, n.as_str())).collect();
        key.sort();
        if !key.iter().map(|(_, n)| *n).eq(t.key.iter().copied()) {
            return fault(SchemaFault::Key { registered: strings(t.key), real: key.iter().map(|(_, n)| n.to_string()).collect() });
        }
        if without_rowid {
            return fault(SchemaFault::WithoutRowid);
        }
    }
    Ok(())
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}
