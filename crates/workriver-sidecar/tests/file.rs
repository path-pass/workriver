//! The output file (sidecar.md 4.1, 4.2, section 7): `recorded`'s three answers, the reader
//! that holds no transaction open, a format this version does not know, bounded pages, the
//! harness's frames beside the rows (decision 98), what a new generation loads.

mod common;

use common::*;
use serde_json::json;
use workriver_sidecar::core::Input;
use workriver_sidecar::file::{Action, Evidence, Item, OpenError, PAGE_BYTES, PAGE_ROWS, Page, Part, Read, Reader, Row, Step, Tx, Writer};
use workriver_sidecar::protocol::{CloseOutcome, How, Request, ToDaemon, TurnHow, Unwritten, What};

fn row(seq: u64, kind: &str, body: serde_json::Value) -> Row {
    Row { seq, generation: 1, turn: 0, kind: kind.into(), at: "t".into(), body, raw: None }
}

fn rows(items: Vec<Item>) -> Vec<Row> {
    items.into_iter().map(|i| i.row().expect("a whole row").clone()).collect()
}

#[test]
fn the_evidence_is_read_from_the_row_of_the_generation_asked() {
    // An attempt and its record are of one generation (B4): generation 1 read the prompt
    // with its harness gone and wrote nothing; generation 2 writes it, under its own row.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let mut r = Rig::on(&path, 1);
        // Bound, its harness starting and not up.
        r.step(Input::Connected);
        r.owed(vec![]);
        r.frame(workriver_sidecar::protocol::FromDaemon::Events { after: 0 });
        r.ask(prompt("prompt:m1/human", 1, "quick"));
        assert_eq!(r.outcomes("prompt:m1/human"), vec![How::NotWritten(Unwritten::HarnessGone)]);
    }
    {
        let mut r = Rig::on(&path, 2);
        r.up();
        r.ask(prompt("prompt:m1/human", 2, "quick"));
        assert_eq!(r.prompt_writes("prompt:m1/human"), 1, "generation 2 writes what generation 1 did not");
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    }
    assert_eq!(Reader::evidence_at(&path, 1, "prompt:m1/human"), Evidence::NoMark(Some(Unwritten::HarnessGone)));
    assert_eq!(Reader::evidence_at(&path, 2, "prompt:m1/human"), Evidence::Echo { turn: 1 });
    assert_eq!(Reader::evidence_at(&path, 3, "prompt:m1/human"), Evidence::NoMark(None));
    let n: i64 = rusqlite::Connection::open(&path).unwrap().query_row("SELECT COUNT(*) FROM action WHERE id = 'prompt:m1/human'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 2, "one row per generation");
    // A missing directory, a missing file, a file that is not one: they decide nothing.
    assert_eq!(Reader::evidence_at(&dir.path().join("none.sqlite"), 1, "prompt:m9/human"), Evidence::Unreadable);
    assert!(!dir.path().join("none.sqlite").exists(), "a reader makes no file");
}

#[test]
fn an_older_format_1_file_gets_the_action_key_of_its_generation() {
    // A format-1 file written when an action row was keyed by its id alone: a writer gives
    // it the key (id, generation), its rows kept; the format does not change.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);
             INSERT INTO meta VALUES ('format', '1');
             CREATE TABLE event(seq INTEGER PRIMARY KEY AUTOINCREMENT, generation INTEGER NOT NULL, turn INTEGER NOT NULL, kind TEXT NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL, raw TEXT);
             CREATE TABLE action(id TEXT PRIMARY KEY, generation INTEGER NOT NULL, kind TEXT NOT NULL, target TEXT NOT NULL, state TEXT NOT NULL, outcome TEXT, seq INTEGER, at TEXT NOT NULL);
             INSERT INTO action VALUES ('prompt:m1/human', 1, 'prompt', '{}', 'accepted', '{\"not_written\":\"harness_gone\"}', NULL, 't');",
        )
        .unwrap();
    }
    {
        let mut r = Rig::on(&path, 2);
        r.up();
        r.ask(prompt("prompt:m1/human", 2, "quick"));
        assert_eq!(r.prompt_writes("prompt:m1/human"), 1);
    }
    assert_eq!(Reader::evidence_at(&path, 1, "prompt:m1/human"), Evidence::NoMark(Some(Unwritten::HarnessGone)));
    assert_eq!(Reader::evidence_at(&path, 2, "prompt:m1/human"), Evidence::Marked);
}

