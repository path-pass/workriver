//! The daemon's consumer over the real delivery module, `agents`' rows and chat, with the
//! real sidecar core over a real file (the fake harness) in each sidecar's place: the frames
//! go both ways as the daemon's queue and its connections would carry them.
//!
//! A table with one case per row of delivery.md 5.1 that a frame drives (frame → entry →
//! row); one test per kind from its post to its end; the daemon's restart and a sidecar's
//! death in the middle; a held frame that waits for a record that is not there; a superseded connection.

mod node;

use node::daemon::*;


use node::deliver::thing;
use serde_json::json;
use workriver::access::Role;
use workriver::agents::{self, AgentState, Event};
use workriver::delivery::{self, Order, State, reason};
use workriver::ids::{AgentId, ThingId};
use workriver_chat::{Recipient, Who};
use workriver_sidecar::core::Input;
use workriver_sidecar::protocol::{self as p, Decoded, ToDaemon};
use workriver_unit::Backend;

// ---- frame → entry → row: one case per row of delivery.md 5.1 ------------------------------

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
    assert!(matches!(stopping, agents::Stopping::Waits(_)), "{stopping:?}");
    t.run();
    let s = t.k.w.n.b.read(|v| {
        let mut st = v.conn().prepare("SELECT thing_id FROM delivery WHERE kind = 'stop'").unwrap();
        let s: Vec<String> = st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        Ok::<_, workriver_unit::Fault>(s)
    });
    let s = ThingId::parse(&s.unwrap()[0]).unwrap();
    t.line(&t.x(), json!({"t": "interrupted", "turn": "h1"}));
    assert_eq!(t.state(&s).0, State::Effect, "the interrupt was written");
    t.line(&t.x(), json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    assert_eq!(t.state(&s).0, State::Effect);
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
        t.tell(Event::Frame { conn, frame: Decoded::Known(f) });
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
    t.tell(Event::Frame { conn: old, frame: Decoded::Known(ended(action, p::EntryResult::NotDone, Some(reason::REFUSED), None)) });
    t.run();
    assert_eq!(t.state(&m).0, State::Begun, "a frame of the old connection is no report");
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

#[test]
fn a_frame_whose_entry_waits_for_a_stream_is_held_with_those_after_it_until_the_store_changes() {
    let t = up();
    let y = t.crew.y.id.clone();
    let m = t.post(Who::Agent { id: y.clone(), role: Role::Worker }, &t.x(), "from y");
    assert_eq!(t.state(&m).0, State::Begun);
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
    assert_eq!(t.state(&m).0, State::Begun);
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
    assert_eq!(t.state(&m), (State::NotDone, Some(reason::REFUSED.to_string())));
    let after = t.agent(&t.x());
    assert_eq!((after.state, after.turn), (AgentState::Working, before.turn + 1), "the turn's end, then the next turn, in order");
    assert!(t.position(&t.x()).unwrap().1 > at.unwrap().1);
    t.no_failures();
}

// ---- no fence: a close arrived and not withdrawn is the keeper's own rows -------------------

/// The states of the close deliveries of `a`, in the order they arrived.
fn closes(t: &T, a: &AgentId) -> Vec<State> {
    let raw = t.k.w.n.raw();
    let mut st = raw.prepare("SELECT state FROM delivery WHERE kind = 'close' AND agent_id = ?1 ORDER BY no").unwrap();
    st.query_map([a.as_str()], |r| Ok(State::from_code(&r.get::<_, String>(0)?).unwrap())).unwrap().map(Result::unwrap).collect()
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
    assert!(r.iter().all(|(_, r)| r.as_ref().is_ok_and(|closed| !closed)), "{r:?}");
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
        let me = workriver::ids::MachineId::parse("0193a000-0000-7000-8000-0000000000ee").unwrap();
        There { here: workriver::projects::Here { me }, data: tempfile::TempDir::new().unwrap() }
    }

    fn ag<'a>(&'a self, t: &'a T) -> agents::Agents<'a, workriver_store::Sqlite> {
        agents::Agents { here: &self.here, data: self.data.path(), ..t.ag() }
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
    let claimed = |r: agents::Each<workriver::ids::ProjectId, Option<AgentId>>| r.into_iter().find(|(id, _)| id == &p).and_then(|(_, r)| r.unwrap());
    let m = claimed(t.ag().start_managers().unwrap()).expect("its row names this machine: its manager is claimed");
    assert_eq!(t.agent(&m).start.unwrap().dir, manager_dir(w.n.dir.path(), &p));
    // Closed by workriver, its close accounted for; then the user moves it.
    w.n.set_life(&m, "closed", false);
    let there = There::new();
    there.moved(&t, &m);
    assert_eq!(claimed(t.ag().start_managers().unwrap()), None, "the machine it left does not claim it");
    assert_eq!(t.agent(&m).generation, 1);
    assert_eq!(claimed(there.ag(&t).start_managers().unwrap()), Some(m.clone()), "the machine its row names claims it");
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
    w.n.raw().execute("UPDATE agent SET state = 'stopped' WHERE id = ?1", [m.as_str()]).unwrap();
    let there = There::new();
    there.moved(&t, &m);
    let recovered = |r: agents::Each<AgentId, bool>| r.into_iter().find(|(id, _)| id == &m).map(|(_, r)| r.unwrap());
    assert_eq!(recovered(t.ag().recover().unwrap()), None, "the machine it left does not hold it");
    assert_eq!(recovered(there.ag(&t).recover().unwrap()), Some(true), "the machine its row names starts it again");
    let row = t.agent(&m);
    assert_eq!((row.generation, row.machine.as_ref()), (2, Some(&there.here.me)));
    assert_eq!(row.start.unwrap().dir, manager_dir(there.data.path(), &w.project), "derived on the machine that starts it");
}

/// X1 after X10, by order in time on one store: the user's start again of a working team's
/// stopped teamlead is accepted (W13); X10's recovery claims the teamlead's next generation in
/// its own unit; X1 comes after and meets the teamlead starting with `start_try` above
/// `tried`. It takes `tried` up and claims nothing again: one generation for the one request,
/// and the team is off the start list.
#[test]
fn x1_after_x10_claimed_the_teamlead_takes_tried_up_and_claims_nothing_again() {
    let t = up();
    let w = &t.k.w;
    let (intent, lead) = (t.crew.team.intent.clone(), t.crew.team.lead.id.clone());
    w.n.set_life(&lead, "stopped", false);
    assert_eq!(w.work().start_team_again(&w.user, &intent).unwrap(), 1);
    let recovered = t.ag().recover().unwrap().into_iter().find(|(id, _)| id == &lead).map(|(_, r)| r.unwrap());
    assert_eq!(recovered, Some(true), "X10 claims the teamlead's next generation");
    assert_eq!(w.n.teamleads(&intent), vec![(lead.clone(), 2, workriver::work::Life::Starting)]);
    let team = |w: &node::world::World| {
        let user = w.n.user_of();
        w.n.b.read(|v| workriver::work::show_team(w.n.b, v, &user, &intent)).unwrap().unwrap()
    };
    assert_eq!(team(w).tried, 0, "the request is not taken up yet");
    assert_eq!(w.work().start_team(&intent).unwrap(), None, "no second claim");
    assert_eq!(w.n.teamleads(&intent), vec![(lead.clone(), 2, workriver::work::Life::Starting)], "one generation for the one request");
    assert_eq!((team(w).state, team(w).tried), (workriver::work::TeamState::Working, 1), "the request is taken up");
    assert_eq!(w.work().start_team(&intent).unwrap(), None, "off the start list");
    assert_eq!(w.n.teamleads(&intent), vec![(lead, 2, workriver::work::Life::Starting)]);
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
    let _ = t.ag().stop_managers(true).unwrap();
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
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Changed);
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
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Frame { conn, frame: Decoded::Known(ended(t.row(&m).action(), p::EntryResult::Effect, None, Some(1))) });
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
    let stopping = t.ag().stop_turn(&t.crew.team.tl, &x, 1, 1).unwrap();
    assert!(matches!(stopping, agents::Stopping::Waits(_)), "a lost connection is no end of the turn: {stopping:?}");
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
    let stopping = t.ag().stop_turn(&t.crew.team.tl, &x, 1, 1).unwrap();
    assert!(matches!(stopping, agents::Stopping::Waits(_)), "a stop is written and the sidecar ends it: {stopping:?}");
    assert_eq!(t.agent(&x).ended_turn, Some(1), "the row keeps that turn's end");
}

