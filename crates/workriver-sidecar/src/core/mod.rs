//! The core (sidecar.md 4.4): **a function of one input.** It is called with one input (a
//! frame of the daemon, a line of the harness, a timer, the harness's end, a connection made
//! or lost) and returns what follows, in order: the transactions to commit to the file, the
//! bytes to write to the harness, the frames to send, the timers to set, the harness to start
//! or end, the reconnect to make, the exit. It reads no clock and no socket: the loop gives
//! it the time of each input and performs what it returns, in that order. So a test drives
//! the real core one step at a time, in any order it chooses.
//!
//! What it owns: the agent's entries (4.1, 4.2), and alone decides when each is carried out
//! and which first (delivery.md R4, section 5); turns as spans (4.5); the requests of the
//! harness that are open; and the cursor of what it has sent (3.5). What a `give` brings it
//! keeps as entries, and at the end of every step it looks at them once ([`Core::look`]).

mod entries;
mod facts;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use serde_json::{Value, json};

use crate::adapter::{Adapter, Command, Event, Offer, Out};
use crate::file::{Entry as Kept, FRAME, Loaded, Row, Tx};
use crate::launch::Launch;
use crate::protocol::{self, Background, CloseOutcome, FromDaemon, Hello, Live, PROTOCOL, Pending, ToDaemon, TurnHow};

use crate::notice::{notice_of, pending_of};

pub use entries::a_close_of;

/// Output rows are committed at most this often (4.3).
pub const FLUSH: Duration = Duration::from_millis(100);
/// The body of a `delta` row joined of several pieces stays below this, as it is stored (4.1):
/// far from a page, above which a row is sent up in parts.
const JOINED_BYTES: usize = 64 * 1024;
/// `head` is sent at most this often (3.3).
pub const HEAD: Duration = Duration::from_millis(200);
/// An exit on a connection that has not yet had its `events` waits for it this long at most,
/// so that what was written is reported (the forced end of a close, 6.1).
pub const EXIT_WAIT: Duration = Duration::from_secs(5);
/// While the harness cannot be used now, the sidecar looks once a minute (8.2, decision 177).
pub const MINUTE: Duration = Duration::from_secs(60);

/// The exit status of a sidecar whose connection was refused for good with no harness
/// started (2.5): it holds nothing.
pub const EXIT_UNAUTHORIZED: i32 = 77;

/// At most this many frames are handed to the connection before it says it took them
/// ([`Input::Drained`]): a replay advances by the connection's pace, not all at once.
pub const WINDOW: usize = 256;

/// Whether a row of `kind` keeps the frame it came from in `raw` (4.1, decisions 98 and
/// 99): every frame but a streamed delta's, which keeps its mapped text only (the completed
/// item's frame holds the whole), joined with the pieces beside it ([`Core::batch`]). The one
/// place this is decided.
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
    /// and what it left, when it was already running (2.8). `leader_gone`: the harness is
    /// known gone (never started, or its exit was seen), by its child's state.
    SpawnFailed { reason: String, group: CloseOutcome, leader_gone: bool },
    /// A write to the harness's input failed: its input is unusable.
    InputBroken { reason: String },
    /// A write that names this entry went into the harness's input whole (14.1.3, "The
    /// removal", *Added*): written, which says nothing of what the harness did with it. A
    /// write dropped before it was whole (the fence, a failed pipe, the harness's end) gives
    /// none.
    Written { entry: String },
    /// The connection has sent the first `taken` frames handed to it since it was made,
    /// `hello` included. It names what it acknowledges, so an acknowledgment that comes late
    /// releases only its own frames, never ones handed after it.
    Drained { taken: u64 },
    /// The harness's processes are gone, or what is left of them at the forced end: its
    /// leader exited (and was reaped) and what was tied to it was signalled, one process a
    /// signal (2.8, 6.1). `unlisted`: what the end needed could not all be read (the
    /// outcome's `incomplete` names it). `left`: what is left of the forced
    /// end's time, which is all an exit may still wait (2.8 step 4). `leader_gone`: the
    /// leader is known gone (none was started, its exit was seen, or it was reaped), by its
    /// child's state; else the forced end ran out with it still there, or its wait failed.
    Ended { reason: Option<String>, group: CloseOutcome, unlisted: bool, left: Duration, leader_gone: bool },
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
    /// The minute's look while the harness cannot be used now ([`MINUTE`], 8.2).
    Minute,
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
    /// Every 60 s (2.5: a token ended with a harness running).
    Slowly,
    /// Not again (`refused`).
    Never,
}

