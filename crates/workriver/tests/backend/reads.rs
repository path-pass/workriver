//! The read connections kept from one read to the next (data.md section 4, rule 1).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use workriver::store::{Error, READERS, Sqlite};
use workriver_unit::{Backend, Fault, FaultKind};

use crate::common::{Db, db, notes, number};

/// Marks the connection a read is given now, or tells whether it is a marked one.
fn mark(b: &Sqlite) {
    b.read_handle().reader().unwrap().execute_batch("PRAGMA cache_size = -1234").unwrap();
}
fn marked(b: &Sqlite) -> bool {
    number(b, "PRAGMA cache_size") == -1234
}

#[test]
fn a_read_is_given_the_connection_the_last_one_left() {
    let a = Db::new();
    mark(&a.b);
    for _ in 0..3 {
        assert!(marked(&a.b), "opened anew");
        a.b.read(|v| Ok::<_, Fault>(assert_eq!(v.conn().query_row("PRAGMA cache_size", [], |r| r.get::<_, i64>(0)).unwrap(), -1234))).unwrap();
    }
}

#[test]
fn each_read_sees_what_was_committed_before_it() {
    let a = Db::new();
    for n in 1..=5 {
        a.sql(&format!("INSERT INTO note VALUES ('n{n}', 'x')")).unwrap();
        assert_eq!(notes(&a.b).len(), n);
        assert_eq!(a.b.read(|v| Ok::<_, Fault>(v.conn().query_row("SELECT count(*) FROM note", [], |r| r.get::<_, usize>(0)).unwrap())).unwrap(), n);
    }
}

/// A transaction left open would show what was there when it began, to every later read.
#[test]
fn a_connection_left_inside_a_transaction_is_given_to_no_later_read() {
    let a = Db::new();
    a.sql("INSERT INTO note VALUES ('n1', 'x')").unwrap();
    {
        let left = a.b.read_handle().reader().unwrap();
        left.execute_batch("PRAGMA cache_size = -1234; BEGIN").unwrap();
        assert_eq!(left.query_row("SELECT count(*) FROM note", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }
    a.sql("INSERT INTO note VALUES ('n2', 'x')").unwrap();
    assert_eq!(notes(&a.b).len(), 2);
    assert!(!marked(&a.b));
}

/// A read that fails or panics ends its transaction, and the next one reads the newest.
#[test]
fn a_read_that_fails_or_panics_leaves_nothing_to_the_next() {
    let a = Db::new();
    a.sql("INSERT INTO note VALUES ('n1', 'x')").unwrap();
    let count = |v: &workriver::store::View<'_>| v.conn().query_row("SELECT count(*) FROM note", [], |r| r.get::<_, i64>(0)).unwrap();
    let failed: Result<(), Fault> = a.b.read(|v| Err(Fault::new(FaultKind::Refused, count(v).to_string())));
    assert_eq!(failed.unwrap_err().detail, "1");
    catch_unwind(AssertUnwindSafe(|| a.b.read::<(), Fault>(|v| panic!("{}", count(v))))).unwrap_err();
    a.sql("INSERT INTO note VALUES ('n2', 'x')").unwrap();
    assert_eq!(a.b.read(|v| Ok::<_, Fault>(count(v))).unwrap(), 2);
}

#[test]
fn every_connection_only_reads_and_waits_for_a_lock_as_long_as_the_writer() {
    let a = Db::new();
    let all: Vec<_> = (0..READERS).map(|_| a.b.read_handle().reader().unwrap()).collect();
    for r in &all {
        assert!(r.execute("INSERT INTO note VALUES ('n1', 'x')", []).is_err());
        assert_eq!(r.query_row("PRAGMA busy_timeout", [], |r| r.get::<_, i64>(0)).unwrap(), 5000);
    }
}

/// With every connection in use a read waits: for the first that comes back, and no longer
/// than for a lock.
#[test]
fn a_read_waits_for_a_connection_and_not_for_ever() {
    let a = Db::new();
    let mut all: Vec<_> = (0..READERS).map(|_| a.b.read_handle().reader().unwrap()).collect();
    std::thread::scope(|s| {
        let (tell, told) = mpsc::channel();
        let b = &a.b;
        s.spawn(move || tell.send(number(b, "SELECT 7")).unwrap());
        assert!(told.recv_timeout(Duration::from_millis(300)).is_err(), "one more than the most");
        all.pop();
        assert_eq!(told.recv_timeout(Duration::from_secs(60)).unwrap(), 7);
    });
    all.push(a.b.read_handle().reader().unwrap());
    let start = Instant::now();
    let e = a.b.read(|_| Ok::<_, Fault>(())).unwrap_err();
    assert_eq!(e.kind, FaultKind::Unavailable, "{e}");
    assert!((5..25).contains(&start.elapsed().as_secs()), "{:?}", start.elapsed());
}

/// The writer's is the last connection to close: it folds the log into the file. The pool's own
/// thread, which opens a read's connection, may keep it a moment longer than the read that was
/// given it: closed in that moment, a store leaves its log to the next opening. So one that did
/// is made again, and left longer before it closes; closing the writer first would leave it
/// every time.
#[test]
fn a_store_that_closes_leaves_one_file_and_reads_no_more() {
    let folds_its_log = |before_it_closes| {
        let Db { dir, b } = Db::new();
        b.write(|u| Ok::<_, Fault>(u.conn().execute_batch("INSERT INTO note VALUES ('n1', 'x')").unwrap())).unwrap();
        assert_eq!(notes(&b).len(), 1);
        let kept = b.read_handle();
        let log = dir.path().join("main.sqlite-wal");
        assert!(log.exists());
        std::thread::sleep(before_it_closes);
        drop(b);
        assert!(db(dir.path()).exists());
        assert!(matches!(kept.reader().err(), Some(Error::Closed)));
        !log.exists()
    };
    assert!([0, 10, 100, 1000, 5000].map(Duration::from_millis).into_iter().any(folds_its_log), "the log is there every time");
}

/// Opening the store opens the file itself, before any pool: what cannot be opened is said at
/// once, never waited for.
#[test]
fn a_file_that_cannot_be_opened_stops_the_opening_at_once() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::create_dir(db(dir.path())).unwrap();
    let start = Instant::now();
    assert!(matches!(Sqlite::open(&db(dir.path()), &crate::common::schema()), Err(Error::Sql(_))));
    assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
}
