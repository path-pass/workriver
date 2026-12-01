//! The core under random histories (sidecar.md 4.4: the core is a function of one input, so a
//! test can drive it in any order it chooses). A seeded generator plays the daemon and the
//! harness; every history is replayable from its seed (`SIDECAR_SEED=<n>` runs that one
//! alone, `SIDECAR_HISTORIES=<n>` sets how many). After every step the invariants below are
//! checked against what the core returned and what its file holds.

mod common;

use std::collections::{HashMap, HashSet};

use common::*;
use serde_json::{Value, json};
use workriver_sidecar::core::notice::notice_of;
use workriver_sidecar::core::{Effect, Input, Timer};
use workriver_sidecar::file::{Page, Reader, Row, Step};
use workriver_sidecar::protocol::{CloseOutcome, FromDaemon, How, Request, ToDaemon, What};

/// The harness as the test plays it: what it has told the core.
#[derive(Default)]
struct Harness {
    up: bool,
    running: Option<String>,
    turns: u32,
    /// Prompts written to it and not yet echoed or refused.
    unconfirmed: Vec<String>,
    /// Its requests: its id, its harness turn, whether it was resolved.
    requests: Vec<(u64, Option<String>, bool)>,
    next_request: u64,
    /// Stops written to it, by harness turn.
    interrupts: Vec<String>,
    quota: bool,
    gone: bool,
    /// The requests an answer was written to.
    answered: HashSet<u64>,
}

struct History {
    _dir: tempfile::TempDir,
    rng: fastrand::Rng,
    r: Rig,
    h: Harness,
    generation: u32,
    /// The head of the file before this generation: no notice at or below it is ever sent.
    before: u64,
    connected: bool,
    events_sent: bool,
    /// The `after` of this connection's `events`, and the frames sent on it since.
    after: Option<u64>,
    since: usize,
    next_id: u32,
    /// Every request the daemon has published: what it would owe again.
    asked: Vec<Request>,
    /// The effects already checked.
    checked: usize,
    close_read: bool,
    prompt_writes: HashMap<String, usize>,
    /// The prompt written and without an outcome, as the core's frames say.
    possibly: HashSet<String>,
    seed: u64,
}

impl History {
    fn new(seed: u64) -> History {
        let mut rng = fastrand::Rng::with_seed(seed);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.sqlite");
        // A third of the histories start on a file that already holds a generation, which
        // ended in a `stopped`.
        let generation = if rng.u8(..3) == 0 {
            let mut old = Rig::on(&path, 1);
            old.up();
            old.owed(vec![prompt("prompt:old/human", 1, "x")]);
            old.step(Input::Ended { reason: Some("gone".into()), group: CloseOutcome::default() });
            2
        } else {
            1
        };
        let before = Reader::open(&path).map(|r| r.head().unwrap()).unwrap_or(0);
        let r = Rig::on(&path, generation);
        History {
            _dir: dir,
            rng,
            r,
            h: Harness::default(),
            generation,
            before,
            connected: false,
            events_sent: false,
            after: None,
            since: 0,
            next_id: 0,
            asked: Vec::new(),
            checked: 0,
            close_read: false,
            prompt_writes: HashMap::new(),
            possibly: HashSet::new(),
            seed,
        }
    }

    fn fail(&self, what: &str) -> ! {
        panic!("seed {}: {what}\neffects: {:#?}", self.seed, &self.r.effects[self.r.effects.len().saturating_sub(30)..]);
    }

    fn line(&mut self, v: Value) {
        self.r.harness(v);
    }

    fn new_request(&mut self) -> Request {
        self.next_id += 1;
        let g = self.generation;
        let id = self.next_id;
        let pick = self.rng.u8(..20);
        let req = match pick {
            0..=9 => prompt(&format!("prompt:m{id}/human"), g, "p"),
            10..=13 => {
                let turn = self.rng.u32(0..=self.h.turns.max(1) + 1);
                stop(&format!("order:s{id}"), g, turn)
            }
            14..=16 => {
                let rows = Reader::open(&self.r.path).unwrap().page(Page::End, 500).unwrap();
                let reqs: Vec<u64> = rows.iter().filter(|r| r.kind == "request").map(|r| r.seq).collect();
                let target = if reqs.is_empty() { 1 } else { reqs[self.rng.usize(..reqs.len())] };
                answer(&format!("order:a{id}"), g, target, if self.rng.bool() { "accept" } else { "decline" })
            }
            17 => Request { action: format!("order:u{id}"), generation: g, what: What::Unsupported(json!({"rewind": {}})) },
            18 => prompt(&format!("prompt:m{id}/human"), g + 1, "other generation"),
            _ => close(g),
        };
        self.asked.push(req.clone());
        req
    }

