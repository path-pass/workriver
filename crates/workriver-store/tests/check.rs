//! README 9.1 item 3 and data.md 5.2: one check at a local write and at an apply. A refused
//! changeset changes nothing at all.

mod common;

use common::bytes::{self, V};
use common::*;
use workriver_store::rusqlite::{self, Connection};
use workriver_store::{ChangeFault, ConflictKind, EnvelopeFault, Error, Places, Schema, SchemaFault, Streams, Table, Version};

fn change_fault<T: std::fmt::Debug>(r: Result<T, Error>) -> ChangeFault {
    match r {
        Err(Error::Change { fault, .. }) => fault,
        other => panic!("not refused by the check: {other:?}"),
    }
}

/// B with one note of P, `n1` = 'one', at seq 1.
fn with_n1() -> Machine {
    let b = Machine::new(B);
    b.apply(&forged(&P, 1, None, changeset_of(NOTE_DDL, "INSERT INTO note VALUES ('n1', 'hub', 'one')"))).unwrap();
    b
}

fn next(b: &Machine, changeset: Vec<u8>) -> Result<workriver_store::Applied, Error> {
    let prev = b.progress(&P).map(|p| p.mark.id);
    b.apply(&forged(&P, b.seq(&P) + 1, prev, changeset))
}

#[test]
fn a_local_delete_owner_change_or_key_change_is_refused() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    a.sql(&P, "INSERT INTO counter VALUES ('ord', 'hub', 1)").unwrap();
    for (sql, want) in [
        ("DELETE FROM note WHERE id = 'n1'", &[ChangeFault::Delete][..]),
        (&*format!("UPDATE note SET owner = '{A}' WHERE id = 'n1'"), &[ChangeFault::OwnerChanged]),
        // A changed key is captured as a delete and an insert, in either order; an owner in
        // the key, so the insert is another owner's.
        ("UPDATE note SET id = 'n9' WHERE id = 'n1'", &[ChangeFault::Delete]),
        (&*format!("UPDATE counter SET owner = '{A}' WHERE name = 'ord'"), &[ChangeFault::Delete, ChangeFault::NotOwned]),
    ] {
        let got = change_fault(a.sql(&P, sql));
        assert!(want.contains(&got), "{sql}: {got:?}");
    }
    // An update of a row of another stream.
    assert_eq!(change_fault(a.sql(&m(A), "UPDATE note SET text = 'x' WHERE id = 'n1'")), ChangeFault::NotOwned);
    assert_eq!(a.notes(), vec![("n1".into(), "hub".into(), Some("one".into()))]);
    assert_eq!(a.seq(&P), 2);
    assert_eq!(a.seq(&m(A)), 0);
}

#[test]
fn a_received_delete_is_refused_whole_also_beside_a_good_insert() {
    let b = with_n1();
    let delete = changeset_of(&format!("{NOTE_DDL} INSERT INTO note VALUES ('n1', 'hub', 'one');"), "DELETE FROM note");
    assert_eq!(change_fault(next(&b, delete)), ChangeFault::Delete);
    let mixed = changeset_of(&format!("{NOTE_DDL} INSERT INTO note VALUES ('n1', 'hub', 'one');"), "INSERT INTO note VALUES ('n2', 'hub', 'good'); DELETE FROM note WHERE id = 'n1';");
    assert_eq!(change_fault(next(&b, mixed)), ChangeFault::Delete);
    assert_eq!(b.notes(), vec![("n1".into(), "hub".into(), Some("one".into()))]);
    assert_eq!(b.seq(&P), 1);
}

#[test]
fn a_received_owner_or_key_change_or_row_of_another_owner_is_refused_whole() {
    let b = with_n1();
    let owner = changeset_of(&format!("{NOTE_DDL} INSERT INTO note VALUES ('n1', 'hub', 'one');"), &format!("UPDATE note SET owner = '{A}'"));
    assert_eq!(change_fault(next(&b, owner)), ChangeFault::OwnerChanged);
    // An update that carries a new key: the session never makes one; written by hand.
    let mut key = bytes::header("note", &[1, 0, 0]);
    bytes::update(&mut key, &[V::T("n1"), V::U, V::T("one")], &[V::T("n9"), V::U, V::T("two")]);
    assert_eq!(change_fault(next(&b, key)), ChangeFault::KeyChanged);
    let mixed = changeset_of(NOTE_DDL, &format!("INSERT INTO note VALUES ('n2', 'hub', 'good'); INSERT INTO note VALUES ('n3', '{A}', 'bad');"));
    assert_eq!(change_fault(next(&b, mixed)), ChangeFault::NotOwned);
    assert_eq!(b.notes().len(), 1);
    assert_eq!(b.seq(&P), 1);
}

#[test]
fn an_updates_owner_is_read_from_the_table() {
    // The update carries no owner (the column did not change); only the row here says that
    // it is the project stream's, not machine A's.
    let b = with_n1();
    let update = changeset_of(&format!("{NOTE_DDL} INSERT INTO note VALUES ('n1', 'hub', 'one');"), "UPDATE note SET text = 'taken'");
    assert_eq!(change_fault(b.apply(&forged(&m(A), 1, None, update))), ChangeFault::NotOwned);
    assert_eq!(b.notes()[0].2.as_deref(), Some("one"));
    assert_eq!(b.seq(&m(A)), 0);
}

