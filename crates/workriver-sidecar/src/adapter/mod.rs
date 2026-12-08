//! The adapter interface (sidecar.md section 10; names **[two-way]**). An adapter turns
//! requests into the harness's frames and the harness's frames into facts; the core owns the
//! record, the turns and the notices. Code that knows a harness is an adapter's
//! and nowhere else. An adapter does no I/O: what it writes goes into [`Out`], which the core
//! hands to the loop in order with the record's steps.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use crate::launch::{Guide, Launch};
use crate::protocol::Choice;

/// The harness's program, its arguments and the variables to remove from its environment.
/// No secret and no MCP configuration in the arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// The harness's own per-session variables (a daemon started from inside an agent's
    /// shell must not pass that agent's on, 2.4).
    pub remove: Vec<String>,
}

/// What an adapter writes, and the timers it asks for.
#[derive(Debug, Default)]
pub struct Out {
    /// Each a whole frame, newline included, in order.
    pub writes: Vec<Vec<u8>>,
    /// `(which, after)`: [`Adapter::timer`] is called with `which` when it is due.
    pub timers: Vec<(u32, Duration)>,
}

impl Out {
    pub fn write(&mut self, bytes: Vec<u8>) {
        self.writes.push(bytes);
    }
}

/// The running span as the adapter needs it to end what is under way (4.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// The sidecar's turn.
    pub turn: u32,
    /// The harness's own turn that runs in it, if one does.
    pub harness_turn: Option<String>,
}

/// One option of a harness's request: workriver's id for it (D7), the harness's own text
/// when it has no id of workriver's, and the harness's own answer for it as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub id: String,
    pub label: Option<String>,
    pub payload: Value,
}

impl Offer {
    pub fn choice(&self) -> Choice {
        Choice { id: self.id.clone(), label: self.label.clone() }
    }
}

/// An open request of the harness, as the adapter answers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HarnessRequest {
    /// The adapter's own number of it ([`Asked::instance`]): the one name of a request across
    /// the adapter's boundary (14.1.3, rule E).
    pub instance: u64,
    /// The harness's own id for it (reused across launches: workriver's id is its event's
    /// `seq`, 5.5). What a reply is addressed with, never what a record is found by.
    pub id: Value,
    /// An open set: whatever the adapter names it (`command`, `file`, `permissions`, a later
    /// `question`...). The core reads no meaning into it.
    pub kind: String,
}

/// What an adapter knows of its harness (section 10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    /// The harness deduplicates prompts by their action id. With no sidecar restart no path
    /// of N2 uses it.
    pub deduplicates: bool,
}

/// How a harness turn ended, as the harness says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HarnessEnd {
    Completed,
    Interrupted,
    /// A failed turn counts as finished; its error is a `notice` event (4.5).
    Failed,
}

/// A request of the harness, as the adapter reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    /// The adapter's own number of the request: 1, 2, ... in the order the adapter reported
    /// them, for its own life (one generation's). Every word about the request or its answer
    /// carries it, and the core finds its record by it and by nothing else (14.1.3, rule E).
    pub instance: u64,
    /// The harness's own id: what a reply is addressed with.
    pub id: Value,
    /// The harness turn it came in, if any.
    pub turn: Option<String>,
    /// An open set, never an enumeration of the core's: see [`HarnessRequest::kind`].
    pub kind: String,
    pub item: Option<String>,
    pub summary: String,
    pub why: Option<String>,
    pub why_kind: Option<String>,
    pub source: Option<String>,
    /// The options, or a form. A form passes through the core and the frames whole.
    pub options: Vec<Offer>,
    pub form: Option<Value>,
    /// The whole request as the harness sent it.
    pub native: Value,
    /// The harness waits on it (rule C's one predicate, 4.5). One that holds nothing (an
    /// offer nobody waits on) makes nothing under way, no `blocked`, no span, and no
    /// `after_turn` close.
    pub holds: bool,
    /// The time limit of a request that holds nothing (4.5, decision 100): at it, open and
    /// with no answer written, the core settles it `withdrawn`. A request that holds gets
    /// none.
    pub expires: Option<Duration>,
}

/// An event row the adapter makes of a frame that has no fact of its own (4.3: `message`,
/// `delta`, `reasoning`, `tool`, `other`).
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub kind: String,
    pub body: Value,
}

