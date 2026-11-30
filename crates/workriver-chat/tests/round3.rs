//! The findings of the review of the chat crate's second fix round, each as its test.

mod common;

use common::*;
use workriver_chat::*;
use workriver_store::Stream;
use workriver_store::rusqlite::params;
use workriver_unit::Side;

/// Two messages of the team for the manager in one channel, made in one millisecond and
/// placed across a clock tick: `pos` alone decides.
#[test]
fn p2_1_within_a_channel_the_order_is_pos_and_nothing_else() {
    let n = node(X);
    let c = n.raw();
    for (suffix, pos, placed_at) in [(3, 1, "00.000"), (1, 2, "00.001")] {
        let id = format!("0193a000-0000-7000-8000-{suffix:012x}");
        c.execute(
            "INSERT INTO message(id, owner, created_at, project_id, intent_id, author, kind, text, recipient, recipient_side)
             VALUES (?1, ?2, '2026-12-01T00:00:00.000Z', ?3, ?4, ?5, 'text', 'q', 'manager', 'hub')",
            params![id, X, PROJECT, INTENT, LEAD],
        )
        .unwrap();
        c.execute("INSERT INTO chat_order VALUES (?1, ?2, ?3, ?4, ?5, '', ?6, 0)", params![id, X, format!("2026-12-01T00:00:{placed_at}Z"), PROJECT, INTENT, pos]).unwrap();
    }
    assert!(n.next(&manager()).unwrap().key.message.as_str().ends_with("003"), "pos 2 returned first");
}

/// The same with real posts: two in one unit, many times, each handed over in its order.
#[test]
fn p2_1_real_posts_are_handed_over_in_their_order() {
    let n = node(X);
    for k in 0..300 {
        let (a, b) = n
            .write(&on(X), |u| {
                let post = |u: &mut U<'_>| n.chat.post(u, &lead(), intent_main(), "for the worker", to(WORKER, on(X)), AuthorTurn(None), None);
                Ok((post(u)?, post(u)?))
            })
            .unwrap();
        assert_eq!(n.next(&worker()).unwrap().key.message, a, "pair {k} handed over in reverse");
        for id in [a, b] {
            n.accept(&on(X), &key(&id, WORKER), &worker(), 1, Accept::NotAccepted(Reason::AgentClosed)).unwrap();
        }
    }
}

#[test]
fn p2_2_a_confirmed_delivery_whose_message_left_p_keeps_its_turn() {
    let h = node(H);
    let x = node(X);
    let g = node(G);
    let a = h.post(&Side::Project, &user(), intent_main(), "first", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &Stream::PROJECT);
    let (da, t) = (key(&a, WORKER), turn(WORKER, 1, 7));
    x.accept(&on(X), &da, &worker(), 1, Accept::Accepted).unwrap();
    x.confirm(&on(X), &da, &t).unwrap();
    g.post(&Side::Project, &manager(), project_main(), "replacement", Routing::default(), AuthorTurn(None)).unwrap();
    x.take_p_whole(&g);
    let b = x.post(&on(X), &lead(), intent_main(), "second", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let db = key(&b, WORKER);
    x.accept(&on(X), &db, &worker(), 1, Accept::Accepted).unwrap();
    assert!(matches!(refused(x.confirm(&on(X), &db, &t)), Refusal::Delivery(_)));
    let count: i64 = x.raw().query_row("SELECT count(*) FROM chat_delivery WHERE turn = 7 AND progress = 'confirmed'", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 1);
    assert_eq!(x.read(|v| x.chat.answer_place(v, &worker(), &t)).unwrap(), None, "its message is gone: no place to answer in");
}

#[test]
fn p2_3_two_stored_bindings_block_a_third() {
    let n = node(X);
    let t = turn(WORKER, 1, 7);
    for i in 0..3 {
        let a = n.post(&on(X), &lead(), intent_main(), "q", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
        let d = key(&a, WORKER);
        n.write(&on(X), |u| {
            // Accepted directly in the unit, as a runtime would after the others ended.
            n.chat.accept(u, d.clone(), Some(Target { scope: &worker(), generation: 1 }), Accept::Accepted, Inputs::Open)
        })
        .unwrap();
        match i {
            0 => n.confirm(&on(X), &d, &t).unwrap(),
            1 => {
                n.raw().execute("UPDATE chat_delivery SET progress = 'confirmed', turn = 7, result = 'handed' WHERE message_id = ?1", [a.as_str()]).unwrap();
            }
            _ => assert!(matches!(refused(n.confirm(&on(X), &d, &t)), Refusal::Delivery(_)), "a third delivery bound"),
        }
    }
}

#[test]
fn p2_4_a_role_message_of_another_intent_is_never_a_candidate() {
    let n = node(X);
    n.post(&on(X), &other_lead(), main_of(OTHER_INTENT), "for the other lead", Routing { recipient: Some(Recipient::Teamlead), side: Some(on(X)), ord: None }, AuthorTurn(None)).unwrap();
    let direct = n.post(&on(X), &other_lead(), main_of(OTHER_INTENT), "direct address", to(LEAD, on(X)), AuthorTurn(None)).unwrap();
    assert_eq!(n.next(&lead()).unwrap().key.message, direct);
}

#[test]
fn p3_3_an_invalid_end_reason_still_ends_an_orphan() {
    let h = node(H);
    let x = node(X);
    let g = node(G);
    let a = h.post(&Side::Project, &user(), intent_main(), "first", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &Stream::PROJECT);
    let d = key(&a, WORKER);
    x.accept(&on(X), &d, &worker(), 1, Accept::Accepted).unwrap();
    g.post(&Side::Project, &manager(), project_main(), "replacement", Routing::default(), AuthorTurn(None)).unwrap();
    x.take_p_whole(&g);
    let _ = x.end(&on(X), &d, Reason::Voided);
    assert_eq!(x.in_progress(&on(X)), vec![]);
}

#[test]
fn p3_4_the_largest_stored_position_is_read() {
    let n = node(X);
    n.post(&on(X), &lead(), intent_main(), "only", Routing::default(), AuthorTurn(None)).unwrap();
    n.raw().execute("UPDATE chat_order SET pos = ?1", [i64::MAX]).unwrap();
    assert_eq!(n.page(&user(), intent_main()).messages.len(), 1);
}
