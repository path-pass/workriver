//! The reads of page.md 21.2 item 1 (chat.md 4): a page around a message, forward from a
//! cursor, the user's unread messages as rows, and a root's reply count; each page with
//! `older`, `newer` and `upto`.

mod common;

use common::*;
use workriver_chat::*;
use workriver_unit::Side;

fn say(n: &Node, place: Place, text: &str) -> MessageId {
    n.post(&on(X), &worker(), place, text, Routing::default(), AuthorTurn(None)).unwrap()
}

/// An input of the user's to the worker, written in P on X: unplaced until X places it.
fn input(n: &Node, place: Place, text: &str) -> MessageId {
    n.post(&Side::Project, &user(), place, text, to(WORKER, on(X)), AuthorTurn(None)).unwrap()
}

fn around(n: &Node, scope: &Scope, place: Place, at: &MessageId, limit: u32) -> Result<Page> {
    n.read(|v| n.chat.read_around(v, scope, place.clone(), at.clone(), limit, hub()))
}

fn after(n: &Node, scope: &Scope, place: Place, from: &Cursor, limit: u32) -> Page {
    n.read(|v| n.chat.read_after(v, scope, place.clone(), from.clone(), limit, hub())).unwrap()
}

fn back(n: &Node, place: Place, before: Option<Cursor>, limit: u32) -> Page {
    n.read(|v| n.chat.read(v, &user(), place.clone(), before.clone(), limit, hub())).unwrap()
}

fn texts(p: &Page) -> Vec<String> {
    p.messages.iter().map(|m| m.text.clone()).collect()
}

/// Every message older than `p`'s, oldest first.
fn all_older(n: &Node, place: Place, p: &Page) -> Vec<String> {
    let mut seen = Vec::new();
    let mut before = p.older.clone();
    while let Some(c) = before {
        let q = back(n, place.clone(), Some(c), 3);
        seen.splice(0..0, texts(&q));
        before = q.older;
    }
    seen
}

/// Every message newer than `p`'s, by its `newer`, oldest first.
fn all_newer(n: &Node, place: Place, p: &Page) -> Vec<String> {
    let mut seen = Vec::new();
    let mut from = p.newer.clone();
    while let Some(c) = from {
        let q = after(n, &user(), place.clone(), &c, 3);
        seen.extend(texts(&q));
        from = q.newer;
    }
    seen
}

#[test]
fn around_a_message_gives_both_cursors() {
    // Placed: the page goes back by `pos` from it and on past it.
    let n = node(X);
    let ids: Vec<MessageId> = (1..=10).map(|i| say(&n, intent_main(), &format!("m{i}"))).collect();
    let p = around(&n, &user(), intent_main(), &ids[4], 4).unwrap();
    assert_eq!(texts(&p), ["m4", "m5", "m6", "m7"]);
    assert!(p.older.is_some() && p.newer.is_some());
    assert_eq!(all_older(&n, intent_main(), &p), ["m1", "m2", "m3"]);
    assert_eq!(all_newer(&n, intent_main(), &p), ["m8", "m9", "m10"]);
    // In the unplaced tail: back through the tail, then the placed; on through the tail.
    let n = node(X);
    for i in 1..=3 {
        say(&n, intent_main(), &format!("placed {i}"));
    }
    let tail: Vec<MessageId> = (1..=5).map(|i| input(&n, intent_main(), &format!("unplaced {i}"))).collect();
    let p = around(&n, &user(), intent_main(), &tail[1], 4).unwrap();
    assert_eq!(texts(&p), ["unplaced 1", "unplaced 2", "unplaced 3", "unplaced 4"]);
    assert!(p.messages.iter().all(|m| m.pos.is_none()));
    assert_eq!(all_older(&n, intent_main(), &p), ["placed 1", "placed 2", "placed 3"]);
    assert_eq!(all_newer(&n, intent_main(), &p), ["unplaced 5"]);
    // At the end there is no `newer`, and `upto` is where it was read up to.
    let p = around(&n, &user(), intent_main(), &tail[4], 4).unwrap();
    assert_eq!(texts(&p), ["unplaced 2", "unplaced 3", "unplaced 4", "unplaced 5"]);
    assert_eq!(p.newer, None);
    assert!(texts(&after(&n, &user(), intent_main(), &p.upto, 3)).is_empty());
}

