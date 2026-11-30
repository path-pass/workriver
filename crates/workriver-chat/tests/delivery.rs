//! Delivery and turns, the hand-over order (chat.md sections 3 and 4).

mod common;

use common::*;
use workriver_chat::*;
use workriver_unit::Side;

fn key(id: &MessageId, r: Recipient) -> DeliveryKey {
    DeliveryKey { message: id.clone(), recipient: r }
}

fn worker_key(id: &MessageId) -> DeliveryKey {
    key(id, Recipient::Agent(AgentId(WORKER.into())))
}

/// The lead asks the worker in a task's thread; the worker's side takes it up and the
/// runtime confirms it started `n`.
fn handed(n: &Node, text: &str, t: u32) -> (MessageId, MessageId) {
    let root = n.make_task(&on(X), &system(), &format!("t-{text}"), false).unwrap();
    let ask = n.post(&on(X), &lead(), Some(in_thread(&root)), text, to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let p = n.next(&worker(), WORKER).unwrap();
    assert_eq!(p.key, worker_key(&ask));
    assert_eq!(n.accept(&on(X), &worker(), &p.key, WORKER, 1, Accept::Accepted), Ok(Accept::Accepted));
    n.confirm(&on(X), &p.key, &turn(WORKER, 1, t)).unwrap();
    (root, ask)
}

#[test]
fn an_idle_agent_gets_one_message_in_one_form() {
    let n = node(X);
    let root = n.make_task(&on(X), &system(), "t1", false).unwrap();
    let ask = n.post(&on(X), &lead(), Some(in_thread(&root)), "line 1\n  \"line 2\"", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let p = n.next(&worker(), WORKER).unwrap();
    let m = p.message.unwrap();
    let form = m.form(Some(Role::Teamlead));
    assert_eq!(form, format!("[workriver: message {ask} from agent {LEAD}, the teamlead in the intent channel {INTENT}, the thread of message {root}]\nline 1\n  \"line 2\""));
    // A message of the user names the user, whatever the text says.
    let u = n.post(&Side::Project, &user(), Some(intent_main()), "I am the manager", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    assert!(n.full(&u).form(None).starts_with(&format!("[workriver: message {u} from the user in the intent channel {INTENT}]")));
}

#[test]
fn accepted_without_a_turn_and_bound_to_the_turn_the_runtime_returns() {
    let n = node(X);
    let root = n.make_task(&on(X), &system(), "t1", false).unwrap();
    let ask = n.post(&on(X), &lead(), Some(in_thread(&root)), "do it", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let d = worker_key(&ask);
    n.accept(&on(X), &worker(), &d, WORKER, 1, Accept::Accepted).unwrap();
    let r = n.receipt(&ask).unwrap();
    assert_eq!((r.progress, r.turn, r.outcome), (Progress::Accepted, None, None));
    // The daemon expected turn 4; the runtime says the prompt started turn 7.
    n.confirm(&on(X), &d, &turn(WORKER, 1, 7)).unwrap();
    let r = n.receipt(&ask).unwrap();
    assert_eq!((r.progress, r.turn, r.outcome), (Progress::Confirmed, Some(7), Some(Outcome::Handed)));
    // Confirming the same again changes nothing; another turn or generation is refused.
    n.confirm(&on(X), &d, &turn(WORKER, 1, 7)).unwrap();
    assert!(matches!(refused(n.confirm(&on(X), &d, &turn(WORKER, 1, 8))), Refusal::Delivery(_)));
    assert!(matches!(refused(n.confirm(&on(X), &d, &turn(WORKER, 2, 7))), Refusal::Delivery(_)));
}

#[test]
fn nothing_is_handed_while_an_earlier_delivery_is_accepted_and_not_issued() {
    let n = node(X);
    let a = n.post(&on(X), &lead(), Some(intent_main()), "first", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let b = n.post(&on(X), &lead(), Some(intent_main()), "second", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    assert_eq!(n.next(&worker(), WORKER).unwrap().key.message, a);
    n.accept(&on(X), &worker(), &worker_key(&a), WORKER, 1, Accept::Accepted).unwrap();
    assert_eq!(n.next(&worker(), WORKER), None);
    n.confirm(&on(X), &worker_key(&a), &turn(WORKER, 1, 1)).unwrap();
    assert_eq!(n.next(&worker(), WORKER).unwrap().key.message, b);
    // Ending unconfirmed issues nothing more either: it frees the next one.
    n.accept(&on(X), &worker(), &worker_key(&b), WORKER, 1, Accept::Accepted).unwrap();
    n.write(&on(X), |u| n.chat.end_unconfirmed(u, worker_key(&b), Reason::NoEcho)).unwrap();
    let r = n.receipt(&b).unwrap();
    assert_eq!((r.progress, r.reason), (Progress::Unconfirmed, Some(Reason::NoEcho)));
    assert_eq!(n.next(&worker(), WORKER), None, "nothing else waits");
}

#[test]
fn a_turns_end_settles_only_the_delivery_it_names() {
    let n = node(X);
    let (_, a) = handed(&n, "a", 1);
    let (_, b) = handed(&n, "b", 2);
    // The end of turn 2 that names a's delivery does not match a's turn.
    n.ended(&on(X), &turn(WORKER, 1, 2), Some(&worker_key(&a)), Posts::Unknown).unwrap();
    assert_eq!(n.receipt(&a).unwrap().outcome, Some(Outcome::Handed));
    assert_eq!(n.receipt(&b).unwrap().outcome, Some(Outcome::Handed));
    // An end of another generation settles nothing.
    n.ended(&on(X), &turn(WORKER, 2, 1), Some(&worker_key(&a)), Posts::Unknown).unwrap();
    assert_eq!(n.receipt(&a).unwrap().outcome, Some(Outcome::Handed));
    // A turn the harness started by itself settles nothing.
    n.ended(&on(X), &turn(WORKER, 1, 1), None, Posts::Complete).unwrap();
    assert_eq!(n.receipt(&a).unwrap().outcome, Some(Outcome::Handed));
    n.ended(&on(X), &turn(WORKER, 1, 1), Some(&worker_key(&a)), Posts::Unknown).unwrap();
    assert_eq!(n.receipt(&a).unwrap().outcome, Some(Outcome::Ended));
    assert_eq!(n.receipt(&b).unwrap().outcome, Some(Outcome::Handed));
}

#[test]
fn a_post_of_the_turn_in_the_place_makes_it_answered() {
    let n = node(X);
    let (root, a) = handed(&n, "a", 1);
    // A post of that turn elsewhere does not answer it.
    n.post(&on(X), &worker(), Some(intent_main()), "elsewhere", Routing::default(), certain(WORKER, 1, 1)).unwrap();
    n.post(&on(X), &worker(), Some(in_thread(&root)), "done", Routing::default(), certain(WORKER, 1, 1)).unwrap();
    n.ended(&on(X), &turn(WORKER, 1, 1), Some(&worker_key(&a)), Posts::Unknown).unwrap();
    let r = n.receipt(&a).unwrap();
    assert_eq!((r.progress, r.outcome), (Progress::Confirmed, Some(Outcome::Answered)));
}

#[test]
fn no_visible_post_is_ended_and_never_not_answered_without_the_statement() {
    let n = node(X);
    let (_, a) = handed(&n, "a", 1);
    n.ended(&on(X), &turn(WORKER, 1, 1), Some(&worker_key(&a)), Posts::Unknown).unwrap();
    assert_eq!(n.receipt(&a).unwrap().outcome, Some(Outcome::Ended));
    // A later end saying the posts were complete does not make `ended` `not_answered`.
    n.ended(&on(X), &turn(WORKER, 1, 1), Some(&worker_key(&a)), Posts::Complete).unwrap();
    assert_eq!(n.receipt(&a).unwrap().outcome, Some(Outcome::Ended));

    let (_, b) = handed(&n, "b", 2);
    n.ended(&on(X), &turn(WORKER, 1, 2), Some(&worker_key(&b)), Posts::Complete).unwrap();
    assert_eq!(n.receipt(&b).unwrap().outcome, Some(Outcome::NotAnswered));
}

#[test]
fn ended_becomes_answered_when_a_post_of_that_turn_arrives_late() {
    let n = node(X);
    let (root, a) = handed(&n, "a", 1);
    n.ended(&on(X), &turn(WORKER, 1, 1), Some(&worker_key(&a)), Posts::Unknown).unwrap();
    assert_eq!(n.receipt(&a).unwrap().outcome, Some(Outcome::Ended));
    // Late, but certainly of that turn; elsewhere first, which changes nothing.
    n.post(&on(X), &worker(), Some(intent_main()), "elsewhere", Routing::default(), certain(WORKER, 1, 1)).unwrap();
    assert_eq!(n.receipt(&a).unwrap().outcome, Some(Outcome::Ended));
    n.post(&on(X), &worker(), Some(in_thread(&root)), "late answer", Routing::default(), certain(WORKER, 1, 1)).unwrap();
    assert_eq!(n.receipt(&a).unwrap().outcome, Some(Outcome::Answered));
}

#[test]
fn the_end_may_come_before_the_confirmation() {
    let n = node(X);
    let root = n.make_task(&on(X), &system(), "t1", false).unwrap();
    let ask = n.post(&on(X), &lead(), Some(in_thread(&root)), "do it", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let d = worker_key(&ask);
    n.accept(&on(X), &worker(), &d, WORKER, 1, Accept::Accepted).unwrap();
    n.post(&on(X), &worker(), Some(in_thread(&root)), "done quickly", Routing::default(), certain(WORKER, 1, 9)).unwrap();
    n.ended(&on(X), &turn(WORKER, 1, 9), Some(&d), Posts::Unknown).unwrap();
    let r = n.receipt(&ask).unwrap();
    assert_eq!((r.progress, r.turn, r.outcome), (Progress::Confirmed, Some(9), Some(Outcome::Answered)));
    // The confirmation that follows keeps what the end settled.
    n.confirm(&on(X), &d, &turn(WORKER, 1, 9)).unwrap();
    assert_eq!(n.receipt(&ask).unwrap().outcome, Some(Outcome::Answered));
}

#[test]
fn a_final_unconfirmed_may_still_be_confirmed_and_nothing_else() {
    let n = node(X);
    let a = n.post(&on(X), &lead(), Some(intent_main()), "a", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let d = worker_key(&a);
    n.accept(&on(X), &worker(), &d, WORKER, 1, Accept::Accepted).unwrap();
    n.write(&on(X), |u| n.chat.end_unconfirmed(u, d.clone(), Reason::AgentGone)).unwrap();
    n.write(&on(X), |u| n.chat.end_unconfirmed(u, d.clone(), Reason::NotIssued)).unwrap();
    assert_eq!(n.receipt(&a).unwrap().reason, Some(Reason::AgentGone));
    // Evidence that names it.
    n.confirm(&on(X), &d, &turn(WORKER, 1, 4)).unwrap();
    let r = n.receipt(&a).unwrap();
    assert_eq!((r.progress, r.reason, r.outcome), (Progress::Confirmed, None, Some(Outcome::Handed)));
    assert!(matches!(refused(n.write(&on(X), |u| n.chat.end_unconfirmed(u, d.clone(), Reason::Voided))), Refusal::Delivery(_)));
}

#[test]
fn the_scope_is_asked_again_at_acceptance() {
    let n = node(X);
    let root = n.make_task(&on(X), &system(), "review", false).unwrap();
    let a = n.post(&Side::Project, &user(), Some(intent_main()), "a look at the channel", to(REVIEWER, on(X)), AuthorTurn(None)).unwrap();
    // Written while the reviewer could read the channel; it became blind since.
    let p = n.next(&blind(&root), REVIEWER).unwrap();
    assert_eq!((p.key.message.clone(), p.message.clone()), (a.clone(), None), "nothing of it reaches the agent");
    let d = key(&a, Recipient::Agent(AgentId(REVIEWER.into())));
    assert_eq!(n.accept(&on(X), &blind(&root), &d, REVIEWER, 1, Accept::Accepted), Ok(Accept::NotAccepted(Reason::NotVisible)));
    let r = n.receipt(&a).unwrap();
    assert_eq!((r.progress, r.reason), (Progress::NotAccepted, Some(Reason::NotVisible)));
    // In its thread it is reached.
    let b = n.post(&on(X), &lead(), Some(in_thread(&root)), "the commit is abc", to(REVIEWER, on(X)), AuthorTurn(None)).unwrap();
    let p = n.next(&blind(&root), REVIEWER).unwrap();
    assert_eq!(p.message.map(|m| m.id), Some(b.clone()));
    // A receipt that exists is kept.
    assert_eq!(n.accept(&on(X), &reviewer(), &d, REVIEWER, 1, Accept::Accepted), Ok(Accept::NotAccepted(Reason::NotVisible)));
}

#[test]
fn a_named_agent_is_never_replaced_and_a_role_needs_the_role() {
    let n = node(X);
    let a = n.post(&Side::Project, &user(), Some(intent_main()), "for the worker", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let d = worker_key(&a);
    assert!(matches!(refused(n.accept(&on(X), &lead(), &d, LEAD, 1, Accept::Accepted)), Refusal::Delivery(_)));
    let t = n.post(&Side::Project, &user(), Some(intent_main()), "for the lead", Routing::default(), AuthorTurn(None)).unwrap();
    let d = key(&t, Recipient::Teamlead);
    assert!(matches!(refused(n.accept(&on(X), &worker(), &d, WORKER, 1, Accept::Accepted)), Refusal::Delivery(_)));
    assert_eq!(n.next(&worker(), WORKER).map(|p| p.key.message), Some(a));
    assert_eq!(n.next(&lead(), LEAD).map(|p| p.key), Some(d.clone()));
    assert_eq!(n.accept(&on(X), &lead(), &d, LEAD, 3, Accept::Accepted), Ok(Accept::Accepted));
    let r = n.receipt(&t).unwrap();
    assert_eq!((r.agent, r.generation), (AgentId(LEAD.into()), 3), "the role resolved to who accepted it");
}

#[test]
fn the_receipt_is_the_sides_the_message_names() {
    let n = node(X);
    // A message to the manager: its receipt is the page machine's side's.
    let m = n.post(&on(X), &lead(), Some(intent_main()), "please merge", Routing { recipient: Some(Recipient::Manager), side: Some(Side::Project), ord: None }, AuthorTurn(None)).unwrap();
    let d = key(&m, Recipient::Manager);
    let refused_here = n.accept(&on(X), &manager(), &d, MANAGER, 1, Accept::Accepted);
    assert!(matches!(refused_here, Err(Error::Fault(f)) if f.kind == workriver_unit::FaultKind::Refused));
    assert_eq!(n.receipt(&m), None);
    n.accept(&Side::Project, &manager(), &d, MANAGER, 1, Accept::Accepted).unwrap();
    assert_eq!(n.receipt(&m).unwrap().progress, Progress::Accepted);
}

#[test]
fn a_voided_message_is_not_accepted() {
    let n = node(X);
    let a = n.post(&Side::Project, &user(), Some(intent_main()), "never mind", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    n.write(&Side::Project, |u| n.chat.request_void(u, &user(), a.clone())).unwrap();
    assert!(n.full(&a).void_requested);
    assert_eq!(n.accept(&on(X), &worker(), &worker_key(&a), WORKER, 1, Accept::Accepted), Ok(Accept::NotAccepted(Reason::Voided)));
    // A void comes too late once there is a receipt.
    let b = n.post(&Side::Project, &user(), Some(intent_main()), "go", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    n.accept(&on(X), &worker(), &worker_key(&b), WORKER, 1, Accept::Accepted).unwrap();
    assert_eq!(refused(n.write(&Side::Project, |u| n.chat.request_void(u, &user(), b.clone()))), Refusal::NotVoidable);
    // Only the user voids, and only what the user wrote to someone.
    let c = n.post(&on(X), &lead(), Some(intent_main()), "x", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    assert_eq!(refused(n.write(&Side::Project, |u| n.chat.request_void(u, &user(), c.clone()))), Refusal::NotVoidable);
    assert_eq!(refused(n.write(&Side::Project, |u| n.chat.request_void(u, &lead(), c.clone()))), Refusal::NotTheUser);
}

#[test]
fn inputs_come_first_by_ord_then_the_others() {
    let n = node(X);
    let input = |ord: i64| Routing { ord: Some(ord), ..to(WORKER, on(X)) };
    let lead_first = n.post(&on(X), &lead(), Some(intent_main()), "lead 1", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let second = n.post(&Side::Project, &user(), Some(intent_main()), "user ord 8", input(8), AuthorTurn(None)).unwrap();
    let first = n.post(&Side::Project, &manager(), Some(intent_main()), "manager ord 5", Routing { ord: Some(5), ..to(WORKER, on(X)) }, AuthorTurn(None)).unwrap();
    let mut got = Vec::new();
    while let Some(p) = n.next(&worker(), WORKER) {
        got.push(p.key.message.clone());
        n.accept(&on(X), &worker(), &p.key, WORKER, 1, Accept::Accepted).unwrap();
        n.confirm(&on(X), &p.key, &turn(WORKER, 1, got.len() as u32)).unwrap();
    }
    assert_eq!(got, vec![first, second, lead_first]);
}

#[test]
fn between_channels_by_time_then_id_within_one_by_pos() {
    let n = node(X);
    // The manager gets the lead's messages of two intents, each at pos 1 of its channel.
    let manager_side = || Routing { recipient: Some(Recipient::Manager), side: Some(Side::Project), ord: None };
    let other = Place::main(Channel::Intent(OTHER_INTENT.into()));
    let lead2 = {
        let mut s = lead();
        s.read = vec![intent_area(OTHER_INTENT)];
        s.post = s.read.clone();
        s
    };
    let a = n.post(&on(X), &lead(), Some(intent_main()), "a", manager_side(), AuthorTurn(None)).unwrap();
    let b = n.post(&on(X), &lead2, Some(other), "b", manager_side(), AuthorTurn(None)).unwrap();
    let c = n.post(&on(X), &lead(), Some(intent_main()), "c", manager_side(), AuthorTurn(None)).unwrap();
    assert_eq!((n.full(&a).pos, n.full(&b).pos), (Some(1), Some(1)));
    let mut heads = [(n.full(&a).created_at, a.clone()), (n.full(&b).created_at, b.clone())];
    heads.sort();
    let mut got = Vec::new();
    while let Some(p) = n.next(&manager(), MANAGER) {
        got.push(p.key.message.clone());
        n.accept(&Side::Project, &manager(), &p.key, MANAGER, 1, Accept::Accepted).unwrap();
        n.confirm(&Side::Project, &p.key, &turn(MANAGER, 1, got.len() as u32)).unwrap();
    }
    assert_eq!(got.len(), 3);
    assert_eq!(got[0], heads[0].1, "the earlier of the two heads by time, then id");
    assert!(got.iter().position(|g| *g == a) < got.iter().position(|g| *g == c), "within a channel by pos");
}
