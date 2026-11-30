//! code.md 4.5: the SQLite backend behind ports. Two example owners (`port::notes`,
//! `port::tally`) write and read through their ports only; their adapter is `port::sqlite`.

mod common;
mod port;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::*;
use port::notes::{self, NotesStore, note};
use port::tally::{self, TallyStore};
use tempfile::TempDir;
use workriver_store::rusqlite::Connection;
use workriver_store::{Error, Replace, Schema, Sqlite, Version};
use workriver_unit::{Backend, Fault, FaultKind, Side};

/// A machine's backend over its own data directory.
struct Node {
    dir: TempDir,
    b: Sqlite,
}

fn node(id: &str) -> Node {
    node_with(id, &schema())
}

fn node_with(id: &str, schema: &Schema) -> Node {
    let dir = TempDir::new().unwrap();
    let b = Sqlite::open(&db(dir.path()), &mid(id), schema).unwrap();
    Node { dir, b }
}

fn mine(id: &str) -> Side {
    Side::Machine(mid(id))
}

/// Every call of the hook, as the table names it got, sorted.
fn listen(b: &Sqlite) -> Arc<Mutex<Vec<Vec<String>>>> {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&calls);
    b.on_commit(move |tables: &[&str]| {
        let mut t: Vec<String> = tables.iter().map(|s| s.to_string()).collect();
        t.sort();
        seen.lock().unwrap().push(t);
    });
    calls
}

fn calls(c: &Arc<Mutex<Vec<Vec<String>>>>) -> Vec<Vec<String>> {
    c.lock().unwrap().clone()
}

fn kind<T: std::fmt::Debug>(r: Result<T, Fault>) -> FaultKind {
    r.unwrap_err().kind
}

#[test]
fn two_owners_write_in_one_unit() {
    let a = node(A);
    let hook = listen(&a.b);
    let wrote = a.b.write(&Side::Project, |u| {
        notes::add(&a.b, u, &note("n1", "one"))?;
        a.b.bump(u, "notes")
    });
    assert_eq!(wrote, Ok(1));
    assert_eq!(notes::read(&a.b, "n1"), Ok(Some(note("n1", "one"))));
    assert_eq!(tally::read(&a.b, "notes"), Ok(Some(1)));
    // One unit, one commit: one packet holding both owners' rows, one notice naming both.
    let packets = a.b.read_handle().packets_after(&P, 0).unwrap().unwrap();
    assert_eq!(packets.len(), 1);
    assert_eq!(calls(&hook), vec![vec!["counter".to_string(), "note".to_string()]]);

    // When the second owner fails, the first owner's write goes too.
    let failed = a.b.write(&Side::Project, |u| {
        notes::add(&a.b, u, &note("n2", "two"))?;
        a.b.bump(u, "notes")?;
        Err::<(), _>(Fault::new(FaultKind::Refused, "the second owner refuses"))
    });
    assert_eq!(kind(failed), FaultKind::Refused);
    assert_eq!(notes::read(&a.b, "n2"), Ok(None));
    assert_eq!(tally::read(&a.b, "notes"), Ok(Some(1)));
    assert_eq!(a.b.read_handle().packets_after(&P, 0).unwrap().unwrap().len(), 1);
}

#[test]
fn a_unit_reads_its_own_writes_and_nobody_else_does_before_it_commits() {
    let a = node(A);
    let r = a.b.write(&mine(A), |u| {
        assert_eq!(a.b.note(Sqlite::view(u), "n1")?, None);
        notes::add(&a.b, u, &note("n1", "one"))?;
        let own = a.b.note(Sqlite::view(u), "n1")?;
        // A consistent read beside the unit does not see it yet.
        let beside = notes::read(&a.b, "n1")?;
        // The rule of `notes` reads it too: a second add is refused in the same unit.
        let again = notes::add(&a.b, u, &note("n1", "other"))?;
        Ok::<_, Fault>((own, beside, again))
    });
    assert_eq!(r, Ok((Some(note("n1", "one")), None, false)));
    assert_eq!(notes::read(&a.b, "n1"), Ok(Some(note("n1", "one"))));
}

