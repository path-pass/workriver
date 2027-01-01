//! The store's own table (data.md 6.1): `meta`, which holds the schema version. Every
//! statement on it is here.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};

use super::error::Result;

pub(crate) const OWN_TABLES: [&str; 1] = ["meta"];

pub(crate) const TABLES: &str = "CREATE TABLE IF NOT EXISTS meta(key TEXT NOT NULL PRIMARY KEY, value TEXT NOT NULL);";

pub(crate) const VERSION_KEY: &str = "schema_version";

/// A write transaction, rolled back when it is dropped without a commit: also when the
/// caller's code panics.
pub(crate) fn begin(conn: &Connection) -> Result<Transaction<'_>> {
    Ok(Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?)
}

pub(crate) fn meta(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional()?)
}

/// Whether the database has no table but, at most, this one: a first open that went no further.
pub(crate) fn nothing_else(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("SELECT NOT EXISTS (SELECT 1 FROM sqlite_master WHERE tbl_name <> 'meta')", [], |r| r.get(0))?)
}

pub(crate) fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute("INSERT INTO meta(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [key, value])?;
    Ok(())
}
