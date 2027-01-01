//! code.md 4.5: the SQLite backend behind ports. Two example owners (`port::notes`,
//! `port::tally`) write and read through their ports only; their adapter is `port::sqlite`.

use crate::common;
use crate::port;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use port::notes::{self, NotesStore, note};
use port::tally::{self, TallyStore};
use tempfile::TempDir;
use workriver::store::rusqlite::{Connection, Row, ToSql};
use workriver::store::{Error, Raised, Schema, Sqlite, Version, fault};
use workriver_unit::{Backend, Fault, FaultKind};

/// Every call of the hook, as the table names it got, sorted.
fn listen(b: &Sqlite) -> Arc<Mutex<Vec<Vec<String>>>> {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&calls);
    b.on_commit(move |tables: &[&str], _: &Raised| {
        let mut t: Vec<String> = tables.iter().map(|t| t.to_string()).collect();
        t.sort();
        seen.lock().unwrap().push(t);
    });
    calls
}

fn calls(c: &Arc<Mutex<Vec<Vec<String>>>>) -> Vec<Vec<String>> {
    c.lock().unwrap().clone()
}

fn told(tables: &[&[&str]]) -> Vec<Vec<String>> {
    tables.iter().map(|t| t.iter().map(|s| s.to_string()).collect()).collect()
}

fn kind<T: std::fmt::Debug>(r: Result<T, Fault>) -> FaultKind {
    r.unwrap_err().kind
}

#[test]
fn two_owners_write_in_one_unit() {
    let a = Db::new();
    let hook = listen(&a.b);
    let wrote = a.b.write(|u| {
        notes::add(&a.b, u, &note("n1", "one"))?;
        a.b.bump(u, "notes")
    });
    assert_eq!(wrote, Ok(1));
    assert_eq!(notes::read(&a.b, "n1"), Ok(Some(note("n1", "one"))));
    assert_eq!(tally::read(&a.b, "notes"), Ok(Some(1)));
    // One unit, one commit: one notice naming both.
    assert_eq!(calls(&hook), told(&[&["counter", "note"]]));

    // When the second owner fails, the first owner's write goes too.
    let failed = a.b.write(|u| {
        notes::add(&a.b, u, &note("n2", "two"))?;
        a.b.bump(u, "notes")?;
        Err::<(), _>(Fault::new(FaultKind::Refused, "the second owner refuses"))
    });
    assert_eq!(kind(failed), FaultKind::Refused);
    assert_eq!(notes::read(&a.b, "n2"), Ok(None));
    assert_eq!(tally::read(&a.b, "notes"), Ok(Some(1)));
    assert_eq!(calls(&hook).len(), 1);
}

#[test]
fn a_unit_reads_its_own_writes_and_nobody_else_does_before_it_commits() {
    let a = Db::new();
    let r = a.b.write(|u| {
        assert_eq!(a.b.note(Sqlite::view(u), "n1")?, None);
        notes::add(&a.b, u, &note("n1", "one"))?;
        let own = a.b.note(Sqlite::view(u), "n1")?;
        // A consistent read beside the unit does not see it yet.
        let beside = std::thread::scope(|s| s.spawn(|| notes::read(&a.b, "n1")).join().unwrap())?;
        // The rule of `notes` reads it too: a second add is refused in the same unit.
        let again = notes::add(&a.b, u, &note("n1", "other"))?;
        Ok::<_, Fault>((own, beside, again))
    });
    assert_eq!(r, Ok((Some(note("n1", "one")), None, false)));
    assert_eq!(notes::read(&a.b, "n1"), Ok(Some(note("n1", "one"))));
}

