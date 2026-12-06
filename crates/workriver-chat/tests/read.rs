//! Reading: pages by `pos`, threads, long texts, damaged rows, the user's read position and
//! unread counts, the subscription (chat.md
//! 3.1, 3.3, 4; perf.md 3).

mod common;

use std::time::Duration;

use common::*;
use workriver_chat::*;
use workriver_unit::{FaultKind, Side};

fn say(n: &Node, place: Place, text: &str) -> MessageId {
    n.post(&on(X), &worker(), place, text, Routing::default(), AuthorTurn(None)).unwrap()
}

fn read(n: &Node, scope: &Scope, place: Place, before: Option<Cursor>, limit: u32) -> Page {
    n.read(|v| n.chat.read(v, scope, place.clone(), before.clone(), limit)).unwrap()
}

fn texts(p: &Page) -> Vec<&str> {
    p.messages.iter().map(|m| m.text.as_str()).collect()
}

#[test]
fn a_channel_is_read_in_pages_by_pos() {
    let n = node(X);
    for i in 1..=7 {
        say(&n, intent_main(), &format!("m{i}"));
    }
    let last = read(&n, &worker(), intent_main(), None, 3);
    assert_eq!(texts(&last), ["m5", "m6", "m7"]);
    assert_eq!(last.messages.iter().map(|m| m.pos).collect::<Vec<_>>(), [5, 6, 7]);
    let earlier = read(&n, &worker(), intent_main(), last.older.clone(), 3);
    assert_eq!(texts(&earlier), ["m2", "m3", "m4"]);
    let first = read(&n, &worker(), intent_main(), earlier.older.clone(), 3);
    assert_eq!(texts(&first), ["m1"]);
    assert_eq!(first.older, None);
}

#[test]
fn a_thread_is_its_root_and_its_replies_and_a_reply_is_no_root() {
    // Code review P3-2: a reply read as a thread's root returned the reply.
    let n = node(X);
    let root = say(&n, intent_main(), "root");
    let r1 = say(&n, in_thread(&root), "r1");
    say(&n, intent_main(), "main 2");
    say(&n, in_thread(&root), "r2");
    assert_eq!(n.texts(&worker(), in_thread(&root)), ["root", "r1", "r2"]);
    assert_eq!(n.texts(&worker(), intent_main()), ["root", "main 2"]);
    assert_eq!(n.page(&worker(), in_thread(&root)).messages.iter().map(|m| m.pos).collect::<Vec<_>>(), [1, 2, 4]);
    assert_eq!(refused(n.read(|v| n.chat.read(v, &user(), in_thread(&r1), None, 10))), Refusal::RootIsReply);
}

#[test]
fn a_blind_worker_reads_its_tasks_thread_only() {
    let n = node(X);
    let root = n.make_task(&on(X), "review", false).unwrap();
    say(&n, in_thread(&root), "in the thread");
    let outside = say(&n, intent_main(), "outside");
    assert_eq!(n.texts(&blind(&root), in_thread(&root)), ["task review", "in the thread"]);
    assert_eq!(refused(n.read(|v| n.chat.read(v, &blind(&root), intent_main(), None, 50))), Refusal::OutOfScope);
    assert_eq!(refused(n.read(|v| n.chat.full(v, &blind(&root), outside.clone()))), Refusal::OutOfScope);
    assert_eq!(n.read(|v| n.chat.full(v, &blind(&root), root.clone())).unwrap().text, "task review");
    assert_eq!(refused(n.read(|v| n.chat.read(v, &worker(), project_main(), None, 50))), Refusal::OutOfScope);
}

#[test]
fn a_long_message_comes_with_its_beginning_and_full_fetches_it() {
    let n = node(X);
    let long: String = (1..=400).map(|i| format!("line {i} of a long delivery note\n")).collect();
    let id = say(&n, intent_main(), &long);
    let short = say(&n, intent_main(), &"x".repeat(4096));
    let page = n.page(&worker(), intent_main());
    assert!(page.messages[0].long);
    assert_eq!(page.messages[0].text, (1..=12).map(|i| format!("line {i} of a long delivery note")).collect::<Vec<_>>().join("\n"));
    assert!(!page.messages[1].long);
    assert_eq!(page.messages[1].text.len(), 4096);
    let whole = n.read(|v| n.chat.full(v, &worker(), id.clone())).unwrap();
    assert_eq!((whole.long, whole.text == long, whole.pos), (false, true, 1));
    assert_eq!(n.full(&short).text.len(), 4096);
}