#[test]
fn a_close_this_version_cannot_read_is_never_read_back_as_carried_out() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let id = close(1).action;
    {
        let mut r = Rig::on(&path, 1);
        r.up();
        r.owed(vec![Request { action: id.clone(), generation: 1, what: What::Unsupported(json!({"close": {"new": true}})) }]);
        assert_eq!(r.outcomes(&id), vec![How::NotWritten(Unwritten::CannotRead)]);
        // Published again: its outcome again, as for any request with one.
        r.clear();
        r.ask(Request { action: id.clone(), generation: 1, what: What::Unsupported(json!({"close": {"new": true}})) });
        assert!(r.sent.iter().any(|f| matches!(f, workriver_sidecar::protocol::ToDaemon::Outcome { again: true, .. })));
    }
    assert_eq!(Reader::evidence_at(&path, 1, &id), Evidence::NoMark(Some(Unwritten::CannotRead)));
    let kind: String = rusqlite::Connection::open(&path).unwrap().query_row("SELECT kind FROM action WHERE id = ?1", [&id], |r| r.get(0)).unwrap();
    assert_eq!(kind, "unsupported:close");
}

#[test]
fn a_reader_holds_no_transaction_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    w.commit(&Tx { rows: (1..=10).map(|s| row(s, "message", json!({"text": "x"}))).collect(), actions: vec![] }).unwrap();
    let reader = Reader::open(&path).unwrap();
    assert_eq!(reader.page(Page::After(0), 5).unwrap().len(), 5);
    assert_eq!(reader.evidence(1, "x"), Evidence::NoMark(None));
    // Between reads the reader pins nothing: the writer commits and a full checkpoint
    // truncates the WAL.
    w.commit(&Tx { rows: (11..=20).map(|s| row(s, "message", json!({"text": "x"}))).collect(), actions: vec![] }).unwrap();
    let other = rusqlite::Connection::open(&path).unwrap();
    let (busy, _, _): (i64, i64, i64) = other.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!(busy, 0, "the checkpoint was blocked by a reader");
    assert_eq!(reader.head().unwrap(), 20);
}

#[test]
fn a_file_of_a_format_this_version_does_not_know_is_not_touched() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        // A later version's file, in its own journal mode.
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA journal_mode = DELETE; CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT); INSERT INTO meta VALUES ('format', '2'); CREATE TABLE later(x);").unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    assert!(matches!(Writer::open(&path, 1), Err(OpenError::Format(f)) if f == "2"));
    assert!(Reader::open(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before, "the file was written to");
    let mode: String = rusqlite::Connection::open(&path).unwrap().query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!(mode, "delete");
    assert!(!dir.path().join("output.sqlite-wal").exists());
}

#[test]
fn a_file_of_format_1_without_frames_gets_the_column() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        // The file as the first build of N2.1 made it.
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT); INSERT INTO meta VALUES ('format', '1');
             CREATE TABLE event(seq INTEGER PRIMARY KEY AUTOINCREMENT, generation INTEGER NOT NULL, turn INTEGER NOT NULL, kind TEXT NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL);
             CREATE TABLE action(id TEXT PRIMARY KEY, generation INTEGER NOT NULL, kind TEXT NOT NULL, target TEXT NOT NULL, state TEXT NOT NULL, outcome TEXT, seq INTEGER, at TEXT NOT NULL);
             INSERT INTO event(generation, turn, kind, at, body) VALUES (1, 0, 'message', 't', '{}');",
        )
        .unwrap();
    }
    let (mut w, loaded) = Writer::open(&path, 2).unwrap();
    assert_eq!(loaded.head, 1);
    w.commit(&Tx { rows: vec![Row { raw: Some(b"{\"x\":1}".to_vec()), ..row(2, "frame", json!({})) }], actions: vec![] }).unwrap();
    let got = Reader::open(&path).unwrap().read(&Read { raw: true, ..Read::page(Page::After(0), 10) }).unwrap();
    assert_eq!(rows(got).iter().map(|r| r.raw.clone()).collect::<Vec<_>>(), vec![None, Some(b"{\"x\":1}".to_vec())]);
}

