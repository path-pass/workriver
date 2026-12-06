//! delivery.md sections 2 to 5 as data and one function: the kinds, the eight states, the
//! reasons, the events, and [`step`], which maps (state, kind, event) to the one row of the
//! transition table it is and what that row writes. [`ROWS`] is section 4's table (a test
//! holds it against the document); `step` gives nothing outside it.
//!
//! What a kind is (section 2's table B1) is data here too: its order number, what a dead
//! generation leaves of it ([`Kind::left`]), and which report is what evidence of it
//! ([`shows`]). A row is its arrows, each one combination (from, kinds, evidence, to): `step`
//! names the evidence an event is, maps (state, evidence) to a row, and admits the change
//! only when one arrow of that row is that state, that kind, that evidence and the state it
//! goes to. So no row has a branch of its own for one kind, and a report that is not a row's
//! evidence from that state changes nothing.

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

    /// B1, "the object is gone when" and "what can touch it", when the sidecar of a start is
    /// gone: a message waits for its agent; an answer's request and a stop's turn went with
    /// it; what a dead start left of a close only the data service can have touched.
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
    Effect,
    NoEffect,
    Unknown,
    TakenBack,
    Moot,
}

const STATES: [(State, &str); 8] = [
    (State::Unclaimed, "unclaimed"),
    (State::Waiting, "waiting"),
    (State::Handed, "handed"),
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
}

/// Why a delivery is `moot` (section 4.1, in the order in which they are tried: the first
/// that applies is stored), then why one is `no_effect` (`refused`, and nothing else).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    AgentClosed,
    NoTarget,
    AgentRestarted,
    TurnEnded,
    RequestEnded,
    AlreadyAnswered,
    CannotRead,
    InProgress,
    NothingToStop,
    IntentAbandoned,
    NotVisible,
    Refused,
}

const REASONS: [(Reason, &str); 12] = [
    (Reason::AgentClosed, "agent_closed"),
    (Reason::NoTarget, "no_target"),
    (Reason::AgentRestarted, "agent_restarted"),
    (Reason::TurnEnded, "turn_ended"),
    (Reason::RequestEnded, "request_ended"),
    (Reason::AlreadyAnswered, "already_answered"),
    (Reason::CannotRead, "cannot_read"),
    (Reason::InProgress, "in_progress"),
    (Reason::NothingToStop, "nothing_to_stop"),
    (Reason::IntentAbandoned, "intent_abandoned"),
    (Reason::NotVisible, "not_visible"),
    (Reason::Refused, "refused"),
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

/// What the rows show of a thing's object when it is written or claimed (section 4.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Object {
    /// It is there: the agent (for a role, its holder).
    There(AgentId),
    /// A role with no holder.
    NoHolder,
    /// It is gone or was never there, for these reasons (the first in [`Reason`]'s order is
    /// stored).
    Gone(Vec<Reason>),
    /// The fact is already true: a close of a start that is closed.
    Done,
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
    /// A stop read while nothing in its span could be interrupted (decision 137): none was made.
    NothingToStop,
}

/// What a sidecar reports of one delivery, in delivery's terms (section 5.1; the frames
/// are sidecar.md 3.3's, which the consumer reads into these).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// `outcome` done, prompted in that turn: the echo, or the end of the call that wrote it.
    Prompted { turn: u32 },
    /// `outcome` done, interrupted: the interrupt's write is done, or its turn has ended.
    Interrupted,
    /// `outcome` done, already ended: the stop's turn was not running when it was read.
    AlreadyEnded,
    /// `outcome` done, answered.
    Answered,
    /// `outcome` refused.
    Refused,
    /// `outcome` not written.
    NotWritten(NotWritten),
    /// `outcome` in doubt.
    InDoubt,
    /// `used`: the model's first output after the message, in that turn.
    Used { turn: u32 },
}

