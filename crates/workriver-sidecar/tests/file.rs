//! The output file (sidecar.md 4.1, 4.2, section 7): the reader that holds no transaction
//! open, the two formats it knows and any other, bounded pages, the harness's frames beside
//! the rows (decision 98), compressed in format 4, what a new generation loads, the entries
//! (the agent's, whatever start wrote them).

mod common;

use common::*;
use serde_json::json;
use workriver_sidecar::core::{Input, Timer};
use workriver_sidecar::file::{Entry, EntryKind, EntryResult, EntryState, EntryWrite, Item, NotDone, OpenError, PAGE_BYTES, PAGE_ROWS, Page, Part, Read, Reader, Row, Tx, What, Writer};
use workriver_sidecar::notice::notice_of;
use workriver_sidecar::protocol::ToDaemon;

fn row(seq: u64, kind: &str, body: serde_json::Value) -> Row {
    Row { seq, generation: 1, turn: 0, kind: kind.into(), at: "t".into(), body, raw: None }
}

fn rows(items: Vec<Item>) -> Vec<Row> {
    items.into_iter().map(|i| i.row().expect("a whole row").clone()).collect()
}

fn seqs(items: &[Item]) -> Vec<u64> {
    items.iter().map(Item::seq).collect()
}

/// A page with the frames.
fn framed(from: Page) -> Read {
    Read { raw: true, ..Read::page(from, 100) }
}

fn write(w: &mut Writer, rows: Vec<Row>) {
    w.commit(&Tx { rows, entries: vec![] }).unwrap();
}

/// The SQL of a file of format 4, as SQLite keeps it ([`FORMAT_3`] is the older one's).
const FORMAT_4: &str = include_str!("__fixtures__/output/format-4.sql");

fn sql_of(path: &std::path::Path) -> String {
    let c = rusqlite::Connection::open(path).unwrap();
    let mut q = c.prepare("SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY type <> 'table', type, name").unwrap();
    q.query_map([], |r| r.get::<_, String>(0)).unwrap().map(|sql| sql.unwrap() + ";\n").collect()
}

#[test]
fn a_file_of_another_format_is_unreadable_to_every_reader() {
    // A file of an earlier format (format 1, with its `action` table) is another format: no
    // writer opens it and no reader reads it.
    let dir = output_dir();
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
    assert!(matches!(Reader::open(&path), Err(OpenError::Format(f)) if f == "1"));
    // A file this version makes is of its format.
    let made = dir.path().join("made.sqlite");
    Writer::open(&made, 1).unwrap();
    let f: String = rusqlite::Connection::open(&made).unwrap().query_row("SELECT value FROM meta WHERE key = 'format'", [], |r| r.get(0)).unwrap();
    assert_eq!(f, workriver_sidecar::file::FORMAT);
    assert_eq!(f, "4");
    // Files of this format are out there: its schema stays (data.md section 5).
    assert_eq!(sql_of(&made), FORMAT_4, "add a new format");
}

#[test]
fn a_reader_holds_no_transaction_open() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    w.commit(&Tx { entries: vec![], rows: (1..=10).map(|s| row(s, "message", json!({"text": "x"}))).collect() }).unwrap();
    let reader = Reader::open(&path).unwrap();
    assert_eq!(reader.page(Page::After(0), 5).unwrap().items.len(), 5);
    // Between reads the reader pins nothing: the writer commits and a full checkpoint
    // truncates the WAL.
    w.commit(&Tx { entries: vec![], rows: (11..=20).map(|s| row(s, "message", json!({"text": "x"}))).collect() }).unwrap();
    let other = rusqlite::Connection::open(&path).unwrap();
    let (busy, _, _): (i64, i64, i64) = other.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!(busy, 0, "the checkpoint was blocked by a reader");
    assert_eq!(reader.head().unwrap(), 20);
}

#[test]
fn a_file_of_a_format_this_version_does_not_know_is_not_touched() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    {
        // A later version's file, in its own journal mode.
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA journal_mode = DELETE; CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT); INSERT INTO meta VALUES ('format', '5'); CREATE TABLE later(x);").unwrap();
    }
    let before = std::fs::read(&path).unwrap();
    let refused = [Writer::open(&path, 1).err().unwrap(), Reader::open(&path).err().unwrap()];
    for e in refused {
        assert!(matches!(&e, OpenError::Format(f) if f == "5"), "{e:?}");
        assert_eq!(e.to_string(), "the output file has format 5, which this version does not know");
    }
    assert_eq!(std::fs::read(&path).unwrap(), before, "the file was written to");
    let mode: String = rusqlite::Connection::open(&path).unwrap().query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!(mode, "delete");
    assert!(!dir.path().join("output.sqlite-wal").exists());
}

