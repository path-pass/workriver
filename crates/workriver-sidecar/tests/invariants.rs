//! The sidecar under random histories (sidecar.md 4.4: the core is a function of one input,
//! so a test can drive it in any order it chooses). A seeded generator plays the daemon and
//! the harness; the test is the loop: it runs the real core, performs each effect it returns
//! in order (a commit is durable when it is performed), runs the real writer of the harness's
//! input over a real OS pipe that the model harness reads, and the real machine that ends the
//! harness's group, on a clock of its own whose looks at the group may come late.
//! `SIDECAR_SEED=<n>` selects the generator seed. The pipe's writer runs concurrently;
//! on failure the test prints the path to its trace. Set `SIDECAR_REPLAY` to that path
//! to repeat the observed pipe schedule and verify every input and time seen by the core.
//! `SIDECAR_HISTORIES` sets the number of seeds, `SIDECAR_ONLY` selects an invariant,
//! and `SIDECAR_KEEP_GOING` collects every failing seed.
//!
//! The model harness is a process of its own: between any two effects the loop performs it
//! may read its input. After every step the invariants below are checked against what the
//! core returned, what its file holds, what the harness itself read and said, what signals its
//! processes got, and what the process table shows. None of them names a scenario: each says
//! what must always hold.
//!
//! The daemon here hands a new prompt only in answer to a `take` that said `free`, as the
//! keeper does (delivery.md, B4); some of those it delivers late, after the situation may
//! have changed. Every other request it sends when it likes: a stop, an answer, a close, one
//! asked again, a set of `owed`.

mod common;
#[path = "common/history_trace.rs"]
mod history_trace;
use history_trace::{Observation, Trace};

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::Read as _;
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use common::*;
use serde_json::{Value, json};
use workriver_sidecar::core::{Effect, Input, Timer};
use workriver_sidecar::file::{Item, Page, Read as Query, Reader, Row, Step, Tx};
use workriver_sidecar::host::ending::{CLOSE_ALL, CLOSE_TERM, Ending, TICK};
use workriver_sidecar::host::tied::{self, Moment};
use workriver_sidecar::process::Identity;
use workriver_sidecar::process::scripted::Scripted;
use workriver_sidecar::process::ChildHold;
use workriver_sidecar::process::set::{Daemon, Set};
use workriver_sidecar::host::input::Pipe;
use workriver_sidecar::protocol::{CloseOutcome, Done, FromDaemon, How, Request, ToDaemon, What};
use workriver_sidecar::testing::fake::Fake;

const LEADER: u32 = 100;
const MEMBER: u32 = 101;
/// The sidecar and the daemon, as the scripted table shows them.
const SIDECAR: u32 = 50;
const DAEMON: u32 = 40;
const MARK: &str = "a1/1/000000000000";

fn os_pipe() -> (File, File) {
    let mut fds = [0; 2];
    // SAFETY: pipe fills two descriptors, each then owned by one file.
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    // SAFETY: the descriptors are fresh.
    unsafe { (File::from_raw_fd(fds[0]), File::from_raw_fd(fds[1])) }
}

/// Reads up to `n` bytes, waiting at most `wait` in all; with whether the input ended.
fn read_some(f: &mut File, n: usize, wait: Duration) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let until = Instant::now() + wait;
    while out.len() < n {
        let left = until.saturating_duration_since(Instant::now());
        let mut p = libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd.
        if unsafe { libc::poll(&mut p, 1, left.as_millis() as i32) } <= 0 {
            return (out, false);
        }
        let mut buf = vec![0; (n - out.len()).min(1 << 16)];
        match f.read(&mut buf) {
            Ok(0) | Err(_) => return (out, true),
            Ok(k) => out.extend_from_slice(&buf[..k]),
        }
    }
    (out, false)
}

/// The harness and its processes, as the test plays them.
#[derive(Default)]
struct Harness {
    up: bool,
    running: Option<String>,
    turns: u32,
    unconfirmed: Vec<String>,
    /// Its open requests: its id, its harness turn, and whether it waits on it (rule C's
    /// predicate: one that holds nothing may have a limit). Its ids are not the adapter's
    /// numbers (they start at 101), so a word read by the wrong one names nothing.
    requests: Vec<(u64, Option<String>, bool)>,
    next_request: u64,
    /// Answered requests it resolved and has said no word of the answer about yet: the
    /// adapter's number of each.
    awaiting_word: Vec<u64>,
    /// Answers it said `unproved` of, by number: it may still prove one late.
    doubted: Vec<u64>,
    /// Stops it has read, by harness turn.
    interrupts: Vec<String>,
    /// Told used up and not yet told back.
    quota: bool,
    /// The answers it has read: its id of the request → the adapter's number the answer
    /// carried, and the index in `said` at that moment.
    answered: HashMap<u64, (u64, usize)>,
    /// Everything it said, in order: (what, the line).
    said: Vec<(String, Value)>,
    /// The turns it reported interrupted (by a reply or by their end).
    interrupted: HashSet<String>,
    // Its input.
    rd: Option<File>,
    issued: VecDeque<Vec<u8>>,
    read_bytes: u64,
    eof: bool,
    closed_its_input: bool,
    written_after_closing: bool,
    // Its processes.
    leader: bool,
    member: bool,
    ignores_term: bool,
    exits_on_eof: bool,
    /// Listing the table fails: never (0), every second look (1), always (2).
    lookup_fails: u8,
    stdout_closed: bool,
    chatty: bool,
}

/// The end of the harness's processes under way, as the loop runs it.
struct End {
    e: Ending,
    /// What it ends, as the loop's reads took it (6.0, rule A).
    set: Set,
    /// What each process was sent, over every look.
    sent: HashMap<u32, Vec<libc::c_int>>,
    started: Instant,
    /// Looks at the group so far, and those at or after the deadline.
    looks: u32,
    past: u32,
    /// What the group's processes were sent.
    term: bool,
    kill: bool,
}

struct History {
    _dir: tempfile::TempDir,
    rng: fastrand::Rng,
    r: Rig,
    h: Harness,
    generation: u32,
    before: u64,
    seed: u64,
    trace: Trace,
    step_no: usize,
    // The loop.
    now: Instant,
    /// Where `now` began: the core is given the time since then with each input.
    start: Instant,
    timers: HashMap<Timer, Instant>,
    pipe: Option<Pipe>,
    /// The loop closed the pipe: nothing more goes into it.
    pipe_closed: bool,
    pipe_failed: Arc<AtomicBool>,
    ending: Option<End>,
    /// The looks at the group come late in this history (a loop busy elsewhere).
    late: bool,
    /// A history aimed at the close's fence: its prompts are large, its harness reads
    /// little, a close tends to come while a large write is under way with a prefix of it in
    /// the pipe, and the harness reads right after the file first says a close is under way.
    focus: bool,
    /// The fence was taken at the effect just performed.
    fenced_now: bool,
    looks: u64,
    last_look_failed: bool,
    /// What the pipe had written at the moment the file first said a close was under way (or
    /// the harness was being ended): from then on no byte may reach the harness that was not
    /// in its pipe.
    fence: Option<u64>,
    /// The latest moment the sidecar may still be at its close or its harness's end (6.1, 2.8).
    budget: Option<Instant>,
    exit_at: Option<Instant>,
    started_harness: bool,
    /// The leader was reaped: the loop holds no harness any more.
    reaped: bool,
    // The daemon.
    connected: bool,
    events_sent: bool,
    after: Option<u64>,
    since: usize,
    /// The highest `seq` the present connection carried, from its `events` on.
    cursor: Option<u64>,
    next_id: u32,
    asked: Vec<Request>,
    /// Prompts handed in answer to a free `take` and not yet delivered.
    in_flight: Vec<Request>,
    /// The input being given came from `owed`, or delivered a prompt in flight: a prompt it
    /// writes may join a running turn (sidecar.md 15.6).
    late_ask: bool,
    /// Refused: it takes nothing again.
    no_take: bool,
    /// The present connection was refused: it binds nothing, and carries nothing more.
    refused_here: bool,
    /// The `ask` being given answered a `take` that said `free`.
    ask_free: bool,
    // What was checked.
    close_read: bool,
    prompt_writes: HashMap<String, usize>,
    /// The stops whose interrupt was written.
    stop_writes: HashSet<String>,
    possibly: HashSet<String>,
    /// The harness turns the stops written in each span named.
    stop_turn: HashMap<String, Vec<String>>,
    outcomes_seen: usize,
    told_broken: bool,
    /// Every line the harness said and the core was given, in order.
    lines: Vec<Vec<u8>>,
    /// The adapter joins delta pieces (it may hold one until the next line or its flush).
    join: bool,
    /// The text of every delta piece the harness sent, in order: what the delta rows say once
    /// nothing waits, whatever the adapter joined.
    deltas: String,
    /// Nothing the core was given is still waiting to be committed.
    durable: bool,
    /// Frames handed to the present connection (`hello` included), how many of them it said
    /// it sent, and an earlier count it may still say (a writer whose queue emptied then).
    handed: u64,
    taken: u64,
    early: Option<u64>,
    /// The harness turn the harness has named and that runs, by the test's own reading of
    /// 4.5 (decision 137): a `take` states the span only while there is one; and the span
    /// each harness turn was first named in.
    named: Option<String>,
    named_in: HashMap<String, Option<u32>>,
}