#[test]
fn pages_are_bounded_and_read_from_either_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let big = "y".repeat(300 * 1024);
    w.commit(&Tx { rows: (1..=700).map(|s| row(s, "delta", json!({"text": if s > 680 { big.clone() } else { "x".into() }}))).collect(), actions: vec![] }).unwrap();
    let r = Reader::open(&path).unwrap();
    let first = r.page(Page::After(0), 10_000).unwrap();
    assert_eq!(first.len(), PAGE_ROWS);
    assert_eq!(first[0].seq(), 1);
    let last = r.page(Page::End, 10_000).unwrap();
    // 4 MiB of bodies at most: the last rows are 300 KiB each.
    assert!(last.len() < 20 && last.last().unwrap().seq() == 700 && last.windows(2).all(|p| p[0].seq() + 1 == p[1].seq()));
    let before = r.page(Page::Before(100), 3).unwrap();
    assert_eq!(before.iter().map(Item::seq).collect::<Vec<_>>(), vec![97, 98, 99]);
}

#[test]
fn a_cursor_beyond_every_row_is_read_as_such() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    w.commit(&Tx { rows: (1..=5).map(|s| row(s, "message", json!({}))).collect(), actions: vec![] }).unwrap();
    let r = Reader::open(&path).unwrap();
    assert!(r.page(Page::After(u64::MAX), 10).unwrap().is_empty());
    assert!(r.page(Page::After(i64::MAX as u64), 10).unwrap().is_empty());
    assert_eq!(r.page(Page::Before(u64::MAX), 2).unwrap().iter().map(Item::seq).collect::<Vec<_>>(), vec![4, 5]);
}

#[test]
fn a_row_larger_than_a_page_comes_as_its_size_and_is_read_in_parts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let text = "z".repeat(5 * 1024 * 1024);
    w.commit(&Tx { rows: vec![row(1, "message", json!({"text": "small"})), row(2, "request", json!({"text": text})), row(3, "message", json!({"text": "after"}))], actions: vec![] })
        .unwrap();
    let r = Reader::open(&path).unwrap();
    let page = r.page(Page::After(0), 10).unwrap();
    assert_eq!(page.len(), 3, "the page goes on past the large row");
    let Item::Large { seq: 2, body, .. } = &page[1] else { panic!("{:?}", page[1].seq()) };
    assert!(*body > PAGE_BYTES);
    // Read whole, in parts no larger than a page.
    let mut whole = Vec::new();
    while whole.len() < *body {
        let part = r.part(2, Part::Body, whole.len(), PAGE_BYTES).unwrap();
        assert!(!part.is_empty() && part.len() <= PAGE_BYTES);
        whole.extend(part);
    }
    let v: serde_json::Value = serde_json::from_slice(&whole).unwrap();
    assert_eq!(v["text"].as_str().unwrap().len(), text.len());
}

#[test]
fn frames_and_frame_rows_are_read_only_when_asked_and_count_toward_the_bound() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let frame = |n: usize| Some(vec![b'f'; n]);
    w.commit(&Tx {
        rows: vec![
            Row { raw: frame(10), ..row(1, "message", json!({"text": "a"})) },
            Row { raw: frame(3 * 1024 * 1024), ..row(2, "frame", json!({})) },
            Row { raw: frame(2 * 1024 * 1024), ..row(3, "delta", json!({"text": "b"})) },
            Row { turn: 4, ..row(4, "message", json!({"text": "c"})) },
        ],
        actions: vec![],
    })
    .unwrap();
    let r = Reader::open(&path).unwrap();
    // By default: the mapped rows only, no frame, no `frame` row.
    let plain = rows(r.page(Page::After(0), 10).unwrap());
    assert_eq!(plain.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![1, 3, 4]);
    assert!(plain.iter().all(|r| r.raw.is_none()));
    // Asked: both, and the frames' bytes count: 3 MiB + 2 MiB do not fit in one page.
    let with = r.read(&Read { raw: true, ..Read::page(Page::After(0), 10) }).unwrap();
    assert_eq!(with.iter().map(Item::seq).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(with[1].row().unwrap().raw.as_ref().map(Vec::len), Some(3 * 1024 * 1024));
    // By turn and by kind.
    assert_eq!(rows(r.read(&Read { turn: Some(4), ..Read::page(Page::After(0), 10) }).unwrap()).iter().map(|r| r.seq).collect::<Vec<_>>(), vec![4]);
    assert_eq!(rows(r.read(&Read { kind: Some("delta".into()), ..Read::page(Page::After(0), 10) }).unwrap()).iter().map(|r| r.seq).collect::<Vec<_>>(), vec![3]);
}