#[test]
fn around_the_oldest_of_51_unplaced_with_a_page_of_50_holds_it() {
    let n = node(X);
    let tail: Vec<MessageId> = (1..=51).map(|i| input(&n, intent_main(), &format!("u{i}"))).collect();
    let p = around(&n, &user(), intent_main(), &tail[0], 50).unwrap();
    assert_eq!(p.messages.len(), 50);
    assert_eq!(p.messages[0].id, tail[0], "the message is in its page");
    assert_eq!(p.older, None);
    assert_eq!(all_newer(&n, intent_main(), &p), ["u51"]);
    // And the newest of them: the page ends with it, and says it is the end.
    let p = around(&n, &user(), intent_main(), &tail[50], 50).unwrap();
    assert_eq!((p.messages.last().map(|m| m.id.clone()), p.messages.len(), p.newer.clone()), (Some(tail[50].clone()), 50, None));
    assert_eq!(all_older(&n, intent_main(), &p), ["u1"]);
}

#[test]
fn around_one_elsewhere_is_not_here() {
    let n = node(X);
    let root = say(&n, intent_main(), "root");
    let reply = say(&n, in_thread(&root), "reply");
    let other = n.post(&on(X), &other_lead(), main_of(OTHER_INTENT), "elsewhere", Routing::default(), AuthorTurn(None)).unwrap();
    let in_project = n.post(&Side::Project, &manager(), project_main(), "in the project", Routing::default(), AuthorTurn(None)).unwrap();
    let missing = MessageId::parse("0193a000-0000-7000-8000-00000000abcd").unwrap();
    for (at, place) in [(&reply, intent_main()), (&other, intent_main()), (&in_project, intent_main()), (&missing, intent_main()), (&root, project_main())] {
        assert_eq!(refused(around(&n, &user(), place, at, 10)), Refusal::NoSuchMessage, "{at}");
    }
    // A project's channel, read around and on to its end.
    let p = around(&n, &user(), project_main(), &in_project, 10).unwrap();
    assert_eq!((texts(&p), p.newer.clone()), (vec!["in the project".to_string()], None));
    n.post(&Side::Project, &manager(), project_main(), "later", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(texts(&after(&n, &user(), project_main(), &p.upto, 10)), ["later"]);
    // A thread holds its root and its replies.
    assert_eq!(texts(&around(&n, &user(), in_thread(&root), &root, 10).unwrap()), ["root", "reply"]);
    assert_eq!(texts(&around(&n, &user(), in_thread(&root), &reply, 10).unwrap()), ["root", "reply"]);
    // A place the scope may not read is refused as `read` refuses it.
    assert_eq!(refused(around(&n, &other_lead(), intent_main(), &root, 10)), Refusal::OutOfScope);
    assert_eq!(refused(around(&n, &blind(&root), intent_main(), &root, 10)), Refusal::OutOfScope);
    assert_eq!(texts(&around(&n, &blind(&root), in_thread(&root), &reply, 10).unwrap()), ["root", "reply"]);
}

#[test]
fn forward_over_three_pages_reaches_the_end_and_says_so() {
    let n = node(X);
    let first = say(&n, intent_main(), "m1");
    for i in 2..=7 {
        say(&n, intent_main(), &format!("m{i}"));
    }
    for i in 1..=3 {
        input(&n, intent_main(), &format!("u{i}"));
    }
    let start = around(&n, &user(), intent_main(), &first, 1).unwrap();
    assert_eq!(texts(&start), ["m1"]);
    let mut pages = Vec::new();
    let mut from = start.newer.clone().expect("more remains");
    loop {
        let p = after(&n, &user(), intent_main(), &from, 3);
        pages.push(texts(&p));
        match p.newer.clone() {
            Some(c) => {
                assert_eq!(c, p.upto, "newer, when there, is where the page was read up to");
                from = c;
            }
            None => {
                // The end: nothing past its `upto`, until something comes.
                assert!(texts(&after(&n, &user(), intent_main(), &p.upto, 3)).is_empty());
                say(&n, intent_main(), "m8");
                input(&n, intent_main(), "u4");
                assert_eq!(texts(&after(&n, &user(), intent_main(), &p.upto, 3)), ["m8", "u4"]);
                break;
            }
        }
    }
    assert_eq!(pages, vec![vec!["m2", "m3", "m4"], vec!["m5", "m6", "m7"], vec!["u1", "u2", "u3"]]);
    // The page back from the newest says no `newer`; catching up goes on from its `upto`.
    // The tail stands after the placed messages, newest last.
    let newest = back(&n, intent_main(), None, 2);
    assert_eq!((texts(&newest), newest.newer.clone()), (vec!["u3".to_string(), "u4".to_string()], None));
    say(&n, intent_main(), "m9");
    assert_eq!(texts(&after(&n, &user(), intent_main(), &newest.upto, 50)), ["m9"]);
    // An older page has a `newer`: what follows it, to the end, with what was placed since
    // ahead of the tail.
    let older = back(&n, intent_main(), newest.older.clone(), 2);
    assert_eq!(texts(&older), ["u1", "u2"]);
    assert_eq!(all_newer(&n, intent_main(), &older), ["m9", "u3", "u4"]);
}

#[test]
fn a_message_placed_ahead_of_one_seen_unplaced_is_read() {
    let n = node(X);
    say(&n, intent_main(), "before");
    let u = input(&n, intent_main(), "U");
    let seen = back(&n, intent_main(), None, 50);
    assert_eq!(seen.messages.last().map(|m| (m.id.clone(), m.pos)), Some((u.clone(), None)), "U seen unplaced");
    let m = say(&n, intent_main(), "M");
    assert_eq!(n.order_arrived(&on(X), 10), 1, "U placed after M");
    // Then silence: the next forward read gives M, and U again at its place.
    let p = after(&n, &user(), intent_main(), &seen.upto, 50);
    assert_eq!(p.messages.iter().map(|x| x.id.clone()).collect::<Vec<_>>(), [m, u]);
    assert_eq!(p.messages.iter().map(|x| x.pos).collect::<Vec<_>>(), [Some(2), Some(3)]);
    assert_eq!(p.newer, None);
}

#[test]
fn each_new_read_refuses_another_page_machine() {
    let n = node(X);
    let m = say(&n, intent_main(), "m");
    let upto = back(&n, intent_main(), None, 50).upto;
    for other in [Hub { n: 2, machine: mid(H) }, Hub { n: 1, machine: mid(X) }] {
        assert_eq!(refused(n.read(|v| n.chat.read_around(v, &user(), intent_main(), m.clone(), 50, other.clone()))), Refusal::OtherPageMachine);
        assert_eq!(refused(n.read(|v| n.chat.read_after(v, &user(), intent_main(), upto.clone(), 50, other.clone()))), Refusal::OtherPageMachine);
        assert_eq!(refused(n.read(|v| n.chat.unread_messages(v, &user(), Within::All, None, 50, other.clone()))), Refusal::OtherPageMachine);
    }
}

#[test]
fn a_cursor_is_read_one_way_only() {
    let n = node(X);
    for i in 1..=3 {
        say(&n, intent_main(), &format!("m{i}"));
    }
    let p = back(&n, intent_main(), None, 1);
    let older = p.older.clone().unwrap();
    assert_eq!(refused(n.read(|v| n.chat.read_after(v, &user(), intent_main(), older.clone(), 50, hub()))), Refusal::WrongWay);
    assert_eq!(refused(n.read(|v| n.chat.read(v, &user(), intent_main(), Some(p.upto.clone()), 50, hub()))), Refusal::WrongWay);
    // A forward cursor as text reads back as itself.
    for c in [p.upto.clone(), around(&n, &user(), intent_main(), &p.messages[0].id, 1).unwrap().upto] {
        assert_eq!(Cursor::from_text(&c.to_text()), Some(c));
    }
    let n = node(X);
    input(&n, intent_main(), "u");
    let upto = back(&n, intent_main(), None, 50).upto;
    assert_eq!(Cursor::from_text(&upto.to_text()), Some(upto));
}

fn unread_page(n: &Node, scope: &Scope, within: Within, after: Option<UnreadAt>, limit: u32) -> Unreads {
    n.read(|v| n.chat.unread_messages(v, scope, within.clone(), after.clone(), limit, hub())).unwrap()
}

/// Every unread row, `limit` a page, until a page says it is the end.
fn unread_rows(n: &Node, scope: &Scope, within: Within, limit: u32) -> Vec<String> {
    let mut rows = Vec::new();
    let mut after = None;
    loop {
        let p = unread_page(n, scope, within.clone(), after, limit);
        assert!(p.messages.len() <= limit as usize);
        rows.extend(p.messages.iter().map(|m| m.text.clone()));
        match p.next {
            Some(next) => after = Some(next),
            None => return rows,
        }
    }
}

#[test]
fn unread_rows_are_by_conversation_then_pos_with_two_threads_written_in_turn() {
    let n = node(X);
    let a = say(&n, intent_main(), "root a");
    let b = say(&n, intent_main(), "root b");
    let (first, second) = if a.as_str() < b.as_str() { (a, b) } else { (b, a) };
    for i in 1..=3 {
        n.post(&on(X), &worker(), in_thread(&second), &format!("second {i}"), to_user(), AuthorTurn(None)).unwrap();
        n.post(&on(X), &worker(), in_thread(&first), &format!("first {i}"), to_user(), AuthorTurn(None)).unwrap();
    }
    n.post(&on(X), &lead(), intent_main(), "main", to_user(), AuthorTurn(None)).unwrap();
    n.post(&on(X), &lead(), intent_main(), "not for the user", Routing::default(), AuthorTurn(None)).unwrap();
    n.post(&Side::Project, &manager(), project_main(), "project", to_user(), AuthorTurn(None)).unwrap();
    // The mention index's key: the project's channel ('' intent) first, then the intent's main
    // line ('' root), then its threads by root; oldest first inside each.
    let want = ["project", "main", "first 1", "first 2", "first 3", "second 1", "second 2", "second 3"];
    for limit in [1, 2, 3, 50] {
        assert_eq!(unread_rows(&n, &user(), Within::All, limit), want, "pages of {limit}");
    }
    assert_eq!(unread_rows(&n, &user(), Within::Project(project()), 2), want);
    assert_eq!(unread_rows(&n, &user(), Within::Place(in_thread(&second)), 2), ["second 1", "second 2", "second 3"]);
    assert_eq!(unread_rows(&n, &user(), Within::Place(intent_main()), 2), ["main"]);
    // The read position is where each place's rows start.
    let pos = n.page(&user(), in_thread(&first)).messages.iter().find(|m| m.text == "first 2").unwrap().pos.unwrap();
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), in_thread(&first), pos, hub())).unwrap();
    assert_eq!(unread_rows(&n, &user(), Within::All, 2), ["project", "main", "first 3", "second 1", "second 2", "second 3"]);
    // A project with none, and an agent: nothing, and refused.
    assert!(unread_rows(&n, &user(), Within::Project(ProjectId::parse("0193a000-0000-7000-8000-0000000000d9").unwrap()), 5).is_empty());
    assert_eq!(refused(n.read(|v| n.chat.unread_messages(v, &lead(), Within::All, None, 50, hub()))), Refusal::NotTheUser);
}

