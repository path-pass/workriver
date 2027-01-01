//! Delivery through the real sidecar (docs/design/next/delivery.md; sidecar.md 3 and 14), with
//! the daemon's side real too: the real core over a real file with the fake harness, its
//! frames through the daemon's consumer, into the real delivery module over `agents`' rows
//! and chat (`node::daemon`). Here because the sidecar crate cannot see the delivery module,
//! so that one keeper is tested: the module, never a model of it.
//!
//! One case for each line of delivery.md section 8 where both sides are in it. Every case
//! checks, at each step, that no handling failed and that no row changed after it ended
//! (R6); each states what the line says follows.

mod node;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use node::daemon::*;
use serde_json::{Value, json};
use workriver::access::Role;
use workriver::agents::Event;
use workriver::delivery::{Order, State, reason};
use workriver::ids::{AgentId, ThingId};
use workriver_chat::Who;
use workriver_sidecar::core::Input;
use workriver_unit::Backend;

/// One agent's world: worker `x` of the crew (or the manager), its sidecar, and the daemon.
struct World {
    t: T,
    /// The agent the case is about.
    a: AgentId,
    /// The things the case named, by the names it gave them.
    names: RefCell<HashMap<String, ThingId>>,
    /// The present generation.
    g: Cell<u32>,
    /// The moves already checked.
    checked: Cell<usize>,
}

impl World {
    /// A world whose first generation is bound, its harness up and idle; the harness ends
    /// only when the case says so.
    fn idle() -> World {
        let t = up();
        t.auto_end.set(false);
        let a = t.x();
        World { t, a, names: RefCell::default(), g: Cell::new(1), checked: Cell::new(0) }
    }

    /// The same for the project's manager: its first generation bound, its harness up and idle.
    fn manager() -> World {
        let t = up();
        t.auto_end.set(false);
        let a = t.k.w.manager.id.clone();
        let g = t.agent(&a).generation;
        t.sidecar(&a, g);
        t.run();
        assert!(t.consumer.borrow().bound(&a).is_some(), "the manager's sidecar is bound");
        let w = World { t, a, names: RefCell::default(), g: Cell::new(g), checked: Cell::new(0) };
        w.check();
        w
    }

    fn thing(&self, name: &str) -> ThingId {
        self.names.borrow().get(name).cloned().unwrap_or_else(|| panic!("no thing named {name}"))
    }

    fn state(&self, name: &str) -> State {
        self.t.row(&self.thing(name)).state
    }

    fn reason(&self, name: &str) -> Option<String> {
        self.t.row(&self.thing(name)).reason
    }

    /// A message from a sender of that level (the user 1, a manager 2, a teamlead 3, a
    /// worker 4), given to the agent after its commit.
    fn message(&self, name: &str, level: u32) {
        let t = &self.t;
        let who = match level {
            1 => Who::Human,
            2 => Who::Agent { id: t.k.w.manager.id.clone(), role: Role::Manager },
            3 => t.lead(),
            _ => Who::Agent { id: t.crew.y.id.clone(), role: Role::Worker },
        };
        let thing = t.post(who, &self.a, &format!("text of {name}"));
        self.names.borrow_mut().insert(name.to_string(), thing);
        self.check();
    }

    fn order(&self, name: &str, order: Order) {
        let thing = self.t.order(&self.a, self.g.get(), order);
        self.names.borrow_mut().insert(name.to_string(), thing);
        self.check();
    }

    /// The user takes a message of theirs back.
    fn take_back(&self, name: &str) {
        let n = &self.t.k.w.n;
        let m = workriver::ids::MessageId::parse(self.thing(name).as_str()).unwrap();
        workriver::inputs::take_back(n.b, n.chat, &n.user_caller(), &m).unwrap();
        self.t.run();
        self.check();
    }

    fn line(&self, v: Value) {
        self.t.line(&self.a, v);
        self.check();
    }

    /// The sidecar's minute (sidecar.md 8.2).
    fn minute(&self) {
        self.t.cars.borrow_mut().get_mut(&self.a).unwrap().r.step(Input::Timer(workriver_sidecar::core::Timer::Minute));
        self.t.run();
        self.check();
    }

    /// A harness line while no connection carries what the sidecar says.
    fn offline_line(&self, v: Value) {
        self.t.cars.borrow_mut().get_mut(&self.a).unwrap().r.harness(v);
    }

