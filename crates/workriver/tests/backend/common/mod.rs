//! Test-only tables and helpers: one store in a temporary directory, opened as the backend.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use tempfile::TempDir;
use workriver::store::rusqlite::{self, Connection};
use workriver::store::{Error, Schema, Sqlite, Table, Version, fault};
use workriver_unit::{Backend, Fault};

/// A note: keyed by its id.
pub const NOTE: Table = Table { name: "note", columns: &["id", "text"], key: &["id"] };
/// A counter: keyed by its name.
pub const COUNTER: Table = Table { name: "counter", columns: &["name", "next"], key: &["name"] };

pub const NOTE_DDL: &str = "CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, text TEXT);";
pub const COUNTER_DDL: &str = "CREATE TABLE counter(name TEXT NOT NULL PRIMARY KEY, next INTEGER NOT NULL);";

pub fn create_v1(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(&format!("{NOTE_DDL} {COUNTER_DDL}"))
}

pub fn schema() -> Schema {
    Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create_v1 }]).unwrap()
}

pub fn db(dir: &Path) -> PathBuf {
    dir.join("main.sqlite")
}

/// A store in a directory of its own.
pub struct Db {
    pub dir: TempDir,
    pub b: Sqlite,
}

impl Db {
    pub fn new() -> Db {
        Db::with(&schema())
    }

    pub fn with(schema: &Schema) -> Db {
        let dir = TempDir::new().unwrap();
        let b = Sqlite::open(&db(dir.path()), schema).unwrap();
        Db { dir, b }
    }

    pub fn path(&self) -> PathBuf {
        db(self.dir.path())
    }

    /// Closes the store, lets `damage` change the file behind its back, and opens it again.
    pub fn reopen(self, damage: &str, schema: &Schema) -> (TempDir, Result<Sqlite, Error>) {
        let Db { dir, b } = self;
        drop(b);
        Connection::open(db(dir.path())).unwrap().execute_batch(damage).unwrap();
        let r = Sqlite::open(&db(dir.path()), schema);
        (dir, r)
    }

    /// Runs `sql` in one unit.
    pub fn sql(&self, sql: &str) -> Result<(), Fault> {
        self.b.write(|u| u.conn().execute_batch(sql).map_err(fault))
    }

    /// Every note as (id, text), read beside the store.
    pub fn notes(&self) -> Vec<(String, Option<String>)> {
        notes(&self.b)
    }
}

pub fn notes(b: &Sqlite) -> Vec<(String, Option<String>)> {
    let r = b.read_handle().reader().unwrap();
    let mut st = r.prepare("SELECT id, text FROM note ORDER BY id").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

/// The one integer `sql` gives, read beside the store.
pub fn number(b: &Sqlite, sql: &str) -> i64 {
    b.read_handle().reader().unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
}
