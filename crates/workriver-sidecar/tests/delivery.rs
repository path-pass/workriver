//! Delivery through the real sidecar (docs/design/next/delivery.md; sidecar.md 3, 4.4, 15):
//! the real core, over a real file, with the fake harness, and the keeper of
//! `common/keeper.rs` in the daemon's place. The daemon side is not in this slice: the keeper
//! plays it, written from delivery.md alone.
//!
//! Two tests. The first is a table with one case per row of delivery.md section 4 that a
//! sidecar's report or file drives, named by the row's number; the rows that are the
//! daemon's alone are listed, and the table is held to the document. The second drives
//! random histories and checks invariants that name no scenario. `DELIVERY_SEED=<n>` replays
//! one history, `DELIVERY_HISTORIES=<n>` sets how many run.

mod common;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::keeper::{self, Keeper, Moved, Situation, State, allowed};
use common::*;
use serde_json::{Value, json};
use workriver_sidecar::core::{Effect, Input};
use workriver_sidecar::file::{Reader, Step};
use workriver_sidecar::protocol::{Carries, CloseOutcome, FromDaemon, Request, ToDaemon, What};

/// The sidecar, its file, and the keeper, as one agent's world.
struct World {
    _dir: tempfile::TempDir,
    path: PathBuf,
    r: Rig,
    k: Keeper,
    /// The present generation.
    g: u32,
    /// The frames of `r.sent` the keeper has read.
    seen: usize,
    effects_seen: usize,
    carries: Carries,
    connected: bool,
    /// Hand, and keep the `ask` instead of giving it (a frame on its way, or lost).
    hold: bool,
    held: Vec<Request>,
    /// Every write to a harness that carried an action, over all generations.
    writes: HashMap<String, usize>,
    /// The actions whose `possibly_issued` was committed, over all generations.
    marked: HashSet<String>,
    /// The latest `take` of the present binding.
    take: Option<Situation>,
    /// The harness was told to end (a close was read, or it failed).
    ending: bool,
    /// The keeper's moves already checked.
    checked: std::cell::Cell<usize>,
}

