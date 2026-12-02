//! delivery.md sections 2 to 5 as data and one function: the kinds, the nine states, the
//! reasons, the events, and [`step`], which maps (state, kind, event) to the one row of the
//! transition table it is and what that row writes. [`ROWS`] is section 4's table (a test
//! holds it against the document); `step` gives nothing outside it.
//!
//! What a kind is (section 2's table B1) is data here too: its order number, whether its
//! object goes with the harness ([`Kind::goes_with_harness`]), whether its evidence comes in
//! two steps, and which report shows what of it ([`shows`]). The rows then read those, so no
//! row has a branch of its own for one kind.

use crate::ids::AgentId;

/// The four kinds of thing sent to an agent (B1). Declared in the order of their order
/// numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Close,
    Stop,
    Answer,
    Message,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Kind::Message => "message",
            Kind::Answer => "answer",
            Kind::Stop => "stop",
            Kind::Close => "close",
        }
    }

    pub fn from_code(s: &str) -> Option<Kind> {
        [Kind::Message, Kind::Answer, Kind::Stop, Kind::Close].into_iter().find(|k| k.code() == s)
    }

    /// The order number of a kind (section 6); a message's comes from who sent it, and chat
    /// writes it with the message.
    pub fn order_no(self) -> Option<u32> {
        match self {
            Kind::Close => Some(100),
            Kind::Stop => Some(200),
            Kind::Answer => Some(300),
            Kind::Message => None,
        }
    }

    /// The name a sidecar states in `hello.carries` for what it can carry out of this kind
    /// (sidecar.md 3.3).
    pub fn carried_as(self) -> &'static str {
        match self {
            Kind::Message => "prompt",
            Kind::Answer => "answer",
            Kind::Stop => "stop",
            Kind::Close => "close",
        }
    }

    /// B1, "the object is gone when": an answer's request and a stop's turn end with the
    /// harness, with this reason; a message's agent and a close's generation do not.
    pub fn goes_with_harness(self) -> Option<Reason> {
        match self {
            Kind::Answer => Some(Reason::RequestEnded),
            Kind::Stop => Some(Reason::TurnEnded),
            Kind::Message | Kind::Close => None,
        }
    }

    /// B1, "the evidence comes in two steps": the harness took it, then the model used it.
    fn two_steps(self) -> bool {
        self == Kind::Message
    }
}

/// B2, what is known about the fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    Unclaimed,
    Waiting,
    Handed,
    Taken,
    Effect,
    NoEffect,
    Unknown,
    TakenBack,
    Moot,
}

const STATES: [(State, &str); 9] = [
    (State::Unclaimed, "unclaimed"),
    (State::Waiting, "waiting"),
    (State::Handed, "handed"),
    (State::Taken, "taken"),
    (State::Effect, "effect"),
    (State::NoEffect, "no_effect"),
    (State::Unknown, "unknown"),
    (State::TakenBack, "taken_back"),
    (State::Moot, "moot"),
];

impl State {
    pub fn code(self) -> &'static str {
        STATES.iter().find(|(s, _)| *s == self).map(|(_, c)| *c).unwrap_or("")
    }

    pub fn from_code(s: &str) -> Option<State> {
        STATES.iter().find(|(_, c)| *c == s).map(|(s, _)| *s)
    }

    /// One of the five ends.
    pub fn ended(self) -> bool {
        matches!(self, State::Effect | State::NoEffect | State::Unknown | State::TakenBack | State::Moot)
    }

    /// An attempt is recorded and has not ended (`handed`, `taken`).
    pub fn in_progress(self) -> bool {
        matches!(self, State::Handed | State::Taken)
    }
}

/// Why a delivery is `moot` (section 4.1, in the order in which they are tried: the first
/// that applies is stored), then why one is `no_effect` (section 4.1's last paragraph).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    AgentClosed,
    NoTarget,
    AgentRestarted,
    TurnEnded,
    RequestEnded,
    AlreadyAnswered,
    IntentAbandoned,
    NotVisible,
    InputLost,
    Refused,
    EndedOtherwise,
    NoOutput,
    Stopped,
}

const REASONS: [(Reason, &str); 13] = [
    (Reason::AgentClosed, "agent_closed"),
    (Reason::NoTarget, "no_target"),
    (Reason::AgentRestarted, "agent_restarted"),
    (Reason::TurnEnded, "turn_ended"),
    (Reason::RequestEnded, "request_ended"),
    (Reason::AlreadyAnswered, "already_answered"),
    (Reason::IntentAbandoned, "intent_abandoned"),
    (Reason::NotVisible, "not_visible"),
    (Reason::InputLost, "input_lost"),
    (Reason::Refused, "refused"),
    (Reason::EndedOtherwise, "ended_otherwise"),
    (Reason::NoOutput, "no_output"),
    (Reason::Stopped, "stopped"),
];

