//! What chat gives `delivery` (chat.md 2 and 4): the order number `post` writes, what a post
//! to an agent or a role gives `Deliver` for its delivery row (`Addressed`), in its unit, a message as a delivery
//! reads it by id (`addressed_one`), the one form a message is handed in (`form`), and a
//! message's place for a post that names none (`place_of`).

use crate::common;

use common::*;
use workriver_chat::*;
use workriver_unit::FaultKind;

fn order_no(n: &Node, id: &MessageId) -> Option<u32> {
    n.full(id).order_no
}

#[test]
fn post_writes_the_order_number_from_who_writes_once() {
    let n = node(X);
    let by_user = n.post(&user(), project_main(), "to the manager", to_manager()).unwrap();
    let by_system = n.post(&system(), intent_main(), "to the teamlead", to_lead()).unwrap();
    let by_manager = n.post(&manager(), intent_main(), "to the teamlead", to_lead()).unwrap();
    let by_lead = n.post(&lead(), intent_main(), "to a worker", to(WORKER)).unwrap();
    let by_worker = n.post(&worker(), intent_main(), "to the teamlead", to_lead()).unwrap();
    assert_eq!([by_user, by_system, by_manager, by_lead, by_worker].map(|m| order_no(&n, &m)), [Some(1000), Some(1000), Some(2000), Some(3000), Some(4000)]);
}

#[test]
fn a_message_to_the_user_or_to_nobody_has_no_order_number() {
    let n = node(X);
    let to_nobody = n.post(&worker(), intent_main(), "a note", Routing::default()).unwrap();
    let to_the_user = n.post(&worker(), intent_main(), "a question", to_user()).unwrap();
    assert_eq!((order_no(&n, &to_nobody), order_no(&n, &to_the_user)), (None, None));
}

#[test]
fn a_post_to_an_agent_or_a_role_calls_deliver_in_its_unit_and_one_to_the_user_or_nobody_does_not() {
    let n = node(X);
    let (to_lead_id, a) = n.posted(&user(), intent_main(), "one", to_lead()).unwrap();
    let a = a.expect("a message to a role has a delivery row");
    assert_eq!((a.message, a.recipient, a.order_no, a.void), (to_lead_id, Recipient::Teamlead, 1000, false));
    assert_eq!((a.place, a.project, a.author), (intent_main(), project(), Author::Human));

    let (spoken, a) = n.posted(&worker(), intent_main(), "two", to(LEAD)).unwrap();
    let a = a.expect("a message to an agent has a delivery row");
    assert_eq!((a.message, a.recipient, a.order_no, a.author), (spoken, Recipient::Agent(agent(LEAD)), 4000, Author::Agent(agent(WORKER))));

    let (_, a) = n.posted(&user(), project_main(), "to the manager", to_manager()).unwrap();
    assert_eq!(a.map(|a| a.recipient), Some(Recipient::Manager));
    assert_eq!(n.posted(&worker(), intent_main(), "to nobody", Routing::default()).unwrap().1, None);
    assert_eq!(n.posted(&worker(), intent_main(), "to the user", to_user()).unwrap().1, None);
}

#[test]
fn a_take_back_shows_on_the_message_read_by_its_id() {
    let n = node(X);
    let id = n.post(&user(), intent_main(), "never mind", to_lead()).unwrap();
    let read = || n.read(|v| n.chat.addressed_one(v, &id)).unwrap().map(|a| (a.void, a.order_no));
    assert_eq!(read(), Some((false, 1000)));
    n.delivered.lock().unwrap().clear();
    n.write(|u| n.chat.request_void(u, &user(), id.clone())).unwrap();
    assert_eq!(read(), Some((true, 1000)));
    let called: Vec<_> = n.delivered.lock().unwrap().iter().map(|a| (a.message.clone(), a.void)).collect();
    assert_eq!(called, [(id.clone(), true)], "the take-back calls deliver with void, in its unit");
    let none = n.post(&worker(), intent_main(), "to nobody", Routing::default()).unwrap();
    assert_eq!(n.read(|v| n.chat.addressed_one(v, &none)).unwrap(), None, "a message to nobody has no delivery");
    // What a schedule asks back is workriver's own message on it, and no other.
    let refused = n.write(|u| n.chat.ask_back(u, &id, "schedule"));
    assert!(matches!(refused, Err(workriver_chat::Error::Refused(workriver_chat::Refusal::NotVoidable))), "{refused:?}");
}

#[test]
fn a_message_is_handed_in_one_form_with_a_head_workriver_wrote() {
    let n = node(X);
    let id = n.post(&lead(), intent_main(), "line one\nline two", to(WORKER)).unwrap();
    let form = n.read(|v| n.chat.given(v, &id)).unwrap().map(|m| m.form(Some(Role::Teamlead), false, None)).unwrap();
    assert!(form.contains(&format!("agent {LEAD}")), "{form}");
    assert!(form.contains("teamlead"), "{form}");
    assert!(form.contains(id.as_str()), "{form}");
    assert!(form.ends_with("line one\nline two"), "{form}");
    let root = n.post(&user(), intent_main(), "for review", to_lead()).unwrap();
    let blind = n.read(|v| n.chat.given(v, &root)).unwrap().map(|m| m.form(None, true, None)).unwrap();
    assert!(blind.ends_with(&format!("--thread {root} --to teamlead\n\nfor review")));
    let gone = MessageId::parse("0193a000-0000-7000-8000-000000000999").unwrap();
    assert_eq!(n.read(|v| n.chat.given(v, &gone)).unwrap().map(|m| m.form(None, false, None)), None);
}

#[test]
fn the_place_of_a_message_is_given_to_who_may_read_it() {
    let n = node(X);
    let root = n.make_task("t1", false).unwrap();
    let ask = n.post(&lead(), in_thread(&root), "please do it", to(WORKER)).unwrap();
    assert_eq!(n.read(|v| n.chat.place_of(v, &worker(), &ask)).unwrap(), Some(in_thread(&root)));
    let other = n.read(|v| n.chat.place_of(v, &blind(&ask), &root));
    assert_eq!(other.unwrap(), None, "a place the scope may not read is not given");
    let absent = MessageId::parse(&workriver_unit::new_id()).unwrap();
    assert_eq!(fault_kind(n.read(|v| n.chat.place_of(v, &worker(), &absent))), FaultKind::Broken, "a message a delivery names and that is not there is a broken store, not one it may not read");
}

#[test]
fn a_post_whose_deliver_fails_writes_no_message() {
    let n = node(X);
    n.fail.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(n.post(&lead(), intent_main(), "lost with its unit", to(WORKER)).is_err());
    n.fail.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(n.texts(&user(), intent_main()).is_empty(), "the unit rolled back: no message");
}