/// The events of the transition table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Rows 1, 2, 6a, 6c: the thing is written, for an agent or for a role (`role`), its
    /// object as the writing unit's rows show it.
    Written { role: bool, object: Object },
    /// Row 3: the role has a holder.
    Claim(AgentId),
    /// Row 9: a role's holder went before an attempt was recorded.
    HolderGone,
    /// Rows 4, 8, 20: the sender takes it back.
    TakeBack,
    /// Row 9: its object is gone.
    Gone(Reason),
    /// Rows 6c, 13: the close's start is known closed (another close of it took effect, or
    /// the sidecar's `closed`).
    CloseDone,
    /// Rows 9, 10, 17: the agent's start is gone, one entry however it is known (5.1, the
    /// start: the sidecar's `stopped` or `closed`, the start known dead or replaced). What is
    /// handed there and not a close is `unknown`; of what waits (B1), an answer's request and a
    /// stop's turn went with it, a message waits for its agent, and a close is about the
    /// processes, which its own evidence or the data service decides.
    HarnessGone,
    /// Rows 5, 10, 19: a harness, sidecar, service or machine died: no evidence of its own.
    Death,
    /// Row 12: the same start's sidecar connects again.
    Reconnect,
    /// Rows 7 and 18: the attempt is recorded for a start; `daemon` when the data service
    /// makes it.
    Hand { generation: u32, daemon: bool },
    /// Rows 13 to 16, 21, 25.
    Report(Report),
    /// Row 18: the sidecar of a close's start is dead, so the data service is what can touch
    /// what the start left. Nothing is read of what it left.
    Dead,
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
    /// The agent: set (rows 1, 3) or emptied (row 9's role message); none: kept.
    pub agent: Option<Option<AgentId>>,
    /// A message's turn, the one its evidence of done names (rows 21, 25); none: kept.
    pub turn: Option<u32>,
    /// Row 24: whoever sent it is told.
    pub notify: bool,
    /// Row 1, a close: every other waiting delivery of the agent goes by row 9 in the same
    /// unit. That the close was written is its own row (no record besides it).
    pub agent_closed: bool,
    /// Rows 13, 18a, 21, 25: it took effect, and the same unit settles what waits on the
    /// same object (section 7).
    pub settle: bool,
    /// Row 18: the data service ends what the start left.
    pub sweep: bool,
    /// Something now waits, or an attempt ended (into an end): the agent's sidecar is told
    /// `more`.
    pub more: bool,
}

/// One row of section 4's table: its number and its arrows.
#[derive(Debug)]
pub struct Row {
    pub id: &'static str,
    pub arrows: &'static [Arrow],
}

/// One combination of a row: from a state (none: not written), for each of these kinds, on
/// this evidence ([`Evidence::name`]), to a state (none: unchanged). Row 24 follows another
/// row: its from is the end that row wrote, and it has no evidence of its own.
#[derive(Debug, PartialEq, Eq)]
pub struct Arrow {
    pub from: Option<State>,
    pub kinds: &'static [Kind],
    pub evidence: &'static str,
    pub to: Option<State>,
}

impl Row {
    /// The states it is from, the kinds and the states it goes to, each once: the document's
    /// columns.
    pub fn froms(&self) -> Vec<Option<State>> {
        once(self.arrows.iter().map(|a| a.from))
    }

    pub fn kinds(&self) -> Vec<Kind> {
        once(self.arrows.iter().flat_map(|a| a.kinds.iter().copied()))
    }

    pub fn tos(&self) -> Vec<Option<State>> {
        once(self.arrows.iter().map(|a| a.to))
    }

    /// Whether one arrow is this combination.
    pub fn has(&self, from: Option<State>, kind: Kind, evidence: &str, to: Option<State>) -> bool {
        self.arrows.iter().any(|a| a.from == from && a.kinds.contains(&kind) && a.evidence == evidence && a.to == to)
    }
}

fn once<T: Ord>(i: impl Iterator<Item = T>) -> Vec<T> {
    i.collect::<std::collections::BTreeSet<_>>().into_iter().collect()
}