    fn step(&mut self) {
        let n = self.rng.u8(..100);
        match n {
            0..=4 => {
                if self.connected {
                    self.r.step(Input::Disconnected);
                    self.end_connection();
                    self.connected = false;
                } else {
                    self.r.step(Input::Connected);
                    self.connected = true;
                    self.events_sent = false;
                    self.since = self.r.sent.len();
                    // The daemon's `owed` is the whole set it still owes: a random subset of
                    // what it asked, as a restart or a refreshed set would give.
                    let owed: Vec<Request> = self.asked.iter().filter(|_| self.rng.bool()).cloned().collect();
                    self.r.owed(owed);
                    let head = Reader::open(&self.r.path).map(|r| r.head().unwrap()).unwrap_or(0);
                    let after = if head == 0 { 0 } else { self.rng.u64(0..=head) };
                    self.after = Some(after);
                    self.r.frame(FromDaemon::Events { after });
                    self.events_sent = true;
                }
            }
            5..=24 if self.connected && self.events_sent => {
                let req = if !self.asked.is_empty() && self.rng.u8(..5) == 0 { self.asked[self.rng.usize(..self.asked.len())].clone() } else { self.new_request() };
                self.r.ask(req);
            }
            25..=27 if self.connected => {
                let owed: Vec<Request> = self.asked.iter().filter(|_| self.rng.bool()).cloned().collect();
                self.r.owed(owed);
            }
            28..=29 => {
                self.r.step(Input::Timer(Timer::Flush));
            }
            30 => {
                self.r.step(Input::Timer(Timer::Head));
            }
            31 if self.rng.u8(..10) == 0 => {
                // The harness dies.
                if self.h.up && !self.h.gone {
                    self.h.gone = true;
                    self.r.step(Input::Ended { reason: Some("died".into()), group: CloseOutcome::default() });
                }
            }
            32 if self.rng.u8(..10) == 0 => {
                self.r.step(Input::Signal);
            }
            33 if self.rng.u8(..10) == 0 && self.connected && self.events_sent => {
                let then = ["close", "after_turn", "stay", "unknown"][self.rng.usize(..4)];
                self.r.frame(FromDaemon::Refused { reason: "protocol".into(), speaks: Some(vec![2]), then: Some(then.into()) });
                self.r.step(Input::Disconnected);
                self.end_connection();
                self.connected = false;
            }
            _ => self.harness_step(),
        }
        self.take_writes();
        self.check();
    }

    /// What the harness does next, as it might.
    fn harness_step(&mut self) {
        if !self.h.up || self.h.gone {
            if !self.h.up && self.r.effects.iter().any(|e| matches!(e, Effect::StartHarness(_))) && !self.h.gone {
                self.r.step(Input::Spawned { pid: 1, start: 1, pgid: 1, sid: 1 });
                self.h.up = true;
                self.line(json!({"t": "up", "session": "s", "model": "m", "version": "v"}));
            }
            return;
        }
        match self.rng.u8(..16) {
            0 => {
                if self.h.running.is_none() {
                    self.h.turns += 1;
                    let t = format!("h{}", self.h.turns);
                    self.h.running = Some(t.clone());
                    self.line(json!({"t": "started", "turn": t}));
                }
            }
            1..=3 => {
                if let Some(p) = self.h.unconfirmed.first().cloned() {
                    self.h.unconfirmed.remove(0);
                    let t = match &self.h.running {
                        Some(t) => t.clone(),
                        None => {
                            self.h.turns += 1;
                            let t = format!("h{}", self.h.turns);
                            self.h.running = Some(t.clone());
                            self.line(json!({"t": "started", "turn": t}));
                            t
                        }
                    };
                    self.line(json!({"t": "echo", "id": p, "turn": t}));
                }
            }
            4 => {
                if let Some(p) = self.h.unconfirmed.first().cloned() {
                    self.h.unconfirmed.remove(0);
                    self.line(json!({"t": "refused", "id": p, "error": "no"}));
                }
            }
            5..=6 => {
                if let Some(t) = self.h.running.take() {
                    let how = ["completed", "interrupted", "failed"][self.rng.usize(..3)];
                    if self.h.quota {
                        self.line(json!({"t": "quota"}));
                    }
                    self.line(json!({"t": "ended", "turn": t, "how": how}));
                    if how == "interrupted" {
                        // An answered request of a turn that ends interrupted is over for the
                        // sidecar, `resolved` or not (5.5, the third row).
                        let answered = self.h.answered.clone();
                        self.h.requests.retain(|(id, turn, _)| !(turn.as_ref() == Some(&t) && answered.contains(id)));
                    }
                }
            }
            7 => {
                if let Some(t) = self.h.interrupts.pop() {
                    if self.h.running.as_ref() == Some(&t) {
                        self.line(json!({"t": "interrupted", "turn": t}));
                        self.h.running = None;
                        self.line(json!({"t": "ended", "turn": t, "how": "interrupted"}));
                        let answered = self.h.answered.clone();
                        self.h.requests.retain(|(id, turn, _)| !(turn.as_ref() == Some(&t) && answered.contains(id)));
                    } else {
                        self.line(json!({"t": "nothing", "turn": t}));
                    }
                }
            }
            8 => {
                self.h.next_request += 1;
                let id = self.h.next_request;
                let turn = self.h.running.clone();
                self.h.requests.push((id, turn.clone(), false));
                self.line(json!({"t": "request", "req": id, "turn": turn, "kind": "command", "options": ["accept", "decline"]}));
            }
            9 => {
                if !self.h.requests.is_empty() {
                    let i = self.rng.usize(..self.h.requests.len());
                    let (id, _, _) = self.h.requests.remove(i);
                    self.line(json!({"t": "resolved", "req": id}));
                }
            }
            10 => {
                // Evidence about an answer it was given: the request is over for it.
                if let Some(i) = self.h.requests.iter().position(|(id, _, _)| self.h.answered.contains(id)) {
                    let (id, _, _) = self.h.requests.remove(i);
                    let t = ["proved", "withdrawn"][self.rng.usize(..2)];
                    self.line(json!({"t": t, "req": id}));
                }
            }
            11 => {
                if let Some(t) = self.h.running.clone() {
                    self.line(json!({"t": "item", "turn": t}));
                }
            }
            12 => self.line(json!({"t": "say", "text": "hello"})),
            13 => {
                self.h.quota = !self.h.quota;
                if !self.h.quota {
                    self.line(json!({"t": "quota_back"}));
                }
            }
            14 => self.line(json!({"t": "strange", "req": 99, "method": "x"})),
            _ => self.line(json!({"t": "compacted"})),
        }
    }

