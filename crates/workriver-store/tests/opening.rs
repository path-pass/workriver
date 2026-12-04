//! README 9.1 item 2 and data.md 4.8: the store refuses to open a database whose real schema
//! breaks the registry or the rules; the same check runs before and after each migration
//! step. The registry itself, the machine id and `meta` are checked too.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use common::*;
use workriver_store::rusqlite::{self, Connection};
use workriver_store::{Error, MachineId, Places, Schema, SchemaFault, Store, Stream, Streams, Table, Version};

/// Makes a good database, damages it behind the store's back, and opens it again.
fn fault(damage: &str) -> (String, SchemaFault) {
    match Machine::new(A).reopen(damage, &schema()).1 {
        Err(Error::Schema { table, fault }) => (table, fault),
        other => panic!("{damage}: opened or refused for another reason: {:?}", other.err()),
    }
}

const NEW_NOTE: &str = "DROP TABLE note; CREATE TABLE note";

#[test]
fn a_missing_table_or_one_named_in_another_case_is_not_opened() {
    assert_eq!(fault("DROP TABLE note"), ("note".into(), SchemaFault::Missing));
    let upper = "DROP TABLE note; CREATE TABLE NOTE(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT)";
    assert_eq!(fault(upper).1, SchemaFault::Missing);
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
fn another_key_none_or_the_same_columns_in_another_order_is_not_opened() {
    for damage in [
        format!("{NEW_NOTE}(id TEXT NOT NULL, owner TEXT NOT NULL, text TEXT, PRIMARY KEY (id, owner))"),
        // No key: the session extension would capture nothing of it, and say nothing.
        format!("{NEW_NOTE}(id TEXT NOT NULL, owner TEXT NOT NULL, text TEXT)"),
        "DROP TABLE counter; CREATE TABLE counter(name TEXT NOT NULL, owner TEXT NOT NULL, next INTEGER NOT NULL, PRIMARY KEY (owner, name))".to_string(),
    ] {
        assert!(matches!(fault(&damage).1, SchemaFault::Key { .. }), "{damage}");
    }
}

#[test]
fn a_generated_column_is_not_opened_also_when_registered() {
    // Registered as a column: the session extension does not carry it.
    const GEN: Table = Table { name: "note", columns: &["id", "owner", "text", "len"], key: &["id"], streams: Streams::Either, places: Places::Anywhere };
    fn step(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT, len INTEGER GENERATED ALWAYS AS (length(text)) STORED)")
    }
    let schema = Schema::new(vec![Version { tables: vec![GEN], step }]).unwrap();
    let d = tempfile::TempDir::new().unwrap();
    let r = Store::open(&db(d.path()), &mid(A), &schema);
    assert!(matches!(r, Err(Error::Schema { fault: SchemaFault::Hidden(ref c), .. }) if c == "len"), "{:?}", r.err());
    // Not registered: still there for SQLite, so refused too.
    assert!(matches!(fault("ALTER TABLE note ADD COLUMN len INTEGER GENERATED ALWAYS AS (length(text)) VIRTUAL").1, SchemaFault::Hidden(_)));
}

#[test]
fn a_nullable_key_or_owner_column_is_not_opened() {
    let damage = format!("{NEW_NOTE}(id TEXT PRIMARY KEY, owner TEXT NOT NULL, text TEXT)");
    assert_eq!(fault(&damage).1, SchemaFault::Nullable("id".into()));
    let damage = format!("{NEW_NOTE}(id TEXT NOT NULL PRIMARY KEY, owner TEXT, text TEXT)");
    assert_eq!(fault(&damage).1, SchemaFault::Nullable("owner".into()));
}

