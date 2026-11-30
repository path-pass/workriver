//! The real tables, as SQLite reports them, against the registry (data.md 4.8 and 5.2 item 1).
//!
//! The session extension skips a table it cannot match, and the columns it does not carry,
//! and reports success; so what counts is what SQLite has, and anything the extension would
//! skip or tolerate is refused here.

use rusqlite::{Connection, OptionalExtension};

use crate::error::{Error, Result, SchemaFault};
use crate::registry::{ID, OWNER, Table};

/// One column as `table_xinfo` reports it.
struct Column {
    name: String,
    key_place: i64,
    not_null: bool,
    hidden: bool,
}

/// The real table in database `db` ("main", or an attached name) has the registered name
/// exactly, exactly the registered columns, in order and none generated or hidden, and the
/// registered key, in order. Run at every write, apply and build, for the tables they touch.
pub(crate) fn check_table(conn: &Connection, db: &str, t: &Table) -> Result<()> {
    columns(conn, db, t).map(|_| ())
}

fn columns(conn: &Connection, db: &str, t: &Table) -> Result<Vec<Column>> {
    let fault = |fault| Err(Error::Schema { table: t.name.to_string(), fault });
    let exact: Option<i64> =
        conn.prepare_cached(&format!("SELECT 1 FROM {db}.sqlite_master WHERE type = 'table' AND name = ?1"))?.query_row([t.name], |r| r.get(0)).optional()?;
    if exact.is_none() {
        return fault(SchemaFault::Missing);
    }
    let mut st = conn.prepare_cached("SELECT name, pk, \"notnull\", hidden FROM pragma_table_xinfo(?1, ?2) ORDER BY cid")?;
    let real: Vec<Column> = st
        .query_map([t.name, db], |r| Ok(Column { name: r.get(0)?, key_place: r.get(1)?, not_null: r.get(2)?, hidden: r.get::<_, i64>(3)? != 0 }))?
        .collect::<rusqlite::Result<_>>()?;
    if let Some(c) = real.iter().find(|c| c.hidden) {
        return fault(SchemaFault::Hidden(c.name.clone()));
    }
    if !real.iter().map(|c| c.name.as_str()).eq(t.columns.iter().copied()) {
        return fault(SchemaFault::Columns { registered: strings(t.columns), real: real.iter().map(|c| c.name.clone()).collect() });
    }
    let mut key: Vec<(i64, &str)> = real.iter().filter(|c| c.key_place > 0).map(|c| (c.key_place, c.name.as_str())).collect();
    key.sort();
    if !key.iter().map(|(_, n)| *n).eq(t.key.iter().copied()) {
        return fault(SchemaFault::Key { registered: strings(t.key), real: key.iter().map(|(_, n)| n.to_string()).collect() });
    }
    Ok(real)
}

