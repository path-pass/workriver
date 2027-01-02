//! `pass`, the one pass over the messages a search reads (chat.md 10): in the order of ids, rows
//! of the scope and the place alone, each with its text only when the search wants it.

use crate::common;

use common::*;
use workriver::store::rusqlite::params;
use workriver_chat::*;

const OTHER_PROJECT: &str = "0193a000-0000-7000-8000-0000000000d2";

/// The message with id number `n`, as it stands in the store, whatever the clock said.
struct Row {
    n: u32,
    project: &'static str,
    intent: Option<&'static str>,
    author: &'static str,
    record: Option<(&'static str, &'static str)>,
    at: &'static str,
}

const ROW: Row = Row { n: 0, project: PROJECT, intent: Some(INTENT), author: "human", record: None, at: "2027-01-02T10:00:00.000Z" };

/// Writes the rows, the first at `pos` 1.
fn put(n: &Node, rows: &[Row]) {
    let c = n.raw();
    for (pos, r) in (1..).zip(rows) {
        c.execute(
            "INSERT INTO message(id, created_at, project_id, intent_id, author, kind, text, record_kind, record_id, said, pos)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, CASE WHEN ?8 = 'question' THEN 'asks' END, ?10)",
            params![id(r.n).as_str(), r.at, r.project, r.intent, r.author, if r.record.is_some() { "system" } else { "text" }, format!("text {}", r.n), r.record.map(|r| r.0), r.record.map(|r| r.1), pos],
        )
        .unwrap();
    }
}

fn id(n: u32) -> MessageId {
    MessageId::parse(&format!("0193a000-0000-7000-8000-{n:012x}")).unwrap()
}

fn sought() -> Sought {
    Sought { told: vec!["gate_answered".into()], of: Some("task".into()), ..Sought::default() }
}

/// The rows passed, until `most` came.
fn passed(n: &Node, scope: &Scope, channel: Option<Channel>, sought: &Sought, most: usize) -> Result<Vec<Passed>> {
    n.read(|v| {
        let seen = std::cell::RefCell::new(Vec::new());
        n.chat.pass(v, scope, channel.clone(), sought, &mut |row| {
            seen.borrow_mut().push(row);
            Ok(seen.borrow().len() < most)
        })?;
        Ok(seen.into_inner())
    })
}

fn ids(rows: &[Passed]) -> Vec<MessageId> {
    rows.iter().map(|r| r.id.clone()).collect()
}

/// The ids whose text came.
fn read(rows: &[Passed]) -> Vec<MessageId> {
    rows.iter().filter(|r| r.text.is_some()).map(|r| r.id.clone()).collect()
}

fn all(n: &Node, sought: &Sought) -> Vec<Passed> {
    passed(n, &manager(), None, sought, usize::MAX).unwrap()
}

#[test]
fn a_pass_gives_the_rows_of_the_scope_and_the_place_alone() {
    let n = node(X);
    put(&n, &[
        Row { n: 1, intent: None, ..ROW },
        Row { n: 2, ..ROW },
        Row { n: 3, project: OTHER_PROJECT, intent: None, ..ROW },
        Row { n: 4, intent: Some(OTHER_INTENT), ..ROW },
        Row { n: 5, ..ROW },
    ]);
    let of = |scope: &Scope, channel| passed(&n, scope, channel, &sought(), usize::MAX).map(|rows| ids(&rows));
    let (main, one, other) = (Channel::Project(project()), Channel::Intent(intent(INTENT)), Channel::Intent(intent(OTHER_INTENT)));
    assert_eq!(of(&manager(), None).unwrap(), [id(5), id(4), id(2), id(1)]);
    assert_eq!(of(&manager(), Some(main.clone())).unwrap(), [id(1)], "not its intents'");
    assert_eq!(of(&manager(), Some(one.clone())).unwrap(), [id(5), id(2)]);
    assert_eq!(of(&lead(), None).unwrap(), [id(5), id(2)], "its own channel");
    assert_eq!(of(&lead(), Some(one.clone())).unwrap(), [id(5), id(2)]);
    let elsewhere = Channel::Project(ProjectId::parse(OTHER_PROJECT).unwrap());
    for (scope, channel) in [
        (manager(), Some(elsewhere)), (manager(), Some(Channel::Intent(intent(DRAFT)))),
        (lead(), Some(other)), (lead(), Some(main)),
        (blind(&id(2)), None), (blind(&id(2)), Some(one)), (user(), None),
    ] {
        assert_eq!(refused(of(&scope, channel.clone())), Refusal::OutOfScope, "{scope:?} {channel:?}");
    }
}