/// A file that has tables and no `format` is no new file: nothing says how its rows are to be
/// read, so no writer takes it up and nothing in it is changed, its journal mode included. Red: a
/// file of format 3 that lost the key, or the table it is in, marked as one of format 4, which no
/// row can be written to.
#[test]
fn a_file_with_tables_and_no_format_is_not_touched() {
    for lost in ["DELETE FROM meta WHERE key = 'format'", "DROP TABLE meta"] {
        let dir = output_dir();
        let path = dir.path().join("output.sqlite");
        old_file(&path)
            .execute_batch(&format!("INSERT INTO event(generation, turn, kind, at, body, raw) VALUES (1, 0, 'message', 't', '{{}}', '{{}}');
                                     {lost}; PRAGMA journal_mode = DELETE;"))
            .unwrap();
        let before = std::fs::read(&path).unwrap();
        let refused = [Writer::open(&path, 2).err(), Reader::open(&path).err()];
        assert!(std::fs::read(&path).unwrap() == before, "the file was written to: {lost}");
        for e in refused {
            assert_eq!(e.map(|e| e.to_string()).as_deref(), Some("the output file has tables and no format"), "{lost}");
        }
        assert!(!dir.path().join("output.sqlite-wal").exists(), "{lost}");
    }
}

/// A file with nothing in it is made new, as one that is not there: a start that ended before its
/// first commit leaves such a one, of no bytes or already in its journal mode. To a reader it is
/// not ready. Red: an agent that can never start again because its first start was cut short.
#[test]
fn a_file_with_nothing_in_it_is_made_new() {
    for left in ["", "PRAGMA journal_mode = WAL"] {
        let dir = output_dir();
        let path = dir.path().join("output.sqlite");
        std::fs::write(&path, "").unwrap();
        rusqlite::Connection::open(&path).unwrap().execute_batch(left).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len() == 0, left.is_empty());
        assert!(matches!(Reader::open(&path), Err(OpenError::NotReady)), "{left:?}");
        let (mut w, _) = Writer::open(&path, 1).unwrap();
        write(&mut w, vec![row(1, "message", json!({}))]);
        assert_eq!(sql_of(&path), FORMAT_4, "{left:?}");
        assert_eq!(Reader::open(&path).unwrap().head().unwrap(), 1, "{left:?}");
    }
}

#[test]
fn pages_are_bounded_and_read_from_either_end() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let big = "y".repeat(300 * 1024);
    w.commit(&Tx { entries: vec![], rows: (1..=700).map(|s| row(s, "delta", json!({"text": if s > 680 { big.clone() } else { "x".into() }}))).collect() }).unwrap();
    let r = Reader::open(&path).unwrap();
    let first = r.page(Page::After(0), 10_000).unwrap().items;
    assert_eq!(first.len(), PAGE_ROWS);
    assert_eq!(first[0].seq(), 1);
    let last = r.page(Page::End, 10_000).unwrap().items;
    // 4 MiB of bodies at most: the last rows are 300 KiB each.
    assert!(last.len() < 20 && last.last().unwrap().seq() == 700 && last.windows(2).all(|p| p[0].seq() + 1 == p[1].seq()));
    let before = r.page(Page::Before(100), 3).unwrap().items;
    assert_eq!(before.iter().map(Item::seq).collect::<Vec<_>>(), vec![97, 98, 99]);
}

#[test]
fn a_cursor_beyond_every_row_is_read_as_such() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    w.commit(&Tx { entries: vec![], rows: (1..=5).map(|s| row(s, "message", json!({}))).collect() }).unwrap();
    let r = Reader::open(&path).unwrap();
    assert!(r.page(Page::After(u64::MAX), 10).unwrap().items.is_empty());
    assert!(r.page(Page::After(i64::MAX as u64), 10).unwrap().items.is_empty());
    assert_eq!(r.page(Page::Before(u64::MAX), 2).unwrap().items.iter().map(Item::seq).collect::<Vec<_>>(), vec![4, 5]);
}

#[test]
fn a_row_larger_than_a_page_comes_as_its_size_and_is_read_in_parts() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let text = "z".repeat(5 * 1024 * 1024);
    w.commit(&Tx { entries: vec![], rows: vec![row(1, "message", json!({"text": "small"})), row(2, "request", json!({"text": text})), row(3, "message", json!({"text": "after"}))] })
        .unwrap();
    let r = Reader::open(&path).unwrap();
    let page = r.page(Page::After(0), 10).unwrap().items;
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
    let dir = output_dir();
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
    })
    .unwrap();
    let r = Reader::open(&path).unwrap();
    // By default: the mapped rows only, no frame, no `frame` row.
    let plain = rows(r.page(Page::After(0), 10).unwrap().items);
    assert_eq!(plain.iter().map(|r| r.seq).collect::<Vec<_>>(), vec![1, 3, 4]);
    assert!(plain.iter().all(|r| r.raw.is_none()));
    // Asked: both, and the frames' bytes count: 3 MiB + 2 MiB do not fit in one page.
    let with = r.read(&Read { raw: true, ..Read::page(Page::After(0), 10) }).unwrap().items;
    assert_eq!(with.iter().map(Item::seq).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(with[1].row().unwrap().raw.as_ref().map(Vec::len), Some(3 * 1024 * 1024));
    // By turn and by kind.
    assert_eq!(rows(r.read(&Read { turn: Some(4), ..Read::page(Page::After(0), 10) }).unwrap().items).iter().map(|r| r.seq).collect::<Vec<_>>(), vec![4]);
    assert_eq!(rows(r.read(&Read { kind: Some("delta".into()), ..Read::page(Page::After(0), 10) }).unwrap().items).iter().map(|r| r.seq).collect::<Vec<_>>(), vec![3]);
}

