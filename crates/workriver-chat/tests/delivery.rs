//! Delivery and turns, the hand-over order, acceptance, reconciling and its exits, resend
//! (chat.md 3.2 and 4; inputs.md 1.4 and 1.6). Each finding of the three reviews of the chat
//! slice that this covers is named at its test.

mod common;

use common::*;
use workriver_chat::*;
use workriver_unit::Side;

/// The lead asks the worker in a task's thread; the worker's side takes it up and the
/// runtime confirms it started `t`.
fn handed(n: &Node, text: &str, t: u32) -> (MessageId, DeliveryKey) {
    let root = n.make_task(&on(X), &format!("t-{text}"), false).unwrap();
    let ask = n.post(&on(X), &lead(), in_thread(&root), text, to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let p = n.next(&worker()).unwrap();
    assert_eq!(p.key, key(&ask, WORKER));
    assert_eq!(n.accept(&on(X), &p.key, &worker(), 1, Accept::Accepted), Ok(Taken::Accepted));
    n.confirm(&on(X), &p.key, &turn(WORKER, 1, t)).unwrap();
    (root, p.key)
}

/// A message to the worker taken up and left `accepted`.
fn accepted(n: &Node, text: &str) -> DeliveryKey {
    let m = n.post(&on(X), &lead(), intent_main(), text, to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let d = key(&m, WORKER);
    assert_eq!(n.accept(&on(X), &d, &worker(), 1, Accept::Accepted), Ok(Taken::Accepted));
    d
}

#[test]
fn an_idle_agent_gets_one_message_in_one_form() {
    let n = node(X);
    let root = n.make_task(&on(X), "t1", false).unwrap();
    let ask = n.post(&on(X), &lead(), in_thread(&root), "line 1\n  \"line 2\"", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let p = n.next(&worker()).unwrap();
    assert_eq!((p.input, p.ord), (false, None));
    let form = p.message.unwrap().form(Some(Role::Teamlead));
    assert_eq!(form, format!("[workriver: message {ask} from agent {LEAD}, the teamlead in the intent channel {INTENT}, the thread of message {root}]\nline 1\n  \"line 2\""));
    let u = n.post(&Side::Project, &user(), intent_main(), "I am the manager", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    assert!(n.full(&u).form(None).starts_with(&format!("[workriver: message {u} from the user in the intent channel {INTENT}]")));
}

#[test]
fn accepted_without_a_turn_and_bound_to_the_turn_the_runtime_returns() {
    let n = node(X);
    let d = accepted(&n, "do it");
    let r = n.receipt(&d.message).unwrap();
    assert_eq!((r.progress, r.turn, r.target), (Progress::Accepted, None, Some((agent(WORKER), 1))));
    n.confirm(&on(X), &d, &turn(WORKER, 1, 7)).unwrap();
    let r = n.receipt(&d.message).unwrap();
    assert_eq!((r.progress, r.turn, r.outcome), (Progress::Confirmed, Some(7), Some(Outcome::Handed)));
    n.confirm(&on(X), &d, &turn(WORKER, 1, 7)).unwrap();
    assert!(matches!(refused(n.confirm(&on(X), &d, &turn(WORKER, 1, 8))), Refusal::Delivery(_)));
    assert!(matches!(refused(n.confirm(&on(X), &d, &turn(WORKER, 2, 7))), Refusal::Delivery(_)));
}

#[test]
fn an_existing_receipt_is_answered_as_it_is_and_never_lets_the_runtime_prompt() {
    // Code review P1-1, robustness P1-1, architecture P2-3: a retry of an accepted, confirmed
    // or final delivery answered Accepted, to another generation or another agent.
    let n = node(X);
    let d = accepted(&n, "do it");
    let mine = n.receipt(&d.message).unwrap();
    assert_eq!(n.accept(&on(X), &d, &worker(), 2, Accept::Accepted), Ok(Taken::Already(mine.clone())));
    assert_eq!(n.accept(&on(X), &d, &reviewer(), 1, Accept::Accepted), Ok(Taken::Already(mine)));
    n.confirm(&on(X), &d, &turn(WORKER, 1, 9)).unwrap();
    assert!(matches!(n.accept(&on(X), &d, &worker(), 2, Accept::Accepted), Ok(Taken::Already(r)) if r.target == Some((agent(WORKER), 1))));
    let e = accepted(&n, "again");
    n.end(&on(X), &e, Reason::NoEcho).unwrap();
    assert!(matches!(n.accept(&on(X), &e, &worker(), 2, Accept::Accepted), Ok(Taken::Already(r)) if r.reason == Some(Reason::NoEcho)));
    assert_eq!(n.receipt(&e.message).unwrap().target, Some((agent(WORKER), 1)), "an accepted delivery never moves");
}

#[test]
fn one_delivery_in_progress_per_agent_checked_where_it_is_accepted() {
    // Code review P1-2: a stale candidate and a newer input were both accepted for one agent.
    let n = node(X);
    n.post(&on(X), &lead(), intent_main(), "team", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let old = n.next(&worker()).unwrap().key;
    n.post(&Side::Project, &user(), intent_main(), "new input", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let first = n.next(&worker()).unwrap().key;
    assert_ne!(old, first);
    assert_eq!(n.accept(&on(X), &first, &worker(), 1, Accept::Accepted), Ok(Taken::Accepted));
    assert_eq!(n.next(&worker()), None);
    assert_eq!(n.accept(&on(X), &old, &worker(), 1, Accept::Accepted), Ok(Taken::Later));
    assert_eq!(n.receipt(&old.message), None, "later writes nothing");
    // Reconciling keeps it in progress; a final reason frees the agent.
    n.write(&on(X), |u| n.chat.reconciling(u, first.clone())).unwrap();
    assert_eq!(n.accept(&on(X), &old, &worker(), 1, Accept::Accepted), Ok(Taken::Later));
    n.end(&on(X), &first, Reason::NoEcho).unwrap();
    assert_eq!(n.next(&worker()).unwrap().key, old);
    assert_eq!(n.accept(&on(X), &old, &worker(), 1, Accept::Accepted), Ok(Taken::Accepted));
}

#[test]
fn held_inputs_are_passed_over_and_the_teams_messages_go_on() {
    // Code review P1-3, robustness P2-2: a stale project input stood in front of the team's
    // own message for ever.
    let h = node(H);
    let x = node(X);
    let local = x.post(&on(X), &lead(), intent_main(), "from the team", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let input = h.post(&Side::Project, &user(), intent_main(), "please check", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &workriver_store::Stream::PROJECT);
    let open = x.next(&worker()).unwrap();
    assert_eq!((open.key.message.clone(), open.input, open.ord.is_some()), (input.clone(), true, true));
    let held = x.next_held(&worker()).unwrap();
    assert_eq!((held.key.message.clone(), held.input, held.ord), (local.clone(), false, None));
    assert_eq!(x.accept_with(&on(X), &open.key, Some(Target { scope: &worker(), generation: 1 }), Accept::Accepted, Inputs::Held), Ok(Taken::Later));
    assert_eq!(x.receipt(&input), None);
    assert_eq!(x.accept_with(&on(X), &held.key, Some(Target { scope: &worker(), generation: 1 }), Accept::Accepted, Inputs::Held), Ok(Taken::Accepted));
    assert_eq!(x.read(|v| x.chat.waiting(v, &on(X), Inputs::Held, None, 10)).unwrap(), vec![]);
}

#[test]
fn a_side_reads_its_inputs_by_ord_with_their_order() {
    // Design review P2-2: a message no agent's next_for returns could not be found.
    let h = node(H);
    let a = h.post(&Side::Project, &user(), intent_main(), "for a worker that never was", to(REVIEWER, on(X)), AuthorTurn(None)).unwrap();
    let b = h.post(&Side::Project, &user(), intent_main(), "for the lead", to_lead(), AuthorTurn(None)).unwrap();
    h.post(&Side::Project, &user(), project_main(), "for the manager", to_manager(), AuthorTurn(None)).unwrap();
    let w = h.read(|v| h.chat.waiting(v, &on(X), Inputs::Open, None, 10)).unwrap();
    assert_eq!(w.iter().map(|p| (p.key.message.clone(), p.input)).collect::<Vec<_>>(), vec![(a.clone(), true), (b.clone(), true)]);
    assert!(w[0].ord < w[1].ord);
    let after = h.read(|v| h.chat.waiting(v, &on(X), Inputs::Open, w[0].ord, 10)).unwrap();
    assert_eq!(after.iter().map(|p| p.key.message.clone()).collect::<Vec<_>>(), vec![b]);
    assert_eq!(h.read(|v| h.chat.waiting(v, &Side::Project, Inputs::Open, None, 10)).unwrap().len(), 1);
}

#[test]
fn a_refusal_for_which_the_side_found_nobody_names_no_agent() {
    // Code review P2-7: no_target could not be recorded without making an agent up.
    let x = node(X);
    let h = node(H);
    let m = h.post(&Side::Project, &user(), intent_main(), "for an agent not here", to(REVIEWER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &workriver_store::Stream::PROJECT);
    let d = key(&m, REVIEWER);
    assert!(matches!(refused(x.accept_with(&on(X), &d, None, Accept::Accepted, Inputs::Open)), Refusal::Delivery(_)));
    assert!(matches!(refused(x.accept_with(&on(X), &d, None, Accept::NotAccepted(Reason::AgentClosed), Inputs::Open)), Refusal::Delivery(_)));
    assert_eq!(x.accept_with(&on(X), &d, None, Accept::NotAccepted(Reason::NoTarget), Inputs::Open), Ok(Taken::NotAccepted(Reason::NoTarget)));
    let r = x.receipt(&m).unwrap();
    assert_eq!((r.progress, r.reason, r.target), (Progress::NotAccepted, Some(Reason::NoTarget), None));
}

#[test]
fn a_reason_of_the_other_class_is_refused() {
    let n = node(X);
    let m = n.post(&on(X), &lead(), intent_main(), "x", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let d = key(&m, WORKER);
    assert!(matches!(refused(n.accept(&on(X), &d, &worker(), 1, Accept::NotAccepted(Reason::NoEcho))), Refusal::Delivery(_)));
    n.accept(&on(X), &d, &worker(), 1, Accept::Accepted).unwrap();
    assert!(matches!(refused(n.end(&on(X), &d, Reason::Voided)), Refusal::Delivery(_)));
}

#[test]
fn reconciling_has_its_state_and_its_exits() {
    // Code review P2-1: nothing wrote unconfirmed with no reason, and ending it wrote nothing.
    let n = node(X);
    let d = accepted(&n, "a");
    n.write(&on(X), |u| n.chat.reconciling(u, d.clone())).unwrap();
    let r = n.receipt(&d.message).unwrap();
    assert_eq!((r.progress, r.reason), (Progress::Unconfirmed, None));
    assert_eq!(n.in_progress(&on(X)).len(), 1);
    n.end(&on(X), &d, Reason::NoEcho).unwrap();
    let r = n.receipt(&d.message).unwrap();
    assert_eq!((r.progress, r.reason), (Progress::Unconfirmed, Some(Reason::NoEcho)));
    n.write(&on(X), |u| n.chat.reconciling(u, d.clone())).unwrap();
    n.end(&on(X), &d, Reason::AgentGone).unwrap();
    assert_eq!(n.receipt(&d.message).unwrap().reason, Some(Reason::NoEcho), "a final receipt stays as it is");
    let e = accepted(&n, "b");
    n.write(&on(X), |u| n.chat.reconciling(u, e.clone())).unwrap();
    n.confirm(&on(X), &e, &turn(WORKER, 1, 2)).unwrap();
    assert_eq!(n.receipt(&e.message).unwrap().progress, Progress::Confirmed);
}

#[test]
fn late_evidence_promotes_only_what_may_have_been_issued() {
    // Code review P2-3: not_issued was turned into confirmed.
    let n = node(X);
    for reason in [Reason::NotIssued, Reason::InputLost] {
        let d = accepted(&n, &format!("{reason:?}"));
        n.end(&on(X), &d, reason).unwrap();
        assert!(matches!(refused(n.confirm(&on(X), &d, &turn(WORKER, 1, 4))), Refusal::Delivery(_)));
        n.ended(&on(X), &turn(WORKER, 1, 4), Some(&d), Posts::Complete).unwrap();
        let r = n.receipt(&d.message).unwrap();
        assert_eq!((r.progress, r.reason), (Progress::Unconfirmed, Some(reason)));
    }
    for (t, reason) in [(5, Reason::NoEcho), (6, Reason::AgentGone)] {
        let d = accepted(&n, &format!("{reason:?}"));
        n.end(&on(X), &d, reason).unwrap();
        n.confirm(&on(X), &d, &turn(WORKER, 1, t)).unwrap();
        let r = n.receipt(&d.message).unwrap();
        assert_eq!((r.progress, r.reason, r.outcome), (Progress::Confirmed, None, Some(Outcome::Handed)));
    }
    let d = accepted(&n, "by the end");
    n.end(&on(X), &d, Reason::AgentGone).unwrap();
    n.ended(&on(X), &turn(WORKER, 1, 7), Some(&d), Posts::Unknown).unwrap();
    assert_eq!(n.receipt(&d.message).unwrap().outcome, Some(Outcome::Ended));
}

#[test]
fn a_crash_after_acceptance_is_found_again_and_frees_the_queue() {
    // Robustness P1-2, architecture P2-2: after a restart nothing named the accepted
    // delivery, and next_for stayed silent for ever.
    let x = node(X);
    let first = accepted(&x, "first");
    let second = x.post(&on(X), &lead(), intent_main(), "second", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let x = x.reopen();
    assert_eq!(x.next(&worker()), None);
    let found = x.in_progress(&on(X));
    assert_eq!(found.iter().map(|p| (p.key.clone(), p.message_here)).collect::<Vec<_>>(), vec![(first.clone(), true)]);
    x.end(&on(X), &found[0].key, Reason::NotIssued).unwrap();
    assert_eq!(x.next(&worker()).unwrap().key.message, second);
    assert_eq!(x.in_progress(&on(X)), vec![]);
}

#[test]
fn a_receipt_outlives_its_message_and_ends_input_lost() {
    // Code review P2-2, robustness P2-1: when P was replaced without the input, its receipt
    // could not be found or ended.
    let h = node(H);
    let x = node(X);
    let g = node(G);
    let id = h.post(&Side::Project, &user(), intent_main(), "please check", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &workriver_store::Stream::PROJECT);
    let d = x.next(&worker()).unwrap().key;
    x.accept(&on(X), &d, &worker(), 1, Accept::Accepted).unwrap();
    g.post(&Side::Project, &manager(), project_main(), "the new page machine's", Routing::default(), AuthorTurn(None)).unwrap();
    x.take_p_whole(&g);
    assert!(x.read(|v| x.chat.full(v, &user(), id.clone())).is_err());
    let found = x.in_progress(&on(X));
    assert_eq!(found.iter().map(|p| (p.key.clone(), p.message_here)).collect::<Vec<_>>(), vec![(d.clone(), false)]);
    assert_eq!(x.next(&worker()), None, "it is still in progress until it is ended");
    x.end(&on(X), &d, Reason::InputLost).unwrap();
    let state: (String, String) = x.raw().query_row("SELECT progress, reason FROM chat_delivery WHERE message_id = ?1", [id.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(state, ("unconfirmed".into(), "input_lost".into()));
    assert_eq!(x.in_progress(&on(X)), vec![]);
}

#[test]
fn a_confirmed_delivery_whose_message_is_gone_ends_ended() {
    let h = node(H);
    let x = node(X);
    let g = node(G);
    h.post(&Side::Project, &user(), intent_main(), "please check", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &workriver_store::Stream::PROJECT);
    let d = x.next(&worker()).unwrap().key;
    x.accept(&on(X), &d, &worker(), 1, Accept::Accepted).unwrap();
    x.confirm(&on(X), &d, &turn(WORKER, 1, 2)).unwrap();
    g.post(&Side::Project, &manager(), project_main(), "replacement", Routing::default(), AuthorTurn(None)).unwrap();
    x.take_p_whole(&g);
    x.ended(&on(X), &turn(WORKER, 1, 2), Some(&d), Posts::Complete).unwrap();
    let outcome: String = x.raw().query_row("SELECT result FROM chat_delivery WHERE message_id = ?1", [d.message.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(outcome, "ended");
}

#[test]
fn a_turns_end_settles_only_the_delivery_it_names() {
    let n = node(X);
    let (_, a) = handed(&n, "a", 1);
    n.end(&on(X), &a, Reason::NoEcho).unwrap();
    let (_, b) = handed(&n, "b", 2);
    n.ended(&on(X), &turn(WORKER, 1, 2), Some(&a), Posts::Unknown).unwrap();
    assert_eq!(n.receipt(&b.message).unwrap().outcome, Some(Outcome::Handed));
    n.ended(&on(X), &turn(WORKER, 2, 2), Some(&b), Posts::Unknown).unwrap();
    assert_eq!(n.receipt(&b.message).unwrap().outcome, Some(Outcome::Handed));
    n.ended(&on(X), &turn(WORKER, 1, 2), None, Posts::Complete).unwrap();
    assert_eq!(n.receipt(&b.message).unwrap().outcome, Some(Outcome::Handed));
    n.ended(&on(X), &turn(WORKER, 1, 2), Some(&b), Posts::Unknown).unwrap();
    assert_eq!(n.receipt(&b.message).unwrap().outcome, Some(Outcome::Ended));
}

#[test]
fn a_post_of_the_turn_in_the_place_makes_it_answered_and_one_elsewhere_does_not() {
    // Code review P3-3: no test held the place of the answer.
    let n = node(X);
    let (root, a) = handed(&n, "a", 1);
    n.post(&on(X), &worker(), intent_main(), "elsewhere", Routing::default(), certain(WORKER, 1, 1)).unwrap();
    n.ended(&on(X), &turn(WORKER, 1, 1), Some(&a), Posts::Unknown).unwrap();
    assert_eq!(n.receipt(&a.message).unwrap().outcome, Some(Outcome::Ended), "only elsewhere: not an answer");
    n.post(&on(X), &worker(), in_thread(&root), "done", Routing::default(), certain(WORKER, 1, 1)).unwrap();
    assert_eq!(n.receipt(&a.message).unwrap().outcome, Some(Outcome::Answered), "late, and in the place");
    let (root, b) = handed(&n, "b", 2);
    n.post(&on(X), &worker(), in_thread(&root), "done", Routing::default(), certain(WORKER, 1, 2)).unwrap();
    n.ended(&on(X), &turn(WORKER, 1, 2), Some(&b), Posts::Unknown).unwrap();
    assert_eq!(n.receipt(&b.message).unwrap().outcome, Some(Outcome::Answered));
}

#[test]
fn no_visible_post_is_ended_and_never_not_answered_without_the_statement() {
    let n = node(X);
    let (_, a) = handed(&n, "a", 1);
    n.ended(&on(X), &turn(WORKER, 1, 1), Some(&a), Posts::Unknown).unwrap();
    n.ended(&on(X), &turn(WORKER, 1, 1), Some(&a), Posts::Complete).unwrap();
    assert_eq!(n.receipt(&a.message).unwrap().outcome, Some(Outcome::Ended));
    let (_, b) = handed(&n, "b", 2);
    n.ended(&on(X), &turn(WORKER, 1, 2), Some(&b), Posts::Complete).unwrap();
    assert_eq!(n.receipt(&b.message).unwrap().outcome, Some(Outcome::NotAnswered));
}

#[test]
fn the_end_may_come_before_the_confirmation() {
    let n = node(X);
    let root = n.make_task(&on(X), "t1", false).unwrap();
    let ask = n.post(&on(X), &lead(), in_thread(&root), "do it", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let d = key(&ask, WORKER);
    n.accept(&on(X), &d, &worker(), 1, Accept::Accepted).unwrap();
    n.post(&on(X), &worker(), in_thread(&root), "done quickly", Routing::default(), certain(WORKER, 1, 9)).unwrap();
    n.ended(&on(X), &turn(WORKER, 1, 9), Some(&d), Posts::Unknown).unwrap();
    let r = n.receipt(&ask).unwrap();
    assert_eq!((r.progress, r.turn, r.outcome), (Progress::Confirmed, Some(9), Some(Outcome::Answered)));
    n.confirm(&on(X), &d, &turn(WORKER, 1, 9)).unwrap();
    assert_eq!(n.receipt(&ask).unwrap().outcome, Some(Outcome::Answered));
}

#[test]
fn the_scope_is_asked_again_at_acceptance() {
    let n = node(X);
    let root = n.make_task(&on(X), "review", false).unwrap();
    let a = n.post(&Side::Project, &user(), intent_main(), "a look at the channel", to(REVIEWER, on(X)), AuthorTurn(None)).unwrap();
    let p = n.next(&blind(&root)).unwrap();
    assert_eq!((p.key.message.clone(), p.message.clone()), (a.clone(), None), "nothing of it reaches the agent");
    assert_eq!(n.accept(&on(X), &p.key, &blind(&root), 1, Accept::Accepted), Ok(Taken::NotAccepted(Reason::NotVisible)));
    let b = n.post(&on(X), &lead(), in_thread(&root), "the commit is abc", to(REVIEWER, on(X)), AuthorTurn(None)).unwrap();
    assert_eq!(n.next(&blind(&root)).unwrap().message.map(|m| m.id), Some(b));
}

#[test]
fn a_target_that_is_not_the_recipient_is_refused_and_a_role_resolves_to_its_holder() {
    let n = node(X);
    let a = n.post(&Side::Project, &user(), intent_main(), "for the worker", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    assert!(matches!(refused(n.accept(&on(X), &key(&a, WORKER), &lead(), 1, Accept::Accepted)), Refusal::Delivery(_)));
    let t = n.post(&Side::Project, &user(), intent_main(), "for the lead", to_lead(), AuthorTurn(None)).unwrap();
    let d = DeliveryKey { message: t.clone(), recipient: Recipient::Teamlead };
    assert!(matches!(refused(n.accept(&on(X), &d, &worker(), 1, Accept::Accepted)), Refusal::Delivery(_)));
    assert!(matches!(refused(n.accept(&on(X), &d, &other_lead(), 1, Accept::Accepted)), Refusal::Delivery(_)), "the lead of another intent");
    assert_eq!(n.next(&lead()).map(|p| p.key), Some(d.clone()));
    assert_eq!(n.accept(&on(X), &d, &lead(), 3, Accept::Accepted), Ok(Taken::Accepted));
    assert_eq!(n.receipt(&t).unwrap().target, Some((agent(LEAD), 3)));
}

#[test]
fn the_receipt_is_the_sides_the_message_names() {
    let n = node(X);
    let m = n.post(&on(X), &lead(), intent_main(), "please merge", to_manager(), AuthorTurn(None)).unwrap();
    let d = DeliveryKey { message: m.clone(), recipient: Recipient::Manager };
    assert_eq!(fault_kind(n.accept(&on(X), &d, &manager(), 1, Accept::Accepted)), workriver_unit::FaultKind::Refused);
    assert_eq!(n.receipt(&m), None);
    assert_eq!(n.accept(&Side::Project, &d, &manager(), 1, Accept::Accepted), Ok(Taken::Accepted));
}

#[test]
fn a_voided_message_is_not_accepted_and_a_void_comes_too_late_after_a_receipt() {
    let n = node(X);
    let a = n.post(&Side::Project, &user(), intent_main(), "never mind", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    n.write(&Side::Project, |u| n.chat.request_void(u, &user(), a.clone())).unwrap();
    assert!(n.full(&a).void_requested);
    assert_eq!(n.accept(&on(X), &key(&a, WORKER), &worker(), 1, Accept::Accepted), Ok(Taken::NotAccepted(Reason::Voided)));
    let b = n.post(&Side::Project, &user(), intent_main(), "go", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    n.accept(&on(X), &key(&b, WORKER), &worker(), 1, Accept::Accepted).unwrap();
    assert_eq!(refused(n.write(&Side::Project, |u| n.chat.request_void(u, &user(), b.clone()))), Refusal::NotVoidable);
    let c = n.post(&on(X), &lead(), intent_main(), "x", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    assert_eq!(refused(n.write(&Side::Project, |u| n.chat.request_void(u, &user(), c.clone()))), Refusal::NotVoidable);
    assert_eq!(refused(n.write(&Side::Project, |u| n.chat.request_void(u, &lead(), c.clone()))), Refusal::NotTheUser);
}

#[test]
fn inputs_come_first_by_ord_then_the_others() {
    let n = node(X);
    let lead_first = n.post(&on(X), &lead(), intent_main(), "lead 1", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let second = n.post(&Side::Project, &user(), intent_main(), "user ord 8", Routing { ord: Some(8), ..to(WORKER, on(X)) }, AuthorTurn(None)).unwrap();
    let first = n.post(&Side::Project, &manager(), intent_main(), "manager ord 5", Routing { ord: Some(5), ..to(WORKER, on(X)) }, AuthorTurn(None)).unwrap();
    let mut got = Vec::new();
    while let Some(p) = n.next(&worker()) {
        got.push(p.key.message.clone());
        n.accept(&on(X), &p.key, &worker(), 1, Accept::Accepted).unwrap();
        n.confirm(&on(X), &p.key, &turn(WORKER, 1, got.len() as u32)).unwrap();
    }
    assert_eq!(got, vec![first, second, lead_first]);
}

#[test]
fn between_channels_by_time_then_id_within_one_by_pos() {
    let n = node(X);
    let a = n.post(&on(X), &lead(), intent_main(), "a", to_manager(), AuthorTurn(None)).unwrap();
    let b = n.post(&on(X), &other_lead(), main_of(OTHER_INTENT), "b", to_manager(), AuthorTurn(None)).unwrap();
    let c = n.post(&on(X), &lead(), intent_main(), "c", to_manager(), AuthorTurn(None)).unwrap();
    assert_eq!((n.full(&a).pos, n.full(&b).pos), (Some(1), Some(1)));
    let mut heads = [(n.full(&a).created_at, a.clone()), (n.full(&b).created_at, b.clone())];
    heads.sort();
    let mut got = Vec::new();
    while let Some(p) = n.next(&manager()) {
        got.push(p.key.message.clone());
        n.accept(&Side::Project, &p.key, &manager(), 1, Accept::Accepted).unwrap();
        n.confirm(&Side::Project, &p.key, &turn(MANAGER, 1, got.len() as u32)).unwrap();
    }
    assert_eq!(got.len(), 3);
    assert_eq!(got[0], heads[0].1);
    assert!(got.iter().position(|g| *g == a) < got.iter().position(|g| *g == c));
}

#[test]
fn the_user_resends_their_own_message_once_after_a_final_unseen_delivery() {
    // Code review P2-5: nothing set resend_of.
    let n = node(X);
    let old = n.post(&Side::Project, &user(), intent_main(), "retry me", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let resend = |id: &MessageId, routing: Routing| n.write(&Side::Project, |u| n.chat.resend(u, &user(), id.clone(), Routing { ord: Some(n.next_ord()), ..routing.clone() }));
    assert!(matches!(refused(resend(&old, to(WORKER, on(X)))), Refusal::NotResendable(_)), "no receipt yet");
    let d = key(&old, WORKER);
    n.accept(&on(X), &d, &worker(), 1, Accept::Accepted).unwrap();
    assert!(matches!(refused(resend(&old, to(WORKER, on(X)))), Refusal::NotResendable(_)), "in progress");
    n.end(&on(X), &d, Reason::NoEcho).unwrap();
    assert!(matches!(refused(resend(&old, to(LEAD, on(X)))), Refusal::Routing(_)), "another recipient");
    assert_eq!(refused(n.write(&Side::Project, |u| n.chat.resend(u, &lead(), old.clone(), to(WORKER, on(X))))), Refusal::NotTheUser);
    let again = resend(&old, to(WORKER, on(X))).unwrap();
    let m = n.full(&again);
    assert_eq!((m.resend_of, m.text.as_str(), m.place, m.recipient), (Some(old.clone()), "retry me", intent_main(), Some(Recipient::Agent(agent(WORKER)))));
    assert!(matches!(refused(resend(&old, to(WORKER, on(X)))), Refusal::NotResendable(_)), "once per message");
    assert_eq!(n.receipt(&old).unwrap().reason, Some(Reason::NoEcho), "the original's receipt is not touched");
    // The resend is itself eligible under the same rules.
    let d2 = key(&again, WORKER);
    n.accept(&on(X), &d2, &worker(), 1, Accept::Accepted).unwrap();
    n.end(&on(X), &d2, Reason::AgentGone).unwrap();
    assert!(resend(&again, to(WORKER, on(X))).is_ok());
    // Not a message of an agent.
    let theirs = n.post(&on(X), &lead(), intent_main(), "x", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    n.accept(&on(X), &key(&theirs, WORKER), &worker(), 1, Accept::Accepted).unwrap();
    n.end(&on(X), &key(&theirs, WORKER), Reason::NotIssued).unwrap();
    assert!(matches!(refused(resend(&theirs, to(WORKER, on(X)))), Refusal::NotResendable(_)));
}
