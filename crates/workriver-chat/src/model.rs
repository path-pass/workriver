//! Chat's terms (chat.md sections 1 to 5): places, who acts, recipients, turns, and what a
//! read returns. No storage in here.

use std::fmt;

pub use workriver_unit::{AgentId, IntentId, MachineId, MessageId, ProjectId, Read};
use workriver_unit::{Backend, Fault, Side};

/// A message's place in its channel (chat.md 3.1), given when it is written: one above the
/// channel's highest. Counts from 1 within a channel, its threads included.
pub type Pos = i64;

/// An input's place in the order the user wrote inputs in (inputs.md 1.1).
pub type Ord = i64;

/// A channel: a project's id names its channel, an intent's id its channel.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
    Project(ProjectId),
    Intent(IntentId),
}

/// Where a message is: a channel's main line, or the thread under one of its messages.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    pub channel: Channel,
    pub root: Option<MessageId>,
}

impl Place {
    pub fn main(channel: Channel) -> Place {
        Place { channel, root: None }
    }

    pub fn thread(channel: Channel, root: MessageId) -> Place {
        Place { channel, root: Some(root) }
    }
}

/// An agent's role, as workriver's records say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Manager,
    Teamlead,
    Worker,
}

impl Role {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Role::Manager => "manager",
            Role::Teamlead => "teamlead",
            Role::Worker => "worker",
        }
    }
}

/// Who acts, as `access` decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    Human,
    Agent { id: AgentId, role: Role },
    /// workriver itself: the work rules, the input handlers, the reactions.
    System,
}

/// Who wrote a message, as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Author {
    Human,
    Agent(AgentId),
    System,
}

impl Who {
    pub(crate) fn author(&self) -> Author {
        match self {
            Who::Human => Author::Human,
            Who::Agent { id, .. } => Author::Agent(id.clone()),
            Who::System => Author::System,
        }
    }
}

/// A set of places, as a rule and not a list (chat.md section 5's table).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Places {
    /// The user; workriver itself.
    All,
    /// A manager: the project channel and every intent channel of the project.
    Project(ProjectId),
    /// A teamlead, a worker: the intent's channel and its threads.
    Intent(IntentId),
    /// A blind worker: one thread, its root and its replies.
    Thread { intent: IntentId, root: MessageId },
}

impl Places {
    /// Section 5's rule, the one function chat filters with and `access` authorizes with:
    /// whether these places hold `place`, or, with `message`, that stored message of it (a
    /// blind worker's thread holds its root as well as its replies). `project` is the
    /// project of the place's channel: a project channel's own, an intent channel's as
    /// `team_of` answers; none when it is not known, and then a manager's places hold
    /// nothing there.
    pub fn holds(&self, project: Option<&ProjectId>, place: &Place, message: Option<&MessageId>) -> bool {
        match self {
            Places::All => true,
            Places::Project(p) => project == Some(p),
            Places::Intent(i) => place.channel == Channel::Intent(i.clone()),
            Places::Thread { intent, root } => place.channel == Channel::Intent(intent.clone()) && (place.root.as_ref() == Some(root) || message == Some(root)),
        }
    }
}

/// Who acts, what it may read and where it may post, as the database says now. `access`
/// builds it, anew at every call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub who: Who,
    pub read: Places,
    pub post: Places,
}

impl Scope {
    pub(crate) fn agent(&self) -> Option<(&AgentId, Role)> {
        match &self.who {
            Who::Agent { id, role } => Some((id, *role)),
            _ => None,
        }
    }
}

/// The one fact of others chat needs: an intent channel's project, read from the intent's
/// row, which another stream writes: not here while this copy does not hold that row; here
/// and none only before the first delegation; after the intent ends or is abandoned it still
/// answers. `node` supplies it; `work` answers it.
///
/// A function and not a closure, as chat.md 4 says: it holds no state, so its answer is the
/// one the records give in the view of the call.
pub type TeamOf<B> = fn(&B, &<B as Backend>::View<'_>, &IntentId) -> Result<Read<Option<ProjectId>>, Fault>;

/// A message's one recipient (chat.md section 2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Recipient {
    Human,
    /// That agent and no other, for ever.
    Agent(AgentId),
    /// The role: resolved to an agent by the side that answers for it (chat.md 2).
    Manager,
    Teamlead,
}

impl Recipient {
    /// As stored: `human`, `agent:<id>`, `manager`, `teamlead`. A prompt's action id
    /// carries it (sidecar.md 3.4).
    pub fn code(&self) -> String {
        match self {
            Recipient::Human => "human".into(),
            Recipient::Agent(id) => format!("agent:{id}"),
            Recipient::Manager => "manager".into(),
            Recipient::Teamlead => "teamlead".into(),
        }
    }

