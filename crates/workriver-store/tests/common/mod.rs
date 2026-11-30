//! Test-only tables and helpers. Two or three data directories stand for machines; packets
//! and whole contents are carried between them by hand.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};
use tempfile::TempDir;
use workriver_store::{Applied, Error, Replace, Schema, Store, Stream, Table, Version};

pub const A: &str = "0193a000-0000-7000-8000-00000000000a";
pub const B: &str = "0193a000-0000-7000-8000-00000000000b";
pub const H: &str = "0193a000-0000-7000-8000-00000000000c";

pub fn m(id: &str) -> Stream {
    Stream::machine(id).unwrap()
}

pub const P: Stream = Stream::Project;

/// A note: keyed by the writer-made id.
pub const NOTE: Table = Table { name: "note", columns: &["id", "owner", "text"], key: &["id"], owner: "owner" };
/// A counter: keyed by its name and its owner (data.md 6.1), the key place of `owner` 2.
pub const COUNTER: Table = Table { name: "counter", columns: &["name", "owner", "next"], key: &["name", "owner"], owner: "owner" };

pub fn create_v1(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT);
         CREATE TABLE counter(name TEXT NOT NULL, owner TEXT NOT NULL, next INTEGER NOT NULL, PRIMARY KEY (name, owner));",
    )
}

pub fn schema() -> Schema {
    Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create_v1 }]).unwrap()
}

pub struct Machine {
    pub dir: TempDir,
    pub store: Store,
}

impl Machine {
    pub fn new(id: &str) -> Machine {
        Machine::with(id, &schema())
    }

    pub fn with(id: &str, schema: &Schema) -> Machine {
        let dir = TempDir::new().unwrap();
        let store = Store::open(&db(dir.path()), id, schema).unwrap();
        Machine { dir, store }
    }

    pub fn path(&self) -> PathBuf {
        db(self.dir.path())
    }

    /// A second connection that writes behind the store's back: damage, as a test makes it.
    pub fn raw(&self) -> Connection {
        Connection::open(self.path()).unwrap()
    }

    pub fn note(&self, stream: &Stream, id: &str, text: &str) -> Result<(), Error> {
        self.store.write(stream, |tx| {
            tx.conn().execute("INSERT INTO note(id, owner, text) VALUES (?1, ?2, ?3)", params![id, tx.owner(), text])?;
            Ok(())
        })
    }

    pub fn sql(&self, stream: &Stream, sql: &str) -> Result<(), Error> {
        self.store.write(stream, |tx| {
            tx.conn().execute_batch(sql)?;
            Ok(())
        })
    }

    /// Every note as (id, owner, text), read through a read connection.
    pub fn notes(&self) -> Vec<(String, String, Option<String>)> {
        let r = self.store.reader().unwrap();
        let mut st = r.prepare("SELECT id, owner, text FROM note ORDER BY id").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
    }

    pub fn counters(&self) -> Vec<(String, String, i64)> {
        let r = self.store.reader().unwrap();
        let mut st = r.prepare("SELECT name, owner, next FROM counter ORDER BY name, owner").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
    }

    pub fn packet_count(&self, stream: &Stream) -> i64 {
        let r = self.store.reader().unwrap();
        r.query_row("SELECT count(*) FROM packet WHERE stream = ?1", [stream.name()], |r| r.get(0)).unwrap()
    }

    pub fn seq(&self, stream: &Stream) -> i64 {
        self.store.progress(stream).unwrap().map_or(0, |p| p.mark.seq)
    }

    pub fn apply(&self, p: &workriver_store::Packet) -> Result<Applied, Error> {
        self.store.apply(p, accept)
    }

    pub fn apply_whole(&self, w: &workriver_store::Whole) -> Result<(), Error> {
        self.store.apply_whole(w, Replace::Ordinary, accept)
    }
}

pub fn db(dir: &Path) -> PathBuf {
    dir.join("main.sqlite")
}

/// A verification that accepts what was applied.
pub fn accept(_: &Connection) -> Result<(), Error> {
    Ok(())
}

/// Carries every packet of `stream` the receiver lacks, as increments.
pub fn carry(from: &Machine, to: &Machine, stream: &Stream) -> Result<(), Error> {
    for p in from.store.packets_after(stream, to.seq(stream))?.expect("the packets are retained") {
        to.apply(&p)?;
    }
    Ok(())
}

/// The changeset of a packet built by hand: what a sender without the check could send.
pub fn changeset_of(setup: &str, change: &str) -> Vec<u8> {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(setup).unwrap();
    let mut s = rusqlite::session::Session::new(&c).unwrap();
    s.attach(None::<&str>).unwrap();
    c.execute_batch(change).unwrap();
    let mut out = Vec::new();
    s.changeset_strm(&mut out).unwrap();
    out
}

/// A packet as a sender without the check could make it.
pub fn forged(stream: &Stream, seq: i64, prev: Option<String>, changeset: Vec<u8>) -> workriver_store::Packet {
    workriver_store::Packet { stream: stream.clone(), seq, id: format!("forged-{seq}"), prev, schema: 1, at: "2026-11-30T00:00:00.000Z".into(), changeset }
}

pub const NOTE_DDL: &str = "CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT);";
pub const COUNTER_DDL: &str = "CREATE TABLE counter(name TEXT NOT NULL, owner TEXT NOT NULL, next INTEGER NOT NULL, PRIMARY KEY (name, owner));";
