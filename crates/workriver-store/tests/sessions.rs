//! README 9.1 item 1 and data.md 4.1-4.4: one write connection; a session per transaction;
//! one transaction, one stream, one packet; an apply is never captured. And what the
//! caller's code may do inside a write.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use common::*;
use workriver_store::rusqlite::Connection;
use workriver_store::{Applied, ChangeFault, Error, Schema, Store, Version};

#[test]
fn two_transactions_in_a_row_give_two_packets_each_with_its_own_changes() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    a.note(&P, "n2", "two").unwrap();
    let packets = a.packets(&P, 0);
    assert_eq!(packets.iter().map(|p| p.seq).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(&packets[0].id[14..15], "7");
    assert!(packets[0].id < packets[1].id);
    assert_eq!(packets[0].prev, None);
    assert_eq!(packets[1].prev.as_ref(), Some(&packets[0].id));
    let b = Machine::new(B);
    for (n, p) in packets.iter().enumerate() {
        assert!(matches!(b.apply(p).unwrap(), Applied::Applied(_)));
        assert_eq!(b.notes().len(), n + 1, "packet {} holds one transaction's change", p.seq);
    }
    assert_eq!(b.notes(), a.notes());
    assert_eq!(b.progress(&P).unwrap().mark, a.progress(&P).unwrap().mark);
}

#[test]
fn after_a_rollback_the_next_packet_is_clean() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let failed = a.store.write(&P, |tx| -> Result<(), Error> {
        tx.conn().execute("INSERT INTO note VALUES ('n2', 'hub', 'two')", [])?;
        Err(Error::Registry("the caller's own refusal".into()))
    });
    assert!(failed.is_err());
    a.note(&P, "n3", "three").unwrap();
    let packets = a.packets(&P, 0);
    assert_eq!(packets.len(), 2);
    let b = Machine::new(B);
    b.apply(&packets[0]).unwrap();
    b.apply(&packets[1]).unwrap();
    let ids: Vec<String> = b.notes().into_iter().map(|n| n.0).collect();
    assert_eq!(ids, ["n1", "n3"], "the rolled-back insert is in no packet");
}

#[test]
fn the_first_local_write_after_an_apply_holds_only_its_own_changes() {
    let a = Machine::new(A);
    let b = Machine::new(B);
    a.note(&m(A), "a1", "from a").unwrap();
    a.note(&m(A), "a2", "from a").unwrap();
    carry(&a, &b, &m(A)).unwrap();
    b.note(&m(B), "b1", "from b").unwrap();
    let own = b.packets(&m(B), 0);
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
        "SAVEPOINT s; INSERT INTO note VALUES ('n3', 'hub', 'x'); DELETE FROM note WHERE id = 'n1'; ROLLBACK TO s; RELEASE s;",
        "SELECT * FROM note;",
    ] {
        let (_, commit) = a.store.write(&P, |tx| Ok::<_, Error>(tx.conn().execute_batch(sql)?)).unwrap();
        assert_eq!(commit, None, "{sql}");
        assert_eq!(a.seq(&P), 1, "{sql}");
    }
    assert_eq!(a.packet_count(&P), 1);
}

#[test]
fn a_commit_reports_its_stream_mark_and_tables_and_one_transaction_may_touch_several() {
    let a = Machine::new(A);
    let ((), commit) = a
        .store
        .write(&P, |tx| {
            tx.conn().execute_batch("INSERT INTO note VALUES ('n1', 'hub', 'x'); INSERT INTO counter VALUES ('ord', 'hub', 1);")?;
            Ok::<_, Error>(())
        })
        .unwrap();
    let commit = commit.unwrap();
    assert_eq!(commit.stream, P);
    assert_eq!(commit.mark, a.progress(&P).map(|p| p.mark));
    assert_eq!(commit.tables, ["note", "counter"]);
    let b = Machine::new(B);
    let Applied::Applied(received) = b.apply(&a.packets(&P, 0)[0]).unwrap() else { panic!("not applied") };
    assert_eq!(received, commit);
    assert_eq!((b.notes().len(), b.counters().len()), (1, 1));
}