    pub fn from_code(code: &str) -> Option<Recipient> {
        Some(match code {
            "human" => Recipient::Human,
            "manager" => Recipient::Manager,
            "teamlead" => Recipient::Teamlead,
            _ => Recipient::Agent(AgentId::parse(code.strip_prefix("agent:")?).ok()?),
        })
    }
}

/// Facts the caller has authorized and resolved; chat does not look them up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Routing {
    /// The one @, or none.
    pub recipient: Option<Recipient>,
    /// The side that answers for the recipient: `Project` for the manager, the agent's or
    /// the team's machine otherwise; none for the user and for no recipient.
    pub side: Option<Side>,
    /// From `inputs`' counter, in the same unit: set exactly when the unit writes for the
    /// page machine's side.
    pub ord: Option<Ord>,
}

/// A turn: `(agent, generation, turn)` names it (data.md section 3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Turn {
    pub agent: AgentId,
    pub generation: u32,
    pub n: u32,
}

/// The turn an agent posted in, only when the caller could say so with certainty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthorTurn(pub Option<Turn>);

/// The structured record a system message shows (chat.md section 7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordRef {
    pub kind: String,
    pub id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    System,
}

/// Whether the sidecar saw a turn's posts completely: every post of it carried its turn,
/// and none can still arrive (chat.md 3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Posts {
    Complete,
    Unknown,
}

/// A message as a reader gets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: MessageId,
    pub project: ProjectId,
    pub place: Place,
    pub author: Author,
    /// `(generation, turn)` of an agent's post, when it was certain.
    pub author_turn: Option<(u32, u32)>,
    pub kind: Kind,
    /// Whole, or only its beginning when `long` ([`crate::Chat::full`] fetches the rest).
    pub text: String,
    pub long: bool,
    pub record: Option<RecordRef>,
    pub recipient: Option<Recipient>,
    pub recipient_side: Option<Side>,
    /// The order number of a message to an agent or a role (chat.md 2): written by `post`
    /// from who wrote it, never changed. None for the user and for nobody.
    pub order_no: Option<u32>,
    /// Set exactly for a message written in P.
    pub ord: Option<Ord>,
    pub void_requested: bool,
    pub resend_of: Option<MessageId>,
    pub created_at: String,
    /// Its place in its channel, given when it was written.
    pub pos: Pos,
    /// For a root in a page: how many replies its thread has (chat.md 4). None for a reply,
    /// and outside a page (`full`, `beginnings`).
    pub replies: Option<u32>,
}

/// Where a reading goes on from, back (`older`) or forward (`newer`, `upto`); opaque, from a
/// page before. A position is a place and a `pos` (services.md 4.3): the place is the one the
/// read names, so the cursor holds the `pos` and the way only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor(pub(crate) Mark);

impl Cursor {
    /// The cursor as text, for a reader that hands it back as it is (an API's position);
    /// [`Cursor::from_text`] reads it back.
    pub fn to_text(&self) -> String {
        match self.0 {
            Mark::Back(pos) => format!("b{pos}"),
            Mark::Forward(pos) => format!("f{pos}"),
        }
    }

    /// A cursor [`Cursor::to_text`] wrote; none for any other text, and for a `pos` out of
    /// what a reading makes (back from 1, forward from 0).
    pub fn from_text(text: &str) -> Option<Cursor> {
        let number = |s: &str, low: Pos| s.parse::<Pos>().ok().filter(|n| *n >= low && s.bytes().all(|b| b.is_ascii_digit()));
        Some(Cursor(match text.split_at_checked(1)? {
            ("b", pos) => Mark::Back(number(pos, 1)?),
            ("f", pos) => Mark::Forward(number(pos, 0)?),
            _ => return None,
        }))
    }
}

/// Which way a reading goes on: back, before a `pos` (`older`); forward, past one (`newer`,
/// `upto`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Back(Pos),
    Forward(Pos),
}

/// One page of a place, oldest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub messages: Vec<Message>,
    /// Where the older page starts; none when nothing older remains.
    pub older: Option<Cursor>,
    /// Where the newer page starts; none when the page reaches the newest (the end).
    pub newer: Option<Cursor>,
    /// Where the page was read up to, forward: catching up goes on from it (page.md 21.2
    /// rule 4). The same as `newer` when that is there.
    pub upto: Cursor,
}

/// Where the user's unread messages are asked for (chat.md 4, `unread_messages`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Within {
    /// One place: a channel's main line or a thread.
    Place(Place),
    /// One project: its channel and its intents' channels, with their threads.
    Project(ProjectId),
    All,
}

/// Where a page of unread rows goes on from: the place and `pos` of the last row given;
/// opaque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadAt {
    pub(crate) project: ProjectId,
    pub(crate) intent: Option<IntentId>,
    pub(crate) root: Option<MessageId>,
    pub(crate) pos: Pos,
}