/// Format 4: a frame is kept compressed when that is smaller, else as it came, and what comes
/// out is what went in, whether or not it is text.
#[test]
fn a_frame_comes_back_byte_for_byte_however_it_is_kept() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let mut rng = fastrand::Rng::with_seed(4);
    let noise: Vec<u8> = (0..50_000).map(|_| rng.u8(..)).collect();
    // A picture's frame has the picture twice, further apart than 32 KiB.
    let twice = [b"{\"a\":\"", &noise[..], b"\",\"b\":\"", &noise[..], b"\"}"].concat();
    let frames: [(&[u8], &str); 5] = [
        (br#"{"type":"stream_event","event":{"type":"content_block_delta","type":"stream_event"}}"#, "blob"),
        (&[0xff, 0xfe, 0, b'x'].repeat(50), "blob"),
        (&twice, "blob"),
        (&noise, "text"),
        (b"", "text"),
    ];
    write(&mut w, (1..).zip(&frames).map(|(seq, (raw, _))| Row { raw: Some(raw.to_vec()), ..row(seq, "message", json!({})) }).chain([row(6, "message", json!({}))]).collect());
    let c = rusqlite::Connection::open(&path).unwrap();
    let kept: Vec<(Option<usize>, String, usize)> = c.prepare("SELECT raw_size, typeof(raw), coalesce(octet_length(raw), 0) FROM event ORDER BY seq").unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<Result<_, _>>().unwrap();
    let r = Reader::open(&path).unwrap();
    let got = rows(r.read(&framed(Page::After(0))).unwrap().items);
    for (i, (raw, kind)) in frames.iter().enumerate() {
        assert_eq!((kept[i].0, kept[i].1.as_str()), (Some(raw.len()), *kind), "frame {i}");
        assert!(if *kind == "blob" { kept[i].2 < raw.len() } else { kept[i].2 == raw.len() }, "frame {i}: {}", kept[i].2);
        assert!(got[i].raw.as_deref() == Some(*raw), "frame {i}");
        assert!(r.part(i as u64 + 1, Part::Raw, 0, PAGE_BYTES).unwrap() == *raw, "frame {i}");
    }
    assert!(kept[2].2 < noise.len() + 1000, "the second copy is found: {}", kept[2].2);
    assert_eq!((&kept[5], &got[5].raw), (&(None, "null".into(), 0), &None), "a row no frame gave");
}

/// A file keeps its format to its end: one of format 3 is written on in format 3, and what an
/// earlier version and this one put in it is read alike.
#[test]
fn a_file_of_format_3_is_written_on_and_read_in_format_3() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let frame = "the same words, the same words, ".repeat(100);
    old_file(&path).execute("INSERT INTO event(seq, generation, turn, kind, at, body, raw) VALUES (1, 1, 0, 'message', 't', '{\"n\":1}', ?1)", [&frame]).unwrap();
    let (mut w, loaded) = Writer::open(&path, 2).unwrap();
    assert_eq!((loaded.head, loaded.file.as_str()), (1, "0123456789abcdef0123456789abcdef"));
    write(&mut w, vec![Row { raw: Some(frame.clone().into()), generation: 2, ..row(2, "message", json!({"n": 2})) }, Row { generation: 2, ..row(3, "delta", json!({"n": 3})) }]);
    drop(w);
    assert_eq!(sql_of(&path), FORMAT_3, "the file was changed");
    let c = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(c.query_row("SELECT value FROM meta WHERE key = 'format'", [], |r| r.get::<_, String>(0)).unwrap(), "3");
    assert_eq!(c.query_row("SELECT count(*) FROM event WHERE typeof(raw) = 'text' AND raw = ?1", [&frame], |r| r.get::<_, i64>(0)).unwrap(), 2);
    let r = Reader::open(&path).unwrap();
    let got = rows(r.read(&framed(Page::After(0))).unwrap().items);
    assert_eq!(got.iter().map(|r| r.raw.as_deref()).collect::<Vec<_>>(), [Some(frame.as_bytes()), Some(frame.as_bytes()), None]);
    assert_eq!(r.part(2, Part::Raw, 4, 4).unwrap(), b"same");
    assert_eq!(Writer::open(&path, 3).unwrap().1.head, 3);
}

/// A page's bound counts the bytes the harness sent, not the few they are kept in, and a row
/// too large for a page is told by its sizes: its frame is not even looked into.
#[test]
fn a_page_of_large_frames_is_bounded_by_what_they_unpack_to() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let frame = |n: usize| Some(b"0123456789".repeat(n / 10));
    write(&mut w, (1..=20).map(|s| Row { raw: frame(1_000_000), ..row(s, "message", json!({})) }).collect());
    write(&mut w, (21..=40).map(|s| Row { raw: frame(5_000_000), ..row(s, "message", json!({})) }).collect());
    let r = Reader::open(&path).unwrap();
    let got = r.read(&framed(Page::After(0))).unwrap();
    assert_eq!((seqs(&got.items), got.through), (vec![1, 2, 3, 4], 4));
    rusqlite::Connection::open(&path).unwrap().execute("UPDATE event SET raw = zeroblob(octet_length(raw)) WHERE seq > 20", []).unwrap();
    let large = r.read(&framed(Page::After(20))).unwrap().items;
    assert_eq!(large.len(), 20);
    assert!(large.iter().all(|i| matches!(i, Item::Large { raw: 5_000_000, body: 2, .. })), "{large:?}");
}