#[test]
fn a_row_that_is_not_its_record_is_broken() {
    let a = Db::new();
    Connection::open(a.path()).unwrap().execute_batch("INSERT INTO note(id, text) VALUES ('bad', X'00')").unwrap();
    let f = notes::read(&a.b, "bad").unwrap_err();
    assert_eq!(f.kind, FaultKind::Broken, "{f}");
    // The same read inside a unit fails the unit, and nothing is written.
    let hook = listen(&a.b);
    let f = notes::write(&a.b, &note("bad", "x")).unwrap_err();
    assert_eq!(f.kind, FaultKind::Broken, "{f}");
    assert_eq!(number(&a.b, "SELECT count(*) FROM note"), 1);
    assert!(calls(&hook).is_empty());
}

#[test]
fn a_notice_reaches_on_commit_after_the_commit_and_not_after_a_rollback() {
    let a = Arc::new(Db::new());
    let committed = Arc::new(Mutex::new(Vec::new()));
    {
        let (seen, a2) = (Arc::clone(&committed), Arc::downgrade(&a));
        a.b.on_commit(move |_: &[&str], _: &Raised| {
            // What the notice is about can already be read from outside the unit.
            let a = a2.upgrade().unwrap();
            seen.lock().unwrap().push(notes::read(&a.b, "n1").unwrap());
        });
    }
    let hook = listen(&a.b);
    notes::write(&a.b, &note("n1", "one")).unwrap();
    assert_eq!(calls(&hook), told(&[&["note"]]));
    assert_eq!(*committed.lock().unwrap(), vec![Some(note("n1", "one"))]);

    // A unit that fails, after writing, is rolled back and tells nobody.
    let r = a.b.write(|u| {
        notes::add(&a.b, u, &note("n2", "two"))?;
        Err::<(), _>(Fault::new(FaultKind::Refused, "no"))
    });
    assert!(r.is_err());
    // And a unit that only reads has nothing to tell.
    a.b.write(|u| a.b.note(Sqlite::view(u), "n1")).unwrap();
    assert_eq!(calls(&hook).len(), 1);
    assert_eq!(committed.lock().unwrap().len(), 1);
}

#[test]
fn a_unit_whose_statements_match_no_row_sends_no_notice() {
    let a = Db::new();
    a.sql("INSERT INTO note VALUES ('n1', 'one')").unwrap();
    let hook = listen(&a.b);
    a.sql(
        "UPDATE note SET text = 'x' WHERE id = 'none';
         DELETE FROM note WHERE id = 'none';
         INSERT INTO counter SELECT name, next FROM counter WHERE next < 0;",
    )
    .unwrap();
    assert!(calls(&hook).is_empty(), "{:?}", calls(&hook));
}

#[test]
fn a_rolled_back_unit_sends_no_notice_and_its_tables_are_not_told_with_the_next() {
    let a = Db::new();
    let hook = listen(&a.b);
    let r = a.b.write(|u| {
        notes::add(&a.b, u, &note("n1", "one"))?;
        a.b.bump(u, "notes")?;
        Err::<(), _>(Fault::new(FaultKind::Refused, "rolled back"))
    });
    assert_eq!(kind(r), FaultKind::Refused);
    assert!(calls(&hook).is_empty());
    // The next unit's notice names only what it changed itself.
    a.b.write(|u| a.b.bump(u, "notes")).unwrap();
    assert_eq!(calls(&hook), told(&[&["counter"]]));
}

#[test]
fn a_cached_statement_run_again_in_a_later_unit_is_reported_again() {
    let a = Db::new();
    let hook = listen(&a.b);
    for id in ["n1", "n2"] {
        a.b.write(|u| {
            u.conn().prepare_cached("INSERT INTO note(id, text) VALUES (?1, 'x')").map_err(fault)?.execute([id]).map_err(fault)
        })
        .unwrap();
    }
    assert_eq!(calls(&hook), told(&[&["note"], &["note"]]));
}