#[test]
fn a_new_generation_loads_no_earlier_request_body() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let text = "q".repeat(512 * 1024);
    {
        let mut r = Rig::on(&path, 1);
        r.up();
        for i in 0..32 {
            let id = format!("prompt:m{i}/human");
            r.ask(prompt(&id, 1, &text));
            r.harness(json!({"t": "echo", "id": id, "turn": format!("h{i}")}));
            r.harness(json!({"t": "ended", "turn": format!("h{i}"), "how": "completed"}));
        }
        r.step(Input::Ended { reason: None, group: Default::default(), unlisted: false, left: std::time::Duration::from_secs(5) });
    }
    // A generation consults only its own action rows (B4): none of generation 1's.
    let (_, loaded) = Writer::open(&path, 2).unwrap();
    assert_eq!(loaded.actions.len(), 0, "an earlier generation's rows were loaded");
    // A request of this generation read and without its outcome (its sidecar killed between
    // its first two steps) keeps its body.
    {
        let (mut w, _) = Writer::open(&path, 2).unwrap();
        w.commit(&Tx { rows: vec![], actions: vec![Action { id: "prompt:held/human".into(), generation: 2, kind: "prompt".into(), target: Some(json!({"prompt": {"text": "keep me"}})), state: Step::Accepted, outcome: None, seq: None, at: "t".into() }] }).unwrap();
    }
    let (_, loaded) = Writer::open(&path, 2).unwrap();
    let held = loaded.actions.iter().find(|a| a.id == "prompt:held/human").unwrap();
    assert_eq!(held.target, Some(json!({"prompt": {"text": "keep me"}})));
}

#[test]
fn an_older_format_1_file_without_frames_is_read_before_any_writer_opens_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT); INSERT INTO meta VALUES ('format', '1');
             CREATE TABLE event(seq INTEGER PRIMARY KEY AUTOINCREMENT, generation INTEGER NOT NULL, turn INTEGER NOT NULL, kind TEXT NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL);
             CREATE TABLE action(id TEXT PRIMARY KEY, generation INTEGER NOT NULL, kind TEXT NOT NULL, target TEXT NOT NULL, state TEXT NOT NULL, outcome TEXT, seq INTEGER, at TEXT NOT NULL);
             INSERT INTO event(generation, turn, kind, at, body) VALUES (1, 0, 'message', 't', '{\"text\":\"hi\"}');",
        )
        .unwrap();
    }
    let r = Reader::open(&path).unwrap();
    assert_eq!(rows(r.page(Page::After(0), 10).unwrap()).len(), 1);
    let with_frames = rows(r.read(&Read { raw: true, ..Read::page(Page::After(0), 10) }).unwrap());
    assert_eq!(with_frames.iter().map(|x| x.raw.clone()).collect::<Vec<_>>(), vec![None]);
    assert!(r.part(1, Part::Raw, 0, 10).unwrap().is_empty());
    assert_eq!(r.part(1, Part::Body, 0, 6).unwrap(), b"{\"text".to_vec());
    // Read-only: the file is as it was.
    let has_raw: bool = rusqlite::Connection::open(&path).unwrap().query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('event') WHERE name = 'raw')", [], |x| x.get(0)).unwrap();
    assert!(!has_raw);
}

