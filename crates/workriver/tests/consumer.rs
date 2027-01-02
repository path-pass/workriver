//! The daemon's consumer over the real delivery module, `agents`' rows and chat, with the
//! real sidecar core over a real file (the fake harness) in each sidecar's place: the frames
//! go both ways as the daemon's queue and its connections would carry them.
//!
//! A table with one case per line of delivery.md sections 5 and 8 that a frame drives
//! (frame → entry → row); one test per kind from its post to its end; the daemon's restart and a sidecar's
//! death in the middle; an entry that needs a row that is not there; a superseded connection.

mod alone;
mod node;
#[path = "consumer/schedules.rs"]
mod schedules;

use node::daemon::*;
use node::deliver::thing;
use node::stand::RESTART;
use serde_json::json;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, SystemTime};
use workriver::access::{Error, Role};
use workriver::agents::{self, AgentState, Event};
use workriver::delivery::{self, Order, State, reason};
use workriver::ids::{AgentId, ThingId};
use workriver::work::Cause;
use workriver_chat::{Recipient, Who};
use workriver_sidecar::core::{Input, Timer};
use workriver_sidecar::protocol::{self as p, ToDaemon};
use workriver_unit::Backend;

// ---- frame → entry → row: one case per line of delivery.md sections 5 and 8 ----------------

#[test]
fn an_entry_keeps_an_unknown_reason_out_of_every_message() {
    let t = up();
    let m = message(&t, "one");
    let why = "first line\nsecond line";
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    t.handle(Event::Frame { conn, frame: ended(t.row(&m).action(), p::EntryResult::NotDone, Some(why), Some(1)) });
    t.no_failures();
    assert_eq!(t.state(&m), (State::NotDone, Some(why.into())));
    let n = &t.k.w.n;
    let notices = n.posted("delivery_failed");
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].text, format!("Your message {m} was not delivered."));
    assert!(n.messages().iter().all(|m| !m.text.contains("first line") && !m.text.contains("second line")));
}

#[test]
fn row_14_a_refused_message_is_no_effect_refused() {
    let t = up();
    let m = message(&t, "one");
    t.line(&t.x(), json!({"t": "refused", "id": t.row(&m).action(), "error": "no"}));
    assert_eq!(t.state(&m), (State::NotDone, Some(reason::REFUSED.to_string())));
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
    let a = t.order(&t.x(), 1, Order::Answer { request: seq });
    assert_eq!(t.state(&a).0, State::Effect, "written whole, with no reply to come");
    t.no_failures();
}

#[test]
fn row_21_a_stop_interrupts_its_turn_and_is_effect() {
    let t = up();
    started(&t, "h1");
    assert_eq!(t.agent(&t.x()).turn, 1);
    let tl = &t.crew.team.tl;
    let stopping = t.ag().stop_turn(tl, &t.x(), 1, 1).unwrap();
    t.run();
    let s = t.k.w.n.b.read(|v| {
        let mut st = v.conn().prepare("SELECT thing_id FROM delivery WHERE kind = 'stop'").unwrap();
        let s: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        Ok::<_, workriver_unit::Fault>(s)
    });
    let s = ThingId::parse(&s.unwrap()[0]).unwrap();
    assert_eq!(stopping.0, t.row(&s).action(), "the stop waits under its row's id");
    t.line(&t.x(), json!({"t": "interrupted", "turn": "h1"}));
    assert_eq!(t.state(&s).0, State::Effect, "the interrupt was written");
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    assert_eq!(t.state(&s).0, State::Effect);
    t.no_failures();
}

/// W28 on T15's route function: the user stops any agent's turn; the stop's row is all of it
/// (`local`, by the user). A turn that ended is not stopped.
#[test]
fn w28_the_user_stops_a_running_turn_and_not_one_that_ended() {
    let t = up();
    started(&t, "h1");
    let user = &t.k.w.user;
    let _ = t.ag().stop_turn(user, &t.x(), 1, 1).unwrap();
    t.run();
    let raw = t.k.w.n.raw();
    let s: (String, String, String) = raw.query_row("SELECT thing_id, origin, by FROM delivery WHERE kind = 'stop'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!((s.1.as_str(), s.2.as_str()), ("local", "human"));
    let s = ThingId::parse(&s.0).unwrap();
    t.line(&t.x(), json!({"t": "interrupted", "turn": "h1"}));
    assert_eq!(t.state(&s).0, State::Effect);
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    let _ = t.ag().stop_turn(user, &t.x(), 1, 1).unwrap();
    t.run();
    let again: String = raw.query_row("SELECT thing_id FROM delivery WHERE kind = 'stop' ORDER BY no DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert_eq!(t.state(&ThingId::parse(&again).unwrap()), (State::NotDone, Some(reason::TURN_ENDED.to_string())));
    t.no_failures();
}

/// W28 and T15 on one route function: a stop of a start the agent has not reached is
/// refused, as W29 and T16 refuse its close, for the user and the teamlead alike, and nothing
/// is written. The reviewer's probe: the user's stop of the present start + 50 answered and
/// stayed `waiting` for ever.
#[test]
fn a_stop_of_a_start_that_does_not_exist_is_refused_and_writes_nothing() {
    let t = up();
    started(&t, "h1");
    let g = t.agent(&t.x()).generation;
    assert!(t.ag().stop_turn(&t.k.w.user, &t.x(), g + 50, 1).is_err(), "the user's");
    assert!(t.ag().stop_turn(&t.crew.team.tl, &t.x(), g + 1, 1).is_err(), "the teamlead's");
    let raw = t.k.w.n.raw();
    let stops: i64 = raw.query_row("SELECT COUNT(*) FROM delivery WHERE kind = 'stop'", [], |r| r.get(0)).unwrap();
    assert_eq!(stops, 0, "nothing written");
    t.no_failures();
}

/// W29 on T16's route function, a start that is over and not accounted for (its process died
/// and the manager was started again, X10): the user's close of it is `effect` at its write
/// (delivery.md R8), looked at as its unit commits, before any step of the consumer; no sweep
/// is asked for it; the newer start, its row and the start request it has not taken up yet are
/// untouched: the close takes no mark up (data.md 6.1).
#[test]
fn w29_the_user_s_close_of_an_older_start_not_accounted_for_is_over_at_once() {
    let t = up();
    let manager = manager_up(&t);
    let g = t.agent(&manager).generation;
    lose(&t, &manager);
    t.m.dead.lock().unwrap().insert((manager.clone(), g));
    t.deadline(&manager);
    waited(&t, &manager, PAST);
    let raw = t.k.w.n.raw();
    // A start request of the project the newer start has not taken up.
    raw.execute("UPDATE project SET start_try = start_try + 1 WHERE id = ?1", [t.k.w.project.as_str()]).unwrap();
    let before = t.agent(&manager);
    assert_eq!((before.generation, before.closed_generation), (g + 1, None), "g + 1 started again, g's close never asked");
    t.sweeps.borrow_mut().clear();
    assert_eq!(t.ag().close(&t.k.w.user, &manager, g).unwrap(), agents::CloseAccepted::Over);
    let c: String = raw.query_row("SELECT thing_id FROM delivery WHERE kind = 'close' AND generation = ?1", [g], |r| r.get(0)).unwrap();
    let c = ThingId::parse(&c).unwrap();
    assert_eq!(t.state(&c).0, State::Effect, "effect at its write");
    t.run();
    assert!(t.sweeps.borrow().iter().all(|(a, _)| a.0 != t.row(&c).action()), "no sweep is asked for it");
    let after = t.agent(&manager);
    assert_eq!((after.generation, after.state, after.launch_try), (before.generation, before.state, before.launch_try), "the newer start, and the request it has not taken up, untouched");
    assert_eq!(closes(&t, &manager).len(), 1, "no close of the newer start");
    t.no_failures();
}

/// W29 on T16's route function, a start whose close is accounted for, the present one or an
/// older one: `already_closed`, and a refused request writes nothing (the manager,
/// 2026-12-09).
#[test]
fn w29_the_user_s_close_of_a_start_whose_close_is_accounted_for_writes_nothing() {
    let t = up();
    let (manager, g) = manager_closed_to_effect(&t, delivery::Sender::User);
    assert!(t.agent(&manager).accounted(), "the present start's close is accounted for");
    assert_eq!(t.ag().close(&t.k.w.user, &manager, g).unwrap(), agents::CloseAccepted::AlreadyClosed);
    assert_eq!(closes(&t, &manager).len(), 1, "nothing written for the present start");
    t.no_failures();
    let t = up();
    let manager = manager_up(&t);
    let g = t.agent(&manager).generation;
    lose(&t, &manager);
    close_by(&t, &manager, g, delivery::Sender::System);
    t.m.dead.lock().unwrap().insert((manager.clone(), g));
    t.deadline(&manager);
    t.tell(Event::Changed);
    t.run();
    let before = t.agent(&manager);
    assert_eq!((before.closed_generation, before.generation), (Some(g), g + 1), "g accounted for, g + 1 claimed");
    assert_eq!(t.ag().close(&t.k.w.user, &manager, g).unwrap(), agents::CloseAccepted::AlreadyClosed);
    assert_eq!(closes(&t, &manager).len(), 1, "nothing written for the older start");
    t.no_failures();
}

/// W29 on T16's route function: the user closes the present start; its row is `local`, by the
/// user, and the close is carried out as any close.
#[test]
fn w29_the_user_closes_the_present_start() {
    let t = up();
    assert_eq!(t.ag().close(&t.k.w.user, &t.x(), 1).unwrap(), agents::CloseAccepted::Waits);
    t.run();
    let raw = t.k.w.n.raw();
    let c: (String, String, String) = raw.query_row("SELECT thing_id, origin, by FROM delivery WHERE kind = 'close'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!((c.1.as_str(), c.2.as_str()), ("local", "human"));
    assert_eq!(t.state(&ThingId::parse(&c.0).unwrap()).0, State::Effect);
    assert_eq!(t.agent(&t.x()).state, AgentState::Closed);
    assert!(t.ag().close(&t.k.w.user, &t.x(), 2).is_err(), "no such start");
    t.no_failures();
}

#[test]
fn row_13_a_close_ends_by_closed_and_closes_the_row() {
    let t = up();
    let accepted = t.ag().close(&t.crew.team.tl, &t.x(), 1).unwrap();
    assert_eq!(accepted, agents::CloseAccepted::Waits);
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
fn a_frame_below_the_position_changes_nothing_and_the_position_moves_with_each_entry() {
    let t = up();
    let m = message(&t, "one");
    started(&t, "h1");
    let (g, at) = t.position(&t.x()).expect("a position");
    assert_eq!(g, 1);
    t.line(&t.x(), json!({"t": "output", "turn": "h1", "text": "ok"}));
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "completed"}));
    let (_, after) = t.position(&t.x()).unwrap();
    assert!(after > at, "the turn's end moved the position: {at} → {after}");
    // The same frames again (a sidecar that sends from an earlier position): nothing moves.
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    let again: Vec<ToDaemon> = t.rig(&t.x(), |r| r.sent.iter().filter(|f| f.seq().is_some()).cloned().collect());
    for f in again {
        t.tell(Event::Frame { conn, frame: f });
    }
    t.run();
    assert_eq!(t.state(&m).0, State::Effect);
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
    t.tell(Event::Disconnected { conn: old });
    t.tell(Event::LinkLost { conn: old });
    t.tell(Event::Frame { conn: old, frame: ended(action, p::EntryResult::NotDone, Some(reason::REFUSED), None) });
    t.run();
    assert_eq!(t.state(&m).0, State::Begun, "a frame of the old connection is no report");
    assert_eq!(t.consumer.borrow().bound(&t.x()).unwrap().0, new);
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
    assert_eq!(t.state(&n).0, State::Begun);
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
    assert_eq!(t.state(&second).0, State::Begun, "the sidecar's next take hands the second");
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
    assert_eq!(t.state(&m).0, State::Begun, "nothing is known before the sidecar binds");
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = true;
    t.run();
    assert_eq!(t.state(&m).0, State::Effect, "the events above the position are sent and applied");
    t.no_failures();
}

#[test]
fn the_sidecar_dies_with_frames_it_never_sent_and_nothing_is_judged_from_them() {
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
    assert_eq!(t.state(&m).0, State::Begun, "nobody ends what a dead start began: its next start does (R7)");
    t.no_failures();
}

#[test]
fn a_message_not_yet_handed_waits_for_the_next_start_when_its_start_dies() {
    let t = up();
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = false;
    let m = t.send(t.lead(), Recipient::Agent(t.x()), "one");
    let m = thing(&m);
    // Its sidecar is killed before the message arrives and is handed.
    t.kill(&t.x());
    t.run();
    assert_eq!(t.state(&m).0, State::Waiting, "row 10: a waiting message belongs to the agent");
    t.no_failures();
}

#[test]
fn a_close_of_a_generation_that_died_is_the_daemons_and_ends_when_swept() {
    let t = up();
    t.cars.borrow_mut().get_mut(&t.x()).unwrap().reconnects = false;
    t.kill(&t.x());
    let accepted = t.ag().close(&t.crew.team.tl, &t.x(), 1).unwrap();
    assert_eq!(accepted, agents::CloseAccepted::Waits);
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

/// The pass reads its rows again after its reactions; a failure of that read is the first
/// read's failure (logged, the pass again), never the rows from before the reactions. Here
/// the manager's recovery (a reaction) brings in a row whose id does not read. Red: no
/// failure, the stale rows taken.
#[test]
fn a_failed_read_of_the_pass_s_rows_after_its_reactions_runs_the_pass_again() {
    let t = up();
    let m = t.k.w.manager.id.clone();
    let raw = t.k.w.n.raw();
    raw.execute("UPDATE agent SET state = 'stopped' WHERE id = ?1", [m.as_str()]).unwrap();
    raw.execute_batch(&format!(
        "CREATE TRIGGER unreadable AFTER UPDATE ON agent WHEN NEW.id = '{m}' AND NEW.generation = 2 BEGIN
            INSERT OR IGNORE INTO agent SELECT 'not an id', created_at, updated_at, project_id, '{}', 'worker', machine_id, name, harness, model, dir,
                runs_model, runs_version, session, generation, turn, state, state_since, unusable_reason, unusable_since, started_by,
                closed_generation, close_outcome, start_error, launch_try, blind_task_id, ended_turn, harness_error, up_since, short_runs FROM agent WHERE id = NEW.id;
         END",
        t.crew.team.intent
    ))
    .unwrap();
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Changed, t.clock.get());
    assert_eq!(t.agent(&m).generation, 2, "recovered: the reaction ran after the first read");
    assert!(h.failures.iter().any(|f| f.starts_with("the pass's rows")), "{:?}", h.failures);
    assert!(h.pass_again);
}

/// A report of a bound agent whose row is not there cannot be applied: a fault, logged, and
/// the binding ends (sidecar.md 3.5), never applied as nothing with the binding left up. Red:
/// the frame passed over and the binding kept.
#[test]
fn a_report_of_a_bound_agent_whose_row_is_gone_is_a_fault_and_ends_the_binding() {
    let t = up();
    let x = t.x();
    assert!(t.consumer.borrow().bound(&x).is_some());
    let raw = t.k.w.n.raw();
    raw.execute("DELETE FROM agent WHERE id = ?1", [x.as_str()]).unwrap();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Frame { conn, frame: ToDaemon::Compacted { seq: 100 } }, t.clock.get());
    assert!(h.failures.iter().any(|f| f.contains(x.as_str())), "a fault that names the agent: {:?}", h.failures);
    assert!(t.consumer.borrow().bound(&x).is_none(), "the binding ends");
}

/// An entry whose notice to its sender needs a row that is not there is a fault: nothing of
/// it is written, the position does not move, and the binding ends (one store: no frame is
/// held for a row to arrive). Its sidecar states it again after its next `hello`.
#[test]
fn an_entry_whose_notice_needs_a_row_that_is_not_there_is_a_fault_and_ends_the_binding() {
    let t = up();
    let y = t.crew.y.id.clone();
    let m = t.post(Who::Agent { id: y.clone(), role: Role::Worker }, &t.x(), "from y");
    assert_eq!(t.state(&m).0, State::Begun);
    t.k.w.n.raw().execute("DELETE FROM agent WHERE id = ?1", [y.as_str()]).unwrap();
    let at = t.position(&t.x());
    // Ended not done: its notice goes to the sender, whose row is gone.
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    let refused = p::EntryState::Ended { result: p::EntryResult::NotDone, reason: Some(reason::REFUSED.to_string()) };
    let frame = ToDaemon::Entry(p::Entry { id: t.row(&m).action(), state: refused, generation: Some(1), turn: Some(1) });
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Frame { conn, frame }, t.clock.get());
    assert!(h.failures.iter().any(|f| f.contains(y.as_str())), "a fault that names the missing row: {:?}", h.failures);
    assert_eq!(t.state(&m).0, State::Begun, "nothing of the end was written");
    assert_eq!(t.position(&t.x()), at, "the position did not move");
    assert!(t.consumer.borrow().bound(&t.x()).is_none(), "the binding ends");
}

// ---- no fence: a close arrived and not withdrawn is the keeper's own rows -------------------

/// The states of the close deliveries of `a`, in the order they arrived.
fn closes(t: &T, a: &AgentId) -> Vec<State> {
    let raw = t.k.w.n.raw();
    let mut st = raw.prepare("SELECT state FROM delivery WHERE kind = 'close' AND agent_id = ?1 ORDER BY no").unwrap();
    st.query_map([a.as_str()], |r| Ok(State::from_code(&r.get::<_, String>(0)?).unwrap())).unwrap().map(Result::unwrap).collect()
}

#[test]
fn x12_closes_an_archived_project_s_manager_once_and_writes_no_fence_at_arrival() {
    let t = up();
    let w = &t.k.w;
    let manager = w.manager.id.clone();
    workriver::projects::archive_project(w.n.b, &w.user, &w.project).unwrap();
    t.handle(Event::Changed);
    t.no_failures();
    assert_eq!(closes(&t, &manager).len(), 1, "its close arrived");
    assert_eq!(t.agent(&manager).closed_generation, None, "no fence is written at arrival");
    // Run again, it closes none twice.
    t.handle(Event::Changed);
    assert_eq!(closes(&t, &manager).len(), 1);
}

/// The machine the user moves a manager to (W2a), with its own data directory, over the one
/// store: `agents` as that machine runs it.
struct There {
    here: workriver::projects::Here,
    data: tempfile::TempDir,
}

impl There {
    fn new() -> There {
        let me = node::mid(node::B);
        There { here: workriver::projects::Here { me }, data: tempfile::TempDir::new().unwrap() }
    }

    /// `agents` of this machine.
    fn ag<'a>(&'a self, t: &'a T) -> agents::Agents<'a, workriver::store::Sqlite> {
        agents::Agents { here: &self.here, data: self.data.path(), ..t.ag() }
    }

    /// This machine's daemon starting: its consumer's first pass.
    fn pass(&self, t: &T) {
        let (_, h) = agents::Consumer::begin(&self.ag(t), t.clock.get()).unwrap();
        assert!(h.failures.is_empty(), "{:?}", h.failures);
    }

    /// W2a, as its unit writes it: the manager's `machine_id` this machine, its `session`
    /// emptied (data.md 2; decision 185).
    fn moved(&self, t: &T, manager: &AgentId) {
        t.k.w.n.raw().execute("UPDATE agent SET machine_id = ?1, session = NULL WHERE id = ?2", [self.here.me.as_str(), manager.as_str()]).unwrap();
    }
}

fn manager_dir(data: &std::path::Path, project: &workriver::ids::ProjectId) -> String {
    workriver::projects::manager_dir(data, project).display().to_string()
}

/// X12 with data.md 2 and permissions.md W2a: a manager is claimed by the machine its row
/// names, which the user moves, not by its project's; and its start works where the claiming
/// machine's data puts it, never at the path of a start on another machine.
#[test]
fn a_manager_moved_to_another_machine_is_started_there_in_that_machines_folder() {
    let t = up();
    let w = &t.k.w;
    let new = workriver::projects::NewProject { title: "two".into(), manager: node::world::model("claude", None), lead: node::world::model("codex", None) };
    let p = workriver::projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &new).unwrap();
    let m = w.n.b.read(|v| agents::role(w.n.b, v, &p, None)).unwrap().expect("the project's manager row").id;
    t.handle(Event::Changed);
    t.no_failures();
    let row = t.agent(&m);
    assert_eq!((row.generation, row.machine.as_ref()), (1, Some(&w.here.me)), "its row names this machine: its manager is claimed");
    assert_eq!(row.start.unwrap().dir, manager_dir(w.n.dir.path(), &p));
    // Closed by workriver, its close accounted for; then the user moves it.
    w.n.set_life(&m, "closed", false);
    let there = There::new();
    there.moved(&t, &m);
    t.handle(Event::Changed);
    assert_eq!((t.agent(&m).generation, t.agent(&m).state), (1, AgentState::Closed), "the machine it left does not claim it");
    there.pass(&t);
    let row = t.agent(&m);
    assert_eq!((row.generation, row.machine.as_ref(), row.state), (2, Some(&there.here.me), AgentState::Starting));
    assert_eq!(row.start.unwrap().dir, manager_dir(there.data.path(), &p), "derived on the machine that starts it");
}

/// X10 with data.md 2 and W2a: a manager whose process died is started again by the machine
/// its row names, in that machine's folder for it, not by its project's machine.
#[test]
fn a_dead_manager_moved_to_another_machine_is_recovered_there_in_that_machines_folder() {
    let t = up();
    let w = &t.k.w;
    let m = w.manager.id.clone();
    w.n.raw().execute("UPDATE agent SET state = 'stopped', short_runs = 4 WHERE id = ?1", [m.as_str()]).unwrap();
    let there = There::new();
    there.moved(&t, &m);
    t.handle(Event::Changed);
    assert_eq!((t.agent(&m).generation, t.agent(&m).state), (1, AgentState::Stopped), "the machine it left does not hold it");
    there.pass(&t);
    let row = t.agent(&m);
    assert_eq!((row.generation, row.machine.as_ref()), (2, Some(&there.here.me)));
    assert_eq!(row.short_runs, 4, "a move is no start of the user's");
    assert_eq!(row.start.unwrap().dir, manager_dir(there.data.path(), &w.project), "derived on the machine that starts it");
}

/// The user's start again of a working team's stopped teamlead (W13) that X1 has not taken up
/// when X10 runs, by a store fault here: X10 leaves the teamlead to X1, whose claim in the next
/// pass is the request's and counts from the first. One generation for the one request, and the
/// team is off the start list (a pass again changes nothing).
#[test]
fn x10_leaves_a_teamlead_the_user_asked_to_start_to_x1() {
    let t = up();
    let w = &t.k.w;
    let (intent, lead) = (t.crew.team.intent.clone(), t.crew.team.lead.id.clone());
    w.n.set_life(&lead, "stopped", false);
    w.n.raw().execute("UPDATE agent SET short_runs = 4 WHERE id = ?1", [lead.as_str()]).unwrap();
    assert_eq!(w.work().start_team_again(&w.user, &intent).unwrap(), 1);
    fault_on(&t, "team", "x1_fails", Some("1"));
    t.handle(Event::Changed);
    fault_on(&t, "team", "x1_fails", None);
    assert!(t.failures.borrow_mut().drain(..).any(|f| f.starts_with("start a team: ") && f.contains("a fault the test makes")), "X1 failed for the team");
    assert_eq!(w.n.teamleads(&intent), vec![(lead.clone(), 1, workriver::work::Life::Stopped)], "X10 claims nothing");
    let team = |w: &node::world::World| {
        let user = w.n.user_of();
        w.n.b.read(|v| workriver::work::show_team(w.n.b, v, &user, &intent)).unwrap().unwrap()
    };
    assert_eq!(team(w).tried, 0, "the request is not taken up yet");
    // One pass, its spawn not answered yet: the teamlead stays `starting`.
    t.handle(Event::Changed);
    assert_eq!(w.n.teamleads(&intent), vec![(lead.clone(), 2, workriver::work::Life::Starting)], "one generation for the one request");
    assert_eq!(t.agent(&lead).short_runs, 0, "counted from the first");
    assert_eq!((team(w).state, team(w).tried), (workriver::work::TeamState::Working, 1), "the request is taken up");
    t.handle(Event::Changed);
    assert_eq!(w.n.teamleads(&intent), vec![(lead, 2, workriver::work::Life::Starting)], "off the start list");
}

#[test]
fn a_pass_closes_the_manager_of_an_archived_project() {
    let t = up();
    let w = &t.k.w;
    workriver::projects::archive_project(w.n.b, &w.user, &w.project).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(closes(&t, &w.manager.id).len(), 1, "the manager's close arrived");
}

#[test]
fn a_close_is_its_row_and_the_agent_row_holds_only_what_is_so() {
    let t = up();
    let x = t.x();
    let mark = t.agent(&x).launch_try;
    t.hold.set(true);
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run();
    assert_eq!(closes(&t, &x), [State::Waiting], "given and not stated yet");
    let a = t.agent(&x);
    assert_eq!((a.closed_generation, a.close_outcome.as_deref()), (None, None), "nothing of the close is in the agent's row before it is carried out");
    assert_eq!(a.launch_try, mark, "a close that is not the user's takes no mark up");
    t.hold.set(false);
    t.deliver();
    let a = t.agent(&x);
    assert_eq!((a.state, a.closed_generation), (AgentState::Closed, Some(1)));
    assert!(a.close_outcome.is_some());
    assert_eq!(closes(&t, &x), [State::Effect]);
}

// ---- what the daemon owes deliveries is read in the pass, from the keeper's own rows --------

/// The latest close delivery of `a`.
fn close_of(t: &T, a: &AgentId) -> ThingId {
    let raw = t.k.w.n.raw();
    let c: String = raw.query_row("SELECT thing_id FROM delivery WHERE kind = 'close' AND agent_id = ?1 ORDER BY no DESC LIMIT 1", [a.as_str()], |r| r.get(0)).unwrap();
    ThingId::parse(&c).unwrap()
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
fn a_manager_s_failed_closed_frame_leaves_neither_its_row_nor_its_close() {
    let t = up();
    let manager = t.k.w.manager.id.clone();
    let g = t.agent(&manager).generation;
    t.sidecar(&manager, g);
    t.run();
    assert!(t.consumer.borrow().bound(&manager).is_some(), "the manager's sidecar is bound");
    // The manager's `closed` is one unit, its row and its close: the close's write fails.
    fault(&t, "close_effect", Some("NEW.kind = 'close' AND NEW.state = 'effect'"));
    workriver::projects::archive_project(t.k.w.n.b, &t.k.w.user, &t.k.w.project).unwrap();
    t.handle(Event::Changed);
    t.run_for(200);
    assert!(!t.agent(&manager).accounted(), "the row does not show generation {g} closed");
    assert_eq!(closes(&t, &manager)[0], State::Begun, "and the close is not taken");
}

#[test]
fn a_close_for_a_dead_generation_is_carried_out_by_the_pass_under_its_own_action_id_once() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    // The close arrives; no `more` is told: rows changed is all there is.
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    for _ in 0..2 {
        let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Changed, t.clock.get());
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
    fault(&t, "close_hand", Some("NEW.kind = 'close' AND NEW.state = 'effect'"));
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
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
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Changed, t.clock.get());
    t.after(h);
    let c = close_of(&t, &x);
    assert_eq!(t.state(&c).0, State::Waiting, "its sweep is asked; the daemon writes nothing before its end");
    // The daemon dies before the sweep's end comes back.
    t.sweeps.borrow_mut().clear();
    t.restart();
    assert_eq!(t.sweeps.borrow().iter().map(|(a, _)| a.0.clone()).collect::<Vec<_>>(), vec![t.row(&c).action()], "the same action id again");
    assert_eq!(t.state(&c).0, State::Effect);
    assert!(t.agent(&x).accounted());
}

// ---- on the agent's own side a frame is one unit -------------------------------------------

#[test]
fn a_closed_frame_is_one_unit_with_its_delivery_entry_and_its_position() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    fault(&t, "close_effect", Some("NEW.kind = 'close' AND NEW.state = 'effect'"));
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run_for(200);
    let c = close_of(&t, &x);
    assert_eq!(t.state(&c).0, State::Begun);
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
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Frame { conn, frame: ended(t.row(&m).action(), p::EntryResult::Effect, None, Some(1)) }, t.clock.get());
    assert!(!h.failures.is_empty(), "refused in its unit");
    assert_eq!(t.state(&m).0, State::Waiting, "nothing is stated by a generation the row has left");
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
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run_for(200);
    let c = close_of(&t, &x);
    assert_eq!(t.state(&c).0, State::Waiting, "the sweep's end went with the outcome that failed");
    assert!(!t.agent(&x).accounted());
    fault_on(&t, "agent", "outcome", None);
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.state(&c).0, State::Effect, "the sweep is owed still, and started again");
    assert!(t.agent(&x).accounted());
}

/// sidecar.md 4.5, 8.2: the connection is lost while the harness cannot be used, or the service
/// starts again, and the connection and the harness come back in either order. Back first, the
/// agent is idle with the fact beside it; when the try works it is working and the fact is gone.
/// Red: the `hello` says the failed turn still works, so the row stays `lost`, and the `usable`
/// of a lost agent is not taken.
#[test]
fn a_connection_lost_while_the_harness_cannot_be_used_leaves_no_agent_lost_and_no_fact_behind() {
    for (restart, back_first) in [(false, true), (true, true), (false, false), (true, false)] {
        let which = format!("the service restarted: {restart}, the connection back first: {back_first}");
        let t = up();
        let x = t.x();
        message(&t, "one");
        expires(&t, &x);
        if restart {
            t.restart_quiet();
        } else {
            lose(&t, &x);
            t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = true;
        }
        if back_first {
            t.run();
            let a = t.agent(&x);
            assert_eq!((a.state, a.unusable_reason.as_deref()), (AgentState::Idle, Some("sign_in")), "{which}");
        }
        {
            let mut cars = t.cars.borrow_mut();
            let r = &mut cars.get_mut(&x).unwrap().r;
            r.step(Input::Timer(Timer::Minute));
            r.runs("h2");
            r.harness(json!({"t": "output", "turn": "h2", "text": "at work"}));
        }
        t.run();
        let a = t.agent(&x);
        assert_eq!((a.state, a.turn, a.unusable_reason), (AgentState::Working, 2, None), "{which}");
        t.no_failures();
    }
}

/// The turn of the try that works is the row's own: a stop, which names the row's turn, reaches it.
/// Red: the row idle in the turn before, and the stop `not_done`, `turn_ended`.
#[test]
fn a_stop_reaches_the_turn_that_follows_an_expired_sign_in() {
    let t = up();
    let x = t.x();
    message(&t, "one");
    expires(&t, &x);
    tried(&t, &x);
    let _ = t.ag().stop_turn(&t.crew.team.tl, &x, 1, t.agent(&x).turn).unwrap();
    t.run();
    let s: String = t.k.w.n.raw().query_row("SELECT thing_id FROM delivery WHERE kind = 'stop'", [], |r| r.get(0)).unwrap();
    assert_eq!(t.state(&ThingId::parse(&s).unwrap()).0, State::Effect);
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
    // A lost connection is no end of the turn: the stop is written and waits.
    let _ = t.ag().stop_turn(&t.crew.team.tl, &x, 1, 1).unwrap();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = true;
    t.run();
    assert_eq!(t.agent(&x).state, AgentState::Working, "the turn still runs");
    let s: String = t.k.w.n.raw().query_row("SELECT thing_id FROM delivery WHERE kind = 'stop'", [], |r| r.get(0)).unwrap();
    let s = ThingId::parse(&s).unwrap();
    assert_eq!(t.state(&s).0, State::Effect, "given at its binding's hello, its interrupt written");
}

#[test]
fn a_lost_connection_does_not_erase_that_the_turn_had_ended() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    t.line(&x, json!({"t": "ended", "turn": "h1", "how": "completed"}));
    assert_eq!((t.agent(&x).state, t.agent(&x).turn), (AgentState::Idle, 1));
    lose(&t, &x);
    // A stop is written and the sidecar ends it.
    let _ = t.ag().stop_turn(&t.crew.team.tl, &x, 1, 1).unwrap();
    assert_eq!(t.agent(&x).ended_turn, Some(1), "the row keeps that turn's end");
}

// ---- the agent closed is one event however it came about ----------------------------------

// ---- hello: what it states of the harness taken --------------------------------------------

#[test]
fn a_hello_that_states_the_harness_unusable_keeps_the_fact_beside_the_state_and_posts_nothing_more() {
    let t = up();
    let x = t.x();
    t.line(&x, json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    let a = t.agent(&x);
    assert_eq!((a.state, a.unusable_reason.as_deref()), (AgentState::Idle, Some("quota")), "a fact beside the state");
    let since = a.unusable_since.expect("since when");
    let posted = |t: &T| t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE text LIKE '%out of quota%'", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(posted(&t), 1);
    t.restart();
    let a = t.agent(&x);
    assert_eq!((a.state, a.unusable_reason.as_deref(), a.unusable_since), (AgentState::Idle, Some("quota"), Some(since)), "a restart keeps the fact, not moved");
    assert_eq!(posted(&t), 1, "nor posts twice");
    assert_eq!(kinds_of(&t, &x), [json!({"agent": x.as_str(), "event": {"kind": "out_of_quota"}})]);
}

#[test]
fn unusable_and_usable_set_and_empty_the_fact_and_leave_the_state() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let before = t.agent(&x);
    let frame = |f: ToDaemon| t.handle(Event::Frame { conn, frame: f });
    frame(ToDaemon::Unusable { seq: 100, reason: "sign_in".into(), text: Some("expired".into()) });
    let a = t.agent(&x);
    assert_eq!((a.state, a.state_since, a.unusable_reason.as_deref()), (before.state, before.state_since, Some("sign_in")));
    let posted = |t: &T| t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE record_kind = 'agent' AND record_id = ?1", [x.as_str()], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(posted(&t), 0, "an expired sign-in posts nothing");
    let since = a.unusable_since.unwrap();
    frame(ToDaemon::Unusable { seq: 101, reason: "sign_in".into(), text: None });
    assert_eq!(t.agent(&x).unusable_since, Some(since), "kept, not moved, with that reason");
    frame(ToDaemon::Unusable { seq: 102, reason: "quota".into(), text: None });
    assert_eq!(t.agent(&x).unusable_reason.as_deref(), Some("quota"), "the later reason");
    assert_eq!(posted(&t), 1, "the quota's one message");
    frame(ToDaemon::Usable { seq: 103 });
    let a = t.agent(&x);
    assert_eq!((a.state, a.unusable_reason, a.unusable_since), (before.state, None, None));
    assert!(a.state_since > before.state_since, "an idle agent's period counts from when its harness can be used again");
}