#[test]
fn an_unread_row_is_read_by_r14() {
    let n = node(X);
    n.post(&on(X), &lead(), intent_main(), "in the intent", to_user(), AuthorTurn(None)).unwrap();
    n.post(&on(X), &other_lead(), main_of(OTHER_INTENT), "in the other intent", to_user(), AuthorTurn(None)).unwrap();
    n.post(&Side::Project, &manager(), project_main(), "in the project", to_user(), AuthorTurn(None)).unwrap();
    assert_eq!(unread_rows(&n, &user(), Within::All, 50).len(), 3);
    // The user's rows, read under a scope that reads one intent: the others are not among
    // them, whichever way they are asked for.
    let narrow = Scope { read: Places::Intent(intent(INTENT)), ..user() };
    assert_eq!(unread_rows(&n, &narrow, Within::All, 1), ["in the intent"]);
    assert_eq!(unread_rows(&n, &narrow, Within::Project(project()), 50), ["in the intent"]);
    assert!(unread_rows(&n, &narrow, Within::Place(main_of(OTHER_INTENT)), 50).is_empty());
    // A row whose message is not here is not shown.
    n.raw().execute("DELETE FROM message WHERE text = 'in the intent'", []).unwrap();
    assert_eq!(unread_rows(&n, &user(), Within::All, 50), ["in the project", "in the other intent"]);
}

