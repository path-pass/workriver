//! The real tables, as SQLite reports them, against the registry: checked when the store
//! opens, before a migration and after each step. Each check is here for its own reason,
//! written beside it.

use rusqlite::{Connection, OptionalExtension};

use crate::error::{Error, Result, SchemaFault};
use crate::registry::Table;

/// Every registered table of `main`:
/// - has the registered name exactly, exactly the registered columns in order, and the
///   registered key in order. It is what refuses a directory made by another build (the
///   schema version cannot: version 1 is edited in place while nothing is kept in it);
/// - is not `WITHOUT ROWID`: SQLite's update hook, from which the store notes what a write
///   changed, is not called for such a table, so its changes would send no notice;
/// - has no conflict clause but ABORT: the update hook is not called for a row that a
///   `REPLACE` deletes, so that change would send no notice.
pub(crate) fn check_database(conn: &Connection, tables: &[Table]) -> Result<()> {
    for t in tables {
        let fault = |fault| Err(Error::Schema { table: t.name.to_string(), fault });
        let found: Option<(String, bool)> = conn
            .query_row("SELECT sql, wr FROM main.sqlite_master m JOIN pragma_table_list l ON l.schema = 'main' AND l.name = m.name WHERE m.type = 'table' AND m.name = ?1", [t.name], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let Some((sql, without_rowid)) = found else { return fault(SchemaFault::Missing) };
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
        if let Some(policy) = conflict_policy(&sql) {
            return fault(SchemaFault::ConflictPolicy(policy));
        }
    }
    Ok(())
}

/// The first `ON CONFLICT <policy>` of a CREATE TABLE statement whose policy is not ABORT
/// (SQLite's default), ignoring comments and quoted text.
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
