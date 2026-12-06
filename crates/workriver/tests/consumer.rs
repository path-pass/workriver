//! The daemon's consumer over the real delivery module, `agents`' rows and chat, with the
//! real sidecar core over a real file (the fake harness) in each sidecar's place: the frames
//! go both ways as the daemon's queue and its connections would carry them.
//!
//! A table with one case per row of delivery.md 5.1 that a frame drives (frame → entry →
//! row); one test per kind from its post to its end; the daemon's restart and a sidecar's
//! death in the middle; a held frame that waits for a stream; a superseded connection.

mod node;

use node::daemon::*;

use std::collections::HashMap;

use node::deliver::thing;
use serde_json::{Value, json};
use workriver::access::Role;
use workriver::agents::{self, AgentState, Event};
use workriver::delivery::{self, Order, Reason, State};
use workriver::ids::{AgentId, ThingId};
use workriver_chat::{Recipient, Who};
use workriver_sidecar::core::Input;
use workriver_sidecar::protocol::{self as p, Decoded, ToDaemon};
use workriver_unit::Backend;

// ---- frame → entry → row: one case per row of delivery.md 5.1 ------------------------------

#[test]
fn row_11_an_echo_makes_a_message_taken_in_its_turn() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    assert_eq!(t.state(&m).0, State::Taken);
    assert_eq!(t.row(&m).taken_in, Some(1));
    assert_eq!(t.agent(&t.x()).state, AgentState::Working, "the same frame says the agent works");
    t.no_failures();
}

#[test]
fn row_21_used_in_the_echoed_turn_is_effect() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    t.line(&t.x(), json!({"t": "output", "turn": "h1", "text": "ok"}));
    assert_eq!(t.state(&m).0, State::Effect);
    t.no_failures();
}

#[test]
fn row_22_a_turn_that_finished_without_used_is_no_effect_no_output() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(t.state(&m), (State::NoEffect, Some(Reason::NoOutput)));
    assert_eq!(t.agent(&t.x()).state, AgentState::Idle, "the turn's end makes the agent idle");
    t.no_failures();
}

#[test]
fn row_14_a_refused_message_is_no_effect_refused() {
    let t = up();
    let m = message(&t, "one");
    t.line(&t.x(), json!({"t": "refused", "id": t.row(&m).action(), "error": "no"}));
    assert_eq!(t.state(&m), (State::NoEffect, Some(Reason::Refused)));
    t.no_failures();
}

#[test]
fn row_13_an_answer_the_harness_took_is_effect() {
    let t = up();
    started(&t, "h1");
    // The harness's id (7) is not the adapter's number of the request (1): the proof names
    // the number.
    t.line(&t.x(), json!({"t": "request", "req": 7, "turn": "h1", "kind": "command", "options": ["accept", "decline"]}));
    let seq = t.request(&t.x());
    let a = t.order(&t.x(), 1, Order::Answer { request: seq, card: t.card() });
    assert_eq!(t.state(&a).0, State::Handed);
    t.line(&t.x(), json!({"t": "proved", "instance": 1}));
    assert_eq!(t.state(&a).0, State::Effect);
    t.no_failures();
}

#[test]
fn row_9_a_request_that_settled_makes_the_answer_that_waits_for_it_moot() {
    let t = up();
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "request", "req": 1, "turn": "h1", "kind": "command", "options": ["accept", "decline"]}));
    let seq = t.request(&t.x());
    // The connection is gone: the answer arrives and waits.
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    {
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(&t.x()).unwrap();
        car.conn = None;
        car.reconnects = false;
        car.r.step(Input::Disconnected);
        // The harness settles the request by itself meanwhile.
        car.r.harness(json!({"t": "resolved", "req": 1}));
    }
    t.tell(Event::Disconnected { conn });
    let a = t.order(&t.x(), 1, Order::Answer { request: seq, card: t.card() });
    assert_eq!(t.state(&a).0, State::Waiting);
    // It says `hello` again; its `pending_settled` comes from the position.
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = true;
    t.run();
    assert_eq!(t.state(&a), (State::Moot, Some(Reason::RequestEnded)));
    t.no_failures();
}

#[test]
fn row_9_an_answer_to_a_request_not_open_waits_until_its_generation_ends() {
    let t = up();
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "request", "req": 1, "turn": "h1", "kind": "command", "options": ["accept", "decline"]}));
    let seq = t.request(&t.x());
    t.line(&t.x(), json!({"t": "resolved", "req": 1}));
    let a = t.order(&t.x(), 1, Order::Answer { request: seq, card: t.card() });
    assert_eq!(t.state(&a).0, State::Waiting, "its request is not open: no take hands it (B1)");
    t.kill(&t.x());
    assert_eq!(t.state(&a), (State::Moot, Some(Reason::RequestEnded)), "the harness of its generation is gone");
    t.no_failures();
}

#[test]
fn row_11_and_21_a_stop_interrupts_its_turn_and_is_effect() {
    let t = up();
    started(&t, "h1");
    assert_eq!(t.agent(&t.x()).turn, 1);
    let tl = &t.crew.team.tl;
    let (stopping, more) = t.ag().stop_turn(tl, &t.x(), 1, 1).unwrap();
    assert!(matches!(stopping, agents::Stopping::Waits(_)), "{stopping:?}");
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.run();
    let s = t.k.w.n.b.read(|v| {
        let mut st = v.conn().prepare("SELECT thing_id FROM delivery WHERE kind = 'stop'").unwrap();
        let s: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        Ok::<_, workriver_unit::Fault>(s)
    });
    let s = ThingId::parse(&s.unwrap()[0]).unwrap();
    t.line(&t.x(), json!({"t": "interrupted", "turn": "h1"}));
    assert_eq!(t.state(&s).0, State::Taken, "the interrupt was written");
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    assert_eq!(t.state(&s).0, State::Effect);
    t.no_failures();
}

#[test]
fn row_13_a_close_ends_by_closed_and_closes_the_row() {
    let t = up();
    let (accepted, more) = t.ag().close(&t.crew.team.tl, &t.x(), 1).unwrap();
    assert_eq!(accepted, agents::CloseAccepted::Waits);
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.run();
    let raw = t.k.w.n.raw();
    let c: String = raw.query_row("SELECT thing_id FROM delivery WHERE kind = 'close'", [], |r| r.get(0)).unwrap();
    assert_eq!(t.state(&ThingId::parse(&c).unwrap()).0, State::Effect);
    let a = t.agent(&t.x());
    assert_eq!(a.state, AgentState::Closed);
    assert!(a.accounted(), "the close's outcome is recorded");
    t.no_failures();
}

#[test]
fn row_16_and_9_a_message_waiting_when_a_close_arrives_is_moot_agent_closed() {
    let t = up();
    let first = message(&t, "one");
    let second = t.post(t.lead(), &t.x(), "two");
    assert_eq!(t.state(&second).0, State::Waiting, "one message at a time");
    let (_, more) = t.ag().close(&t.crew.team.tl, &t.x(), 1).unwrap();
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.run();
    assert_eq!(t.state(&second), (State::Moot, Some(Reason::AgentClosed)));
    assert!(matches!(t.state(&first).0, State::Unknown | State::NoEffect | State::Moot), "{:?}", t.state(&first));
    t.no_failures();
}

#[test]
fn a_frame_below_the_position_changes_nothing_and_the_position_moves_with_each_entry() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    let (g, at) = t.position(&t.x()).expect("a position");
    assert_eq!(g, 1);
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    let (_, after) = t.position(&t.x()).unwrap();
    assert!(after > at, "the echo's event moved the position: {at} → {after}");
    // The same frames again (a sidecar that sends from an earlier position): nothing moves.
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    let again: Vec<ToDaemon> = t.rig(&t.x(), |r| r.sent.iter().filter(|f| f.seq().is_some()).cloned().collect());
    for f in again {
        t.tell(Event::Frame { conn, frame: Decoded::Known(f) });
    }
    t.run();
    assert_eq!(t.state(&m).0, State::Taken);
    assert_eq!(t.position(&t.x()).unwrap().1, after);
    t.no_failures();
}

#[test]
fn a_frame_of_a_superseded_connection_changes_nothing() {
    let t = up();
    let old = t.consumer.borrow().bound(&t.x()).unwrap().0;
    // The sidecar connects again: the new connection takes the binding.
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().r.step(Input::Disconnected);
    t.connect(&t.x());
    t.run();
    let new = t.consumer.borrow().bound(&t.x()).unwrap().0;
    assert_ne!(old, new);
    let m = message(&t, "one");
    let action = t.row(&m).action();
    t.tell(Event::Frame { conn: old, frame: Decoded::Known(ToDaemon::Outcome { seq: 10_000, action, how: p::How::Refused, again: false }) });
    t.run();
    assert_eq!(t.state(&m).0, State::Handed, "a frame of the old connection is no report");
    assert_eq!(t.consumer.borrow().bound(&t.x()).unwrap().0, new);
}

#[test]
fn an_unknown_frame_moves_the_position_only() {
    let t = up();
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    let at = t.position(&t.x()).map_or(0, |p| p.1);
    t.tell(Event::Frame { conn, frame: Decoded::Unknown { method: Some("later".into()), seq: Some(at + 1) } });
    t.run();
    assert_eq!(t.position(&t.x()), Some((1, at + 1)));
    t.no_failures();
}

// ---- one test per kind, from its post to its end -----------------------------------------

#[test]
fn a_message_from_its_post_to_effect() {
    let t = up();
    let m = message(&t, "do the thing");
    let written = t.rig(&t.x(), |r| r.written.iter().find(|(v, _)| v["t"] == "prompt").map(|(v, _)| v["text"].as_str().unwrap().to_string())).unwrap();
    assert!(written.ends_with("do the thing"), "{written}");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    t.line(&t.x(), json!({"t": "output", "turn": "h1", "text": "done"}));
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(t.state(&m).0, State::Effect);
    // The next message goes once the first is taken.
    let n = message(&t, "and the next");
    assert_eq!(t.state(&n).0, State::Handed);
    t.no_failures();
}

#[test]
fn messages_wait_while_one_is_in_progress_and_more_hands_the_next() {
    let t = up();
    let first = message(&t, "one");
    let second = t.post(t.lead(), &t.x(), "two");
    assert_eq!(t.state(&second).0, State::Waiting);
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&first).action(), "turn": "h1"}));
    t.line(&t.x(), json!({"t": "output", "turn": "h1", "text": "ok"}));
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!(t.state(&first).0, State::Effect);
    assert_eq!(t.state(&second).0, State::Handed, "the sidecar's next take hands the second");
    t.no_failures();
}

// ---- restart and reconnect in the middle -------------------------------------------------

#[test]
fn the_daemon_restarts_while_the_sidecar_lives_and_the_message_is_not_written_twice() {
    let t = up();
    let m = message(&t, "one");
    t.restart();
    assert!(t.consumer.borrow().bound(&t.x()).is_some(), "the sidecar bound the new daemon");
    let action = t.row(&m).action();
    assert_eq!(t.rig(&t.x(), |r| r.prompt_writes(&action)), 1, "owed again, never written twice");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": action, "turn": "h1"}));
    t.line(&t.x(), json!({"t": "output", "turn": "h1", "text": "ok"}));
    assert_eq!(t.state(&m).0, State::Effect);
    t.no_failures();
}

#[test]
fn frames_sent_while_the_daemon_was_down_are_applied_from_the_position() {
    let t = up();
    let m = message(&t, "one");
    // The daemon is gone; the harness goes on.
    {
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(&t.x()).unwrap();
        car.conn = None;
        car.reconnects = false;
        car.r.step(Input::Disconnected);
        let action = t.row(&m).action();
        car.r.harness(json!({"t": "started", "turn": "h1"}));
        car.r.harness(json!({"t": "echo", "id": action, "turn": "h1"}));
        car.r.harness(json!({"t": "output", "turn": "h1", "text": "ok"}));
    }
    t.m.out.lock().unwrap().clear();
    t.begin();
    t.run();
    assert_eq!(t.state(&m).0, State::Handed, "nothing is known before the sidecar binds");
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = true;
    t.run();
    assert_eq!(t.state(&m).0, State::Effect, "the events above the position are sent and applied");
    t.no_failures();
}

#[test]
fn the_sidecar_dies_with_a_message_written_and_echoed_its_file_decides() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    t.kill(&t.x());
    assert_eq!(t.agent(&t.x()).state, AgentState::Stopped);
    assert_eq!(t.state(&m).0, State::Unknown, "the echo and no used: not knowable (row 23)");
    t.no_failures();
}

#[test]
fn the_sidecar_dies_with_frames_it_never_sent_and_they_are_read_from_its_file() {
    let t = up();
    let m = message(&t, "one");
    {
        // The daemon's connection is gone first; the harness goes on, then the sidecar dies.
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(&t.x()).unwrap();
        car.reconnects = false;
        car.r.step(Input::Disconnected);
        let action = t.row(&m).action();
        car.r.harness(json!({"t": "started", "turn": "h1"}));
        car.r.harness(json!({"t": "echo", "id": action, "turn": "h1"}));
        car.r.harness(json!({"t": "output", "turn": "h1", "text": "ok"}));
    }
    t.kill(&t.x());
    assert_eq!(t.state(&m).0, State::Effect, "the notices above the position were applied (5.2 step 1)");
    t.no_failures();
}

#[test]
fn a_message_never_written_goes_back_to_waiting_when_its_generation_dies() {
    let t = up();
    // Hand it, but the sidecar dies before the ask arrives.
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = false;
    let m = t.k.post(t.crew, t.lead(), Recipient::Agent(t.x()), "one");
    let m = thing(&m);
    // The arrival and the take happen; the ask is published to a sidecar that is killed now.
    t.kill(&t.x());
    let (s, _) = t.state(&m);
    assert!(matches!(s, State::Waiting | State::Handed), "{s:?}");
    t.run();
    assert_eq!(t.state(&m).0, State::Waiting, "no mark in a readable file: back to waiting (row 17, B4)");
    t.no_failures();
}

#[test]
fn both_die_the_daemon_and_the_sidecar_and_the_new_daemon_settles_the_dead_generation() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    {
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(&t.x()).unwrap();
        car.gone = true;
        car.conn = None;
    }
    t.m.dead.lock().unwrap().insert((t.x(), 1));
    t.m.out.lock().unwrap().clear();
    t.begin();
    t.run();
    assert_eq!(t.agent(&t.x()).state, AgentState::Stopped);
    assert_eq!(t.state(&m).0, State::Unknown);
    t.no_failures();
}

#[test]
fn a_close_of_a_generation_that_died_is_the_daemons_and_ends_when_swept() {
    let t = up();
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = false;
    t.kill(&t.x());
    let (accepted, more) = t.ag().close(&t.crew.team.tl, &t.x(), 1).unwrap();
    assert_eq!(accepted, agents::CloseAccepted::Waits);
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.tell(Event::Look { agent: t.x() });
    t.run();
    let raw = t.k.w.n.raw();
    let c: String = raw.query_row("SELECT thing_id FROM delivery WHERE kind = 'close'", [], |r| r.get(0)).unwrap();
    assert_eq!(t.state(&ThingId::parse(&c).unwrap()).0, State::Effect, "row 18 then 18a");
    let a = t.agent(&t.x());
    assert_eq!(a.state, AgentState::Closed);
    assert!(a.accounted());
    t.no_failures();
}

#[test]
fn a_deadline_of_an_agent_with_no_sidecar_observes_it() {
    let t = up();
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = false;
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().conn = None;
    t.tell(Event::Disconnected { conn });
    t.run();
    assert_eq!(t.agent(&t.x()).state, AgentState::Lost, "not known: lost");
    t.m.dead.lock().unwrap().insert((t.x(), 1));
    t.deadline(&t.x());
    assert_eq!(t.agent(&t.x()).state, AgentState::Stopped);
    t.no_failures();
}

#[test]
fn a_frame_whose_entry_waits_for_a_stream_is_held_with_those_after_it_until_the_store_changes() {
    let t = up();
    let y = t.crew.y.id.clone();
    let m = t.post(Who::Agent { id: y.clone(), role: Role::Worker }, &t.x(), "from y");
    assert_eq!(t.state(&m).0, State::Handed);
    // The sender's row is not here: the stream that brings it is behind (data.md 5.5).
    let raw = t.k.w.n.raw();
    raw.execute_batch("CREATE TABLE IF NOT EXISTS stand_away AS SELECT * FROM agent WHERE 0").unwrap();
    raw.execute("INSERT INTO stand_away SELECT * FROM agent WHERE id = ?1", [y.as_str()]).unwrap();
    raw.execute("DELETE FROM agent WHERE id = ?1", [y.as_str()]).unwrap();
    let at = t.position(&t.x());
    let before = t.agent(&t.x());
    // Refused: its notice to the sender cannot be written yet, so the entry rolls back.
    t.line(&t.x(), json!({"t": "refused", "id": t.row(&m).action(), "error": "no"}));
    let held = t.consumer.borrow().held(&t.x());
    assert!(held >= 1);
    assert_eq!(t.state(&m).0, State::Handed);
    assert_eq!(t.position(&t.x()), at, "the position did not move");
    // A frame after it waits behind it, what it says of the agent too.
    started(&t, "h1");
    assert!(t.consumer.borrow().held(&t.x()) > held);
    let during = t.agent(&t.x());
    assert_eq!((during.state, during.turn), (before.state, before.turn), "nothing of a held frame is applied");
    // The row comes; the store's notice runs a pass, which applies them in order.
    raw.execute("INSERT INTO agent SELECT * FROM stand_away WHERE id = ?1", [y.as_str()]).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.consumer.borrow().held(&t.x()), 0);
    assert_eq!(t.state(&m), (State::NoEffect, Some(Reason::Refused)));
    let after = t.agent(&t.x());
    assert_eq!((after.state, after.turn), (AgentState::Working, before.turn + 1), "the turn's end, then the next turn, in order");
    assert!(t.position(&t.x()).unwrap().1 > at.unwrap().1);
    t.no_failures();
}

