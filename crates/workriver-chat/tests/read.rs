//! Reading: pages by `pos`, threads, long texts, the page machine, the user's read position
//! and unread counts, the subscription (chat.md 3.1, 3.3, 4; perf.md 3).

mod common;

use std::time::Duration;

use common::*;
use workriver_chat::*;
use workriver_unit::Side;

fn say(n: &Node, place: Place, text: &str) -> MessageId {
    n.post(&on(X), &worker(), Some(place), text, Routing::default(), AuthorTurn(None)).unwrap()
}

#[test]
fn a_channel_is_read_in_pages_by_pos() {
    let n = node(X);
    for i in 1..=7 {
        say(&n, intent_main(), &format!("m{i}"));
    }
    let last = n.read(|v| n.chat.read(v, &worker(), intent_main(), None, 3, hub())).unwrap();
    assert_eq!(last.messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["m5", "m6", "m7"]);
    assert_eq!(last.messages.iter().map(|m| m.pos.unwrap()).collect::<Vec<_>>(), [5, 6, 7]);
    assert!(last.more);
    let before = last.messages[0].pos;
    let earlier = n.read(|v| n.chat.read(v, &worker(), intent_main(), before, 3, hub())).unwrap();
    assert_eq!(earlier.messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["m2", "m3", "m4"]);
    let first = n.read(|v| n.chat.read(v, &worker(), intent_main(), Some(2), 3, hub())).unwrap();
    assert_eq!(first.messages.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["m1"]);
    assert!(!first.more);
}

#[test]
fn a_thread_is_its_root_and_its_replies_and_the_main_line_has_no_replies() {
    let n = node(X);
    let root = say(&n, intent_main(), "root");
    say(&n, in_thread(&root), "r1");
    say(&n, intent_main(), "main 2");
    say(&n, in_thread(&root), "r2");
    assert_eq!(n.texts(&worker(), in_thread(&root)), ["root", "r1", "r2"]);
    assert_eq!(n.texts(&worker(), intent_main()), ["root", "main 2"]);
    // pos counts within the channel, its threads included.
    assert_eq!(n.page(&worker(), in_thread(&root)).messages.iter().map(|m| m.pos.unwrap()).collect::<Vec<_>>(), [1, 2, 4]);
}

#[test]
fn a_blind_worker_reads_its_tasks_thread_only() {
    let n = node(X);
    let root = n.make_task(&on(X), &system(), "review", false).unwrap();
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
    let listed = &page.messages[0];
    assert!(listed.long);
    assert_eq!(listed.text, (1..=12).map(|i| format!("line {i} of a long delivery note")).collect::<Vec<_>>().join("\n"));
    assert!(!page.messages[1].long);
    assert_eq!(page.messages[1].text.len(), 4096);
    let whole = n.read(|v| n.chat.full(v, &worker(), id.clone())).unwrap();
    assert!(!whole.long);
    assert_eq!(whole.text, long);
    assert_eq!(whole.pos, Some(1));
    assert_eq!(n.full(&short).text.len(), 4096);
}

#[test]
fn a_read_or_mark_read_under_another_page_machine_is_refused() {
    let n = node(X);
    say(&n, intent_main(), "m");
    let other_number = Hub { n: 2, machine: mid(H) };
    let other_machine = Hub { n: 1, machine: mid(X) };
    for hub in [other_number, other_machine] {
        assert_eq!(refused(n.read(|v| n.chat.read(v, &user(), intent_main(), None, 50, hub.clone()))), Refusal::OtherPageMachine);
        assert_eq!(refused(n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), intent_main(), 1, hub.clone()))), Refusal::OtherPageMachine);
    }
    assert_eq!(n.page(&user(), intent_main()).hub, hub());
}

fn to_user() -> Routing {
    Routing { recipient: Some(Recipient::Human), side: None, ord: None }
}

fn unread(n: &Node) -> Vec<(Place, u32)> {
    let mut u: Vec<(Place, u32)> = n.read(|v| n.chat.unread(v, &user())).unwrap().into_iter().map(|u| (u.place, u.count)).collect();
    u.sort_by_key(|(p, _)| format!("{p:?}"));
    u
}

#[test]
fn unread_counts_the_users_messages_after_the_read_position_per_place() {
    let n = node(X);
    assert_eq!(unread(&n), vec![], "zero everywhere");
    let root = n.post(&on(X), &lead(), Some(intent_main()), "q1", to_user(), AuthorTurn(None)).unwrap();
    n.post(&on(X), &lead(), Some(intent_main()), "not for the user", Routing::default(), AuthorTurn(None)).unwrap();
    n.post(&on(X), &worker(), Some(in_thread(&root)), "q2 in the thread", to_user(), AuthorTurn(None)).unwrap();
    n.post(&on(X), &worker(), Some(in_thread(&root)), "q3 in the thread", to_user(), AuthorTurn(None)).unwrap();
    n.post(&Side::Project, &manager(), Some(project_main()), "m1", to_user(), AuthorTurn(None)).unwrap();
    assert_eq!(unread(&n), vec![(intent_main(), 1), (in_thread(&root), 2), (project_main(), 1)]);
    // Reading the main line does not read the thread: a boundary between places.
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), intent_main(), 4, hub())).unwrap();
    assert_eq!(unread(&n), vec![(in_thread(&root), 2), (project_main(), 1)]);
    // Up to the first reply.
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), in_thread(&root), 3, hub())).unwrap();
    assert_eq!(unread(&n), vec![(in_thread(&root), 1), (project_main(), 1)]);
    // A position never moves back.
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), in_thread(&root), 1, hub())).unwrap();
    assert_eq!(unread(&n), vec![(in_thread(&root), 1), (project_main(), 1)]);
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
fn the_users_page_hears_of_a_post_after_it_commits() {
    let n = node(X);
    assert_eq!(refused(n.chat.subscribe(&lead()).map(|_| ())), Refusal::NotTheUser);
    let s = n.chat.subscribe(&user()).unwrap();
    assert_eq!(s.try_next(), None);
    say(&n, intent_main(), "hello");
    let c = s.next_within(Duration::from_secs(5)).unwrap();
    assert!(c.messages);
    // A failed unit tells nothing.
    assert!(n.make_task(&on(X), &system(), "t", true).is_err());
    assert_eq!(s.try_next(), None);
    n.write(&Side::Project, |u| n.chat.mark_read(u, &user(), intent_main(), 1, hub())).unwrap();
    assert!(s.next_within(Duration::from_secs(5)).unwrap().read_positions);
}
