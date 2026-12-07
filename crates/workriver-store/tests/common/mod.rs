//! Test-only tables and helpers: one store in a temporary directory, opened as the backend.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use tempfile::TempDir;
use workriver_store::rusqlite::{self, Connection};
use workriver_store::{Error, Schema, Sqlite, Table, Version, fault};
use workriver_unit::{Backend, Fault, MachineId, Side};

/// A machine id, for a side that is a machine's: only a label to the store.
pub const A: &str = "0193a000-0000-7000-8000-00000000000a";

pub fn machine(id: &str) -> Side {
    Side::Machine(MachineId::parse(id).unwrap())
}

/// A note: keyed by its id.
pub const NOTE: Table = Table { name: "note", columns: &["id", "owner", "text"], key: &["id"] };
/// A counter: keyed by its name and its owner.
pub const COUNTER: Table = Table { name: "counter", columns: &["name", "owner", "next"], key: &["name", "owner"] };

pub const NOTE_DDL: &str = "CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT);";
pub const COUNTER_DDL: &str = "CREATE TABLE counter(name TEXT NOT NULL, owner TEXT NOT NULL, next INTEGER NOT NULL, PRIMARY KEY (name, owner));";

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

    /// Runs `sql` in one unit of the project's side.
    pub fn sql(&self, sql: &str) -> Result<(), Fault> {
        self.b.write(&Side::Project, |u| u.conn().execute_batch(sql).map_err(fault))
    }

    /// Every note as (id, owner, text), read beside the store.
    pub fn notes(&self) -> Vec<(String, String, Option<String>)> {
        notes(&self.b)
    }
}

pub fn notes(b: &Sqlite) -> Vec<(String, String, Option<String>)> {
    let r = b.read_handle().reader().unwrap();
    let mut st = r.prepare("SELECT id, owner, text FROM note ORDER BY id").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
}

/// The one integer `sql` gives, read beside the store.
pub fn number(b: &Sqlite, sql: &str) -> i64 {
    b.read_handle().reader().unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
}