#[test]
fn a_machine_side_of_another_machine_is_refused() {
    let a = node(A);
    let ran = AtomicBool::new(false);
    let r = a.b.write(&mine(B), |u| {
        ran.store(true, Ordering::Relaxed);
        notes::add(&a.b, u, &note("n1", "one"))
    });
    let f = r.unwrap_err();
    assert_eq!(f.kind, FaultKind::Refused, "{f}");
    assert!(!ran.load(Ordering::Relaxed), "the closure never runs for a side this machine does not write");
    assert_eq!(notes::read(&a.b, "n1"), Ok(None));
    // Its own machine and the project are written.
    assert_eq!(notes::write(&a.b, &mine(A), &note("n1", "one")), Ok(true));
    assert_eq!(notes::write(&a.b, &Side::Project, &note("n2", "two")), Ok(true));
}

#[test]
fn a_copy_not_based_on_the_present_schema_is_unavailable() {
    let a = node(A);
    notes::write(&a.b, &Side::Project, &note("n1", "one")).unwrap();
    let Node { dir, b } = a;
    drop(b);
    let v2 = Schema::new(vec![Version { tables: vec![NOTE, COUNTER], step: create_v1 }, Version { tables: vec![NOTE, COUNTER], step: |_| Ok(()) }]).unwrap();
    let b = Sqlite::open(&db(dir.path()), &mid(A), &v2).unwrap();
    // The project stream waits for a whole content (data.md 5.5); this machine's own does not.
    let f = notes::write(&b, &Side::Project, &note("n2", "two")).unwrap_err();
    assert_eq!(f.kind, FaultKind::Unavailable, "{f}");
    assert_eq!(notes::write(&b, &mine(A), &note("n3", "three")), Ok(true));
    // Re-based, it is written again.
    b.rebase_own_project().unwrap();
    assert_eq!(notes::write(&b, &Side::Project, &note("n2", "two")), Ok(true));
}

#[test]
fn a_row_that_is_not_its_record_is_broken() {
    let a = node(A);
    Connection::open(db(a.dir.path())).unwrap().execute_batch("INSERT INTO note(id, owner, text) VALUES ('bad', 'hub', X'00')").unwrap();
    let f = notes::read(&a.b, "bad").unwrap_err();
    assert_eq!(f.kind, FaultKind::Broken, "{f}");
    // The same read inside a unit fails the unit, and nothing is written.
    let f = notes::write(&a.b, &Side::Project, &note("bad", "x")).unwrap_err();
    assert_eq!(f.kind, FaultKind::Broken, "{f}");
    assert!(a.b.read_handle().packets_after(&P, 0).unwrap().unwrap().is_empty());
}

#[test]
fn a_notice_reaches_on_commit_after_the_commit_and_not_after_a_rollback() {
    let a = Arc::new(node(A));
    let committed = Arc::new(Mutex::new(Vec::new()));
    {
        let (seen, a2) = (Arc::clone(&committed), Arc::downgrade(&a));
        a.b.on_commit(move |_: &[&str]| {
            // What the notice is about can already be read from outside the unit.
            let a = a2.upgrade().unwrap();
            seen.lock().unwrap().push(notes::read(&a.b, "n1").unwrap());
        });
    }
    let hook = listen(&a.b);
    notes::write(&a.b, &Side::Project, &note("n1", "one")).unwrap();
    assert_eq!(calls(&hook), vec![vec!["note".to_string()]]);
    assert_eq!(*committed.lock().unwrap(), vec![Some(note("n1", "one"))]);

    // A unit that fails, after writing, is rolled back and tells nobody.
    let r = a.b.write(&Side::Project, |u| {
        notes::add(&a.b, u, &note("n2", "two"))?;
        Err::<(), _>(Fault::new(FaultKind::Refused, "no"))
    });
    assert!(r.is_err());
    // So is a unit refused by the store's check (a row of another owner in P).
    let r = a.b.write(&Side::Project, |u| {
        u.conn().execute("INSERT INTO note(id, owner, text) VALUES ('n3', 'someone', 'x')", []).map_err(|e| Fault::from(Error::from(e)))?;
        Ok::<_, Fault>(())
    });
    assert_eq!(kind(r), FaultKind::Refused);
    // And a unit that changes nothing has nothing to tell.
    a.b.write(&Side::Project, |u| a.b.note(Sqlite::view(u), "n1")).unwrap();
    assert_eq!(calls(&hook).len(), 1);
    assert_eq!(committed.lock().unwrap().len(), 1);
}

