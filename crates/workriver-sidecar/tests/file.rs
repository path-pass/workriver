//! The output file (sidecar.md 4.1, 4.2, section 7): `recorded`'s three answers, the reader
//! that holds no transaction open, a format this version does not know, bounded pages, the
//! harness's frames beside the rows (decision 98), what a new generation loads, the entries
//! (the agent's, whatever start wrote them).

mod common;

use common::*;
use serde_json::json;
use workriver_sidecar::core::Input;
use workriver_sidecar::file::{Action, Entry, EntryKind, EntryResult, EntryState, EntryWrite, Evidence, Item, NotDone, OpenError, PAGE_BYTES, PAGE_ROWS, Page, Part, Read, Reader, Row, Step, Tx, Writer};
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
fn a_file_of_another_format_is_unreadable_to_every_reader() {
    // What an action row's key means is part of the format (B4): a file of format 1, keyed
    // by the id alone, is another format. No writer opens it and no reader reads a mark or
    // its absence in it: it is unreadable, which is no evidence (unknown), never "no mark".
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);
             INSERT INTO meta VALUES ('format', '1');
             CREATE TABLE event(seq INTEGER PRIMARY KEY AUTOINCREMENT, generation INTEGER NOT NULL, turn INTEGER NOT NULL, kind TEXT NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL, raw TEXT);
             CREATE TABLE action(id TEXT PRIMARY KEY, generation INTEGER NOT NULL, kind TEXT NOT NULL, target TEXT NOT NULL, state TEXT NOT NULL, outcome TEXT, seq INTEGER, at TEXT NOT NULL);
             INSERT INTO action VALUES ('prompt:m1/human', 1, 'prompt', '{}', 'accepted', NULL, NULL, 't');",
        )
        .unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    assert!(matches!(Writer::open(&path, 2), Err(OpenError::Format(f)) if f == "1"));
    assert_eq!(std::fs::read(&path).unwrap(), before, "the file was written to");
    assert!(Reader::open(&path).is_err());
    for g in [1, 2] {
        assert_eq!(Reader::evidence_at(&path, g, "prompt:m1/human"), Evidence::Unreadable);
    }
    // A file this version makes is of its format.
    let made = dir.path().join("made.sqlite");
    Writer::open(&made, 1).unwrap();
    let f: String = rusqlite::Connection::open(&made).unwrap().query_row("SELECT value FROM meta WHERE key = 'format'", [], |r| r.get(0)).unwrap();
    assert_eq!(f, workriver_sidecar::file::FORMAT);
    assert_eq!(f, "2");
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
    w.commit(&Tx { entries: vec![], rows: (1..=10).map(|s| row(s, "message", json!({"text": "x"}))).collect(), actions: vec![] }).unwrap();
    let reader = Reader::open(&path).unwrap();
    assert_eq!(reader.page(Page::After(0), 5).unwrap().len(), 5);
    assert_eq!(reader.evidence(1, "x"), Evidence::NoMark(None));
    // Between reads the reader pins nothing: the writer commits and a full checkpoint
    // truncates the WAL.
    w.commit(&Tx { entries: vec![], rows: (11..=20).map(|s| row(s, "message", json!({"text": "x"}))).collect(), actions: vec![] }).unwrap();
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
        c.execute_batch("PRAGMA journal_mode = DELETE; CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT); INSERT INTO meta VALUES ('format', '3'); CREATE TABLE later(x);").unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    assert!(matches!(Writer::open(&path, 1), Err(OpenError::Format(f)) if f == "3"));
    assert!(Reader::open(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before, "the file was written to");
    let mode: String = rusqlite::Connection::open(&path).unwrap().query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!(mode, "delete");
    assert!(!dir.path().join("output.sqlite-wal").exists());
}

#[test]
fn pages_are_bounded_and_read_from_either_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let big = "y".repeat(300 * 1024);
    w.commit(&Tx { entries: vec![], rows: (1..=700).map(|s| row(s, "delta", json!({"text": if s > 680 { big.clone() } else { "x".into() }}))).collect(), actions: vec![] }).unwrap();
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
    w.commit(&Tx { entries: vec![], rows: (1..=5).map(|s| row(s, "message", json!({}))).collect(), actions: vec![] }).unwrap();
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
    w.commit(&Tx { entries: vec![], rows: vec![row(1, "message", json!({"text": "small"})), row(2, "request", json!({"text": text})), row(3, "message", json!({"text": "after"}))], actions: vec![] })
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
        entries: vec![],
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
        w.commit(&Tx { entries: vec![], rows: vec![], actions: vec![Action { id: "prompt:held/human".into(), generation: 2, kind: "prompt".into(), target: Some(json!({"prompt": {"text": "keep me"}})), state: Step::Accepted, outcome: None, seq: None, at: "t".into() }] }).unwrap();
    }
    let (_, loaded) = Writer::open(&path, 2).unwrap();
    let held = loaded.actions.iter().find(|a| a.id == "prompt:held/human").unwrap();
    assert_eq!(held.target, Some(json!({"prompt": {"text": "keep me"}})));
}