#[test]
fn an_update_of_a_row_that_is_not_here_conflicts() {
    let b = with_n1();
    let update = changeset_of(&format!("{NOTE_DDL} INSERT INTO note VALUES ('n7', 'hub', 'one');"), "UPDATE note SET text = 'two'");
    assert!(matches!(next(&b, update), Err(Error::Conflict { kind: ConflictKind::NotFound, .. })));
    assert_eq!(b.seq(&P), 1);
}

#[test]
fn a_patchset_or_an_update_without_its_old_values_is_refused() {
    // The finding, shown: B's row was edited; a patchset of the update 'one' -> 'two'
    // carries no old value and would overwrite 'edited here' with no conflict.
    let b = with_n1();
    b.raw().execute_batch("UPDATE note SET text = 'edited here' WHERE id = 'n1'").unwrap();
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(&format!("{NOTE_DDL} INSERT INTO note VALUES ('n1', 'hub', 'one');")).unwrap();
    let mut s = rusqlite::session::Session::new(&c).unwrap();
    s.attach(None::<&str>).unwrap();
    c.execute_batch("UPDATE note SET text = 'two'").unwrap();
    let mut patch = Vec::new();
    s.patchset_strm(&mut patch).unwrap();
    assert!(matches!(next(&b, patch), Err(Error::Envelope(EnvelopeFault::Patchset))));
    // The same, dressed as a changeset.
    let mut dressed = bytes::header("note", &[1, 0, 0]);
    bytes::update(&mut dressed, &[V::T("n1"), V::U, V::U], &[V::U, V::U, V::T("two")]);
    assert_eq!(change_fault(next(&b, dressed)), ChangeFault::MissingValue);
    // An update without the old value of its key.
    let mut keyless = bytes::header("note", &[1, 0, 0]);
    bytes::update(&mut keyless, &[V::U, V::U, V::T("one")], &[V::U, V::U, V::T("two")]);
    assert_eq!(change_fault(next(&b, keyless)), ChangeFault::MissingValue);
    assert_eq!(b.notes()[0].2.as_deref(), Some("edited here"));
    assert_eq!(b.seq(&P), 1);
}

#[test]
fn an_insert_without_a_value_for_every_column_is_refused() {
    let b = Machine::new(B);
    let mut cs = bytes::header("note", &[1, 0, 0]);
    bytes::insert(&mut cs, &[V::T("n1"), V::T("hub"), V::U]);
    assert_eq!(change_fault(b.apply(&forged(&P, 1, None, cs))), ChangeFault::MissingValue);
    // An explicit NULL is a value.
    let mut cs = bytes::header("note", &[1, 0, 0]);
    bytes::insert(&mut cs, &[V::T("n1"), V::T("hub"), V::N]);
    b.apply(&forged(&P, 1, None, cs)).unwrap();
    assert_eq!(b.notes(), vec![("n1".into(), "hub".into(), None)]);
}

#[test]
fn an_increment_that_changes_nothing_is_refused() {
    let b = Machine::new(B);
    assert!(matches!(b.apply(&forged(&P, 1, None, Vec::new())), Err(Error::Envelope(EnvelopeFault::NoChange))));
    let header_only = bytes::header("note", &[1, 0, 0]);
    assert!(matches!(b.apply(&forged(&P, 1, None, header_only)), Err(Error::Envelope(EnvelopeFault::NoChange))));
    assert_eq!(b.progress(&P), None);
}

#[test]
fn a_composite_key_passes_the_key_flag_is_a_place() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.sql(&P, "INSERT INTO counter VALUES ('ord', 'hub', 1)").unwrap();
    a.sql(&P, "UPDATE counter SET next = 2 WHERE name = 'ord'").unwrap();
    assert_eq!(header_key(&a.packets(&P, 0)[0].changeset), [1, 2, 0], "the header holds places, not flags");
    carry(&a, &b, &P).unwrap();
    assert_eq!(b.counters(), vec![("ord".into(), "hub".into(), 2)]);
}

#[test]
fn an_incoming_change_of_another_shape_is_refused() {
    let b = Machine::new(B);
    for (setup, change) in [
        // The same columns keyed in another order: non-zero flags would match, places do not.
        ("CREATE TABLE counter(name TEXT NOT NULL, owner TEXT NOT NULL, next INTEGER NOT NULL, PRIMARY KEY (owner, name));", "INSERT INTO counter VALUES ('ord', 'hub', 1)"),
        ("CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL);", "INSERT INTO note VALUES ('n1', 'hub')"),
        ("CREATE TABLE note(id TEXT NOT NULL, owner TEXT NOT NULL, text TEXT NOT NULL PRIMARY KEY);", "INSERT INTO note VALUES ('n1', 'hub', 'x')"),
    ] {
        assert_eq!(change_fault(b.apply(&forged(&P, 1, None, changeset_of(setup, change)))), ChangeFault::Shape, "{setup}");
    }
    let local = changeset_of("CREATE TABLE packet(stream TEXT NOT NULL, seq INTEGER NOT NULL, owner TEXT, PRIMARY KEY (stream, seq));", "INSERT INTO packet VALUES ('P', 9, 'hub')");
    assert_eq!(change_fault(b.apply(&forged(&P, 1, None, local))), ChangeFault::NotSynced);
    assert_eq!(b.seq(&P), 0);
}