    fn harness_ends(&self) {
        self.t.harness_ends(&self.a);
        self.check();
    }

    fn hold(&self, on: bool) {
        self.t.hold.set(on);
    }

    /// The connection ends and the sidecar does not come back by itself.
    fn disconnect(&self) {
        let conn = {
            let mut cars = self.t.cars.borrow_mut();
            let car = cars.get_mut(&self.a).unwrap();
            car.reconnects = false;
            let conn = car.conn.take();
            if conn.is_some() && !car.gone {
                car.r.step(Input::Disconnected);
            }
            conn
        };
        if let Some(conn) = conn {
            self.t.tell(Event::Disconnected { conn });
        }
        self.t.run();
        self.check();
    }

    /// The sidecar connects again and says `hello`.
    fn bind(&self) {
        self.t.cars.borrow_mut().get_mut(&self.a).unwrap().reconnects = true;
        self.t.connect(&self.a);
        self.t.run();
        self.check();
    }

    /// The generation is known dead (its sidecar killed): nothing is read of its file.
    fn dead(&self) {
        self.t.held.borrow_mut().clear();
        self.t.kill(&self.a);
        self.t.tell(Event::Changed);
        self.t.run();
        self.check();
    }

    /// The next generation over the same file: the teamlead resumes the agent; the daemon
    /// spawns it and its sidecar binds.
    fn next(&self) {
        let t = &self.t;
        t.ag().resume(&t.crew.team.tl, &self.a).expect("the agent resumes");
        t.tell(Event::Changed);
        t.run();
        self.g.set(self.g.get() + 1);
        assert_eq!(t.cars.borrow()[&self.a].g, self.g.get(), "the next generation's sidecar runs");
        self.check();
    }

    /// The restart notice runs ahead of a waiting agent message (sidecar.md 9).
    fn restart_before(&self, waiting: &str) {
        self.next();
        let [notice]: [_; 1] = self.t.k.w.n.restarts(&self.a).try_into().expect("one restart notice");
        let notice = node::deliver::thing(&notice.id);
        assert_eq!(self.t.row(&notice).state, Begun);
        assert_eq!((self.state(waiting), self.writes(waiting)), (Waiting, 0));
        started(self, "restart");
        output(self, "restart");
        ended(self, "restart", "completed");
        assert_eq!(self.t.row(&notice).state, Effect);
    }

    /// The `seq` of the last request the harness opened.
    fn request(&self, req: u64, h: &str) -> u64 {
        self.line(json!({"t": "request", "req": req, "turn": h, "kind": "command", "options": ["accept", "decline"]}));
        self.t.request(&self.a)
    }

    /// The writes of `name` to a harness, over all generations.
    fn writes(&self, name: &str) -> usize {
        let id = self.t.row(&self.thing(name)).action();
        self.t.writes.borrow().get(&id).copied().unwrap_or(0)
    }

    fn told(&self) -> usize {
        self.t.k.w.n.raw().query_row("SELECT count(*) FROM message WHERE record_kind = 'delivery_failed'", [], |r| r.get::<_, i64>(0)).unwrap() as usize
    }

    /// What must always hold: no handling failed, and no row changed after it ended (R6).
    fn check(&self) {
        self.t.no_failures();
        let moves = self.t.k.moves_after(self.checked.get());
        self.checked.set(self.checked.get() + moves.len());
        for (thing, kind, from, to) in &moves {
            assert!(!from.is_some_and(State::ended), "[R6] {thing} {kind:?} changed after it ended: {from:?} → {to:?}");
        }
    }
}

/// The harness runs turn `h` for the prompt written last, which its echo names (5.2).
fn started(w: &World, h: &str) {
    w.t.cars.borrow_mut().get_mut(&w.a).unwrap().r.runs(h);
    w.t.run();
    w.check();
}

fn output(w: &World, h: &str) {
    w.line(json!({"t": "output", "turn": h, "text": "ok"}));
}

fn ended(w: &World, h: &str, how: &str) {
    w.line(json!({"t": "ended", "turn": h, "how": how}));
}

use State::*;

// ---- deaths and new starts ----------------------------------------------------------------