#[test]
fn there_is_one_write_connection_and_readers_cannot_write() {
    let a = Machine::new(A);
    assert!(matches!(Store::open(&a.path(), &mid(A), &schema()), Err(Error::WriterHeld)));
    let r = a.store.read_handle().reader().unwrap();
    assert!(r.execute("INSERT INTO note VALUES ('n1', 'hub', 'x')", []).is_err());
    let Machine { dir, store } = a;
    drop(store);
    Store::open(&db(dir.path()), &mid(A), &schema()).unwrap();
}

#[test]
fn a_machine_writes_its_own_stream_and_the_project_stream_only_and_one_of_them_per_transaction() {
    let a = Machine::new(A);
    assert!(matches!(a.note(&m(B), "n1", "x"), Err(Error::NotOwnStream(_))));
    let r = a.store.write(&P, |tx| {
        tx.conn().execute("INSERT INTO note VALUES ('n1', 'hub', 'p')", [])?;
        tx.conn().execute(&format!("INSERT INTO note VALUES ('n2', '{A}', 'm')"), [])?;
        Ok::<_, Error>(())
    });
    assert!(matches!(r, Err(Error::Change { fault: ChangeFault::NotOwned, .. })), "{r:?}");
    assert!(a.notes().is_empty(), "the valid row of the transaction rolled back too");
    assert_eq!(a.progress(&P), None);
}

#[test]
fn the_callers_code_cannot_end_the_transaction_change_the_schema_or_touch_the_stores_tables() {
    let a = Machine::new(A);
    a.note(&P, "n0", "first").unwrap();
    // A pragma first: without the guard, `query_only` would leave the connection read-only
    // and every later case would fail for that reason instead.
    for sql in [
        "PRAGMA user_version = 7",
        "COMMIT",
        "ROLLBACK",
        "END",
        "CREATE TABLE extra(x)",
        "ALTER TABLE note ADD COLUMN extra TEXT",
        "DROP TABLE counter",
        "CREATE TRIGGER t AFTER INSERT ON note BEGIN SELECT 1; END",
        "ATTACH ':memory:' AS other",
        "PRAGMA query_only = 1",
        "ALTER TABLE meta RENAME TO meta2",
        "INSERT INTO meta(key, value) VALUES ('scratch', 'x')",
        "UPDATE stream_progress SET seq = 99",
        "DELETE FROM packet",
    ] {
        let r = a.store.write(&P, |tx| {
            tx.conn().execute("INSERT INTO note VALUES ('n1', 'hub', 'x')", [])?;
            tx.conn().execute_batch(sql)?;
            Ok::<_, Error>(())
        });
        assert!(r.is_err(), "{sql} was allowed");
        assert_eq!(a.notes().len(), 1, "{sql}: the insert before it rolled back");
        assert_eq!(a.seq(&P), 1, "{sql}");
        assert_eq!(a.packet_count(&P), 1, "{sql}");
    }
}

#[test]
fn a_refused_statement_leaves_the_transaction_as_it_was() {
    let a = Machine::new(A);
    let ((), commit) = a
        .store
        .write(&P, |tx| {
            tx.conn().execute("INSERT INTO note VALUES ('n1', 'hub', 'x')", [])?;
            assert!(tx.conn().execute_batch("ROLLBACK").is_err());
            tx.conn().execute("INSERT INTO note VALUES ('n2', 'hub', 'y')", [])?;
            Ok::<_, Error>(())
        })
        .unwrap();
    assert!(commit.is_some());
    assert_eq!(a.notes().len(), 2);
    let b = Machine::new(B);
    carry(&a, &b, &P).unwrap();
    assert_eq!(b.notes(), a.notes());
}