impl Reason {
    pub fn code(self) -> &'static str {
        REASONS.iter().find(|(r, _)| *r == self).map(|(_, c)| *c).unwrap_or("")
    }

    pub fn from_code(s: &str) -> Option<Reason> {
        REASONS.iter().find(|(_, c)| *c == s).map(|(r, _)| *r)
    }
}

/// Who sent a thing (B7): the one told when its fact did not become true. The system is
/// nobody to tell.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Sender {
    User,
    Agent(AgentId),
    System,
}

impl Sender {
    pub fn code(&self) -> String {
        match self {
            Sender::User => "human".into(),
            Sender::System => "workriver".into(),
            Sender::Agent(a) => a.to_string(),
        }
    }

    pub fn from_code(s: &str) -> Option<Sender> {
        match s {
            "human" => Some(Sender::User),
            "workriver" => Some(Sender::System),
            other => AgentId::parse(other).ok().map(Sender::Agent),
        }
    }
}

/// What the keeper's own rows show of a thing's object when it arrives or is claimed
/// (section 4.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Object {
    /// It is there: the agent (for a role, its holder).
    There(AgentId),
    /// A role with no holder.
    NoHolder,
    /// It is gone or was never there, for these reasons (the first in [`Reason`]'s order is
    /// stored).
    Gone(Vec<Reason>),
    /// The fact is already true: a close of a generation that is closed.
    Done,
}

/// How a turn ended, as the sidecar saw it (sidecar.md 3.3 `turn_ended.how`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnEnd {
    Finished,
    Interrupted,
    Unknown,
}

/// Why the sidecar did not write what it was handed (`outcome`, not written).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotWritten {
    Closed,
    HarnessGone,
    RequestEnded,
    CannotRead,
}

/// What a sidecar reports of one delivery, in delivery's terms (section 5.1; the frames
/// are sidecar.md 3.3's, which the consumer reads into these).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// `outcome` done, prompted in that turn: the echo.
    Prompted { turn: u32 },
    /// `outcome` done, interrupted: the interrupt was written.
    Interrupted,
    /// `outcome` done, already ended: the turn had ended before the interrupt.
    AlreadyEnded,
    /// `outcome` done, answered.
    Answered,
    /// `outcome` refused.
    Refused,
    /// `outcome` not written.
    NotWritten(NotWritten),
    /// `outcome` in doubt.
    InDoubt,
    /// `used`: the model's first output after the echo.
    Used,
    /// `closed`.
    Closed,
    /// `turn_ended` of the delivery's turn; `by_this`: it names this delivery (a message's
    /// `by_action`, a stop's `stopped_by`).
    TurnEnded { how: TurnEnd, by_this: bool },
}

/// What a dead generation's file shows of a delivery handed to it (section 5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileShows {
    NoMark,
    Mark,
    /// The echo, no output, and the turn's end not noted.
    Echo,
    /// The file or its directory cannot be read, or is gone.
    Unreadable,
}

/// The events of the transition table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Rows 1, 2: written for an agent, or for a role (the writer's; chat writes a message).
    Written { role: bool },
    /// Rows 6 to 6c: the thing arrives on its side.
    Arrive { void: bool, object: Object },
    /// Row 3: the role has a holder.
    Claim(AgentId),
    /// Row 9: a role's holder went before an attempt was recorded.
    HolderGone,
    /// Rows 4, 8, 20: the sender takes it back.
    TakeBack,
    /// Row 9: its object is gone.
    Gone(Reason),
    /// Row 6c: another close of the same generation took effect.
    CloseDone,
    /// Rows 5, 9, 10, 19: a harness, sidecar, daemon or machine died.
    Death,
    /// Row 12: the same generation's sidecar connects again.
    Reconnect,
    /// Rows 7 and 18: the attempt is recorded for a generation; `daemon` when the daemon
    /// makes it.
    Hand { generation: u32, daemon: bool },
    /// Rows 11, 13 to 16, 21 to 23, 25.
    Report(Report),
    /// Row 17: the generation it was handed to is known dead; its file shows this.
    Dead(FileShows),
    /// Row 17a.
    NotKnowable,
    /// Row 18a: the sweep's `Swept`.
    Swept,
}

