//! Derived local tables: emptied by every whole-content apply, in its transaction, whichever
//! stream it replaces; left alone by increments and local writes.

mod common;

use common::*;
use workriver_store::rusqlite::{self, Connection};
use workriver_store::{Error, Replace, Schema, SchemaFault, Version};

fn create(c: &Connection) -> rusqlite::Result<()> {
    create_v1(c)?;
    c.execute_batch("CREATE TABLE seen(note TEXT NOT NULL PRIMARY KEY, upto INTEGER NOT NULL); CREATE TABLE kept(x INTEGER);")
}

fn derived() -> Schema {
    Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create }]).unwrap().with_derived(&["seen"]).unwrap()
}

fn rows(x: &Machine, table: &str) -> i64 {
    x.raw().query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap()
}

/// Two machines on the derived schema; B has P and A's stream, and derived rows of its own.
fn pair() -> (Machine, Machine) {
    let a = Machine::with(A, &derived());
    let b = Machine::with(B, &derived());
    a.note(&P, "n1", "one").unwrap();
    a.note(&m(A), "a1", "a's").unwrap();
    carry(&a, &b, &P).unwrap();
    carry(&a, &b, &m(A)).unwrap();
    b.sql(&m(B), "INSERT INTO seen VALUES ('n1', 1); INSERT INTO kept VALUES (1);").unwrap();
    (a, b)
}

#[test]
fn a_whole_content_of_any_stream_empties_every_derived_table() {
    for stream in [P, m(A)] {
        let (a, b) = pair();
        b.store.apply_whole(&a.whole(&stream), Replace::Ordinary).unwrap();
        assert_eq!((rows(&b, "seen"), rows(&b, "kept")), (0, 1), "after a whole content of {}", stream.name());
    }
    let (a, b) = pair();
    b.store.apply_whole_verified(&a.whole(&P), Replace::Regardless, |c| {
        let seen: i64 = c.query_row("SELECT count(*) FROM seen", [], |r| r.get(0)).unwrap();
        assert_eq!(seen, 0, "the verification sees it emptied");
        Ok::<(), Error>(())
    })
    .unwrap();
}

#[test]
fn a_refused_whole_content_leaves_the_derived_rows() {
    let (a, b) = pair();
    let mut bad = a.whole(&P);
    bad.changeset.truncate(bad.changeset.len() - 1);
    assert!(b.store.apply_whole(&bad, Replace::Regardless).is_err());
    assert_eq!(rows(&b, "seen"), 1);
    let refused = b.store.apply_whole_verified(&a.whole(&P), Replace::Regardless, |_| Err(Error::Registry("no".into())));
    assert!(refused.is_err());
    assert_eq!(rows(&b, "seen"), 1, "rolled back with the replacement");
}

#[test]
fn increments_and_local_writes_leave_the_derived_rows() {
    let (a, b) = pair();
    a.note(&P, "n2", "two").unwrap();
    carry(&a, &b, &P).unwrap();
    b.note(&m(B), "b1", "b's").unwrap();
    assert_eq!(rows(&b, "seen"), 1);
}

#[test]
fn a_derived_table_is_a_local_table_that_exists() {
    let base = || Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create }]).unwrap();
    for bad in ["note", "packet", "sqlite_x", "not a name"] {
        assert!(matches!(base().with_derived(&[bad]), Err(Error::Registry(_))), "{bad}");
    }
    assert!(matches!(base().with_derived(&["seen", "SEEN"]), Err(Error::Registry(_))));
    let missing = base().with_derived(&["nowhere"]).unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    match workriver_store::Store::open(&db(dir.path()), &mid(A), &missing) {
        Err(Error::Schema { table, fault: SchemaFault::Missing }) => assert_eq!(table, "nowhere"),
        other => panic!("{:?}", other.err()),
    }
}

/// Review P2-2 of the fifth round: a version whose step forgets a derived table is refused
/// before its migration commits; the database stays at the version before, packets and all.
#[test]
fn a_migration_that_leaves_out_a_derived_table_commits_nothing() {
    let v1 = || Version { tables: vec![NOTE, COUNTER], step: create_v1 };
    let a = Machine::with(A, &Schema::new(vec![v1()]).unwrap());
    a.note(&P, "n1", "one").unwrap();
    let path = a.path();
    let packets = a.packet_count(&P);
    let Machine { dir, store } = a;
    drop(store);
    let forgets = Schema::new(vec![v1(), Version { tables: vec![NOTE, COUNTER], step: |_| Ok(()) }]).unwrap().with_derived(&["seen"]).unwrap();
    match workriver_store::Store::open(&path, &mid(A), &forgets) {
        Err(Error::Schema { table, fault: SchemaFault::Missing }) => assert_eq!(table, "seen"),
        other => panic!("{:?}", other.err()),
    }
    let raw = Connection::open(&path).unwrap();
    let version: String = raw.query_row("SELECT value FROM meta WHERE key = 'schema_version'", [], |r| r.get(0)).unwrap();
    let kept: i64 = raw.query_row("SELECT count(*) FROM packet", [], |r| r.get(0)).unwrap();
    assert_eq!((version.as_str(), kept), ("1", packets), "the version before, packets and all");
    let fixed = Schema::new(vec![v1(), Version { tables: vec![NOTE, COUNTER], step: |c| c.execute_batch("CREATE TABLE seen(x INTEGER)") }]).unwrap().with_derived(&["seen"]).unwrap();
    assert!(workriver_store::Store::open(&path, &mid(A), &fixed).is_ok(), "the corrected version migrates");
    drop(dir);
}

/// Review P2-5: a derived table with a trigger is refused at open: the store must be sure
/// that its delete empties it.
#[test]
fn a_derived_table_with_a_trigger_is_refused() {
    let with_trigger = |c: &Connection| -> rusqlite::Result<()> {
        create(c)?;
        c.execute_batch("CREATE TRIGGER keep BEFORE DELETE ON seen BEGIN SELECT RAISE(IGNORE); END;")
    };
    let schema = Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: with_trigger }]).unwrap().with_derived(&["seen"]).unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    match workriver_store::Store::open(&db(dir.path()), &mid(A), &schema) {
        Err(Error::Schema { table, fault: SchemaFault::Trigger(t) }) => assert_eq!((table.as_str(), t.as_str()), ("seen", "keep")),
        other => panic!("{:?}", other.err()),
    }
}

/// Review P3-1: a second registration adds to the first.
#[test]
fn derived_tables_registered_twice_are_all_emptied() {
    let schema = || Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create }]).unwrap().with_derived(&["seen"]).unwrap().with_derived(&["kept"]).unwrap();
    let a = Machine::with(A, &schema());
    let b = Machine::with(B, &schema());
    a.note(&P, "n1", "one").unwrap();
    b.sql(&m(B), "INSERT INTO seen VALUES ('n1', 1); INSERT INTO kept VALUES (1);").unwrap();
    b.store.apply_whole(&a.whole(&P), Replace::Ordinary).unwrap();
    assert_eq!((rows(&b, "seen"), rows(&b, "kept")), (0, 0));
    assert!(matches!(Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create }]).unwrap().with_derived(&["seen"]).unwrap().with_derived(&["SEEN"]), Err(Error::Registry(_))));
}
