//! README 9.1 item 2 and data.md 4.8: the store refuses to open a database whose real schema
//! breaks the registry or the rules; the same check runs after a migration. The registry
//! itself and the machine id are checked too.

mod common;

use common::*;
use rusqlite::Connection;
use workriver_store::{Error, Schema, SchemaFault, Store, Table, Version};

/// Makes a good database, damages it behind the store's back, and opens it again.
fn reopen_after(damage: &str) -> Result<Store, Error> {
    let a = Machine::new(A);
    let path = a.path();
    drop(a.store);
    Connection::open(&path).unwrap().execute_batch(damage).unwrap();
    let r = Store::open(&path, A, &schema());
    drop(a.dir);
    r
}

fn fault(damage: &str) -> (String, SchemaFault) {
    match reopen_after(damage) {
        Err(Error::Schema { table, fault }) => (table, fault),
        other => panic!("{damage}: opened or refused for another reason: {:?}", other.err()),
    }
}

const NEW_NOTE: &str = "DROP TABLE note; CREATE TABLE note";

#[test]
fn a_missing_table_is_not_opened() {
    assert_eq!(fault("DROP TABLE note"), ("note".into(), SchemaFault::Missing));
}

#[test]
fn a_narrower_wider_or_reordered_table_is_not_opened() {
    for damage in [
        format!("{NEW_NOTE}(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL)"),
        "ALTER TABLE note ADD COLUMN extra TEXT".to_string(),
        format!("{NEW_NOTE}(owner TEXT NOT NULL, id TEXT NOT NULL PRIMARY KEY, text TEXT)"),
    ] {
        assert!(matches!(fault(&damage).1, SchemaFault::Columns { .. }), "{damage}");
    }
}

#[test]
fn another_key_is_not_opened_also_the_same_columns_in_another_order() {
    for damage in [
        format!("{NEW_NOTE}(id TEXT NOT NULL, owner TEXT NOT NULL, text TEXT, PRIMARY KEY (id, owner))"),
        "DROP TABLE counter; CREATE TABLE counter(name TEXT NOT NULL, owner TEXT NOT NULL, next INTEGER NOT NULL, PRIMARY KEY (owner, name))".into(),
    ] {
        assert!(matches!(fault(&damage).1, SchemaFault::Key { .. }), "{damage}");
    }
}

#[test]
fn a_table_without_its_key_is_not_opened_because_its_changes_would_not_be_captured() {
    let damage = format!("{NEW_NOTE}(id TEXT NOT NULL, owner TEXT NOT NULL, text TEXT)");
    assert!(matches!(fault(&damage).1, SchemaFault::Key { .. }));
    // The control: the session extension captures nothing of such a table, and says nothing.
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE TABLE note(id TEXT NOT NULL, owner TEXT NOT NULL, text TEXT)").unwrap();
    let mut s = rusqlite::session::Session::new(&c).unwrap();
    s.attach(Some("note")).unwrap();
    c.execute_batch("INSERT INTO note VALUES ('n1', 'hub', 'x')").unwrap();
    assert!(s.is_empty());
}

#[test]
fn a_nullable_key_column_is_not_opened() {
    let damage = format!("{NEW_NOTE}(id TEXT PRIMARY KEY, owner TEXT NOT NULL, text TEXT)");
    assert_eq!(fault(&damage).1, SchemaFault::NullableKey("id".into()));
}

#[test]
fn a_foreign_key_from_or_to_a_synced_table_is_not_opened() {
    let from = format!("{NEW_NOTE}(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT REFERENCES counter(name))");
    assert_eq!(fault(&from), ("note".into(), SchemaFault::ForeignKey));
    let to = "CREATE TABLE local_thing(x TEXT REFERENCES note(id))";
    assert_eq!(fault(to), ("note".into(), SchemaFault::ForeignKey));
}

#[test]
fn a_trigger_is_not_opened() {
    let damage = "CREATE TRIGGER t AFTER INSERT ON note BEGIN SELECT 1; END";
    assert_eq!(fault(damage).1, SchemaFault::Trigger("t".into()));
}