#[test]
fn a_conflict_clause_other_than_abort_is_not_opened() {
    for (clause, policy) in [
        ("id TEXT NOT NULL PRIMARY KEY ON CONFLICT IGNORE, owner TEXT NOT NULL, text TEXT", "IGNORE"),
        ("id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT, UNIQUE (text, owner) ON CONFLICT REPLACE", "REPLACE"),
        ("id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL ON /* hidden */ CONFLICT -- here\n fail, text TEXT", "FAIL"),
    ] {
        assert_eq!(fault(&format!("{NEW_NOTE}({clause})")).1, SchemaFault::ConflictPolicy(policy.into()), "{clause}");
    }
    Machine::new(A).reopen(&format!("{NEW_NOTE}(id TEXT NOT NULL PRIMARY KEY ON CONFLICT ABORT, owner TEXT NOT NULL, text TEXT)"), &schema()).1.unwrap();
}

#[test]
fn quoted_words_in_a_default_or_constraint_name_are_not_conflict_clauses() {
    for declaration in [
        "text TEXT DEFAULT 'it''s ON CONFLICT IGNORE here'",
        r#"text TEXT CONSTRAINT "quoted "" ON CONFLICT FAIL here" CHECK (1)"#,
        "text TEXT CONSTRAINT `quoted `` ON CONFLICT FAIL here` CHECK (1)",
        "text TEXT CONSTRAINT [quoted ON CONFLICT FAIL here] CHECK (1)",
    ] {
        let sql = format!("{NEW_NOTE}(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, {declaration})");
        Machine::new(A).reopen(&sql, &schema()).1.unwrap();
    }
}

#[test]
fn a_foreign_key_from_or_to_a_synced_table_is_not_opened() {
    let from = format!("{NEW_NOTE}(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT REFERENCES counter(name))");
    assert_eq!(fault(&from), ("note".into(), SchemaFault::ForeignKey));
    assert_eq!(fault("CREATE TABLE local_thing(x TEXT REFERENCES note(id))"), ("note".into(), SchemaFault::ForeignKey));
}

#[test]
fn a_trigger_is_not_opened() {
    assert_eq!(fault("CREATE TRIGGER t AFTER INSERT ON note BEGIN SELECT 1; END").1, SchemaFault::Trigger("t".into()));
}

#[test]
fn a_temporary_trigger_on_a_synced_table_is_not_opened() {
    fn step(c: &Connection) -> rusqlite::Result<()> {
        create_v1(c)?;
        c.execute_batch(
            "ATTACH ':memory:' AS staging;
             CREATE TABLE staging.note(id TEXT);
             CREATE TEMP TRIGGER staged AFTER INSERT ON staging.note BEGIN SELECT 1; END;
             CREATE TEMP TRIGGER observed AFTER INSERT ON main.note BEGIN SELECT 1; END",
        )
    }
    let schema = Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step }]).unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    let result = Store::open(&db(dir.path()), &mid(A), &schema);
    assert!(matches!(result, Err(Error::Schema { fault: SchemaFault::Trigger(ref t), .. }) if t == "observed"), "{:?}", result.err());
}

#[test]
fn a_temporary_trigger_on_an_attached_table_named_like_a_synced_table_opens() {
    fn step(c: &Connection) -> rusqlite::Result<()> {
        create_v1(c)?;
        c.execute_batch(
            "ATTACH ':memory:' AS staging;
             CREATE TABLE staging.note(id TEXT);
             CREATE TEMP TRIGGER observed AFTER INSERT ON staging.note BEGIN SELECT 1; END",
        )
    }
    let schema = Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step }]).unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    Store::open(&db(dir.path()), &mid(A), &schema).unwrap();
}

#[test]
fn an_integer_primary_key_must_also_be_scoped() {
    const LINE: Table = Table { name: "line", columns: &["ordinal", "owner"], key: &["ordinal"], streams: Streams::Either, places: Places::Anywhere };
    fn step(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("CREATE TABLE line(ordinal INTEGER PRIMARY KEY NOT NULL, owner TEXT NOT NULL)")
    }
    let schema = Schema::new(vec![Version { tables: vec![LINE], step }]).unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    let result = Store::open(&db(dir.path()), &mid(A), &schema);
    assert!(matches!(result, Err(Error::Schema { fault: SchemaFault::UnscopedUnique(_), .. })), "{:?}", result.err());
}