#[test]
fn a_long_preview_is_not_cut_at_a_nul() {
    // Robustness P3-3: the preview of "a", NUL, 5,000 "b" was "a".
    let n = node(X);
    let s = format!("a\0{}", "b".repeat(5000));
    let id = say(&n, intent_main(), &s);
    assert_eq!(n.full(&id).text, s);
    let preview = &n.page(&user(), intent_main()).messages[0];
    assert!(preview.long);
    assert_eq!(preview.text.chars().count(), 1200);
    assert!(preview.text.starts_with("a\0bbb"));
    let multibyte = say(&n, intent_main(), &"日".repeat(3000));
    let preview = n.page(&user(), intent_main()).messages.into_iter().find(|m| m.id == multibyte).unwrap();
    assert_eq!(preview.text, "日".repeat(1200));
}

#[test]
fn a_damaged_kind_is_broken_storage_not_text() {
    // Robustness P3-2: an unknown kind came back as ordinary text.
    let n = node(X);
    let id = say(&n, intent_main(), "hello");
    n.raw().execute("UPDATE message SET kind = 'unrecognized' WHERE id = ?1", [id.as_str()]).unwrap();
    assert_eq!(fault_kind(n.read(|v| n.chat.full(v, &user(), id.clone()))), FaultKind::Broken);
}

fn unread(n: &Node) -> Vec<(Place, u32)> {
    let mut u: Vec<(Place, u32)> = n.read(|v| n.chat.unread(v, &user())).unwrap().into_iter().map(|u| (u.place, u.count)).collect();
    u.sort_by_key(|(p, _)| format!("{p:?}"));
    u
}

fn sorted(mut v: Vec<(Place, u32)>) -> Vec<(Place, u32)> {
    v.sort_by_key(|(p, _)| format!("{p:?}"));
    v
}

#[test]
fn unread_counts_the_users_messages_after_the_read_position_per_place() {
    let n = node(X);
    assert_eq!(unread(&n), vec![], "zero everywhere");
    let root = n.post(&on(X), &lead(), intent_main(), "q1", to_user(), AuthorTurn(None)).unwrap();
    n.post(&on(X), &lead(), intent_main(), "not for the user", Routing::default(), AuthorTurn(None)).unwrap();
    n.post(&on(X), &worker(), in_thread(&root), "q2 in the thread", to_user(), AuthorTurn(None)).unwrap();
    n.post(&on(X), &worker(), in_thread(&root), "q3 in the thread", to_user(), AuthorTurn(None)).unwrap();
    n.post(&Side::Project, &manager(), project_main(), "m1", to_user(), AuthorTurn(None)).unwrap();
    assert_eq!(unread(&n), sorted(vec![(intent_main(), 1), (in_thread(&root), 2), (project_main(), 1)]));
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), intent_main(), 4)).unwrap();
    assert_eq!(unread(&n), sorted(vec![(in_thread(&root), 2), (project_main(), 1)]));
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), in_thread(&root), 3)).unwrap();
    assert_eq!(unread(&n), sorted(vec![(in_thread(&root), 1), (project_main(), 1)]));
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), in_thread(&root), 1)).unwrap();
    assert_eq!(unread(&n), sorted(vec![(in_thread(&root), 1), (project_main(), 1)]), "a position never moves back");
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), project_main(), 1)).unwrap();
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), in_thread(&root), 4)).unwrap();
    assert_eq!(unread(&n), vec![]);
}

#[test]
fn only_the_user_has_a_read_position_and_it_is_the_page_machines_sides() {
    let n = node(X);
    assert_eq!(refused(n.write(&Side::Project, |u| n.chat.mark_read(u, &lead(), intent_main(), 1))), Refusal::NotTheUser);
    assert_eq!(refused(n.read(|v| n.chat.unread(v, &lead()))), Refusal::NotTheUser);
    assert!(matches!(n.write(&on(X), |u| n.chat.mark_read(u, &user(), intent_main(), 1)), Err(Error::Fault(_))));
}