    /// What the core wrote to the harness, as the harness reads it.
    fn take_writes(&mut self) {
        for (v, _) in std::mem::take(&mut self.r.written) {
            match v["t"].as_str() {
                Some("prompt") => {
                    // Never a prompt while a turn of the harness runs or a request of it is
                    // open, as the harness itself told the core.
                    if self.h.running.is_some() || !self.h.requests.is_empty() {
                        self.fail(&format!("a prompt written while {:?} runs and {:?} are open", self.h.running, self.h.requests));
                    }
                    self.h.unconfirmed.push(v["id"].as_str().unwrap().to_owned())
                }
                Some("stop") => self.h.interrupts.push(v["turn"].as_str().unwrap().to_owned()),
                Some("answer") => {
                    self.h.answered.insert(v["req"].as_u64().unwrap());
                }
                _ => {}
            }
        }
    }

    fn end_connection(&mut self) {
        // What a connection carried after its `events`: exactly this generation's notice
        // rows above max(after, the generation's floor), in `seq` order (3.5).
        let Some(after) = self.after.take() else { return };
        let sent: Vec<u64> = self.r.sent[self.since..].iter().filter(|f| !matches!(f, ToDaemon::Outcome { again: true, .. })).filter_map(ToDaemon::seq).collect();
        let rows = all_rows(&self.r);
        let floor = rows.iter().find(|r| r.generation == self.generation).map(|r| r.seq - 1).unwrap_or(self.before).max(self.before);
        let from = after.max(floor);
        let last = sent.last().copied().unwrap_or(from);
        let want: Vec<u64> = rows.iter().filter(|r| r.generation == self.generation && r.seq > from && r.seq <= last && notice_of(r).is_some()).map(|r| r.seq).collect();
        if sent != want {
            self.fail(&format!("the connection carried {sent:?}, the file's suffix is {want:?} (after {after}, floor {floor})"));
        }
    }