// ---- the agent closed is one event however it came about ----------------------------------

// ---- hello: the protocol first; what it states of the harness taken --------------------------------------------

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
        matches!(published.as_slice(), [Out::Publish(_, p::FromDaemon::Refused { reason })] if reason == "protocol"),
        "one refusal and nothing else: {published:?}"
    );
    assert!(out.iter().any(|o| matches!(o, Out::HangUp(c) if *c == conn)), "then the connection is closed");
    assert!(t.consumer.borrow().bound(&x).is_none(), "nothing is bound");
    assert_eq!(t.agent(&x).state, AgentState::Lost, "the row is what the observation says, not what the hello says");
    assert_eq!(t.state(&m).0, State::Waiting, "nothing is handed");
}

#[test]
fn a_hello_that_states_the_harness_unusable_keeps_the_fact_beside_the_state_and_posts_nothing_more() {
    let t = up();
    let x = t.x();
    t.line(&x, json!({"t": "unusable", "reason": "quota"}));
    let a = t.agent(&x);
    assert_eq!((a.state, a.unusable_reason.as_deref()), (AgentState::Idle, Some("quota")), "a fact beside the state");
    let since = a.unusable_since.expect("since when");
    let posted = |t: &T| t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE text LIKE '%out of quota%'", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(posted(&t), 1);
    t.restart();
    let a = t.agent(&x);
    assert_eq!((a.state, a.unusable_reason.as_deref(), a.unusable_since), (AgentState::Idle, Some("quota"), Some(since)), "a restart keeps the fact, not moved");
    assert_eq!(posted(&t), 1, "nor posts twice");
}

