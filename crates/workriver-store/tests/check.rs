//! README 9.1 item 3 and data.md 5.2: one check at a local write and at an apply. A refused
//! changeset changes nothing at all.

mod common;

use common::*;
use rusqlite::session::ConflictAction;
use workriver_store::{ChangeFault, Error, SchemaFault};

fn change_fault<T: std::fmt::Debug>(r: Result<T, Error>) -> ChangeFault {
    match r {
        Err(Error::Change { fault, .. }) => fault,
        other => panic!("not refused by the check: {other:?}"),
    }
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
fn a_received_delete_is_refused_whole() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.note(&P, "n1", "one").unwrap();
    carry(&a, &b, &P).unwrap();
    let first = a.store.packets_after(&P, 0).unwrap().unwrap().remove(0);
    let mut delete = Vec::new();
    rusqlite::session::invert_strm(&mut &first.changeset[..], &mut delete).unwrap();
    let r = b.apply(&forged(&P, 2, Some(first.id.clone()), delete));
    assert_eq!(change_fault(r), ChangeFault::Delete);
    assert_eq!(b.notes().len(), 1);
    assert_eq!(b.seq(&P), 1);
}

#[test]
fn a_received_owner_change_or_row_of_another_owner_is_refused_whole() {
    let b = Machine::new(B);
    // An update that changes the owner.
    let cs = changeset_of(&format!("{NOTE_DDL} INSERT INTO note VALUES ('n1', 'hub', 'one');"), &format!("UPDATE note SET owner = '{A}'"));
    let first = changeset_of(NOTE_DDL, "INSERT INTO note VALUES ('n1', 'hub', 'one')");
    b.apply(&forged(&P, 1, None, first)).unwrap();
    assert_eq!(change_fault(b.apply(&forged(&P, 2, Some("forged-1".into()), cs))), ChangeFault::OwnerChanged);
    // A packet with a good row and a row of another owner: neither is applied.
    let mixed = changeset_of(NOTE_DDL, &format!("INSERT INTO note VALUES ('n2', 'hub', 'good'); INSERT INTO note VALUES ('n3', '{A}', 'bad');"));
    assert_eq!(change_fault(b.apply(&forged(&P, 2, Some("forged-1".into()), mixed))), ChangeFault::NotOwned);
    assert_eq!(b.notes().len(), 1);
    assert_eq!(b.seq(&P), 1);
}

#[test]
fn an_updates_owner_is_read_from_the_table() {
    // The update carries no owner (the column did not change); only the row here says that
    // it is the project stream's, not machine A's.
    let b = Machine::new(B);
    b.apply(&forged(&P, 1, None, changeset_of(NOTE_DDL, "INSERT INTO note VALUES ('n1', 'hub', 'one')"))).unwrap();
    let update = changeset_of(&format!("{NOTE_DDL} INSERT INTO note VALUES ('n1', 'hub', 'one');"), "UPDATE note SET text = 'taken'");
    assert_eq!(change_fault(b.apply(&forged(&m(A), 1, None, update))), ChangeFault::NotOwned);
    assert_eq!(b.notes()[0].2.as_deref(), Some("one"));
    assert_eq!(b.seq(&m(A)), 0);
}

#[test]
fn a_composite_key_passes_the_key_flag_is_a_place() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.sql(&P, "INSERT INTO counter VALUES ('ord', 'hub', 1)").unwrap();
    a.sql(&P, "UPDATE counter SET next = 2 WHERE name = 'ord'").unwrap();
    let packets = a.store.packets_after(&P, 0).unwrap().unwrap();
    let pk = header_key(&packets[0].changeset);
    assert_eq!(pk, [1, 2, 0], "the header holds places, not flags");
    carry(&a, &b, &P).unwrap();
    assert_eq!(b.counters(), vec![("ord".into(), "hub".into(), 2)]);
}

#[test]
fn an_incoming_change_of_another_shape_is_refused() {
    let b = Machine::new(B);
    for (setup, change) in [
        // The same columns keyed in another order: non-zero flags would match, places do not.
        ("CREATE TABLE counter(name TEXT NOT NULL, owner TEXT NOT NULL, next INTEGER NOT NULL, PRIMARY KEY (owner, name));", "INSERT INTO counter VALUES ('ord', 'hub', 1)"),
        // Narrower.
        ("CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL);", "INSERT INTO note VALUES ('n1', 'hub')"),
        // Keyed by another column.
        ("CREATE TABLE note(id TEXT NOT NULL, owner TEXT NOT NULL, text TEXT NOT NULL PRIMARY KEY);", "INSERT INTO note VALUES ('n1', 'hub', 'x')"),
    ] {
        assert_eq!(change_fault(b.apply(&forged(&P, 1, None, changeset_of(setup, change)))), ChangeFault::Shape, "{setup}");
    }
    // A table that is not synced: the store's own.
    let local = changeset_of("CREATE TABLE packet(stream TEXT NOT NULL, seq INTEGER NOT NULL, owner TEXT, PRIMARY KEY (stream, seq));", "INSERT INTO packet VALUES ('P', 9, 'hub')");
    assert_eq!(change_fault(b.apply(&forged(&P, 1, None, local))), ChangeFault::NotSynced);
    assert_eq!(b.seq(&P), 0);
}

#[test]
fn a_missing_or_narrower_real_table_is_refused_not_skipped() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let p = a.store.packets_after(&P, 0).unwrap().unwrap().remove(0);
    // The damage is done while the store is open, behind its back.
    let b = Machine::new(B);
    b.raw().execute_batch("DROP TABLE note").unwrap();
    assert!(matches!(b.apply(&p), Err(Error::Schema { fault: SchemaFault::Missing, .. })));
    assert_eq!(b.seq(&P), 0);
    let c = Machine::new(H);
    c.raw().execute_batch("DROP TABLE note; CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL);").unwrap();
    assert!(matches!(c.apply(&p), Err(Error::Schema { fault: SchemaFault::Columns { .. }, .. })));
    // The control: the session extension alone skips the missing table and reports success.
    let e = rusqlite::Connection::open_in_memory().unwrap();
    let r = e.apply_strm(&mut &p.changeset[..], None::<fn(&str) -> bool>, |_, _| ConflictAction::SQLITE_CHANGESET_ABORT);
    assert!(r.is_ok());
    // And at a local write: the real table changed under the store is refused at the commit.
    a.raw().execute_batch("ALTER TABLE note ADD COLUMN extra TEXT").unwrap();
    assert!(matches!(a.note(&P, "n2", "two"), Err(Error::Schema { .. })));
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
    // The control: unscoped, the second stream stops at the first one's row. (The store
    // refuses to open such a database; the index is made behind its back.)
    let x = Machine::new(H);
    x.raw().execute_batch("CREATE UNIQUE INDEX by_text ON note(text)").unwrap();
    carry(&a, &x, &m(A)).unwrap();
    assert!(matches!(carry(&b, &x, &m(B)), Err(Error::Conflict { .. })));
}

/// The key places of the first table header of a changeset.
fn header_key(changeset: &[u8]) -> Vec<u8> {
    use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
    let mut input: &[u8] = changeset;
    let input: &mut dyn std::io::Read = &mut input;
    let mut it = rusqlite::session::ChangesetIter::start_strm(&input).unwrap();
    it.next().unwrap().unwrap().pk().unwrap().to_vec()
}
