//! delivery.md sections 2 to 5 as data and one function: the kinds, the nine states, the
//! reasons, the events, and [`step`], which maps (state, kind, event) to the one row of the
//! transition table it is and what that row writes. [`ROWS`] is section 4's table (a test
//! holds it against the document); `step` gives nothing outside it.
//!
//! What a kind is (section 2's table B1) is data here too: its order number, what a dead
//! generation leaves of it ([`Kind::left`]), and which report is what evidence of it
//! ([`shows`]). A row is (from, kinds, evidence, to): `step` names the evidence an event is,
//! maps (state, evidence) to a row, and admits the change only when that row lists the state,
//! the kind, the evidence and the state it goes to. So no row has a branch of its own for one
//! kind, and a report that is not a row's evidence from that state changes nothing.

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

    /// B1, "the object is gone when" and "what can touch it", for a harness that died: a
    /// message waits for its agent; an answer's request and a stop's turn went with it; what
    /// a dead generation left of a close only the daemon can touch.
    /// Section 7: what one of this kind that took effect does to what waits on the same
    /// object: none for a message, whose object is its agent.
    pub fn settles(self) -> Option<Event> {
        match self {
            Kind::Answer => Some(Event::Gone(Reason::AlreadyAnswered)),
            Kind::Stop => Some(Event::Gone(Reason::TurnEnded)),
            Kind::Close => Some(Event::CloseDone),
            Kind::Message => None,
        }
    }

    pub fn left(self) -> Left {
        match self {
            Kind::Message => Left::Waits,
            Kind::Answer => Left::Goes(Reason::RequestEnded),
            Kind::Stop => Left::Goes(Reason::TurnEnded),
            Kind::Close => Left::Daemon,
        }
    }
}

/// What a harness that died leaves of a delivery of a kind ([`Kind::left`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Left {
    Waits,
    Goes(Reason),
    Daemon,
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
    /// Another attempt of its kind on its object was in progress there: none was made (B4).
    InProgress,
}

/// What a sidecar reports of one delivery, in delivery's terms (section 5.1; the frames
/// are sidecar.md 3.3's, which the consumer reads into these).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// `outcome` done, prompted in that turn: the echo.
    Prompted { turn: u32 },
    /// `outcome` done, interrupted: the interrupt was written (a stop's first step).
    Interrupted,
    /// `outcome` done, already ended: the stop's object went before the interrupt.
    AlreadyEnded,
    /// `outcome` done, answered.
    Answered,
    /// `outcome` refused.
    Refused,
    /// `outcome` not written.
    NotWritten(NotWritten),
    /// `outcome` in doubt.
    InDoubt,
    /// `used`: the model's first output after the echo, in that turn.
    Used { turn: u32 },
    /// `turn_ended` of the delivery's turn. A message's end is by how the turn ended alone;
    /// `by_this` is a stop's: the end names it (`stopped_by`).
    TurnEnded { how: TurnEnd, by_this: bool },
}

impl Report {
    /// The turn the report names: an echo's is what the delivery is known to be taken in from
    /// then on (row 11); a `used` is matched against it.
    pub fn turn(&self) -> Option<u32> {
        match self {
            Report::Prompted { turn } | Report::Used { turn } => Some(*turn),
            _ => None,
        }
    }
}

/// What a dead generation's file shows of a delivery handed to it (section 5.2), in the one
/// vocabulary of evidence (B3: evidence is evidence whoever reads it): the reports its action
/// row proves, in the order the sidecar would have sent them (the outcome; a message's
/// `used`, which that row joins to its echo); or, when the row proves none, how far the
/// record went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum File {
    /// The file or its directory cannot be read, or is gone.
    Unreadable,
    /// No mark: the sidecar never acted on it.
    NoMark,
    /// The mark, and no outcome: written, nothing confirmed.
    Marked,
    Proves(Vec<Report>),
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
    /// Rows 6c, 13: the close's generation is known closed (another close of it took effect,
    /// or the sidecar's `closed`).
    CloseDone,
    /// Rows 9, 10: the harness of the delivery's generation is gone (B1: an answer's request
    /// and a stop's turn went with it; a message waits for its agent; a close is about the
    /// processes, which its own evidence or the daemon decides).
    HarnessGone,
    /// Rows 5, 10, 19: a harness, sidecar, daemon or machine died: no evidence of its own.
    Death,
    /// Row 12: the same generation's sidecar connects again.
    Reconnect,
    /// Rows 7 and 18: the attempt is recorded for a generation; `daemon` when the daemon
    /// makes it.
    Hand { generation: u32, daemon: bool },
    /// Rows 11, 13 to 16, 21 to 23, 25.
    Report(Report),
    /// Rows 17, 18: the generation is known dead; what it was handed is decided by what its
    /// file shows.
    Dead(File),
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
    /// The agent: set (row 3, 6) or emptied (row 9's role message); none: kept. The attempts
    /// recorded stay, each of its (agent, generation).
    pub agent: Option<Option<AgentId>>,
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
    /// Something now waits, or an attempt ended (into an end): the agent's sidecar is told
    /// `more`.
    pub more: bool,
}

