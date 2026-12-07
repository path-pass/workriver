//! README 9.1 item 2 and data.md 4.8: the store refuses to open a database whose real tables
//! are not the registered ones or break the rules of the check at open; the same check runs
//! before and after each migration step. The registry itself and `meta` are checked too.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use common::*;
use workriver_store::rusqlite::{self, Connection};
use workriver_store::{Error, Schema, SchemaFault, Sqlite, Table, Version};

/// Makes a good database, damages it behind the store's back, and opens it again.
fn fault(damage: &str) -> (String, SchemaFault) {
    match Db::new().reopen(damage, &schema()).1 {
        Err(Error::Schema { table, fault }) => (table, fault),
        other => panic!("{damage}: opened or refused for another reason: {:?}", other.err()),
    }
}

const NEW_NOTE: &str = "DROP TABLE note; CREATE TABLE note";

#[test]
fn a_missing_table_or_one_named_in_another_case_is_not_opened() {
    assert_eq!(fault("DROP TABLE note"), ("note".into(), SchemaFault::Missing));
    let upper = "DROP TABLE note; CREATE TABLE NOTE(id TEXT NOT NULL PRIMARY KEY, text TEXT)";
    assert_eq!(fault(upper).1, SchemaFault::Missing);
}

#[test]
fn a_narrower_wider_or_reordered_table_is_not_opened() {
    for damage in [
        format!("{NEW_NOTE}(id TEXT NOT NULL PRIMARY KEY)"),
        "ALTER TABLE note ADD COLUMN extra TEXT".to_string(),
        format!("{NEW_NOTE}(text TEXT, id TEXT NOT NULL PRIMARY KEY)"),
    ] {
        assert!(matches!(fault(&damage).1, SchemaFault::Columns { .. }), "{damage}");
    }
}

#[test]
fn another_key_none_or_the_same_columns_in_another_order_is_not_opened() {
    for damage in [
        format!("{NEW_NOTE}(id TEXT NOT NULL, text TEXT, PRIMARY KEY (id, text))"),
        format!("{NEW_NOTE}(id TEXT NOT NULL, text TEXT)"),
    ] {
        assert!(matches!(fault(&damage).1, SchemaFault::Key { .. }), "{damage}");
    }
    const PAIR: Table = Table { name: "pair", columns: &["a", "b"], key: &["a", "b"] };
    let pair = || Schema::new(vec![Version { tables: vec![PAIR], step: |c| c.execute_batch("CREATE TABLE pair(a TEXT NOT NULL, b TEXT NOT NULL, PRIMARY KEY (a, b))") }]).unwrap();
    let reordered = Db::with(&pair()).reopen("DROP TABLE pair; CREATE TABLE pair(a TEXT NOT NULL, b TEXT NOT NULL, PRIMARY KEY (b, a))", &pair()).1;
    assert!(matches!(reordered, Err(Error::Schema { fault: SchemaFault::Key { .. }, .. })), "{:?}", reordered.err());
}

#[test]
fn a_without_rowid_table_is_not_opened() {
    let damage = format!("{NEW_NOTE}(id TEXT NOT NULL PRIMARY KEY, text TEXT) WITHOUT ROWID");
    assert_eq!(fault(&damage), ("note".into(), SchemaFault::WithoutRowid));
}

#[test]
fn a_conflict_clause_other_than_abort_is_not_opened() {
    for (clause, policy) in [
        ("id TEXT NOT NULL PRIMARY KEY ON CONFLICT IGNORE, text TEXT", "IGNORE"),
        ("id TEXT NOT NULL PRIMARY KEY, text TEXT, UNIQUE (text) ON CONFLICT REPLACE", "REPLACE"),
        ("id TEXT NOT NULL PRIMARY KEY, text TEXT NOT NULL ON /* hidden */ CONFLICT -- here\n fail", "FAIL"),
    ] {
        assert_eq!(fault(&format!("{NEW_NOTE}({clause})")).1, SchemaFault::ConflictPolicy(policy.into()), "{clause}");
    }
    Db::new().reopen(&format!("{NEW_NOTE}(id TEXT NOT NULL PRIMARY KEY ON CONFLICT ABORT, text TEXT)"), &schema()).1.unwrap();
}

#[test]
fn quoted_words_in_a_default_or_constraint_name_are_not_conflict_clauses() {
    for declaration in [
        "text TEXT DEFAULT 'it''s ON CONFLICT IGNORE here'",
        r#"text TEXT CONSTRAINT "quoted "" ON CONFLICT FAIL here" CHECK (1)"#,
        "text TEXT CONSTRAINT `quoted `` ON CONFLICT FAIL here` CHECK (1)",
        "text TEXT CONSTRAINT [quoted ON CONFLICT FAIL here] CHECK (1)",
    ] {
        let sql = format!("{NEW_NOTE}(id TEXT NOT NULL PRIMARY KEY, {declaration})");
        Db::new().reopen(&sql, &schema()).1.unwrap();
    }
}

#[test]
fn what_the_rules_allow_opens() {
    Db::new()
        .reopen(
            "CREATE UNIQUE INDEX by_text ON note(text);
             CREATE INDEX plain ON note(text);
             CREATE TRIGGER on_note AFTER INSERT ON note BEGIN SELECT 1; END;
             CREATE TABLE local_a(x TEXT PRIMARY KEY ON CONFLICT REPLACE); CREATE TABLE local_b(y TEXT PRIMARY KEY REFERENCES local_a(x)) WITHOUT ROWID;",
            &schema(),
        )
        .1
        .unwrap();
}