// ---- random histories through the consumer -----------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// One delivery row as the store holds it, read behind the module's back.
#[derive(Clone, Debug, PartialEq)]
struct Snap {
    kind: delivery::Kind,
    state: State,
    agent: Option<String>,
    generation: Option<u32>,
    turn: Option<u32>,
    request: Option<i64>,
    handed_to: Option<u32>,
}

fn snapshot(t: &T) -> std::collections::BTreeMap<(String, String), Snap> {
    let raw = t.k.w.n.raw();
    let mut st = raw.prepare("SELECT thing_id, owner, kind, state, agent_id, generation, turn, request, handed_to FROM delivery").unwrap();
    st.query_map([], |r| {
        Ok((
            (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
            Snap {
                kind: delivery::Kind::from_code(&r.get::<_, String>(2)?).unwrap(),
                state: State::from_code(&r.get::<_, String>(3)?).unwrap(),
                agent: r.get(4)?,
                generation: r.get(5)?,
                turn: r.get(6)?,
                request: r.get(7)?,
                handed_to: r.get(8)?,
            },
        ))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// The object a delivery's exclusion is about (B1): a message's agent; an answer's request,
/// a stop's turn, a close's generation, each of its agent.
type Object = (Option<String>, delivery::Kind, Option<u32>, Option<u32>, Option<i64>);

fn is_end(s: State) -> bool {
    matches!(s, State::Effect | State::NoEffect | State::Unknown | State::TakenBack | State::Moot)
}

fn in_progress(s: State) -> bool {
    matches!(s, State::Handed | State::Taken)
}

/// What the test plays of one agent's harness.
#[derive(Default)]
struct Play {
    /// The harness turn running, by its name's number.
    turn: u32,
    running: bool,
    /// Requests the harness opened and did not settle: (its id, the sidecar's `seq`).
    open: Vec<(u64, u64)>,
    req: u64,
}

struct History {
    t: T,
    rng: Rng,
    checked: usize,
    doc: Vec<node::doc::DocRow>,
    play: HashMap<(AgentId, u32), Play>,
    before: std::collections::BTreeMap<(String, String), Snap>,
    log: Vec<String>,
}

impl History {
    fn agents(&self) -> Vec<AgentId> {
        vec![self.t.crew.x.id.clone(), self.t.crew.y.id.clone()]
    }

    fn live(&self, a: &AgentId) -> Option<u32> {
        self.t.cars.borrow().get(a).filter(|c| !c.gone && c.r.exited.is_none()).map(|c| c.g)
    }

    fn line(&mut self, a: &AgentId, v: Value) {
        self.log.push(format!("{a}: {v}"));
        self.t.line(a, v);
    }

    fn step(&mut self) {
        let agents = self.agents();
        let a = agents[self.rng.below(agents.len())].clone();
        let t = &self.t;
        match self.rng.below(18) {
            0..=2 => {
                self.log.push(format!("post to {a}"));
                t.post(t.lead(), &a, "work");
            }
            3..=10 => {
                let Some(g) = self.live(&a) else { return };
                let p = self.play.entry((a.clone(), g)).or_default();
                let unechoed: Vec<String> = t.rig(&a, |r| {
                    r.written.iter().filter(|(v, _)| v["t"] == "prompt").map(|(v, _)| v["id"].as_str().unwrap().to_string()).filter(|id| !r.sent.iter().any(|f| matches!(f, ToDaemon::Outcome { action, .. } if action == id))).collect()
                });
                let turn = |p: &Play| format!("h{}", p.turn);
                let v = match self.rng.below(8) {
                    // The harness takes the first prompt written: a turn, then its echo.
                    0 | 1 if !unechoed.is_empty() => {
                        if !p.running {
                            p.turn += 1;
                            p.running = true;
                            let v = json!({"t": "started", "turn": turn(p)});
                            self.line(&a, v);
                        }
                        let p = self.play.get_mut(&(a.clone(), g)).unwrap();
                        json!({"t": "echo", "id": unechoed[0], "turn": turn(p)})
                    }
                    0 if !p.running => {
                        p.turn += 1;
                        p.running = true;
                        json!({"t": "started", "turn": turn(p)})
                    }
                    2 if p.running => json!({"t": "output", "turn": turn(p), "text": "ok"}),
                    3 | 4 if p.running => {
                        p.running = false;
                        p.open.clear();
                        let how = if self.rng.chance(70) { "completed" } else { "interrupted" };
                        json!({"t": "ended", "turn": turn(p), "how": how})
                    }
                    5 if !unechoed.is_empty() => json!({"t": "refused", "id": unechoed[0], "error": "no"}),
                    6 if p.running => {
                        p.req += 1;
                        // Its ids are not the adapter's numbers, which are the place among
                        // the request lines of the generation (`p.req`).
                        let (req, h) = (p.req + 100, turn(p));
                        let v = json!({"t": "request", "req": req, "turn": h, "kind": "command", "options": ["accept", "decline"]});
                        self.line(&a, v);
                        let seq = self.t.request(&a);
                        self.play.get_mut(&(a.clone(), g)).unwrap().open.push((req, seq));
                        return;
                    }
                    7 if !p.open.is_empty() => {
                        // A proof also of a request no answer was written to: the request's
                        // number is its place among the request lines given (`req - 100`).
                        let (req, _) = p.open.remove(0);
                        if self.rng.chance(50) { json!({"t": "proved", "instance": req - 100}) } else { json!({"t": "resolved", "req": req}) }
                    }
                    _ => return,
                };
                self.line(&a, v);
            }
            11 => {
                // An answer to an open request, as `inputs` arrives it.
                let Some(g) = self.live(&a) else { return };
                let Some(&(_, seq)) = self.play.get(&(a.clone(), g)).and_then(|p| p.open.first()) else { return };
                self.log.push(format!("answer {a} {seq}"));
                let card = t.card();
                t.order(&a, g, Order::Answer { request: seq, card });
            }
            12 => {
                let row = t.agent(&a);
                if !matches!(row.state, AgentState::Working | AgentState::Blocked) {
                    return;
                }
                self.log.push(format!("stop {a} turn {}", row.turn));
                if let Ok((_, more)) = t.ag().stop_turn(&t.crew.team.tl, &a, row.generation, row.turn) {
                    t.tell(Event::More { agents: more.into_iter().collect() });
                    t.run();
                }
            }
            13 if self.rng.chance(30) => {
                let row = t.agent(&a);
                self.log.push(format!("close {a} g{}", row.generation));
                if let Ok((_, more)) = t.ag().close(&t.crew.team.tl, &a, row.generation) {
                    t.tell(Event::More { agents: more.into_iter().collect() });
                    t.run();
                }
            }
            14 => {
                if self.live(&a).is_some() && self.rng.chance(40) {
                    self.log.push(format!("kill {a}"));
                    t.kill(&a);
                } else if t.agent(&a).state == AgentState::Stopped {
                    self.log.push(format!("resume {a}"));
                    if t.ag().resume(&t.crew.team.tl, &a).is_ok() {
                        t.tell(Event::Changed);
                        t.run();
                    }
                }
            }
            15 => {
                // The connection drops; the sidecar says `hello` again.
                let conn = t.consumer.borrow().bound(&a).map(|b| b.0);
                let Some(conn) = conn else { return };
                self.log.push(format!("drop {a}"));
                {
                    let mut cars = t.cars.borrow_mut();
                    let car = cars.get_mut(&a).unwrap();
                    car.conn = None;
                    car.r.step(Input::Disconnected);
                }
                t.tell(Event::Disconnected { conn });
                t.run();
            }
            16 if self.rng.chance(40) => {
                self.log.push("restart".into());
                t.restart();
            }
            _ => {
                self.log.push(format!("deadline {a}"));
                t.deadline(&a);
            }
        }
    }

    fn check(&mut self) {
        let t = &self.t;
        let now = snapshot(t);
        let fail = |what: String| -> ! {
            for l in &self.log {
                eprintln!("{l}");
            }
            panic!("{what}");
        };
        let moves = self.t.k.moves_after(self.checked);
        for (thing, kind, from, to) in &moves {
            if !self.doc.iter().any(|row| node::doc::arrow(row, *kind, *from, *to)) {
                fail(format!("[table] {thing} {kind:?}: {from:?} → {to:?}"));
            }
        }
        self.checked += moves.len();
        for (key, row) in &now {
            let was = self.before.get(key);
            let from = was.map(|w| w.state);
            if from != Some(row.state) {
                // 1: what is known only grows.
                if let Some(f) = from.filter(|f| is_end(*f))
                    && !(f == State::Unknown && row.state == State::Effect)
                {
                    fail(format!("[grows] {key:?}: {f:?} → {:?}", row.state));
                }
            }
        }
        // 4: among the deliveries of one kind on one object at most one is in progress.
        let mut busy: HashMap<Object, usize> = HashMap::new();
        for r in now.values().filter(|r| in_progress(r.state)) {
            let o = match r.kind {
                delivery::Kind::Message => (r.agent.clone(), r.kind, None, None, None),
                delivery::Kind::Answer => (r.agent.clone(), r.kind, r.generation, None, r.request),
                delivery::Kind::Stop => (r.agent.clone(), r.kind, r.generation, r.turn, None),
                delivery::Kind::Close => (r.agent.clone(), r.kind, r.generation, None, None),
            };
            *busy.entry(o.clone()).or_default() += 1;
            if busy[&o] > 1 {
                fail(format!("[exclusion] {o:?}"));
            }
        }
        // 2: nothing is written to a harness twice, whatever the generation.
        if let Some((a, n)) = t.writes.borrow().iter().find(|(_, n)| **n > 1) {
            fail(format!("[once] {a} written {n} times"));
        }
        // No handling failed.
        if !t.failures.borrow().is_empty() {
            fail(format!("[failures] {:?}", t.failures.borrow()));
        }
        // 10: a generation known dead and settled holds nothing in progress.
        for a in self.agents() {
            let row = t.agent(&a);
            if t.consumer.borrow().bound(&a).is_none()
                && matches!(row.state, AgentState::Stopped | AgentState::Closed)
                && let Some((k, r)) = now.iter().find(|(_, r)| r.agent.as_deref() == Some(a.as_str()) && in_progress(r.state) && r.handed_to == Some(row.generation))
            {
                fail(format!("[dead] {k:?} {r:?} in progress for the dead generation {} of {a}", row.generation));
            }
            // Liveness: a bound, idle agent with nothing in progress takes the first message
            // that waits for it.
            if t.consumer.borrow().bound(&a).is_some_and(|(_, g)| g == row.generation) && row.state == AgentState::Idle {
                let mine = |r: &&Snap| r.agent.as_deref() == Some(a.as_str()) && r.kind == delivery::Kind::Message;
                if !now.values().filter(mine).any(|r| in_progress(r.state)) && now.values().filter(mine).any(|r| r.state == State::Waiting) {
                    fail(format!("[live] a message waits for the idle agent {a}"));
                }
            }
        }
        self.before = now;
    }
}

fn history(seed: u64, steps: usize) {
    let t = up();
    t.sidecar(&t.crew.y.id, 1);
    t.run();
    let mut h = History { t, rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1), checked: 0, doc: node::doc::rows(), play: HashMap::new(), before: Default::default(), log: Vec::new() };
    h.log.push(format!("seed {seed}"));
    h.check();
    for _ in 0..steps {
        h.step();
        h.check();
    }
    if std::env::var("CONSUMER_TALLY").is_ok() {
        let mut tally: std::collections::BTreeMap<String, usize> = Default::default();
        for r in h.before.values() {
            *tally.entry(format!("{:?} {:?}", r.kind, r.state)).or_default() += 1;
        }
        let kinds: std::collections::BTreeMap<String, usize> = h.log.iter().fold(Default::default(), |mut m, l| {
            *m.entry(l.split_whitespace().next().unwrap_or("").to_string()).or_default() += 1;
            m
        });
        eprintln!("seed {seed}: {tally:?}\n  steps {kinds:?}\n  generations x={} y={}", h.t.agent(&h.t.crew.x.id).generation, h.t.agent(&h.t.crew.y.id).generation);
    }
}

fn env(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

#[test]
fn the_history_reconnects_and_collects_agents_in_a_stable_order() {
    let t = up();
    let x = t.x();
    let y = t.crew.y.id.clone();
    t.sidecar(&y, 1);
    t.run();
    t.restart_quiet();
    t.carry_out();
    t.collect();
    let connections: Vec<_> = t.queue.borrow().iter().filter_map(|e| match e {
        Event::Connected { conn, agent, .. } => Some((agent.clone(), conn.0)),
        _ => None,
    }).collect();
    assert_eq!(connections.iter().map(|(agent, _)| agent).collect::<Vec<_>>(), [&x, &y]);
    assert!(connections[0].1 < connections[1].1);
}

/// `CONSUMER_SEED=<n>` replays one history; `CONSUMER_SEEDS`, `CONSUMER_STEPS` set how many
/// and how long.
#[test]
fn random_histories_through_the_consumer_keep_the_invariants() {
    if let Some(seed) = std::env::var("CONSUMER_SEED").ok().and_then(|v| v.parse().ok()) {
        return history(seed, env("CONSUMER_STEPS", 80));
    }
    for seed in 1..=env("CONSUMER_SEEDS", 8) as u64 {
        history(seed, env("CONSUMER_STEPS", 80));
    }
}

// ---- no fence: a close arrived and not withdrawn is the keeper's own rows -------------------

/// The close deliveries of `a`: (state, the start counter its arrival recorded).
fn closes(t: &T, a: &AgentId) -> Vec<(State, Option<i64>)> {
    let raw = t.k.w.n.raw();
    let mut st = raw.prepare("SELECT state, closed_try FROM delivery WHERE kind = 'close' AND agent_id = ?1 ORDER BY arrival_no").unwrap();
    st.query_map([a.as_str()], |r| Ok((State::from_code(&r.get::<_, String>(0)?).unwrap(), r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn the_page_service_stop_closes_its_manager() {
    let t = up();
    let manager = t.k.w.manager.id.clone();
    let r = t.ag().stop_managers(true).unwrap();
    let (_, result) = r.iter().find(|(id, _)| id == &manager).expect("the manager is named");
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(closes(&t, &manager).len(), 1, "its close arrived");
    assert_eq!(t.agent(&manager).closed_generation, None, "no fence is written at arrival");
    // Run again, it closes none twice.
    let r = t.ag().stop_managers(true).unwrap();
    assert!(r.iter().all(|(_, r)| r.as_ref().is_ok_and(Option::is_none)), "{r:?}");
    assert_eq!(closes(&t, &manager).len(), 1);
}

/// X12 with data.md 2 (services.md 11.3 step 1): a project's manager is claimed only on the
/// machine the project's `machine_id` names, and the claim takes the agent's machine from the
/// project.
#[test]
fn a_manager_is_claimed_only_on_its_projects_machine() {
    let t = up();
    let w = &t.k.w;
    let new = workriver::projects::NewProject { title: "two".into(), manager: node::world::model("claude", None), lead: node::world::model("codex", None), approvals: workriver::projects::Approvals::Ask };
    let p = workriver::projects::add_project(w.n.b, &w.here, &w.user, &new).unwrap();
    let elsewhere = "0193a000-0000-7000-8000-0000000000ee";
    w.n.raw().execute("UPDATE project SET machine_id = ?1 WHERE id = ?2", [elsewhere, p.as_str()]).unwrap();
    let claimed = |r: agents::Each<workriver::ids::ProjectId, Option<AgentId>>| r.into_iter().find(|(id, _)| id == &p).and_then(|(_, r)| r.unwrap());
    assert_eq!(claimed(t.ag().start_managers().unwrap()), None, "another machine's project: no manager here");
    w.n.raw().execute("UPDATE project SET machine_id = ?1 WHERE id = ?2", [w.n.me.as_str(), p.as_str()]).unwrap();
    let m = claimed(t.ag().start_managers().unwrap()).expect("this machine's project: its manager is claimed");
    assert_eq!(t.agent(&m).machine, w.n.me);
}

/// X10 with data.md 2: a manager whose process died is started again only on its project's
/// machine, and the new start takes its machine from the project.
#[test]
fn a_dead_manager_is_recovered_only_on_its_projects_machine() {
    let t = up();
    let w = &t.k.w;
    let m = w.manager.id.clone();
    let raw = w.n.raw();
    raw.execute("UPDATE agent SET state = 'stopped' WHERE id = ?1", [m.as_str()]).unwrap();
    raw.execute("UPDATE project SET machine_id = '0193a000-0000-7000-8000-0000000000ee' WHERE id = ?1", [w.project.as_str()]).unwrap();
    let recovered = |r: agents::Each<AgentId, bool>| r.into_iter().find(|(id, _)| id == &m).map(|(_, r)| r.unwrap());
    assert_eq!(recovered(t.ag().recover().unwrap()), Some(false), "another machine's project: not here");
    raw.execute("UPDATE project SET machine_id = ?1 WHERE id = ?2", [w.n.me.as_str(), w.project.as_str()]).unwrap();
    assert_eq!(recovered(t.ag().recover().unwrap()), Some(true), "its project's machine: started again");
    assert_eq!((t.agent(&m).generation, t.agent(&m).machine), (2, w.n.me.clone()));
}

#[test]
fn a_pass_closes_the_manager_of_an_archived_project() {
    let t = up();
    let w = &t.k.w;
    workriver::projects::archive_project(w.n.b, &w.here, &w.user, &w.project).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(closes(&t, &w.manager.id).len(), 1, "the manager's close arrived");
}

#[test]
fn a_close_records_its_try_on_its_row_and_the_agent_row_only_what_is_so() {
    let t = up();
    let x = t.x();
    t.hold.set(true);
    let (_, more) = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.run();
    let c = closes(&t, &x);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].0, State::Handed);
    assert!(c[0].1.is_some(), "the start counter as it stood at the arrival");
    let a = t.agent(&x);
    assert_eq!((a.closed_generation, a.close_outcome.as_deref()), (None, None), "nothing of the close is in the agent's row before it is carried out");
    t.hold.set(false);
    t.deliver();
    let a = t.agent(&x);
    assert_eq!((a.state, a.closed_generation), (AgentState::Closed, Some(1)));
    assert!(a.close_outcome.is_some());
    assert_eq!(closes(&t, &x)[0].0, State::Effect);
}

#[test]
fn a_close_taken_back_before_its_attempt_leaves_the_agent_free_to_resume() {
    let t = up();
    let x = t.x();
    // The connection ends and the machine cannot say: the agent is lost, its close waits.
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.cars.borrow_mut().get_mut(&x).unwrap().conn = None;
    t.tell(Event::Disconnected { conn });
    t.run();
    assert_eq!(t.agent(&x).state, AgentState::Lost);
    let (_, _) = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run();
    assert_eq!(closes(&t, &x)[0].0, State::Waiting);
    let thing: String = t.k.w.n.raw().query_row("SELECT thing_id FROM delivery WHERE kind = 'close'", [], |r| r.get(0)).unwrap();
    let thing = ThingId::parse(&thing).unwrap();
    t.k.w.n.b.write(&t.me(), |u| t.d.take_back(u, &thing).map(drop).map_err(|e| match e {
        delivery::Error::Fault(f) => f,
        other => panic!("{other}"),
    })).unwrap();
    assert_eq!(closes(&t, &x)[0].0, State::TakenBack);
    // Its process is then known dead: no close arrived and not withdrawn, so it may resume.
    t.m.dead.lock().unwrap().insert((x.clone(), 1));
    t.deadline(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
}

// ---- what the daemon owes deliveries is read in the pass, from the keeper's own rows --------

/// The latest close delivery of `a`.
fn close_of(t: &T, a: &AgentId) -> ThingId {
    let raw = t.k.w.n.raw();
    let c: String = raw.query_row("SELECT thing_id FROM delivery WHERE kind = 'close' AND agent_id = ?1 ORDER BY arrival_no DESC LIMIT 1", [a.as_str()], |r| r.get(0)).unwrap();
    ThingId::parse(&c).unwrap()
}

/// Takes `a`'s row away behind the store's back (its stream is not here yet), or gives it back.
fn away(t: &T, a: &AgentId, gone: bool) {
    let raw = t.k.w.n.raw();
    raw.execute_batch("CREATE TABLE IF NOT EXISTS stand_away AS SELECT * FROM agent WHERE 0").unwrap();
    if gone {
        raw.execute("INSERT INTO stand_away SELECT * FROM agent WHERE id = ?1", [a.as_str()]).unwrap();
        raw.execute("DELETE FROM agent WHERE id = ?1", [a.as_str()]).unwrap();
    } else {
        raw.execute("INSERT INTO agent SELECT * FROM stand_away WHERE id = ?1", [a.as_str()]).unwrap();
        raw.execute("DELETE FROM stand_away WHERE id = ?1", [a.as_str()]).unwrap();
    }
}

/// A store fault on writes of the delivery table that match `when`, or its end.
fn fault(t: &T, name: &str, when: Option<&str>) {
    fault_on(t, "delivery", name, when);
}

/// A store fault on updates of `table` that match `when`, or its end.
fn fault_on(t: &T, table: &str, name: &str, when: Option<&str>) {
    let raw = t.k.w.n.raw();
    match when {
        Some(w) => raw.execute_batch(&format!("CREATE TRIGGER {name} BEFORE UPDATE ON {table} WHEN {w} BEGIN SELECT RAISE(ABORT, 'a fault the test makes'); END")).unwrap(),
        None => raw.execute_batch(&format!("DROP TRIGGER {name}")).unwrap(),
    }
}

#[test]
fn a_new_generation_is_claimed_only_once_what_the_dead_one_was_handed_is_settled() {
    let t = up();
    let x = t.x();
    let y = t.crew.y.id.clone();
    let m = t.post(Who::Agent { id: y.clone(), role: Role::Worker }, &x, "from y");
    started(&t, "h1");
    t.line(&x, json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    assert_eq!(t.state(&m).0, State::Taken);
    // Its end tells y, whose row is not here yet: it waits.
    away(&t, &y, true);
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.state(&m).0, State::Taken);
    assert!(t.ag().resume(&t.crew.team.tl, &x).is_err(), "something handed to generation 1 is not settled: no generation 2");
    assert_eq!(t.agent(&x).generation, 1);
    away(&t, &y, false);
    t.tell(Event::Changed);
    t.run();
    assert!(!t.row(&m).state.in_progress(), "the pass settles it from the rows: {:?}", t.state(&m));
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
}

#[test]
fn a_close_whose_generation_the_row_shows_closed_takes_effect_in_the_pass() {
    let t = up();
    let manager = t.k.w.manager.id.clone();
    let g = t.agent(&manager).generation;
    t.sidecar(&manager, g);
    t.run();
    assert!(t.consumer.borrow().bound(&manager).is_some(), "the manager's sidecar is bound");
    // The manager's `closed` is two units by design (its row in M, its close in P): the
    // second fails once.
    fault(&t, "close_effect", Some("NEW.kind = 'close' AND NEW.state = 'effect'"));
    let more: Vec<AgentId> = t.ag().stop_managers(true).unwrap().into_iter().filter_map(|(_, r)| r.unwrap()).flatten().collect();
    t.tell(Event::More { agents: more });
    t.run_for(200);
    assert!(t.agent(&manager).accounted(), "the row shows generation {g} closed");
    assert_eq!(closes(&t, &manager)[0].0, State::Handed);
    fault(&t, "close_effect", None);
    t.tell(Event::Changed);
    t.run();
    assert_eq!(closes(&t, &manager)[0].0, State::Effect, "the close takes effect from the recorded outcome");
    assert!(t.sweeps.borrow().is_empty(), "and nothing is swept for it: {:?}", t.sweeps.borrow());
}

#[test]
fn a_close_for_a_dead_generation_is_carried_out_by_the_pass_under_its_own_action_id_once() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    // The close arrives; no `more` is told: rows changed is all there is.
    t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    for _ in 0..2 {
        let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Changed);
        t.after(h);
    }
    let c = close_of(&t, &x);
    let sweeps: Vec<String> = t.m.out.lock().unwrap().iter().filter_map(|o| match o {
        Out::Sweep(a, _) => Some(a.0.clone()),
        _ => None,
    }).collect();
    assert_eq!(sweeps, vec![t.row(&c).action()], "one sweep, under the close's action id: a handed close is the sweep in progress");
    t.run();
    assert_eq!(t.state(&c).0, State::Effect);
    assert!(t.agent(&x).accounted());
    t.no_failures();
}

#[test]
fn a_daemon_s_attempt_that_failed_is_made_again_by_a_later_pass() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    fault(&t, "close_hand", Some("NEW.kind = 'close' AND NEW.state = 'handed'"));
    t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run_for(50);
    assert!(!t.failures.borrow().is_empty(), "the attempt failed");
    let c = close_of(&t, &x);
    assert_eq!(t.state(&c).0, State::Waiting);
    fault(&t, "close_hand", None);
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.state(&c).0, State::Effect, "the close that waits for a dead generation is the daemon's at every pass");
    assert!(t.agent(&x).accounted());
}

#[test]
fn a_close_handed_to_a_dead_generation_has_its_sweep_started_again_after_a_restart() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Changed);
    t.after(h);
    let c = close_of(&t, &x);
    assert_eq!(t.state(&c).0, State::Handed);
    // The daemon dies before the sweep's end comes back.
    t.sweeps.borrow_mut().clear();
    t.restart();
    assert_eq!(t.sweeps.borrow().iter().map(|(a, _)| a.0.clone()).collect::<Vec<_>>(), vec![t.row(&c).action()], "the same action id again");
    assert_eq!(t.state(&c).0, State::Effect);
    assert!(t.agent(&x).accounted());
}

#[test]
fn a_role_s_unclaimed_message_is_claimed_when_the_role_has_a_holder_again() {
    let t = up();
    let lead = t.crew.team.lead.id.clone();
    t.k.w.n.set_life(&lead, "closed", true, Some(1));
    let m = thing(&t.k.post(t.crew, Who::Human, Recipient::Teamlead, "for the role"));
    t.run();
    assert_eq!(t.state(&m).0, State::Unclaimed);
    t.k.w.n.set_life(&lead, "running", false, None);
    t.tell(Event::Changed);
    t.run();
    let d = t.row(&m);
    assert_ne!(d.state, State::Unclaimed, "row 3: a holder is there later");
    assert_eq!(d.agent, Some(lead));
}

#[test]
fn a_role_s_unclaimed_message_ends_when_its_intent_is_abandoned() {
    let t = up();
    let w = &t.k.w;
    let lead = t.crew.team.lead.id.clone();
    w.n.set_life(&lead, "closed", true, Some(1));
    let m = thing(&t.k.post(t.crew, Who::Human, Recipient::Teamlead, "for the role"));
    t.run();
    assert_eq!(t.state(&m).0, State::Unclaimed);
    w.work().abandon(&w.mc, &t.crew.team.intent, None).unwrap();
    w.work().stop_team(&workriver::access::Caller::workriver(), &t.crew.team.intent).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.state(&m), (State::Moot, Some(Reason::IntentAbandoned)), "row 9: the role's intent is abandoned");
}