#[test]
fn the_hook_runs_outside_the_lock() {
    let a = Arc::new(node(A));
    let (tx, rx) = mpsc::channel();
    let first = AtomicBool::new(true);
    let weak = Arc::downgrade(&a);
    a.b.on_commit(move |_: &[&str]| {
        if !first.swap(false, Ordering::Relaxed) {
            return;
        }
        // Another thread writes while the hook runs: it would wait for ever on a held lock.
        let a = weak.upgrade().unwrap();
        let (done, wait) = mpsc::channel();
        std::thread::spawn(move || done.send(notes::write(&a.b, &Side::Project, &note("n2", "two"))).unwrap());
        tx.send(wait.recv_timeout(Duration::from_secs(10))).unwrap();
    });
    notes::write(&a.b, &Side::Project, &note("n1", "one")).unwrap();
    assert_eq!(rx.recv().unwrap(), Ok(Ok(true)));
}

/// A local table: unsynced, not registered (data.md 6.3: `token`, `route`).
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
fn a_write_of_local_tables_only_reaches_the_hook_without_a_packet() {
    let a = node_with(A, &with_token());
    let hook = listen(&a.b);
    a.b.write(&Side::Project, |u| u.conn().execute("INSERT INTO token(id, holder) VALUES ('t1', 'x')", []).map_err(|e| Fault::from(Error::from(e)))).unwrap();
    assert_eq!(calls(&hook), vec![vec!["token".to_string()]]);
    assert!(a.b.read_handle().packets_after(&P, 0).unwrap().unwrap().is_empty());
    // With a synced change in the same unit, both are told in one notice.
    a.b.write(&Side::Project, |u| {
        u.conn().execute("UPDATE token SET holder = 'y'", []).map_err(|e| Fault::from(Error::from(e)))?;
        notes::add(&a.b, u, &note("n1", "one"))
    })
    .unwrap();
    assert_eq!(calls(&hook)[1], vec!["note".to_string(), "token".to_string()]);
}

/// An error of the exchange: the store's, or an owner's read in the verification. The
/// payloads are shown when a test fails.
#[derive(Debug)]
#[allow(dead_code)]
enum Exchange {
    Store(Error),
    Fault(Fault),
    Refused,
}

impl From<Error> for Exchange {
    fn from(e: Error) -> Exchange {
        Exchange::Store(e)
    }
}

impl From<Fault> for Exchange {
    fn from(f: Fault) -> Exchange {
        Exchange::Fault(f)
    }
}