/// Whether a committed transaction says a close is under way (6.1 steps 1 and 2).
fn says_close(tx: &Tx) -> bool {
    tx.actions.iter().any(|a| a.kind == "close")
        || tx.rows.iter().any(|r| match r.kind.as_str() {
            "outcome" => r.body["how"] == json!({"not_written": "closed"}) || r.body["how"] == json!({"in_doubt": "gone"}),
            "settled" => r.body["how"] == "gone",
            "closed" => true,
            _ => false,
        })
}

impl History {
    fn new(trace: Trace) -> History {
        let seed = trace.seed;
        let mut rng = fastrand::Rng::with_seed(seed);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.sqlite");
        let generation = if rng.u8(..3) == 0 {
            let mut old = Rig::on(&path, 1);
            old.up();
            old.owed(vec![prompt("prompt:old/human", 1, "x")]);
            old.step(Input::Ended { reason: Some("gone".into()), group: CloseOutcome::default(), unlisted: false, left: CLOSE_ALL });
            2
        } else {
            1
        };
        let before = Reader::open(&path).map(|r| r.head().unwrap()).unwrap_or(0);
        let join = rng.u8(..3) == 0;
        let mut r = Rig::with(&path, generation, if join { Fake::joining() } else { Fake::default() });
        // Half the histories play the connection's pace themselves.
        r.drains = rng.bool();
        let h = Harness {
            ignores_term: rng.u8(..3) == 0,
            exits_on_eof: rng.u8(..4) != 0,
            lookup_fails: [0, 0, 0, 0, 0, 1, 1, 2][rng.usize(..8)],
            member: rng.u8(..3) == 0,
            chatty: rng.u8(..3) == 0,
            ..Harness::default()
        };
        let late = rng.u8(..3) == 0;
        let focus = rng.u8(..3) == 0;
        let start = Instant::now();
        History {
            _dir: dir,
            rng,
            r,
            h,
            generation,
            before,
            seed,
            trace,
            step_no: 0,
            now: start,
            start,
            timers: HashMap::new(),
            pipe: None,
            pipe_closed: false,
            pipe_failed: Arc::new(AtomicBool::new(false)),
            ending: None,
            late,
            focus,
            fenced_now: false,
            looks: 0,
            last_look_failed: false,
            fence: None,
            budget: None,
            exit_at: None,
            started_harness: false,
            reaped: false,
            connected: false,
            events_sent: false,
            after: None,
            since: 0,
            cursor: None,
            next_id: 0,
            asked: Vec::new(),
            in_flight: Vec::new(),
            late_ask: false,
            no_take: false,
            refused_here: false,
            ask_free: false,
            close_read: false,
            prompt_writes: HashMap::new(),
            stop_writes: HashSet::new(),
            possibly: HashSet::new(),
            stop_turn: HashMap::new(),
            outcomes_seen: 0,
            told_broken: false,
            lines: Vec::new(),
            join,
            deltas: String::new(),
            durable: true,
            handed: 0,
            taken: 0,
            early: None,
            named: None,
            named_in: HashMap::new(),
        }
    }

    fn fail(&self, what: &str) -> ! {
        panic!("seed {} step {}: {what}\nlast effects: {:#?}", self.seed, self.step_no, &self.r.effects[self.r.effects.len().saturating_sub(12)..]);
    }

    /// A broken invariant, by its name. `SIDECAR_ONLY=<name>` checks that one alone, so
    /// each can be shown failing on its own.
    fn violate(&self, name: &str, what: &str) {
        if self.trace.only.as_deref().is_some_and(|only| only != name) {
            return;
        }
        self.fail(&format!("[{name}] {what}"));
    }

    /// One input, and everything that follows from it, performed in order; with a connection
    /// that takes every frame at once, its `Drained` too.
    fn input(&mut self, i: Input) {
        let mut next = Some(i);
        for _ in 0..1000 {
            let Some(i) = next.take() else { return };
            let sent = self.one(i);
            if self.r.drains && sent && self.r.exited.is_none() {
                self.taken = self.handed;
                next = Some(drained(self.handed));
            }
        }
    }

    /// Gives the core one input and performs what it returns, one effect after the other, as
    /// the loop does; between two of them the harness may read. Whether a frame was sent.
    fn one(&mut self, i: Input) -> bool {
        let flush = matches!(i, Input::Timer(Timer::Flush));
        if i == Input::Connected {
            (self.handed, self.taken, self.early) = (0, 0, None);
        }
        // The core's time is the loop's (a request's limit is an instant of it, 4.5).
        self.r.not_before(self.now.duration_since(self.start));
        self.trace.input(self.now.duration_since(self.start), &i);
        let effects = self.r.feed(i);
        // Output alone is committed by the flush timer (or at the end), not line by line.
        let exiting = effects.iter().any(|e| matches!(e, Effect::Exit(_)));
        for e in &effects {
            if let Effect::Commit(tx) = e
                && !flush
                && !exiting
                && tx.actions.is_empty()
                && !tx.rows.is_empty()
                && tx.rows.iter().all(|r| matches!(r.kind.as_str(), "message" | "delta" | "reasoning" | "tool" | "other" | "frame") || (r.kind == "notice" && r.body["level"] == "stderr"))
            {
                self.violate("batch", "output rows committed on their own, before the flush timer");
            }
        }
        let mut sent = false;
        for e in &effects {
            self.check_effect(e);
            self.r.perform(e);
            self.perform(e);
            if let Effect::Send(f) = e {
                sent = true;
                self.on_sent(f);
            }
            // The harness is a process of its own: it may read at any moment; in a history aimed
            // at the fence, always right after the file first says a close is under way.
            let barrier = std::mem::take(&mut self.fenced_now) && self.focus;
            let odds = if self.focus { 30 } else { 3 };
            if self.pipe.is_some() && (barrier || self.rng.u8(..odds) == 0) {
                self.read_input(1);
            }
        }
        if flush {
            self.durable = true;
        }
        // A sidecar that exits on its connection before its close's time is up has been told
        // that every frame it handed was sent, its last notice included.
        if exiting && self.connected && self.events_sent && !self.budget.is_some_and(|b| self.now >= b) && self.taken < self.handed {
            self.violate("taken", &format!("it exited when the connection had said {} of the {} frames it was handed were sent", self.taken, self.handed));
        }
        if exiting && self.exit_at.is_none() {
            self.exit_at = Some(self.now);
            self.durable = true;
        }
        sent
    }

    /// The connection says it sent the first `taken` frames handed to it.
    fn drain(&mut self, taken: u64) {
        self.taken = self.taken.max(taken);
        self.input(drained(taken));
    }

    fn drain_all(&mut self) {
        self.drain(self.handed);
    }

    fn line(&mut self, v: Value) {
        if !self.h.leader || self.r.exited.is_some() {
            return;
        }
        let t = v["t"].as_str().unwrap_or_default().to_owned();
        self.h.said.push((t.clone(), v.clone()));
        let line = v.to_string().into_bytes();
        self.lines.push(line.clone());
        // Every piece the harness sent, by the test's own reading of the fake.
        match t.as_str() {
            "delta" => self.deltas.push_str(v["text"].as_str().unwrap_or_default()),
            "mixed" => self.deltas.push('x'),
            _ => {}
        }
        self.durable = false;
        let known = v["turn"].as_str().map(|h| (h.to_owned(), self.named_in.get(h).copied()));
        self.input(Input::Line(line));
        // What names a harness turn (4.5): `started` of a turn that is not of an ended span;
        // the echo or a request of a turn not seen before. Its `ended` ends it.
        if let Some((h, seen)) = known {
            let open = self.open_span();
            match (t.as_str(), seen) {
                ("started", Some(span)) if span != open => {}
                // A request that holds nothing names no harness turn (4.5).
                ("request", None) if v["holds"] == false => {}
                ("started", _) | ("echo" | "request", None) => {
                    self.named_in.entry(h.clone()).or_insert(open);
                    self.named = Some(h);
                }
                ("ended", _) if self.named.as_deref() == Some(h.as_str()) => self.named = None,
                _ => {}
            }
        }
        if t == "usable" {
            self.check_usable();
        }
    }

    // ---- the loop: effects, timers, the group --------------------------------------

