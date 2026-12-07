//! An owner's whole share of the schema, added in one call: its tables join each version, its
//! steps run after the version's own, and its open step runs at every open, all or nothing.

mod common;

use common::*;
use workriver_store::rusqlite::{self, Connection};
use workriver_store::{Error, Part, Schema, Sqlite, Version};

fn note_only(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(NOTE_DDL)
}

fn counter_part(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(COUNTER_DDL)
}

/// The counter's owner.
fn part() -> Part {
    Part { versions: vec![Version { tables: vec![COUNTER], step: counter_part }], at_open: None }
}

fn base() -> Schema {
    Schema::new(vec![Version { tables: vec![NOTE], step: note_only }]).unwrap()
}

#[test]
fn a_part_brings_its_tables_and_its_step_together() {
    let a = Db::with(&base().with_part(part()).unwrap());
    a.sql("INSERT INTO note VALUES ('n1', 'hub', 'one'); INSERT INTO counter VALUES ('c', 'hub', 1);").unwrap();
    assert_eq!(number(&a.b, "SELECT count(*) FROM counter"), 1);
    // Its table is checked at open like the base's.
    let (_dir, r) = a.reopen("ALTER TABLE counter ADD COLUMN extra TEXT", &base().with_part(part()).unwrap());
    assert!(matches!(r, Err(Error::Schema { ref table, .. }) if table == "counter"), "{:?}", r.err());
}

#[test]
fn a_later_version_keeps_a_part_s_last_tables_and_runs_only_its_own_step() {
    let v1 = || Version { tables: vec![NOTE], step: note_only };
    let a = Db::with(&Schema::new(vec![v1()]).unwrap().with_part(part()).unwrap());
    a.sql("INSERT INTO counter VALUES ('c', 'hub', 1)").unwrap();
    // Version 2 changes nothing of the part: its table is still checked there, and kept.
    let two = Schema::new(vec![v1(), Version { tables: vec![NOTE], step: |c| c.execute_batch("CREATE TABLE later(x INTEGER)") }]).unwrap().with_part(part()).unwrap();
    let (_dir, b) = a.reopen("", &two);
    let b = b.unwrap();
    assert_eq!(b.schema_version(), 2);
    assert_eq!(number(&b, "SELECT count(*) FROM counter"), 1);
}

#[test]
fn a_part_that_does_not_fit_is_refused_whole() {
    let two = Part { versions: vec![Version { tables: vec![COUNTER], step: counter_part }, Version { tables: vec![COUNTER], step: counter_part }], at_open: None };
    assert!(matches!(base().with_part(two), Err(Error::Registry(_))), "more versions than the schema");
    let none = Part { versions: Vec::new(), at_open: None };
    assert!(matches!(base().with_part(none), Err(Error::Registry(_))), "no version");
    let twice = Part { versions: vec![Version { tables: vec![NOTE], step: note_only }], at_open: None };
    assert!(matches!(base().with_part(twice), Err(Error::Registry(_))), "a table registered twice");
    assert!(matches!(base().with_part(part()).unwrap().with_part(part()), Err(Error::Registry(_))), "a part added twice");
}

/// What a part makes at every open: a table and an index it did not have before.
fn make_seen(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS seen(x INTEGER); CREATE INDEX IF NOT EXISTS counter_n ON counter(next);")
}

#[test]
fn a_store_made_before_a_part_s_open_step_is_brought_up_to_it_at_open() {
    let a = Db::with(&base().with_part(part()).unwrap());
    a.sql("INSERT INTO counter VALUES ('c', 'hub', 1)").unwrap();
    // With the open step the same store opens at the same version, and what it made is there.
    let made = Part { versions: vec![Version { tables: vec![COUNTER], step: counter_part }], at_open: Some(make_seen) };
    let (_dir, b) = a.reopen("", &base().with_part(made).unwrap());
    let b = b.unwrap();
    assert_eq!(b.schema_version(), 1);
    assert_eq!(number(&b, "SELECT count(*) FROM sqlite_master WHERE name IN ('seen', 'counter_n')"), 2);
    assert_eq!(number(&b, "SELECT count(*) FROM counter"), 1);
}

/// An open step that fails refuses the open with its reason and leaves the store as it was:
/// what it made is rolled back, the rows are kept, and the store opens again without it.
#[test]
fn a_failing_open_step_refuses_the_open_and_leaves_the_store_as_it_was() {
    fn fail(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("CREATE TABLE attempt(n INTEGER); INSERT INTO missing_table VALUES (1);")
    }
    let a = Db::with(&base());
    a.sql("INSERT INTO note VALUES ('a', 'hub', 'kept')").unwrap();
    let part = Part { versions: vec![Version { tables: vec![], step: |_| Ok(()) }], at_open: Some(fail) };
    let (dir, r) = a.reopen("", &base().with_part(part).unwrap());
    assert!(r.is_err());
    let b = Sqlite::open(&db(dir.path()), &base()).unwrap();
    assert_eq!(number(&b, "SELECT count(*) FROM sqlite_master WHERE name = 'attempt'"), 0);
    assert_eq!(notes(&b), vec![("a".into(), "hub".into(), Some("kept".into()))]);
}

/// The open that migrates runs the open steps in its last migration's transaction: one that
/// fails leaves the store at the version before, one that succeeds is there at the new one.
#[test]
fn a_migration_runs_the_open_steps_in_its_last_transaction() {
    fn fail(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("INSERT INTO missing_table VALUES (1)")
    }
    let v1 = || Version { tables: vec![NOTE], step: note_only };
    let two = |at_open: fn(&Connection) -> rusqlite::Result<()>| {
        let part = Part { versions: vec![Version { tables: vec![], step: |_| Ok(()) }], at_open: Some(at_open) };
        Schema::new(vec![v1(), Version { tables: vec![NOTE], step: |c| c.execute_batch("CREATE TABLE later(n INTEGER)") }]).unwrap().with_part(part).unwrap()
    };
    let a = Db::with(&Schema::new(vec![v1()]).unwrap());
    a.sql("INSERT INTO note VALUES ('a', 'hub', 'kept')").unwrap();

    let (dir, r) = a.reopen("", &two(fail));
    assert!(r.is_err());
    let b = Sqlite::open(&db(dir.path()), &Schema::new(vec![v1()]).unwrap()).unwrap();
    assert_eq!(b.schema_version(), 1);
    assert_eq!(number(&b, "SELECT count(*) FROM sqlite_master WHERE name = 'later'"), 0, "version 2's step rolled back");
    drop(b);

    let b = Sqlite::open(&db(dir.path()), &two(|c| c.execute_batch("CREATE TABLE IF NOT EXISTS side(n INTEGER)"))).unwrap();
    assert_eq!(b.schema_version(), 2);
    assert_eq!(number(&b, "SELECT count(*) FROM sqlite_master WHERE name IN ('later', 'side')"), 2);
    assert_eq!(notes(&b).len(), 1);
}