const ALL: &[Kind] = &[Kind::Message, Kind::Answer, Kind::Stop, Kind::Close];
const MAS: &[Kind] = &[Kind::Message, Kind::Answer, Kind::Stop];
const AS: &[Kind] = &[Kind::Answer, Kind::Stop];
const MC: &[Kind] = &[Kind::Message, Kind::Close];
const MS: &[Kind] = &[Kind::Message, Kind::Stop];
const M: &[Kind] = &[Kind::Message];
const A: &[Kind] = &[Kind::Answer];
const C: &[Kind] = &[Kind::Close];
const NONE: Option<State> = None;
const UNCLAIMED: Option<State> = Some(State::Unclaimed);
const WAITING: Option<State> = Some(State::Waiting);
const HANDED: Option<State> = Some(State::Handed);
const EFFECT: Option<State> = Some(State::Effect);
const NO_EFFECT: Option<State> = Some(State::NoEffect);
const UNKNOWN: Option<State> = Some(State::Unknown);
const TAKEN_BACK: Option<State> = Some(State::TakenBack);
const MOOT: Option<State> = Some(State::Moot);

const fn arrow(from: Option<State>, kinds: &'static [Kind], evidence: &'static str, to: Option<State>) -> Arrow {
    Arrow { from, kinds, evidence, to }
}

/// Section 4's table.
pub const ROWS: &[Row] = &[
    Row { id: "1", arrows: &[arrow(NONE, ALL, "written", WAITING)] },
    Row { id: "2", arrows: &[arrow(NONE, M, "written", UNCLAIMED)] },
    Row { id: "3", arrows: &[arrow(UNCLAIMED, M, "claim", WAITING)] },
    Row { id: "4", arrows: &[arrow(UNCLAIMED, M, "take_back", TAKEN_BACK)] },
    Row { id: "5", arrows: &[arrow(UNCLAIMED, M, "death", NONE)] },
    Row { id: "6a", arrows: &[arrow(NONE, ALL, "written", MOOT)] },
    Row { id: "6c", arrows: &[arrow(NONE, C, "written", EFFECT), arrow(WAITING, C, "close_done", EFFECT)] },
    Row { id: "7", arrows: &[arrow(WAITING, ALL, "hand", HANDED)] },
    Row { id: "8", arrows: &[arrow(WAITING, M, "take_back", TAKEN_BACK)] },
    Row {
        id: "9",
        arrows: &[arrow(WAITING, MAS, "gone", MOOT), arrow(UNCLAIMED, M, "gone", MOOT), arrow(WAITING, M, "holder_gone", UNCLAIMED), arrow(WAITING, AS, "harness_gone", MOOT)],
    },
    Row { id: "10", arrows: &[arrow(WAITING, MC, "death", NONE), arrow(WAITING, MC, "harness_gone", NONE)] },
    Row { id: "12", arrows: &[arrow(HANDED, ALL, "reconnect", NONE)] },
    Row { id: "13", arrows: &[arrow(HANDED, A, "done", EFFECT), arrow(HANDED, C, "close_done", EFFECT)] },
    Row { id: "14", arrows: &[arrow(HANDED, MAS, "refused", NO_EFFECT)] },
    Row { id: "14a", arrows: &[arrow(HANDED, M, "not_made", WAITING), arrow(HANDED, ALL, "not_made", MOOT)] },
    Row { id: "15", arrows: &[arrow(HANDED, MAS, "in_doubt", UNKNOWN)] },
    Row { id: "16", arrows: &[arrow(HANDED, MAS, "went_first", MOOT)] },
    Row { id: "17", arrows: &[arrow(HANDED, MAS, "harness_gone", UNKNOWN)] },
    Row { id: "18", arrows: &[arrow(WAITING, C, "daemon_hand", HANDED), arrow(HANDED, C, "dead", HANDED)] },
    Row { id: "18a", arrows: &[arrow(HANDED, C, "swept", EFFECT)] },
    Row { id: "19", arrows: &[arrow(HANDED, ALL, "death", NONE)] },
    Row { id: "20", arrows: &[arrow(HANDED, M, "take_back", NONE)] },
    Row { id: "21", arrows: &[arrow(HANDED, MS, "done", EFFECT)] },
    Row { id: "24", arrows: &[arrow(NO_EFFECT, ALL, "", NONE), arrow(UNKNOWN, ALL, "", NONE), arrow(MOOT, ALL, "", NONE)] },
    Row { id: "25", arrows: &[arrow(UNKNOWN, MAS, "done", EFFECT)] },
];