/// What a row writes: the rows applied (the first is the transition, then row 24 when it
/// tells the sender), the state after (none: unchanged), and what goes with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub rows: Vec<&'static str>,
    pub to: Option<State>,
    pub reason: Option<Reason>,
    /// The agent: set (row 3, 6) or emptied (row 9's role message); none: kept.
    pub agent: Option<Option<AgentId>>,
    /// The turn a message's echo is in (row 11).
    pub turn: Option<u32>,
    /// The generation the attempt is recorded for (rows 7, 18); kept otherwise.
    pub handed_to: Option<u32>,
    /// An attempt recorded and shown not made: the count goes up by one (rows 14a, 17).
    pub not_made: bool,
    /// Row 24: whoever sent it is told.
    pub notify: bool,
    /// Row 6, a close: the fence is written in the same unit, and every other waiting
    /// delivery of the agent goes by row 9.
    pub fence: bool,
    /// Row 8, a close: the fence is lifted when no other close of that generation waits or
    /// is handed.
    pub unfence: bool,
    /// Rows 13, 18a, 25: it took effect, and the same unit settles what waits on the same
    /// object (section 7).
    pub settle: bool,
    /// Row 18: the daemon ends what the generation left.
    pub sweep: bool,
    /// Something now waits, or an attempt ended: the agent's sidecar is told `more`.
    pub more: bool,
}

/// One row of section 4's table: its number, the states it is from (none: not arrived), the
/// kinds, and the states it goes to (none: unchanged).
#[derive(Debug)]
pub struct Row {
    pub id: &'static str,
    pub from: &'static [Option<State>],
    pub kinds: &'static [Kind],
    pub to: &'static [Option<State>],
}

const ALL: &[Kind] = &[Kind::Message, Kind::Answer, Kind::Stop, Kind::Close];
const MAS: &[Kind] = &[Kind::Message, Kind::Answer, Kind::Stop];
const M: &[Kind] = &[Kind::Message];
const C: &[Kind] = &[Kind::Close];
const NONE: Option<State> = None;
const UNCLAIMED: Option<State> = Some(State::Unclaimed);
const WAITING: Option<State> = Some(State::Waiting);
const HANDED: Option<State> = Some(State::Handed);
const TAKEN: Option<State> = Some(State::Taken);
const EFFECT: Option<State> = Some(State::Effect);
const NO_EFFECT: Option<State> = Some(State::NoEffect);
const UNKNOWN: Option<State> = Some(State::Unknown);
const TAKEN_BACK: Option<State> = Some(State::TakenBack);
const MOOT: Option<State> = Some(State::Moot);

/// Section 4's table.
pub const ROWS: &[Row] = &[
    Row { id: "1", from: &[NONE], kinds: ALL, to: &[WAITING] },
    Row { id: "2", from: &[NONE], kinds: M, to: &[UNCLAIMED] },
    Row { id: "3", from: &[UNCLAIMED], kinds: M, to: &[WAITING] },
    Row { id: "4", from: &[UNCLAIMED], kinds: M, to: &[TAKEN_BACK] },
    Row { id: "5", from: &[UNCLAIMED], kinds: M, to: &[NONE] },
    Row { id: "6", from: &[NONE], kinds: ALL, to: &[WAITING, UNCLAIMED] },
    Row { id: "6a", from: &[NONE], kinds: ALL, to: &[MOOT] },
    Row { id: "6b", from: &[NONE], kinds: ALL, to: &[TAKEN_BACK] },
    Row { id: "6c", from: &[NONE, WAITING], kinds: C, to: &[EFFECT] },
    Row { id: "7", from: &[WAITING], kinds: ALL, to: &[HANDED] },
    Row { id: "8", from: &[WAITING], kinds: ALL, to: &[TAKEN_BACK] },
    Row { id: "9", from: &[WAITING, UNCLAIMED], kinds: MAS, to: &[MOOT, UNCLAIMED] },
    Row { id: "10", from: &[WAITING], kinds: &[Kind::Message, Kind::Close], to: &[NONE] },
    Row { id: "11", from: &[HANDED], kinds: M, to: &[TAKEN] },
    Row { id: "12", from: &[HANDED, TAKEN], kinds: ALL, to: &[NONE] },
    Row { id: "13", from: &[HANDED], kinds: &[Kind::Answer, Kind::Stop, Kind::Close], to: &[EFFECT] },
    Row { id: "14", from: &[HANDED], kinds: MAS, to: &[NO_EFFECT] },
    Row { id: "14a", from: &[HANDED], kinds: ALL, to: &[WAITING] },
    Row { id: "15", from: &[HANDED], kinds: MAS, to: &[UNKNOWN] },
    Row { id: "16", from: &[HANDED], kinds: MAS, to: &[MOOT] },
    Row { id: "17", from: &[HANDED, TAKEN], kinds: MAS, to: &[EFFECT, NO_EFFECT, UNKNOWN, MOOT, WAITING] },
    Row { id: "17a", from: &[HANDED, TAKEN], kinds: MAS, to: &[UNKNOWN] },
    Row { id: "18", from: &[WAITING], kinds: C, to: &[HANDED] },
    Row { id: "18a", from: &[HANDED], kinds: C, to: &[EFFECT] },
    Row { id: "19", from: &[HANDED, TAKEN], kinds: ALL, to: &[NONE] },
    Row { id: "20", from: &[HANDED, TAKEN], kinds: ALL, to: &[NONE] },
    Row { id: "21", from: &[TAKEN], kinds: M, to: &[EFFECT] },
    Row { id: "22", from: &[TAKEN], kinds: M, to: &[NO_EFFECT] },
    Row { id: "23", from: &[TAKEN], kinds: M, to: &[UNKNOWN] },
    Row { id: "24", from: &[NO_EFFECT, UNKNOWN, MOOT], kinds: ALL, to: &[NONE] },
    Row { id: "25", from: &[UNKNOWN], kinds: MAS, to: &[EFFECT] },
];

