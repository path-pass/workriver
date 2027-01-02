//! The adapter interface (sidecar.md section 10; names **[two-way]**). An adapter turns
//! deliveries into the harness's frames and the harness's frames into facts; the core owns
//! the entries, the turns and the notices. Code that knows a harness is an adapter's
//! and nowhere else. An adapter does no I/O: what it writes goes into [`Out`], which the core
//! hands to the loop in order with the record's steps.

pub mod claude;
pub mod codex;

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use crate::launch::{Guide, Launch};
use crate::protocol::{Background, Choice};

/// What the agent is told in the turn that goes on after its context was compacted, each harness
/// by its own means (sidecar.md 5.4, 5B.1): a reminder and no delivery, the same for every role.
/// A shell prints it between single quotes, so it holds none.
pub const COMPACTED: &str = "Your context was compacted. Before you go on, run `workriver brief`: what it says holds now, not what the summary kept of it.";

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

/// What an adapter writes.
#[derive(Debug, Default)]
pub struct Out {
    /// Each a whole frame, newline included, in order.
    pub writes: Vec<Vec<u8>>,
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
    /// `seq`, 5.5). A card made from a notification has no harness request to reply to.
    pub id: Option<Value>,
}

/// How a harness turn ended, as the harness says.
/// What a "cannot be used now" is of (8.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnusableOf {
    /// The write of the prompt with entry id `entry` was answered so (in `Refused`'s place).
    Write { entry: String },
    /// The harness turn `turn` failed so.
    Turn { turn: String },
}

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
    /// The harness request to reply to, if any (see [`HarnessRequest::id`]).
    pub id: Option<Value>,
    /// The harness turn it came in, if any.
    pub turn: Option<String>,
    /// The name for the record: an open set, never an enumeration of the core's.
    pub kind: String,
    pub item: Option<String>,
    pub summary: String,
    /// Where what it asks for runs, when the harness's frame says it (5.5): never guessed.
    pub cwd: Option<String>,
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
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub kind: String,
    pub body: Value,
    /// The pictures a tool returned (4.1), each a block of exactly the harness's shape: its place
    /// in its list, and the JSON pointer of the object in `body` whose `data` is the base64. The
    /// core takes `data` out of the row that keeps the frame, and names the place there.
    pub pictures: Vec<(usize, String)>,
    /// Of a `delta`, where its item's name holds: the harness's own thread and turn. Only pieces
    /// of one are joined (4.1); in no row. Null where the name alone is enough.
    pub within: Value,
}

/// What a line of the harness says, in workriver's terms (section 10).
#[derive(Clone, Debug, PartialEq)]
pub enum Fact {
    /// The harness is up: its session, the model it runs, its version; `guide`: the hash of
    /// the guide a new session was given at its start, none for a resumed one.
    Up { session: String, model: Option<String>, version: Option<String>, guide: Option<String> },
    /// The session names its model after the harness is up.
    Model(String),
    /// It refused its handshake or its session's start.
    Failed { reason: String },
    /// Claude found no conversation it could resume. It cannot distinguish a
    /// missing conversation from one it temporarily cannot read (5B.2).
    NoSession { reason: String },
    /// A harness turn runs. It is no prompt's turn: only `Accepted` and `Echo` say which turn a
    /// prompt is in.
    TurnStarted { turn: String },
    /// `usage` and `diff`: the last of each the harness gave for that turn.
    TurnEnded { turn: String, how: HarnessEnd, usage: Option<Value>, diff: Option<Value> },
    /// The harness removed that turn, which had ended (a revert it took, section 10): its id
    /// names nothing any more.
    Reverted { turn: String },
    /// A diagnostic for the host log alone.
    Log(String),
    /// The harness's answer to the write of the prompt with entry id `entry` names a turn (for
    /// Codex the success reply to `turn/start`, 5.2). The first of this and `Echo` names the
    /// harness turn the prompt is in; neither ends anything.
    Accepted { entry: String, turn: String },
    /// The prompt's echo, the harness's own item that carries the id: the harness took it into
    /// what it gives the model, so output after it was made having read it (5.3).
    Echo { entry: String, turn: String },
    /// The model began output in that harness turn (a message, reasoning or a tool call,
    /// including one the harness reports only as a request). The first output in the
    /// harness turn a begun message is in is that message's `effect` (5.2, decision 180).
    ModelOutput { turn: String },
    /// An error reply to a prompt's write.
    Refused { entry: String, error: String },
    Request(Box<Asked>),
    /// About the request: the harness says it is over (14.1.3, rule E).
    Resolved { instance: u64 },
    /// About the answer written to that request: the harness refused it outright.
    AnswerRefused { instance: u64 },
    Output(Event),
    /// The harness cannot be used now (8.2): a turn failed, or a write was answered, with an
    /// error the adapter recognizes as such. `reason`: the adapter's list (`quota`,
    /// `sign_in`); `text`: the error's own words, when it has them; `of`: what failed so.
    Unusable { reason: String, text: Option<String>, of: UnusableOf },
    /// The harness can be used again: the note ends (8.2).
    Usable,
    /// The commands the harness has running now, as it last said them; none: no command, or it
    /// is not known. In a turn they may be that turn's own (3.3).
    Background(Option<Background>),
    /// A notice event; `show`: the user must see it (a `notice` frame).
    Notice { text: String, level: String, show: bool },
    Compacted,
    /// The line is a streamed delta (4.1, decision 99): it keeps no frame, whether its piece is
    /// given now as a `delta` row or joined with a later one's. An adapter says it only of a
    /// line whose piece it has, or whose content comes again whole in the completed item's
    /// frame; a line it is not said of keeps its frame (a `delta` row never takes it).
    Streamed,
}

