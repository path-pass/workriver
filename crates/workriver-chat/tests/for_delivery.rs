//! What chat gives `delivery` (chat.md 2 and 4): the order number `post` writes, the
//! messages that name a side in the order they came there (`addressed`), the one form a
//! message is handed in (`form`), whether a turn answered a message (`replied`), and a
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
    let by_user = n.post(&Side::Project, &user(), project_main(), "to the manager", to_manager(), AuthorTurn(None)).unwrap();
    let by_system = n.post(&on(X), &system(), intent_main(), "to the teamlead", to_lead(), AuthorTurn(None)).unwrap();
    let by_manager = n.post(&Side::Project, &manager(), intent_main(), "to the teamlead", to_lead(), AuthorTurn(None)).unwrap();
    let by_lead = n.post(&on(X), &lead(), intent_main(), "to a worker", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let by_worker = n.post(&on(X), &worker(), intent_main(), "to the teamlead", to_lead(), AuthorTurn(None)).unwrap();
    assert_eq!([by_user, by_system, by_manager, by_lead, by_worker].map(|m| order_no(&n, &m)), [Some(1000), Some(1000), Some(2000), Some(3000), Some(4000)]);
}

#[test]
fn a_message_to_the_user_or_to_nobody_has_no_order_number() {
    let n = node(X);
    let to_nobody = n.post(&on(X), &worker(), intent_main(), "a note", Routing::default(), AuthorTurn(None)).unwrap();
    let to_the_user = n.post(&on(X), &worker(), intent_main(), "a question", to_user(), AuthorTurn(None)).unwrap();
    assert_eq!((order_no(&n, &to_nobody), order_no(&n, &to_the_user)), (None, None));
}

fn addressed(n: &Node, side: &Side, source: Source, from: Option<Seen>) -> Vec<Addressed> {
    n.read(|v| n.chat.addressed(v, side, source, from, 50)).unwrap()
}