/// A frame larger than a page is read by its parts, cut from its own bytes.
#[test]
fn a_frame_larger_than_a_page_is_read_in_parts_of_its_own_bytes() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let frame: Vec<u8> = (0..1_000_000u32).flat_map(|n| format!("{n:09}\n").into_bytes()).collect();
    write(&mut w, vec![Row { raw: Some(frame.clone()), ..row(1, "message", json!({})) }]);
    let r = Reader::open(&path).unwrap();
    assert!(matches!(r.read(&framed(Page::After(0))).unwrap().items[..], [Item::Large { raw: 10_000_000, .. }]));
    let mut whole = Vec::new();
    while whole.len() < frame.len() {
        let part = r.part(1, Part::Raw, whole.len(), usize::MAX).unwrap();
        assert!(!part.is_empty() && part.len() <= PAGE_BYTES);
        whole.extend(part);
    }
    assert!(whole == frame);
    assert_eq!(r.part(1, Part::Raw, 15, 5).unwrap(), frame[15..20]);
    for past in [frame.len(), usize::MAX] {
        assert!(r.part(1, Part::Raw, past, 5).unwrap().is_empty());
    }
    assert!(r.part(2, Part::Raw, 0, 5).unwrap().is_empty(), "no such row");
}

/// A frame that is not what the row says is that row's error: the page's other rows are read,
/// and so is the row itself by who does not ask for its frame, the sender above all.
#[test]
fn a_damaged_frame_is_its_row_s_error_alone() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let packed = b"the same words, ".repeat(100);
    let plain = b"short".to_vec();
    let frames = |raw: &Vec<u8>, seq| Row { raw: Some(raw.clone()), ..row(seq, "message", json!({"n": seq})) };
    write(&mut w, vec![frames(&packed, 1), frames(&packed, 2), frames(&plain, 3), frames(&packed, 4)]);
    let c = rusqlite::Connection::open(&path).unwrap();
    let blob: Vec<u8> = c.query_row("SELECT raw FROM event WHERE seq = 2", [], |r| r.get(0)).unwrap();
    let changed = |f: &dyn Fn(&mut Vec<u8>)| {
        let mut b = blob.clone();
        f(&mut b);
        b
    };
    let end = blob.len() - 1;
    let set = |seq: i64, size: &dyn rusqlite::ToSql, raw: &dyn rusqlite::ToSql| {
        c.execute("UPDATE event SET raw_size = ?2, raw = ?3 WHERE seq = ?1", rusqlite::params![seq, size, raw]).unwrap();
    };
    let sent = packed.len();
    let empty = zstd::bulk::compress(b"", 3).unwrap();
    let text = String::from_utf8(plain.clone()).unwrap();
    type Value<'a> = &'a dyn rusqlite::ToSql;
    let cases: [(&str, i64, Value, Value); 18] = [
        ("a byte of the checksum", 2, &sent, &changed(&|b| b[end] ^= 1)),
        ("a byte of the content", 2, &sent, &changed(&|b| b[end / 2] ^= 1)),
        ("cut", 2, &sent, &changed(&|b| b.truncate(end))),
        ("a byte behind its end", 2, &sent, &changed(&|b| b.push(0))),
        ("another frame behind it", 2, &sent, &changed(&|b| b.extend(&empty))),
        ("the same frame twice", 2, &(2 * sent), &changed(&|b| b.extend_from_within(..))),
        ("no frame", 2, &sent, &vec![7u8; 20]),
        ("more bytes than said", 2, &(sent - 1), &blob),
        ("fewer bytes than said", 2, &(sent + 1), &blob),
        ("as large as it is kept", 2, &blob.len(), &blob),
        ("the frame of nothing, which is larger", 2, &0, &empty),
        ("an empty BLOB", 2, &sent, &Vec::<u8>::new()),
        ("a BLOB of no size", 2, &rusqlite::types::Null, &blob),
        ("a size that is no number", 2, &"many", &blob),
        ("a size of less than nothing", 2, &-1, &blob),
        ("a TEXT longer than said", 3, &(plain.len() - 1), &text),
        ("a TEXT shorter than said", 3, &(plain.len() + 1), &text),
        ("a size and no frame", 3, &plain.len(), &rusqlite::types::Null),
    ];
    for (case, seq, size, raw) in cases {
        set(seq, size, raw);
        let r = Reader::open(&path).unwrap();
        let got = r.read(&framed(Page::After(0))).unwrap();
        assert_eq!((seqs(&got.items), got.through), (vec![1, 2, 3, 4], 4), "{case}");
        for i in &got.items {
            if i.seq() == seq as u64 {
                assert!(matches!(i, Item::Unreadable { generation: Some(1), .. }), "{case}: {i:?}");
            } else {
                assert!(i.row().is_some_and(|r| r.raw.as_ref() == Some(if r.seq == 3 { &plain } else { &packed })), "{case}: {i:?}");
            }
        }
        let e = r.part(seq as u64, Part::Raw, 0, 5).expect_err(case).to_string();
        assert!(e.contains(&format!("row {seq}")), "{case}: {e}");
        assert_eq!(r.part(seq as u64, Part::Body, 0, 5).unwrap(), b"{\"n\":");
        assert_eq!(rows(r.page(Page::After(0), 10).unwrap().items).iter().map(|r| r.body["n"].as_u64()).collect::<Vec<_>>(), [Some(1), Some(2), Some(3), Some(4)], "{case}");
        set(2, &sent, &blob);
        set(3, &plain.len(), &text);
    }
}