#[test]
fn positions_beyond_the_signed_range_neither_alias_nor_omit_a_row() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let top = i64::MAX as u64;
    w.commit(&Tx { entries: vec![], rows: vec![row(1, "message", json!({"n": 1})), row(2, "message", json!({"n": 2})), row(top, "message", json!({"n": 3}))], actions: vec![] }).unwrap();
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
    for (id, outcome) in [("close:ca", json!({})), ("close:cb", json!({"other": true})), ("close:cc", json!({"ended": [], "alive": [], "unverifiable": []}))] {
        let a = Action { id: id.into(), generation: 1, kind: "close".into(), target: Some(json!("close")), state: Step::Done, outcome: Some(outcome), seq: Some(1), at: "t".into() };
        w.commit(&Tx { entries: vec![], rows: vec![], actions: vec![a] }).unwrap();
    }
    let r = Reader::open(&path).unwrap();
    assert_eq!(r.evidence(1, "close:ca"), Evidence::Unreadable);
    assert_eq!(r.evidence(1, "close:cb"), Evidence::Unreadable);
    assert!(matches!(r.evidence(1, "close:cc"), Evidence::Closed(_)));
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
    w.commit(&Tx { entries: vec![], rows: vec![Row { seq: torn, generation: 2, turn: 1, kind: "outcome".into(), at: "t".into(), body: json!("{\"action\": \"prompt:m"), raw: None }], actions: vec![] }).unwrap();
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
    w.commit(&Tx { entries: vec![], rows: vec![], actions: vec![Action { id: "order:s1".into(), generation: 1, kind: "stop".into(), target: Some(json!({"stop": {"turn": 1}})), state: Step::Accepted, outcome: None, seq: None, at: "t".into() }] }).unwrap();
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
        (head + 7, 1, "unusable", r#"{"reason": ["quota"]}"#),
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

#[test]
fn a_row_whose_header_cannot_be_read_gives_nothing_and_the_position_moves_past_it() {
    // An unreadable record is one whose body or whose header cannot be read (B3): it gives
    // nothing, and the readable rows around it are read. A failure of the read itself is
    // another thing, and stays an error.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    dead_generation(&path, 1, |r| {
        r.ask(prompt("prompt:m1/human", 1, "quick"));
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    });
    let head = Reader::open(&path).unwrap().head().unwrap();
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        let ins = |seq: u64, turn: &dyn rusqlite::ToSql, kind: &dyn rusqlite::ToSql, body: &dyn rusqlite::ToSql| {
            c.execute("INSERT INTO event(seq, generation, turn, kind, at, body) VALUES (?1, 1, ?2, ?3, 't', ?4)", rusqlite::params![seq as i64, turn, kind, body]).unwrap();
        };
        ins(head + 1, &1, &"compacted", &"{}");
        // A turn beyond a turn's range; a turn that is text; a body that is bytes.
        ins(head + 2, &4294967297i64, &"compacted", &"{}");
        ins(head + 3, &"one", &"used", &r#"{"action": "prompt:m1/human", "turn": 1}"#);
        ins(head + 4, &1, &"compacted", &b"{}".to_vec());
        ins(head + 5, &1, &"compacted", &"{}");
    }
    let rd = Reader::open(&path).unwrap();
    let page = rd.notices(1, head, 100).unwrap();
    assert!(matches!(&page.notices[..], [ToDaemon::Compacted { seq: a }, ToDaemon::Compacted { seq: b }] if *a == head + 1 && *b == head + 5), "{:?}", page.notices);
    assert_eq!(page.last, Some(head + 5));
    // The page reader passes them too, and the evidence reads past a damaged `used`.
    assert_eq!(rd.page(Page::After(head), 10).unwrap().iter().map(Item::seq).collect::<Vec<_>>(), vec![head + 1, head + 2, head + 3, head + 4, head + 5]);
    assert_eq!(rd.evidence(1, "prompt:m1/human"), Evidence::Echo { turn: 1 });
    // A writer of a later generation opens the file whatever its rows are.
    assert!(Writer::open(&path, 1).is_ok());
    // The read itself failing is an error, never a page of nothing.
    rusqlite::Connection::open(&path).unwrap().execute_batch("DROP TABLE event").unwrap();
    assert!(rd.notices(1, head, 100).is_err());
}

