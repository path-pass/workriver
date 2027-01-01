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
//! The daemon here gives deliveries when it likes, as the data service does (delivery.md
//! R3, R6): a new one of any kind, one again, a message taken back, a close, and at every
//! binding all it has that are not ended, each `begun` as the sidecar last stated it. It
//! keeps what the sidecar states of each. The outcome invariants are the entries' own: an
//! entry is made once and ends once, and nothing moves it after; `begun` is in the file
//! before any byte of it; an answer is `effect` only in a step of its write or of its
//! request's `resolved` (K6).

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
use workriver_sidecar::file::{EntryKind, EntryResult, EntryWrite, Item, Page, Read as Query, Reader, Row, Tx};
use workriver_sidecar::host::ending::{CLOSE_ALL, CLOSE_TERM, Ending, TICK};
use workriver_sidecar::host::tied::{self, Moment};
use workriver_sidecar::process::Identity;
use workriver_sidecar::process::scripted::Scripted;
use workriver_sidecar::process::ChildHold;
use workriver_sidecar::process::set::{Daemon, Set};
use workriver_sidecar::host::input::Pipe;
use workriver_sidecar::protocol::{self, CloseOutcome, EntryState, FromDaemon, Given, ToDaemon};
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
    /// Answered requests it resolved: the adapter's number of each, for a word said late.
    awaiting_word: Vec<u64>,
    /// The `ask` lines it read and has not answered.
    asks: usize,
    /// Stops it has read, by harness turn.
    interrupts: Vec<String>,
    /// Told used up and not yet told back.
    quota: bool,
    /// The answers it has read: its id of the request → the adapter's number the answer
    /// carried, and the index in `said` at that moment.
    answered: HashMap<u64, (u64, usize)>,
    /// Everything it said, in order: (what, the line).
    said: Vec<(String, Value)>,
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
    /// The history's own account of the daemon (sidecar.md 6): the last read of the table
    /// that named it for this end (its first, or the latest that joined it) could not list
    /// the table, so the set names no daemon, and nothing but the held child may be sent to.
    unnamed: bool,
    /// The processes that were due a signal at a moment the set named no daemon, and that no
    /// later read of the table proved since: the history's only reason in this table for a
    /// process of the set to go unsignalled (`unverifiable`, the daemon not named).
    doubt: HashSet<u32>,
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
    /// An end finished with the leader not known gone (6.1.1): the loop said so, and the
    /// record says neither `closed` nor `stopped`; the daemon settles what is left.
    unconfirmed: bool,
    // The daemon.
    connected: bool,
    events_sent: bool,
    after: Option<u64>,
    since: usize,
    /// The highest `seq` the present connection carried, from its `events` on.
    /// The `seq` of this start's first `state` as it was sent, and whether the data service has
    /// said a position that covers it (3.4).
    first_state: Option<u64>,
    recorded: bool,
    cursor: Option<u64>,
    next_id: u32,
    /// The data service's deliveries, each as it last gave it, in the order made.
    given: Vec<Given>,
    /// What the sidecar stated of each, the latest.
    stated: HashMap<String, protocol::Entry>,
    /// The data service's written numbers.
    no: i64,
    /// The present connection was refused: it binds nothing, and carries nothing more.
    refused_here: bool,
    /// The ids the present binding was given at its start: the final check compares what
    /// was stated of them with the file.
    bound_with: Vec<String>,
    // What was checked.
    close_read: bool,
    /// A close by entry, signal or refusal. A broken pipe also ends the harness, without a close.
    close_begun: bool,
    /// Each entry's kind, as made.
    kinds: HashMap<String, EntryKind>,
    /// The entries ended, with their result.
    ended: HashMap<String, EntryResult>,
    /// Entries begun and not yet written since.
    unwritten: HashSet<String>,
    /// The stops whose interrupt was written.
    stop_writes: HashSet<String>,
    /// The turn whose interrupt was written last.
    interrupted: Option<String>,
    /// The messages the agent asked for in this start, and those of them put into a turn that ran
    /// and not echoed since.
    asked_for: HashSet<String>,
    unread: HashSet<String>,
    /// The message begun and not ended or put back.
    message: Option<String>,
    /// The input being given: its write of an entry, or a request's `resolved` (K6).
    word: Word,
    /// The pipe's reports of writes done whole, from its thread.
    done: Option<std::sync::mpsc::Receiver<String>>,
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
}