/// What follows from an input, in the order it must be performed.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// One transaction, durable before anything after it is performed.
    Commit(Tx),
    /// Bytes to the harness's input; `entry`: the entry they carry out, if any, whose
    /// [`Input::Written`] follows when they are written whole.
    Write { bytes: Vec<u8>, entry: Option<String> },
    Send(ToDaemon),
    SetTimer(Timer, Duration),
    StartHarness(Command),
    /// The fence (6.1 step 1): nothing more is written to the harness. What is queued for it
    /// and a write under way are dropped, and its input stays open. **It is performed before
    /// anything of a close is committed**, the close's own entry included, so no write can be
    /// completing while the file already says the close was begun.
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

/// An answer begun to an open request: its entry, and whether a reply to its write is to
/// come (rule E: with none, the write done is its `effect`; with one, the request's
/// `Resolved`).
#[derive(Clone, Debug)]
struct Answering {
    entry: String,
    reply: bool,
}

/// A request of the harness that is open.
#[derive(Clone, Debug)]
struct Open {
    /// The adapter's number of it: what every word about it, or its answer, names.
    instance: u64,
    harness_id: Option<Value>,
    options: Vec<Offer>,
    pending: Pending,
    /// The answer begun to it, if one was.
    answer: Option<Answering>,
    /// The harness waits on it (rule C's one predicate, 14.1.3).
    holds: bool,
    /// Its limit: the instant its row records (`expires`, 4.5), which every input's time is
    /// compared with.
    expires: Option<std::time::SystemTime>,
}

/// The message that is begun and has no result yet: at most one, as "free" allows one.
#[derive(Clone, Debug)]
struct Message {
    id: String,
    /// Its prompt carried the binary's guide: its `effect` makes it the session's (5.1).
    guided: bool,
    /// The harness turn its prompt is in: the one the first of its own frames names, the
    /// harness's answer to its write or its echo (5.2); a turn the harness announced
    /// meanwhile is not it. Its evidence, its turn's end and a "cannot be used now" of its
    /// turn are of this one alone. None until one names it: then only the write's error, the
    /// harness's death or a close ends it.
    turn: Option<String>,
    /// Whether the model's output in that turn is its evidence. For one put into a running turn
    /// only from its echo on: until then the turn goes on with what it had (5.3).
    read: bool,
}

/// The statements waiting for room in the window, in the order they were made: one per id,
/// the latest, which takes the place of the one of its id that waits, at the end (3.3).
/// Ordered by the number each is made with and found by its id, so that stating many ids (a
/// `give` after `hello`) scans no backlog.
#[derive(Debug, Default)]
struct Statements {
    next: u64,
    order: BTreeMap<u64, protocol::Entry>,
    by_id: HashMap<String, u64>,
}

impl Statements {
    fn put(&mut self, s: protocol::Entry) {
        if let Some(waiting) = self.by_id.insert(s.id.clone(), self.next) {
            self.order.remove(&waiting);
        }
        self.order.insert(self.next, s);
        self.next += 1;
    }

    /// The first `n`, in order; `n` is at most [`Statements::len`].
    fn take(&mut self, n: usize) -> Vec<protocol::Entry> {
        (0..n)
            .map(|_| {
                let (_, s) = self.order.pop_first().expect("n is at most the statements waiting");
                self.by_id.remove(&s.id);
                s
            })
            .collect()
    }

    fn len(&self) -> usize {
        self.order.len()
    }

    fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    fn clear(&mut self) {
        self.order.clear();
        self.by_id.clear();
    }
}

/// The running span (4.5). What waits for its evidence belongs to it, and goes with it: an
/// ended span holds nothing.
#[derive(Clone, Debug, Default)]
struct SpanState {
    turn: u32,
    /// The interrupt this sidecar wrote for it: the stop's entry and the harness turn it
    /// named. At most one, as a span is one stop's object. A stop that comes later joins it
    /// (its entry begun in this span, no second write).
    interrupt: Option<Interrupt>,
    /// The latest harness turn that ran in it.
    latest: Option<String>,
    /// The end a harness turn of it reported last, and of which (rule C).
    ended: Option<Ended>,
}

