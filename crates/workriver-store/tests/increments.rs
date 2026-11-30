//! README 9.1 item 4, data.md 5.1 and 5.3: applying increments; retention and trimming.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use common::*;
use workriver_store::{Applied, ConflictKind, EnvelopeFault, Error, Packet, Replace};

fn three(a: &Machine) -> Vec<Packet> {
    for n in 1..=3 {
        a.note(&P, &format!("n{n}"), "t").unwrap();
    }
    a.packets(&P, 0)
}

#[test]
fn a_repeat_with_its_packet_retained_is_skipped() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    let ps = three(&a);
    for p in &ps {
        b.apply(p).unwrap();
    }
    assert_eq!(b.apply(&ps[2]).unwrap(), Applied::Repeat, "at the progress");
    assert_eq!(b.apply(&ps[0]).unwrap(), Applied::Repeat, "below it, retained");
    assert_eq!(b.notes(), a.notes());
    assert_eq!(b.seq(&P), 3);
}

#[test]
fn one_below_the_retained_floor_is_passed_over_and_changes_nothing() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    let ps = three(&a);
    carry(&a, &b, &P).unwrap();
    assert_eq!(b.store.trim(&P, &[2], 100).unwrap(), 2);
    let before = b.notes();
    let mut other = ps[0].clone();
    other.id = "another".into();
    other.changeset = changeset_of(NOTE_DDL, "INSERT INTO note VALUES ('x', 'hub', 'would be new')");
    assert_eq!(b.apply(&other).unwrap(), Applied::PassedOver, "it cannot be compared");
    assert_eq!(b.apply(&ps[0]).unwrap(), Applied::PassedOver);
    assert_eq!(b.notes(), before);
    assert_eq!(b.seq(&P), 3);
    // At the progress the id is still known: another packet there is a divergence.
    let mut head = ps[2].clone();
    head.id = "another".into();
    assert!(matches!(b.apply(&head), Err(Error::Diverged { seq: 3, .. })));
}

#[test]
fn a_gap_is_refused() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    let ps = three(&a);
    assert!(matches!(b.apply(&ps[1]), Err(Error::Gap { have: 0, got: 2, .. })));
    b.apply(&ps[0]).unwrap();
    assert!(matches!(b.apply(&ps[2]), Err(Error::Gap { have: 1, got: 3, .. })));
    assert_eq!(b.seq(&P), 1);
    assert_eq!(b.notes().len(), 1);
}

#[test]
fn the_same_seq_with_another_id_or_a_broken_chain_stops() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    let ps = three(&a);
    carry(&a, &b, &P).unwrap();
    let mut retained = ps[1].clone();
    retained.id = "another".into();
    assert!(matches!(b.apply(&retained), Err(Error::Diverged { seq: 2, .. })));
    a.note(&P, "n4", "t").unwrap();
    let mut next = a.packets(&P, 3).remove(0);
    for prev in [Some("another".to_string()), None] {
        next.prev = prev;
        assert!(matches!(b.apply(&next), Err(Error::Diverged { seq: 4, .. })));
    }
    assert_eq!(b.seq(&P), 3);
}

#[test]
fn seq_and_prev_at_the_edges() {
    let a = Machine::new(A);
    let ps = three(&a);
    let b = Machine::new(B);
    // The first packet names no predecessor.
    let mut first = ps[0].clone();
    first.prev = Some("before the start".into());
    assert!(matches!(b.apply(&first), Err(Error::Diverged { seq: 1, .. })));
    // A seq below 1, an empty id or time: not a packet.
    for (seq, id, at) in [(0, "x", "t"), (-5, "x", "t"), (i64::MIN, "x", "t"), (1, "", "t"), (1, "x", "")] {
        let mut bad = ps[0].clone();
        (bad.seq, bad.id, bad.at) = (seq, id.into(), at.into());
        assert!(matches!(b.apply(&bad), Err(Error::Envelope(EnvelopeFault::BadMark))), "seq {seq} id {id:?} at {at:?}");
    }
    assert_eq!(b.seq(&P), 0);
    // No arithmetic on a seq overflows: a copy at i64::MAX takes nothing more.
    let mut w = a.whole(&P);
    w.mark.as_mut().unwrap().seq = i64::MAX;
    b.store.apply_whole(&w, Replace::Regardless).unwrap();
    let mut beyond = ps[0].clone();
    beyond.seq = 7;
    let r = catch_unwind(AssertUnwindSafe(|| b.apply(&beyond)));
    assert!(matches!(r, Ok(Ok(Applied::PassedOver))), "{r:?}");
    let r = catch_unwind(AssertUnwindSafe(|| a.store.read_handle().packets_after(&P, i64::MIN).map(|p| p.is_some())));
    assert!(matches!(r, Ok(Ok(true))), "{r:?}");
}

#[test]
fn a_write_after_the_last_seq_is_refused_not_wrapped() {
    let h = Machine::new(H);
    let a = Machine::new(A);
    h.note(&P, "p1", "x").unwrap();
    let mut w = h.whole(&P);
    w.mark.as_mut().unwrap().seq = i64::MAX;
    a.store.apply_whole(&w, Replace::Regardless).unwrap();
    assert!(matches!(a.note(&P, "p2", "y"), Err(Error::Envelope(EnvelopeFault::SeqOutOfRange))));
    assert_eq!(a.seq(&P), i64::MAX);
    assert_eq!(a.notes().len(), 1);
}

