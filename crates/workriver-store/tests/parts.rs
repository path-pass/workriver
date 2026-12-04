//! An owner's whole share of the schema, added in one call: its tables join each version, its
//! steps run after the version's own, its derived tables are registered, all or nothing.

mod common;

use common::*;
use workriver_store::rusqlite::{self, Connection};
use workriver_store::{Error, Part, Replace, Schema, Version};

fn note_only(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(NOTE_DDL)
}

/// The counter's owner: its synced table and a table derived from it.
fn counter_part(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(&format!("{COUNTER_DDL} CREATE TABLE seen(x INTEGER);"))
}

fn part() -> Part {
    Part { versions: vec![Version { tables: vec![COUNTER], step: counter_part }], derived: &["seen"], at_open: None, derive: None }
}

#[test]
fn a_part_brings_its_tables_its_step_and_its_derived_tables_together() {
    let schema = Schema::new(vec![Version { tables: vec![NOTE], step: note_only }]).unwrap().with_part(part()).unwrap();
    let a = Machine::with(A, &schema);
    let b = Machine::with(B, &schema);
    // Its table is synced like the base's.
    a.note(&P, "n1", "one").unwrap();
    a.sql(&P, "INSERT INTO counter VALUES ('c', 'hub', 1)").unwrap();
    carry(&a, &b, &P).unwrap();
    let counted: i64 = b.raw().query_row("SELECT count(*) FROM counter", [], |r| r.get(0)).unwrap();
    assert_eq!(counted, 1);
    // Its derived table is emptied by a whole content.
    b.sql(&m(B), "INSERT INTO seen VALUES (1)").unwrap();
    b.store.apply_whole(&a.whole(&P), Replace::Ordinary).unwrap();
    let seen: i64 = b.raw().query_row("SELECT count(*) FROM seen", [], |r| r.get(0)).unwrap();
    assert_eq!(seen, 0);
}

#[test]
fn a_later_version_keeps_a_part_s_last_tables_and_runs_only_its_own_step() {
    let v1 = || Version { tables: vec![NOTE], step: note_only };
    let one = Schema::new(vec![v1()]).unwrap().with_part(part()).unwrap();
    let a = Machine::with(A, &one);
    a.sql(&P, "INSERT INTO counter VALUES ('c', 'hub', 1)").unwrap();
    let Machine { dir, store } = a;
    drop(store);
    // Version 2 changes nothing of the part: its table is still checked there, and kept.
    let two = Schema::new(vec![v1(), Version { tables: vec![NOTE], step: |c| c.execute_batch("CREATE TABLE later(x INTEGER)") }]).unwrap().with_part(part()).unwrap();
    let store = workriver_store::Store::open(&db(dir.path()), &mid(A), &two).unwrap();
    assert_eq!(store.schema_version(), 2);
    let counted: i64 = Connection::open(db(dir.path())).unwrap().query_row("SELECT count(*) FROM counter", [], |r| r.get(0)).unwrap();
    assert_eq!(counted, 1);
}

#[test]
fn a_part_that_does_not_fit_is_refused_whole() {
    let base = || Schema::new(vec![Version { tables: vec![NOTE], step: note_only }]).unwrap();
    let two = Part { versions: vec![Version { tables: vec![COUNTER], step: counter_part }, Version { tables: vec![COUNTER], step: counter_part }], derived: &[], at_open: None, derive: None };
    assert!(matches!(base().with_part(two), Err(Error::Registry(_))), "more versions than the schema");
    let none = Part { versions: Vec::new(), derived: &["seen"], at_open: None, derive: None };
    assert!(matches!(base().with_part(none), Err(Error::Registry(_))), "no version");
    let twice = Part { versions: vec![Version { tables: vec![NOTE], step: note_only }], derived: &[], at_open: None, derive: None };
    assert!(matches!(base().with_part(twice), Err(Error::Registry(_))), "a table registered twice");
    assert!(matches!(base().with_part(part()).unwrap().with_part(part()), Err(Error::Registry(_))), "a part added twice");
}

/// What a part makes at every open: a derived table it did not have before.
fn make_seen(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS seen(x INTEGER); CREATE INDEX IF NOT EXISTS counter_n ON counter(next);")
}