#[test]
fn unusable_and_usable_set_and_empty_the_fact_and_leave_the_state() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let before = t.agent(&x);
    let frame = |f: ToDaemon| t.handle(Event::Frame { conn, frame: Decoded::Known(f) });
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
    t.line(&x, json!({"t": "unusable", "reason": "quota"}));
    assert_eq!(t.agent(&x).unusable_reason.as_deref(), Some("quota"));
    // The first hello this start sent states no fact.
    let hello = t.rig(&x, |r| r.sent.iter().find_map(|f| match f { ToDaemon::Hello(h) => Some(h.clone()), _ => None })).unwrap();
    assert_eq!(hello.unusable, None);
    t.handle(Event::Connected { conn: agents::Conn(9100), agent: x.clone(), generation: t.agent(&x).generation, hello: Box::new(hello) });
    assert_eq!(t.agent(&x).unusable_reason, None, "what a hello states is what holds");
}

// ---- a report that cannot be applied -------------------------------------------------------

#[test]
fn after_three_bindings_end_on_one_seq_the_report_is_passed_over_and_shown_also_after_a_restart() {
    let t = up();
    let x = t.x();
    let at = t.position(&x);
    refusal_that_fails(&t);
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
    assert!(!quota_told(&t), "what it reported is not made up");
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
    t.handle(Event::Frame { conn, frame: Decoded::Known(ended(t.row(&m).action(), p::EntryResult::Effect, None, Some(1))) });
    assert_eq!(t.state(&m), before, "an ended row takes nothing (R6)");
    t.no_failures();
}

/// A claim waits for every close of the agent to end, also once its start is accounted for:
/// two closes of one start whose sidecar is dead are swept one by one, and the first sweep's
/// end accounts for the start while the second close is still waiting (runtime.md 12.4).
#[test]
fn a_start_is_claimed_only_when_no_close_of_the_agent_is_not_ended() {
    let t = up();
    let manager = manager_up(&t);
    let g = t.agent(&manager).generation;
    lose(&t, &manager);
    let first = close_by(&t, &manager, g, delivery::Sender::System);
    let second = close_by(&t, &manager, g, delivery::Sender::System);
    fault(&t, "second_close", Some(&format!("NEW.thing_id = '{second}' AND NEW.state = 'effect'")));
    t.m.dead.lock().unwrap().insert((manager.clone(), g));
    // Its deadline (`T::deadline`), run for a bound: a store fault fails every unit that meets it.
    t.deadlines.borrow_mut().retain(|d| d != &manager);
    t.tell(Event::Look { agent: manager.clone() });
    t.run_for(200);
    assert_eq!(t.state(&first).0, State::Effect, "the first close was swept");
    assert!(t.agent(&manager).accounted(), "its sweep's end accounts for the start");
    assert_eq!(t.state(&second).0, State::Waiting, "the second close's sweep cannot end it");
    assert_eq!(t.agent(&manager).generation, g, "no start is claimed while a close of the agent is not ended");
    fault(&t, "second_close", None);
    // The second sweep's end again, now applied.
    let (action, target) = t.sweeps.borrow().iter().find(|(a, _)| a.0 == t.row(&second).action()).cloned().expect("the second close's sweep was asked");
    let of = match target {
        agents::SweepTarget::Marker { agent, generation } => Some((agent, generation)),
        other => panic!("a close's sweep is of its start's marker, not {other:?}"),
    };
    t.failures.borrow_mut().clear();
    t.tell(Event::Swept(agents::Swept { of, action, outcome: Vec::new(), incomplete: Vec::new(), superseded: false, failed: None }));
    t.run();
    assert_eq!(t.state(&second).0, State::Effect);
    assert_eq!(t.agent(&manager).generation, g + 1, "with every close ended, X12 starts it again");
    t.no_failures();
}