/// What a line of the harness says, in workriver's terms (section 10).
#[derive(Clone, Debug, PartialEq)]
pub enum Fact {
    /// The harness is up: its session, the model it runs, its version; `guide`: the hash of
    /// the guide a new session was given at its start, none for a resumed one.
    Up { session: String, model: Option<String>, version: Option<String>, guide: Option<String> },
    /// It refused its handshake or its session's start.
    Failed { reason: String },
    TurnStarted { turn: String },
    /// `usage` and `diff`: the last of each the harness gave for that turn.
    TurnEnded { turn: String, how: HarnessEnd, usage: Option<Value>, diff: Option<Value> },
    /// The echo: the harness's own item that carries the prompt's action id, and nothing
    /// else (for Codex not the success reply to `turn/start`, 5.2). It names the harness
    /// turn the prompt is in.
    Echo { action: String, turn: String },
    /// The model began an item of output in that harness turn (a message, reasoning, a tool
    /// call; not the user's own item and not a request of the harness). Said of every such
    /// item: the first one that starts after a prompt's echo is that prompt's `used`
    /// (5.2, decision 107), so a prompt that joined a running turn finds its own.
    ModelOutput { turn: String },
    /// An error reply to a prompt's write.
    Refused { action: String, error: String },
    /// The reply to an interrupt.
    Interrupted { turn: String },
    /// The harness says there was nothing to interrupt.
    NothingToInterrupt { turn: String },
    Request(Box<Asked>),
    /// About the request: the harness says it is over. Nothing of an answer (14.1.3, rule E).
    Resolved { instance: u64 },
    /// About the answer written to that request: the harness took it.
    Proved { instance: u64 },
    /// About the answer written to that request: the harness refused it outright.
    AnswerRefused { instance: u64 },
    /// About the answer written to that request: the request is over, nothing read proves
    /// the answer, and the adapter knows of nothing to come that would.
    Unproved { instance: u64 },
    Output(Event),
    /// The harness cannot be used now (8.2): a turn failed, or a write was answered, with an
    /// error the adapter recognizes as such. `reason`: the adapter's list (`quota`,
    /// `sign_in`); `text`: the error's own words, when it has them.
    Unusable { reason: String, text: Option<String> },
    /// The harness can be used again: the note ends (8.2).
    Usable,
    /// A notice event; `show`: the user must see it (a `notice` frame).
    Notice { text: String, level: String, show: bool },
    Compacted,
    /// The line is a streamed delta (4.1, decision 99): it keeps no frame, whether its piece is
    /// given now as a `delta` row or joined with a later one's. An adapter says it of every
    /// delta line; a line it is not said of keeps its frame (a `delta` row never takes it).
    Streamed,
}

/// One harness's adapter (section 10).
pub trait Adapter {
    /// The program, its arguments and the variables to remove.
    fn command(&self, launch: &Launch) -> Command;
    /// The first writes of a session. "Up" comes back as a fact.
    fn begin(&mut self, out: &mut Out);
    /// `guide`: put before the text, when the core asks for it (the session holds another
    /// guide than this binary's, 5.1), in the harness's own way.
    fn prompt(&mut self, action: &str, text: &str, guide: Option<&Guide>, out: &mut Out);
    /// End what is under way in the running span, in the harness's own way. It is given a
    /// stop only for a harness turn the harness named (`span.harness_turn` is set), and it
    /// always writes one (section 10).
    fn stop(&mut self, span: &Span, out: &mut Out);
    /// `payload`: the chosen option's own payload, or, for a request with a form, the
    /// answer as the daemon sent it, whole. It is asked before the core marks the answer
    /// (the order of a stop): an adapter writes for every answer it can address, and writes
    /// nothing when a reply cannot name one call ([`Requests::reply`]); then the answer is
    /// "not written" and never marked (14.1.3).
    fn answer(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out);
    /// One line of the harness's output, as facts. It may write (a refusal of a request it
    /// does not know, 5.5).
    fn read(&mut self, line: &[u8], out: &mut Out) -> Vec<Fact>;
    /// A timer the adapter asked for (the reads of 8.2).
    fn timer(&mut self, which: u32, out: &mut Out) -> Vec<Fact>;
    /// Something waits for this agent and the harness cannot be used now: called by the core
    /// each time it reads `more` while its note "cannot be used" is set, and never otherwise
    /// (8.2). What it reads, and when, is the adapter's; by default nothing (a harness that
    /// says by itself when it can be used again needs none).
    fn waits(&mut self, out: &mut Out) {
        let _ = out;
    }
    /// How the harness is asked to exit, when the core reads a close (6.1 step 4): the bytes
    /// go with the effect that ends the harness, and the host writes them within the close's
    /// one deadline. By default nothing: the input is closed at once.
    fn leave(&mut self, out: &mut Out) {
        let _ = out;
    }
    /// What the adapter still holds of the output it was given (a delta piece it would join
    /// with the next, 4.1), given now: at the core's flush timer after a streamed line, and
    /// at the harness's end, so no piece is lost to the end of the output.
    fn flush(&mut self, out: &mut Out) -> Vec<Fact> {
        let _ = out;
        Vec::new()
    }
    fn limits(&self) -> Limits;
    /// The second marker of `session` (decision 96; 6.2): the variable this harness gives
    /// every process of that session, and its value; none by default. `version`: what that
    /// session's generation recorded of its harness, a finding being of one version
    /// (14.1.3).
    fn second_marker(&self, version: Option<&str>, session: &str) -> Option<(String, String)> {
        let _ = (version, session);
        None
    }
}