/// The interrupt written for a span: the stop's entry, and the harness turn it named.
#[derive(Clone, Debug)]
struct Interrupt {
    stop: String,
    turn: String,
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
/// a `give` is acted on only on a binding.
#[derive(Clone, Debug)]
enum Link {
    /// No connection (being made, or none).
    Down,
    /// Connected, `hello` sent, its own first `give` not read yet: not bound.
    Hello,
    /// Bound: this connection's first `give` was read. `cursor`: none until `events`
    /// arrives; then the `seq` of the last notice sent.
    Bound { cursor: Option<u64> },
    /// This connection was refused: it binds nothing, whatever comes on it next.
    Refused,
}

pub struct Core {
    launch: Launch,
    adapter: Box<dyn Adapter>,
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
    /// The bytes of the newest `delta` row's body, as it is stored.
    delta_bytes: usize,
    /// Where that row's item has its name ([`Event::within`]).
    delta_within: Value,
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
    /// The entries to state (`entry`, 3.3) on this binding, each as it is now: one per id,
    /// the latest, waiting for room in the window.
    statements: Statements,
    /// `head` is due when there is room.
    head_due: bool,
    /// The commands the harness has running now ([`Core::in_background`] is what is said of
    /// them), and what this connection was last told.
    background: Option<Background>,
    background_said: Option<Background>,
    /// The connection was made: its `hello` goes at the end of the step.
    hello_due: bool,

    /// Every entry of the file, whatever start wrote it (4.1), by id.
    entries: HashMap<String, Kept>,
    /// The entries not ended, in the order of delivery.md R4: `(order_no, no, id)`.
    live: BTreeSet<(u32, i64, String)>,
    /// The settling function for the processes of the starts before ran (section 5).
    settled_before: bool,
    /// The message begun and without its result.
    message: Option<Message>,
    /// While the note stands, an ask or a try is due (the minute, or a message's arrival).
    asking: bool,
    minute_set: bool,
    open: BTreeMap<u64, Open>,

    harness: Harness,
    spawned: Option<(u32, Option<u64>, u32, u32, Option<String>)>,
    /// The guide the session holds (its hash), and the one the file recorded of the session
    /// this generation resumes (14.1.3).
    guide: Option<String>,
    resumed_guide: Option<String>,
    session: Option<String>,
    model: Option<String>,
    version: Option<String>,
    stop_reason: Option<String>,
    no_session: bool,
    /// The first `give` was read: the harness may be started (2.3).
    given: bool,

    turn: u32,
    span: Option<SpanState>,
    /// The harness turn that runs.
    running: Option<String>,
    /// Each harness turn seen, and the span it is in.
    harness_turns: HashMap<String, u32>,
    state: Option<Live>,
    /// The `seq` of this start's first `state`, once its harness is up.
    up_seq: Option<u64>,
    /// The data service has recorded that `state` (3.4). It stays so for this start, whatever
    /// its connection does.
    recorded: bool,
    /// The note "the harness cannot be used now", with its reason (8.2).
    unusable: Option<String>,

    link: Link,
    refused: bool,
    /// A close is under way: by an entry, by hand or by a refusal (6.1).
    closing: bool,
    /// An exit that waits for the connection to take every notice up to the head.
    exit_pending: Option<i32>,
    /// What is left of the forced end's time when the harness's end finished: all an exit
    /// may wait (2.8 step 4).
    budget: Option<Duration>,
    /// The fence was performed.
    fenced: bool,
    /// The `closed` row is written: this start is closed.
    closed: bool,
    exit_status: Option<i32>,
}

impl Core {
    /// The core of `launch`'s generation over what its file holds.
    pub fn new(launch: Launch, adapter: Box<dyn Adapter>, loaded: Loaded) -> Core {
        let generation = launch.generation;
        let mut core = Core {
            launch,
            adapter,
            at: String::new(),
            effects: Vec::new(),
            seq: loaded.head,
            committed: loaded.head,
            first: loaded.first,
            file: loaded.file.clone(),
            batched: Vec::new(),
            delta_bytes: 0,
            delta_within: Value::Null,
            tx: Tx::default(),
            flush_set: false,
            head_set: false,
            head_sent: loaded.head,
            notices: Vec::new(),
            raw: None,
            handed: 0,
            taken: 0,
            statements: Statements::default(),
            head_due: false,
            background: None,
            background_said: None,
            hello_due: false,
            entries: HashMap::new(),
            live: BTreeSet::new(),
            settled_before: false,
            message: None,
            asking: false,
            minute_set: false,
            open: BTreeMap::new(),
            harness: Harness::NotStarted,
            spawned: None,
            session: None,
            guide: None,
            resumed_guide: loaded.guide,
            model: None,
            version: None,
            stop_reason: None,
            no_session: false,
            given: false,
            turn: 0,
            span: None,
            running: None,
            harness_turns: HashMap::new(),
            state: None,
            up_seq: None,
            recorded: false,
            unusable: None,
            link: Link::Down,
            refused: false,
            closing: false,
            exit_pending: None,
            budget: None,
            fenced: false,
            closed: false,
            exit_status: None,
        };
        for e in loaded.entries {
            if !matches!(e.state, crate::file::EntryState::Ended(_)) {
                core.live.insert((e.order_no, e.no, e.id.clone()));
            }
            core.entries.insert(e.id.clone(), e);
        }
        for r in loaded.rows.iter().filter(|r| r.generation == generation) {
            core.turn = core.turn.max(r.turn);
            if let Some(n) = notice_of(r) {
                core.notices.push((r.seq, n));
            }
        }
        core
    }