/// One row of section 4's table: its number, the states it is from (none: not arrived), the
/// kinds, the evidence it is ([`Evidence::name`]), and the states it goes to (none:
/// unchanged).
#[derive(Debug)]
pub struct Row {
    pub id: &'static str,
    pub from: &'static [Option<State>],
    pub kinds: &'static [Kind],
    pub evidence: &'static [&'static str],
    pub to: &'static [Option<State>],
}

const ALL: &[Kind] = &[Kind::Message, Kind::Answer, Kind::Stop, Kind::Close];
const MAS: &[Kind] = &[Kind::Message, Kind::Answer, Kind::Stop];
const M: &[Kind] = &[Kind::Message];
const MS: &[Kind] = &[Kind::Message, Kind::Stop];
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
    Row { id: "1", from: &[NONE], kinds: ALL, evidence: &["written"], to: &[WAITING] },
    Row { id: "2", from: &[NONE], kinds: M, evidence: &["written"], to: &[UNCLAIMED] },
    Row { id: "3", from: &[UNCLAIMED], kinds: M, evidence: &["claim"], to: &[WAITING] },
    Row { id: "4", from: &[UNCLAIMED], kinds: M, evidence: &["take_back"], to: &[TAKEN_BACK] },
    Row { id: "5", from: &[UNCLAIMED], kinds: M, evidence: &["death"], to: &[NONE] },
    Row { id: "6", from: &[NONE], kinds: ALL, evidence: &["arrive"], to: &[WAITING, UNCLAIMED] },
    Row { id: "6a", from: &[NONE], kinds: ALL, evidence: &["arrive"], to: &[MOOT] },
    Row { id: "6b", from: &[NONE], kinds: ALL, evidence: &["arrive"], to: &[TAKEN_BACK] },
    Row { id: "6c", from: &[NONE, WAITING], kinds: C, evidence: &["arrive", "close_done"], to: &[EFFECT] },
    Row { id: "7", from: &[WAITING], kinds: ALL, evidence: &["hand"], to: &[HANDED] },
    Row { id: "8", from: &[WAITING], kinds: ALL, evidence: &["take_back"], to: &[TAKEN_BACK] },
    Row { id: "9", from: &[WAITING, UNCLAIMED], kinds: MAS, evidence: &["gone", "holder_gone", "harness_gone"], to: &[MOOT, UNCLAIMED] },
    Row { id: "10", from: &[WAITING], kinds: &[Kind::Message, Kind::Close], evidence: &["death", "harness_gone"], to: &[NONE] },
    Row { id: "11", from: &[HANDED], kinds: MS, evidence: &["took"], to: &[TAKEN] },
    Row { id: "12", from: &[HANDED, TAKEN], kinds: ALL, evidence: &["reconnect"], to: &[NONE] },
    Row { id: "13", from: &[HANDED], kinds: &[Kind::Answer, Kind::Close], evidence: &["done", "close_done"], to: &[EFFECT] },
    Row { id: "14", from: &[HANDED], kinds: MAS, evidence: &["refused"], to: &[NO_EFFECT] },
    Row { id: "14a", from: &[HANDED], kinds: ALL, evidence: &["not_made"], to: &[WAITING] },
    Row { id: "15", from: &[HANDED], kinds: MAS, evidence: &["in_doubt"], to: &[UNKNOWN] },
    Row { id: "16", from: &[HANDED], kinds: MAS, evidence: &["went_first"], to: &[MOOT] },
    Row { id: "17", from: &[HANDED, TAKEN], kinds: MAS, evidence: &["dead"], to: &[EFFECT, NO_EFFECT, UNKNOWN, MOOT, WAITING] },
    Row { id: "17a", from: &[HANDED, TAKEN], kinds: MAS, evidence: &["not_knowable"], to: &[UNKNOWN] },
    Row { id: "18", from: &[WAITING, HANDED], kinds: C, evidence: &["daemon_hand", "dead"], to: &[HANDED] },
    Row { id: "18a", from: &[HANDED], kinds: C, evidence: &["swept"], to: &[EFFECT] },
    Row { id: "19", from: &[HANDED, TAKEN], kinds: ALL, evidence: &["death"], to: &[NONE] },
    Row { id: "20", from: &[HANDED, TAKEN], kinds: ALL, evidence: &["take_back"], to: &[NONE] },
    Row { id: "21", from: &[TAKEN], kinds: MS, evidence: &["done"], to: &[EFFECT] },
    Row { id: "22", from: &[TAKEN], kinds: MS, evidence: &["turn_over"], to: &[NO_EFFECT] },
    Row { id: "23", from: &[TAKEN], kinds: MS, evidence: &["turn_over"], to: &[UNKNOWN] },
    Row { id: "24", from: &[NO_EFFECT, UNKNOWN, MOOT], kinds: ALL, evidence: &[], to: &[NONE] },
    Row { id: "25", from: &[UNKNOWN], kinds: MAS, evidence: &["done"], to: &[EFFECT] },
];

