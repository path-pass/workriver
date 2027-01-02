//! Chat's terms (chat.md sections 1 to 5): places, who acts, recipients, turns, and what a
//! read returns. No storage in here.

use std::collections::BTreeSet;
use std::fmt;

pub use workriver_unit::{AgentId, IntentId, MachineId, MessageId, ProjectId};
use workriver_unit::{Backend, Fault};

/// A message's place in its channel (chat.md 3.1), given when it is written: one above the
/// channel's highest. Counts from 1 within a channel, its threads included.
pub type Pos = i64;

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
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Role {
    Manager,
    Teamlead,
    Worker,
}

impl Role {
    /// Its name, as stored and as on the wire.
    pub fn as_str(self) -> &'static str {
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

/// The one fact of others chat needs: an intent channel's project, once the intent is
/// delegated; none before, and none for an id that names no intent (no channel anybody may
/// reach). After the intent ends or is abandoned it still answers. `node` supplies it; `work`
/// answers it.
///
/// A function and not a closure, as chat.md 4 says: it holds no state, so its answer is the
/// one the records give in the view of the call.
pub type TeamOf<B> = fn(&B, &<B as Backend>::View<'_>, &IntentId) -> Result<Option<ProjectId>, Fault>;

/// A message's one recipient (chat.md section 2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Recipient {
    Human,
    /// That agent and no other, for ever.
    Agent(AgentId),
    /// The role: resolved to the agent that holds it (chat.md 2).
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

    /// The agent it names: an agent's id; none for the user or a role, which name none
    /// before they are resolved.
    pub fn agent(&self) -> Option<&AgentId> {
        match self {
            Recipient::Agent(id) => Some(id),
            Recipient::Human | Recipient::Manager | Recipient::Teamlead => None,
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

/// The recipient of a post that has a delivery: an agent or a role (chat.md 2). Facts the
/// caller has authorized and resolved; chat does not look them up.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Addressee {
    Agent(AgentId),
    Manager,
    Teamlead,
}

/// The recipient of a post that has no delivery: the user, or nobody (no @).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Quiet {
    Human,
    Nobody,
}

impl From<Addressee> for Recipient {
    fn from(a: Addressee) -> Recipient {
        match a {
            Addressee::Agent(id) => Recipient::Agent(id),
            Addressee::Manager => Recipient::Manager,
            Addressee::Teamlead => Recipient::Teamlead,
        }
    }
}

impl Quiet {
    /// As the message's one @: the user, or none.
    pub fn recipient(self) -> Option<Recipient> {
        match self {
            Quiet::Human => Some(Recipient::Human),
            Quiet::Nobody => None,
        }
    }
}

/// The structured record a system message shows (chat.md section 7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordRef {
    pub kind: String,
    pub id: String,
    /// What the text says of it as a kind and values, for the page: the service's own, kept as given.
    pub said: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    System,
}

/// A message as a reader gets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: MessageId,
    pub project: ProjectId,
    pub place: Place,
    pub author: Author,
    pub kind: Kind,
    /// Whole, or only its beginning when `long` ([`crate::Chat::full`] fetches the rest).
    pub text: String,
    pub long: bool,
    pub record: Option<RecordRef>,
    pub recipient: Option<Recipient>,
    /// The order number of a message to an agent or a role (chat.md 2): written by `post`
    /// from who wrote it, never changed. None for the user and for nobody.
    pub order_no: Option<u32>,
    pub void_requested: bool,
    pub created_at: String,
    /// Its place in its channel, given when it was written.
    pub pos: Pos,
    /// The page's draft id it was posted under (page.md P5): the page replaces the message it
    /// drew at send by the written one by it (page.md 15 item 6).
    pub draft: Option<String>,
    /// For a root in a page: its thread's replies (chat.md 4). None for a reply, and in `full`.
    pub replies: Option<Replies>,
}

impl Message {
    /// What the page folds (chat.md 3.4): a message to an agent or a role that the user did
    /// not write. What the user wrote, what is to the user and what is to nobody never is.
    pub fn between_agents(&self) -> bool {
        self.author != Author::Human && !matches!(self.recipient, None | Some(Recipient::Human))
    }
}

/// What a search reads (chat.md 10): whose texts, of which kinds and times, and from where on. A
/// kind of record is its owner's word, so the caller names it.
#[derive(Clone, Debug, Default)]
pub struct Sought {
    /// One author's alone. The user's are also the notices of `told`.
    pub by: Option<Author>,
    /// Every kind of message; else what is written in the chat, what an agent asks the user, and
    /// the notices of `told`.
    pub all: bool,
    /// The kinds of record whose notices, which workriver writes, may hold the user's words.
    pub told: Vec<String>,
    /// The kind of record whose id comes with its messages.
    pub of: Option<String>,
    /// The first and the last day or minute, as a message's time is written.
    pub since: Option<String>,
    pub until: Option<String>,
    /// Only messages of a smaller id.
    pub before: Option<MessageId>,
}

/// A message a search passes.
#[derive(Clone, Debug)]
pub struct Passed {
    pub id: MessageId,
    pub intent: Option<IntentId>,
    pub created_at: String,
    /// Its text, whole, when it is sought.
    pub text: Option<String>,
    /// What it asks the user, as stored beside that text.
    pub asks: Option<String>,
    /// Its record's id, when that is of the kind sought and the time is too.
    pub of: Option<String>,
}

/// A root's thread: how many replies it has, how many of them are not between agents, and
/// whether one of them is unread (chat.md 3.3), which is said to the user alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Replies {
    pub all: u32,
    pub shown: u32,
    pub unread: bool,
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
    /// These projects, each as [`Within::Project`]: the user's every place is the open
    /// projects' (page.md 7.2, decided by the user 2026-12-09).
    Projects(BTreeSet<ProjectId>),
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

/// A message that has an agent or a role as its recipient, as `delivery` needs it to write
/// its row in the unit of the post and when it moves it towards an agent (chat.md 4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Addressed {
    pub message: MessageId,
    pub recipient: Recipient,
    pub project: ProjectId,
    pub place: Place,
    pub author: Author,
    pub order_no: u32,
    /// The sender asked to take it back (`void_at` is set).
    pub void: bool,
}


/// Why chat refused a call. Each is the caller's to show or to correct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The place or the message is not the caller's to read or post in.
    OutOfScope,
    /// No such message here.
    NoSuchMessage,
    /// The root of a reply is not a message of the same channel.
    RootElsewhere,
    /// A reply cannot be a root: no threads within threads.
    RootIsReply,
    EmptyText,
    /// The recipient does not fit the author or the place.
    Routing(&'static str),
    /// Only the user has this (a read position, a void, the unread counts, a
    /// subscription).
    NotTheUser,
    /// The message is not an input of the user that can still be voided.
    NotVoidable,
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
            Refusal::RootElsewhere => f.write_str("the thread's root is not a message of this channel"),
            Refusal::RootIsReply => f.write_str("a reply cannot have replies"),
            Refusal::EmptyText => f.write_str("the text is empty"),
            Refusal::Routing(why) => f.write_str(why),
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