#[test]
fn positions_beyond_the_signed_range_neither_alias_nor_omit_a_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let top = i64::MAX as u64;
    w.commit(&Tx { rows: vec![row(1, "message", json!({"n": 1})), row(2, "message", json!({"n": 2})), row(top, "message", json!({"n": 3}))], actions: vec![] }).unwrap();
    let r = Reader::open(&path).unwrap();
    assert_eq!(r.page(Page::Before(u64::MAX), 2).unwrap().iter().map(Item::seq).collect::<Vec<_>>(), vec![2, top]);
    assert_eq!(r.page(Page::Before(top), 5).unwrap().iter().map(Item::seq).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(r.page(Page::After(top - 1), 5).unwrap().iter().map(Item::seq).collect::<Vec<_>>(), vec![top]);
    assert_eq!(r.part(top, Part::Body, 0, 2).unwrap(), b"{\"".to_vec());
    assert!(r.part(u64::MAX, Part::Body, 0, 2).unwrap().is_empty());
    assert!(r.part(top + 1, Part::Body, 0, 2).unwrap().is_empty());
    assert!(r.part(1, Part::Body, usize::MAX, 2).unwrap().is_empty());
    assert!(r.part(1, Part::Body, i64::MAX as usize, 2).unwrap().is_empty());
}

#[test]
fn a_recorded_close_that_lacks_its_lists_is_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    for (id, outcome) in [("close:a/1", json!({})), ("close:b/1", json!({"other": true})), ("close:c/1", json!({"ended": [], "alive": [], "unverifiable": []}))] {
        let a = Action { id: id.into(), generation: 1, kind: "close".into(), target: Some(json!("close")), state: Step::Done, outcome: Some(outcome), seq: Some(1), at: "t".into() };
        w.commit(&Tx { rows: vec![], actions: vec![a] }).unwrap();
    }
    let r = Reader::open(&path).unwrap();
    assert_eq!(r.evidence(1, "close:a/1"), Evidence::Unreadable);
    assert_eq!(r.evidence(1, "close:b/1"), Evidence::Unreadable);
    assert!(matches!(r.evidence(1, "close:c/1"), Evidence::Closed(_)));
}

#[test]
fn a_reader_open_before_a_writer_adds_frames_sees_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT); INSERT INTO meta VALUES ('format', '1');
             CREATE TABLE event(seq INTEGER PRIMARY KEY AUTOINCREMENT, generation INTEGER NOT NULL, turn INTEGER NOT NULL, kind TEXT NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL);
             CREATE TABLE action(id TEXT PRIMARY KEY, generation INTEGER NOT NULL, kind TEXT NOT NULL, target TEXT NOT NULL, state TEXT NOT NULL, outcome TEXT, seq INTEGER, at TEXT NOT NULL);
             INSERT INTO event(generation, turn, kind, at, body) VALUES (1, 0, 'message', 't', '{}');",
        )
        .unwrap();
    }
    let r = Reader::open(&path).unwrap();
    assert!(r.part(1, Part::Raw, 0, 10).unwrap().is_empty());
    // A writer of this version opens the file and writes a frame.
    let (mut w, _) = Writer::open(&path, 2).unwrap();
    w.commit(&Tx { rows: vec![Row { raw: Some(b"{\"x\":1}".to_vec()), ..row(2, "frame", json!({})) }], actions: vec![] }).unwrap();
    let got = rows(r.read(&Read { raw: true, ..Read::page(Page::After(0), 10) }).unwrap());
    assert_eq!(got.iter().map(|x| x.raw.clone()).collect::<Vec<_>>(), vec![None, Some(b"{\"x\":1}".to_vec())]);
    assert_eq!(r.part(2, Part::Raw, 0, 10).unwrap(), b"{\"x\":1}".to_vec());
}

