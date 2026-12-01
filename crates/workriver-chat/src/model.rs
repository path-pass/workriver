//! Chat's terms (chat.md sections 1 to 5): places, who acts, recipients, turns, receipts,
//! and what a read returns. No storage in here.

use std::fmt;

pub use workriver_unit::{AgentId, IntentId, MachineId, MessageId, ProjectId};
use workriver_unit::{Backend, Fault, Side};

/// A position in a channel's publication order (chat.md 3.1); counts from 1 within a
/// channel, its threads included.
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

/// The page machine: its number and its machine (chat.md 3.3). A number alone is not enough.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hub {
    pub n: i64,
    pub machine: MachineId,
}

/// Who acts, what it may read and where it may post, as the database says now; and the page
/// machine now. `access` builds it, anew at every call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub who: Who,
    pub read: Places,
    pub post: Places,
    pub hub: Hub,
}

impl Scope {
    pub(crate) fn agent(&self) -> Option<(&AgentId, Role)> {
        match &self.who {
            Who::Agent { id, role } => Some((id, *role)),
            _ => None,
        }
    }
}

/// The one fact of others chat needs: an intent channel's project and its team's machine
/// (the channel's ordering machine). None only before the first delegation; after the intent
/// ends or is abandoned it still answers. `node` supplies it; `work` answers it.
///
/// A function and not a closure, as chat.md 4 says: it holds no state, so its answer is the
/// one the records give in the view of the call. A generic `work` function is passed with its
/// backend named (`team_of::<Sqlite>`).
pub type TeamOf<B> = fn(&B, &<B as Backend>::View<'_>, &IntentId) -> Result<Option<(ProjectId, MachineId)>, Fault>;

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
    pub(crate) fn code(&self) -> String {
        match self {
            Recipient::Human => "human".into(),
            Recipient::Agent(id) => format!("agent:{id}"),
            Recipient::Manager => "manager".into(),
            Recipient::Teamlead => "teamlead".into(),
        }
    }

    pub(crate) fn from_code(code: &str) -> Option<Recipient> {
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
    pub(crate) fn is_unconfirmed(self) -> bool {
        matches!(self, Reason::NotIssued | Reason::NoEcho | Reason::AgentGone | Reason::InputLost)
    }

    /// A refusal for which the side found nobody to accept for (chat.md 3.2).
    pub(crate) fn names_no_agent(self) -> bool {
        matches!(self, Reason::NoTarget | Reason::IntentAbandoned | Reason::Voided)
    }
}

/// A delivery's receipt, the responsible side's only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    /// The agent and generation it was accepted for; none only in a refusal for which the
    /// side found no agent.
    pub target: Option<(AgentId, u32)>,
    /// Bound when the delivery is confirmed, not before.
    pub turn: Option<u32>,
    pub progress: Progress,
    pub reason: Option<Reason>,
    pub outcome: Option<Outcome>,
}

impl Receipt {
    /// `accepted`, or `unconfirmed` with no reason (chat.md 3.2).
    pub(crate) fn in_progress(&self) -> bool {
        self.progress == Progress::Accepted || (self.progress == Progress::Unconfirmed && self.reason.is_none())
    }
}

/// Whether messages written in P may be taken up: "project state is current", as `node`
/// hands it out (inputs.md 1.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inputs {
    Open,
    Held,
}

/// The agent a delivery is accepted for: its scope as built now, and its generation.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    pub scope: &'a Scope,
    pub generation: u32,
}

/// What the runtime decided when it took a delivery up (inputs.md 1.3 step 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accept {
    Accepted,
    NotAccepted(Reason),
}

/// What `accept` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Newly accepted: the only answer the runtime prompts on.
    Accepted,
    /// Newly refused; chat's own checks (voided, not_visible) come first.
    NotAccepted(Reason),
    /// The receipt that was there, unchanged. Never prompted on.
    Already(Receipt),
    /// Nothing written: the agent has a delivery in progress, or inputs are held.
    Later,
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
    /// Whole, or only its beginning when `long` ([`crate::Chat::full`] fetches the rest).
    pub text: String,
    pub long: bool,
    pub record: Option<RecordRef>,
    pub recipient: Option<Recipient>,
    pub recipient_side: Option<Side>,
    /// Set exactly for a message written in P.
    pub ord: Option<Ord>,
    pub void_requested: bool,
    pub resend_of: Option<MessageId>,
    pub created_at: String,
    /// Its place in the channel's order; none while it is unplaced.
    pub pos: Option<Pos>,
    /// The responsible side's receipt, when there is one.
    pub receipt: Option<Receipt>,
}

/// Where the next older page starts; opaque, from the page before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor(pub(crate) Mark);

/// Reading back from the newest goes through the unplaced tail first, newest first (its
/// messages with an `ord`, then those without), then the placed messages by `pos`. A cursor in
/// the tail keeps `top`, the highest `pos` placed when the reading began: what is placed
/// later stays in the tail of that reading, and the placed messages after it start below
/// `top`, so nothing is shown twice or missed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    TailOrd { ord: Ord, created_at: String, id: MessageId, top: Pos },
    TailRest { created_at: String, id: MessageId, top: Pos },
    Placed(Pos),
}

/// One page of a place, oldest first. An unplaced message has no `pos`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub messages: Vec<Message>,
    /// Where the older page starts; none when nothing older remains.
    pub older: Option<Cursor>,
    /// The page machine this page was read under; a mark-read sends it back.
    pub hub: Hub,
}

/// Unread messages for the user in one place (chat.md 3.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    pub place: Place,
    pub count: u32,
}

/// A message that waits for an agent or a side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub key: DeliveryKey,
    /// The message was written in P; `ord` is then its order.
    pub input: bool,
    pub ord: Option<Ord>,
    /// None when the agent may not read the message's place now: accepting it records
    /// `not_visible`, and nothing of it reaches the agent.
    pub message: Option<Message>,
}

/// A delivery in progress on a side, found again after a restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InProgress {
    pub key: DeliveryKey,
    pub receipt: Receipt,
    /// False when the message left P: that receipt is ended `input_lost`.
    pub message_here: bool,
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
    /// The recipient and its side do not fit the author, the place or each other.
    Routing(&'static str),
    /// The turn given is not the author's.
    TurnOfAnother,
    /// Only the user has this (a read position, a void, a resend, the unread counts, a
    /// subscription).
    NotTheUser,
    /// The read or mark-read carries another page machine than the present one: reload.
    OtherPageMachine,
    /// The message is not an input of the user that can still be voided.
    NotVoidable,
    /// The message may not be resent (chat.md 4, `resend`).
    NotResendable(&'static str),
    /// The delivery does not fit the agent, role, generation, receipt or reason given.
    Delivery(&'static str),
    /// More ids than one read takes.
    TooMany,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::OutOfScope => f.write_str("not a place the caller may reach"),
            Refusal::NoSuchMessage => f.write_str("no such message here"),
            Refusal::RootElsewhere => f.write_str("the thread's root is not a message of this channel"),
            Refusal::RootIsReply => f.write_str("a reply cannot have replies"),
            Refusal::EmptyText => f.write_str("the text is empty"),
            Refusal::Routing(why) | Refusal::Delivery(why) | Refusal::NotResendable(why) => f.write_str(why),
            Refusal::TurnOfAnother => f.write_str("the turn is not the author's"),
            Refusal::NotTheUser => f.write_str("only the user has this"),
            Refusal::OtherPageMachine => f.write_str("read under another page machine: reload"),
            Refusal::NotVoidable => f.write_str("not an input of the user that can still be voided"),
            Refusal::TooMany => f.write_str("more ids than one read takes"),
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
