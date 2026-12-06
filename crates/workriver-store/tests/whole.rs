//! README 9.1 item 5 and data.md 5.4: the whole content of a stream.

mod common;

use common::*;
use workriver_store::{ChangeFault, EnvelopeFault, Error, Replace, SchemaFault, Store, Whole};

/// A and B with P carried, then A goes on so that B is behind; A no longer retains it.
fn behind() -> (Machine, Machine) {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.note(&P, "n1", "one").unwrap();
    carry(&a, &b, &P).unwrap();
    a.note(&P, "n2", "two").unwrap();
    a.sql(&P, "UPDATE note SET text = 'uno' WHERE id = 'n1'").unwrap();
    a.raw().execute("DELETE FROM packet WHERE stream = ?1", [P.name()]).unwrap();
    assert!(a.store.read_handle().packets_after(&P, b.seq(&P)).unwrap().is_none());
    (a, b)
}

fn hub_notes(x: &Machine) -> Vec<(String, String, Option<String>)> {
    x.notes().into_iter().filter(|n| n.1 == "hub").collect()
}

#[test]
fn a_whole_content_replaces_one_owners_rows_and_increments_continue_from_its_watermark() {
    let (a, b) = behind();
    b.note(&m(B), "mine", "b's own").unwrap();
    b.raw().execute_batch("UPDATE note SET text = 'stale' WHERE id = 'n1'; INSERT INTO note VALUES ('extra', 'hub', 'x');").unwrap();
    let w = a.whole(&P);
    assert_eq!(w.mark, a.progress(&P).map(|p| p.mark));
    let commit = b.store.apply_whole(&w, Replace::Ordinary).unwrap();
    assert_eq!((commit.stream, commit.mark, commit.tables), (P, w.mark.clone(), vec!["note"]));
    assert_eq!(hub_notes(&b), a.notes());
    assert!(b.notes().iter().any(|n| n.0 == "mine"), "another owner's rows are untouched");
    assert_eq!(b.progress(&P).unwrap().mark, a.progress(&P).unwrap().mark);
    assert_eq!(b.packet_count(&P), 0, "the stream's packets here are dropped");
    a.note(&P, "n3", "three").unwrap();
    carry(&a, &b, &P).unwrap();
    assert_eq!(hub_notes(&b), a.notes());
}

#[test]
fn a_whole_content_of_several_tables_travels_in_one() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.sql(&P, "INSERT INTO counter VALUES ('ord', 'hub', 7); INSERT INTO note VALUES ('n1', 'hub', 'x');").unwrap();
    a.sql(&m(A), &format!("INSERT INTO counter VALUES ('ord', '{A}', 3)")).unwrap();
    let commit = b.store.apply_whole(&a.whole(&P), Replace::Ordinary).unwrap();
    assert_eq!(commit.tables, ["note", "counter"]);
    b.apply_whole(&a.whole(&m(A))).unwrap();
    assert_eq!(b.counters(), a.counters());
    assert_eq!(b.notes(), a.notes());
}

#[test]
fn a_whole_content_is_validated_before_anything_is_deleted() {
    let (a, b) = behind();
    let good = a.whole(&P);
    let before = b.notes();
    let refused = |w: &Whole| {
        let r = b.apply_whole(w);
        assert_eq!(b.notes(), before);
        assert_eq!(b.seq(&P), 1);
        r.unwrap_err()
    };
    let mut update = good.clone();
    update.changeset = changeset_of(&format!("{NOTE_DDL} INSERT INTO note VALUES ('n1', 'hub', 'one');"), "UPDATE note SET text = 'uno'");
    assert!(matches!(refused(&update), Error::Change { fault: ChangeFault::NotInsert, .. }));
    let mut delete = good.clone();
    delete.changeset = changeset_of(&format!("{NOTE_DDL} INSERT INTO note VALUES ('n1', 'hub', 'one');"), "DELETE FROM note");
    assert!(matches!(refused(&delete), Error::Change { fault: ChangeFault::Delete, .. }));
    // A real table at the receiver that is not as registered, also one the content does not touch.
    b.raw().execute_batch("ALTER TABLE counter ADD COLUMN extra TEXT").unwrap();
    assert!(matches!(refused(&good), Error::Schema { fault: SchemaFault::Columns { .. }, .. }));
    b.raw().execute_batch("ALTER TABLE counter DROP COLUMN extra").unwrap();
    assert!(b.store.apply_whole_verified(&good, Replace::Ordinary, |_| Err::<(), _>(Error::Registry("no".into()))).is_err());
    assert_eq!(b.notes(), before);
    // The verification reads only.
    for sql in ["INSERT INTO note VALUES ('sneaked', 'hub', 'x')", "PRAGMA query_only = 0; DELETE FROM note"] {
        assert!(b.store.apply_whole_verified(&good, Replace::Ordinary, |c| Ok::<_, Error>(c.execute_batch(sql)?)).is_err(), "{sql}");
        assert_eq!(b.notes(), before);
    }
    b.apply_whole(&good).unwrap();
    assert_eq!(b.notes(), a.notes());
}