// ---- on the agent's own side a frame is one unit -------------------------------------------

#[test]
fn a_closed_frame_is_one_unit_with_its_delivery_entry_and_its_position() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    fault(&t, "close_effect", Some("NEW.kind = 'close' AND NEW.state = 'effect'"));
    let (_, more) = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.run_for(200);
    let c = close_of(&t, &x);
    assert_eq!(t.state(&c).0, State::Handed);
    assert!(!t.agent(&x).accounted(), "the agent's part went with the delivery entry that failed");
    fault(&t, "close_effect", None);
    // The sidecar is gone; the new daemon reads `closed` from its file, in one unit again.
    t.m.dead.lock().unwrap().insert((x.clone(), 1));
    t.restart();
    assert_eq!(t.state(&c).0, State::Effect);
    assert!(t.agent(&x).accounted());
}

#[test]
fn a_live_frame_of_a_generation_the_row_has_left_changes_nothing() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let m = t.post(t.lead(), &x, "waits for the turn");
    assert_eq!(t.state(&m).0, State::Waiting);
    let at = t.position(&x);
    // The store's row moves on to generation 2 while the frame of generation 1 is on its way.
    t.k.w.n.raw().execute("UPDATE agent SET generation = 2, state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Frame { conn, frame: Decoded::Known(ToDaemon::Take { free: true, turn: None, open: vec![] }) });
    assert!(!h.failures.is_empty(), "refused in its unit");
    assert_eq!(t.state(&m).0, State::Waiting, "nothing is handed to a generation the row has left");
    assert_eq!(t.position(&x), at);
    assert!(t.consumer.borrow().bound(&x).is_none(), "its binding is ended");
}

#[test]
fn a_sweep_s_end_and_the_close_s_outcome_are_one_unit() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    fault_on(&t, "agent", "outcome", Some("NEW.close_outcome IS NOT NULL"));
    t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run_for(200);
    let c = close_of(&t, &x);
    assert_eq!(t.state(&c).0, State::Handed, "the sweep's end went with the outcome that failed");
    assert!(!t.agent(&x).accounted());
    fault_on(&t, "agent", "outcome", None);
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.state(&c).0, State::Effect, "the sweep is owed still, and started again");
    assert!(t.agent(&x).accounted());
}

// ---- the turn ended only from an end the row records --------------------------------------

/// `x`'s connection ends and the machine cannot say: the row is `lost`, the sidecar lives on.
fn lose(t: &T, x: &AgentId) {
    t.cars.borrow_mut().get_mut(x).unwrap().reconnects = false;
    let conn = t.consumer.borrow().bound(x).unwrap().0;
    {
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(x).unwrap();
        car.conn = None;
        car.r.step(Input::Disconnected);
    }
    t.tell(Event::Disconnected { conn });
    t.run();
    assert_eq!(t.agent(x).state, AgentState::Lost);
}

#[test]
fn a_stop_of_the_turn_of_a_lost_agent_waits_and_is_carried_out_when_it_binds_again() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    lose(&t, &x);
    let (stopping, _) = t.ag().stop_turn(&t.crew.team.tl, &x, 1, 1).unwrap();
    assert!(matches!(stopping, agents::Stopping::Waits(_)), "a lost connection is no end of the turn: {stopping:?}");
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = true;
    t.run();
    assert_eq!(t.agent(&x).state, AgentState::Working, "the turn still runs");
    let s: String = t.k.w.n.raw().query_row("SELECT thing_id FROM delivery WHERE kind = 'stop'", [], |r| r.get(0)).unwrap();
    let s = ThingId::parse(&s).unwrap();
    assert_eq!(t.state(&s).0, State::Handed, "its binding's take hands it");
    t.line(&x, json!({"t": "interrupted", "turn": "h1"}));
    t.line(&x, json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    assert_eq!(t.state(&s).0, State::Effect, "the stop is carried out");
}

#[test]
fn a_lost_connection_does_not_erase_that_the_turn_had_ended() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    t.line(&x, json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!((t.agent(&x).state, t.agent(&x).turn), (AgentState::Idle, 1));
    lose(&t, &x);
    let (stopping, _) = t.ag().stop_turn(&t.crew.team.tl, &x, 1, 1).unwrap();
    assert_eq!(stopping, agents::Stopping::Moot(Reason::TurnEnded), "the row recorded that turn's end");
}

// ---- the agent closed is one event however it came about ----------------------------------

#[test]
fn what_waits_for_an_agent_that_closed_by_itself_ends_with_its_notice() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let y = t.crew.y.id.clone();
    let m = t.post(Who::Agent { id: y.clone(), role: Role::Worker }, &x, "still queued");
    assert_eq!(t.state(&m).0, State::Waiting);
    let told = |t: &T| t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE text LIKE '%was not delivered: agent closed%'", [], |r| r.get::<_, i64>(0)).unwrap();
    let before = told(&t);
    // The sidecar closes on its own (a signal), with no close delivery.
    t.cars.borrow_mut().get_mut(&x).unwrap().r.step(Input::Signal);
    t.run();
    assert!(t.agent(&x).accounted());
    assert_eq!(t.state(&m), (State::Moot, Some(Reason::AgentClosed)), "row 9, as for a close that arrived");
    assert!(told(&t) > before, "its sender is told");
}

// ---- arrival is one unit per thing ---------------------------------------------------------

#[test]
fn a_thing_that_cannot_arrive_yet_holds_only_itself() {
    let t = up();
    let y = t.crew.y.id.clone();
    let first = thing(&t.k.post(t.crew, Who::Human, Recipient::Agent(t.x()), "first"));
    let held = thing(&t.k.post(t.crew, Who::Human, Recipient::Agent(y.clone()), "waits for y's blind task"));
    let later = thing(&t.k.post(t.crew, Who::Human, Recipient::Agent(t.x()), "later"));
    let project = thing(&t.k.post(t.crew, Who::Human, Recipient::Manager, "on the other side"));
    // y's row names a blind task whose record is not here yet: y's message cannot arrive.
    t.k.w.n.raw().execute("UPDATE agent SET blind_task_id = ?1 WHERE id = ?2", [workriver::ids::TaskId::new().as_str(), y.as_str()]).unwrap();
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Changed);
    assert!(h.failures.is_empty(), "{:?}", h.failures);
    let has = |side: &workriver_unit::Side, id: &ThingId| t.k.w.n.b.read(|v| t.d.delivery(v, side, id)).unwrap().is_some();
    assert!(has(&t.me(), &first), "what came before it arrived");
    assert!(!has(&t.me(), &held), "it is held");
    assert!(has(&t.me(), &later), "what came after it arrived");
    assert!(has(&workriver_unit::Side::Project, &project), "the other side arrived");
    t.k.w.n.raw().execute("UPDATE agent SET blind_task_id = NULL WHERE id = ?1", [y.as_str()]).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert!(has(&t.me(), &held), "it arrives once its stream is here");
    assert_eq!(t.k.w.n.raw().query_row("SELECT count(*) FROM delivery WHERE thing_id = ?1", [later.as_str()], |r| r.get::<_, i64>(0)).unwrap(), 1, "nothing arrives twice");
}