    fn perform(&mut self, e: &Effect) {
        match e {
            Effect::SetTimer(t, after) => {
                self.timers.insert(*t, self.now + *after);
            }
            Effect::StartHarness(_) if !self.started_harness => {
                self.started_harness = true;
                let (rd, wr) = os_pipe();
                let failed = self.pipe_failed.clone();
                self.pipe = Some(Pipe::new(wr, Box::new(move |_| failed.store(true, Ordering::SeqCst))).unwrap());
                self.h.rd = Some(rd);
                self.h.leader = true;
                self.h.up = true;
                self.input(Input::Spawned { pid: LEADER, start: Some(1), pgid: LEADER, sid: LEADER, boot: Some("b".into()) });
                self.line(json!({"t": "up", "session": "s", "model": "m", "version": "v"}));
            }
            Effect::Commit(tx) => {
                // Durable now. The first word of a close in the file is the fence.
                if self.fence.is_none() && says_close(tx) {
                    self.fence_now();
                    self.fenced_now = true;
                }
            }
            Effect::Write { bytes, .. } => {
                if let Some(p) = &self.pipe
                    && !self.pipe_closed
                {
                    if self.h.closed_its_input {
                        self.h.written_after_closing = true;
                    }
                    self.h.issued.push_back(bytes.clone());
                    p.write(bytes.clone());
                }
            }
            Effect::Fence => {
                if let Some(p) = &mut self.pipe {
                    p.close();
                    self.pipe_closed = true;
                }
            }
            Effect::EndHarness { .. } => {
                if let Some(p) = &mut self.pipe {
                    p.end();
                    self.pipe_closed = true;
                }
                if self.fence.is_none() {
                    self.fence_now();
                }
                // As the loop does: the snapshot before anything else, with the ties certain
                // now; a close while the end of 2.8 runs adds to its set.
                let leader_lives = self.ending.as_ref().is_none_or(|e| !e.e.leader_gone());
                let held = self.started_harness && !self.reaped;
                let snap = self.snapshot(Moment::Close { leader_lives });
                match &mut self.ending {
                    Some(end) => end.set.join(snap),
                    None => self.begin_end(if held { Ending::new(self.now, CLOSE_TERM) } else { Ending::without_leader(self.now) }, snap),
                }
            }
            _ => {}
        }
    }

    fn fence_now(&mut self) {
        let Observation::Written(n) = self.trace.observe(|| Observation::Written(self.pipe.as_ref().map(Pipe::written).unwrap_or(0))) else { panic!("expected pipe fence") };
        self.fence = Some(n);
        self.budget.get_or_insert(self.now + CLOSE_ALL);
    }

    fn begin_end(&mut self, e: Ending, set: Set) {
        self.budget.get_or_insert(self.now + CLOSE_ALL);
        self.ending = Some(End { e, set, sent: HashMap::new(), started: self.now, looks: 0, past: 0, term: false, kill: false });
    }

    /// The table as it is now: the sidecar, the daemon, the leader while it is not reaped
    /// (exited and held once it ends), the member while it runs. A look counts here: listing
    /// fails as the history says.
    fn table(&mut self) -> Scripted {
        self.looks += 1;
        self.last_look_failed = match self.h.lookup_fails {
            0 => false,
            1 => self.looks.is_multiple_of(2),
            _ => true,
        };
        let t = Scripted::new("b");
        t.unlist(self.last_look_failed);
        let marked: &[(&str, &str)] = &[("WORKRIVER_AGENT", MARK)];
        t.add(DAEMON, 1, DAEMON, DAEMON, 1, Some(&[("HOME", "/h")]));
        t.add(SIDECAR, DAEMON, SIDECAR, SIDECAR, 1, Some(marked));
        let dies_at = if self.h.ignores_term { libc::SIGKILL } else { libc::SIGTERM };
        if self.started_harness && !self.reaped {
            t.add(LEADER, SIDECAR, LEADER, LEADER, 1, Some(marked));
            let exited = !self.h.leader;
            t.edit(LEADER, |p| {
                p.row.exited = exited;
                p.dies_at = Some(dies_at);
            });
        }
        if self.h.member {
            t.add(MEMBER, if self.h.leader { LEADER } else { 1 }, LEADER, LEADER, 2, Some(marked));
            t.edit(MEMBER, |p| p.dies_at = Some(dies_at));
        }
        t
    }

    /// One read of the table, with the ties `moment` asks, as the loop takes it.
    fn snapshot(&mut self, moment: Moment) -> Set {
        let t = self.table();
        let leader = (self.started_harness && !self.reaped).then(|| (ChildHold::new(LEADER), Some(1)));
        let look = tied::look_for(SIDECAR, Daemon::fixed(Ok(Identity { pid: DAEMON, start: 1, boot: "b".into() })), MARK, leader, moment, None);
        Set::read(&t, look.clone()).unwrap_or_else(|why| Set::held_only(look, why))
    }

    /// When the loop next wakes for itself: the core's timers and the end of the group.
    fn wake(&self) -> Option<Instant> {
        self.timers.values().copied().chain(self.ending.as_ref().map(|e| e.e.next_due())).min()
    }

    fn due_timers(&mut self) -> Vec<Timer> {
        let mut due: Vec<Timer> = self.timers.iter().filter(|(_, at)| **at <= self.now).map(|(t, _)| *t).collect();
        due.sort_by_key(|t| match t {
            Timer::Flush => (0, 0),
            Timer::Head => (1, 0),
            Timer::Adapter(n) => (2, u64::from(*n)),
            Timer::Exit => (3, 0),
            Timer::Request(n) => (4, *n),
        });
        if self.trace.shuffle_timers {
            self.rng.shuffle(&mut due);
        }
        due
    }

    /// The next outside event comes `d` from now: what the loop does for itself before it.
    fn advance(&mut self, d: Duration) {
        let until = self.now + d;
        for _ in 0..10_000 {
            let Some(w) = self.wake().filter(|w| *w <= until.max(self.now)) else { break };
            if self.r.exited.is_some() {
                break;
            }
            self.now = self.now.max(w);
            for t in self.due_timers() {
                self.timers.remove(&t);
                self.input(Input::Timer(t));
            }
            if self.ending.as_ref().is_some_and(|e| e.e.next_due() <= self.now) {
                // A loop busy elsewhere looks late, the first look most of all.
                if self.late {
                    let first = self.ending.as_ref().is_some_and(|e| e.looks == 0);
                    let late = if first && self.rng.u8(..3) != 0 { self.rng.u64(3000..7000) } else { self.rng.u64(0..150) };
                    self.now += Duration::from_millis(late);
                }
                self.tick_group();
            }
        }
        self.now = self.now.max(until);
        // A write the harness's input could not take is told to the core, as the loop does.
        let Observation::Broken(broken) = self.trace.observe(|| Observation::Broken(self.pipe_failed.load(Ordering::SeqCst))) else { panic!("expected pipe status") };
        if broken && !self.told_broken && self.r.exited.is_none() {
            self.told_broken = true;
            self.input(Input::InputBroken { reason: "a write failed".into() });
        }
    }

