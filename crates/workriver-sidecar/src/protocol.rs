//! The frames between a sidecar and its daemon (sidecar.md 3.2 to 3.4), version 1.
//!
//! Every frame is one JSON-RPC 2.0 notification in a text frame: `{"jsonrpc":"2.0",
//! "method":…,"params":…}`. No frame has an id and none is answered. **[one-way]**: a sidecar
//! outlives its daemon's upgrade, so what is written here, and what each side does with
//! what it does not know (3.2), is read by binaries of other versions. A new field, method,
//! kind of request or value of an enumeration does not change [`PROTOCOL`]; only a change
//! in the meaning of something existing does.
//!
//! Both sides decode with a rule for what they do not know: an unknown field is ignored
//! (serde's default); an unknown method, or a known one with a value this version cannot
//! read, decodes as `Unknown` with the `seq` its params carry, so the daemon can move its
//! position past it (3.2); a request whose `what` is unknown, or whose content cannot be
//! read, decodes as [`What::Unsupported`], which the sidecar records and ends "not written:
//! not supported".

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The protocol version this sidecar speaks, sent in `hello`.
pub const PROTOCOL: u32 = 1;

/// A state of a running agent, as the sidecar reports it (runtime.md 12.8, `Live`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Live {
    Idle,
    Working,
    /// A request of the harness is open.
    Blocked,
}

/// A request's one outcome (runtime.md 12.8, `How`; sidecar.md 3.2 adds `not_supported`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// What the harness confirmed.
    Done(Done),
    /// Known not given to the harness, and why.
    NotWritten(Unwritten),
    /// Possibly given, and not given again (inputs.md 1.3).
    InDoubt(Doubt),
}

/// What the harness confirmed of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Done {
    /// The prompt was given and is in this turn (the sidecar's span, 4.5).
    Prompted { turn: u32 },
    /// The interrupt of that turn was issued. Whether it stopped it is the turn's end.
    Interrupted { turn: u32 },
    /// The stop's turn was not running, or the sidecar had read a close first.
    AlreadyEnded,
    /// The harness took the answer.
    Answered,
}

/// Why a request was not written to the harness.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unwritten {
    /// The sidecar had read a close of its generation.
    Closed,
    /// The harness is gone.
    HarnessGone,
    /// The request it answers has ended (or has an answer already written).
    RequestEnded,
    /// A fresh `owed` no longer held it: the daemon ended it. Only in the record, never sent.
    Withdrawn,
    /// This sidecar does not know the request's kind or cannot read its content (3.2).
    NotSupported,
}

/// A request possibly given and not confirmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Doubt {
    /// The harness lives and nothing shows it took it (`no_echo`; for an answer,
    /// `request_ended`).
    NoEcho,
    /// The harness is gone with it (`agent_gone`; for an answer, `request_ended`).
    Gone,
}

/// How a turn (the sidecar's span, 4.5) ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnHow {
    Finished,
    Interrupted,
    /// Never sent by a version-1 sidecar: no sidecar restarts into a generation.
    Unknown,
}

/// Whether the sidecar saw every post of a turn (chat.md 3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Posts {
    Complete,
    Unknown,
}

/// How an open request of the harness ended (X19).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Settled {
    Answered,
    Withdrawn,
    Gone,
}

/// A process as a close's outcome names it (runtime.md 5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Process {
    pub pid: u32,
    /// The process's start, as `harness.json` writes it.
    pub start: String,
    pub marker: String,
}

/// What a close found, in runtime.md 5's three kinds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseOutcome {
    #[serde(default)]
    pub ended: Vec<Process>,
    #[serde(default)]
    pub alive: Vec<Process>,
    #[serde(default)]
    pub unverifiable: Vec<Process>,
}

impl CloseOutcome {
    /// A close's outcome as the file records it: every close writes the three lists, so one
    /// that lacks any of them is damaged and reads as nothing, never as an empty list (a
    /// clean close made of a damaged one). The frames keep their defaults.
    pub fn from_record(v: &Value) -> Option<CloseOutcome> {
        ["ended", "alive", "unverifiable"].iter().all(|k| v.get(k).is_some_and(Value::is_array)).then(|| serde_json::from_value(v.clone()).ok()).flatten()
    }
}

/// One option of a request, as a notice carries it: a known option by its `id` alone, the
/// page writes its text; `label` only for one the adapter has no id for (3.3, 5.5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// An open request of the harness (`pending_added`, and each of `hello.pending`). Its id is
/// the `seq` of its `request` event (5.5, D7); the whole request is that event's row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub request: u64,
    pub turn: u32,
    pub kind: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<Choice>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<Value>,
}

/// `hello.quota`: present while the sidecar knows the quota to be used up (8.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaMark {
    pub seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
}