#[test]
fn a_unique_index_that_couples_two_writers_is_not_opened() {
    assert_eq!(fault("CREATE UNIQUE INDEX by_text ON note(text)").1, SchemaFault::UnscopedUnique("by_text".into()));
    assert_eq!(fault("CREATE UNIQUE INDEX by_lower ON note(owner, lower(text))").1, SchemaFault::ExpressionKey("by_lower".into()));
    assert_eq!(fault("CREATE UNIQUE INDEX by_text ON note(text, owner COLLATE NOCASE)").1, SchemaFault::Collation("by_text".into()));
    assert_eq!(fault("CREATE UNIQUE INDEX by_id ON note(id COLLATE NOCASE)").1, SchemaFault::Collation("by_id".into()));
    let nocase = "DROP TABLE counter; CREATE TABLE counter(name TEXT NOT NULL, owner TEXT NOT NULL COLLATE NOCASE, next INTEGER NOT NULL, PRIMARY KEY (name, owner))";
    assert!(matches!(fault(nocase), (t, SchemaFault::Collation(_)) if t == "counter"));
}

#[test]
fn what_the_rules_allow_opens() {
    Machine::new(A)
        .reopen(
            "CREATE UNIQUE INDEX by_text ON note(text, owner);
             CREATE INDEX plain ON note(text);
             CREATE TABLE local_a(x TEXT PRIMARY KEY ON CONFLICT REPLACE); CREATE TABLE local_b(y TEXT REFERENCES local_a(x));
             CREATE TRIGGER local_t AFTER INSERT ON local_a BEGIN SELECT 1; END;",
            &schema(),
        )
        .1
        .unwrap();
}

const NOTE2: Table = Table { name: "note", columns: &["id", "owner", "text", "topic"], key: &["id"], streams: Streams::Either, places: Places::Anywhere };
const NOTE3: Table = Table { name: "note", columns: &["id", "owner", "text", "topic", "tag"], key: &["id"], streams: Streams::Either, places: Places::Anywhere };
fn add_topic(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("ALTER TABLE note ADD COLUMN topic TEXT; UPDATE note SET topic = 'from ' || text;")
}
fn add_tag(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("ALTER TABLE note ADD COLUMN tag TEXT; UPDATE note SET tag = upper(topic);")
}
fn bad_tag(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("ALTER TABLE note ADD COLUMN tag TEXT; CREATE UNIQUE INDEX by_tag ON note(tag);")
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
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let (_dir, s) = a.reopen("", &three(add_tag));
    let s = s.unwrap();
    assert_eq!(s.schema_version(), 3);
    let tag: String = s.read_handle().reader().unwrap().query_row("SELECT tag FROM note", [], |r| r.get(0)).unwrap();
    assert_eq!(tag, "FROM ONE");
}

#[test]
fn a_failure_in_a_later_step_keeps_the_earlier_ones_and_refuses_to_open() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let (dir, s) = a.reopen("", &three(bad_tag));
    assert!(matches!(s, Err(Error::Schema { fault: SchemaFault::UnscopedUnique(_), .. })), "{:?}", s.err());
    // At version 2, as the step before left it.
    let two = Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create_v1 }, Version { tables: vec![NOTE2, COUNTER], step: add_topic }]).unwrap();
    let s = Store::open(&db(dir.path()), &mid(A), &two).unwrap();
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
    let (dir, s) = Machine::new(A).reopen("CREATE TRIGGER t AFTER INSERT ON note BEGIN SELECT 1; END", &two);
    assert!(matches!(s, Err(Error::Schema { fault: SchemaFault::Trigger(_), .. })));
    let ran: i64 = Connection::open(db(dir.path())).unwrap().query_row("SELECT count(*) FROM sqlite_master WHERE name = 'ran'", [], |r| r.get(0)).unwrap();
    assert_eq!(ran, 0, "the step of version 2 did not run");
}