#[test]
fn a_statement_prepared_before_the_write_is_asked_again() {
    // A migration step leaves "COMMIT" in the connection's statement cache.
    fn step(c: &Connection) -> workriver_store::rusqlite::Result<()> {
        create_v1(c)?;
        c.prepare_cached("COMMIT")?;
        c.prepare_cached("INSERT INTO meta(key, value) VALUES ('cached', 'x')")?;
        Ok(())
    }
    let a = Machine::with(A, &Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step }]).unwrap());
    let r = a.store.write(&P, |tx| {
        tx.conn().execute("INSERT INTO note VALUES ('n1', 'hub', 'x')", [])?;
        tx.conn().prepare_cached("COMMIT")?.execute([])?;
        Ok::<_, Error>(())
    });
    assert!(r.is_err());
    assert!(a.notes().is_empty(), "rows committed with no packet: {:?}", a.notes());
    // Also a write to the store's own tables prepared that way.
    let r = a.store.write(&P, |tx| {
        tx.conn().execute("INSERT INTO note VALUES ('n1', 'hub', 'x')", [])?;
        tx.conn().prepare_cached("INSERT INTO meta(key, value) VALUES ('cached', 'x')")?.execute([])?;
        Ok::<_, Error>(())
    });
    assert!(r.is_err());
    let cached: i64 = a.store.read_handle().reader().unwrap().query_row("SELECT count(*) FROM meta WHERE key = 'cached'", [], |r| r.get(0)).unwrap();
    assert_eq!(cached, 0);
}

#[test]
fn after_sqlite_rolls_the_transaction_back_by_itself_nothing_commits_without_a_packet() {
    // A full disk: SQLite rolls the whole transaction back; the caller's code carries on.
    fn step(c: &Connection) -> workriver_store::rusqlite::Result<()> {
        create_v1(c)?;
        let pages: i64 = c.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        c.execute_batch(&format!("PRAGMA max_page_count = {}", pages + 4))
    }
    let a = Machine::with(A, &Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step }]).unwrap());
    let r = a.store.write(&P, |tx| {
        let _ = tx.conn().execute("INSERT INTO note VALUES ('big', 'hub', zeroblob(1000000))", []);
        let _ = tx.conn().execute("INSERT INTO note VALUES ('n1', 'hub', 'x')", []);
        Ok::<_, Error>(())
    });
    assert!(matches!(r, Err(Error::TransactionLost)), "{r:?}");
    assert!(a.notes().is_empty(), "rows committed with no packet: {:?}", a.notes());
    a.note(&P, "n2", "after").unwrap();
    assert_eq!(a.seq(&P), 1);
}

#[test]
fn a_new_savepoint_after_a_full_rollback_cannot_finish_the_write() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let notes = a.notes();
    let packets = a.packets(&P, 0);
    let result = a.store.write(&P, |tx| {
        let conn = tx.conn();
        conn.execute("UPDATE note SET text = 'changed' WHERE id = 'n1'", [])?;
        let err = conn.execute("INSERT OR ROLLBACK INTO note VALUES ('n1', 'hub', 'duplicate')", []).unwrap_err();
        assert_eq!(err.sqlite_error_code(), Some(workriver_store::rusqlite::ErrorCode::ConstraintViolation));
        assert!(conn.is_autocommit());
        conn.execute_batch("SAVEPOINT fresh; INSERT INTO note VALUES ('n2', 'hub', 'lost');")?;
        assert!(!conn.is_autocommit());
        Ok::<_, Error>(())
    });
    assert!(matches!(result, Err(Error::TransactionLost)), "{result:?}");
    assert_eq!(a.notes(), notes);
    assert_eq!(a.packets(&P, 0), packets);
    a.note(&P, "n2", "two").unwrap();
    assert_eq!(a.seq(&P), 2);
}

#[test]
fn a_savepoint_is_captured_as_what_it_leaves_and_its_release_commits_nothing() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    a.sql(&P, "SAVEPOINT s; INSERT INTO note VALUES ('gone', 'hub', 'x'); UPDATE note SET text = 'lost' WHERE id = 'n1'; ROLLBACK TO s; RELEASE s; INSERT INTO note VALUES ('kept', 'hub', 'y');").unwrap();
    let b = Machine::new(B);
    carry(&a, &b, &P).unwrap();
    assert_eq!(b.notes(), a.notes());
    assert_eq!(b.notes().iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["kept", "n1"]);
    let r = a.store.write(&P, |tx| -> Result<(), Error> {
        tx.conn().execute_batch("SAVEPOINT t; INSERT INTO note VALUES ('n9', 'hub', 'x'); RELEASE t;")?;
        Err(Error::Registry("refused after the release".into()))
    });
    assert!(r.is_err());
    assert_eq!(a.notes().len(), 2, "the release committed nothing");
}

