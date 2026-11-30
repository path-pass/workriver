//! README 9.1 item 5 and data.md 5.4: the whole content of a stream.

mod common;

use common::*;
use workriver_store::{ChangeFault, Error, Replace, SchemaFault};

/// A and B with P carried, then A goes on so that B is behind; A no longer retains it.
fn behind() -> (Machine, Machine) {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.note(&P, "n1", "one").unwrap();
    carry(&a, &b, &P).unwrap();
    a.note(&P, "n2", "two").unwrap();
    a.sql(&P, "UPDATE note SET text = 'uno' WHERE id = 'n1'").unwrap();
    a.store.trim(&P, &[], 0).unwrap();
    assert!(a.store.packets_after(&P, b.seq(&P)).unwrap().is_none());
    (a, b)
}

#[test]
fn a_whole_content_replaces_one_owners_rows_and_increments_continue_from_its_watermark() {
    let (a, b) = behind();
    b.note(&m(B), "mine", "b's own").unwrap();
    b.raw().execute_batch("UPDATE note SET text = 'stale' WHERE id = 'n1'; INSERT INTO note VALUES ('extra', 'hub', 'x');").unwrap();
    let w = a.store.build_whole(&P).unwrap();
    assert_eq!(w.mark, a.store.progress(&P).unwrap().map(|p| p.mark));
    b.apply_whole(&w).unwrap();
    let hub: Vec<_> = b.notes().into_iter().filter(|n| n.1 == "hub").collect();
    assert_eq!(hub, a.notes());
    assert!(b.notes().iter().any(|n| n.0 == "mine"), "another owner's rows are untouched");
    assert_eq!(b.store.progress(&P).unwrap().unwrap().mark, a.store.progress(&P).unwrap().unwrap().mark);
    assert_eq!(b.packet_count(&P), 0, "the stream's packets here are dropped");
    a.note(&P, "n3", "three").unwrap();
    carry(&a, &b, &P).unwrap();
    assert_eq!(b.notes().into_iter().filter(|n| n.1 == "hub").collect::<Vec<_>>(), a.notes());
}

#[test]
fn a_whole_content_is_validated_before_anything_is_deleted() {
    let (a, b) = behind();
    let good = a.store.build_whole(&P).unwrap();
    let before = b.notes();
    let refused = |w: &workriver_store::Whole| {
        let r = b.apply_whole(w);
        assert_eq!(b.notes(), before);
        assert_eq!(b.seq(&P), 1);
        r.unwrap_err()
    };
    // An update in it.
    let mut update = good.clone();
    update.changeset = changeset_of(&format!("{NOTE_DDL} INSERT INTO note VALUES ('n1', 'hub', 'one');"), "UPDATE note SET text = 'uno'");
    assert!(matches!(refused(&update), Error::Change { fault: ChangeFault::NotInsert, .. }));
    // A row of another owner beside good ones.
    let mut foreign = good.clone();
    foreign.changeset = changeset_of(NOTE_DDL, &format!("INSERT INTO note VALUES ('n1', 'hub', 'uno'); INSERT INTO note VALUES ('z', '{A}', 'x');"));
    assert!(matches!(refused(&foreign), Error::Change { fault: ChangeFault::NotOwned, .. }));
    // Another shape.
    let mut narrow = good.clone();
    narrow.changeset = changeset_of("CREATE TABLE note(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL);", "INSERT INTO note VALUES ('n1', 'hub')");
    assert!(matches!(refused(&narrow), Error::Change { fault: ChangeFault::Shape, .. }));
    // A real table at the receiver that is not as registered, also one the content does not touch.
    b.raw().execute_batch("ALTER TABLE counter ADD COLUMN extra TEXT").unwrap();
    assert!(matches!(refused(&good), Error::Schema { fault: SchemaFault::Columns { .. }, .. }));
    b.raw().execute_batch("ALTER TABLE counter DROP COLUMN extra").unwrap();
    // The caller's verification refuses it: everything rolls back.
    assert!(b.store.apply_whole(&good, Replace::Ordinary, |_| Err::<(), _>(Error::Registry("no".into()))).is_err());
    assert_eq!(b.notes(), before);
    b.apply_whole(&good).unwrap();
    assert_eq!(b.notes(), a.notes());
}

