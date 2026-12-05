//! The core (sidecar.md 4.4): **a function of one input.** It is called with one input (a
//! frame of the daemon, a line of the harness, a timer, the harness's end, a connection made
//! or lost) and returns what follows, in order: the transactions to commit to the file, the
//! bytes to write to the harness, the frames to send, the timers to set, the harness to start
//! or end, the reconnect to make, the exit. It reads no clock and no socket: the loop gives
//! it the time of each input and performs what it returns, in that order. So a test drives
//! the real core one step at a time, in any order it chooses.
//!
//! What it owns: the action record (4.2), turns as spans (4.5), the requests of the harness
//! that are open, and the cursor of what it has sent (3.5). It holds nothing that waits
//! (sidecar.md 15, decision 104): it asks the daemon for one thing at a time with a `take`
//! that states its situation, and acts on what it is given at once.

mod facts;

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use serde_json::{Value, json};

use crate::adapter::{Adapter, Command, Limits, Offer, Out};
use crate::file::{Action, FRAME, Loaded, Row, Step, Tx};
use crate::launch::Launch;
use crate::protocol::{
    CloseOutcome, Doubt, Done, FromDaemon, Hello, How, Live, Pending, Posts, PROTOCOL, QuotaMark, Request, Then, ToDaemon, TurnHow, Unwritten, What,
};

use crate::notice::{notice_of, pending_of};

/// Output rows are committed at most this often (4.3).
pub const FLUSH: Duration = Duration::from_millis(100);
/// `head` is sent at most this often (3.3).
pub const HEAD: Duration = Duration::from_millis(200);
/// An exit on a connection that has not yet had its `events` waits for it this long at most,
/// so that what was written is reported (the forced end of a close, 6.1).
pub const EXIT_WAIT: Duration = Duration::from_secs(5);

/// The exit status of a sidecar whose connection was refused for good with no harness
/// started (2.5): it holds nothing.
pub const EXIT_UNAUTHORIZED: i32 = 77;

/// At most this many frames are handed to the connection before it says it took them
/// ([`Input::Drained`]): a replay advances by the connection's pace, not all at once.
pub const WINDOW: usize = 256;

/// Whether a row of `kind` keeps the frame it came from in `raw` (4.1, decisions 98 and
/// 99): every frame but a streamed delta's, which keeps its mapped text only (the completed
/// item's frame holds the whole). The one place this is decided.
pub fn keeps_raw(kind: &str) -> bool {
    kind != "delta"
}

/// One input (4.4).
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// A connection to the daemon is made: the core says `hello`.
    Connected,
    /// The connection is lost.
    Disconnected,
    /// The connection was refused for good at its upgrade (HTTP 401, 2.5).
    Unauthorized,
    Frame(FromDaemon),
    /// One line of the harness's output, without its newline.
    Line(Vec<u8>),
    /// One line of the harness's errors: a `notice` event (2.4).
    Stderr(String),
    /// The harness was started: what `harness.json` records of it.
    /// `start`: none when it could not be read.
    /// `boot`: the system's name for this run, as the host read it; none when it could not
    /// be (the `launch` row then has none, 4.3).
    Spawned { pid: u32, start: Option<u64>, pgid: u32, sid: u32, boot: Option<String> },
    /// The harness could not be started; `group`: what its failed start ended of its group,
    /// and what it left, when it was already running (2.8).
    SpawnFailed { reason: String, group: CloseOutcome },
    /// A write to the harness's input failed: its input is unusable.
    InputBroken { reason: String },
    /// The connection has sent the first `taken` frames handed to it since it was made,
    /// `hello` included. It names what it acknowledges, so an acknowledgment that comes late
    /// releases only its own frames, never ones handed after it.
    Drained { taken: u64 },
    /// The harness's processes are gone, or what is left of them at the forced end: its
    /// leader exited (and was reaped) and what was tied to it was signalled, one process a
    /// signal (2.8, 6.1). `unlisted`: what the end needed could not all be read (the
    /// outcome's `incomplete` names it). `left`: what is left of the forced
    /// end's time, which is all an exit may still wait (2.8 step 4).
    Ended { reason: Option<String>, group: CloseOutcome, unlisted: bool, left: Duration },
    Timer(Timer),
    /// TERM, INT or HUP: a close by hand (2.5).
    Signal,
}

/// The core's timers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Timer {
    /// Commit the batched output rows.
    Flush,
    /// Send `head` if the file grew.
    Head,
    /// One the adapter asked for.
    Adapter(u32),
    /// The longest an exit waits for `events` ([`EXIT_WAIT`]).
    Exit,
    /// The time limit of the request of this `seq` (4.5).
    Request(u64),
}

/// When the loop connects again after a lost connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    /// 250 ms doubling to 5 s, with jitter, without limit (2.5).
    Soon,
    /// Every 60 s (2.5: a token ended with a harness running; `refused` with `stay`).
    Slowly,
    /// Not again (`refused` with `close` or `after_turn`).
    Never,
}