impl World {
    fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.sqlite");
        let r = Rig::on(&path, 1);
        World {
            _dir: dir,
            path,
            r,
            k: Keeper::default(),
            g: 1,
            seen: 0,
            effects_seen: 0,
            carries: Carries::default(),
            connected: false,
            hold: false,
            held: Vec::new(),
            writes: HashMap::new(),
            marked: HashSet::new(),
            take: None,
            ending: false,
            checked: std::cell::Cell::new(0),
        }
    }

    /// A world whose first generation is bound and its harness up and idle.
    fn idle() -> World {
        let mut w = World::new();
        w.bind();
        w
    }

    /// The present generation binds: `hello`, its `owed`, `events` from the keeper's
    /// position; its harness is started and comes up when this is its first binding.
    fn bind(&mut self) {
        let first = self.seen == 0;
        self.step(Input::Connected);
        self.connected = true;
        self.take = None;
        let owed = self.k.owed(self.g);
        self.r.owed(owed);
        let after = self.k.position.get(&self.g).copied().unwrap_or(0);
        self.r.frame(FromDaemon::Events { after });
        self.pump();
        if first && self.r.effects.iter().any(|e| matches!(e, Effect::StartHarness(_))) && self.r.exited.is_none() {
            self.step(Input::Spawned { pid: 1, start: 1, pgid: 1, sid: 1 });
            self.line(json!({"t": "up", "session": format!("s{}", self.g), "model": "m", "version": "v"}));
        }
    }

    fn reconnect(&mut self) {
        self.step(Input::Disconnected);
        self.connected = false;
        self.bind();
    }

    fn step(&mut self, i: Input) {
        self.r.step(i);
        self.pump();
    }

    fn line(&mut self, v: Value) {
        if self.r.exited.is_none() {
            self.r.harness(v);
        }
        self.pump();
    }

    /// Something is written for the agent: it arrives at the keeper, and the sidecar hears
    /// `more`.
    fn send(&mut self, id: &str, what: What, order: u32) {
        self.k.arrive(id, what, order, self.g);
        if self.connected && self.r.exited.is_none() {
            self.r.frame(FromDaemon::More);
        }
        self.pump();
    }

    fn message(&mut self, id: &str, level: u32) {
        self.send(id, What::Prompt { text: format!("text of {id}") }, keeper::message(level));
    }

    fn stop(&mut self, id: &str, turn: u32) {
        self.send(id, What::Stop { turn }, keeper::STOP);
    }

    fn answer(&mut self, id: &str, request: u64, option: &str) {
        self.send(id, What::Answer { request, answer: keeper::option(option) }, keeper::ANSWER);
    }

    /// A close of the present generation; a second one is a delivery of its own, which waits
    /// for the first (row 6c).
    fn close(&mut self) {
        let mut id = format!("close:{AGENT}/{}", self.g);
        while self.k.deliveries.iter().any(|d| d.id == id) {
            id.push('+');
        }
        self.send(&id, What::Close, keeper::CLOSE);
    }

    /// Gives what was held.
    fn deliver(&mut self) {
        for req in std::mem::take(&mut self.held) {
            if self.r.exited.is_none() {
                self.r.ask(req);
            }
        }
        self.pump();
    }

    /// The keeper reads what the sidecar sent, in order, and answers each `take`.
    fn pump(&mut self) {
        loop {
            self.audit();
            if self.seen >= self.r.sent.len() {
                break;
            }
            let f = self.r.sent[self.seen].clone();
            self.seen += 1;
            match &f {
                ToDaemon::Hello(h) => self.carries = h.carries.clone(),
                ToDaemon::Take { .. } => {
                    let s = Situation::of(&f).unwrap();
                    self.take = Some(s.clone());
                    if !self.connected {
                        continue;
                    }
                    let can: Vec<usize> = (0..self.k.deliveries.len()).filter(|i| self.k.may_hand(*i, self.g, &self.carries, &s)).collect();
                    if let Some(req) = self.k.take(self.g, &self.carries, &s) {
                        // What is handed is the first by (order number, arrival number) among
                        // those that can be attempted.
                        let key = |id: &str| {
                            let d = self.k.get(id);
                            (d.order, d.arrival)
                        };
                        let least = can.iter().map(|i| (self.k.deliveries[*i].order, self.k.deliveries[*i].arrival)).min().unwrap();
                        assert_eq!(key(&req.action), least, "[order] {} handed before an earlier one", req.action);
                        // Recorded before it is given.
                        assert_eq!(self.k.state(&req.action), State::Handed, "[record] {} given before handed", req.action);
                        if self.hold {
                            self.held.push(req);
                        } else if self.r.exited.is_none() {
                            self.r.ask(req.clone());
                            self.asked(&req.action);
                        }
                    }
                }
                _ => {
                    if let Err(e) = self.k.report(self.g, &f) {
                        if std::env::var("DELIVERY_SEED").is_ok() {
                            for f in &self.r.sent {
                                eprintln!("sent {f:?}");
                            }
                            for m in &self.k.log {
                                eprintln!("moved {m:?}");
                            }
                        }
                        panic!("[table] no transition for {f:?}: {e}");
                    }
                }
            }
        }
        self.check();
    }

    /// An `ask` ends in exactly one report or in a recorded mark of the generation asked:
    /// never in a row that waits, and never in another generation's row.
    fn asked(&self, action: &str) {
        if self.r.exited.is_some() {
            return;
        }
        let conn = rusqlite::Connection::open(&self.path).unwrap();
        let (state, outcome): (String, Option<String>) = conn
            .query_row("SELECT state, outcome FROM action WHERE id = ?1 AND generation = ?2", rusqlite::params![action, self.g], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap_or_else(|e| panic!("[ask] {action} has no row of generation {}: {e}", self.g));
        if state == "accepted" && outcome.is_none() {
            panic!("[ask] {action} was read and is held: no outcome, no mark");
        }
    }

    /// The effects performed since the last look: a mark is committed before the first byte
    /// of its request, and no request is written twice, whatever the generation.
    fn audit(&mut self) {
        for e in &self.r.effects[self.effects_seen..] {
            match e {
                Effect::Commit(tx) => {
                    for a in &tx.actions {
                        if a.state == Step::PossiblyIssued {
                            self.marked.insert(a.id.clone());
                        }
                    }
                }
                Effect::Write { action: Some(a), .. } => {
                    assert!(self.marked.contains(a), "[record] {a} written before its mark was committed");
                    let n = self.writes.entry(a.clone()).or_default();
                    *n += 1;
                    assert!(*n <= 1, "[once] {a} written {n} times");
                }
                Effect::Fence | Effect::EndHarness => self.ending = true,
                _ => {}
            }
        }
        self.effects_seen = self.r.effects.len();
    }

    /// What must always hold of the keeper and the sidecar's file.
    fn check(&self) {
        for m in &self.k.log[self.checked.replace(self.k.log.len())..] {
            assert!(allowed(m), "[grows] a move outside the table: {m:?}");
            // Back to waiting only when no attempt that may have reached the object was made.
            if m.to == State::Waiting && m.from.is_some() {
                assert_eq!(self.writes.get(&m.id).copied().unwrap_or(0), 0, "[attempt] {} back to waiting after it was written", m.id);
            }
        }
        if let Err(e) = self.k.check() {
            panic!("[exclusion] {e}");
        }
        // The live sidecar holds nothing that waits (a killed one may leave a row read and
        // nothing more: row 17 reads it).
        if !self.connected {
            return;
        }
        if let Ok(conn) = rusqlite::Connection::open(&self.path) {
            let held: Vec<String> = conn
                .prepare("SELECT id FROM action WHERE generation = ?1 AND state = 'accepted' AND outcome IS NULL")
                .and_then(|mut s| s.query_map([self.g], |r| r.get(0)).map(|rows| rows.filter_map(Result::ok).collect()))
                .unwrap_or_default();
            assert!(held.is_empty(), "[holds] the sidecar holds {held:?}");
        }
    }

    /// The generation is known dead (its sidecar killed, or exited): the keeper reads its
    /// file, and the next generation binds.
    fn dead(&mut self) {
        self.connected = false;
        let g = self.g;
        if let Err(e) = self.k.dead(g, &self.path) {
            panic!("[table] row 17: {e}");
        }
        self.held.clear();
        self.check();
    }

    fn next(&mut self) {
        self.g += 1;
        self.r = Rig::on(&self.path, self.g);
        self.seen = 0;
        self.effects_seen = 0;
        self.ending = false;
        self.bind();
    }

    /// The harness ends, by itself or as a close ends it.
    fn harness_ends(&mut self) {
        self.step(Input::Ended { reason: Some("exited".into()), group: CloseOutcome::default(), unlisted: false, left: Duration::ZERO });
    }

    /// The `seq` of the last request the harness opened.
    fn request(&self) -> u64 {
        self.r.sent.iter().rev().find_map(|f| match f {
            ToDaemon::PendingAdded(a) => Some(a.seq),
            _ => None,
        }).expect("a request is open")
    }

    fn moved(&self, row: &str, id: &str) -> Vec<&Moved> {
        self.k.log.iter().filter(|m| m.row == row && m.id == id).collect()
    }

    fn expect(&self, row: &str, id: &str, from: Option<State>, to: State) {
        let found = self.moved(row, id);
        assert!(found.iter().any(|m| m.from == from && m.to == to), "row {row}: {id} should go {from:?} → {to:?}; its moves: {:?}", self.k.log.iter().filter(|m| m.id == id).collect::<Vec<_>>());
    }
}