/// Every read returns the `seq` it looked up to (section 7): going on from it reaches every
/// row the read selects once, in order, and a stretch of rows a page leaves out is passed.
#[test]
fn a_read_says_how_far_it_looked_and_a_stretch_of_frames_moves_it() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    // 1 to 3 messages, 4 to 9 frame rows, 10 a message, 11 to 12 frame rows.
    let kind = |s: u64| if (4..=9).contains(&s) || s > 10 { "frame" } else { "message" };
    w.commit(&Tx { entries: vec![], rows: (1..=12).map(|s| row(s, kind(s), json!({"n": s}))).collect() }).unwrap();
    let r = Reader::open(&path).unwrap();
    // At the row limit: the last row passed.
    let g = r.page(Page::After(0), 2).unwrap();
    assert_eq!((g.items.iter().map(Item::seq).collect::<Vec<_>>(), g.through, g.head), (vec![1, 2], 2, 12));
    // To the end: the head, the frame rows after the last message passed with it.
    let g = r.page(Page::After(2), 10).unwrap();
    assert_eq!((g.items.iter().map(Item::seq).collect::<Vec<_>>(), g.through), (vec![3, 10], 12));
    // Only frame rows after the position: no row, and the position moved.
    let g = r.page(Page::After(10), 10).unwrap();
    assert!(g.items.is_empty());
    assert_eq!(g.through, 12);
    // From the end and before a position: the first row passed, 0 at the file's start.
    let g = r.page(Page::End, 1).unwrap();
    assert_eq!((g.items.iter().map(Item::seq).collect::<Vec<_>>(), g.through, g.head), (vec![10], 10, 12));
    let g = r.page(Page::Before(10), 10).unwrap();
    assert_eq!((g.items.iter().map(Item::seq).collect::<Vec<_>>(), g.through), (vec![1, 2, 3], 0));
    // At the row limit with nothing after it the read selects: not stopped, both ways (the
    // code review's P3-1: a continuation that would read nothing is not given).
    let g = r.page(Page::After(3), 1).unwrap();
    assert_eq!((g.items.iter().map(Item::seq).collect::<Vec<_>>(), g.through), (vec![10], 12), "only frame rows after it");
    let g = r.page(Page::End, 4).unwrap();
    assert_eq!((g.items.iter().map(Item::seq).collect::<Vec<_>>(), g.through), (vec![1, 2, 3, 10], 0), "no row before it");
    // Asked with the frames, the frame rows are rows like any other.
    let g = r.read(&Read { raw: true, ..Read::page(Page::After(10), 10) }).unwrap();
    assert_eq!((g.items.iter().map(Item::seq).collect::<Vec<_>>(), g.through), (vec![11, 12], 12));
    // Going on from `through` reads each row once, in order, whatever the page size.
    for size in 1..=4 {
        let (mut at, mut seen) = (0, Vec::new());
        loop {
            let g = r.page(Page::After(at), size).unwrap();
            seen.extend(g.items.iter().map(Item::seq));
            if g.through == g.head {
                break;
            }
            assert!(g.through > at, "a read that did not reach the end moved on");
            at = g.through;
        }
        assert_eq!(seen, vec![1, 2, 3, 10], "page size {size}");
    }
}

/// A page stopped by its bytes looked up to the last row it took, never past the one it left.
#[test]
fn a_page_stopped_by_its_bytes_goes_on_at_the_row_it_left() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let big = "b".repeat(PAGE_BYTES / 3);
    w.commit(&Tx { entries: vec![], rows: (1..=5).map(|s| row(s, "message", json!({"text": big}))).collect() }).unwrap();
    let r = Reader::open(&path).unwrap();
    let g = r.page(Page::After(0), 10).unwrap();
    assert_eq!((g.items.iter().map(Item::seq).collect::<Vec<_>>(), g.through), (vec![1, 2], 2));
    let g = r.page(Page::After(g.through), 10).unwrap();
    assert_eq!((g.items.iter().map(Item::seq).collect::<Vec<_>>(), g.through), (vec![3, 4], 4));
    let g = r.page(Page::End, 10).unwrap();
    assert_eq!((g.items.iter().map(Item::seq).collect::<Vec<_>>(), g.through), (vec![4, 5], 4));
}

#[test]
fn a_new_start_loads_no_body_of_an_ended_entry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let text = "q".repeat(512 * 1024);
    {
        let mut r = Rig::on(&path, 1);
        r.up();
        for i in 0..32 {
            let id = format!("prompt:m{i}/human");
            let h = format!("h{i}");
            r.give(vec![prompt(&id, i, &text)]);
            r.harness(json!({"t": "started", "turn": h}));
            r.harness(json!({"t": "echo", "id": id, "turn": h}));
            r.harness(json!({"t": "output", "turn": h, "text": "ok"}));
            r.harness(json!({"t": "ended", "turn": h, "how": "completed"}));
        }
        r.step(Input::Ended { reason: None, group: Default::default(), unlisted: false, left: std::time::Duration::from_secs(5), leader_gone: true });
    }
    // An ended entry keeps its id and its result, and no content (delivery.md R6).
    let (mut w, loaded) = Writer::open(&path, 2).unwrap();
    assert_eq!(loaded.entries.len(), 32);
    assert!(loaded.entries.iter().all(|e| e.what.is_none() && e.state == EntryState::Ended(EntryResult::Effect)), "an ended entry's body was loaded");
    // One to do keeps its body.
    w.commit(&Tx { entries: vec![EntryWrite::Make { id: "prompt:held/human".into(), kind: EntryKind::Prompt, what: json!({"prompt": {"text": "keep me"}}), order_no: 1000, no: 99, void: false, at: "t".into() }], ..Tx::default() }).unwrap();
    drop(w);
    let (_, loaded) = Writer::open(&path, 3).unwrap();
    let held = loaded.entries.iter().find(|e| e.id == "prompt:held/human").unwrap();
    assert_eq!(held.what, Some(What::Prompt { text: "keep me".into(), asked_for: None }));
}

