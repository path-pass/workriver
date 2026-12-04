//! Reading: pages by `pos` with the unplaced tail first, threads, long texts, damaged rows,
//! the page machine, the user's read position and unread counts, the subscription (chat.md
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
    n.read(|v| n.chat.read(v, scope, place.clone(), before.clone(), limit, hub())).unwrap()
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
    assert_eq!(last.messages.iter().map(|m| m.pos.unwrap()).collect::<Vec<_>>(), [5, 6, 7]);
    let earlier = read(&n, &worker(), intent_main(), last.older.clone(), 3);
    assert_eq!(texts(&earlier), ["m2", "m3", "m4"]);
    let first = read(&n, &worker(), intent_main(), earlier.older.clone(), 3);
    assert_eq!(texts(&first), ["m1"]);
    assert_eq!(first.older, None);
}

#[test]
fn the_unplaced_tail_is_paged_first_and_never_returned_whole() {
    // Code review P2-6, robustness P2-4: a read returned the whole unplaced backlog.
    let h = node(H);
    for i in 1..=6 {
        h.post(&Side::Project, &user(), intent_main(), &format!("offline {i}"), to_lead(), AuthorTurn(None)).unwrap();
    }
    let x = node(X);
    say(&x, intent_main(), "placed 1");
    say(&x, intent_main(), "placed 2");
    h.carry(&x, &workriver_store::Stream::PROJECT);
    let mut pages = Vec::new();
    let mut before = None;
    loop {
        let p = read(&x, &user(), intent_main(), before, 3);
        assert!(p.messages.len() <= 3);
        pages.push(texts(&p).iter().map(|t| t.to_string()).collect::<Vec<_>>());
        if p.older.is_none() {
            break;
        }
        before = p.older;
    }
    assert_eq!(pages, vec![vec!["offline 4", "offline 5", "offline 6"], vec!["offline 1", "offline 2", "offline 3"], vec!["placed 1", "placed 2"]]);
    let first = read(&x, &user(), intent_main(), None, 3);
    assert!(first.messages.iter().all(|m| m.pos.is_none()), "a page says which are unplaced");
    // A page that crosses from the tail to the placed messages.
    let p = read(&x, &user(), intent_main(), None, 7);
    assert_eq!(texts(&p), ["placed 2", "offline 1", "offline 2", "offline 3", "offline 4", "offline 5", "offline 6"]);
    assert_eq!(texts(&read(&x, &user(), intent_main(), p.older, 7)), ["placed 1"]);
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
    assert_eq!(n.page(&worker(), in_thread(&root)).messages.iter().map(|m| m.pos.unwrap()).collect::<Vec<_>>(), [1, 2, 4]);
    assert_eq!(refused(n.read(|v| n.chat.read(v, &user(), in_thread(&r1), None, 10, hub()))), Refusal::RootIsReply);
}

#[test]
fn a_blind_worker_reads_its_tasks_thread_only() {
    let n = node(X);
    let root = n.make_task(&on(X), "review", false).unwrap();
    say(&n, in_thread(&root), "in the thread");
    let outside = say(&n, intent_main(), "outside");
    assert_eq!(n.texts(&blind(&root), in_thread(&root)), ["task review", "in the thread"]);
    assert_eq!(refused(n.read(|v| n.chat.read(v, &blind(&root), intent_main(), None, 50, hub()))), Refusal::OutOfScope);
    assert_eq!(refused(n.read(|v| n.chat.full(v, &blind(&root), outside.clone()))), Refusal::OutOfScope);
    assert_eq!(n.read(|v| n.chat.full(v, &blind(&root), root.clone())).unwrap().text, "task review");
    assert_eq!(refused(n.read(|v| n.chat.read(v, &worker(), project_main(), None, 50, hub()))), Refusal::OutOfScope);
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
    assert_eq!((whole.long, whole.text == long, whole.pos), (false, true, Some(1)));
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

#[test]
fn a_read_or_mark_read_under_another_page_machine_is_refused() {
    let n = node(X);
    say(&n, intent_main(), "m");
    for other in [Hub { n: 2, machine: mid(H) }, Hub { n: 1, machine: mid(X) }] {
        assert_eq!(refused(n.read(|v| n.chat.read(v, &user(), intent_main(), None, 50, other.clone()))), Refusal::OtherPageMachine);
        assert_eq!(refused(n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), intent_main(), 1, other.clone()))), Refusal::OtherPageMachine);
    }
    assert_eq!(n.page(&user(), intent_main()).hub, hub());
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
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), intent_main(), 4, hub())).unwrap();
    assert_eq!(unread(&n), sorted(vec![(in_thread(&root), 2), (project_main(), 1)]));
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), in_thread(&root), 3, hub())).unwrap();
    assert_eq!(unread(&n), sorted(vec![(in_thread(&root), 1), (project_main(), 1)]));
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), in_thread(&root), 1, hub())).unwrap();
    assert_eq!(unread(&n), sorted(vec![(in_thread(&root), 1), (project_main(), 1)]), "a position never moves back");
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), project_main(), 1, hub())).unwrap();
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), in_thread(&root), 4, hub())).unwrap();
    assert_eq!(unread(&n), vec![]);
}