#[test]
fn a_delivery_whose_entry_never_reached_the_file_is_given_to_the_next_start() {
    let w = World::idle();
    w.hold(true);
    w.message("m", 3);
    w.dead();
    w.hold(false);
    assert_eq!(w.state("m"), Waiting);
    w.restart_before("m");
    assert_eq!((w.state("m"), w.writes("m")), (Begun, 1));
}

#[test]
fn an_entry_to_do_goes_on_at_the_next_start() {
    let w = World::idle();
    started(&w, "h1");
    w.message("m", 3);
    assert_eq!((w.state("m"), w.writes("m")), (Waiting, 0), "to do while the turn runs");
    w.dead();
    w.restart_before("m");
    assert_eq!((w.state("m"), w.writes("m")), (Begun, 1));
}

#[test]
fn an_entry_begun_with_no_evidence_ends_unknown_at_the_next_start_and_is_never_written_again() {
    let w = World::idle();
    w.message("m", 3);
    assert_eq!((w.state("m"), w.writes("m")), (Begun, 1));
    w.dead();
    assert_eq!(w.state("m"), Begun, "nobody ends it at the death");
    w.next();
    assert_eq!((w.state("m"), w.writes("m")), (Unknown, 1));
    assert_eq!(w.told(), 1, "its sender is told");
}

#[test]
fn a_result_in_the_file_whose_statement_died_with_the_start_is_stated_by_the_next() {
    let w = World::idle();
    w.message("m", 3);
    w.disconnect();
    w.t.cars.borrow_mut().get_mut(&w.a).unwrap().r.runs("h1");
    w.offline_line(json!({"t": "output", "turn": "h1", "text": "ok"}));
    assert_eq!(w.state("m"), Begun);
    w.dead();
    w.next();
    assert_eq!(w.state("m"), Effect);
    assert_eq!(w.told(), 0);
}

#[test]
fn a_statement_lost_with_its_connection_is_made_again_at_the_next_hello() {
    let w = World::idle();
    w.message("m", 3);
    w.disconnect();
    w.t.cars.borrow_mut().get_mut(&w.a).unwrap().r.runs("h1");
    w.offline_line(json!({"t": "output", "turn": "h1", "text": "ok"}));
    assert_eq!(w.state("m"), Begun);
    w.bind();
    assert_eq!((w.state("m"), w.writes("m")), (Effect, 1));
}

#[test]
fn the_harness_dies_with_the_sidecar_living_and_what_is_to_do_waits_for_the_next_start() {
    let w = World::idle();
    w.message("a", 3);
    started(&w, "h1");
    w.message("b", 3);
    w.harness_ends();
    assert_eq!(w.state("a"), Unknown, "begun with no evidence, its process gone");
    assert_eq!(w.state("b"), Waiting, "to do");
    w.restart_before("b");
    assert_eq!((w.state("b"), w.writes("b")), (Begun, 1));
    assert_eq!(w.writes("a"), 1);
}

#[test]
fn a_delivery_written_while_the_connection_is_down_is_given_at_the_next_hello() {
    let w = World::idle();
    w.disconnect();
    w.message("m", 3);
    assert_eq!(w.state("m"), Waiting);
    w.bind();
    assert_eq!((w.state("m"), w.writes("m")), (Begun, 1));
}

// ---- closes ---------------------------------------------------------------------------------

#[test]
fn a_close_with_the_sidecar_living_ends_the_begun_unknown_and_leaves_what_is_to_do() {
    let w = World::idle();
    w.message("a", 3);
    started(&w, "h1");
    w.message("b", 3);
    w.order("c", Order::Close);
    assert_eq!(w.state("c"), Begun, "the harness is asked to end");
    w.harness_ends();
    assert_eq!(w.state("c"), Effect);
    assert_eq!(w.state("a"), Unknown);
    assert_eq!(w.state("b"), Waiting, "to-do messages stay to do");
    assert!(w.t.agent(&w.t.x()).accounted());
}

#[test]
fn a_close_with_the_sidecar_dead_is_effect_by_the_sweep_and_every_other_row_stays() {
    let w = World::idle();
    w.message("a", 3);
    w.dead();
    w.order("c", Order::Close);
    w.t.tell(Event::Changed);
    w.t.run();
    assert_eq!((w.state("c"), w.state("a")), (Effect, Begun));
}

