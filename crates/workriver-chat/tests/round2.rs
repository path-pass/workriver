//! The findings of the review of the chat crate's first fix round, each as its test.

mod common;

use common::*;
use workriver_chat::*;
use workriver_store::Stream;
use workriver_store::rusqlite::params;
use workriver_unit::{FaultKind, Side};

/// X accepted an input; P was then replaced without it.
fn orphan() -> (Node, DeliveryKey) {
    let h = node(H);
    let x = node(X);
    let g = node(G);
    let input = h.post(&Side::Project, &user(), intent_main(), "lost", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &Stream::PROJECT);
    let d = key(&input, WORKER);
    assert_eq!(x.accept(&on(X), &d, &worker(), 1, Accept::Accepted), Ok(Taken::Accepted));
    g.post(&Side::Project, &manager(), project_main(), "replacement", Routing::default(), AuthorTurn(None)).unwrap();
    x.take_p_whole(&g);
    assert!(!x.in_progress(&on(X))[0].message_here);
    (x, d)
}

fn stored(x: &Node, d: &DeliveryKey) -> (String, Option<String>, Option<String>) {
    x.raw().query_row("SELECT progress, reason, result FROM chat_delivery WHERE message_id = ?1", [d.message.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap()
}

#[test]
fn p2_1_an_input_gone_with_p_ends_input_lost_on_every_path() {
    for event in ["confirm", "turn end", "no_echo", "reconciling"] {
        let (x, d) = orphan();
        let t = turn(WORKER, 1, 2);
        let _ = match event {
            "confirm" => x.confirm(&on(X), &d, &t),
            "turn end" => x.ended(&on(X), &t, Some(&d), Posts::Unknown),
            "no_echo" => x.end(&on(X), &d, Reason::NoEcho),
            _ => x.write(&on(X), |u| x.chat.reconciling(u, d.clone())),
        };
        assert_eq!(stored(&x, &d), ("unconfirmed".into(), Some("input_lost".into()), None), "after {event}");
        assert_eq!(x.in_progress(&on(X)), vec![], "after {event}");
        x.end(&on(X), &d, Reason::InputLost).unwrap();
        assert_eq!(stored(&x, &d).1.as_deref(), Some("input_lost"));
    }
}

#[test]
fn p2_2_a_resend_is_an_input_written_for_the_page_machines_side() {
    let h = node(H);
    let x = node(X);
    let first = h.post(&Side::Project, &user(), intent_main(), "please check", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    h.carry(&x, &Stream::PROJECT);
    let d = key(&first, WORKER);
    x.accept(&on(X), &d, &worker(), 1, Accept::Accepted).unwrap();
    x.end(&on(X), &d, Reason::NoEcho).unwrap();
    x.carry(&h, &Stream::machine(&mid(X)));
    assert!(matches!(refused(x.write(&on(X), |u| x.chat.resend(u, &user(), first.clone(), to(WORKER, on(X))))), Refusal::Routing(_)));
    let on_x = x.write(&on(X), |u| x.chat.resend(u, &user(), first.clone(), Routing { ord: Some(5), ..to(WORKER, on(X)) }));
    assert_eq!(fault_kind(on_x), FaultKind::Refused);
    h.write(&Side::Project, |u| h.chat.resend(u, &user(), first.clone(), Routing { ord: Some(2), ..to(WORKER, on(X)) })).unwrap();
}

#[test]
fn p2_3_a_message_placed_between_two_page_reads_is_not_shown_twice() {
    let n = node(X);
    for i in 1..=4 {
        n.post(&Side::Project, &user(), intent_main(), &format!("msg {i}"), to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    }
    let first = n.read(|v| n.chat.read(v, &user(), intent_main(), None, 2, hub())).unwrap();
    let texts = |p: &Page| p.messages.iter().map(|m| m.text.clone()).collect::<Vec<_>>();
    assert_eq!(texts(&first), ["msg 3", "msg 4"]);
    assert_eq!(n.order_arrived(&on(X), 4), 4);
    n.post(&on(X), &lead(), intent_main(), "newer, by the team", Routing::default(), AuthorTurn(None)).unwrap();
    let second = n.read(|v| n.chat.read(v, &user(), intent_main(), first.older.clone(), 2, hub())).unwrap();
    assert_eq!(texts(&second), ["msg 1", "msg 2"]);
    assert_eq!(second.older, None);
    // Placed only in part: the rest of the tail, then the placed history, once each.
    let n = node(X);
    n.post(&on(X), &lead(), intent_main(), "old", Routing::default(), AuthorTurn(None)).unwrap();
    for i in 1..=4 {
        n.post(&Side::Project, &user(), intent_main(), &format!("msg {i}"), to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    }
    let first = n.read(|v| n.chat.read(v, &user(), intent_main(), None, 1, hub())).unwrap();
    assert_eq!(texts(&first), ["msg 4"]);
    assert_eq!(n.order_arrived(&on(X), 2), 2);
    let mut seen = texts(&first);
    let mut before = first.older;
    while let Some(c) = before {
        let p = n.read(|v| n.chat.read(v, &user(), intent_main(), Some(c.clone()), 1, hub())).unwrap();
        seen.splice(0..0, texts(&p));
        before = p.older;
    }
    assert_eq!(seen, ["old", "msg 1", "msg 2", "msg 3", "msg 4"]);
}

#[test]
fn p2_4_between_channels_each_channels_own_head_is_compared() {
    let n = node(X);
    let c = n.raw();
    for (low, i, pos) in [(3, INTENT, 1), (2, OTHER_INTENT, 1), (1, INTENT, 2)] {
        let id = format!("0193a000-0000-7000-8000-{low:012x}");
        c.execute(
            "INSERT INTO message(id, owner, created_at, project_id, intent_id, author, kind, text, recipient, recipient_side)
             VALUES (?1, ?2, '2026-12-01T00:00:00.000Z', ?3, ?4, ?5, 'text', 'please review', 'manager', 'hub')",
            params![id, X, PROJECT, i, LEAD],
        )
        .unwrap();
        c.execute("INSERT INTO chat_order VALUES (?1, ?2, '2026-12-01T00:00:00.000Z', ?3, ?4, '', ?5, 0)", params![id, X, PROJECT, i, pos]).unwrap();
    }
    let mut got = Vec::new();
    while let Some(p) = n.next(&manager()) {
        got.push(p.key.message.as_str()[33..].to_string());
        n.accept(&Side::Project, &p.key, &manager(), 1, Accept::Accepted).unwrap();
        n.confirm(&Side::Project, &p.key, &turn(MANAGER, 1, got.len() as u32)).unwrap();
    }
    assert_eq!(got, ["002", "003", "001"], "the heads are 3 and 2; 2 is earlier; then A in pos order");
}

#[test]
fn p2_6_one_turn_binds_one_delivery() {
    let n = node(X);
    let t = turn(WORKER, 1, 7);
    let root = n.make_task(&on(X), "task", false).unwrap();
    let a = n.post(&on(X), &lead(), intent_main(), "first question", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let da = key(&a, WORKER);
    n.accept(&on(X), &da, &worker(), 1, Accept::Accepted).unwrap();
    n.confirm(&on(X), &da, &t).unwrap();
    n.ended(&on(X), &t, Some(&da), Posts::Unknown).unwrap();
    let b = n.post(&on(X), &lead(), in_thread(&root), "second question", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    let db = key(&b, WORKER);
    n.accept(&on(X), &db, &worker(), 1, Accept::Accepted).unwrap();
    assert!(matches!(refused(n.confirm(&on(X), &db, &t)), Refusal::Delivery(_)));
    n.ended(&on(X), &t, Some(&db), Posts::Complete).unwrap();
    assert_eq!(n.receipt(&b).unwrap().progress, Progress::Accepted, "a turn's end that is another delivery's binds nothing");
    assert_eq!(n.read(|v| n.chat.answer_place(v, &worker(), &t)).unwrap(), Some(intent_main()));
    // Two bindings already stored (written behind chat's rules): uncertain.
    n.raw().execute("UPDATE chat_delivery SET progress = 'confirmed', turn = 7, result = 'handed' WHERE message_id = ?1", [b.as_str()]).unwrap();
    assert_eq!(n.read(|v| n.chat.answer_place(v, &worker(), &t)).unwrap(), None);
}

#[test]
fn p2_7_a_receipt_written_by_another_side_does_not_hold_the_agent() {
    let n = node(X);
    let m = n.post(&Side::Project, &user(), intent_main(), "for X", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    n.raw()
        .execute(
            "INSERT INTO chat_delivery(message_id, recipient, owner, created_at, updated_at, agent_id, generation, progress)
             VALUES (?1, ?2, ?3, 'now', 'now', ?4, 1, 'accepted')",
            params![m.as_str(), format!("agent:{WORKER}"), G, WORKER],
        )
        .unwrap();
    assert_eq!(n.receipt(&m), None);
    assert_eq!(n.next(&worker()).map(|p| p.key.message), Some(m.clone()));
    assert_eq!(n.accept(&on(X), &key(&m, WORKER), &worker(), 1, Accept::Accepted), Ok(Taken::Accepted));
}

#[test]
fn p3_2_a_retry_for_a_message_gone_answers_its_receipt() {
    let (x, d) = orphan();
    assert!(matches!(x.accept(&on(X), &d, &worker(), 2, Accept::Accepted), Ok(Taken::Already(r)) if r.target == Some((agent(WORKER), 1))));
}

#[test]
fn p3_3_waiting_with_limit_zero_returns_nothing() {
    let n = node(X);
    n.post(&Side::Project, &user(), intent_main(), "job", to(WORKER, on(X)), AuthorTurn(None)).unwrap();
    assert_eq!(n.read(|v| n.chat.waiting(v, &on(X), Inputs::Open, None, 0)).unwrap(), vec![]);
    assert_eq!(n.read(|v| n.chat.waiting(v, &on(X), Inputs::Open, None, 1)).unwrap().len(), 1);
}

/// P2-5 at the interface: the head of 60,000 machine-stream messages waiting for one agent.
#[test]
fn p2_5_the_first_of_a_long_local_queue_is_handed_over_first() {
    for count in [60, 60_000] {
        let n = node(X);
        n.raw()
            .execute(
                "WITH RECURSIVE s(k) AS (SELECT 1 UNION ALL SELECT k + 1 FROM s WHERE k < ?1)
                 INSERT INTO message(id, owner, created_at, project_id, intent_id, author, kind, text, recipient, recipient_side)
                 SELECT printf('0193a000-0000-7000-8000-%012x', k + 4096), ?2, '2026-12-01T00:00:00.000Z', ?3, ?4, ?5, 'text', 'please check', 'agent:' || ?6, ?2 FROM s",
                params![count, X, PROJECT, INTENT, LEAD, WORKER],
            )
            .unwrap();
        n.raw().execute("INSERT INTO chat_order SELECT id, owner, created_at, project_id, intent_id, '', rowid, 0 FROM message", []).unwrap();
        let p = n.next_held(&worker()).unwrap();
        assert_eq!((p.key.message.as_str(), p.ord), ("0193a000-0000-7000-8000-000000001001", None));
    }
}
