//! The frames between a sidecar and its daemon (sidecar.md 3.2 to 3.4), version 2.
//!
//! Every frame is one JSON-RPC 2.0 notification in a text frame: `{"jsonrpc":"2.0",
//! "method":…,"params":…}`. No frame has an id and none is answered. A difference of builds
//! is [`PROTOCOL`]'s, refused at `hello` (3.2): a field a side does not know is ignored
//! (serde's default), and a frame that does not decode is a program error, which each side
//! meets by ending its connection.
//!
//! **The rule of reading the delivery frames** (sidecar.md 3.2 and 3.4): no frame's struct
//! refuses a field it does not know (none has `deny_unknown_fields`). A delivery of a `give`
//! ([`Given`]) has its `kind` read as text and its `what` as raw JSON: the core decodes them
//! at its arrival into what it can do, and what it cannot is stated ended `not_done`,
//! `cannot_read` (an entry made so of a kind it knows; none of a kind it does not), never a
//! frame refused. An entry's `reason` ([`Entry`]) and `unusable`'s `reason` are text to the
//! data service. This is the one forward compatibility of the frames.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

/// The protocol version this sidecar speaks, sent in `hello`. 3 has `recorded` (3.2).
pub const PROTOCOL: u32 = 3;

/// The protocol a connection's first frame names, read by itself before the frame is
/// decoded as this build's (3.2): a `hello`'s method and its `params.protocol` are the same in
/// every protocol, and the rest of it is not. None for a frame that is not a `hello` with a
/// protocol number, which is then read as any frame.
pub fn hello_protocol(text: &str) -> Option<u32> {
    #[derive(Deserialize)]
    struct First {
        method: String,
        params: Number,
    }
    #[derive(Deserialize)]
    struct Number {
        protocol: u32,
    }
    serde_json::from_str::<First>(text).ok().filter(|f| f.method == "hello").map(|f| f.params.protocol)
}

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
    /// known (sidecar.md 4.5).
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
    /// The process's start, as `harness.json` writes it; empty when it was never read.
    pub start: String,
    /// How it was found: a marker read, as `name=value`; empty for a process tied without
    /// one (sidecar.md 14.1.2, "a listed marker").
    pub marker: String,
    /// Why it is `unverifiable`: which check could not be made or did not hold (6.0, A1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// What a close found, in runtime.md 5's three kinds. Every close names the three lists, on
/// the frame and in the file: one that lacks any of them does not read (never an empty list,
/// a clean close made of missing evidence).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseOutcome {
    pub ended: Vec<Process>,
    pub alive: Vec<Process>,
    pub unverifiable: Vec<Process>,
    /// What it needed and could not read (6.0, A4: `incomplete`), by name; empty for one that
    /// looked everywhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incomplete: Vec<String>,
}

impl CloseOutcome {
    /// A close's outcome as the file records it; one that does not read (a list lacking) is
    /// damaged and reads as nothing.
    pub fn from_record(v: &Value) -> Option<CloseOutcome> {
        serde_json::from_value(v.clone()).ok()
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

/// An open request of the harness (`pending_added`). Its id is
/// the `seq` of its `request` event (5.5, D7); the whole request is that event's row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub request: u64,
    pub turn: u32,
    pub kind: String,
    pub summary: String,
    /// Where what it asks for runs, when the harness says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Spelled as its own key beside the others: `options` or `form`.
    #[serde(flatten)]
    pub offer: Offer,
}

/// A form's answer as an answer's `what` carries it (5.5): each question's id with the texts
/// chosen or typed for it. An adapter decodes it where it writes the reply; one that does not
/// read as this is `not_done`, `cannot_read`.
pub type FormAnswer = std::collections::BTreeMap<String, Vec<String>>;

/// What a request offers (3.3): options to choose from, or a form to fill, never both. A
/// frame that names neither does not decode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Offer {
    Options(Vec<Choice>),
    Form(Value),
}