/// What an event is evidence of, for a delivery of a kind: the events as they are, and a
/// report as section 5.1 reads it for that kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Evidence {
    Written(bool),
    Arrive { void: bool, object: Object },
    Claim(AgentId),
    HolderGone,
    TakeBack,
    Gone(Reason),
    CloseDone,
    HarnessGone,
    Death,
    Dead(File),
    Reconnect,
    Hand(u32),
    DaemonHand(u32),
    /// The first of two steps: the harness took it (a message's echo; a stop's interrupt
    /// written).
    Took,
    /// The kind's evidence of done.
    Done,
    Refused,
    NotMade,
    InDoubt,
    /// The object went before the attempt.
    WentFirst(Reason),
    /// The turn a two-step delivery was taken in ended without its evidence of done: known
    /// not true, for this reason; or, with none, not knowable.
    TurnOver(Option<Reason>),
    NotKnowable,
    Swept,
}

impl Evidence {
    pub fn name(&self) -> &'static str {
        match self {
            Evidence::Written(_) => "written",
            Evidence::Arrive { .. } => "arrive",
            Evidence::Claim(_) => "claim",
            Evidence::HolderGone => "holder_gone",
            Evidence::TakeBack => "take_back",
            Evidence::Gone(_) => "gone",
            Evidence::CloseDone => "close_done",
            Evidence::HarnessGone => "harness_gone",
            Evidence::Death => "death",
            Evidence::Dead(_) => "dead",
            Evidence::Reconnect => "reconnect",
            Evidence::Hand(_) => "hand",
            Evidence::DaemonHand(_) => "daemon_hand",
            Evidence::Took => "took",
            Evidence::Done => "done",
            Evidence::Refused => "refused",
            Evidence::NotMade => "not_made",
            Evidence::InDoubt => "in_doubt",
            Evidence::WentFirst(_) => "went_first",
            Evidence::TurnOver(_) => "turn_over",
            Evidence::NotKnowable => "not_knowable",
            Evidence::Swept => "swept",
        }
    }
}

/// Section 5.1, kind by kind: what a report is evidence of. A report a kind cannot have is
/// no evidence about it.
fn shows(kind: Kind, r: &Report) -> Option<Evidence> {
    use Kind::*;
    use NotWritten as N;
    use TurnEnd as T;
    Some(match (kind, r) {
        (Message, Report::Prompted { .. }) => Evidence::Took,
        (Message, Report::Used { .. }) => Evidence::Done,
        (Message, Report::TurnEnded { how: T::Finished, .. }) => Evidence::TurnOver(Some(Reason::NoOutput)),
        (Message, Report::TurnEnded { how: T::Interrupted, .. }) => Evidence::TurnOver(Some(Reason::Stopped)),
        (Message, Report::TurnEnded { how: T::Unknown, .. }) => Evidence::TurnOver(None),
        (Message, Report::NotWritten(N::HarnessGone)) => Evidence::NotMade,
        (Answer, Report::Answered) => Evidence::Done,
        (Answer, Report::NotWritten(N::RequestEnded | N::HarnessGone)) => Evidence::WentFirst(Reason::RequestEnded),
        (Stop, Report::Interrupted) => Evidence::Took,
        (Stop, Report::TurnEnded { how: T::Interrupted, by_this: true }) => Evidence::Done,
        (Stop, Report::TurnEnded { how: T::Unknown, .. }) => Evidence::TurnOver(None),
        (Stop, Report::TurnEnded { .. }) => Evidence::TurnOver(Some(Reason::EndedOtherwise)),
        (Stop, Report::AlreadyEnded | Report::NotWritten(N::HarnessGone)) => Evidence::WentFirst(Reason::TurnEnded),
        (Message | Answer | Stop, Report::Refused) => Evidence::Refused,
        (Message | Answer | Stop, Report::InDoubt) => Evidence::InDoubt,
        (Message | Answer | Stop, Report::NotWritten(N::Closed)) => Evidence::WentFirst(Reason::AgentClosed),
        (_, Report::NotWritten(N::CannotRead | N::InProgress)) => Evidence::NotMade,
        _ => return None,
    })
}