#[test]
fn a_unit_whose_transaction_ended_inside_it_fails_and_commits_nothing() {
    for sql in [
        // The commit hook turns it into a rollback; the closure goes on without the error.
        "COMMIT",
        "ROLLBACK",
        "ROLLBACK; BEGIN",
        // SQLite ends the transaction itself; a savepoint starts another.
        "INSERT OR ROLLBACK INTO note VALUES ('n0', 'duplicate')",
    ] {
        let a = Db::new();
        a.sql("INSERT INTO note VALUES ('n0', 'kept')").unwrap();
        let hook = listen(&a.b);
        let r = a.b.write(|u| {
            u.conn().execute("INSERT INTO note VALUES ('n1', 'lost')", []).map_err(fault)?;
            let _ = u.conn().execute_batch(sql);
            if u.conn().is_autocommit() {
                u.conn().execute_batch("SAVEPOINT fresh; INSERT INTO note VALUES ('n2', 'lost')").map_err(fault)?;
            }
            Ok::<_, Fault>(())
        });
        let f = r.unwrap_err();
        assert_eq!(f.detail, Error::TransactionLost.to_string(), "{sql}: {f}");
        assert_eq!(f.kind, FaultKind::Unavailable, "{sql}: {f}");
        assert_eq!(a.notes(), vec![("n0".into(), Some("kept".into()))], "{sql}");
        assert!(calls(&hook).is_empty(), "{sql}");
        // The backend goes on.
        assert_eq!(notes::write(&a.b, &note("n3", "three")), Ok(true), "{sql}");
    }
}

#[test]
fn a_listener_panic_preserves_the_write_and_the_next_notice() {
    let a = Db::new();
    let (tx, rx) = mpsc::channel();
    drop(rx);
    a.b.on_commit(move |_, _| tx.send(()).expect("forward the notice"));
    let hook = listen(&a.b);

    assert_eq!(notes::write(&a.b, &note("n", "one")), Ok(true));
    assert_eq!(notes::read(&a.b, "n"), Ok(Some(note("n", "one"))));
    assert_eq!(calls(&hook), told(&[&["note"]]));
}

#[test]
fn a_panicking_listener_payload_does_not_interrupt_delivery() {
    struct Payload;
    impl Drop for Payload {
        fn drop(&mut self) {
            panic!("could not clean up the payload");
        }
    }
    let a = Db::new();
    a.b.on_commit(|_, _| std::panic::panic_any(Payload));
    let hook = listen(&a.b);
    let write = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| notes::write(&a.b, &note("n", "one"))));
    // If the original payload escapes, the test runner must not run its destructor.
    assert_eq!(write.map_err(std::mem::forget), Ok(Ok(true)));
    assert_eq!(calls(&hook), told(&[&["note"]]));
}

#[test]
fn the_hook_runs_outside_the_lock() {
    let a = Arc::new(Db::new());
    let (tx, rx) = mpsc::channel();
    let first = AtomicBool::new(true);
    let weak = Arc::downgrade(&a);
    a.b.on_commit(move |_: &[&str], _: &Raised| {
        if !first.swap(false, Ordering::Relaxed) {
            return;
        }
        // Another thread writes while the hook runs: it would wait for ever on a held lock.
        let a = weak.upgrade().unwrap();
        let (done, wait) = mpsc::channel();
        std::thread::spawn(move || done.send(notes::write(&a.b, &note("n2", "two"))).unwrap());
        tx.send(wait.recv_timeout(Duration::from_secs(10))).unwrap();
    });
    notes::write(&a.b, &note("n1", "one")).unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), Ok(Ok(true)));
}

/// A local table: kept by its owner, not registered.
fn with_token() -> Schema {
    Schema::new(vec![Version {
        tables: vec![NOTE, COUNTER],
        step: |c| {
            create_v1(c)?;
            c.execute_batch("CREATE TABLE token(id TEXT NOT NULL PRIMARY KEY, holder TEXT NOT NULL)")
        },
    }])
    .unwrap()
}