/// What follows from an input, in the order it must be performed.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// One transaction, durable before anything after it is performed.
    Commit(Tx),
    /// Bytes to the harness's input; `action` is the request they carry, if any.
    Write { bytes: Vec<u8>, action: Option<String> },
    Send(ToDaemon),
    SetTimer(Timer, Duration),
    StartHarness(Command),
    /// The fence (6.1 step 1): nothing more is written to the harness. What is queued for it
    /// and a write under way are dropped, and its input stays open. **It is performed before
    /// anything of a close is committed**, the close's own row included, so no write can be
    /// completing while the file already says the close was read.
    Fence,
    /// The end of the harness's processes (6.1): the snapshot, the harness's input closed (the
    /// fence first if it was not performed yet), its two moments; [`Input::Ended`] follows,
    /// whatever became of the harness, one never started included. `leave`: the bytes that ask
    /// the harness to exit in its own way (6.1 step 4), written by the host within the close's
    /// one deadline, never by the queue; empty: the input is closed at once.
    EndHarness { leave: Vec<u8> },
    Reconnect(Retry),
    Exit(i32),
    Log(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Harness {
    NotStarted,
    Starting,
    Up,
    /// Being ended: [`Input::Ended`] comes.
    Ending,
    Gone,
}

/// An action of this generation as the core keeps it.
#[derive(Clone, Debug)]
struct Act {
    kind: String,
    /// The request as asked, while it may still be needed (a prompt not yet written).
    target: Option<Value>,
    state: Step,
    outcome: Option<Value>,
    seq: Option<u64>,
}

/// A request of the harness that is open.
#[derive(Clone, Debug)]
struct Open {
    /// The adapter's number of it: what every word about it, or its answer, names.
    instance: u64,
    harness_id: Value,
    kind: String,
    options: Vec<Offer>,
    pending: Pending,
    /// The answer written to it, if one was.
    answer: Option<String>,
    /// The harness waits on it (rule C's one predicate): until the harness says it resolved
    /// it, with an answer written whose word is still to come (14.1.3, the request's table).
    holds: bool,
    /// Its limit: the instant its row records (`expires`, 4.5), which every input's time is
    /// compared with.
    expires: Option<std::time::SystemTime>,
}

/// The running span (4.5). What waits for its evidence belongs to it, and goes with it: an
/// ended span holds nothing.
#[derive(Clone, Debug, Default)]
struct SpanState {
    turn: u32,
    /// The stop whose interrupt this sidecar wrote for it, and the harness turn it named:
    /// at most one, as a span is one stop's object. Its outcome is the one record of whether
    /// it still waits.
    interrupt: Option<String>,
    interrupt_turn: Option<String>,
    /// The prompts echoed in it whose `used` is not yet written, with the harness turn of the
    /// echo (decision 107). Several only when a delivery joined a turn that ran (decision
    /// 116); none is "the" prompt of the span.
    awaiting: Vec<(String, String)>,
    /// The latest harness turn that ran in it.
    latest: Option<String>,
    /// The end a harness turn of it reported last, and of which (rule C).
    ended: Option<Ended>,
}

/// What the harness said of one harness turn's end: how it ended, its usage and its diff.
#[derive(Clone, Debug)]
struct Ended {
    turn: String,
    how: crate::adapter::HarnessEnd,
    usage: Option<Value>,
    diff: Option<Value>,
}

impl SpanState {
    /// How the span's latest harness turn ended, with its usage and diff: none while it has
    /// not reported its end, whatever an earlier one of the span reported (rule C).
    fn last_end(&self) -> Option<&Ended> {
        self.ended.as_ref().filter(|e| self.latest.as_deref() == Some(e.turn.as_str()))
    }
}

/// The connection, in the phases of the protocol (3.2, 3.4). Admission reads this one value:
/// a request is acted on only on a binding.
#[derive(Clone, Debug)]
enum Link {
    /// No connection (being made, or none).
    Down,
    /// Connected, `hello` sent, its own first `owed` not read yet: not bound.
    Hello,
    /// Bound: this connection's first `owed` was read. `cursor`: none until `events`
    /// arrives; then the `seq` of the last notice sent.
    Bound { cursor: Option<u64> },
    /// This connection was refused: it binds nothing, whatever comes on it next.
    Refused,
}

/// Why the core closes (6.1).
#[derive(Clone, Debug)]
struct Closing {
    /// The close's action, when the daemon asked for it; none for a close by hand or a
    /// refusal.
    action: Option<String>,
}

pub struct Core {
    launch: Launch,
    adapter: Box<dyn Adapter>,
    limits: Limits,
    /// The time of the input being handled.
    at: String,
    effects: Vec<Effect>,

    /// The last `seq` given to a row, committed or batched.
    seq: u64,
    /// The last `seq` committed.
    committed: u64,
    /// This generation's first row.
    first: Option<u64>,
    /// The file's identity, given in every `hello` (3.5).
    file: String,
    /// Output rows not yet committed (4.3).
    batched: Vec<Row>,
    tx: Tx,
    flush_set: bool,
    head_set: bool,
    head_sent: u64,
    /// This generation's rows that have a notice, in `seq` order.
    notices: Vec<(u64, ToDaemon)>,
    /// The harness's line being handled: it goes into the first row it gives (4.1).
    raw: Option<Vec<u8>>,
    /// Frames handed to the present connection, every kind counted (`hello` included), and how
    /// many of them it said it sent: the window is the difference.
    handed: u64,
    taken: u64,
    /// Frames that answer the daemon and are no row's notice (an outcome given again),
    /// waiting for room in the window: one per action, the latest.
    replies: Vec<ToDaemon>,
    /// A `take` is due though the situation did not change: after the binding's `events`,
    /// a `more`, and each `ask` (sidecar.md 4.4).
    take_due: bool,
    /// The situation the last `take` of this connection stated.
    stated: Option<Situation>,
    /// `head` is due when there is room.
    head_due: bool,
    /// The connection was made: its `hello` goes at the end of the step.
    hello_due: bool,

    /// This generation's actions: an attempt and its record are of one generation (B4).
    actions: HashMap<String, Act>,
    /// The prompts written and without their echo or refusal, in the order written.
    prompts_out: Vec<String>,
    open: BTreeMap<u64, Open>,
    /// The requests settled with their answer "in doubt", by the adapter's number: the
    /// request's `seq` and the answer's action. A later `Proved` of that number finds its
    /// answer here, and no other (14.1.3, the answer's table).
    doubted: BTreeMap<u64, (u64, String)>,

    harness: Harness,
    spawned: Option<(u32, Option<u64>, u32, u32, Option<String>)>,
    /// The session this generation's `launch` row recorded, read back when the file was
    /// opened: what a close looks for by the second marker after the harness was reaped and
    /// the sidecar started again. None for a generation that never launched.
    recorded_session: Option<String>,
    /// The version this generation's `launch` row recorded, read back the same way.
    recorded_version: Option<String>,
    /// The guide the session holds (its hash), and the one the file recorded of the session
    /// this generation resumes (14.1.3).
    guide: Option<String>,
    resumed_guide: Option<String>,
    /// The prompts written with the guide before them: an echo of one makes it the
    /// session's.
    guided: Vec<String>,
    session: Option<String>,
    model: Option<String>,
    version: Option<String>,
    stop_reason: Option<String>,
    got_owed: bool,

    turn: u32,
    span: Option<SpanState>,
    /// The harness turn that runs.
    running: Option<String>,
    /// Each harness turn seen, and the span it is in.
    harness_turns: HashMap<String, u32>,
    state: Option<Live>,
    quota: Option<QuotaMark>,

    link: Link,
    refused: Option<Then>,
    closing: Option<Closing>,
    /// An exit that waits for the connection to take every notice up to the head.
    exit_pending: Option<i32>,
    /// What is left of the forced end's time when the harness's end finished: all an exit
    /// may wait (2.8 step 4).
    budget: Option<Duration>,
    /// The fence was performed.
    fenced: bool,
    /// The `closed` row, once written.
    closed_row: Option<(u64, CloseOutcome)>,
    exited: bool,
}

impl Core {
    /// The core of `launch`'s generation over what its file holds.
    pub fn new(launch: Launch, adapter: Box<dyn Adapter>, loaded: Loaded) -> Core {
        let limits = adapter.limits();
        let generation = launch.generation;
        let mut core = Core {
            launch,
            adapter,
            limits,
            at: String::new(),
            effects: Vec::new(),
            seq: loaded.head,
            committed: loaded.head,
            first: loaded.first,
            file: loaded.file.clone(),
            batched: Vec::new(),
            tx: Tx::default(),
            flush_set: false,
            head_set: false,
            head_sent: loaded.head,
            notices: Vec::new(),
            raw: None,
            handed: 0,
            taken: 0,
            replies: Vec::new(),
            take_due: false,
            stated: None,
            head_due: false,
            hello_due: false,
            actions: HashMap::new(),
            prompts_out: Vec::new(),
            open: BTreeMap::new(),
            doubted: BTreeMap::new(),
            harness: Harness::NotStarted,
            spawned: None,
            session: None,
            recorded_session: None,
            recorded_version: None,
            guide: None,
            resumed_guide: loaded.guide,
            guided: Vec::new(),
            model: None,
            version: None,
            stop_reason: None,
            got_owed: false,
            turn: 0,
            span: None,
            running: None,
            harness_turns: HashMap::new(),
            state: None,
            quota: None,
            link: Link::Down,
            refused: None,
            closing: None,
            exit_pending: None,
            budget: None,
            fenced: false,
            closed_row: None,
            exited: false,
        };
        for a in loaded.actions {
            core.actions.insert(a.id, Act { kind: a.kind, target: a.target, state: a.state, outcome: a.outcome, seq: a.seq });
        }
        for r in loaded.rows.iter().filter(|r| r.generation == generation) {
            core.turn = core.turn.max(r.turn);
            if r.kind == "launch"
                && core.recorded_session.is_none()
            {
                core.recorded_session = r.body.get("session").and_then(serde_json::Value::as_str).map(str::to_owned);
                core.recorded_version = r.body.get("version").and_then(serde_json::Value::as_str).map(str::to_owned);
            }
            if let Some(n) = notice_of(r) {
                core.notices.push((r.seq, n));
            }
        }
        core
    }

    /// The second marker of the session the harness said it is up on (6.2): what the end of
    /// its processes looks for beside the marker (6.1 step 3); after a start again, the one
    /// this generation's `launch` row recorded. None when it never was up.
    pub fn second_marker(&self) -> Option<(String, String)> {
        let version = if self.session.is_some() { self.version.as_deref() } else { self.recorded_version.as_deref() };
        self.session.as_deref().or(self.recorded_session.as_deref()).and_then(|s| self.adapter.second_marker(version, s))
    }

    /// Handles one input at time `at` (RFC 3339) and returns what follows, in order.
    pub fn step(&mut self, at: &str, input: Input) -> Vec<Effect> {
        if self.exited {
            return Vec::new();
        }
        self.at = at.to_owned();
        // A limit that passed is settled before the input is handled, whatever it is (4.5).
        self.expire();
        match input {
            Input::Connected => self.connected(),
            Input::Disconnected => self.disconnected(),
            Input::Unauthorized => self.unauthorized(),
            Input::Frame(f) => self.frame(f),
            Input::Line(line) => {
                let mut out = Out::default();
                let facts = self.adapter.read(&line, &mut out);
                self.raw = Some(line);
                self.out(out, None);
                for f in facts {
                    self.fact(f);
                }
                // A frame the adapter made no event of is kept in a row of its own (4.1).
                if self.raw.is_some() {
                    self.batch(FRAME, json!({}));
                }
                self.raw = None;
            }
            Input::Stderr(text) => self.batch("notice", json!({"text": text, "level": "stderr"})),
            Input::Spawned { pid, start, pgid, sid, boot } => {
                self.spawned = Some((pid, start, pgid, sid, boot));
                if self.harness == Harness::Starting {
                    let mut out = Out::default();
                    self.adapter.begin(&mut out);
                    self.out(out, None);
                }
            }
            Input::SpawnFailed { reason, group } => {
                self.harness = Harness::Gone;
                self.gone(Some(reason), group);
            }
            Input::InputBroken { reason } => self.fact(crate::adapter::Fact::Failed { reason: format!("the harness's input is broken: {reason}") }),
            Input::Drained { taken } => {
                self.taken = self.taken.max(taken.min(self.handed));
                self.pump();
                if self.exit_pending.is_some() && self.caught_up() {
                    self.exit_now();
                }
            }
            Input::Ended { reason, group, unlisted, left } => {
                // The output's end: what the adapter still holds is given first.
                self.adapter_flush();
                self.harness = Harness::Gone;
                self.budget = Some(left);
                if unlisted {
                    // The outcome's lists cannot say it: what the group held at the end is not
                    // known, and the user is told so beside the outcome.
                    self.row("notice", json!({"text": format!("what the end of the harness's processes needed could not all be read ({}): whether anything of it is still running is not known", group.incomplete.join("; ")), "level": "warning", "show": true}));
                }
                let reason = self.stop_reason.clone().or(reason);
                self.gone(reason, group);
            }
            Input::Timer(t) => self.timer(t),
            Input::Signal => self.close(None),
        }
        // What is reported was made durable first: the frames that report the state go
        // after the commit of everything this input settled, whatever the input (3.3).
        self.commit();
        self.hello();
        self.take();
        std::mem::take(&mut self.effects)
    }

    // ---- the record and the file --------------------------------------------------------

    fn log(&mut self, text: String) {
        self.effects.push(Effect::Log(text));
    }

    /// A row committed with the next transaction; its notice, if it has one, follows the
    /// commit. Returns its `seq`.
    fn row(&mut self, kind: &str, body: Value) -> u64 {
        let row = self.make_row(kind, body);
        let seq = row.seq;
        if let Some(n) = notice_of(&row) {
            self.notices.push((seq, n));
        }
        self.tx.rows.push(row);
        seq
    }

    /// An output row with no notice, committed within [`FLUSH`].
    fn batch(&mut self, kind: &str, body: Value) {
        let row = self.make_row(kind, body);
        debug_assert!(notice_of(&row).is_none(), "a batched row has no notice");
        self.batched.push(row);
        self.flush_soon();
    }

    fn flush_soon(&mut self) {
        if !self.flush_set {
            self.flush_set = true;
            self.effects.push(Effect::SetTimer(Timer::Flush, FLUSH));
        }
    }

    /// What the adapter still holds of the output, as facts (4.1: no piece is lost).
    fn adapter_flush(&mut self) {
        let mut out = Out::default();
        let facts = self.adapter.flush(&mut out);
        self.out(out, None);
        for f in facts {
            self.fact(f);
        }
    }

    fn make_row(&mut self, kind: &str, body: Value) -> Row {
        self.seq += 1;
        self.first.get_or_insert(self.seq);
        // One frame, one row: the first row a line gives that keeps a frame holds it (4.1). A
        // delta row never takes it: a line the adapter said is a streamed delta has none left,
        // and a line that is not one keeps it for its own row, or a `frame` row.
        let raw = if keeps_raw(kind) { self.raw.take() } else { None };
        Row { seq: self.seq, generation: self.launch.generation, turn: self.turn, kind: kind.to_owned(), at: self.at.clone(), body, raw }
    }

    /// Brings `id`'s action to `state`, with its outcome and the outcome's row.
    fn set_action(&mut self, id: &str, state: Step, outcome: Option<Value>, seq: Option<u64>) {
        let Some(a) = self.actions.get_mut(id) else { return };
        a.state = state;
        if outcome.is_some() {
            a.outcome = outcome;
            a.seq = seq;
            // A request with its outcome needs its body no more: the file keeps it.
            a.target = None;
        }
        let a = a.clone();
        // A row first written in this transaction keeps its request; else only its state.
        let target = self.tx.actions.iter().find(|x| x.id == id).and_then(|x| x.target.clone());
        self.tx.actions.retain(|x| x.id != id);
        self.tx.actions.push(Action { id: id.to_owned(), generation: self.launch.generation, kind: a.kind, target, state: a.state, outcome: a.outcome, seq: a.seq, at: self.at.clone() });
    }

    /// Step 1: the request is read, its row `accepted`, committed before anything is decided.
    fn accept(&mut self, r: &Request) {
        let target = serde_json::to_value(&r.what).unwrap_or(Value::Null);
        let kind = r.what.kind();
        // Only a prompt needs its request again (its text, when it is written).
        let keep = matches!(r.what, What::Prompt { .. }).then(|| target.clone());
        self.actions.insert(r.action.clone(), Act { kind: kind.clone(), target: keep, state: Step::Accepted, outcome: None, seq: None });
        self.tx.actions.retain(|x| x.id != r.action);
        self.tx.actions.push(Action { id: r.action.clone(), generation: r.generation, kind, target: Some(target), state: Step::Accepted, outcome: None, seq: None, at: self.at.clone() });
        self.commit();
    }

    /// Commits the transaction under way, with the batched output rows before it, in `seq`
    /// order. Output rows alone wait for [`Core::flush`]: they are committed at most every
    /// [`FLUSH`] (4.3). Then sends the notices the cursor has reached.
    fn commit(&mut self) {
        if self.tx.is_empty() {
            return;
        }
        self.flush();
    }

    /// Commits whatever is pending, output rows alone included.
    fn flush(&mut self) {
        if self.batched.is_empty() && self.tx.is_empty() {
            return;
        }
        let mut tx = std::mem::take(&mut self.tx);
        let mut rows = std::mem::take(&mut self.batched);
        rows.append(&mut tx.rows);
        rows.sort_by_key(|r| r.seq);
        tx.rows = rows;
        if let Some(last) = tx.rows.last() {
            self.committed = self.committed.max(last.seq);
        }
        self.effects.push(Effect::Commit(tx));
        self.pump();
        if !self.head_set {
            self.head_set = true;
            self.effects.push(Effect::SetTimer(Timer::Head, HEAD));
        }
    }

    /// One outcome of `id`, as a row, its notice, and the record.
    fn outcome(&mut self, id: &str, how: How) {
        let promotion = self.outcome_of(id).is_some();
        let seq = self.row("outcome", json!({"action": id, "how": how}));
        let step = match how {
            How::Done(_) | How::Refused => Step::Done,
            How::NotWritten(_) => Step::Accepted,
            How::InDoubt(_) => Step::PossiblyIssued,
        };
        let step = if promotion { Step::Done } else { step };
        self.set_action(id, step, Some(serde_json::to_value(how).unwrap_or(Value::Null)), Some(seq));
    }

    fn outcome_of(&self, id: &str) -> Option<How> {
        self.actions.get(id).and_then(|a| a.outcome.clone()).and_then(|o| serde_json::from_value(o).ok())
    }

    fn out(&mut self, out: Out, action: Option<&str>) {
        for (which, after) in out.timers {
            self.effects.push(Effect::SetTimer(Timer::Adapter(which), after));
        }
        if (self.closing.is_some() || matches!(self.harness, Harness::Ending | Harness::Gone)) && !out.writes.is_empty() {
            // After a close was read nothing is written to the harness (6.1 step 1); nor to a
            // harness that is being ended or is gone.
            self.log(format!("{} write(s) of the adapter dropped: the harness is closing or gone", out.writes.len()));
            return;
        }
        for bytes in out.writes {
            self.effects.push(Effect::Write { bytes, action: action.map(str::to_owned) });
        }
    }

    // ---- the connection -----------------------------------------------------------------

    /// A frame that answers the daemon and is no row's notice (an outcome given again):
    /// it waits for room in the connection's window as a notice does, one per action (the
    /// latest), and [`Core::pump`] sends it. Before `events` nothing but `hello` is sent (3.5).
    fn reply(&mut self, frame: ToDaemon) {
        if !matches!(self.link, Link::Bound { .. }) {
            return;
        }
        let key = reply_key(&frame);
        self.replies.retain(|r| reply_key(r) != key);
        self.replies.push(frame);
        self.pump();
    }

    /// Hands the connection what its window has room for: every frame counts, whatever it is.
    /// First the replies, each checked as it is sent (an outcome given again only at or below
    /// the cursor, 3.5), then `head`, then, in `seq` order, the notices of committed rows
    /// above the cursor. [`Input::Drained`] makes room again. A `take` goes after all of
    /// them, at the end of a step ([`Core::take`]).
    fn pump(&mut self) {
        let Link::Bound { cursor: Some(cursor) } = self.link else { return };
        let mut room = WINDOW.saturating_sub(self.unacked());
        while room > 0 && !self.replies.is_empty() {
            let f = self.replies.remove(0);
            let current = match &f {
                ToDaemon::Outcome { seq, .. } => *seq <= cursor,
                _ => true,
            };
            if current {
                room -= 1;
                self.handed += 1;
                self.effects.push(Effect::Send(f));
            }
        }
        if room > 0 && self.head_due {
            self.head_due = false;
            if self.committed > self.head_sent {
                self.head_sent = self.committed;
                room -= 1;
                self.handed += 1;
                self.effects.push(Effect::Send(ToDaemon::Head { head: self.committed }));
            }
        }
        let from = self.notices.partition_point(|(s, _)| *s <= cursor);
        let upto = self.notices.partition_point(|(s, _)| *s <= self.committed).min(from + room);
        if from >= upto {
            return;
        }
        self.handed += (upto - from) as u64;
        let frames: Vec<ToDaemon> = self.notices[from..upto].iter().map(|(_, n)| n.clone()).collect();
        self.link = Link::Bound { cursor: Some(self.notices[upto - 1].0) };
        self.effects.extend(frames.into_iter().map(Effect::Send));
    }

    /// Frames handed to the connection that it has not said it sent.
    fn unacked(&self) -> usize {
        (self.handed - self.taken) as usize
    }

    /// The connection sent every frame handed to it, and every notice up to the head was
    /// handed to it.
    fn caught_up(&self) -> bool {
        let Link::Bound { cursor: Some(c) } = self.link else { return false };
        self.unacked() == 0 && self.notices.partition_point(|(s, _)| *s <= c) == self.notices.partition_point(|(s, _)| *s <= self.committed)
    }

    /// A connection is made: its `hello` is the first frame handed to it, sent at the end of
    /// the step ([`Core::hello`]).
    fn connected(&mut self) {
        self.link = Link::Hello;
        self.replies.clear();
        self.take_due = false;
        self.stated = None;
        self.head_due = false;
        self.handed = 1;
        self.taken = 0;
        self.hello_due = true;
    }

    /// The connection's `hello`, at the end of the step that made it, after that step's
    /// commit: it describes the file with all that input settled (3.3).
    fn hello(&mut self) {
        if !std::mem::take(&mut self.hello_due) || self.exited {
            return;
        }
        let up = self.harness == Harness::Up;
        let hello = Hello {
            protocol: PROTOCOL,
            agent: self.launch.agent.clone(),
            generation: self.launch.generation,
            harness: self.launch.harness.clone(),
            state: if up { self.state } else { None },
            turn: self.turn,
            session: self.session.clone(),
            runs_model: self.model.clone(),
            runs_version: self.version.clone(),
            carries: crate::protocol::Carries::this_binary(),
            pending: self.open.values().map(|o| o.pending.clone()).collect(),
            head: self.committed,
            file: self.file.clone(),
            quota: self.quota.clone(),
        };
        self.effects.push(Effect::Send(ToDaemon::Hello(hello)));
    }

    fn disconnected(&mut self) {
        self.link = Link::Down;
        self.replies.clear();
        if self.exit_pending.is_some() {
            return self.exit_now();
        }
        let retry = match self.refused {
            Some(Then::Stay) => Retry::Slowly,
            Some(_) => Retry::Never,
            None => Retry::Soon,
        };
        self.effects.push(Effect::Reconnect(retry));
    }

    fn unauthorized(&mut self) {
        self.link = Link::Down;
        if self.harness == Harness::NotStarted {
            // A sidecar that has started no harness exits at once: it holds nothing (2.5).
            self.exit(EXIT_UNAUTHORIZED);
        } else {
            // A process of a generation the row has left: it stays, under its marker, until
            // the user's sweep (2.5).
            self.effects.push(Effect::Reconnect(Retry::Slowly));
        }
    }

    fn frame(&mut self, f: FromDaemon) {
        match f {
            FromDaemon::Owed { requests } => self.owed(requests),
            FromDaemon::Ask { request } => {
                // A `take` follows each `ask`, whatever came of it (4.4).
                self.take_due = true;
                if let Some(r) = self.admit(request) {
                    self.handle(r);
                }
            }
            FromDaemon::Events { after } => self.events(after),
            FromDaemon::More => {
                self.take_due = true;
                // Something waits and the quota keeps it back: the adapter is told (8.2).
                if self.quota.is_some() {
                    let mut out = Out::default();
                    self.adapter.waits(&mut out);
                    self.out(out, None);
                }
            }
            FromDaemon::Refused { reason, then, .. } => {
                let then = Then::read(then.as_deref());
                self.log(format!("refused by the daemon ({reason}); then {then:?}"));
                self.refused = Some(then);
                if !matches!(self.link, Link::Down) {
                    self.link = Link::Refused;
                }
                match then {
                    Then::Close => self.close(None),
                    Then::AfterTurn => {
                        if self.waited_on() || !self.under_way() {
                            self.close(None);
                        }
                    }
                    Then::Stay => {}
                }
            }
        }
    }

    /// Where every request is admitted, an `ask`'s and an `owed`'s alike: only on a binding
    /// (a connection whose own first `owed` was read, and that was not refused, 3.2), and
    /// only of this generation (3.4). Anything else is dropped and logged.
    fn admit(&mut self, r: Request) -> Option<Request> {
        if !matches!(self.link, Link::Bound { .. }) {
            self.log(format!("request {} dropped: this sidecar is not bound", r.action));
            None
        } else if r.generation != self.launch.generation {
            self.log(format!("request {} of generation {} dropped: this is generation {}", r.action, r.generation, self.launch.generation));
            None
        } else {
            Some(r)
        }
    }

    fn owed(&mut self, requests: Vec<Request>) {
        // An `owed` is the daemon's word that this connection is a binding: it binds a
        // connection that sent its `hello` and was not refused, and a refusal to stay was for
        // the one before.
        match self.link {
            Link::Hello => self.link = Link::Bound { cursor: None },
            Link::Bound { .. } => {}
            Link::Down | Link::Refused => return self.log("an owed on a connection that is not to be bound: nothing is done".into()),
        }
        if self.refused == Some(Then::Stay) {
            self.refused = None;
        }
        // What was handed to this generation and has not ended, once per binding, in the
        // keeper's order (B6; the sidecar does not order): one it has a row for is never acted
        // on again; one it has none for is an `ask` that was lost, and is acted on as one. It
        // withdraws nothing (sidecar.md 15.3). A close's completion comes with its `Ended`,
        // an input after this one, so each of the set gets its outcome before `closed` (6.1
        // step 2).
        for r in requests {
            if let Some(r) = self.admit(r) {
                self.handle(r);
            }
        }
        if !self.got_owed {
            self.got_owed = true;
            // It starts no harness before it has read its first `owed` (2.3).
            if self.closing.is_none() && self.harness == Harness::NotStarted {
                self.harness = Harness::Starting;
                let command = self.adapter.command(&self.launch);
                self.effects.push(Effect::StartHarness(command));
            }
        }
    }

    fn events(&mut self, after: u64) {
        // The greater of `after` and the `seq` just before this generation's first row
        // (the head if it has none yet): never a row of an earlier generation (3.5).
        let floor = match self.first {
            Some(f) => f - 1,
            None => self.committed,
        };
        let cursor = after.max(floor);
        if !matches!(self.link, Link::Bound { .. }) {
            return self.log("events on a connection not bound: nothing is sent".into());
        }
        self.link = Link::Bound { cursor: Some(cursor) };
        // The binding's first `take` follows its `owed` and `events` (sidecar.md 15.5).
        self.take_due = true;
        self.pump();
        if self.exit_pending.is_some() && self.caught_up() {
            self.exit_now();
        }
    }

    /// The situation a `take` states (delivery.md 3): free; the turn a stop can be carried out
    /// on now, the running span while a harness turn the harness has named runs in it
    /// (decision 137; sidecar.md 4.5); the requests open, which an answer may answer. With the
    /// harness not up, or a close read, none of them.
    fn situation(&self) -> Situation {
        let up = self.harness == Harness::Up && self.closing.is_none();
        Situation {
            free: self.free(),
            turn: if up && self.running.is_some() { self.span.as_ref().map(|s| s.turn) } else { None },
            open: if up { self.open.keys().copied().collect() } else { Vec::new() },
        }
    }

    /// Free: the harness up, nothing under way, the quota not known used up, no close read.
    fn free(&self) -> bool {
        self.harness == Harness::Up && !self.under_way() && self.quota.is_none() && self.closing.is_none()
    }

    /// At the end of each step: a `take`, when one is due or the situation changed since the
    /// last one this connection stated (4.4). Only on a binding that had its `events`, never
    /// by a sidecar that was refused or is exiting, and after every notice up to the head was
    /// handed, so that the daemon reads the situation after what led to it.
    fn take(&mut self) {
        let Link::Bound { cursor: Some(cursor) } = self.link else { return };
        if self.refused.is_some() || self.exited || self.exit_pending.is_some() || self.unacked() >= WINDOW {
            return;
        }
        if self.notices.partition_point(|(s, _)| *s <= cursor) != self.notices.partition_point(|(s, _)| *s <= self.committed) {
            return;
        }
        let now = self.situation();
        if !self.take_due && self.stated.as_ref() == Some(&now) {
            return;
        }
        self.take_due = false;
        self.stated = Some(now.clone());
        self.handed += 1;
        self.effects.push(Effect::Send(ToDaemon::Take { free: now.free, turn: now.turn, open: now.open }));
    }

    // ---- requests -----------------------------------------------------------------------

    fn handle(&mut self, r: Request) {
        if let Some(a) = self.actions.get(&r.action).cloned() {
            // A request it has a row for is never written again (4.4): its outcome, if it has
            // one, is given again.
            if let (Some(o), Some(seq)) = (&a.outcome, a.seq)
                && a.kind != "close"
                && let Ok(how) = serde_json::from_value::<How>(o.clone())
            {
                self.reply(ToDaemon::Outcome { seq, action: r.action.clone(), how, again: true });
            }
            return;
        }
        if r.what == What::Close {
            // Before the close's row: nothing of a close is durable while a write may still be
            // completing (6.1 step 1).
            self.fence();
        }
        self.accept(&r);
        let id = r.action.clone();
        match r.what {
            What::Unsupported(_) => self.outcome(&id, How::NotWritten(Unwritten::CannotRead)),
            What::Prompt { .. } if self.closing.is_some() => self.outcome(&id, How::NotWritten(Unwritten::Closed)),
            // The harness is not up (2.8; the exit may still wait for the connection): nothing
            // will write it now, and nothing is held for later.
            What::Prompt { .. } if self.harness != Harness::Up => self.outcome(&id, How::NotWritten(Unwritten::HarnessGone)),
            // Written when read, free or not: it joins a turn that runs (decision 116).
            What::Prompt { .. } => self.write_prompt(&id),
            What::Stop { turn } => self.stop(&id, turn),
            What::Answer { request, answer } => self.answer(&id, request, &answer),
            What::Close => self.close(Some(id)),
        }
    }

    /// Something is under way: a harness turn runs, a request it waits on is open, or a prompt is
    /// written and without its echo (4.5).
    fn under_way(&self) -> bool {
        self.running.is_some() || self.waited_on() || !self.prompts_out.is_empty()
    }

    /// A request the harness waits on is open (rule C's one predicate, 14.1.3): what is under
    /// way, `blocked`, a span and `after_turn`'s close read this, and nothing else does.
    fn waited_on(&self) -> bool {
        self.open.values().any(|o| o.holds)
    }

    fn write_prompt(&mut self, id: &str) {
        let text = self.actions.get_mut(id).and_then(|a| a.target.take()).and_then(|t| t.pointer("/prompt/text").and_then(Value::as_str).map(str::to_owned)).unwrap_or_default();
        // A span begins at the write (4.5), unless one is open: the prompt joins it.
        if self.span.is_none() {
            self.begin_span();
        }
        self.prompts_out.push(id.to_owned());
        // The binary's guide goes first while the session holds another (5.1): its write is
        // not its confirmation; the echo is.
        let guide = self.launch.guide.clone().filter(|g| self.guide.as_deref() != Some(g.hash.as_str()));
        let mut body = json!({"action": id, "text": text});
        if let Some(g) = &guide {
            body["guide"] = json!(g.hash);
            self.guided.push(id.to_owned());
        }
        self.row("prompt", body);
        self.update_state();
        // Step 2: `possibly_issued`, durable before the first byte is written (4.2).
        self.set_action(id, Step::PossiblyIssued, None, None);
        self.commit();
        let mut out = Out::default();
        self.adapter.prompt(id, &text, guide.as_ref(), &mut out);
        self.out(out, Some(id));
    }

    fn stop(&mut self, id: &str, turn: u32) {
        // Not written, as for any kind: a close was read first; the harness is not up.
        if self.closing.is_some() {
            return self.outcome(id, How::NotWritten(Unwritten::Closed));
        }
        if self.harness != Harness::Up {
            return self.outcome(id, How::NotWritten(Unwritten::HarnessGone));
        }
        // Its object went first: the turn is not running.
        let Some(span) = self.span.clone().filter(|s| s.turn == turn) else {
            return self.outcome(id, How::Done(Done::AlreadyEnded));
        };
        if span.interrupt.is_some() {
            // Another stop of this turn is in progress (a keeper that broke B5): no attempt is
            // made, and the object is not gone (B4).
            return self.outcome(id, How::NotWritten(Unwritten::InProgress));
        }
        // The span runs and no harness turn the harness has named runs in it: there is
        // nothing to interrupt now (decision 137). No attempt is made, the object is not gone,
        // and nothing of the span is settled by it (4.4).
        let Some(running) = self.running.clone() else {
            return self.outcome(id, How::NotWritten(Unwritten::NothingToStop));
        };
        let mut out = Out::default();
        self.adapter.stop(&crate::adapter::Span { turn, harness_turn: Some(running.clone()) }, &mut out);
        if !out.writes.is_empty() {
            let s = self.span.as_mut().expect("span");
            s.interrupt = Some(id.to_owned());
            s.interrupt_turn = Some(running);
            self.set_action(id, Step::PossiblyIssued, None, None);
            self.commit();
            self.out(out, Some(id));
        } else {
            // An adapter that wrote nothing for a named harness turn breaks section 10: no
            // attempt was made, the same "not written", and it is logged.
            self.log(format!("the adapter wrote nothing to stop harness turn {running}: an adapter's breach"));
            self.out(out, None);
            self.outcome(id, How::NotWritten(Unwritten::NothingToStop));
        }
    }

    fn answer(&mut self, id: &str, request: u64, answer: &Value) {
        if self.closing.is_some() {
            return self.outcome(id, How::NotWritten(Unwritten::Closed));
        }
        if self.harness != Harness::Up {
            return self.outcome(id, How::NotWritten(Unwritten::HarnessGone));
        }
        // The request decides first: one that is not open has ended, whatever the answer's
        // shape (5.5).
        let Some(open) = self.open.get(&request).cloned() else {
            return self.outcome(id, How::NotWritten(Unwritten::RequestEnded));
        };
        if open.answer.is_some() {
            // Another answer to it is in progress (a keeper that broke B5): no attempt is
            // made, and the object is not gone (B4).
            return self.outcome(id, How::NotWritten(Unwritten::InProgress));
        }
        // A request with a form takes its answer whole, unparsed: the core reads nothing of
        // it. A request with options takes `{"option": <id>}`; any other shape is one this
        // version cannot read (3.2).
        let form = open.pending.form.is_some();
        let option = answer.get("option").and_then(Value::as_str);
        if !form && option.is_none() {
            return self.outcome(id, How::NotWritten(Unwritten::CannotRead));
        }
        let payload = if form {
            answer.clone()
        } else {
            match open.options.iter().find(|x| Some(x.id.as_str()) == option) {
                Some(offer) => offer.payload.clone(),
                // An option the request does not offer.
                None => return self.outcome(id, How::NotWritten(Unwritten::CannotRead)),
            }
        };
        // The adapter is asked for the write before the mark, in the order a stop has: nothing
        // of `out` has reached the harness. No write is no attempt (a reply that cannot name
        // one call, 14.1.3): "not written", never marked, the request not noted answered.
        let mut out = Out::default();
        self.adapter.answer(&crate::adapter::HarnessRequest { instance: open.instance, id: open.harness_id.clone(), kind: open.kind.clone() }, &payload, &mut out);
        if out.writes.is_empty() {
            self.log(format!("the adapter wrote nothing for answer {id} to request {request}: a reply of its id cannot name one call"));
            self.out(out, None);
            return self.outcome(id, How::NotWritten(Unwritten::CannotRead));
        }
        self.open.get_mut(&request).expect("open").answer = Some(id.to_owned());
        self.set_action(id, Step::PossiblyIssued, None, None);
        self.commit();
        self.out(out, Some(id));
    }

    // ---- spans and state ----------------------------------------------------------------

    fn begin_span(&mut self) {
        self.turn += 1;
        self.span = Some(SpanState { turn: self.turn, ..SpanState::default() });
        self.row("turn", json!({"phase": "started"}));
    }

    /// `blocked` while a request the harness waits on is open; else `working` while anything is under way; else
    /// `idle`, which is not written while the quota is used up (4.5).
    fn update_state(&mut self) {
        if self.harness != Harness::Up {
            return;
        }
        let want = if self.waited_on() {
            Live::Blocked
        } else if self.under_way() {
            Live::Working
        } else {
            Live::Idle
        };
        if want == Live::Idle && self.quota.is_some() {
            return;
        }
        if self.state != Some(want) {
            self.state = Some(want);
            self.row("state", json!({"state": want}));
        }
    }

    /// After anything that may leave nothing under way: the span's end, the state.
    fn settled_something(&mut self) {
        self.end_span();
        self.update_state();
        if self.refused == Some(Then::AfterTurn) && self.closing.is_none() && !self.under_way() {
            self.close(None);
        }
    }

    fn end_span(&mut self) {
        if self.under_way() {
            return;
        }
        let Some(span) = self.span.take() else { return };
        // A stop still without its outcome had its interrupt written (decision 120).
        self.interrupt_written(&span);
        let end = span.last_end();
        let how = if end.is_some_and(|e| e.how == crate::adapter::HarnessEnd::Interrupted) { TurnHow::Interrupted } else { TurnHow::Finished };
        let stopped_by = if how == TurnHow::Interrupted { span.interrupt.clone() } else { None };
        self.report_end(span.turn, how, stopped_by, end.and_then(|e| e.usage.clone()), end.and_then(|e| e.diff.clone()));
    }

    /// The span's interrupt, if one was written and has no outcome yet, gets "interrupted":
    /// written. Whether it ended the turn is the turn's end (decision 120).
    fn interrupt_written(&mut self, span: &SpanState) {
        if let Some(i) = &span.interrupt
            && self.outcome_of(i).is_none()
        {
            self.outcome(i, How::Done(Done::Interrupted { turn: span.turn }));
        }
    }

    /// A span's end, reported once. It names no prompt: the keeper joins it to what was
    /// taken in that turn (delivery.md B3).
    fn report_end(&mut self, turn: u32, how: TurnHow, stopped_by: Option<String>, usage: Option<Value>, diff: Option<Value>) {
        let posts = if self.limits.posts_certain { Posts::Complete } else { Posts::Unknown };
        let saved = self.turn;
        self.turn = turn;
        let mut body = json!({"phase": "ended", "how": how, "stopped_by": stopped_by, "usage": usage, "posts": posts});
        if diff.is_some() {
            body["diff"] = json!(diff);
        }
        self.row("turn", body);
        self.turn = saved;
    }

    // ---- close and death ----------------------------------------------------------------

    /// Every unfinished request gets its outcome (runtime.md 12.3, 12.5; 2.8, 6.1 step 2).
    /// What was written and has no outcome is in doubt: a prompt with no echo, a stop whose
    /// interrupt went out (decision 121), an answer not proved. Then the open span ends
    /// `unknown`, so that what was taken in it and has no evidence of done ends unknown too
    /// (delivery.md 5.1, row 23).
    fn settle_all(&mut self, doubt: Doubt) {
        for p in std::mem::take(&mut self.prompts_out) {
            self.outcome(&p, How::InDoubt(doubt));
        }
        if let Some(i) = self.span.as_ref().and_then(|s| s.interrupt.clone())
            && self.outcome_of(&i).is_none()
        {
            self.outcome(&i, How::InDoubt(doubt));
        }
        for (seq, o) in std::mem::take(&mut self.open) {
            if let Some(a) = &o.answer
                && self.outcome_of(a).is_none()
            {
                self.outcome(a, How::InDoubt(doubt));
                self.doubted.insert(o.instance, (seq, a.clone()));
            }
            self.row("settled", json!({"request": seq, "how": crate::protocol::Settled::Gone}));
        }
        self.running = None;
        if let Some(span) = self.span.take() {
            let end = span.last_end();
            self.report_end(span.turn, TurnHow::Unknown, None, end.and_then(|e| e.usage.clone()), end.and_then(|e| e.diff.clone()));
        }
        self.commit();
    }

    /// A close: by the daemon (`action`), by hand or by a refusal (6.1).
    fn close(&mut self, action: Option<String>) {
        if let Some(c) = &mut self.closing {
            // A close asked while one by hand or by a refusal is under way: it is that close,
            // and gets its outcome (a generation is closed once; its `closed` ends every
            // close of it, each its own action `close:<thing>`).
            if let Some(id) = action
                && c.action.is_none()
            {
                c.action = Some(id.clone());
                match self.closed_row.clone() {
                    Some((seq, outcome)) => self.set_action(&id, Step::Done, Some(serde_json::to_value(&outcome).unwrap_or(Value::Null)), Some(seq)),
                    None => self.set_action(&id, Step::PossiblyIssued, None, None),
                }
                self.commit();
            }
            return;
        }
        self.closing = Some(Closing { action: action.clone() });
        // The fence comes before anything of the close is committed (6.1 step 1).
        self.fence();
        if let Some(id) = &action {
            // A close is idempotent on its generation: its row is `possibly_issued` (6.1
            // step 1); from here nothing is written to the harness.
            self.set_action(id, Step::PossiblyIssued, None, None);
            self.commit();
        }
        self.settle_all(Doubt::Gone);
        // One path for every close, whatever became of the harness (6.1): never started,
        // running, exited and held, or reaped (2.8). What the end finds differs, not the path;
        // its `Ended` comes as an input of its own, after the rest of an `owed` it was in.
        if self.harness != Harness::Ending {
            // A harness that is up is asked to exit in its own way (6.1 step 4); a close that
            // joins an end already under way (2.8) asks nothing, there is nobody left to ask.
            let mut out = Out::default();
            if self.harness == Harness::Up {
                self.adapter.leave(&mut out);
            }
            for (which, after) in out.timers {
                self.effects.push(Effect::SetTimer(Timer::Adapter(which), after));
            }
            self.harness = Harness::Ending;
            self.effects.push(Effect::EndHarness { leave: out.writes.concat() });
        }
    }

    fn closed(&mut self, outcome: CloseOutcome) {
        let seq = self.row("closed", json!({"outcome": outcome}));
        self.closed_row = Some((seq, outcome.clone()));
        if let Some(Some(id)) = self.closing.as_ref().map(|c| c.action.clone()) {
            self.set_action(&id, Step::Done, Some(serde_json::to_value(&outcome).unwrap_or(Value::Null)), Some(seq));
        }
        self.commit();
        self.exit(0);
    }

    /// The harness is gone (2.8), or never started.
    fn gone(&mut self, reason: Option<String>, group: CloseOutcome) {
        if self.closing.is_some() {
            return self.closed(group);
        }
        self.settle_all(Doubt::Gone);
        self.row("stopped", json!({"reason": reason, "group": group}));
        self.commit();
        self.exit(0);
    }

    /// The fence (6.1 step 1), once, for a harness that may have a pipe: from here nothing
    /// is written to it.
    fn fence(&mut self) {
        if !self.fenced && matches!(self.harness, Harness::Starting | Harness::Up) {
            self.fenced = true;
            self.effects.push(Effect::Fence);
        }
    }

    /// Exits once what was written is reported: with a connection, when it has taken every
    /// notice up to the head, the last (`closed` or `stopped`) included. Nothing but `hello`
    /// goes before `events` (3.5), and the daemon sends it right after the first `owed`, so
    /// that is waited for too. The wait is within what is left of the forced end (2.8 step 4;
    /// [`EXIT_WAIT`] when no harness was ended); with nothing left, or no connection, it
    /// exits at once and the daemon reads the file.
    fn exit(&mut self, status: i32) {
        self.flush();
        let wait = self.budget.unwrap_or(EXIT_WAIT);
        if matches!(self.link, Link::Down) || self.caught_up() || wait.is_zero() {
            self.exited = true;
            self.effects.push(Effect::Exit(status));
            return;
        }
        if self.exit_pending.is_none() {
            self.exit_pending = Some(status);
            self.effects.push(Effect::SetTimer(Timer::Exit, wait));
        }
    }

    fn exit_now(&mut self) {
        if let Some(status) = self.exit_pending.take() {
            self.exited = true;
            self.effects.push(Effect::Exit(status));
        }
    }

    fn timer(&mut self, t: Timer) {
        match t {
            Timer::Flush => {
                self.flush_set = false;
                self.adapter_flush();
                self.flush();
            }
            Timer::Head => {
                self.head_set = false;
                if matches!(self.link, Link::Bound { cursor: Some(_) }) && self.committed > self.head_sent {
                    self.head_due = true;
                    self.pump();
                }
            }
            Timer::Exit => self.exit_now(),
            Timer::Request(seq) => self.limit(seq),
            Timer::Adapter(which) => {
                let mut out = Out::default();
                let facts = self.adapter.timer(which, &mut out);
                self.out(out, None);
                for f in facts {
                    self.fact(f);
                }
            }
        }
    }
}

/// Which reply a later one of the same action replaces.
fn reply_key(f: &ToDaemon) -> (u8, &str) {
    match f {
        ToDaemon::Outcome { action, .. } => (1, action),
        _ => (2, ""),
    }
}

/// What a `take` states (delivery.md 3).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Situation {
    free: bool,
    turn: Option<u32>,
    open: Vec<u64>,
}

impl std::fmt::Debug for Core {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Core").field("agent", &self.launch.agent).field("generation", &self.launch.generation).field("turn", &self.turn).finish_non_exhaustive()
    }
}