#[test]
fn reply_counts_are_right_at_zero_and_at_800() {
    let n = node(X);
    let lonely = say(&n, intent_main(), "no replies");
    let busy = say(&n, intent_main(), "800 replies");
    n.write(&on(X), |u| {
        for i in 0..800 {
            n.chat.post(u, &worker(), in_thread(&busy), &format!("r{i}"), Routing::default(), AuthorTurn(None), None)?;
        }
        Ok(())
    })
    .unwrap();
    // One not placed yet is not counted.
    input(&n, in_thread(&busy), "unplaced reply");
    let count = |p: &Page, id: &MessageId| p.messages.iter().find(|m| &m.id == id).map(|m| m.replies);
    let main = back(&n, intent_main(), None, 50);
    assert_eq!((count(&main, &lonely), count(&main, &busy)), (Some(Some(0)), Some(Some(800))));
    let main = around(&n, &user(), intent_main(), &busy, 50).unwrap();
    assert_eq!((count(&main, &lonely), count(&main, &busy)), (Some(Some(0)), Some(Some(800))));
    let first = around(&n, &user(), intent_main(), &lonely, 1).unwrap();
    assert_eq!(count(&after(&n, &user(), intent_main(), &first.upto, 50), &busy), Some(Some(800)));
    // In the thread: the root has its count, a reply none.
    let thread = back(&n, in_thread(&busy), None, 50);
    assert!(thread.messages.iter().all(|m| m.replies.is_none()), "the newest 50 are replies");
    let top = around(&n, &user(), in_thread(&busy), &busy, 5).unwrap();
    assert_eq!(top.messages.iter().map(|m| m.replies).collect::<Vec<_>>(), [Some(800), None, None, None, None]);
    // Not by `full` or `beginnings`.
    assert_eq!(n.full(&busy).replies, None);
    assert_eq!(n.read(|v| n.chat.beginnings(v, &user(), std::slice::from_ref(&busy))).unwrap()[0].replies, None);
}