#[test]
fn an_apply_gives_its_verification_a_view_and_reaches_the_hook() {
    let (a, b) = (node(A), node(B));
    notes::write(&a.b, &Side::Project, &note("n1", "one")).unwrap();
    notes::write(&a.b, &Side::Project, &note("n2", "two")).unwrap();
    let packets = a.b.read_handle().packets_after(&P, 0).unwrap().unwrap();
    let hook = listen(&b.b);

    // The verification reads through the owner's port, in the apply's transaction.
    let applied = b.b.apply_verified(&packets[0], |view| {
        assert_eq!(b.b.note(view, "n1")?, Some(note("n1", "one")));
        Ok::<_, Exchange>(())
    });
    assert!(matches!(applied, Ok(workriver_store::Applied::Applied(_))), "{applied:?}");
    assert_eq!(calls(&hook), vec![vec!["note".to_string()]]);

    // A refusal rolls the apply back and tells nobody.
    let refused = b.b.apply_verified(&packets[1], |view| match b.b.note(view, "n2")? {
        Some(_) => Err(Exchange::Refused),
        None => Ok(()),
    });
    assert!(matches!(refused, Err(Exchange::Refused)), "{refused:?}");
    assert_eq!(notes::read(&b.b, "n2"), Ok(None));
    assert_eq!(calls(&hook).len(), 1);

    // A plain apply reaches the hook too.
    b.b.apply(&packets[1]).unwrap();
    assert_eq!(notes::read(&b.b, "n2"), Ok(Some(note("n2", "two"))));
    assert_eq!(calls(&hook).len(), 2);
}

#[test]
fn a_whole_content_gives_its_verification_a_view_and_reaches_the_hook() {
    let (a, b) = (node(A), node(B));
    notes::write(&a.b, &Side::Project, &note("n1", "one")).unwrap();
    let whole = a.b.read_handle().build_whole(&P).unwrap();
    let hook = listen(&b.b);
    let seen = b.b.apply_whole_verified(&whole, Replace::Ordinary, |view| {
        assert_eq!(b.b.note(view, "n1")?, Some(note("n1", "one")));
        Ok::<_, Exchange>(())
    });
    assert!(seen.is_ok(), "{seen:?}");
    assert_eq!(notes::read(&b.b, "n1"), Ok(Some(note("n1", "one"))));
    assert_eq!(calls(&hook), vec![vec!["note".to_string()]]);

    // A whole content that empties the stream names what it emptied.
    let empty = node(H).b.read_handle().build_whole(&P).unwrap();
    b.b.apply_whole(&empty, Replace::Regardless).unwrap();
    assert_eq!(notes::read(&b.b, "n1"), Ok(None));
    assert_eq!(calls(&hook)[1], vec!["note".to_string()]);
}

#[test]
fn the_stream_api_is_reached_through_the_backend() {
    let a = node(A);
    notes::write(&a.b, &mine(A), &note("n1", "one")).unwrap();
    assert_eq!(a.b.machine(), &m(A));
    assert_eq!(a.b.schema_version(), 1);
    assert_eq!(a.b.trim(&m(A), &[1], 0).unwrap(), 1);
    assert!(a.b.read_handle().packets_after(&m(A), 0).unwrap().is_none(), "trimmed");
}

#[test]
fn a_read_is_one_snapshot_while_writes_commit_beside_it() {
    let a = node(A);
    notes::write(&a.b, &Side::Project, &note("n1", "one")).unwrap();
    let r = a.b.read(|view| {
        let before = a.b.note(view, "n1")?;
        // A unit commits beside the read (a test may; a port's closure opens nothing else).
        notes::write(&a.b, &Side::Project, &note("n2", "two"))?;
        Ok::<_, Fault>((before, a.b.note(view, "n2")?))
    });
    assert_eq!(r, Ok((Some(note("n1", "one")), None)));
    assert_eq!(notes::read(&a.b, "n2"), Ok(Some(note("n2", "two"))));
}

#[test]
fn a_panic_inside_a_unit_writes_nothing_and_the_backend_goes_on() {
    let a = node(A);
    let hook = listen(&a.b);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        a.b.write(&Side::Project, |u| -> Result<(), Fault> {
            notes::add(&a.b, u, &note("n1", "one"))?;
            panic!("the caller's code panics")
        })
    }));
    assert!(r.is_err(), "it panicked");
    assert_eq!(notes::read(&a.b, "n1"), Ok(None));
    assert_eq!(notes::write(&a.b, &Side::Project, &note("n1", "one")), Ok(true));
    assert_eq!(calls(&hook).len(), 1);
}
