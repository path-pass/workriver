//! `beginnings`: several messages by id, each as a page gives it, the scope checked for each
//! on its own (chat.md 4).

mod common;

use common::*;
use workriver_chat::*;
use workriver_unit::Side;

fn say(n: &Node, place: Place, text: &str) -> MessageId {
    n.post(&on(X), &worker(), place, text, Routing::default(), AuthorTurn(None)).unwrap()
}

fn beginnings(n: &Node, scope: &Scope, ids: &[MessageId]) -> Result<Vec<Message>> {
    n.read(|v| n.chat.beginnings(v, scope, ids))
}

#[test]
fn each_message_is_given_as_a_page_gives_it_in_the_order_asked() {
    let x = node(X);
    let long: String = (1..=400).map(|i| format!("line {i} of a long delivery note\n")).collect();
    let a = say(&x, intent_main(), &long);
    let b = say(&x, intent_main(), "short");
    let root = x.make_task(&on(X), "review", false).unwrap();
    let c = say(&x, in_thread(&root), "in a thread");
    // One from the page machine's side, to the teamlead, not placed yet on X.
    let h = node(H);
    let d = h.post(&Side::Project, &user(), intent_main(), "an input", to_lead(), AuthorTurn(None)).unwrap();
    h.carry(&x, &workriver_store::Stream::PROJECT);

    let got = beginnings(&x, &user(), &[c.clone(), d.clone(), a.clone(), b.clone()]).unwrap();
    assert_eq!(got.iter().map(|m| m.id.clone()).collect::<Vec<_>>(), [c.clone(), d.clone(), a.clone(), b.clone()]);
    // Each is what a page of its place gives: the beginning of a long text marked long, its
    // place in the orderer's order or none while unplaced, its receipt.
    let mut paged = x.page(&user(), intent_main()).messages;
    paged.extend(x.page(&user(), in_thread(&root)).messages);
    // But a root's reply count, which a page gives and `beginnings` does not (chat.md 4).
    for p in &mut paged {
        p.replies = None;
    }
    for m in &got {
        assert_eq!(Some(m), paged.iter().find(|p| p.id == m.id), "{}", m.id);
    }
    assert!(got[2].long && got[2].text.lines().count() == 12);
    assert_eq!((got[0].pos.is_some(), got[1].pos), (true, None));
    // Asked again, a message comes again.
    assert_eq!(beginnings(&x, &user(), &[b.clone(), b.clone()]).unwrap().len(), 2);
    assert!(beginnings(&x, &user(), &[]).unwrap().is_empty());
}

#[test]
fn what_the_scope_may_not_read_and_what_is_not_here_are_left_out_alike() {
    let x = node(X);
    let root = x.make_task(&on(X), "review", false).unwrap();
    let inside = say(&x, in_thread(&root), "in the thread");
    let outside = say(&x, intent_main(), "outside");
    let elsewhere = x.post(&on(X), &other_lead(), main_of(OTHER_INTENT), "another intent", Routing::default(), AuthorTurn(None)).unwrap();
    let nowhere = MessageId::parse("0193a000-0000-7000-8000-00000000ffff").unwrap();
    let all = [outside.clone(), inside.clone(), nowhere, elsewhere.clone(), root.clone()];
    // A blind worker: its thread, its root and its replies, and nothing else; no error.
    let ids = |ms: Vec<Message>| ms.into_iter().map(|m| m.id).collect::<Vec<_>>();
    assert_eq!(ids(beginnings(&x, &blind(&root), &all).unwrap()), [inside.clone(), root.clone()]);
    // A worker of the intent: its channel's.
    assert_eq!(ids(beginnings(&x, &worker(), &all).unwrap()), [outside.clone(), inside.clone(), root.clone()]);
    // The manager of the project, and the user: every one here.
    assert_eq!(ids(beginnings(&x, &manager(), &all).unwrap()), [outside.clone(), inside.clone(), elsewhere.clone(), root.clone()]);
    assert_eq!(ids(beginnings(&x, &user(), &all).unwrap()), [outside, inside, elsewhere, root]);
}

#[test]
fn more_ids_than_one_read_takes_are_refused() {
    let x = node(X);
    let one = say(&x, intent_main(), "one");
    let most = vec![one.clone(); MOST_PER_PAGE as usize];
    assert_eq!(beginnings(&x, &user(), &most).unwrap().len(), MOST_PER_PAGE as usize);
    let more = vec![one; MOST_PER_PAGE as usize + 1];
    assert_eq!(refused(beginnings(&x, &user(), &more)), Refusal::TooMany);
}