/// The environment a harness is started with (5.1; 14.1.3, rule C): `WORKRIVER_TOKEN`,
/// `WORKRIVER_AGENT`, `WORKRIVER_HOME`, `WORKRIVER_PORT` and the final `PATH`. The host
/// builds it once and uses that one value twice: to start the harness's process, and to
/// make the adapter, which gives it to what the harness runs. Nobody writes it anywhere of
/// their own; its `Debug` prints the names only.
#[derive(Clone, PartialEq, Eq)]
pub struct Environment {
    vars: Vec<(String, String)>,
}

impl Environment {
    pub fn new(vars: Vec<(String, String)>) -> Environment {
        Environment { vars }
    }

    /// The names and values, in order.
    pub fn vars(&self) -> &[(String, String)] {
        &self.vars
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.vars.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

impl std::fmt::Debug for Environment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.vars.iter().map(|(n, _)| n)).finish()
    }
}

/// Which adapter runs: one table, harness name to adapter (14.1.3). Empty until the Codex
/// adapter; the fake is not in it (the tests add it).
pub fn make(harness: &str, launch: &Launch, environment: &Environment) -> Result<Box<dyn Adapter>, String> {
    let _ = (launch, environment);
    Err(format!("no adapter for the harness {harness:?}"))
}

/// The second marker of `session`, asked of the same table with no harness running:
/// `version` is the one that session's generation recorded (14.1.3). None for a harness the
/// table does not have.
pub fn second_marker(harness: &str, version: Option<&str>, session: &str) -> Option<(String, String)> {
    let _ = (harness, version, session);
    None
}

/// The requests an adapter reported, by its own number (14.1.3, rule E; names
/// **[two-way]**): which of them the harness still owes the frame that says it is over (its
/// `resolved`), and which still await a reply. One small type, so the rule is written once
/// for every adapter.
///
/// A request leaves the owed set at the frame read for it and at nothing else: not when an
/// answer is written or proved, and not when the core settles it, of which the adapter is
/// not told.
#[derive(Debug, Default)]
pub struct Requests {
    last: u64,
    /// `(instance, the harness's id, a reply was written)`, for each request still owed its
    /// `resolved`.
    owed: Vec<(u64, Value, bool)>,
}

impl Requests {
    /// A request of the harness read now, with its id: its number, the next one.
    pub fn asked(&mut self, id: Value) -> u64 {
        self.last += 1;
        self.owed.push((self.last, id, false));
        self.last
    }

    /// The harness's frame that ends a request of `id`: the request it names, when exactly
    /// one of that id is owed one; it is owed no more. With none owed, or more than one, the
    /// frame names nothing and nothing is moved.
    pub fn resolved(&mut self, id: &Value) -> Option<u64> {
        let mut of_id = self.owed.iter().enumerate().filter(|(_, (_, i, _))| i == id);
        let (at, (instance, ..)) = of_id.next()?;
        if of_id.next().is_some() {
            return None;
        }
        let instance = *instance;
        self.owed.remove(at);
        Some(instance)
    }

    /// Whether a reply to request `instance` can name one call: it awaits a reply (none was
    /// written to it and its `resolved` was not read), and no other request of its id does.
    /// When it can, the reply is noted as written.
    pub fn reply(&mut self, instance: u64) -> bool {
        let Some(id) = self.owed.iter().find(|(n, _, replied)| *n == instance && !replied).map(|(_, id, _)| id.clone()) else {
            return false;
        };
        if self.owed.iter().any(|(n, i, replied)| *n != instance && *i == id && !replied) {
            return false;
        }
        if let Some(e) = self.owed.iter_mut().find(|(n, ..)| *n == instance) {
            e.2 = true;
        }
        true
    }
}