// ---- round 2: one position per stream -------------------------------------------------------

// ---- round 2: one unit per thing, bounded ---------------------------------------------------

// ---- round 2: the stuck report --------------------------------------------------------------

/// `x`'s report that its harness cannot be used for its quota cannot be applied (its post
/// fails every time), the harness usable again after it, and the sidecar does not connect again
/// by itself. A `hello` states the harness usable then, so it is not the report: the report is
/// an event, as an `entry` has no position.
fn refusal_that_fails(t: &T) {
    let x = t.x();
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.k.w.n.raw().execute_batch("CREATE TRIGGER permanent BEFORE INSERT ON message WHEN NEW.text LIKE '%out of quota%' BEGIN SELECT RAISE(ABORT, 'a write that fails every time'); END").unwrap();
    t.line(&x, json!({"t": "unusable", "reason": "quota"}));
    t.line(&x, json!({"t": "usable"}));
}

/// Whether the report of `refusal_that_fails` was applied: its post is there.
fn quota_told(t: &T) -> bool {
    t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE text LIKE '%out of quota%'", [], |r| r.get::<_, i64>(0)).unwrap() == 1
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
    refusal_that_fails(&t);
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
fn a_report_passed_over_does_not_close_the_way_of_a_close() {
    let t = up();
    let x = t.x();
    refusal_that_fails(&t);
    for _ in 0..3 {
        t.connect(&x);
        t.run();
    }
    assert_eq!(t.failures.borrow().len(), 3);
    assert!(t.consumer.borrow().bound(&x).is_some(), "the fourth binding stands");
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run();
    assert_eq!(t.state(&close_of(&t, &x)).0, State::Effect, "the close is taken and carried out");
    assert!(t.agent(&x).accounted(), "and its outcome recorded");
}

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
    assert!(t.ag().stuck(&manager).unwrap().is_none(), "an entry is no report of a position");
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

/// The file identity `a`'s sidecar gave in its first `hello`.
fn file_of(t: &T, a: &AgentId) -> String {
    t.rig(a, |r| r.sent.iter().find_map(|f| match f {
        ToDaemon::Hello(h) => Some(h.file.clone()),
        _ => None,
    }))
    .expect("a hello was sent")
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

/// The same file seen again with a head below the position is the same file: nothing is
/// written at the `hello`, and nothing the position passed is applied again.
#[test]
fn a_hello_of_the_same_file_writes_no_position() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.handle(Event::Frame { conn, frame: Decoded::Unknown { method: Some("later".into()), seq: Some(100) } });
    let before = position(&t, &x);
    hello_again(&t, &x, agents::Conn(8010), 5, None);
    assert_eq!(position(&t, &x), before);
}

/// The report passed over is a report of one file: another file's report at the same `seq` is
/// another report, and applied.
#[test]
fn a_replacement_file_s_report_at_the_old_stuck_seq_is_applied() {
    let t = up();
    let a = t.x();
    refusal_that_fails(&t);
    for _ in 0..3 {
        t.connect(&a);
        t.run();
    }
    let stuck = t.ag().stuck(&a).unwrap().unwrap();
    assert!(stuck.seq > 1);
    t.k.w.n.raw().execute_batch("DROP TRIGGER permanent").unwrap();
    let conn = agents::Conn(9001);
    hello_again(&t, &a, conn, 0, Some("replacement"));
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Unusable { seq: stuck.seq, reason: "quota".into(), text: None }) });
    assert_eq!(position(&t, &a), Some(("replacement".to_string(), stuck.seq as i64)));
    assert_eq!(t.agent(&a).unusable_reason.as_deref(), Some("quota"), "the replacement's report, not the old refusal");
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
    t.handle(Event::Frame { conn, frame: Decoded::Known(frame.clone()) });
    assert!(position(&t, &a).is_none_or(|p| p.1 < 100));
    assert_eq!(posted(), before);
    fault_on(&t, "agent", "fail_quota", None);
    let conn = agents::Conn(8400);
    hello_again(&t, &a, conn, 100, None);
    for _ in 0..2 {
        t.handle(Event::Frame { conn, frame: Decoded::Known(frame.clone()) });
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
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Unusable { seq: 100, reason: "quota".into(), text: None }) });
    assert_eq!(t.agent(&x).unusable_reason, None, "the report is not recorded");
    assert_eq!(posted(), 0, "nor posted");
    assert_eq!(rows(&t), 0, "no row is made up");
    assert!(position(&t, &x).is_none_or(|p| p.1 < 100), "the position stays before the frame");
}