    /// One look at the end, as the loop takes it: the set read for what is gone, the
    /// machine's acts done on the set, one process a signal; what the signals ended is the
    /// harness's processes ended.
    fn tick_group(&mut self) {
        let Some(mut end) = self.ending.take() else { return };
        let t = self.table();
        end.looks += 1;
        let deadline = end.started + CLOSE_ALL;
        if self.now >= deadline {
            end.past += 1;
        }
        let left = end.e.deadline().saturating_duration_since(self.now);
        let held = self.started_harness && !self.reaped;
        for sig in end.e.moment(self.now) {
            if sig == libc::SIGKILL {
                end.kill = true;
            } else {
                end.term = true;
            }
            end.set.rescan(&t);
            end.set.signal(&t, sig);
        }
        // Decided on what is read after the signals.
        let gone = end.set.gone(&t);
        let finished = end.e.finish(self.now, gone, self.h.stdout_closed || !held);
        for (pid, sig) in t.sends() {
            end.sent.entry(pid).or_default().push(sig);
        }
        // What the signals ended.
        if self.h.member && !t.alive(MEMBER) {
            self.h.member = false;
        }
        if self.h.leader && !t.alive(LEADER) {
            self.h.leader = false;
            self.h.stdout_closed = true;
            end.e.leader_exited("ended by a signal".into());
        }
        let killed = |pid: u32| end.sent.get(&pid).is_some_and(|s| s.contains(&libc::SIGKILL));
        // An entry the set could not act on (the daemon not named, say) is reported
        // unverifiable and never signalled again: "group" holds it to being reported.
        let shown = end.set.outcome(&self.table()).unverifiable;
        let in_set = |pid: u32| end.set.entries().iter().any(|e| e.id().pid == pid) && !shown.iter().any(|p| p.pid == pid);
        // The forced end is forced: past its deadline, what still runs of the set has been
        // sent KILL.
        for pid in [LEADER, MEMBER] {
            let runs = if pid == LEADER { self.h.leader } else { self.h.member };
            if self.now >= deadline && runs && in_set(pid) && !killed(pid) && finished.is_none() {
                // KILL is given at this look or the next; past that it is a failure.
                if end.past >= 2 {
                    self.violate("kill", &format!("a look {:?} after the end began left {pid} running and never sent it KILL", self.now.duration_since(end.started)));
                }
            }
        }
        let Some(f) = finished else {
            // It ends by its deadline: the second look at or after it at the latest (the first
            // may give KILL its moment).
            if end.past >= 2 {
                self.violate("deadline", &format!("the end is still going {:?} after it began, {} looks past its deadline", self.now.duration_since(end.started), end.past));
            }
            self.ending = Some(end);
            return;
        };
        for pid in [LEADER, MEMBER] {
            let runs = if pid == LEADER { self.h.leader } else { self.h.member };
            if runs && in_set(pid) && !killed(pid) {
                self.violate("kill", &format!("the end finished with {pid} of its set running and never sent it KILL"));
            }
        }
        // What the loop reports, from the set: what still runs is never left out, or what
        // could not be read is said.
        let t = self.table();
        let group = end.set.outcome(&t);
        let has = |l: &[workriver_sidecar::protocol::Process], pid| l.iter().any(|p| p.pid == pid);
        if self.h.member && !has(&group.alive, MEMBER) && !has(&group.unverifiable, MEMBER) && group.incomplete.is_empty() {
            self.violate("group", "the end reported its processes without one that still ran, and nothing it could not read");
        }
        if self.h.leader && !has(&group.alive, LEADER) {
            self.violate("group", "the end reported its leader gone while it still ran");
        }
        let clean = group.alive.is_empty() && group.unverifiable.is_empty();
        let incomplete = !group.incomplete.is_empty();
        let head = Reader::open(&self.r.path).map(|r| r.head().unwrap()).unwrap_or(0);
        if f.leader.is_some() {
            // The loop lets go of a harness whose leader it reaped: its input with it.
            self.reaped = true;
            if let Some(p) = &mut self.pipe {
                p.end();
                self.pipe_closed = true;
            }
        }
        self.input(Input::Ended { reason: f.leader, group, unlisted: incomplete, left });
        // What could not be read at the end is never recorded as a clean end with nothing
        // to say so.
        if clean && incomplete {
            let said = all_rows(&self.r).iter().any(|r| r.seq > head && r.kind == "notice" && r.body["show"] == true);
            if !said {
                self.violate("group", "what the end needed could not all be read, and the record shows a clean end with nothing to say so");
            }
        }
    }

    /// The harness dies by itself: its leader exits, and the loop ends its group (2.8).
    fn harness_dies(&mut self) {
        if !self.h.leader {
            return;
        }
        self.h.leader = false;
        self.h.stdout_closed = true;
        // Its group's members, taken while it is held: no marker sweep (2.8).
        if self.ending.is_none() {
            let set = self.snapshot(Moment::Died);
            self.begin_end(Ending::new(self.now, Duration::ZERO), set);
        }
        if let Some(end) = &mut self.ending {
            end.e.leader_exited("exited with status 1".into());
        }
    }

    // ---- the daemon --------------------------------------------------------------

    fn new_request(&mut self) -> Request {
        self.next_id += 1;
        let g = self.generation;
        let id = self.next_id;
        match self.rng.u8(..20) {
            0..=9 => {
                let text = if self.focus || self.rng.bool() { "p".repeat(self.rng.usize(70_000..200_000)) } else { "p".into() };
                prompt(&format!("prompt:m{id}/human"), g, &text)
            }
            10..=13 => {
                let turn = self.rng.u32(0..=self.h.turns.max(1) + 1);
                stop(&format!("order:s{id}"), g, turn)
            }
            14..=16 => {
                // Mostly a request that is open, as the daemon would answer one.
                let rows = all_rows(&self.r);
                let settled: HashSet<u64> = rows.iter().filter(|r| r.kind == "settled").filter_map(|r| r.body["request"].as_u64()).collect();
                let open: Vec<u64> = rows.iter().filter(|r| r.kind == "request" && !settled.contains(&r.seq)).map(|r| r.seq).collect();
                let all: Vec<u64> = rows.iter().filter(|r| r.kind == "request").map(|r| r.seq).collect();
                let reqs = if !open.is_empty() && self.rng.u8(..4) != 0 { open } else { all };
                let target = if reqs.is_empty() { 1 } else { reqs[self.rng.usize(..reqs.len())] };
                answer(&format!("order:a{id}"), g, target, if self.rng.bool() { "accept" } else { "decline" })
            }
            17 => Request { action: format!("order:u{id}"), generation: g, what: What::Unsupported(json!({"rewind": {}})) },
            18 => prompt(&format!("prompt:m{id}/human"), g + 1, "other generation"),
            _ => close(g),
        }
    }

    /// The latest `take` of the present connection said `free`.
    fn free(&self) -> bool {
        self.r.sent[self.since.min(self.r.sent.len())..].iter().rev().find_map(|f| match f {
            ToDaemon::Take { free, .. } => Some(*free),
            _ => None,
        }) == Some(true)
    }

    fn ask(&mut self, req: Request, late: bool) {
        if !self.asked.iter().any(|q| q.action == req.action) {
            self.asked.push(req.clone());
        }
        self.late_ask = late;
        self.ask_free = late || self.free();
        self.input(Input::Frame(FromDaemon::Ask { request: req }));
        self.late_ask = false;
        self.ask_free = false;
    }

    fn connect(&mut self, owed: Vec<Request>) {
        self.input(Input::Connected);
        self.check_hello();
        self.connected = true;
        self.since = self.r.sent.len();
        self.late_ask = true;
        self.input(Input::Frame(FromDaemon::Owed { requests: owed }));
        self.late_ask = false;
        let head = Reader::open(&self.r.path).map(|r| r.head().unwrap()).unwrap_or(0);
        let after = if head == 0 { 0 } else { self.rng.u64(0..=head) };
        self.after = Some(after);
        self.cursor = Some(after.max(self.floor()));
        self.input(Input::Frame(FromDaemon::Events { after }));
        self.events_sent = true;
    }

    fn disconnect(&mut self) {
        self.end_connection();
        self.input(Input::Disconnected);
        self.connected = false;
        self.events_sent = false;
        self.cursor = None;
    }

    /// The `seq` just before this generation's first row (3.5).
    fn floor(&self) -> u64 {
        let rows = all_rows_raw(&self.r);
        rows.iter().find(|r| r.generation == self.generation).map(|r| r.seq - 1).unwrap_or(rows.last().map(|r| r.seq).unwrap_or(0)).max(self.before)
    }

    // ---- one step ------------------------------------------------------------------

    fn step(&mut self) {
        self.step_no += 1;
        let ending = self.ending.is_some();
        // A chatty harness talks every few ms while its group is ended.
        let d = if ending && self.h.chatty { Duration::from_millis(self.rng.u64(1..20)) } else { Duration::from_millis(self.rng.u64(1..400)) };
        self.advance(d);
        if self.r.exited.is_some() {
            return;
        }
        if self.ending.is_some() && self.h.chatty && self.h.leader {
            if self.rng.u8(..6) == 0 {
                self.harness_request();
            } else {
                self.line(json!({"t": "say", "text": "still here"}));
            }
            self.read_input(4);
            self.check();
            return;
        }
        match self.rng.u8(..100) {
            0..=4 => {
                if self.connected {
                    self.disconnect();
                } else {
                    let owed: Vec<Request> = self.asked.iter().filter(|_| self.rng.bool()).cloned().collect();
                    self.connect(owed);
                }
            }
            5..=24 if self.connected && self.events_sent => {
                // Aimed at the fence: a close while a large write is under way.
                let pending = self.h.issued.iter().any(|w| w.len() > 65_536);
                let req = if self.focus && pending && self.rng.u8(..3) == 0 {
                    close(self.generation)
                } else if !self.asked.is_empty() && self.rng.u8(..5) == 0 { self.asked[self.rng.usize(..self.asked.len())].clone() } else { self.new_request() };
                let new = !self.asked.iter().any(|q| q.action == req.action);
                if new && matches!(req.what, What::Prompt { .. }) && req.generation == self.generation {
                    // A new prompt is handed only to a free `take`; now, or delivered later.
                    if self.free() {
                        if self.rng.u8(..4) == 0 {
                            self.in_flight.push(req);
                        } else {
                            self.ask(req, false);
                        }
                    }
                } else {
                    self.ask(req, false);
                }
            }
            25..=27 if self.connected => {
                let owed: Vec<Request> = self.asked.iter().filter(|_| self.rng.bool()).cloned().collect();
                self.late_ask = true;
                self.input(Input::Frame(FromDaemon::Owed { requests: owed }));
                self.late_ask = false;
            }
            52..=54 if self.connected && self.events_sent && !self.in_flight.is_empty() => {
                let req = self.in_flight.remove(0);
                self.ask(req, true);
            }
            28 if self.rng.u8(..8) == 0 => self.harness_dies(),
            29 if self.rng.u8(..10) == 0 => self.input(Input::Signal),
            30 if self.rng.u8(..4) == 0 && self.connected && self.events_sent => {
                self.input(Input::Frame(FromDaemon::Refused { reason: "protocol".into() }));
                self.refused_here = true;
                self.no_take = true;
                self.disconnect();
            }
            31 if self.rng.u8(..12) == 0 && self.h.leader && !self.h.closed_its_input && self.fence.is_none() => {
                // The harness closes its own input and lives on.
                self.h.closed_its_input = true;
                self.h.rd = None;
            }
            32..=45 if !self.focus || self.rng.u8(..4) == 0 => {
                let n = self.rng.usize(1..4);
                self.read_input(n);
            }
            46..=49 if self.connected => {
                // The connection's word: what it sent, or an earlier count it says late.
                if self.early.is_none() && self.rng.bool() {
                    self.early = Some(self.handed);
                } else {
                    let taken = self.early.take().unwrap_or(self.handed);
                    self.drain(taken);
                }
            }
            50 if self.connected && self.events_sent && !self.asked.is_empty() && self.rng.u8(..3) == 0 => {
                // The daemon publishes again what it knows, many at once.
                for _ in 0..self.rng.usize(50..300) {
                    let req = self.asked[self.rng.usize(..self.asked.len())].clone();
                    self.ask(req, false);
                }
            }
            51 if self.rng.u8(..4) == 0 && self.h.up && self.h.leader => {
                // A burst of output that has notices.
                for _ in 0..self.rng.usize(100..320) {
                    self.line(json!({"t": "compacted"}));
                }
            }
            _ => self.harness_step(),
        }
        if self.ending.is_some() {
            self.read_input(8);
        }
        self.check();
    }