/// The order is the id's, whatever `pos` says; `before` is a bound on it, and `f` ends it.
#[test]
fn a_pass_goes_back_by_id_from_before_until_it_is_stopped() {
    let n = node(X);
    put(&n, &[Row { n: 7, ..ROW }, Row { n: 3, ..ROW }, Row { n: 9, ..ROW }, Row { n: 1, ..ROW }]);
    for channel in [None, Some(Channel::Intent(intent(INTENT)))] {
        let of = |before: Option<MessageId>, most| ids(&passed(&n, &manager(), channel.clone(), &Sought { before, ..sought() }, most).unwrap());
        assert_eq!(of(None, 9), [id(9), id(7), id(3), id(1)]);
        assert_eq!(of(None, 2), [id(9), id(7)]);
        assert_eq!(of(Some(id(7)), 9), [id(3), id(1)]);
        assert_eq!(of(Some(id(8)), 1), [id(7)], "an id of no message is a bound too");
        assert!(of(Some(id(1)), 9).is_empty());
    }
}

/// Whose texts are read, and of which kinds of record.
#[test]
fn a_text_comes_only_when_it_is_sought() {
    let n = node(X);
    let task = "0193a000-0000-7000-8000-0000000000a1";
    put(&n, &[
        Row { n: 1, ..ROW },
        Row { n: 2, author: WORKER, ..ROW },
        Row { n: 3, author: WORKER, record: Some(("delivered", task)), ..ROW },
        Row { n: 4, author: LEAD, record: Some(("question", LEAD)), ..ROW },
        Row { n: 5, author: "system", record: Some(("gate_answered", task)), ..ROW },
        Row { n: 6, author: LEAD, record: Some(("gate_answered", task)), ..ROW },
        Row { n: 7, author: "system", record: Some(("task", task)), ..ROW },
    ]);
    let of = |by: Option<Author>, all_kinds| read(&all(&n, &Sought { by, all: all_kinds, ..sought() }));
    assert_eq!(of(None, false), [id(5), id(4), id(2), id(1)]);
    assert_eq!(of(None, true), (1..=7).rev().map(id).collect::<Vec<_>>());
    for kinds in [false, true] {
        assert_eq!(of(Some(Author::Human), kinds), [id(5), id(1)], "the user's, and the notices that may hold their words");
    }
    assert_eq!(of(Some(Author::Agent(agent(WORKER))), false), [id(2)]);
    assert_eq!(of(Some(Author::Agent(agent(WORKER))), true), [id(3), id(2)]);
    // What a question asks comes with its text, and the record's id with each message of its kind.
    let rows = all(&n, &sought());
    assert_eq!(rows.iter().filter(|r| r.asks.is_some()).map(|r| r.id.clone()).collect::<Vec<_>>(), [id(4)]);
    assert_eq!(rows.iter().filter_map(|r| r.of.clone()).collect::<Vec<_>>(), [task]);
    assert_eq!((rows[0].id.clone(), rows[0].intent.clone(), rows[0].text.clone()), (id(7), Some(intent(INTENT)), None));
    assert!(all(&n, &Sought { of: None, ..sought() }).iter().all(|r| r.of.is_none()));
}

/// A day or a minute, both ends in it, by the time written and not by the id, whose clock may have
/// been another. Every row is passed all the same.
#[test]
fn since_and_until_are_of_the_time_written() {
    let n = node(X);
    let task = Some(("task", "0193a000-0000-7000-8000-0000000000a1"));
    put(&n, &[
        Row { n: 1, at: "2027-01-02T10:00:59.999Z", ..ROW },
        Row { n: 2, at: "2027-01-01T00:00:00.000Z", ..ROW },
        Row { n: 3, at: "2027-01-03T00:00:00.000Z", author: "system", record: task, ..ROW },
        Row { n: 4, at: "2026-12-31T23:59:59.999Z", ..ROW },
    ]);
    let of = |since: Option<&str>, until: Option<&str>| {
        let rows = all(&n, &Sought { since: since.map(str::to_string), until: until.map(str::to_string), all: true, ..sought() });
        assert_eq!(rows.len(), 4, "they save texts, not rows");
        assert!(rows.iter().all(|r| r.of.is_some() == (r.id == id(3) && r.text.is_some())));
        read(&rows)
    };
    assert_eq!(of(None, None).len(), 4);
    assert_eq!(of(Some("2027-01-01"), None), [id(3), id(2), id(1)]);
    assert_eq!(of(None, Some("2027-01-01")), [id(4), id(2)]);
    assert_eq!(of(Some("2027-01-02T10:00"), Some("2027-01-02T10:00")), [id(1)]);
    assert!(of(Some("2027-01-02T10:01"), Some("2027-01-02")).is_empty());
}