/// What a report shows of a delivery of a kind (section 5's table, by kind).
enum Shown {
    /// The harness took it, in this turn (the first of two steps).
    Taken(u32),
    /// The kind's evidence of done.
    Done,
    /// Known not true.
    NotTrue(Reason),
    /// No attempt was made, and the object is not gone.
    NotMade,
    /// Not knowable.
    NotKnowable,
    /// The object went before the attempt.
    WentFirst(Reason),
}

fn shows(kind: Kind, r: &Report) -> Option<Shown> {
    use Kind::*;
    match (kind, r) {
        (Message, Report::Prompted { turn }) => Some(Shown::Taken(*turn)),
        (Message, Report::Used) | (Answer, Report::Answered) | (Close, Report::Closed) => Some(Shown::Done),
        (Message, Report::TurnEnded { by_this: true, how }) => Some(match how {
            TurnEnd::Finished => Shown::NotTrue(Reason::NoOutput),
            TurnEnd::Interrupted => Shown::NotTrue(Reason::Stopped),
            TurnEnd::Unknown => Shown::NotKnowable,
        }),
        (Stop, Report::TurnEnded { how: TurnEnd::Interrupted, by_this: true }) => Some(Shown::Done),
        // Section 5.1: "turn_ended of that turn otherwise".
        (Stop, Report::TurnEnded { .. }) => Some(Shown::NotTrue(Reason::EndedOtherwise)),
        (Message | Answer | Stop, Report::Refused) => Some(Shown::NotTrue(Reason::Refused)),
        (Message | Answer | Stop, Report::InDoubt) => Some(Shown::NotKnowable),
        (Stop, Report::AlreadyEnded) => Some(Shown::WentFirst(Reason::TurnEnded)),
        (_, Report::NotWritten(NotWritten::CannotRead)) => Some(Shown::NotMade),
        (Message | Answer | Stop, Report::NotWritten(NotWritten::Closed)) => Some(Shown::WentFirst(Reason::AgentClosed)),
        (Answer, Report::NotWritten(NotWritten::RequestEnded)) => Some(Shown::WentFirst(Reason::RequestEnded)),
        (_, Report::NotWritten(NotWritten::HarnessGone)) => Some(kind.goes_with_harness().map_or(Shown::NotMade, Shown::WentFirst)),
        _ => None,
    }
}

fn to(row: &'static str, state: State) -> Change {
    Change { rows: vec![row], to: Some(state), ..Change::default() }
}

fn moot(row: &'static str, reason: Reason) -> Change {
    Change { reason: Some(reason), ..to(row, State::Moot) }
}

fn unchanged(row: &'static str) -> Change {
    Change { rows: vec![row], ..Change::default() }
}

fn not_made(row: &'static str) -> Change {
    Change { not_made: true, ..to(row, State::Waiting) }
}

