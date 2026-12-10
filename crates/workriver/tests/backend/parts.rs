//! An owner's whole share of the schema, added in one call: its tables join each version, and
//! its steps run after the version's own, all or nothing.

use crate::common;

use common::*;
use workriver::store::rusqlite::{self, Connection};
use workriver::store::{Error, Part, Schema, Version};

fn note_only(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(NOTE_DDL)
}

fn counter_part(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(COUNTER_DDL)
}

/// The counter's owner.
fn part() -> Part {
    Part { versions: vec![Version { tables: vec![COUNTER], step: counter_part }] }
}

fn base() -> Schema {
    Schema::new(vec![Version { tables: vec![NOTE], step: note_only }]).unwrap()
}

#[test]
fn a_part_brings_its_tables_and_its_step_together() {
    let a = Db::with(&base().with_part(part()).unwrap());
    a.sql("INSERT INTO note VALUES ('n1', 'one'); INSERT INTO counter VALUES ('c', 1);").unwrap();
    assert_eq!(number(&a.b, "SELECT count(*) FROM counter"), 1);
    // Its table is checked at open like the base's.
    let (_dir, r) = a.reopen("ALTER TABLE counter ADD COLUMN extra TEXT", &base().with_part(part()).unwrap());
    assert!(matches!(r, Err(Error::Schema { ref table, .. }) if table == "counter"), "{:?}", r.err());
}

#[test]
fn a_later_version_keeps_a_part_s_last_tables_and_runs_only_its_own_step() {
    let v1 = || Version { tables: vec![NOTE], step: note_only };
    let a = Db::with(&Schema::new(vec![v1()]).unwrap().with_part(part()).unwrap());
    a.sql("INSERT INTO counter VALUES ('c', 1)").unwrap();
    // Version 2 changes nothing of the part: its table is still checked there, and kept.
    let two = Schema::new(vec![v1(), Version { tables: vec![NOTE], step: |c| c.execute_batch("CREATE TABLE later(x INTEGER)") }]).unwrap().with_part(part()).unwrap();
    let (_dir, b) = a.reopen("", &two);
    let b = b.unwrap();
    assert_eq!(b.schema_version(), 2);
    assert_eq!(number(&b, "SELECT count(*) FROM counter"), 1);
}

#[test]
fn a_part_that_does_not_fit_is_refused_whole() {
    let two = Part { versions: vec![Version { tables: vec![COUNTER], step: counter_part }, Version { tables: vec![COUNTER], step: counter_part }] };
    assert!(matches!(base().with_part(two), Err(Error::Registry(_))), "more versions than the schema");
    let none = Part { versions: Vec::new() };
    assert!(matches!(base().with_part(none), Err(Error::Registry(_))), "no version");
    let twice = Part { versions: vec![Version { tables: vec![NOTE], step: note_only }] };
    assert!(matches!(base().with_part(twice), Err(Error::Registry(_))), "a table registered twice");
    assert!(matches!(base().with_part(part()).unwrap().with_part(part()), Err(Error::Registry(_))), "a part added twice");
}
