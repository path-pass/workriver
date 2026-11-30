//! Who writes what (data.md section 2, the rows of chat) and the publication order across
//! machines (chat.md 3.1): two data directories, the page machine H and a team's machine X,
//! with packets carried between them by hand.

mod common;

use common::*;
use workriver_chat::*;
use workriver_store::{Replace, Stream};
use workriver_unit::{MachineId, Side};

fn p() -> Stream {
    Stream::PROJECT
}

fn m(id: &str) -> Stream {
    Stream::machine(&mid(id))
}

/// Scopes for an intent that runs on `team`.
fn on_team(mut s: Scope, team: &str) -> Scope {
    let fix = |a: Area| match a {
        Area::Intent { project, intent, .. } => Area::Intent { project, intent, team: MachineId::parse(team).unwrap() },
        other => other,
    };
    s.read = s.read.into_iter().map(fix).collect();
    s.post = s.post.into_iter().map(fix).collect();
    s
}

#[test]
fn the_manager_in_the_project_channel_writes_and_orders_in_one_packet_of_p() {
    let h = node(H);
    let id = h.post(&Side::Project, &manager(), Some(project_main()), "hello", Routing { ord: Some(1), ..Routing::default() }, AuthorTurn(None)).unwrap();
    assert_eq!((h.packets(&p()), h.packets(&m(H))), (1, 0));
    assert_eq!(h.full(&id).pos, Some(1));
}

#[test]
fn the_manager_in_the_channel_of_an_intent_on_the_page_machine_is_p_and_its_order_a_second_unit() {
    let h = node(H);
    h.post(&Side::Project, &on_team(manager(), H), Some(intent_main()), "for the lead", Routing { ord: Some(1), ..Routing::default() }, AuthorTurn(None)).unwrap();
    assert_eq!((h.packets(&p()), h.packets(&m(H))), (1, 0));
    let page = h.page(&on_team(user(), H), intent_main());
    assert_eq!((page.messages.len(), page.unplaced.len()), (0, 1), "shown at the end until placed");
    assert_eq!(h.order_arrived(&Side::Machine(mid(H)), &on_team(system(), H)), 1);
    assert_eq!((h.packets(&p()), h.packets(&m(H))), (1, 1));
    let page = h.page(&on_team(user(), H), intent_main());
    assert_eq!((page.messages.len(), page.unplaced.len()), (1, 0));
    assert_eq!(page.messages[0].pos, Some(1));
    // Idempotent: nothing left to place.
    assert_eq!(h.order_arrived(&Side::Machine(mid(H)), &on_team(system(), H)), 0);
    // The page machine's side does not order an intent's channel.
    assert_eq!(h.order_arrived(&Side::Project, &on_team(system(), H)), 0);
}

#[test]
fn the_team_machine_orders_what_arrives_from_p_in_ord_order_and_delivery_does_not_wait() {
    let h = node(H);
    let x = node(X);
    let b = h.post(&Side::Project, &user(), Some(intent_main()), "second", Routing { ord: Some(2), ..to(WORKER, on(X)) }, AuthorTurn(None)).unwrap();
    let a = h.post(&Side::Project, &manager(), Some(intent_main()), "first", Routing { ord: Some(1), ..to(WORKER, on(X)) }, AuthorTurn(None)).unwrap();
    let own = x.post(&on(X), &lead(), Some(intent_main()), "the lead's own", Routing::default(), AuthorTurn(None)).unwrap();
    h.carry(&x, &p());
    // Served before the orderer placed it.
    assert_eq!(x.next(&worker(), WORKER).map(|p| p.key.message), Some(a.clone()));
    let page = x.page(&user(), intent_main());
    assert_eq!(page.messages.iter().map(|m| m.id.clone()).collect::<Vec<_>>(), std::slice::from_ref(&own));
    assert_eq!(page.unplaced.iter().map(|m| m.id.clone()).collect::<Vec<_>>(), [a.clone(), b.clone()]);
    assert_eq!(x.order_arrived(&on(X), &system()), 2);
    assert_eq!(x.texts(&user(), intent_main()), ["the lead's own", "first", "second"]);
    // The order rows are the team's machine's stream; the page machine reads them there.
    x.carry(&h, &m(X));
    assert_eq!(h.texts(&user(), intent_main()), ["the lead's own", "first", "second"]);
}

