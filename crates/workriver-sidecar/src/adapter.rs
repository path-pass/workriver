//! The adapter interface (sidecar.md section 10; names **[two-way]**). An adapter turns
//! requests into the harness's frames and the harness's frames into facts; the core owns the
//! record, the turns and the notices. Code that knows a harness is an adapter's
//! and nowhere else. An adapter does no I/O: what it writes goes into [`Out`], which the core
//! hands to the loop in order with the record's steps.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use crate::launch::Launch;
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
    /// The harness's own id for it (reused across launches: workriver's id is its event's
    /// `seq`, 5.5).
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
    /// A post's turn is certain, so a turn's end can say its posts are complete (5.7).
    pub posts_certain: bool,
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
    /// The harness is up: its session, the model it runs, its version.
    Up { session: String, model: Option<String>, version: Option<String> },
    /// It refused its handshake or its session's start.
    Failed { reason: String },
    TurnStarted { turn: String },
    TurnEnded { turn: String, how: HarnessEnd, usage: Option<Value> },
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
    /// An item of that harness turn started: the turn goes on (5.5, the second proof).
    ItemStarted { turn: String },
    Request(Box<Asked>),
    /// Evidence that the answer written to that request was taken (5.5).
    Proved { id: Value },
    /// The harness says the request is over (not that the answer was taken).
    Resolved { id: Value },
    /// The harness refused the answer written to that request outright.
    Withdrawn { id: Value },
    Output(Event),
    Quota { until: Option<String> },
    QuotaBack,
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
    fn prompt(&mut self, action: &str, text: &str, out: &mut Out);
    /// End what is under way in the running span, in the harness's own way. It is given a
    /// stop only for a harness turn the harness named (`span.harness_turn` is set), and it
    /// always writes one (section 10).
    fn stop(&mut self, span: &Span, out: &mut Out);
    /// `payload`: the chosen option's own payload, or, for a request with a form, the
    /// answer as the daemon sent it, whole.
    fn answer(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out);
    /// One line of the harness's output, as facts. It may write (a refusal of a request it
    /// does not know, 5.5).
    fn read(&mut self, line: &[u8], out: &mut Out) -> Vec<Fact>;
    /// A timer the adapter asked for (the quota reads of 8.2).
    fn timer(&mut self, which: u32, out: &mut Out) -> Vec<Fact>;
    /// What the adapter still holds of the output it was given (a delta piece it would join
    /// with the next, 4.1), given now: at the core's flush timer after a streamed line, and
    /// at the harness's end, so no piece is lost to the end of the output.
    fn flush(&mut self, out: &mut Out) -> Vec<Fact> {
        let _ = out;
        Vec::new()
    }
    fn limits(&self) -> Limits;
    /// The second marker of `session` (decision 96; 6.2): the variable this harness gives
    /// every process of that session, and its value; none by default.
    fn second_marker(&self, session: &str) -> Option<(String, String)> {
        let _ = session;
        None
    }
}
