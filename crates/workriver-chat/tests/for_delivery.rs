//! What chat gives `delivery` (chat.md 2 and 4): the order number `post` writes, what a post
//! to an agent or a role returns for its delivery row (`Posted`), a message as a delivery
//! reads it by id (`addressed_one`), the one form a message is handed in (`form`), and a
//! message's place for a post that names none (`place_of`).

mod common;

use common::*;
use workriver_chat::*;
use workriver_unit::Side;

fn order_no(n: &Node, id: &MessageId) -> Option<u32> {
    n.full(id).order_no
}

#[test]
fn post_writes_the_order_number_from_who_writes_once() {
    let n = node(X);
    let by_user = n.post(&Side::Project, &user(), project_main(), "to the manager", to_manager()).unwrap();
    let by_system = n.post(&on(X), &system(), intent_main(), "to the teamlead", to_lead()).unwrap();
    let by_manager = n.post(&Side::Project, &manager(), intent_main(), "to the teamlead", to_lead()).unwrap();
    let by_lead = n.post(&on(X), &lead(), intent_main(), "to a worker", to(WORKER, on(X))).unwrap();
    let by_worker = n.post(&on(X), &worker(), intent_main(), "to the teamlead", to_lead()).unwrap();
    assert_eq!([by_user, by_system, by_manager, by_lead, by_worker].map(|m| order_no(&n, &m)), [Some(1000), Some(1000), Some(2000), Some(3000), Some(4000)]);
}

#[test]
fn a_message_to_the_user_or_to_nobody_has_no_order_number() {
    let n = node(X);
    let to_nobody = n.post(&on(X), &worker(), intent_main(), "a note", Routing::default()).unwrap();
    let to_the_user = n.post(&on(X), &worker(), intent_main(), "a question", to_user()).unwrap();
    assert_eq!((order_no(&n, &to_nobody), order_no(&n, &to_the_user)), (None, None));
}

#[test]
fn a_post_to_an_agent_or_a_role_returns_what_its_delivery_row_is_written_from() {
    let n = node(X);
    let (to_lead_id, a) = n.posted(&Side::Project, &user(), intent_main(), "one", to_lead()).unwrap();
    let a = a.expect("a message to a role has a delivery row");
    assert_eq!((a.message, a.recipient, a.side, a.order_no, a.void), (to_lead_id, Recipient::Teamlead, on(X), 1000, false));
    assert_eq!((a.place, a.project, a.author), (intent_main(), project(), Author::Human));

    let (spoken, a) = n.posted(&on(X), &worker(), intent_main(), "two", to(LEAD, on(X))).unwrap();
    let a = a.expect("a message to an agent has a delivery row");
    assert_eq!((a.message, a.recipient, a.order_no, a.author), (spoken, Recipient::Agent(agent(LEAD)), 4000, Author::Agent(agent(WORKER))));

    let (_, a) = n.posted(&Side::Project, &user(), project_main(), "to the manager", to_manager()).unwrap();
    assert_eq!(a.map(|a| a.side), Some(Side::Project));
    assert_eq!(n.posted(&on(X), &worker(), intent_main(), "to nobody", Routing::default()).unwrap().1, None);
    assert_eq!(n.posted(&on(X), &worker(), intent_main(), "to the user", to_user()).unwrap().1, None);
}

#[test]
fn a_take_back_shows_on_the_message_read_by_its_id() {
    let n = node(X);
    let id = n.post(&Side::Project, &user(), intent_main(), "never mind", to_lead()).unwrap();
    let read = || n.read(|v| n.chat.addressed_one(v, &id, &on(X))).unwrap().map(|a| (a.void, a.side, a.order_no));
    assert_eq!(read(), Some((false, on(X), 1000)));
    n.write(&Side::Project, |u| n.chat.request_void(u, &user(), id.clone())).unwrap();
    assert_eq!(read(), Some((true, on(X), 1000)));
    let none = n.post(&on(X), &worker(), intent_main(), "to nobody", Routing::default()).unwrap();
    assert_eq!(n.read(|v| n.chat.addressed_one(v, &none, &on(X))).unwrap(), None, "a message to nobody has no delivery");
}

#[test]
fn a_message_is_handed_in_one_form_with_a_head_workriver_wrote() {
    let n = node(X);
    let id = n.post(&on(X), &lead(), intent_main(), "line one\nline two", to(WORKER, on(X))).unwrap();
    let form = n.read(|v| n.chat.form(v, &id, Some(Role::Teamlead))).unwrap().unwrap();
    assert!(form.contains(&format!("agent {LEAD}")), "{form}");
    assert!(form.contains("teamlead"), "{form}");
    assert!(form.contains(id.as_str()), "{form}");
    assert!(form.ends_with("line one\nline two"), "{form}");
    let gone = MessageId::parse("0193a000-0000-7000-8000-000000000999").unwrap();
    assert_eq!(n.read(|v| n.chat.form(v, &gone, None)).unwrap(), None);
}

#[test]
fn the_place_of_a_message_is_given_to_who_may_read_it() {
    let n = node(X);
    let root = n.make_task(&on(X), "t1", false).unwrap();
    let ask = n.post(&on(X), &lead(), in_thread(&root), "please do it", to(WORKER, on(X))).unwrap();
    assert_eq!(n.read(|v| n.chat.place_of(v, &worker(), &ask)).unwrap(), Read::Here(Some(in_thread(&root))));
    let other = n.read(|v| n.chat.place_of(v, &blind(&ask), &root));
    assert_eq!(other.unwrap(), Read::Here(None), "a place the scope may not read is not given");
    let absent = MessageId::parse(&workriver_unit::new_id()).unwrap();
    assert!(matches!(n.read(|v| n.chat.place_of(v, &worker(), &absent)).unwrap(), Read::NotHere(_)), "a message not here is not one it may not read");
}
