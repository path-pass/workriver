//! Where a commit's changed rows are (code.md 4.5, "Notices that say where"): the registered
//! columns' values of each changed row, old and new, a local write's and an apply's alike;
//! completed by the owner's lookup after the change; "anywhere" for a whole content, a local
//! table, a table that registers none, past the bound, or a lookup that finds nothing.

mod common;

use std::sync::{Arc, Mutex};

use common::*;
use tempfile::TempDir;
use workriver_store::rusqlite::{self, Connection, OptionalExtension, params};
use workriver_store::{Applied, Changed, Commit, Error, Inserts, MOST_ROWS, Places, Replace, Rows, Schema, Shown, Sqlite, Streams, Table, Version};
use workriver_unit::{Backend, Fault, Side};

/// A topic is in a project.
const TOPIC: Table = Table { name: "topic", columns: &["id", "owner", "project_id"], key: &["id"], streams: Streams::Project, places: Places::Columns(&["project_id"]) };
/// A post names its topic only: its owner's lookup reads the topic's project.
const POST: Table = Table { name: "post", columns: &["id", "owner", "topic_id", "text"], key: &["id"], streams: Streams::Either, places: Places::Lookup(&["topic_id"], topic_place) };
/// A card is in a project and a topic; its title is shown outside the topic, in the project,
/// and so is a card that arrives.
const CARD: Table = Table {
    name: "card",
    columns: &["id", "owner", "project_id", "topic_id", "title", "text"],
    key: &["id"],
    streams: Streams::Either,
    places: Places::Shown(&Places::Columns(&["project_id", "topic_id"]), Shown { columns: &["title"], inserts: Inserts::Arrived, keep: 1 }),
};
/// A log line registers no place.
const LOG: Table = Table { name: "log", columns: &["id", "owner", "text"], key: &["id"], streams: Streams::Either, places: Places::Anywhere };

fn create(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE topic(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, project_id TEXT NOT NULL);
         CREATE TABLE post(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, topic_id TEXT NOT NULL, text TEXT);
         CREATE TABLE log(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, text TEXT);
         CREATE TABLE card(id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, project_id TEXT NOT NULL, topic_id TEXT NOT NULL, title TEXT, text TEXT);
         CREATE TABLE seen(x TEXT);",
    )
}

/// The project and the topic a post's topic is in.
fn topic_place(c: &Connection, values: &[Option<String>]) -> rusqlite::Result<Option<Vec<Option<String>>>> {
    let project: Option<String> = c.query_row("SELECT project_id FROM topic WHERE id = ?1", [&values[0]], |r| r.get(0)).optional()?;
    Ok(project.map(|p| vec![Some(p), values[0].clone()]))
}

fn schema() -> Schema {
    Schema::new(vec![Version { tables: vec![TOPIC, POST, LOG, CARD], step: create }]).unwrap()
}

fn machine(id: &str) -> Machine {
    Machine::with(id, &schema())
}

fn write(m: &Machine, stream: &workriver_store::Stream, sql: &str) -> Commit {
    let ((), commit) = m.store.write(stream, |tx| tx.conn().execute_batch(sql).map_err(Error::from)).unwrap();
    commit.expect("a packet")
}

fn at(lists: &[&[&str]]) -> Rows {
    Rows::At(lists.iter().map(|l| l.iter().map(|v| Some(v.to_string())).collect()).collect())
}

/// What a commit reports, table by table.
fn report(c: &Commit) -> Vec<(String, Rows)> {
    c.changed().map(|c| (c.table.to_string(), c.rows.clone())).collect()
}

