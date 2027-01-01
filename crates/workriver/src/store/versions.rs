//! The versions of the data service's two databases, read and not changed (`check-data`).

use std::path::Path;

use super::{Error, Result, Schema, database, local, output, projects, read};

/// What a start of this program would find in the place of one of the two databases.
pub struct Found {
    pub file: &'static str,
    /// The version it is at, 0 for none yet; an error where the start would fail.
    pub at: Result<i64>,
    /// The newest version this program knows.
    pub newest: i64,
}

/// Both of them in `data`, and the version of workriver that last ran there, if it is known.
pub fn versions(data: &Path) -> Result<([Found; 2], Option<String>)> {
    Ok(versions_by(data, &super::schema(), &output::schema()?))
}

pub(crate) fn versions_by(data: &Path, main: &Schema, output: &Schema) -> ([Found; 2], Option<String>) {
    let found = [("workriver.sqlite", main), ("output.sqlite", output)].map(|(file, schema)| Found { file, at: version(&data.join(file), schema), newest: schema.latest() });
    // It only helps the reader: a database that cannot say it is refused above, if at all.
    let by = read::read_only(&data.join("workriver.sqlite")).and_then(|conn| projects::last_version(&conn)).unwrap_or_default();
    (found, by)
}

fn version(path: &Path, schema: &Schema) -> Result<i64> {
    if !path.try_exists()? {
        return Ok(0);
    }
    let conn = read::read_only(path)?;
    if local::nothing_else(&conn)? {
        return Ok(0);
    }
    match database::stored(&conn, schema)? {
        0 => Err(Error::BadMeta(local::VERSION_KEY)),
        version => Ok(version),
    }
}

/// Any statement on any file: what another program, or nobody's, would have left there.
#[cfg(test)]
pub(crate) fn execute(path: &Path, sql: &str) {
    rusqlite::Connection::open(path).unwrap().execute_batch(sql).unwrap()
}