/// The first frame of every connection (3.3). `agent` and `generation` decide nothing: the
/// token does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
    pub agent: String,
    pub generation: u32,
    pub harness: String,
    /// Absent before the harness is up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Live>,
    pub turn: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_version: Option<String>,
    #[serde(default)]
    pub pending: Vec<Pending>,
    /// The `seq` of the file's last committed row (0 for an empty file).
    pub head: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota: Option<QuotaMark>,
}

/// `pending_added`'s params: the event's `seq` and the request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub seq: u64,
    #[serde(flatten)]
    pub pending: Pending,
}

/// What a sidecar sends (3.3). Every one but `hello`, `busy` and `head` is an event row of
/// its file first and carries that row's `seq`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum ToDaemon {
    Hello(Hello),
    State {
        seq: u64,
        state: Live,
        turn: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        runs_model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        runs_version: Option<String>,
    },
    /// The harness died or never came up.
    Stopped {
        seq: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Quota {
        seq: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<String>,
    },
    /// Not an event: the prompt is held.
    Busy { action: String },
    Outcome {
        seq: u64,
        action: String,
        how: How,
        /// Given once more from the record in answer to a publication (3.5).
        #[serde(default, skip_serializing_if = "is_false")]
        again: bool,
    },
    TurnEnded {
        seq: u64,
        turn: u32,
        how: TurnHow,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_action: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stopped_by: Option<String>,
        posts: Posts,
    },
    PendingAdded(Added),
    PendingSettled { seq: u64, request: u64, how: Settled },
    Notice { seq: u64, text: String, level: String },
    Compacted { seq: u64 },
    /// "The output grew". Not an event, never replayed.
    Head { head: u64 },
    Closed { seq: u64, outcome: CloseOutcome },
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl ToDaemon {
    /// The event row this notice is, if it is one.
    pub fn seq(&self) -> Option<u64> {
        match self {
            ToDaemon::Hello(_) | ToDaemon::Busy { .. } | ToDaemon::Head { .. } => None,
            ToDaemon::State { seq, .. }
            | ToDaemon::Stopped { seq, .. }
            | ToDaemon::Quota { seq, .. }
            | ToDaemon::Outcome { seq, .. }
            | ToDaemon::TurnEnded { seq, .. }
            | ToDaemon::PendingSettled { seq, .. }
            | ToDaemon::Notice { seq, .. }
            | ToDaemon::Compacted { seq }
            | ToDaemon::Closed { seq, .. } => Some(*seq),
            ToDaemon::PendingAdded(a) => Some(a.seq),
        }
    }

    /// The frame's text.
    pub fn encode(&self) -> String {
        frame(self)
    }

    /// What the daemon reads (3.2): a frame it knows, or `Unknown` with the `seq` the
    /// params carry, which it moves its position past.
    pub fn decode(text: &str) -> Decoded<ToDaemon> {
        decode(text)
    }
}

/// A request owed to the sidecar (3.4): `{action, generation, what}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub action: String,
    pub generation: u32,
    pub what: What,
}

/// What is asked. On the wire: `{"prompt":{"text":…}}`, `{"stop":{"turn":…}}`,
/// `{"answer":{"request":…,"answer":…}}`, `"close"`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Prompt { text: String },
    Stop { turn: u32 },
    /// `request` is the `seq` of the request's event; `answer` names an option,
    /// `{"option": "<id>"}`, or is a shape a later version may add.
    Answer { request: u64, answer: Value },
    Close,
    /// A `what` this version does not know, or a known one whose content it cannot read, as
    /// it came: recorded and ended "not written: not supported" (3.2, D10).
    Unsupported(Value),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum KnownWhat {
    Prompt { text: String },
    Stop { turn: u32 },
    Answer { request: u64, answer: Value },
    Close,
}

impl What {
    /// The action record's `kind` column for it (4.1): `prompt`, `stop`, `answer`, `close`.
    /// An unsupported one is never one of these four, so that its record can never be read
    /// as theirs: `unsupported:<the key it came with>`, else `unsupported`.
    pub fn kind(&self) -> String {
        match self {
            What::Prompt { .. } => "prompt".into(),
            What::Stop { .. } => "stop".into(),
            What::Answer { .. } => "answer".into(),
            What::Close => "close".into(),
            What::Unsupported(v) => match v {
                Value::String(s) => format!("unsupported:{s}"),
                Value::Object(m) if m.len() == 1 => format!("unsupported:{}", m.keys().next().cloned().unwrap_or_default()),
                _ => "unsupported".into(),
            },
        }
    }
}

impl Serialize for What {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            What::Prompt { text } => KnownWhat::Prompt { text: text.clone() }.serialize(s),
            What::Stop { turn } => KnownWhat::Stop { turn: *turn }.serialize(s),
            What::Answer { request, answer } => KnownWhat::Answer { request: *request, answer: answer.clone() }.serialize(s),
            What::Close => KnownWhat::Close.serialize(s),
            What::Unsupported(v) => v.serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for What {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        Ok(match serde_json::from_value::<KnownWhat>(v.clone()) {
            Ok(KnownWhat::Prompt { text }) => What::Prompt { text },
            Ok(KnownWhat::Stop { turn }) => What::Stop { turn },
            Ok(KnownWhat::Answer { request, answer }) => What::Answer { request, answer },
            Ok(KnownWhat::Close) => What::Close,
            Err(_) => What::Unsupported(v),
        })
    }
}