// T3: every binding ends once, under its cause.

#[test]
fn a_clean_binding_a_new_hello_replaces_breaks_the_streak() {
    let t = up();
    let a = t.x();
    refusal_that_fails(&t);
    t.connect(&a);
    t.run();
    assert_eq!(t.failures.borrow().len(), 2);
    // A healthy binding between the failures, replaced by the next hello before it replays.
    hello_again(&t, &a, agents::Conn(8120), 100, None);
    assert!(t.consumer.borrow().bound(&a).is_some());
    let conn = agents::Conn(8121);
    hello_again(&t, &a, conn, 100, None);
    t.handle(Event::Disconnected { conn: agents::Conn(8120) });
    let frame = t.rig(&a, |r| r.sent.iter().rev().find(|f| matches!(f, ToDaemon::Unusable { .. })).unwrap().clone());
    t.handle(Event::Frame { conn, frame: Decoded::Known(frame.clone()) });
    assert_eq!(t.failures.borrow().len(), 3);
    t.k.w.n.raw().execute_batch("DROP TRIGGER permanent").unwrap();
    let conn = agents::Conn(8122);
    hello_again(&t, &a, conn, 100, None);
    t.handle(Event::Frame { conn, frame: Decoded::Known(frame) });
    assert!(quota_told(&t), "two failures, a clean binding, one failure: the report is applied");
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
    refusal_that_fails(&t);
    for _ in 0..3 {
        t.connect(&a);
        t.run();
    }
    let stuck = t.ag().stuck(&a).unwrap().unwrap();
    let frame = t.rig(&a, |r| r.sent.iter().rev().find(|f| matches!(f, ToDaemon::Unusable { .. })).unwrap().clone());
    let conn = agents::Conn(9100);
    hello_again(&t, &a, conn, 100, None);
    let before = position(&t, &a);
    t.k.w.n.raw().execute("UPDATE agent SET generation = 2, state = 'starting' WHERE id = ?1", [a.as_str()]).unwrap();
    assert_eq!(frame.seq(), Some(stuck.seq));
    t.handle(Event::Frame { conn, frame: Decoded::Known(frame) });
    assert!(t.consumer.borrow().bound(&a).is_none());
    assert_eq!(position(&t, &a), before);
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
    let _ = t.ag().close(&t.crew.team.tl, &x, g).unwrap();
    // The read after the hello's unit (what to give, and from where) fails.
    t.k.w.n.raw().execute_batch("ALTER TABLE agent_position RENAME TO agent_position_away").unwrap();
    let streak = || t.k.w.n.raw().query_row("SELECT count(*) FROM agent_stuck WHERE agent_id = ?1", [x.as_str()], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(streak(), 1);
    let before = t.failures.borrow().len();
    hello_again(&t, &x, agents::Conn(8300), 100, None);
    t.k.w.n.raw().execute_batch("ALTER TABLE agent_position_away RENAME TO agent_position").unwrap();
    assert!(t.failures.borrow().len() > before, "the give failed");
    assert!(t.consumer.borrow().bound(&x).is_none());
    assert_eq!(streak(), 0, "the replaced binding ended normally: the streak is broken");
    t.handle(Event::Disconnected { conn: old });
    assert_eq!(streak(), 0);
}

/// A launch that failed is a generation known dead like any other: nothing is read of its
/// file, and a new generation may be claimed at once.
#[test]
fn a_failed_launch_may_be_claimed_again_at_once() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.k.w.n.raw().execute("UPDATE agent SET state = 'starting' WHERE id = ?1", [x.as_str()]).unwrap();
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Stopped { seq: 100, reason: Some("no harness".into()) }) });
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    assert_eq!(t.agent(&x).start_error.as_deref(), Some("no harness"));
    assert_eq!(t.ag().resume(&t.crew.team.tl, &x).unwrap(), 2);
}