#[test]
fn a_write_of_a_table_that_is_not_registered_is_reported_by_name() {
    let a = Db::with(&with_token());
    let hook = listen(&a.b);
    a.b.write(|u| u.conn().execute("INSERT INTO token(id, holder) VALUES ('t1', 'x')", []).map_err(fault)).unwrap();
    assert_eq!(calls(&hook), told(&[&["token"]]));
    // With a registered table in the same unit, both are told in one notice.
    a.b.write(|u| {
        u.conn().execute("UPDATE token SET holder = 'y' WHERE id = 't1'", []).map_err(fault)?;
        notes::add(&a.b, u, &note("n1", "one"))
    })
    .unwrap();
    assert_eq!(calls(&hook)[1], vec!["note".to_string(), "token".to_string()]);
}

/// A string from a row, as one adapter decodes it.
type Decode = fn(&Row<'_>) -> workriver::store::rusqlite::Result<String>;

#[test]
fn a_read_of_a_damaged_local_table_is_broken() {
    const RENAME: &str = "ALTER TABLE token RENAME COLUMN holder TO old_holder";
    const DROP: &str = "ALTER TABLE token DROP COLUMN holder";
    // (the damage, the adapter's statement and decoding, a word of the diagnostic)
    let cases: [(&str, &str, Decode, &str); 6] = [
        (RENAME, "SELECT holder FROM token", |r| r.get(0), "holder"),
        ("DROP TABLE token", "SELECT holder FROM token", |r| r.get(0), "token"),
        (RENAME, "SELECT * FROM token", |r| r.get("holder"), "Invalid column name: holder"),
        (RENAME, "SELECT count(*) FROM token JOIN (SELECT 'owner' AS holder) USING(holder)", |r| r.get::<_, i64>(0).map(|n| n.to_string()), "cannot join using column holder"),
        (DROP, "SELECT * FROM token", |r| r.get(1), "Invalid column index: 1"),
        (DROP, "WITH t(id,holder) AS (SELECT * FROM token) SELECT holder FROM t", |r| r.get(0), "table t"),
    ];
    for (damage, sql, decode, diagnostic) in cases {
        let a = Db::with(&with_token());
        a.b.write(|u| u.conn().execute("INSERT INTO token(id, holder) VALUES ('t1', 'owner')", []).map_err(fault)).unwrap();
        let read = |b: &Sqlite| b.read(|v| v.conn().query_row(sql, [], decode).map_err(fault));
        assert!(read(&a.b).is_ok(), "{sql}");
        let (_dir, b) = a.reopen(damage, &with_token());
        let f = read(&b.unwrap()).unwrap_err();
        assert_eq!(f.kind, FaultKind::Broken, "{sql}: {f}");
        assert!(f.detail.contains(diagnostic), "{sql}: {f}");
    }
}

#[test]
fn a_write_of_a_damaged_local_table_is_broken() {
    for (damage, sql) in [
        ("ALTER TABLE token RENAME COLUMN holder TO old_holder", "INSERT INTO token(id, holder) VALUES ('t2', 'x')"),
        ("DROP TABLE token", "INSERT INTO token(id, holder) VALUES ('t2', 'x')"),
        // A positional insert after a column is lost.
        ("ALTER TABLE token DROP COLUMN holder", "INSERT INTO token VALUES ('t2', 'writer')"),
    ] {
        let a = Db::with(&with_token());
        let write = |b: &Sqlite| b.write(|u| u.conn().execute(sql, []).map_err(fault));
        assert_eq!(write(&a.b), Ok(1), "{sql}");
        let (_dir, b) = a.reopen(damage, &with_token());
        let f = write(&b.unwrap()).unwrap_err();
        assert_eq!(f.kind, FaultKind::Broken, "{damage}: {f}");
    }
}

#[test]
fn faulty_adapter_sql_on_a_healthy_table_is_broken() {
    let a = Db::with(&with_token());
    let one = |sql: &str, params: &[&dyn ToSql]| a.b.read(|v| v.conn().query_row(sql, params, |r| r.get::<_, i64>(0)).map_err(fault));
    assert_eq!(one("SELECT count(*) FROM token", &[]), Ok(0));
    assert_eq!(one("SELECT abs(?1)", &[&-1]), Ok(1));
    let cases: [(&str, &[&dyn ToSql], &str); 4] = [
        ("SELECT count(*) FORM token", &[], "syntax error"),
        // A missing bind parameter.
        ("SELECT ?1 + ?2", &[&1], ""),
        // A function reporting a generic error.
        ("SELECT abs(?1)", &[&i64::MIN], "integer overflow"),
        (r#"SELECT "bad - column not present in both tables"(1)"#, &[], "no such function:"),
    ];
    for (sql, params, diagnostic) in cases {
        let f = one(sql, params).unwrap_err();
        assert_eq!(f.kind, FaultKind::Broken, "{sql}: {f}");
        assert!(f.detail.contains(diagnostic), "{sql}: {f}");
    }
}

#[test]
fn a_constraint_failure_is_refused() {
    let a = Db::with(&with_token());
    let insert = |sql: &str| a.b.write(|u| u.conn().execute(sql, []).map_err(fault));
    assert_eq!(insert("INSERT INTO token(id, holder) VALUES ('t1', 'owner')"), Ok(1));
    for (sql, diagnostic) in [
        ("INSERT INTO token(id, holder) VALUES ('t1', 'owner')", "UNIQUE constraint failed: token.id"),
        ("INSERT INTO token VALUES ('a', NULL)", "NOT NULL constraint failed: token.holder"),
    ] {
        let f = insert(sql).unwrap_err();
        assert_eq!(f.kind, FaultKind::Refused, "{f}");
        assert!(f.detail.contains(diagnostic), "{f}");
    }
}

#[test]
fn a_busy_writer_is_unavailable_until_the_lock_is_released() {
    let a = Db::with(&with_token());
    a.b.write(|u| u.conn().busy_timeout(Duration::ZERO).map_err(fault)).unwrap();
    let lock = Connection::open(a.path()).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let insert = || a.b.write(|u| u.conn().execute("INSERT INTO token VALUES ('a', 'writer')", []).map_err(fault));
    assert_eq!(kind(insert()), FaultKind::Unavailable);
    lock.execute_batch("ROLLBACK").unwrap();
    assert_eq!(insert(), Ok(1));
}

#[test]
fn an_invalid_database_filename_is_refused() {
    let dir = TempDir::new().unwrap();
    let e = Sqlite::open(&dir.path().join("x".repeat(512)), &schema()).err().expect("filename too long");
    assert!(matches!(&e, Error::Io(io) if io.kind() == std::io::ErrorKind::InvalidFilename), "{e}");
    assert_eq!(Fault::from(e).kind, FaultKind::Refused);
}

#[test]
fn a_read_is_one_snapshot_while_writes_commit_beside_it() {
    let a = Db::new();
    notes::write(&a.b, &note("n1", "one")).unwrap();
    let r = a.b.read(|view| {
        let before = a.b.note(view, "n1")?;
        std::thread::scope(|s| s.spawn(|| notes::write(&a.b, &note("n2", "two"))).join().unwrap())?;
        Ok::<_, Fault>((before, a.b.note(view, "n2")?))
    });
    assert_eq!(r, Ok((Some(note("n1", "one")), None)));
    assert_eq!(notes::read(&a.b, "n2"), Ok(Some(note("n2", "two"))));
}

#[test]
fn a_panic_inside_a_unit_writes_nothing_and_the_backend_goes_on() {
    let a = Db::new();
    let hook = listen(&a.b);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        a.b.write(|u| -> Result<(), Fault> {
            notes::add(&a.b, u, &note("n1", "one"))?;
            panic!("the caller's code panics")
        })
    }));
    assert!(r.is_err(), "it panicked");
    assert_eq!(notes::read(&a.b, "n1"), Ok(None));
    assert_eq!(notes::write(&a.b, &note("n1", "one")), Ok(true));
    assert_eq!(calls(&hook), told(&[&["note"]]));
}