/// One harness's adapter (section 10).
pub trait Adapter {
    /// The program, its arguments and the variables to remove.
    fn command(&self, launch: &Launch) -> Command;
    /// The first writes of a session. "Up" comes back as a fact.
    fn begin(&mut self, out: &mut Out);
    /// The prompt of the message whose entry is `entry`. `guide`: put before the text, when
    /// the core asks for it (the session holds another guide than this binary's, 5.1), in
    /// the harness's own way.
    fn prompt(&mut self, entry: &str, text: &str, guide: Option<&Guide>, out: &mut Out);
    /// End what is under way in the running span, in the harness's own way. It is given a
    /// stop only for a harness turn the harness named (`span.harness_turn` is set), and it
    /// always writes one (section 10).
    fn stop(&mut self, span: &Span, out: &mut Out);
    /// `payload`: the chosen option's own payload, or, for a request with a form, the
    /// answer as the daemon sent it, whole. It is asked before the core begins the answer
    /// (the order of a stop): an adapter writes for every answer it can address, and writes
    /// nothing when a reply cannot name one call ([`Requests::reply`]); then the answer is
    /// `not_done`, `cannot_read`, and never begun (14.1.3). Whether a reply to the write is
    /// to come: with none, the answer's write done is its `effect`; with one, the request's
    /// `Resolved` (rule E).
    fn answer(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out) -> bool;
    /// One line of the harness's output, as facts. It may write (a refusal of a request it
    /// does not know, 5.5).
    fn read(&mut self, line: &[u8], out: &mut Out) -> Vec<Fact>;
    /// The harness cannot be used now for `reason` and a message is to do (8.2): the
    /// adapter's own read of whether it can be used again, written into `out`, when it has
    /// one for that reason; whether it has. Its answer comes back as `Usable`, or as
    /// nothing. With none, the core tries the first to-do message itself.
    fn ask(&mut self, reason: &str, out: &mut Out) -> bool;
    /// The note's minute, before the core tries the waiting message (8.2).
    fn minute(&mut self, _out: &mut Out) -> Vec<Fact> {
        Vec::new()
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

/// One frame of ours: the value and a newline.
pub(crate) fn line(v: &Value) -> Vec<u8> {
    let mut b = v.to_string().into_bytes();
    b.push(b'\n');
    b
}

/// An event row of `kind`.
pub(crate) fn row(kind: &str, body: Value) -> Fact {
    Fact::Output(Event { kind: kind.into(), body, ..Event::default() })
}

/// Whether `v` is an object of these fields and no others, `media` the type of a picture.
pub(crate) fn picture(v: &Value, fields: &[&str], media: &str) -> bool {
    v.as_object().is_some_and(|o| o.len() == fields.len() && fields.iter().all(|f| o.contains_key(*f)))
        && v[media].as_str().and_then(|m| m.strip_prefix("image/")).is_some_and(|kind| !kind.is_empty())
}

/// An `other` row: a frame the adapter has no kind for, whole (4.3).
pub(crate) fn other(native: Value) -> Fact {
    row("other", serde_json::json!({"native": native}))
}

/// What a request refused at once leaves (5.5): its frame whole, and a notice the user sees
/// naming what was asked. No request.
pub(crate) fn cannot_show(what: &str, native: &Value) -> Vec<Fact> {
    vec![other(native.clone()), Fact::Notice { text: format!("the agent asked for something workriver cannot show: {what}"), level: "warning".into(), show: true }]
}

const CODEX: &str = "codex";
const CLAUDE: &str = "claude";
pub const PROGRAMS: [&str; 2] = [CODEX, CLAUDE];

/// The stable version from the selected program's --version, without
/// accepting the other adapter's banner or arbitrary output as a version.
pub fn version(harness: &str, stdout: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(stdout).ok()?.trim();
    let v = match harness {
        CODEX => text.strip_prefix("codex-cli ").unwrap_or(text),
        CLAUDE => text.strip_suffix(" (Claude Code)").unwrap_or(text),
        _ => return None,
    };
    (v.split('.').count() == 3 && v.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
        .then(|| v.to_owned())
}

/// Which adapter runs: one table, harness name to adapter (14.1.3). The fake is not in it
/// (the tests add it).
pub fn make(harness: &str, launch: &Launch, environment: &Environment) -> Result<Box<dyn Adapter>, String> {
    match harness {
        CODEX => Ok(Box::new(codex::Codex::new(launch, environment))),
        CLAUDE => Ok(Box::new(claude::Claude::new(launch))),
        _ => Err(format!("no adapter for the harness {harness:?}")),
    }
}

/// The requests an adapter reported, by its own number (14.1.3, rule E; names
/// **[two-way]**): which of them the harness still owes the frame that says it is over (its
/// `resolved`), and which still await a reply. One small type, so the rule is written once
/// for every adapter.
///
/// A request leaves the owed set at the frame read for it and at nothing else: not when an
/// answer is written, and not when the core settles it, of which the adapter is not told.
#[derive(Debug)]
pub struct Requests<T> {
    last: u64,
    owed: Vec<Owed<T>>,
}

#[derive(Debug)]
struct Owed<T> {
    instance: u64,
    id: Value,
    /// Taken when the reply is written. Only its address is owed a resolution after that.
    reply: Option<T>,
}

impl<T> Default for Requests<T> {
    fn default() -> Self {
        Self { last: 0, owed: Vec::new() }
    }
}

impl<T> Requests<T> {
    /// A request of the harness read now, with its id and what the adapter needs to reply.
    pub fn asked(&mut self, id: Value, reply: T) -> u64 {
        let instance = self.made();
        self.owed.push(Owed { instance, id, reply: Some(reply) });
        instance
    }

    /// Allocate the next request number. A request made from a notification is owed no frame.
    pub fn made(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// The harness's frame that ends a request of `id`: the request it names, when exactly
    /// one of that id is owed one; it is owed no more. With none owed, or more than one, the
    /// frame names nothing and nothing is moved.
    pub fn resolved(&mut self, id: &Value) -> Option<u64> {
        let mut of_id = self.owed.iter().enumerate().filter(|(_, r)| &r.id == id);
        let (at, _) = of_id.next()?;
        if of_id.next().is_some() {
            return None;
        }
        Some(self.owed.remove(at).instance)
    }

    /// Take what the adapter needs to reply when exactly one request of that id awaits it.
    pub fn reply(&mut self, instance: u64) -> Option<T> {
        let at = self.awaiting(instance)?;
        self.owed[at].reply.take()
    }

    /// What [`Requests::reply`] would take, left in place: an answer is read against it first.
    pub fn peek(&self, instance: u64) -> Option<&T> {
        self.awaiting(instance).and_then(|at| self.owed[at].reply.as_ref())
    }

    fn awaiting(&self, instance: u64) -> Option<usize> {
        let at = self.owed.iter().position(|r| r.instance == instance && r.reply.is_some())?;
        if self.owed.iter().any(|r| r.instance != instance && r.id == self.owed[at].id && r.reply.is_some()) {
            return None;
        }
        Some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::Requests;
    use serde_json::json;
    use std::rc::Rc;

    #[test]
    fn dropping_the_requests_releases_an_unanswered_request() {
        let kind = Rc::new(());
        let observer = Rc::downgrade(&kind);
        let mut requests = Requests::default();
        requests.asked(json!(1), kind);
        assert!(observer.upgrade().is_some());
        drop(requests);
        assert!(observer.upgrade().is_none());
    }
}