    /// The harness reads its next `n` writes, or, once its pipe was closed or the file said
    /// a close is under way, whatever has reached it.
    fn read_input(&mut self, n: usize) {
        // A harness that is gone reads nothing.
        if !self.h.leader {
            return;
        }
        let Some(mut rd) = self.h.rd.take() else { return };
        if self.fence.is_some() || self.pipe_closed {
            if !self.h.eof {
                let Observation::Read { bytes, eof, .. } = self.trace.observe(|| {
                    let (bytes, eof) = read_some(&mut rd, 1 << 22, Duration::from_millis(3));
                    Observation::Read { bytes: bytes.len(), eof, matched: false }
                }) else { panic!("expected pipe read") };
                self.h.read_bytes += bytes as u64;
                if eof {
                    self.h.eof = true;
                    if self.h.exits_on_eof && self.h.leader {
                        self.h.leader = false;
                        self.h.stdout_closed = true;
                        if let Some(end) = &mut self.ending {
                            end.e.leader_exited("exited with status 0".into());
                        }
                    }
                }
            }
            self.h.rd = Some(rd);
            return;
        }
        for _ in 0..n {
            let Some(next) = self.h.issued.pop_front() else { break };
            let Observation::Read { bytes, matched, .. } = self.trace.observe(|| {
                let (bytes, eof) = read_some(&mut rd, next.len(), Duration::from_secs(2));
                Observation::Read { bytes: bytes.len(), matched: bytes == next, eof }
            }) else { panic!("expected pipe read") };
            self.h.read_bytes += bytes as u64;
            if !matched {
                self.violate("pipe", &format!("the harness read {} bytes where {} were written and no close was read", bytes, next.len()));
                break;
            }
            let v: Value = serde_json::from_slice(&next).unwrap();
            match v["t"].as_str() {
                Some("prompt") => self.h.unconfirmed.push(v["id"].as_str().unwrap().to_owned()),
                Some("stop") => self.h.interrupts.push(v["turn"].as_str().unwrap().to_owned()),
                Some("answer") => {
                    self.h.answered.insert(v["req"].as_u64().unwrap(), (v["instance"].as_u64().unwrap(), self.h.said.len()));
                }
                _ => {}
            }
        }
        self.h.rd = Some(rd);
    }

    /// A request of the harness: one in four holds nothing, and half of those have a limit.
    fn harness_request(&mut self) {
        self.h.next_request += 1;
        let id = self.h.next_request + 100;
        let turn = self.h.running.clone();
        let holds = self.rng.u8(..4) != 0;
        let expires = (!holds && self.rng.bool()).then(|| self.rng.u64(1..2000));
        self.h.requests.push((id, turn.clone(), holds));
        self.line(json!({"t": "request", "req": id, "turn": turn, "kind": "command", "options": ["accept", "decline"], "holds": holds, "expires_ms": expires}));
    }

    fn new_turn(&mut self) -> String {
        self.h.turns += 1;
        let t = format!("h{}", self.h.turns);
        self.h.running = Some(t.clone());
        self.line(json!({"t": "started", "turn": t}));
        t
    }

    fn harness_step(&mut self) {
        if !self.h.up || !self.h.leader {
            return;
        }
        match self.rng.u8(..20) {
            0 => {
                if self.h.running.is_none() {
                    self.new_turn();
                }
            }
            1..=3 => {
                if !self.h.unconfirmed.is_empty() {
                    let p = self.h.unconfirmed.remove(0);
                    let t = match self.h.running.clone() {
                        Some(t) => t,
                        None => self.new_turn(),
                    };
                    self.line(json!({"t": "echo", "id": p, "turn": t}));
                }
            }
            4 => {
                if !self.h.unconfirmed.is_empty() {
                    let p = self.h.unconfirmed.remove(0);
                    self.line(json!({"t": "refused", "id": p, "error": "no"}));
                }
            }
            5..=6 => {
                if let Some(t) = self.h.running.take() {
                    let how = ["completed", "interrupted", "failed"][self.rng.usize(..3)];
                    if self.h.quota {
                        self.line(json!({"t": "unusable", "reason": "quota"}));
                    }
                    if how == "interrupted" {
                        self.h.interrupted.insert(t.clone());
                    }
                    self.line(json!({"t": "ended", "turn": t, "how": how}));
                }
            }
            7 => {
                // A reply to one of the interrupts it read: not always the latest.
                if !self.h.interrupts.is_empty() {
                    let t = self.h.interrupts.remove(self.rng.usize(..self.h.interrupts.len()));
                    if self.h.running.as_ref() == Some(&t) {
                        self.h.interrupted.insert(t.clone());
                        self.line(json!({"t": "interrupted", "turn": t}));
                        self.h.running = None;
                        self.line(json!({"t": "ended", "turn": t, "how": "interrupted"}));
                    } else {
                        let reply = if self.rng.bool() { "interrupted" } else { "nothing" };
                        if reply == "interrupted" {
                            self.h.interrupted.insert(t.clone());
                        }
                        self.line(json!({"t": reply, "turn": t}));
                    }
                }
            }
            8 => {
                self.harness_request();
            }
            9 => {
                if !self.h.requests.is_empty() {
                    let i = self.rng.usize(..self.h.requests.len());
                    let (id, ..) = self.h.requests.remove(i);
                    if let Some((n, _)) = self.h.answered.get(&id) {
                        self.h.awaiting_word.push(*n);
                    }
                    self.line(json!({"t": "resolved", "req": id}));
                }
            }
            10 => {
                // A word about an answer it read, before the request's `resolved`: the request
                // is over for it.
                if let Some(i) = self.h.requests.iter().position(|(id, ..)| self.h.answered.contains_key(id)) {
                    let (id, ..) = self.h.requests.remove(i);
                    let n = self.h.answered[&id].0;
                    let t = ["proved", "answer_refused"][self.rng.usize(..2)];
                    self.line(json!({"t": t, "instance": n}));
                }
            }
            11 => {
                // A word about an answer after its request's `resolved`; or a late proof of
                // one it said `unproved` of.
                if !self.h.awaiting_word.is_empty() && (self.h.doubted.is_empty() || self.rng.bool()) {
                    let n = self.h.awaiting_word.remove(self.rng.usize(..self.h.awaiting_word.len()));
                    let t = ["proved", "answer_refused", "unproved"][self.rng.usize(..3)];
                    if t == "unproved" {
                        self.h.doubted.push(n);
                    }
                    self.line(json!({"t": t, "instance": n}));
                } else if !self.h.doubted.is_empty() {
                    let n = self.h.doubted.remove(self.rng.usize(..self.h.doubted.len()));
                    self.line(json!({"t": "proved", "instance": n}));
                }
            }
            12 => {
                if self.rng.bool() {
                    self.line(json!({"t": "say", "text": "hello"}))
                } else {
                    for _ in 0..self.rng.usize(1..4) {
                        let text = ["he", "llo", " w", "o"][self.rng.usize(..4)];
                        self.line(json!({"t": "delta", "text": text}))
                    }
                }
            }
            13 => {
                self.h.quota = !self.h.quota;
                self.line(if self.h.quota { json!({"t": "unusable", "reason": "quota"}) } else { json!({"t": "usable"}) });
            }
            14 => self.line(json!({"t": "strange", "req": 99, "method": "x"})),
            15 => self.input(Input::Stderr("a warning".into())),
            16 => self.line(json!({"t": "mixed"})),
            17 if self.h.turns > 1 => {
                // The end of an earlier turn, said once more.
                let old = format!("h{}", self.rng.u32(1..self.h.turns));
                if self.h.running.as_deref() != Some(old.as_str()) {
                    self.line(json!({"t": "ended", "turn": old, "how": "completed"}));
                }
            }
            _ => self.line(json!({"t": "compacted"})),
        }
    }