#[test]
fn only_the_ordering_machines_order_is_read() {
    let h = node(H);
    // H places a message of an intent channel that X orders, as if it were the orderer.
    h.post(&Side::Project, &user(), Some(intent_main()), "m", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(h.order_arrived(&Side::Machine(mid(H)), &on_team(system(), H)), 1);
    let page = h.page(&user(), intent_main());
    assert_eq!((page.messages.len(), page.unplaced.len()), (0, 1), "H's order is not X's");
}

#[test]
fn a_delivery_to_the_manager_is_p_and_to_a_worker_its_machines() {
    let h = node(H);
    let x = node(X);
    let q = x.post(&on(X), &lead(), Some(intent_main()), "please merge", Routing { recipient: Some(Recipient::Manager), side: Some(Side::Project), ord: None }, AuthorTurn(None)).unwrap();
    x.carry(&h, &m(X));
    let d = h.next(&manager(), MANAGER).unwrap().key;
    assert_eq!(d.message, q);
    let before = h.packets(&p());
    h.accept(&Side::Project, &manager(), &d, MANAGER, 1, Accept::Accepted).unwrap();
    assert_eq!(h.packets(&p()), before + 1);
    // The receipt travels with P and is read on the team's machine too.
    h.carry(&x, &p());
    assert_eq!(x.receipt(&q).unwrap().progress, Progress::Accepted);

    let w = h.post(&Side::Project, &user(), Some(intent_main()), "for the worker", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &p());
    let before = x.packets(&m(X));
    x.accept(&on(X), &worker(), &DeliveryKey { message: w.clone(), recipient: Recipient::Agent(AgentId(WORKER.into())) }, WORKER, 1, Accept::Accepted).unwrap();
    assert_eq!(x.packets(&m(X)), before + 1);
    // The user as recipient has no delivery.
    let u = x.post(&on(X), &worker(), Some(intent_main()), "for the user", Routing { recipient: Some(Recipient::Human), side: None, ord: None }, AuthorTurn(None)).unwrap();
    assert_eq!(x.next(&worker(), WORKER), None);
    assert_eq!(x.receipt(&u), None);
}

#[test]
fn a_receipt_written_by_another_side_is_not_read() {
    let h = node(H);
    let x = node(X);
    let w = h.post(&Side::Project, &user(), Some(intent_main()), "for the worker", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &p());
    let d = DeliveryKey { message: w.clone(), recipient: Recipient::Agent(AgentId(WORKER.into())) };
    // H cannot write it for its own machine's side: it is X's.
    assert!(h.accept(&Side::Machine(mid(H)), &worker(), &d, WORKER, 1, Accept::Accepted).is_err());
    x.accept(&on(X), &worker(), &d, WORKER, 1, Accept::Accepted).unwrap();
    x.carry(&h, &m(X));
    assert_eq!(h.receipt(&w).unwrap().progress, Progress::Accepted);
}

#[test]
fn an_order_row_whose_message_is_gone_is_neither_shown_nor_counted() {
    let h = node(H);
    let x = node(X);
    let g = node(G);
    let gone = h.post(&Side::Project, &manager(), Some(intent_main()), "in a tail that is voided", Routing { recipient: Some(Recipient::Human), side: None, ord: Some(1) }, AuthorTurn(None)).unwrap();
    h.carry(&x, &p());
    assert_eq!(x.order_arrived(&on(X), &system()), 1);
    assert_eq!(x.texts(&user(), intent_main()), ["in a tail that is voided"]);
    assert_eq!(x.read(|v| x.chat.unread(v, &user())).unwrap().len(), 1);
    // P is replaced by another page machine's, without that message.
    g.post(&Side::Project, &manager(), Some(project_main()), "the new page machine's", Routing { ord: Some(1), ..Routing::default() }, AuthorTurn(None)).unwrap();
    let whole = g.b().read_handle().build_whole(&p()).unwrap();
    x.b().apply_whole(&whole, Replace::Regardless).unwrap();
    assert!(x.read(|v| x.chat.full(v, &user(), gone.clone())).is_err());
    let page = x.page(&user(), intent_main());
    assert!(page.messages.is_empty() && page.unplaced.is_empty());
    assert_eq!(x.read(|v| x.chat.unread(v, &user())).unwrap(), vec![]);
    // The next placement still counts on from the stale row: positions are not reused.
    x.post(&on(X), &lead(), Some(intent_main()), "next", Routing::default(), AuthorTurn(None)).unwrap();
    assert_eq!(x.page(&user(), intent_main()).messages[0].pos, Some(2));
}
