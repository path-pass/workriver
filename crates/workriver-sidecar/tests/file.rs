//! The output file (sidecar.md 4.1, 4.2, section 7): `recorded`'s three answers, the reader
//! that holds no transaction open, a format this version does not know, bounded pages.

mod common;

use common::*;
use serde_json::json;
use workriver_sidecar::file::{Action, OpenError, PAGE_ROWS, Page, Reader, RecordRead, Recorded, Row, Step, Tx, Writer};
use workriver_sidecar::protocol::{Done, How};

#[test]
fn recorded_has_three_answers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let mut r = Rig::on(&path, 1);
        r.up();
        r.owed(vec![prompt("prompt:m1/human", 1, "quick")]);
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
        r.ask(prompt("prompt:m2/human", 1, "quick"));
    }
    // Found: done with its outcome; accepted (held); possibly issued.
    assert_eq!(Reader::recorded_at(&path, "prompt:m1/human"), RecordRead::Found(Recorded::Done(How::Done(Done::Prompted { turn: 1 }))));
    assert_eq!(Reader::recorded_at(&path, "prompt:m2/human"), RecordRead::Found(Recorded::Accepted));
    let mut w = Writer::open(&path, 1).unwrap().0;
    w.commit(&Tx {
        rows: vec![],
        actions: vec![Action { id: "order:o1".into(), generation: 1, kind: "stop".into(), target: json!({"stop": {"turn": 1}}), state: Step::PossiblyIssued, outcome: None, seq: None, at: "t".into() }],
    })
    .unwrap();
    assert_eq!(Reader::recorded_at(&path, "order:o1"), RecordRead::Found(Recorded::PossiblyIssued));
    // Absent in a file that opened: the id was never received.
    assert_eq!(Reader::recorded_at(&path, "prompt:m9/human"), RecordRead::AbsentInReadableFile);
    // A missing directory, a missing file, a file that is not one: they decide nothing.
    assert_eq!(Reader::recorded_at(&dir.path().join("gone/output.sqlite"), "prompt:m9/human"), RecordRead::Unreadable);
    assert_eq!(Reader::recorded_at(&dir.path().join("none.sqlite"), "prompt:m9/human"), RecordRead::Unreadable);
    assert!(!dir.path().join("none.sqlite").exists(), "a reader makes no file");
    std::fs::write(dir.path().join("junk.sqlite"), b"not a database, not at all, not even close to one").unwrap();
    assert_eq!(Reader::recorded_at(&dir.path().join("junk.sqlite"), "prompt:m9/human"), RecordRead::Unreadable);
}

#[test]
fn a_reader_holds_no_transaction_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let row = |seq: u64| Row { seq, generation: 1, turn: 0, kind: "message".into(), at: "t".into(), body: json!({"text": "x"}) };
    w.commit(&Tx { rows: (1..=10).map(row).collect(), actions: vec![] }).unwrap();
    let reader = Reader::open(&path).unwrap();
    assert_eq!(reader.page(Page::After(0), 5).unwrap().len(), 5);
    assert_eq!(reader.recorded("x"), RecordRead::AbsentInReadableFile);
    // Between reads the reader pins nothing: the writer commits and a full checkpoint
    // truncates the WAL.
    w.commit(&Tx { rows: (11..=20).map(row).collect(), actions: vec![] }).unwrap();
    let other = rusqlite::Connection::open(&path).unwrap();
    let (busy, _, _): (i64, i64, i64) = other.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!(busy, 0, "the checkpoint was blocked by a reader");
    assert_eq!(reader.head().unwrap(), 20);
}

#[test]
fn a_file_of_a_format_this_version_does_not_know_is_not_opened_for_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    drop(Writer::open(&path, 1).unwrap());
    rusqlite::Connection::open(&path).unwrap().execute("UPDATE meta SET value = '2' WHERE key = 'format'", []).unwrap();
    assert!(matches!(Writer::open(&path, 1), Err(OpenError::Format(f)) if f == "2"));
    assert!(Reader::open(&path).is_err());
}

#[test]
fn pages_are_bounded_and_read_from_either_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let big = "y".repeat(300 * 1024);
    w.commit(&Tx {
        rows: (1..=700).map(|seq| Row { seq, generation: 1, turn: 0, kind: "delta".into(), at: "t".into(), body: json!({"text": if seq > 680 { big.clone() } else { "x".into() }}) }).collect(),
        actions: vec![],
    })
    .unwrap();
    let r = Reader::open(&path).unwrap();
    let first = r.page(Page::After(0), 10_000).unwrap();
    assert_eq!(first.len(), PAGE_ROWS);
    assert_eq!(first[0].seq, 1);
    let last = r.page(Page::End, 10_000).unwrap();
    // 4 MiB of bodies at most: the last rows are 300 KiB each.
    assert!(last.len() < 20 && last.last().unwrap().seq == 700 && last.windows(2).all(|p| p[0].seq + 1 == p[1].seq));
    let before = r.page(Page::Before(100), 3).unwrap();
    assert_eq!(before.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![97, 98, 99]);
}

#[test]
fn rows_and_their_seq_survive_a_reopen_and_the_next_generation_continues_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let mut r = Rig::on(&path, 1);
        r.up();
    }
    let head = Reader::open(&path).unwrap().head().unwrap();
    let (_, loaded) = Writer::open(&path, 2).unwrap();
    assert_eq!(loaded.head, head);
    assert_eq!(loaded.first, None);
    let mut r = Rig::on(&path, 2);
    r.up();
    let rows = Reader::open(&path).unwrap().page(Page::After(0), 500).unwrap();
    assert!(rows.windows(2).all(|p| p[0].seq + 1 == p[1].seq));
    assert!(rows.iter().filter(|x| x.generation == 2).all(|x| x.seq > head));
}