#[test]
fn nested_write_is_refused_before_waiting_for_the_writer() {
    let (done, wait) = mpsc::channel();
    std::thread::spawn(move || {
        let a = Db::new();
        done.send(a.b.write(|_| notes::write(&a.b, &note("n", "nested")))).unwrap();
    });
    assert_eq!(kind(wait.recv_timeout(Duration::from_secs(5)).expect("nested write blocked")), FaultKind::Refused);
}

#[test]
fn nested_reads_and_writes_are_refused_inside_a_view_or_unit() {
    let a = Db::new();
    let nested_read = || notes::read(&a.b, "n");
    assert_eq!(kind(a.b.read(|_| nested_read())), FaultKind::Refused);
    assert_eq!(kind(a.b.read(|_| notes::write(&a.b, &note("n", "nested")))), FaultKind::Refused);
    assert_eq!(kind(a.b.write(|_| nested_read())), FaultKind::Refused);
}

/// What a test raises: the type the listeners below take.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Key(&'static str);

/// Every call of the hook, as what it was raised for as a [`Key`].
fn raises(b: &Sqlite) -> Arc<Mutex<Vec<Vec<Key>>>> {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&calls);
    b.on_commit(move |_: &[&str], raised: &Raised| seen.lock().unwrap().push(raised.of::<Key>().cloned().collect()));
    calls
}

