//! The real tables, as SQLite reports them, against the registry (data.md 4.8 and 5.2 item 1).
//!
//! The session extension skips a table it cannot match and reports success, so a registry
//! alone would not notice a missing or changed table: what counts is what SQLite has.

use rusqlite::{Connection, OptionalExtension};

use crate::error::{Error, Result, SchemaFault};
use crate::registry::{ID, Table};

/// The real table in database `db` ("main", or an attached name) has exactly the
/// registered columns, in order, and the registered key, in order. Run at every write,
/// apply and build, for the tables they touch.
pub(crate) fn check_table(conn: &Connection, db: &str, t: &Table) -> Result<()> {
    let fault = |fault| Err(Error::Schema { table: t.name.to_string(), fault });
    let mut st = conn.prepare_cached("SELECT name, pk FROM pragma_table_xinfo(?1, ?2) ORDER BY cid")?;
    let real: Vec<(String, i64)> = st.query_map([t.name, db], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    if real.is_empty() {
        return fault(SchemaFault::Missing);
    }
    let names: Vec<String> = real.iter().map(|(n, _)| n.clone()).collect();
    if names != t.columns {
        return fault(SchemaFault::Columns { registered: strings(t.columns), real: names });
    }
    let mut key: Vec<(i64, String)> = real.into_iter().filter(|(_, pk)| *pk > 0).map(|(n, pk)| (pk, n)).collect();
    key.sort();
    let key: Vec<String> = key.into_iter().map(|(_, n)| n).collect();
    if key != t.key {
        return fault(SchemaFault::Key { registered: strings(t.key), real: key });
    }
    Ok(())
}

/// Everything data.md 4.8 asks of the database before it is opened, and after a migration:
/// the shape of every registered table; every key column NOT NULL; every unique index (the
/// primary key's among them) over columns, and either the id alone or containing the owner,
/// compared with BINARY; no foreign key from or to a synced table; no trigger on one.
pub(crate) fn check_database(conn: &Connection, tables: &[Table]) -> Result<()> {
    for t in tables {
        check_table(conn, "main", t)?;
        let fault = |fault| Err(Error::Schema { table: t.name.to_string(), fault });
        for k in t.key {
            let notnull: i64 = conn.query_row("SELECT \"notnull\" FROM pragma_table_xinfo(?1, 'main') WHERE name = ?2", [t.name, k], |r| r.get(0))?;
            if notnull == 0 {
                return fault(SchemaFault::NullableKey(k.to_string()));
            }
        }
        let mut st = conn.prepare("SELECT name FROM pragma_index_list(?1, 'main') WHERE \"unique\" = 1")?;
        let unique: Vec<String> = st.query_map([t.name], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        for index in unique {
            let mut st = conn.prepare("SELECT cid, name, coll FROM pragma_index_xinfo(?1, 'main') WHERE key = 1 ORDER BY seqno")?;
            let cols: Vec<(i64, Option<String>, Option<String>)> =
                st.query_map([&index], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
            if cols.iter().any(|(cid, _, _)| *cid < 0) {
                return fault(SchemaFault::ExpressionKey(index));
            }
            if cols.len() == 1 && cols[0].1.as_deref() == Some(ID) {
                continue;
            }
            match cols.iter().find(|(_, name, _)| name.as_deref() == Some(t.owner)) {
                None => return fault(SchemaFault::UnscopedUnique(index)),
                Some((_, _, coll)) if !coll.as_deref().is_some_and(|c| c.eq_ignore_ascii_case("BINARY")) => {
                    return fault(SchemaFault::OwnerCollation(index));
                }
                Some(_) => {}
            }
        }
        let foreign: i64 = conn.query_row(
            "SELECT (SELECT count(*) FROM pragma_foreign_key_list(?1, 'main'))
                  + (SELECT count(*) FROM main.sqlite_master m, pragma_foreign_key_list(m.name, 'main') f
                     WHERE m.type = 'table' AND lower(f.\"table\") = lower(?1))",
            [t.name],
            |r| r.get(0),
        )?;
        if foreign > 0 {
            return fault(SchemaFault::ForeignKey);
        }
        let trigger: Option<String> = conn
            .query_row("SELECT name FROM main.sqlite_master WHERE type = 'trigger' AND lower(tbl_name) = lower(?1)", [t.name], |r| r.get(0))
            .optional()?;
        if let Some(name) = trigger {
            return fault(SchemaFault::Trigger(name));
        }
    }
    Ok(())
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}