/// Every packet of `stream` from `from`, applied to `to`: what each apply reported.
fn carry(from: &Machine, to: &Machine, stream: &workriver_store::Stream) -> Vec<Commit> {
    let after = to.progress(stream).map_or(0, |p| p.mark.seq);
    let packets = from.store.read_handle().packets_after(stream, after).unwrap().unwrap();
    packets
        .iter()
        .map(|p| match to.store.apply(p).unwrap() {
            Applied::Applied(c) => c,
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn a_moved_row_names_where_it_left_and_where_it_came() {
    let a = machine(A);
    write(&a, &P, "INSERT INTO topic VALUES ('t1', 'hub', 'p1'), ('t2', 'hub', 'p2')");
    write(&a, &m(A), &format!("INSERT INTO post VALUES ('x', '{}', 't1', 'one')", m(A).owner()));
    // Columns: the topic moves to another project.
    let moved = write(&a, &P, "UPDATE topic SET project_id = 'p3' WHERE id = 't1'");
    assert_eq!(report(&moved), vec![("topic".to_string(), at(&[&["p1"], &["p3"]]))]);
    // A lookup: the post moves to another topic, its old and new place each completed.
    let moved = write(&a, &m(A), "UPDATE post SET topic_id = 't2' WHERE id = 'x'");
    assert_eq!(report(&moved), vec![("post".to_string(), at(&[&["p3", "t1"], &["p2", "t2"]]))]);
    // An update that leaves the place out names the one place the row stays in.
    let stayed = write(&a, &m(A), "UPDATE post SET text = 'two' WHERE id = 'x'");
    assert_eq!(report(&stayed), vec![("post".to_string(), at(&[&["p2", "t2"]]))]);
}

#[test]
fn an_applied_packet_names_the_same_places_as_the_write_did() {
    let (a, b) = (machine(A), machine(B));
    let mut written = vec![write(&a, &P, "INSERT INTO topic VALUES ('t1', 'hub', 'p1'), ('t2', 'hub', 'p2')")];
    written.push(write(&a, &P, "UPDATE topic SET project_id = 'p3' WHERE id = 't1'"));
    let own = m(A).owner().to_string();
    let mine = [
        write(&a, &m(A), &format!("INSERT INTO post VALUES ('x', '{own}', 't1', 'one'); INSERT INTO post VALUES ('y', '{own}', 't2', 'one'); INSERT INTO log VALUES ('l', '{own}', 'l')")),
        write(&a, &m(A), "UPDATE post SET topic_id = 't2' WHERE id = 'x'"),
        write(&a, &m(A), "UPDATE post SET text = 'two' WHERE id = 'y'"),
    ];
    let applied: Vec<_> = carry(&a, &b, &P).iter().chain(carry(&a, &b, &m(A)).iter()).map(report).collect();
    let expected: Vec<_> = written.iter().chain(mine.iter()).map(report).collect();
    assert_eq!(applied, expected);
    assert_eq!(expected[2], vec![("post".to_string(), at(&[&["p3", "t1"], &["p2", "t2"]])), ("log".to_string(), Rows::Anywhere)]);
}

#[test]
fn a_whole_content_is_anywhere() {
    let (a, b) = (machine(A), machine(B));
    write(&a, &P, "INSERT INTO topic VALUES ('t1', 'hub', 'p1')");
    carry(&a, &b, &P);
    write(&a, &m(A), &format!("INSERT INTO post VALUES ('x', '{}', 't1', 'one')", m(A).owner()));
    let whole = a.store.read_handle().build_whole(&m(A)).unwrap();
    let commit = b.store.apply_whole(&whole, Replace::Ordinary).unwrap();
    assert_eq!(report(&commit), vec![("post".to_string(), Rows::Anywhere)]);
}

#[test]
fn a_lookup_that_finds_nothing_is_anywhere() {
    let a = machine(A);
    let commit = write(&a, &m(A), &format!("INSERT INTO post VALUES ('x', '{}', 'no topic', 'one')", m(A).owner()));
    assert_eq!(report(&commit), vec![("post".to_string(), Rows::Anywhere)]);
}

#[test]
fn past_most_rows_a_table_is_anywhere() {
    let a = machine(A);
    let rows = |n: usize| (0..n).map(|i| format!("('t{i}', 'hub', 'p{i}')")).collect::<Vec<_>>().join(", ");
    let commit = write(&a, &P, &format!("INSERT INTO topic VALUES {}", rows(MOST_ROWS)));
    assert!(matches!(&commit.rows[0], Rows::At(s) if s.len() == MOST_ROWS));
    let b = machine(B);
    let commit = write(&b, &P, &format!("INSERT INTO topic VALUES {}", rows(MOST_ROWS + 1)));
    assert_eq!(commit.rows, vec![Rows::Anywhere]);
}

#[test]
fn a_place_column_is_one_of_the_tables_columns() {
    let bad = |places| Schema::new(vec![Version { tables: vec![Table { places, ..TOPIC }], step: create }]);
    assert!(matches!(bad(Places::Columns(&["nowhere"])), Err(Error::Registry(_))));
    assert!(matches!(bad(Places::Columns(&["owner"])), Err(Error::Registry(_))));
    assert!(matches!(bad(Places::Columns(&["project_id", "project_id"])), Err(Error::Registry(_))));
    assert!(matches!(bad(Places::Columns(&[])), Err(Error::Registry(_))));
    assert!(bad(Places::Columns(&["project_id"])).is_ok());
    let shown = |places: &'static Places, columns: &'static [&'static str], keep| bad(Places::Shown(places, Shown { columns, inserts: Inserts::None, keep }));
    assert!(matches!(shown(&Places::Columns(&["project_id"]), &["nowhere"], 0), Err(Error::Registry(_))));
    assert!(matches!(shown(&Places::Columns(&["project_id"]), &["id"], 1), Err(Error::Registry(_))), "keeps every value");
    assert!(matches!(shown(&Places::Anywhere, &["id"], 0), Err(Error::Registry(_))));
    assert!(shown(&Places::Columns(&["project_id"]), &["id"], 0).is_ok());
}

/// A change its owner declares shown outside its row's own place names the wider place (here
/// the project of a card's project and topic), on a write and on an apply; an insert only when
/// it arrives; any other change its own place.
#[test]
fn a_change_shown_outside_its_place_names_the_wider_place() {
    let (a, b) = (machine(A), machine(B));
    let own = m(A).owner().to_string();
    let card = |c: &Commit| report(c).into_iter().find(|(t, _)| t == "card").map(|(_, rows)| rows).unwrap();
    let made = write(&a, &m(A), &format!("INSERT INTO card VALUES ('c', '{own}', 'p', 't', 'a title', 'x')"));
    let text = write(&a, &m(A), "UPDATE card SET text = 'y' WHERE id = 'c'");
    let title = write(&a, &m(A), "UPDATE card SET title = 'another', text = 'z' WHERE id = 'c'");
    let both = write(&a, &m(A), &format!("UPDATE card SET text = 'w' WHERE id = 'c'; INSERT INTO card VALUES ('d', '{own}', 'q', 'u', NULL, NULL)"));
    let written: Vec<_> = [&made, &text, &title, &both].into_iter().map(card).collect();
    assert_eq!(written, vec![at(&[&["p", "t"]]), at(&[&["p", "t"]]), at(&[&["p"]]), at(&[&["p", "t"], &["q", "u"]])]);
    let applied: Vec<_> = carry(&a, &b, &m(A)).iter().map(card).collect();
    // What arrives: a card, or a card beside another change, is shown in its project.
    assert_eq!(applied, vec![at(&[&["p"]]), at(&[&["p", "t"]]), at(&[&["p"]]), at(&[&["p"], &["q"]])]);
}

/// Through the backend's hook: a local table a write wrote is "anywhere", beside the synced
/// tables' places.
#[test]
fn a_local_table_is_anywhere() {
    let dir = TempDir::new().unwrap();
    let b = Sqlite::open(&db(dir.path()), &mid(A), &schema()).unwrap();
    let seen: Arc<Mutex<Vec<(String, Rows)>>> = Arc::default();
    let s = Arc::clone(&seen);
    b.on_commit(move |tables: &[Changed<'_>]| s.lock().unwrap().extend(tables.iter().map(|c| (c.table.to_string(), c.rows.clone()))));
    b.write(&Side::Project, |u| {
        u.conn().execute_batch("INSERT INTO topic VALUES ('t1', 'hub', 'p1'); INSERT INTO seen VALUES ('x')").map_err(|e| Fault::new(workriver_unit::FaultKind::Broken, e.to_string()))
    })
    .unwrap();
    assert_eq!(*seen.lock().unwrap(), vec![("topic".to_string(), at(&[&["p1"]])), ("seen".to_string(), Rows::Anywhere)]);
    seen.lock().unwrap().clear();
    b.write(&Side::Project, |u| u.conn().execute("INSERT INTO seen VALUES (?1)", params!["y"]).map(|_| ()).map_err(|e| Fault::new(workriver_unit::FaultKind::Broken, e.to_string()))).unwrap();
    assert_eq!(*seen.lock().unwrap(), vec![("seen".to_string(), Rows::Anywhere)]);
}

/// A read made only for the report never fails a write or an apply: a place column whose
/// text is no UTF-8 makes its table "anywhere", on both. The owner is still read and checked.
#[test]
fn an_unreadable_place_never_fails_a_write_or_an_apply() {
    let (a, b) = (machine(A), machine(B));
    let own = m(A).owner().to_string();
    let try_write = |sql: &str| a.store.write(&m(A), |tx| tx.conn().execute_batch(sql).map_err(Error::from)).map(|((), c)| c.expect("a packet"));
    let made = try_write(&format!("INSERT INTO post VALUES ('x', '{own}', CAST(x'ff' AS TEXT), 'one')"));
    assert!(made.is_ok(), "{made:?}");
    // The update leaves the place out: its value is read from the row, and cannot be decoded.
    let changed = try_write("UPDATE post SET text = 'two' WHERE id = 'x'");
    assert!(changed.is_ok(), "the write failed: {changed:?}");
    let written = [made.unwrap(), changed.unwrap()];
    assert!(written.iter().all(|c| report(c) == vec![("post".to_string(), Rows::Anywhere)]));
    for (p, w) in a.store.read_handle().packets_after(&m(A), 0).unwrap().unwrap().iter().zip(&written) {
        let r = b.store.apply(p);
        assert!(matches!(&r, Ok(Applied::Applied(c)) if report(c) == report(w)), "the apply failed: {r:?}");
    }
}

/// A lookup reads the rows as the commit left them: when a row it reads moved in the same
/// commit, the place the changed row was in before is not known, and its table is "anywhere";
/// whichever statement came first, on a write and on an apply.
#[test]
fn a_lookup_whose_row_moved_in_the_same_commit_is_anywhere() {
    for child_first in [true, false] {
        let (a, b) = (machine(A), machine(B));
        write(&a, &P, "INSERT INTO topic VALUES ('t', 'hub', 'old'); INSERT INTO post VALUES ('x', 'hub', 't', 'one')");
        carry(&a, &b, &P);
        let (parent, child) = ("UPDATE topic SET project_id = 'new' WHERE id = 't'", "UPDATE post SET text = 'two' WHERE id = 'x'");
        let sql = if child_first { format!("{child}; {parent}") } else { format!("{parent}; {child}") };
        let local = write(&a, &P, &sql);
        let applied = carry(&a, &b, &P).remove(0);
        for c in [&local, &applied] {
            let mut got = report(c);
            got.sort_by(|x, y| x.0.cmp(&y.0));
            assert_eq!(got, vec![("post".to_string(), Rows::Anywhere), ("topic".to_string(), at(&[&["old"], &["new"]]))], "child first: {child_first}");
        }
    }
}