const NOTE2: Table = Table { name: "note", columns: &["id", "text", "topic"], key: &["id"] };
const NOTE3: Table = Table { name: "note", columns: &["id", "text", "topic", "tag"], key: &["id"] };
fn add_topic(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("ALTER TABLE note ADD COLUMN topic TEXT; UPDATE note SET topic = 'from ' || text;")
}
fn add_tag(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("ALTER TABLE note ADD COLUMN tag TEXT; UPDATE note SET tag = upper(topic);")
}
/// Adds another column than the one version 3 registers.
fn bad_tag(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("ALTER TABLE note ADD COLUMN label TEXT;")
}
fn two() -> Schema {
    Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create_v1 }, Version { tables: vec![NOTE2, COUNTER], step: add_topic }]).unwrap()
}
fn three(third: fn(&Connection) -> rusqlite::Result<()>) -> Schema {
    Schema::new(vec![
        Version { tables: vec![NOTE, COUNTER], step: create_v1 },
        Version { tables: vec![NOTE2, COUNTER], step: add_topic },
        Version { tables: vec![NOTE3, COUNTER], step: third },
    ])
    .unwrap()
}

#[test]
fn a_migration_of_two_steps_runs_both_in_order() {
    let a = Db::new();
    a.sql("INSERT INTO note VALUES ('n1', 'one')").unwrap();
    let (_dir, s) = a.reopen("", &three(add_tag));
    let s = s.unwrap();
    assert_eq!(s.schema_version(), 3);
    let tag: String = s.read_handle().reader().unwrap().query_row("SELECT tag FROM note", [], |r| r.get(0)).unwrap();
    assert_eq!(tag, "FROM ONE");
}

#[test]
fn a_failure_in_a_later_step_keeps_the_earlier_ones_and_refuses_to_open() {
    let a = Db::new();
    a.sql("INSERT INTO note VALUES ('n1', 'one')").unwrap();
    let (dir, s) = a.reopen("", &three(bad_tag));
    assert!(matches!(s, Err(Error::Schema { fault: SchemaFault::Columns { .. }, .. })), "{:?}", s.err());
    // At version 2, as the step before left it.
    let s = Sqlite::open(&db(dir.path()), &two()).unwrap();
    assert_eq!(s.schema_version(), 2);
    let topic: String = s.read_handle().reader().unwrap().query_row("SELECT topic FROM note", [], |r| r.get(0)).unwrap();
    assert_eq!(topic, "from one");
}

#[test]
fn a_damaged_older_database_is_refused_before_any_step_runs() {
    fn counted(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("ALTER TABLE note ADD COLUMN topic TEXT; CREATE TABLE ran(x);")
    }
    let two = Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create_v1 }, Version { tables: vec![NOTE2, COUNTER], step: counted }]).unwrap();
    let (dir, s) = Db::new().reopen("ALTER TABLE counter ADD COLUMN extra TEXT", &two);
    assert!(matches!(s, Err(Error::Schema { ref table, fault: SchemaFault::Columns { .. } }) if table == "counter"), "{:?}", s.err());
    let ran: i64 = Connection::open(db(dir.path())).unwrap().query_row("SELECT count(*) FROM sqlite_master WHERE name = 'ran'", [], |r| r.get(0)).unwrap();
    assert_eq!(ran, 0, "the step of version 2 did not run");
}

#[test]
fn a_newer_database_is_not_opened() {
    let Db { dir, b } = Db::with(&three(add_tag));
    drop(b);
    assert!(matches!(Sqlite::open(&db(dir.path()), &schema()), Err(Error::SchemaTooNew { stored: 3, known: 1 })));
}

#[test]
fn a_schema_version_the_store_did_not_write_is_an_error_not_a_panic() {
    for bad in ["-1", "0", "abc", "1.5"] {
        let (_dir, r) = Db::new().reopen(&format!("UPDATE meta SET value = '{bad}' WHERE key = 'schema_version'"), &schema());
        assert!(matches!(r, Err(Error::BadMeta("schema_version"))), "{bad}: {:?}", r.err());
    }
    // Opening never panics on it.
    let r = catch_unwind(AssertUnwindSafe(|| Db::new().reopen("UPDATE meta SET value = '-7' WHERE key = 'schema_version'", &schema()).1.is_err()));
    assert!(matches!(r, Ok(true)));
}

#[test]
fn a_second_write_connection_is_refused_and_a_reader_cannot_write() {
    let a = Db::new();
    assert!(matches!(Sqlite::open(&a.path(), &schema()), Err(Error::WriterHeld)));
    let r = a.b.read_handle().reader().unwrap();
    assert!(r.execute("INSERT INTO note VALUES ('n1', 'x')", []).is_err());
    // Closed, the database opens again.
    let (_dir, again) = a.reopen("", &schema());
    again.unwrap();
}

#[test]
fn a_registry_that_breaks_the_rules_is_refused() {
    let v = |t: Table| Schema::new(vec![Version { tables: vec![t], step: create_v1 }]);
    for t in [
        Table { name: "note", columns: &["id", "text"], key: &[] },
        Table { name: "note", columns: &["id", "text"], key: &["nope"] },
        Table { name: "meta", columns: &["key", "value"], key: &["key"] },
        Table { name: "sqlite_note", columns: &["id", "text"], key: &["id"] },
        Table { name: "no te", columns: &["id", "text"], key: &["id"] },
        Table { name: "note", columns: &["id", "te\"xt"], key: &["id"] },
    ] {
        assert!(matches!(v(t), Err(Error::Registry(_))), "{t:?}");
    }
    assert!(matches!(Schema::new(vec![Version { tables: vec![NOTE, NOTE], step: create_v1 }]), Err(Error::Registry(_))));
    assert!(matches!(Schema::new(vec![]), Err(Error::Registry(_))));
}