#[test]
fn positions_beyond_the_signed_range_neither_alias_nor_omit_a_row() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    let top = i64::MAX as u64;
    w.commit(&Tx { entries: vec![], rows: vec![row(1, "message", json!({"n": 1})), row(2, "message", json!({"n": 2})), row(top, "message", json!({"n": 3}))] }).unwrap();
    let r = Reader::open(&path).unwrap();
    assert_eq!(r.page(Page::Before(u64::MAX), 2).unwrap().items.iter().map(Item::seq).collect::<Vec<_>>(), vec![2, top]);
    assert_eq!(r.page(Page::Before(top), 5).unwrap().items.iter().map(Item::seq).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(r.page(Page::After(top - 1), 5).unwrap().items.iter().map(Item::seq).collect::<Vec<_>>(), vec![top]);
    assert_eq!(r.part(top, Part::Body, 0, 2).unwrap(), b"{\"".to_vec());
    assert!(r.part(u64::MAX, Part::Body, 0, 2).unwrap().is_empty());
    assert!(r.part(top + 1, Part::Body, 0, 2).unwrap().is_empty());
    assert!(r.part(1, Part::Body, usize::MAX, 2).unwrap().is_empty());
    assert!(r.part(1, Part::Body, i64::MAX as usize, 2).unwrap().is_empty());
}

/// A generation's file after its sidecar was killed: what the rig wrote, the rig dropped.
fn dead_generation(path: &std::path::Path, generation: u32, f: impl FnOnce(&mut Rig)) {
    let mut r = Rig::on(path, generation);
    r.up();
    f(&mut r);
}

fn put(path: &std::path::Path, rows: &[(u64, u32, &str, &str)]) {
    let c = rusqlite::Connection::open(path).unwrap();
    for (seq, turn, kind, body) in rows {
        c.execute("INSERT INTO event(seq, generation, turn, kind, at, body) VALUES (?1, 1, ?2, ?3, 't', ?4)", rusqlite::params![*seq as i64, turn, kind, body]).unwrap();
    }
}