/// What the daemon sends (3.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum FromDaemon {
    /// The whole set of what is owed, close first. After each `hello`, first.
    Owed { requests: Vec<Request> },
    /// One more.
    Ask { request: Request },
    /// Once per binding, after its first `owed`: send what follows this position (3.5).
    Events { after: u64 },
    /// Then the daemon closes the connection (3.2).
    Refused {
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        speaks: Option<Vec<u32>>,
        /// `close`, `after_turn` or `stay`; read with [`FromDaemon::then`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        then: Option<String>,
    },
}

/// What a refused sidecar does next (3.2, D10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// Also: absent, or a value this version does not know.
    Close,
    AfterTurn,
    Stay,
}

impl Then {
    pub fn read(then: Option<&str>) -> Then {
        match then {
            Some("after_turn") => Then::AfterTurn,
            Some("stay") => Then::Stay,
            _ => Then::Close,
        }
    }
}

impl FromDaemon {
    pub fn encode(&self) -> String {
        frame(self)
    }

    /// What the sidecar reads; an unknown method decodes as `Unknown`.
    pub fn decode(text: &str) -> Decoded<FromDaemon> {
        FromDaemon::decode_counting(text).0
    }

    /// As [`FromDaemon::decode`], with how many requests of an `owed` could not be read
    /// (no `action` or `generation` this version can read): they are left out of the set,
    /// so that one does not hide the rest, and the caller logs them (3.2).
    ///
    /// `refused` is read leniently: whatever its `reason` and `speaks` are, the frame is a
    /// refusal, and a `then` that is not exactly `after_turn` or `stay` is `close` (3.2,
    /// D10): a refusal this version cannot read whole is still carried out.
    pub fn decode_counting(text: &str) -> (Decoded<FromDaemon>, usize) {
        let Ok(mut v) = serde_json::from_str::<Value>(text) else {
            return (Decoded::Unknown { method: None, seq: None }, 0);
        };
        let mut dropped = 0;
        match v.get("method").and_then(Value::as_str) {
            Some("owed") => {
                if let Some(list) = v.pointer_mut("/params/requests").and_then(Value::as_array_mut) {
                    let before = list.len();
                    list.retain(|r| serde_json::from_value::<Request>(r.clone()).is_ok());
                    dropped = before - list.len();
                }
            }
            Some("refused") => {
                let p = v.get("params").cloned().unwrap_or(Value::Null);
                let reason = match p.get("reason") {
                    Some(Value::String(r)) => r.clone(),
                    Some(other) => other.to_string(),
                    None => String::new(),
                };
                let speaks = p.get("speaks").and_then(|s| serde_json::from_value::<Vec<u32>>(s.clone()).ok());
                let then = p.get("then").and_then(Value::as_str).map(str::to_owned);
                return (Decoded::Known(FromDaemon::Refused { reason, speaks, then }), 0);
            }
            _ => {}
        }
        (decode_value(v), dropped)
    }

    /// For a `refused`: what to do next.
    pub fn then(&self) -> Option<Then> {
        match self {
            FromDaemon::Refused { then, .. } => Some(Then::read(then.as_deref())),
            _ => None,
        }
    }
}

/// A frame as a side reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decoded<T> {
    Known(T),
    /// A method this version does not know, or a known one it cannot read: the method if
    /// there was one, and the `seq` its params carry.
    Unknown { method: Option<String>, seq: Option<u64> },
}

fn frame<T: Serialize>(t: &T) -> String {
    let mut v = serde_json::to_value(t).expect("a frame serializes");
    if let Value::Object(m) = &mut v {
        m.insert("jsonrpc".into(), json!("2.0"));
    }
    v.to_string()
}

fn decode<T: for<'de> Deserialize<'de>>(text: &str) -> Decoded<T> {
    match serde_json::from_str::<Value>(text) {
        Ok(v) => decode_value(v),
        Err(_) => Decoded::Unknown { method: None, seq: None },
    }
}

fn decode_value<T: for<'de> Deserialize<'de>>(v: Value) -> Decoded<T> {
    let method = v.get("method").and_then(Value::as_str).map(str::to_owned);
    let seq = v.pointer("/params/seq").and_then(Value::as_u64);
    // `jsonrpc` is not a field of the enum: serde ignores it with the other unknown fields.
    match serde_json::from_value::<T>(v) {
        Ok(t) => Decoded::Known(t),
        Err(_) => Decoded::Unknown { method, seq },
    }
}