#[test]
fn a_store_made_before_a_part_s_derived_table_is_brought_up_to_it_at_open() {
    let base = || Schema::new(vec![Version { tables: vec![NOTE], step: note_only }]).unwrap();
    let before = Part { versions: vec![Version { tables: vec![COUNTER], step: |c| c.execute_batch(COUNTER_DDL) }], derived: &[], at_open: None, derive: None };
    let a = Machine::with(A, &base().with_part(before).unwrap());
    a.sql(&P, "INSERT INTO counter VALUES ('c', 'hub', 1)").unwrap();
    let Machine { dir, store } = a;
    drop(store);
    // Without its step the newer part is refused: its derived table is missing.
    let refused = Part { versions: vec![Version { tables: vec![COUNTER], step: counter_part }], derived: &["seen"], at_open: None, derive: None };
    assert!(workriver_store::Store::open(&db(dir.path()), &mid(A), &base().with_part(refused).unwrap()).is_err());
    // With it the same store opens at the same version, and what it made is there.
    let made = Part { versions: vec![Version { tables: vec![COUNTER], step: counter_part }], derived: &["seen"], at_open: Some(make_seen), derive: None };
    let store = workriver_store::Store::open(&db(dir.path()), &mid(A), &base().with_part(made).unwrap()).unwrap();
    assert_eq!(store.schema_version(), 1);
    let c = Connection::open(db(dir.path())).unwrap();
    let objects: i64 = c.query_row("SELECT count(*) FROM sqlite_master WHERE name IN ('seen', 'counter_n')", [], |r| r.get(0)).unwrap();
    assert_eq!(objects, 2);
    let counted: i64 = c.query_row("SELECT count(*) FROM counter", [], |r| r.get(0)).unwrap();
    assert_eq!(counted, 1);
}

/// A part that derives `copied` (each note's id) from the notes, looking only at what came
/// since its mark, as an owner's derive step should.
fn copied_part(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("CREATE TABLE copied(id TEXT NOT NULL PRIMARY KEY); CREATE TABLE copied_mark(mark INTEGER NOT NULL);")
}

fn copy_notes(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "INSERT OR IGNORE INTO copied SELECT id FROM note WHERE rowid > coalesce((SELECT max(mark) FROM copied_mark), 0);
         DELETE FROM copied_mark; INSERT INTO copied_mark SELECT coalesce(max(rowid), 0) FROM note;",
    )
}

fn deriving() -> Schema {
    let part = Part { versions: vec![Version { tables: vec![], step: copied_part }], derived: &["copied", "copied_mark"], at_open: None, derive: Some(copy_notes) };
    Schema::new(vec![Version { tables: vec![NOTE], step: note_only }]).unwrap().with_part(part).unwrap()
}

/// A derived table is whole after every unit that changed synced rows, inside that unit: a
/// local write, an increment, a whole content (emptied, then derived anew); and the content
/// epoch moves with a whole content and nothing else.
#[test]
fn a_part_derives_in_every_unit_that_changes_synced_rows_and_only_a_whole_content_moves_the_epoch() {
    use workriver_store::Sqlite;
    use workriver_unit::{Backend, Side};
    let (da, db_) = (tempfile::TempDir::new().unwrap(), tempfile::TempDir::new().unwrap());
    let a = Sqlite::open(&db(da.path()), &mid(A), &deriving()).unwrap();
    let b = Sqlite::open(&db(db_.path()), &mid(B), &deriving()).unwrap();
    let note = |x: &Sqlite, side: &Side, id: &str| {
        x.write(side, |u| u.conn().execute("INSERT INTO note VALUES (?1, ?2, 'x')", [id, u.owner()]).map_err(workriver_store::fault)).unwrap();
    };
    let copied = |x: &Sqlite| -> Vec<String> {
        x.read(|v| v.conn().prepare("SELECT id FROM copied ORDER BY id").and_then(|mut st| st.query_map([], |r| r.get(0))?.collect()).map_err(workriver_store::fault)).unwrap()
    };
    let epoch = |x: &Sqlite| x.read(|v| v.content_epoch()).unwrap();
    let carry = |from: &Sqlite, to: &Sqlite| {
        let have = to.read_handle().progress(&P).unwrap().map_or(0, |p| p.mark.seq);
        for p in from.read_handle().packets_after(&P, have).unwrap().unwrap() {
            to.apply(&p).unwrap();
        }
    };
    note(&a, &Side::Project, "n1");
    assert_eq!(copied(&a), ["n1"], "a local write");
    carry(&a, &b);
    assert_eq!(copied(&b), ["n1"], "an increment");
    note(&b, &Side::Machine(mid(B)), "b1");
    assert_eq!(copied(&b), ["b1", "n1"]);
    assert_eq!(epoch(&b), 0, "an increment and a local write leave the epoch");
    note(&a, &Side::Project, "n2");
    b.apply_whole(&a.read_handle().build_whole(&P).unwrap(), Replace::Ordinary).unwrap();
    assert_eq!(copied(&b), ["b1", "n1", "n2"], "a whole content: emptied and derived anew in its unit");
    assert_eq!(epoch(&b), 1);
    note(&a, &Side::Project, "n3");
    carry(&a, &b);
    assert_eq!((copied(&b).len(), epoch(&b)), (4, 1));
    b.apply_whole(&a.read_handle().build_whole(&P).unwrap(), Replace::Ordinary).unwrap();
    assert_eq!(epoch(&b), 2);
    assert_eq!(epoch(&a), 0);
}