#[test]
fn a_stale_old_value_conflicts_and_aborts_with_the_progress_unmoved() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.note(&P, "n1", "one").unwrap();
    carry(&a, &b, &P).unwrap();
    a.note(&P, "n2", "two").unwrap();
    a.sql(&P, "UPDATE note SET text = 'changed' WHERE id = 'n1'; UPDATE note SET text = 'also' WHERE id = 'n2';").unwrap();
    b.raw().execute_batch("UPDATE note SET text = 'edited here' WHERE id = 'n1'").unwrap();
    let ps = a.packets(&P, 1);
    b.apply(&ps[0]).unwrap();
    assert!(matches!(b.apply(&ps[1]), Err(Error::Conflict { kind: ConflictKind::Data, .. })));
    assert_eq!(b.seq(&P), 2);
    assert_eq!(b.packet_count(&P), 2, "the refused packet is not stored");
    let notes = b.notes();
    assert_eq!(notes[0].2.as_deref(), Some("edited here"), "nothing was overwritten");
    assert_eq!(notes[1].2.as_deref(), Some("two"), "the packet's other change rolled back too");
}

#[test]
fn another_schema_and_ones_own_stream_are_refused() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    let mut p = three(&a).remove(0);
    p.schema = 2;
    assert!(matches!(b.apply(&p), Err(Error::SchemaMismatch { got: 2, here: 1 })));
    a.note(&m(A), "a1", "mine").unwrap();
    let own = a.packets(&m(A), 0).remove(0);
    assert!(matches!(a.apply(&own), Err(Error::OwnStream(_))));
    assert_eq!(b.seq(&P), 0);
}

#[test]
fn the_verification_runs_inside_reads_only_and_its_refusal_or_panic_rolls_back() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    let p = three(&a).remove(0);
    let r = b.store.apply_verified(&p, |c| {
        let n: i64 = c.query_row("SELECT count(*) FROM note", [], |r| r.get(0))?;
        assert_eq!(n, 1, "the verification sees the applied rows");
        Err(Error::Registry("not the announced page machine".into()))
    });
    assert!(r.is_err());
    assert!(b.notes().is_empty());
    for sql in ["INSERT INTO note VALUES ('sneaked', 'hub', 'x')", "PRAGMA query_only = 0; INSERT INTO note VALUES ('sneaked', 'hub', 'x')", "SAVEPOINT s"] {
        let r = b.store.apply_verified(&p, |c| Ok::<_, Error>(c.execute_batch(sql)?));
        assert!(r.is_err(), "{sql}");
        assert!(b.notes().is_empty());
    }
    let r = catch_unwind(AssertUnwindSafe(|| b.store.apply_verified(&p, |_| -> Result<(), Error> { panic!("the verifier's bug") })));
    assert!(r.is_err());
    assert_eq!(b.seq(&P), 0);
    b.apply(&p).unwrap();
    assert_eq!(b.notes().len(), 1);
    // The connection writes again after all of it.
    b.note(&m(B), "b1", "x").unwrap();
}

#[test]
fn packets_are_offered_only_while_every_one_after_the_progress_is_retained() {
    let a = Machine::new(A);
    three(&a);
    let h = a.store.read_handle();
    assert_eq!(h.packets_after(&P, 1).unwrap().unwrap().len(), 2);
    assert_eq!(h.packets_after(&P, 3).unwrap().unwrap().len(), 0);
    assert_eq!(h.packets_after(&P, 9).unwrap().unwrap().len(), 0);
    a.store.trim(&P, &[1], 100).unwrap();
    assert!(h.packets_after(&P, 0).unwrap().is_none(), "packet 1 is gone: the whole content is sent");
    assert_eq!(h.packets_after(&P, 1).unwrap().unwrap().len(), 2);
}

#[test]
fn a_packet_is_trimmed_once_every_peer_has_it_or_past_the_limit_and_the_progress_keeps_its_time() {
    let a = Machine::new(A);
    for n in 1..=6 {
        a.note(&P, &format!("n{n}"), "t").unwrap();
    }
    let sixth = a.packets(&P, 5).remove(0);
    assert!(!sixth.at.is_empty());
    assert_eq!(a.progress(&P).unwrap().mark, sixth.mark_for_test());
    assert_eq!(a.store.trim(&P, &[4, 2], 100).unwrap(), 2, "every peer has 1 and 2");
    assert_eq!(a.store.trim(&P, &[4, 2], 3).unwrap(), 1, "past the limit of 3 for the peer that stays away");
    assert_eq!(a.packet_count(&P), 3);
    assert_eq!(a.store.trim(&P, &[], 100).unwrap(), 3, "no peer: nothing is kept to be sent");
    // The progress survives its packets, time included; so does a receiver's.
    assert_eq!(a.progress(&P).unwrap().mark, sixth.mark_for_test());
    let b = Machine::new(B);
    let w = a.whole(&P);
    assert_eq!(w.mark.as_ref().unwrap().at, sixth.at);
    b.apply_whole(&w).unwrap();
    assert_eq!(b.progress(&P).unwrap().mark.at, sixth.at);
    a.note(&P, "n7", "t").unwrap();
    let seventh = a.packets(&P, 6).remove(0);
    b.apply(&seventh).unwrap();
    assert_eq!(b.progress(&P).unwrap().mark.at, seventh.at);
    b.store.trim(&P, &[], 0).unwrap();
    assert_eq!(b.progress(&P).unwrap().mark.at, seventh.at);
}

trait MarkForTest {
    fn mark_for_test(&self) -> workriver_store::Mark;
}

impl MarkForTest for Packet {
    fn mark_for_test(&self) -> workriver_store::Mark {
        workriver_store::Mark { seq: self.seq, id: self.id.clone(), at: self.at.clone() }
    }
}