/// What an event is evidence of, for a delivery of a kind: the events as they are, and a
/// report as section 5.1 reads it for that kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Evidence {
    Written { role: bool, object: Object },
    Claim(AgentId),
    HolderGone,
    TakeBack,
    Gone(Reason),
    CloseDone,
    HarnessGone,
    Death,
    Dead,
    Reconnect,
    Hand(u32),
    DaemonHand(u32),
    /// The kind's evidence of done; a message's names its turn.
    Done(Option<u32>),
    Refused,
    /// No attempt was made (row 14a): back to waiting, or `moot` for this reason when nothing
    /// would hand it again.
    NotMade(Option<Reason>),
    InDoubt,
    /// The object went before the attempt.
    WentFirst(Reason),
    Swept,
}

impl Evidence {
    pub fn name(&self) -> &'static str {
        match self {
            Evidence::Written { .. } => "written",
            Evidence::Claim(_) => "claim",
            Evidence::HolderGone => "holder_gone",
            Evidence::TakeBack => "take_back",
            Evidence::Gone(_) => "gone",
            Evidence::CloseDone => "close_done",
            Evidence::HarnessGone => "harness_gone",
            Evidence::Death => "death",
            Evidence::Dead => "dead",
            Evidence::Reconnect => "reconnect",
            Evidence::Hand(_) => "hand",
            Evidence::DaemonHand(_) => "daemon_hand",
            Evidence::Done(_) => "done",
            Evidence::Refused => "refused",
            Evidence::NotMade(_) => "not_made",
            Evidence::InDoubt => "in_doubt",
            Evidence::WentFirst(_) => "went_first",
            Evidence::Swept => "swept",
        }
    }
}

/// Section 5.1, kind by kind: what a report is evidence of. A report a kind cannot have is
/// no evidence about it.
fn shows(kind: Kind, r: &Report) -> Option<Evidence> {
    use Kind::*;
    use NotWritten as N;
    Some(match (kind, r) {
        (Message, Report::Prompted { turn } | Report::Used { turn }) => Evidence::Done(Some(*turn)),
        (Answer, Report::Answered) | (Stop, Report::Interrupted) => Evidence::Done(None),
        (Message | Answer | Stop, Report::Refused) => Evidence::Refused,
        (Message | Answer | Stop, Report::InDoubt) => Evidence::InDoubt,
        (Message | Answer | Stop, Report::NotWritten(N::Closed)) => Evidence::WentFirst(Reason::AgentClosed),
        (Answer, Report::NotWritten(N::RequestEnded | N::HarnessGone)) => Evidence::WentFirst(Reason::RequestEnded),
        (Stop, Report::AlreadyEnded | Report::NotWritten(N::HarnessGone)) => Evidence::WentFirst(Reason::TurnEnded),
        (_, Report::NotWritten(N::CannotRead)) => Evidence::NotMade(Some(Reason::CannotRead)),
        (Message, Report::NotWritten(N::HarnessGone | N::InProgress)) => Evidence::NotMade(None),
        (Answer | Stop, Report::NotWritten(N::InProgress)) => Evidence::NotMade(Some(Reason::InProgress)),
        (Stop, Report::NotWritten(N::NothingToStop)) => Evidence::NotMade(Some(Reason::NothingToStop)),
        _ => return None,
    })
}

