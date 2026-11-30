//! Chat's terms (chat.md sections 1 to 5): places, who acts, recipients, turns, receipts,
//! and what a read returns. No storage in here.

use std::fmt;

use workriver_unit::{Fault, MachineId, Side};

/// A message's id: a UUIDv7, made by the machine that writes the message.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MessageId(pub String);

impl MessageId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MessageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An agent's id, stable for its whole life (data.md section 3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AgentId(pub String);

impl fmt::Display for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub type ProjectId = String;
pub type IntentId = String;

/// A position in a channel's publication order (chat.md 3.1); counts from 1 within a
/// channel, its threads included.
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
pub enum Role {
    Manager,
    Teamlead,
    Worker,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Manager => "manager",
            Role::Teamlead => "teamlead",
            Role::Worker => "worker",
        }
    }
}

/// Who acts, as `access` decided at the entry.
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
    pub fn author(&self) -> Author {
        match self {
            Who::Human => Author::Human,
            Who::Agent { id, .. } => Author::Agent(id.clone()),
            Who::System => Author::System,
        }
    }
}

/// One area of a scope. Each carries what chat cannot look up: the project of an intent's
/// channel, and the machine that orders it (the team's machine, chat.md 3.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Area {
    /// A project's channel and its threads; the page machine orders it.
    Project(ProjectId),
    /// An intent's channel and its threads.
    Intent { project: ProjectId, intent: IntentId, team: MachineId },
    /// One thread of an intent's channel: its root and the replies under it (a blind
    /// worker's whole scope, chat.md section 5).
    Thread { project: ProjectId, intent: IntentId, team: MachineId, root: MessageId },
}

impl Area {
    pub(crate) fn channel(&self) -> Channel {
        match self {
            Area::Project(p) => Channel::Project(p.clone()),
            Area::Intent { intent, .. } | Area::Thread { intent, .. } => Channel::Intent(intent.clone()),
        }
    }

    pub(crate) fn project(&self) -> &ProjectId {
        match self {
            Area::Project(p) | Area::Intent { project: p, .. } | Area::Thread { project: p, .. } => p,
        }
    }

    /// The side that orders this area's channel.
    pub(crate) fn orderer(&self) -> Side {
        match self {
            Area::Project(_) => Side::Project,
            Area::Intent { team, .. } | Area::Thread { team, .. } => Side::Machine(team.clone()),
        }
    }

    /// The channel's owner: who a message of the user without an @ goes to (chat.md 2).
    pub(crate) fn owner(&self) -> (Recipient, Side) {
        match self {
            Area::Project(_) => (Recipient::Manager, Side::Project),
            Area::Intent { team, .. } | Area::Thread { team, .. } => (Recipient::Teamlead, Side::Machine(team.clone())),
        }
    }

    /// Whether a place lies in this area.
    pub(crate) fn holds_place(&self, place: &Place) -> bool {
        if place.channel != self.channel() {
            return false;
        }
        match self {
            Area::Thread { root, .. } => place.root.as_ref() == Some(root),
            _ => true,
        }
    }

    /// Whether a message (its id and its place) lies in this area: in a thread's area, the
    /// root itself and its replies.
    pub(crate) fn holds_message(&self, id: &MessageId, place: &Place) -> bool {
        if place.channel != self.channel() {
            return false;
        }
        match self {
            Area::Thread { root, .. } => id == root || place.root.as_ref() == Some(root),
            _ => true,
        }
    }
}

/// The page machine: its number and its machine (chat.md 3.3). A number alone is not enough.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hub {
    pub n: i64,
    pub machine: MachineId,
}

/// What the caller may read and where it may post, as the database says now; `access`
/// builds it in the caller's transaction, anew at every call (chat.md section 5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub who: Who,
    pub read: Vec<Area>,
    pub post: Vec<Area>,
    /// The page machine as the database says now.
    pub hub: Hub,
}

impl Scope {
    pub(crate) fn reading(&self, place: &Place) -> Option<&Area> {
        self.read.iter().find(|a| a.holds_place(place))
    }

    pub(crate) fn posting(&self, place: &Place) -> Option<&Area> {
        self.post.iter().find(|a| a.holds_place(place))
    }

    pub(crate) fn may_read(&self, id: &MessageId, place: &Place) -> bool {
        self.read.iter().any(|a| a.holds_message(id, place))
    }

    pub(crate) fn agent(&self) -> Option<(&AgentId, Role)> {
        match &self.who {
            Who::Agent { id, role } => Some((id, *role)),
            _ => None,
        }
    }
}

/// A message's one recipient (chat.md section 2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Recipient {
    Human,
    /// That agent and no other, for ever.
    Agent(AgentId),
    /// The role: resolved to an agent when the delivery is accepted.
    Manager,
    Teamlead,
}