const M1: &str = "prompt:m1/human";

fn started(w: &mut World, h: &str) {
    w.line(json!({"t": "started", "turn": h}));
}

fn echo(w: &mut World, id: &str, h: &str) {
    w.line(json!({"t": "echo", "id": id, "turn": h}));
}

fn request(w: &mut World, req: u64, h: &str) -> u64 {
    w.line(json!({"t": "request", "req": req, "turn": h, "kind": "command", "options": ["accept", "decline"]}));
    w.request()
}

// ---- the table ------------------------------------------------------------------------

fn row_6() {
    let mut w = World::idle();
    w.message(M1, 1);
    w.expect("6", M1, None, State::Waiting);
}

fn row_6c() {
    let mut w = World::idle();
    w.close();
    // A second close of the same generation, under another delivery: it waits for the first.
    w.send(&format!("close:{AGENT}/1+"), What::Close, keeper::CLOSE);
    w.harness_ends();
    w.expect("6c", &format!("close:{AGENT}/1+"), Some(State::Waiting), State::Effect);
}

fn row_7() {
    let mut w = World::idle();
    w.message(M1, 1);
    w.expect("7", M1, Some(State::Waiting), State::Handed);
    assert_eq!(w.r.prompt_writes(M1), 1);
}

fn row_9() {
    let mut w = World::idle();
    started(&mut w, "h1");
    w.stop("order:s1", 1);
    w.stop("order:s2", 1);
    assert_eq!(w.k.state("order:s2"), State::Waiting, "a second stop of one turn waits");
    w.line(json!({"t": "interrupted", "turn": "h1"}));
    w.line(json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    w.expect("9", "order:s2", Some(State::Waiting), State::Moot("turn_ended"));
    // And a close arriving while a message waits.
    let mut w = World::idle();
    started(&mut w, "h1");
    w.message(M1, 1);
    w.close();
    w.expect("9", M1, Some(State::Waiting), State::Moot("agent_closed"));
}

fn row_10() {
    let mut w = World::idle();
    started(&mut w, "h1");
    w.message(M1, 2);
    assert_eq!(w.k.state(M1), State::Waiting);
    w.dead();
    assert_eq!(w.k.state(M1), State::Waiting, "a waiting message outlives its generation");
    w.next();
    assert_eq!(w.k.get(M1).handed_to, Some(2));
    assert_eq!(w.r.prompt_writes(M1), 1);
}

fn row_11() {
    let mut w = World::idle();
    w.message(M1, 1);
    started(&mut w, "h1");
    echo(&mut w, M1, "h1");
    w.expect("11", M1, Some(State::Handed), State::Taken);
    assert_eq!(w.k.get(M1).turn, Some(1), "the turn the echo named");
    // A stop whose interrupt was written: the first step of its evidence.
    let mut w = World::idle();
    started(&mut w, "h1");
    w.stop("order:s1", 1);
    w.line(json!({"t": "interrupted", "turn": "h1"}));
    w.expect("11", "order:s1", Some(State::Handed), State::Taken);
}

fn row_12() {
    let mut w = World::idle();
    w.message(M1, 1);
    let before = w.k.log.len();
    w.reconnect();
    assert!(w.k.log[before..].iter().all(|m| m.id != M1), "{:?}", &w.k.log[before..]);
    assert_eq!(w.writes.get(M1), Some(&1));
    assert_eq!(w.k.state(M1), State::Handed);
}

fn row_13() {
    // An answer the harness took.
    let mut w = World::idle();
    started(&mut w, "h1");
    let seq = request(&mut w, 1, "h1");
    w.answer("order:a1", seq, "accept");
    w.line(json!({"t": "proved", "req": 1}));
    w.expect("13", "order:a1", Some(State::Handed), State::Effect);
    // A close whose processes are gone.
    let mut w = World::idle();
    w.close();
    w.harness_ends();
    w.expect("13", &format!("close:{AGENT}/1"), Some(State::Handed), State::Effect);
}

fn row_14() {
    // A message the harness refused outright.
    let mut w = World::idle();
    w.message(M1, 1);
    w.line(json!({"t": "refused", "id": M1, "error": "no"}));
    w.expect("14", M1, Some(State::Handed), State::NoEffect("refused"));
    // An answer the harness refused.
    let mut w = World::idle();
    started(&mut w, "h1");
    let seq = request(&mut w, 1, "h1");
    w.answer("order:a1", seq, "accept");
    w.line(json!({"t": "withdrawn", "req": 1}));
    w.expect("14", "order:a1", Some(State::Handed), State::NoEffect("refused"));
}

fn row_14a() {
    // A request the sidecar cannot read, though it stated it carries its kind.
    let mut w = World::idle();
    started(&mut w, "h1");
    let seq = request(&mut w, 1, "h1");
    w.answer("order:a1", seq, "no-such-option");
    w.expect("14a", "order:a1", Some(State::Handed), State::Waiting);
    assert_eq!(w.k.get("order:a1").not_made, vec![1]);
    // A message that reaches a sidecar whose harness is gone.
    let mut w = World::idle();
    w.hold = true;
    w.message(M1, 1);
    w.hold = false;
    w.line(json!({"t": "fail", "reason": "it broke"}));
    w.deliver();
    w.expect("14a", M1, Some(State::Handed), State::Waiting);
    // ... and the next generation writes it, once (B4: the attempt and its record are of one
    // generation).
    w.dead();
    w.next();
    assert_eq!(w.k.get(M1).handed_to, Some(2));
    assert_eq!(w.k.state(M1), State::Handed);
    assert_eq!(w.r.prompt_writes(M1), 1, "the next generation writes it");
    // A generation killed after it accepted the request and before anything else: the row
    // `accepted` with no outcome is no attempt, and the next generation writes it once.
    let mut w = World::idle();
    w.hold = true;
    w.message(M1, 1);
    w.hold = false;
    let conn = rusqlite::Connection::open(&w.path).unwrap();
    conn.execute("INSERT INTO action(id, generation, kind, target, state, outcome, seq, at) VALUES (?1, 1, 'prompt', '{}', 'accepted', NULL, NULL, 't')", [M1]).unwrap();
    drop(conn);
    w.held.clear();
    w.dead();
    w.expect("17", M1, Some(State::Handed), State::Waiting);
    w.next();
    assert_eq!(w.k.state(M1), State::Handed);
    assert_eq!(w.r.prompt_writes(M1), 1, "the next generation writes it");
}

fn row_15() {
    let mut w = World::idle();
    w.message(M1, 1);
    w.harness_ends();
    w.expect("15", M1, Some(State::Handed), State::Unknown);
    // A stop written, no reply to its interrupt, and the harness dies: not knowable
    // (decision 121).
    let mut w = World::idle();
    started(&mut w, "h1");
    w.stop("order:s1", 1);
    w.harness_ends();
    w.expect("15", "order:s1", Some(State::Handed), State::Unknown);
}

fn row_16() {
    // A message whose `ask` comes after the sidecar read a close.
    let mut w = World::idle();
    w.hold = true;
    w.message(M1, 1);
    w.hold = false;
    w.close();
    w.deliver();
    w.expect("16", M1, Some(State::Handed), State::Moot("agent_closed"));
    // A stop whose turn ended before it was read.
    let mut w = World::idle();
    started(&mut w, "h1");
    w.hold = true;
    w.stop("order:s1", 1);
    w.line(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    w.deliver();
    w.expect("16", "order:s1", Some(State::Handed), State::Moot("turn_ended"));
}

fn row_17() {
    // The mark and no echo: cannot be confirmed.
    let mut w = World::idle();
    w.message(M1, 1);
    w.dead();
    w.expect("17", M1, Some(State::Handed), State::Unknown);
    // No mark: back to waiting, and a later generation takes it.
    let mut w = World::idle();
    w.hold = true;
    w.message(M1, 1);
    w.hold = false;
    w.dead();
    w.expect("17", M1, Some(State::Handed), State::Waiting);
    w.next();
    assert_eq!(w.k.get(M1).handed_to, Some(2));
    assert_eq!(w.r.prompt_writes(M1), 1);
    // A file that cannot be read is no evidence.
    let mut w = World::idle();
    w.message(M1, 1);
    let path = w.path.clone();
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    w.dead();
    w.expect("17", M1, Some(State::Handed), State::Unknown);
    // A stop with no mark: its turn went with its generation.
    let mut w = World::idle();
    started(&mut w, "h1");
    w.hold = true;
    w.stop("order:s1", 1);
    w.dead();
    w.expect("17", "order:s1", Some(State::Handed), State::Moot("turn_ended"));
    // The echo, and output never sent: the file's own `used` row decides.
    let mut w = World::idle();
    w.message(M1, 1);
    started(&mut w, "h1");
    echo(&mut w, M1, "h1");
    w.connected = false;
    w.r.step(Input::Disconnected);
    w.r.harness(json!({"t": "output", "turn": "h1", "text": "hi"}));
    w.dead();
    w.expect("21", M1, Some(State::Taken), State::Effect);
    // The echo's own row cannot be read, its action row and its `used` can: the join of
    // `used` to the echo is the action row's (B3), and the file decides.
    let mut w = World::idle();
    w.message(M1, 1);
    w.connected = false;
    w.r.step(Input::Disconnected);
    w.r.harness(json!({"t": "started", "turn": "h1"}));
    w.r.harness(json!({"t": "echo", "id": M1, "turn": "h1"}));
    w.r.harness(json!({"t": "output", "turn": "h1", "text": "hi"}));
    rusqlite::Connection::open(&w.path).unwrap().execute("UPDATE event SET body = '{' WHERE kind = 'outcome'", []).unwrap();
    w.dead();
    w.expect("17", M1, Some(State::Handed), State::Effect);
    // A `used` that cannot be joined to its echo (it names another turn) is evidence of
    // nothing: that delivery stays unknown, and the others are settled all the same.
    let mut w = World::idle();
    w.message(M1, 1);
    started(&mut w, "h1");
    echo(&mut w, M1, "h1");
    w.hold = true;
    w.stop("order:s1", 1);
    w.hold = false;
    w.deliver();
    w.connected = false;
    w.r.step(Input::Disconnected);
    w.r.harness(json!({"t": "output", "turn": "h1", "text": "hi"}));
    rusqlite::Connection::open(&w.path).unwrap().execute("UPDATE event SET body = json_set(body, '$.turn', 7) WHERE kind = 'used'", []).unwrap();
    w.dead();
    w.expect("17", M1, Some(State::Taken), State::Unknown);
    w.expect("17", "order:s1", Some(State::Handed), State::Unknown);
    // The evidence of a delivery is the rows that match its whole identity (generation,
    // action, the echo's turn). An earlier `used` that names the later message, in another
    // turn, is not its evidence and does not end the search: the later message's own
    // `used` proves it.
    const M2: &str = "prompt:m2/human";
    let mut w = World::idle();
    w.message(M1, 1);
    started(&mut w, "h1");
    echo(&mut w, M1, "h1");
    w.line(json!({"t": "output", "turn": "h1", "text": "one"}));
    w.line(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    w.message(M2, 1);
    w.connected = false;
    w.r.step(Input::Disconnected);
    w.r.harness(json!({"t": "started", "turn": "h2"}));
    w.r.harness(json!({"t": "echo", "id": M2, "turn": "h2"}));
    w.r.harness(json!({"t": "output", "turn": "h2", "text": "two"}));
    w.r.harness(json!({"t": "ended", "turn": "h2", "how": "completed"}));
    let first_used: i64 = rusqlite::Connection::open(&w.path).unwrap().query_row("SELECT MIN(seq) FROM event WHERE kind = 'used'", [], |r| r.get(0)).unwrap();
    rusqlite::Connection::open(&w.path).unwrap().execute("UPDATE event SET body = json_set(body, '$.action', ?2) WHERE seq = ?1", rusqlite::params![first_used, M2]).unwrap();
    w.dead();
    w.expect("21", M2, Some(State::Taken), State::Effect);
    // A stored `used` that matches no delivery of that generation contributes nothing, and
    // the replay goes on: the message and the stop are settled by what the file shows.
    let mut w = World::idle();
    w.message(M1, 1);
    started(&mut w, "h1");
    echo(&mut w, M1, "h1");
    w.hold = true;
    w.stop("order:s1", 1);
    w.hold = false;
    w.deliver();
    w.connected = false;
    w.r.step(Input::Disconnected);
    w.r.harness(json!({"t": "output", "turn": "h1", "text": "hi"}));
    rusqlite::Connection::open(&w.path).unwrap().execute("UPDATE event SET body = json_set(body, '$.action', 'prompt:m9/human') WHERE kind = 'used'", []).unwrap();
    w.dead();
    w.expect("17", M1, Some(State::Taken), State::Unknown);
    w.expect("17", "order:s1", Some(State::Handed), State::Unknown);
    // The position is the last row read, whether or not it gave a notice: a last page that
    // holds only an unreadable row moves it past that row.
    let mut w = World::idle();
    w.message(M1, 1);
    w.connected = false;
    w.r.step(Input::Disconnected);
    let head = Reader::open(&w.path).unwrap().head().unwrap();
    rusqlite::Connection::open(&w.path).unwrap().execute("INSERT INTO event(seq, generation, turn, kind, at, body) VALUES (?1, 1, 4294967297, 'compacted', 't', '{}')", [head as i64 + 1]).unwrap();
    w.dead();
    assert_eq!(w.k.position.get(&1).copied(), Some(head + 1), "the position is the last row read");
}

fn row_18a() {
    let mut w = World::idle();
    w.hold = true;
    w.close();
    w.dead();
    w.expect("18a", &format!("close:{AGENT}/1"), Some(State::Handed), State::Effect);
}

fn row_21() {
    let mut w = World::idle();
    w.message(M1, 1);
    started(&mut w, "h1");
    echo(&mut w, M1, "h1");
    w.line(json!({"t": "output", "turn": "h1", "text": "hi"}));
    w.expect("21", M1, Some(State::Taken), State::Effect);
    let used: Vec<u32> = w.r.sent.iter().filter_map(|f| match f {
        ToDaemon::Used { action, turn, .. } if action == M1 => Some(*turn),
        _ => None,
    }).collect();
    assert_eq!(used, vec![1], "one `used`, in the turn of the echo");
    // A stop that ended its turn: the turn's end names it.
    let mut w = World::idle();
    started(&mut w, "h1");
    w.stop("order:s1", 1);
    w.line(json!({"t": "interrupted", "turn": "h1"}));
    w.line(json!({"t": "ended", "turn": "h1", "how": "interrupted"}));
    w.expect("21", "order:s1", Some(State::Taken), State::Effect);
}

fn row_22() {
    let mut w = World::idle();
    w.message(M1, 1);
    started(&mut w, "h1");
    echo(&mut w, M1, "h1");
    w.line(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    w.expect("22", M1, Some(State::Taken), State::NoEffect("no_output"));
    // A turn's end is evidence for every delivery echoed in it: a late echo of an earlier
    // message in the same turn, before or after the current one's, takes nothing from it.
    for late_first in [false, true] {
        const M2: &str = "prompt:m2/human";
        let mut w = World::idle();
        w.message(M1, 1);
        // The user stops the span the write began; the adapter finds nothing to interrupt.
        w.stop("order:s1", 1);
        assert_eq!(w.k.state(M1), State::Unknown);
        w.message(M2, 1);
        assert_eq!(w.k.state(M2), State::Handed);
        started(&mut w, "h1");
        if late_first {
            echo(&mut w, M1, "h1");
            echo(&mut w, M2, "h1");
        } else {
            echo(&mut w, M2, "h1");
            echo(&mut w, M1, "h1");
        }
        w.line(json!({"t": "ended", "turn": "h1", "how": "completed"}));
        w.expect("22", M2, Some(State::Taken), State::NoEffect("no_output"));
        assert_eq!(w.k.state(M1), State::Unknown, "a late echo alone moves nothing");
    }
    // A stop written, and its turn ended another way (decision 120).
    let mut w = World::idle();
    started(&mut w, "h1");
    w.stop("order:s1", 1);
    w.line(json!({"t": "ended", "turn": "h1", "how": "completed"}));
    w.expect("22", "order:s1", Some(State::Taken), State::NoEffect("ended_otherwise"));
}

fn row_23() {
    let mut w = World::idle();
    w.message(M1, 1);
    started(&mut w, "h1");
    echo(&mut w, M1, "h1");
    w.harness_ends();
    w.expect("23", M1, Some(State::Taken), State::Unknown);
    // A stop whose interrupt's reply was read, and the harness dies before the turn's end:
    // the reply proves the write only; how the turn ended is not known (B2).
    let mut w = World::idle();
    started(&mut w, "h1");
    w.stop("order:s1", 1);
    w.line(json!({"t": "nothing", "turn": "h1"}));
    w.expect("11", "order:s1", Some(State::Handed), State::Taken);
    w.harness_ends();
    w.expect("23", "order:s1", Some(State::Taken), State::Unknown);
}

fn row_25() {
    let mut w = World::idle();
    w.message(M1, 1);
    // The user stops the span the write began, and the adapter finds nothing to interrupt.
    w.stop("order:s1", 1);
    assert_eq!(w.k.state(M1), State::Unknown);
    started(&mut w, "h1");
    echo(&mut w, M1, "h1");
    assert_eq!(w.k.state(M1), State::Unknown, "a late echo alone moves nothing");
    w.line(json!({"t": "output", "turn": "h1", "text": "hi"}));
    w.expect("25", M1, Some(State::Unknown), State::Effect);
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

/// One row of delivery.md section 4 as the table says it: its kinds and the states it ends
/// in (a row that leaves the state as it is ends in none).
fn doc_rows() -> HashMap<String, (HashSet<&'static str>, HashSet<String>)> {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/design/next/delivery.md")).unwrap();
    let section = text.split("## 4. The transitions").nth(1).unwrap().split("\n### ").next().unwrap();
    let mut out = HashMap::new();
    for line in section.lines() {
        let cells: Vec<&str> = line.split(" | ").collect();
        let Some(row) = cells.first().and_then(|c| c.strip_prefix("| ")) else { continue };
        if !row.chars().next().is_some_and(|c| c.is_ascii_digit()) || cells.len() < 8 {
            continue;
        }
        let kinds: HashSet<&'static str> = match cells[3] {
            "all" => ["M", "A", "St", "C"].into(),
            k => ["M", "A", "St", "C"].into_iter().filter(|n| k.split(' ').any(|x| x == *n)).collect(),
        };
        let to: HashSet<String> = cells[6].split('`').skip(1).step_by(2).map(str::to_owned).collect();
        out.insert(row.to_owned(), (kinds, to));
    }
    out
}

fn kind_code(k: keeper::Kind) -> &'static str {
    match k {
        keeper::Kind::Message => "M",
        keeper::Kind::Answer => "A",
        keeper::Kind::Stop => "St",
        keeper::Kind::Close => "C",
    }
}

fn state_name(s: &State) -> &'static str {
    match s {
        State::Waiting => "waiting",
        State::Handed => "handed",
        State::Taken => "taken",
        State::Effect => "effect",
        State::NoEffect(_) => "no_effect",
        State::Unknown => "unknown",
        State::TakenBack => "taken_back",
        State::Moot(_) => "moot",
    }
}

thread_local! {
    /// Every move of every world dropped on this thread: its row, its delivery's kind, the
    /// state it went to.
    static MOVES: std::cell::RefCell<Vec<(&'static str, &'static str, &'static str)>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl Drop for World {
    fn drop(&mut self) {
        let moves: Vec<_> = self.k.log.iter().map(|m| (m.row, kind_code(self.k.get(&m.id).kind), state_name(&m.to))).collect();
        MOVES.with(|all| all.borrow_mut().extend(moves));
    }
}

/// What the cases do that delivery.md section 4 does not say yet, because the rows that say
/// it are rewritten on the other branch of this work (a stop's evidence in two steps: rows
/// 11 and 21 to 23 gain the stop). Each entry must be one the document lacks: once it says
/// it, the entry goes.
const PENDING: &[(&str, &str, &str)] = &[("11", "St", "taken"), ("21", "St", "effect"), ("22", "St", "no_effect"), ("23", "St", "unknown")];

#[test]
fn each_row_moves_the_kinds_to_the_states_delivery_md_says() {
    for (_, case) in ROWS {
        let _ = std::panic::catch_unwind(case);
    }
    let doc = doc_rows();
    let moves = MOVES.with(|all| all.borrow().clone());
    let mut differ: Vec<(&str, &str, &str)> = moves
        .into_iter()
        .filter(|(row, kind, to)| match doc.get(*row) {
            Some((kinds, ends)) => !kinds.contains(kind) || !ends.contains(*to),
            None => true,
        })
        .collect();
    differ.sort();
    differ.dedup();
    assert_eq!(differ, PENDING, "the rows the cases move and delivery.md section 4 differ (row, kind, state)");
}

#[test]
fn the_table_has_every_row_of_delivery_md() {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/design/next/delivery.md")).unwrap();
    let section = text.split("## 4. The transitions").nth(1).unwrap().split("\n### ").next().unwrap();
    let doc: HashSet<String> = section.lines().filter_map(|l| l.strip_prefix("| ")?.split(" |").next().filter(|n| n.chars().next().is_some_and(|c| c.is_ascii_digit())).map(str::to_owned)).collect();
    let here: HashSet<String> = ROWS.iter().map(|(r, _)| r.to_string()).chain(DAEMONS.iter().map(|r| r.to_string())).collect();
    assert!(!doc.is_empty());
    assert_eq!(doc, here, "the rows of delivery.md section 4 and the table differ");
}

// ---- random histories -------------------------------------------------------------------

/// The harness as a history plays it, from what it was written.
#[derive(Default)]
struct Harness {
    running: Option<String>,
    turns: u32,
    /// Prompts written and not yet echoed or refused.
    unechoed: Vec<String>,
    /// Its open requests: its id, its turn, and whether an answer was written.
    requests: Vec<(u64, Option<String>, bool)>,
    next_request: u64,
    interrupts: Vec<String>,
    written: usize,
    /// The core knows the quota used up.
    quota: bool,
}

struct History {
    w: World,
    rng: fastrand::Rng,
    h: Harness,
    next_id: u32,
    seed: u64,
    /// The last generation was read as dead: nothing of it is driven again.
    over: bool,
}

impl History {
    fn new(seed: u64) -> History {
        let mut h = History { w: World::new(), rng: fastrand::Rng::with_seed(seed), h: Harness::default(), next_id: 0, seed, over: false };
        h.w.bind();
        h
    }

    /// What the harness was written since it last looked.
    fn read(&mut self) {
        for (v, _) in &self.w.r.written[self.h.written..] {
            match v["t"].as_str() {
                Some("prompt") => self.h.unechoed.push(v["id"].as_str().unwrap().to_owned()),
                Some("stop") => self.h.interrupts.push(v["turn"].as_str().unwrap().to_owned()),
                Some("answer") => {
                    if let Some(r) = self.h.requests.iter_mut().find(|r| Some(r.0) == v["req"].as_u64()) {
                        r.2 = true;
                    }
                }
                _ => {}
            }
        }
        self.h.written = self.w.r.written.len();
    }

    fn line(&mut self, v: Value) {
        match v["t"].as_str() {
            Some("quota") => self.h.quota = true,
            Some("quota_back") => self.h.quota = false,
            _ => {}
        }
        self.w.line(v);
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
        match self.rng.u8(..16) {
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
                    let how = ["completed", "interrupted", "failed"][self.rng.usize(..3)];
                    if how == "interrupted" {
                        let answered: Vec<u64> = self.h.requests.iter().filter(|r| r.1.as_deref() == Some(t.as_str()) && r.2).map(|r| r.0).collect();
                        self.h.requests.retain(|r| !answered.contains(&r.0));
                    }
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
                let id = self.h.next_request;
                let turn = if self.rng.u8(..4) == 0 { None } else { Some(self.turn()) };
                self.h.requests.push((id, turn.clone(), false));
                self.line(json!({"t": "request", "req": id, "turn": turn, "kind": "command", "options": ["accept", "decline"]}));
            }
            10 if !self.h.requests.is_empty() => {
                let i = self.rng.usize(..self.h.requests.len());
                let (id, turn, answered) = self.h.requests[i].clone();
                if answered {
                    self.h.requests.remove(i);
                    let t = ["proved", "withdrawn"][self.rng.usize(..2)];
                    self.line(json!({"t": t, "req": id}));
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
        match self.rng.u8(..20) {
            0..=9 => self.w.message(&format!("prompt:m{id}/human"), self.rng.u32(1..=4)),
            10..=13 => {
                let turn = self.w.take.as_ref().and_then(|s| s.turn).unwrap_or_else(|| self.rng.u32(1..=self.h.turns.max(1)));
                self.w.stop(&format!("order:s{id}"), turn);
            }
            14..=17 => {
                let open = self.w.take.as_ref().map(|s| s.open.clone()).unwrap_or_default();
                if let Some(&request) = open.get(self.rng.usize(..open.len().max(1))) {
                    let option = if self.rng.u8(..8) == 0 { "no-such-option" } else { ["accept", "decline"][self.rng.usize(..2)] };
                    self.w.answer(&format!("order:a{id}"), request, option);
                }
            }
            18 if self.rng.u8(..6) == 0 => self.w.close(),
            _ => {}
        }
    }

    /// The generation is over (its sidecar exited, or was killed): the keeper reads its file,
    /// and the next one binds, until four have run.
    fn generation_over(&mut self) -> bool {
        self.w.dead();
        self.h = Harness::default();
        if self.w.g >= 4 || self.w.k.fence == Some(self.w.g) {
            self.over = true;
            return false;
        }
        self.w.next();
        true
    }

    fn step(&mut self) -> bool {
        match self.rng.u8(..100) {
            0..=29 => self.daemon_step(),
            30..=33 => {
                if self.w.connected {
                    self.w.r.step(Input::Disconnected);
                    self.w.connected = false;
                } else {
                    self.w.bind();
                }
            }
            34 => {
                // An `ask` on its way is lost; the next binding's `owed` gives it.
                self.w.hold = !self.w.hold;
                if !self.w.hold {
                    self.w.held.clear();
                }
            }
            35 if !self.w.held.is_empty() => self.w.deliver(),
            36 if self.rng.u8(..4) == 0 => self.w.harness_ends(),
            37 if self.rng.u8(..6) == 0 => return self.generation_over(),
            _ if self.w.r.exited.is_none() => self.harness_step(),
            _ => {}
        }
        if self.w.r.exited.is_some() {
            return self.generation_over();
        }
        self.check_take();
        true
    }

    /// A take follows every change of situation: with the binding up and nothing waiting
    /// to be sent, the latest `take` is the situation as the file and the harness show it.
    fn check_take(&self) {
        let w = &self.w;
        if !w.connected || w.r.exited.is_some() {
            return;
        }
        let rows = all_rows(&w.path);
        let mine: Vec<_> = rows.iter().filter(|r| r.generation == w.g).collect();
        let up = mine.iter().any(|r| r.kind == "launch") && !w.ending;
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
        let (turn, open) = if up { (turn, open) } else { (None, Vec::new()) };
        let want = Situation { free: up && turn.is_none() && !self.h.quota, turn, open };
        if w.take.as_ref() != Some(&want) && std::env::var("DELIVERY_SEED").is_ok() {
            for r in &mine {
                eprintln!("{} {} {} {}", r.seq, r.turn, r.kind, r.body);
            }
        }
        assert_eq!(w.take.as_ref(), Some(&want), "[take] seed {}: the latest take is not the situation", self.seed);
    }

    /// Both sides quiet: the last generation is closed, and nothing is left in progress.
    fn finish(&mut self) {
        if self.over {
            return self.ended();
        }
        if self.w.r.exited.is_none() {
            if !self.w.connected {
                self.w.bind();
            }
            self.w.hold = false;
            self.w.deliver();
            if self.w.k.fence != Some(self.w.g) {
                self.w.close();
            }
            if self.w.r.exited.is_none() {
                self.w.harness_ends();
            }
        }
        self.w.dead();
        self.ended();
    }

    /// Nothing is left in progress once the last generation is known dead.
    fn ended(&self) {
        for d in &self.w.k.deliveries {
            assert!(!d.state.in_progress(), "[end] {} is still {:?} once its generation is known dead", d.id, d.state);
        }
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
        Err(_) => (0..std::env::var("DELIVERY_HISTORIES").ok().and_then(|n| n.parse().ok()).unwrap_or(300)).collect(),
    };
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
        assert!(run.is_ok(), "seed {seed} failed");
    }
}