#[test]
fn a_watermark_has_a_positive_seq_an_id_and_a_time_and_rows_need_one() {
    let (a, b) = behind();
    let good = a.whole(&P);
    for replace in [Replace::Ordinary, Replace::Regardless] {
        let mut none = good.clone();
        none.mark = None;
        assert!(matches!(b.store.apply_whole(&none, replace), Err(Error::Envelope(EnvelopeFault::RowsWithoutMark))));
        for (seq, id, at) in [(0, "x", "t"), (-5, "x", "t"), (3, "", "t"), (3, "x", "")] {
            let mut bad = good.clone();
            let m = bad.mark.as_mut().unwrap();
            (m.seq, m.id, m.at) = (seq, id.into(), at.into());
            assert!(matches!(b.store.apply_whole(&bad, replace), Err(Error::Envelope(EnvelopeFault::BadMark))), "{seq} {id:?} {at:?}");
        }
    }
    assert_eq!(b.seq(&P), 1);
}

#[test]
fn a_conflict_rolls_everything_back_and_leaves_the_other_owners_rows() {
    let (a, b) = behind();
    // B's own stream holds a row with an id the project stream also has.
    b.raw().execute_batch(&format!("INSERT INTO note VALUES ('n2', '{B}', 'same id')")).unwrap();
    let before = b.notes();
    let r = b.apply_whole(&a.whole(&P));
    assert!(matches!(r, Err(Error::Conflict { .. })), "{r:?}");
    assert_eq!(b.notes(), before, "the deleted rows of P are back, B's row is untouched");
    assert_eq!(b.seq(&P), 1);
}

#[test]
fn an_empty_valid_stream_is_an_empty_whole_content_and_empties_the_copy() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    let w = a.whole(&m(A));
    assert!(w.changeset.is_empty());
    assert_eq!(w.mark, None);
    b.raw().execute_batch(&format!("INSERT INTO note VALUES ('left', '{A}', 'x'); INSERT INTO note VALUES ('kept', '{B}', 'y');")).unwrap();
    b.apply_whole(&w).unwrap();
    assert_eq!(b.notes(), vec![("kept".into(), B.into(), Some("y".into()))]);
    assert_eq!(b.progress(&m(A)), None);
}

#[test]
fn one_below_the_receivers_progress_or_at_its_seq_with_another_id_is_refused_unless_regardless() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.note(&P, "n1", "one").unwrap();
    let old = a.whole(&P);
    a.note(&P, "n2", "two").unwrap();
    carry(&a, &b, &P).unwrap();
    assert!(matches!(b.apply_whole(&old), Err(Error::Stale { have: 2, got: 1, .. })));
    let mut other = a.whole(&P);
    other.mark.as_mut().unwrap().id = "another".into();
    assert!(matches!(b.apply_whole(&other), Err(Error::Diverged { seq: 2, .. })));
    let empty = Machine::new(H).whole(&P);
    assert!(matches!(b.apply_whole(&empty), Err(Error::Stale { have: 2, got: 0, .. })));
    assert_eq!(b.notes().len(), 2);
    // Regardless (the user's repair, or P from a higher page machine): each replaces.
    b.store.apply_whole(&other, Replace::Regardless).unwrap();
    assert_eq!(b.progress(&P).unwrap().mark.id, "another");
    b.store.apply_whole(&old, Replace::Regardless).unwrap();
    assert_eq!((b.notes().len(), b.seq(&P)), (1, 1));
    b.store.apply_whole(&empty, Replace::Regardless).unwrap();
    assert_eq!((b.notes().len(), b.progress(&P)), (0, None));
}

#[test]
fn ones_own_stream_is_never_taken_whole_also_not_regardless() {
    let b = Machine::new(B);
    b.note(&m(B), "b1", "mine").unwrap();
    let own = b.whole(&m(B));
    for replace in [Replace::Ordinary, Replace::Regardless] {
        assert!(matches!(b.store.apply_whole(&own, replace), Err(Error::OwnStream(_))));
    }
    assert_eq!(b.notes().len(), 1);
}

#[test]
fn another_schema_is_refused() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    let mut w = a.whole(&P);
    w.schema = 2;
    assert!(matches!(b.apply_whole(&w), Err(Error::SchemaMismatch { .. })));
}

#[test]
fn a_database_whose_path_needs_encoding_is_built_from() {
    let d = tempfile::TempDir::new().unwrap();
    let dir = d.path().join("a b#c?d%e 日");
    std::fs::create_dir(&dir).unwrap();
    let s = Store::open(&dir.join("main.sqlite"), &mid(A), &schema()).unwrap();
    s.write(&P, |tx| Ok::<_, Error>(tx.conn().execute("INSERT INTO note VALUES ('n1', 'hub', 'x')", [])?)).unwrap();
    let w = s.read_handle().build_whole(&P).unwrap();
    let b = Machine::new(B);
    b.apply_whole(&w).unwrap();
    assert_eq!(b.notes().len(), 1);
}