/// Everything data.md 4.8 asks of the database before it is opened, and after a migration:
/// the shape of every registered table; every key column and the owner NOT NULL; no
/// conflict clause but ABORT; every unique index (the primary key's among them) over
/// columns, and either the id alone or containing the owner, compared with BINARY; no
/// foreign key from or to a synced table; no trigger on one.
pub(crate) fn check_database(conn: &Connection, tables: &[Table]) -> Result<()> {
    for t in tables {
        let real = columns(conn, "main", t)?;
        let fault = |fault| Err(Error::Schema { table: t.name.to_string(), fault });
        if let Some(c) = real.iter().find(|c| (t.key.contains(&c.name.as_str()) || c.name == OWNER) && !c.not_null) {
            return fault(SchemaFault::Nullable(c.name.clone()));
        }
        let sql: String = conn.query_row("SELECT sql FROM main.sqlite_master WHERE type = 'table' AND name = ?1", [t.name], |r| r.get(0))?;
        if let Some(policy) = conflict_policy(&sql) {
            return fault(SchemaFault::ConflictPolicy(policy));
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
            let scope = if cols.len() == 1 && cols[0].1.as_deref() == Some(ID) { ID } else { OWNER };
            match cols.iter().find(|(_, name, _)| name.as_deref() == Some(scope)) {
                None => return fault(SchemaFault::UnscopedUnique(index)),
                Some((_, _, coll)) if !coll.as_deref().is_some_and(|c| c.eq_ignore_ascii_case("BINARY")) => return fault(SchemaFault::Collation(index)),
                Some(_) => {}
            }
        }
        // An INTEGER PRIMARY KEY can alias the rowid and have no index of its own.
        if t.key != [ID] && !t.key.contains(&OWNER) {
            return fault(SchemaFault::UnscopedUnique(format!("PRIMARY KEY ({})", t.key.join(", "))));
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
        if let Some(name) = trigger_on(conn, t.name)? {
            return fault(SchemaFault::Trigger(name));
        }
    }
    Ok(())
}

/// A trigger bound to the table `name` of `main`, in `main` or in `temp`.
pub(crate) fn trigger_on(conn: &Connection, name: &str) -> rusqlite::Result<Option<String>> {
    let candidate: Option<(bool, String)> = conn
        .query_row(
            "SELECT 0, name FROM main.sqlite_master WHERE type = 'trigger' AND tbl_name = ?1 COLLATE NOCASE
             UNION ALL SELECT 1, name FROM temp.sqlite_master WHERE type = 'trigger' AND tbl_name = ?1 COLLATE NOCASE",
            [name],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match candidate {
        None => return Ok(None),
        Some((false, name)) => return Ok(Some(name)),
        Some((true, _)) => {}
    }
    // temp.sqlite_master omits the target database. When compiling a DROP, bundled SQLite
    // emits a DropTrigger instruction for each trigger bound to that exact table. EXPLAIN
    // lists those instructions without running them, even for triggers with invalid bodies.
    let mut plan = conn.prepare(&format!("EXPLAIN DROP TABLE main.\"{name}\""))?;
    let mut steps = plan.query([])?;
    while let Some(step) = steps.next()? {
        if step.get_ref("opcode")?.as_str()? == "DropTrigger" {
            return step.get("p4").map(Some);
        }
    }
    Ok(None)
}

/// The first `ON CONFLICT <policy>` of a CREATE TABLE statement whose policy is not ABORT
/// (SQLite's default), ignoring comments and quoted text. With IGNORE or REPLACE (on a key,
/// a unique or a NOT NULL constraint) SQLite would skip or replace a row without the
/// conflict the apply must see.
fn conflict_policy(sql: &str) -> Option<String> {
    let mut plain = String::with_capacity(sql.len());
    let mut rest = sql;
    while let Some(c) = rest.chars().next() {
        if matches!(c, '\'' | '"' | '`' | '[') {
            let end = if c == '[' { ']' } else { c };
            rest = &rest[1..];
            loop {
                rest = rest.split_once(end).map_or("", |(_, tail)| tail);
                // Only the quote forms (not brackets) double the closing character to escape it.
                if c == '[' || !rest.starts_with(end) {
                    break;
                }
                rest = &rest[1..];
            }
            plain.push_str(" ? ");
        } else if let Some(after) = rest.strip_prefix("--") {
            rest = after.split_once('\n').map_or("", |(_, r)| r);
            plain.push(' ');
        } else if let Some(after) = rest.strip_prefix("/*") {
            rest = after.split_once("*/").map_or("", |(_, r)| r);
            plain.push(' ');
        } else {
            plain.push(if c == '(' || c == ')' || c == ',' { ' ' } else { c });
            rest = &rest[c.len_utf8()..];
        }
    }
    let words: Vec<String> = plain.split_whitespace().map(str::to_ascii_uppercase).collect();
    words.windows(3).find(|w| w[0] == "ON" && w[1] == "CONFLICT" && w[2] != "ABORT").map(|w| w[2].clone())
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::conflict_policy;

    #[test]
    fn quoted_comment_delimiters_preserve_the_following_tokens() {
        // These are token fragments. MARKER lets us see where the scan resumes.
        for quoted in ["'/*'", "'--'", "\"x\"\"/*\"", "`x``--`", "[/*]"] {
            let fragment = format!("{quoted} ON CONFLICT MARKER");
            assert_eq!(conflict_policy(&fragment).as_deref(), Some("MARKER"), "{fragment}");
        }
    }
}
