//! Chat's storage port and its change notice (code.md 4.5). The rules of the crate call this
//! and nothing else of storage; every backend implements it once (SQLite: [`crate::sqlite`]).

use workriver_unit::{Backend, Fault, Side};

use crate::model::{AgentId, Author, Channel, DeliveryKey, Kind, Message, MessageId, Place, Pos, ProjectId, Receipt, Recipient, RecordRef, Turn};

/// A channel with the project it is in: what a message stores of its place.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChannelKey {
    pub project: ProjectId,
    pub channel: Channel,
}

/// A message to write.
#[derive(Clone, Debug)]
pub struct NewMessage<'a> {
    pub channel: &'a ChannelKey,
    pub root: Option<&'a MessageId>,
    pub author: &'a Author,
    /// `(generation, turn)`, only when certain.
    pub turn: Option<(u32, u32)>,
    pub kind: Kind,
    pub text: &'a str,
    pub record: Option<&'a RecordRef>,
    pub recipient: Option<&'a Recipient>,
    pub side: Option<&'a Side>,
    pub ord: Option<i64>,
}

/// How a list shows a long text: whole up to `whole_up_to` bytes; past that its first
/// `beginning` characters and the mark that it is long.
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    pub whole_up_to: usize,
    pub beginning: usize,
}

/// A message waiting for an agent, as the hand-over order needs it (chat.md 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub id: MessageId,
    pub recipient: Recipient,
    pub channel: ChannelKey,
    /// Set for a message the page machine's side wrote (an input).
    pub ord: Option<i64>,
    /// Its place in the order its own writer gave it, when that writer orders the channel.
    pub pos: Option<Pos>,
    pub created_at: String,
}

/// The delivery a turn was bound to, with the place of its message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InTurn {
    pub key: DeliveryKey,
    pub receipt: Receipt,
    pub place: Place,
}

/// What changed in chat's records; it may say more than changed, never less.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatChanged {
    /// Messages, or their place in a channel's order.
    pub messages: bool,
    pub deliveries: bool,
    pub read_positions: bool,
}

/// Chat's port: its reads and writes, in its own terms.
pub trait ChatStore: Backend {
    /// Writes a new message, with an id and a time made here, and returns the id.
    fn put_message(&self, unit: &mut Self::Unit<'_>, m: &NewMessage<'_>) -> Result<MessageId, Fault>;

    /// Places the message last in its channel's order when this unit writes for `orderer`,
    /// the side that orders the channel; otherwise leaves it to that side and answers false.
    /// Needs: serial with every other placement in the channel.
    fn place(&self, unit: &mut Self::Unit<'_>, id: &MessageId, orderer: &Side) -> Result<bool, Fault>;

    /// When this unit writes for `orderer`, places every message of the channel it has not
    /// placed yet, in the order the user wrote inputs in, then by time and id; answers how
    /// many. Needs: as [`ChatStore::place`].
    fn place_arrived(&self, unit: &mut Self::Unit<'_>, channel: &ChannelKey, orderer: &Side) -> Result<u32, Fault>;

    /// One message, whole, with its place in the order `orderer` gave and its receipt.
    fn message(&self, view: &Self::View<'_>, id: &MessageId, orderer: Option<&Side>) -> Result<Option<Message>, Fault>;

    /// Up to `limit` placed messages of a place before `before`, newest first: the main line
    /// (`root` none), or a thread (its root and its replies). Only `orderer`'s order counts;
    /// a placement whose message is not here is left out.
    #[allow(clippy::too_many_arguments)]
    fn page(&self, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, before: Option<Pos>, limit: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// The messages of a place `orderer` has not placed yet, in the order it will place them.
    fn unplaced(&self, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// The receipt of the side the message names, never another side's.
    /// Needs: a receipt is read from the side the message names only.
    fn receipt(&self, view: &Self::View<'_>, key: &DeliveryKey) -> Result<Option<Receipt>, Fault>;

    /// Writes the receipt of `key`, new or changed. Refused in a unit that does not write
    /// for the side the message names.
    /// Needs: the receipt this unit read cannot change before it commits.
    fn put_receipt(&self, unit: &mut Self::Unit<'_>, key: &DeliveryKey, receipt: &Receipt) -> Result<(), Fault>;

    /// Whether a delivery to the agent is accepted and not yet issued.
    fn has_unissued(&self, view: &Self::View<'_>, agent: &AgentId) -> Result<bool, Fault>;

    /// The messages with no receipt that wait for the agent: those that name it, those for
    /// the manager in `managed` projects, those for the teamlead in `led` intents (each with
    /// its project).
    fn waiting(&self, view: &Self::View<'_>, agent: &AgentId, managed: &[ProjectId], led: &[ChannelKey]) -> Result<Vec<Waiting>, Fault>;

    /// The delivery that the turn is bound to, when there is one.
    fn bound_to(&self, view: &Self::View<'_>, turn: &Turn) -> Result<Option<InTurn>, Fault>;

    /// Whether the agent posted in `place` in that turn.
    fn posted_in(&self, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, turn: &Turn) -> Result<bool, Fault>;

    /// Sets the user's request to void the message.
    /// Needs: the receipt the caller found absent cannot appear before the unit commits.
    fn void(&self, unit: &mut Self::Unit<'_>, id: &MessageId) -> Result<(), Fault>;

    /// Moves the user's read position of a place up to `upto`; it never moves back.
    fn put_read(&self, unit: &mut Self::Unit<'_>, channel: &ChannelKey, root: Option<&MessageId>, upto: Pos) -> Result<(), Fault>;

    /// Per thread of the channel (none: the main line), how many messages for the user lie
    /// after the user's read position there, in `orderer`'s order. Places with none are left
    /// out.
    fn unread(&self, view: &Self::View<'_>, channel: &ChannelKey, orderer: &Side) -> Result<Vec<(Option<MessageId>, u32)>, Fault>;

    /// Calls `f` after every committed change to chat's records, made here or not.
    fn watch(&self, f: Box<dyn Fn(ChatChanged) + Send + Sync>);
}
