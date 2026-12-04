//! README 9.1 item 6 and data.md 5.5: schema changes. Three data directories stand for the
//! page machine H and the team machines A and B; the page machine relays, as sync.md 1 says.

mod common;

use common::*;
use workriver_store::rusqlite::{self, Connection};
use workriver_store::{Error, Places, Schema, Store, Streams, Table, Version, Whole};

/// Version 2, permitted: each row converted from itself alone.
const NOTE_SHOUT: Table = Table { name: "note", columns: &["id", "owner", "text", "shout"], key: &["id"], streams: Streams::Either, places: Places::Anywhere };
fn shout(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch("ALTER TABLE note ADD COLUMN shout TEXT; UPDATE note SET shout = upper(text);")
}
fn row_local() -> Schema {
    Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create_v1 }, Version { tables: vec![NOTE_SHOUT, COUNTER], step: shout }]).unwrap()
}

#[test]
fn a_cancelled_migration_keeps_the_previous_version_and_packets() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let v2 = Schema::new(vec![
        Version { tables: vec![NOTE, COUNTER], step: create_v1 },
        Version { tables: vec![NOTE, COUNTER], step: |c| c.execute_batch("ROLLBACK") },
    ]).unwrap();
    let (dir, result) = a.reopen("", &v2);
    assert!(matches!(result, Err(Error::TransactionLost)), "{:?}", result.err());
    let store = Store::open(&db(dir.path()), &mid(A), &schema()).unwrap();
    let a = Machine { dir, store };
    assert_eq!((a.store.schema_version(), a.seq(&P), a.packet_count(&P)), (1, 1, 1));
}

#[test]
fn a_replacement_transaction_cannot_finish_a_rolled_back_backfill() {
    let a = Machine::new(A);
    a.note(&P, "n1", "before").unwrap();
    let notes = a.notes();
    let progress = a.progress(&P);
    let packets = a.packets(&P, 0);
    let v2 = Schema::new(vec![
        Version { tables: vec![NOTE, COUNTER], step: create_v1 },
        Version { tables: vec![NOTE, COUNTER], step: |c| c.execute_batch("UPDATE note SET text = 'after'; ROLLBACK; BEGIN") },
    ]).unwrap();

    let (dir, result) = a.reopen("", &v2);
    assert!(matches!(result, Err(Error::TransactionLost)), "expected a lost transaction, got {:?}", result.err());
    let store = Store::open(&db(dir.path()), &mid(A), &schema()).unwrap();
    let a = Machine { dir, store };
    assert_eq!(a.store.schema_version(), 1);
    assert_eq!(a.notes(), notes);
    assert_eq!(a.progress(&P), progress);
    assert_eq!(a.packets(&P, 0), packets);
}

/// Version 2, FORBIDDEN (the negative control): a machine stream's rows take a value from
/// the project stream's rows.
const NOTE_TOPIC: Table = Table { name: "note", columns: &["id", "owner", "text", "topic"], key: &["id"], streams: Streams::Either, places: Places::Anywhere };
fn backfill(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "ALTER TABLE note ADD COLUMN topic TEXT;
         UPDATE note SET topic = (SELECT p.text FROM note p WHERE p.owner = 'hub' AND p.id = 'topic') WHERE owner <> 'hub';",
    )
}
fn cross_stream() -> Schema {
    Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create_v1 }, Version { tables: vec![NOTE_TOPIC, COUNTER], step: backfill }]).unwrap()
}

/// The machine stopped, upgraded and started again: the same migration everywhere.
fn upgrade(x: Machine, schema: &Schema) -> Machine {
    let Machine { dir, store } = x;
    let id = store.machine().name().to_string();
    drop(store);
    let store = Store::open(&db(dir.path()), &mid(&id), schema).unwrap();
    Machine { dir, store }
}

/// Every row of `note` with every column, as text.
fn rows(x: &Machine) -> Vec<Vec<Option<String>>> {
    let r = x.store.read_handle().reader().unwrap();
    let mut st = r.prepare("SELECT * FROM note ORDER BY id").unwrap();
    let n = st.column_count();
    st.query_map([], |row| (0..n).map(|i| row.get(i)).collect()).unwrap().map(Result::unwrap).collect()
}

/// The writer's whole content, taken by the page machine and forwarded from its now based copy.
fn whole_through(writer: &Machine, hub: &Machine, others: &[&Machine], stream: &workriver_store::Stream) {
    hub.apply_whole(&writer.whole(stream)).unwrap();
    let forwarded = hub.whole(stream);
    for o in others {
        o.apply_whole(&forwarded).unwrap();
    }
}

