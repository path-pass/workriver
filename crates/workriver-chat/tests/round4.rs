//! The findings of the review of the chat crate's third fix round, each as its test, and the
//! cases the settled positions of the fourth (NOTES, DEVIATIONS) must keep.

mod common;

use common::*;
use workriver_chat::*;
use workriver_store::Stream;
use workriver_unit::Side;

/// The team's message to the manager by id, in an intent channel whose delegation is gone
/// after P was replaced by a copy in which the intent is a draft: its key is still offered,
/// with no body, so that accepting it records `not_visible`.
#[test]
fn p2_1_a_direct_message_in_a_channel_that_lost_its_orderer_is_still_offered() {
    let h = node_delegating(H);
    let x = node_delegating(X);
    let g = node_delegating(G);
    h.delegate(INTENT, X);
    h.carry(&x, &Stream::PROJECT);
    g.post(&Side::Project, &user(), project_main(), "a P in which the intent is a draft", to_user(), AuthorTurn(None)).unwrap();
    let ask = x.post(&on(X), &lead(), intent_main(), "for the manager by id", to(MANAGER, Side::Project), AuthorTurn(None)).unwrap();
    x.carry(&h, &Stream::machine(&mid(X)));
    let offered = h.next(&manager()).unwrap();
    assert_eq!((offered.key.clone(), offered.message.is_some()), (key(&ask, MANAGER), true));
    h.take_p_whole(&g);
    let p = h.next(&manager()).expect("the key is offered after the replacement");
    assert_eq!((p.key.clone(), p.message), (key(&ask, MANAGER), None));
    assert_eq!(h.accept(&Side::Project, &p.key, &manager(), 1, Accept::Accepted), Ok(Taken::NotAccepted(Reason::NotVisible)));
    assert_eq!(h.next(&manager()), None);
}

/// Receipts in P settle the manager's messages; a replacement of P by a copy without them
/// makes them wait again, whatever was derived from them before.
#[test]
fn what_was_settled_by_receipts_of_p_waits_again_when_p_loses_them() {
    let h = node(H);
    let x = node(X);
    let g = node(G);
    g.post(&Side::Project, &user(), project_main(), "replacement", to_manager(), AuthorTurn(None)).unwrap();
    let asks: Vec<MessageId> = (0..3).map(|k| x.post(&on(X), &lead(), intent_main(), &format!("q{k}"), to_manager(), AuthorTurn(None)).unwrap()).collect();
    x.carry(&h, &Stream::machine(&mid(X)));
    for a in &asks[..2] {
        let p = h.next(&manager()).unwrap();
        assert_eq!(p.key.message, *a);
        h.accept(&Side::Project, &p.key, &manager(), 1, Accept::NotAccepted(Reason::AgentClosed)).unwrap();
    }
    assert_eq!(h.next(&manager()).unwrap().key.message, asks[2]);
    h.take_p_whole(&g);
    // G's own P has its message to the manager, written in P: an input, offered first.
    let input = h.next(&manager()).unwrap();
    assert!(input.input);
    h.accept(&Side::Project, &input.key, &manager(), 1, Accept::NotAccepted(Reason::AgentClosed)).unwrap();
    let mut got = Vec::new();
    while let Some(p) = h.next(&manager()) {
        got.push(p.key.message.clone());
        h.accept(&Side::Project, &p.key, &manager(), 1, Accept::NotAccepted(Reason::AgentClosed)).unwrap();
    }
    assert_eq!(got, asks);
}

/// An order row that arrives before its message: the messages after it are handed over, and
/// it is handed over when it arrives, at its place.
#[test]
fn a_message_whose_order_row_came_first_is_handed_over_when_it_arrives() {
    let h = node(H);
    let x = node(X);
    let g = node(G);
    // G's agent asks the manager in X's channel; X places it, then the lead asks twice.
    let early = g.post(&on(G), &reviewer(), intent_main(), "from G", to_manager(), AuthorTurn(None)).unwrap();
    g.carry(&x, &Stream::machine(&mid(G)));
    assert_eq!(x.order_arrived(&on(X), 10), 1);
    let later: Vec<MessageId> = (0..2).map(|k| x.post(&on(X), &lead(), intent_main(), &format!("q{k}"), to_manager(), AuthorTurn(None)).unwrap()).collect();
    x.carry(&h, &Stream::machine(&mid(X)));
    for a in &later {
        let p = h.next(&manager()).unwrap();
        assert_eq!(p.key.message, *a);
        h.accept(&Side::Project, &p.key, &manager(), 1, Accept::NotAccepted(Reason::AgentClosed)).unwrap();
    }
    assert_eq!(h.next(&manager()), None);
    g.carry(&h, &Stream::machine(&mid(G)));
    assert_eq!(h.next(&manager()).unwrap().key.message, early);
}

/// A message that arrives after everything before it was handed over waits unplaced and is
/// handed over; once placed, it is still the next.
#[test]
fn a_message_that_arrives_after_the_queue_was_drained_is_handed_over() {
    let x = node(X);
    let g = node(G);
    for k in 0..3 {
        let a = x.post(&on(X), &lead(), intent_main(), &format!("q{k}"), to(WORKER, on(X)), AuthorTurn(None)).unwrap();
        assert_eq!(x.next(&worker()).unwrap().key.message, a);
        x.accept(&on(X), &key(&a, WORKER), &worker(), 1, Accept::NotAccepted(Reason::AgentClosed)).unwrap();
    }
    assert_eq!(x.next(&worker()), None);
    let late = g.post(&on(G), &reviewer(), intent_main(), "late", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    g.carry(&x, &Stream::machine(&mid(G)));
    assert_eq!(x.next(&worker()).unwrap().key.message, late);
    x.order_arrived(&on(X), 10);
    assert_eq!(x.next(&worker()).unwrap().key.message, late);
}

/// A receipt for a message behind the head (a refusal the runtime made directly) settles
/// nothing in front of it: the head is still offered, then the rest in order.
#[test]
fn a_receipt_out_of_order_does_not_pass_over_the_head() {
    let x = node(X);
    let asks: Vec<MessageId> = (0..5).map(|k| x.post(&on(X), &lead(), intent_main(), &format!("q{k}"), to(WORKER, on(X)), AuthorTurn(None)).unwrap()).collect();
    for a in [&asks[3], &asks[1]] {
        x.accept_with(&on(X), &key(a, WORKER), None, Accept::NotAccepted(Reason::NoTarget), Inputs::Open).unwrap();
    }
    let mut got = Vec::new();
    while let Some(p) = x.next(&worker()) {
        got.push(p.key.message.clone());
        x.accept(&on(X), &p.key, &worker(), 1, Accept::NotAccepted(Reason::AgentClosed)).unwrap();
    }
    assert_eq!(got, [asks[0].clone(), asks[2].clone(), asks[4].clone()]);
}