#[test]
fn a_row_that_cannot_be_decoded_whole_gives_no_notice() {
    // One decoding of a row (B3): a whole typed record, or nothing.
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    dead_generation(&path, 1, |r| {
        r.give(vec![prompt("prompt:m1/human", 1, "quick")]);
        r.harness(json!({"t": "started", "turn": "h1"}));
        r.harness(json!({"t": "echo", "id": "prompt:m1/human", "turn": "h1"}));
    });
    let head = Reader::open(&path).unwrap().head().unwrap();
    put(&path, &[
        // `turn` without its phase; with a `how` of another type; torn.
        (head + 1, 1, "turn", r#"{"how": "completed"}"#),
        (head + 2, 1, "turn", r#"{"phase": "ended", "how": 7}"#),
        (head + 3, 1, "turn", r#"{"phase": "en"#),
        // `stopped` torn, of another type, with a field of the wrong type.
        (head + 4, 1, "stopped", r#"{"reason": "ex"#),
        (head + 5, 1, "stopped", r#""stopped""#),
        (head + 6, 1, "stopped", r#"{"reason": 7}"#),
        (head + 7, 1, "unusable", r#"{"reason": ["quota"]}"#),
        // A record's fields in an array, not an object.
        (head + 8, 1, "stopped", r#"["exited"]"#),
    ]);
    let rd = Reader::open(&path).unwrap();
    // No notice of any of them; each is read, in its place.
    let notices = |after: u64| -> (Vec<u64>, Vec<ToDaemon>) {
        let page = rd.page(Page::After(after), 100).unwrap().items;
        (page.iter().map(Item::seq).collect(), page.iter().filter_map(Item::row).filter_map(notice_of).collect())
    };
    let (seqs, none) = notices(head);
    assert_eq!(none, vec![], "{none:?}");
    assert_eq!(seqs, (head + 1..=head + 8).collect::<Vec<_>>());
    // A whole row after them is read.
    put(&path, &[(head + 9, 1, "stopped", r#"{"reason": "exited"}"#)]);
    assert!(matches!(&notices(head + 8).1[..], [ToDaemon::Stopped { reason: Some(r), .. }] if r == "exited"));
}

#[test]
fn a_row_whose_header_cannot_be_read_gives_nothing_and_the_position_moves_past_it() {
    // An unreadable record is one whose body or whose header cannot be read (B3): it gives
    // nothing, and the readable rows around it are read. A failure of the read itself is
    // another thing, and stays an error.
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    dead_generation(&path, 1, |r| {
        r.give(vec![prompt("prompt:m1/human", 1, "quick")]);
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
        ins(head + 3, &"one", &"compacted", &"{}");
        ins(head + 4, &1, &"compacted", &b"{}".to_vec());
        ins(head + 5, &1, &"compacted", &"{}");
    }
    let rd = Reader::open(&path).unwrap();
    let page = rd.page(Page::After(head), 10).unwrap().items;
    // The page reader passes them, in their places: the readable rows around them are read.
    assert_eq!(page.iter().map(Item::seq).collect::<Vec<_>>(), vec![head + 1, head + 2, head + 3, head + 4, head + 5]);
    assert!(matches!(&page[..], [Item::Row(_), Item::Unreadable { .. }, Item::Unreadable { .. }, Item::Unreadable { .. }, Item::Row(_)]), "{page:?}");
    let notices: Vec<ToDaemon> = page.iter().filter_map(Item::row).filter_map(notice_of).collect();
    assert!(matches!(&notices[..], [ToDaemon::Compacted { seq: a }, ToDaemon::Compacted { seq: b }] if *a == head + 1 && *b == head + 5), "{notices:?}");
    // A writer of a later generation opens the file whatever its rows are.
    assert!(Writer::open(&path, 1).is_ok());
    // The read itself failing is an error, never a page of nothing.
    rusqlite::Connection::open(&path).unwrap().execute_batch("DROP TABLE event").unwrap();
    assert!(rd.page(Page::After(head), 10).is_err());
}

#[test]
fn a_file_keeps_its_identity_and_a_file_made_again_in_its_place_has_another() {
    // A `seq` is a position in one file (3.5): the identity is made with the file, kept by
    // every later open and given by every read; a file made again where it was is another.
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let first = Writer::open(&path, 1).unwrap().1.file;
    assert_eq!(first.len(), 32, "128 random bits, in hex: {first}");
    assert_eq!(Writer::open(&path, 2).unwrap().1.file, first);
    let reader = Reader::open(&path).unwrap();
    assert_eq!(reader.file().unwrap(), first);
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
    let dir = output_dir();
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
    w.commit(&Tx { entries: vec![], rows }).unwrap();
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
    let dir = output_dir();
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

/// A file request's card reads the change from its item's `tool` row (sidecar.md 5.5; page.md
/// 8.3): the latest row of that item in that generation, none of another generation, none for
/// an item with no row; a body that is not JSON is stored and names no item. Red: the first
/// row of the item; a row of another generation; an insert refused by the index.
#[test]
fn an_item_s_latest_tool_row_is_found_in_its_generation() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let tool = |item: &str, phase: &str| json!({"t": "tool", "item": item, "phase": phase, "title": "t"});
    {
        let mut r = Rig::on(&path, 1);
        r.up();
        r.harness(tool("c1", "started"));
        r.harness(tool("c2", "started"));
        r.harness(tool("c1", "completed"));
        r.step(Input::Timer(Timer::Flush));
    }
    {
        let mut r = Rig::on(&path, 2);
        r.up();
        r.harness(tool("c2", "started"));
        r.step(Input::Timer(Timer::Flush));
    }
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute("INSERT INTO event (generation, turn, kind, at, body) VALUES (1, 0, 'tool', 't', '{\"item\": \"c1\"')", []).unwrap();
    drop(c);
    let reader = Reader::open(&path).unwrap();
    let found = |g: u32, item: &str| {
        reader.item(g, item).unwrap().map(|seq| {
            let row = reader.page(Page::After(seq - 1), 1).unwrap().items.into_iter().next().unwrap().row().cloned().unwrap();
            (row.generation, row.body["item"].as_str().unwrap().to_owned(), row.body["phase"].as_str().unwrap().to_owned())
        })
    };
    assert_eq!(found(1, "c1"), Some((1, "c1".into(), "completed".into())));
    assert_eq!(found(1, "c2"), Some((1, "c2".into(), "started".into())));
    assert_eq!(found(2, "c2"), Some((2, "c2".into(), "started".into())));
    assert_eq!((found(2, "c1"), found(1, "c9")), (None, None));
}

/// B3 at the open of a later generation: an earlier generation's `launch` or `prompt` row
/// that cannot be read says nothing of the guide, and fails nothing. The rows around it that
/// read whole are read: the guide of the last prompt of the session resumed whose entry took
/// effect in its generation is the guide it holds, else its `launch` row's.
#[test]
fn a_damaged_row_of_an_earlier_generation_says_nothing_of_the_guide() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output.sqlite");
    let (mut w, _) = Writer::open(&path, 1).unwrap();
    // An entry begun in `generation` that ended `result`.
    let mut took = |id: &str, generation: u32, result: EntryResult| {
        entries(&mut w, vec![make(id, EntryKind::Prompt, 0)]);
        entries(&mut w, vec![EntryWrite::Begin { id: id.into(), generation, turn: 1, at: "t".into() }]);
        entries(&mut w, vec![EntryWrite::End { id: id.into(), result, at: "t".into() }]);
    };
    took("prompt:m2/human", 2, EntryResult::Effect);
    took("prompt:m3/human", 3, EntryResult::Effect);
    took("prompt:m4a/human", 4, EntryResult::NotDone(NotDone::NoOutput));
    took("prompt:m4b/human", 4, EntryResult::Effect);
    drop(w);
    let c = rusqlite::Connection::open(&path).unwrap();
    let insert = |generation: u32, kind: &str, body: &dyn rusqlite::ToSql| {
        let seq: i64 = c.query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM event", [], |r| r.get(0)).unwrap();
        c.execute("INSERT INTO event (seq, generation, turn, kind, at, body) VALUES (?1, ?2, 0, ?3, 't', ?4)", rusqlite::params![seq, generation, kind, body]).unwrap();
    };
    // Generation 1: its launch row torn.
    insert(1, "launch", &r#"{"harness": "fake", "session": "s1", "guide": "g1"#);
    // Generation 2: a launch row whole, then a guided prompt torn whose entry took effect.
    insert(2, "launch", &r#"{"harness": "fake", "session": "s1", "guide": "g1"}"#);
    insert(2, "prompt", &r#"{"id": "prompt:m2/human", "text": "x", "guide": "g2"#);
    // Generation 3: a launch row of another type: its session is not known, and its whole
    // guided prompt that took effect is of no session.
    insert(3, "launch", &7);
    insert(3, "prompt", &r#"{"id": "prompt:m3/human", "text": "x", "guide": "g3"}"#);
    // Generation 4: whole, a guided prompt whose entry did not take effect, a body that is no
    // text at all, and a guided prompt that took effect.
    insert(4, "launch", &r#"{"harness": "fake", "session": "s1"}"#);
    insert(4, "prompt", &r#"{"id": "prompt:m4a/human", "text": "x", "guide": "g3"}"#);
    insert(4, "prompt", &vec![0xffu8, 0xfe]);
    insert(4, "prompt", &r#"{"id": "prompt:m4b/human", "text": "x", "guide": "g4"}"#);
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

/// What an entry of `kind` asks, as a delivery spells it (sidecar.md 3.4).
fn spelled(kind: EntryKind, id: &str) -> serde_json::Value {
    match kind {
        EntryKind::Prompt => json!({"prompt": {"text": id}}),
        EntryKind::Stop => json!({"stop": {"generation": 1, "turn": 1}}),
        EntryKind::Answer => json!({"answer": {"generation": 1, "request": 9, "answer": {"option": "accept"}}}),
        EntryKind::Close => json!({"close": {"generation": 1}}),
    }
}

fn make(id: &str, kind: EntryKind, no: i64) -> EntryWrite {
    EntryWrite::Make { id: id.into(), kind, what: spelled(kind, id), order_no: 1000, no, void: false, at: "t".into() }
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
            Entry { id: "prompt:m1/human".into(), kind: EntryKind::Prompt, what: Some(What::Prompt { text: "prompt:m1/human".into(), asked_for: None }), order_no: 1000, no: 1, void: false, state: EntryState::Todo, generation: None, turn: None, at: "t".into() },
            Entry { id: "stop:s1".into(), kind: EntryKind::Stop, what: Some(What::Stop { generation: 1, turn: 1 }), order_no: 1000, no: 2, void: true, state: EntryState::Todo, generation: None, turn: None, at: "t".into() },
            Entry { id: "answer:r1".into(), kind: EntryKind::Answer, what: Some(What::Answer { generation: 1, request: 9, answer: json!({"option": "accept"}) }), order_no: 1000, no: 3, void: false, state: EntryState::Todo, generation: None, turn: None, at: "t".into() },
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

/// The file holds an entry not ended only with what it asks, of its kind (the core makes one
/// only of a `what` that reads, and an end clears it): any other row is a fault at the load,
/// never an entry that cannot be carried out.
#[test]
fn an_entry_not_ended_whose_content_does_not_read_is_not_loaded() {
    let cases: [(&str, &str); 4] = [
        // Of another kind's spelling.
        ("UPDATE entry SET what = '{\"stop\":{\"generation\":1,\"turn\":1}}' WHERE id = 'prompt:m1/human'", "of another kind"),
        // Not JSON.
        ("UPDATE entry SET what = 'not json' WHERE id = 'prompt:m1/human'", "not JSON"),
        // None.
        ("UPDATE entry SET what = NULL WHERE id = 'prompt:m1/human'", "none"),
        // Ended, with content.
        ("UPDATE entry SET state = 'ended', result = 'effect' WHERE id = 'prompt:m1/human'", "ended with content"),
    ];
    for (sql, case) in cases {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.sqlite");
        {
            let (mut w, _) = Writer::open(&path, 1).unwrap();
            entries(&mut w, vec![make("prompt:m1/human", EntryKind::Prompt, 1)]);
        }
        assert!(Writer::open(&path, 2).is_ok(), "{case}: the entry as written loads");
        rusqlite::Connection::open(&path).unwrap().execute(sql, []).unwrap();
        assert!(Writer::open(&path, 2).is_err(), "{case}: loaded");
    }
}

#[test]
fn a_start_ends_at_its_own_last_frame_even_when_another_start_has_only_frames() {
    let dir = output_dir();
    let path = dir.path().join("output.sqlite");
    let (mut w,_) = Writer::open(&path,1).unwrap();
    let frame = |generation,seq| Row { generation, ..row(seq,"frame",json!({})) };
    w.commit(&Tx { entries:vec![], rows:vec![
        row(1,"launch",json!({})),row(2,"message",json!({})),frame(1,3),
        frame(2,4),frame(2,5),frame(3,6),
    ] }).unwrap();
    let reader = Reader::open(&path).unwrap();
    let read = |g,after| reader.read(&Read { generation:Some(g), ..Read::page(Page::After(after),1) }).unwrap();
    let first = read(1,0);
    assert_eq!((first.through,first.head),(1,3));
    assert_eq!(first.items[0].seq(),1);
    let last = read(1,1);
    assert_eq!((last.through,last.head),(3,3));
    assert_eq!(last.items[0].seq(),2);
    for (g,n) in [(2,5),(3,6),(4,0)] {
        let frames = read(g,0);
        assert!(frames.items.is_empty());
        assert_eq!((frames.through,frames.head),(n,n));
    }
    assert_eq!(reader.page(Page::After(2),1).unwrap().through,6);
}