#[test]
fn a_hello_that_does_not_state_the_fact_empties_it() {
    let t = up();
    let x = t.x();
    t.line(&x, json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    assert_eq!(t.agent(&x).unusable_reason.as_deref(), Some("quota"));
    // The first hello this start sent states no fact.
    let hello = t.rig(&x, |r| r.sent.iter().find_map(|f| match f { ToDaemon::Hello(h) => Some(h.clone()), _ => None })).unwrap();
    let hello = p::Hello { head: t.position(&x).unwrap().1, ..hello };
    assert_eq!(hello.unusable, None);
    t.handle(Event::Connected { conn: agents::Conn(9100), agent: x.clone(), generation: t.agent(&x).generation, hello: Box::new(hello) });
    assert_eq!(t.agent(&x).unusable_reason, None, "what a hello states is what holds");
}

// ---- the reasons at arrival (delivery.md section 4) -----------------------------------------

// ---- round 2: what is owed is every delivery whose object the rows show gone ----------------

fn manager_up(t: &T) -> AgentId {
    let manager = t.k.w.manager.id.clone();
    let g = t.agent(&manager).generation;
    t.sidecar(&manager, g);
    t.run();
    assert!(t.consumer.borrow().bound(&manager).is_some(), "the manager's sidecar is bound");
    manager
}

/// A close of `a`'s generation `g` by `by`, arrived; the user's takes the mark up in its unit.
fn close_by(t: &T, a: &AgentId, g: u32, by: delivery::Sender) -> ThingId {
    let user = by == delivery::Sender::User;
    let new = delivery::New { order: Order::Close, thing: ThingId::new(), origin: delivery::Origin::Row, by, agent: a.clone(), generation: g };
    let b = t.k.w.n.b;
    let broken = |e: String| workriver_unit::Fault::new(workriver_unit::FaultKind::Broken, e);
    b.write(|u| {
        if user {
            agents::close_by_user(b, u, new.thing.clone(), a, g).map_err(|e| broken(e.to_string()))?;
        } else {
            t.d.write(u, &new).map_err(|e| broken(format!("{e:?}")))?;
        }
        Ok::<_, workriver_unit::Fault>(())
    })
    .unwrap();
    t.run();
    new.thing
}

#[test]
fn the_user_s_close_governs_however_many_closes_came_before_it() {
    let t = up();
    let x = t.x();
    lose(&t, &x);
    let lead = t.crew.team.lead.id.clone();
    let arrive = |by: delivery::Sender| {
        let new = delivery::New { order: Order::Close, thing: ThingId::new(), origin: delivery::Origin::Row, by, agent: x.clone(), generation: 1 };
        let _ = t.k.w.n.b.write(|u| t.d.write(u, &new)).unwrap();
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
    let _ = t.ag().close(&t.crew.team.tl, &x, 2).unwrap();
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
fn a_late_sweep_cannot_close_a_start_the_row_does_not_show_stopped() {
    let t = up();
    let x = t.x();
    lose(&t, &x);
    t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    let close = close_of(&t, &x);
    let action = t.row(&close).action();
    let lost = t.agent(&x);
    t.m.dead.lock().unwrap().insert((x.clone(), 1));
    t.tell(Event::Look { agent: x.clone() });
    let end = t.run_to(|e| matches!(e, Event::Swept(s) if s.action.0 == action));
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    // Restore the row from before the look. The close itself is still owed.
    t.k.w.n.put_row(&lost);
    t.handle(end);
    assert_eq!(t.agent(&x), lost);
    assert_eq!(t.state(&close).0, State::Waiting);
    t.no_failures();
}

#[test]
fn a_sweep_s_end_that_matches_no_close_handed_changes_nothing() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert!(t.agent(&x).accounted());
    let (action, _) = t.sweeps.borrow()[0].clone();
    // A new generation is claimed (as X10 or the teamlead would) and comes up.
    t.k.w.n.raw().execute("UPDATE agent SET generation = 2, state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.tell(Event::Changed);
    t.run();
    finish_restart(&t);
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
fn an_entry_after_its_start_s_close_is_accounted_is_taken_and_an_ended_row_takes_nothing() {
    let t = up();
    let x = t.x();
    let m = message(&t, "one");
    assert_eq!(t.state(&m).0, State::Begun);
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run();
    assert!(t.agent(&x).accounted());
    let conn = t.consumer.borrow().bound(&x).expect("the binding stands until its connection's end is consumed").0;
    let before = t.state(&m);
    assert!(before.0.ended(), "the close ended what was begun with no evidence");
    t.handle(Event::Frame { conn, frame: ended(t.row(&m).action(), p::EntryResult::Effect, None, Some(1)) });
    assert_eq!(t.state(&m), before, "an ended row takes nothing (R6)");
    t.no_failures();
}

/// Two closes of one start whose sidecar is dead are swept one by one under each close's id;
/// the first sweep's end accounts for the start and ends the second close `effect` in the same
/// unit, so the second's own end finds nothing to do and X12 claims the next start (delivery.md
/// R8: a close of a start that is over is `effect`).
#[test]
fn the_unit_that_accounts_for_a_start_ends_every_close_of_it_effect() {
    let t = up();
    let manager = manager_up(&t);
    let g = t.agent(&manager).generation;
    lose(&t, &manager);
    let first = close_by(&t, &manager, g, delivery::Sender::System);
    let second = close_by(&t, &manager, g, delivery::Sender::System);
    t.m.dead.lock().unwrap().insert((manager.clone(), g));
    // Its deadline (`T::deadline`), run up to the first close's sweep's end, handled alone.
    t.deadlines.borrow_mut().retain(|d| d != &manager);
    t.tell(Event::Look { agent: manager.clone() });
    let action = t.row(&first).action();
    let end = t.run_to(|e| matches!(e, Event::Swept(s) if s.action.0 == action));
    assert_eq!(t.state(&second).0, State::Waiting, "the second close waits for the start's account");
    t.handle(end);
    assert_eq!(t.state(&first).0, State::Effect, "its sweep ended the first close");
    assert!(t.agent(&manager).accounted(), "the first sweep's end accounts for the start");
    assert_eq!(t.state(&second).0, State::Effect, "the unit that accounts for the start ends its second close");
    assert_eq!(t.agent(&manager).generation, g);
    t.run();
    assert_eq!((t.state(&first).0, t.state(&second).0), (State::Effect, State::Effect));
    let a = t.agent(&manager);
    assert_eq!(a.closed_generation, Some(g), "the start's account stays in the row");
    assert_eq!(a.generation, g + 1, "with every close ended, X12 starts it again");
    t.no_failures();
}

// ---- round 2: one position per stream -------------------------------------------------------

// ---- round 2: one unit per thing, bounded ---------------------------------------------------

/// An `entry` has no position: one whose unit panics ends its binding, and the sidecar states
/// it again at its next `hello` (delivery.md R6), until it is recorded.
#[test]
fn an_entry_whose_unit_panics_ends_its_binding_and_is_stated_again_at_the_next_hello() {
    let t = up();
    let manager = manager_up(&t);
    let g = t.agent(&manager).generation;
    // An answer to a request the harness never asked ends `not_done`; its notice to the user
    // goes where the request was asked, and that read panics twice.
    t.k.things.panics.0.store(2, std::sync::atomic::Ordering::SeqCst);
    let a = t.order(&manager, g, Order::Answer { request: 99 });
    assert_eq!(t.panics.get(), 2, "two bindings ended on it by a panic");
    assert_eq!(t.state(&a).0, State::NotDone, "a later hello's statement is recorded");
}

/// A manager closed by `by` at its present start, its close carried out to `effect` (the
/// daemon carries it out for a generation known dead): the generation it was closed at.
fn manager_closed_to_effect(t: &T, by: delivery::Sender) -> (AgentId, u32) {
    let manager = manager_up(t);
    let g = t.agent(&manager).generation;
    lose(t, &manager);
    close_by(t, &manager, g, by);
    t.m.dead.lock().unwrap().insert((manager.clone(), g));
    t.deadline(&manager);
    t.tell(Event::Changed);
    t.run();
    (manager, g)
}

#[test]
fn a_manager_the_user_closed_is_not_started_again_when_its_close_has_ended_effect_and_a_newer_request_starts_it() {
    let t = up();
    let (manager, g) = manager_closed_to_effect(&t, delivery::Sender::User);
    assert!(t.agent(&manager).accounted(), "the daemon carried the close out");
    assert_eq!(closes(&t, &manager).last(), Some(&State::Effect), "the close has ended: no read of the closes not ended sees it");
    for _ in 0..3 {
        t.tell(Event::Changed);
        t.run();
    }
    assert_eq!(t.agent(&manager).generation, g, "the mark: the user closed it and no request is newer than the close");
    // The user's start of the manager, newer than the close, starts it.
    let w = &t.k.w;
    workriver::projects::start_manager_again(w.n.b, &w.user, &w.project, |_| Ok(true)).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.agent(&manager).generation, g + 1, "a start request newer than the close starts it");
}

#[test]
fn a_manager_workriver_closed_is_started_again_without_a_request() {
    let t = up();
    let (manager, g) = manager_closed_to_effect(&t, delivery::Sender::System);
    assert_eq!(closes(&t, &manager).last(), Some(&State::Effect), "the close has ended");
    assert_eq!(t.agent(&manager).generation, g + 1, "no mark was taken up: X12 starts it again once the close is carried out");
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

/// `a`'s position as (file, seq).
fn position(t: &T, a: &AgentId) -> Option<(String, i64)> {
    node::store::position(&t.k.w.n.raw(), a.as_str())
}

// T1: a dead generation whose file was not read to its end is owed.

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
    assert_ne!(t.state(&m).0, State::NotDone);
    t.no_failures();
}

// T2: a position is a position in a file.

/// A shorter file cannot replace this binding or disturb the others.
#[test]
fn a_hello_of_the_same_file_writes_no_position() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.handle(Event::Frame { conn, frame: ToDaemon::Compacted { seq: 100 } });
    let before = position(&t, &x);
    let other = manager_up(&t);
    let kept = t.consumer.borrow().bound(&other).unwrap();
    hello_again(&t, &x, agents::Conn(8010), 5, None);
    assert_eq!(position(&t, &x), before);
    assert_eq!(t.consumer.borrow().bound(&x).unwrap().0, conn);
    assert_eq!(t.consumer.borrow().bound(&other), Some(kept));
    assert!(t.looks.of(&x, t.agent(&x).generation).file_older);
    let refusal = |id| {
        let w = &t.k.w;
        let parts = w.n.b.read(|v| workriver::views::agent(w.n.b, v, &w.user, &t.looks, t.clock.get(), id)).unwrap();
        serde_json::to_value(workriver::http::wire::agents::Agent::from(&parts)).unwrap()["file_refusal"].clone()
    };
    assert_eq!(refusal(&x), "older");
    assert!(refusal(&other).is_null());
    assert_eq!(t.agents_told.take(), 1, "a refusal moves the line without a row change");
    hello_again(&t, &x, agents::Conn(8013), 5, None);
    assert_eq!(t.agents_told.take(), 0, "the same refusal moves nothing");
    hello_again(&t, &x, agents::Conn(8011), 100, None);
    assert_eq!(t.consumer.borrow().bound(&x).unwrap().0, agents::Conn(8011));
    assert!(!t.looks.of(&x, t.agent(&x).generation).file_older);
    assert!(refusal(&x).is_null());
    assert_eq!(t.agents_told.take(), 1, "the page learns when the refusal clears too");
    hello_again(&t, &x, agents::Conn(8012), 0, Some("replacement"));
    assert_eq!(t.agents_told.get(), 0, "the line did not move again");
    assert_eq!(t.consumer.borrow().bound(&x).unwrap().0, agents::Conn(8012));
}

#[test]
fn a_failed_unit_leaves_the_position_before_the_frame() {
    let t = up();
    let a = manager_up(&t);
    let posted = || t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE text LIKE '%out of quota%'", [], |r| r.get::<_, i64>(0)).unwrap();
    let before = posted();
    let conn = t.consumer.borrow().bound(&a).unwrap().0;
    let frame = ToDaemon::Unusable { seq: 100, reason: "quota".into(), text: None };
    fault_on(&t, "agent", "fail_quota", Some("NEW.unusable_reason='quota'"));
    t.handle(Event::Frame { conn, frame: frame.clone() });
    assert!(position(&t, &a).is_none_or(|p| p.1 < 100));
    assert_eq!(posted(), before);
    fault_on(&t, "agent", "fail_quota", None);
    let conn = agents::Conn(8400);
    hello_again(&t, &a, conn, 100, None);
    for _ in 0..2 {
        t.handle(Event::Frame { conn, frame: frame.clone() });
    }
    assert_eq!(posted(), before + 1);
    assert_eq!(position(&t, &a).map(|p| p.1), Some(100));
}

/// A quota report of an agent whose harness has no row on its machine is a fault: its launch
/// read the harness's path from that row and rows are never removed, so the store is not what
/// the code holds it to be. Nothing of the report is recorded.
#[test]
fn a_quota_report_of_a_harness_with_no_row_here_is_a_fault() {
    let t = up();
    let x = t.x();
    let posted = || t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE text LIKE '%out of quota%'", [], |r| r.get::<_, i64>(0)).unwrap();
    let rows = |t: &T| t.k.w.n.raw().query_row("SELECT count(*) FROM machine_harness", [], |r| r.get::<_, i64>(0)).unwrap();
    assert!(rows(&t) > 0, "the world records its harnesses");
    t.k.w.n.raw().execute("DELETE FROM machine_harness", []).unwrap();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.handle(Event::Frame { conn, frame: ToDaemon::Unusable { seq: 100, reason: "quota".into(), text: None } });
    assert_eq!(t.agent(&x).unusable_reason, None, "the report is not recorded");
    assert_eq!(posted(), 0, "nor posted");
    assert_eq!(rows(&t), 0, "no row is made up");
    assert!(position(&t, &x).is_none_or(|p| p.1 < 100), "the position stays before the frame");
}

// T4: a pass runs again only while something can advance; what is owed is read by seeks.

// Controls the reviewer ran (passing at the review): kept as guards.

#[test]
fn a_slow_start_needs_positive_evidence_of_death() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    t.k.w.n.raw().execute("UPDATE agent SET generation = 2, state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    let _ = t.ag().close(&t.crew.team.tl, &x, 2).unwrap();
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

// T5: the live generation is checked before every exit that leaves a binding installed.

/// A frame already applied, still queued on a binding of a generation the row has left: the
/// binding ends; it does not return quietly as "applied".
#[test]
fn an_applied_frame_of_a_generation_the_row_has_left_ends_its_binding() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let frame = ToDaemon::Compacted { seq: 100 };
    t.handle(Event::Frame { conn, frame: frame.clone() });
    t.k.w.n.raw().execute("UPDATE agent SET generation = 2, state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.handle(Event::Frame { conn, frame });
    assert!(t.consumer.borrow().bound(&x).is_none(), "the binding of generation 1 is ended");
}

/// A launch that failed is a generation known dead like any other: nothing is read of its
/// file, and a new generation may be claimed at once.
#[test]
fn a_failed_launch_may_be_claimed_again_at_once() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.k.w.n.raw().execute("UPDATE agent SET state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.handle(Event::Frame { conn, frame: ToDaemon::Stopped { seq: 100, reason: Some("no harness\nfrom a path".into()), no_session: false } });
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.agent(&x).start_error.as_deref().map(Cause::of), Some(Cause::Reported { text: "no harness\nfrom a path".into() }));
    assert_eq!(t.k.w.n.posted("agent")[0].text, format!("Agent {x} could not start."));
    assert_eq!(kinds_of(&t, &x), [json!({"agent": x.as_str(), "event": {"kind": "did_not_start"}})]);
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
}

fn missing_session(t: &T, a: &AgentId) -> Event {
    let conn = t.consumer.borrow().bound(a).unwrap().0;
    let frame = serde_json::from_value(json!({"method":"stopped", "params":{
        "seq":100, "reason":"No conversation found", "no_session":true
    }})).unwrap();
    Event::Frame { conn, frame }
}

fn assert_launch(t: &T, a: &AgentId, generation: u32, resume: Option<&str>) {
    let last = t.m.last_launch.lock().unwrap();
    let l = last.as_ref().unwrap();
    assert_eq!((&l.agent, l.generation, l.resume.as_deref()), (a, generation, resume));
}

fn resuming_claude(t: &T, a: &AgentId) -> u32 {
    t.k.w.n.raw().execute("UPDATE agent SET session='old', harness='claude' WHERE id=?1", [a.as_str()]).unwrap();
    claimed(t, a, t.agent(a).role() == Role::Teamlead);
    t.defer_up.set(true);
    t.run();
    let g = t.agent(a).generation;
    assert_launch(t, a, g, Some("old"));
    g
}

/// The position belongs to the old start. Recording a launch failure even briefly
/// would tell someone or stop the team before the fresh start.
#[test]
fn a_missing_session_starts_each_role_anew_once() {
    for role in [Role::Manager, Role::Teamlead, Role::Worker] {
        let t = T::new();
        let a = match role {
            Role::Manager => t.k.w.manager.id.clone(),
            Role::Teamlead => lead_of(&t),
            Role::Worker => t.x(),
        };
        let raw = t.k.w.n.raw();
        let team = || raw.query_row("SELECT state, fail_reason FROM team WHERE intent_id=?1",
            [t.crew.team.intent.as_str()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))).unwrap();
        let g = resuming_claude(&t, &a);
        let before = (team(), kinds_of(&t, &a));
        let event = missing_session(&t, &a);
        t.handle(event.clone());
        t.no_failures();
        assert_eq!(t.position(&a), Some((g, 100)));
        let next = t.agent(&a);
        assert_eq!((next.generation, next.state, next.session, next.start_error), (g + 1, AgentState::Starting, None, None), "{role:?}");
        assert_eq!((team(), kinds_of(&t, &a)), before);
        t.handle(event);
        assert!(t.consumer.borrow().bound(&a).is_none(), "the stale binding is refused");
        assert_eq!(t.agent(&a).generation, g + 1);
        t.run();
        assert_launch(&t, &a, g + 1, None);
        assert_eq!(t.agent(&a).generation, g + 1);
    }
}

#[test]
fn a_close_already_owed_prevents_a_missing_session_restart() {
    let t = T::new();
    let x = t.x();
    let g = resuming_claude(&t, &x);
    t.ag().close(&t.crew.team.tl, &x, g).unwrap();
    t.handle(missing_session(&t, &x));
    assert_eq!(t.position(&x), Some((g, 100)));
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    t.kill(&x);
    assert_eq!(t.agent(&x).generation, g);
    assert_eq!(t.state(&close_of(&t, &x)).0, State::Effect);
    t.no_failures();
}

/// Failure after moving the position must roll it back. No replay after exit:
/// only the user's restart leads to a second report. A normal failure then sticks.
#[test]
fn a_missing_session_only_restarts_on_commit() {
    let t = T::new();
    let x = t.k.w.manager.id.clone();
    t.k.w.n.raw().execute("UPDATE agent SET launch_try = 0 WHERE role = 'manager'", []).unwrap();
    let g = resuming_claude(&t, &x);
    let before = t.position(&x);
    fault_on(&t, "agent", "fail_claim", Some("NEW.generation > OLD.generation"));
    t.handle(missing_session(&t, &x));
    fault_on(&t, "agent", "fail_claim", None);
    assert_eq!(t.position(&x), before);
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    assert_eq!(t.failures.borrow_mut().drain(..).count(), 1);
    t.kill(&x);
    let row = t.agent(&x);
    assert_eq!((row.generation, row.state, row.session.as_deref()), (g, AgentState::Stopped, Some("old")));
    assert_eq!(row.start_error.as_deref().map(Cause::of), Some(Cause::SidecarExited));
    start_again(&t, true).unwrap();
    t.run();
    assert_launch(&t, &x, g + 1, Some("old"));
    t.handle(missing_session(&t, &x));
    t.run();
    assert_launch(&t, &x, g + 2, None);
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let frame = serde_json::from_value(json!({"method":"stopped", "params":{"seq":101, "reason":"bad model"}})).unwrap();
    t.handle(Event::Frame { conn, frame });
    t.run();
    let row = t.agent(&x);
    assert_eq!((row.generation, row.state), (g + 2, AgentState::Stopped));
    assert_eq!(row.start_error.as_deref().map(Cause::of), Some(Cause::Reported { text: "bad model".into() }));
    t.no_failures();
}

/// The generation is read again in the unit that moves a position: a live frame whose unit
/// finds the row moved on (here a trigger stands for a claim between the reads) moves nothing.
#[test]
fn a_unit_that_finds_the_row_moved_on_moves_no_position() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.k.w.n.raw().execute_batch("CREATE TRIGGER claim_between AFTER UPDATE ON agent WHEN NEW.unusable_reason IS NOT NULL BEGIN UPDATE agent SET generation = generation + 1 WHERE id = NEW.id; END").unwrap();
    t.handle(Event::Frame { conn, frame: ToDaemon::Unusable { seq: 100, reason: "quota".into(), text: None } });
    t.k.w.n.raw().execute_batch("DROP TRIGGER claim_between").unwrap();
    assert!(position(&t, &x).is_none_or(|p| p.1 < 100), "{:?}", position(&t, &x));
    assert!(t.consumer.borrow().bound(&x).is_none());
}

// ---- round 4 ---------------------------------------------------------------------------------

// V1: a paged read returns its continuation; nothing infers the end from a count.

// V3: one walk; a change during it starts one more whole walk; nothing more on unchanged rows.

// V2: a death is recorded on every path, and nothing is read of the dead generation's file.

#[test]
fn the_sidecar_s_own_live_stopped_may_be_claimed_again_at_once() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.handle(Event::Frame { conn, frame: ToDaemon::Stopped { seq: 100, reason: Some("the harness ended".into()), no_session: false } });
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
}

#[test]
fn a_death_observed_again_changes_nothing() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    let before = t.agent(&x);
    t.deadline(&x);
    let after = t.agent(&x);
    assert_eq!((after.state, after.state_since), (before.state, before.state_since), "the same death again");
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
}

/// A changed machine start has proved the old launch dead.
#[test]
fn a_dead_launch_of_the_previous_start_is_claimed_again() {
    let t = up();
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    let g = t.ag().resume(&t.crew.team.tl, &x).unwrap();
    t.cars.borrow_mut().get_mut(&x).unwrap().gone = true;
    t.k.w.n.raw().execute("UPDATE agent SET state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.m.dead.lock().unwrap().insert((x.clone(), g));
    t.restart_quiet();
    t.ag().previous_start_dead(&x, g).unwrap();
    assert_eq!(t.agent(&x).generation, g + 1, "claimed again");
}

// V4: a hello that fails before it is taken ends nothing of the binding there.

#[test]
fn a_hello_that_fails_before_it_is_taken_leaves_the_bound_one_alone() {
    let t = up();
    let x = t.x();
    hello_again(&t, &x, agents::Conn(9130), 100, None);
    let healthy = t.consumer.borrow().bound(&x);
    let mut hello = t.rig(&x, |r| r.sent.iter().find_map(|f| match f {
        ToDaemon::Hello(h) => Some(h.clone()),
        _ => None,
    }))
    .unwrap();
    hello.head = t.position(&x).unwrap().1;
    hello.session = Some("fresh session value".into());
    t.k.w.n.raw().execute_batch("CREATE TRIGGER fail_hello BEFORE UPDATE OF session ON agent BEGIN SELECT RAISE(ABORT, 'temporary'); END").unwrap();
    let before = t.failures.borrow().len();
    t.handle(Event::Connected { conn: agents::Conn(9131), agent: x.clone(), generation: 1, hello: Box::new(hello) });
    t.k.w.n.raw().execute_batch("DROP TRIGGER fail_hello").unwrap();
    assert_eq!(t.failures.borrow().len(), before + 1, "the hello failed");
    assert_eq!(t.consumer.borrow().bound(&x), healthy, "the bound connection is not the failed hello's to end");
}

// V5: the in-progress arm's index holds only that arm's rows.

// Guards the reviewer ran (passing at the review).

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

// ---- the launch deadline (sidecar.md 2.7) -----------------------------------------------

/// A launch deadline whose read fails is not used up: the consumer asks for it again, for
/// that generation, and a later read settles it (review of the real runtime, P2-6).
#[test]
fn a_launch_deadline_whose_read_fails_is_kept_until_a_read_settles_it() {
    let (t, x, g) = resuming();
    let raw = t.k.w.n.raw();
    raw.execute_batch("ALTER TABLE agent RENAME TO agent_away").unwrap();
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::LaunchDue { agent: x.clone(), generation: g }, t.clock.get());
    raw.execute_batch("ALTER TABLE agent_away RENAME TO agent").unwrap();
    assert!(!h.failures.is_empty(), "the read failed");
    assert_eq!(h.launches_again, vec![(x.clone(), g)], "the deadline is asked for again");
    let answered = || {
        t.handle(Event::LaunchDue { agent: x.clone(), generation: g });
        let report = t.run_to(|e| matches!(e, Event::Report { agent, generation, report: agents::Report::Deadline { .. } } if *agent == x && *generation == g));
        t.consumer.borrow_mut().handle(&t.ag(), report, t.clock.get())
    };
    *t.m.left.lock().unwrap() = Some(Err("the clock cannot be read".into()));
    let h = answered();
    assert_eq!(h.launches_again, vec![(x.clone(), g)]);
    assert!(h.failures.is_empty() && h.launches.is_empty());
    let left = std::time::Duration::from_secs(7);
    *t.m.left.lock().unwrap() = Some(Ok(left));
    let h = answered();
    assert_eq!(h.launches, vec![(x, g, left)]);
    assert!(h.failures.is_empty() && h.launches_again.is_empty());
    t.no_failures();
}


// ---- a post's delivery is given to the sidecar after its commit (delivery.md R2) ------------

/// Whether the runtime was asked to publish a `give` of `thing` on `conn`.
fn given_on(t: &T, conn: agents::Conn, thing: &ThingId) -> bool {
    t.m.out.lock().unwrap().iter().any(|o| matches!(o, Out::Publish(c, p::FromDaemon::Give { deliveries }) if *c == conn && deliveries.iter().any(|g| delivery::thing_of(&g.id).as_ref() == Some(thing))))
}

#[test]
fn lead_closed_thirty() {
    let t = up();
    let w = &t.k.w;
    let team = &t.crew.team;
    let lead = &team.lead.id;
    let mut workers = vec![t.crew.y.id.clone()];
    workers.extend((0..28).map(|_| w.worker(team, &node::world::model("codex", None)).0.id));
    for id in &workers {
        t.sidecar(id, 1);
    }
    t.sidecar(lead, 1);
    t.run();
    t.turn_done(lead, "delegated");
    t.ag().close(&w.user, lead, 1).unwrap();
    t.run();
    assert!(t.agent(lead).accounted());
    let user = thing(&t.send(Who::Human, Recipient::Teamlead, "keep this"));
    // One process gone, the other 29 harnesses reporting their own exit.
    t.kill(&t.x());
    for id in &workers {
        let conn = t.consumer.borrow().bound(id).unwrap().0;
        t.handle(Event::Frame { conn, frame: ToDaemon::Stopped { seq: 100, reason: None, no_session: false } });
    }
    assert!(t.agent(lead).accounted());
    assert_eq!(t.state(&user).0, State::Waiting);
    w.work().start_team_again(&w.user, &team.intent).unwrap();
    t.run();
    t.no_failures();
    assert_eq!(t.agent(lead).generation, 2);
    assert!(t.consumer.borrow().bound(lead).is_some());
    let caller = w.n.caller_of(&team.lead);
    let rows = w.n.b.read(|v| agents::list_agents(w.n.b, v, &caller, &w.project, Some(&team.intent), false)).unwrap();
    let brief = w.n.b.read(|v| workriver::views::brief::read(w.n.b, v, w.n.chat, &caller, false)).unwrap();
    let workriver::views::brief::Brief::Lead(b) = brief else { panic!("expected the lead's brief") };
    assert_eq!(b.agents.len(), 30);
    assert!(b.agents.iter().all(|a| a.state == AgentState::Stopped && a.role() == Role::Worker));
    assert_eq!(rows.iter().filter(|a| a.role() == Role::Worker && a.state == AgentState::Stopped).count(), 30);
    assert_eq!(t.state(&user).0, State::Begun);
    assert_eq!(w.n.posted("agent").iter().filter(|m| m.recipient.as_deref() == Some("teamlead")).count(), 0);
}

#[test]
fn a_closed_manager_is_told_nothing_of_a_teamlead_that_stopped_and_is_started_again() {
    let t = up();
    let (manager, _) = manager_closed_to_effect(&t, delivery::Sender::User);
    assert!(t.agent(&manager).accounted());
    let lead = &t.crew.team.lead.id;
    t.sidecar(lead, 1);
    t.run();
    t.kill(lead);
    waited(&t, lead, PAST);
    t.no_failures();
    assert_eq!(t.agent(lead).generation, 2);
    assert_eq!(said_of(&t, lead), [(None, format!("Agent {lead} stopped and is being started again (generation 2)."))]);
}

#[test]
fn a_system_post_to_a_bound_teamlead_is_given_to_its_sidecar_on_the_queue_s_next_turn() {
    let t = up();
    let x = t.x();
    let lead = t.crew.team.lead.id.clone();
    let g = t.agent(&lead).generation;
    t.sidecar(&lead, g);
    t.run();
    let lead_conn = t.consumer.borrow().bound(&lead).expect("the teamlead's sidecar is bound").0;
    // x's harness exits: in the frame's unit workriver posts to the teamlead and writes its
    // row, which raises its thing; the commit puts `Event::Give` on the queue, and its
    // handling gives it to the teamlead's sidecar.
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Frame { conn, frame: ToDaemon::Stopped { seq: 100, reason: Some("the harness ended".into()), no_session: false } }, t.clock.get());
    assert!(h.failures.is_empty(), "{:?}", h.failures);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    let told: i64 = t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE recipient = 'teamlead' AND text LIKE '%stopped: its harness exited.'", [], |r| r.get(0)).unwrap();
    assert_eq!(told, 1, "one system post to the teamlead");
    let told: Vec<Event> = t.told.lock().unwrap().drain(..).collect();
    let post: String = t.k.w.n.raw().query_row("SELECT id FROM message WHERE recipient = 'teamlead' AND text LIKE '%stopped: its harness exited.'", [], |r| r.get(0)).unwrap();
    let post = ThingId::parse(&post).unwrap();
    assert!(told.iter().any(|e| matches!(e, Event::Give { thing, agent } if *thing == post && *agent == lead)), "the commit handed on the post, naming its agent: {told:?}");
    for e in told {
        let h = t.consumer.borrow_mut().handle(&t.ag(), e, t.clock.get());
        assert!(h.failures.is_empty(), "{:?}", h.failures);
    }
    assert!(given_on(&t, lead_conn, &post), "the teamlead's sidecar is given the post");
}

#[test]
fn a_route_s_post_raises_its_thing_and_its_handling_gives_it_to_the_agent_s_sidecar() {
    let t = up();
    let x = t.x();
    let w = &t.k.w;
    let id = w.task(&t.crew.team, workriver::work::Kind::Implement, None);
    // The route's unit: the assignment is posted to x with its row, which raises its thing on
    // the unit; the commit hands it on, as the daemon's listener puts it: `Event::Give`.
    w.work().assign(&t.crew.team.tl, &id, &x).unwrap();
    let told: Vec<Event> = t.told.lock().unwrap().drain(..).collect();
    let [Event::Give { thing, agent }] = &told[..] else { panic!("the commit handed on the post, once: {told:?}") };
    assert_eq!(*agent, x, "the event names the agent the post is delivered to");
    let thing = thing.clone();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let h = t.consumer.borrow_mut().handle(&t.ag(), told.into_iter().next().unwrap(), t.clock.get());
    assert!(h.failures.is_empty(), "{:?}", h.failures);
    assert!(given_on(&t, conn, &thing), "x's sidecar is given the assignment");
}

// ---- X14: idle reminders (runtime.md 6) -----------------------------------------------------

/// A task's state as the user reads it.
fn gate_state(w: &node::world::World, id: &workriver::ids::TaskId) -> workriver::work::TaskState {
    w.n.b.read(|v| workriver::work::show_task(w.n.b, v, w.n.others, &w.user, id)).unwrap().task.state
}

/// `a` idle (or in its state) for `d` by now: its `state_since` moved back, as the pass reads
/// the time from the one clock.
fn idle_for(t: &T, a: &AgentId, d: std::time::Duration) {
    let since = humantime::format_rfc3339_micros(std::time::SystemTime::now() - d).to_string();
    t.k.w.n.raw().execute("UPDATE agent SET state_since = ?1 WHERE id = ?2", [since.as_str(), a.as_str()]).unwrap();
}

/// A pass, and when it asks to run the reminders again.
fn pass_reminding(t: &T) -> Option<std::time::SystemTime> {
    let mut h = t.consumer.borrow_mut().handle(&t.ag(), Event::Changed, t.clock.get());
    assert!(h.failures.is_empty(), "{:?}", h.failures);
    h.remind_at.take()
}

/// The reminders that stand, as (subject, kind, stage), in the order written.
fn reminded(t: &T) -> Vec<(String, String, u32)> {
    let raw = t.k.w.n.raw();
    let mut st = raw.prepare("SELECT subject_id, kind, stage FROM reminder WHERE stage > 0 ORDER BY rowid").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
}

/// A little past a reminder's time.
const PAST: std::time::Duration = std::time::Duration::from_secs(1);