    // ---- the invariants ------------------------------------------------------------

    /// What an effect must be, before it is performed.
    fn check_effect(&mut self, e: &Effect) {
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
            Effect::EndHarness { .. } => self.close_read = true,
            Effect::Write { action, bytes } => {
                // Nothing is written to a harness after a close was read.
                if self.close_read {
                    self.violate("fence", &format!("a write after a close was read: {action:?}"));
                }
                let v: Value = serde_json::from_slice(bytes).unwrap();
                if let Some(a) = action {
                    if v["t"] == "prompt" {
                        let n = self.prompt_writes.entry(a.clone()).or_default();
                        *n += 1;
                        if *n > 1 {
                            self.violate("once", &format!("{a} written twice"));
                        }
                        if !self.possibly.contains(a) {
                            self.violate("record", &format!("{a} written without its possibly_issued committed"));
                        }
                        // A prompt joins a running turn, or comes while a request is open, only
                        // when it was handed before the situation changed or `owed` gave it
                        // (sidecar.md 15.6): never on an `ask` that answered a `take` saying
                        // `free` while the core knew it was not.
                        // A request that holds nothing is not under way (rule C's predicate).
                        if (self.h.running.is_some() || self.h.requests.iter().any(|r| r.2)) && !self.late_ask && !self.ask_free {
                            self.violate("busy", &format!("a prompt written while {:?} runs and {:?} are open, on an ask that answered no free take", self.h.running, self.h.requests));
                        }
                    }
                    if v["t"] == "stop" {
                        self.stop_writes.insert(a.clone());
                        // The span this stop's write is in: the last one begun.
                        let span = all_rows(&self.r).iter().filter(|r| r.generation == self.generation && r.kind == "turn" && r.body["phase"] == "started").map(|r| r.turn).max().unwrap_or(0);
                        self.stop_turn.entry(span.to_string()).or_default().push(v["turn"].as_str().unwrap().to_owned());
                    }
                }
            }
            _ => {}
        }
    }

    /// Every frame handed to the connection counts toward its window, whatever it is; an
    /// outcome given again is at or below what the connection already carried (3.5).
    fn on_sent(&mut self, f: &ToDaemon) {
        self.handed += 1;
        let unacked = self.handed - self.taken;
        if !self.r.drains && unacked > workriver_sidecar::core::WINDOW as u64 {
            self.violate("window", &format!("{unacked} frames handed to the connection beyond what it said it sent"));
        }
        if let ToDaemon::Outcome { seq, again: true, .. } = f
            && self.cursor.is_some_and(|c| *seq > c)
        {
            self.violate("again", &format!("an outcome given again at {seq}, above what the connection carried ({:?})", self.cursor));
        }
        if let Some(s) = f.seq()
            && !matches!(f, ToDaemon::Outcome { again: true, .. })
            && let Some(c) = &mut self.cursor
        {
            *c = (*c).max(s);
        }
    }

    /// `hello.head` is the file's head.
    fn check_hello(&self) {
        let head = Reader::open(&self.r.path).map(|r| r.head().unwrap()).unwrap_or(0);
        match self.r.sent.last() {
            Some(ToDaemon::Hello(h)) if h.head == head => {}
            Some(ToDaemon::Hello(h)) => self.violate("head", &format!("hello says head {} where the file's is {head}", h.head)),
            other => self.fail(&format!("no hello on a connection: {other:?}")),
        }
    }

    /// After the harness can be used again with nothing under way, a state follows `usable`.
    fn check_usable(&self) {
        let rows = all_rows(&self.r);
        let mine: Vec<&Row> = rows.iter().filter(|r| r.generation == self.generation).collect();
        let started = mine.iter().filter(|r| r.kind == "turn" && r.body["phase"] == "started").count();
        let ended: HashSet<u32> = mine.iter().filter(|r| r.kind == "turn" && r.body["phase"] == "ended").map(|r| r.turn).collect();
        if started > ended.len() || self.close_read {
            return;
        }
        let last = mine.iter().rev().find(|r| r.kind == "state" || r.kind == "usable");
        if last.is_some_and(|r| r.kind == "usable") {
            self.violate("usable", "the harness can be used again with nothing under way and no state says so");
        }
    }

    /// What a connection carried after its `events`: exactly this generation's rows that
    /// have a notice (by the test's own reading of 4.3), above max(after, floor) and up to
    /// the file's head, in order, each saying what its row says (3.5). A sidecar that exited
    /// before its close's time was up had carried them all, its last notice included; one
    /// that exited at that time may have carried a prefix of them.
    fn end_connection(&mut self) {
        if self.after.is_none() {
            return;
        }
        // The connection takes what it was handed, until nothing more comes.
        for _ in 0..10_000 {
            if self.r.exited.is_some() {
                break;
            }
            let before = self.r.sent.len();
            self.drain_all();
            if self.r.sent.len() == before {
                break;
            }
        }
        let Some(after) = self.after.take() else { return };
        let rows = all_rows(&self.r);
        let head = rows.last().map(|r| r.seq).unwrap_or(0);
        let floor = rows.iter().find(|r| r.generation == self.generation).map(|r| r.seq - 1).unwrap_or(self.before).max(self.before);
        let from = after.max(floor);
        let want: Vec<Value> = rows.iter().filter(|r| r.generation == self.generation && r.seq > from && r.seq <= head).filter_map(expected_notice).collect();
        let sent: Vec<Value> = self.r.sent[self.since..]
            .iter()
            .filter(|f| !matches!(f, ToDaemon::Outcome { again: true, .. } | ToDaemon::Hello(_) | ToDaemon::Take { .. } | ToDaemon::Head { .. }))
            .map(|f| shape(&serde_json::from_str::<Value>(&f.encode()).unwrap()))
            .collect();
        // A refused connection is no binding: it carries nothing after its refusal, and the
        // rest comes at the next binding's `events` (3.2).
        let cut = matches!((self.exit_at, self.budget), (Some(x), Some(b)) if x >= b) || std::mem::take(&mut self.refused_here);
        let ok = if cut { want.starts_with(&sent) } else { sent == want };
        if !ok {
            self.violate("replay", &format!("the connection carried\n{sent:?}\nwhere the file says\n{want:?}\n(after {after}, floor {floor}, head {head}, exit {:?} before the close's time was up: {})", self.exit_at.map(|x| x.duration_since(self.budget.unwrap_or(x))), !cut));
        }
    }

    fn check(&mut self) {
        let rows = all_rows(&self.r);
        let mine: Vec<&Row> = rows.iter().filter(|r| r.generation == self.generation).collect();
        // Spans never nest, turns go up by one, a prompt is in the span it began.
        let mut open_span = false;
        let mut last_turn = 0;
        for r in &mine {
            match (r.kind.as_str(), r.body["phase"].as_str()) {
                ("turn", Some("started")) => {
                    if open_span {
                        self.violate("span", &format!("a span began inside a span at {}", r.seq));
                    }
                    if r.turn != last_turn + 1 {
                        self.violate("span", &format!("turn {} after {last_turn}", r.turn));
                    }
                    last_turn = r.turn;
                    open_span = true;
                }
                ("turn", Some("ended")) if r.turn == last_turn => open_span = false,
                ("prompt", _) if r.turn != last_turn => self.violate("span", &format!("a prompt outside the span it began at {}", r.seq)),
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
            if !matches!(&list[..], [_] | [How::InDoubt(_), How::Done(_)]) {
                self.violate("outcomes", &format!("{a} has outcomes {list:?}"));
            }
        }
        // An outcome claims only what the harness gave evidence of.
        let new: Vec<Row> = mine.iter().filter(|r| r.kind == "outcome").skip(self.outcomes_seen).map(|r| (*r).clone()).collect();
        self.outcomes_seen += new.len();
        for r in new {
            let action = r.body["action"].as_str().unwrap().to_owned();
            match serde_json::from_value::<How>(r.body["how"].clone()).unwrap() {
                How::Done(Done::Answered) => self.check_answer_evidence(&action, &rows),
                How::Done(Done::Interrupted { turn }) => {
                    // "The interrupt was written" (delivery.md 5.1): this stop's own, in that
                    // span.
                    let named = self.stop_turn.get(&turn.to_string()).cloned().unwrap_or_default();
                    if !self.stop_writes.contains(&action) || named.is_empty() {
                        self.violate("interrupt", &format!("{action} claims its interrupt of span {turn} was written; the stops written there named {named:?}"));
                    }
                }
                How::Done(Done::AlreadyEnded) if self.stop_writes.contains(&action) => {
                    // "Nothing was written": not for a stop whose interrupt was.
                    self.violate("stop", &format!("{action} says nothing was written, and its interrupt was"));
                }
                _ => {}
            }
        }
        // One frame, one row: every line the harness said, but a streamed delta's, is the
        // `raw` of exactly one row of this generation, byte for byte and in order, and no row
        // holds anything else; a delta's line is in no `raw` (4.1, decisions 98, 99). While
        // rows may still be waiting for the flush, what is committed is a prefix of that;
        // once nothing waits, all of it. The delta rows' text is the text of the pieces the
        // adapter gave out, in order.
        let kept: Vec<&Vec<u8>> = self.lines.iter().filter(|l| serde_json::from_slice::<Value>(l).map(|v| v["t"] != "delta").unwrap_or(true)).collect();
        let raws: Vec<Vec<u8>> = all_rows_raw(&self.r).into_iter().filter(|r| r.generation == self.generation).filter_map(|r| r.raw).collect();
        let committed = raws.len();
        if committed > kept.len() || raws.iter().zip(&kept).any(|(a, b)| a != *b) {
            self.violate("raw", &format!("the rows hold {committed} frames that are not the harness's {} kept lines, in order", kept.len()));
        }
        if self.durable && committed != kept.len() {
            self.violate("raw", &format!("with nothing waiting, the rows hold {committed} frames where the harness said {} lines that keep one", kept.len()));
        }
        let text: String = mine.iter().filter(|r| r.kind == "delta").map(|r| r.body["text"].as_str().unwrap_or_default()).collect();
        if self.durable && text != self.deltas {
            self.violate("raw", &format!("the delta rows say {text:?} where the harness sent {:?} (joining: {})", self.deltas, self.join));
        }
        // No notice of an earlier generation is ever sent.
        if self.r.sent.iter().filter_map(ToDaemon::seq).any(|s| s <= self.before) {
            self.violate("generation", "a notice of an earlier generation was sent");
        }
        // The forced end fires by its deadline, whatever the harness sends (with looks on
        // time; late looks are held to it by the looks themselves).
        if let Some(end) = &self.ending
            && !self.late
            && self.now > end.started + CLOSE_ALL + TICK * 3
        {
            let late = self.now.duration_since(end.started);
            self.violate("deadline", &format!("the harness's group is still being ended {late:?} after the end began"));
        }
        // Nothing reaches the harness that was not in its pipe when the file first said a
        // close was under way.
        if let Some(fence) = self.fence
            && self.h.read_bytes > fence
        {
            self.violate("fence", &format!("the harness read {} bytes; {fence} were in its pipe when the file first said a close was under way", self.h.read_bytes));
        }
        // A request is settled once.
        let mut settled: HashMap<u64, usize> = HashMap::new();
        for r in &mine {
            if r.kind == "settled" {
                *settled.entry(r.body["request"].as_u64().unwrap()).or_default() += 1;
            }
        }
        if let Some((req, n)) = settled.iter().find(|(_, n)| **n > 1) {
            self.violate("evidence", &format!("request {req} has {n} settled rows"));
        }
        self.check_holds();
        self.check_take();
    }

    /// An answer is taken as given only on the harness's word (14.1.3, rule E): a `proved`
    /// of the answer's number, said after the harness read that answer, before the
    /// request's `settled` row or after it.
    fn check_answer_evidence(&self, action: &str, rows: &[Row]) {
        let Some(seq) = self.asked.iter().find(|r| r.action == action).and_then(|r| match &r.what {
            What::Answer { request, .. } => Some(*request),
            _ => None,
        }) else {
            self.fail(&format!("{action} answered but never asked as an answer"))
        };
        let Some(req_row) = rows.iter().find(|r| r.seq == seq && r.kind == "request") else { self.fail(&format!("{action} answered {seq}, which is not a request")) };
        let hid = req_row.body["native"]["req"].as_u64().unwrap();
        let Some((n, read_at)) = self.h.answered.get(&hid).copied() else {
            return self.violate("evidence", &format!("{action} recorded as answered, and the harness never read an answer to {hid}"));
        };
        if self.h.said[read_at..].iter().any(|(k, v)| k == "proved" && v["instance"].as_u64() == Some(n)) {
            return;
        }
        self.violate("evidence", &format!("{action} recorded as answered with no proof from the harness"));
    }

    /// Both sides quiet: a compatible daemon comes back with what it still owes; then a
    /// close, on a connection that takes what it is handed; then every request has its
    /// outcome and every request of the harness is settled.
    fn finish(&mut self) {
        if self.r.exited.is_none() && self.connected {
            // An exit that waited for the connection completes as it ends.
            self.disconnect();
        }
        if self.r.exited.is_none() {
            let owed: Vec<Request> = self.asked.iter().filter(|r| r.what != What::Close).cloned().collect();
            self.connect(owed);
            self.input(Input::Frame(FromDaemon::Owed { requests: vec![close(self.generation)] }));
            for _ in 0..400 {
                if self.r.exited.is_some() {
                    break;
                }
                self.read_input(8);
                self.advance(Duration::from_millis(20));
                if self.r.exited.is_none() {
                    self.drain_all();
                }
                self.check();
            }
        }
        if self.r.exited.is_none() {
            self.violate("exit", "the sidecar did not exit after its close");
        }
        self.end_connection();
        self.check();
        // A write the harness could not take is not lost without a word.
        if self.h.written_after_closing {
            let Observation::Broken(broken) = self.trace.observe(|| {
                let until = Instant::now() + Duration::from_secs(1);
                while !self.pipe_failed.load(Ordering::SeqCst) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Observation::Broken(self.pipe_failed.load(Ordering::SeqCst))
            }) else { panic!("expected final pipe status") };
            if !broken {
                self.violate("pipe", "writes to a harness that closed its input failed and nothing was told");
            }
        }
        let conn = rusqlite::Connection::open(&self.r.path).unwrap();
        let mut stmt = conn.prepare("SELECT id, outcome FROM action WHERE generation = ?1").unwrap();
        let open: Vec<String> = stmt.query_map([self.generation], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))).unwrap().filter_map(Result::ok).filter(|(_, o)| o.is_none()).map(|(i, _)| i).collect();
        if !open.is_empty() {
            self.violate("outcomes", &format!("requests without an outcome once both sides are quiet: {open:?}"));
        }
        let rows = all_rows(&self.r);
        let settled: HashSet<u64> = rows.iter().filter(|r| r.kind == "settled").filter_map(|r| r.body["request"].as_u64()).collect();
        if let Some(r) = rows.iter().find(|r| r.generation == self.generation && r.kind == "request" && !settled.contains(&r.seq)) {
            self.violate("settled", &format!("request {} is still open in a generation that closed", r.seq));
        }
    }

    /// The sidecar holds nothing that waits (decision 104): after every step, each request
    /// of this generation it read has an outcome or its mark. So every `ask` ends in exactly
    /// one report or in a recorded mark.
    fn check_holds(&self) {
        let Ok(conn) = rusqlite::Connection::open(&self.r.path) else { return };
        let held: Vec<String> = conn
            .prepare("SELECT id FROM action WHERE generation = ?1 AND state = 'accepted' AND outcome IS NULL")
            .and_then(|mut s| s.query_map([self.generation], |r| r.get(0)).map(|rows| rows.filter_map(Result::ok).collect()))
            .unwrap_or_default();
        if !held.is_empty() {
            self.violate("holds", &format!("requests read and held: {held:?}"));
        }
    }

    /// The situation as the file and the harness show it: free, the open span, the open
    /// requests. None when the harness is not up for the core.
    fn situation(&self) -> Option<(bool, Option<u32>, Vec<u64>)> {
        let rows = all_rows(&self.r);
        let mine: Vec<&Row> = rows.iter().filter(|r| r.generation == self.generation).collect();
        // Up as the core knows it: it said up, and no close was read and no end begun by the
        // core (a harness that died is up for it until it hears so).
        let up = mine.iter().any(|r| r.kind == "launch") && !mine.iter().any(|r| r.kind == "stopped" || r.kind == "closed") && !self.close_read;
        if !up {
            return None;
        }
        let span = self.open_span();
        // The span is stated only while a harness turn named in it runs (decision 137).
        let turn = span.filter(|_| self.named.as_ref().is_some_and(|h| self.named_in.get(h).copied().flatten() == span));
        let settled: HashSet<u64> = mine.iter().filter(|r| r.kind == "settled").filter_map(|r| r.body["request"].as_u64()).collect();
        let open: Vec<u64> = mine.iter().filter(|r| r.kind == "request" && !settled.contains(&r.seq)).map(|r| r.seq).collect();
        let quota = mine.iter().rev().find(|r| r.kind == "unusable").is_some_and(|_| self.h.quota);
        Some((span.is_none() && !quota, turn, open))
    }

    /// The span that runs, by the rows: the last begun and not ended.
    fn open_span(&self) -> Option<u32> {
        let mut turn = None;
        for r in all_rows(&self.r).iter().filter(|r| r.generation == self.generation) {
            match (r.kind.as_str(), r.body["phase"].as_str()) {
                ("turn", Some("started")) => turn = Some(r.turn),
                ("turn", Some("ended")) if Some(r.turn) == turn => turn = None,
                _ => {}
            }
        }
        turn
    }

    /// A take follows every change of situation: bound, with room in the window, the latest
    /// `take` of the connection says the situation as it is.
    fn check_take(&self) {
        if !self.connected || !self.events_sent || self.no_take || self.r.exited.is_some() || (!self.r.drains && self.handed - self.taken >= workriver_sidecar::core::WINDOW as u64) {
            return;
        }
        // A sidecar that said its last word (`stopped`, `closed`) takes nothing more.
        if all_rows(&self.r).iter().any(|r| r.generation == self.generation && (r.kind == "stopped" || r.kind == "closed")) {
            return;
        }
        let want = self.situation().unwrap_or((false, None, Vec::new()));
        let last = self.r.sent[self.since.min(self.r.sent.len())..].iter().rev().find_map(|f| match f {
            ToDaemon::Take { free, turn, open } => Some((*free, *turn, open.clone())),
            _ => None,
        });
        if last.as_ref() != Some(&want) {
            if std::env::var("SIDECAR_SEED").is_ok() {
                for f in &self.r.sent[self.r.sent.len().saturating_sub(12)..] {
                    eprintln!("sent {f:?}");
                }
                eprintln!("handed {} taken {} close_read {} ending {}", self.handed, self.taken, self.close_read, self.ending.is_some());
            }
            self.violate("take", &format!("the latest take is {last:?} where the situation is {want:?}"));
        }
    }
}