#[test]
fn a_used_of_another_turn_does_not_end_the_search_for_the_echos_own() {
    // The evidence of an action is the rows that match its whole identity (generation,
    // action, the echo's turn): a `used` that names the action in another turn is evidence
    // of nothing, and the search goes on to the one that matches.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    dead_generation(&path, 1, |r| {
        r.ask(prompt("prompt:m1/human", 1, "quick"));
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    });
    let head = Reader::open(&path).unwrap().head().unwrap();
    put(&path, &[(head + 1, 5, "used", r#"{"action": "prompt:m1/human", "turn": 5}"#)]);
    let rd = Reader::open(&path).unwrap();
    assert_eq!(rd.evidence(1, "prompt:m1/human"), Evidence::Echo { turn: 1 });
    put(&path, &[(head + 2, 1, "used", r#"{"action": "prompt:m1/human", "turn": 1}"#)]);
    assert_eq!(rd.evidence(1, "prompt:m1/human"), Evidence::Output { turn: 1 });
}

#[test]
fn a_file_keeps_its_identity_and_a_file_made_again_in_its_place_has_another() {
    // A `seq` is a position in one file (3.5): the identity is made with the file, kept by
    // every later open and given by every read; a file made again where it was is another.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let first = Writer::open(&path, 1).unwrap().1.file;
    assert_eq!(first.len(), 32, "128 random bits, in hex: {first}");
    assert_eq!(Writer::open(&path, 2).unwrap().1.file, first);
    let reader = Reader::open(&path).unwrap();
    assert_eq!(reader.file().unwrap(), first);
    assert_eq!(reader.notices(1, 0, 10).unwrap().file, first);
    drop(reader);
    std::fs::remove_file(&path).unwrap();
    let again = Writer::open(&path, 2).unwrap().1.file;
    assert_ne!(again, first);
    assert_eq!(again.len(), 32);
}

/// P3. A `launch` row and `tool` rows as the writer writes them, read by the sweep's reader:
/// the boot as the core wrote it; a start time in the merged code's unit, read back equal to
/// the table's reading of a live process (Linux: microseconds made with the system's tick
/// rate); rows written before this slice (no `boot`, no `leader`) tie nothing.
#[test]
fn the_launch_and_tool_rows_are_read_as_written() {
    use workriver_sidecar::process::{System, Table};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let mut r = Rig::on(&path, 1);
        r.up();
    }
    let me = std::process::id();
    let live = System.row(me).unwrap().unwrap();
    assert_eq!(Some(live.start), workriver_sidecar::process::start(me), "the table and the merged code's reading agree");
    let (mut w, loaded) = Writer::open(&path, 2).unwrap();
    let mut seq = loaded.head;
    let mut next = |kind: &str, body: serde_json::Value| {
        seq += 1;
        Row { seq, generation: 2, turn: 0, kind: kind.into(), at: "t".into(), body, raw: None }
    };
    let rows = vec![
        // As a sidecar before this slice wrote them: no boot, no leader.
        next("launch", json!({"harness": "fake", "session": "s2", "resumed": false, "pid": 9, "start": 1, "pgid": 9, "sid": 9})),
        next("tool", json!({"item": "c0", "tool": "command", "phase": "started", "title": "old", "pid": me, "start": live.start, "sid": live.session})),
        next("tool", json!({"item": "c1", "tool": "command", "phase": "started", "title": "now", "pid": me, "start": live.start, "sid": live.session, "leader": 77})),
        next("tool", json!({"item": "c1", "tool": "command", "phase": "completed", "title": "now", "pid": me, "start": live.start, "sid": live.session, "leader": 77})),
        next("tool", json!({"item": "c2", "tool": "command", "phase": "started", "title": "pid alone", "pid": 12})),
    ];
    w.commit(&Tx { entries: vec![], rows, actions: vec![] }).unwrap();
    drop(w);
    let reader = Reader::open(&path).unwrap();
    let one = reader.launched(1).unwrap().expect("generation 1's launch row");
    assert_eq!((one.harness.as_str(), one.boot.as_deref()), ("fake", Some("b")), "the boot as the core wrote it");
    let two = reader.launched(2).unwrap().unwrap();
    assert_eq!(two.boot, None, "a row written before the boot was recorded");
    let commands = reader.commands(2).unwrap();
    assert!(commands.incomplete.is_empty(), "{commands:?}");
    let ran = commands.ran;
    assert_eq!(ran.len(), 1, "a row with all four, once; the old one and the pid alone tie nothing: {ran:?}");
    assert_eq!((ran[0].pid, ran[0].start, ran[0].sid, ran[0].leader), (me, live.start, live.session, 77));
    assert_eq!(ran[0].start, System.row(me).unwrap().unwrap().start, "the same number for the live process");
    assert!(reader.launched(3).unwrap().is_none() && reader.commands(3).unwrap() == Default::default());
}

/// A tool row that cannot be read, or one with a number that is not one, is named as
/// what could not be looked for; an older row without the numbers is not.
#[test]
fn a_damaged_tool_row_is_incomplete_never_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let mut r = Rig::on(&path, 1);
        r.up();
    }
    let c = rusqlite::Connection::open(&path).unwrap();
    let insert = |body: &str| {
        let seq: i64 = c.query_row("SELECT MAX(seq) + 1 FROM event", [], |r| r.get(0)).unwrap();
        c.execute("INSERT INTO event (seq, generation, turn, kind, at, body) VALUES (?1, 1, 0, 'tool', 't', ?2)", rusqlite::params![seq, body]).unwrap();
        seq
    };
    let cut = insert("{\"pid\": 4");
    let wrong = insert("{\"pid\": \"x\", \"start\": 1, \"sid\": 2, \"leader\": 3}");
    insert("{\"item\": \"c0\", \"pid\": 4}");
    drop(c);
    let got = Reader::open(&path).unwrap().commands(1).unwrap();
    assert!(got.ran.is_empty());
    assert_eq!(got.incomplete.len(), 2, "{got:?}");
    assert!(got.incomplete[0].contains(&cut.to_string()) && got.incomplete[1].contains(&wrong.to_string()), "{got:?}");
}

/// B3 at the open of a later generation: an earlier generation's `launch`, `prompt` or
/// `outcome` row that cannot be read says nothing of the guide, and fails nothing. The rows
/// around it that read whole are read: the last confirmed guided prompt of the session
/// resumed is the guide it holds, else its `launch` row's.
#[test]
fn a_damaged_row_of_an_earlier_generation_says_nothing_of_the_guide() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    drop(Writer::open(&path, 1).unwrap());
    let c = rusqlite::Connection::open(&path).unwrap();
    let insert = |generation: u32, kind: &str, body: &dyn rusqlite::ToSql| {
        let seq: i64 = c.query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM event", [], |r| r.get(0)).unwrap();
        c.execute("INSERT INTO event (seq, generation, turn, kind, at, body) VALUES (?1, ?2, 0, ?3, 't', ?4)", rusqlite::params![seq, generation, kind, body]).unwrap();
    };
    let confirmed = r#"{"action": "prompt:m1/human", "how": {"done": {"prompted": {"turn": 1}}}}"#;
    // Generation 1: its launch row torn.
    insert(1, "launch", &r#"{"harness": "fake", "session": "s1", "guide": "g1"#);
    // Generation 2: a launch row whole, a guided prompt torn, then its confirmation.
    insert(2, "launch", &r#"{"harness": "fake", "session": "s1", "guide": "g1"}"#);
    insert(2, "prompt", &r#"{"action": "prompt:m1/human", "text": "x", "guide": "g2"#);
    insert(2, "outcome", &confirmed);
    // Generation 3: a launch row of another type: its session is not known, and its whole
    // confirmed guided prompt is of no session.
    insert(3, "launch", &7);
    insert(3, "prompt", &r#"{"action": "prompt:m1/human", "text": "x", "guide": "g3"}"#);
    insert(3, "outcome", &confirmed);
    // Generation 4: whole, a guided prompt whose confirmation is torn, a body that is no
    // text at all, and a confirmed guided prompt.
    insert(4, "launch", &r#"{"harness": "fake", "session": "s1"}"#);
    insert(4, "prompt", &r#"{"action": "prompt:m1/human", "text": "x", "guide": "g3"}"#);
    insert(4, "outcome", &r#"{"action": "prompt:m1/human", "how": {"done""#);
    insert(4, "prompt", &vec![0xffu8, 0xfe]);
    insert(4, "prompt", &r#"{"action": "prompt:m2/human", "text": "x", "guide": "g4"}"#);
    insert(4, "outcome", &r#"{"action": "prompt:m2/human", "how": {"done": {"prompted": {"turn": 1}}}}"#);
    drop(c);
    let (_, loaded) = Writer::resuming(&path, 5, Some("s1")).expect("a damaged row fails no later open");
    assert_eq!(loaded.guide.as_deref(), Some("g4"));
    // Generation 2's own guide, read back with generation 4's rows gone.
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute("DELETE FROM event WHERE generation = 4", []).unwrap();
    drop(c);
    let (_, loaded) = Writer::resuming(&path, 5, Some("s1")).expect("a damaged row fails no later open");
    assert_eq!(loaded.guide.as_deref(), Some("g1"));
    assert_eq!(Writer::resuming(&path, 5, Some("s9")).unwrap().1.guide, None);
    assert_eq!(Writer::open(&path, 5).unwrap().1.guide, None);
}

/// One transaction of entry writes alone.
fn entries(w: &mut Writer, writes: Vec<EntryWrite>) {
    w.commit(&Tx { entries: writes, ..Tx::default() }).unwrap();
}

fn make(id: &str, kind: EntryKind, no: i64) -> EntryWrite {
    EntryWrite::Make { id: id.into(), kind, what: json!({"text": id}), order_no: 1000, no, void: false, at: "t".into() }
}

#[test]
fn an_entry_survives_a_reopen_whatever_start_wrote_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    // Start 1 makes two entries and begins one; start 2 makes a third and puts the begun one
    // back to do.
    {
        let (mut w, loaded) = Writer::open(&path, 1).unwrap();
        assert!(loaded.entries.is_empty());
        entries(&mut w, vec![make("prompt:m1/human", EntryKind::Prompt, 1), make("stop:s1", EntryKind::Stop, 2)]);
        entries(&mut w, vec![EntryWrite::Begin { id: "prompt:m1/human".into(), generation: 1, turn: 3, at: "t".into() }]);
    }
    {
        let (mut w, loaded) = Writer::open(&path, 2).unwrap();
        let ids: Vec<&str> = loaded.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["prompt:m1/human", "stop:s1"], "start 1's entries, in the order of R4");
        assert_eq!((loaded.entries[0].state, loaded.entries[0].generation, loaded.entries[0].turn), (EntryState::Begun, Some(1), Some(3)));
        entries(&mut w, vec![make("answer:r1", EntryKind::Answer, 3), EntryWrite::PutBack { id: "prompt:m1/human".into(), at: "t".into() }, EntryWrite::Void { id: "stop:s1".into(), at: "t".into() }]);
    }
    let (_, loaded) = Writer::open(&path, 3).unwrap();
    assert_eq!(
        loaded.entries,
        vec![
            Entry { id: "prompt:m1/human".into(), kind: EntryKind::Prompt, what: Some(json!({"text": "prompt:m1/human"})), order_no: 1000, no: 1, void: false, state: EntryState::Todo, generation: None, turn: None, at: "t".into() },
            Entry { id: "stop:s1".into(), kind: EntryKind::Stop, what: Some(json!({"text": "stop:s1"})), order_no: 1000, no: 2, void: true, state: EntryState::Todo, generation: None, turn: None, at: "t".into() },
            Entry { id: "answer:r1".into(), kind: EntryKind::Answer, what: Some(json!({"text": "answer:r1"})), order_no: 1000, no: 3, void: false, state: EntryState::Todo, generation: None, turn: None, at: "t".into() },
        ],
        "every start's entries, read by start 3"
    );
}

#[test]
fn an_ended_entry_has_no_content_and_keeps_its_id_and_result() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    {
        let (mut w, _) = Writer::open(&path, 1).unwrap();
        entries(&mut w, vec![make("prompt:m1/human", EntryKind::Prompt, 1), make("stop:s1", EntryKind::Stop, 2)]);
        entries(&mut w, vec![EntryWrite::Begin { id: "prompt:m1/human".into(), generation: 1, turn: 2, at: "t".into() }]);
        // A begun message whose turn gave no output; a stop of a turn that was not running.
        entries(
            &mut w,
            vec![
                EntryWrite::End { id: "prompt:m1/human".into(), result: EntryResult::NotDone(NotDone::NoOutput), at: "t".into() },
                EntryWrite::End { id: "stop:s1".into(), result: EntryResult::Effect, at: "t".into() },
            ],
        );
    }
    let (_, loaded) = Writer::open(&path, 2).unwrap();
    let [m, s] = &loaded.entries[..] else { panic!("two entries: {:?}", loaded.entries) };
    assert_eq!((m.id.as_str(), m.state, m.what.as_ref(), m.generation, m.turn), ("prompt:m1/human", EntryState::Ended(EntryResult::NotDone(NotDone::NoOutput)), None, Some(1), Some(2)));
    assert_eq!((s.id.as_str(), s.state, s.what.as_ref(), s.generation, s.turn), ("stop:s1", EntryState::Ended(EntryResult::Effect), None, None, None));
}