impl Recipient {
    /// As stored: `human`, `agent:<id>`, `manager`, `teamlead`.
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
            _ => Recipient::Agent(AgentId(code.strip_prefix("agent:").filter(|id| !id.is_empty())?.to_string())),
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
    /// The input's place in the order the user wrote inputs in (inputs.md 1.1), taken from
    /// `inputs`' counter by the caller in the same unit. Every message written for the
    /// page machine's side has one.
    pub ord: Option<i64>,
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

/// The action id of a delivery (chat.md 3.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeliveryKey {
    pub message: MessageId,
    pub recipient: Recipient,
}

/// A receipt's progress (inputs.md 1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    NotAccepted,
    Accepted,
    Confirmed,
    Unconfirmed,
}

/// A confirmed delivery's result (chat.md 3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Given to the agent; its turn is running.
    Handed,
    Answered,
    NotAnswered,
    /// The turn ended, and nothing is claimed about an answer.
    Ended,
}

/// The reason codes of a message's receipt (inputs.md 1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    // With `not_accepted`.
    NoTarget,
    AgentClosed,
    AgentRestarted,
    IntentAbandoned,
    Voided,
    NotVisible,
    // With `unconfirmed`.
    NotIssued,
    NoEcho,
    AgentGone,
    InputLost,
}

impl Reason {
    /// Whether the code goes with `unconfirmed` (else with `not_accepted`).
    pub fn is_unconfirmed(self) -> bool {
        matches!(self, Reason::NotIssued | Reason::NoEcho | Reason::AgentGone | Reason::InputLost)
    }
}

/// A delivery's receipt, the responsible side's only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub agent: AgentId,
    pub generation: u32,
    /// Bound when the delivery is confirmed, not before.
    pub turn: Option<u32>,
    pub progress: Progress,
    pub reason: Option<Reason>,
    pub outcome: Option<Outcome>,
}

/// What the runtime decided when it took a delivery up (inputs.md 1.3 step 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accept {
    Accepted,
    NotAccepted(Reason),
}

/// What the runtime confirms: the prompt was given and started the turn it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    Handed,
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
    /// Whole, or only its beginning when `long` (perf.md 3 item 4; [`crate::Chat::full`]
    /// fetches the rest).
    pub text: String,
    pub long: bool,
    pub record: Option<RecordRef>,
    pub recipient: Option<Recipient>,
    pub recipient_side: Option<Side>,
    pub ord: Option<i64>,
    pub void_requested: bool,
    pub resend_of: Option<MessageId>,
    pub created_at: String,
    /// Its place in the channel's order; none until the ordering machine placed it.
    pub pos: Option<Pos>,
    /// The responsible side's receipt, when there is one.
    pub receipt: Option<Receipt>,
}

/// One page of a place, oldest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub messages: Vec<Message>,
    /// Older messages exist before the first.
    pub more: bool,
    /// Messages of the place not yet placed by the ordering machine, shown at the end; only
    /// on the newest page (`before` none).
    pub unplaced: Vec<Message>,
    /// The page machine this page was read under; a mark-read sends it back.
    pub hub: Hub,
}

/// Unread messages for the user in one place (chat.md 3.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    pub place: Place,
    pub count: u32,
}

/// The next message to hand to an agent (chat.md section 4: `next_for`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub key: DeliveryKey,
    /// None when the agent may not read the message's place: accepting it records
    /// `not_visible`, and nothing of it reaches the agent.
    pub message: Option<Message>,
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
    /// A post without a place, and the delivery that started the turn is not known for
    /// certain: the agent names the place, which the prompt gave it.
    NoPlace,
    /// The recipient and its side do not fit the author or each other.
    Routing(&'static str),
    /// The turn given is not the author's.
    TurnOfAnother,
    /// Only the user has this (a read position, a void, the unread counts, a subscription).
    NotTheUser,
    /// The read or mark-read carries another page machine than the present one: reload.
    OtherPageMachine,
    /// The message is not an input of the user that can still be voided.
    NotVoidable,
    /// The delivery does not fit the agent, role, generation or receipt given.
    Delivery(&'static str),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::OutOfScope => f.write_str("not a place the caller may reach"),
            Refusal::NoSuchMessage => f.write_str("no such message here"),
            Refusal::RootElsewhere => f.write_str("the thread's root is not a message of this channel"),
            Refusal::RootIsReply => f.write_str("a reply cannot have replies"),
            Refusal::EmptyText => f.write_str("the text is empty"),
            Refusal::NoPlace => f.write_str("name the place: the message that started this turn is not known for certain"),
            Refusal::Routing(why) | Refusal::Delivery(why) => f.write_str(why),
            Refusal::TurnOfAnother => f.write_str("the turn is not the author's"),
            Refusal::NotTheUser => f.write_str("only the user has this"),
            Refusal::OtherPageMachine => f.write_str("read under another page machine: reload"),
            Refusal::NotVoidable => f.write_str("not an input of the user that can still be voided"),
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