// ---- hello: the protocol first; its quota taken --------------------------------------------

#[test]
fn a_hello_of_a_protocol_the_daemon_does_not_speak_is_refused_binds_nothing_and_is_owed_nothing() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    lose(&t, &x);
    let m = t.post(Who::Human, &x, "waits");
    let mut hello = t.rig(&x, |r| r.sent.iter().find_map(|f| match f { ToDaemon::Hello(h) => Some(h.clone()), _ => None })).unwrap();
    hello.protocol = p::PROTOCOL + 1;
    hello.state = Some(p::Live::Idle);
    let conn = agents::Conn(9_999);
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Connected { conn, agent: x.clone(), generation: 1, hello: Box::new(hello) });
    assert!(h.failures.is_empty(), "{:?}", h.failures);
    let out = std::mem::take(&mut *t.m.out.lock().unwrap());
    let to = |o: &&Out| matches!(o, Out::Publish(c, _) if *c == conn);
    let published: Vec<_> = out.iter().filter(to).collect();
    assert!(
        matches!(published.as_slice(), [Out::Publish(_, p::FromDaemon::Refused { reason, speaks: Some(s), .. })] if reason == "protocol" && *s == vec![p::PROTOCOL]),
        "one refusal and nothing else: {published:?}"
    );
    assert!(out.iter().any(|o| matches!(o, Out::HangUp(c) if *c == conn)), "then the connection is closed");
    assert!(t.consumer.borrow().bound(&x).is_none(), "nothing is bound");
    assert_eq!(t.agent(&x).state, AgentState::Lost, "the row is what the observation says, not what the hello says");
    assert_eq!(t.state(&m).0, State::Waiting, "nothing is handed");
}

#[test]
fn a_hello_that_says_the_quota_is_used_up_keeps_the_row_waiting_for_quota_and_posts_nothing() {
    let t = up();
    let x = t.x();
    t.line(&x, json!({"t": "quota", "until": "later"}));
    assert_eq!(t.agent(&x).state, AgentState::WaitingQuota);
    let posted = |t: &T| t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE text LIKE '%waiting for quota%'", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(posted(&t), 1);
    t.restart();
    assert_eq!(t.agent(&x).state, AgentState::WaitingQuota, "a restart does not turn a waiting agent idle");
    assert_eq!(t.agent(&x).quota_until.as_deref(), Some("later"));
    assert_eq!(posted(&t), 1, "nor posts twice");
}

// ---- a report that cannot be applied -------------------------------------------------------

#[test]
fn after_three_bindings_end_on_one_seq_the_report_is_passed_over_and_shown_also_after_a_restart() {
    let t = up();
    let x = t.x();
    let m = message(&t, "one");
    let at = t.position(&x);
    refusal_that_fails(&t, &m);
    assert_eq!(t.position(&x), at);
    for _ in 0..2 {
        t.connect(&x);
        t.run();
    }
    assert_eq!(t.failures.borrow().len(), 3, "three bindings ended on that seq");
    let stuck: (i64, i64, String) = t.k.w.n.raw().query_row("SELECT seq, bindings, error FROM agent_stuck WHERE agent_id = ?1", [x.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert!(stuck.0 as u64 > at.map_or(0, |(_, s)| s) && stuck.1 == 3, "the count is a row: {stuck:?}");
    let events = |t: &T| t.published.borrow().iter().filter(|(a, f)| *a == x && matches!(f, p::FromDaemon::Events { .. })).count();
    let asked = events(&t);
    t.connect(&x);
    t.run();
    assert_eq!(events(&t), asked + 1, "the cursor is given on a fourth binding");
    assert!(t.consumer.borrow().bound(&x).is_some(), "the binding stands");
    assert_eq!(t.failures.borrow().len(), 3, "and the one report is not applied");
    assert_eq!(t.state(&m).0, State::Handed, "what it reported is not made up");
    let report = t.ag().stuck(&x).unwrap().expect("the agent shows the report");
    assert!(report.error.contains("a write that fails every time"), "{report:?}");
    // The row is kept across a daemon's start: nothing is tried again.
    t.restart();
    t.connect(&x);
    t.run();
    assert_eq!(t.failures.borrow().len(), 3);
    assert!(t.ag().stuck(&x).unwrap().is_some(), "still shown");
}

// ---- delivery.md 4.1's reasons at arrival --------------------------------------------------

#[test]
fn a_second_answer_of_a_request_whose_first_took_effect_is_moot_already_answered() {
    let t = up();
    started(&t, "h1");
    t.line(&t.x(), json!({"t": "request", "req": 1, "turn": "h1", "kind": "command", "options": ["accept", "decline"]}));
    let seq = t.request(&t.x());
    let first = t.order(&t.x(), 1, Order::Answer { request: seq, card: t.card() });
    t.line(&t.x(), json!({"t": "proved", "instance": 1}));
    assert_eq!(t.state(&first).0, State::Effect);
    let second = t.order(&t.x(), 1, Order::Answer { request: seq, card: t.card() });
    assert_eq!(t.state(&second), (State::Moot, Some(Reason::AlreadyAnswered)));
    t.no_failures();
}

#[test]
fn a_stop_read_after_a_close_arrived_is_moot_agent_closed() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    t.hold.set(true);
    t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    let (stopping, _) = t.ag().stop_turn(&t.crew.team.tl, &x, 1, 1).unwrap();
    assert_eq!(stopping, agents::Stopping::Moot(Reason::AgentClosed), "the first reason of 4.1");
}

// ---- round 2: what is owed is every delivery whose object the rows show gone ----------------

/// The manager's sidecar bound and its harness up; its id.
fn manager_up(t: &T) -> AgentId {
    let manager = t.k.w.manager.id.clone();
    let g = t.agent(&manager).generation;
    t.sidecar(&manager, g);
    t.run();
    assert!(t.consumer.borrow().bound(&manager).is_some(), "the manager's sidecar is bound");
    manager
}

/// A delivery of P (a manager's), as (state, reason).
fn on_p(t: &T, thing: &ThingId) -> (State, Option<Reason>) {
    let d = t.k.w.n.b.read(|v| t.d.delivery(v, &workriver_unit::Side::Project, thing)).unwrap().unwrap_or_else(|| panic!("no delivery of {thing} on P"));
    (d.state, d.reason)
}

/// Every state a thing's delivery entered, in order.
fn entered(t: &T, thing: &ThingId) -> Vec<State> {
    t.k.moves_after(0).into_iter().filter(|(th, ..)| th == thing.as_str()).map(|(.., to)| to).collect()
}

#[test]
fn a_manager_that_closed_by_itself_has_what_waits_for_it_ended_before_a_new_generation_takes_it() {
    let t = up();
    let manager = manager_up(&t);
    let g = t.agent(&manager).generation;
    t.line(&manager, json!({"t": "started", "turn": "h1"}));
    let m = t.post(Who::Human, &manager, "waits for the manager");
    assert_eq!(on_p(&t, &m).0, State::Waiting);
    // Its sidecar closes by itself (no close delivery): M records the close, P fails.
    fault(&t, "p_moot", Some("NEW.kind = 'message' AND NEW.state = 'moot'"));
    t.cars.borrow_mut().get_mut(&manager).unwrap().r.step(Input::Signal);
    t.run_for(200);
    assert_eq!(t.agent(&manager).closed_generation, Some(g), "M recorded the close");
    assert_eq!(on_p(&t, &m).0, State::Waiting, "P's unit failed");
    assert_eq!(t.agent(&manager).generation, g, "and no new generation is claimed while it waits");
    fault(&t, "p_moot", None);
    t.m.dead.lock().unwrap().insert((manager.clone(), g));
    t.restart();
    assert_eq!(on_p(&t, &m), (State::Moot, Some(Reason::AgentClosed)), "row 9, read from the rows by the pass");
    assert!(!entered(&t, &m).contains(&State::Handed), "never handed to the next generation: {:?}", entered(&t, &m));
}

#[test]
fn a_waiting_stop_of_a_generation_known_dead_ends_once_its_sender_is_here() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    lose(&t, &x);
    let (stopping, _) = t.ag().stop_turn(&t.crew.team.tl, &x, 1, 1).unwrap();
    assert!(matches!(stopping, agents::Stopping::Waits(_)), "{stopping:?}");
    let s: String = t.k.w.n.raw().query_row("SELECT thing_id FROM delivery WHERE kind = 'stop'", [], |r| r.get(0)).unwrap();
    let s = ThingId::parse(&s).unwrap();
    // Its end tells the teamlead, whose row is not here yet.
    let lead = t.crew.team.lead.id.clone();
    away(&t, &lead, true);
    t.m.dead.lock().unwrap().insert((x.clone(), 1));
    t.deadline(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped, "its death is recorded");
    assert_eq!(t.state(&s).0, State::Waiting, "its end waits for its sender's stream");
    away(&t, &lead, false);
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.state(&s).0, State::Moot, "the pass ends it from the rows");
}

/// The user's close of `a`'s `g`, arrived on `side` as `inputs` arrives it.
fn user_close(t: &T, a: &AgentId, g: u32, side: &workriver_unit::Side) -> ThingId {
    let new = delivery::NewThing { order: Order::Close, thing: ThingId::new(), origin: delivery::Origin::Row, by: delivery::Sender::User, project: t.k.w.project.clone(), intent: t.agent(a).intent, agent: a.clone(), generation: g };
    let done = t.k.w.n.b.write(side, |u| t.d.arrive(u, &new)).unwrap();
    t.tell(Event::More { agents: done.more.into_iter().collect() });
    t.run();
    new.thing
}

#[test]
fn a_user_s_close_of_the_manager_taken_back_leaves_nothing_behind() {
    let t = up();
    let manager = manager_up(&t);
    let g = t.agent(&manager).generation;
    lose(&t, &manager);
    let c = user_close(&t, &manager, g, &workriver_unit::Side::Project);
    t.tell(Event::Changed);
    t.run();
    assert_eq!(on_p(&t, &c).0, State::Waiting);
    t.k.w.n.b.write(&workriver_unit::Side::Project, |u| t.d.take_back(u, &c).map(drop).map_err(|e| match e {
        delivery::Error::Fault(f) => f,
        other => panic!("{other}"),
    })).unwrap();
    assert_eq!(on_p(&t, &c).0, State::TakenBack);
    // Its process is then known dead: no close of the user's stands, so it is recovered.
    t.m.dead.lock().unwrap().insert((manager.clone(), g));
    t.deadline(&manager);
    assert_eq!(t.agent(&manager).generation, g + 1, "the manager is wanted again");
}

#[test]
fn the_user_s_close_governs_however_many_closes_came_before_it() {
    let t = up();
    let x = t.x();
    lose(&t, &x);
    let lead = t.crew.team.lead.id.clone();
    let arrive = |by: delivery::Sender| {
        let new = delivery::NewThing { order: Order::Close, thing: ThingId::new(), origin: delivery::Origin::Row, by, project: t.k.w.project.clone(), intent: Some(t.crew.team.intent.clone()), agent: x.clone(), generation: 1 };
        t.k.w.n.b.write(&t.me(), |u| t.d.arrive(u, &new)).unwrap();
    };
    for _ in 0..70 {
        arrive(delivery::Sender::Agent(lead.clone()));
    }
    arrive(delivery::Sender::User);
    let a = t.agent(&x);
    let c = t.k.w.n.b.read(|v| agents::closes(t.k.w.n.b, v, &a)).unwrap();
    assert_eq!(c.by(), agents::By::Human, "the user's close counts over another (runtime.md 12.4)");
}

// ---- round 2: a death is recorded -----------------------------------------------------------

#[test]
fn a_starting_generation_the_machine_shows_dead_is_recorded_dead_and_its_close_carried_out() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    // Generation 2 is claimed; a daemon that did not spawn it finds it `starting`, and the
    // machine shows it dead.
    t.k.w.n.raw().execute("UPDATE agent SET generation = 2, state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.ag().close(&t.crew.team.tl, &x, 2).unwrap();
    t.m.dead.lock().unwrap().insert((x.clone(), 2));
    t.restart();
    for _ in 0..2 {
        t.deadline(&x);
    }
    let c = close_of(&t, &x);
    assert_eq!(t.state(&c).0, State::Effect, "the close of a generation known dead is the daemon's");
    assert!(t.agent(&x).accounted());
}

// ---- round 2: evidence names its delivery ---------------------------------------------------

#[test]
fn a_sweep_s_end_that_matches_no_close_handed_changes_nothing() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert!(t.agent(&x).accounted());
    let (action, _) = t.sweeps.borrow()[0].clone();
    // A new generation is claimed (as X10 or the teamlead would) and comes up.
    t.k.w.n.raw().execute("UPDATE agent SET generation = 2, state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.agent(&x).state, AgentState::Idle, "generation 2 is up");
    started(&t, "h1");
    let m = t.post(t.lead(), &x, "for generation 2");
    assert_eq!(t.state(&m).0, State::Waiting);
    // The first sweep's end again (a consumer begun again in the process, say).
    t.tell(Event::Swept(agents::Swept { of: Some((x.clone(), 1)), action, outcome: Vec::new(), incomplete: Vec::new(), superseded: false, failed: None }));
    t.run();
    assert_eq!(t.state(&m).0, State::Waiting, "generation 1's sweep ends nothing of generation 2");
    assert_eq!(t.agent(&x).state, AgentState::Working);
    t.no_failures();
}

#[test]
fn a_live_frame_after_its_generation_s_close_is_accounted_changes_no_delivery() {
    let t = up();
    let x = t.x();
    let m = message(&t, "one");
    started(&t, "h1");
    t.line(&x, json!({"t": "echo", "id": t.row(&m).action(), "turn": "h1"}));
    assert_eq!(t.state(&m).0, State::Taken);
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    let (_, more) = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.run();
    assert!(t.agent(&x).accounted());
    let conn = t.consumer.borrow().bound(&x).expect("the binding stands until its connection's end is consumed").0;
    let before = t.state(&m);
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Used { seq: 1_000_000, action: t.row(&m).action(), turn: 1 }) });
    assert_eq!(t.state(&m), before, "a frame after the close is accounted is evidence of nothing");
}

// ---- round 2: one position per stream -------------------------------------------------------

#[test]
fn a_manager_s_quota_posts_once_whichever_of_its_units_failed() {
    let t = up();
    let manager = manager_up(&t);
    let posted = |t: &T| t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE text LIKE '%waiting for quota%'", [], |r| r.get::<_, i64>(0)).unwrap();
    let before = posted(&t);
    // The position of P cannot be written: the frame's unit of P fails, the one of M commits.
    t.k.w.n
        .raw()
        .execute_batch(
            "CREATE TRIGGER p_position_in BEFORE INSERT ON agent_position WHEN NEW.stream = 'project' BEGIN SELECT RAISE(ABORT, 'a fault the test makes'); END;
             CREATE TRIGGER p_position_up BEFORE UPDATE ON agent_position WHEN NEW.stream = 'project' BEGIN SELECT RAISE(ABORT, 'a fault the test makes'); END;",
        )
        .unwrap();
    t.cars.borrow_mut().get_mut(&manager).unwrap().r.harness(json!({"t": "quota", "until": "later"}));
    t.run_for(100);
    assert_eq!(t.agent(&manager).state, AgentState::WaitingQuota);
    t.k.w.n.raw().execute_batch("DROP TRIGGER p_position_in; DROP TRIGGER p_position_up;").unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.agent(&manager).state, AgentState::WaitingQuota);
    assert_eq!(posted(&t) - before, 1, "one quota, one message");
}

// ---- round 2: one unit per thing, bounded ---------------------------------------------------

#[test]
fn a_role_s_message_ends_in_its_own_unit_whatever_another_s_sender_lacks() {
    let t = up();
    let w = &t.k.w;
    let lead = t.crew.team.lead.id.clone();
    w.n.set_life(&lead, "closed", true, Some(1));
    let y = t.crew.y.id.clone();
    let from_y = thing(&t.k.post(t.crew, Who::Agent { id: y.clone(), role: Role::Worker }, Recipient::Teamlead, "from y"));
    let from_user = thing(&t.k.post(t.crew, Who::Human, Recipient::Teamlead, "from the user"));
    t.run();
    assert_eq!(t.state(&from_y).0, State::Unclaimed);
    assert_eq!(t.state(&from_user).0, State::Unclaimed);
    away(&t, &y, true);
    w.work().abandon(&w.mc, &t.crew.team.intent, None).unwrap();
    w.work().stop_team(&workriver::access::Caller::workriver(), &t.crew.team.intent).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.state(&from_user), (State::Moot, Some(Reason::IntentAbandoned)), "another's 'not yet' holds only itself");
    assert_eq!(t.state(&from_y).0, State::Unclaimed, "y's notice waits for y's stream");
    away(&t, &y, false);
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.state(&from_y), (State::Moot, Some(Reason::IntentAbandoned)));
}