/// The evidence an event is about a delivery of `kind`; none when it is none.
pub fn evidence(kind: Kind, event: &Event) -> Option<Evidence> {
    Some(match event {
        Event::Written { role, object } => Evidence::Written { role: *role, object: object.clone() },
        Event::Claim(a) => Evidence::Claim(a.clone()),
        Event::HolderGone => Evidence::HolderGone,
        Event::TakeBack => Evidence::TakeBack,
        Event::Gone(r) => Evidence::Gone(*r),
        Event::CloseDone => Evidence::CloseDone,
        Event::HarnessGone => Evidence::HarnessGone,
        Event::Death => Evidence::Death,
        Event::Dead => Evidence::Dead,
        Event::Reconnect => Evidence::Reconnect,
        Event::Hand { generation, daemon: false } => Evidence::Hand(*generation),
        Event::Hand { generation, daemon: true } => Evidence::DaemonHand(*generation),
        Event::Report(r) => shows(kind, r)?,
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

/// What a start that is gone leaves of a waiting delivery (rows 9 and 10).
fn left_waiting(kind: Kind) -> Change {
    match kind.left() {
        Left::Goes(r) => moot("9", r),
        Left::Waits | Left::Daemon => unchanged("10"),
    }
}

/// The transition from `from` (none: the thing is being written) of a delivery of `kind`
/// sent by `by` on `event`: the one row it is and what that row writes, or none when the
/// table has no such arrow. Nothing it gives is outside [`ROWS`], and a row is taken only on
/// its own evidence.
pub fn step(from: Option<State>, kind: Kind, event: &Event, by: &Sender) -> Option<Change> {
    use Evidence as E;
    use State::*;
    let ev = evidence(kind, event)?;
    let mut c = match (from, &ev) {
        (None, E::Written { object: Object::Gone(reasons), .. }) => moot("6a", *reasons.iter().min()?),
        (None, E::Written { object: Object::Done, .. }) => to("6c", Effect),
        (None, E::Written { role: true, .. }) => to("2", Unclaimed),
        (None, E::Written { role: false, object: Object::There(a) }) => Change { agent: Some(Some(a.clone())), agent_closed: kind == Kind::Close, ..to("1", Waiting) },
        (Some(Unclaimed), E::Claim(a)) => Change { agent: Some(Some(a.clone())), ..to("3", Waiting) },
        (Some(Unclaimed), E::TakeBack) => to("4", TakenBack),
        (Some(Unclaimed), E::Death) => unchanged("5"),
        (Some(Unclaimed | Waiting), E::Gone(r)) => moot("9", *r),
        (Some(Waiting), E::HolderGone) => Change { agent: Some(None), ..to("9", Unclaimed) },
        (Some(Waiting), E::HarnessGone) => left_waiting(kind),
        (Some(Waiting), E::Death) => unchanged("10"),
        (Some(Waiting), E::CloseDone) => to("6c", Effect),
        (Some(Handed), E::CloseDone) => to("13", Effect),
        (Some(Waiting), E::Hand(_)) => to("7", Handed),
        (Some(Waiting), E::DaemonHand(_)) => Change { sweep: true, ..to("18", Handed) },
        (Some(Waiting), E::TakeBack) => to("8", TakenBack),
        (Some(Handed), E::Reconnect) => unchanged("12"),
        (Some(Handed), E::Death) => unchanged("19"),
        (Some(Handed), E::TakeBack) => unchanged("20"),
        (Some(Handed), E::Swept) => to("18a", Effect),
        // Row 17, section 5.2: what was handed to a start that is gone is not knowable.
        (Some(Handed), E::HarnessGone) => to("17", Unknown),
        // Row 18: a close handed to a sidecar that is dead is the data service's to carry out.
        (Some(Handed), E::Dead) => Change { sweep: true, ..to("18", Handed) },
        (Some(Handed), E::Done(turn)) => Change { turn: *turn, ..to(if kind == Kind::Answer { "13" } else { "21" }, Effect) },
        (Some(Handed), E::Refused) => Change { reason: Some(Reason::Refused), ..to("14", NoEffect) },
        (Some(Handed), E::NotMade(None)) => to("14a", Waiting),
        (Some(Handed), E::NotMade(Some(r))) => moot("14a", *r),
        (Some(Handed), E::InDoubt) => to("15", Unknown),
        (Some(Handed), E::WentFirst(r)) => moot("16", *r),
        (Some(Unknown), E::Done(turn)) => Change { turn: *turn, ..to("25", Effect) },
        _ => return None,
    };
    if !ROWS.iter().find(|r| r.id == c.rows[0])?.has(from, kind, ev.name(), c.to) {
        return None;
    }
    c.notify = matches!(c.to, Some(NoEffect | Unknown | Moot)) && *by != Sender::System;
    if c.notify {
        c.rows.push("24");
    }
    // Section 7: settling is the effect of the evidence that it took effect (B3), not of the
    // row: what a completion inherits (row 6c) settles nothing of its own.
    c.settle = c.to == Some(Effect) && matches!(ev, E::Done(_) | E::Swept) && kind.settles().is_some();
    c.more = c.to == Some(Waiting) || (from == Some(Handed) && c.to.is_some_and(State::ended));
    Some(c)
}