#[test]
fn a_frame_committed_with_the_column_during_a_read_is_not_read_without_its_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT); INSERT INTO meta VALUES ('format', '1');
             CREATE TABLE event(seq INTEGER PRIMARY KEY AUTOINCREMENT, generation INTEGER NOT NULL, turn INTEGER NOT NULL, kind TEXT NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL);
             CREATE TABLE action(id TEXT PRIMARY KEY, generation INTEGER NOT NULL, kind TEXT NOT NULL, target TEXT NOT NULL, state TEXT NOT NULL, outcome TEXT, seq INTEGER, at TEXT NOT NULL);
             INSERT INTO event(generation, turn, kind, at, body) VALUES (1, 0, 'message', 't', '{}');",
        )
        .unwrap();
    }
    let r = Reader::open(&path).unwrap();
    // Between the read's look at the schema (no column yet) and its rows, a writer of this
    // version adds the column and commits a frame.
    let p = path.clone();
    r.between(move || {
        let (mut w, _) = Writer::open(&p, 2).unwrap();
        w.commit(&Tx { rows: vec![Row { raw: Some(b"{\"x\":1}".to_vec()), ..row(2, "frame", json!({})) }], actions: vec![] }).unwrap();
    });
    let first = rows(r.read(&Read { raw: true, ..Read::page(Page::After(0), 10) }).unwrap());
    // Whatever the read returns of that row has its bytes; a row it did not see comes next.
    assert!(first.iter().all(|x| x.seq != 2 || x.raw.is_some()), "{first:?}");
    r.between(|| {});
    let after = first.last().map(|x| x.seq).unwrap_or(0);
    let next = rows(r.read(&Read { raw: true, ..Read::page(Page::After(after), 10) }).unwrap());
    let all: Vec<Option<Vec<u8>>> = first.iter().chain(&next).map(|x| x.raw.clone()).collect();
    assert_eq!(all, vec![None, Some(b"{\"x\":1}".to_vec())]);
}

/// A generation's file after its sidecar was killed: what the rig wrote, the rig dropped.
fn dead_generation(path: &std::path::Path, generation: u32, f: impl FnOnce(&mut Rig)) {
    let mut r = Rig::on(path, generation);
    r.up();
    f(&mut r);
}

#[test]
fn the_notices_of_a_dead_generation_are_read_above_a_position() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    // None: an empty file, and a position at its head.
    let (w, _) = Writer::open(&path, 1).unwrap();
    let rd = Reader::open(&path).unwrap();
    assert_eq!(rd.notices(1, 0, 100).unwrap().notices, vec![]);
    assert_eq!(rd.notices(1, 0, 100).unwrap().last, None);
    drop(w);
    // Generation 1 writes and dies with its notices sent; generation 2 writes and dies
    // with its last notices never sent.
    let mut sent = Vec::new();
    dead_generation(&path, 1, |r| {
        r.ask(prompt("prompt:m1/human", 1, "quick"));
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    });
    let head1 = Reader::open(&path).unwrap().head().unwrap();
    dead_generation(&path, 2, |r| {
        r.ask(prompt("prompt:m2/human", 2, "quick"));
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": "prompt:m2/human", "turn": "h1"}));
        r.step(Input::Disconnected);
        r.harness(json!({"t": "output", "turn": "h1", "text": "hi"}));
        r.harness(json!({"t": "ended", "turn": "h1", "how": "completed"}));
        sent = r.sent.clone();
    });
    let rd = Reader::open(&path).unwrap();
    // Some: generation 2's notices above what it sent, as it would have sent them, and
    // none of generation 1.
    let position = sent.iter().filter_map(ToDaemon::seq).max().unwrap();
    let page = rd.notices(2, position, 100).unwrap();
    assert!(matches!(&page.notices[..], [ToDaemon::Used { action, turn: 1, .. }, ToDaemon::TurnEnded { how: TurnHow::Finished, .. }, ToDaemon::State { .. }] if action == "prompt:m2/human"), "{:?}", page.notices);
    assert!(page.notices.iter().all(|n| n.seq().is_some_and(|s| s > position)));
    assert_eq!(page.last, Some(rd.head().unwrap()));
    // Every notice it sent live is the one read back from the file.
    let all = rd.notices(2, head1, 100).unwrap().notices;
    let live: Vec<ToDaemon> = sent.iter().filter(|f| f.seq().is_some()).cloned().collect();
    assert_eq!(&all[..live.len()], &live[..]);
    // Generation 1 alone, bounded by the limit, and the next read goes on after `last`.
    let first = rd.notices(1, 0, 2).unwrap();
    assert!(first.last.unwrap() <= head1);
    let rest = rd.notices(1, first.last.unwrap(), 100).unwrap();
    assert!(rest.notices.iter().chain(&first.notices).all(|n| n.seq().unwrap() <= head1));
    assert_eq!(rest.last, Some(head1));
    // A torn last row: it gives no notice, and the position goes past it.
    let mut w = Writer::open(&path, 3).unwrap().0;
    let torn = rd.head().unwrap() + 1;
    w.commit(&Tx { rows: vec![Row { seq: torn, generation: 2, turn: 1, kind: "outcome".into(), at: "t".into(), body: json!("{\"action\": \"prompt:m"), raw: None }], actions: vec![] }).unwrap();
    let page = rd.notices(2, torn - 1, 100).unwrap();
    assert_eq!(page.notices, vec![]);
    assert_eq!(page.last, Some(torn));
}