#[test]
fn a_workers_name_is_not_in_its_quota_reminder_or_close_notice() {
    let t = up();
    let x = t.x();
    let w = &t.k.w;
    w.n.raw().execute("UPDATE agent SET name = 'chosen name' WHERE id = ?1", [x.as_str()]).unwrap();
    idle_for(&t, &x, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    let id = holds(&t, &x);
    idle_for(&t, &x, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    answers(&t, &x);
    idle_for(&t, &x, agents::SECOND_REMINDER + PAST);
    pass_reminding(&t);
    assert!(reminded(&t).contains(&(id.to_string(), "task".into(), 2)));
    t.line(&x, json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    t.ag().close(&w.user, &x, 1).unwrap();
    t.run();
    t.no_failures();
    let posts: Vec<_> = w.n.posted("agent").into_iter().filter(|m| m.recipient.as_deref() == Some("teamlead")).collect();
    assert_eq!(posts.len(), 4, "{posts:?}");
    for post in posts {
        assert!(post.text.contains(x.as_str()) && !post.text.contains("chosen name"), "{}", post.text);
    }
}

#[test]
fn a_task_assigned_and_not_started_is_reminded_as_one_being_done() {
    let t = up();
    let x = t.x();
    let id = holds(&t, &x);
    assert_eq!(t.agent(&x).state, AgentState::Idle);
    idle_for(&t, &x, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    assert_eq!(reminded(&t), vec![(id.to_string(), "task".into(), 1)], "the todo task's first reminder, to it in the task's thread");
}

#[test]
fn an_idle_agent_whose_harness_cannot_be_used_is_reminded_of_nothing_until_it_can_and_counts_from_then() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let a = t.agent(&x);
    assert_eq!(a.state, AgentState::Idle);
    t.handle(Event::Frame { conn, frame: ToDaemon::Unusable { seq: 100, reason: "quota".into(), text: None } });
    idle_for(&t, &x, agents::FIRST_REMINDER * 4);
    assert_eq!(pass_reminding(&t), None, "no reminder to come while it cannot be used");
    assert!(reminded(&t).is_empty());
    let before = t.agent(&x).state_since;
    t.handle(Event::Frame { conn, frame: ToDaemon::Usable { seq: 101 } });
    assert!(t.agent(&x).state_since > before, "the idle time counts from when the harness can be used again");
    idle_for(&t, &x, agents::FIRST_REMINDER - std::time::Duration::from_secs(60));
    let back = t.agent(&x).state_since;
    assert_eq!(pass_reminding(&t), Some(back + agents::FIRST_REMINDER), "the reminder's deadline, not yet due");
    assert!(reminded(&t).is_empty());
    idle_for(&t, &x, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    assert_eq!(reminded(&t), vec![(x.to_string(), "free".into(), 1)]);
}

/// What "needs you" says of a task its agent stopped on, and the numbers beside it, which count
/// the same: (task, gone) of each row, the project's and the intent's.
fn stopped_rows(t: &T) -> (Vec<(String, bool)>, u32, u32) {
    use workriver::views::needs;
    let w = &t.k.w;
    w.n.b
        .read(|v| {
            let open = needs::open(w.n.b, v, &w.user)?;
            let counts = needs::counts(w.n.b, v, w.n.chat, &w.user, &open)?;
            let list = needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?;
            Ok::<_, workriver::access::Error>((list.halted.stopped.iter().map(|s| (s.task.id.to_string(), s.gone)).collect(), counts.of_project(&w.project), counts.of_intent(&t.crew.team.intent)))
        })
        .unwrap()
}

/// page.md 7.2: a worker idle on a task it holds is told, then its teamlead; still idle after
/// that, the user has a row. It goes when something new reaches the agent.
#[test]
fn a_worker_idle_on_its_task_after_its_teamlead_was_told_needs_the_user() {
    let t = up();
    let x = t.x();
    let w = &t.k.w;
    let id = holds(&t, &x);
    let none = (vec![], 0, 0);
    idle_for(&t, &x, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    assert_eq!(stopped_rows(&t), none, "its own reminder first");
    answers(&t, &x);
    idle_for(&t, &x, agents::SECOND_REMINDER + PAST);
    assert_eq!(stopped_rows(&t), none, "its teamlead not told yet");
    pass_reminding(&t);
    assert_eq!(stopped_rows(&t), (vec![(id.to_string(), false)], 1, 1));
    // What waits on the user is that thing's row, not this one's.
    w.n.raw().execute("UPDATE agent SET unusable_reason = 'quota', unusable_since = state_since WHERE id = ?1", [x.as_str()]).unwrap();
    assert_eq!(stopped_rows(&t), none);
    w.n.raw().execute("UPDATE agent SET unusable_reason = NULL, unusable_since = NULL WHERE id = ?1", [x.as_str()]).unwrap();
    assert_eq!(stopped_rows(&t).1, 1);
    let card = asks_the_user(&t, &x, "Which colour?");
    assert_eq!(stopped_rows(&t), (vec![], 1, 1), "its question is that row");
    workriver::inputs::question::settle(w.n.b, w.n.chat, &w.n.caller_of(&workriver::agents::reference(&t.agent(&x))), &card).unwrap();
    assert_eq!(stopped_rows(&t).0.len(), 1);
    // Written to, and idle again after that: the reminders of the time before say nothing of it.
    t.send(t.lead(), Recipient::Agent(x.clone()), "go on");
    assert_eq!(stopped_rows(&t), none);
    answers(&t, &x);
    assert_eq!((t.agent(&x).state, stopped_rows(&t)), (AgentState::Idle, none.clone()));
    // Its process gone, it waits for no quota (the quota's row leaves it out): it is here, with
    // an expired sign-in still that row's.
    for (state, reason, rows) in [("lost", "quota", vec![]), ("stopped", "quota", vec![(id.to_string(), true)]), ("stopped", "sign_in", vec![])] {
        idle_for(&t, &x, std::time::Duration::from_secs(61));
        w.n.raw().execute("UPDATE agent SET state = ?1, unusable_reason = ?2, unusable_since = state_since WHERE id = ?3", [state, reason, x.as_str()]).unwrap();
        assert_eq!(stopped_rows(&t).0, rows, "{state}, {reason}");
    }
    // Gone while its question waits, it is that row still, in the list and in the numbers.
    w.n.raw().execute("UPDATE agent SET unusable_reason = NULL, unusable_since = NULL WHERE id = ?1", [x.as_str()]).unwrap();
    assert_eq!(stopped_rows(&t), (vec![(id.to_string(), true)], 1, 1));
    asks_the_user(&t, &x, "Which size?");
    assert_eq!(stopped_rows(&t), (vec![], 1, 1));
}

/// `a`'s question to the user in its team's channel.
fn asks_the_user(t: &T, a: &AgentId, title: &str) -> workriver::ids::MessageId {
    let n = &t.k.w.n;
    let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(t.crew.team.intent.clone()));
    let ask = Some(workriver::inputs::Question { title: title.into(), options: vec![] });
    workriver::inputs::post(n.b, n.chat, &n.caller_of(&workriver::agents::reference(&t.agent(a))), &workriver::inputs::Post { place, to: None, text: String::new(), draft: None, files: vec![], ask }).unwrap()
}

/// The user's answer to the question of `card`, asked by `a` in its team's channel.
fn answers_card(t: &T, a: &AgentId, card: &workriver::ids::MessageId, text: &str) -> workriver::ids::MessageId {
    let n = &t.k.w.n;
    let place = workriver_chat::Place::thread(workriver_chat::Channel::Intent(t.crew.team.intent.clone()), card.clone());
    let draft = Some(workriver::ids::DraftId::parse(card.as_str()).unwrap());
    workriver::inputs::post(n.b, n.chat, &t.k.w.user, &workriver::inputs::Post { place, to: Some(Recipient::Agent(a.clone())), text: text.into(), draft, files: vec![], ask: None }).unwrap()
}

/// An agent that asked the user and is idle on its task waits for them, as one whose request is
/// pending: neither it nor its teamlead is reminded, until it settled what it asked.
#[test]
fn an_agent_that_asked_the_user_is_reminded_of_nothing_while_its_question_waits() {
    let t = up();
    let x = t.x();
    let id = holds(&t, &x);
    let card = asks_the_user(&t, &x, "Which colour?");
    for d in [agents::FIRST_REMINDER, agents::SECOND_REMINDER] {
        idle_for(&t, &x, d + PAST);
        pass_reminding(&t);
        assert_eq!(reminded(&t), vec![]);
    }
    let n = &t.k.w.n;
    workriver::inputs::question::settle(n.b, n.chat, &n.caller_of(&workriver::agents::reference(&t.agent(&x))), &card).unwrap();
    idle_for(&t, &x, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    assert_eq!(reminded(&t), vec![(id.to_string(), "task".into(), 1)]);
}

/// runtime.md 6, the manager's reading: an agent whose task comes after a waiting gate waits
/// on the user and is not reminded; once the user answers, its task is.
#[test]
fn an_agent_whose_task_comes_after_a_waiting_gate_is_reminded_only_once_the_gate_is_answered() {
    let t = up();
    let x = t.x();
    let w = &t.k.w;
    let team = &t.crew.team;
    let gate = w.task(team, workriver::work::Kind::Gate, None);
    let after = w.work().add_task(&team.tl, &team.intent, &workriver::work::NewTask { after: vec![gate.clone()], ..w.new_task(team, workriver::work::Kind::Implement, "after the gate") }).unwrap();
    w.work().assign(&team.tl, &after, &x).unwrap();
    answers(&t, &x);
    idle_for(&t, &x, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    assert_eq!(gate_state(w, &gate), workriver::work::TaskState::Waiting, "X17 in the same pass");
    assert_eq!(reminded(&t).len(), 0, "waiting on the user");
    workriver::inputs::answer_gate(w.n.b, &w.work(), &w.user, &gate, workriver::work::Verdict::Done(None), Ok(&[])).unwrap();
    pass_reminding(&t);
    assert_eq!(reminded(&t).len(), 0, "it waited on the user until now");
    ended_for(&t, &gate, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    assert_eq!(reminded(&t), vec![(after.to_string(), "task".into(), 1)]);
}

/// The time an agent waited on the user is not idle time: the user answers a gate, or drops it, long
/// after the agent went idle, and nothing is due then; both reminders count from the gate's end.
#[test]
fn a_gate_that_ends_late_brings_no_reminder_at_once() {
    for dropped in [false, true] {
        let t = up();
        let x = t.x();
        let w = &t.k.w;
        let team = &t.crew.team;
        let gate = w.task(team, workriver::work::Kind::Gate, None);
        let after = w.work().add_task(&team.tl, &team.intent, &workriver::work::NewTask { after: vec![gate.clone()], ..w.new_task(team, workriver::work::Kind::Implement, "after the gate") }).unwrap();
        w.work().assign(&team.tl, &after, &x).unwrap();
        answers(&t, &x);
        idle_for(&t, &x, agents::FIRST_REMINDER * 6);
        pass_reminding(&t);
        assert_eq!(gate_state(w, &gate), workriver::work::TaskState::Waiting, "X17 in the same pass");
        if dropped {
            w.work().drop_task(&w.user, &gate, "not needed").unwrap();
        } else {
            workriver::inputs::answer_gate(w.n.b, &w.work(), &w.user, &gate, workriver::work::Verdict::Done(None), Ok(&[])).unwrap();
        }
        let next = pass_reminding(&t);
        assert_eq!(reminded(&t), vec![], "dropped: {dropped}");
        let next = next.expect("a reminder to come");
        let left = next.duration_since(std::time::SystemTime::now()).unwrap();
        assert!(left <= agents::FIRST_REMINDER && left > agents::FIRST_REMINDER - std::time::Duration::from_secs(60), "{left:?}");
        ended_for(&t, &gate, agents::FIRST_REMINDER + PAST);
        pass_reminding(&t);
        assert_eq!(reminded(&t), vec![(after.to_string(), "task".into(), 1)], "dropped: {dropped}");
    }
}

/// `gate` ended `d` ago by now.
fn ended_for(t: &T, gate: &workriver::ids::TaskId, d: std::time::Duration) {
    let at = humantime::format_rfc3339_micros(std::time::SystemTime::now() - d).to_string();
    t.k.w.n.raw().execute("UPDATE task SET updated_at = ?1 WHERE id = ?2", [at.as_str(), gate.as_str()]).unwrap();
}

/// A gate after a task the agent delivered is not of its task: the agent is reminded.
#[test]
fn a_waiting_gate_after_a_task_the_agent_delivered_does_not_hold_its_reminder() {
    let t = up();
    let x = t.x();
    let w = &t.k.w;
    let team = &t.crew.team;
    let xc = w.n.agent_caller(&t.crew.x, None);
    let done = w.delivered(team, workriver::work::Kind::Implement, None, &x, &xc, None);
    answers(&t, &x);
    let gate = w.work().add_task(&team.tl, &team.intent, &workriver::work::NewTask { after: vec![done], ..w.new_task(team, workriver::work::Kind::Gate, "try it") }).unwrap();
    t.handle(Event::Changed);
    assert_eq!(gate_state(w, &gate), workriver::work::TaskState::Waiting, "X17 in the pass");
    idle_for(&t, &x, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    assert_eq!(reminded(&t), vec![(x.to_string(), "free".into(), 1)]);
}

/// The present version's `the_agent_of_a_result_is_kept...`: while the gate that asks about a
/// design or research is not answered, its agent is not proposed for closing: the user may
/// still discuss it with the agent. Once it is, it is.
#[test]
fn the_agent_of_a_design_is_not_free_until_its_gate_is_answered() {
    let t = up();
    let x = t.x();
    let w = &t.k.w;
    let team = &t.crew.team;
    let xc = w.n.agent_caller(&t.crew.x, None);
    let design = w.delivered(team, workriver::work::Kind::Design, None, &x, &xc, None);
    answers(&t, &x);
    let output: String = w.n.raw().query_row("SELECT delivery_message_id FROM task WHERE id = ?1", [design.as_str()], |r| r.get(0)).unwrap();
    let gate = w.work().add_task(&team.tl, &team.intent, &workriver::work::NewTask { inputs: vec![workriver::ids::MessageId::parse(&output).unwrap()], subkind: Some("decide".into()), ..w.new_task(team, workriver::work::Kind::Gate, "confirm") }).unwrap();
    t.handle(Event::Changed);
    assert_eq!(gate_state(w, &gate), workriver::work::TaskState::Waiting, "X17 in the pass");
    idle_for(&t, &x, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    assert_eq!(reminded(&t), vec![], "the user is asked about its design");
    workriver::inputs::answer_gate(w.n.b, &w.work(), &w.user, &gate, workriver::work::Verdict::Done(None), Ok(&[])).unwrap();
    idle_for(&t, &x, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    assert_eq!(reminded(&t), vec![(x.to_string(), "free".into(), 1)]);
}

// ---- one wait, one reminder (runtime.md 6) ----------------------------------------------------

/// `d` goes by and nothing happens: the times the pass counts from are that much further back, as
/// it reads the time from the one clock ([`idle_for`] moves one row's alone).
fn goes_by(t: &T, d: Duration) {
    let raw = t.k.w.n.raw();
    for (table, column) in [("agent", "state_since"), ("agent", "up_since"), ("task", "updated_at")] {
        let mut st = raw.prepare(&format!("SELECT rowid, {column} FROM {table} WHERE {column} IS NOT NULL")).unwrap();
        let rows: Vec<(i64, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        for (id, at) in rows {
            let back = humantime::format_rfc3339_micros(humantime::parse_rfc3339(&at).unwrap() - d).to_string();
            raw.execute(&format!("UPDATE {table} SET {column} = ?1 WHERE rowid = ?2"), (back, id)).unwrap();
        }
    }
}

const MINUTE: Duration = Duration::from_secs(60);

/// The teamlead's sidecar bound, its team working, and what it was given at its start done: idle.
/// The workers are not here, so that nothing is said of them.
fn lead_up() -> (T, AgentId) {
    let t = T::new();
    let lead = lead_of(&t);
    t.sidecar(&lead, 1);
    answers(&t, &lead);
    assert_eq!(t.agent(&lead).state, AgentState::Idle);
    (t, lead)
}

/// A task of the crew's team, assigned to `a`, who read that and ended its turn.
fn holds(t: &T, a: &AgentId) -> workriver::ids::TaskId {
    let id = t.k.w.task(&t.crew.team, workriver::work::Kind::Implement, None);
    t.work.assign(&t.crew.team.tl, &id, a).unwrap();
    answers(t, a);
    id
}

/// `a` runs one turn for the message given to it, says something and ends it.
fn answers(t: &T, a: &AgentId) {
    begins(t, a);
    ends(t, a);
}

/// The turn that the message given to `a` began, up to its first output.
fn begins(t: &T, a: &AgentId) {
    t.run();
    let turn = t.agent(a).turn;
    assert_eq!((t.agent(a).state, t.agent(a).ended_turn), (AgentState::Working, turn.checked_sub(1)), "a message was given to it");
    let h = format!("h{turn}");
    t.cars.borrow_mut().get_mut(a).unwrap().r.runs(&h);
    t.line(a, json!({"t": "output", "turn": h, "text": "I wait for the user"}));
}

/// The turn that the message given to `a` began fails: the harness's sign-in has expired.
fn expires(t: &T, a: &AgentId) {
    t.run();
    let h = format!("h{}", t.agent(a).turn);
    t.cars.borrow_mut().get_mut(a).unwrap().r.runs(&h);
    t.line(a, json!({"t": "unusable", "reason": "sign_in", "turn": h, "text": "expired"}));
    t.line(a, json!({"t": "ended", "turn": h, "how": "failed"}));
}

/// That message tried again at the minute, and the harness works: up to its first output.
fn tried(t: &T, a: &AgentId) {
    t.cars.borrow_mut().get_mut(a).unwrap().r.step(Input::Timer(Timer::Minute));
    begins(t, a);
}

/// `a`'s running turn ends; a message that waits begins the next at once.
fn ends(t: &T, a: &AgentId) {
    let turn = t.agent(a).turn;
    t.line(a, json!({"t": "ended", "turn": format!("h{turn}"), "how": "completed"}));
    assert_eq!(t.agent(a).ended_turn, Some(turn));
}

/// Hours go by with a pass every ten minutes; `a` answers each reminder it gets.
fn hours(t: &T, a: &AgentId) {
    for _ in 0..30 {
        goes_by(t, 10 * MINUTE);
        let before = sent(t).len();
        pass_reminding(t);
        for (to, _) in sent(t).split_off(before) {
            if to == a.as_str() || to == "teamlead" && *a == lead_of(t) {
                answers(t, a);
            }
        }
    }
}

/// Every reminder sent, as (who got it, the row of the table and its step), in the order written.
/// [`reminded`] has what stands as said.
fn sent(t: &T) -> Vec<(String, &'static str)> {
    let word = |text: &str| {
        [("Your task is still open", "task 1"), ("on a task that is still open", "task 2"), ("Your team is working", "lead 1"), ("while its team is working", "lead 2"), ("with no task. Close it", "free")]
            .into_iter()
            .find_map(|(words, row)| text.contains(words).then_some(row))
    };
    t.k.w.n.posted("agent").into_iter().filter_map(|m| Some((m.recipient?, word(&m.text)?))).collect()
}

fn to(a: &AgentId, row: &'static str) -> (String, &'static str) {
    (a.to_string(), row)
}

fn to_lead(row: &'static str) -> (String, &'static str) {
    ("teamlead".into(), row)
}

fn to_manager(row: &'static str) -> (String, &'static str) {
    ("manager".into(), row)
}

/// The loop of the trial: the teamlead answers "I wait for the user", and that turn made it idle
/// anew, so that it was reminded every ten minutes and its manager never told. One wait is one
/// reminder, its manager told once about thirty minutes in, and nothing after.
#[test]
fn a_teamlead_that_waits_is_reminded_once_and_its_manager_told_once() {
    let (t, lead) = lead_up();
    goes_by(&t, 10 * MINUTE + PAST);
    pass_reminding(&t);
    assert_eq!(sent(&t), vec![to(&lead, "lead 1")]);
    answers(&t, &lead);
    goes_by(&t, 10 * MINUTE + PAST);
    let next = pass_reminding(&t).expect("its manager is told at thirty minutes");
    assert_eq!(sent(&t), vec![to(&lead, "lead 1")], "its own answer is nothing new");
    let left = next.duration_since(SystemTime::now()).unwrap();
    assert!(left <= 10 * MINUTE && left > 9 * MINUTE, "twenty minutes from its answer: {left:?}");
    goes_by(&t, 10 * MINUTE);
    pass_reminding(&t);
    let both = vec![to(&lead, "lead 1"), to_manager("lead 2")];
    assert_eq!(sent(&t), both);
    hours(&t, &lead);
    assert_eq!(sent(&t), both, "silence after that");
    t.no_failures();
}

/// The same for an agent reminded of the tasks it holds, each once; once its teamlead was told, the
/// user has their rows of "needs you", which look for that reminder.
#[test]
fn a_worker_that_waits_on_its_tasks_is_reminded_once_of_each_and_its_teamlead_told_once() {
    let t = up();
    let x = t.x();
    let ids = [holds(&t, &x), holds(&t, &x)].map(|id| (id.to_string(), false));
    goes_by(&t, 10 * MINUTE + PAST);
    pass_reminding(&t);
    let own = vec![to(&x, "task 1"); 2];
    assert_eq!(sent(&t), own, "both in one pass");
    answers(&t, &x);
    answers(&t, &x);
    assert_eq!(stopped_rows(&t).0, vec![]);
    hours(&t, &x);
    assert_eq!(sent(&t), [own, vec![to_lead("task 2"); 2]].concat());
    let mut rows = stopped_rows(&t).0;
    rows.sort_by_key(|r| *r != ids[0]);
    assert_eq!(rows, ids);
    t.no_failures();
}

/// Something new begins a new wait, whose reminders are its own: a message, also one that joins the
/// turn a reminder began.
#[test]
fn a_message_after_a_reminder_begins_a_new_wait() {
    use workriver::agents::question::{Row, cards};
    for joins in [false, true] {
        let (t, lead) = lead_up();
        let n = &t.k.w.n;
        goes_by(&t, 10 * MINUTE + PAST);
        pass_reminding(&t);
        begins(&t, &lead);
        if joins {
            // What the teamlead asked and did not wait for is answered into its running turn.
            let body = r#"{"text":"Which colour?","questions":[{"title":"Which colour?","options":["red"]}]}"#;
            cards(n.b, n.chat, &lead, "0123456789abcdef0123456789abcdef", 1, std::iter::once(Row { seq: 1, at: "2026-12-28T14:02:00.000Z", body })).unwrap();
            let card = n.messages().into_iter().rfind(|m| m.kind == "question").unwrap().id;
            let m = answers_card(&t, &lead, &workriver::ids::MessageId::parse(card.as_str()).unwrap(), "red");
            t.run();
            assert_eq!((t.row(&thing(&m)).state, t.row(&thing(&m)).turn), (State::Begun, Some(2)), "in the turn the reminder began");
            let id = t.cars.borrow().get(&lead).unwrap().r.written.iter().rev().find(|(v, _)| v["t"] == "prompt").unwrap().0["id"].clone();
            t.line(&lead, json!({"t": "accepted", "id": id, "turn": "h2"}));
            t.line(&lead, json!({"t": "echo", "id": id, "turn": "h2"}));
            t.line(&lead, json!({"t": "output", "turn": "h2", "text": "red it is"}));
            ends(&t, &lead);
        } else {
            ends(&t, &lead);
            t.send(Who::Human, Recipient::Agent(lead.clone()), "go on with the second part");
            answers(&t, &lead);
        }
        goes_by(&t, 9 * MINUTE);
        pass_reminding(&t);
        assert_eq!(sent(&t).len(), 1, "joins: {joins}: counted from the new turn's end");
        goes_by(&t, MINUTE + PAST);
        pass_reminding(&t);
        assert_eq!(sent(&t), vec![to(&lead, "lead 1"); 2], "joins: {joins}");
        t.no_failures();
    }
}

/// A message to a teamlead idle for hours, and the pass of that same commit: its turn has not begun,
/// so it is idle as long as before. It has something to do and is reminded of nothing.
#[test]
fn an_agent_a_message_waits_for_is_not_reminded() {
    let (t, lead) = lead_up();
    goes_by(&t, 10 * MINUTE + PAST);
    pass_reminding(&t);
    answers(&t, &lead);
    hours(&t, &lead);
    let both = vec![to(&lead, "lead 1"), to_manager("lead 2")];
    assert_eq!(sent(&t), both);
    let m = t.send(Who::Human, Recipient::Agent(lead.clone()), "go on with the second part");
    assert_eq!(pass_reminding(&t), None);
    assert_eq!((t.state(&thing(&m)).0, t.agent(&lead).state), (State::Waiting, AgentState::Idle));
    assert_eq!(sent(&t), both);
    answers(&t, &lead);
    goes_by(&t, 10 * MINUTE + PAST);
    pass_reminding(&t);
    assert_eq!(sent(&t), [both, vec![to(&lead, "lead 1")]].concat());
}

/// Messages taken back leave the agent idle since the same moment, and what is said of that is said
/// and over again and again. Each message is written all the same.
#[test]
fn a_message_is_written_whatever_was_said_of_the_same_idle_period_before() {
    let t = up();
    let x = t.x();
    goes_by(&t, 10 * MINUTE + PAST);
    for _ in 0..3 {
        pass_reminding(&t);
        assert_eq!(reminded(&t), vec![(x.to_string(), "free".into(), 1)]);
        let m = t.send(t.lead(), Recipient::Agent(x.clone()), "taken back");
        assert_eq!(reminded(&t), vec![]);
        t.k.w.n.raw().execute("UPDATE delivery SET state = 'not_done', reason = 'void' WHERE thing_id = ?1", [m.as_str()]).unwrap();
    }
    assert_eq!(sent(&t), vec![to_lead("free"); 3]);
}

/// An idle worker's reminder wakes the teamlead and is nothing new to it: what was said of its own
/// waiting is not said again.
#[test]
fn an_idle_workers_reminder_is_nothing_new_to_its_teamlead() {
    let (t, lead) = lead_up();
    let x = t.x();
    goes_by(&t, 10 * MINUTE + PAST);
    pass_reminding(&t);
    answers(&t, &lead);
    t.sidecar(&x, 1);
    t.run();
    goes_by(&t, 10 * MINUTE + PAST);
    pass_reminding(&t);
    assert_eq!(sent(&t), vec![to(&lead, "lead 1"), to_lead("free")]);
    answers(&t, &lead);
    hours(&t, &lead);
    assert_eq!(sent(&t), vec![to(&lead, "lead 1"), to_lead("free"), to_manager("lead 2")]);
    t.no_failures();
}

/// The link to `a`'s machine is cut and comes back: the row was `lost` and is `idle` anew.
fn comes_back(t: &T, a: &AgentId) {
    let since = t.agent(a).state_since;
    t.cut(a);
    assert_eq!(t.agent(a).state, AgentState::Lost);
    t.connect(a);
    t.run();
    assert!(t.agent(a).state == AgentState::Idle && t.agent(a).state_since > since);
}

/// What was said is not said again because the data service started again, or the link to an agent's
/// machine was cut and came back.
#[test]
fn a_restart_of_either_service_repeats_no_reminder() {
    for data_service in [true, false] {
        let (t, lead) = lead_up();
        let x = t.x();
        t.sidecar(&x, 1);
        t.send(t.lead(), Recipient::Agent(x.clone()), "one");
        answers(&t, &x);
        goes_by(&t, 10 * MINUTE + PAST);
        pass_reminding(&t);
        let first = sent(&t);
        assert!(first.len() == 2 && first.contains(&to(&lead, "lead 1")) && first.contains(&to_lead("free")), "{first:?}");
        answers(&t, &lead);
        answers(&t, &lead);
        if data_service {
            t.restart();
            assert_eq!((t.agent(&x).state, t.agent(&lead).state), (AgentState::Idle, AgentState::Idle));
        } else {
            comes_back(&t, &x);
            comes_back(&t, &lead);
        }
        hours(&t, &lead);
        assert_eq!(sent(&t), [first, vec![to_manager("lead 2")]].concat(), "only what was still to come (the data service: {data_service})");
        t.no_failures();
    }
}

/// Nothing is read of how the last turn began, so nothing in that can bring a reminder again: no turn
/// ever, one the harness began by itself, one whose message was recorded with no beginning.
#[test]
fn a_worker_whose_link_comes_back_again_and_again_is_proposed_for_closing_once() {
    for turn in ["none", "the harness's own", "no receipt of its beginning"] {
        let t = up();
        let x = t.x();
        match turn {
            "none" => {}
            "the harness's own" => {
                t.line(&x, json!({"t": "started", "turn": "h1"}));
                t.line(&x, json!({"t": "output", "turn": "h1", "text": "the build has ended"}));
                ends(&t, &x);
            }
            _ => {
                let id = t.send(t.lead(), Recipient::Agent(x.clone()), "one");
                t.run_to(|e| matches!(e, Event::Frame { frame: ToDaemon::Entry(p::Entry { state: p::EntryState::Begun, .. }), .. }));
                t.cut(&x);
                assert_eq!(t.state(&thing(&id)).0, State::Waiting);
                t.cars.borrow_mut().get_mut(&x).unwrap().r.runs("h1");
                t.line(&x, json!({"t": "output", "turn": "h1", "text": "done"}));
                t.line(&x, json!({"t": "ended", "turn": "h1", "how": "completed"}));
                t.connect(&x);
                t.run();
                assert_eq!((t.state(&thing(&id)).0, t.agent(&x).turn), (State::Effect, 1));
            }
        }
        for _ in 0..3 {
            goes_by(&t, 11 * MINUTE);
            pass_reminding(&t);
            comes_back(&t, &x);
        }
        assert_eq!(sent(&t), vec![to_lead("free")], "its last turn: {turn}");
        t.no_failures();
    }
}

/// The link is cut, or the harness cannot be used, between the two reminders: the second counts from
/// when that is over.
#[test]
fn what_is_still_to_come_counts_from_when_the_agent_is_back() {
    for cut in [true, false] {
        let (t, lead) = lead_up();
        goes_by(&t, 10 * MINUTE + PAST);
        pass_reminding(&t);
        answers(&t, &lead);
        let conn = t.consumer.borrow().bound(&lead).unwrap().0;
        if cut {
            t.cut(&lead);
        } else {
            t.handle(Event::Frame { conn, frame: ToDaemon::Unusable { seq: 100, reason: "quota".into(), text: None } });
        }
        goes_by(&t, 60 * MINUTE);
        if cut {
            t.connect(&lead);
            t.run();
        } else {
            t.handle(Event::Frame { conn, frame: ToDaemon::Usable { seq: 101 } });
        }
        assert_eq!((t.agent(&lead).state, t.agent(&lead).unusable_reason), (AgentState::Idle, None));
        goes_by(&t, 19 * MINUTE);
        pass_reminding(&t);
        assert_eq!(sent(&t), vec![to(&lead, "lead 1")], "cut: {cut}");
        goes_by(&t, MINUTE + PAST);
        pass_reminding(&t);
        assert_eq!(sent(&t), vec![to(&lead, "lead 1"), to_manager("lead 2")], "cut: {cut}");
        t.no_failures();
    }
}

/// A new start of the agent is something new: it is told to look again, and one that then waits is
/// reminded as any.
#[test]
fn a_new_start_of_the_agent_begins_a_new_wait() {
    let t = up();
    let x = t.x();
    holds(&t, &x);
    goes_by(&t, 10 * MINUTE + PAST);
    pass_reminding(&t);
    answers(&t, &x);
    t.kill(&x);
    t.ag().resume(&t.crew.team.tl, &x).unwrap();
    t.run();
    assert_eq!(t.agent(&x).generation, 2);
    answers(&t, &x);
    goes_by(&t, 10 * MINUTE + PAST);
    pass_reminding(&t);
    assert_eq!(sent(&t), vec![to(&x, "task 1"); 2]);
}

/// The time an agent worked on what a reminder told it is not idle time, and what it handed in then
/// is not spoken of again.
#[test]
fn a_long_turn_a_reminder_began_is_not_idle_time() {
    for delivers in [false, true] {
        let t = up();
        let x = t.x();
        let id = holds(&t, &x);
        let xc = t.k.w.n.agent_caller(&t.crew.x, None);
        t.work.start_task(&xc, &id).unwrap();
        goes_by(&t, 10 * MINUTE + PAST);
        pass_reminding(&t);
        begins(&t, &x);
        goes_by(&t, 120 * MINUTE);
        if delivers {
            t.work.deliver(&xc, &id, &node::world::note("done")).unwrap();
        }
        ends(&t, &x);
        goes_by(&t, 9 * MINUTE);
        pass_reminding(&t);
        assert_eq!(sent(&t), vec![to(&x, "task 1")], "delivers: {delivers}");
        goes_by(&t, 11 * MINUTE + PAST);
        pass_reminding(&t);
        assert_eq!(sent(&t), vec![to(&x, "task 1"), to_lead(if delivers { "free" } else { "task 2" })], "delivers: {delivers}");
    }
}

/// A teamlead takes a task in the turn a reminder began, whether or not the message that says so
/// reached it before the turn's end: it is not reminded of it at once, and once as any.
#[test]
fn a_task_taken_in_a_reminders_turn_is_not_reminded_of_at_once() {
    for reached in [true, false] {
        let (t, lead) = lead_up();
        goes_by(&t, 10 * MINUTE + PAST);
        pass_reminding(&t);
        begins(&t, &lead);
        let task = t.k.w.task(&t.crew.team, workriver::work::Kind::Implement, None);
        t.work.assign(&t.crew.team.tl, &task, &lead).unwrap();
        if reached {
            t.run();
        }
        goes_by(&t, 30 * MINUTE);
        ends(&t, &lead);
        pass_reminding(&t);
        assert_eq!(sent(&t), vec![to(&lead, "lead 1")], "reached: {reached}");
        answers(&t, &lead);
        hours(&t, &lead);
        assert_eq!(sent(&t), vec![to(&lead, "lead 1"), to(&lead, "task 1"), to_manager("task 2")], "reached: {reached}");
        t.no_failures();
    }
}

/// `gate` ended by the user.
fn end_gate(t: &T, gate: &workriver::ids::TaskId, dropped: bool) {
    let w = &t.k.w;
    if dropped {
        w.work().drop_task(&w.user, gate, "not needed").unwrap();
    } else {
        workriver::inputs::answer_gate(w.n.b, &w.work(), &w.user, gate, workriver::work::Verdict::Done(None), Ok(&[])).unwrap();
    }
}

/// While a gate of its intent waits for the user, a teamlead is reminded of nothing; once none does,
/// it is as any that was told something.
#[test]
fn a_teamlead_is_not_reminded_while_a_gate_of_its_intent_waits() {
    use workriver::work::{Kind, TaskState};
    for dropped in [false, true] {
        let (t, lead) = lead_up();
        let w = &t.k.w;
        let gates = [(); 2].map(|()| w.task(&t.crew.team, Kind::Gate, None));
        t.handle(Event::Changed);
        assert!(gates.iter().all(|g| gate_state(w, g) == TaskState::Waiting));
        goes_by(&t, 40 * MINUTE);
        assert_eq!((pass_reminding(&t), sent(&t)), (None, vec![]), "past both");
        end_gate(&t, &gates[0], dropped);
        answers(&t, &lead);
        goes_by(&t, 40 * MINUTE);
        assert_eq!((pass_reminding(&t), sent(&t)), (None, vec![]), "the other still waits");
        end_gate(&t, &gates[1], dropped);
        answers(&t, &lead);
        goes_by(&t, 9 * MINUTE);
        pass_reminding(&t);
        assert_eq!(sent(&t), vec![], "dropped: {dropped}");
        goes_by(&t, MINUTE + PAST);
        pass_reminding(&t);
        assert_eq!(sent(&t), vec![to(&lead, "lead 1")], "dropped: {dropped}");
    }
}

/// The answer of a gate the teamlead put before a worker's task goes to that worker alone. To the
/// teamlead the gate's end is something new all the same, and the time until then was no idle time:
/// its first reminder comes ten minutes after, whether or not it had one before the gate.
#[test]
fn a_gate_that_ends_unknown_to_the_teamlead_begins_a_new_wait_of_its() {
    use workriver::work::{Kind, NewTask, TaskState};
    for before in [false, true] {
        let (t, lead) = lead_up();
        let w = &t.k.w;
        let task = w.task(&t.crew.team, Kind::Implement, None);
        t.work.assign(&t.crew.team.tl, &task, &t.x()).unwrap();
        let mut all = vec![];
        if before {
            goes_by(&t, 10 * MINUTE + PAST);
            pass_reminding(&t);
            answers(&t, &lead);
            all.push(to(&lead, "lead 1"));
        }
        let gate = w.work().add_task(&t.crew.team.tl, &t.crew.team.intent, &NewTask { blocks: Some(task), ..node::world::new_task_on(None, Kind::Gate, "sign in") }).unwrap();
        t.run();
        assert_eq!(gate_state(w, &gate), TaskState::Waiting);
        goes_by(&t, 300 * MINUTE);
        pass_reminding(&t);
        assert_eq!(sent(&t), all, "the gate waits; before: {before}");
        let turn = t.agent(&lead).turn;
        end_gate(&t, &gate, false);
        t.run();
        assert_eq!((t.agent(&lead).state, t.agent(&lead).turn), (AgentState::Idle, turn), "nobody told it");
        goes_by(&t, 9 * MINUTE);
        pass_reminding(&t);
        assert_eq!(sent(&t), all, "before: {before}");
        goes_by(&t, MINUTE + PAST);
        pass_reminding(&t);
        all.push(to(&lead, "lead 1"));
        assert_eq!(sent(&t), all, "before: {before}");
    }
}

/// The other way round: the answer of a gate that comes before a worker's task only by its order goes
/// to the teamlead alone. The worker was reminded before the gate came to wait; now it can go on, and
/// is reminded of that.
#[test]
fn a_gate_that_ends_unknown_to_the_worker_after_it_begins_a_new_wait_of_its() {
    use workriver::work::{Kind, NewTask, TaskState};
    for dropped in [false, true] {
        let t = up();
        let x = t.x();
        let w = &t.k.w;
        let team = &t.crew.team;
        let add = |kind, after: &workriver::ids::TaskId| w.work().add_task(&team.tl, &team.intent, &NewTask { after: vec![after.clone()], ..w.new_task(team, kind, "next") }).unwrap();
        let first = w.task(team, Kind::Implement, None);
        let gate = add(Kind::Gate, &first);
        let task = add(Kind::Implement, &gate);
        w.work().assign(&team.tl, &task, &x).unwrap();
        answers(&t, &x);
        goes_by(&t, 10 * MINUTE + PAST);
        pass_reminding(&t);
        assert_eq!(sent(&t), vec![to(&x, "task 1")]);
        answers(&t, &x);
        let (y, yc) = (&t.crew.y.id, w.n.caller_of(&t.crew.y));
        w.work().assign(&team.tl, &first, y).unwrap();
        w.work().start_task(&yc, &first).unwrap();
        w.work().deliver(&yc, &first, &node::world::note("done")).unwrap();
        t.run();
        assert_eq!(gate_state(w, &gate), TaskState::Waiting);
        goes_by(&t, 300 * MINUTE);
        pass_reminding(&t);
        end_gate(&t, &gate, dropped);
        t.run();
        goes_by(&t, 9 * MINUTE);
        pass_reminding(&t);
        assert_eq!(sent(&t), vec![to(&x, "task 1")], "dropped: {dropped}");
        goes_by(&t, MINUTE + PAST);
        pass_reminding(&t);
        assert_eq!(sent(&t), vec![to(&x, "task 1"); 2], "dropped: {dropped}");
    }
}

/// While a gate waits only the reminders of the teamlead's own waiting are held back: those about
/// an idle worker, free or on an open task, ask it for something it can do now. Each goes out once.
#[test]
fn what_is_said_of_an_idle_worker_goes_to_its_teamlead_while_a_gate_waits() {
    let (t, lead) = lead_up();
    let w = &t.k.w;
    let (x, y) = (t.x(), t.crew.y.id.clone());
    for a in [&x, &y] {
        t.sidecar(a, 1);
        t.run();
    }
    holds(&t, &x);
    let gate = w.task(&t.crew.team, workriver::work::Kind::Gate, None);
    t.handle(Event::Changed);
    assert_eq!(gate_state(w, &gate), workriver::work::TaskState::Waiting);
    goes_by(&t, 10 * MINUTE + PAST);
    pass_reminding(&t);
    answers(&t, &x);
    answers(&t, &lead);
    hours(&t, &lead);
    let mut all = sent(&t);
    all.sort_by_key(|(_, row)| *row);
    assert_eq!(all, vec![to_lead("free"), to(&x, "task 1"), to_lead("task 2")]);
    t.no_failures();
}

#[test]
fn a_gate_of_another_intent_holds_no_reminder() {
    let (t, lead) = lead_up();
    let w = &t.k.w;
    let gate = w.task(&w.team("another"), workriver::work::Kind::Gate, None);
    t.handle(Event::Changed);
    assert_eq!(gate_state(w, &gate), workriver::work::TaskState::Waiting);
    goes_by(&t, 10 * MINUTE + PAST);
    pass_reminding(&t);
    assert!(sent(&t).contains(&to(&lead, "lead 1")), "{:?}", sent(&t));
}

/// "Needs you" asks what the reminders ask: a teamlead whose own task stopped has its row, and none
/// while a gate of its intent waits, which is a row itself.
#[test]
fn a_teamleads_own_task_has_no_row_while_a_gate_of_its_intent_waits() {
    let (t, lead) = lead_up();
    let task = holds(&t, &lead);
    hours(&t, &lead);
    assert_eq!(sent(&t), vec![to(&lead, "task 1"), to_manager("task 2")]);
    assert_eq!(stopped_rows(&t).0, vec![(task.to_string(), false)]);
    let gate = t.k.w.task(&t.crew.team, workriver::work::Kind::Gate, None);
    t.handle(Event::Changed);
    assert_eq!(gate_state(&t.k.w, &gate), workriver::work::TaskState::Waiting);
    assert_eq!(stopped_rows(&t).0, vec![]);
    t.no_failures();
}

// ---- X10: a manager or a teamlead that ends by itself is started again (runtime.md 7) ---------

/// How `a` ends by itself: its harness exits, or its sidecar is killed.
#[derive(Clone, Copy, Debug)]
enum Ends {
    Exits,
    Killed,
}

/// [`up`], where a wait before a start is over only when the test says so ([`waited`]): each
/// end is put five minutes ahead as it is written, so that a slow machine ends none (and
/// before the first idle reminder, which the same pass answers with).
fn up_with_its_waits_held() -> T {
    let t = up();
    t.k.w.n.raw().execute_batch(
        "CREATE TRIGGER held AFTER UPDATE OF state ON agent WHEN NEW.state = 'stopped' AND OLD.state <> 'stopped' BEGIN
             UPDATE agent SET state_since = strftime('%Y-%m-%dT%H:%M:%f000Z', 'now', '+5 minutes') WHERE id = NEW.id;
         END",
    ).unwrap();
    t
}

/// `a`'s present start, not up yet, comes up.
fn comes_up(t: &T, a: &AgentId) {
    t.sidecar(a, t.agent(a).generation);
    t.run();
    assert!(t.agent(a).state.running(), "it came up");
}

/// `a` has been up for `lived` by now. A test's time may only be far below [`agents::STEADY`]
/// or at least that: what a slow machine adds changes neither.
fn up_for(t: &T, a: &AgentId, lived: Duration) {
    let up = humantime::format_rfc3339_micros(SystemTime::now() - lived).to_string();
    t.k.w.n.raw().execute("UPDATE agent SET up_since = ?1 WHERE id = ?2", [up.as_str(), a.as_str()]).unwrap();
}

/// `a`, up for `lived` by now, ends by itself.
fn ends_after(t: &T, a: &AgentId, lived: Duration, how: Ends) {
    up_for(t, a, lived);
    match how {
        Ends::Exits => exits(t, a),
        Ends::Killed => t.kill(a),
    }
}

/// `a`'s harness exits; its sidecar says so and exits, which ends its connection.
fn exits(t: &T, a: &AgentId) {
    let conn = t.consumer.borrow().bound(a).unwrap().0;
    t.harness_ends(a);
    t.tell(Event::Disconnected { conn });
    t.run();
}

/// `a`'s wait before its next start is over: a pass.
fn waited(t: &T, a: &AgentId, wait: Duration) {
    idle_for(t, a, wait);
    t.tell(Event::Changed);
    t.run();
}

/// The system's messages about an agent: to whom, and what.
fn said_of(t: &T, a: &AgentId) -> Vec<(Option<String>, String)> {
    t.k.w.n.posted("agent").into_iter().filter(|m| m.text.contains(a.as_str())).map(|m| (m.recipient, m.text)).collect()
}

/// The kinds and values beside those sentences, for the page (a reminder has none to say).
fn kinds_of(t: &T, a: &AgentId) -> Vec<serde_json::Value> {
    let c = t.k.w.n.raw();
    let mut st = c.prepare("SELECT said FROM message WHERE record_kind = 'agent' AND record_id = ?1 AND said IS NOT NULL ORDER BY created_at, pos").unwrap();
    st.query_map([a.as_str()], |r| r.get::<_, String>(0)).unwrap().map(|s| serde_json::from_str(&s.unwrap()).unwrap()).collect()
}

/// "Needs you"'s rows of the manager (true) and the teamlead that are not started again: how
/// many times each ended, and why at the last; and the project's number.
fn not_started_again(t: &T) -> (Vec<(bool, u32, Cause)>, u32) {
    use workriver::views::{intent::Shown, needs};
    let w = &t.k.w;
    w.n.b
        .read(|v| {
            let open = needs::open(w.n.b, v, &w.user)?;
            let counts = needs::counts(w.n.b, v, w.n.chat, &w.user, &open)?;
            let list = needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?;
            let leads = list.halted.leadless.iter().map(|l| match &l.shown {
                Shown::Stuck { reason: Some(why), .. } => (false, l.tries.unwrap(), why.clone()),
                other => panic!("{other:?}"),
            });
            let managers = list.halted.managers.iter().map(|m| (true, m.tries, m.reason.clone()));
            Ok::<_, workriver::access::Error>((leads.chain(managers).collect(), counts.of_project(&w.project)))
        })
        .unwrap()
}

fn lead_of(t: &T) -> AgentId {
    t.crew.team.lead.id.clone()
}

/// A lead whose program ended soon after each start was started again at once, for ever.
#[test]
fn a_role_that_keeps_ending_soon_is_started_again_after_a_growing_wait_and_not_after_the_fifth_time() {
    for (how, manager, lived) in [
        (Ends::Exits, false, Duration::ZERO),
        (Ends::Killed, false, Duration::ZERO),
        (Ends::Exits, true, Duration::ZERO),
        (Ends::Killed, true, Duration::ZERO),
        // Longer than the longest wait, and still soon.
        (Ends::Exits, false, Duration::from_secs(60)),
        (Ends::Exits, true, Duration::from_secs(60)),
    ] {
        let case = format!("{how:?}, manager: {manager}, lived {lived:?}");
        let t = up_with_its_waits_held();
        let a = if manager { t.k.w.manager.id.clone() } else { lead_of(&t) };
        comes_up(&t, &a);
        for (g, wait) in [(1, 1), (2, 2), (3, 4), (4, 8)] {
            ends_after(&t, &a, lived, how);
            let row = t.agent(&a);
            assert_eq!((row.generation, row.state), (g, AgentState::Stopped), "{case}: not started again at once");
            let wait = Duration::from_secs(wait);
            assert_eq!(pass_reminding(&t), Some(row.state_since + wait), "{case}: start {g} waits");
            assert_eq!(t.agent(&a).generation, g, "{case}: not before its wait is over");
            waited(&t, &a, wait);
            assert_eq!(t.agent(&a).generation, g + 1, "{case}");
            assert_eq!(said_of(&t, &a).split_off(g as usize - 1), [(None, format!("Agent {a} stopped and is being started again (generation {}).", g + 1))], "{case}: recorded, and nobody is told");
        }
        assert_eq!(not_started_again(&t), (vec![], 0), "{case}: nothing for the user before that");
        ends_after(&t, &a, lived, how);
        let (rows, count) = not_started_again(&t);
        assert_eq!((rows.len(), count), (1, 1), "{case}: at once in \"needs you\", and once: {rows:?}");
        waited(&t, &a, Duration::from_secs(3600));
        let row = t.agent(&a);
        assert_eq!((row.generation, row.state), (5, AgentState::Stopped), "{case}: not started again");
        let why = match how {
            Ends::Exits => Cause::Reported { text: "exited".into() },
            Ends::Killed => Cause::ProcessGone,
        };
        assert_eq!(row.start_error.as_deref().map(Cause::of).as_ref(), Some(&why), "{case}: a failed start, with the last reason");
        assert_eq!(rows, [(manager, 5, why)], "{case}");
        let to = (!manager).then(|| "manager".to_string());
        assert_eq!(said_of(&t, &a).split_off(4), [(to, format!("Agent {a} stopped soon after its start 5 times in a row and is not started again."))], "{case}: said once");
        let kinds = kinds_of(&t, &a);
        assert_eq!(kinds[0], json!({"agent": a.as_str(), "event": {"kind": "started_again", "generation": 2}}), "{case}");
        assert_eq!(kinds[4..], [json!({"agent": a.as_str(), "event": {"kind": "keeps_stopping", "times": 5}})], "{case}");
        t.no_failures();
    }
}

/// Losing the session at every recovery must not give a short-lived role
/// another five starts. The failed resume itself does not count as a run.
#[test]
fn a_missing_session_keeps_the_count_until_the_fifth_short_run() {
    for manager in [false, true] {
        let t = up_with_its_waits_held();
        let a = if manager { t.k.w.manager.id.clone() } else { lead_of(&t) };
        t.k.w.n.raw().execute("UPDATE agent SET harness='claude', launch_try=0 WHERE id=?1", [a.as_str()]).unwrap();
        // A teamlead is started again with its intent's lead: the harness it runs.
        t.k.w.n.raw().execute("UPDATE intent SET lead_harness='claude' WHERE id=(SELECT intent_id FROM agent WHERE id=?1)", [a.as_str()]).unwrap();
        comes_up(&t, &a);
        for count in 1..5 {
            ends_after(&t, &a, Duration::ZERO, Ends::Exits);
            t.k.w.n.raw().execute("UPDATE agent SET session='old' WHERE id=?1", [a.as_str()]).unwrap();
            t.defer_up.set(true);
            waited(&t, &a, Duration::from_secs(30));
            let claimed = t.agent(&a);
            assert_eq!((claimed.state, claimed.short_runs), (AgentState::Starting, count));
            assert_launch(&t, &a, claimed.generation, Some("old"));
            t.handle(missing_session(&t, &a));
            let fresh = t.agent(&a);
            assert_eq!((fresh.generation, fresh.short_runs), (claimed.generation + 1, count));
            t.defer_up.set(false);
            t.run();
            assert!(t.agent(&a).state.running());
        }
        ends_after(&t, &a, Duration::ZERO, Ends::Exits);
        waited(&t, &a, Duration::from_secs(30));
        let row = t.agent(&a);
        assert_eq!((row.generation, row.state, row.short_runs), (9, AgentState::Stopped, 5));
        assert_eq!(not_started_again(&t), (vec![(manager, 5, Cause::Reported { text: "exited".into() })], 1));
        t.no_failures();
    }
}

/// Ten minutes up end the count: the next end is the first again.
#[test]
fn a_role_that_was_up_for_ten_minutes_is_counted_from_the_first_again() {
    let t = up_with_its_waits_held();
    let a = lead_of(&t);
    comes_up(&t, &a);
    let second = Duration::from_secs(1);
    for (lived, counted, wait) in [(Duration::ZERO, 1, 1), (Duration::ZERO, 2, 2), (60 * second, 3, 4), (agents::STEADY, 0, 1), (Duration::ZERO, 1, 1)] {
        ends_after(&t, &a, lived, Ends::Exits);
        let row = t.agent(&a);
        assert_eq!((row.short_runs, pass_reminding(&t)), (counted, Some(row.state_since + wait * second)), "after {lived:?}");
        waited(&t, &a, wait * second);
    }
    t.no_failures();
}

/// The data service begins again while a role waits, and while it is up: the wait and the count
/// go on where they were.
#[test]
fn a_restart_of_the_data_service_starts_neither_the_wait_nor_the_count_over() {
    let t = up_with_its_waits_held();
    let a = lead_of(&t);
    comes_up(&t, &a);
    for g in 1..=5 {
        let up = t.agent(&a).up_since;
        t.restart();
        assert_eq!(t.agent(&a).up_since, up, "up since then");
        ends_after(&t, &a, Duration::ZERO, Ends::Exits);
        t.restart();
        let row = t.agent(&a);
        assert_eq!((row.generation, row.short_runs), (g, g), "neither started again nor counted again");
        waited(&t, &a, Duration::from_secs(30));
    }
    assert_eq!((t.agent(&a).generation, t.agent(&a).start_error.is_some()), (5, true));
    t.no_failures();
}

/// The user's close while a role waits holds from its write: it is not started again.
#[test]
fn the_user_s_close_of_a_role_that_waits_to_be_started_again_holds_at_once() {
    for manager in [false, true] {
        let t = up_with_its_waits_held();
        let a = if manager { t.k.w.manager.id.clone() } else { lead_of(&t) };
        comes_up(&t, &a);
        ends_after(&t, &a, Duration::ZERO, Ends::Exits);
        t.ag().close(&t.k.w.user, &a, 1).unwrap();
        waited(&t, &a, Duration::from_secs(3600));
        let row = t.agent(&a);
        assert_eq!((row.generation, row.state, row.accounted()), (1, AgentState::Closed, true), "manager: {manager}");
        assert_eq!(closes(&t, &a), [State::Effect]);
        t.no_failures();
    }
}

/// What is sent to a role while it waits is given to its next start.
#[test]
fn a_message_to_a_role_that_waits_to_be_started_again_is_given_to_its_next_start() {
    let t = up_with_its_waits_held();
    let a = lead_of(&t);
    comes_up(&t, &a);
    ends_after(&t, &a, Duration::ZERO, Ends::Exits);
    let m = thing(&t.send(Who::Human, Recipient::Teamlead, "go on"));
    t.run();
    assert_eq!((t.agent(&a).generation, t.state(&m).0), (1, State::Waiting), "it starts nothing");
    waited(&t, &a, PAST);
    assert_eq!((t.agent(&a).generation, t.state(&m).0), (2, State::Begun));
    t.no_failures();
}

/// The user's start again: at once while the role waits, and after the last time; the count is
/// from the first again.
#[test]
fn the_user_starts_a_role_again_at_once_and_its_ends_are_counted_from_the_first() {
    for manager in [false, true] {
        for ended in [2, agents::MOST_SHORT_RUNS] {
            let case = format!("manager: {manager}, ended {ended} times");
            let t = up_with_its_waits_held();
            let w = &t.k.w;
            let a = if manager { w.manager.id.clone() } else { lead_of(&t) };
            w.n.raw().execute("UPDATE agent SET launch_try = 0 WHERE role = 'manager'", []).unwrap();
            comes_up(&t, &a);
            for g in 1..=ended {
                ends_after(&t, &a, Duration::ZERO, Ends::Exits);
                if g < ended {
                    waited(&t, &a, Duration::from_secs(30));
                }
            }
            assert_eq!((t.agent(&a).generation, t.agent(&a).short_runs), (ended, ended), "{case}");
            start_again(&t, manager).unwrap();
            t.run();
            let row = t.agent(&a);
            assert_eq!((row.generation, row.short_runs, row.start_error), (ended + 1, 0, None), "{case}");
            assert!(row.state.running(), "{case}");
            ends_after(&t, &a, Duration::ZERO, Ends::Exits);
            assert_eq!(t.agent(&a).short_runs, 1, "{case}");
            t.no_failures();
        }
    }
}

/// `a`'s machine's service begins again, which ends it.
fn machine_begins_again(t: &T, a: &AgentId) {
    t.cut(a);
    t.ag().previous_start_dead(a, t.agent(a).generation).unwrap();
    t.run();
}

fn start_again(t: &T, manager: bool) -> Result<i64, workriver::access::Error> {
    let w = &t.k.w;
    if manager {
        workriver::projects::start_manager_again(w.n.b, &w.user, &w.project, |v| agents::manager_startable(w.n.b, v, &w.project))
    } else {
        w.work().start_team_again(&w.user, &t.crew.team.intent)
    }
}

/// What each end and each new start makes of a count that is not zero (runtime.md 7): only
/// having been up for ten minutes and the user's start again end it.
#[test]
fn each_end_and_each_start_keeps_the_count_or_ends_it() {
    const SOON: Duration = Duration::from_secs(60);
    fn while_archived(t: &T, f: impl FnOnce()) {
        let set = |state: &str| t.k.w.n.raw().execute("UPDATE project SET state = ?1", [state]).unwrap();
        set("archived");
        f();
        set("open");
    }
    type Do = fn(&T, &AgentId, bool);
    // From four, up: the count once a teamlead and a manager are started again, or none when
    // they are not. workriver closes the manager of an archived project, so its start is new.
    let cases: [(&str, Do, [Option<u32>; 2]); 12] = [
        ("it exits soon", |t, a, _| ends_after(t, a, SOON, Ends::Exits), [None; 2]),
        ("it exits after ten minutes", |t, a, _| ends_after(t, a, agents::STEADY, Ends::Exits), [Some(0); 2]),
        ("it is killed after ten minutes", |t, a, _| ends_after(t, a, agents::STEADY, Ends::Killed), [Some(0); 2]),
        ("its machine's service begins again soon", |t, a, _| {
            up_for(t, a, SOON);
            machine_begins_again(t, a);
        }, [Some(4); 2]),
        ("its machine's service begins again after ten minutes", |t, a, _| {
            up_for(t, a, agents::STEADY);
            machine_begins_again(t, a);
        }, [Some(0); 2]),
        ("its machine's service begins again while it starts", |t, a, _| {
            t.cut(a);
            t.k.w.n.raw().execute("UPDATE agent SET state = 'starting', up_since = NULL WHERE id = ?1", [a.as_str()]).unwrap();
            t.ag().previous_start_dead(a, 1).unwrap();
            t.run();
        }, [Some(4); 2]),
        ("its project is archived as it exits soon", |t, a, _| while_archived(t, || ends_after(t, a, SOON, Ends::Exits)), [Some(4), Some(0)]),
        ("its project is archived as it exits after ten minutes", |t, a, _| while_archived(t, || ends_after(t, a, agents::STEADY, Ends::Exits)), [Some(0); 2]),
        ("the user asks while it waits", |t, a, manager| {
            t.k.w.n.raw().execute("UPDATE agent SET short_runs = 3 WHERE id = ?1", [a.as_str()]).unwrap();
            ends_after(t, a, SOON, Ends::Exits);
            assert_eq!(t.agent(a).short_runs, 4);
            start_again(t, manager).unwrap();
        }, [Some(0); 2]),
        ("its wait is over before the user asks", |t, a, manager| {
            t.k.w.n.raw().execute("UPDATE agent SET short_runs = 3 WHERE id = ?1", [a.as_str()]).unwrap();
            ends_after(t, a, SOON, Ends::Exits);
            idle_for(t, a, Duration::from_secs(30));
            t.handle(Event::Changed);
            assert_eq!(t.agent(a).state, AgentState::Starting);
            assert!(start_again(t, manager).is_err(), "it starts already");
        }, [Some(4); 2]),
        ("the user asks after the fifth time", |t, a, manager| {
            ends_after(t, a, SOON, Ends::Exits);
            assert_eq!(t.agent(a).short_runs, 5);
            start_again(t, manager).unwrap();
        }, [Some(0); 2]),
        ("the user closes it and asks", |t, a, manager| {
            t.ag().close(&t.k.w.user, a, 1).unwrap();
            t.run();
            start_again(t, manager).unwrap();
        }, [Some(0); 2]),
    ];
    for manager in [false, true] {
        for (case, act, counts) in &cases {
            let count = counts[usize::from(manager)];
            let case = format!("{case}, manager: {manager}");
            let t = up_with_its_waits_held();
            let a = if manager { t.k.w.manager.id.clone() } else { lead_of(&t) };
            t.k.w.n.raw().execute("UPDATE agent SET launch_try = 0 WHERE role = 'manager'", []).unwrap();
            comes_up(&t, &a);
            t.k.w.n.raw().execute("UPDATE agent SET short_runs = 4 WHERE id = ?1", [a.as_str()]).unwrap();
            act(&t, &a, manager);
            if t.agent(&a).generation == 1 {
                waited(&t, &a, Duration::from_secs(30));
            }
            let row = t.agent(&a);
            assert_eq!((row.generation, (row.generation == 2).then_some(row.short_runs)), (1 + u32::from(count.is_some()), count), "{case}");
            t.no_failures();
        }
    }
}

/// A start by another harness than the one before opens a new session, whichever way it is
/// claimed; one that differs only in its model resumes.
#[test]
fn a_start_resumes_only_a_session_of_its_own_harness() {
    for manager in [false, true] {
        for closed in [false, true] {
            for (harness, resumes) in [("claude", false), ("codex", true)] {
                let case = format!("manager: {manager}, closed: {closed}, then {harness}");
                let t = up_with_its_waits_held();
                let w = &t.k.w;
                let a = if manager { w.manager.id.clone() } else { lead_of(&t) };
                let set = |sql: &str| w.n.raw().execute(sql, []).unwrap();
                set("UPDATE agent SET launch_try = 0, harness = 'codex' WHERE role <> 'worker'");
                comes_up(&t, &a);
                set("UPDATE agent SET session = 's1' WHERE role <> 'worker'");
                if closed {
                    t.ag().close(&w.user, &a, 1).unwrap();
                    t.run();
                } else {
                    ends_after(&t, &a, Duration::ZERO, Ends::Exits);
                }
                set(&format!("UPDATE project SET manager_harness = '{harness}', manager_model = 'another'"));
                set(&format!("UPDATE intent SET lead_harness = '{harness}', lead_model = 'another'"));
                start_again(&t, manager).unwrap();
                t.run();
                let launch = t.m.last_launch.lock().unwrap().clone().unwrap();
                assert_eq!((&launch.agent, launch.generation, launch.harness.as_str(), launch.model.as_deref()), (&a, 2, harness, Some("another")), "{case}");
                assert_eq!(launch.resume.as_deref(), resumes.then_some("s1"), "{case}");
                t.no_failures();
            }
        }
    }
}

/// What a role that ended had asked the user is nobody's to answer: gone at once, from the
/// list and the number. What was sent to it stays for its next start.
#[test]
fn a_request_of_a_role_that_ended_is_gone_and_a_message_to_it_waits() {
    use workriver::views::needs;
    for manager in [false, true] {
        for before in [0, agents::MOST_SHORT_RUNS - 1] {
            let case = format!("manager: {manager}, ended {before} times before");
            let t = up_with_its_waits_held();
            let w = &t.k.w;
            let a = if manager { w.manager.id.clone() } else { lead_of(&t) };
            w.n.raw().execute("UPDATE agent SET launch_try = 0 WHERE role = 'manager'", []).unwrap();
            comes_up(&t, &a);
            w.n.raw().execute("UPDATE agent SET short_runs = ?1 WHERE id = ?2", [&before.to_string(), a.as_str()]).unwrap();
            let asked = |t: &T| {
                w.n.b.read(|v| {
                    let open = needs::open(w.n.b, v, &w.user)?;
                    let rows = needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?.approvals.len();
                    Ok::<_, workriver::access::Error>((rows, needs::counts(w.n.b, v, w.n.chat, &w.user, &open)?.of_project(&t.k.w.project)))
                }).unwrap()
            };
            w.n.ask_at(&a, 1, 7);
            assert_eq!(asked(&t), (1, 1), "{case}");
            ends_after(&t, &a, Duration::ZERO, Ends::Killed);
            let m = thing(&t.send(Who::Human, if manager { Recipient::Manager } else { Recipient::Teamlead }, "go on"));
            t.run();
            let stopped = u32::from(before > 0);
            assert_eq!(asked(&t), (0, stopped), "{case}: only that it is not started again");
            assert_eq!((t.agent(&a).generation, t.state(&m).0), (1, State::Waiting), "{case}");
            start_again(&t, manager).unwrap();
            t.run();
            assert_eq!((t.agent(&a).generation, t.state(&m).0), (2, State::Begun), "{case}");
            t.no_failures();
        }
    }
}

/// Every way a start of a teamlead or a worker ends, and what follows: whether the end counts,
/// whether it is started again, after what wait, and who is told that it stopped.
#[test]
fn each_way_a_start_ends_and_what_follows() {
    #[derive(Debug, PartialEq)]
    enum Then {
        /// Started again after this many seconds; nobody is told.
        Waits(u64),
        /// Started again in the same pass, and told of as before.
        AtOnce,
        /// Not started again.
        Stays(AgentState),
        /// Not ended at all.
        Runs,
    }
    use Then::*;
    type Do = fn(&T, &AgentId);
    let cases: [(&str, Do, u32, Then, bool); 13] = [
        ("its harness exits", |t, a| exits(t, a), 1, Waits(1), false),
        ("its harness exits after ten minutes", |t, a| ends_after(t, a, agents::STEADY, Ends::Exits), 0, Waits(1), false),
        ("its sidecar is killed", |t, a| t.kill(a), 1, Waits(1), false),
        ("it is lost, then found dead", |t, a| {
            lose(t, a);
            t.m.dead.lock().unwrap().insert((a.clone(), 1));
            t.deadline(a);
        }, 1, Waits(1), false),
        ("it is lost, then back", |t, a| {
            t.cut(a);
            t.connect(a);
            t.run();
        }, 0, Runs, false),
        ("the data service begins again", |t, _| t.restart(), 0, Runs, false),
        ("its machine's service began again", machine_begins_again, 0, AtOnce, true),
        ("the user closes it, or ends it by force", |t, a| {
            t.ag().close(&t.k.w.user, a, 1).unwrap();
            t.run();
        }, 0, Stays(AgentState::Closed), false),
        ("workriver closes it", |t, a| {
            close_by(t, a, 1, delivery::Sender::System);
        }, 0, Stays(AgentState::Closed), false),
        ("its harness exits while its close waits", |t, a| {
            t.hold.set(true);
            t.ag().close(&t.k.w.user, a, 1).unwrap();
            exits(t, a);
        }, 0, Stays(AgentState::Closed), false),
        ("its start had an error", |t, a| {
            t.k.w.n.raw().execute("UPDATE agent SET start_error = 'update workriver' WHERE id = ?1", [a.as_str()]).unwrap();
            exits(t, a);
        }, 0, Stays(AgentState::Stopped), true),
        ("its team is finished", |t, a| {
            t.k.w.n.raw().execute("UPDATE team SET state = 'finished'", []).unwrap();
            exits(t, a);
        }, 0, Stays(AgentState::Stopped), true),
        ("its project is archived", |t, a| {
            t.k.w.n.raw().execute("UPDATE project SET state = 'archived'", []).unwrap();
            exits(t, a);
        }, 0, Stays(AgentState::Stopped), true),
    ];
    for (case, end, counted, then, told) in cases {
        let t = up_with_its_waits_held();
        let a = lead_of(&t);
        comes_up(&t, &a);
        let before = t.agent(&a);
        end(&t, &a);
        let row = t.agent(&a);
        assert_eq!(row.short_runs, counted, "{case}");
        match &then {
            Waits(s) => assert_eq!((row.generation, pass_reminding(&t)), (1, Some(row.state_since + Duration::from_secs(*s))), "{case}"),
            AtOnce => assert_eq!(row.generation, 2, "{case}"),
            Stays(_) => assert_eq!(row.generation, 1, "{case}"),
            Runs => assert!(row.generation == 1 && row.state.running() && row.up_since == before.up_since, "{case}"),
        }
        let stopped = said_of(&t, &a).into_iter().filter(|(to, text)| to.is_some() && text.contains("stopped:")).count();
        assert_eq!(stopped, usize::from(told), "{case}: {:?}", said_of(&t, &a));
        waited(&t, &a, Duration::from_secs(30));
        let row = t.agent(&a);
        assert_eq!(row.generation, if matches!(then, Stays(_) | Runs) { 1 } else { 2 }, "{case}");
        if let Stays(state) = then {
            assert_eq!(row.state, state, "{case}");
        }
        t.no_failures();
    }
    // A worker is its teamlead's to start, as before: told of, not counted.
    let t = up_with_its_waits_held();
    exits(&t, &t.x());
    waited(&t, &t.x(), Duration::from_secs(30));
    let row = t.agent(&t.x());
    assert_eq!((row.generation, row.state, row.short_runs), (1, AgentState::Stopped, 0));
    assert_eq!(said_of(&t, &t.x()), [(Some("teamlead".into()), format!("Agent {} stopped: its harness exited.", t.x()))]);
    assert_eq!(kinds_of(&t, &t.x()), [json!({"agent": t.x().as_str(), "event": {"kind": "stopped", "why": {"kind": "harness_exited"}}})]);
}

// ---- delivery.md R2, R6 and R8 through the consumer ------------------------------------------

/// The ids of the `give`s published to `a`, each as one list, from the `from`th publish on.
fn gives(t: &T, a: &AgentId, from: usize) -> Vec<Vec<String>> {
    t.published.borrow()[from..]
        .iter()
        .filter_map(|(to, f)| match f {
            p::FromDaemon::Give { deliveries } if to == a => Some(deliveries.iter().map(|g| g.id.clone()).collect()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_delivery_written_is_given_to_the_bound_sidecar() {
    let t = up();
    let x = t.x();
    t.hold.set(true);
    let from = t.published.borrow().len();
    let m = t.post(t.lead(), &x, "one");
    let stop = t.order(&x, 1, Order::Stop { turn: 3 });
    let answer = t.order(&x, 1, Order::Answer { request: 4 });
    let close = t.order(&x, 1, Order::Close);
    let ids: Vec<String> = [&m, &stop, &answer, &close].iter().map(|th| t.row(th).action()).collect();
    assert_eq!(gives(&t, &x, from), ids.iter().map(|id| vec![id.clone()]).collect::<Vec<_>>(), "each after its commit, alone");
    for th in [&m, &stop, &answer, &close] {
        assert_eq!(t.state(th).0, State::Waiting, "a give records nothing");
    }
    t.no_failures();
}

#[test]
fn a_unit_that_fails_gives_nothing() {
    let t = up();
    let x = t.x();
    let from = t.published.borrow().len();
    let new = delivery::New { order: Order::Close, thing: ThingId::new(), origin: delivery::Origin::Local, by: delivery::Sender::User, agent: x.clone(), generation: 1 };
    let r = t.k.w.n.b.write(|u| {
        t.d.write(u, &new).map_err(|e| workriver_unit::Fault::new(workriver_unit::FaultKind::Refused, e.to_string()))?;
        Err::<(), _>(workriver_unit::Fault::new(workriver_unit::FaultKind::Refused, "rolled back by this test"))
    });
    assert!(r.is_err());
    t.run();
    assert!(gives(&t, &x, from).is_empty(), "the raise went with its unit");
    assert!(t.k.w.n.b.read(|v| t.d.delivery(v, &new.thing)).unwrap().is_none());
}

#[test]
fn a_hello_is_answered_by_every_delivery_not_ended_and_by_an_empty_give_when_none() {
    let t = up();
    let x = t.x();
    // What the runtime was asked to publish on `conn`: the gives' ids, whether the cursor came
    // after them, and whether, last, that the start is recorded.
    let on = |conn: agents::Conn| -> (Vec<Vec<String>>, bool, bool) {
        let out = t.m.out.lock().unwrap();
        let mine: Vec<&p::FromDaemon> = out.iter().filter_map(|o| match o {
            Out::Publish(c, f) if *c == conn => Some(f),
            _ => None,
        }).collect();
        let gives = mine.iter().filter_map(|f| match f {
            p::FromDaemon::Give { deliveries } => Some(deliveries.iter().map(|g| g.id.clone()).collect()),
            _ => None,
        }).collect();
        match mine[..] {
            [.., p::FromDaemon::Events { after }, p::FromDaemon::Recorded { seq }] => (gives, after == seq, true),
            [.., p::FromDaemon::Events { .. }] => (gives, true, false),
            _ => (gives, false, false),
        }
    };
    hello_again(&t, &x, agents::Conn(8700), 100, None);
    assert_eq!(on(agents::Conn(8700)), (vec![Vec::<String>::new()], true, true), "an empty give, then the cursor");
    t.hold.set(true);
    let first = t.post(t.lead(), &x, "one");
    let second = t.post(Who::Human, &x, "two");
    let close = t.order(&x, 1, Order::Close);
    hello_again(&t, &x, agents::Conn(8701), 100, None);
    // The close first, then the user's message, then the teamlead's (the two numbers).
    assert_eq!(on(agents::Conn(8701)), (vec![vec![t.row(&close).action(), t.row(&second).action(), t.row(&first).action()]], true, false), "a close is owed");
}

#[test]
fn a_give_to_no_bound_sidecar_changes_nothing() {
    let t = up();
    let x = t.x();
    lose(&t, &x);
    let from = t.published.borrow().len();
    let m = t.post(t.lead(), &x, "while it is not bound");
    assert!(gives(&t, &x, from).is_empty());
    assert_eq!(t.state(&m).0, State::Waiting);
    t.no_failures();
}

#[test]
fn a_close_waits_while_the_sidecar_is_neither_bound_nor_known_dead() {
    let t = up();
    let x = t.x();
    lose(&t, &x);
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.tell(Event::Changed);
    t.run();
    let c = close_of(&t, &x);
    assert!(t.sweeps.borrow().is_empty(), "no sweep of a start not known dead");
    assert_eq!(t.state(&c).0, State::Waiting);
    // It connects again: the close is given at its hello and carried out.
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = true;
    t.connect(&x);
    t.run();
    assert_eq!(t.state(&c).0, State::Effect);
    assert!(t.agent(&x).accounted());
}

#[test]
fn an_entry_is_taken_from_the_bound_connection_whatever_start_made_it() {
    let t = up();
    let x = t.x();
    t.hold.set(true);
    let m = t.post(t.lead(), &x, "one");
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    // The statement names another start (the file's earlier one, R7): the row takes it.
    let e = ToDaemon::Entry(p::Entry { id: t.row(&m).action(), state: p::EntryState::Ended { result: p::EntryResult::Effect, reason: None }, generation: Some(7), turn: Some(2) });
    t.handle(Event::Frame { conn, frame: e.clone() });
    let row = t.row(&m);
    assert_eq!((row.state, row.generation, row.turn), (State::Effect, Some(7), Some(2)));
    // Of another connection, not bound: nothing.
    let n = t.post(t.lead(), &x, "two");
    let other = ToDaemon::Entry(p::Entry { id: t.row(&n).action(), ..match e { ToDaemon::Entry(e) => e, _ => unreachable!() } });
    t.handle(Event::Frame { conn: agents::Conn(9999), frame: other });
    assert_eq!(t.state(&n).0, State::Waiting);
}

// ---- every report a sidecar states, applied against the store ----------------------------------

#[test]
fn a_model_first_reported_during_a_turn_changes_only_the_model() {
    let t = T::new();
    let x = t.x();
    t.defer_up.set(true);
    t.sidecar(&x, 1);
    t.run();
    t.line(&x, json!({"t": "up", "session": "s1"}));
    message(&t, "one");
    started(&t, "h1");
    idle_for(&t, &x, std::time::Duration::from_secs(10));
    let before = t.agent(&x);
    assert_eq!((before.state, before.turn, before.runs_model.as_ref()), (AgentState::Working, 1, None));

    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let (_, at) = t.position(&x).unwrap();
    let report = |seq, turn, runs_model| t.handle(Event::Frame {
        conn, frame: ToDaemon::State { seq, state: p::Live::Working, turn, session: None, runs_model, runs_version: None },
    });
    fault_on(&t, "agent", "no_rewrite", Some("OLD.runs_model IS NEW.runs_model"));
    report(at + 1, 1, Some("actual".into()));
    let after = t.agent(&x);
    assert_eq!(after.runs_model.as_deref(), Some("actual"));
    assert_eq!(after, agents::Agent { runs_model: Some("actual".into()), ..before });

    report(at + 2, 1, Some("actual".into()));
    assert_eq!(t.agent(&x), after);
    report(at + 3, 1, Some("another".into()));
    assert_eq!(t.agent(&x), agents::Agent { runs_model: Some("another".into()), ..after });
    report(at + 4, 1, None);
    report(at + 5, 0, Some("old".into()));
    t.no_failures();
    assert_eq!(t.agent(&x).runs_model.as_deref(), Some("another"));
    assert_eq!(t.position(&x), Some((1, at + 5)));
}

/// Every frame a sidecar can send (`testing::every_report`: one of each method and of each
/// value of each enumeration it carries, walked by matches with no wildcard), applied by the
/// consumer to the store of a world whose worker `x` is bound, idle: each in a world of its
/// own, its `seq` above the position, and what the store holds after it asserted by a match
/// with no wildcard, so a report kind added does not compile until it is asserted here.
/// The state of `x`'s request `request` as `approval` holds it, and how it settled.
fn approval(t: &T, request: u64) -> Option<(String, Option<String>)> {
    use workriver::store::rusqlite::OptionalExtension;
    t.k.w.n.raw().query_row("SELECT state, settled_how FROM approval WHERE agent_id = ?1 AND request = ?2", workriver::store::rusqlite::params![t.x().as_str(), request as i64], |r| Ok((r.get(0)?, r.get(1)?))).optional().unwrap()
}

#[test]
fn every_report_a_sidecar_states_is_applied_to_the_store() {
    use workriver_sidecar::protocol::{Entry, EntryResult, EntryState, Live};
    let live = |l: Live| match l {
        Live::Idle => AgentState::Idle,
        Live::Working => AgentState::Working,
        Live::Blocked => AgentState::Blocked,
    };
    for sample in workriver_sidecar::testing::every_report() {
        let t = up();
        let x = t.x();
        let conn = t.consumer.borrow().bound(&x).unwrap().0;
        let at = t.position(&x).map_or(0, |p| p.1);
        let before = t.agent(&x);
        let turn = before.turn + 1;
        let frame = |f: ToDaemon| t.handle(Event::Frame { conn, frame: f });
        let what = format!("{sample:?}");
        match sample {
            ToDaemon::Hello(h) => {
                let mut hello = t.rig(&x, |r| r.sent.iter().find_map(|f| match f {
                    ToDaemon::Hello(h) => Some(h.clone()),
                    _ => None,
                }))
                .unwrap();
                hello.head = at;
                hello.state = h.state;
                hello.turn = turn;
                hello.unusable = h.unusable.clone();
                t.handle(Event::Connected { conn: agents::Conn(9300), agent: x.clone(), generation: before.generation, hello: Box::new(hello) });
                let a = t.agent(&x);
                assert_eq!(t.consumer.borrow().bound(&x).map(|b| b.0), Some(agents::Conn(9300)), "{what}: bound");
                assert_eq!(a.state, h.state.map_or(before.state, live), "{what}: the state a hello states holds");
                assert_eq!(a.unusable_reason, h.unusable, "{what}: what a hello states of the harness holds");
            }
            ToDaemon::State { state, session, runs_model, runs_version, .. } => {
                frame(ToDaemon::State { seq: at + 1, state, turn, session, runs_model, runs_version });
                let a = t.agent(&x);
                assert_eq!((a.state, a.turn), (live(state), turn), "{what}");
            }
            ToDaemon::Stopped { reason, .. } => {
                frame(ToDaemon::Stopped { seq: at + 1, reason, no_session: false });
                assert_eq!(t.agent(&x).state, AgentState::Stopped, "{what}");
            }
            ToDaemon::Unusable { reason, text, .. } => {
                frame(ToDaemon::Unusable { seq: at + 1, reason: reason.clone(), text });
                assert_eq!(t.agent(&x).unusable_reason, Some(reason), "{what}");
            }
            ToDaemon::Usable { .. } => {
                frame(ToDaemon::Unusable { seq: at + 1, reason: "sign_in".into(), text: None });
                frame(ToDaemon::Usable { seq: at + 2 });
                assert_eq!(t.agent(&x).unusable_reason, None, "{what}");
            }
            ToDaemon::TurnEnded { how, why, .. } => {
                frame(ToDaemon::State { seq: at + 1, state: Live::Working, turn, session: None, runs_model: None, runs_version: None });
                frame(ToDaemon::TurnEnded { seq: at + 2, turn, how, why });
                let a = t.agent(&x);
                assert_eq!((a.state, a.turn, a.ended_turn), (AgentState::Idle, turn, Some(turn)), "{what}");
            }
            // X19: a request stated opens its row; settled, it takes how it ended. A request is
            // stated before it is settled: the settling of one never stated is a fault.
            ToDaemon::PendingAdded(mut added) => {
                added.seq = at + 1;
                let request = added.pending.request;
                frame(ToDaemon::PendingAdded(added));
                assert_eq!(t.position(&x).map(|p| p.1), Some(at + 1), "{what}");
                assert_eq!(approval(&t, request), Some(("pending".into(), None)), "{what}");
            }
            ToDaemon::PendingSettled { request, how, .. } => {
                let pending = p::Pending { request, turn, kind: "command".into(), summary: "s".into(), cwd: None, why: None, why_kind: None, source: None, offer: p::Offer::Options(vec![p::Choice { id: "accept".into(), label: None }]) };
                frame(ToDaemon::PendingAdded(p::Added { seq: at + 1, pending }));
                frame(ToDaemon::PendingSettled { seq: at + 2, request, how });
                assert_eq!(t.position(&x).map(|p| p.1), Some(at + 2), "{what}");
                let how = serde_json::to_value(how).unwrap().as_str().unwrap().to_string();
                assert_eq!(approval(&t, request), Some(("settled".into(), Some(how))), "{what}");
            }
            // What the data service takes of these is their position: their content is the
            // output file's rows, read from it (sidecar.md section 7).
            ToDaemon::Notice { text, level, .. } => {
                frame(ToDaemon::Notice { seq: at + 1, text, level });
                assert_eq!(t.position(&x).map(|p| p.1), Some(at + 1), "{what}");
            }
            ToDaemon::Compacted { .. } => {
                frame(ToDaemon::Compacted { seq: at + 1 });
                assert_eq!(t.position(&x).map(|p| p.1), Some(at + 1), "{what}");
            }
            // "The output grew": no event row, nothing recorded.
            ToDaemon::Head { .. } => {
                frame(ToDaemon::Head { head: at + 1, background: None });
                assert_eq!((t.position(&x).map(|p| p.1).unwrap_or(0), t.agent(&x)), (at, before.clone()), "{what}");
            }
            ToDaemon::Closed { outcome, .. } => {
                frame(ToDaemon::Closed { seq: at + 1, outcome });
                let a = t.agent(&x);
                assert!(a.accounted() && a.state == AgentState::Closed, "{what}: {a:?}");
            }
            ToDaemon::Entry(e) => {
                let m = message(&t, "one");
                frame(ToDaemon::Entry(Entry { id: t.row(&m).action(), ..e.clone() }));
                let state = match e.state {
                    EntryState::Todo => (State::Waiting, None),
                    EntryState::Begun => (State::Begun, None),
                    EntryState::Ended { result: EntryResult::Effect, reason } => (State::Effect, reason),
                    EntryState::Ended { result: EntryResult::NotDone, reason } => (State::NotDone, reason),
                    EntryState::Ended { result: EntryResult::Unknown, reason } => (State::Unknown, reason),
                    EntryState::Ended { result: EntryResult::TakenBack, reason } => (State::TakenBack, reason),
                };
                assert_eq!(t.state(&m), state, "{what}");
            }
        }
        t.no_failures();
        if before.state != AgentState::Closed && t.agent(&x).state != AgentState::Closed {
            assert!(t.consumer.borrow().bound(&x).is_some(), "{what}: the binding stands");
        }
    }
}

// ---- W30: the user's sweep, asked by the pass while owed, confirmed by its report ----------

fn listed(t: &T, pid: u32) -> agents::Listed {
    let entry = agents::Entry { pid, start: 1_700_000_000, boot: "boot-1".into(), found: agents::Found::Marker(format!("WORKRIVER_AGENT=x-{pid}")), agent: t.x(), sidecar: false, fence: Some(1), command: "codex".into() };
    agents::Listed { machine: t.k.w.n.me.clone(), entry, listed: agents::ListedAs::Leftover }
}

fn the_sweep(t: &T, id: &workriver::ids::InputId) -> workriver::inputs::Sweep {
    let b = t.k.w.n.b;
    match b.read(|v| workriver::inputs::show_input(b, v, &t.k.w.user, id)).unwrap() {
        workriver::inputs::InputView::Sweep(s, _) => s,
        other => panic!("not a sweep: {other:?}"),
    }
}

fn swept(action: &agents::ActionId, outcome: Vec<(agents::Process, agents::ProcessOutcome)>, failed: Option<&str>) -> Event {
    Event::Swept(agents::Swept { of: None, action: action.clone(), outcome, incomplete: Vec::new(), superseded: false, failed: failed.map(str::to_string) })
}

#[test]
fn process_target_reconnect_drops_old_waits_even_if_the_first_read_fails() {
    let t = up();
    let machine = t.k.w.here.me.clone();
    let s = workriver::inputs::sweep(t.k.w.n.b, &t.k.w.user, &machine, vec![listed(&t, 4242)]).unwrap();
    let order = workriver::inputs::order(&s.id);
    t.sweeps.borrow_mut().clear();
    t.tell(Event::Changed);
    let _ = t.run_to(|e| matches!(e, Event::Swept(x) if x.action == order));
    assert_eq!(t.sweeps.borrow().len(), 1);
    let raw = t.k.w.n.raw();
    raw.execute_batch("ALTER TABLE agent RENAME TO agent_away").unwrap();
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::LinkOpened { machine }, t.clock.get());
    raw.execute_batch("ALTER TABLE agent_away RENAME TO agent").unwrap();
    assert!(!h.failures.is_empty() && h.pass_again);
    t.tell(Event::Changed);
    let _ = t.run_to(|e| matches!(e, Event::Swept(x) if x.action == order));
    assert_eq!(t.sweeps.borrow().len(), 2);
}

/// P1-1: a sweep is `accepted` when written and asked by the machine's pass under its order,
/// with the entries whole; a `Swept` that failed keeps it `accepted` and it is asked again
/// after the pause, never before; the successful one confirms it with each process's outcome;
/// once confirmed it is owed no more, and the same order's end again changes nothing.
#[test]
fn w30_a_sweep_is_asked_while_owed_a_failed_end_asks_again_after_the_pause_and_its_report_confirms_it() {
    let t = up();
    let b = t.k.w.n.b;
    let processes = vec![listed(&t, 4242), listed(&t, 4243)];
    let s = workriver::inputs::sweep(b, &t.k.w.user, &t.k.w.here.me, processes.clone()).unwrap();
    assert_eq!((the_sweep(&t, &s.id).report, &s.processes), (None, &processes), "accepted, the entries whole");
    let order = workriver::inputs::order(&s.id);
    let entries: Vec<agents::Entry> = processes.iter().map(|l| l.entry.clone()).collect();
    t.sweeps.borrow_mut().clear();
    t.tell(Event::Changed);
    let _ = t.run_to(|e| matches!(e, Event::Swept(x) if x.action == order));
    assert_eq!(*t.sweeps.borrow(), vec![(order.clone(), agents::SweepTarget::Processes(entries.clone()))], "asked once, under its order");
    // The failed end, handled at the loop's time `failed`: held back, a pass asked again.
    let failed = t.clock.get();
    let h = t.consumer.borrow_mut().handle(&t.ag(), swept(&order, Vec::new(), Some("the process table could not be read")), failed);
    assert!(h.pass_again, "a pass again for it");
    assert_eq!(the_sweep(&t, &s.id).report, None, "a failed end keeps it accepted");
    // Every pass up to just before the pause has passed holds it back; each asks for another
    // (the daemon's loop pauses between them; this stops).
    for (at, why) in [(failed, "at its failure"), (failed + agents::PASS_AGAIN - std::time::Duration::from_nanos(1), "just before the pause has passed")] {
        t.clock.set(at);
        t.tell(Event::Changed);
        t.run_for(20);
        assert_eq!(t.sweeps.borrow().len(), 1, "not asked again {why}");
    }
    t.clock.set(failed + agents::PASS_AGAIN);
    t.tell(Event::Changed);
    let _ = t.run_to(|e| matches!(e, Event::Swept(x) if x.action == order));
    assert_eq!(t.sweeps.borrow().len(), 2, "asked again once the pause has passed");
    let p = |pid: u32, why: Option<&str>| agents::Process { pid, start: "1700000000".into(), marker: format!("WORKRIVER_AGENT=x-{pid}"), why: why.map(str::to_string) };
    t.tell(swept(&order, vec![(p(4242, None), agents::ProcessOutcome::Ended), (p(4243, Some("its start time differs")), agents::ProcessOutcome::Unverifiable)], None));
    t.run();
    let report = the_sweep(&t, &s.id).report.expect("confirmed");
    assert_eq!((report.ended, report.unverifiable, report.alive), (vec![p(4242, None)], vec![p(4243, Some("its start time differs"))], vec![]));
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.sweeps.borrow().len(), 2, "owed no more");
    t.tell(swept(&order, Vec::new(), None));
    t.run();
    assert_eq!(the_sweep(&t, &s.id).report.unwrap().ended, vec![p(4242, None)], "the same order's end again changes nothing");
    t.no_failures();
}

/// P1-2 and W30's row: a sweep that names no process, a caller who is not the user, and a
/// machine that is not there are refused before anything is written; nothing is asked.
#[test]
fn w30_an_empty_sweep_another_caller_and_no_machine_are_refused_and_nothing_is_written() {
    let t = up();
    let b = t.k.w.n.b;
    let me = &t.k.w.here.me;
    assert!(matches!(workriver::inputs::sweep(b, &t.k.w.user, me, Vec::new()), Err(workriver::access::Error::Invalid(_))));
    assert!(matches!(workriver::inputs::sweep(b, &t.crew.team.tl, me, vec![listed(&t, 1)]), Err(workriver::access::Error::NotAllowed(_))));
    let elsewhere = workriver::ids::MachineId::parse("0193a000-0000-7000-8000-0000000000ff").unwrap();
    assert!(matches!(workriver::inputs::sweep(b, &t.k.w.user, &elsewhere, vec![listed(&t, 1)]), Err(workriver::access::Error::Missing(_))));
    let rows: i64 = t.k.w.n.raw().query_row("SELECT count(*) FROM sweep", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 0, "no row");
    t.sweeps.borrow_mut().clear();
    t.tell(Event::Changed);
    t.run();
    assert!(t.sweeps.borrow().is_empty(), "no sweep asked");
    t.no_failures();
}

// ---- what the machine shows of a start with no binding, for the page (page.md 5.3) ----------

/// The consumer notes each look's answer at the loop's time: `lost` and its lock held for 45 s
/// is row 8, a process of the start running row 9, a close owed over either row 1 or 2; a
/// binding again, or the start known dead, forgets it.
#[test]
fn the_looks_at_a_start_with_no_binding_give_rows_8_9_1_and_2() {
    use workriver::agents::Unknown;
    use workriver::agents::looks::SILENCE;
    use workriver::views::agent::{Situation as S, situation};
    let t = up();
    let x = t.x();
    let line = |now: std::time::Instant| {
        let b = t.k.w.n.b;
        let a = t.agent(&x);
        let closes = b.read(|v| agents::closes(b, v, &a)).unwrap();
        situation(&a, &closes, None, &t.looks.of(&x, a.generation), now)
    };
    t.m.shows.lock().unwrap().insert((x.clone(), 1), Unknown::Held);
    let cut_at = t.clock.get();
    t.cut(&x);
    assert_eq!(t.agent(&x).state, AgentState::Lost);
    assert_eq!(line(cut_at + SILENCE - std::time::Duration::from_millis(1)), S::Lost, "not yet for the bound");
    // Looked at again later: the stretch is counted from its first look.
    t.clock.set(cut_at + std::time::Duration::from_secs(30));
    t.deadline(&x);
    assert_eq!(line(cut_at + SILENCE), S::Unanswered);
    t.order(&x, 1, delivery::Order::Close);
    assert_eq!(line(cut_at + SILENCE), S::CloseUnanswered);
    // Its sidecar gone and its harness running.
    t.m.shows.lock().unwrap().insert((x.clone(), 1), Unknown::Runs);
    t.deadline(&x);
    assert_eq!(line(t.clock.get()), S::CloseHarnessRuns);
    // Known dead: what was seen goes; the close is carried out.
    t.m.dead.lock().unwrap().insert((x.clone(), 1));
    t.deadline(&x);
    assert_eq!(t.looks.of(&x, 1), agents::looks::Look::default());
    assert!(matches!(line(t.clock.get()), S::Closed { .. } | S::ClosedRunning { .. }), "{:?}", line(t.clock.get()));
    t.no_failures();
}

/// A look that moves an agent's line is told (the kind `agents`, no record changing), a look
/// that does not is not; while the lock is held the look at the silence bound is asked of the
/// queue, and at it the line moves to row 8 (P2-1).
#[test]
fn a_look_that_moves_an_agents_line_is_told_and_the_bounds_look_is_asked() {
    use std::time::Duration;
    use workriver::agents::Unknown;
    use workriver::agents::looks::SILENCE;
    use workriver::views::agent::{Situation as S, situation};
    let t = up();
    let x = t.x();
    let line = || {
        let b = t.k.w.n.b;
        let a = t.agent(&x);
        let closes = b.read(|v| agents::closes(b, v, &a)).unwrap();
        situation(&a, &closes, None, &t.looks.of(&x, a.generation), t.clock.get())
    };
    t.m.shows.lock().unwrap().insert((x.clone(), 1), Unknown::Held);
    let cut_at = t.clock.get();
    t.cut(&x);
    assert_eq!((line(), t.agents_told.get()), (S::Lost, 0), "lost is a record of its own; the held lock not yet a move");
    assert_eq!(t.looks_asked.borrow().last(), Some(&(x.clone(), SILENCE)), "the look at the bound");
    t.clock.set(cut_at + Duration::from_secs(30));
    t.deadline(&x);
    assert_eq!((line(), t.agents_told.get()), (S::Lost, 0), "still within the bound");
    assert_eq!(t.looks_asked.borrow().last(), Some(&(x.clone(), SILENCE - Duration::from_secs(30))));
    // The look asked, at the bound: the line moves, and is told.
    t.clock.set(cut_at + SILENCE);
    t.deadline(&x);
    assert_eq!((line(), t.agents_told.get()), (S::Unanswered, 1));
    t.deadline(&x);
    assert_eq!(t.agents_told.get(), 1, "a look that moves nothing is not told");
    t.m.shows.lock().unwrap().insert((x.clone(), 1), Unknown::Runs);
    t.deadline(&x);
    assert_eq!((line(), t.agents_told.get()), (S::HarnessRuns, 2));
    t.no_failures();
}

// ---- what runs in the background while an agent is idle (runtime.md 6) ----------------------

/// What the user reads of `a`'s background commands: the first one's text and how many.
fn shown(t: &T, a: &AgentId) -> Option<(String, u32)> {
    let b = t.k.w.n.b;
    let parts = b.read(|v| workriver::views::agent(b, v, &t.k.w.user, t.looks, t.clock.get(), a)).unwrap();
    parts.background.map(|b| (b.text().to_owned(), b.count()))
}

/// What is held of them for `a`'s start 1, whatever its state.
fn kept(t: &T, a: &AgentId) -> Option<(String, u32)> {
    t.looks.of(a, 1).background.map(|b| (b.text().to_owned(), b.count()))
}

/// `a`'s harness runs `count` commands in the background now, the first being `text`; its
/// sidecar has said it with the output's next `head`.
fn runs_behind(t: &T, a: &AgentId, text: &str, count: u32) {
    {
        let mut cars = t.cars.borrow_mut();
        let r = &mut cars.get_mut(a).unwrap().r;
        r.harness(json!({"t": "background", "text": text, "count": count}));
        r.in_background();
    }
    t.run();
}

fn commands(text: &str, count: u32) -> Option<(String, u32)> {
    Some((text.to_owned(), count))
}

#[test]
fn what_an_idle_agents_harness_runs_in_the_background_is_shown_and_each_change_told_once() {
    let t = up();
    let x = t.x();
    let told = || t.agents_told.get();
    assert_eq!((shown(&t, &x), told()), (None, 0));
    runs_behind(&t, &x, "sleep 5", 1);
    assert_eq!((shown(&t, &x), told()), (commands("sleep 5", 1), 1));
    runs_behind(&t, &x, "sleep 5", 1);
    assert_eq!((shown(&t, &x), told()), (commands("sleep 5", 1), 1), "the same pair is not told again");
    runs_behind(&t, &x, "sleep 5", 2);
    runs_behind(&t, &x, "sleep 9", 2);
    assert_eq!((shown(&t, &x), told()), (commands("sleep 9", 2), 3));
    runs_behind(&t, &x, "", 0);
    assert_eq!((shown(&t, &x), told()), (None, 4));
    t.no_failures();
}

/// It is shown of an idle agent whose harness can be used, and of no other.
#[test]
fn background_commands_are_not_shown_while_the_agent_works_or_is_out_of_quota() {
    let t = up();
    let x = t.x();
    runs_behind(&t, &x, "sleep 5", 1);
    t.line(&x, json!({"t": "unusable", "reason": "quota", "turn": "h0"}));
    assert_eq!((t.agent(&x).state, shown(&t, &x), kept(&t, &x)), (AgentState::Idle, None, commands("sleep 5", 1)));
    t.line(&x, json!({"t": "usable"}));
    assert_eq!(shown(&t, &x), commands("sleep 5", 1));
    message(&t, "work");
    begins(&t, &x);
    assert_eq!((t.agent(&x).state, shown(&t, &x)), (AgentState::Working, None));
    t.no_failures();
}

/// They are display alone: the agent's row, its idle time and its reminders stay as they are.
#[test]
fn background_commands_move_nothing_of_the_agents_row_and_no_reminder() {
    let t = up();
    let x = t.x();
    idle_for(&t, &x, Duration::from_secs(60));
    let before = (t.agent(&x), pass_reminding(&t));
    assert!(before.1.is_some(), "a reminder is to come");
    runs_behind(&t, &x, "sleep 5", 1);
    assert_eq!(shown(&t, &x), commands("sleep 5", 1));
    assert_eq!((t.agent(&x), pass_reminding(&t)), before);
}

/// Every way a binding ends empties it, and the page is told.
#[test]
fn background_commands_end_with_the_binding() {
    type End = fn(&T, &AgentId, agents::Conn);
    let ends: [(&str, End); 4] = [
        ("the connection ends", |t, x, _| lose(t, x)),
        ("the link is lost", |t, x, conn| {
            t.cars.borrow_mut().get_mut(x).unwrap().conn = None;
            t.handle(Event::LinkLost { conn });
        }),
        ("the unit of a frame fails", |t, _, conn| {
            fault_on(t, "agent", "fail_quota", Some("NEW.unusable_reason='quota'"));
            t.handle(Event::Frame { conn, frame: ToDaemon::Unusable { seq: 100, reason: "quota".into(), text: None } });
        }),
        ("a newer hello says none", |t, x, _| hello_again(t, x, agents::Conn(9140), 100, None)),
    ];
    for (how, end) in ends {
        let t = up();
        let x = t.x();
        runs_behind(&t, &x, "sleep 5", 1);
        let (conn, _) = t.consumer.borrow().bound(&x).unwrap();
        let told = t.agents_told.get();
        end(&t, &x, conn);
        assert_eq!((kept(&t, &x), t.agents_told.get()), (None, told + 1), "{how}");
    }
}

#[test]
fn a_hello_says_what_runs_in_the_background_and_the_same_again_is_not_told() {
    let t = up();
    let x = t.x();
    runs_behind(&t, &x, "sleep 5", 1);
    lose(&t, &x);
    let told = t.agents_told.get();
    t.connect(&x);
    t.run();
    assert_eq!((shown(&t, &x), t.agents_told.get()), (commands("sleep 5", 1), told + 1));
    // A newer connection takes over and says the same.
    t.cars.borrow_mut().get_mut(&x).unwrap().r.step(Input::Disconnected);
    t.connect(&x);
    t.run();
    assert_eq!((shown(&t, &x), t.agents_told.get()), (commands("sleep 5", 1), told + 1));
    t.no_failures();
}

#[test]
fn a_late_frame_of_a_displaced_connection_and_a_refused_hello_say_nothing_of_the_background() {
    let t = up();
    let x = t.x();
    runs_behind(&t, &x, "sleep 5", 1);
    let old = t.consumer.borrow().bound(&x).unwrap().0;
    t.cars.borrow_mut().get_mut(&x).unwrap().r.step(Input::Disconnected);
    t.connect(&x);
    t.run();
    let bound = t.consumer.borrow().bound(&x).unwrap();
    assert_ne!(old, bound.0);
    let told = t.agents_told.get();
    let other = p::Background::new("another command", 3);
    t.handle(Event::Frame { conn: old, frame: ToDaemon::Head { head: 100, background: other.clone() } });
    let said = t.rig(&x, |r| r.sent.iter().find_map(|f| match f {
        ToDaemon::Hello(h) => Some(h.clone()),
        _ => None,
    }))
    .unwrap();
    for (generation, head, why) in [(7, 100, "a start that is not its present one"), (1, 0, "a file older than what was taken from it")] {
        let hello = Box::new(p::Hello { head, background: other.clone(), ..said.clone() });
        t.handle(Event::Connected { conn: agents::Conn(9150 + head), agent: x.clone(), generation, hello });
        assert_eq!((kept(&t, &x), t.consumer.borrow().bound(&x).unwrap()), (commands("sleep 5", 1), bound), "{why}");
    }
    assert_eq!(t.agents_told.get(), told + 1, "the older file alone");
    t.no_failures();
}

/// A binding again forgets what the looks saw.
#[test]
fn a_binding_again_forgets_what_the_looks_saw() {
    let t = up();
    let x = t.x();
    t.m.shows.lock().unwrap().insert((x.clone(), 1), workriver::agents::Unknown::Runs);
    t.cut(&x);
    assert!(t.looks.of(&x, 1).harness_runs());
    t.connect(&x);
    t.run();
    assert!(t.consumer.borrow().bound(&x).is_some());
    assert_eq!(t.looks.of(&x, 1), agents::looks::Look::default());
    t.no_failures();
}

// ---- the consumer's restart on the real thread and queue (runtime.md 12.7) -----------------
//
// Each pause is the one the daemon chose at the panic ([`agents::Daemon::pauses`]), checked
// exactly; real time is held only to no sooner than the pause, and a deadline is loose.

/// A connection whose frame's unit panics, every time (the test's machine panics as it is hung
/// up: a frame of a connection not bound).
const POISON: agents::Conn = agents::Conn(u64::MAX);

/// The daemon's real thread and queue over `t`'s world, its consumer's pause `first` doubling
/// to `most`; the frame of [`POISON`] panics.
fn real_daemon(t: &T, first: std::time::Duration, most: std::time::Duration) -> agents::Daemon {
    *t.m.poison.lock().unwrap() = Some(POISON);
    agents::Daemon::start_with(t.ag(), agents::Timings { begin_again: first, begin_most: most, ..agents::Timings::default() })
}

/// The other sidecars' events after a hang-up (their `hello`s; here ends of connections the
/// consumer does not know), each handled.
fn others(d: &agents::Daemon) {
    (0..19).for_each(|n| d.put(Event::Disconnected { conn: agents::Conn(1000 + n) }));
}

fn poisoned(d: &agents::Daemon) {
    d.put(Event::Frame { conn: POISON, frame: ToDaemon::Head { head: 0, background: None } });
}

fn hung(t: &T) -> Vec<std::time::Instant> {
    t.m.all_hung_up.lock().unwrap().clone()
}

/// Until `n` restarts: `late` after each hang-up (the sidecars' own wait), the others'
/// events and the poisoned frame. The hang-ups' times.
fn restarts(t: &T, d: &agents::Daemon, n: usize, late: std::time::Duration) -> Vec<std::time::Instant> {
    use std::time::{Duration, Instant};
    let until = Instant::now() + Duration::from_secs(60);
    let mut seen = 0;
    let mut due = Some(Instant::now());
    while hung(t).len() < n {
        assert!(Instant::now() < until, "{n} restarts within 60 s: {:?}", hung(t));
        let at = hung(t);
        if at.len() > seen {
            seen = at.len();
            due = Some(at[seen - 1] + late);
        }
        if due.is_some_and(|d| d <= Instant::now()) {
            due = None;
            others(d);
            poisoned(d);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    hung(t)
}

/// Each restart came no sooner than its pause: `first` doubling to `most`.
fn no_sooner(at: &[std::time::Instant], first: std::time::Duration, most: std::time::Duration) {
    for (k, w) in at.windows(2).enumerate() {
        let want = (first * 2u32.pow(k as u32)).min(most);
        assert!(w[1] - w[0] >= want, "restart {} came {:?} after the one before, within its pause {want:?}: {at:?}", k + 1, w[1] - w[0]);
    }
}

/// The first `n` pauses the daemon chose, once it has chosen them.
fn chosen(d: &agents::Daemon, n: usize) -> Vec<std::time::Duration> {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while d.pauses().len() < n {
        assert!(std::time::Instant::now() < until, "{n} pauses chosen: {:?}", d.pauses());
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    d.pauses()[..n].to_vec()
}

const MS: std::time::Duration = std::time::Duration::from_millis(1);

/// Waits until the consumer has begun `n` times (once, and once after each restart).
fn begun(d: &agents::Daemon, n: u64, within: std::time::Duration, what: &str) {
    let until = std::time::Instant::now() + within;
    while d.begun() < n {
        assert!(std::time::Instant::now() < until, "{what}: begun {} times, not {n}", d.begun());
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// A sidecar's frame whose unit panics, every time, fed again at once after each hang-up with
/// the other sidecars' events, which are handled: each panic hangs every connection up, and
/// the next comes only after a pause that doubles up to its bound.
#[test]
fn a_unit_that_panics_for_ever_hangs_the_others_up_at_most_once_per_pause_and_the_pause_grows() {
    use std::time::Duration;
    let t = T::new();
    let (first, most) = (Duration::from_millis(50), Duration::from_millis(800));
    let mut d = real_daemon(&t, first, most);
    let at = restarts(&t, &d, 7, Duration::ZERO);
    no_sooner(&at, first, most);
    assert_eq!(chosen(&d, 7), [50, 100, 200, 400, 800, 800, 800].map(|n| MS * n));
    d.stop().unwrap();
}

/// The same frame and the others' events, fed again only some time after each hang-up (the
/// sidecars' wait, longer than the consumer's first pauses, as after a restart of the data
/// service with every sidecar's wait already grown): the pause
/// still grows to its bound, judged at each panic by how long the consumer had lived, not by
/// the events handled meanwhile. Then the consumer runs idle longer than the bound, and a
/// panic after that starts from the first pause again.
#[test]
fn a_panic_that_comes_back_late_still_grows_the_pause_and_one_after_a_long_calm_starts_it_again() {
    use std::time::Duration;
    let t = T::new();
    let (first, most) = (Duration::from_millis(50), Duration::from_millis(1600));
    let mut d = real_daemon(&t, first, most);
    let at = restarts(&t, &d, 8, first * 8);
    no_sooner(&at, first, most);
    assert_eq!(chosen(&d, 8), [50, 100, 200, 400, 800, 1600, 1600, 1600].map(|n| MS * n));
    // Idle: no event at all for longer than the bound, from when the consumer began again.
    begun(&d, at.len() as u64 + 1, Duration::from_secs(10), "the consumer began again");
    std::thread::sleep(most + Duration::from_millis(200));
    poisoned(&d);
    assert_eq!(chosen(&d, 9)[8], first, "after a calm longer than the bound, the first pause, not the bound");
    begun(&d, at.len() as u64 + 2, Duration::from_secs(10), "the consumer began again after it");
    d.stop().unwrap();
}

/// Carries `t`'s world to the real daemon `d` and back, once: what the consumer asked of the
/// machine, what each sidecar sent, what the commits raised, the store's "rows changed"; at
/// each restart of the consumer (the machine's `hang_up_all`) every connection ends.
fn pump(t: &T, d: &agents::Daemon, restarts: &mut usize) {
    let all = hung(t).len();
    if all > *restarts {
        *restarts = all;
        for car in t.cars.borrow_mut().values_mut() {
            if car.conn.take().is_some() && !car.gone {
                car.r.step(Input::Disconnected);
            }
        }
    }
    t.carry_out();
    t.collect();
    t.told();
    if t.changed.swap(false, std::sync::atomic::Ordering::SeqCst) {
        d.put(Event::Changed);
    }
    let queued: Vec<Event> = t.queue.borrow_mut().drain(..).collect();
    queued.into_iter().for_each(|e| d.put(e));
}

/// Pumps until `done`, within `within`.
fn pump_until(t: &T, d: &agents::Daemon, restarts: &mut usize, within: std::time::Duration, what: &str, done: impl Fn() -> bool) {
    let until = std::time::Instant::now() + within;
    while !done() {
        assert!(std::time::Instant::now() < until, "{what}, within {within:?}: {:?}", t.m.marks.lock().unwrap());
        pump(t, d, restarts);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// How many times `a` was bound: the daemon says `events` once per binding, as it publishes
/// it (whether or not the connection was ended before the frame reached the sidecar).
fn bindings(t: &T, a: &AgentId) -> usize {
    let owners = t.owners.borrow();
    t.m.marks.lock().unwrap().iter().filter(|m| matches!(m, Mark::Bound(c) if owners.get(c) == Some(a))).count()
}

/// Whether `a` is bound now: bound after the last restart.
fn bound_now(t: &T, a: &AgentId) -> bool {
    let owners = t.owners.borrow();
    let marks = t.m.marks.lock().unwrap();
    let restart = marks.iter().rposition(|m| *m == Mark::AllHungUp);
    let bound = marks.iter().rposition(|m| matches!(m, Mark::Bound(c) if owners.get(c) == Some(a)));
    bound.is_some_and(|b| restart.is_none_or(|r| b > r))
}

/// How many times `d` told the page that its agents' lines or what keeps failing moved.
fn told_agents(d: &agents::Daemon) -> std::sync::Arc<std::sync::atomic::AtomicUsize> {
    let told = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let n = told.clone();
    d.handle().on_notice(Box::new(move |kind| {
        assert_eq!(kind, "agents");
        n.fetch_add(1, Relaxed);
    }));
    told
}

/// `x` and the manager, bound to the real daemon `d` over `t`'s world (their sidecars leave
/// the test's own consumer and say `hello` to it). The manager's generation.
fn bound_to_a_real_daemon(t: &T, d: &agents::Daemon, restarts: &mut usize) -> (AgentId, AgentId, u32) {
    let x = t.x();
    let manager = manager_up(t);
    for car in t.cars.borrow_mut().values_mut() {
        if car.conn.take().is_some() {
            car.r.step(Input::Disconnected);
        }
    }
    t.m.out.lock().unwrap().clear();
    t.queue.borrow_mut().clear();
    t.published.borrow_mut().clear();
    t.m.marks.lock().unwrap().clear();
    pump_until(t, d, restarts, std::time::Duration::from_secs(10), "both bound to the real daemon", || bindings(t, &x) == 1 && bindings(t, &manager) == 1);
    let g = t.agent(&manager).generation;
    (x, manager, g)
}

/// On the real daemon, a unit that fails for ever inside the write of a sidecar's frame (the
/// manager's answer): the frame is not recorded, its sidecar alone is hung up and says it
/// again at each `hello`; `x` stays bound on its one binding, and the consumer is never begun
/// again. Once the unit no longer fails, the frame said again is recorded.
#[test]
fn on_the_real_daemon_a_unit_that_fails_for_ever_hangs_up_its_own_sidecar_alone_and_its_frame_is_recorded_after() {
    use std::time::Duration;
    let t = up();
    let mut d = agents::Daemon::start_with(t.ag(), agents::Timings::default());
    let mut restarts = 0;
    let (x, manager, g) = bound_to_a_real_daemon(&t, &d, &mut restarts);
    t.k.things.fails.0.store(u32::MAX, std::sync::atomic::Ordering::SeqCst);
    let told = told_agents(&d);
    let a = t.k.w.n.answer(&manager, g, 99, "accept");
    pump_until(&t, &d, &mut restarts, Duration::from_secs(20), "the manager's frame failed at five hellos", || bindings(&t, &manager) >= 6);
    // The same frame, each time on another connection, its hellos and the other sidecar's
    // events handled between: it keeps failing, and the page was told once.
    assert!(t.failing.since(SystemTime::now()).is_some());
    assert_eq!(told.load(Relaxed), 1);
    assert_ne!(t.state(&a).0, State::NotDone, "the frame that failed recorded nothing");
    assert_eq!(bindings(&t, &x), 1, "x stays bound on its one binding");
    assert!(hung(&t).is_empty(), "the consumer was never begun again");
    t.k.things.fails.0.store(0, std::sync::atomic::Ordering::SeqCst);
    pump_until(&t, &d, &mut restarts, Duration::from_secs(10), "the frame said again is recorded, nothing keeps failing, and the page is told", || {
        t.state(&a).0 == State::NotDone && t.failing.since(SystemTime::now()).is_none() && told.load(Relaxed) > 1
    });
    assert_eq!(told.load(Relaxed), 2);
    assert_eq!(bindings(&t, &x), 1, "x still on its one binding");
    d.stop().unwrap();
}

/// On the real daemon, a unit that panics for ever inside the write of a sidecar's frame:
/// each panic begins the consumer again and ends every connection (runtime.md 12.7), so `x`
/// is bound again after each; the frame is recorded once the unit no longer panics, and both
/// are bound.
#[test]
fn on_the_real_daemon_a_unit_that_panics_for_ever_begins_the_consumer_again_and_its_frame_is_recorded_after() {
    use std::time::Duration;
    let t = up();
    let mut d = agents::Daemon::start_with(t.ag(), agents::Timings { begin_again: Duration::from_millis(20), begin_most: Duration::from_millis(200), ..agents::Timings::default() });
    let mut restarts = 0;
    let (x, manager, g) = bound_to_a_real_daemon(&t, &d, &mut restarts);
    t.k.things.panics.0.store(u32::MAX, std::sync::atomic::Ordering::SeqCst);
    let a = t.k.w.n.answer(&manager, g, 99, "accept");
    pump_until(&t, &d, &mut restarts, Duration::from_secs(20), "three restarts, x bound again after each", || hung(&t).len() >= 3 && bindings(&t, &x) >= 4);
    assert_ne!(t.state(&a).0, State::NotDone, "the frame that panicked recorded nothing");
    assert!(t.failing.since(SystemTime::now()).is_some(), "a panic is a failure of its event");
    t.k.things.panics.0.store(0, std::sync::atomic::Ordering::SeqCst);
    pump_until(&t, &d, &mut restarts, Duration::from_secs(10), "the frame said again is recorded, both are bound, and nothing keeps failing", || {
        t.state(&a).0 == State::NotDone && bound_now(&t, &x) && bound_now(&t, &manager) && t.failing.since(SystemTime::now()).is_none()
    });
    d.stop().unwrap();
}

/// On the real daemon, a panic ends every binding: what the page showed of the background is
/// gone, and the page told, before any sidecar has said `hello` to the next consumer.
#[test]
fn on_the_real_daemon_background_commands_are_gone_after_a_panic_before_any_new_hello() {
    use std::time::Duration;
    let t = up();
    let mut d = agents::Daemon::start_with(t.ag(), agents::Timings { begin_again: Duration::from_millis(20), ..agents::Timings::default() });
    let mut restarts = 0;
    let (x, manager, g) = bound_to_a_real_daemon(&t, &d, &mut restarts);
    {
        let mut cars = t.cars.borrow_mut();
        let r = &mut cars.get_mut(&x).unwrap().r;
        r.harness(json!({"t": "background", "text": "sleep 5"}));
        r.in_background();
    }
    pump_until(&t, &d, &mut restarts, Duration::from_secs(10), "its background command is shown", || shown(&t, &x) == commands("sleep 5", 1));
    let plain = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (n, looks, a) = (plain.clone(), t.looks, x.clone());
    d.handle().on_notice(Box::new(move |_| {
        if looks.of(&a, 1).background.is_none() {
            n.fetch_add(1, Relaxed);
        }
    }));
    t.k.things.panics.0.store(1, std::sync::atomic::Ordering::SeqCst);
    t.k.w.n.answer(&manager, g, 99, "accept");
    pump_until(&t, &d, &mut restarts, Duration::from_secs(20), "the consumer panicked", || !hung(&t).is_empty());
    // Nothing is carried from here on: no sidecar says `hello` again.
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while shown(&t, &x).is_some() || plain.load(Relaxed) == 0 {
        assert!(std::time::Instant::now() < until, "still shown, or not told: {:?}, {} notices", shown(&t, &x), plain.load(Relaxed));
        std::thread::sleep(MS);
    }
    assert_eq!(bindings(&t, &x), 1, "no hello came");
    d.stop().unwrap();
}

/// What a handling changed of an agent's line before it panicked was told to nobody, so each
/// beginning after a panic tells the page, whatever is still held.
#[test]
fn on_the_real_daemon_each_beginning_after_a_panic_is_told() {
    let t = T::new();
    let mut d = real_daemon(&t, MS, MS);
    let told = told_agents(&d);
    begun(&d, 1, std::time::Duration::from_secs(10), "the consumer began");
    for n in 1..=3 {
        poisoned(&d);
        begun(&d, n + 1, std::time::Duration::from_secs(10), "the consumer began again");
    }
    // Three beginnings again, and once that something keeps failing.
    assert_eq!(told.load(Relaxed), 4);
    d.stop().unwrap();
}

// ---- X3 and W12's notice through the consumer (permissions.md 7.3; agents-cli.md 5.2) -----

/// The rows of `a`'s closes, by whom: workriver's own is "workriver".
fn closes_by(t: &T, a: &AgentId) -> Vec<String> {
    let raw = t.k.w.n.raw();
    let mut q = raw.prepare(r#"SELECT "by" FROM delivery WHERE kind = 'close' AND agent_id = ?1 ORDER BY no"#).unwrap();
    q.query_map([a.as_str()], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

/// The team's workers closed, and the team finished by its teamlead (T1).
fn finish(t: &T) {
    let w = &t.k.w;
    for x in [&t.crew.x.id, &t.crew.y.id] {
        w.n.set_life(x, "closed", true);
    }
    let _ = w.work().finish_team(&t.crew.team.tl, &t.crew.team.intent, "what the team did").unwrap();
}

/// W12's notice waits for the teamlead's first start and is its first turn; X3 closes a
/// finished team's teamlead only once that turn is over (nothing in progress or waiting for
/// it), once, by workriver, and tells the manager in the intent's channel, once.
#[test]
fn x3_closes_a_finished_team_s_teamlead_once_its_turn_is_over_and_tells_the_manager() {
    let t = up();
    let w = &t.k.w;
    let lead = t.crew.team.lead.id.clone();
    t.sidecar(&lead, t.agent(&lead).generation);
    t.run();
    let prompts = |t: &T| t.rig(&lead, |r| r.written.iter().filter(|(v, _)| v["t"] == json!("prompt")).map(|(v, _)| v["text"].as_str().unwrap().to_string()).collect::<Vec<_>>());
    assert_eq!(prompts(&t).len(), 1);
    assert!(prompts(&t)[0].ends_with("\n\nThis intent is delegated to you."), "{:?}", prompts(&t));
    finish(&t);
    t.handle(Event::Changed);
    t.run();
    assert!(closes_by(&t, &lead).is_empty(), "its turn on W12's notice is in progress");
    assert!(w.n.posted("team_closed").is_empty());
    t.turn_done(&lead, "h0");
    t.handle(Event::Changed);
    t.run();
    assert_eq!(closes_by(&t, &lead), ["workriver"]);
    let told = w.n.posted("team_closed");
    assert_eq!(told.iter().map(|m| (m.intent.clone(), m.root.clone(), m.recipient.as_deref(), m.author.as_str(), m.record.as_deref())).collect::<Vec<_>>(), vec![(Some(t.crew.team.intent.clone()), None, Some("manager"), "system", Some(t.crew.team.intent.as_str()))]);
    // Run again, and its close done: nothing twice.
    t.handle(Event::Changed);
    t.run();
    assert_eq!((closes_by(&t, &lead).len(), w.n.posted("team_closed").len()), (1, 1));
    t.no_failures();
}

/// X3 waits for the turn's end also when that turn follows an expired sign-in. Red: the teamlead
/// shown idle and closed in the middle of it.
#[test]
fn x3_waits_for_the_end_of_the_turn_that_follows_an_expired_sign_in() {
    let t = up();
    let lead = t.crew.team.lead.id.clone();
    t.sidecar(&lead, t.agent(&lead).generation);
    expires(&t, &lead);
    tried(&t, &lead);
    finish(&t);
    t.handle(Event::Changed);
    t.run();
    assert!(closes_by(&t, &lead).is_empty(), "its turn runs");
    ends(&t, &lead);
    t.handle(Event::Changed);
    t.run();
    assert_eq!(closes_by(&t, &lead), ["workriver"]);
    t.no_failures();
}

fn awaiting_teamlead_close(t: &T) -> AgentId {
    let w = &t.k.w;
    let (lead, manager) = (t.crew.team.lead.id.clone(), w.manager.id.clone());
    t.sidecar(&manager, t.agent(&manager).generation);
    t.sidecar(&lead, t.agent(&lead).generation);
    t.run();
    t.turn_done(&lead, "h0");
    t.hold.set(true);
    finish(t);
    t.handle(Event::Changed);
    t.run();
    assert_eq!(closes_by(t, &lead), ["workriver"], "X3 asked for the close");
    assert_ne!(t.agent(&lead).state, AgentState::Closed, "its sidecar has not closed it yet");
    assert!(w.n.posted("team_closed").is_empty(), "the manager is not told before the teamlead is closed");
    lead
}

#[test]
fn x3_closes_the_teamlead_without_a_notice_if_the_intent_was_abandoned_before_delivery() {
    let t = up();
    let w = &t.k.w;
    let lead = awaiting_teamlead_close(&t);
    w.work().abandon(&w.user, &t.crew.team.intent, None).unwrap();
    t.hold.set(false);
    t.deliver();
    assert_eq!(t.agent(&lead).state, AgentState::Closed);
    assert_eq!(w.n.posted("team_closed").len(), 0);
    t.no_failures();
}

#[test]
fn x3_s_notice_is_written_when_the_teamlead_s_close_is_accounted_not_when_it_is_asked() {
    let t = up();
    let w = &t.k.w;
    let lead = awaiting_teamlead_close(&t);
    t.hold.set(false);
    t.deliver();
    assert_eq!(t.agent(&lead).state, AgentState::Closed);
    let told = w.n.posted("team_closed");
    assert_eq!(told.iter().map(|m| (m.intent.clone(), m.recipient.as_deref(), m.author.as_str())).collect::<Vec<_>>(), vec![(Some(t.crew.team.intent.clone()), Some("manager"), "system")], "told once it is closed");
    t.handle(Event::Changed);
    t.run();
    assert_eq!(w.n.posted("team_closed").len(), 1);
    t.no_failures();
}

/// X3 leaves a finished team's teamlead open while a question of its own waits for the user: closed,
/// it would take the question off the user's list. Until then the intent is not done, which says why
/// and names the question. Settled, or answered and the answer read, it is closed.
#[test]
fn x3_leaves_a_teamlead_whose_question_waits_open() {
    for answered in [false, true] {
        let t = up();
        let w = &t.k.w;
        let (n, intent, lead) = (&w.n, &t.crew.team.intent, t.crew.team.lead.id.clone());
        t.sidecar(&lead, t.agent(&lead).generation);
        t.run();
        t.turn_done(&lead, "h0");
        let card = asks_the_user(&t, &lead, "Who deletes the old rows?");
        finish(&t);
        t.handle(Event::Changed);
        t.run();
        assert!(closes_by(&t, &lead).is_empty(), "its question waits");
        let done = || w.work().done(&w.mc, intent, None).unwrap_err();
        let named = |e: &Error| match e { Error::Invalid(why) => why.params().iter().find(|p| p.0 == "question").map(|p| p.1.to_string()), _ => None };
        let caller = n.caller_of(&workriver::agents::reference(&t.agent(&lead)));
        let brief = n.b.read(|v| workriver::views::brief::read(n.b, v, n.chat, &caller, false)).unwrap();
        let workriver::views::brief::Brief::Lead(brief) = brief else { panic!("not the teamlead's") };
        assert_eq!(brief.questions.iter().map(|q| &q.0.card).collect::<Vec<_>>(), [&card], "its brief has it, as before the team finished");
        assert_eq!((done().code(), named(&done())), ("work.question_waits", Some(card.to_string())));
        if answered {
            answers_card(&t, &lead, &card, "You do");
            t.run();
            assert!(closes_by(&t, &lead).is_empty(), "it has the answer to read");
            assert_eq!(done().code(), "work.agent_not_closed");
            answers(&t, &lead);
        } else {
            workriver::inputs::question::settle(n.b, n.chat, &caller, &card).unwrap();
            t.handle(Event::Changed);
        }
        t.run();
        assert_eq!(closes_by(&t, &lead), ["workriver"], "answered: {answered}");
        t.no_failures();
    }
}

/// X3 leaves open a finished team's teamlead that a request of its own waits on (an approval
/// pending with the user), and a teamlead the user closed is not closed again.
#[test]
fn x3_leaves_a_teamlead_with_a_pending_request_open_and_closes_none_the_user_closed() {
    let t = up();
    let w = &t.k.w;
    let lead = t.crew.team.lead.id.clone();
    t.sidecar(&lead, t.agent(&lead).generation);
    t.run();
    t.turn_done(&lead, "h0");
    finish(&t);
    t.cars.borrow_mut().get_mut(&lead).unwrap().r.runs("h1");
    t.line(&lead, json!({"t": "request", "req": 3, "turn": "h1", "kind": "command", "summary": "run it", "options": ["accept", "decline"]}));
    assert!(w.n.b.read(|v| workriver::inputs::pending_of(w.n.b, v, &lead)).unwrap(), "a request of its own is pending");
    t.handle(Event::Changed);
    t.run();
    assert!(closes_by(&t, &lead).is_empty(), "a request of its own is pending");
    assert!(w.n.posted("team_closed").is_empty());
    // The request settled and its turn over: X3 closes it.
    t.line(&lead, json!({"t": "resolved", "req": 3}));
    t.line(&lead, json!({"t": "ended", "turn": "h1", "how": "completed"}));
    t.handle(Event::Changed);
    t.run();
    assert_eq!((closes_by(&t, &lead), w.n.posted("team_closed").len()), (vec!["workriver".to_string()], 1));
    t.no_failures();

    let u = up();
    let lead = u.crew.team.lead.id.clone();
    finish(&u);
    u.k.w.n.set_life(&lead, "closed", true);
    u.handle(Event::Changed);
    u.run();
    assert!(!closes_by(&u, &lead).contains(&"workriver".to_string()), "closed already: {:?}", closes_by(&u, &lead));
    assert!(u.k.w.n.posted("team_closed").is_empty());
}

// ---- W13 --reopen beside X3 ----

/// The prompts written to `a`'s harness by its present sidecar.
fn prompts(t: &T, a: &AgentId) -> Vec<String> {
    t.rig(a, |r| r.written.iter().filter(|(v, _)| v["t"] == json!("prompt")).map(|(v, _)| v["text"].as_str().unwrap().to_string()).collect())
}

const OPEN_AGAIN: &str = "This intent is open again: ";

/// The teamlead's new start does all it is given, each turn with an output: `later`, which
/// waited for it, and the notice that the intent is open again, each once. (Each start that
/// bound adds its own restart message.)
fn does_what_waited_once(t: &T, lead: &AgentId, later: &ThingId) {
    // One the first start had begun would not be written again.
    assert_eq!((t.state(later).0, prompts(t, lead).len()), (State::Begun, 1));
    for h in ["r0", "r1", "r2", "r3"] {
        if t.agent(lead).state != AgentState::Working { break }
        t.cars.borrow_mut().get_mut(lead).unwrap().r.runs(h);
        t.line(lead, json!({"t": "output", "turn": h, "text": "ok"}));
        t.line(lead, json!({"t": "ended", "turn": h, "how": "completed"}));
    }
    assert_eq!(t.agent(lead).state, AgentState::Idle, "nothing more waits");
    let had = |text: &str| prompts(t, lead).iter().filter(|p| p.contains(text)).count();
    assert_eq!((had("one more thing"), had(OPEN_AGAIN), t.state(later).0), (1, 1, State::Effect), "{:?}", prompts(t, lead));
}

/// Reopened before X3 has looked: nobody is closed. The teamlead goes on in the start it has,
/// and is told once.
#[test]
fn x3_closes_no_teamlead_whose_intent_was_reopened_first() {
    let t = up();
    let w = &t.k.w;
    let lead = t.crew.team.lead.id.clone();
    t.sidecar(&lead, t.agent(&lead).generation);
    t.run();
    t.turn_done(&lead, "h0");
    finish(&t);
    w.work().reopen(&w.user, &t.crew.team.intent, None).unwrap();
    t.handle(Event::Changed);
    t.run();
    assert!(closes_by(&t, &lead).is_empty());
    assert_eq!((t.agent(&lead).generation, w.n.posted("team_closed").len()), (1, 0));
    assert_eq!(prompts(&t, &lead).iter().filter(|p| p.contains(OPEN_AGAIN)).count(), 1);
    t.no_failures();
}

/// Reopened after X3 asked for the close: the close is carried out, the manager is not told the
/// intent can be done, and X1 starts the teamlead again. A message that came between is given
/// to the new start alone, once.
#[test]
fn x3_a_teamlead_reopened_while_it_closes_is_started_again_and_does_what_waited_once() {
    let t = up();
    let w = &t.k.w;
    let lead = awaiting_teamlead_close(&t);
    let later = t.post(workriver_chat::Who::Human, &lead, "one more thing");
    w.work().reopen(&w.mc, &t.crew.team.intent, None).unwrap();
    t.hold.set(false);
    t.deliver();
    assert_eq!(t.agent(&lead).generation, 2);
    assert!(w.n.posted("team_closed").is_empty());
    does_what_waited_once(&t, &lead, &later);
    t.no_failures();
}

/// The same message when the intent is reopened on another machine: the first one never began
/// it, and the start there does it, once.
#[test]
fn a_message_the_old_machine_never_began_is_done_once_by_the_start_on_the_new_one() {
    let t = up();
    let w = &t.k.w;
    let lead = awaiting_teamlead_close(&t);
    let later = t.post(workriver_chat::Who::Human, &lead, "one more thing");
    t.hold.set(false);
    t.deliver();
    assert_eq!(t.agent(&lead).state, AgentState::Closed);
    let there = node::mid(node::B);
    w.work().reopen(&w.user, &t.crew.team.intent, Some(&there)).unwrap();
    t.handle(Event::Changed);
    t.run();
    assert_eq!(t.agent(&lead).generation, 1, "not here");
    assert!(prompts(&t, &lead).iter().all(|p| !p.contains("one more thing")));
    t.goes_on_as(there.clone());
    let row = t.agent(&lead);
    assert_eq!((row.generation, row.state, row.machine, row.session), (2, AgentState::Starting, Some(there), None));
    assert_eq!(t.state(&later).0, State::Waiting);
    t.run();
    does_what_waited_once(&t, &lead, &later);
    t.no_failures();
}

/// Reopened on its machine, and its Claude finds no conversation to resume: the teamlead goes on
/// by itself in a new one. The start that failed had been given what waited and began none of it.
#[test]
fn a_reopened_teamlead_without_its_session_starts_anew_and_does_what_waited_once() {
    let t = up();
    let w = &t.k.w;
    let lead = awaiting_teamlead_close(&t);
    let later = t.post(workriver_chat::Who::Human, &lead, "one more thing");
    t.hold.set(false);
    t.deliver();
    assert_eq!(t.agent(&lead).state, AgentState::Closed);
    w.n.raw().execute("UPDATE agent SET harness = 'claude', session = 'old', short_runs = 3 WHERE id = ?1", [lead.as_str()]).unwrap();
    w.n.raw().execute("UPDATE intent SET lead_harness = 'claude' WHERE id = ?1", [t.crew.team.intent.as_str()]).unwrap();
    let team = || -> (String, Option<String>) {
        w.n.raw().query_row("SELECT state, fail_reason FROM team WHERE intent_id = ?1", [t.crew.team.intent.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
    };
    let told = kinds_of(&t, &lead);
    t.defer_up.set(true);
    w.work().reopen(&w.user, &t.crew.team.intent, None).unwrap();
    t.run();
    assert_launch(&t, &lead, 2, Some("old"));
    // Somebody asked for this start: the count begins again.
    assert_eq!((t.agent(&lead).state, t.agent(&lead).short_runs), (AgentState::Starting, 0));
    assert_eq!((t.state(&later).0, prompts(&t, &lead).len()), (State::Waiting, 0));
    t.defer_up.set(false);
    t.line(&lead, json!({"t": "no session", "reason": "No conversation found"}));
    assert_launch(&t, &lead, 3, None);
    let row = t.agent(&lead);
    assert_eq!((row.generation, row.session.as_deref(), row.start_error, row.short_runs), (3, Some("s3"), None, 0));
    does_what_waited_once(&t, &lead, &later);
    assert_eq!((team(), kinds_of(&t, &lead)), (("working".into(), None), told), "nobody is told of a failure");
    assert_eq!(t.agent(&lead).generation, 3);
    t.no_failures();
}

/// A report of the start left behind on the old machine, come after the intent was reopened on
/// another: it starts nothing there and takes nothing from the start there, claimed or not.
#[test]
fn a_late_missing_session_of_the_old_machine_changes_nothing_of_a_moved_teamlead() {
    let t = up();
    let w = &t.k.w;
    let lead = lead_of(&t);
    t.sidecar(&lead, 1);
    t.run();
    finish(&t);
    let conn = t.consumer.borrow().bound(&lead).unwrap().0;
    t.handle(Event::Frame { conn, frame: ToDaemon::Stopped { seq: 99, reason: Some("the harness ended".into()), no_session: false } });
    assert_eq!(t.agent(&lead).state, AgentState::Stopped);
    let there = There::new();
    w.work().reopen(&w.user, &t.crew.team.intent, Some(&there.here.me)).unwrap();
    let all = || {
        let messages: i64 = w.n.raw().query_row("SELECT count(*) FROM message", [], |r| r.get(0)).unwrap();
        let team: (String, Option<String>, i64) = w.n.raw().query_row("SELECT state, fail_reason, tried FROM team WHERE intent_id = ?1", [t.crew.team.intent.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        (t.agent(&lead), team, messages)
    };
    let late = |seq| t.handle(Event::Frame { conn, frame: ToDaemon::Stopped { seq, reason: Some("No conversation found".into()), no_session: true } });
    let before = all();
    assert_eq!((before.0.machine.as_ref(), before.0.generation), (Some(&there.here.me), 1));
    late(100);
    assert_eq!(all(), before, "not started there yet");
    t.no_failures();

    there.pass(&t);
    let started = all();
    assert_eq!((started.0.generation, started.0.state, started.0.session.as_deref()), (2, AgentState::Starting, None));
    late(101);
    assert_eq!(all(), started);
    assert!(t.consumer.borrow().bound(&lead).is_none(), "the start it left is refused");
}

// Runtime 12.8: the test chooses when a report is taken, even when its
// machine already knows the answer.
#[test]
fn a_close_can_arrive_between_a_look_and_its_report_of_death() {
    let t = up();
    let x = t.x();
    t.cut(&x);
    t.m.dead.lock().unwrap().insert((x.clone(), 1));
    t.handle(Event::Look { agent: x.clone() });
    assert_eq!(t.agent(&x).state, AgentState::Lost, "the look has not been reported yet");
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    let close = close_of(&t, &x);
    assert_eq!(t.state(&close).0, State::Waiting);
    t.run();
    assert_eq!(t.state(&close).0, State::Effect);
    assert_eq!(t.sweeps.borrow().len(), 1);
    t.no_failures();
}

#[test]
fn a_hello_can_bind_before_the_look_reports_a_held_lock() {
    let t = up();
    let x = t.x();
    t.m.shows.lock().unwrap().insert((x.clone(), 1), agents::Unknown::Held);
    let conn = t.cars.borrow_mut().get_mut(&x).unwrap().conn.take().unwrap();
    t.cars.borrow_mut().get_mut(&x).unwrap().r.step(Input::Disconnected);
    t.handle(Event::Disconnected { conn });
    assert_eq!(t.agent(&x).state, AgentState::Idle, "the look has not been reported yet");
    t.connect(&x);
    let hello = t.run_to(|e| matches!(e, Event::Connected { agent, .. } if *agent == x));
    t.handle(hello);
    t.run();
    assert!(t.consumer.borrow().bound(&x).is_some());
    assert_eq!(t.agent(&x).state, AgentState::Idle);
    assert_eq!(t.looks.of(&x, 1), agents::looks::Look::default());
    t.no_failures();
}

fn resuming() -> (T, AgentId, u32) {
    let t = up();
    let x = t.x();
    t.kill(&x);
    let g = t.ag().resume(&t.crew.team.tl, &x).unwrap();
    (t, x, g)
}

#[test]
fn a_failed_launch_ends_both_tokens_in_the_same_unit() {
    let (t, x, g) = resuming();
    *t.m.spawn_error.lock().unwrap() = Some(agents::Fail::Failed("no child".into()));
    t.handle(Event::Changed);
    let launch = t.m.last_launch.lock().unwrap().take().unwrap();
    let db = t.k.w.n.raw();
    let count = || db.query_row(
        "SELECT count(*) FROM token WHERE agent_id=?1 AND generation=?2 AND ended_at IS NOT NULL AND end_reason='the launch failed'",
        (x.as_str(), g), |r| r.get::<_, i64>(0)
    ).unwrap();
    let check = |live| {
        for token in [&launch.agent_token, &launch.sidecar_token] {
            assert_eq!(workriver::access::authenticate(t.k.w.n.b, token.expose()).is_ok(), live);
        }
    };
    check(true);
    db.execute_batch("CREATE TRIGGER refuse_end BEFORE UPDATE OF ended_at ON token
                      BEGIN SELECT RAISE(ABORT,'cannot end a token'); END").unwrap();
    let failed = t.run_to(|e| matches!(e, Event::Report { report: agents::Report::Spawned(Err(_), _), .. }));
    t.handle(failed);
    assert_eq!(t.agent(&x).state, AgentState::Starting, "a failed write rolls back the row too");
    assert!(!t.failures.take().is_empty());
    check(true);
    db.execute_batch("DROP TRIGGER refuse_end").unwrap();
    assert!(t.deadlines.borrow().contains(&x));
    t.m.dead.lock().unwrap().insert((x.clone(), g));
    t.deadline(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert!(t.agent(&x).start_error.is_some());
    assert_eq!(count(), 2);
    check(false);
    t.no_failures();
}

#[test]
fn a_close_can_arrive_before_a_spawn_failure_is_reported() {
    let (t, x, g) = resuming();
    *t.m.spawn_error.lock().unwrap() = Some(agents::Fail::Failed("no child".into()));
    t.handle(Event::Changed);
    t.carry_out();
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    t.ag().close(&t.crew.team.tl, &x, g).unwrap();
    t.m.dead.lock().unwrap().insert((x.clone(), g));
    t.tell(Event::Look { agent: x.clone() });
    t.run();
    assert!(t.agent(&x).accounted());
    t.no_failures();
}

#[test]
fn the_deadline_and_the_kill_each_wait_for_their_report() {
    let (t, x, g) = resuming();
    *t.m.left.lock().unwrap() = Some(Ok(std::time::Duration::ZERO));
    t.m.cannot_kill.store(true, std::sync::atomic::Ordering::SeqCst);
    t.handle(Event::LaunchDue { agent: x.clone(), generation: g });
    let killed = || t.m.out.lock().unwrap().iter().any(|o| matches!(o, Out::Kill(a, n) if *a == x && *n == g));
    assert!(!killed(), "the deadline report is pending");
    let deadline = t.run_to(|e| matches!(e, Event::Report { agent, generation, report: agents::Report::Deadline { .. } } if *agent == x && *generation == g));
    t.handle(deadline);
    assert!(killed());
    assert!(!t.looks.of(&x, g).cannot_end, "the kill report is pending");
    let kill = t.run_to(|e| matches!(e, Event::Report { agent, generation, report: agents::Report::Killed(..) } if *agent == x && *generation == g));
    let h = t.consumer.borrow_mut().handle(&t.ag(), kill, t.clock.get());
    assert!(t.looks.of(&x, g).cannot_end);
    assert_eq!(h.launches_again, vec![(x.clone(), g)]);
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    assert!(h.failures.is_empty());
}

#[test]
fn the_child_can_exit_before_the_spawn_report_is_taken() {
    let (t, x, g) = resuming();
    t.handle(Event::Changed);
    t.carry_out();
    let child = t.cars.borrow()[&x].child.unwrap();
    t.cars.borrow_mut().get_mut(&x).unwrap().gone = true;
    t.m.dead.lock().unwrap().insert((x.clone(), g));
    t.handle(Event::ChildExited { agent: x.clone(), generation: g, child, error: Some("gone".into()) });
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    let spawn = t.run_to(|e| matches!(e, Event::Report { agent, generation, report: agents::Report::Spawned(Ok(c), _) } if *agent == x && *generation == g && *c == child));
    t.handle(spawn.clone());
    t.run();
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    let next = t.ag().resume(&t.crew.team.tl, &x).unwrap();
    t.run();
    assert_eq!(t.agent(&x).generation, next);
    t.handle(spawn);
    t.kill(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped, "the late report did not replace the new child");
    t.no_failures();
}

#[test]
fn a_machine_order_panic_begins_the_consumer_again() {
    let t = T::new();
    let x = t.x();
    t.k.w.n.raw().execute("UPDATE agent SET state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    *t.m.reads.lock().unwrap() = Some(tx);
    *t.m.panic_observe.lock().unwrap() = Some(x);
    let mut d = agents::Daemon::start(t.ag());
    // Only the restarted consumer can get the deadline of the launch
    // whose observation panicked. No further wake is supplied by the test.
    while rx.recv().unwrap().0 != "deadline" {}
    d.stop().unwrap();
    assert_eq!(t.failing.since(SystemTime::now()), None, "once is not again and again");
    assert_eq!(d.begun(), 2);
    assert!(t.m.marks.lock().unwrap().contains(&Mark::AllHungUp));
}

#[test]
fn the_machine_reads_a_start_once_at_opening_outside_the_consumer() {
    let t = T::new();
    let x = t.x();
    t.k.w.n.raw().execute("UPDATE agent SET state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    *t.m.reads.lock().unwrap() = Some(tx);
    let mut d = agents::Daemon::start(t.ag());
    // An unbound frame makes the consumer end that connection.
    d.put(Event::Frame { conn: agents::Conn(777), frame: ToDaemon::Head { head: 1, background: None } });
    let mut consumer = None;
    let mut observation = None;
    let mut deadline = None;
    while consumer.is_none() || observation.is_none() || deadline.is_none() {
        let (what, thread) = rx.recv().unwrap();
        match what {
            "hang_up" => consumer = Some(thread),
            "observe" => observation = Some(thread),
            "deadline" => deadline = Some(thread),
            _ => unreachable!(),
        }
    }
    d.stop().unwrap();
    assert_ne!(observation, consumer);
    assert_ne!(deadline, consumer);
    assert!(rx.try_iter().all(|(what, _)| what != "deadline"), "one deadline at opening");
}

#[test]
fn a_failed_process_read_is_not_an_empty_list() {
    let t = T::new();
    let Err(e) = t.ag().processes() else { panic!("a failed read gave a list") };
    assert!(e.to_string().contains("the test's machine lists no processes"), "{e}");
}

#[test]
fn x2_a_team_stopped_before_the_first_give_gets_its_close_first() {
    let t = up();
    let x = t.x();
    let db = t.k.w.n.raw();
    db.execute("UPDATE team SET state='stopped' WHERE intent_id=?1", [t.crew.team.intent.as_str()]).unwrap();
    let conn = agents::Conn(9070);
    hello_again(&t, &x, conn, t.position(&x).unwrap().1, None);
    assert_eq!(closes_by(&t, &x), vec!["workriver"]);
    assert!(given_on(&t, conn, &close_of(&t, &x)));
    t.no_failures();
}

#[test]
fn x2_a_failed_close_never_gives_an_empty_first_batch() {
    let t = up();
    let x = t.x();
    let db = t.k.w.n.raw();
    db.execute("UPDATE team SET state='stopped' WHERE intent_id=?1", [t.crew.team.intent.as_str()]).unwrap();
    db.execute_batch("CREATE TRIGGER no_close BEFORE INSERT ON delivery WHEN NEW.kind='close' BEGIN SELECT RAISE(ABORT,'no close'); END").unwrap();
    let conn = agents::Conn(9071);
    hello_again(&t, &x, conn, t.position(&x).unwrap().1, None);
    let out = t.m.out.lock().unwrap();
    assert!(!out.iter().any(|o| matches!(o, Out::Publish(c, _) if *c == conn)));
    assert!(out.iter().any(|o| matches!(o, Out::HangUp(c) if *c == conn)));
    assert!(!t.failures.borrow().is_empty());
}

#[test]
fn x25_issues_both_tokens_before_the_machine_starts_work() {
    let t = up();
    let x = t.x();
    t.kill(&x);
    let g = t.ag().resume(&t.crew.team.tl, &x).unwrap();
    let db = t.k.w.n.raw();
    let count = || db.query_row("SELECT count(*) FROM token WHERE agent_id=?1 AND generation=?2", (x.as_str(), g), |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count(), 0);
    t.handle(Event::Changed);
    assert_eq!(count(), 2);
    t.handle(Event::Changed);
    assert_eq!(count(), 2);
    t.run();
    finish_restart(&t);
    assert_eq!(t.agent(&x).state, AgentState::Idle);
    t.no_failures();
}

#[test]
fn x25_rollback_leaves_no_token_or_order() {
    let t = up();
    let x = t.x();
    t.kill(&x);
    let g = t.ag().resume(&t.crew.team.tl, &x).unwrap();
    let db = t.k.w.n.raw();
    db.execute_batch("CREATE TRIGGER no_pair BEFORE INSERT ON token WHEN NEW.kind='sidecar' BEGIN SELECT RAISE(ABORT,'no pair'); END").unwrap();
    t.handle(Event::Changed);
    assert_eq!(db.query_row("SELECT count(*) FROM token WHERE agent_id=?1 AND generation=?2", (x.as_str(), g), |r| r.get::<_, i64>(0)).unwrap(), 0);
    assert!(!t.m.out.lock().unwrap().iter().any(|o| matches!(o, Out::Spawn(..) | Out::Sweep(..))));
    assert!(!t.failures.borrow().is_empty());
}

#[test]
fn x25_a_close_before_approval_never_asks_the_machine_to_start_or_end() {
    let (t, x, g) = resuming();
    t.ag().close(&t.crew.team.tl, &x, g).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    *t.m.reads.lock().unwrap() = Some(tx);
    t.handle(Event::Changed);
    assert!(!rx.try_iter().any(|(what, _)| what == "deadline"), "no launch to time");
    assert!(!t.m.out.lock().unwrap().iter().any(|o| matches!(o, Out::Spawn(..) | Out::Kill(..))));
    let db = t.k.w.n.raw();
    assert_eq!(db.query_row("SELECT count(*) FROM token WHERE agent_id=?1 AND generation=?2", (x.as_str(), g), |r| r.get::<_, i64>(0)).unwrap(), 0);
    t.run();
    assert!(t.agent(&x).accounted());
    t.no_failures();
}

#[test]
fn x25_reopening_a_claim_approves_once_and_never_replaces_an_ended_pair() {
    let (t, x, g) = resuming();
    let not_started = Event::Report { agent: x.clone(), generation: g, report: agents::Report::Observed { shows: agents::Observed::NotStarted, left: Some(Ok(None)) } };
    t.restart_quiet();
    t.handle(not_started.clone());
    t.handle(not_started.clone());
    let spawns = || t.m.out.lock().unwrap().iter().filter(|o| matches!(o, Out::Spawn(a, n, _) if *a == x && *n == g)).count();
    assert_eq!(spawns(), 1);
    let first = t.m.last_launch.lock().unwrap().take().unwrap();
    t.restart_quiet();
    t.handle(not_started.clone());
    let again = t.m.last_launch.lock().unwrap().take().unwrap();
    assert!(first.agent_token == again.agent_token && first.sidecar_token == again.sidecar_token);
    let order = agents::MachineOrder::Start(again);
    let encoded = workriver::link::wire::Frame::encode(&order).unwrap();
    let decoded: agents::MachineOrder = encoded.decode().unwrap();
    let printed = format!("{order:?}{decoded:#?}{encoded:?}{encoded:#?}");
    let agents::MachineOrder::Start(launch) = decoded else { panic!("expected a start") };
    for (sent, received) in [(&first.agent_token, launch.agent_token), (&first.sidecar_token, launch.sidecar_token)] {
        assert!(*sent == received);
        assert!(!printed.contains(sent.expose()) && !format!("{received:?}").contains(sent.expose()));
    }
    t.no_failures();
    let db = t.k.w.n.raw();
    assert_eq!(db.execute("UPDATE token SET ended_at='2026-01-01T00:00:00Z' WHERE agent_id=?1 AND generation=?2", (x.as_str(), g)).unwrap(), 2);
    t.restart_quiet();
    t.handle(not_started);
    assert_eq!(spawns(), 0);
    assert!(!t.failures.borrow().is_empty());
}

#[test]
fn a_repeated_deadline_report_asks_for_one_end_until_the_machine_answers() {
    let (t, x, g) = resuming();
    *t.m.left.lock().unwrap() = Some(Ok(std::time::Duration::ZERO));
    let due = Event::Report { agent: x.clone(), generation: g, report: agents::Report::Deadline { left: Ok(Some(std::time::Duration::ZERO)) } };
    t.handle(due.clone());
    // A start's acceptance may arrive while the machine still owes the kill.
    t.handle(Event::Report { agent: x.clone(), generation: g, report: agents::Report::Accepted { left: Ok(Some(std::time::Duration::ZERO)) } });
    t.handle(due);
    assert_eq!(t.m.out.lock().unwrap().iter().filter(|o| matches!(o, Out::Kill(a, n) if *a == x && *n == g)).count(), 1);
    t.no_failures();
}

#[test]
fn three_passes_before_a_report_give_each_order_once() {
    let (t, x, g) = resuming();
    for _ in 0..3 {
        t.handle(Event::Changed);
    }
    let reports = |matches: fn(&agents::Report) -> bool| t.queue.borrow().iter().filter(|e| {
        matches!(e, Event::Report { agent, generation, report } if *agent == x && *generation == g && matches(report))
    }).count();
    assert_eq!(reports(|r| matches!(r, agents::Report::Spawned(..))), 1);
    assert_eq!(reports(|r| matches!(r, agents::Report::Accepted { .. })), 1);
    t.restart_quiet();
    for _ in 0..3 {
        t.handle(Event::Look { agent: x.clone() });
    }
    assert_eq!(reports(|r| matches!(r, agents::Report::Observed { .. })), 1);
    t.no_failures();
}

#[test]
fn a_timer_already_asked_waits_for_its_report() {
    let (t, x, g) = resuming();
    let due = Event::LaunchDue { agent: x.clone(), generation: g };
    let count = || t.queue.borrow().iter().filter(|e| {
        matches!(e, Event::Report { agent, generation, report: agents::Report::Deadline { .. } } if *agent == x && *generation == g)
    }).count();
    t.handle(due.clone());
    t.handle(due.clone());
    assert_eq!(count(), 1);
    let report = t.run_to(|e| matches!(e, Event::Report { report: agents::Report::Deadline { .. }, .. }));
    t.handle(report);
    t.handle(due);
    assert_eq!(count(), 1);
    t.no_failures();
}

#[test]
fn a_lock_released_before_the_look_reports_is_still_seen() {
    let t = up();
    let x = t.x();
    t.cut(&x);
    t.m.shows.lock().unwrap().insert((x.clone(), 1), agents::Unknown::Held);
    let look = Event::Look { agent: x.clone() };
    t.handle(look.clone());
    // The lock's waiter can wake us before the machine queues its first answer.
    t.m.dead.lock().unwrap().insert((x.clone(), 1));
    t.handle(look);
    assert_eq!(t.queue.borrow().iter().filter(|e| matches!(e, Event::Report { agent, report: agents::Report::Observed { .. }, .. } if *agent == x)).count(), 1);
    t.run();
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    t.no_failures();
}

#[test]
fn x25_team_stopped_while_x2_cannot_write_its_close() {
    let (t, x, g) = resuming();
    let db = t.k.w.n.raw();
    db.execute("UPDATE team SET state='stopped' WHERE intent_id=?1", [t.crew.team.intent.as_str()]).unwrap();
    db.execute_batch("CREATE TRIGGER no_close BEFORE INSERT ON delivery WHEN NEW.kind='close' BEGIN SELECT RAISE(ABORT,'no close'); END").unwrap();
    t.handle(Event::Changed);
    assert!(!t.failures.borrow().is_empty(), "X2 could not write the close");
    let tokens: i64 = db.query_row("SELECT count(*) FROM token WHERE agent_id=?1 AND generation=?2", (x.as_str(), g), |r| r.get(0)).unwrap();
    let spawned = t.m.out.lock().unwrap().iter().filter(|o| matches!(o, Out::Spawn(a, n, _) if *a == x && *n == g)).count();
    assert_eq!((tokens, spawned), (0, 0), "X25's team check");
}

#[test]
fn a_lost_first_look_still_asks_for_the_launch_time_on_reopening() {
    let (t, x, g) = resuming();
    t.restart_quiet();
    let took_time = |e: &Event| matches!(e, Event::Report {
        agent, generation, report: agents::Report::Observed { left: Some(_), .. }
    } if *agent == x && *generation == g);
    assert!(t.queue.borrow().iter().any(took_time));
    t.queue.borrow_mut().retain(|e| !took_time(e));
    t.handle(Event::LinkOpened { machine: t.k.w.n.me.clone() });
    assert!(t.queue.borrow().iter().any(took_time), "the first answer was lost");
    t.no_failures();
}

#[test]
fn a_lost_start_order_is_looked_at_and_given_with_the_same_pair() {
    let (t, x, g) = resuming();
    t.handle(Event::Changed);
    let first = t.m.last_launch.lock().unwrap().take().unwrap();
    t.queue.borrow_mut().clear();
    t.handle(Event::LinkOpened { machine: t.k.w.n.me.clone() });
    assert!(t.queue.borrow().iter().any(|e| matches!(e, Event::Report {
        agent, generation, report: agents::Report::Observed { left: Some(_), .. }
    } if *agent == x && *generation == g)));
    t.handle(Event::Report { agent: x, generation: g, report: agents::Report::Observed {
        shows: agents::Observed::NotStarted, left: Some(Ok(None)),
    }});
    let repeated = t.m.last_launch.lock().unwrap().take().unwrap();
    assert_eq!(first.generation, repeated.generation);
    assert!(first.agent_token.expose() == repeated.agent_token.expose());
    assert!(first.sidecar_token.expose() == repeated.sidecar_token.expose());
    t.no_failures();
}

#[test]
fn a_dead_start_found_after_its_deadline_is_not_started_again() {
    let (t, x, g) = resuming();
    t.restart_quiet();
    t.handle(Event::Report { agent: x.clone(), generation: g, report: agents::Report::Observed {
        shows: agents::Observed::Dead, left: Some(Ok(Some(std::time::Duration::ZERO))),
    }});
    assert_eq!(t.agent(&x).generation, g);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    t.no_failures();
}

#[test]
fn a_spawn_failure_before_the_launch_tokens_exist_changes_nothing() {
    let (t, x, g) = resuming();
    let before = t.agent(&x);
    assert_eq!(before.state, AgentState::Starting);
    t.handle(Event::Report {
        agent: x.clone(), generation: g,
        report: agents::Report::Spawned(Err(agents::Fail::Failed("no child".into())), Default::default()),
    });
    assert_eq!(t.agent(&x), before);
    t.no_failures();
}

#[test]
fn a_spawn_failure_can_only_settle_its_own_machines_start() {
    let (t, x, g) = resuming();
    *t.m.spawn_error.lock().unwrap() = Some(agents::Fail::Failed("no child".into()));
    t.handle(Event::Changed);
    let failed = t.run_to(|e| matches!(e, Event::Report { agent, generation, report: agents::Report::Spawned(Err(_), _) }
        if agent == &x && *generation == g));
    let before = t.agent(&x);
    assert_eq!(before.state, AgentState::Starting);
    let other = workriver::projects::Here { me: node::mid(node::B) };
    let ag = agents::Agents { here: &other, ..t.ag() };
    let h = agents::Consumer::default().handle(&ag, failed.clone(), t.clock.get());
    assert!(h.failures.is_empty(), "{:?}", h.failures);
    assert_eq!(t.agent(&x), before);
    t.handle(failed);
    assert_eq!(t.agent(&x).start_error.as_deref(), Some("no child"));
    t.no_failures();
}

#[test]
fn a_spawn_failure_after_reopening_finds_the_order_in_the_row() {
    let (t, x, g) = resuming();
    t.handle(Event::Changed);
    t.restart_quiet();
    let failed = Event::Report {
        agent: x.clone(), generation: g,
        report: agents::Report::Spawned(Err(agents::Fail::Failed("no child".into())), Default::default()),
    };
    t.handle(failed.clone());
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.agent(&x).start_error.as_deref(), Some("no child"));
    t.handle(failed);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    t.no_failures();
}

#[test]
fn after_reopening_the_deadline_and_the_proof_of_death_can_arrive_separately() {
    let (t, x, g) = resuming();
    t.restart_quiet();
    let report = |report| t.handle(Event::Report { agent: x.clone(), generation: g, report });
    report(agents::Report::Deadline { left: Ok(Some(std::time::Duration::ZERO)) });
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    report(agents::Report::Observed { shows: agents::Observed::Dead, left: None });
    assert_eq!(t.agent(&x).generation, g);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    t.no_failures();
}

#[test]
fn only_a_result_stated_after_rebinding_can_prove_a_delivery_missing_from_a_copy() {
    use workriver::projects;
    for (restore, offline) in [(false, false), (true, true), (true, false)] {
        let t = up();
        let w = &t.k.w;
        let x = t.x();
        let db = w.n.raw();
        let copy = t.dir.path().join("copy");
        db.execute("VACUUM INTO ?1", [copy.to_str().unwrap()]).unwrap();
        let m = message(&t, "since the copy");
        started(&t, "h");
        t.cut(&x);
        let result = || t.line(&x, json!({"t": "output", "turn": "h", "text": "done"}));
        if offline { result(); }
        if restore {
            db.execute("ATTACH ?1 AS previous", [copy.to_str().unwrap()]).unwrap();
            // Put back the records changed since the copy, leaving the agent's file alone.
            for table in ["delivery", "message", "agent", "agent_position"] {
                db.execute_batch(&format!("DELETE FROM {table}; INSERT INTO {table} SELECT * FROM previous.{table};")).unwrap();
            }
        }
        t.published.borrow_mut().clear();
        t.begin();
        t.connect(&x);
        t.run();
        let conn = t.consumer.borrow().bound(&x).unwrap();
        assert_eq!(t.published.borrow().iter().any(|(a, f)| a == &x && matches!(f,
            p::FromDaemon::Give { deliveries } if deliveries.iter().any(|d| d.id == prompt_id(&t, &m)))), !restore);
        if !offline { result(); }
        t.line(&x, json!({"t":"ended","turn":"h","how":"completed"}));
        t.no_failures();
        assert_eq!(t.consumer.borrow().bound(&x), Some(conn));
        assert_eq!(t.agent(&x).state, AgentState::Idle);
        let write = projects::add_machine(w.n.b, &w.user, &node::mid(node::C), "more");
        if !restore || offline {
            write.unwrap();
            if !restore { assert_eq!(t.state(&m).0, State::Effect); }
        } else {
            let fault = write.unwrap_err();
            assert_eq!(fault.code(), "older.delivery");
            let reason = fault.to_string();
            assert!(reason.contains("older.delivery"), "{reason}");
            assert!(reason.contains("an agent on here holds a message this data does not have"), "{reason}");
            assert!(agents::remove_machine(w.n.b, &w.user, &w.n.me, &w.n.me).is_err());
            assert!(agents::remove_machine(w.n.b, &w.user, &w.n.me, &node::mid(node::B)).is_err());
            assert!(w.n.b.read(|v| projects::show_project(w.n.b, v, &w.user, &w.project)).is_ok());
        }
    }
}

fn pause_on_b(t: &T) {
    let w = &t.k.w;
    let id = &w.manager.id;
    w.n.raw().execute("UPDATE agent SET machine_id=?1 WHERE id=?2", [node::B, id.as_str()]).unwrap();
    let conn = t.consumer.borrow().bound(id).unwrap().0;
    t.handle(Event::Frame { conn, frame: ended(delivery::order_id(&ThingId::new()), p::EntryResult::Effect, None, None) });
    assert!(workriver::access::older(w.n.b).unwrap().contains("on b holds"));
}

fn lift(t: &T) {
    let w = &t.k.w;
    workriver::agents::remove_machine(w.n.b, &w.user, &w.n.me, &node::mid(node::B)).unwrap();
    t.run();
    t.no_failures();
}

/// The same machine's link fails at every opening, and each time the consumer begins again
/// before it is back: a beginning's pass finds nothing to do, which does not make the opening
/// done. Neither does another machine's opening; its own does.
#[test]
fn an_opening_that_fails_at_every_link_keeps_failing_through_the_beginnings_between() {
    let t = T::new();
    t.m.links.set([node::C, node::C].map(node::mid)).unwrap();
    let ms = std::time::Duration::from_millis;
    let mut d = real_daemon(&t, ms(20), ms(200));
    begun(&d, 1, Duration::from_secs(10), "the first beginning");
    let opened = |m: &str| d.put(Event::LinkOpened { machine: node::mid(m) });
    for n in 1..=u64::from(agents::failing::KEEPS) {
        assert_eq!(t.failing.since(SystemTime::now()), None);
        t.m.panic_connected.store(true, std::sync::atomic::Ordering::SeqCst);
        opened(node::B);
        begun(&d, n + 1, Duration::from_secs(10), "the consumer begins again");
    }
    // Each is handled before the pass after it. Two passes: a beginning is counted before the
    // pass it ends with, so the first one seen can be that.
    let handled = |m: &str| {
        opened(m);
        for _ in 0..2 {
            let passes = d.passes();
            d.changed();
            let until = std::time::Instant::now() + Duration::from_secs(10);
            while d.passes() == passes {
                assert!(std::time::Instant::now() < until, "no pass");
                std::thread::sleep(ms(1));
            }
        }
        t.failing.since(SystemTime::now())
    };
    assert!(handled(node::A).is_some(), "another machine's opening");
    assert_eq!(handled(node::B), None);
    d.stop().unwrap();
}

/// While paused, what a machine did is put back on purpose for the lift, however often it is
/// said again: nothing keeps failing.
#[test]
fn what_is_put_back_while_paused_does_not_keep_failing() {
    let t = up();
    manager_up(&t);
    pause_on_b(&t);
    let ms = std::time::Duration::from_millis;
    let mut d = real_daemon(&t, ms(20), ms(200));
    for _ in 0..agents::failing::KEEPS {
        d.put(Event::Swept(agents::Swept { of: None, action: agents::ActionId("s".into()), outcome: vec![], incomplete: vec![], superseded: false, failed: None }));
    }
    // Handled after them.
    poisoned(&d);
    begun(&d, 2, Duration::from_secs(10), "the poisoned frame");
    assert_eq!(t.failing.since(SystemTime::now()), None);
    d.stop().unwrap();
}

#[test]
fn pause_keeps_a_spawned_harness_not_yet_up_and_reads_its_first_state_at_the_lift() {
    let t = up();
    manager_up(&t);
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    t.defer_up.set(true);
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
    t.run();
    assert!(t.consumer.borrow().bound(&x).is_some());
    t.cut(&x);
    pause_on_b(&t);
    t.published.borrow_mut().clear();
    t.connect(&x);
    let conn = t.cars.borrow()[&x].conn.unwrap();
    t.run();
    t.harness_up(&x);
    assert!(!t.published.borrow().iter().any(|(id, _)| id == &x));
    assert_eq!(t.cars.borrow()[&x].conn, Some(conn));
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    assert!(t.consumer.borrow().bound(&x).is_none());
    // Admission on the data side is by the current connection. The
    // sidecar itself waits for the give before sending its reports.
    let head = Event::Frame { conn, frame: ToDaemon::Head { head: 0, background: None } };
    let handled = t.consumer.borrow_mut().handle(&t.ag(), head, t.clock.get());
    assert!(handled.failures.is_empty());
    t.after(handled);
    lift(&t);
    assert_eq!(t.consumer.borrow().bound(&x), Some((conn, 2)));
    finish_restart(&t);
    assert_eq!(t.agent(&x).state, AgentState::Idle);
    assert_eq!(t.agent(&x).session.as_deref(), Some("s2"));
}

#[test]
fn pause_binds_a_running_harness_and_gives_what_is_owed_only_at_the_lift() {
    let t = up();
    manager_up(&t);
    let x = t.x();
    t.cut(&x);
    let m = t.post(t.lead(), &x, "owed");
    pause_on_b(&t);
    t.published.borrow_mut().clear();
    t.connect(&x);
    t.run();
    let bound = t.consumer.borrow().bound(&x).unwrap();
    let frames = || t.published.borrow().iter().filter(|(id, _)| id == &x).map(|(_, f)| f.clone()).collect::<Vec<_>>();
    assert!(matches!(&frames()[..], [p::FromDaemon::Give { deliveries }, p::FromDaemon::Events { .. }, p::FromDaemon::Recorded { .. }] if deliveries.is_empty()));
    t.handle(Event::Give { thing: m.clone(), agent: x.clone() });
    t.run();
    assert_eq!(t.state(&m).0, State::Waiting);
    lift(&t);
    assert_eq!(t.consumer.borrow().bound(&x), Some(bound));
    assert_eq!(t.state(&m).0, State::Begun);
    assert_eq!(t.rig(&x, |r| r.prompt_writes(&prompt_id(&t, &m))), 1);
    assert_eq!(frames().iter().filter(|f| matches!(f, p::FromDaemon::Events { .. })).count(), 1);
}

#[test]
fn two_links_one_cut_lifting_the_pause_gives_both_links_their_own_work() {
    let t = up();
    manager_up(&t);
    let x = t.x();
    t.cut(&x);
    let m = t.post(t.lead(), &x, "owed");
    pause_on_b(&t);
    t.connect(&x);
    t.run();
    let bound = t.consumer.borrow().bound(&x).unwrap();
    assert_eq!(t.state(&m).0, State::Waiting);
    // Model the data service on C. The entire running team belongs to A.
    let w = &t.k.w;
    t.m.links.set([node::A, node::C].map(node::mid)).unwrap();
    let here = workriver::projects::Here { me: node::mid(node::C) };
    let ag = agents::Agents { here: &here, ..t.ag() };
    workriver::agents::remove_machine(w.n.b, &w.user, &here.me, &node::mid(node::B)).unwrap();
    let handled = t.consumer.borrow_mut().handle(&ag, Event::Changed, t.clock.get());
    assert!(handled.failures.is_empty(), "{:?}", handled.failures);
    t.after(handled);
    t.run();
    t.no_failures();
    assert_eq!(t.consumer.borrow().bound(&x), Some(bound));
    assert_eq!(t.state(&m).0, State::Begun);
    assert_eq!(t.rig(&x, |r| r.prompt_writes(&prompt_id(&t, &m))), 1);
}

#[test]
fn pause_cannot_be_renewed_by_a_late_entry_from_a_removed_machine() {
    let t = up();
    let id = manager_up(&t);
    let conn = t.consumer.borrow().bound(&id).unwrap().0;
    pause_on_b(&t);
    lift(&t);
    t.handle(Event::Frame { conn, frame: ended(delivery::order_id(&ThingId::new()), p::EntryResult::Effect, None, None) });
    t.no_failures();
    assert!(workriver::access::older(t.k.w.n.b).is_none());
}

/// `x` runs on B from here on, still bound: what B sent for it is on its way.
fn on_b(t: &T) {
    let id = t.x();
    t.k.w.n.raw().execute("UPDATE agent SET machine_id=?1 WHERE id=?2", [node::B, id.as_str()]).unwrap();
}

/// The first race: what B reported was queued before its removal and is handled after it.
/// An entry of a delivery, a state of the agent, and the end of the user's sweep.
#[test]
fn remove_races_a_report_queued_before() {
    let t = up();
    let w = &t.k.w;
    let m = message(&t, "one");
    let s = node::world::sweep(w, &node::mid(node::B));
    t.m.links.set([node::A, node::B].map(node::mid)).unwrap();
    t.handle(Event::LinkOpened { machine: node::mid(node::B) });
    t.carry_out();
    let action = workriver::inputs::order(&s.id);
    assert!(t.sweeps.borrow().iter().any(|(a, _)| *a == action), "the sweep was asked of B");
    on_b(&t);
    let conn = t.consumer.borrow().bound(&t.x()).unwrap().0;
    let queued = [
        Event::Frame { conn, frame: ended(t.row(&m).action(), p::EntryResult::Effect, None, None) },
        Event::Frame { conn, frame: ToDaemon::TurnEnded { seq: 1000, turn: 9, how: p::TurnHow::Finished, why: None } },
        Event::Swept(agents::Swept { of: None, action, outcome: vec![], incomplete: vec![], superseded: false, failed: None }),
    ];
    workriver::agents::remove_machine(w.n.b, &w.user, &w.n.me, &node::mid(node::B)).unwrap();
    let rows = || {
        let raw = w.n.raw();
        let one = |sql: &str| raw.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
        [one("SELECT group_concat(thing_id||state||updated_at) FROM delivery"),
         one("SELECT group_concat(agent_id||generation||seq) FROM agent_position"),
         one("SELECT group_concat(id||state||turn||updated_at) FROM agent"),
         one("SELECT progress||ifnull(result,'-') FROM sweep")]
    };
    let before = rows();
    for e in queued {
        t.handle(e);
        assert_eq!(rows(), before);
    }
    assert_eq!(t.state(&m).0, State::Begun, "no answer is made up");
}

/// The second race: what is worked out for B after the commit is nothing.
#[test]
fn remove_races_work_computed_after() {
    let t = up();
    let w = &t.k.w;
    message(&t, "one");
    let waits = t.post(t.lead(), &t.x(), "two");
    node::world::sweep(w, &node::mid(node::B));
    on_b(&t);
    // Keep the old snapshot after W7, including across the consumer restart.
    t.m.links.set([node::A, node::B].map(node::mid)).unwrap();
    let opened = || Event::LinkOpened { machine: node::mid(node::B) };
    let given = || {
        t.published.borrow_mut().clear();
        t.sweeps.borrow_mut().clear();
        t.handle(opened());
        t.handle(Event::Give { thing: waits.clone(), agent: t.x() });
        t.carry_out();
        let gives = t.published.borrow().iter().filter(|(a, f)| a == &t.x()
            && matches!(f, p::FromDaemon::Give { deliveries } if !deliveries.is_empty())).count();
        (gives, t.sweeps.borrow().len())
    };
    assert_eq!(given(), (1, 1), "before: both are B's work");
    workriver::agents::remove_machine(w.n.b, &w.user, &w.n.me, &node::mid(node::B)).unwrap();
    // Then a consumer begun now has asked for nothing yet: only the records hold it back.
    assert_eq!(given(), (0, 0), "after");
    t.begin();
    assert_eq!(given(), (0, 0), "after a restart of the service");
    assert_eq!(t.state(&waits).0, State::Waiting, "kept as it was");
}

#[test]
fn pause_holds_the_first_give_and_the_background_close_until_the_lift() {
    let t = T::new();
    manager_up(&t);
    let x = t.x();
    pause_on_b(&t);
    t.sidecar(&x, 1);
    t.k.w.n.raw().execute("UPDATE team SET state='stopped' WHERE intent_id=?1", [t.crew.team.intent.as_str()]).unwrap();
    t.handle(Event::Changed);
    t.run();
    t.no_failures();
    assert!(closes_by(&t, &x).is_empty());
    assert!(!t.published.borrow().iter().any(|(id, _)| id == &x));
    let refused = t.ag().resume(&t.crew.team.tl, &x).unwrap_err();
    assert_eq!(refused.code(), "older.delivery");
    assert!(refused.to_string().contains("on b holds"));
    lift(&t);
    assert_eq!(closes_by(&t, &x), vec!["workriver"]);
    assert_eq!(t.agent(&x).state, AgentState::Closed);
}

#[test]
fn pause_does_not_use_up_a_bound_launch_deadline() {
    let t = up();
    manager_up(&t);
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    t.defer_up.set(true);
    let g = t.ag().resume(&t.crew.team.tl, &x).unwrap();
    t.run();
    assert_eq!(t.consumer.borrow().bound(&x).unwrap().1, g);
    pause_on_b(&t);
    t.handle(Event::LaunchDue { agent: x.clone(), generation: g });
    t.run();
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    *t.m.left.lock().unwrap() = Some(Ok(std::time::Duration::ZERO));
    let w = &t.k.w;
    workriver::agents::remove_machine(w.n.b, &w.user, &w.n.me, &node::mid(node::B)).unwrap();
    let result = t.run_to(|e| matches!(e, Event::Report { agent, generation, report: agents::Report::Killed(..) }
        if agent == &x && *generation == g));
    t.handle(result);
    // The machine sent the signal. Only the exit proves the death.
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    t.kill(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    t.no_failures();
}

#[test]
fn world_directory_goes_with_the_consumer() {
    let path = {
        let t = T::new();
        let path = t.k.w.n.data.clone();
        assert!(path.join("workriver.sqlite").is_file());
        path
    };
    assert!(!path.exists(), "the consumer left its world behind");
}

fn finish_restart(t: &T) {
    let x = t.x();
    let notices = t.k.w.n.restarts(&x);
    assert_eq!(notices.len(), 1);
    assert_eq!(written(t), [prompt_id(t, &thing(&notices[0].id))]);
    t.turn_done(&x, "restart");
}

fn restart_hello(t: &T) -> Event {
    t.run_to(|e| matches!(e, Event::Connected { agent, generation, .. } if agent == &t.x() && *generation > 1))
}

#[test]
fn restart_once() {
    let (t, x, g) = resuming();
    assert!(t.k.w.n.restarts(&x).is_empty());
    *t.m.spawn_error.lock().unwrap() = Some(agents::Fail::Failed("no child".into()));
    t.run();
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), g + 1);
    let e = restart_hello(&t);
    let Event::Connected { hello, .. } = &e else { unreachable!() };
    let old = t.position(&x);
    t.handle(Event::Connected { conn: agents::Conn(9400), agent: x.clone(), generation: g, hello: hello.clone() });
    assert_eq!(t.position(&x), old);
    assert!(t.k.w.n.restarts(&x).is_empty(), "neither a failed spawn nor a stale hello");
    t.handle(e);
    assert_eq!(t.position(&x), Some((g + 1, 0)));
    let first = t.k.w.n.restarts(&x);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].author, "system");
    assert_eq!(first[0].intent.as_ref(), Some(&t.crew.team.intent));
    assert!(first[0].root.is_none());
    assert_eq!(t.state(&thing(&first[0].id)).0, State::Waiting);
    // No frame has arrived. A reconnect must remember even a position of zero.
    let conn = agents::Conn(9401);
    hello_again(&t, &x, conn, 0, None);
    assert_eq!(t.consumer.borrow().bound(&x), Some((conn, g + 1)));
    assert_eq!(t.k.w.n.restarts(&x), first);
    t.handle(Event::Frame { conn, frame: ToDaemon::Compacted { seq: 12 } });
    hello_again(&t, &x, agents::Conn(9402), 11, None);
    assert_eq!(t.consumer.borrow().bound(&x).unwrap().0, conn);
    hello_again(&t, &x, agents::Conn(9403), 12, None);
    assert_eq!(t.consumer.borrow().bound(&x).unwrap().0, agents::Conn(9403));
    assert_eq!(t.position(&x), Some((g + 1, 12)));
    assert_eq!(t.k.w.n.restarts(&x), first);
    t.no_failures();
}

#[test]
fn restart_once_rolls_back_with_delivery() {
    let (t, x, _) = resuming();
    let e = restart_hello(&t);
    let old = t.position(&x);
    let sql = t.k.w.n.raw();
    sql.execute_batch("CREATE TRIGGER fail_notice BEFORE INSERT ON delivery
        BEGIN SELECT RAISE(ABORT,'cannot deliver'); END").unwrap();
    t.handle(e.clone());
    assert!(t.failures.take().iter().any(|s| s.contains("cannot deliver")));
    assert!(t.consumer.borrow().bound(&x).is_none());
    assert_eq!(t.position(&x), old);
    assert!(t.k.w.n.restarts(&x).is_empty());
    sql.execute_batch("DROP TRIGGER fail_notice").unwrap();
    t.handle(e);
    assert_eq!(t.k.w.n.restarts(&x).len(), 1);
    t.no_failures();
}

fn written(t: &T) -> Vec<String> {
    t.rig(&t.x(), |r| r.written.iter().filter(|(v, _)| v["t"] == "prompt")
        .map(|(v, _)| v["id"].as_str().unwrap().into()).collect())
}

/// A launch can fail after its hello. Its notice stays and the next start gets its own (sidecar.md 9).
#[test]
fn restart_notice_waits_when_the_launch_fails_after_up() {
    let (t, x, g) = resuming();
    t.defer_up.set(true);
    t.run();
    let [notice]: [_; 1] = t.k.w.n.restarts(&x).try_into().expect("one restart notice");
    let id = prompt_id(&t, &thing(&notice.id));
    // The harness is up, but the sidecar ends before the daemon sees it: no message was begun.
    let child = {
        let mut cars = t.cars.borrow_mut();
        let car = cars.get_mut(&x).unwrap();
        car.r.harness(json!({"t":"up", "session":"s2"}));
        car.child.take().unwrap()
    };
    assert_eq!(t.rig(&x, |r| r.kept(&id)), Some(("todo".into(), None, None)));
    assert!(written(&t).is_empty());
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    let why = "the sidecar exited before reporting up";
    t.tell(Event::ChildExited { agent: x.clone(), generation: g, child, error: Some(why.into()) });
    t.kill(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.agent(&x).start_error.as_deref(), Some(why));
    let failed = format!("Agent {x} could not start.");
    assert_eq!(t.k.w.n.posted("agent").iter().filter(|m| m.text == failed).count(), 1);

    t.defer_up.set(false);
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), g + 1);
    t.run();
    let [old, new]: [_; 2] = t.k.w.n.restarts(&x).try_into().expect("two restart notices");
    assert_eq!(old, notice);
    let new = thing(&new.id);
    assert_eq!(t.state(&thing(&old.id)).0, State::Begun);
    assert_eq!(t.state(&new).0, State::Waiting);
    assert_eq!(written(&t), [id]);
    t.no_failures();
}

#[test]
fn restart_backlog() {
    let t = up();
    let x = t.x();
    let begun = message(&t, "already begun");
    let later = t.post(t.lead(), &x, "later");
    let user = t.post(Who::Human, &x, "earlier user");
    t.kill(&x);
    t.defer_up.set(true);
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
    t.run();
    assert_eq!(t.agent(&x).state, AgentState::Starting);
    assert_eq!(t.k.w.n.restarts(&x).len(), 1);
    assert!(written(&t).is_empty());
    t.kill(&x);
    t.defer_up.set(false);
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 3);
    t.run();
    let both = t.k.w.n.restarts(&x);
    assert_eq!(both.len(), 2);
    let order = [user, thing(&both[0].id), thing(&both[1].id), later];
    t.restart(); // a repeated give, including the prompt already begun
    for (i, m) in order.iter().enumerate() {
        assert_eq!(written(&t).last(), Some(&prompt_id(&t, m)));
        t.turn_done(&x, &format!("turn{i}"));
    }
    assert_eq!(written(&t), order.map(|m| prompt_id(&t, &m)));
    assert_eq!(t.writes.borrow()[&prompt_id(&t, &begun)], 1);
    assert_eq!(t.k.w.n.restarts(&x), both);
    t.no_failures();
}

#[test]
fn restart_backlog_close_goes_first() {
    let (t, x, g) = resuming();
    let hello = restart_hello(&t);
    t.ag().close(&t.k.w.user, &x, g).unwrap();
    t.handle(hello);
    t.run();
    assert_eq!(t.k.w.n.restarts(&x).len(), 1);
    assert_eq!(t.agent(&x).state, AgentState::Closed);
    assert!(written(&t).is_empty());
    t.no_failures();
}

/// Simulate an id source restarted after a clock step back. The source is
/// process-wide, so each caller runs alone. The writer still assigns 1 then 2.
fn two_doing(t: &T) -> [workriver::ids::TaskId; 2] {
    use std::time::{Duration, UNIX_EPOCH};
    use workriver_unit::seeded;

    let w = &t.k.w;
    let team = &t.crew.team;
    let worker = w.n.caller_of(&t.crew.x);
    let ids = [2, 1].map(|seconds| {
        seeded::start(1, UNIX_EPOCH + Duration::from_secs(seconds));
        let task = w.task(team, workriver::work::Kind::Implement, None);
        seeded::stop();
        t.work.assign(&team.tl, &task, &t.x()).unwrap();
        t.work.start_task(&worker, &task).unwrap();
        task
    });
    assert!(ids[0].as_str() > ids[1].as_str());
    ids
}

#[test]
fn two_doing_tasks_use_the_lower_number_for_messages_needs_and_restart() {
    if alone::in_parent() { return }
    let t = up();
    let [first, _] = two_doing(&t);
    let w = &t.k.w;
    let x = t.x();
    let root = w.n.posted("task_made").into_iter().find(|m| m.record.as_deref() == Some(first.as_str())).unwrap().id;
    let agent = t.agent(&x);
    let (place, _) = w.n.b.read(|v| agents::place_for(w.n.b, v, &agent)).unwrap();
    w.n.ask(&x, 1);
    let needs = w.n.b.read(|v| workriver::views::needs::needs(w.n.b, v, w.n.chat, &w.user, 50)).unwrap();
    let task = needs.approvals[0].task.as_ref().unwrap();
    t.kill(&x);
    t.ag().resume(&t.crew.team.tl, &x).unwrap();
    t.run();
    t.no_failures();
    let restart = &w.n.restarts(&x)[0];
    assert_eq!((place.root.as_ref(), &task.0, restart.root.as_ref()), (Some(&root), &first, Some(&root)));
}

#[test]
fn two_doing_tasks_both_get_reminders_in_number_order() {
    if alone::in_parent() { return }
    let t = up();
    let tasks = two_doing(&t);
    let x = t.x();
    answers(&t, &x);
    answers(&t, &x);
    idle_for(&t, &x, agents::FIRST_REMINDER + PAST);
    pass_reminding(&t);
    assert_eq!(reminded(&t), tasks.map(|id| (id.to_string(), "task".into(), 1)));
}

#[test]
fn restart_once_prefers_doing_then_assigned() {
    for doing in [false, true] {
        let t = up();
        let w = &t.k.w;
        let x = t.x();
        let team = &t.crew.team;
        let assign = || {
            let task = w.task(team, workriver::work::Kind::Implement, None);
            t.work.assign(&team.tl, &task, &x).unwrap();
            task
        };
        let first = assign();
        let expected = if doing {
            let second = assign();
            t.work.start_task(&w.n.caller_of(&t.crew.x), &second).unwrap();
            second
        } else { first };
        let root = w.n.posted("task_made").into_iter().find(|m| m.record.as_deref() == Some(expected.as_str())).unwrap().id;
        t.kill(&x);
        t.ag().resume(&team.tl, &x).unwrap();
        t.run();
        assert_eq!(t.k.w.n.restarts(&x)[0].root.as_ref(), Some(&root));
        t.no_failures();
    }
}

#[test]
fn guide_after_upgrade() {
    use workriver_sidecar::testing::{self, Rig};
    let (t, x, g) = resuming();
    t.send(t.lead(), Recipient::Agent(x.clone()), "next");
    t.hold.set(true);
    t.run();
    let held = t.held.borrow();
    let (_, batch) = held.iter().find(|(a, _)| a == &x).unwrap();
    // Give the actual first batch to a resumed session without a recorded guide.
    let path = t.dir.path().join("upgrade.sqlite");
    let mut launch = testing::launch(g, &path, "ws://127.0.0.1:1/api/sidecar", t.dir.path());
    launch.resume = Some("s1".into());
    launch.guide = Some(workriver_sidecar::launch::Guide { hash: "v2".into(), text: "new guide".into() });
    let mut r = Rig::launched(&path, launch, Default::default());
    r.records = true;
    r.step(Input::Connected);
    r.frame(batch.clone());
    r.frame(p::FromDaemon::Events { after: 0 });
    r.step(Input::Spawned { pid: 1, start: Some(1), pgid: 1, sid: 1, boot: Some("b".into()) });
    r.harness(json!({"t":"up","session":"s1"}));
    let first = &r.written.last().unwrap().0;
    assert!(first["text"].as_str().unwrap().contains(RESTART));
    assert_eq!(first["guide"], "new guide");
    r.harness(json!({"t":"refused","id":first["id"],"error":"no"}));
    let next = &r.written.last().unwrap().0;
    assert!(next["text"].as_str().unwrap().contains("next"));
    assert_eq!(next["guide"], "new guide");
}

#[test]
fn restart_once_places_for_roles() {
    use workriver::work::{Kind, NewTask};
    let t = up();
    let w = &t.k.w;
    let team = &t.crew.team;
    let manager = manager_up(&t);
    t.kill(&manager);
    waited(&t, &manager, PAST);
    let notices = t.k.w.n.restarts(&manager);
    assert_eq!(notices.len(), 1);
    assert!(notices[0].intent.is_none() && notices[0].root.is_none());
    let task = w.task(team, Kind::Implement, None);
    t.work.start_task(&team.tl, &task).unwrap();
    let lead = &team.lead.id;
    t.sidecar(lead, 1);
    t.run();
    t.kill(lead);
    waited(&t, lead, PAST);
    let notices = t.k.w.n.restarts(lead);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].intent.as_ref(), Some(&team.intent));
    assert!(notices[0].root.is_none());
    t.no_failures();

    let t = up();
    let w = &t.k.w;
    let team = &t.crew.team;
    let done = w.delivered(team, Kind::Implement, None, &t.x(), &w.n.caller_of(&t.crew.x), None);
    let review = t.work.add_task(&team.tl, &team.intent, &NewTask {
        blind: true, reviews: Some(done), ..w.new_task(team, Kind::Review, "review")
    }).unwrap();
    let (blind, _) = w.blind_worker(team, &review, &node::world::model("codex", None));
    t.sidecar(&blind.id, 1);
    t.run();
    t.kill(&blind.id);
    t.ag().resume(&team.tl, &blind.id).unwrap();
    t.run();
    let root = w.n.posted("task_made").into_iter().find(|m| m.record.as_deref() == Some(review.as_str())).unwrap().id;
    assert_eq!(t.k.w.n.restarts(&blind.id)[0].root.as_ref(), Some(&root));
    t.no_failures();
}

#[test]
fn restart_once_keeps_a_delivered_blind_reviewer_in_its_thread() {
    use workriver::work::{Kind, NewTask};
    let t = up();
    let w = &t.k.w;
    let team = &t.crew.team;
    let done = w.delivered(team, Kind::Implement, None, &t.x(), &w.n.caller_of(&t.crew.x), None);
    let review = t.work.add_task(&team.tl, &team.intent, &NewTask {
        blind: true, reviews: Some(done), ..w.new_task(team, Kind::Review, "review")
    }).unwrap();
    let (blind, c) = w.blind_worker(team, &review, &node::world::model("codex", None));
    // Delivered, it holds no task: only the blind guard keeps it in its thread.
    t.work.start_task(&c, &review).unwrap();
    t.work.deliver(&c, &review, &workriver::work::Delivery { outputs: vec!["done".into()], findings: Vec::new(), reviewed_sha: Some(node::world::sha("abc1234")) }).unwrap();
    t.sidecar(&blind.id, 1);
    t.run();
    t.kill(&blind.id);
    t.ag().resume(&team.tl, &blind.id).unwrap();
    t.run();
    let root = w.n.posted("task_made").into_iter().find(|m| m.record.as_deref() == Some(review.as_str())).unwrap().id;
    assert_eq!(t.k.w.n.restarts(&blind.id)[0].root.as_ref(), Some(&root));
    t.no_failures();
}

#[test]
fn missing_program_report_after_reconfirmation_keeps_the_new_path() {
    let (t, x, _) = resuming();
    *t.m.spawn_error.lock().unwrap() = Some(agents::Fail::Harness(agents::HarnessError::CannotRun));
    let failed = t.run_to(|e| matches!(e, Event::Report { report: agents::Report::Spawned(Err(_), _), .. }));
    let launch = t.m.last_launch.lock().unwrap().take().unwrap();
    assert_eq!(launch.agent, x);
    assert_eq!(launch.harness_path.as_deref(), Some("/bin/echo"));
    let w = &t.k.w;
    let (db, me) = (w.n.b, &w.n.me);
    let rows = || db.read(|v| agents::harnesses(db, v, &w.user, me)).unwrap();
    let new = agents::Detected { harness: launch.harness, path: "/bin/sh".into(), version: Some("2.0".into()), models: None };
    agents::record_harnesses(db, me, &[new]).unwrap();
    let confirmed = rows();
    t.handle(failed);
    t.no_failures();
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(rows(), confirmed);
    assert_eq!(t.agent(&x).harness_error, Some(agents::HarnessError::CannotRun));
    t.ag().resume(&t.crew.team.tl, &x).unwrap();
    let next = t.agent(&x);
    assert_eq!((next.start_error, next.harness_error), (None, None));
}

#[test]
fn remove_one_harness_after_handoff_keeps_the_launch_and_late_quota() {
    let (t, x, generation) = resuming();
    let w = &t.k.w;
    let (db, me) = (w.n.b, &w.n.me);
    t.handle(Event::Changed);
    let launch = t.m.last_launch.lock().unwrap().take().unwrap();
    assert_eq!((&launch.agent, launch.generation), (&x, generation));
    assert_eq!(launch.harness_path.as_deref(), Some("/bin/echo"));
    agents::remove_harness(db, &w.user, me, &launch.harness).unwrap();
    let visible = || db.read(|v| agents::harnesses(db, v, &w.user, me)).unwrap();
    assert!(visible().iter().all(|h| h.harness != launch.harness));
    t.run();
    t.no_failures();
    assert_eq!(t.agent(&x).state, AgentState::Working);
    finish_restart(&t);
    assert_eq!(t.agent(&x).state, AgentState::Idle);
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.handle(Event::Frame { conn, frame: ToDaemon::Unusable { seq: 100, reason: "quota".into(), text: None } });
    t.no_failures();
    assert_eq!(t.agent(&x).unusable_reason.as_deref(), Some("quota"));
    assert!(visible().iter().all(|h| h.harness != launch.harness));
    // The report still belongs to the row. Adding it again reveals it.
    w.installed(&[&launch.harness]);
    let again = visible().into_iter().find(|h| h.harness == launch.harness).unwrap();
    assert!(again.quota_seen_at.is_some());
}

#[test]
fn remove_one_harness_before_recovery_gives_no_path_to_the_next_start() {
    let (t, x, g) = resuming();
    let w = &t.k.w;
    let name = t.agent(&x).start.unwrap().harness;
    agents::remove_harness(w.n.b, &w.user, &w.n.me, &name).unwrap();
    t.handle(Event::Changed);
    let next = t.m.last_launch.lock().unwrap().take().unwrap();
    assert_eq!((next.agent, next.generation, next.harness), (x, g, name));
    assert_eq!(next.harness_path, None);
    t.no_failures();
}

// ---- a start recorded before its first message (sidecar.md 3.4, `recorded`) --------------

/// The first `state` of `a`'s start, off the queue and not handled: its harness is up, and
/// the row does not say so yet.
fn first_state(t: &T, a: &AgentId) -> Event {
    let e = t.run_to(|e| matches!(e, Event::Frame { conn, frame: ToDaemon::State { session: Some(_), .. } } if t.owners.borrow().get(conn) == Some(a)));
    assert_eq!(t.agent(a).state, AgentState::Starting);
    e
}

/// `a` claimed and not started yet, with a message that waits for it. `team`: its team too.
fn claimed(t: &T, a: &AgentId, team: bool) -> ThingId {
    let raw = t.k.w.n.raw();
    assert_eq!(raw.execute("UPDATE agent SET state='starting' WHERE id=?1", [a.as_str()]).unwrap(), 1);
    if team {
        assert_eq!(raw.execute("UPDATE team SET state='starting' WHERE intent_id=?1", [t.crew.team.intent.as_str()]).unwrap(), 1);
    }
    // The pair of tokens a claim issues with the row: without it nothing is launched.
    raw.execute("DELETE FROM token WHERE agent_id=?1", [a.as_str()]).unwrap();
    let generation = t.agent(a).generation;
    for bound in [workriver::access::Bound::Agent { agent: a.clone(), generation }, workriver::access::Bound::Sidecar { agent: a.clone(), generation }] {
        t.k.w.n.b.write(|u| workriver::access::issue(t.k.w.n.b, u, &bound)).unwrap();
    }
    let m = thing(&t.send(Who::Human, Recipient::Agent(a.clone()), "one"));
    t.tell(Event::Changed);
    m
}

fn prompts_of(t: &T, a: &AgentId, m: &ThingId) -> usize {
    t.rig(a, |r| r.prompt_writes(&delivery::prompt_id(m, &Recipient::Agent(a.clone()).code())))
}

/// Every message written to `a`'s harness: a role may have one that comes before ours.
fn any_prompt(t: &T, a: &AgentId) -> usize {
    t.rig(a, |r| r.written.iter().filter(|(v, _)| v["t"] == "prompt").count())
}

/// The `recorded` frames published to `a`.
fn recorded(t: &T, a: &AgentId) -> Vec<u64> {
    t.published.borrow().iter().filter_map(|(x, f)| match f { p::FromDaemon::Recorded { seq } if x == a => Some(*seq), _ => None }).collect()
}

/// One order for every kind of start: up, recorded, then the first message. A teamlead's
/// team works by the time the message is written, so its first command is taken.
#[test]
fn every_kind_of_agent_gets_its_first_message_after_its_start_is_recorded() {
    let t = T::new();
    let lead = t.crew.team.lead.id.clone();
    for (a, team) in [(lead, true), (t.k.w.manager.id.clone(), false), (t.x(), false)] {
        let role = t.agent(&a).role();
        claimed(&t, &a, team);
        let e = first_state(&t, &a);
        let Event::Frame { frame: ToDaemon::State { seq, .. }, .. } = &e else { unreachable!() };
        let seq = *seq;
        assert_eq!(any_prompt(&t, &a), 0, "{role:?}: written before the record");
        assert!(recorded(&t, &a).is_empty());
        t.handle(e);
        assert_eq!(t.agent(&a).state, AgentState::Idle, "{role:?}: the record");
        if team {
            let state: String = t.k.w.n.raw().query_row("SELECT state FROM team WHERE intent_id=?1", [t.crew.team.intent.as_str()], |r| r.get(0)).unwrap();
            assert_eq!(state, "working");
        }
        assert_eq!(any_prompt(&t, &a), 0, "{role:?}: the frame is still on its way");
        t.run();
        assert_eq!((recorded(&t, &a), any_prompt(&t, &a)), (vec![seq], 1), "{role:?}");
    }
    t.no_failures();
}

/// The data service ends between the record and its frame: it is said again at the next
/// binding, and the message goes once.
#[test]
fn a_data_service_restarted_before_it_said_recorded_lets_the_message_go_once() {
    let t = T::new();
    let x = t.x();
    let m = claimed(&t, &x, false);
    let e = first_state(&t, &x);
    t.handle(e);
    assert_eq!(t.agent(&x).state, AgentState::Idle);
    assert_eq!((recorded(&t, &x), any_prompt(&t, &x)), (vec![], 0), "the frame goes with the service");
    t.restart();
    assert_eq!(recorded(&t, &x).len(), 1, "said at the binding");
    assert_eq!((prompts_of(&t, &x, &m), t.state(&m).0), (1, State::Begun));
    t.no_failures();
}

/// The same lost frame, and a close written after the record, before a pause: the first `give`
/// of the pause cannot bring the close, so the record is not said again. It comes at the lift.
/// Red: the row still ran, `recorded` was said, and the message went ahead of the close.
#[test]
fn a_lost_record_is_not_said_again_while_a_close_is_owed() {
    let t = T::new();
    manager_up(&t);
    let x = t.x();
    let m = claimed(&t, &x, false);
    let e = first_state(&t, &x);
    t.handle(e);
    assert_eq!(t.agent(&x).state, AgentState::Idle, "recorded, and its frame is lost with the connection");
    t.cut(&x);
    t.order(&x, t.agent(&x).generation, Order::Close);
    pause_on_b(&t);
    for _ in 0..2 {
        t.connect(&x);
        t.run();
        assert!(t.consumer.borrow().bound(&x).is_some());
        assert_eq!((prompts_of(&t, &x, &m), recorded(&t, &x)), (0, vec![]));
        t.cut(&x);
    }
    t.connect(&x);
    lift(&t);
    assert_eq!((prompts_of(&t, &x, &m), t.state(&m).0), (0, State::Waiting));
    assert!(t.agent(&x).accounted(), "the close came at the lift");
}

/// The data service ends before the record: the `state` comes again and is recorded then.
#[test]
fn a_data_service_restarted_before_the_record_records_the_start_and_then_says_so() {
    let t = T::new();
    let x = t.x();
    let m = claimed(&t, &x, false);
    first_state(&t, &x);
    t.restart_quiet();
    let e = first_state(&t, &x);
    assert_eq!(prompts_of(&t, &x, &m), 0);
    t.handle(e);
    t.run();
    assert_eq!((recorded(&t, &x).len(), prompts_of(&t, &x, &m), t.state(&m).0), (1, 1, State::Begun));
    t.no_failures();
}

/// A start that ends after "up" and before its record: nothing says recorded, the message
/// stays to do, and the next start begins it after its own record.
#[test]
fn a_start_that_failed_before_its_record_leaves_the_message_for_the_next() {
    let t = T::new();
    let x = t.x();
    let m = claimed(&t, &x, false);
    first_state(&t, &x);
    t.kill(&x);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!((recorded(&t, &x).len(), prompts_of(&t, &x, &m), t.state(&m).0), (0, 0, State::Waiting));
    t.ag().resume(&t.crew.team.tl, &x).unwrap();
    let e = first_state(&t, &x);
    assert_eq!(prompts_of(&t, &x, &m), 0, "the next start is not recorded yet");
    t.handle(e);
    t.run();
    assert_eq!((prompts_of(&t, &x, &m), t.state(&m).0), (1, State::Begun));
}

/// A start whose close is owed is never completed (X11), so nothing says it is recorded.
#[test]
fn a_start_with_its_close_owed_is_not_said_recorded() {
    let t = T::new();
    let x = t.x();
    let m = claimed(&t, &x, false);
    let e = first_state(&t, &x);
    let g = t.agent(&x).generation;
    let close = delivery::New { order: Order::Close, thing: ThingId::new(), origin: delivery::Origin::Row, by: delivery::Sender::User, agent: x.clone(), generation: g };
    t.k.w.n.b.write(|u| t.d.write(u, &close)).unwrap();
    t.handle(e);
    assert!(!t.m.out.lock().unwrap().iter().any(|o| matches!(o, Out::Publish(_, p::FromDaemon::Recorded { .. }))));
    t.run();
    assert_eq!((prompts_of(&t, &x, &m), t.state(&m).0), (0, State::Waiting));
    assert!(t.agent(&x).accounted());
}

/// The same start, seen again while work is paused: the position is past its first `state`,
/// which was read and not acted on, and the first `give` cannot bring the close before the
/// lift. Nothing says the start is recorded, so nothing is written.
#[test]
fn a_position_past_a_start_not_recorded_begins_nothing_during_a_pause() {
    for replayed in [false, true] {
        let t = T::new();
        manager_up(&t);
        let x = t.x();
        let m = claimed(&t, &x, false);
        let e = first_state(&t, &x);
        let g = t.agent(&x).generation;
        // The close is written and has not reached the sidecar when its connection is cut.
        let close = delivery::New { order: Order::Close, thing: ThingId::new(), origin: delivery::Origin::Row, by: delivery::Sender::User, agent: x.clone(), generation: g };
        t.k.w.n.b.write(|u| t.d.write(u, &close)).unwrap();
        if !replayed {
            t.handle(e);
            assert!(t.position(&x).is_some_and(|p| p.1 > 0), "read, not acted on");
        }
        t.cut(&x);
        pause_on_b(&t);
        t.connect(&x);
        t.run();
        if replayed {
            assert!(t.position(&x).is_some_and(|p| p.1 > 0), "replayed during the pause");
            t.cut(&x);
            t.connect(&x);
            t.run();
        }
        assert_eq!(t.agent(&x).state, AgentState::Starting);
        assert_eq!((prompts_of(&t, &x, &m), recorded(&t, &x)), (0, vec![]), "replayed: {replayed}");
        lift(&t);
        assert_eq!((prompts_of(&t, &x, &m), t.state(&m).0), (0, State::Waiting));
        assert!(t.agent(&x).accounted(), "the close came at the lift");
    }
}

// ---- a hello of another protocol over the machine link (sidecar.md 3.2) ------------------

/// Refused, the connection ended, nothing of it acted on; the start fails with words that name
/// the side to update.
#[test]
fn a_hello_of_another_protocol_fails_the_start_and_says_what_to_update() {
    for (protocol, update) in [(p::PROTOCOL - 1, "Update workriver on here"), (p::PROTOCOL + 1, "Update workriver where the data service runs")] {
        let t = T::new();
        let x = t.x();
        let m = claimed(&t, &x, false);
        let e = t.run_to(|e| matches!(e, Event::Connected { agent, .. } if agent == &x));
        let Event::Connected { conn, generation, .. } = e else { unreachable!() };
        let before = t.position(&x);
        t.handle(Event::OtherProtocol { conn, agent: x.clone(), generation, protocol });
        {
            let out = t.m.out.lock().unwrap();
            assert!(matches!(&out[..], [Out::Publish(c, p::FromDaemon::Refused { reason }), Out::HangUp(d)] if c == &conn && d == &conn && reason == "protocol"), "{out:?}");
        }
        let a = t.agent(&x);
        assert_eq!(a.state, AgentState::Stopped);
        assert!(a.start_error.as_deref().is_some_and(|w| Cause::of(w).to_string().contains(update)), "{:?}", a.start_error);
        assert_eq!((t.position(&x), a.session), (before, None), "nothing of the hello is recorded");
        assert_eq!(t.consumer.borrow().bound(&x), None);
        assert_eq!(t.state(&m).0, State::Waiting);
    }
}

/// An agent that ran when one side was updated: its sidecar ends itself on the refusal, and
/// the reason stands beside the agent once it is stopped.
#[test]
fn a_running_agent_refused_for_its_protocol_keeps_the_reason() {
    let t = up();
    let x = t.x();
    t.cut(&x);
    t.handle(Event::OtherProtocol { conn: agents::Conn(9500), agent: x.clone(), generation: 1, protocol: p::PROTOCOL - 1 });
    t.kill(&x);
    let a = t.agent(&x);
    assert_eq!(a.state, AgentState::Stopped);
    assert_eq!(a.start_error.as_deref().map(Cause::of), Some(Cause::MachineOlder { machine: "here".into() }));
}

/// The same while another machine's word has paused work: what a sidecar's connection shows is
/// recorded through the pause, in one unit, and the reason is among it.
#[test]
fn a_refusal_for_its_protocol_is_recorded_during_a_pause() {
    for starting in [false, true] {
        let t = if starting { T::new() } else { up() };
        manager_up(&t);
        let x = t.x();
        if starting {
            claimed(&t, &x, false);
            t.run_to(|e| matches!(e, Event::Connected { agent, .. } if agent == &x));
        } else {
            t.cut(&x);
        }
        let g = t.agent(&x).generation;
        pause_on_b(&t);
        let other = |generation| t.handle(Event::OtherProtocol { conn: agents::Conn(9500), agent: x.clone(), generation, protocol: p::PROTOCOL - 1 });
        other(g + 1);
        assert_eq!(t.agent(&x).start_error, None, "of a start the row does not have");
        other(g);
        t.no_failures();
        let a = t.agent(&x);
        assert_eq!(a.state == AgentState::Stopped, starting);
        assert_eq!(a.start_error.as_deref().map(Cause::of), Some(Cause::MachineOlder { machine: "here".into() }), "starting: {starting}");
    }
}

/// The user's answer to a gate put before a task goes to the agent on it, in its queue while it is at
/// work. If that agent stops or is closed before it was given, or takes it and ends with nothing sure,
/// the teamlead is told of the answer and how to read it; if it is given it, of nothing.
#[test]
fn an_answer_its_agent_was_not_given_is_told_to_the_teamlead() {
    use workriver::work::{Kind, Verdict};
    let cases = ["given", "stopped", "closed", "stopped, then closed", "delivered, then closed", "closed, then given to another", "stopped, the teamlead closed", "closed, the teamlead closed", "not sure",
        "it could not start", "stopped, it had asked the user", "killed, the teamlead not started again"];
    for case in cases {
        let t = up();
        let x = t.x();
        let w = &t.k.w;
        let team = &t.crew.team;
        let lead = team.lead.id.clone();
        let xc = w.n.agent_caller(&t.crew.x, None);
        let task = w.task(team, Kind::Implement, None);
        w.work().assign(&team.tl, &task, &x).unwrap();
        w.work().start_task(&xc, &task).unwrap();
        t.run();
        let gate = w.work().add_task(&xc, &team.intent, &workriver::work::NewTask { blocks: Some(task.clone()), ..node::world::new_task_on(None, Kind::Gate, "sign in") }).unwrap();
        w.pass();
        if case.contains("the teamlead closed") {
            t.sidecar(&lead, 1);
            t.run();
            t.ag().close(&w.user, &lead, 1).unwrap();
            t.run();
            assert!(t.agent(&lead).accounted());
        }
        if case.contains("not started again") {
            comes_up(&t, &lead);
            w.n.raw().execute("UPDATE agent SET short_runs = 4 WHERE id = ?1", [lead.as_str()]).unwrap();
            exits(&t, &lead);
            assert_eq!(t.agent(&lead).not_started_again(), Some(5));
        }
        // The turn "assigned to you" began goes on, so what comes now waits.
        if case == "not sure" || case == "given" {
            t.turn_done(&x, "h1");
        } else {
            started(&t, "h1");
        }
        workriver::inputs::answer_gate(w.n.b, &w.work(), &w.user, &gate, Verdict::Problem("no account".into()), Ok(&[])).unwrap();
        t.run();
        let answer = w.n.posted("gate_answered").pop().unwrap();
        assert_eq!(answer.recipient.as_deref(), Some(x.as_str()), "{case}");
        let row = thing(&answer.id);
        assert_eq!(t.state(&row).0, if case == "not sure" || case == "given" { State::Begun } else { State::Waiting }, "{case}");
        let stop = || {
            let conn = t.consumer.borrow().bound(&x).unwrap().0;
            t.handle(Event::Frame { conn, frame: ToDaemon::Stopped { seq: 100, reason: None, no_session: false } });
            assert_eq!(t.agent(&x).state, AgentState::Stopped);
        };
        let close = || {
            t.ag().close(&w.user, &x, 1).unwrap();
            t.run();
            assert!(t.agent(&x).accounted(), "{case}");
        };
        match case {
            "given" => {
                started(&t, "h2");
                t.line(&x, json!({"t": "output", "turn": "h2", "text": "ok"}));
                t.line(&x, json!({"t": "ended", "turn": "h2", "how": "completed"}));
                assert_eq!(t.state(&row).0, State::Effect);
            }
            "not sure" => {
                let conn = t.consumer.borrow().bound(&x).unwrap().0;
                t.handle(Event::Frame { conn, frame: ended(t.row(&row).action(), p::EntryResult::Unknown, None, Some(2)) });
            }
            "stopped" | "stopped, the teamlead closed" => stop(),
            "it could not start" => {
                w.n.raw().execute("UPDATE agent SET state = 'starting', up_since = NULL WHERE id = ?1", [x.as_str()]).unwrap();
                stop();
                assert!(t.agent(&x).start_error.is_some());
            }
            "stopped, it had asked the user" => {
                w.n.ask_at(&x, 1, 7);
                stop();
            }
            "killed, the teamlead not started again" => t.kill(&x),
            "stopped, then closed" => {
                stop();
                t.kill(&x);
                close();
            }
            "delivered, then closed" => {
                w.work().deliver(&xc, &task, &node::world::note("done")).unwrap();
                close();
            }
            "closed, then given to another" => {
                close();
                w.work().assign(&team.tl, &task, &t.crew.y.id).unwrap();
            }
            _ => close(),
        }
        t.run();
        t.no_failures();
        let command = format!("`workriver output show {}`", answer.id);
        let told: Vec<_> = w.n.messages().into_iter().filter(|m| m.recipient.as_deref() == Some("teamlead") && m.text.contains(&command)).collect();
        let times = match case {
            "given" => 0,
            "stopped, then closed" => 2,
            _ => 1,
        };
        assert_eq!(told.len(), times, "{case}: {told:?}");
        assert!(told.iter().all(|m| m.text.contains(gate.as_str()) && m.text.contains(task.as_str())), "{case}: {told:?}");
        if case.contains("the teamlead closed") || case.contains("not started again") {
            // The user's decision stands: a closed teamlead is told of no stop. The answer waits for its next start.
            assert_eq!(told[0].text.contains("stopped"), case.contains("not started again"), "{case}: {told:?}");
            let kept = thing(&told[0].id);
            assert_eq!(t.state(&kept).0, State::Waiting);
            w.work().start_team_again(&w.user, &team.intent).unwrap();
            t.run();
            // What waited longer for it comes first.
            for n in 0..4 {
                if t.state(&kept).0 == State::Waiting {
                    t.turn_done(&lead, &format!("again{n}"));
                }
            }
            assert_eq!((t.agent(&lead).generation, t.state(&kept).0), (2, State::Begun), "{case}");
        }
    }
}

/// An agent that stopped with an answer in its queue is given it when it starts again.
#[test]
fn an_answer_waits_for_an_agent_that_starts_again() {
    use workriver::work::{Kind, Verdict};
    let t = up();
    let x = t.x();
    let w = &t.k.w;
    let team = &t.crew.team;
    let xc = w.n.agent_caller(&t.crew.x, None);
    let task = w.task(team, Kind::Implement, None);
    w.work().assign(&team.tl, &task, &x).unwrap();
    t.run();
    let gate = w.work().add_task(&xc, &team.intent, &workriver::work::NewTask { blocks: Some(task), ..node::world::new_task_on(None, Kind::Gate, "sign in") }).unwrap();
    w.pass();
    started(&t, "h1");
    workriver::inputs::answer_gate(w.n.b, &w.work(), &w.user, &gate, Verdict::Done(None), Ok(&[])).unwrap();
    t.run();
    let row = thing(&w.n.posted("gate_answered").pop().unwrap().id);
    t.kill(&x);
    t.run();
    assert_eq!((t.agent(&x).state, t.state(&row).0), (AgentState::Stopped, State::Waiting));
    // A new generation is claimed, as the teamlead's start of it would, and comes up.
    w.n.raw().execute("UPDATE agent SET generation = 2, state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.tell(Event::Changed);
    t.run();
    if t.state(&row).0 == State::Waiting {
        t.turn_done(&x, "restart");
    }
    assert_eq!(t.state(&row).0, State::Begun, "given to the new start");
    t.no_failures();
}

/// Its machine's service begins again while a teamlead starts under what W10 set: the start after
/// it is of the same, with the session only where the harness is the one it is of.
#[test]
fn a_changed_start_cut_short_by_its_machine_is_made_again_the_same() {
    for (harness, session) in [("codex", Some("old")), ("claude", None)] {
        let t = up_with_its_waits_held();
        let a = lead_of(&t);
        comes_up(&t, &a);
        ends_after(&t, &a, Duration::ZERO, Ends::Exits);
        t.k.w.n.raw().execute("UPDATE agent SET session='old' WHERE id=?1", [a.as_str()]).unwrap();
        t.k.w.work().set_lead(&t.k.w.user, &t.crew.team.intent, &node::world::model(harness, Some("second"))).unwrap();
        t.defer_up.set(true);
        start_again(&t, false).unwrap();
        t.tell(Event::Changed);
        t.run();
        assert_launch(&t, &a, 2, session);
        machine_begins_again(&t, &a);
        assert_launch(&t, &a, 3, session);
        let start = t.agent(&a).start.unwrap();
        assert_eq!((start.harness.as_str(), start.model.as_deref()), (harness, Some("second")));
        t.no_failures();
    }
}