/// An open step that fails refuses the open with its reason and leaves the store as it was:
/// what it made is rolled back, the rows are kept, and the store opens again without it.
#[test]
fn a_failing_open_step_refuses_the_open_and_leaves_the_store_as_it_was() {
    fn fail(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("CREATE TABLE attempt(n INTEGER); INSERT INTO missing_table VALUES (1);")
    }
    let base = || Schema::new(vec![Version { tables: vec![NOTE], step: note_only }]).unwrap();
    let m = Machine::with(A, &base());
    m.note(&P, "a", "kept").unwrap();
    let Machine { dir, store } = m;
    drop(store);
    let part = Part { versions: vec![Version { tables: vec![], step: |_| Ok(()) }], derived: &[], at_open: Some(fail), derive: None };
    assert!(workriver_store::Store::open(&db(dir.path()), &mid(A), &base().with_part(part).unwrap()).is_err());
    let r = Connection::open(db(dir.path())).unwrap();
    assert_eq!(r.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'attempt'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    assert_eq!(r.query_row("SELECT text FROM note", [], |r| r.get::<_, String>(0)).unwrap(), "kept");
    drop(r);
    workriver_store::Store::open(&db(dir.path()), &mid(A), &base()).unwrap();
}

/// A store of version 1 opened under a version 2 whose part makes a derived table only at
/// open: the migration that reaches the newest version runs the open steps before it checks
/// that the derived tables are there.
#[test]
fn a_migration_runs_the_open_steps_before_it_checks_the_derived_tables() {
    let v1 = || Version { tables: vec![NOTE], step: note_only };
    let m = Machine::with(A, &Schema::new(vec![v1()]).unwrap());
    m.note(&P, "a", "kept").unwrap();
    let Machine { dir, store } = m;
    drop(store);
    let part = Part {
        versions: vec![Version { tables: vec![], step: |c| c.execute_batch("CREATE TABLE side(n INTEGER)") }],
        derived: &["side"],
        at_open: Some(|c| c.execute_batch("CREATE TABLE IF NOT EXISTS side(n INTEGER)")),
        derive: None,
    };
    let two = Schema::new(vec![v1(), Version { tables: vec![NOTE], step: |c| c.execute_batch("CREATE TABLE later(n INTEGER)") }]).unwrap().with_part(part).unwrap();
    let store = workriver_store::Store::open(&db(dir.path()), &mid(A), &two).unwrap();
    assert_eq!(store.schema_version(), 2);
}

/// A migration and the derive that follows it are one transaction: when the derive fails, the
/// open is refused with its reason and the store is exactly as it was before the open (its
/// version, its rows, its packets, no derived table), and it opens again at the old version.
#[test]
fn a_failing_derive_after_a_migration_leaves_the_store_at_its_old_version() {
    let v1 = || Version { tables: vec![NOTE], step: note_only };
    let m = Machine::with(A, &Schema::new(vec![v1()]).unwrap());
    m.note(&P, "before", "original").unwrap();
    let Machine { dir, store } = m;
    drop(store);
    let path = db(dir.path());
    let state = || {
        let c = Connection::open(&path).unwrap();
        c.query_row(
            "SELECT (SELECT value FROM meta WHERE key = 'schema_version'), (SELECT text FROM note), (SELECT count(*) FROM packet),
                    (SELECT count(*) FROM sqlite_master WHERE name = 'copied')",
            [],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?)),
        )
        .unwrap()
    };
    let before = state();
    assert_eq!((before.0.as_str(), before.2, before.3), ("1", 1, 0));
    let part = Part {
        versions: vec![Version { tables: vec![], step: |_| Ok(()) }],
        derived: &["copied"],
        at_open: Some(|c| c.execute_batch("CREATE TABLE IF NOT EXISTS copied(id TEXT)")),
        derive: Some(|c| c.execute_batch("INSERT INTO copied SELECT id FROM note; INSERT INTO unavailable VALUES (0)")),
    };
    let two = || Schema::new(vec![v1(), Version { tables: vec![NOTE], step: |c| c.execute_batch("UPDATE note SET text = upper(text)") }]).unwrap();
    let refused = workriver_store::Store::open(&path, &mid(A), &two().with_part(part).unwrap()).err().expect("the open is refused");
    assert!(format!("{refused}").contains("unavailable"), "with its reason: {refused}");
    assert_eq!(state(), before);
    assert_eq!(workriver_store::Store::open(&path, &mid(A), &Schema::new(vec![v1()]).unwrap()).unwrap().schema_version(), 1);
}