    fn check(&mut self) {
        let effects = self.r.effects[self.checked..].to_vec();
        self.checked = self.r.effects.len();
        for e in &effects {
            match e {
                Effect::Commit(tx) => {
                    for a in &tx.actions {
                        if a.kind == "close" {
                            self.close_read = true;
                        }
                        if a.state == Step::PossiblyIssued && a.kind == "prompt" && a.outcome.is_none() {
                            self.possibly.insert(a.id.clone());
                        }
                        if a.outcome.is_some() {
                            self.possibly.remove(&a.id);
                        }
                    }
                }
                Effect::EndHarness => self.close_read = true,
                Effect::Write { action: Some(a), bytes } => {
                    // Nothing is written to a harness after a close was read.
                    if self.close_read {
                        self.fail(&format!("a write after a close was read: {a}"));
                    }
                    let v: Value = serde_json::from_slice(bytes).unwrap();
                    if v["t"] == "prompt" {
                        // One effect per request.
                        let n = self.prompt_writes.entry(a.clone()).or_default();
                        *n += 1;
                        if *n > 1 {
                            self.fail(&format!("{a} written twice"));
                        }
                        // Durable `possibly_issued` before the write.
                        if !self.possibly.contains(a) {
                            self.fail(&format!("{a} written without its possibly_issued committed"));
                        }
                    }
                }
                Effect::Write { action: None, .. } if self.close_read => self.fail("a write after a close was read"),
                _ => {}
            }
        }
        // No prompt while a turn runs, a request is open or another prompt is unconfirmed:
        // from the core's own file, the prompt rows are each at a moment when its own view
        // had nothing under way, which `turn` rows show: a prompt always begins a span.
        let rows = all_rows(&self.r);
        let mine: Vec<&Row> = rows.iter().filter(|r| r.generation == self.generation).collect();
        let mut open_span = false;
        let mut last_turn = 0;
        for r in &mine {
            match (r.kind.as_str(), r.body["phase"].as_str()) {
                ("turn", Some("started")) => {
                    if open_span {
                        self.fail(&format!("a span began inside a span at {}", r.seq));
                    }
                    if r.turn != last_turn + 1 {
                        self.fail(&format!("turn {} after {last_turn}", r.turn));
                    }
                    last_turn = r.turn;
                    open_span = true;
                }
                ("turn", Some("ended")) => {
                    if r.turn == last_turn {
                        open_span = false;
                    }
                }
                ("prompt", _) if r.turn != last_turn => self.fail(&format!("a prompt outside the span it began at {}", r.seq)),
                _ => {}
            }
        }
        // One outcome per action, a promotion from "in doubt" to done aside.
        let mut outcomes: HashMap<String, Vec<How>> = HashMap::new();
        for r in &mine {
            if r.kind == "outcome" {
                outcomes.entry(r.body["action"].as_str().unwrap().to_owned()).or_default().push(serde_json::from_value(r.body["how"].clone()).unwrap());
            }
        }
        for (a, list) in &outcomes {
            let ok = matches!(&list[..], [_] | [How::InDoubt(_), How::Done(_)]);
            if !ok {
                self.fail(&format!("{a} has outcomes {list:?}"));
            }
        }
        // No notice of an earlier generation is ever sent.
        if self.r.sent.iter().filter_map(ToDaemon::seq).any(|s| s <= self.before) {
            self.fail("a notice of an earlier generation was sent");
        }
    }

    /// Both sides quiet: a close, then every request has exactly one outcome.
    fn finish(&mut self) {
        if self.r.exited.is_none() {
            if !self.connected {
                self.r.step(Input::Connected);
                self.connected = true;
            }
            self.r.owed(vec![close(self.generation)]);
            self.r.frame(FromDaemon::Events { after: 0 });
            if self.r.exited.is_none() {
                self.r.step(Input::Ended { reason: None, group: CloseOutcome::default() });
            }
            if self.r.exited.is_none() {
                self.r.step(Input::Timer(Timer::Exit));
            }
        }
        self.take_writes();
        self.check();
        if self.r.exited.is_none() {
            self.fail("the sidecar did not exit after its close");
        }
        let conn = rusqlite::Connection::open(&self.r.path).unwrap();
        let mut stmt = conn.prepare("SELECT id, outcome FROM action WHERE generation = ?1").unwrap();
        let open: Vec<String> = stmt.query_map([self.generation], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))).unwrap().filter_map(Result::ok).filter(|(_, o)| o.is_none()).map(|(i, _)| i).collect();
        if !open.is_empty() {
            self.fail(&format!("requests without an outcome once both sides are quiet: {open:?}"));
        }
    }
}

fn all_rows(r: &Rig) -> Vec<Row> {
    let reader = Reader::open(&r.path).unwrap();
    let mut out = Vec::new();
    let mut after = 0;
    loop {
        let page = reader.page(Page::After(after), 500).unwrap();
        let Some(last) = page.last() else { break };
        after = last.seq;
        out.extend(page);
    }
    out
}

#[test]
fn the_core_keeps_its_invariants_under_random_histories() {
    let seeds: Vec<u64> = match std::env::var("SIDECAR_SEED") {
        Ok(s) => vec![s.parse().unwrap()],
        Err(_) => (0..std::env::var("SIDECAR_HISTORIES").ok().and_then(|n| n.parse().ok()).unwrap_or(150)).collect(),
    };
    for seed in seeds {
        let mut h = History::new(seed);
        for _ in 0..120 {
            if h.r.exited.is_some() {
                break;
            }
            h.step();
        }
        h.finish();
    }
}