/// What the input being given says of an answer (K6).
#[derive(Clone, PartialEq)]
enum Word {
    Written(String),
    Resolved,
    Other,
}

/// Whether a committed transaction says a close is under way (6.1 steps 1 and 2): a close's
/// entry begun, a request gone, `closed`.
fn says_close(tx: &Tx, kinds: &HashMap<String, EntryKind>) -> bool {
    tx.entries.iter().any(|w| matches!(w, EntryWrite::Begin { id, .. } if kinds.get(id) == Some(&EntryKind::Close)))
        || tx.rows.iter().any(|r| match r.kind.as_str() {
            "settled" => r.body["how"] == "gone",
            "closed" => true,
            _ => false,
        })
}

impl History {
    fn new(trace: Trace) -> History {
        let seed = trace.seed;
        let mut rng = fastrand::Rng::with_seed(seed);
        let dir = output_dir();
        let path = dir.path().join("output.sqlite");
        let generation = if rng.u8(..3) == 0 {
            let mut old = Rig::on(&path, 1);
            old.up();
            old.give(vec![prompt("prompt:old/human", 1, "x")]);
            old.step(Input::Ended { reason: Some("gone".into()), group: CloseOutcome::default(), unlisted: false, left: CLOSE_ALL, leader_gone: true });
            2
        } else {
            1
        };
        let before = if generation == 1 { 0 } else { Reader::open(&path).unwrap().head().unwrap() };
        let join = rng.u8(..3) == 0;
        // The file's entries as an earlier start left them.
        let (mut kinds, mut ended) = (HashMap::new(), HashMap::new());
        let (_, loaded) = workriver_sidecar::file::Writer::open(&path, generation).unwrap();
        for e in loaded.entries {
            if let workriver_sidecar::file::EntryState::Ended(r) = e.state {
                ended.insert(e.id.clone(), r);
            }
            kinds.insert(e.id, e.kind);
        }
        let mut adapter = if join { Fake::joining() } else { Fake::default() };
        // Half answer with a reply to come (rule E); half have a read of "cannot be used now".
        adapter.replies = rng.bool();
        adapter.reads = rng.bool();
        let mut r = Rig::with(&path, generation, adapter);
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
            unconfirmed: false,
            connected: false,
            events_sent: false,
            after: None,
            since: 0,
            cursor: None,
            first_state: None,
            recorded: false,
            next_id: 0,
            given: Vec::new(),
            stated: HashMap::new(),
            no: 0,
            refused_here: false,
            bound_with: Vec::new(),
            close_read: false,
            close_begun: false,
            kinds,
            ended,
            unwritten: HashSet::new(),
            stop_writes: HashSet::new(),
            interrupted: None,
            asked_for: HashSet::new(),
            unread: HashSet::new(),
            message: None,
            word: Word::Other,
            done: None,
            told_broken: false,
            lines: Vec::new(),
            join,
            deltas: String::new(),
            durable: true,
            handed: 0,
            taken: 0,
            early: None,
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
        if let Input::Frame(FromDaemon::Recorded { seq }) = &i {
            self.recorded |= self.first_state.is_some_and(|f| *seq >= f);
        }
        self.close_begun |= matches!(i, Input::Signal | Input::Frame(FromDaemon::Refused { .. }));
        let flush = matches!(i, Input::Timer(Timer::Flush));
        let connected = i == Input::Connected;
        self.word = match &i {
            Input::Written { entry } => Word::Written(entry.clone()),
            Input::Line(l) if serde_json::from_slice::<Value>(l).is_ok_and(|v| v["t"] == "resolved") => Word::Resolved,
            _ => Word::Other,
        };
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
                && tx.entries.is_empty()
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
        // Before the next input: a limit that comes due in it is a row `hello` cannot have said.
        if connected {
            self.check_hello();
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
        self.input(Input::Line(line));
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
                let (tx, done) = std::sync::mpsc::channel();
                self.done = Some(done);
                self.pipe = Some(Pipe::new(wr, Box::new(move |_| failed.store(true, Ordering::SeqCst)), Box::new(move |e| drop(tx.send(e)))).unwrap());
                self.h.rd = Some(rd);
                self.h.leader = true;
                self.h.up = true;
                self.input(Input::Spawned { pid: LEADER, start: Some(1), pgid: LEADER, sid: LEADER, boot: Some("b".into()) });
                self.line(json!({"t": "up", "session": "s", "model": "m", "version": "v"}));
            }
            Effect::Commit(tx) => {
                // Durable now. The first word of a close in the file is the fence.
                if self.fence.is_none() && says_close(tx, &self.kinds) {
                    self.fence_now();
                    self.fenced_now = true;
                }
            }
            Effect::Write { bytes, entry } => {
                if let Some(p) = &self.pipe
                    && !self.pipe_closed
                {
                    if self.h.closed_its_input {
                        self.h.written_after_closing = true;
                    }
                    self.h.issued.push_back(bytes.clone());
                    p.write(bytes.clone(), entry.clone());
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
                let leader_lives = self.ending.as_ref().is_none_or(|e| !e.e.waited());
                let held = self.started_harness && !self.reaped;
                let snap = self.snapshot(Moment::Close { leader_lives });
                let unnamed = self.last_look_failed;
                match &mut self.ending {
                    Some(end) => {
                        // The later read names the daemon, or none; one that listed the table
                        // proves again what it took.
                        end.set.join(snap);
                        end.unnamed = unnamed;
                        if !unnamed {
                            end.doubt.clear();
                        }
                    }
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

    /// The end begins with the set of the read just made ([`History::snapshot`]).
    fn begin_end(&mut self, e: Ending, set: Set) {
        self.budget.get_or_insert(self.now + CLOSE_ALL);
        let unnamed = self.last_look_failed;
        self.ending = Some(End { e, set, sent: HashMap::new(), started: self.now, looks: 0, past: 0, term: false, kill: false, unnamed, doubt: HashSet::new() });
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
        let look = tied::look_for(SIDECAR, Daemon::fixed(Ok(Identity { pid: DAEMON, start: 1, boot: "b".into() })), MARK, leader, moment);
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
            Timer::Minute => (2, 0),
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
        // The writes the pipe did whole, as the loop is told them (`Input::Written`).
        let Observation::Done(done) = self.trace.observe(|| Observation::Done(self.done.as_ref().map(|d| d.try_iter().collect()).unwrap_or_default())) else { panic!("expected the pipe's writes done") };
        for entry in done {
            if self.r.exited.is_some() {
                break;
            }
            self.input(Input::Written { entry });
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
        let sigs = end.e.moment(self.now);
        // As the loop gives them: what the set holds, then what a new listing adds.
        if !sigs.is_empty() {
            workriver_sidecar::host::ending::give(&mut end.set, &t, &sigs, end.e.scan_until(), end.e.next_signal());
        }
        for sig in sigs {
            if sig == libc::SIGKILL {
                end.kill = true;
            } else {
                end.term = true;
            }
            // The member, in the set and not sent this signal before, was due it: with no
            // daemon named it is not sent (sidecar.md 6).
            let due = self.h.member && end.set.entries().iter().any(|e| e.id().pid == MEMBER) && !end.sent.get(&MEMBER).is_some_and(|s| s.contains(&sig));
            if end.unnamed && due {
                end.doubt.insert(MEMBER);
            }
        }
        // Decided on what is read after the signals.
        let gone = end.set.gone_until(&t, end.e.next_signal());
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
        // KILL is owed to every process of the set but one the history says could not be sent
        // to: due a signal while the set named no daemon ([`End::doubt`]). Never the set's own
        // verdict: what it reports is checked against this below.
        let in_set = |pid: u32| end.set.entries().iter().any(|e| e.id().pid == pid) && !end.doubt.contains(&pid);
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
        // What was left unsignalled for want of the daemon is reported so, with that reason.
        for &pid in &end.doubt {
            let runs = if pid == LEADER { self.h.leader } else { self.h.member };
            let said = group.unverifiable.iter().any(|p| p.pid == pid && p.why.as_deref().is_some_and(|w| w.contains("the daemon is not named")));
            if runs && !killed(pid) && !said {
                self.violate("kill", &format!("the end left {pid} unsignalled while no daemon was named, and does not report it unverifiable for that: {:?}", group.unverifiable));
            }
        }
        if self.h.member && !has(&group.alive, MEMBER) && !has(&group.unverifiable, MEMBER) && group.incomplete.is_empty() {
            self.violate("group", "the end reported its processes without one that still ran, and nothing it could not read");
        }
        if self.h.leader && !has(&group.alive, LEADER) {
            self.violate("group", "the end reported its leader gone while it still ran");
        }
        let clean = group.alive.is_empty() && group.unverifiable.is_empty();
        let incomplete = !group.incomplete.is_empty();
        let head = Reader::open(&self.r.path).unwrap().head().unwrap();
        // As the loop knows it, by the child's state: none started, its exit seen, or reaped.
        let leader_gone = !self.started_harness || self.reaped || f.leader.is_some();
        self.unconfirmed |= !leader_gone;
        if f.leader.is_some() {
            // The loop lets go of a harness whose leader it reaped: its input with it.
            self.reaped = true;
            if let Some(p) = &mut self.pipe {
                p.end();
                self.pipe_closed = true;
            }
        }
        self.input(Input::Ended { reason: f.leader, group, unlisted: incomplete, left, leader_gone });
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

    /// A new delivery of the data service, of any kind; its written number the next.
    fn new_delivery(&mut self) -> Given {
        self.next_id += 1;
        self.no += 1;
        let g = self.generation;
        let id = self.next_id;
        // Half of what comes while an interrupted turn still runs is asked for: chance seldom
        // gets there.
        let aimed = self.h.running.is_some() && self.h.running == self.interrupted && self.rng.bool();
        let d = match if aimed { 0 } else { self.rng.u8(..20) } {
            0..=9 => {
                let text = if self.focus || self.rng.bool() { "p".repeat(self.rng.usize(70_000..200_000)) } else { "p".into() };
                let id = format!("prompt:m{id}/human");
                if aimed || self.rng.u8(..3) == 0 {
                    // One of another start's asking waits as any message.
                    let asked_in = if aimed || self.rng.bool() { g } else { g - 1 };
                    if asked_in == g {
                        self.asked_for.insert(id.clone());
                    }
                    asked_for(&id, self.no, asked_in, &text)
                } else {
                    prompt(&id, self.no, &text)
                }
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
            // A kind this build does not have.
            17 => given(&format!("order:u{id}"), "rewind", json!({"rewind": {}}), 200, 0),
            // A stop or an answer of another start.
            18 => {
                let other = if g > 1 { g - 1 } else { g + 1 };
                if self.rng.bool() { stop(&format!("order:s{id}"), other, 1) } else { answer(&format!("order:a{id}"), other, 1, "accept") }
            }
            _ => close(g),
        };
        Given { no: self.no, ..d }
    }

    /// One `give`: the data service keeps each as it gave it, and says `begun` of one the
    /// sidecar last stated begun (R6).
    fn give(&mut self, deliveries: Vec<Given>) {
        let deliveries: Vec<Given> = deliveries.into_iter().map(|d| Given { begun: self.stated.get(&d.id).is_some_and(|e| e.state == EntryState::Begun), ..d }).collect();
        for d in &deliveries {
            match self.given.iter_mut().find(|x| x.id == d.id) {
                Some(x) => *x = d.clone(),
                None => self.given.push(d.clone()),
            }
        }
        self.input(Input::Frame(FromDaemon::Give { deliveries }));
    }

    /// What the data service gives at a binding: every delivery not stated ended.
    fn not_ended(&self) -> Vec<Given> {
        self.given.iter().filter(|d| self.stated.get(&d.id).is_none_or(|e| !matches!(e.state, EntryState::Ended { .. }))).cloned().collect()
    }

    fn connect(&mut self) {
        self.input(Input::Connected);
        self.connected = true;
        self.since = self.r.sent.len();
        let set = self.not_ended();
        self.bound_with = set.iter().map(|d| d.id.clone()).collect();
        self.give(set);
        let head = Reader::open(&self.r.path).unwrap().head().unwrap();
        let after = if head == 0 { 0 } else { self.rng.u64(0..=head) };
        self.after = Some(after);
        self.cursor = Some(after.max(self.floor()));
        self.input(Input::Frame(FromDaemon::Events { after }));
        self.events_sent = true;
    }

    fn disconnect(&mut self) {
        self.end_connection();
        // What is stated on a binding that went is stated again at the next one's `give` (R6).
        self.bound_with.clear();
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
        // The data service records the start and says so, soon but not at once.
        if self.connected && !self.recorded && let Some(seq) = self.first_state && self.rng.u8(..3) > 0 {
            self.input(Input::Frame(FromDaemon::Recorded { seq }));
        }
        match self.rng.u8(..100) {
            0..=4 => {
                if self.connected {
                    self.disconnect();
                } else {
                    self.connect();
                }
            }
            5..=24 if self.connected && self.events_sent => {
                // Aimed at the fence: a close while a large write is under way.
                let pending = self.h.issued.iter().any(|w| w.len() > 65_536);
                let d = if self.focus && pending && self.rng.u8(..3) == 0 {
                    close(self.generation)
                } else if !self.given.is_empty() && self.rng.u8(..5) == 0 {
                    self.given[self.rng.usize(..self.given.len())].clone()
                } else {
                    self.new_delivery()
                };
                self.give(vec![d]);
            }
            25..=27 if self.connected && !self.given.is_empty() => {
                // A message taken back: given again, void; or a few given again as they are.
                let messages: Vec<Given> = self.given.iter().filter(|d| d.kind == "prompt").cloned().collect();
                if !messages.is_empty() && self.rng.bool() {
                    let d = messages[self.rng.usize(..messages.len())].clone();
                    self.give(vec![Given { void: true, ..d }]);
                } else {
                    let again: Vec<Given> = self.given.iter().filter(|_| self.rng.u8(..3) == 0).cloned().collect();
                    self.give(again);
                }
            }
            28 if self.rng.u8(..8) == 0 => self.harness_dies(),
            29 if self.rng.u8(..10) == 0 => self.input(Input::Signal),
            30 if self.rng.u8(..4) == 0 && self.connected && self.events_sent => {
                self.input(Input::Frame(FromDaemon::Refused { reason: "protocol".into() }));
                self.refused_here = true;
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
            50 if self.connected && self.events_sent && !self.given.is_empty() && self.rng.u8(..3) == 0 => {
                // The daemon gives again what it has, many times over.
                for _ in 0..self.rng.usize(50..300) {
                    let d = self.given[self.rng.usize(..self.given.len())].clone();
                    self.give(vec![d]);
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
                Some("ask") => self.h.asks += 1,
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
        // It read a message put into its turn, and speaks on before it echoes it.
        if let (Some(id), Some(t)) = (self.h.unconfirmed.first().filter(|id| self.unread.contains(*id)).cloned(), self.h.running.clone())
            && self.rng.bool()
        {
            self.line(json!({"t": "accepted", "id": id, "turn": t}));
            return self.line(json!({"t": "output", "turn": t, "text": "of before"}));
        }
        match self.rng.u8(..20) {
            0 => {
                if self.h.running.is_none() {
                    self.new_turn();
                }
            }
            1..=3 => {
                if !self.h.unconfirmed.is_empty() {
                    let t = match self.h.running.clone() {
                        Some(t) => t,
                        None => self.new_turn(),
                    };
                    // The reply to its write, some time before its echo.
                    if self.rng.u8(..3) == 0 {
                        self.line(json!({"t": "accepted", "id": self.h.unconfirmed[0], "turn": t}));
                    } else {
                        let p = self.h.unconfirmed.remove(0);
                        self.unread.remove(&p);
                        self.line(json!({"t": "echo", "id": p, "turn": t}));
                    }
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
                        // Of the turn that fails so, before its end (8.2).
                        self.line(json!({"t": "unusable", "reason": "quota", "turn": t}));
                    }
                    self.line(json!({"t": "ended", "turn": t, "how": how}));
                }
            }
            7 => {
                // One of the interrupts it read, not always the latest: a turn that runs ends
                // interrupted; of another, nothing is said.
                if !self.h.interrupts.is_empty() {
                    let t = self.h.interrupts.remove(self.rng.usize(..self.h.interrupts.len()));
                    if self.h.running.as_ref() == Some(&t) {
                        self.h.running = None;
                        self.line(json!({"t": "ended", "turn": t, "how": "interrupted"}));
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
                // It refuses an answer it read, before the request's `resolved`: the request
                // is over for it.
                if let Some(i) = self.h.requests.iter().position(|(id, ..)| self.h.answered.contains_key(id)) {
                    let (id, ..) = self.h.requests.remove(i);
                    let n = self.h.answered[&id].0;
                    self.line(json!({"t": "answer_refused", "instance": n}));
                }
            }
            11 => {
                // A refusal of an answer after its request's `resolved`: late, it moves nothing.
                if !self.h.awaiting_word.is_empty() {
                    let n = self.h.awaiting_word.remove(self.rng.usize(..self.h.awaiting_word.len()));
                    self.line(json!({"t": "answer_refused", "instance": n}));
                }
            }
            12 => {
                if let Some(t) = self.h.running.clone()
                    && self.rng.bool()
                {
                    // The model says something in the turn that runs.
                    self.line(json!({"t": "output", "turn": t, "text": "hi"}));
                } else if self.rng.bool() {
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
                let line = if !self.h.quota {
                    json!({"t": "usable"})
                } else if !self.h.unconfirmed.is_empty() {
                    // The write of a prompt it has not confirmed, answered so (8.2).
                    json!({"t": "unusable", "reason": "quota", "id": self.h.unconfirmed.remove(0)})
                } else {
                    // Of the turn that runs, or of one of its own.
                    json!({"t": "unusable", "reason": "quota", "turn": self.h.running.clone().unwrap_or_else(|| "h0".into())})
                };
                self.line(line);
            }
            14 => self.line(json!({"t": "strange", "req": 99, "method": "x"})),
            18 if self.h.asks > 0 => {
                // Its answer to the sidecar's `ask`: as it is now.
                self.h.asks -= 1;
                self.line(if self.h.quota { json!({"t": "unusable", "reason": "quota", "turn": "h0"}) } else { json!({"t": "usable"}) });
            }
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
                for w in &tx.entries {
                    match w {
                        EntryWrite::Make { id, kind, .. } => {
                            if self.kinds.insert(id.clone(), *kind).is_some() {
                                self.violate("once", &format!("{id} made twice"));
                            }
                        }
                        EntryWrite::Begin { id, .. } => {
                            if self.ended.contains_key(id) {
                                self.violate("once", &format!("{id} begun after it ended"));
                            }
                            match self.kinds.get(id) {
                                Some(EntryKind::Close) => {
                                    self.close_read = true;
                                    self.close_begun = true;
                                }
                                Some(EntryKind::Prompt) => {
                                    if !self.recorded {
                                        self.violate("recorded", &format!("{id} begun before this start is recorded"));
                                    }
                                    // Free (delivery.md section 5): one message at a time.
                                    if let Some(m) = self.message.replace(id.clone())
                                        && m != *id
                                    {
                                        self.violate("busy", &format!("{id} begun while {m} is begun"));
                                    }
                                }
                                _ => {}
                            }
                            self.unwritten.insert(id.clone());
                        }
                        EntryWrite::PutBack { id, .. } => {
                            if self.ended.contains_key(id) {
                                self.violate("once", &format!("{id} put back after it ended"));
                            }
                            if self.message.as_ref() == Some(id) {
                                self.message = None;
                            }
                        }
                        EntryWrite::End { id, result, .. } => {
                            if let Some(r) = self.ended.insert(id.clone(), *result) {
                                self.violate("once", &format!("{id} ended {result:?} after it ended {r:?}"));
                            }
                            if self.message.as_ref() == Some(id) {
                                self.message = None;
                            }
                            // One put into a running turn: not before its echo (5.3).
                            if *result == EntryResult::Effect && self.unread.contains(id) {
                                self.violate("read", &format!("{id} took effect before its echo"));
                            }
                            // A stop whose interrupt was written is never "not done".
                            if matches!(result, EntryResult::NotDone(_)) && self.stop_writes.contains(id) {
                                self.violate("stop", &format!("{id} ended {result:?}, and its interrupt was written"));
                            }
                            // K6: an answer takes effect in a step of its write or of its
                            // request's `resolved`, and in no other.
                            if *result == EntryResult::Effect && self.kinds.get(id) == Some(&EntryKind::Answer) && self.word != Word::Written(id.clone()) && self.word != Word::Resolved {
                                self.violate("k6", &format!("{id} took effect in a step of neither its write nor a `resolved`"));
                            }
                        }
                        // `void` is taken from a repeat whatever the entry's state (R3); it
                        // moves no state.
                        EntryWrite::Void { .. } => {}
                    }
                }
            }
            Effect::EndHarness { .. } => self.close_read = true,
            Effect::Write { entry, bytes } => {
                // Nothing is written to a harness after a close was read.
                if self.close_read {
                    self.violate("fence", &format!("a write after a close was read: {entry:?}"));
                }
                let v: Value = serde_json::from_slice(bytes).unwrap();
                if let Some(id) = entry {
                    // R5: the entry's `begun` is committed before its bytes, once per write.
                    if !self.unwritten.remove(id) {
                        self.violate("begun", &format!("{id} written with no `begun` committed since its last write"));
                    }
                    if v["t"] == "prompt" {
                        // Free (delivery.md section 5): no turn runs and no request the
                        // harness waits on is open. One the agent asked for in this
                        // start goes into a turn that runs and was not interrupted.
                        let holding = self.holding();
                        let into = self.h.running.is_some() && self.asked_for.contains(id) && self.h.running != self.interrupted;
                        if into {
                            self.unread.insert(id.clone());
                        }
                        if self.h.running.is_some() && !into || !holding.is_empty() {
                            self.violate("busy", &format!("{id} written while {:?} runs and {holding:?} are open", self.h.running));
                        }
                    }
                    if v["t"] == "stop" {
                        self.stop_writes.insert(id.clone());
                        self.interrupted = v["turn"].as_str().map(str::to_owned);
                    }
                }
            }
            _ => {}
        }
    }

    /// The requests of this start the harness waits on that the file has open.
    fn holding(&self) -> Vec<u64> {
        let rows = all_rows(&self.r);
        let settled: HashSet<u64> = rows.iter().filter(|r| r.kind == "settled").filter_map(|r| r.body["request"].as_u64()).collect();
        rows.iter().filter(|r| r.generation == self.generation && r.kind == "request" && r.body["native"]["holds"] != false && !settled.contains(&r.seq)).map(|r| r.seq).collect()
    }

    /// Every frame handed to the connection counts toward its window, whatever it is. What
    /// is stated of an entry ended never changes after (R6).
    fn on_sent(&mut self, f: &ToDaemon) {
        if let ToDaemon::State { seq, session: Some(_), .. } = f {
            self.first_state = Some(*seq);
        }
        self.handed += 1;
        let unacked = self.handed - self.taken;
        if !self.r.drains && unacked > workriver_sidecar::core::WINDOW as u64 {
            self.violate("window", &format!("{unacked} frames handed to the connection beyond what it said it sent"));
        }
        if let ToDaemon::Entry(e) = f {
            if let Some(was) = self.stated.get(&e.id)
                && matches!(was.state, EntryState::Ended { .. })
                && was != e
            {
                self.violate("stated", &format!("{} stated {} after it was stated {}", e.id, word(e), word(was)));
            }
            self.stated.insert(e.id.clone(), e.clone());
        }
        if let Some(s) = f.seq()
            && let Some(c) = &mut self.cursor
        {
            *c = (*c).max(s);
        }
    }

    /// `hello.head` is the file's head.
    fn check_hello(&self) {
        let head = Reader::open(&self.r.path).unwrap().head().unwrap();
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
            .filter(|f| !matches!(f, ToDaemon::Hello(_) | ToDaemon::Entry(_) | ToDaemon::Head { .. }))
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
            self.violate("settled", &format!("request {req} has {n} settled rows"));
        }
    }

    /// Both sides quiet: a compatible daemon comes back and gives what is not ended; then a
    /// close, on a connection that takes what it is handed. A confirmed exit leaves no
    /// entry begun. What was last stated of each delivery of that binding is what the file holds.
    fn finish(&mut self) {
        if self.r.exited.is_none() && self.connected {
            // An exit that waited for the connection completes as it ends.
            self.disconnect();
        }
        if self.r.exited.is_none() {
            self.connect();
            let c = close(self.generation);
            self.give(vec![c]);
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
        let begun: Vec<String> = conn.prepare("SELECT id FROM entry WHERE state = 'begun'").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        let rows = all_rows(&self.r);
        let mine = || rows.iter().filter(|r| r.generation == self.generation);
        if self.unconfirmed {
            // Not known gone: this start's record says so, and says neither closed nor stopped.
            if mine().any(|r| r.kind == "closed" || r.kind == "stopped") {
                self.violate("settled", "an end whose leader is not known gone is recorded closed or stopped");
            }
            if !mine().any(|r| r.kind == "notice" && r.body["level"] == "warning" && r.body["text"].as_str().is_some_and(|t| t.contains("not confirmed"))) {
                self.violate("settled", "an end whose leader is not known gone says nothing of it");
            }
        } else if !begun.is_empty() {
            self.violate("settled", &format!("entries still begun once both sides are quiet: {begun:?}"));
        }
        // What was stated last of each delivery of the last binding is the file's, unless the
        // exit was forced by its time with frames not yet carried.
        let cut = matches!((self.exit_at, self.budget), (Some(x), Some(b)) if x >= b);
        if !cut {
            for id in &self.bound_with {
                let file = self.r.kept(id).map(|k| k.0).unwrap_or_else(|| "not_done:cannot_read".into());
                let said = self.stated.get(id).map(word);
                if said.as_deref() != Some(file.as_str()) {
                    self.violate("stated", &format!("{id} last stated {said:?}, the file has {file}"));
                }
            }
        }
        // A close settles every request when it begins (6.1 step 2). Without a close,
        // an unconfirmed exit gives only a warning (6.1.1). The service handles X16.
        if self.close_begun || !self.unconfirmed {
            let settled: HashSet<u64> = mine().filter(|r| r.kind == "settled").filter_map(|r| r.body["request"].as_u64()).collect();
            if let Some(r) = mine().find(|r| r.kind == "request" && !settled.contains(&r.seq)) {
                self.violate("settled", &format!("request {} is still open after a close began or the harness was confirmed gone", r.seq));
            }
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
        "turn" if b["phase"] == "ended" => json!({"method": "turn_ended", "seq": r.seq, "turn": r.turn}),
        "request" => json!({"method": "pending_added", "seq": r.seq, "request": r.seq, "kind": b["kind"]}),
        "settled" => json!({"method": "pending_settled", "seq": r.seq, "request": b["request"], "how": b["how"]}),
        "notice" if b["show"] == true => json!({"method": "notice", "seq": r.seq}),
        "compacted" => json!({"method": "compacted", "seq": r.seq}),
        "closed" => json!({"method": "closed", "seq": r.seq}),
        _ => return None,
    })
}

/// A sent frame cut to the fields [`expected_notice`] compares.
fn shape(f: &Value) -> Value {
    let p = &f["params"];
    let method = f["method"].as_str().unwrap_or_default();
    match method {
        "state" => json!({"method": method, "seq": p["seq"], "state": p["state"], "turn": p["turn"]}),
        "turn_ended" => json!({"method": method, "seq": p["seq"], "turn": p["turn"]}),
        "pending_added" => json!({"method": method, "seq": p["seq"], "request": p["request"], "kind": p["kind"]}),
        "pending_settled" => json!({"method": method, "seq": p["seq"], "request": p["request"], "how": p["how"]}),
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
        let page = reader.read(&Query { raw, ..Query::page(Page::After(after), 500) }).unwrap().items;
        let Some(last) = page.last() else { break };
        after = last.seq();
        out.extend(page.into_iter().map(|i| match i {
            Item::Row(r) => r,
            Item::Large { .. } => panic!("a row too large for a page in a test"),
            Item::Unreadable { seq, .. } => panic!("row {seq} unreadable in a test"),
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
    // Seed 2: its history comes to a close, which sets the fence. Not every seed's does.
    let mut original = History::new(Trace::new(2, Some("batch".into())));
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
fn an_unconfirmed_exit_without_a_close_leaves_a_request_open() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/__fixtures__/unconfirmed-exit.json");
    let mut h = History::new(Trace::load(&path));
    exercise(&mut h);
    assert!(h.unconfirmed);
    assert!(!h.close_begun);
    assert!(!h.holding().is_empty());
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