/// The turn a report teaches a delivery (row 11): the echo's, only where it is evidence about
/// that delivery's kind in the state it is in: a message handed (it is taken in that turn) or
/// `unknown` (a late echo, which moves nothing and names the turn a later `used` must be in).
/// A `used` teaches nothing: it is matched against the turn known.
pub fn teaches(kind: Kind, state: State, r: &Report) -> Option<u32> {
    match (shows(kind, r), state, r) {
        (Some(Evidence::Took), State::Handed | State::Unknown, Report::Prompted { turn }) => Some(*turn),
        _ => None,
    }
}

/// The evidence an event is about a delivery of `kind`; none when it is none.
pub fn evidence(kind: Kind, event: &Event) -> Option<Evidence> {
    Some(match event {
        Event::Written { role } => Evidence::Written(*role),
        Event::Arrive { void, object } => Evidence::Arrive { void: *void, object: object.clone() },
        Event::Claim(a) => Evidence::Claim(a.clone()),
        Event::HolderGone => Evidence::HolderGone,
        Event::TakeBack => Evidence::TakeBack,
        Event::Gone(r) => Evidence::Gone(*r),
        Event::CloseDone => Evidence::CloseDone,
        Event::HarnessGone => Evidence::HarnessGone,
        Event::Death => Evidence::Death,
        Event::Dead(f) => Evidence::Dead(f.clone()),
        Event::Reconnect => Evidence::Reconnect,
        Event::Hand { generation, daemon: false } => Evidence::Hand(*generation),
        Event::Hand { generation, daemon: true } => Evidence::DaemonHand(*generation),
        Event::Report(r) => shows(kind, r)?,
        Event::NotKnowable => Evidence::NotKnowable,
        Event::Swept => Evidence::Swept,
    })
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

/// What a harness that is gone leaves of a waiting delivery (rows 9 and 10).
fn left_waiting(kind: Kind) -> Change {
    match kind.left() {
        Left::Goes(r) => moot("9", r),
        Left::Waits | Left::Daemon => unchanged("10"),
    }
}

/// Row 17: what a dead generation's file proves of a delivery in progress. The reports it
/// proves go through the table as the sidecar's would have (B3), from the state the delivery
/// is in; where they leave it still in progress, or where the file proves no report, the
/// record's step decides: no mark on what was only handed, no attempt was made (it waits for
/// a later generation, or is `moot` when its object went with the generation); anything
/// else, not knowable.
fn proved(from: State, kind: Kind, file: &File, by: &Sender) -> Change {
    let (mut at, mut reason, mut unmade) = (from, None, false);
    let reports: &[Report] = match file {
        File::Proves(r) => r,
        _ => &[],
    };
    for r in reports {
        if let Some(c) = step(Some(at), kind, &Event::Report(r.clone()), by)
            && let Some(to) = c.to
        {
            (at, reason, unmade) = (to, c.reason, unmade || c.not_made);
        }
    }
    match (at, file, kind.left()) {
        (State::Handed, File::NoMark, Left::Goes(r)) => moot("17", r),
        (State::Handed, File::NoMark, _) => not_made("17"),
        (State::Handed | State::Taken, _, _) => to("17", State::Unknown),
        (end, _, _) => Change { reason, not_made: unmade, ..to("17", end) },
    }
}

/// The transition from `from` (none: the thing has not arrived) of a delivery of `kind` sent
/// by `by` on `event`: the one row it is and what that row writes, or none when the table
/// has no such arrow. Nothing it gives is outside [`ROWS`], and a row is taken only on its
/// own evidence.
pub fn step(from: Option<State>, kind: Kind, event: &Event, by: &Sender) -> Option<Change> {
    use Evidence as E;
    use State::*;
    let ev = evidence(kind, event)?;
    let mut c = match (from, &ev) {
        (None, E::Written(role)) => if *role { to("2", Unclaimed) } else { to("1", Waiting) },
        (None, E::Arrive { void: true, .. }) => to("6b", TakenBack),
        (None, E::Arrive { object: Object::Gone(reasons), .. }) => moot("6a", *reasons.iter().min()?),
        (None, E::Arrive { object: Object::Done, .. }) => to("6c", Effect),
        (None, E::Arrive { object: Object::There(a), .. }) => Change { agent: Some(Some(a.clone())), fence: kind == Kind::Close, ..to("6", Waiting) },
        (None, E::Arrive { object: Object::NoHolder, .. }) => to("6", Unclaimed),
        (Some(Unclaimed), E::Claim(a)) => Change { agent: Some(Some(a.clone())), ..to("3", Waiting) },
        (Some(Unclaimed), E::TakeBack) => to("4", TakenBack),
        (Some(Unclaimed), E::Death) => unchanged("5"),
        (Some(Unclaimed | Waiting), E::Gone(r)) => moot("9", *r),
        (Some(Waiting), E::HolderGone) => Change { agent: Some(None), ..to("9", Unclaimed) },
        (Some(Waiting), E::HarnessGone) => left_waiting(kind),
        (Some(Waiting), E::Death) => unchanged("10"),
        (Some(Waiting), E::CloseDone) => to("6c", Effect),
        (Some(Handed), E::CloseDone) => to("13", Effect),
        (Some(Waiting), E::Hand(generation)) => Change { handed_to: Some(*generation), ..to("7", Handed) },
        (Some(Waiting), E::DaemonHand(generation)) => Change { handed_to: Some(*generation), sweep: true, ..to("18", Handed) },
        (Some(Waiting), E::TakeBack) => Change { unfence: kind == Kind::Close, ..to("8", TakenBack) },
        (Some(Handed | Taken), E::Reconnect) => unchanged("12"),
        (Some(Handed | Taken), E::Death) => unchanged("19"),
        (Some(Handed | Taken), E::TakeBack) => unchanged("20"),
        (Some(Handed | Taken), E::NotKnowable) => to("17a", Unknown),
        (Some(Handed), E::Swept) => to("18a", Effect),
        // Section 5.2: what the dead generation left of a close only the daemon can touch;
        // the rest is what its file proves.
        (Some(from @ (Handed | Taken)), E::Dead(file)) => match kind.left() {
            Left::Daemon => Change { sweep: true, ..to("18", Handed) },
            Left::Waits | Left::Goes(_) => proved(from, kind, file, by),
        },
        (Some(Handed), E::Took) => to("11", Taken),
        (Some(Handed), E::Done) => to("13", Effect),
        (Some(Handed), E::Refused) => Change { reason: Some(Reason::Refused), ..to("14", NoEffect) },
        (Some(Handed), E::NotMade) => not_made("14a"),
        (Some(Handed), E::InDoubt) => to("15", Unknown),
        (Some(Handed), E::WentFirst(r)) => moot("16", *r),
        (Some(Taken), E::Done) => to("21", Effect),
        (Some(Taken), E::TurnOver(Some(r))) => Change { reason: Some(*r), ..to("22", NoEffect) },
        (Some(Taken), E::TurnOver(None)) => to("23", Unknown),
        (Some(Unknown), E::Done) => to("25", Effect),
        _ => return None,
    };
    let row = ROWS.iter().find(|r| r.id == c.rows[0])?;
    if !(row.from.contains(&from) && row.kinds.contains(&kind) && row.evidence.contains(&ev.name()) && row.to.contains(&c.to)) {
        return None;
    }
    c.notify = matches!(c.to, Some(NoEffect | Unknown | Moot)) && *by != Sender::System;
    if c.notify {
        c.rows.push("24");
    }
    // Section 7: settling is the effect of the evidence that it took effect (B3), not of the
    // row: what a completion inherits (row 6c) settles nothing of its own.
    c.settle = c.to == Some(Effect) && matches!(ev, E::Done | E::Swept) && kind.settles().is_some();
    c.more = c.to == Some(Waiting) || (from.is_some_and(State::in_progress) && c.to.is_some_and(State::ended));
    Some(c)
}