/// The notice a row must have, by the test's own reading of 4.3: the method and the fields
/// that must match.
fn expected_notice(r: &Row) -> Option<Value> {
    let b = &r.body;
    Some(match r.kind.as_str() {
        "state" => json!({"method": "state", "seq": r.seq, "state": b["state"], "turn": r.turn}),
        "stopped" => json!({"method": "stopped", "seq": r.seq}),
        "unusable" => json!({"method": "unusable", "seq": r.seq}),
        "usable" => json!({"method": "usable", "seq": r.seq}),
        "outcome" => json!({"method": "outcome", "seq": r.seq, "action": b["action"], "how": b["how"]}),
        "turn" if b["phase"] == "ended" => json!({"method": "turn_ended", "seq": r.seq, "turn": r.turn}),
        "request" => json!({"method": "pending_added", "seq": r.seq, "request": r.seq, "kind": b["kind"]}),
        "settled" => json!({"method": "pending_settled", "seq": r.seq, "request": b["request"], "how": b["how"]}),
        "notice" if b["show"] == true => json!({"method": "notice", "seq": r.seq}),
        "compacted" => json!({"method": "compacted", "seq": r.seq}),
        "closed" => json!({"method": "closed", "seq": r.seq}),
        "used" => json!({"method": "used", "seq": r.seq, "action": b["action"], "turn": b["turn"]}),
        _ => return None,
    })
}