    /// Handles one input at time `at` (RFC 3339) and returns what follows, in order.
    pub fn step(&mut self, at: &str, input: Input) -> Vec<Effect> {
        if self.exit_status.is_some() {
            return Vec::new();
        }
        self.at = at.to_owned();
        // Before anything else, once: what the starts before left begun is settled (section 5).
        if !std::mem::replace(&mut self.settled_before, true) {
            self.settle_entries();
            self.commit();
        }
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
            Input::SpawnFailed { reason, group, leader_gone } => {
                self.harness = Harness::Gone;
                if leader_gone {
                    self.gone(Some(reason), group);
                } else {
                    self.unconfirmed(Some(reason), group);
                }
            }
            Input::InputBroken { reason } => self.fact(crate::adapter::Fact::Failed { reason: format!("the harness's input is broken: {reason}") }),
            Input::Written { entry } => self.written(&entry),
            Input::Drained { taken } => {
                self.taken = self.taken.max(taken.min(self.handed));
            }
            Input::Ended { reason, group, unlisted, left, leader_gone } => {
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
                if leader_gone {
                    self.gone(reason, group);
                } else {
                    self.unconfirmed(reason, group);
                }
            }
            Input::Timer(t) => self.timer(t),
            Input::Signal => self.close(None),
        }
        // Whatever happened, the entries are looked at, once (delivery.md section 5).
        self.look();
        // What is reported was made durable first: the frames that report the state go
        // after the commit of everything this input settled, whatever the input (3.3).
        self.commit();
        self.hello();
        self.pump();
        if self.exit_pending.is_some() && self.caught_up() {
            self.exit_now();
        }
        if let Some(status) = self.exit_status {
            self.effects.push(Effect::Exit(status));
        }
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

    /// Adds a piece's text to the newest row not yet committed, `frame` rows passed over, where
    /// that is a `delta` of the same item, `of` and turn with room for it (4.1), the item's name
    /// of one thread and turn of the harness. Such a piece makes no row and takes no `seq`. None
    /// goes to an older row: it would stand before a row it followed.
    fn join(&mut self, Event { body: piece, within, .. }: &Event) -> bool {
        // What the line under way gave with a notice is newer than every batched row.
        if !self.tx.rows.is_empty() || piece["item"].as_str().is_none_or(str::is_empty) {
            return false;
        }
        let Some(row) = self.batched.iter_mut().rev().find(|r| r.kind != FRAME) else { return false };
        if row.kind != "delta" || row.turn != self.turn || self.delta_within != *within || row.body["item"] != piece["item"] || row.body["of"] != piece["of"] {
            return false;
        }
        let (Value::String(text), Value::String(more)) = (&mut row.body["text"], &piece["text"]) else { return false };
        // As stored, without its quotes: the row's own text is not encoded again for each piece.
        let bytes = self.delta_bytes + piece["text"].to_string().len() - 2;
        if bytes >= JOINED_BYTES {
            return false;
        }
        text.push_str(more);
        self.delta_bytes = bytes;
        true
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

    /// Commits the transaction under way, with the batched output rows before it, in `seq`
    /// order. Output rows alone wait for [`Core::flush`]: they are committed at most every
    /// [`FLUSH`] (4.3).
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
        if !self.head_set {
            self.head_set = true;
            self.effects.push(Effect::SetTimer(Timer::Head, HEAD));
        }
    }