#[test]
fn the_users_page_hears_of_changes_and_a_paused_one_holds_one_notice() {
    // Robustness P3-1: a page not read for 1,200 commits held 1,200 notices.
    let n = node(X);
    assert_eq!(refused(n.chat.subscribe(&lead()).map(|_| ())), Refusal::NotTheUser);
    let s = n.chat.subscribe(&user()).unwrap();
    assert_eq!(s.try_next(), None);
    say(&n, intent_main(), "hello");
    assert!(s.next_within(Duration::from_secs(5)).unwrap().messages);
    assert!(n.make_task(&on(X), "t", true).is_err());
    assert_eq!(s.try_next(), None, "a failed unit tells nothing");
    for i in 0..1200 {
        say(&n, intent_main(), &format!("changed {i}"));
    }
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), intent_main(), 1)).unwrap();
    let pending = std::iter::from_fn(|| s.try_next()).collect::<Vec<_>>();
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert!(pending[0].messages && pending[0].read_positions);
    // 1,200 messages and a read position, all in one channel: one place, joined.
    assert!(matches!(&pending[0].places, workriver_unit::Where::At(p) if p.len() == 1), "{pending:?}");
    drop(s);
    say(&n, intent_main(), "after the page left");
}


/// Messages written between two page reads back are shown once: going back gives what was
/// before the first page, and going on from its `upto` gives them, at their `pos`.
#[test]
fn a_message_written_between_two_page_reads_is_not_shown_twice() {
    let n = node(X);
    for i in 1..=4 {
        n.post(&Side::Project, &user(), intent_main(), &format!("msg {i}"), to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    }
    let first = n.read(|v| n.chat.read(v, &user(), intent_main(), None, 2)).unwrap();
    let texts = |p: &Page| p.messages.iter().map(|m| m.text.clone()).collect::<Vec<_>>();
    assert_eq!(texts(&first), ["msg 3", "msg 4"]);
    n.post(&on(X), &lead(), intent_main(), "newer, by the team", Routing::default(), AuthorTurn(None)).unwrap();
    let second = n.read(|v| n.chat.read(v, &user(), intent_main(), first.older.clone(), 2)).unwrap();
    assert_eq!(texts(&second), ["msg 1", "msg 2"]);
    assert_eq!(second.older, None);
    let ahead = n.read(|v| n.chat.read_after(v, &user(), intent_main(), first.upto.clone(), 10)).unwrap();
    assert_eq!(texts(&ahead), ["newer, by the team"]);
    assert_eq!(ahead.messages[0].pos, 5);
    assert!(ahead.newer.is_none());
}

#[test]
fn the_largest_stored_position_is_read() {
    let n = node(X);
    n.post(&on(X), &lead(), intent_main(), "only", Routing::default(), AuthorTurn(None)).unwrap();
    n.raw().execute("UPDATE message SET pos = ?1", [i64::MAX]).unwrap();
    assert_eq!(n.page(&user(), intent_main()).messages.len(), 1);
}

/// A cursor written as text and read back goes on where it stood; text it did not write is
/// no cursor.
#[test]
fn a_cursor_as_text_goes_on_where_it_stood() {
    let x = node(X);
    for i in 1..=7 {
        say(&x, intent_main(), &format!("m{i}"));
    }
    let mut pages = Vec::new();
    let mut before = None;
    loop {
        let p = read(&x, &user(), intent_main(), before, 2);
        pages.push(texts(&p).iter().map(|t| t.to_string()).collect::<Vec<_>>());
        let Some(older) = p.older else { break };
        let back = Cursor::from_text(&older.to_text()).expect("its own text");
        assert_eq!(back, older);
        before = Some(back);
    }
    assert_eq!(pages, vec![vec!["m6", "m7"], vec!["m4", "m5"], vec!["m2", "m3"], vec!["m1"]]);
    for bad in ["", "zz", "b", "b0", "f-1", "b+3", "x5", "b5 ", &"9".repeat(600)] {
        assert_eq!(Cursor::from_text(bad), None, "{bad}");
    }
}
