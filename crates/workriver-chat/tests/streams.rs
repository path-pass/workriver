//! Who writes what (data.md section 2, the rows of chat) and the publication order across
//! machines (chat.md 3.1): two data directories, the page machine H and a team's machine X,
//! with packets carried between them by hand.

mod common;

use common::*;
use workriver_chat::*;
use workriver_store::Stream;
use workriver_unit::Side;

fn p() -> Stream {
    Stream::PROJECT
}

fn m(id: &str) -> Stream {
    Stream::machine(&mid(id))
}

#[test]
fn the_manager_in_the_project_channel_writes_and_orders_in_one_packet_of_p() {
    let h = node(H);
    let id = h.post(&Side::Project, &manager(), project_main(), "hello", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!((h.packets(&p()), h.packets(&m(H))), (1, 0));
    assert_eq!(h.full(&id).pos, Some(1));
}

#[test]
fn the_manager_in_the_channel_of_an_intent_on_the_page_machine_is_p_and_its_order_a_second_unit() {
    let h = node(H);
    h.post(&Side::Project, &manager(), main_of(HOME_INTENT), "for the lead", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!((h.packets(&p()), h.packets(&m(H))), (1, 0));
    let page = h.page(&user(), main_of(HOME_INTENT));
    assert_eq!(page.messages.iter().map(|m| m.pos).collect::<Vec<_>>(), [None], "shown at the end until placed");
    assert_eq!(h.order_arrived(&on(H), 100), 1);
    assert_eq!((h.packets(&p()), h.packets(&m(H))), (1, 1));
    assert_eq!(h.page(&user(), main_of(HOME_INTENT)).messages[0].pos, Some(1));
    assert_eq!(h.order_arrived(&on(H), 100), 0, "idempotent");
    assert_eq!(h.order_arrived(&Side::Project, 100), 0, "the page machine's side does not order an intent's channel");
}

#[test]
fn the_team_machine_orders_what_arrives_from_p_in_ord_order_and_delivery_does_not_wait() {
    let h = node(H);
    let x = node(X);
    let b = h.post(&Side::Project, &user(), intent_main(), "second", Routing { ord: Some(2), ..to(WORKER, on(X)) }, AuthorTurn(None)).unwrap();
    let a = h.post(&Side::Project, &manager(), intent_main(), "first", Routing { ord: Some(1), ..to(WORKER, on(X)) }, AuthorTurn(None)).unwrap();
    let own = x.post(&on(X), &lead(), intent_main(), "the lead's own", Routing::default(), AuthorTurn(None)).unwrap();
    // Another machine's intent arrives too; X does not order it.
    h.post(&Side::Project, &user(), main_of(HOME_INTENT), "not X's", to_manager(), AuthorTurn(None)).unwrap();
    h.carry(&x, &p());
    assert_eq!(x.next(&worker()).map(|p| p.key.message), Some(a.clone()), "served before the orderer placed it");
    let page = x.page(&user(), intent_main());
    assert_eq!(page.messages.iter().map(|m| (m.id.clone(), m.pos)).collect::<Vec<_>>(), vec![(own.clone(), Some(1)), (a.clone(), None), (b.clone(), None)]);
    assert_eq!(x.order_arrived(&on(X), 1), 1, "at most the limit per unit");
    assert_eq!(x.order_arrived(&on(X), 100), 1);
    assert_eq!(x.order_arrived(&on(X), 100), 0);
    assert_eq!(x.texts(&user(), intent_main()), ["the lead's own", "first", "second"]);
    x.carry(&h, &m(X));
    assert_eq!(h.texts(&user(), intent_main()), ["the lead's own", "first", "second"]);
}

#[test]
fn only_the_ordering_machines_order_is_read() {
    let h = node(H);
    h.post(&Side::Project, &user(), intent_main(), "m", to_lead(), AuthorTurn(None)).unwrap();
    // H writes an order row of an intent channel X orders, behind chat's rules.
    h.raw()
        .execute(
            "INSERT INTO chat_order SELECT id, ?1, created_at, project_id, intent_id, '', 1, 0 FROM message",
            [H],
        )
        .unwrap();
    let page = h.page(&user(), intent_main());
    assert_eq!(page.messages.iter().map(|m| m.pos).collect::<Vec<_>>(), [None], "H's order is not X's");
}

#[test]
fn a_delivery_to_the_manager_is_p_and_to_a_worker_its_machines() {
    let h = node(H);
    let x = node(X);
    let q = x.post(&on(X), &lead(), intent_main(), "please merge", to_manager(), AuthorTurn(None)).unwrap();
    x.carry(&h, &m(X));
    let d = h.next(&manager()).unwrap().key;
    assert_eq!(d.message, q);
    let before = h.packets(&p());
    assert_eq!(h.accept(&Side::Project, &d, &manager(), 1, Accept::Accepted), Ok(Taken::Accepted));
    assert_eq!(h.packets(&p()), before + 1);
    h.carry(&x, &p());
    assert_eq!(x.receipt(&q).unwrap().progress, Progress::Accepted);

    let w = h.post(&Side::Project, &user(), intent_main(), "for the worker", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &p());
    let before = x.packets(&m(X));
    x.accept(&on(X), &key(&w, WORKER), &worker(), 1, Accept::Accepted).unwrap();
    assert_eq!(x.packets(&m(X)), before + 1);
    let u = x.post(&on(X), &lead(), intent_main(), "for the user", to_user(), AuthorTurn(None)).unwrap();
    assert_eq!(x.receipt(&u), None, "the user as recipient has no delivery");
}

#[test]
fn a_receipt_written_by_another_side_is_not_read() {
    let h = node(H);
    let x = node(X);
    let w = h.post(&Side::Project, &user(), intent_main(), "for the worker", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &p());
    let d = key(&w, WORKER);
    assert!(h.accept(&on(H), &d, &worker(), 1, Accept::Accepted).is_err(), "H cannot write X's receipt");
    x.accept(&on(X), &d, &worker(), 1, Accept::Accepted).unwrap();
    x.carry(&h, &m(X));
    assert_eq!(h.receipt(&w).unwrap().progress, Progress::Accepted);
    assert_eq!(h.in_progress(&on(H)), vec![], "H lists only its own receipts");
    assert_eq!(x.in_progress(&on(X)).len(), 1);
}

#[test]
fn an_order_row_whose_message_is_gone_is_neither_shown_nor_counted() {
    let h = node(H);
    let x = node(X);
    let g = node(G);
    let gone = h.post(&Side::Project, &manager(), intent_main(), "in a tail that is voided", to_user(), AuthorTurn(None)).unwrap();
    h.carry(&x, &p());
    assert_eq!(x.order_arrived(&on(X), 100), 1);
    assert_eq!(x.texts(&user(), intent_main()), ["in a tail that is voided"]);
    assert_eq!(x.read(|v| x.chat.unread(v, &user())).unwrap().len(), 1);
    g.post(&Side::Project, &manager(), project_main(), "the new page machine's", Routing::default(), AuthorTurn(None)).unwrap();
    x.take_p_whole(&g);
    assert!(x.read(|v| x.chat.full(v, &user(), gone.clone())).is_err());
    assert!(x.page(&user(), intent_main()).messages.is_empty());
    assert_eq!(x.read(|v| x.chat.unread(v, &user())).unwrap(), vec![]);
    x.post(&on(X), &lead(), intent_main(), "next", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(x.page(&user(), intent_main()).messages[0].pos, Some(2), "positions are not reused");
}

#[test]
fn a_reply_that_arrives_before_its_root_waits_for_it() {
    let h = node(H);
    let x = node(X);
    let g = node(G);
    let root = h.post(&Side::Project, &manager(), intent_main(), "root", Routing::default(), AuthorTurn(None)).unwrap();
    h.carry(&x, &p());
    x.order_arrived(&on(X), 100);
    x.post(&on(X), &lead(), in_thread(&root), "reply", Routing::default(), AuthorTurn(None)).unwrap();
    x.carry(&g, &m(X));
    assert_eq!(refused(g.read(|v| g.chat.read(v, &user(), in_thread(&root), None, 50, hub()))), Refusal::RootElsewhere);
    h.carry(&g, &p());
    assert_eq!(g.texts(&user(), in_thread(&root)), ["root", "reply"]);
}