/// The transition from `from` (none: the thing has not arrived) of a delivery of `kind` sent
/// by `by` on `event`: the one row it is and what that row writes, or none when the table
/// has no such arrow. Nothing it gives is outside [`ROWS`].
pub fn step(from: Option<State>, kind: Kind, event: &Event, by: &Sender) -> Option<Change> {
    use State::*;
    let mut c = match (from, event) {
        (None, Event::Written { role }) => if *role { to("2", Unclaimed) } else { to("1", Waiting) },
        (None, Event::Arrive { void: true, .. }) => to("6b", TakenBack),
        (None, Event::Arrive { object: Object::Gone(reasons), .. }) => moot("6a", *reasons.iter().min()?),
        (None, Event::Arrive { object: Object::Done, .. }) => to("6c", Effect),
        (None, Event::Arrive { object: Object::There(a), .. }) => Change { agent: Some(Some(a.clone())), fence: kind == Kind::Close, ..to("6", Waiting) },
        (None, Event::Arrive { object: Object::NoHolder, .. }) => to("6", Unclaimed),
        (Some(Unclaimed), Event::Claim(a)) => Change { agent: Some(Some(a.clone())), ..to("3", Waiting) },
        (Some(Unclaimed), Event::TakeBack) => to("4", TakenBack),
        (Some(Unclaimed), Event::Death) => unchanged("5"),
        (Some(Unclaimed | Waiting), Event::Gone(r)) => moot("9", *r),
        (Some(Waiting), Event::HolderGone) => Change { agent: Some(None), ..to("9", Unclaimed) },
        (Some(Waiting), Event::Death) => kind.goes_with_harness().map_or_else(|| unchanged("10"), |r| moot("9", r)),
        (Some(Waiting), Event::CloseDone) => to("6c", Effect),
        (Some(Waiting), Event::Hand { generation, daemon: false }) => Change { handed_to: Some(*generation), ..to("7", Handed) },
        (Some(Waiting), Event::Hand { generation, daemon: true }) => Change { handed_to: Some(*generation), sweep: true, ..to("18", Handed) },
        (Some(Waiting), Event::TakeBack) => Change { unfence: kind == Kind::Close, ..to("8", TakenBack) },
        (Some(Handed | Taken), Event::Reconnect) => unchanged("12"),
        (Some(Handed | Taken), Event::Death) => unchanged("19"),
        (Some(Handed | Taken), Event::TakeBack) => unchanged("20"),
        (Some(Handed | Taken), Event::NotKnowable) => to("17a", Unknown),
        (Some(Handed), Event::Swept) => to("18a", Effect),
        // Section 5.2: a taken message's echo is known, so its file shows at least that.
        (Some(Taken), Event::Dead(_)) => to("17", Unknown),
        (Some(Handed), Event::Dead(FileShows::NoMark)) => kind.goes_with_harness().map_or_else(|| not_made("17"), |r| moot("17", r)),
        (Some(Handed), Event::Dead(_)) => to("17", Unknown),
        (Some(Handed), Event::Report(r)) => match shows(kind, r)? {
            Shown::Taken(turn) => Change { turn: Some(turn), ..to("11", Taken) },
            Shown::Done if !kind.two_steps() => to("13", Effect),
            Shown::Done => return None,
            Shown::NotTrue(reason) => Change { reason: Some(reason), ..to("14", NoEffect) },
            Shown::NotMade => not_made("14a"),
            Shown::NotKnowable => to("15", Unknown),
            Shown::WentFirst(reason) => moot("16", reason),
        },
        (Some(Taken), Event::Report(r)) => match shows(kind, r)? {
            Shown::Done => to("21", Effect),
            Shown::NotTrue(reason) => Change { reason: Some(reason), ..to("22", NoEffect) },
            Shown::NotKnowable => to("23", Unknown),
            _ => return None,
        },
        (Some(Unknown), Event::Report(r)) => match shows(kind, r)? {
            Shown::Done => to("25", Effect),
            _ => return None,
        },
        _ => return None,
    };
    let row = ROWS.iter().find(|r| r.id == c.rows[0])?;
    if !(row.from.contains(&from) && row.kinds.contains(&kind) && row.to.contains(&c.to)) {
        return None;
    }
    c.notify = matches!(c.to, Some(NoEffect | Unknown | Moot)) && *by != Sender::System;
    if c.notify {
        c.rows.push("24");
    }
    c.settle = c.to == Some(Effect) && from.is_some() && kind != Kind::Message;
    c.more = c.to == Some(Waiting) || (from.is_some_and(State::in_progress) && c.to.is_some());
    Some(c)
}