#[test]
fn a_full_page_of_things_that_cannot_arrive_yet_does_not_hold_a_later_one() {
    let t = up();
    t.page.set(2);
    t.restart();
    let y = t.crew.y.id.clone();
    let held: Vec<ThingId> = (0..2).map(|i| thing(&t.k.post(t.crew, Who::Human, Recipient::Agent(y.clone()), &format!("held {i}")))).collect();
    let ready = thing(&t.k.post(t.crew, Who::Human, Recipient::Agent(t.x()), "ready"));
    t.k.w.n.raw().execute("UPDATE agent SET blind_task_id = ?1 WHERE id = ?2", [workriver::ids::TaskId::new().as_str(), y.as_str()]).unwrap();
    let has = |id: &ThingId| t.k.w.n.b.read(|v| t.d.delivery(v, &t.me(), id)).unwrap().is_some();
    for _ in 0..4 {
        t.handle(Event::Changed);
    }
    assert!(held.iter().all(|h| !has(h)), "the two are held");
    assert!(has(&ready), "a later thing is tried while they wait");
    t.k.w.n.raw().execute("UPDATE agent SET blind_task_id = NULL WHERE id = ?1", [y.as_str()]).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert!(held.iter().all(has), "the holes are retried");
}

// ---- round 2: the stuck report --------------------------------------------------------------

/// `x`'s refusal of `m` cannot be applied (a write that fails every time), and the sidecar
/// does not connect again by itself.
fn refusal_that_fails(t: &T, m: &ThingId) {
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.k.w.n.raw().execute_batch("CREATE TRIGGER permanent BEFORE UPDATE ON delivery WHEN NEW.state = 'no_effect' BEGIN SELECT RAISE(ABORT, 'a write that fails every time'); END").unwrap();
    t.line(&x, json!({"t": "refused", "id": t.row(m).action(), "error": "no"}));
}

/// `x`'s binding ends normally: bound, and its connection gone before anything is sent.
fn binding_ends_normally(t: &T) {
    let x = t.x();
    t.connect(&x);
    t.collect();
    let e = t.queue.borrow_mut().pop_front().expect("its hello");
    t.handle(e);
    t.m.out.lock().unwrap().clear();
    let conn = t.consumer.borrow().bound(&x).expect("bound").0;
    {
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(&x).unwrap();
        car.conn = None;
        car.r.step(Input::Disconnected);
    }
    t.tell(Event::Disconnected { conn });
    t.run();
}

#[test]
fn a_binding_that_ends_normally_breaks_the_streak() {
    let t = up();
    let x = t.x();
    let m = message(&t, "one");
    refusal_that_fails(&t, &m);
    for _ in 0..2 {
        binding_ends_normally(&t);
        t.connect(&x);
        t.run();
    }
    assert_eq!(t.failures.borrow().len(), 3);
    assert!(t.ag().stuck(&x).unwrap().is_none(), "three, but not in a row");
    t.connect(&x);
    t.run();
    assert_eq!(t.failures.borrow().len(), 4, "the report is tried again");
}

#[test]
fn an_outcome_given_again_that_cannot_be_applied_is_counted_by_its_seq() {
    let t = up();
    let x = t.x();
    let m = message(&t, "one");
    refusal_that_fails(&t, &m);
    assert_eq!(t.failures.borrow().len(), 1);
    // The position passes the refusal while its delivery stays in progress: the outcome is
    // given again from the record, below the cursor.
    t.k.w.n.raw().execute("UPDATE agent_position SET seq = 1000000 WHERE agent_id = ?1", [x.as_str()]).unwrap();
    for _ in 0..5 {
        t.connect(&x);
        t.run();
    }
    assert_eq!(t.failures.borrow().len(), 3, "three bindings in a row ended on it; then it is passed over: {:?}", t.failures.borrow());
    assert!(t.ag().stuck(&x).unwrap().is_some(), "and shown");
}

#[test]
fn a_report_passed_over_does_not_close_the_way_of_a_close() {
    let t = up();
    let x = t.x();
    let m = message(&t, "one");
    refusal_that_fails(&t, &m);
    for _ in 0..3 {
        t.connect(&x);
        t.run();
    }
    assert_eq!(t.failures.borrow().len(), 3);
    assert!(t.consumer.borrow().bound(&x).is_some(), "the fourth binding stands");
    let (_, more) = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.tell(Event::More { agents: more.into_iter().collect() });
    t.run();
    assert_eq!(t.state(&close_of(&t, &x)).0, State::Effect, "the close is taken and carried out");
    assert!(t.agent(&x).accounted(), "and its outcome recorded");
}

#[test]
fn a_report_whose_unit_panics_is_counted() {
    let t = up();
    let manager = manager_up(&t);
    let m = t.post(Who::Human, &manager, "one");
    let d = t.k.w.n.b.read(|v| t.d.delivery(v, &workriver_unit::Side::Project, &m)).unwrap().unwrap();
    assert_eq!(d.state, State::Handed);
    // The refusal tells its sender; that post (in P) panics, every time.
    t.k.w.n.stand.panic_posts.store(10, std::sync::atomic::Ordering::SeqCst);
    t.line(&manager, json!({"t": "refused", "id": d.action(), "error": "no"}));
    assert_eq!(t.panics.get(), 3, "three bindings ended on it by a panic; the fourth passes it over");
    assert!(t.ag().stuck(&manager).unwrap().is_some());
    t.k.w.n.stand.panic_posts.store(0, std::sync::atomic::Ordering::SeqCst);
}

/// How many SQLite virtual machine steps `f` takes on the view's connection (a counter of this
/// measurement alone, held by the connection only while `f` runs).
fn steps<R>(t: &T, f: impl Fn(&workriver_store::View<'_>) -> R) -> (R, u64) {
    use std::ffi::{c_int, c_void};
    use std::sync::atomic::{AtomicU64, Ordering};
    use workriver_store::rusqlite;
    unsafe extern "C" fn tick(count: *mut c_void) -> c_int {
        // SAFETY: the pointer is the `AtomicU64` below, registered only while it lives.
        unsafe { &*(count as *const AtomicU64) }.fetch_add(1, Ordering::Relaxed);
        0
    }
    struct Registered(*mut rusqlite::ffi::sqlite3);
    impl Drop for Registered {
        fn drop(&mut self) {
            // SAFETY: the connection outlives this guard, which lives inside the read.
            unsafe { rusqlite::ffi::sqlite3_progress_handler(self.0, 0, None, std::ptr::null_mut()) };
        }
    }
    t.k.w.n
        .b
        .read(|v| {
            let count = AtomicU64::new(0);
            // SAFETY: the handle is the view's own connection, used on this thread only.
            let db = unsafe { v.conn().handle() };
            unsafe { rusqlite::ffi::sqlite3_progress_handler(db, 1, Some(tick), &count as *const AtomicU64 as *mut c_void) };
            let registered = Registered(db);
            let out = f(v);
            drop(registered);
            Ok::<_, workriver_unit::Fault>((out, count.load(Ordering::Relaxed)))
        })
        .unwrap()
}

#[test]
fn a_read_of_arrival_examines_at_most_a_page_whatever_arrived_behind_a_message_that_waits() {
    let t = up();
    let y = t.crew.y.id.clone();
    let held = thing(&t.k.post(t.crew, Who::Human, Recipient::Agent(y.clone()), "held"));
    for i in 0..200 {
        t.k.post(t.crew, Who::Human, Recipient::Agent(t.x()), &format!("behind it {i}"));
    }
    t.k.w.n.raw().execute("UPDATE agent SET blind_task_id = ?1 WHERE id = ?2", [workriver::ids::TaskId::new().as_str(), y.as_str()]).unwrap();
    t.tell(Event::Changed);
    t.run();
    let side = t.me();
    // What the user writes is written in P.
    let source = workriver_chat::Source::Project;
    let bound = t.k.w.n.b.read(|v| t.d.arrived_to(v, &side, source)).unwrap();
    let list = t.k.w.n.b.read(|v| t.d.to_arrive(v, &side, source, bound, 2)).unwrap();
    assert_eq!(list.items.len(), 2, "the hole and one after it, nothing more");
    assert_eq!(list.items[0].addressed.message.as_str(), held.as_str(), "the bound waits at the hole");
    assert!(list.items[1].here);
    assert!(list.next.is_some(), "more follow");
}

#[test]
fn a_page_of_the_roles_cursor_costs_the_same_however_deep_in_one_project() {
    let t = up();
    let lead = t.crew.team.lead.id.clone();
    t.k.w.n.set_life(&lead, "closed", true, Some(1));
    let first = thing(&t.k.post(t.crew, Who::Human, Recipient::Teamlead, "for the role"));
    t.run();
    assert_eq!(t.state(&first).0, State::Unclaimed);
    // One unclaimed teamlead message per intent of one project, written straight into the
    // store as copies of the first with another thing and intent.
    let raw = t.k.w.n.raw();
    let cols = "owner, created_at, updated_at, kind, origin, by, recipient, project_id, agent_id, generation, turn, request, at_message, order_no, arrival_no, state, reason, handed_to, not_made, reply, taken_in, closed_try";
    let mut st = raw.prepare(&format!("INSERT INTO delivery(thing_id, intent_id, {cols}) SELECT ?1, ?2, {cols} FROM delivery WHERE thing_id = ?3")).unwrap();
    for _ in 0..640 {
        st.execute([ThingId::new().as_str(), <workriver::ids::IntentId as workriver::ids::Fresh>::new().as_str(), first.as_str()]).unwrap();
    }
    drop(st);
    let side = t.me();
    let mut after = None;
    let mut costs = Vec::new();
    loop {
        let (page, cost) = steps(&t, |v| t.d.roles_unclaimed(v, &side, after.as_ref(), 64).unwrap());
        costs.push(cost);
        match page.next {
            Some(n) => after = Some(n),
            None => break,
        }
    }
    assert!(costs.len() >= 10, "{} pages", costs.len());
    let (low, high) = (costs[..costs.len() - 1].iter().min().unwrap(), costs[..costs.len() - 1].iter().max().unwrap());
    assert!(*high <= low * 2, "a page seeks; its cost does not grow with the pages before it: {costs:?}");
}

#[test]
fn a_manager_the_user_closed_is_not_started_again_once_its_close_is_accounted() {
    let t = up();
    let manager = manager_up(&t);
    let g = t.agent(&manager).generation;
    lose(&t, &manager);
    user_close(&t, &manager, g, &workriver_unit::Side::Project);
    t.m.dead.lock().unwrap().insert((manager.clone(), g));
    t.deadline(&manager);
    t.tell(Event::Changed);
    t.run();
    let a = t.agent(&manager);
    assert!(a.accounted(), "the daemon carried the close out: {a:?}");
    for _ in 0..3 {
        t.tell(Event::Changed);
        t.run();
    }
    assert_eq!(t.agent(&manager).generation, g, "read from P's rows: the user closed it and did not start it again");
    // A page machine with no row of that manager (as after a switch) reads the same rows.
    let raw = t.k.w.n.raw();
    raw.execute("DELETE FROM agent WHERE id = ?1", [manager.as_str()]).unwrap();
    drop(raw);
    t.tell(Event::Changed);
    t.run();
    let managers: i64 = t.k.w.n.raw().query_row("SELECT count(*) FROM agent WHERE role = 'manager'", [], |r| r.get(0)).unwrap();
    assert_eq!(managers, 0, "no manager is made where the user's close stands");
}

#[test]
fn a_sweep_s_end_that_names_no_close_leaves_a_dead_row_as_it_is() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    let action = agents::ActionId(format!("close:{}", ThingId::new()));
    t.tell(Event::Swept(agents::Swept { of: Some((x.clone(), 1)), action, outcome: Vec::new(), incomplete: Vec::new(), superseded: false, failed: None }));
    t.run();
    let a = t.agent(&x);
    assert_eq!((a.state, a.closed_generation), (AgentState::Stopped, None), "no close is handed under that action id");
}

// ---- round 3 ---------------------------------------------------------------------------------

/// `a`'s sidecar's `hello` again on `conn`, with `head`, and with another file's identity when
/// `file` names one: as after a reconnect, or after its file was replaced.
fn hello_again(t: &T, a: &AgentId, conn: agents::Conn, head: u64, file: Option<&str>) {
    let mut hello = t.rig(a, |r| r.sent.iter().find_map(|f| match f {
        ToDaemon::Hello(h) => Some(h.clone()),
        _ => None,
    }))
    .expect("a hello was sent");
    hello.head = head;
    if let Some(f) = file {
        hello.file = f.to_string();
    }
    t.handle(Event::Connected { conn, agent: a.clone(), generation: t.agent(a).generation, hello: Box::new(hello) });
}

/// `a`'s positions as (stream, file, seq), by stream.
fn positions(t: &T, a: &AgentId) -> Vec<(String, String, i64)> {
    let db = t.k.w.n.raw();
    let mut q = db.prepare("SELECT stream, file, seq FROM agent_position WHERE agent_id = ?1 ORDER BY stream").unwrap();
    q.query_map([a.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
}

/// The file identity `a`'s sidecar gave in its first `hello`.
fn file_of(t: &T, a: &AgentId) -> String {
    t.rig(a, |r| r.sent.iter().find_map(|f| match f {
        ToDaemon::Hello(h) => Some(h.file.clone()),
        _ => None,
    }))
    .expect("a hello was sent")
}

// T1: a dead generation whose file was not read to its end is owed.

/// A worker closes by itself while unbound: its file says `closed`, and the message waiting
/// for it cannot end until its sender is here. The generation is known dead; its file is
/// read to its end only once the sender is back, and no new generation is claimed before.
#[test]
fn an_offline_worker_s_close_read_from_its_file_waits_for_its_sender_and_holds_the_claim() {
    let t = up();
    let x = t.x();
    let y = t.crew.y.id.clone();
    started(&t, "h1");
    let m = t.post(Who::Agent { id: y.clone(), role: Role::Worker }, &x, "before the close");
    assert_eq!(t.state(&m).0, State::Waiting);
    lose(&t, &x);
    away(&t, &y, true);
    t.cars.borrow_mut().get_mut(&x).unwrap().r.step(Input::Signal);
    t.collect();
    assert!(t.rig(&x, |r| r.exited.is_some()));
    t.kill(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.state(&m).0, State::Waiting);
    assert!(t.ag().resume(&t.crew.team.tl, &x).is_err(), "its file is not read to its end: no new generation");
    assert_eq!(t.agent(&x).generation, 1);
    away(&t, &y, false);
    for _ in 0..3 {
        t.tell(Event::Changed);
        t.run();
    }
    assert_eq!(t.state(&m), (State::Moot, Some(Reason::AgentClosed)));
    assert!(t.agent(&x).accounted(), "the close its file holds is recorded");
    assert!(t.ag().resume(&t.crew.team.tl, &x).is_err(), "a closed agent is not resumed");
}

#[test]
fn an_explicit_observation_settles_the_same_offline_close() {
    let t = up();
    let x = t.x();
    let y = t.crew.y.id.clone();
    started(&t, "h1");
    let m = t.post(Who::Agent { id: y.clone(), role: Role::Worker }, &x, "before the close");
    lose(&t, &x);
    away(&t, &y, true);
    t.cars.borrow_mut().get_mut(&x).unwrap().r.step(Input::Signal);
    t.collect();
    t.kill(&x);
    assert_eq!(t.state(&m).0, State::Waiting);
    away(&t, &y, false);
    t.deadline(&x);
    assert_eq!(t.state(&m), (State::Moot, Some(Reason::AgentClosed)));
    assert!(t.agent(&x).accounted());
}

/// Not a cancellation: a stopped worker's file read to its end, its waiting message goes on
/// to the generation a resume claims.
#[test]
fn a_stopped_worker_s_waiting_message_goes_on_to_its_resume() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let m = t.post(t.lead(), &x, "for after the resume");
    assert_eq!(t.state(&m).0, State::Waiting);
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.state(&m).0, State::Waiting, "a dead worker's message waits");
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
    t.tell(Event::Changed);
    t.run();
    assert_ne!(t.state(&m).0, State::Moot);
    t.no_failures();
}

// T2: a position is a position in a file.

/// A manager's file is replaced (another identity): a frame of the new file moves M and its
/// P unit fails. The next binding of the same new file replays it: P's position names the
/// old file, so P is at the new file's start and the turn's end is applied there.
#[test]
fn a_replaced_file_is_seen_by_each_stream_whichever_write_failed() {
    let t = up();
    let a = manager_up(&t);
    let m = t.post(Who::Human, &a, "busy");
    let action = t.k.w.n.b.read(|v| t.d.delivery(v, &workriver_unit::Side::Project, &m)).unwrap().unwrap().action();
    t.line(&a, json!({"t": "started", "turn": "h1"}));
    t.line(&a, json!({"t": "echo", "id": action, "turn": "h1"}));
    assert_eq!(on_p(&t, &m).0, State::Taken);
    let old = t.consumer.borrow().bound(&a).unwrap().0;
    t.handle(Event::Frame { conn: old, frame: Decoded::Unknown { method: Some("later".into()), seq: Some(100) } });
    let first = file_of(&t, &a);
    assert!(!first.is_empty(), "the sidecar names its file");
    assert_eq!(positions(&t, &a).iter().map(|p| (p.1.clone(), p.2)).collect::<Vec<_>>(), vec![(first.clone(), 100), (first.clone(), 100)]);
    // The replacement: its first frame moves M, and P's write fails.
    hello_again(&t, &a, agents::Conn(8001), 5, Some("replacement"));
    t.k.w.n.raw().execute_batch("CREATE TRIGGER fail_p BEFORE UPDATE ON agent_position WHEN NEW.stream = 'project' BEGIN SELECT RAISE(ABORT, 'a P write that fails'); END").unwrap();
    t.handle(Event::Frame { conn: agents::Conn(8001), frame: Decoded::Unknown { method: Some("later".into()), seq: Some(3) } });
    t.k.w.n.raw().execute_batch("DROP TRIGGER fail_p").unwrap();
    let p = positions(&t, &a);
    assert_eq!((p[0].1.as_str(), p[0].2), ("replacement", 3), "M: {p:?}");
    assert_eq!((p[1].1.as_str(), p[1].2), (first.as_str(), 100), "P still names the old file: {p:?}");
    // The new file grew; its turn's end at 10 is replayed.
    hello_again(&t, &a, agents::Conn(8002), 101, Some("replacement"));
    assert_eq!(t.consumer.borrow().bound(&a).unwrap().0, agents::Conn(8002));
    t.handle(Event::Frame { conn: agents::Conn(8002), frame: Decoded::Known(ToDaemon::TurnEnded { seq: 10, turn: 1, how: p::TurnHow::Finished, stopped_by: None, posts: p::Posts::Complete }) });
    assert_eq!(on_p(&t, &m).0, State::NoEffect, "the new file's turn ended: {:?}", positions(&t, &a));
}