#[test]
fn a_row_local_migration_with_stale_copies_ends_equal_after_every_stream_was_sent_whole_once() {
    let (h, a, b) = (Machine::new(H), Machine::new(A), Machine::new(B));
    // At version 1: the project stream, A's and B's streams, relayed by the page machine.
    h.note(&P, "p1", "project").unwrap();
    a.note(&m(A), "a1", "team a").unwrap();
    b.note(&m(B), "b1", "team b").unwrap();
    carry(&a, &h, &m(A)).unwrap();
    carry(&b, &h, &m(B)).unwrap();
    for x in [&a, &b] {
        carry(&h, x, &P).unwrap();
    }
    carry(&h, &b, &m(A)).unwrap();
    carry(&h, &a, &m(B)).unwrap();
    // Stale copies: B misses the newest of P; A works while away.
    h.note(&P, "p2", "project later").unwrap();
    carry(&h, &a, &P).unwrap();
    a.note(&m(A), "a2", "written while away").unwrap();

    let (h, a, b) = (upgrade(h, &row_local()), upgrade(a, &row_local()), upgrade(b, &row_local()));
    h.store.rebase_own_project().unwrap();
    for x in [&h, &a, &b] {
        assert_eq!(x.store.schema_version(), 2);
        assert_eq!(x.packet_count(&P) + x.packet_count(&m(A)) + x.packet_count(&m(B)), 0, "every packet is deleted");
        assert!(x.store.read_handle().is_based(x.store.machine()).unwrap(), "its own stream stays based");
    }
    assert!(h.store.read_handle().is_based(&P).unwrap(), "the page machine's own P");
    assert!(!h.store.read_handle().is_based(&m(A)).unwrap() && !a.store.read_handle().is_based(&P).unwrap() && !b.store.read_handle().is_based(&m(A)).unwrap());

    // A team's own work on its own stream goes on.
    a.note(&m(A), "a3", "after the upgrade").unwrap();
    // An increment to a copy not yet based is refused; such a copy is not forwarded.
    let a3 = a.packets(&m(A), a.seq(&m(A)) - 1).remove(0);
    assert!(matches!(h.apply(&a3), Err(Error::NotBased(_))));
    assert!(matches!(h.store.read_handle().packets_after(&m(A), 0), Err(Error::NotBased(_))));
    assert!(matches!(h.store.read_handle().build_whole(&m(A)), Err(Error::NotBased(_))));
    // Being re-based does not excuse a disagreement: a whole content at the receiver's seq
    // with another id is refused.
    let mut disagreeing: Whole = a.whole(&m(A));
    let mark = disagreeing.mark.as_mut().unwrap();
    mark.seq = h.seq(&m(A));
    mark.id = "another".into();
    assert!(matches!(h.apply_whole(&disagreeing), Err(Error::Diverged { .. })));

    // Every stream is sent whole once, beginning at its writer, through the page machine.
    let project = h.whole(&P);
    a.apply_whole(&project).unwrap();
    b.apply_whole(&project).unwrap();
    whole_through(&a, &h, &[&b], &m(A));
    whole_through(&b, &h, &[&a], &m(B));
    for x in [&h, &a, &b] {
        for s in [P, m(A), m(B)] {
            assert!(x.store.read_handle().is_based(&s).unwrap());
        }
    }
    assert_eq!(rows(&h), rows(&a));
    assert_eq!(rows(&h), rows(&b));
    // Rows written while away were converted and arrived.
    assert!(rows(&b).contains(&vec![Some("a2".into()), Some(A.into()), Some("written while away".into()), Some("WRITTEN WHILE AWAY".into())]));
    // Increments resume.
    a.note(&m(A), "a4", "next").unwrap();
    carry(&a, &h, &m(A)).unwrap();
    carry(&h, &b, &m(A)).unwrap();
    assert_eq!(rows(&b), rows(&a));
}

/// NEGATIVE CONTROL: a forbidden migration (a machine stream's value derived from the
/// project stream). The copies are different right after it; sent whole from the writer
/// they become equal, and are equally stale. The store cannot see what a step reads; this
/// shows why data.md 5.5 forbids it.
#[test]
fn negative_control_a_cross_stream_backfill_leaves_copies_equal_and_stale() {
    let (h, a) = (Machine::new(H), Machine::new(A));
    h.note(&P, "topic", "old").unwrap();
    carry(&h, &a, &P).unwrap();
    a.note(&m(A), "a1", "team a").unwrap();
    carry(&a, &h, &m(A)).unwrap();
    // P moves on; A is away and does not see it.
    h.sql(&P, "UPDATE note SET text = 'new' WHERE id = 'topic'").unwrap();

    let (h, a) = (upgrade(h, &cross_stream()), upgrade(a, &cross_stream()));
    h.store.rebase_own_project().unwrap();
    let topic = |x: &Machine| -> Option<String> { x.store.read_handle().reader().unwrap().query_row("SELECT topic FROM note WHERE id = 'a1'", [], |r| r.get(0)).unwrap() };
    assert_eq!(topic(&a).as_deref(), Some("old"));
    assert_eq!(topic(&h).as_deref(), Some("new"), "the two copies of A's stream differ");

    a.apply_whole(&h.whole(&P)).unwrap();
    h.apply_whole(&a.whole(&m(A))).unwrap();
    assert_eq!(rows(&h), rows(&a), "equal");
    assert_eq!(topic(&h).as_deref(), Some("old"), "and stale: P says 'new'");
}