impl UnreadAt {
    /// As text, for a reader that hands it back as it is; [`UnreadAt::from_text`] reads it.
    pub fn to_text(&self) -> String {
        let opt = |o: Option<&str>| o.unwrap_or("").to_string();
        format!("{}|{}|{}|{}", self.project, opt(self.intent.as_ref().map(|i| i.as_str())), opt(self.root.as_ref().map(|r| r.as_str())), self.pos)
    }

    /// One [`UnreadAt::to_text`] wrote; none for any other text.
    pub fn from_text(text: &str) -> Option<UnreadAt> {
        let [project, intent, root, pos] = text.split('|').collect::<Vec<_>>().try_into().ok()?;
        Some(UnreadAt {
            project: ProjectId::parse(project).ok()?,
            intent: if intent.is_empty() { None } else { Some(IntentId::parse(intent).ok()?) },
            root: if root.is_empty() { None } else { Some(MessageId::parse(root).ok()?) },
            pos: pos.parse::<Pos>().ok().filter(|p| *p >= 1 && pos.bytes().all(|b| b.is_ascii_digit()))?,
        })
    }
}

/// One page of the user's unread messages, in the unread index's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unreads {
    pub messages: Vec<Message>,
    /// Where the next page starts; none at the end.
    pub next: Option<UnreadAt>,
}

/// Unread messages for the user in one place (chat.md 3.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    pub place: Place,
    pub count: u32,
}

/// Where a message to an agent or a role was written: in P (an input, with its `ord`), or
/// in a machine stream (chat.md 4, `addressed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Project,
    Machine,
}

/// Where `addressed` goes on from: for [`Source::Project`] the `ord` of the last message
/// given; for [`Source::Machine`] the backend's own order of arrival on this side (SQLite:
/// the local rowid). It means nothing after a whole content replaced a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Seen(pub i64);

/// A message that has an agent or a role as its recipient, as `delivery` needs it at
/// arrival and when it moves it towards an agent (chat.md 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Addressed {
    pub message: MessageId,
    pub recipient: Recipient,
    /// The side that answers for the recipient, as written.
    pub side: Side,
    pub project: ProjectId,
    pub place: Place,
    pub author: Author,
    pub order_no: u32,
    /// The sender asked to take it back (`void_at` is set).
    pub void: bool,
    pub mark: Seen,
}

/// Whether a turn answered a message (chat.md 3.2): `answered` when the agent posted in
/// the message's place in that turn; `not_answered` only when the sidecar saw the turn's
/// posts completely and none is there; `ended` otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    Answered,
    NotAnswered,
    Ended,
}

/// Why chat refused a call. Each is the caller's to show or to correct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The place or the message is not the caller's to read or post in.
    OutOfScope,
    /// No such message here.
    NoSuchMessage,
    /// A record the place needs is not in this copy yet (the intent of its channel).
    NotHere,
    /// The root of a reply is not a message of the same channel.
    RootElsewhere,
    /// A reply cannot be a root: no threads within threads.
    RootIsReply,
    EmptyText,
    /// The recipient and its side do not fit the author, the place or each other.
    Routing(&'static str),
    /// The turn given is not the author's.
    TurnOfAnother,
    /// Only the user has this (a read position, a void, a resend, the unread counts, a
    /// subscription).
    NotTheUser,
    /// The message is not an input of the user that can still be voided.
    NotVoidable,
    /// The message may not be resent (chat.md 4, `resend`).
    NotResendable(&'static str),
    /// More ids than one read takes.
    TooMany,
    /// A cursor of the other way: `read` goes back from an `older`, `read_after` forward from
    /// a `newer` or an `upto`.
    WrongWay,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::OutOfScope => f.write_str("not a place the caller may reach"),
            Refusal::NoSuchMessage => f.write_str("no such message here"),
            Refusal::NotHere => f.write_str("the place's intent is not here yet"),
            Refusal::RootElsewhere => f.write_str("the thread's root is not a message of this channel"),
            Refusal::RootIsReply => f.write_str("a reply cannot have replies"),
            Refusal::EmptyText => f.write_str("the text is empty"),
            Refusal::Routing(why) | Refusal::NotResendable(why) => f.write_str(why),
            Refusal::TurnOfAnother => f.write_str("the turn is not the author's"),
            Refusal::NotTheUser => f.write_str("only the user has this"),
            Refusal::NotVoidable => f.write_str("not an input of the user that can still be voided"),
            Refusal::TooMany => f.write_str("more ids than one read takes"),
            Refusal::WrongWay => f.write_str("a cursor of the other way"),
        }
    }
}

/// Chat's error: a refusal of the call, or a fault of storage (never replaced by a value).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Refused(Refusal),
    Fault(Fault),
}

impl From<Fault> for Error {
    fn from(f: Fault) -> Error {
        Error::Fault(f)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Refused(r) => write!(f, "refused: {r}"),
            Error::Fault(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T, E = Error> = std::result::Result<T, E>;

pub(crate) fn refuse<T>(r: Refusal) -> Result<T> {
    Err(Error::Refused(r))
}
