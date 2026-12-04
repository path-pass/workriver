//! Test-only tables and helpers. Two or three data directories stand for machines; packets
//! and whole contents are carried between them by hand.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use workriver_store::rusqlite::{self, Connection, params};
use tempfile::TempDir;
use workriver_store::{Applied, Error, MachineId, Packet, Progress, Places, Replace, Schema, Store, Stream, Streams, Table, Version, Whole};

pub const A: &str = "0193a000-0000-7000-8000-00000000000a";
pub const B: &str = "0193a000-0000-7000-8000-00000000000b";
pub const H: &str = "0193a000-0000-7000-8000-00000000000c";

pub fn mid(id: &str) -> MachineId {
    MachineId::parse(id).unwrap()
}

pub fn m(id: &str) -> Stream {
    Stream::machine(&mid(id))
}

pub const P: Stream = Stream::PROJECT;

/// A note: keyed by the writer-made id; in either kind of stream.
pub const NOTE: Table = Table { name: "note", columns: &["id", "owner", "text"], key: &["id"], streams: Streams::Either, places: Places::Anywhere };
/// A counter: keyed by its name and its owner (data.md 6.1), the key place of `owner` 2.
pub const COUNTER: Table = Table { name: "counter", columns: &["name", "owner", "next"], key: &["name", "owner"], streams: Streams::Either, places: Places::Anywhere };

pub const NOTE_DDL: &str = "CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT);";
pub const COUNTER_DDL: &str = "CREATE TABLE counter(name TEXT NOT NULL, owner TEXT NOT NULL, next INTEGER NOT NULL, PRIMARY KEY (name, owner));";

pub fn create_v1(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(&format!("{NOTE_DDL} {COUNTER_DDL}"))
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
        let store = Store::open(&db(dir.path()), &mid(id), schema).unwrap();
        Machine { dir, store }
    }

    pub fn path(&self) -> PathBuf {
        db(self.dir.path())
    }

    /// Closes the store, lets `damage` change the file behind its back, and opens it again.
    pub fn reopen(self, damage: &str, schema: &Schema) -> (TempDir, Result<Store, Error>) {
        let Machine { dir, store } = self;
        let id = store.machine().name().to_string();
        drop(store);
        Connection::open(db(dir.path())).unwrap().execute_batch(damage).unwrap();
        let r = Store::open(&db(dir.path()), &mid(&id), schema);
        (dir, r)
    }

    /// A second connection that writes behind the store's back: damage, as a test makes it.
    pub fn raw(&self) -> Connection {
        Connection::open(self.path()).unwrap()
    }

    pub fn note(&self, stream: &Stream, id: &str, text: &str) -> Result<(), Error> {
        self.store
            .write(stream, |tx| {
                tx.conn().execute("INSERT INTO note(id, owner, text) VALUES (?1, ?2, ?3)", params![id, tx.owner(), text])?;
                Ok(())
            })
            .map(|_| ())
    }

    pub fn sql(&self, stream: &Stream, sql: &str) -> Result<(), Error> {
        self.store
            .write(stream, |tx| {
                tx.conn().execute_batch(sql)?;
                Ok(())
            })
            .map(|_| ())
    }

    fn rows<T: rusqlite::types::FromSql>(&self, sql: &str) -> Vec<Vec<T>> {
        let r = self.store.read_handle().reader().unwrap();
        let mut st = r.prepare(sql).unwrap();
        let n = st.column_count();
        st.query_map([], |row| (0..n).map(|i| row.get(i)).collect()).unwrap().map(Result::unwrap).collect()
    }

    /// Every note as (id, owner, text).
    pub fn notes(&self) -> Vec<(String, String, Option<String>)> {
        let r = self.store.read_handle().reader().unwrap();
        let mut st = r.prepare("SELECT id, owner, text FROM note ORDER BY id").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
    }

    pub fn counters(&self) -> Vec<(String, String, i64)> {
        let r = self.store.read_handle().reader().unwrap();
        let mut st = r.prepare("SELECT name, owner, next FROM counter ORDER BY name, owner").unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
    }

    pub fn packet_count(&self, stream: &Stream) -> i64 {
        let r = self.store.read_handle().reader().unwrap();
        r.query_row("SELECT count(*) FROM packet WHERE stream = ?1", [stream.name()], |r| r.get(0)).unwrap()
    }

    pub fn progress(&self, stream: &Stream) -> Option<Progress> {
        self.store.read_handle().progress(stream).unwrap()
    }

    pub fn seq(&self, stream: &Stream) -> i64 {
        self.progress(stream).map_or(0, |p| p.mark.seq)
    }

    /// Every packet of `stream` after `seq`; they must be retained.
    pub fn packets(&self, stream: &Stream, seq: i64) -> Vec<Packet> {
        self.store.read_handle().packets_after(stream, seq).unwrap().expect("the packets are retained")
    }

    pub fn whole(&self, stream: &Stream) -> Whole {
        self.store.read_handle().build_whole(stream).unwrap()
    }

    pub fn apply(&self, p: &Packet) -> Result<Applied, Error> {
        self.store.apply(p)
    }

    pub fn apply_whole(&self, w: &Whole) -> Result<(), Error> {
        self.store.apply_whole(w, Replace::Ordinary).map(|_| ())
    }
}

pub fn db(dir: &Path) -> PathBuf {
    dir.join("main.sqlite")
}

/// Carries every packet of `stream` the receiver lacks, as increments.
pub fn carry(from: &Machine, to: &Machine, stream: &Stream) -> Result<(), Error> {
    for p in from.packets(stream, to.seq(stream)) {
        to.apply(&p)?;
    }
    Ok(())
}

/// The changeset a session records for `change` after `setup`: what a sender without the
/// check could send.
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
pub fn forged(stream: &Stream, seq: i64, prev: Option<String>, changeset: Vec<u8>) -> Packet {
    Packet { stream: stream.clone(), seq, id: format!("forged-{seq}"), prev, schema: 1, at: "2026-11-30T00:00:00.000Z".into(), changeset }
}

/// A changeset written byte by byte, for what the session API never produces.
pub mod bytes {
    pub enum V {
        /// Not present (an undefined value).
        U,
        I(i64),
        T(&'static str),
        N,
    }

    pub fn header(table: &str, key_places: &[u8]) -> Vec<u8> {
        let mut b = vec![b'T', key_places.len() as u8];
        b.extend_from_slice(key_places);
        b.extend_from_slice(table.as_bytes());
        b.push(0);
        b
    }

    fn values(b: &mut Vec<u8>, vs: &[V]) {
        for v in vs {
            match v {
                V::U => b.push(0),
                V::I(i) => {
                    b.push(1);
                    b.extend_from_slice(&i.to_be_bytes());
                }
                V::T(s) => {
                    assert!(s.len() < 128);
                    b.push(3);
                    b.push(s.len() as u8);
                    b.extend_from_slice(s.as_bytes());
                }
                V::N => b.push(5),
            }
        }
    }

    pub fn insert(b: &mut Vec<u8>, new: &[V]) {
        b.extend_from_slice(&[18, 0]);
        values(b, new);
    }

    pub fn update(b: &mut Vec<u8>, old: &[V], new: &[V]) {
        b.extend_from_slice(&[23, 0]);
        values(b, old);
        values(b, new);
    }
}