#[test]
fn an_unknown_table_name_from_a_peer_is_shown_bounded_and_escaped() {
    let b = Machine::new(B);
    let name: &'static str = Box::leak(format!("evil\u{1b}[31m{}", "x".repeat(500)).into_boxed_str());
    let mut cs = bytes::header(name, &[1, 0, 0]);
    bytes::insert(&mut cs, &[V::T("n1"), V::T("hub"), V::N]);
    let e = b.apply(&forged(&P, 1, None, cs)).unwrap_err();
    assert!(matches!(e, Error::Change { fault: ChangeFault::NotSynced, .. }));
    let shown = e.to_string();
    assert!(shown.len() < 200 && !shown.contains('\u{1b}'), "{shown:?}");
}

#[test]
fn a_row_in_the_wrong_kind_of_stream_is_refused() {
    const INTENT: Table = Table { name: "intent", columns: &["id", "owner", "title"], key: &["id"], streams: Streams::Project, places: Places::Anywhere };
    const TEAM: Table = Table { name: "team", columns: &["id", "owner", "state"], key: &["id"], streams: Streams::Machine, places: Places::Anywhere };
    fn create(c: &Connection) -> rusqlite::Result<()> {
        c.execute_batch(
            "CREATE TABLE intent(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, title TEXT);
             CREATE TABLE team(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, state TEXT);",
        )
    }
    let schema = Schema::new(vec![Version { tables: vec![INTENT, TEAM], step: create }]).unwrap();
    let a = Machine::with(A, &schema);
    assert_eq!(change_fault(a.sql(&m(A), &format!("INSERT INTO intent VALUES ('i1', '{A}', 'x')"))), ChangeFault::WrongStream);
    assert_eq!(change_fault(a.sql(&P, "INSERT INTO team VALUES ('t1', 'hub', 'working')")), ChangeFault::WrongStream);
    a.sql(&P, "INSERT INTO intent VALUES ('i1', 'hub', 'x')").unwrap();
    a.sql(&m(A), &format!("INSERT INTO team VALUES ('t1', '{A}', 'working')")).unwrap();
    // And received.
    let b = Machine::with(B, &schema);
    let team_in_p = changeset_of("CREATE TABLE team(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, state TEXT);", "INSERT INTO team VALUES ('t2', 'hub', 'x')");
    assert_eq!(change_fault(b.apply(&forged(&P, 1, None, team_in_p))), ChangeFault::WrongStream);
}

#[test]
fn a_missing_narrower_or_generated_real_table_is_refused_at_apply_not_skipped() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let p = a.packets(&P, 0).remove(0);
    // The damage is done while the store is open, behind its back.
    for (damage, want) in [
        ("DROP TABLE note", "Missing"),
        ("DROP TABLE note; CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL);", "Columns"),
        ("ALTER TABLE note ADD COLUMN len INTEGER GENERATED ALWAYS AS (length(text)) VIRTUAL", "Hidden"),
    ] {
        let b = Machine::new(B);
        b.raw().execute_batch(damage).unwrap();
        let r = b.apply(&p);
        assert!(matches!(&r, Err(Error::Schema { fault, .. }) if format!("{fault:?}").starts_with(want)), "{damage}: {r:?}");
        assert_eq!(b.seq(&P), 0);
    }
    // And at a local write: the real table changed under the store is refused at the commit.
    a.raw().execute_batch("ALTER TABLE note ADD COLUMN extra TEXT").unwrap();
    assert!(matches!(a.note(&P, "n2", "two"), Err(Error::Schema { fault: SchemaFault::Columns { .. }, .. })));
    assert_eq!(a.seq(&P), 1);
}

#[test]
fn two_writers_with_a_unique_index_that_contains_the_owner_never_stop_each_other() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    let h = Machine::new(H);
    for x in [&a, &b, &h] {
        x.raw().execute_batch("CREATE UNIQUE INDEX by_text ON note(text, owner)").unwrap();
    }
    a.note(&m(A), "a1", "same text").unwrap();
    b.note(&m(B), "b1", "same text").unwrap();
    carry(&a, &h, &m(A)).unwrap();
    carry(&b, &h, &m(B)).unwrap();
    assert_eq!(h.notes().len(), 2);
}

/// The key places of the first table header of a changeset.
fn header_key(changeset: &[u8]) -> Vec<u8> {
    use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
    let mut input: &[u8] = changeset;
    let input: &mut dyn std::io::Read = &mut input;
    let mut it = rusqlite::session::ChangesetIter::start_strm(&input).unwrap();
    it.next().unwrap().unwrap().pk().unwrap().to_vec()
}
