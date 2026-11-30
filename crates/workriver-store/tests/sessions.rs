//! README 9.1 item 1 and data.md 4.1-4.4: one write connection; a session per transaction;
//! one transaction, one stream, one packet; an apply is never captured.

mod common;

use common::*;
use workriver_store::{Applied, ChangeFault, Error, Store};

#[test]
fn two_transactions_in_a_row_give_two_packets_each_with_its_own_changes() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    a.note(&P, "n2", "two").unwrap();
    let packets = a.store.packets_after(&P, 0).unwrap().unwrap();
    assert_eq!(packets.iter().map(|p| p.seq).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(packets[0].prev, None);
    assert_eq!(packets[1].prev.as_ref(), Some(&packets[0].id));
    let b = Machine::new(B);
    for (n, p) in packets.iter().enumerate() {
        assert_eq!(b.apply(p).unwrap(), Applied::Applied);
        assert_eq!(b.notes().len(), n + 1, "packet {} holds one transaction's change", p.seq);
    }
    assert_eq!(b.notes(), a.notes());
    assert_eq!(b.store.progress(&P).unwrap().unwrap().mark, a.store.progress(&P).unwrap().unwrap().mark);
}

#[test]
fn after_a_rollback_the_next_packet_is_clean() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let failed: Result<(), Error> = a.store.write(&P, |tx| {
        tx.conn().execute("INSERT INTO note VALUES ('n2', 'hub', 'two')", [])?;
        Err(Error::Registry("the caller's own refusal".into()))
    });
    assert!(failed.is_err());
    a.note(&P, "n3", "three").unwrap();
    let packets = a.store.packets_after(&P, 0).unwrap().unwrap();
    assert_eq!(packets.len(), 2);
    let b = Machine::new(B);
    b.apply(&packets[0]).unwrap();
    b.apply(&packets[1]).unwrap();
    let ids: Vec<String> = b.notes().into_iter().map(|n| n.0).collect();
    assert_eq!(ids, ["n1", "n3"], "the rolled-back insert is in no packet");
}

#[test]
fn a_rejected_commit_leaves_no_row_no_packet_and_no_progress() {
    let a = Machine::new(A);
    // The check refuses the captured change at the commit: a row of P owned by machine B.
    let r = a.sql(&P, &format!("INSERT INTO note VALUES ('n1', '{B}', 'x')"));
    assert!(matches!(r, Err(Error::Change { fault: ChangeFault::NotOwned, .. })), "{r:?}");
    assert!(a.notes().is_empty());
    assert_eq!(a.store.progress(&P).unwrap(), None);
    assert_eq!(a.packet_count(&P), 0);
    a.note(&P, "n2", "two").unwrap();
    let packets = a.store.packets_after(&P, 0).unwrap().unwrap();
    assert_eq!(packets[0].seq, 1);
    let b = Machine::new(B);
    b.apply(&packets[0]).unwrap();
    assert_eq!(b.notes().len(), 1);
}

#[test]
fn the_first_local_write_after_an_apply_holds_only_its_own_changes() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.note(&m(A), "a1", "from a").unwrap();
    a.note(&m(A), "a2", "from a").unwrap();
    carry(&a, &b, &m(A)).unwrap();
    b.note(&m(B), "b1", "from b").unwrap();
    let own = b.store.packets_after(&m(B), 0).unwrap().unwrap();
    assert_eq!(own.len(), 1);
    let h = Machine::new(H);
    h.apply(&own[0]).unwrap();
    assert_eq!(h.notes(), vec![("b1".into(), B.into(), Some("from b".into()))], "the applied rows were not captured");
}

#[test]
fn a_transaction_with_no_net_change_makes_no_packet() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    for sql in [
        "INSERT INTO note VALUES ('n2', 'hub', 'two'); DELETE FROM note WHERE id = 'n2';",
        "UPDATE note SET text = 'changed' WHERE id = 'n1'; UPDATE note SET text = 'one' WHERE id = 'n1';",
        "SELECT * FROM note;",
        "INSERT INTO meta(key, value) VALUES ('scratch', 'local only');",
    ] {
        a.sql(&P, sql).unwrap();
        assert_eq!(a.seq(&P), 1, "{sql}");
    }
    assert_eq!(a.packet_count(&P), 1);
}

#[test]
fn there_is_one_write_connection_and_readers_cannot_write() {
    let a = Machine::new(A);
    assert!(matches!(Store::open(&a.path(), A, &schema()), Err(Error::WriterHeld)));
    let r = a.store.reader().unwrap();
    assert!(r.execute("INSERT INTO note VALUES ('n1', 'hub', 'x')", []).is_err());
    let path = a.path();
    let dir = a.dir;
    drop(a.store);
    Store::open(&path, A, &schema()).unwrap();
    drop(dir);
}

#[test]
fn a_machine_writes_its_own_stream_and_the_project_stream_only() {
    let a = Machine::new(A);
    let r = a.note(&m(B), "n1", "x");
    assert!(matches!(r, Err(Error::NotOwnStream(_))), "{r:?}");
    // Two streams in one transaction: the row of the other stream is refused at the check.
    let r = a.store.write(&P, |tx| {
        tx.conn().execute("INSERT INTO note VALUES ('n1', 'hub', 'p')", [])?;
        tx.conn().execute(&format!("INSERT INTO note VALUES ('n2', '{A}', 'm')"), [])?;
        Ok::<_, Error>(())
    });
    assert!(matches!(r, Err(Error::Change { fault: ChangeFault::NotOwned, .. })), "{r:?}");
    assert!(a.notes().is_empty());
}

#[test]
fn the_callers_code_cannot_end_the_transaction_or_change_the_schema() {
    let a = Machine::new(A);
    for sql in [
        "COMMIT",
        "ROLLBACK",
        "SAVEPOINT s",
        "CREATE TABLE extra(x)",
        "ALTER TABLE note ADD COLUMN extra TEXT",
        "DROP TABLE counter",
        "CREATE TRIGGER t AFTER INSERT ON note BEGIN SELECT 1; END",
        "ATTACH ':memory:' AS other",
        "PRAGMA query_only = 1",
    ] {
        let r = a.store.write(&P, |tx| {
            tx.conn().execute("INSERT INTO note VALUES ('n1', 'hub', 'x')", [])?;
            tx.conn().execute_batch(sql)?;
            Ok::<_, Error>(())
        });
        assert!(r.is_err(), "{sql} was allowed");
        assert!(a.notes().is_empty(), "{sql}: the insert before it rolled back");
        assert_eq!(a.seq(&P), 0, "{sql}");
    }
    // The control: the same insert alone commits with its packet.
    a.note(&P, "n1", "x").unwrap();
    assert_eq!(a.seq(&P), 1);
}