#[test]
fn the_evidence_of_each_action_of_a_dead_generation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    dead_generation(&path, 1, |r| {
        // The echo and output; the echo alone; written with no echo; refused; not written.
        r.ask(prompt("prompt:m1/human", 1, "quick"));
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
        r.harness(json!({"t": "output", "turn": "h1", "text": "hi"}));
        r.ask(prompt("prompt:m2/human", 1, "quick"));
        r.harness(json!({"t": "echo", "id": "prompt:m2/human", "turn": "h1"}));
        r.ask(prompt("prompt:m3/human", 1, "quick"));
        r.ask(prompt("prompt:m4/human", 1, "quick"));
        r.harness(json!({"t": "refused", "id": "prompt:m4/human", "error": "no"}));
        r.ask(Request { action: "order:u1".into(), generation: 1, what: What::Unsupported(json!({"rewind": {}})) });
    });
    let ev = |id: &str| Reader::evidence_at(&path, 1, id);
    assert_eq!(ev("prompt:m1/human"), Evidence::Output { turn: 1 });
    assert_eq!(ev("prompt:m2/human"), Evidence::Echo { turn: 1 });
    assert_eq!(ev("prompt:m3/human"), Evidence::Marked);
    assert_eq!(ev("prompt:m4/human"), Evidence::Done(How::Refused));
    assert_eq!(ev("order:u1"), Evidence::NoMark(Some(Unwritten::CannotRead)));
    // Never received; received by another generation.
    assert_eq!(ev("prompt:m9/human"), Evidence::NoMark(None));
    assert_eq!(Reader::evidence_at(&path, 2, "prompt:m1/human"), Evidence::NoMark(None));
    // Read and nothing more: a sidecar killed between its first two steps.
    let mut w = Writer::open(&path, 2).unwrap().0;
    w.commit(&Tx { rows: vec![], actions: vec![Action { id: "order:s1".into(), generation: 1, kind: "stop".into(), target: Some(json!({"stop": {"turn": 1}})), state: Step::Accepted, outcome: None, seq: None, at: "t".into() }] }).unwrap();
    assert_eq!(ev("order:s1"), Evidence::NoMark(None));
    // A close carried out.
    let other = dir.path().join("other.sqlite");
    dead_generation(&other, 1, |r| {
        r.ask(close(1));
        r.step(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: std::time::Duration::ZERO });
    });
    assert_eq!(Reader::evidence_at(&other, 1, &close(1).action), Evidence::Closed(CloseOutcome::default()));
    // A file or directory that cannot be read is a value, not an error.
    assert_eq!(Reader::evidence_at(&dir.path().join("gone/output.sqlite"), 1, "prompt:m1/human"), Evidence::Unreadable);
    std::fs::write(dir.path().join("junk.sqlite"), b"not a database, not at all, not even close to one").unwrap();
    assert_eq!(Reader::evidence_at(&dir.path().join("junk.sqlite"), 1, "prompt:m1/human"), Evidence::Unreadable);
}

/// Commits `rows` of generation 1 straight into the file at `path`, bodies as given, bytes
/// and all: what a torn or damaged row looks like.
fn put(path: &std::path::Path, rows: &[(u64, u32, &str, &str)]) {
    let c = rusqlite::Connection::open(path).unwrap();
    for (seq, turn, kind, body) in rows {
        c.execute("INSERT INTO event(seq, generation, turn, kind, at, body) VALUES (?1, 1, ?2, ?3, 't', ?4)", rusqlite::params![*seq as i64, turn, kind, body]).unwrap();
    }
}