#[test]
fn a_newer_database_and_another_machines_database_are_not_opened() {
    let a = Machine::with(A, &three(add_tag));
    let Machine { dir, store } = a;
    drop(store);
    assert!(matches!(Store::open(&db(dir.path()), &mid(A), &schema()), Err(Error::SchemaTooNew { stored: 3, known: 1 })));
    assert!(matches!(Store::open(&db(dir.path()), &mid(B), &three(add_tag)), Err(Error::WrongMachine { .. })));
}

#[test]
fn a_schema_version_the_store_did_not_write_is_an_error_not_a_panic() {
    for bad in ["-1", "0", "abc", "1.5"] {
        let (_dir, r) = Machine::new(A).reopen(&format!("UPDATE meta SET value = '{bad}' WHERE key = 'schema_version'"), &schema());
        assert!(matches!(r, Err(Error::BadMeta("schema_version"))), "{bad}: {:?}", r.err());
    }
    // Opening never panics on it.
    let r = catch_unwind(AssertUnwindSafe(|| Machine::new(A).reopen("UPDATE meta SET value = '-7' WHERE key = 'schema_version'", &schema()).1.is_err()));
    assert!(matches!(r, Ok(true)));
}

#[test]
fn a_machine_id_is_a_lower_case_uuid_and_a_stream_name_is_p_or_one() {
    for id in ["", "hub", "P", "A", "0193A000-0000-7000-8000-00000000000A", "0193a000000070008000000000000000000a"] {
        assert!(matches!(MachineId::parse(id).map_err(Error::from), Err(Error::BadMachineId(_))), "{id:?}");
        if id != "P" {
            assert!(matches!(Stream::from_name(id), Err(Error::BadMachineId(_))), "{id:?}");
        }
    }
    assert_eq!(Stream::from_name("P").unwrap(), P);
    assert_eq!(P.owner(), "hub");
    let a = Stream::from_name(A).unwrap();
    assert_eq!((a.name(), a.owner(), a.is_project()), (A, A, false));
    assert_eq!(a, m(A));
}

#[test]
fn a_registry_that_breaks_the_rules_is_refused() {
    let v = |t: Table| Schema::new(vec![Version { tables: vec![t], step: create_v1 }]);
    for t in [
        Table { name: "note", columns: &["id", "text"], key: &["id"], streams: Streams::Either, places: Places::Anywhere },
        Table { name: "note", columns: &["id", "owner"], key: &[], streams: Streams::Either, places: Places::Anywhere },
        Table { name: "note", columns: &["id", "owner"], key: &["nope"], streams: Streams::Either, places: Places::Anywhere },
        Table { name: "packet", columns: &["id", "owner"], key: &["id"], streams: Streams::Either, places: Places::Anywhere },
        Table { name: "no te", columns: &["id", "owner"], key: &["id"], streams: Streams::Either, places: Places::Anywhere },
        Table { name: "note", columns: &["id", "owner", "te\"xt"], key: &["id"], streams: Streams::Either, places: Places::Anywhere },
    ] {
        assert!(matches!(v(t), Err(Error::Registry(_))), "{t:?}");
    }
    assert!(matches!(Schema::new(vec![Version { tables: vec![NOTE, NOTE], step: create_v1 }]), Err(Error::Registry(_))));
    assert!(matches!(Schema::new(vec![]), Err(Error::Registry(_))));
    // A key that is neither the id nor contains the owner is refused when the table is seen.
    const LOOSE: Table = Table { name: "counter", columns: &["name", "owner", "next"], key: &["name"], streams: Streams::Either, places: Places::Anywhere };
    fn loose(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch("CREATE TABLE counter(name TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, next INTEGER NOT NULL)")
    }
    let d = tempfile::TempDir::new().unwrap();
    let r = Store::open(&db(d.path()), &mid(A), &Schema::new(vec![Version { tables: vec![LOOSE], step: loose }]).unwrap());
    assert!(matches!(r, Err(Error::Schema { fault: SchemaFault::UnscopedUnique(_), .. })), "{:?}", r.err());
}
