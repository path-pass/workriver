//! A harness's requests as `inputs` records them (inputs.md 2.3; permissions.md X16, X19,
//! X9), through the real sidecar core over a real file with the fake harness, its frames
//! through the daemon's consumer (`node::daemon`): a request stated opens one row with its
//! card, settled once; a `hello` states the pending set again and adds only what is missing;
//! the requests of a start that is over are gone with it; a request of a start whose close is
//! accounted is not recorded.

mod node;

use node::daemon::*;
use serde_json::json;
use workriver::agents::Event;
use workriver::ids::AgentId;
use workriver::inputs;
use workriver_unit::Backend;

/// An approval row as the test reads it: request, generation, state, how it settled, card.
type Row = (i64, u32, String, Option<String>, String);

fn rows(t: &T) -> Vec<Row> {
    let raw = t.k.w.n.raw();
    let mut st = raw.prepare("SELECT request, generation, state, settled_how, card FROM approval ORDER BY request, generation").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap().map(Result::unwrap).collect()
}

/// The cards chat holds: (id, the record it shows, its recipient).
fn cards(t: &T) -> Vec<(String, String, Option<String>)> {
    let raw = t.k.w.n.raw();
    let mut st = raw.prepare("SELECT id, record_id, recipient FROM message WHERE record_kind = 'approval' ORDER BY id").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
}

fn waits(t: &T, a: &AgentId) -> bool {
    t.k.w.n.b.read(|v| inputs::pending_of(t.k.w.n.b, v, a)).unwrap()
}

fn ask(t: &T, req: u64) -> u64 {
    t.line(&t.x(), json!({"t": "request", "req": req, "turn": "h1", "kind": "command", "summary": "run it", "options": ["accept", "decline"]}));
    t.request(&t.x())
}

#[test]
fn a_request_stated_opens_one_row_with_its_card_and_its_settling_ends_it() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let seq = ask(&t, 7);
    let r = rows(&t);
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!((r[0].0 as u64, r[0].1, r[0].2.as_str(), r[0].3.as_deref()), (seq, 1, "pending", None));
    let c = cards(&t);
    assert_eq!(c.len(), 1, "one card, to the user");
    assert_eq!((&c[0].0, c[0].2.as_deref()), (&r[0].4, Some("human")));
    let id: String = t.k.w.n.raw().query_row("SELECT id FROM approval", [], |r| r.get(0)).unwrap();
    assert_eq!(c[0].1, id, "the card shows the request");
    assert!(waits(&t, &x), "the agent waits on the user");
    // The harness withdraws it (it ended with nobody answering).
    t.line(&x, json!({"t": "resolved", "req": 7}));
    let r = rows(&t);
    assert_eq!((r[0].2.as_str(), r[0].3.as_deref()), ("settled", Some("withdrawn")));
    assert!(!waits(&t, &x));
    assert_eq!(cards(&t).len(), 1, "settling posts nothing");
    t.no_failures();
}

#[test]
fn a_request_opened_while_the_connection_is_down_gets_its_row_at_the_next_hello_and_the_others_nothing_more() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let _ = ask(&t, 1);
    t.cut(&x);
    t.cars.borrow_mut().get_mut(&x).unwrap().r.harness(json!({"t": "request", "req": 2, "turn": "h1", "kind": "command", "summary": "and this", "options": ["accept"]}));
    t.run();
    assert_eq!(rows(&t).len(), 1, "nothing reaches the daemon while the connection is down");
    t.connect(&x);
    t.run();
    let r = rows(&t);
    assert_eq!(r.len(), 2, "the hello's pending set and the replay add the second only: {r:?}");
    assert!(r.iter().all(|r| r.2 == "pending"));
    assert_eq!(cards(&t).len(), 2, "one card each");
    t.no_failures();
}

#[test]
fn the_pending_set_a_hello_states_opens_what_no_replayed_frame_brings() {
    // The path of S1 alone: the replay carries nothing (the position is past the file's
    // head), and the request is opened from the hello's pending set, with its card.
    let t = up();
    let x = t.x();
    started(&t, "h1");
    t.cut(&x);
    t.cars.borrow_mut().get_mut(&x).unwrap().r.harness(json!({"t": "request", "req": 2, "turn": "h1", "kind": "command", "summary": "and this", "options": ["accept"]}));
    t.run();
    t.k.w.n.raw().execute("UPDATE agent_position SET seq = seq + 1000 WHERE agent_id = ?1", [x.as_str()]).unwrap();
    t.connect(&x);
    t.run();
    let r = rows(&t);
    assert_eq!((r.len(), r[0].2.as_str()), (1, "pending"), "{r:?}");
    assert_eq!(cards(&t).len(), 1);
    t.no_failures();
}

#[test]
fn x16_the_requests_of_a_start_that_died_are_gone_at_the_next_start() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let _ = ask(&t, 1);
    t.held.borrow_mut().clear();
    t.kill(&x);
    t.tell(Event::Changed);
    t.run();
    assert_eq!(rows(&t)[0].2, "pending", "nobody settles it at the death");
    t.ag().resume(&t.crew.team.tl, &x).expect("the agent resumes");
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.agent(&x).generation, 2);
    let r = rows(&t);
    assert_eq!((r[0].2.as_str(), r[0].3.as_deref()), ("settled", Some("gone")));
    assert!(!waits(&t, &x));
    t.no_failures();
}

#[test]
fn x16_a_close_accounted_leaves_no_request_pending_and_a_late_request_of_that_start_is_not_recorded() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let seq = ask(&t, 1);
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run();
    assert!(t.agent(&x).accounted(), "the close's outcome is recorded");
    let r = rows(&t);
    assert_eq!((r.len(), r[0].2.as_str(), r[0].3.as_deref()), (1, "settled", Some("gone")));
    // A request of that start arrives after its close is accounted: dropped, not a fault.
    let pending = workriver_sidecar::protocol::Pending {
        request: seq + 10,
        turn: 1,
        kind: "command".into(),
        summary: "late".into(),
        why: None,
        why_kind: None,
        source: None,
        options: Some(vec![workriver_sidecar::protocol::Choice { id: "accept".into(), label: None }]),
        form: None,
    };
    let frame = workriver_sidecar::protocol::ToDaemon::PendingAdded(workriver_sidecar::protocol::Added { seq: seq + 10, pending });
    let conn = t.consumer.borrow().bound(&x).expect("the sidecar is bound still after its close").0;
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Frame { conn, frame });
    assert!(h.failures.is_empty(), "{:?}", h.failures);
    assert_eq!(rows(&t).len(), 1, "no row for a request of a start that is over");
    assert!(!waits(&t, &x));
    t.no_failures();
}

#[test]
fn x16_a_close_of_a_dead_start_accounted_by_its_sweep_leaves_no_request_pending() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let _ = ask(&t, 1);
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run();
    assert!(t.agent(&x).accounted(), "the sweep accounts for the close");
    let r = rows(&t);
    assert_eq!((r[0].2.as_str(), r[0].3.as_deref()), ("settled", Some("gone")), "no sidecar settled it: the close did");
    assert!(!waits(&t, &x));
    t.no_failures();
}