#[test]
fn a_caught_panic_in_the_callers_code_leaves_the_store_usable() {
    let a = Machine::new(A);
    let r = catch_unwind(AssertUnwindSafe(|| {
        let _ = a.store.write(&P, |tx| -> Result<(), Error> {
            tx.conn().execute("INSERT INTO note VALUES ('n1', 'hub', 'x')", [])?;
            panic!("the caller's bug")
        });
    }));
    assert!(r.is_err());
    a.note(&P, "n2", "after").unwrap();
    assert_eq!(a.notes().len(), 1, "the panicking write rolled back");
    // The guard is off again: the store's own statements run.
    a.store.rebase_own_project().unwrap();
}

#[test]
fn the_callers_code_cannot_reach_the_store_from_inside_a_write() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let r = a.store.write(&P, |_| {
        a.store.rebase_own_project()?;
        Ok::<_, Error>(())
    });
    assert!(r.is_err());
    let r = a.store.write(&P, |_| a.note(&P, "n2", "nested"));
    assert!(r.is_err());
    assert_eq!(a.packet_count(&P), 1);
}

#[test]
fn a_write_on_a_copy_not_based_is_refused_before_the_callers_code_runs() {
    const NOTE2: workriver_store::Table = workriver_store::Table { name: "note", columns: &["id", "owner", "text", "topic"], key: &["id"], streams: workriver_store::Streams::Either, places: workriver_store::Places::Anywhere };
    fn add(c: &Connection) -> workriver_store::rusqlite::Result<()> {
        c.execute_batch("ALTER TABLE note ADD COLUMN topic TEXT")
    }
    let v2 = Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create_v1 }, Version { tables: vec![NOTE2, COUNTER], step: add }]).unwrap();
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let (_dir, s) = a.reopen("", &v2);
    let s = s.unwrap();
    let mut ran = false;
    let r = s.write(&P, |_| {
        ran = true;
        Ok::<_, Error>(())
    });
    assert!(matches!(r, Err(Error::NotBased(_))) && !ran, "{r:?}, the caller's code ran: {ran}");
    s.rebase_own_project().unwrap();
    s.write(&P, |tx| Ok::<_, Error>(tx.conn().execute("INSERT INTO note VALUES ('n2', 'hub', 'x', NULL)", [])?)).unwrap();
}

#[test]
fn progress_is_readable_inside_a_write_and_reads_run_beside_it() {
    let a = Machine::new(A);
    a.note(&P, "n1", "one").unwrap();
    let handle = a.store.read_handle();
    a.store
        .write(&P, |tx| {
            assert_eq!(tx.progress(&P)?.map(|p| p.mark.seq), Some(1));
            assert!(tx.is_based(&P)?);
            tx.conn().execute("INSERT INTO note VALUES ('n2', 'hub', 'two')", [])?;
            // Another thread reads and builds while this transaction is open.
            let h = handle.clone();
            let (seq, rows) = std::thread::spawn(move || {
                let w = h.build_whole(&P).unwrap();
                let rows: i64 = h.reader().unwrap().query_row("SELECT count(*) FROM note", [], |r| r.get(0)).unwrap();
                (w.mark.map(|m| m.seq), rows)
            })
            .join()
            .unwrap();
            assert_eq!((seq, rows), (Some(1), 1), "the readers see the last commit");
            Ok::<_, Error>(())
        })
        .unwrap();
    assert_eq!(a.seq(&P), 2);
}

#[test]
fn the_read_handle_and_write_transaction_have_a_positive_busy_timeout() {
    let a = Machine::new(A);
    let t: i64 = a.store.read_handle().reader().unwrap().query_row("PRAGMA busy_timeout", [], |r| r.get(0)).unwrap();
    let (w, _) = a.store.write(&P, |tx| Ok::<i64, Error>(tx.conn().query_row("PRAGMA busy_timeout", [], |r| r.get(0))?)).unwrap();
    assert!(t > 0, "reader busy timeout: {t} ms");
    assert!(w > 0, "writer busy timeout: {w} ms");
}

#[test]
fn a_write_can_describe_a_named_table() {
    let a = Machine::new(A);
    let (name, _) = a.store.write(&P, |tx| {
        Ok::<String, Error>(tx.conn().query_row("PRAGMA main.table_list('note')", [], |r| r.get("name"))?)
    }).unwrap();
    assert_eq!(name, "note");
}