    /// What the adapter wrote, for `entry` when it carries one out.
    fn out(&mut self, out: Out, entry: Option<&str>) {
        if (self.closing || matches!(self.harness, Harness::Ending | Harness::Gone)) && !out.writes.is_empty() {
            // After a close was read nothing is written to the harness (6.1 step 1); nor to a
            // harness that is being ended or is gone.
            self.log(format!("{} write(s) of the adapter dropped: the harness is closing or gone", out.writes.len()));
            return;
        }
        for bytes in out.writes {
            self.effects.push(Effect::Write { bytes, entry: entry.map(str::to_owned) });
        }
    }

    // ---- the connection -----------------------------------------------------------------

    /// Hands the connection what its window has room for: every frame counts, whatever it is.
    /// First the statements, then `head` (so what it says of the background is there before an
    /// `idle` row is), then, in `seq` order, the notices of committed rows above the cursor.
    /// [`Input::Drained`] makes room again. Before `events` nothing but `hello` and the
    /// statements is sent (3.5).
    fn pump(&mut self) {
        let Link::Bound { cursor } = self.link else { return };
        let mut room = WINDOW.saturating_sub(self.unacked());
        let n = room.min(self.statements.len());
        if n > 0 {
            room -= n;
            self.handed += n as u64;
            let sent = self.statements.take(n);
            self.effects.extend(sent.into_iter().map(|e| Effect::Send(ToDaemon::Entry(e))));
        }
        let Some(cursor) = cursor else { return };
        if room > 0 && self.head_due {
            self.head_due = false;
            let background = self.in_background();
            if self.committed > self.head_sent || background != self.background_said {
                self.head_sent = self.committed;
                self.background_said = background.clone();
                room -= 1;
                self.handed += 1;
                self.effects.push(Effect::Send(ToDaemon::Head { head: self.committed, background }));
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

    /// The connection sent every frame handed to it, every statement was handed to it, and
    /// every notice up to the head.
    fn caught_up(&self) -> bool {
        let Link::Bound { cursor: Some(c) } = self.link else { return false };
        self.unacked() == 0 && self.statements.is_empty() && self.notices.partition_point(|(s, _)| *s <= c) == self.notices.partition_point(|(s, _)| *s <= self.committed)
    }

    /// A connection is made: its `hello` is the first frame handed to it, sent at the end of
    /// the step ([`Core::hello`]).
    fn connected(&mut self) {
        self.link = Link::Hello;
        self.statements.clear();
        self.head_due = false;
        self.handed = 1;
        self.taken = 0;
        self.hello_due = true;
    }

    /// The connection's `hello`, at the end of the step that made it, after that step's
    /// commit: it describes the file with all that input settled (3.3).
    fn hello(&mut self) {
        if !std::mem::take(&mut self.hello_due) || self.exit_status.is_some() {
            return;
        }
        let up = self.harness == Harness::Up;
        self.background_said = self.in_background();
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
            head: self.committed,
            file: self.file.clone(),
            unusable: self.unusable.clone(),
            background: self.background_said.clone(),
        };
        self.effects.push(Effect::Send(ToDaemon::Hello(hello)));
    }

    fn disconnected(&mut self) {
        self.link = Link::Down;
        // What was not stated is stated when the next `give` names its delivery (R6).
        self.statements.clear();
        if self.exit_pending.is_some() {
            return self.exit_now();
        }
        let retry = if self.refused { Retry::Never } else { Retry::Soon };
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
            FromDaemon::Give { deliveries } => self.give(deliveries),
            FromDaemon::Events { after } => self.events(after),
            FromDaemon::Recorded { seq } => self.recorded_to(seq),
            FromDaemon::Refused { reason } => {
                self.log(format!("refused by the daemon ({reason}): closing"));
                self.refused = true;
                if !matches!(self.link, Link::Down) {
                    self.link = Link::Refused;
                }
                self.close(None);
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
        // A change since `hello` whose time for a `head` passed unsaid.
        self.head_due |= self.in_background() != self.background_said;
    }

    /// This agent runs in the data service's record, which holds its rows up to `seq`. The one
    /// word that says so: a position says what was read, not that a start was completed by it.
    fn recorded_to(&mut self, seq: u64) {
        if !matches!(self.link, Link::Bound { .. }) {
            return self.log("recorded on a connection not bound: nothing is begun by it".into());
        }
        self.recorded |= self.up_seq.is_some_and(|up| seq >= up);
    }

    // ---- spans and state ----------------------------------------------------------------

    /// Something is under way: a harness turn runs, a request it waits on is open, or a
    /// message is begun and without its result (4.5).
    fn under_way(&self) -> bool {
        self.running.is_some() || self.waited_on() || self.message.is_some()
    }

    /// A request the harness waits on is open (rule C's one predicate, 14.1.3): what is under
    /// way, `blocked` and a span read this, and nothing else does.
    fn waited_on(&self) -> bool {
        self.open.values().any(|o| o.holds)
    }

    fn begin_span(&mut self) {
        self.turn += 1;
        self.span = Some(SpanState { turn: self.turn, ..SpanState::default() });
        self.row("turn", json!({"phase": "started"}));
    }

    /// `blocked` while a request the harness waits on is open; else `working` while anything is under way; else
    /// `idle`, also while the note "cannot be used now" stands: it is beside the state (4.5).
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
        if self.state != Some(want) {
            self.state = Some(want);
            self.row("state", json!({"state": want}));
            self.head_due |= want == Live::Idle && self.in_background() != self.background_said;
        }
    }

    /// What is said to run in the background: nothing but while the state is `idle`, since in a
    /// turn a command may be the turn's own (3.3).
    fn in_background(&self) -> Option<Background> {
        self.background.clone().filter(|_| self.harness == Harness::Up && self.state == Some(Live::Idle))
    }

    /// After anything that may leave nothing under way: the span's end, the state.
    fn settled_something(&mut self) {
        self.end_span();
        self.update_state();
    }

    fn end_span(&mut self) {
        if self.under_way() {
            return;
        }
        let Some(span) = self.span.take() else { return };
        let end = span.last_end();
        let how = if end.is_some_and(|e| e.how == crate::adapter::HarnessEnd::Interrupted) { TurnHow::Interrupted } else { TurnHow::Finished };
        // A failed turn is `finished`, and says why (3.3).
        let why = end.is_some_and(|e| e.how == crate::adapter::HarnessEnd::Failed).then_some(crate::protocol::Why::Failed);
        self.report_end(span.turn, how, why, end.and_then(|e| e.usage.clone()), end.and_then(|e| e.diff.clone()));
    }

    /// A span's end, reported once. It names no delivery (3.3).
    fn report_end(&mut self, turn: u32, how: TurnHow, why: Option<crate::protocol::Why>, usage: Option<Value>, diff: Option<Value>) {
        let saved = self.turn;
        self.turn = turn;
        let mut body = json!({"phase": "ended", "how": how, "usage": usage});
        if diff.is_some() {
            body["diff"] = json!(diff);
        }
        if why.is_some() {
            body["why"] = json!(why);
        }
        self.row("turn", body);
        self.turn = saved;
    }

    // ---- close and death ----------------------------------------------------------------

    /// The harness process of this start is gone, or a close ends it (section 5; 2.8, 6.1
    /// step 2): the settling function, every open request `gone`, and the open span ends
    /// `unknown` (4.5).
    fn settle_all(&mut self) {
        self.settle_entries();
        for (seq, _) in std::mem::take(&mut self.open) {
            self.row("settled", json!({"request": seq, "how": crate::protocol::Settled::Gone}));
        }
        self.running = None;
        if let Some(span) = self.span.take() {
            let end = span.last_end();
            self.report_end(span.turn, TurnHow::Unknown, None, end.and_then(|e| e.usage.clone()), end.and_then(|e| e.diff.clone()));
        }
        self.commit();
    }

    /// A close: by a close entry of this start (`entry`), by hand or by a refusal (6.1). A
    /// generation is closed once: a close that comes while one is under way joins it, and
    /// every close entry of this start ends `effect` with the `closed` row.
    fn close(&mut self, entry: Option<&str>) {
        let first = !self.closing;
        if first {
            self.closing = true;
            // The fence comes before anything of the close is committed (6.1 step 1).
            self.fence();
        }
        if let Some(id) = entry {
            let generation = self.launch.generation;
            self.begin(id, generation, self.turn);
            self.commit();
        }
        if !first {
            return;
        }
        self.settle_all();
        // One path for every close, whatever became of the harness (6.1): never started,
        // running, exited and held, or reaped (2.8). What the end finds differs, not the path.
        if self.harness != Harness::Ending {
            // A harness that is up is asked to exit in its own way (6.1 step 4); a close that
            // joins an end already under way (2.8) asks nothing, there is nobody left to ask.
            let mut out = Out::default();
            if self.harness == Harness::Up {
                self.adapter.leave(&mut out);
            }
            self.harness = Harness::Ending;
            self.effects.push(Effect::EndHarness { leave: out.writes.concat() });
        }
    }

    fn closed(&mut self, outcome: CloseOutcome) {
        self.row("closed", json!({"outcome": outcome}));
        self.closed = true;
        self.end_closes();
        self.commit();
        self.exit(0);
    }

    /// The harness is gone (2.8), or never started.
    fn gone(&mut self, reason: Option<String>, group: CloseOutcome) {
        if self.closing {
            return self.closed(group);
        }
        self.settle_all();
        let mut body = json!({"reason": reason, "group": group});
        if self.no_session {
            body["no_session"] = json!(true);
        }
        self.row("stopped", body);
        self.commit();
        self.exit(0);
    }

    /// The end is over and the harness is not known gone (6.1.1, 14.1.2): the forced end ran
    /// out with it still there, or its wait failed. `closed` and `stopped` say it is gone, so
    /// neither is written: what was found and what could not be read go out as a warning, a
    /// close stays begun, and **the sidecar exits at once, whatever the connection has taken**:
    /// this is final for its start, no input after it is taken (a close that came then would
    /// begin a second end with no harness to hold). The daemon reads the file, and, seeing it
    /// exit without either, settles the start in its own way.
    fn unconfirmed(&mut self, reason: Option<String>, group: CloseOutcome) {
        let mut text = String::from("the harness's exit was not confirmed by the end of its forced end: it may still be running");
        if let Some(r) = &reason {
            text.push_str(&format!(" ({r})"));
        }
        let list = |what: &str, ps: &[crate::protocol::Process]| (!ps.is_empty()).then(|| format!("{what}: {}", ps.iter().map(|p| p.pid.to_string()).collect::<Vec<_>>().join(", ")));
        let parts: Vec<String> = [list("ended", &group.ended), list("still running", &group.alive), list("unverifiable", &group.unverifiable), (!group.incomplete.is_empty()).then(|| format!("not read: {}", group.incomplete.join("; ")))]
            .into_iter()
            .flatten()
            .collect();
        if !parts.is_empty() {
            text.push_str(&format!("; {}", parts.join("; ")));
        }
        self.row("notice", json!({"text": text, "level": "warning", "show": true, "group": group}));
        self.flush();
        self.exit_status = Some(0);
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
    /// statement and every notice up to the head, the last (`closed` or `stopped`) included.
    /// Nothing but `hello` goes before `events` (3.5), and the daemon sends it right after
    /// the first `give`, so that is waited for too. The wait is within what is left of the
    /// forced end (2.8 step 4; [`EXIT_WAIT`] when no harness was ended); with nothing left,
    /// or no connection, it exits at once and the daemon reads the file.
    fn exit(&mut self, status: i32) {
        self.flush();
        let wait = self.budget.unwrap_or(EXIT_WAIT);
        if matches!(self.link, Link::Down) || self.caught_up() || wait.is_zero() {
            self.exit_status = Some(status);
            return;
        }
        if self.exit_pending.is_none() {
            self.exit_pending = Some(status);
            self.effects.push(Effect::SetTimer(Timer::Exit, wait));
        }
    }

    fn exit_now(&mut self) {
        if let Some(status) = self.exit_pending.take() {
            self.exit_status = Some(status);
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
                self.head_due = matches!(self.link, Link::Bound { cursor: Some(_) });
            }
            Timer::Minute => self.minute(),
            Timer::Exit => self.exit_now(),
            Timer::Request(seq) => self.limit(seq),
        }
    }
}

impl std::fmt::Debug for Core {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Core").field("agent", &self.launch.agent).field("generation", &self.launch.generation).field("turn", &self.turn).finish_non_exhaustive()
    }
}