#[test]
fn a_second_close_ends_as_the_first() {
    let w = World::idle();
    w.hold(true);
    w.order("c1", Order::Close);
    w.order("c2", Order::Close);
    w.hold(false);
    w.t.deliver();
    w.harness_ends();
    assert_eq!((w.state("c1"), w.state("c2")), (Effect, Effect));
}

// ---- take-backs -----------------------------------------------------------------------------

#[test]
fn a_take_back_before_the_message_reaches_a_sidecar_ends_it_taken_back_unwritten() {
    let w = World::idle();
    w.disconnect();
    w.message("m", 1);
    w.take_back("m");
    assert_eq!(w.state("m"), Waiting, "the take-back is the sidecar's to end");
    w.bind();
    assert_eq!((w.state("m"), w.writes("m")), (TakenBack, 0));
    assert_eq!(w.told(), 0);
}

#[test]
fn a_take_back_of_a_message_to_do_ends_it_taken_back() {
    let w = World::idle();
    started(&w, "h1");
    w.message("m", 1);
    w.take_back("m");
    assert_eq!((w.state("m"), w.writes("m")), (TakenBack, 0));
}

#[test]
fn a_take_back_of_a_message_begun_changes_nothing() {
    let w = World::idle();
    w.message("m", 1);
    w.take_back("m");
    assert_eq!(w.state("m"), Begun);
    started(&w, "h1");
    output(&w, "h1");
    assert_eq!(w.state("m"), Effect);
}

/// Whether the message `name` has its take-back asked (`void_at`, chat.md).
fn void(w: &World, name: &str) -> bool {
    w.t.k.w.n.raw().query_row("SELECT void_at IS NOT NULL FROM message WHERE id = ?1", [w.thing(name).as_str()], |r| r.get(0)).unwrap()
}

#[test]
fn a_take_back_for_a_closed_agent_waits_void_and_unwritten_until_its_next_start_ends_it_taken_back() {
    let w = World::manager();
    let (a, g) = (w.a.clone(), w.g.get());
    // The user closes the manager; its sidecar ends the harness, reports it closed and exits.
    let close = ThingId::new();
    let b = w.t.k.w.n.b;
    b.write(|u| workriver::agents::close_by_user(b, u, close.clone(), &a, g).map_err(|e| workriver_unit::Fault::new(workriver_unit::FaultKind::Broken, e.to_string()))).unwrap();
    w.t.run();
    w.harness_ends();
    assert!(w.t.agent(&a).accounted(), "the close is carried out");
    assert!(w.t.cars.borrow()[&a].r.exited.is_some(), "its sidecar exited: no sidecar runs");
    w.message("m", 1);
    w.take_back("m");
    // Until its next start: waiting and void, written to no harness, however often the
    // data service passes over it or starts again.
    for _ in 0..3 {
        w.t.tell(Event::Changed);
        w.t.run();
    }
    w.t.restart();
    w.check();
    assert_eq!((w.state("m"), void(&w, "m"), w.writes("m")), (Waiting, true, 0), "take-back asked");
    assert_eq!(w.t.agent(&a).generation, g, "the user closed it: nothing starts it again by itself");
    // The user's start: the next start is given it void and ends it unwritten.
    let k = &w.t.k.w;
    workriver::projects::start_manager_again(k.n.b, &k.user, &k.project, |_| Ok(true)).unwrap();
    w.t.tell(Event::Changed);
    w.t.run();
    w.check();
    assert_eq!(w.t.agent(&a).generation, g + 1, "its next start");
    assert!(w.t.consumer.borrow().bound(&a).is_some(), "its sidecar is bound");
    assert_eq!((w.state("m"), w.writes("m")), (TakenBack, 0));
    assert_eq!(w.told(), 0, "a take-back tells nobody");
}