/// The generation is read again in the unit that moves a position: a live frame whose unit
/// finds the row moved on (here a trigger stands for a claim between the reads) moves nothing.
#[test]
fn a_unit_that_finds_the_row_moved_on_moves_no_position() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    t.k.w.n.raw().execute_batch("CREATE TRIGGER claim_between AFTER UPDATE ON agent WHEN NEW.unusable_reason IS NOT NULL BEGIN UPDATE agent SET generation = generation + 1 WHERE id = NEW.id; END").unwrap();
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Unusable { seq: 100, reason: "quota".into(), text: None }) });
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
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Stopped { seq: 100, reason: Some("the harness ended".into()) }) });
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

/// A launch observed dead: claimed again as before (12.4), not held; nothing of its file is
/// read.
#[test]
fn a_launch_observed_dead_is_claimed_again() {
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
    assert_eq!(t.agent(&x).generation, g + 1, "claimed again");
}

// V4: a hello that fails before it is taken ends nothing of the binding there.

#[test]
fn a_hello_that_fails_before_it_is_taken_leaves_the_bound_one_and_its_streak_alone() {
    let t = up();
    let x = t.x();
    refusal_that_fails(&t);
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
    let streak = || t.k.w.n.raw().query_row("SELECT bindings FROM agent_stuck WHERE agent_id = ?1", [x.as_str()], |r| r.get::<_, i64>(0)).ok();
    assert_eq!(streak(), Some(2), "the failed hello counted nothing");
    // Its own end, normal, breaks the streak.
    t.handle(Event::Disconnected { conn: agents::Conn(9130) });
    assert_eq!(streak(), None, "two failures, a clean end: the streak is broken");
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


// ---- a post's delivery is given to the sidecar after its commit (delivery.md R2) ------------

/// Whether the runtime was asked to publish a `give` of `thing` on `conn`.
fn given_on(t: &T, conn: agents::Conn, thing: &ThingId) -> bool {
    t.m.out.lock().unwrap().iter().any(|o| matches!(o, Out::Publish(c, p::FromDaemon::Give { deliveries }) if *c == conn && deliveries.iter().any(|g| delivery::thing_of(&g.id).as_ref() == Some(thing))))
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
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Frame { conn, frame: Decoded::Known(ToDaemon::Stopped { seq: 100, reason: Some("the harness ended".into()) }) });
    assert!(h.failures.is_empty(), "{:?}", h.failures);
    assert_eq!(t.agent(&x).state, AgentState::Stopped);
    let told: i64 = t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE recipient = 'teamlead' AND text LIKE '%stopped: its harness exited.'", [], |r| r.get(0)).unwrap();
    assert_eq!(told, 1, "one system post to the teamlead");
    let told: Vec<Event> = t.told.lock().unwrap().drain(..).collect();
    let post: String = t.k.w.n.raw().query_row("SELECT id FROM message WHERE recipient = 'teamlead' AND text LIKE '%stopped: its harness exited.'", [], |r| r.get(0)).unwrap();
    let post = ThingId::parse(&post).unwrap();
    assert!(told.iter().any(|e| matches!(e, Event::Give { thing } if *thing == post)), "the commit handed on the post: {told:?}");
    for e in told {
        let h = t.consumer.borrow_mut().handle(&t.ag(), e);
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
    let [Event::Give { thing }] = &told[..] else { panic!("the commit handed on the post, once: {told:?}") };
    let thing = thing.clone();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let h = t.consumer.borrow_mut().handle(&t.ag(), told.into_iter().next().unwrap());
    assert!(h.failures.is_empty(), "{:?}", h.failures);
    assert!(given_on(&t, conn, &thing), "x's sidecar is given the assignment");
}

// ---- X14: idle reminders (runtime.md 6) -----------------------------------------------------

/// What a run of the reminders at `at` sent, as (subject, kind, stage).
fn reminded(t: &T, at: std::time::SystemTime) -> Vec<(String, &'static str, u32)> {
    t.ag().remind(at).unwrap().sent.into_iter().map(|s| (s.subject, s.kind, s.stage)).collect()
}

#[test]
fn a_task_assigned_and_not_started_is_reminded_as_one_being_done() {
    let t = up();
    let x = t.x();
    let w = &t.k.w;
    let id = w.task(&t.crew.team, workriver::work::Kind::Implement, None);
    w.work().assign(&t.crew.team.tl, &id, &x).unwrap();
    let a = t.agent(&x);
    assert_eq!(a.state, AgentState::Idle);
    assert_eq!(reminded(&t, a.state_since + agents::FIRST_REMINDER), vec![(id.to_string(), "task", 1)], "the todo task's first reminder, to it in the task's thread");
}

#[test]
fn an_idle_agent_whose_harness_cannot_be_used_is_reminded_of_nothing_until_it_can_and_counts_from_then() {
    let t = up();
    let x = t.x();
    let conn = t.consumer.borrow().bound(&x).unwrap().0;
    let a = t.agent(&x);
    assert_eq!(a.state, AgentState::Idle);
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Unusable { seq: 100, reason: "quota".into(), text: None }) });
    let late = a.state_since + agents::FIRST_REMINDER * 4;
    let r = t.ag().remind(late).unwrap();
    assert!(r.sent.is_empty() && r.next.is_none(), "{r:?}");
    t.handle(Event::Frame { conn, frame: Decoded::Known(ToDaemon::Usable { seq: 101 }) });
    let back = t.agent(&x).state_since;
    assert!(back > a.state_since);
    let r = t.ag().remind(back + agents::FIRST_REMINDER - std::time::Duration::from_secs(1)).unwrap();
    assert!(r.sent.is_empty(), "the idle time counts from when the harness can be used again: {r:?}");
    assert_eq!(r.next, Some(back + agents::FIRST_REMINDER));
    assert_eq!(reminded(&t, back + agents::FIRST_REMINDER), vec![(x.to_string(), "free", 1)]);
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
    // What the runtime was asked to publish on `conn`: the gives' ids, and whether the cursor
    // came after them.
    let on = |conn: agents::Conn| -> (Vec<Vec<String>>, bool) {
        let out = t.m.out.lock().unwrap();
        let mine: Vec<&p::FromDaemon> = out.iter().filter_map(|o| match o {
            Out::Publish(c, f) if *c == conn => Some(f),
            _ => None,
        }).collect();
        let gives = mine.iter().filter_map(|f| match f {
            p::FromDaemon::Give { deliveries } => Some(deliveries.iter().map(|g| g.id.clone()).collect()),
            _ => None,
        }).collect();
        (gives, matches!(mine.last(), Some(p::FromDaemon::Events { .. })))
    };
    hello_again(&t, &x, agents::Conn(8700), 100, None);
    assert_eq!(on(agents::Conn(8700)), (vec![Vec::<String>::new()], true), "an empty give, then the cursor");
    t.hold.set(true);
    let first = t.post(t.lead(), &x, "one");
    let second = t.post(Who::Human, &x, "two");
    let close = t.order(&x, 1, Order::Close);
    hello_again(&t, &x, agents::Conn(8701), 100, None);
    // The close first, then the user's message, then the teamlead's (the two numbers).
    assert_eq!(on(agents::Conn(8701)), (vec![vec![t.row(&close).action(), t.row(&second).action(), t.row(&first).action()]], true));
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
    let e = ToDaemon::Entry(p::Entry { id: t.row(&m).action(), state: p::EntryState::Ended, result: Some(p::EntryResult::Effect), reason: None, generation: Some(7), turn: Some(2) });
    t.handle(Event::Frame { conn, frame: Decoded::Known(e.clone()) });
    let row = t.row(&m);
    assert_eq!((row.state, row.generation, row.turn), (State::Effect, Some(7), Some(2)));
    // Of another connection, not bound: nothing.
    let n = t.post(t.lead(), &x, "two");
    let other = ToDaemon::Entry(p::Entry { id: t.row(&n).action(), ..match e { ToDaemon::Entry(e) => e, _ => unreachable!() } });
    t.handle(Event::Frame { conn: agents::Conn(9999), frame: Decoded::Known(other) });
    assert_eq!(t.state(&n).0, State::Waiting);
}