#[test]
fn a_conflict_rolls_everything_back_and_leaves_the_other_owners_rows() {
    let (a, b) = behind();
    // B's own stream holds a row with an id the project stream also has.
    b.raw().execute_batch(&format!("INSERT INTO note VALUES ('n2', '{B}', 'same id')")).unwrap();
    let before = b.notes();
    let r = b.apply_whole(&a.store.build_whole(&P).unwrap());
    assert!(matches!(r, Err(Error::Conflict { .. })), "{r:?}");
    assert_eq!(b.notes(), before, "the deleted rows of P are back, B's row is untouched");
    assert_eq!(b.seq(&P), 1);
}

#[test]
fn an_empty_valid_stream_is_an_empty_whole_content_and_empties_the_copy() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    let w = a.store.build_whole(&m(A)).unwrap();
    assert!(w.changeset.is_empty());
    assert_eq!(w.mark, None);
    b.raw().execute_batch(&format!("INSERT INTO note VALUES ('left', '{A}', 'x'); INSERT INTO note VALUES ('kept', '{B}', 'y');")).unwrap();
    b.apply_whole(&w).unwrap();
    assert_eq!(b.notes(), vec![("kept".into(), B.into(), Some("y".into()))]);
    assert_eq!(b.store.progress(&m(A)).unwrap(), None);
}

#[test]
fn one_below_the_receivers_progress_or_at_its_seq_with_another_id_is_refused() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.note(&P, "n1", "one").unwrap();
    let old = a.store.build_whole(&P).unwrap();
    a.note(&P, "n2", "two").unwrap();
    carry(&a, &b, &P).unwrap();
    assert!(matches!(b.apply_whole(&old), Err(Error::Stale { have: 2, got: 1, .. })));
    let mut other = a.store.build_whole(&P).unwrap();
    other.mark.as_mut().unwrap().id = "another".into();
    assert!(matches!(b.apply_whole(&other), Err(Error::Diverged { seq: 2, .. })));
    let empty = Machine::new(H).store.build_whole(&P).unwrap();
    assert!(matches!(b.apply_whole(&empty), Err(Error::Stale { have: 2, got: 0, .. })));
    assert_eq!(b.notes().len(), 2);
    // Replaced regardless (the user's repair, or P from a higher page machine): it is.
    b.store.apply_whole(&old, Replace::Regardless, accept).unwrap();
    assert_eq!(b.notes().len(), 1);
    assert_eq!(b.seq(&P), 1);
}

#[test]
fn ones_own_stream_is_never_taken_whole_also_not_regardless() {
    let b = Machine::new(B);
    b.note(&m(B), "b1", "mine").unwrap();
    let own = b.store.build_whole(&m(B)).unwrap();
    for replace in [Replace::Ordinary, Replace::Regardless] {
        assert!(matches!(b.store.apply_whole(&own, replace, accept), Err(Error::OwnStream(_))));
    }
    assert_eq!(b.notes().len(), 1);
}

#[test]
fn another_schema_is_refused() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    let mut w = a.store.build_whole(&P).unwrap();
    w.schema = 2;
    assert!(matches!(b.apply_whole(&w), Err(Error::SchemaMismatch { .. })));
}

#[test]
fn a_composite_key_travels_whole() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.sql(&P, "INSERT INTO counter VALUES ('ord', 'hub', 7)").unwrap();
    a.sql(&m(A), &format!("INSERT INTO counter VALUES ('ord', '{A}', 3)")).unwrap();
    b.apply_whole(&a.store.build_whole(&P).unwrap()).unwrap();
    b.apply_whole(&a.store.build_whole(&m(A)).unwrap()).unwrap();
    assert_eq!(b.counters(), a.counters());
}