/// The same file seen again with a head below the position is the same file: nothing is
/// written at the `hello`, and nothing the position passed is applied again.
#[test]
fn a_hello_of_the_same_file_writes_no_position() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.handle(Event::Frame { conn, frame: Decoded::Unknown { method: Some("later".into()), seq: Some(100) } });
    let before = positions(&t, &x);
    hello_again(&t, &x, agents::Conn(8010), 5, None);
    assert_eq!(positions(&t, &x), before);
}

/// The report passed over is a report of one file: another file's report at the same `seq` is
/// another report, and applied.
#[test]
fn a_replacement_file_s_report_at_the_old_stuck_seq_is_applied() {
    let t = up();
    let a = t.x();
    let m = message(&t, "one");
    refusal_that_fails(&t, &m);
    for _ in 0..3 {
        t.connect(&a);
        t.run();
    }
    let stuck = t.ag().stuck(&a).unwrap().unwrap();
    assert!(stuck.seq > 1);
    t.k.w.n.raw().execute_batch("DROP TRIGGER permanent").unwrap();
    let conn = agents::Conn(9001);
    hello_again(&t, &a, conn, 0, Some("replacement"));
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Quota { seq: stuck.seq, until: Some("later".into()) }) });
    assert_eq!(positions(&t, &a), vec![("machine".to_string(), "replacement".to_string(), stuck.seq as i64)]);
    assert_eq!(t.agent(&a).state, AgentState::WaitingQuota, "the replacement's quota, not the old refusal");
}

#[test]
fn a_failed_machine_unit_leaves_both_positions_before_the_frame() {
    let t = up();
    let a = manager_up(&t);
    let posted = || t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE text LIKE '%waiting for quota%'", [], |r| r.get::<_, i64>(0)).unwrap();
    let before = posted();
    let conn = t.consumer.borrow().bound(&a).unwrap().0;
    let frame = ToDaemon::Quota { seq: 100, until: Some("later".into()) };
    fault_on(&t, "agent", "fail_quota", Some("NEW.state='waiting_quota'"));
    t.handle(Event::Frame { conn, frame: Decoded::Known(frame.clone()) });
    assert!(positions(&t, &a).iter().all(|p| p.2 < 100));
    assert_eq!(posted(), before);
    fault_on(&t, "agent", "fail_quota", None);
    let conn = agents::Conn(8400);
    hello_again(&t, &a, conn, 100, None);
    for _ in 0..2 {
        t.handle(Event::Frame { conn, frame: Decoded::Known(frame.clone()) });
    }
    assert_eq!(posted(), before + 1);
    assert!(positions(&t, &a).iter().all(|p| p.2 == 100));
}

// T3: every binding ends once, under its cause.

#[test]
fn a_clean_binding_a_new_hello_replaces_breaks_the_streak() {
    let t = up();
    let a = t.x();
    let m = message(&t, "one");
    refusal_that_fails(&t, &m);
    t.connect(&a);
    t.run();
    assert_eq!(t.failures.borrow().len(), 2);
    // A healthy binding between the failures, replaced by the next hello before it replays.
    hello_again(&t, &a, agents::Conn(8120), 100, None);
    assert!(t.consumer.borrow().bound(&a).is_some());
    let conn = agents::Conn(8121);
    hello_again(&t, &a, conn, 100, None);
    t.handle(Event::Disconnected { conn: agents::Conn(8120) });
    let frame = t.rig(&a, |r| r.sent.iter().rev().find(|f| matches!(f, ToDaemon::Outcome { .. })).unwrap().clone());
    t.handle(Event::Frame { conn, frame: Decoded::Known(frame.clone()) });
    assert_eq!(t.failures.borrow().len(), 3);
    t.k.w.n.raw().execute_batch("DROP TRIGGER permanent").unwrap();
    let conn = agents::Conn(8122);
    hello_again(&t, &a, conn, 100, None);
    t.handle(Event::Frame { conn, frame: Decoded::Known(frame) });
    assert_eq!(t.state(&m).0, State::NoEffect, "two failures, a clean binding, one failure: the report is applied");
}

// T4: a pass runs again only while something can advance; what is owed is read by seeks.

#[test]
fn a_hole_behind_a_full_window_ends_the_walk() {
    let t = up();
    t.page.set(2);
    t.restart();
    let y = t.crew.y.id.clone();
    for _ in 0..2 {
        t.k.post(t.crew, Who::Human, Recipient::Agent(y.clone()), "needs its recipient");
    }
    let ready = thing(&t.k.post(t.crew, Who::Human, Recipient::Agent(t.x()), "ready"));
    t.k.w.n.raw().execute("UPDATE agent SET blind_task_id = ?1 WHERE id = ?2", [workriver::ids::TaskId::new().as_str(), y.as_str()]).unwrap();
    let walks: Vec<_> = (0..12)
        .map(|_| {
            let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Changed);
            assert!(h.failures.is_empty(), "{:?}", h.failures);
            h.walk_on
        })
        .collect();
    assert!(t.k.w.n.b.read(|v| t.d.delivery(v, &t.me(), &ready)).unwrap().is_some());
    assert!(walks.contains(&false), "every row that can arrive did, yet every pass asks for another: {walks:?}");
}

/// `n` messages waiting for 20 agents, written straight into the store.
fn waiting_for_twenty(t: &T, n: usize) -> Vec<AgentId> {
    use workriver::ids::Fresh;
    let seed = message(t, "seed");
    let raw = t.k.w.n.raw();
    let tx = raw.unchecked_transaction().unwrap();
    tx.execute("DELETE FROM delivery WHERE thing_id <> ?1", [seed.as_str()]).unwrap();
    let ids: Vec<_> = (0..20).map(|_| AgentId::new()).collect();
    for i in 0..n {
        tx.execute(
            "INSERT INTO delivery(thing_id, owner, created_at, updated_at, kind, origin, by, project_id, order_no, arrival_no, state, agent_id)
             SELECT ?1, owner, created_at, updated_at, 'message', origin, by, project_id, order_no, ?2, 'waiting', ?3 FROM delivery WHERE thing_id = ?4",
            workriver_store::rusqlite::params![ThingId::new().as_str(), (i + 100) as i64, ids[i % 20].as_str(), seed.as_str()],
        )
        .unwrap();
    }
    tx.execute("DELETE FROM delivery WHERE thing_id = ?1", [seed.as_str()]).unwrap();
    tx.commit().unwrap();
    ids
}

#[test]
fn what_is_owed_costs_the_same_however_many_messages_wait_for_the_same_agents() {
    let mut totals = Vec::new();
    for n in [100, 1000, 10000] {
        let t = up();
        let ids = waiting_for_twenty(&t, n);
        let mut cursor = None;
        let mut seen = Vec::new();
        let mut cost = 0;
        loop {
            let (page, c) = steps(&t, |v| t.d.owing(v, &t.me(), cursor.as_ref().map(|(a, g)| (a, *g)), 64).unwrap());
            cost += c;
            seen.extend(page.items);
            match page.next {
                Some(n) => cursor = Some(n),
                None => break,
            }
        }
        let mut expected: Vec<_> = ids.into_iter().map(|a| (a, None)).collect();
        expected.sort();
        assert_eq!(seen, expected);
        totals.push(cost);
    }
    eprintln!("what is owed, VM steps for 100 / 1000 / 10000 waiting: {totals:?}");
    assert!(totals[2] <= totals[0] * 2, "the read of what is owed grows with the messages: {totals:?}");
}

#[test]
fn what_is_owed_is_every_key_once_in_order_across_pages() {
    let t = up();
    let seed = message(&t, "seed");
    let raw = t.k.w.n.raw();
    let tx = raw.unchecked_transaction().unwrap();
    tx.execute("DELETE FROM delivery WHERE thing_id <> ?1", [seed.as_str()]).unwrap();
    let mut expected = std::collections::BTreeSet::new();
    for _ in 0..45 {
        let a = <AgentId as workriver::ids::Fresh>::new();
        for (kind, state, g, hand) in [
            ("message", "waiting", None, None),
            ("answer", "waiting", Some(1), None),
            ("close", "handed", Some(2), Some(2)),
            ("message", "taken", None, Some(2)),
            ("stop", "waiting", Some(3), None),
        ] {
            tx.execute(
                "INSERT INTO delivery(thing_id, owner, created_at, updated_at, kind, origin, by, project_id, order_no, arrival_no, state, agent_id, generation, handed_to)
                 SELECT ?1, owner, created_at, updated_at, ?2, origin, by, project_id, order_no, arrival_no, ?3, ?4, ?5, ?6 FROM delivery WHERE thing_id = ?7",
                workriver_store::rusqlite::params![ThingId::new().as_str(), kind, state, a.as_str(), g, hand, seed.as_str()],
            )
            .unwrap();
            expected.insert((a.clone(), g.or(hand)));
        }
    }
    tx.execute("DELETE FROM delivery WHERE thing_id = ?1", [seed.as_str()]).unwrap();
    tx.commit().unwrap();
    drop(raw);
    let mut actual = Vec::new();
    let mut cursor = None;
    loop {
        let page = t.k.w.n.b.read(|v| t.d.owing(v, &t.me(), cursor.as_ref().map(|(a, g)| (a, *g)), 7)).unwrap();
        actual.extend(page.items);
        match page.next {
            Some(n) => cursor = Some(n),
            None => break,
        }
    }
    assert_eq!(actual, expected.into_iter().collect::<Vec<_>>());
}

/// What is owed is read a few pages per pass: a pass over many agents asks to be run again,
/// and the walk ends.
#[test]
fn a_pass_reads_a_bounded_number_of_pages_of_what_is_owed() {
    let t = up();
    waiting_for_twenty(&t, 4000);
    t.page.set(2);
    t.restart_quiet();
    // One change, then the walk's own continuations (as the daemon's queue gives them).
    let walks: Vec<_> = (0..40).map(|i| t.consumer.borrow_mut().handle(&t.ag(), if i == 0 { Event::Changed } else { Event::WalkOn }).walk_on).collect();
    assert!(walks[0], "twenty agents at two a page are more than one pass reads");
    assert!(walks.contains(&false), "the walk ends: {walks:?}");
}

// Controls the reviewer ran (passing at the review): kept as guards.

#[test]
fn a_slow_start_needs_positive_evidence_of_death() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    t.k.w.n.raw().execute("UPDATE agent SET generation = 2, state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.ag().close(&t.crew.team.tl, &x, 2).unwrap();
    t.restart();
    for _ in 0..3 {
        t.deadline(&x);
    }
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    assert_eq!(t.state(&close_of(&t, &x)).0, State::Waiting);
    t.m.dead.lock().unwrap().insert((x.clone(), 2));
    t.deadline(&x);
    assert_eq!(t.state(&close_of(&t, &x)).0, State::Effect);
}

#[test]
fn one_of_two_user_closes_taken_back_the_other_governs_across_archive_and_open() {
    let t = up();
    let a = manager_up(&t);
    let g = t.agent(&a).generation;
    lose(&t, &a);
    let p = workriver_unit::Side::Project;
    let c1 = user_close(&t, &a, g, &p);
    let c2 = user_close(&t, &a, g, &p);
    t.k.w.n.b.write(&p, |u| t.d.take_back(u, &c1).map(drop).map_err(|e| match e {
        delivery::Error::Fault(f) => f,
        other => panic!("{other}"),
    })).unwrap();
    assert_eq!(on_p(&t, &c1).0, State::TakenBack);
    assert_eq!(on_p(&t, &c2).0, State::Waiting);
    t.m.dead.lock().unwrap().insert((a.clone(), g));
    t.deadline(&a);
    assert_eq!(on_p(&t, &c2).0, State::Effect);
    let w = &t.k.w;
    for state in ["archived", "open"] {
        w.n.raw().execute("UPDATE project SET state = ?1 WHERE id = ?2", [state, w.project.as_str()]).unwrap();
        t.tell(Event::Changed);
        t.run();
        assert_eq!(t.agent(&a).generation, g);
    }
    w.n.raw().execute("UPDATE project SET start_try = start_try + 1 WHERE id = ?1", [w.project.as_str()]).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.agent(&a).generation, g + 1);
}

// T5: the live generation is checked before every exit that leaves a binding installed.

/// A frame already applied, still queued on a binding of a generation the row has left: the
/// binding ends; it does not return quietly as "applied".
#[test]
fn an_applied_frame_of_a_generation_the_row_has_left_ends_its_binding() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let frame = Decoded::Unknown { method: Some("later".into()), seq: Some(100) };
    t.handle(Event::Frame { conn, frame: frame.clone() });
    t.k.w.n.raw().execute("UPDATE agent SET generation = 2, state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.handle(Event::Frame { conn, frame });
    assert!(t.consumer.borrow().bound(&x).is_none(), "the binding of generation 1 is ended");
}

/// The report passed over, on a binding of a generation the row has left: the binding ends
/// and no position is written.
#[test]
fn a_report_passed_over_of_a_generation_the_row_has_left_ends_its_binding_and_moves_nothing() {
    let t = up();
    let a = t.x();
    let m = message(&t, "one");
    refusal_that_fails(&t, &m);
    for _ in 0..3 {
        t.connect(&a);
        t.run();
    }
    let stuck = t.ag().stuck(&a).unwrap().unwrap();
    let frame = t.rig(&a, |r| r.sent.iter().rev().find(|f| matches!(f, ToDaemon::Outcome { .. })).unwrap().clone());
    let conn = agents::Conn(9100);
    hello_again(&t, &a, conn, 100, None);
    let before = positions(&t, &a);
    t.k.w.n.raw().execute("UPDATE agent SET generation = 2, state = 'starting' WHERE id = ?1", [a.as_str()]).unwrap();
    assert_eq!(frame.seq(), Some(stuck.seq));
    t.handle(Event::Frame { conn, frame: Decoded::Known(frame) });
    assert!(t.consumer.borrow().bound(&a).is_none());
    assert_eq!(positions(&t, &a), before);
}

/// A `hello` taken by the rules ends the binding it replaces, normally, before its own units
/// run: when the next of them fails, that binding is not ended again, nor counted on a report.
#[test]
fn a_hello_that_fails_after_it_was_taken_has_ended_the_binding_it_replaced_normally() {
    let t = up();
    let x = t.x();
    let g = t.agent(&x).generation;
    let old = t.consumer.borrow().bound(&x).unwrap().0;
    // No sidecar of the test comes back on its own: only the `hello` below ends a binding.
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.k.w.n.raw().execute("INSERT INTO agent_stuck(agent_id, file, generation, seq, bindings, error) VALUES (?1, ?2, ?3, 7, 2, 'two before')", workriver_store::rusqlite::params![x.as_str(), file_of(&t, &x), g]).unwrap();
    t.ag().close(&t.crew.team.tl, &x, g).unwrap();
    t.k.w.n.raw().execute_batch("CREATE TRIGGER fail_take BEFORE UPDATE ON delivery BEGIN SELECT RAISE(ABORT, 'a take that fails'); END").unwrap();
    let streak = || t.k.w.n.raw().query_row("SELECT count(*) FROM agent_stuck WHERE agent_id = ?1", [x.as_str()], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(streak(), 1);
    let before = t.failures.borrow().len();
    hello_again(&t, &x, agents::Conn(8300), 100, None);
    t.k.w.n.raw().execute_batch("DROP TRIGGER fail_take").unwrap();
    assert!(t.failures.borrow().len() > before, "the take failed");
    assert!(t.consumer.borrow().bound(&x).is_none());
    assert_eq!(streak(), 0, "the replaced binding ended normally: the streak is broken");
    t.handle(Event::Disconnected { conn: old });
    assert_eq!(streak(), 0);
}

/// A launch that failed is a generation known dead like any other: its file is owed a read to
/// its end before a new generation.
#[test]
fn a_failed_launch_owes_its_file_a_read_before_a_new_generation() {
    let t = up();
    let x = t.x();
    let unread = || t.k.w.n.raw().query_row("SELECT count(*) FROM agent_unread WHERE agent_id = ?1", [x.as_str()], |r| r.get::<_, i64>(0)).unwrap();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.k.w.n.raw().execute("UPDATE agent SET state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Stopped { seq: 100, reason: Some("no harness".into()) }) });
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.agent(&x).start_error.as_deref(), Some("no harness"));
    assert_eq!(unread(), 1);
    assert!(t.ag().resume(&t.crew.team.tl, &x).is_err(), "its file is not read to its end");
}

/// Each stream is applied above its own position, whatever the other's: a P position above
/// M's (as a daemon before this one could leave it) keeps P's entry from being applied again.
#[test]
fn each_stream_is_applied_only_above_its_own_position() {
    let t = up();
    let a = manager_up(&t);
    let m = t.post(Who::Human, &a, "busy");
    let action = t.k.w.n.b.read(|v| t.d.delivery(v, &workriver_unit::Side::Project, &m)).unwrap().unwrap().action();
    t.line(&a, json!({"t": "started", "turn": "h1"}));
    t.line(&a, json!({"t": "echo", "id": action, "turn": "h1"}));
    assert_eq!(on_p(&t, &m).0, State::Taken);
    t.k.w.n.raw().execute("UPDATE agent_position SET seq = 100 WHERE agent_id = ?1 AND stream = 'project'", [a.as_str()]).unwrap();
    let conn = t.consumer.borrow().bound(&a).unwrap().0;
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::TurnEnded { seq: 50, turn: 1, how: p::TurnHow::Finished, stopped_by: None, posts: p::Posts::Complete }) });
    assert_eq!(on_p(&t, &m).0, State::Taken, "P's position is above the frame: its entry is not applied");
    let p = positions(&t, &a);
    assert_eq!((p[0].2, p[1].2), (50, 100), "M moved, P did not: {p:?}");
}