#[test]
fn what_names_a_side_comes_in_the_order_it_came_there_from_a_mark() {
    let n = node(X);
    let first = n.post(&Side::Project, &user(), intent_main(), "one", to_lead(), AuthorTurn(None)).unwrap();
    let spoken = n.post(&on(X), &worker(), intent_main(), "two", to_lead(), AuthorTurn(None)).unwrap();
    let second = n.post(&Side::Project, &user(), intent_main(), "three", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    n.post(&Side::Project, &user(), project_main(), "to the manager: another side", to_manager(), AuthorTurn(None)).unwrap();
    n.post(&on(X), &worker(), intent_main(), "to nobody", Routing::default(), AuthorTurn(None)).unwrap();

    let p = addressed(&n, &on(X), Source::Project, None);
    assert_eq!(p.iter().map(|a| a.message.clone()).collect::<Vec<_>>(), vec![first.clone(), second.clone()]);
    assert_eq!((p[0].recipient.clone(), p[0].order_no, p[0].void), (Recipient::Teamlead, 1000, false));
    assert_eq!(p[0].place, intent_main());
    assert_eq!(p[1].recipient, Recipient::Agent(agent(WORKER)));
    let after_first = addressed(&n, &on(X), Source::Project, Some(p[0].mark));
    assert_eq!(after_first.iter().map(|a| a.message.clone()).collect::<Vec<_>>(), vec![second]);

    let m = addressed(&n, &on(X), Source::Machine, None);
    assert_eq!(m.iter().map(|a| (a.message.clone(), a.order_no, a.author.clone())).collect::<Vec<_>>(), vec![(spoken, 4000, Author::Agent(agent(WORKER)))]);
    assert!(addressed(&n, &on(X), Source::Machine, Some(m[0].mark)).is_empty());
    assert_eq!(addressed(&n, &Side::Project, Source::Project, None).len(), 1);
}

#[test]
fn a_take_back_shows_on_the_addressed_message_and_by_its_id() {
    let n = node(X);
    let id = n.post(&Side::Project, &user(), intent_main(), "never mind", to_lead(), AuthorTurn(None)).unwrap();
    n.write(&Side::Project, |u| n.chat.request_void(u, &user(), id.clone())).unwrap();
    assert!(addressed(&n, &on(X), Source::Project, None)[0].void);
    assert_eq!(n.read(|v| n.chat.addressed_one(v, &id)).unwrap().map(|a| a.void), Some(true));
    let voided = n.read(|v| n.chat.voided(v, &on(X), None, 10)).unwrap();
    assert_eq!(voided.iter().map(|a| a.message.clone()).collect::<Vec<_>>(), vec![id]);
}

#[test]
fn a_message_is_handed_in_one_form_with_a_head_workriver_wrote() {
    let n = node(X);
    let id = n.post(&on(X), &lead(), intent_main(), "line one\nline two", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let form = n.read(|v| n.chat.form(v, &id, Some(Role::Teamlead))).unwrap().unwrap();
    assert!(form.contains(&format!("agent {LEAD}")), "{form}");
    assert!(form.contains("teamlead"), "{form}");
    assert!(form.contains(id.as_str()), "{form}");
    assert!(form.ends_with("line one\nline two"), "{form}");
    let gone = MessageId::parse("0193a000-0000-7000-8000-000000000999").unwrap();
    assert_eq!(n.read(|v| n.chat.form(v, &gone, None)).unwrap(), None);
}

#[test]
fn a_turn_answered_a_message_when_its_agent_posted_in_its_place_in_that_turn() {
    let n = node(X);
    let root = n.make_task(&on(X), "t1", false).unwrap();
    let ask = n.post(&on(X), &lead(), in_thread(&root), "please do it", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let replied = |t: &Turn, posts: Posts| n.read(|v| n.chat.replied(v, &ask, t, posts)).unwrap();
    assert_eq!(replied(&turn(WORKER, 1, 3), Posts::Unknown), Reply::Ended);
    assert_eq!(replied(&turn(WORKER, 1, 3), Posts::Complete), Reply::NotAnswered);
    n.post(&on(X), &worker(), intent_main(), "elsewhere", Routing::default(), certain(WORKER, 1, 3)).unwrap();
    assert_eq!(replied(&turn(WORKER, 1, 3), Posts::Complete), Reply::NotAnswered, "a post in another place is no answer");
    n.post(&on(X), &worker(), in_thread(&root), "done", Routing::default(), certain(WORKER, 1, 3)).unwrap();
    assert_eq!(replied(&turn(WORKER, 1, 3), Posts::Unknown), Reply::Answered);
    assert_eq!(replied(&turn(WORKER, 1, 4), Posts::Unknown), Reply::Ended);
    let gone = MessageId::parse("0193a000-0000-7000-8000-000000000999").unwrap();
    assert_eq!(n.read(|v| n.chat.replied(v, &gone, &turn(WORKER, 1, 3), Posts::Complete)).unwrap(), Reply::Ended);
}

#[test]
fn the_place_of_a_message_is_given_to_who_may_read_it() {
    let n = node(X);
    let root = n.make_task(&on(X), "t1", false).unwrap();
    let ask = n.post(&on(X), &lead(), in_thread(&root), "please do it", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    assert_eq!(n.read(|v| n.chat.place_of(v, &worker(), &ask)).unwrap(), Read::Here(Some(in_thread(&root))));
    let other = n.read(|v| n.chat.place_of(v, &blind(&ask), &root));
    assert_eq!(other.unwrap(), Read::Here(None), "a place the scope may not read is not given");
    let absent = MessageId::parse(&workriver_unit::new_id()).unwrap();
    assert!(matches!(n.read(|v| n.chat.place_of(v, &worker(), &absent)).unwrap(), Read::NotHere(_)), "a message not here is not one it may not read");
}