#[test]
fn a_take_back_while_the_machine_is_cut_off_does_not_arrive_and_the_entry_says_what_happened() {
    let w = World::idle();
    started(&w, "h1");
    w.message("m", 1);
    assert_eq!((w.state("m"), w.writes("m")), (Waiting, 0), "to do while the turn runs");
    w.disconnect();
    // Cut off: the turn ends and the sidecar begins the message it holds.
    w.offline_line(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    w.take_back("m");
    assert_eq!((w.state("m"), void(&w, "m"), w.writes("m")), (Waiting, true, 1), "the take-back did not arrive; the database lags the file");
    w.t.cars.borrow_mut().get_mut(&w.a).unwrap().r.runs("h2");
    w.t.run();
    w.check();
    // Connected again: the `give` brings it void; begun, it stays what it is.
    w.bind();
    assert_eq!((w.state("m"), w.writes("m")), (Begun, 1), "the entry says it was begun");
    output(&w, "h2");
    ended(&w, "h2", "completed");
    assert_eq!((w.state("m"), w.writes("m")), (Effect, 1));
    assert_eq!(w.told(), 0);
}

// ---- the order, stops and answers -------------------------------------------------------------

#[test]
fn a_higher_level_goes_first_at_the_next_free_moment_never_before_the_begun() {
    let w = World::idle();
    w.message("a", 4);
    started(&w, "h1");
    w.message("b", 4);
    w.message("c", 1);
    assert_eq!((w.writes("b"), w.writes("c")), (0, 0));
    output(&w, "h1");
    ended(&w, "h1", "completed");
    assert_eq!((w.state("a"), w.state("c"), w.state("b")), (Effect, Begun, Waiting), "the user's first");
}

#[test]
fn the_user_stops_a_turn_and_the_agent_goes_on_with_the_next() {
    let w = World::idle();
    w.message("a", 3);
    started(&w, "h1");
    w.message("b", 3);
    w.order("s", Order::Stop { turn: 1 });
    assert_eq!(w.state("s"), Effect, "its interrupt was written");
    ended(&w, "h1", "interrupted");
    assert_eq!((w.state("b"), w.writes("b")), (Begun, 1));
}

#[test]
fn a_second_stop_of_one_turn_is_effect_at_once_and_a_stop_of_a_turn_that_ended_is_not_done() {
    let w = World::idle();
    w.message("a", 3);
    started(&w, "h1");
    w.order("s1", Order::Stop { turn: 1 });
    w.order("s2", Order::Stop { turn: 1 });
    assert_eq!((w.state("s1"), w.state("s2")), (Effect, Effect));
    ended(&w, "h1", "interrupted");
    w.order("s3", Order::Stop { turn: 1 });
    assert_eq!((w.state("s3"), w.reason("s3").as_deref()), (NotDone, Some(reason::TURN_ENDED)));
}

#[test]
fn a_second_answer_to_one_request_is_request_ended() {
    let w = World::idle();
    w.message("a", 3);
    started(&w, "h1");
    let seq = w.request(7, "h1");
    w.order("a1", Order::Answer { request: seq });
    w.order("a2", Order::Answer { request: seq });
    assert_eq!(w.state("a1"), Effect);
    assert_eq!((w.state("a2"), w.reason("a2").as_deref()), (NotDone, Some(reason::REQUEST_ENDED)));
}

// ---- the harness cannot be used now ------------------------------------------------------------

#[test]
fn a_turn_that_fails_because_the_sign_in_expired_puts_its_message_back_and_it_goes_on_when_usable() {
    let w = World::idle();
    w.message("m", 3);
    started(&w, "h1");
    w.line(json!({"t": "unusable", "reason": "sign_in", "turn": "h1"}));
    ended(&w, "h1", "failed");
    assert_eq!((w.state("m"), w.writes("m")), (Waiting, 1), "to do again: the model had not answered it");
    assert_eq!(w.t.agent(&w.t.x()).unusable_reason.as_deref(), Some("sign_in"));
    w.line(json!({"t": "usable"}));
    assert_eq!((w.state("m"), w.writes("m")), (Begun, 2), "the same message, by itself");
    assert_eq!(w.told(), 0);
}

/// The quota rows of "needs you": each its harness, since when, and how many agents wait. No
/// sign-in expired beside them.
fn quota_rows(w: &World) -> Vec<(String, std::time::SystemTime, u32)> {
    let n = &w.t.k.w.n;
    let needs = n.b.read(|v| workriver::views::needs::needs(n.b, v, n.chat, &w.t.k.w.user, 50)).unwrap();
    assert!(needs.sign_in.is_empty());
    needs.quota.iter().map(|r| (r.harness.clone(), r.since, r.agents)).collect()
}

/// Page.md 7.2: a quota used up is a row of "needs you" while a message waits for an agent that
/// carries the fact, also through each minute's try with that message. The harness is asked, or
/// tried, only while one waits, so with none the fact stays after its cause is gone, and is no row.
#[test]
fn a_quota_used_up_is_a_row_only_while_a_message_waits_which_then_goes_on_by_itself() {
    let w = World::idle();
    w.message("m", 3);
    started(&w, "h1");
    assert!(quota_rows(&w).is_empty());
    w.line(json!({"t": "unusable", "reason": "quota", "turn": "h1"}));
    ended(&w, "h1", "failed");
    let a = w.t.agent(&w.t.x());
    let row = vec![(a.start.unwrap().harness, a.unusable_since.unwrap(), 1)];
    assert_eq!((w.state("m"), quota_rows(&w)), (Waiting, row.clone()));
    w.minute();
    assert_eq!((w.state("m"), quota_rows(&w)), (Begun, row.clone()), "the try with it leaves the row");
    started(&w, "h2");
    w.line(json!({"t": "unusable", "reason": "quota", "turn": "h2"}));
    ended(&w, "h2", "failed");
    assert_eq!((w.state("m"), quota_rows(&w)), (Waiting, row));
    w.minute();
    started(&w, "h3");
    output(&w, "h3");
    assert_eq!((w.state("m"), quota_rows(&w)), (Effect, vec![]), "it went on by itself");
    // Used up again, after the model answered: nothing waits, nothing is asked, the fact stays.
    w.line(json!({"t": "unusable", "reason": "quota", "turn": "h3"}));
    ended(&w, "h3", "failed");
    w.minute();
    assert_eq!(w.t.agent(&w.t.x()).unusable_reason.as_deref(), Some("quota"));
    assert!(quota_rows(&w).is_empty(), "nothing waits for the quota");
    w.message("next", 3);
    assert_eq!((w.state("next"), quota_rows(&w).len()), (Begun, 1), "a message that comes is tried at once");
}

/// Page.md 7.2: an agent whose process ended waits for no quota, whatever message waits for it:
/// no sidecar asks for the quota, and nothing goes on by itself. Started again, it is one that
/// waits once its new start says so.
#[test]
fn an_agent_whose_process_ended_waits_for_no_quota_until_a_new_start_says_so() {
    let w = World::idle();
    let out = |h: &str| {
        started(&w, h);
        w.line(json!({"t": "unusable", "reason": "quota", "turn": h}));
        ended(&w, h, "failed");
    };
    let fact = || w.t.agent(&w.t.x()).unusable_reason;
    w.message("m", 3);
    out("h1");
    assert_eq!(quota_rows(&w).len(), 1);
    w.dead();
    assert_eq!((w.t.agent(&w.t.x()).state, w.state("m")), (workriver::agents::AgentState::Stopped, Waiting));
    assert_eq!((fact().as_deref(), quota_rows(&w)), (Some("quota"), vec![]));
    w.next();
    assert_eq!((fact(), quota_rows(&w)), (None, vec![]));
    out("h2");
    assert_eq!((w.state("m"), quota_rows(&w).len()), (Waiting, 1));
}

/// Delivery.md section 8, line 22, with reason `sign_in` (no read): each minute the message is
/// tried; a try that fails the same way leaves it to do; the try the model answers is its
/// `effect`, and the note ends.
#[test]
fn an_agent_whose_sign_in_expired_is_tried_each_minute_and_goes_on_when_it_works() {
    let w = World::idle();
    w.message("m", 3);
    started(&w, "h1");
    w.line(json!({"t": "unusable", "reason": "sign_in", "turn": "h1"}));
    ended(&w, "h1", "failed");
    assert_eq!((w.state("m"), w.writes("m")), (Waiting, 1));
    w.minute();
    assert_eq!((w.state("m"), w.writes("m")), (Begun, 2), "tried at the minute");
    started(&w, "h2");
    w.line(json!({"t": "unusable", "reason": "sign_in", "turn": "h2"}));
    ended(&w, "h2", "failed");
    assert_eq!((w.state("m"), w.writes("m")), (Waiting, 2), "a try that fails the same way leaves it to do");
    assert_eq!(w.t.agent(&w.t.x()).unusable_reason.as_deref(), Some("sign_in"));
    w.minute();
    assert_eq!((w.state("m"), w.writes("m")), (Begun, 3));
    started(&w, "h3");
    output(&w, "h3");
    assert_eq!(w.state("m"), Effect);
    assert_eq!(w.t.agent(&w.t.x()).unusable_reason, None, "the note ended");
    assert_eq!(w.told(), 0);
}