/// A dead generation's file that is not the one the positions name (it was made again) is
/// read from its own start: the close it holds is recorded.
#[test]
fn a_dead_generation_s_file_made_again_is_read_from_its_start() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.handle(Event::Frame { conn, frame: Decoded::Unknown { method: Some("later".into()), seq: Some(1000) } });
    lose(&t, &x);
    t.cars.borrow_mut().get_mut(&x).unwrap().r.step(Input::Signal);
    t.collect();
    let path = t.m.files.lock().unwrap().get(&(x.clone(), 1)).cloned().unwrap();
    workriver_store::rusqlite::Connection::open(&path).unwrap().execute("UPDATE meta SET value = 'made again' WHERE key = 'file'", []).unwrap();
    t.kill(&x);
    for _ in 0..3 {
        t.tell(Event::Changed);
        t.run();
    }
    assert!(t.agent(&x).accounted(), "the close the file holds is recorded: {:?}", positions(&t, &x));
    assert_eq!(positions(&t, &x)[0].1, "made again");
}

/// The generation is read again in the unit that moves a position: a live frame whose unit
/// finds the row moved on (here a trigger stands for a claim between the reads) moves nothing.
#[test]
fn a_unit_that_finds_the_row_moved_on_moves_no_position() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.k.w.n.raw().execute_batch("CREATE TRIGGER claim_between AFTER UPDATE ON agent WHEN NEW.state = 'waiting_quota' BEGIN UPDATE agent SET generation = generation + 1 WHERE id = NEW.id; END").unwrap();
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Quota { seq: 100, until: Some("later".into()) }) });
    t.k.w.n.raw().execute_batch("DROP TRIGGER claim_between").unwrap();
    assert!(positions(&t, &x).iter().all(|p| p.2 < 100), "{:?}", positions(&t, &x));
    assert!(t.consumer.borrow().bound(&x).is_none());
}

/// A dead generation's read moves a position only while that generation is the row's: one
/// that left it while the file was read (a trigger stands for the claim) keeps the position
/// of the generation that followed.
#[test]
fn a_dead_read_moves_no_position_of_a_generation_the_row_has_left() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    lose(&t, &x);
    t.cars.borrow_mut().get_mut(&x).unwrap().r.step(Input::Signal);
    t.collect();
    t.k.w.n.raw().execute_batch(
        "CREATE TRIGGER claim_between AFTER UPDATE ON agent WHEN NEW.close_outcome IS NOT NULL AND OLD.close_outcome IS NULL BEGIN
           UPDATE agent SET generation = generation + 1 WHERE id = NEW.id;
           INSERT OR REPLACE INTO agent_position(agent_id, stream, generation, file, seq) VALUES (NEW.id, 'machine', NEW.generation + 1, 'the next', 7);
         END",
    )
    .unwrap();
    t.kill(&x);
    for _ in 0..3 {
        t.tell(Event::Changed);
        t.run();
    }
    t.k.w.n.raw().execute_batch("DROP TRIGGER claim_between").unwrap();
    assert_eq!(t.agent(&x).generation, 2, "the claim stood in for happened");
    assert_eq!(positions(&t, &x), vec![("machine".to_string(), "the next".to_string(), 7)]);
}

// ---- round 4 ---------------------------------------------------------------------------------

/// Every page of a paged read from the start, by its continuation alone: the sizes of the pages.
fn pages<T, C: Clone>(read: impl Fn(Option<C>) -> delivery::Paged<T, C>) -> (Vec<usize>, Vec<T>) {
    let mut sizes = Vec::new();
    let mut all = Vec::new();
    let mut next = None;
    for _ in 0..100 {
        let page = read(next.take());
        sizes.push(page.items.len());
        all.extend(page.items);
        match page.next {
            Some(n) => next = Some(n),
            None => return (sizes, all),
        }
    }
    panic!("a paged read that does not end: {sizes:?}");
}

/// `n` waiting messages, one for each of `n` agents named in order, written straight into
/// the store: `n` keys of what is owed on this machine's side, and nothing else waits.
fn owed_keys(t: &T, n: usize) {
    let seed = message(t, "seed");
    let raw = t.k.w.n.raw();
    let tx = raw.unchecked_transaction().unwrap();
    tx.execute("DELETE FROM delivery WHERE thing_id <> ?1", [seed.as_str()]).unwrap();
    for i in 0..n {
        tx.execute(
            "INSERT INTO delivery(thing_id, owner, created_at, updated_at, kind, origin, by, project_id, order_no, arrival_no, state, agent_id)
             SELECT ?1, owner, created_at, updated_at, 'message', origin, by, project_id, order_no, ?2, 'waiting', printf('00000000-0000-7000-8000-%012x', ?2) FROM delivery WHERE thing_id = ?3",
            workriver_store::rusqlite::params![ThingId::new().as_str(), (i + 1) as i64, seed.as_str()],
        )
        .unwrap();
    }
    tx.execute("DELETE FROM delivery WHERE thing_id = ?1", [seed.as_str()]).unwrap();
    tx.commit().unwrap();
}

// V1: a paged read returns its continuation; nothing infers the end from a count.

#[test]
fn what_is_owed_is_read_to_its_65th_key_at_the_consumer_s_page() {
    for (n, expected) in [(64, vec![64]), (65, vec![64, 1])] {
        let t = up();
        assert_eq!(t.page.get(), 200, "the consumer's default page");
        owed_keys(&t, n);
        let (sizes, keys) = pages(|after: Option<(AgentId, Option<u32>)>| t.k.w.n.b.read(|v| t.d.owing(v, &t.me(), after.as_ref().map(|(a, g)| (a, *g)), t.page.get())).unwrap());
        assert_eq!(sizes, expected, "{n} keys");
        assert_eq!(keys.len(), n);
    }
}

#[test]
fn the_roles_channels_are_read_to_the_65th_at_the_consumer_s_page() {
    for (n, expected) in [(64, vec![64]), (65, vec![64, 1])] {
        let t = up();
        let lead = t.crew.team.lead.id.clone();
        t.k.w.n.set_life(&lead, "closed", true, Some(1));
        let first = thing(&t.k.post(t.crew, Who::Human, Recipient::Teamlead, "for the role"));
        t.run();
        assert_eq!(t.state(&first).0, State::Unclaimed);
        let raw = t.k.w.n.raw();
        let cols = "owner, created_at, updated_at, kind, origin, by, recipient, project_id, agent_id, generation, turn, request, at_message, order_no, arrival_no, state, reason, handed_to, not_made, reply, taken_in, closed_try";
        let mut st = raw.prepare(&format!("INSERT INTO delivery(thing_id, intent_id, {cols}) SELECT ?1, ?2, {cols} FROM delivery WHERE thing_id = ?3")).unwrap();
        for _ in 0..n - 1 {
            st.execute([ThingId::new().as_str(), <workriver::ids::IntentId as workriver::ids::Fresh>::new().as_str(), first.as_str()]).unwrap();
        }
        drop(st);
        let (sizes, _) = pages(|after| t.k.w.n.b.read(|v| t.d.roles_unclaimed(v, &t.me(), after.as_ref(), t.page.get())).unwrap());
        assert_eq!(sizes, expected, "{n} channels");
    }
}

#[test]
fn a_channel_s_unclaimed_messages_are_read_to_the_65th_at_the_consumer_s_page() {
    for (n, expected) in [(64, vec![64]), (65, vec![64, 1])] {
        let t = up();
        let lead = t.crew.team.lead.id.clone();
        t.k.w.n.set_life(&lead, "closed", true, Some(1));
        let first = thing(&t.k.post(t.crew, Who::Human, Recipient::Teamlead, "for the role"));
        t.run();
        let raw = t.k.w.n.raw();
        let cols = "owner, created_at, updated_at, kind, origin, by, recipient, project_id, intent_id, agent_id, generation, turn, request, at_message, order_no, state, reason, handed_to, not_made, reply, taken_in, closed_try";
        let mut st = raw.prepare(&format!("INSERT INTO delivery(thing_id, arrival_no, {cols}) SELECT ?1, arrival_no + ?2, {cols} FROM delivery WHERE thing_id = ?3")).unwrap();
        for i in 1..n {
            st.execute(workriver_store::rusqlite::params![ThingId::new().as_str(), (i * 1000) as i64, first.as_str()]).unwrap();
        }
        drop(st);
        let d = t.row(&first);
        let (sizes, _) = pages(|after| t.k.w.n.b.read(|v| t.d.unclaimed(v, &t.me(), &Recipient::Teamlead, &d.project, d.intent.as_ref(), after, t.page.get())).unwrap());
        assert_eq!(sizes, expected, "{n} messages");
    }
}

#[test]
fn arrival_is_read_to_the_65th_at_the_consumer_s_page() {
    for (n, expected) in [(64, vec![64]), (65, vec![64, 1])] {
        let t = up();
        t.run();
        for i in 0..n {
            t.k.post(t.crew, Who::Human, Recipient::Agent(t.x()), &format!("one of many {i}"));
        }
        let side = t.me();
        let source = workriver_chat::Source::Project;
        let bound = t.k.w.n.b.read(|v| t.d.arrived_to(v, &side, source)).unwrap();
        let (sizes, _) = pages(|after: Option<i64>| t.k.w.n.b.read(|v| t.d.to_arrive(v, &side, source, after.or(bound), t.page.get())).unwrap());
        assert_eq!(sizes, expected, "{n} messages");
        t.tell(Event::Changed);
        t.run();
        assert_eq!(t.k.w.n.b.read(|v| t.d.to_arrive(v, &side, source, t.d.arrived_to(v, &side, source)?, t.page.get())).unwrap().items.len(), 0, "every one arrived");
    }
}

#[test]
fn the_take_backs_are_read_to_the_65th_at_the_consumer_s_page() {
    for (n, expected) in [(64, vec![64]), (65, vec![64, 1])] {
        let t = up();
        let x = t.x();
        started(&t, "h1");
        let posted: Vec<ThingId> = (0..n).map(|i| t.post(t.lead(), &x, &format!("to take back {i}"))).collect();
        assert!(posted.iter().all(|m| t.state(m).0 == State::Waiting));
        let raw = t.k.w.n.raw();
        for m in &posted {
            raw.execute("UPDATE message SET void_at = '2026-12-03T00:00:00Z' WHERE id = ?1", [m.as_str()]).unwrap();
        }
        let (sizes, _) = pages(|after| t.k.w.n.b.read(|v| t.d.withdrawn(v, &t.me(), after, t.page.get())).unwrap());
        assert_eq!(sizes, expected, "{n} take-backs");
    }
}

#[test]
fn the_dead_files_owed_are_read_past_a_full_page_at_the_consumer_s_page() {
    // This read is the agents' store's own, at the consumer's page (200).
    for (n, expected) in [(64, vec![64]), (65, vec![65]), (200, vec![200]), (201, vec![200, 1])] {
        let t = up();
        let raw = t.k.w.n.raw();
        for i in 0..n {
            raw.execute("INSERT INTO agent_unread(agent_id, generation) VALUES (printf('00000000-0000-7000-8000-%012x', ?1), 1)", [(i + 1) as i64]).unwrap();
        }
        let (sizes, _) = pages(|after| t.ag().unread_files(after.as_ref(), t.page.get()).unwrap());
        assert_eq!(sizes, expected, "{n} files");
        // The walk reads each to its end (stopped agents whose files are gone).
        let rows = raw
            .execute(
                "INSERT INTO agent(id, owner, created_at, updated_at, project_id, intent_id, role, name, harness, model, dir, generation, turn, state, state_since, started_by, machine_id)
                 SELECT u.agent_id, a.owner, a.created_at, a.updated_at, a.project_id, a.intent_id, 'worker', u.agent_id, a.harness, a.model, a.dir, 1, 1, 'stopped', a.state_since, a.started_by, a.machine_id
                 FROM agent_unread u JOIN agent a ON a.id = ?1",
                [t.x().as_str()],
            )
            .unwrap();
        assert_eq!(rows, n);
        t.tell(Event::Changed);
        t.run();
        assert_eq!(pages(|after| t.ag().unread_files(after.as_ref(), t.page.get()).unwrap()).1.len(), 0);
    }
}

/// The reviewer's case: a dead worker's user close behind 64 waiting messages of busy workers,
/// on the consumer's default page, ends in its own wake.
#[test]
fn a_user_s_close_behind_64_duties_is_served_at_the_default_page() {
    let t = up();
    let x = t.x();
    owed_keys(&t, 64);
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    let raw = t.k.w.n.raw();
    let workers = raw
        .execute(
            "INSERT INTO agent(id, owner, created_at, updated_at, project_id, intent_id, role, name, harness, model, dir, generation, turn, state, state_since, started_by, machine_id)
             SELECT d.agent_id, a.owner, a.created_at, a.updated_at, a.project_id, a.intent_id, 'worker', d.agent_id, a.harness, a.model, a.dir, 1, 1, 'working', a.state_since, a.started_by, a.machine_id
             FROM delivery d JOIN agent a ON a.id = ?1 WHERE d.state = 'waiting' AND d.agent_id LIKE '00000000-%'",
            [x.as_str()],
        )
        .unwrap();
    assert_eq!(workers, 64);
    let close = user_close(&t, &x, 1, &t.me());
    assert_eq!(t.state(&close).0, State::Effect, "the 65th key is read on its own wake");
}

// V3: one walk; a change during it starts one more whole walk; nothing more on unchanged rows.

/// `n` waiting messages for agents that do not exist, on the side whose owner is `owner`,
/// copied from the row of `seed`.
fn keys_of(t: &T, seed: &ThingId, owner: &str, from: usize, n: usize) {
    let raw = t.k.w.n.raw();
    for i in from..from + n {
        raw.execute(
            "INSERT INTO delivery(thing_id, owner, created_at, updated_at, kind, origin, by, project_id, order_no, arrival_no, state, agent_id)
             SELECT ?1, ?2, created_at, updated_at, 'message', origin, by, project_id, order_no, ?3, 'waiting', printf('ffffffff-0000-7000-8000-%012x', ?3) FROM delivery WHERE thing_id = ?4",
            workriver_store::rusqlite::params![ThingId::new().as_str(), owner, (i + 1) as i64, seed.as_str()],
        )
        .unwrap();
    }
    raw.execute("UPDATE delivery SET state = 'effect' WHERE thing_id = ?1", [seed.as_str()]).unwrap();
}

#[test]
fn a_walk_over_unchanged_rows_ends_whatever_the_phase_of_its_sides() {
    let t = up();
    let seed = message(&t, "seed");
    t.page.set(1);
    t.restart();
    let me = t.k.w.n.me.as_str().to_string();
    keys_of(&t, &seed, &me, 0, 10);
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Changed);
    assert!(h.walk_on, "ten keys at one a page are more than a pass reads");
    keys_of(&t, &seed, "hub", 100, 10);
    // Only the walk's own continuations come now: the rows do not change.
    let mut walks = Vec::new();
    for _ in 0..20 {
        let h = t.consumer.borrow_mut().handle(&t.ag(), Event::WalkOn);
        assert!(h.failures.is_empty(), "{:?}", h.failures);
        walks.push(h.walk_on);
        if !h.walk_on {
            break;
        }
    }
    assert_eq!(walks.last(), Some(&false), "the walk ends: {walks:?}");
    assert!(!t.consumer.borrow_mut().handle(&t.ag(), Event::WalkOn).walk_on, "an ended walk is not continued");
}

