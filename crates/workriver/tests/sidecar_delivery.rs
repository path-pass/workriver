//! Delivery through the real sidecar (docs/design/next/delivery.md; sidecar.md 3, 4.4, 15),
//! with the daemon's side real too: the real core over a real file with the fake harness,
//! its frames through the daemon's consumer, into the real delivery module over `agents`'
//! rows and chat (`node::daemon`). Moved here from the sidecar crate, which cannot see the
//! delivery module, so that one keeper is tested: the module, never a model of it.
//!
//! A delivery's moves are logged behind the module's back (`T::moves`); a case names the row
//! it expects, and that row of delivery.md section 4 must have that arrow for that kind.
//! Every move of every case must be an arrow of the document's table.
//!
//! Two parts. The first is a table with one case per row of section 4 that a sidecar's
//! report or file drives, named by the row's number; the rows that are the daemon's alone
//! are listed, and the table is held to the document. The second drives random histories
//! and checks invariants that name no scenario. `DELIVERY_SEED=<n>` replays one history,
//! `DELIVERY_HISTORIES=<n>` sets how many run.

mod node;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use node::daemon::*;
use node::doc::{DocRow, rows};
use serde_json::{Value, json};
use workriver::access::Role;
use workriver::agents::{self, AgentState, Event};
use workriver_unit::Backend;
use workriver::delivery::{Delivery, Kind, Order, Reason, State};
use workriver::ids::ThingId;
use workriver_chat::Who;
use workriver_sidecar::core::{Effect, Input};
use workriver_sidecar::file::Reader;
use workriver_sidecar::protocol::ToDaemon;
use workriver_store::rusqlite;

const M1: &str = "m1";
const M2: &str = "m2";

/// One agent's world: worker `x` of the crew, its sidecar, and the daemon.
struct World {
    t: T,
    /// The things the case named, by the names it gave them.
    names: RefCell<HashMap<String, ThingId>>,
    /// The present generation.
    g: Cell<u32>,
    /// The moves already checked.
    checked: Cell<usize>,
    doc: Vec<DocRow>,
}

thread_local! {
    /// Every move of every world dropped on this thread: its kind, from and to.
    static MOVES: RefCell<Vec<(Kind, Option<State>, State)>> = const { RefCell::new(Vec::new()) };
}

impl Drop for World {
    fn drop(&mut self) {
        let moves: Vec<_> = self.t.moves().into_iter().map(|(_, k, f, to)| (k, f, to)).collect();
        MOVES.with(|all| all.borrow_mut().extend(moves));
    }
}

/// Whether one row of section 4 has the arrow `from` → `to` for `kind`.
fn arrow(row: &DocRow, kind: Kind, from: Option<State>, to: State) -> bool {
    row.kinds.contains(&kind) && row.from.contains(&from) && row.to.contains(&Some(to))
}

impl World {
    /// A world whose first generation is bound, its harness up and idle; the harness ends
    /// only when the case says so.
    fn idle() -> World {
        let t = up();
        t.auto_end.set(false);
        World { t, names: RefCell::default(), g: Cell::new(1), checked: Cell::new(0), doc: rows() }
    }

    fn thing(&self, name: &str) -> ThingId {
        self.names.borrow().get(name).cloned().unwrap_or_else(|| panic!("no thing named {name}"))
    }

    fn get(&self, name: &str) -> Delivery {
        self.t.row(&self.thing(name))
    }

    fn state(&self, name: &str) -> State {
        self.get(name).state
    }

    fn reason(&self, name: &str) -> Option<Reason> {
        self.get(name).reason
    }

    /// The action the sidecar knows the delivery by.
    fn action(&self, name: &str) -> String {
        self.get(name).action()
    }

    fn exited(&self) -> bool {
        self.t.rig(&self.t.x(), |r| r.exited.is_some())
    }

    fn connected(&self) -> bool {
        self.t.cars.borrow()[&self.t.x()].conn.is_some()
    }

    /// A message from a sender of that level (delivery.md 6: the user 1, a manager 2, a
    /// teamlead 3, a worker 4) arrives and the agent hears `more`.
    fn message(&self, name: &str, level: u32) {
        let t = &self.t;
        let who = match level {
            1 => Who::Human,
            2 => Who::Agent { id: t.k.w.manager.id.clone(), role: Role::Manager },
            3 => t.lead(),
            _ => Who::Agent { id: t.crew.y.id.clone(), role: Role::Worker },
        };
        let thing = t.post(who, &t.x(), &format!("text of {name}"));
        self.names.borrow_mut().insert(name.to_string(), thing);
        self.check();
    }

    fn order(&self, name: &str, order: Order) {
        let thing = ThingId::new();
        self.names.borrow_mut().insert(name.to_string(), thing.clone());
        self.t.order_of(&self.t.x(), self.g.get(), order, thing);
        self.check();
    }

    fn stop(&self, name: &str, turn: u32) {
        self.order(name, Order::Stop { turn });
    }

    fn answer(&self, name: &str, request: u64, option: &str) {
        let thing = ThingId::new();
        self.t.k.w.n.flag(&format!("option:{thing}:{option}"), true);
        self.names.borrow_mut().insert(name.to_string(), thing.clone());
        let card = self.t.card();
        self.t.order_of(&self.t.x(), self.g.get(), Order::Answer { request, card }, thing);
        self.check();
    }

    /// A close of the present generation, under `name`.
    fn close_as(&self, name: &str) {
        self.order(name, Order::Close);
    }

    fn close(&self) {
        let mut name = format!("close:c{}", self.g.get());
        while self.names.borrow().contains_key(&name) {
            name.push('+');
        }
        self.close_as(&name);
    }