/// What an idle agent's harness still runs in the background (3.3): the first command's text
/// and how many there are. A snapshot for the page alone: it is written nowhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Background {
    text: String,
    count: u32,
}

/// The characters kept of a background command's text.
const TEXT: usize = 200;

impl Background {
    /// None when there is nothing to show: no command, or no text of one.
    pub fn new(text: &str, count: u32) -> Option<Background> {
        Background::line(text).filter(|_| count > 0).map(|text| Background { text, count })
    }

    /// What is kept of a command's text: its first line that is not blank, cut at [`TEXT`].
    pub fn line(text: &str) -> Option<String> {
        let mut chars = text.lines().map(str::trim).find(|l| !l.is_empty())?.chars();
        let mut kept: String = chars.by_ref().take(TEXT).collect();
        if chars.next().is_some() {
            kept.push('…');
        }
        Some(kept)
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn count(&self) -> u32 {
        self.count
    }
}

/// A frame's `background`, held to [`Background::new`] whatever was sent.
fn background<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Background>, D::Error> {
    #[derive(Deserialize)]
    struct Sent {
        text: String,
        count: u32,
    }
    Ok(Option::<Sent>::deserialize(d)?.and_then(|s| Background::new(&s.text, s.count)))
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
    /// The `seq` of the file's last committed row (0 for an empty file).
    pub head: u64,
    /// The file's identity, made with the file (4.1): a `seq` is a position in this file.
    #[serde(default)]
    pub file: String,
    /// The reason, while the sidecar's note "the harness cannot be used now" stands; what a
    /// `hello` states of it is what holds (8.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unusable: Option<String>,
    /// What runs in the background while `state` is `idle`; absent: nothing.
    #[serde(default, deserialize_with = "background", skip_serializing_if = "Option::is_none")]
    pub background: Option<Background>,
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

/// An entry's state as the `entry` notice states it (sidecar.md 3.3) **[one-way]**: the
/// frame's `state`, and for an ended entry its `result` and `reason`, which only an ended
/// entry has. An ended entry with no result is no frame: it does not decode (3.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EntryState {
    Todo,
    Begun,
    Ended {
        result: EntryResult,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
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
/// event: no `seq`. An ended entry's `reason` is text (the rule of reading, above): `refused`,
/// `no_output`, `turn_ended`, `request_ended`, `cannot_read` now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    #[serde(flatten)]
    pub state: EntryState,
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
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_session: bool,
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
    /// A span's end (sidecar.md 3.3): it names no delivery and moves none. `how` is
    /// `unknown` when the harness died or was closed while the span ran.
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
    /// "The output grew", and what runs in the background now, as in [`Hello`]. Not an event,
    /// never replayed.
    Head {
        head: u64,
        #[serde(default, deserialize_with = "background", skip_serializing_if = "Option::is_none")]
        background: Option<Background>,
    },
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

    /// The frame `text` is; an error for one that does not decode (3.2).
    pub fn decode(text: &str) -> Result<ToDaemon, serde_json::Error> {
        serde_json::from_str(text)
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
    /// This start is recorded, with its rows up to `seq` (3.4): after the commit of its first
    /// `state`, and at each binding of a start that was recorded before. No message is begun
    /// before it.
    Recorded { seq: u64 },
    /// Then the daemon closes the connection, and the sidecar closes too (3.2).
    Refused { reason: String },
}

impl FromDaemon {
    pub fn encode(&self) -> String {
        frame(self)
    }

    /// The frame `text` is; an error for one that does not decode (3.2).
    pub fn decode(text: &str) -> Result<FromDaemon, serde_json::Error> {
        serde_json::from_str(text)
    }
}

fn frame<T: Serialize>(t: &T) -> String {
    let mut v = serde_json::to_value(t).expect("a frame serializes");
    if let Value::Object(m) = &mut v {
        m.insert("jsonrpc".into(), json!("2.0"));
    }
    v.to_string()
}