#[test]
fn a_unique_index_that_couples_two_writers_is_not_opened() {
    assert_eq!(fault("CREATE UNIQUE INDEX by_text ON note(text)").1, SchemaFault::UnscopedUnique("by_text".into()));
    // An expression, even beside the owner.
    assert_eq!(fault("CREATE UNIQUE INDEX by_lower ON note(owner, lower(text))").1, SchemaFault::ExpressionKey("by_lower".into()));
    // The owner compared as other than exact text.
    assert_eq!(fault("CREATE UNIQUE INDEX by_text ON note(text, owner COLLATE NOCASE)").1, SchemaFault::OwnerCollation("by_text".into()));
    let nocase = "DROP TABLE counter; CREATE TABLE counter(name TEXT NOT NULL, owner TEXT NOT NULL COLLATE NOCASE, next INTEGER NOT NULL, PRIMARY KEY (name, owner))";
    assert!(matches!(fault(nocase), (t, SchemaFault::OwnerCollation(_)) if t == "counter"));
}

#[test]
fn what_the_rules_allow_opens() {
    // The counter keyed by its name and owner; a unique index that contains the owner; a
    // plain index; a local table with what a synced one may not have.
    reopen_after(
        "CREATE UNIQUE INDEX by_text ON note(text, owner);
         CREATE INDEX plain ON note(text);
         CREATE TABLE local_a(x TEXT PRIMARY KEY); CREATE TABLE local_b(y TEXT REFERENCES local_a(x));
         CREATE TRIGGER local_t AFTER INSERT ON local_a BEGIN SELECT 1; END;",
    )
    .unwrap();
}

#[test]
fn a_migration_that_breaks_the_rules_is_refused_and_rolled_back() {
    fn bad(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("ALTER TABLE note ADD COLUMN topic TEXT; CREATE UNIQUE INDEX by_topic ON note(topic);")
    }
    const NOTE2: Table = Table { name: "note", columns: &["id", "owner", "text", "topic"], key: &["id"], owner: "owner" };
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let path = a.path();
    drop(a.store);
    let v2 = Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create_v1 }, Version { tables: vec![NOTE2, COUNTER], step: bad }]).unwrap();
    assert!(matches!(Store::open(&path, A, &v2), Err(Error::Schema { fault: SchemaFault::UnscopedUnique(_), .. })));
    // Still at version 1, as it was.
    let s = Store::open(&path, A, &schema()).unwrap();
    assert_eq!(s.schema_version(), 1);
    assert_eq!(s.progress(&P).unwrap().unwrap().mark.seq, 1);
}

#[test]
fn a_newer_database_and_another_machines_database_are_not_opened() {
    fn add(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("ALTER TABLE note ADD COLUMN topic TEXT")
    }
    const NOTE2: Table = Table { name: "note", columns: &["id", "owner", "text", "topic"], key: &["id"], owner: "owner" };
    let v2 = Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create_v1 }, Version { tables: vec![NOTE2, COUNTER], step: add }]).unwrap();
    let a = Machine::with(A, &v2);
    let path = a.path();
    drop(a.store);
    assert!(matches!(Store::open(&path, A, &schema()), Err(Error::SchemaTooNew { stored: 2, known: 1 })));
    assert!(matches!(Store::open(&path, B, &v2), Err(Error::WrongMachine { .. })));
}

#[test]
fn a_machine_id_is_a_lower_case_uuid() {
    for id in ["", "hub", "P", "A", "0193A000-0000-7000-8000-00000000000A", "0193a000000070008000000000000000000a"] {
        let d = tempfile::TempDir::new().unwrap();
        assert!(matches!(Store::open(&db(d.path()), id, &schema()), Err(Error::BadMachineId(_))), "{id:?}");
    }
}

#[test]
fn a_registry_that_breaks_the_rules_is_refused() {
    let v = |t: Table| Schema::new(vec![Version { tables: vec![t], step: create_v1 }]);
    for t in [
        Table { name: "counter", columns: &["name", "owner", "next"], key: &["name"], owner: "owner" },
        Table { name: "note", columns: &["id", "text"], key: &["id"], owner: "owner" },
        Table { name: "note", columns: &["id", "owner"], key: &[], owner: "owner" },
        Table { name: "note", columns: &["id", "owner", "id"], key: &["id"], owner: "owner" },
        Table { name: "packet", columns: &["id", "owner"], key: &["id"], owner: "owner" },
        Table { name: "no te", columns: &["id", "owner"], key: &["id"], owner: "owner" },
    ] {
        assert!(matches!(v(t), Err(Error::Registry(_))), "{t:?}");
    }
    assert!(matches!(Schema::new(vec![Version { tables: vec![NOTE, NOTE], step: create_v1 }]), Err(Error::Registry(_))));
    assert!(matches!(Schema::new(vec![]), Err(Error::Registry(_))));
}