fn raised(key: &'static str) -> Key {
    Key(key)
}

#[test]
fn what_a_unit_raised_is_handed_on_once_after_its_commit_in_the_order_raised() {
    let a = Db::new();
    let hook = raises(&a.b);
    let others = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&others);
    a.b.on_commit(move |_: &[&str], raised: &Raised| seen.lock().unwrap().extend(raised.of::<u32>().copied()));
    a.b.write(|u| {
        u.raise(raised("b"));
        notes::add(&a.b, u, &note("n1", "one"))?;
        u.raise(7u32);
        u.raise(raised("a"));
        Ok::<_, Fault>(())
    })
    .unwrap();
    // Each listener gets what was raised as its type, as it was raised, and nothing of another.
    assert_eq!(*hook.lock().unwrap(), vec![vec![raised("b"), raised("a")]]);
    assert_eq!(*others.lock().unwrap(), vec![7]);
    // The next unit hands on its own, and nothing of the one before.
    notes::write(&a.b, &note("n2", "two")).unwrap();
    assert_eq!(*hook.lock().unwrap(), vec![vec![raised("b"), raised("a")], vec![]]);
}

#[test]
fn what_a_unit_that_rolls_back_or_panics_raised_is_handed_on_to_nobody() {
    let a = Db::new();
    let hook = raises(&a.b);
    let failed = a.b.write(|u| {
        u.raise(raised("x"));
        notes::add(&a.b, u, &note("n1", "one"))?;
        Err::<(), _>(Fault::new(FaultKind::Refused, "no"))
    });
    assert_eq!(kind(failed), FaultKind::Refused);
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        a.b.write(|u| -> Result<(), Fault> {
            u.raise(raised("y"));
            notes::add(&a.b, u, &note("n1", "one"))?;
            panic!("the caller's code panics")
        })
    }));
    assert!(panicked.is_err());
    assert!(hook.lock().unwrap().is_empty(), "{:?}", hook.lock().unwrap());
    // The next unit that commits hands on only its own.
    a.b.write(|u| {
        u.raise(raised("z"));
        notes::add(&a.b, u, &note("n1", "one"))
    })
    .unwrap();
    assert_eq!(*hook.lock().unwrap(), vec![vec![raised("z")]]);
}
