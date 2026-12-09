//! The frames between a sidecar and its daemon (sidecar.md 3.2 to 3.4), version 2.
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
//! position past it (3.2).
//!
//! **The rule of reading the delivery frames** (sidecar.md 3.2 and 3.4): no frame's struct
//! refuses a field it does not know (none has `deny_unknown_fields`). A delivery of a `give`
//! ([`Given`]) has its `kind` read as text and its `what` as raw JSON: the core decodes them
//! at its arrival into what it can do, and what it cannot is stated ended `not_done`,
//! `cannot_read` (an entry made so of a kind it knows; none of a kind it does not), never a
//! frame refused. An entry's `reason` ([`Entry`]) and `unusable`'s `reason` are text to the
//! data service. This is the one forward compatibility of the frames.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The protocol version this sidecar speaks, sent in `hello`.
pub const PROTOCOL: u32 = 2;

/// A state of a running agent, as the sidecar reports it (runtime.md 12.8, `Live`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Live {
    Idle,
    Working,
    /// A request of the harness is open.
    Blocked,
}

/// How a turn (the sidecar's span, 4.5) ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnHow {
    Finished,
    Interrupted,
    /// The harness died or was closed while the span ran: how its last turn ended is not
    /// known (delivery.md 5.1, row 23).
    Unknown,
}

/// Why a turn ended other than normally (3.3): it failed, whatever its error (one that says
/// the harness cannot be used now is stated by `unusable` before it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    Failed,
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
    /// How it was found: a marker read, as `name=value`; empty for a process tied without
    /// one (sidecar.md 14.1.2, "a listed marker").
    pub marker: String,
    /// Why it is `unverifiable`: which check could not be made or did not hold (6.0, A1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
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
    /// What it needed and could not read (6.0, A4: `incomplete`), by name; empty for one that
    /// looked everywhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incomplete: Vec<String>,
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
    /// The file's identity, made with the file (4.1): a `seq` is a position in this file.
    #[serde(default)]
    pub file: String,
    /// The reason, while the sidecar's note "the harness cannot be used now" stands; what a
    /// `hello` states of it is what holds (8.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unusable: Option<String>,
}

/// `pending_added`'s params: the event's `seq` and the request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Added {
    pub seq: u64,
    #[serde(flatten)]
    pub pending: Pending,
}

/// One delivery of a `give` (sidecar.md 3.4; delivery.md section 6): `what` is spelled
/// `{"prompt":{"text":…}}`, `{"stop":{"generation":…,"turn":…}}`,
/// `{"answer":{"generation":…,"request":…,"answer":…}}` or `{"close":{"generation":…}}`
/// **[one-way]**. `kind` and `what` are read as they came (the rule of reading, above).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Given {
    /// The data service's text: `prompt:<thing>/<recipient>`, `order:<thing>`,
    /// `close:<thing>`. Compared whole; nothing in it is read.
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub what: Value,
    /// The two numbers of the order (delivery.md R4).
    pub order_no: u32,
    pub no: i64,
    /// Taken back. Always given: the frame is the data service's own, at this protocol.
    pub void: bool,
    /// The data service has it begun: a start that is over had it. Always given: one read
    /// as not begun would be done a second time.
    pub begun: bool,
}

/// An entry's state as the `entry` notice states it (sidecar.md 3.3) **[one-way]**.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryState {
    Todo,
    Begun,
    Ended,
}

/// What an ended entry came to (delivery.md section 4) **[one-way]**.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryResult {
    Effect,
    NotDone,
    Unknown,
    TakenBack,
}

/// `entry`'s params: one entry of the file as it is after its commit (sidecar.md 3.3). Not an
/// event: no `seq`. `reason` is text (the rule of reading, above): `refused`, `no_output`,
/// `turn_ended`, `request_ended`, `cannot_read` now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub state: EntryState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<EntryResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<u32>,
}

/// What a sidecar sends (3.3). Every one but `hello`, `head` and `entry` is an event row of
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
    /// The note is set: the harness cannot be used now (8.2). `reason`: the adapter's list.
    Unusable {
        seq: u64,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// The note ended (8.2).
    Usable { seq: u64 },
    /// A span's end. It names no prompt: it is evidence for every delivery taken in that
    /// turn, a message by the turn its echo named, a stop by the turn it stops (delivery.md
    /// B3). `how` is `unknown` when the harness died or was closed while the span ran.
    TurnEnded {
        seq: u64,
        turn: u32,
        how: TurnHow,
        /// A turn that failed: `how` is `finished`, and this says so (3.3).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        why: Option<Why>,
    },
    PendingAdded(Added),
    PendingSettled { seq: u64, request: u64, how: Settled },
    Notice { seq: u64, text: String, level: String },
    Compacted { seq: u64 },
    /// "The output grew". Not an event, never replayed.
    Head { head: u64 },
    Closed { seq: u64, outcome: CloseOutcome },
    /// One entry as it is after its commit. Not an event, never replayed.
    Entry(Entry),
}

impl ToDaemon {
    /// The event row this notice is, if it is one.
    pub fn seq(&self) -> Option<u64> {
        match self {
            ToDaemon::Hello(_) | ToDaemon::Head { .. } | ToDaemon::Entry(_) => None,
            ToDaemon::State { seq, .. }
            | ToDaemon::Stopped { seq, .. }
            | ToDaemon::Unusable { seq, .. }
            | ToDaemon::Usable { seq }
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

/// What the daemon sends (3.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum FromDaemon {
    /// After each `hello`, first, once per binding: every delivery of the agent that is not
    /// ended, which may be none; after the commit that wrote or voided a delivery: that one
    /// (delivery.md R2). The sidecar orders them itself (R4).
    Give { deliveries: Vec<Given> },
    /// Once per binding, after its first `give`: send what follows this position (3.5).
    Events { after: u64 },
    /// Then the daemon closes the connection, and the sidecar closes too (3.2).
    Refused { reason: String },
}

impl FromDaemon {
    pub fn encode(&self) -> String {
        frame(self)
    }

    /// What the sidecar reads; an unknown method decodes as `Unknown`. `refused` is read
    /// leniently: whatever its `reason` is, the frame is a refusal (3.2): a refusal this
    /// version cannot read whole is still carried out.
    pub fn decode(text: &str) -> Decoded<FromDaemon> {
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return Decoded::Unknown { method: None, seq: None };
        };
        if v.get("method").and_then(Value::as_str) == Some("refused") {
            let reason = match v.pointer("/params/reason") {
                Some(Value::String(r)) => r.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            return Decoded::Known(FromDaemon::Refused { reason });
        }
        decode_value(v)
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