#[test]
fn a_close_behind_the_walk_s_cursor_is_served_on_its_own_wake() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    let seed = thing(&t.k.post(t.crew, Who::Human, Recipient::Agent(t.crew.y.id.clone()), "seed"));
    t.run();
    t.page.set(1);
    t.restart();
    let me = t.k.w.n.me.as_str().to_string();
    keys_of(&t, &seed, &me, 0, 10);
    assert!(t.consumer.borrow_mut().handle(&t.ag(), Event::Changed).walk_on, "the walk is under way, past x");
    let close = user_close(&t, &x, 1, &t.me());
    assert_eq!(t.state(&close).0, State::Effect, "the change came while the walk was past it: one more whole walk");
}

// V2: one function records a death, and its file is owed a read on every path.

fn unread_of(t: &T, a: &AgentId) -> Vec<(i64, i64)> {
    let raw = t.k.w.n.raw();
    let mut q = raw.prepare("SELECT generation, read FROM agent_unread WHERE agent_id = ?1").unwrap();
    q.query_map([a.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn the_sidecar_s_own_live_stopped_owes_the_file_a_read() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Stopped { seq: 100, reason: Some("the harness ended".into()) }) });
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(unread_of(&t, &x), vec![(1, 0)]);
    assert!(t.ag().resume(&t.crew.team.tl, &x).is_err(), "its file is not read to its end");
}

#[test]
fn a_death_recorded_again_owes_no_second_read() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    assert_eq!(unread_of(&t, &x), vec![(1, 1)], "read to its end");
    // Observed again, the same death is recorded again; its read, which would mark it read
    // again, fails here: what the record did is all there is.
    t.k.w.n.raw().execute_batch("CREATE TRIGGER no_read BEFORE UPDATE OF read ON agent_unread WHEN NEW.read = 1 BEGIN SELECT RAISE(ABORT, 'no read'); END").unwrap();
    t.deadline(&x);
    t.k.w.n.raw().execute_batch("DROP TRIGGER no_read").unwrap();
    assert_eq!(unread_of(&t, &x), vec![(1, 1)], "the same death again owes nothing");
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
}

/// The reviewer's case: a launch whose sidecar closed before the daemon applied its frames,
/// observed dead after a restart while the row is `starting` with no close: its file is owed
/// a read, which waits for the sender's stream and then records the close.
#[test]
fn a_launch_observed_dead_keeps_its_file_owed_until_read() {
    let t = T::new();
    let x = t.x();
    let y = t.crew.y.id.clone();
    t.m.dead.lock().unwrap().insert((x.clone(), 1));
    t.deadline(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    let msg = t.post(Who::Agent { id: y.clone(), role: Role::Worker }, &x, "before the close");
    assert_eq!(t.state(&msg).0, State::Waiting);
    let g = t.ag().resume(&t.crew.team.tl, &x).unwrap();
    assert_eq!(g, 2);
    t.handle(Event::Changed);
    t.carry_out();
    // The sweep before the spawn answered; its `Swept` handled: the spawn.
    t.before_answered(&x, 2);
    t.collect();
    {
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(&x).unwrap();
        car.conn = None;
        car.reconnects = false;
        car.r.step(Input::Disconnected);
        car.r.step(Input::Signal);
    }
    t.collect();
    assert!(t.rig(&x, |r| r.exited.is_some()));
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    away(&t, &y, true);
    t.cars.borrow_mut().get_mut(&x).unwrap().gone = true;
    t.m.dead.lock().unwrap().insert((x.clone(), g));
    t.restart();
    assert_eq!(unread_of(&t, &x), vec![(2, 0)], "its file is owed a read");
    assert!(t.ag().resume(&t.crew.team.tl, &x).is_err());
    t.deadlines.borrow_mut().clear();
    t.deadline(&x);
    assert!(t.deadlines.borrow().contains(&x), "observed again while its file waits");
    away(&t, &y, false);
    for _ in 0..3 {
        t.tell(Event::Changed);
        t.run();
    }
    assert!(t.agent(&x).accounted(), "the close its file holds is recorded");
    assert_eq!(t.state(&msg), (State::Moot, Some(Reason::AgentClosed)));
}

/// A launch observed dead whose file holds no close: once read to its end, the launch is
/// claimed again as before (12.4), not held.
#[test]
fn a_launch_observed_dead_with_nothing_in_its_file_is_claimed_again_after_the_read() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    let g = t.ag().resume(&t.crew.team.tl, &x).unwrap();
    t.cars.borrow_mut().get_mut(&x).unwrap().gone = true;
    t.k.w.n.raw().execute("UPDATE agent SET state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.m.dead.lock().unwrap().insert((x.clone(), g));
    t.restart_quiet();
    for _ in 0..3 {
        t.tell(Event::Changed);
        t.run();
        for a in t.deadlines.borrow_mut().drain(..).collect::<Vec<_>>() {
            t.tell(Event::Look { agent: a });
        }
        t.run();
    }
    assert_eq!(t.agent(&x).generation, g + 1, "claimed again once its file was read");
    assert_eq!(unread_of(&t, &x), vec![(g as i64, 1)]);
}

// V4: a hello that fails before it is taken ends nothing of the binding there.

#[test]
fn a_hello_that_fails_before_it_is_taken_leaves_the_bound_one_and_its_streak_alone() {
    let t = up();
    let x = t.x();
    let m = message(&t, "one");
    refusal_that_fails(&t, &m);
    t.connect(&x);
    t.run();
    assert_eq!(t.failures.borrow().len(), 2);
    hello_again(&t, &x, agents::Conn(9130), 100, None);
    let healthy = t.consumer.borrow().bound(&x);
    let mut hello = t.rig(&x, |r| r.sent.iter().find_map(|f| match f {
        ToDaemon::Hello(h) => Some(h.clone()),
        _ => None,
    }))
    .unwrap();
    hello.session = Some("fresh session value".into());
    t.k.w.n.raw().execute_batch("CREATE TRIGGER fail_hello BEFORE UPDATE OF session ON agent BEGIN SELECT RAISE(ABORT, 'temporary'); END").unwrap();
    t.handle(Event::Connected { conn: agents::Conn(9131), agent: x.clone(), generation: 1, hello: Box::new(hello) });
    t.k.w.n.raw().execute_batch("DROP TRIGGER fail_hello").unwrap();
    assert_eq!(t.failures.borrow().len(), 3);
    assert_eq!(t.consumer.borrow().bound(&x), healthy, "the bound connection is not the failed hello's to end");
    // Its own end, normal, breaks the streak.
    t.handle(Event::Disconnected { conn: agents::Conn(9130) });
    let refusal = t.rig(&x, |r| r.sent.iter().rev().find(|f| matches!(f, ToDaemon::Outcome { .. })).unwrap().clone());
    let conn = agents::Conn(9132);
    hello_again(&t, &x, conn, 100, None);
    t.handle(Event::Frame { conn, frame: Decoded::Known(refusal.clone()) });
    t.k.w.n.raw().execute_batch("DROP TRIGGER permanent").unwrap();
    let conn = agents::Conn(9133);
    hello_again(&t, &x, conn, 100, None);
    t.handle(Event::Frame { conn, frame: Decoded::Known(refusal) });
    assert_eq!(t.state(&m).0, State::NoEffect, "two failures, a clean end, one failure: not passed over");
}

// V5: the in-progress arm's index holds only that arm's rows.

#[test]
fn one_key_of_what_is_owed_costs_the_same_however_many_closes_are_handed() {
    let mut costs = Vec::new();
    for n in [100, 1000, 10000] {
        let t = up();
        let seed = message(&t, "seed");
        let raw = t.k.w.n.raw();
        raw.execute("DELETE FROM delivery WHERE thing_id <> ?1", [seed.as_str()]).unwrap();
        raw.execute("UPDATE delivery SET state = 'effect' WHERE thing_id = ?1", [seed.as_str()]).unwrap();
        let tx = raw.unchecked_transaction().unwrap();
        for i in 0..n {
            tx.execute(
                "INSERT INTO delivery(thing_id, owner, created_at, updated_at, kind, origin, by, project_id, order_no, arrival_no, state, agent_id, generation, handed_to)
                 SELECT ?1, owner, created_at, updated_at, 'close', origin, by, project_id, order_no, ?2, 'handed', ?3, 1, 1 FROM delivery WHERE thing_id = ?4",
                workriver_store::rusqlite::params![ThingId::new().as_str(), (1000 + i) as i64, <AgentId as workriver::ids::Fresh>::new().as_str(), seed.as_str()],
            )
            .unwrap();
        }
        tx.commit().unwrap();
        drop(raw);
        let (page, cost) = steps(&t, |v| t.d.owing(v, &t.me(), None, 1).unwrap());
        assert_eq!(page.items.len(), 1);
        costs.push(cost);
    }
    eprintln!("one key amid 100 / 1000 / 10000 handed closes, VM steps: {costs:?}");
    assert!(costs[2] <= costs[0] * 2, "one key examines every later close: {costs:?}");
}

// Guards the reviewer ran (passing at the review).

#[test]
fn a_hello_reads_from_the_start_of_a_file_only_one_stream_knows() {
    let t = up();
    let a = manager_up(&t);
    let conn = t.consumer.borrow().bound(&a).unwrap().0;
    t.handle(Event::Frame { conn, frame: Decoded::Unknown { method: None, seq: Some(100) } });
    for (i, current) in ["machine", "project"].iter().enumerate() {
        t.k.w.n
            .raw()
            .execute(
                "UPDATE agent_position SET file = CASE WHEN stream = ?1 THEN 'current' ELSE 'older' END, seq = CASE WHEN stream = ?1 THEN 7 ELSE 100 END WHERE agent_id = ?2",
                [*current, a.as_str()],
            )
            .unwrap();
        let conn = agents::Conn(9280 + i as u64);
        t.m.out.lock().unwrap().clear();
        hello_again(&t, &a, conn, 101, Some("current"));
        let after = t.m.out.lock().unwrap().iter().find_map(|f| match f {
            Out::Publish(c, p::FromDaemon::Events { after }) if *c == conn => Some(*after),
            _ => None,
        });
        assert_eq!(after, Some(0), "only {current} knows this file");
    }
}

#[test]
fn a_dead_generation_with_no_file_does_not_hold_the_next() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.m.files.lock().unwrap().remove(&(x.clone(), 1));
    t.kill(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
}

/// The consumer's claim of one channel goes past a page: a full page of the role's messages
/// that wait for a stream (nothing of them is written, so no change wakes another walk) does
/// not hold the 65th, which ends at once.
#[test]
fn every_unclaimed_message_of_a_channel_is_claimed_past_a_page() {
    let t = up();
    let w = &t.k.w;
    let lead = t.crew.team.lead.id.clone();
    w.n.set_life(&lead, "closed", true, Some(1));
    let y = t.crew.y.id.clone();
    let from_y: Vec<ThingId> = (0..64).map(|i| thing(&t.k.post(t.crew, Who::Agent { id: y.clone(), role: Role::Worker }, Recipient::Teamlead, &format!("from y {i}")))).collect();
    t.run();
    // Arrived after the 64: the channel's 65th.
    let from_user = thing(&t.k.post(t.crew, Who::Human, Recipient::Teamlead, "from the user"));
    t.run();
    let arrival = |m: &ThingId| t.row(m).arrival_no;
    assert!(from_y.iter().all(|m| arrival(m) < arrival(&from_user)));
    assert!(from_y.iter().all(|m| t.state(m).0 == State::Unclaimed));
    assert_eq!(t.state(&from_user).0, State::Unclaimed);
    away(&t, &y, true);
    w.work().abandon(&w.mc, &t.crew.team.intent, None).unwrap();
    w.work().stop_team(&workriver::access::Caller::workriver(), &t.crew.team.intent).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.state(&from_user), (State::Moot, Some(Reason::IntentAbandoned)), "the 65th, behind a page that waits");
    assert!(from_y.iter().all(|m| t.state(m).0 == State::Unclaimed), "y's wait for y's stream");
}

// ---- the launch deadline (sidecar.md 2.7) -----------------------------------------------

/// A launch deadline whose read fails is not used up: the consumer asks for it again, for
/// that generation, and a later read settles it (review of the real runtime, P2-6).
#[test]
fn a_launch_deadline_whose_read_fails_is_kept_until_a_read_settles_it() {
    let t = T::new();
    let x = t.x();
    let g = t.agent(&x).generation;
    let raw = t.k.w.n.raw();
    raw.execute_batch("ALTER TABLE agent RENAME TO agent_away").unwrap();
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::LaunchDue { agent: x.clone(), generation: g });
    raw.execute_batch("ALTER TABLE agent_away RENAME TO agent").unwrap();
    assert!(!h.failures.is_empty(), "the read failed");
    assert_eq!(h.launches_again, vec![(x.clone(), g)], "the deadline is asked for again");
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::LaunchDue { agent: x.clone(), generation: g });
    assert!(h.failures.is_empty() && h.launches_again.is_empty(), "a read that settles it asks for nothing more");
}

// ---- S3 (sidecar.md 14.1.3, commit 3): the version, from the real read of the list --------

/// A world whose runtime names the second marker for [`MEASURED`] alone, `x`'s harness on the
/// session `s-x` with `version`, and one process standing by that carries only
/// `FAKE_SESSION=s-x`.
fn listing_world(version: Option<&str>) -> T {
    let t = T::new();
    t.m.one_version.store(true, std::sync::atomic::Ordering::SeqCst);
    t.m.standing.lock().unwrap().push(("FAKE_SESSION".into(), "s-x".into(), 30));
    let x = t.x();
    t.sessions.borrow_mut().insert(x.clone(), "s-x".into());
    t.versions.borrow_mut().insert(x.clone(), version.map(str::to_owned));
    t.sidecar(&x, 1);
    t.run();
    // The row of a generation that is not `starting` takes the version from a `hello`: the
    // sidecar connects again once its harness is up.
    t.cut(&x);
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = true;
    t.connect(&x);
    t.run();
    assert_eq!((t.agent(&x).state, t.agent(&x).runs_version), (AgentState::Idle, version.map(str::to_owned)));
    t
}

/// The list's entries of the process standing by.
fn standing(t: &T) -> Vec<agents::Listed> {
    t.ag().processes().unwrap().entries.into_iter().filter(|e| e.entry.pid == 30).collect()
}

/// `x` of [`listing_world`] with `first`, killed and claimed for generation 2, whose harness
/// reports `then`: up by a `state`, or (`by_hello`) while its sidecar had no connection, which
/// connects then. The entries before generation 2 was up, and after.
fn claimed(first: Option<&str>, then: Option<&str>, by_hello: bool) -> (Vec<agents::Listed>, Vec<agents::Listed>, AgentId) {
    let t = listing_world(first);
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    t.versions.borrow_mut().insert(x.clone(), then.map(str::to_owned));
    t.defer_up.set(true);
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
    t.tell(Event::Changed);
    t.run();
    let a = t.agent(&x);
    assert_eq!((a.generation, a.runs_version.clone()), (2, None), "claimed, its row without the new generation's version");
    let before = standing(&t);
    if by_hello {
        t.cut(&x);
    }
    t.harness_up(&x);
    if by_hello {
        t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = true;
        t.connect(&x);
    }
    t.run();
    assert_eq!(t.agent(&x).runs_version, then.map(str::to_owned), "by_hello {by_hello}");
    (before, standing(&t), x)
}

#[test]
fn s3_the_list_asks_with_the_rows_version() {
    for (version, listed) in [(Some(MEASURED), true), (Some("2.0"), false), (None, false)] {
        let t = listing_world(version);
        let l = standing(&t);
        assert_eq!(l.len(), usize::from(listed), "{version:?}: {l:?}");
        if listed {
            assert_eq!((l[0].listed, &l[0].entry.agent), (agents::ListedAs::Generation, &t.x()));
        }
    }
}

#[test]
fn s3_a_claimed_agent_is_asked_for_once_its_row_has_the_version() {
    for by_hello in [false, true] {
        let (before, after, x) = claimed(Some(MEASURED), Some(MEASURED), by_hello);
        assert!(before.is_empty(), "by_hello {by_hello}: not listed while the row has no version: {before:?}");
        assert_eq!(after.len(), 1, "by_hello {by_hello}: {after:?}");
        assert_eq!((after[0].listed, &after[0].entry.agent), (agents::ListedAs::Generation, &x));
    }
}

#[test]
fn s3_a_leftover_is_listed_by_the_present_generations_version_alone() {
    // Left by a generation that reported another version; the present one has that version:
    // listed as a process of the agent's session.
    let (_, after, x) = claimed(Some("2.0"), Some(MEASURED), false);
    assert_eq!(after.len(), 1, "{after:?}");
    assert_eq!((after[0].listed, &after[0].entry.agent), (agents::ListedAs::Generation, &x));
    // The reverse: not listed.
    let (_, after, _) = claimed(Some(MEASURED), Some("2.0"), false);
    assert!(after.is_empty(), "{after:?}");
}

#[test]
fn s3_a_row_whose_version_alone_changes_between_the_reads_is_read_again() {
    let t = listing_world(Some("2.0"));
    let x = t.x();
    let raw = t.k.w.n.raw();
    let id = x.as_str().to_string();
    *t.m.during.lock().unwrap() = Some(Box::new(move || {
        assert_eq!(raw.execute("UPDATE agent SET runs_version = ?1 WHERE id = ?2", [MEASURED, id.as_str()]).unwrap(), 1);
    }));
    let l = standing(&t);
    assert_eq!(l.len(), 1, "the later version's entry: {l:?}");
    assert_eq!((l[0].listed, &l[0].entry.agent), (agents::ListedAs::Generation, &x));
}