#[test]
fn only_the_user_has_a_read_position_and_it_is_the_page_machines_sides() {
    let n = node(X);
    assert_eq!(refused(n.write(&Side::Project, |u| n.chat.mark_read(u, &lead(), intent_main(), 1, hub()))), Refusal::NotTheUser);
    assert_eq!(refused(n.read(|v| n.chat.unread(v, &lead()))), Refusal::NotTheUser);
    assert!(matches!(n.write(&on(X), |u| n.chat.mark_read(u, &user(), intent_main(), 1, hub())), Err(Error::Fault(_))));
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
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), intent_main(), 1, hub())).unwrap();
    let pending = std::iter::from_fn(|| s.try_next()).collect::<Vec<_>>();
    assert_eq!(pending.len(), 1, "{pending:?}");
    assert!(pending[0].messages && pending[0].read_positions);
    // 1,200 messages and a read position, all in one channel: one place, joined.
    assert!(matches!(&pending[0].places, workriver_unit::Where::At(p) if p.len() == 1), "{pending:?}");
    drop(s);
    say(&n, intent_main(), "after the page left");
}


/// Messages placed between two page reads back are shown once: placed past the reading's
/// `top`, they have left its tail (the tail is what is not placed now), and the reading's
/// forward position gives them at their places.
#[test]
fn a_message_placed_between_two_page_reads_is_not_shown_twice() {
    let n = node(X);
    for i in 1..=4 {
        n.post(&Side::Project, &user(), intent_main(), &format!("msg {i}"), to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    }
    let first = n.read(|v| n.chat.read(v, &user(), intent_main(), None, 2, hub())).unwrap();
    let texts = |p: &Page| p.messages.iter().map(|m| m.text.clone()).collect::<Vec<_>>();
    assert_eq!(texts(&first), ["msg 3", "msg 4"]);
    assert_eq!(n.order_arrived(&on(X), 4), 4);
    n.post(&on(X), &lead(), intent_main(), "newer, by the team", Routing::default(), AuthorTurn(None)).unwrap();
    let second = n.read(|v| n.chat.read(v, &user(), intent_main(), first.older.clone(), 2, hub())).unwrap();
    assert_eq!(texts(&second), Vec::<String>::new(), "placed since: not in the reading's tail, nor below its top");
    assert_eq!(second.older, None);
    let ahead = n.read(|v| n.chat.read_after(v, &user(), intent_main(), first.upto.clone(), 10, hub())).unwrap();
    assert_eq!(texts(&ahead), ["msg 1", "msg 2", "msg 3", "msg 4", "newer, by the team"], "forward, each at its place");
    assert!(ahead.messages[..4].iter().all(|m| m.pos.is_some()));
    // Placed only in part: the rest of the tail, then the placed history back; what was placed
    // since, forward; once each.
    let n = node(X);
    n.post(&on(X), &lead(), intent_main(), "old", Routing::default(), AuthorTurn(None)).unwrap();
    for i in 1..=4 {
        n.post(&Side::Project, &user(), intent_main(), &format!("msg {i}"), to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    }
    let first = n.read(|v| n.chat.read(v, &user(), intent_main(), None, 1, hub())).unwrap();
    assert_eq!(texts(&first), ["msg 4"]);
    assert_eq!(n.order_arrived(&on(X), 2), 2);
    let mut seen = texts(&first);
    let mut before = first.older;
    while let Some(c) = before {
        let p = n.read(|v| n.chat.read(v, &user(), intent_main(), Some(c.clone()), 1, hub())).unwrap();
        seen.splice(0..0, texts(&p));
        before = p.older;
    }
    assert_eq!(seen, ["old", "msg 3", "msg 4"]);
    let ahead = n.read(|v| n.chat.read_after(v, &user(), intent_main(), first.upto.clone(), 10, hub())).unwrap();
    assert_eq!(texts(&ahead), ["msg 1", "msg 2"]);
    assert!(ahead.newer.is_none());
}


#[test]
fn the_largest_stored_position_is_read() {
    let n = node(X);
    n.post(&on(X), &lead(), intent_main(), "only", Routing::default(), AuthorTurn(None)).unwrap();
    n.raw().execute("UPDATE chat_order SET pos = ?1", [i64::MAX]).unwrap();
    assert_eq!(n.page(&user(), intent_main()).messages.len(), 1);
}

/// A cursor written as text and read back goes on where it stood, in the tail and among the
/// placed; text it did not write is no cursor.
#[test]
fn a_cursor_as_text_goes_on_where_it_stood() {
    let h = node(H);
    for i in 1..=4 {
        h.post(&Side::Project, &user(), intent_main(), &format!("offline {i}"), to_lead(), AuthorTurn(None)).unwrap();
    }
    let x = node(X);
    for i in 1..=3 {
        say(&x, intent_main(), &format!("placed {i}"));
    }
    h.carry(&x, &workriver_store::Stream::PROJECT);
    let mut pages = Vec::new();
    let mut before = None;
    loop {
        let p = read(&x, &user(), intent_main(), before, 2);
        pages.push(texts(&p).iter().map(|t| t.to_string()).collect::<Vec<_>>());
        let Some(older) = p.older else { break };
        let text = older.to_text();
        assert!(text.bytes().all(|b| b.is_ascii_hexdigit()), "{text}");
        let back = Cursor::from_text(&text).expect("its own text");
        assert_eq!(back, older);
        before = Some(back);
    }
    assert_eq!(pages, vec![vec!["offline 3", "offline 4"], vec!["offline 1", "offline 2"], vec!["placed 2", "placed 3"], vec!["placed 1"]]);
    for bad in ["", "zz", "7c", "707c78", &"70".repeat(600)] {
        assert_eq!(Cursor::from_text(bad), None, "{bad}");
    }
}
