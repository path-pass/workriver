//! Schema changes (data.md 5.5): each version's step, run locally and without capture, in one
//! transaction with the version's change and the check of the real schema.

use rusqlite::{Connection, params};

use crate::error::Result;
use crate::local;
use crate::registry::Schema;
use crate::shape::check_database;
use crate::stream::Stream;

pub(crate) const VERSION_KEY: &str = "schema_version";

/// Brings the database from version `from` to the newest. After each step: every packet is
/// deleted; this machine's own stream stays based on itself; every other copy keeps its
/// lower base, so no increment is applied to it and it is not forwarded until a whole
/// content from its writer replaced it.
pub(crate) fn migrate(conn: &Connection, schema: &Schema, from: i64, me: &Stream) -> Result<()> {
    for n in from + 1..=schema.latest() {
        let version = schema.version(n);
        local::immediate::<_, crate::error::Error>(conn, || {
            (version.step)(conn)?;
            local::set_meta(conn, VERSION_KEY, &n.to_string())?;
            check_database(conn, &version.tables)?;
            conn.execute("DELETE FROM packet", [])?;
            conn.execute("UPDATE stream_progress SET base_schema = ?1 WHERE stream = ?2", params![n, me.name()])?;
            Ok(())
        })?;
    }
    Ok(())
}