#[test]
fn a_row_that_cannot_be_decoded_whole_is_evidence_of_nothing() {
    // One decoding of a row (B3): a whole typed record, or nothing. Both the notices and the
    // evidence read it so.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    dead_generation(&path, 1, |r| {
        r.ask(prompt("prompt:m1/human", 1, "quick"));
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    });
    let head = Reader::open(&path).unwrap().head().unwrap();
    put(&path, &[
        // `used` without its turn; with a turn beyond a turn's range; torn.
        (head + 1, 1, "used", r#"{"action": "prompt:m1/human"}"#),
        (head + 2, 1, "used", r#"{"action": "prompt:m1/human", "turn": 4294967297}"#),
        (head + 3, 1, "used", r#"{"action": "prompt:m1/hu"#),
        // `stopped` torn, of another type, with a field of the wrong type.
        (head + 4, 1, "stopped", r#"{"reason": "ex"#),
        (head + 5, 1, "stopped", r#""stopped""#),
        (head + 6, 1, "stopped", r#"{"reason": 7}"#),
        (head + 7, 1, "quota", r#"{"until": ["x"]}"#),
        // A record's fields in an array, not an object.
        (head + 8, 1, "stopped", r#"["exited"]"#),
    ]);
    let rd = Reader::open(&path).unwrap();
    // No notice of any of them, and the position goes past them all.
    let page = rd.notices(1, head, 100).unwrap();
    assert_eq!(page.notices, vec![], "{:?}", page.notices);
    assert_eq!(page.last, Some(head + 8));
    // The echo is what the file proves; no unreadable `used` makes it output.
    assert_eq!(rd.evidence(1, "prompt:m1/human"), Evidence::Echo { turn: 1 });
    // A whole `used` after them is read.
    put(&path, &[(head + 9, 1, "used", r#"{"action": "prompt:m1/human", "turn": 1}"#)]);
    assert_eq!(rd.evidence(1, "prompt:m1/human"), Evidence::Output { turn: 1 });
    assert!(matches!(&rd.notices(1, head + 8, 100).unwrap().notices[..], [ToDaemon::Used { turn: 1, .. }]));
}

#[test]
fn the_notices_of_a_dead_generation_come_in_pages_bounded_in_bytes() {
    // The output reader's bounded page (section 7), rows and bytes: requests with long
    // summaries come a few at a time, and one larger than a page comes alone, whole.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    drop(Writer::open(&path, 1).unwrap());
    let third = PAGE_BYTES / 3;
    let body = |n: usize| json!({"kind": "command", "summary": "s".repeat(n), "options": [{"id": "accept"}]}).to_string();
    let (b1, b2, b3, big) = (body(third), body(third), body(third), body(PAGE_BYTES + 10));
    let out = json!({"text": "o".repeat(PAGE_BYTES + 10)}).to_string();
    put(&path, &[(1, 1, "request", &b1), (2, 1, "request", &b2), (3, 1, "request", &b3), (4, 1, "message", &out), (5, 1, "request", &big), (6, 1, "compacted", "{}")]);
    let rd = Reader::open(&path).unwrap();
    let mut pages = Vec::new();
    let mut after = 0;
    loop {
        let page = rd.notices(1, after, 100).unwrap();
        let Some(last) = page.last else { break };
        pages.push(page.notices.iter().map(|n| n.seq().unwrap()).collect::<Vec<_>>());
        after = last;
    }
    // Within the bound: at most two of the three thirds in a page; the large output row
    // gives nothing and is not read; the large request alone, whole; then the rest.
    assert!(pages.iter().all(|p| !(p.contains(&1) && p.contains(&2) && p.contains(&3))), "{pages:?}");
    assert!(pages.iter().any(|p| p == &vec![5]), "{pages:?}");
    let all: Vec<u64> = pages.concat();
    assert_eq!(all, vec![1, 2, 3, 5, 6]);
    let Some(ToDaemon::PendingAdded(a)) = rd.notices(1, 4, 100).unwrap().notices.first().cloned() else { panic!() };
    assert_eq!(a.pending.summary.len(), PAGE_BYTES + 10);
}