/// A sent frame cut to the fields [`expected_notice`] compares.
fn shape(f: &Value) -> Value {
    let p = &f["params"];
    let method = f["method"].as_str().unwrap_or_default();
    match method {
        "state" => json!({"method": method, "seq": p["seq"], "state": p["state"], "turn": p["turn"]}),
        "outcome" => json!({"method": method, "seq": p["seq"], "action": p["action"], "how": p["how"]}),
        "turn_ended" => json!({"method": method, "seq": p["seq"], "turn": p["turn"]}),
        "pending_added" => json!({"method": method, "seq": p["seq"], "request": p["request"], "kind": p["kind"]}),
        "pending_settled" => json!({"method": method, "seq": p["seq"], "request": p["request"], "how": p["how"]}),
        "used" => json!({"method": method, "seq": p["seq"], "action": p["action"], "turn": p["turn"]}),
        _ => json!({"method": method, "seq": p["seq"]}),
    }
}

/// The connection's acknowledgment of the first `taken` frames handed to it.
fn drained(taken: u64) -> Input {
    Input::Drained { taken }
}

fn all_rows(r: &Rig) -> Vec<Row> {
    rows_of(r, false)
}

/// Every row, the `frame` rows and the frames included.
fn all_rows_raw(r: &Rig) -> Vec<Row> {
    rows_of(r, true)
}

fn rows_of(r: &Rig, raw: bool) -> Vec<Row> {
    let reader = Reader::open(&r.path).unwrap();
    let mut out = Vec::new();
    let mut after = 0;
    loop {
        let page = reader.read(&Query { raw, ..Query::page(Page::After(after), 500) }).unwrap();
        let Some(last) = page.last() else { break };
        after = last.seq();
        out.extend(page.into_iter().map(|i| match i {
            Item::Row(r) => r,
            Item::Large { .. } => panic!("a row too large for a page in a test"),
            Item::Unreadable { seq } => panic!("row {seq} unreadable in a test"),
        }));
    }
    out
}

fn exercise(h: &mut History) {
    for _ in 0..160 {
        if h.r.exited.is_some() {
            break;
        }
        h.step();
    }
    // A group being ended is given its time, with the harness as it is.
    for _ in 0..600 {
        if h.ending.is_none() || h.r.exited.is_some() {
            break;
        }
        h.step();
    }
    h.finish();
    h.trace.end();
}

#[test]
fn simultaneous_timers_vary_across_seeds_and_repeat_within_a_seed() {
    let mut orders = HashSet::new();
    let mut h = History::new(Trace::new(0, None));
    for seed in 0..32 {
        let mut sample = |timers: [Timer; 2]| {
            h.rng = fastrand::Rng::with_seed(seed);
            h.timers = timers.into_iter().map(|t| (t, h.now)).collect();
            h.due_timers()
        };
        let order = sample([Timer::Flush, Timer::Head]);
        assert_eq!(order, sample([Timer::Head, Timer::Flush]));
        orders.insert(order);
    }
    assert_eq!(orders.len(), 2, "both simultaneous timer orders must be exercised");
}

#[test]
fn a_recorded_pipe_history_replays_every_core_input() {
    let mut original = History::new(Trace::new(1, Some("batch".into())));
    exercise(&mut original);
    assert!(original.started_harness && original.fence.is_some());
    let file = tempfile::NamedTempFile::new().unwrap();
    original.trace.save(file.reopen().unwrap());
    let saved: Value = serde_json::from_reader(file.reopen().unwrap()).unwrap();
    assert_eq!(saved["only"], "batch", "the trace must record the invariant selection");
    let loaded = History::new(Trace::load(file.path()));
    loaded.violate("different", "this violation was suppressed while recording");
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| loaded.violate("batch", "selected"))).is_err());
    let replay = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_sidecar_keeps_its_invariants_under_random_histories"])
        .env_remove("SIDECAR_ONLY")
        .env("SIDECAR_REPLAY", file.path())
        .output().unwrap();
    let report = String::from_utf8_lossy(&replay.stdout);
    assert!(replay.status.success() && report.contains("1 passed"), "{report}");
}

#[test]
fn the_sidecar_keeps_its_invariants_under_random_histories() {
    let replay = std::env::var_os("SIDECAR_REPLAY").map(std::path::PathBuf::from);
    let mut seeds: Vec<u64> = match std::env::var("SIDECAR_SEED") {
        Ok(s) => vec![s.parse().unwrap()],
        Err(_) => (0..std::env::var("SIDECAR_HISTORIES").ok().and_then(|n| n.parse().ok()).unwrap_or(150)).collect(),
    };
    let mut recorded = replay.as_deref().map(Trace::load);
    if let Some(trace) = &recorded {
        seeds = vec![trace.seed];
    }
    let keep_going = std::env::var("SIDECAR_KEEP_GOING").is_ok();
    let mut failed = Vec::new();
    for seed in seeds {
        let mut h = History::new(recorded.take().unwrap_or_else(|| Trace::new(seed, std::env::var("SIDECAR_ONLY").ok())));
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            exercise(&mut h);
        }));
        if run.is_err() {
            if replay.is_none() {
                let (file, path) = tempfile::Builder::new().prefix("sidecar-history-").suffix(".json").tempfile().unwrap().keep().unwrap();
                h.trace.save(file);
                eprintln!("replay with SIDECAR_REPLAY={}", path.display());
            }
            failed.push(seed);
            if !keep_going {
                break;
            }
        }
    }
    assert!(failed.is_empty(), "failed seeds: {failed:?}");
}