    fn line(&self, v: Value) {
        if !self.exited() {
            self.t.line(&self.t.x(), v);
        }
        self.check();
    }

    fn harness_ends(&self) {
        self.t.harness_ends(&self.t.x());
        self.check();
    }

    fn hold(&self, on: bool) {
        self.t.hold.set(on);
    }

    fn deliver(&self) {
        self.t.deliver();
        self.check();
    }

    /// The connection ends; the daemon hears it and the sidecar says `hello` again.
    fn reconnect(&self) {
        self.disconnect();
        self.bind();
    }

    fn disconnect(&self) {
        let conn = {
            let mut cars = self.t.cars.borrow_mut();
            let car = cars.get_mut(&self.t.x()).unwrap();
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

    fn bind(&self) {
        self.t.cars.borrow_mut().get_mut(&self.t.x()).unwrap().reconnects = true;
        self.t.run();
        self.check();
    }

    /// The sidecar's connection is gone and it does not come back; what the harness does
    /// next only its file keeps.
    fn offline(&self) {
        self.disconnect();
    }

    /// A harness line while no connection carries what the sidecar says.
    fn offline_line(&self, v: Value) {
        self.t.cars.borrow_mut().get_mut(&self.t.x()).unwrap().r.harness(v);
    }

    fn file(&self) -> std::path::PathBuf {
        self.t.rig(&self.t.x(), |r| r.path.clone())
    }

    /// The generation is known dead (its sidecar killed, or exited): the daemon reads its
    /// file.
    fn dead(&self) {
        self.t.held.borrow_mut().clear();
        self.t.kill(&self.t.x());
        self.check();
    }

    /// The next generation: the teamlead resumes the agent; the daemon spawns it and its
    /// sidecar binds.
    fn next(&self) {
        let t = &self.t;
        t.ag().resume(&t.crew.team.tl, &t.x()).expect("the agent resumes");
        t.tell(Event::Changed);
        t.run();
        self.g.set(self.g.get() + 1);
        assert_eq!(t.cars.borrow()[&t.x()].g, self.g.get(), "the next generation's sidecar runs");
        self.check();
    }

    /// The `seq` of the last request the harness opened.
    fn request(&self) -> u64 {
        self.t.request(&self.t.x())
    }

    fn prompt_writes(&self, name: &str) -> usize {
        let action = self.action(name);
        self.t.rig(&self.t.x(), |r| r.prompt_writes(&action))
    }

    /// A move of `name` from `from` to `to`, which row `row` of section 4 must have.
    fn expect(&self, row: &str, name: &str, from: Option<State>, to: State) {
        let thing = self.thing(name);
        let kind = self.get(name).kind;
        let moves = self.t.moves();
        let mine: Vec<_> = moves.iter().filter(|m| m.0 == thing.as_str()).map(|m| (m.2, m.3)).collect();
        assert!(mine.contains(&(from, to)), "row {row}: {name} should go {from:?} → {to:?}; its moves: {mine:?}");
        let doc = self.doc.iter().find(|r| r.id == row).unwrap_or_else(|| panic!("no row {row} in delivery.md"));
        assert!(arrow(doc, kind, from, to), "row {row} of delivery.md has no arrow {from:?} → {to:?} for {kind:?}");
    }

    /// The same, ending with `reason`.
    fn expect_why(&self, row: &str, name: &str, from: Option<State>, to: State, reason: Reason) {
        self.expect(row, name, from, to);
        assert_eq!(self.reason(name), Some(reason), "{name}'s reason");
    }

    fn moves_of(&self, name: &str) -> usize {
        let thing = self.thing(name);
        self.t.moves().iter().filter(|m| m.0 == thing.as_str()).count()
    }

    /// What must always hold of the deliveries and the sidecar's file.
    fn check(&self) {
        // Every frame and every dead generation went through the table: a report with no
        // transition is a handling that failed.
        self.t.no_failures();
        let moves = self.t.moves();
        for (thing, kind, from, to) in &moves[self.checked.replace(moves.len())..] {
            // Every move is an arrow of section 4.
            assert!(self.doc.iter().any(|r| arrow(r, *kind, *from, *to)), "[grows] {thing} {kind:?}: {from:?} → {to:?} is no arrow of delivery.md");
            // Back to waiting only when no attempt that may have reached the object was made.
            if *to == State::Waiting && from.is_some_and(|f| matches!(f, State::Handed | State::Taken)) {
                let d = self.t.row(&ThingId::parse(thing).unwrap());
                assert_eq!(self.t.writes.borrow().get(&d.action()).copied().unwrap_or(0), 0, "[attempt] {thing} back to waiting after it was written");
            }
        }
        // At most one in progress among the deliveries of one kind on one object.
        let raw = self.t.k.w.n.raw();
        let busy: i64 = raw
            .query_row(
                "SELECT count(*) FROM (SELECT count(*) AS n FROM delivery WHERE state IN ('handed', 'taken')
                 GROUP BY owner, agent_id, kind, CASE WHEN kind = 'message' THEN 0 ELSE generation END, CASE WHEN kind = 'stop' THEN turn ELSE 0 END, CASE WHEN kind = 'answer' THEN request ELSE 0 END) WHERE n > 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(busy, 0, "[exclusion] two in progress on one object");
        // Nothing is written to a harness twice, whatever the generation.
        if let Some((a, n)) = self.t.writes.borrow().iter().find(|(_, n)| **n > 1) {
            panic!("[once] {a} written {n} times");
        }
        // The live sidecar holds nothing that waits (a killed one may leave a row read and
        // nothing more: row 17 reads it).
        if !self.connected() || self.exited() {
            return;
        }
        if let Ok(conn) = rusqlite::Connection::open(self.file()) {
            let held: Vec<String> = conn
                .prepare("SELECT id FROM action WHERE generation = ?1 AND state = 'accepted' AND outcome IS NULL")
                .and_then(|mut s| s.query_map([self.g.get()], |r| r.get(0)).map(|rows| rows.filter_map(Result::ok).collect()))
                .unwrap_or_default();
            assert!(held.is_empty(), "[holds] the sidecar holds {held:?}");
        }
    }
}

fn started(w: &World, h: &str) {
    w.line(json!({"t": "started", "turn": h}));
}

fn echo(w: &World, name: &str, h: &str) {
    let id = w.action(name);
    w.line(json!({"t": "echo", "id": id, "turn": h}));
}

fn request(w: &World, req: u64, h: &str) -> u64 {
    w.line(json!({"t": "request", "req": req, "turn": h, "kind": "command", "options": ["accept", "decline"]}));
    w.request()
}

use State::*;

// ---- the table ------------------------------------------------------------------------

fn row_6() {
    let w = World::idle();
    w.message(M1, 1);
    w.expect("6", M1, None, Waiting);
}

fn row_6c() {
    let w = World::idle();
    w.close();
    // A second close of the same generation, under another delivery: it waits for the first.
    w.close_as("close:c1+");
    assert_eq!(w.state("close:c1+"), Waiting);
    w.harness_ends();
    w.expect("6c", "close:c1+", Some(Waiting), Effect);
}

fn row_7() {
    let w = World::idle();
    w.message(M1, 1);
    w.expect("7", M1, Some(Waiting), Handed);
    assert_eq!(w.prompt_writes(M1), 1);
}

fn row_9() {
    let w = World::idle();
    started(&w, "h1");
    w.stop("s1", 1);
    w.stop("s2", 1);
    assert_eq!(w.state("s2"), Waiting, "a second stop of one turn waits");
    w.line(json!({"t": "interrupted", "turn": "h1"}));
    w.line(json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    w.expect_why("9", "s2", Some(Waiting), Moot, Reason::TurnEnded);
    // And a close arriving while a message waits.
    let w = World::idle();
    started(&w, "h1");
    w.message(M1, 1);
    w.close();
    w.expect_why("9", M1, Some(Waiting), Moot, Reason::AgentClosed);
}

fn row_10() {
    let w = World::idle();
    started(&w, "h1");
    w.message(M1, 2);
    assert_eq!(w.state(M1), Waiting);
    w.dead();
    assert_eq!(w.state(M1), Waiting, "a waiting message outlives its generation");
    w.next();
    assert_eq!(w.get(M1).handed_to, Some(2));
    assert_eq!(w.prompt_writes(M1), 1);
}

fn row_11() {
    let w = World::idle();
    w.message(M1, 1);
    started(&w, "h1");
    echo(&w, M1, "h1");
    w.expect("11", M1, Some(Handed), Taken);
    assert_eq!(w.get(M1).taken_in, Some(1), "the turn the echo named");
    // A stop whose interrupt was written: the first step of its evidence.
    let w = World::idle();
    started(&w, "h1");
    w.stop("s1", 1);
    w.line(json!({"t": "interrupted", "turn": "h1"}));
    w.expect("11", "s1", Some(Handed), Taken);
}

fn row_12() {
    let w = World::idle();
    w.message(M1, 1);
    let before = w.moves_of(M1);
    w.reconnect();
    assert_eq!(w.moves_of(M1), before, "owed again, it does not move");
    assert_eq!(w.t.writes.borrow().get(&w.action(M1)), Some(&1));
    assert_eq!(w.state(M1), Handed);
}

fn row_13() {
    // An answer the harness took.
    let w = World::idle();
    started(&w, "h1");
    // The harness's id (7) is not the adapter's number of the request (1): a word about the
    // answer names the number.
    let seq = request(&w, 7, "h1");
    w.answer("a1", seq, "accept");
    w.line(json!({"t": "proved", "instance": 1}));
    w.expect("13", "a1", Some(Handed), Effect);
    // A close whose processes are gone.
    let w = World::idle();
    w.close();
    w.harness_ends();
    w.expect("13", "close:c1", Some(Handed), Effect);
}

fn row_14() {
    // A message the harness refused outright.
    let w = World::idle();
    w.message(M1, 1);
    let id = w.action(M1);
    w.line(json!({"t": "refused", "id": id, "error": "no"}));
    w.expect_why("14", M1, Some(Handed), NoEffect, Reason::Refused);
    // An answer the harness refused.
    let w = World::idle();
    started(&w, "h1");
    let seq = request(&w, 7, "h1");
    w.answer("a1", seq, "accept");
    w.line(json!({"t": "answer_refused", "instance": 1}));
    w.expect_why("14", "a1", Some(Handed), NoEffect, Reason::Refused);
}

fn row_14a() {
    // A request the sidecar cannot read, though it stated it carries its kind.
    let w = World::idle();
    started(&w, "h1");
    let seq = request(&w, 1, "h1");
    w.answer("a1", seq, "no-such-option");
    w.expect("14a", "a1", Some(Handed), Waiting);
    assert_eq!(w.get("a1").not_made, 1);
    // Two calls of one harness's id that both await a reply: a reply cannot say which it
    // answers, so nothing is written (sidecar.md 14.1.3). Each answer is waiting again,
    // `not_made` 1; that generation is never handed it again (row 7); at the harness's end
    // it is moot (row 9).
    let w = World::idle();
    started(&w, "h1");
    let a = request(&w, 7, "h1");
    let b = request(&w, 7, "h1");
    w.answer("b1", b, "accept");
    w.answer("a1", a, "accept");
    for x in ["b1", "a1"] {
        w.expect("14a", x, Some(Handed), Waiting);
        assert_eq!(w.get(x).not_made, 1, "{x}");
    }
    w.line(json!({"t": "say", "text": "more"}));
    w.deliver();
    for x in ["b1", "a1"] {
        assert_eq!(w.state(x), Waiting, "{x}");
        assert_eq!(w.get(x).not_made, 1, "{x}: not handed to this generation again");
    }
    assert!(w.t.rig(&w.t.x(), |r| r.written.iter().all(|(v, _)| v["t"] != "answer")));
    w.harness_ends();
    for x in ["b1", "a1"] {
        assert_eq!(w.state(x), Moot, "{x}");
    }
    // A message that reaches a sidecar whose harness is gone.
    let w = World::idle();
    w.hold(true);
    w.message(M1, 1);
    w.hold(false);
    w.line(json!({"t": "fail", "reason": "it broke"}));
    w.deliver();
    w.expect("14a", M1, Some(Handed), Waiting);
    // ... and the next generation writes it, once (B4: the attempt and its record are of one
    // generation).
    w.dead();
    w.next();
    assert_eq!(w.get(M1).handed_to, Some(2));
    assert_eq!(w.state(M1), Handed);
    assert_eq!(w.prompt_writes(M1), 1, "the next generation writes it");
    // A generation killed after it accepted the request and before anything else: the row
    // `accepted` with no outcome is no attempt, and the next generation writes it once.
    let w = World::idle();
    w.hold(true);
    w.message(M1, 1);
    w.hold(false);
    let conn = rusqlite::Connection::open(w.file()).unwrap();
    conn.execute("INSERT INTO action(id, generation, kind, target, state, outcome, seq, at) VALUES (?1, 1, 'prompt', '{}', 'accepted', NULL, NULL, 't')", [w.action(M1)]).unwrap();
    drop(conn);
    w.dead();
    w.expect("17", M1, Some(Handed), Waiting);
    w.next();
    assert_eq!(w.state(M1), Handed);
    assert_eq!(w.prompt_writes(M1), 1, "the next generation writes it");
}

fn row_15() {
    let w = World::idle();
    w.message(M1, 1);
    w.harness_ends();
    w.expect("15", M1, Some(Handed), Unknown);
    // A stop written, no reply to its interrupt, and the harness dies: not knowable
    // (decision 121).
    let w = World::idle();
    started(&w, "h1");
    w.stop("s1", 1);
    w.harness_ends();
    w.expect("15", "s1", Some(Handed), Unknown);
}

fn row_16() {
    // A message whose `ask` comes after the sidecar read a close.
    let w = World::idle();
    w.hold(true);
    w.message(M1, 1);
    w.hold(false);
    w.close();
    w.deliver();
    w.expect_why("16", M1, Some(Handed), Moot, Reason::AgentClosed);
    // A stop whose turn ended before it was read.
    let w = World::idle();
    started(&w, "h1");
    w.hold(true);
    w.stop("s1", 1);
    w.line(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    w.deliver();
    w.expect_why("16", "s1", Some(Handed), Moot, Reason::TurnEnded);
}

fn row_17() {
    // The mark and no echo: cannot be confirmed.
    let w = World::idle();
    w.message(M1, 1);
    w.dead();
    w.expect("17", M1, Some(Handed), Unknown);
    // No mark: back to waiting, and a later generation takes it.
    let w = World::idle();
    w.hold(true);
    w.message(M1, 1);
    w.hold(false);
    w.dead();
    w.expect("17", M1, Some(Handed), Waiting);
    w.next();
    assert_eq!(w.get(M1).handed_to, Some(2));
    assert_eq!(w.prompt_writes(M1), 1);
    // A file that cannot be read is no evidence.
    let w = World::idle();
    w.message(M1, 1);
    let path = w.file();
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    w.dead();
    w.expect("17", M1, Some(Handed), Unknown);
    // A stop with no mark: its turn went with its generation.
    let w = World::idle();
    started(&w, "h1");
    w.hold(true);
    w.stop("s1", 1);
    w.dead();
    w.expect_why("17", "s1", Some(Handed), Moot, Reason::TurnEnded);
    // The echo, and output never sent: the file's own `used` row decides.
    let w = World::idle();
    w.message(M1, 1);
    started(&w, "h1");
    echo(&w, M1, "h1");
    w.offline();
    w.offline_line(json!({"t": "output", "turn": "h1", "text": "hi"}));
    w.dead();
    w.expect("21", M1, Some(Taken), Effect);
    // The echo's own row cannot be read, its action row and its `used` can: the join of
    // `used` to the echo is the action row's (B3), and the file decides: the echo and the
    // output it proves go by their own rows, as a live report's (delivery.md 5.2).
    let w = World::idle();
    w.message(M1, 1);
    let id = w.action(M1);
    w.offline();
    w.offline_line(json!({"t": "started", "turn": "h1"}));
    w.offline_line(json!({"t": "echo", "id": id, "turn": "h1"}));
    w.offline_line(json!({"t": "output", "turn": "h1", "text": "hi"}));
    rusqlite::Connection::open(w.file()).unwrap().execute("UPDATE event SET body = '{' WHERE kind = 'outcome'", []).unwrap();
    w.dead();
    w.expect("11", M1, Some(Handed), Taken);
    w.expect("21", M1, Some(Taken), Effect);
    // A `used` that cannot be joined to its echo (it names another turn) is evidence of
    // nothing: that delivery stays unknown, and the others are settled all the same.
    let w = World::idle();
    w.message(M1, 1);
    started(&w, "h1");
    echo(&w, M1, "h1");
    w.hold(true);
    w.stop("s1", 1);
    w.hold(false);
    w.deliver();
    w.offline();
    w.offline_line(json!({"t": "output", "turn": "h1", "text": "hi"}));
    rusqlite::Connection::open(w.file()).unwrap().execute("UPDATE event SET body = json_set(body, '$.turn', 7) WHERE kind = 'used'", []).unwrap();
    w.dead();
    w.expect("17", M1, Some(Taken), Unknown);
    w.expect("17", "s1", Some(Handed), Unknown);
    // The evidence of a delivery is the rows that match its whole identity (generation,
    // action, the echo's turn). An earlier `used` that names the later message, in another
    // turn, is not its evidence and does not end the search: the later message's own
    // `used` proves it.
    let w = World::idle();
    w.message(M1, 1);
    started(&w, "h1");
    echo(&w, M1, "h1");
    w.line(json!({"t": "output", "turn": "h1", "text": "one"}));
    w.line(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    w.message(M2, 1);
    let id2 = w.action(M2);
    w.offline();
    w.offline_line(json!({"t": "started", "turn": "h2"}));
    w.offline_line(json!({"t": "echo", "id": id2, "turn": "h2"}));
    w.offline_line(json!({"t": "output", "turn": "h2", "text": "two"}));
    w.offline_line(json!({"t": "ended", "turn": "h2", "how": "completed"}));
    let conn = rusqlite::Connection::open(w.file()).unwrap();
    let first_used: i64 = conn.query_row("SELECT MIN(seq) FROM event WHERE kind = 'used'", [], |r| r.get(0)).unwrap();
    conn.execute("UPDATE event SET body = json_set(body, '$.action', ?2) WHERE seq = ?1", rusqlite::params![first_used, id2]).unwrap();
    drop(conn);
    w.dead();
    w.expect("21", M2, Some(Taken), Effect);
    // A stored `used` that matches no delivery of that generation contributes nothing, and
    // the replay goes on: the message and the stop are settled by what the file shows.
    let w = World::idle();
    w.message(M1, 1);
    started(&w, "h1");
    echo(&w, M1, "h1");
    w.hold(true);
    w.stop("s1", 1);
    w.hold(false);
    w.deliver();
    w.offline();
    w.offline_line(json!({"t": "output", "turn": "h1", "text": "hi"}));
    rusqlite::Connection::open(w.file()).unwrap().execute("UPDATE event SET body = json_set(body, '$.action', 'prompt:m9/human') WHERE kind = 'used'", []).unwrap();
    w.dead();
    w.expect("17", M1, Some(Taken), Unknown);
    w.expect("17", "s1", Some(Handed), Unknown);
    // The position is the last row read, whether or not it gave a notice: a last page that
    // holds only an unreadable row moves it past that row.
    let w = World::idle();
    w.message(M1, 1);
    w.offline();
    let head = Reader::open(&w.file()).unwrap().head().unwrap();
    rusqlite::Connection::open(w.file()).unwrap().execute("INSERT INTO event(seq, generation, turn, kind, at, body) VALUES (?1, 1, 4294967297, 'compacted', 't', '{}')", [head as i64 + 1]).unwrap();
    w.dead();
    assert_eq!(w.t.position(&w.t.x()), Some((1, head + 1)), "the position is the last row read");
}

fn row_18a() {
    let w = World::idle();
    w.hold(true);
    w.close();
    w.dead();
    w.expect("18a", "close:c1", Some(Handed), Effect);
}

fn row_21() {
    let w = World::idle();
    w.message(M1, 1);
    started(&w, "h1");
    echo(&w, M1, "h1");
    w.line(json!({"t": "output", "turn": "h1", "text": "hi"}));
    w.expect("21", M1, Some(Taken), Effect);
    let action = w.action(M1);
    let used: Vec<u32> = w.t.rig(&w.t.x(), |r| {
        r.sent.iter().filter_map(|f| match f {
            ToDaemon::Used { action: a, turn, .. } if *a == action => Some(*turn),
            _ => None,
        }).collect()
    });
    assert_eq!(used, vec![1], "one `used`, in the turn of the echo");
    // A stop that ended its turn: the turn's end names it.
    let w = World::idle();
    started(&w, "h1");
    w.stop("s1", 1);
    w.line(json!({"t": "interrupted", "turn": "h1"}));
    w.line(json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    w.expect("21", "s1", Some(Taken), Effect);
}

fn row_22() {
    let w = World::idle();
    w.message(M1, 1);
    started(&w, "h1");
    echo(&w, M1, "h1");
    w.line(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    w.expect_why("22", M1, Some(Taken), NoEffect, Reason::NoOutput);
    // A stop written, and its turn ended another way (decision 120).
    let w = World::idle();
    started(&w, "h1");
    w.stop("s1", 1);
    w.line(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    w.expect_why("22", "s1", Some(Taken), NoEffect, Reason::EndedOtherwise);
}

fn row_23() {
    let w = World::idle();
    w.message(M1, 1);
    started(&w, "h1");
    echo(&w, M1, "h1");
    w.harness_ends();
    w.expect("23", M1, Some(Taken), Unknown);
    // A stop whose interrupt's reply was read, and the harness dies before the turn's end:
    // the reply proves the write only; how the turn ended is not known (B2).
    let w = World::idle();
    started(&w, "h1");
    w.stop("s1", 1);
    w.line(json!({"t": "nothing", "turn": "h1"}));
    w.expect("11", "s1", Some(Handed), Taken);
    w.harness_ends();
    w.expect("23", "s1", Some(Taken), Unknown);
}

fn row_25() {
    let w = World::idle();
    w.message(M1, 1);
    // In doubt by a close (a stop settles no prompt, decision 137); the harness is being
    // ended and what it still says is read.
    w.close_as("c1");
    assert_eq!(w.state(M1), Unknown);
    started(&w, "h1");
    echo(&w, M1, "h1");
    assert_eq!(w.state(M1), Unknown, "a late echo alone moves nothing");
    w.line(json!({"t": "output", "turn": "h1", "text": "hi"}));
    w.expect("25", M1, Some(Unknown), Effect);
}

/// The rows a sidecar's report or file drives, each with its case.
const ROWS: &[(&str, fn())] = &[
    ("6", row_6),
    ("6c", row_6c),
    ("7", row_7),
    ("9", row_9),
    ("10", row_10),
    ("11", row_11),
    ("12", row_12),
    ("13", row_13),
    ("14", row_14),
    ("14a", row_14a),
    ("15", row_15),
    ("16", row_16),
    ("17", row_17),
    ("18a", row_18a),
    ("21", row_21),
    ("22", row_22),
    ("23", row_23),
    ("25", row_25),
];

/// The rows that are the daemon's alone: the writing unit, roles, take-back, another
/// machine, the daemon's own attempt at a close and B7's notice. Nothing a sidecar says is
/// their event.
const DAEMONS: &[&str] = &["1", "2", "3", "4", "5", "6a", "6b", "8", "17a", "18", "19", "20", "24"];

#[test]
fn every_row_a_sidecar_drives_goes_as_the_table_says() {
    let mut failed = Vec::new();
    for (row, case) in ROWS {
        if std::panic::catch_unwind(case).is_err() {
            failed.push(*row);
        }
    }
    assert!(failed.is_empty(), "rows that failed: {failed:?}");
}

#[test]
fn each_row_moves_the_kinds_to_the_states_delivery_md_says() {
    for (_, case) in ROWS {
        let _ = std::panic::catch_unwind(case);
    }
    let doc = rows();
    let moves = MOVES.with(|all| all.borrow().clone());
    assert!(!moves.is_empty());
    let mut differ: Vec<_> = moves.into_iter().filter(|(k, f, t)| !doc.iter().any(|r| arrow(r, *k, *f, *t))).collect();
    differ.sort_by_key(|m| format!("{m:?}"));
    differ.dedup();
    assert!(differ.is_empty(), "moves the cases made that no row of delivery.md section 4 has: {differ:?}");
}

#[test]
fn the_table_has_every_row_of_delivery_md() {
    let doc: HashSet<String> = rows().into_iter().map(|r| r.id).collect();
    let here: HashSet<String> = ROWS.iter().map(|(r, _)| r.to_string()).chain(DAEMONS.iter().map(|r| r.to_string())).collect();
    assert!(!doc.is_empty());
    assert_eq!(doc, here, "the rows of delivery.md section 4 and the table differ");
}

// ---- random histories -------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A number below `n`.
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    /// A number in `lo..=hi`.
    fn within(&mut self, lo: u32, hi: u32) -> u32 {
        lo + self.below(u64::from(hi - lo) + 1) as u32
    }
}

/// The harness as a history plays it, from what it was written.
#[derive(Default)]
struct Harness {
    running: Option<String>,
    turns: u32,
    /// Prompts written and not yet echoed or refused.
    unechoed: Vec<String>,
    /// Its open requests: its id, its turn, and the adapter's number the answer written to
    /// it carried, if one was (its ids start at 101, so they are not the numbers).
    requests: Vec<(u64, Option<String>, Option<u64>)>,
    next_request: u64,
    interrupts: Vec<String>,
    written: usize,
    /// The core knows the quota used up.
    quota: bool,
    /// The harness turn the harness has named and that runs, by the test's own reading of
    /// sidecar.md 4.5 (decision 137): a `take` states the span only while there is one; and
    /// the span each harness turn was first named in.
    named: Option<String>,
    named_in: HashMap<String, Option<u32>>,
}

/// What the sidecar's latest `take` said, as the daemon heard it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Take {
    free: bool,
    turn: Option<u32>,
    open: Vec<u64>,
}

struct History {
    w: World,
    rng: Rng,
    h: Harness,
    next_id: u32,
    seed: u64,
    /// The last generation was read as dead: nothing of it is driven again.
    over: bool,
}

impl History {
    fn new(seed: u64) -> History {
        History { w: World::idle(), rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1), h: Harness::default(), next_id: 0, seed, over: false }
    }

    /// The latest `take` of the present binding, if one came since its `hello`.
    fn take(&self) -> Option<Take> {
        if !self.w.connected() {
            return None;
        }
        self.w.t.rig(&self.w.t.x(), |r| {
            r.sent.iter().rev().take_while(|f| !matches!(f, ToDaemon::Hello(_))).find_map(|f| match f {
                ToDaemon::Take { free, turn, open } => Some(Take { free: *free, turn: *turn, open: open.clone() }),
                _ => None,
            })
        })
    }

    /// The harness of the present generation was told to end (a close was read, or it
    /// failed).
    fn ending(&self) -> bool {
        self.w.t.rig(&self.w.t.x(), |r| r.effects.iter().any(|e| matches!(e, Effect::Fence | Effect::EndHarness { .. })))
    }

    /// What the harness was written since it last looked.
    fn read(&mut self) {
        let written: Vec<Value> = self.w.t.rig(&self.w.t.x(), |r| r.written[self.h.written..].iter().map(|(v, _)| v.clone()).collect());
        self.h.written += written.len();
        for v in written {
            match v["t"].as_str() {
                Some("prompt") => self.h.unechoed.push(v["id"].as_str().unwrap().to_owned()),
                Some("stop") => self.h.interrupts.push(v["turn"].as_str().unwrap().to_owned()),
                Some("answer") => {
                    if let Some(r) = self.h.requests.iter_mut().find(|r| Some(r.0) == v["req"].as_u64()) {
                        r.2 = v["instance"].as_u64();
                    }
                }
                _ => {}
            }
        }
    }

    fn line(&mut self, v: Value) {
        match v["t"].as_str() {
            Some("quota") => self.h.quota = true,
            Some("quota_back") => self.h.quota = false,
            _ => {}
        }
        let t = v["t"].as_str().unwrap_or_default().to_owned();
        let known = v["turn"].as_str().map(|h| (h.to_owned(), self.h.named_in.get(h).copied()));
        self.w.line(v);
        // What names a harness turn (4.5): `started` of a turn that is not of an ended span;
        // the echo or a request of a turn not seen before. Its `ended` ends it.
        if let Some((h, seen)) = known {
            let open = self.open_span();
            match (t.as_str(), seen) {
                ("started", Some(span)) if span != open => {}
                ("started", _) | ("echo" | "request", None) => {
                    self.h.named_in.entry(h.clone()).or_insert(open);
                    self.h.named = Some(h);
                }
                ("ended", _) if self.h.named.as_deref() == Some(h.as_str()) => self.h.named = None,
                _ => {}
            }
        }
    }

    /// The span that runs, by the file's rows of the present generation.
    fn open_span(&self) -> Option<u32> {
        let rows = all_rows(&self.w.file());
        let mut turn = None;
        for r in rows.iter().filter(|r| r.generation == self.w.g.get()) {
            match (r.kind.as_str(), r.body["phase"].as_str()) {
                ("turn", Some("started")) => turn = Some(r.turn),
                ("turn", Some("ended")) if Some(r.turn) == turn => turn = None,
                _ => {}
            }
        }
        turn
    }

    fn turn(&mut self) -> String {
        if let Some(t) = &self.h.running {
            return t.clone();
        }
        self.h.turns += 1;
        let t = format!("h{}", self.h.turns);
        self.h.running = Some(t.clone());
        self.line(json!({"t": "started", "turn": t}));
        t
    }

    fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    fn harness_step(&mut self) {
        self.read();
        match self.rng.below(16) {
            0 => {
                self.turn();
            }
            1..=3 if !self.h.unechoed.is_empty() => {
                let p = self.h.unechoed.remove(0);
                let t = self.turn();
                self.line(json!({"t": "echo", "id": p, "turn": t}));
            }
            4 if !self.h.unechoed.is_empty() => {
                let p = self.h.unechoed.remove(0);
                self.line(json!({"t": "refused", "id": p, "error": "no"}));
            }
            5..=6 if self.h.running.is_some() => {
                let t = self.h.running.clone().unwrap();
                self.line(json!({"t": "output", "turn": t, "text": "out"}));
            }
            7 => {
                if let Some(t) = self.h.running.take() {
                    let how = ["completed", "interrupted", "failed"][self.rng.below(3) as usize];
                    self.line(json!({"t": "ended", "turn": t, "how": how}));
                }
            }
            8 if !self.h.interrupts.is_empty() => {
                let t = self.h.interrupts.remove(0);
                if self.h.running.as_ref() == Some(&t) {
                    self.line(json!({"t": "interrupted", "turn": t}));
                    self.h.running = None;
                    self.line(json!({"t": "ended", "turn": t, "how": "interrupted"}));
                } else {
                    self.line(json!({"t": "nothing", "turn": t}));
                }
            }
            9 => {
                self.h.next_request += 1;
                let id = self.h.next_request + 100;
                let turn = if self.rng.below(4) == 0 { None } else { Some(self.turn()) };
                self.h.requests.push((id, turn.clone(), None));
                self.line(json!({"t": "request", "req": id, "turn": turn, "kind": "command", "options": ["accept", "decline"]}));
            }
            10 if !self.h.requests.is_empty() => {
                let i = self.rng.below(self.h.requests.len() as u64) as usize;
                let (id, turn, answered) = self.h.requests[i].clone();
                if let Some(n) = answered {
                    self.h.requests.remove(i);
                    let t = ["proved", "answer_refused"][self.rng.below(2) as usize];
                    self.line(json!({"t": t, "instance": n}));
                } else if turn.is_none() || turn != self.h.running {
                    self.h.requests.remove(i);
                    self.line(json!({"t": "resolved", "req": id}));
                }
            }
            11 => {
                let back = self.h.quota;
                self.line(json!({"t": if back { "quota_back" } else { "quota" }}));
            }
            12 => self.line(json!({"t": "delta", "text": "d"})),
            _ => self.line(json!({"t": "compacted"})),
        }
    }

    fn daemon_step(&mut self) {
        let id = self.new_id();
        let take = self.take();
        match self.rng.below(20) {
            0..=9 => {
                let level = self.rng.within(1, 4);
                self.w.message(&format!("m{id}"), level);
            }
            10..=13 => {
                let turn = take.as_ref().and_then(|s| s.turn).unwrap_or_else(|| self.rng.within(1, self.h.turns.max(1)));
                self.w.stop(&format!("s{id}"), turn);
            }
            14..=17 => {
                let open = take.map(|s| s.open).unwrap_or_default();
                if !open.is_empty() {
                    let request = open[self.rng.below(open.len() as u64) as usize];
                    let option = if self.rng.below(8) == 0 { "no-such-option" } else { ["accept", "decline"][self.rng.below(2) as usize] };
                    self.w.answer(&format!("a{id}"), request, option);
                }
            }
            18 if self.rng.below(6) == 0 => self.w.close(),
            _ => {}
        }
    }

    /// A close of the present generation arrived (its own delivery rows say so), or one was
    /// carried out.
    fn fenced(&self) -> bool {
        let x = self.w.t.x();
        let a = self.w.t.agent(&x);
        let b = self.w.t.k.w.n.b;
        b.read(|v| agents::closes_of(b, v, &a, self.w.g.get())).unwrap().closed()
    }

    /// The generation is over (its sidecar exited, or was killed): the daemon reads its file,
    /// and the next one binds, until four have run.
    fn generation_over(&mut self) -> bool {
        self.w.dead();
        self.h = Harness::default();
        let row = self.w.t.agent(&self.w.t.x());
        if self.w.g.get() >= 4 || self.fenced() || row.state != AgentState::Stopped {
            self.over = true;
            return false;
        }
        self.w.next();
        true
    }

    fn step(&mut self) -> bool {
        match self.rng.below(100) {
            0..=29 => self.daemon_step(),
            30..=33 => {
                if self.w.connected() {
                    self.w.disconnect();
                } else {
                    self.w.bind();
                }
            }
            34 => {
                // An `ask` on its way is lost; the next binding's `owed` gives it.
                let on = !self.w.t.hold.get();
                self.w.hold(on);
                if !on {
                    self.w.t.held.borrow_mut().clear();
                }
            }
            35 if !self.w.t.held.borrow().is_empty() => self.w.deliver(),
            36 if self.rng.below(4) == 0 => self.w.harness_ends(),
            37 if self.rng.below(6) == 0 => return self.generation_over(),
            _ if !self.w.exited() => self.harness_step(),
            _ => {}
        }
        if self.w.exited() {
            return self.generation_over();
        }
        self.check_take();
        true
    }

    /// A take follows every change of situation: with the binding up and nothing waiting
    /// to be sent, the latest `take` is the situation as the file and the harness show it.
    fn check_take(&self) {
        let w = &self.w;
        if !w.connected() || w.exited() {
            return;
        }
        let rows = all_rows(&w.file());
        let mine: Vec<_> = rows.iter().filter(|r| r.generation == w.g.get()).collect();
        let up = mine.iter().any(|r| r.kind == "launch") && !self.ending();
        let mut turn = None;
        for r in &mine {
            match (r.kind.as_str(), r.body["phase"].as_str()) {
                ("turn", Some("started")) => turn = Some(r.turn),
                ("turn", Some("ended")) if Some(r.turn) == turn => turn = None,
                _ => {}
            }
        }
        let settled: HashSet<u64> = mine.iter().filter(|r| r.kind == "settled").filter_map(|r| r.body["request"].as_u64()).collect();
        let open: Vec<u64> = mine.iter().filter(|r| r.kind == "request" && !settled.contains(&r.seq)).map(|r| r.seq).collect();
        let (span, open) = if up { (turn, open) } else { (None, Vec::new()) };
        // The span is stated only while a harness turn named in it runs (decision 137).
        let turn = span.filter(|_| self.h.named.as_ref().is_some_and(|h| self.h.named_in.get(h).copied().flatten() == span));
        let want = Take { free: up && span.is_none() && !self.h.quota, turn, open };
        assert_eq!(self.take(), Some(want), "[take] seed {}: the latest take is not the situation", self.seed);
    }

    /// Both sides quiet: the last generation is closed, and nothing is left in progress.
    fn finish(&mut self) {
        if !self.over && !self.w.exited() {
            if !self.w.connected() {
                self.w.bind();
            }
            self.w.hold(false);
            self.w.deliver();
            if !self.fenced() {
                self.w.close();
            }
            self.w.harness_ends();
        }
        if !self.over {
            self.w.dead();
        }
        self.ended();
    }

    /// Nothing is left in progress once the last generation is known dead.
    fn ended(&self) {
        let raw = self.w.t.k.w.n.raw();
        let busy: Vec<(String, String)> = raw
            .prepare("SELECT thing_id, state FROM delivery WHERE agent_id = ?1 AND state IN ('handed', 'taken')")
            .unwrap()
            .query_map([self.w.t.x().as_str()], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(busy.is_empty(), "[end] seed {}: {busy:?} still in progress once its generation is known dead", self.seed);
    }
}

fn all_rows(path: &Path) -> Vec<workriver_sidecar::file::Row> {
    let Ok(reader) = Reader::open(path) else { return Vec::new() };
    let mut out = Vec::new();
    let mut after = 0;
    loop {
        let page = reader.page(workriver_sidecar::file::Page::After(after), 500).unwrap();
        let Some(last) = page.last() else { break };
        after = last.seq();
        out.extend(page.into_iter().filter_map(|i| i.row().cloned()));
    }
    out
}

#[test]
fn delivery_keeps_its_invariants_under_random_histories() {
    let seeds: Vec<u64> = match std::env::var("DELIVERY_SEED") {
        Ok(s) => vec![s.parse().unwrap()],
        Err(_) => (0..std::env::var("DELIVERY_HISTORIES").ok().and_then(|n| n.parse().ok()).unwrap_or(40)).collect(),
    };
    let mut failed = Vec::new();
    for seed in seeds {
        let run = std::panic::catch_unwind(|| {
            let mut h = History::new(seed);
            for _ in 0..200 {
                if !h.step() {
                    break;
                }
            }
            h.finish();
        });
        if run.is_err() {
            failed.push(seed);
        }
    }
    assert!(failed.is_empty(), "seeds that failed: {failed:?}");
}

