//! Chat's storage port and its change notice (code.md 4.5). The rules of the crate call this
//! and nothing else of storage; every backend implements it once, inside this crate (SQLite:
//! [`crate::sqlite`]).
//!
//! The module is private: outside the crate the port is the bound [`crate::ChatStore`] and
//! nothing more. Each method takes [`Own`], which only this crate can make, so not even
//! generic code holding that bound can call one (code.md 4.5 item 2).

use workriver_unit::{Backend, Fault, Side};

use crate::model::{AgentId, Author, DeliveryKey, IntentId, Kind, Message, MessageId, Ord, Pos, ProjectId, Receipt, Recipient, RecordRef, Turn};

/// The witness of a call from inside chat.
#[derive(Clone, Copy)]
pub struct Own(pub(super) ());

/// A channel with the project it is in, as a message stores its place.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChannelKey {
    pub project: ProjectId,
    pub intent: Option<IntentId>,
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
    pub ord: Option<Ord>,
    pub resend_of: Option<&'a MessageId>,
}

/// A message with every order row it has: its place, by the side that gave it.
pub type WithOrders = (Message, Vec<(Side, Pos)>);

/// How a list reads a long text: whole up to `whole_up_to` bytes; past that its first
/// `prefix` bytes, marked long (the rules cut it to characters and lines).
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    pub whole_up_to: usize,
    pub prefix: usize,
}

/// Where a read of the unplaced tail starts, newest first: at its newest, after a message of
/// the tail with an `ord`, or after one without.
#[derive(Clone, Debug)]
pub enum TailFrom<'a> {
    Newest,
    Ord { ord: Ord, created_at: &'a str, id: &'a MessageId },
    Rest { created_at: &'a str, id: &'a MessageId },
}

/// The messages a recipient code waits on: all those with that code, or only those of one
/// project or one intent (a role's).
#[derive(Clone, Debug)]
pub struct Addressed {
    pub recipient: Recipient,
    pub project: Option<ProjectId>,
    pub intent: Option<IntentId>,
    /// The side that answers for the code now, when that is a rule ([`answering`]): only the
    /// messages that name it wait here.
    pub side: Option<Side>,
}

/// A recipient code with the side that answers for it now, if any.
pub type Code = (Recipient, Option<Side>);

/// The side that answers for a code now: the page machine's for the manager, the intent's team
/// machine (its channel's orderer) for a teamlead; none fixed for an agent named by id. A
/// message that names another side is that side's to hand over (chat.md 3.2), not this one's.
pub fn answering(recipient: &Recipient, orderer: Option<&Side>) -> Option<Side> {
    match recipient {
        Recipient::Manager => Some(Side::Project),
        Recipient::Teamlead => orderer.cloned(),
        Recipient::Agent(_) | Recipient::Human => None,
    }
}

impl Addressed {
    /// Whether the channel is within this code's reach (a role's: its scope's rule).
    pub fn covers(&self, c: &ChannelKey) -> bool {
        self.project.as_ref().is_none_or(|p| *p == c.project) && self.intent.as_ref().is_none_or(|i| c.intent.as_ref() == Some(i))
    }
}

/// A message waiting for an agent or a side, as the hand-over order needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub id: MessageId,
    pub recipient: Recipient,
    pub channel: ChannelKey,
    /// Set exactly for a message written in P.
    pub ord: Option<Ord>,
    pub created_at: String,
}

/// What is bound to a turn: nothing, one delivery, or (rows written around chat's rules)
/// more than one, which is not certain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bound {
    Nothing,
    One(InTurn),
    Several,
}

/// The delivery a turn is bound to, with the place of its message when it is here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InTurn {
    pub key: DeliveryKey,
    pub receipt: Receipt,
    pub place: Option<(ChannelKey, Option<MessageId>)>,
}

/// A place that has placed messages for the user, and the side whose order holds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionPlace {
    pub channel: ChannelKey,
    pub root: Option<MessageId>,
    pub orderer: Side,
}

/// What changed in chat's records; it may say more than changed, never less.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatChanged {
    /// Messages, or their place in a channel's order.
    pub messages: bool,
    pub deliveries: bool,
    pub read_positions: bool,
}

impl ChatChanged {
    pub(crate) fn any(self) -> bool {
        self.messages || self.deliveries || self.read_positions
    }

    pub(crate) fn with(self, o: ChatChanged) -> ChatChanged {
        ChatChanged { messages: self.messages || o.messages, deliveries: self.deliveries || o.deliveries, read_positions: self.read_positions || o.read_positions }
    }
}

/// Chat's port: its reads and writes, in its own terms. Only this crate names it.
pub trait Port: Backend {
    /// Writes a new message, with an id and a time made here, and returns the id. Refused
    /// (a program error) when the `ord` does not go with the unit's side: a unit of the page
    /// machine's side writes a message with an `ord`, a machine's unit one without; and when
    /// a root is given that is not a main-line message of the same channel here.
    fn put_message(&self, own: Own, unit: &mut Self::Unit<'_>, m: &NewMessage<'_>) -> Result<MessageId, Fault>;

    /// Places the message last in its channel's order when this unit writes for `orderer`,
    /// the side that orders the channel; otherwise leaves it to that side and answers false.
    /// The order row says whether the message's recipient is the user (`at_human`).
    /// Needs: serial with every other placement in the channel.
    fn place(&self, own: Own, unit: &mut Self::Unit<'_>, id: &MessageId, orderer: &Side) -> Result<bool, Fault>;

    /// The next channel after `after` (none: the first) that has a message: of the project
    /// channels when `intents` is false, of the intent channels when true.
    fn channel_after(&self, own: Own, view: &Self::View<'_>, intents: bool, after: Option<&ChannelKey>) -> Result<Option<ChannelKey>, Fault>;

    /// When this unit writes for `orderer`, places at most `limit` messages of the channel
    /// that another stream wrote and it has not placed yet: in `ord` order (those without
    /// one first, by time and id); answers how many. Needs: as [`Port::place`].
    fn place_arrived(&self, own: Own, unit: &mut Self::Unit<'_>, channel: &ChannelKey, orderer: &Side, limit: u32) -> Result<u32, Fault>;

    /// One message, whole, with its place in the order `orderer` gave and its receipt.
    fn message(&self, own: Own, view: &Self::View<'_>, id: &MessageId, orderer: Option<&Side>) -> Result<Option<Message>, Fault>;

    /// The messages here among `ids`, each read as a list reads a text (`cut`), with the
    /// receipt of the side it names and every order row it has, by the side that wrote it
    /// (the rules keep the one of the channel's orderer, which `team_of` says). One read for
    /// the whole batch; in no particular order.
    fn messages_in(&self, own: Own, view: &Self::View<'_>, ids: &[MessageId], cut: Cut) -> Result<Vec<WithOrders>, Fault>;

    /// Up to `n` placed messages of a place at or below `upto`, newest first: the main line
    /// (`root` none), or a thread (its root, which must be a main-line message, and its
    /// replies). Only `orderer`'s order counts; a placement whose message is not here is left
    /// out.
    #[allow(clippy::too_many_arguments)]
    fn placed(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, upto: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// The highest `pos` `orderer` has given in the channel, or 0.
    fn top(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, orderer: &Side) -> Result<Pos, Fault>;

    /// Up to `n` messages of a place that another stream wrote and `orderer` had not placed
    /// at or below `boundary`, newest first in the order it places them, from `from`. A
    /// message placed since (above `boundary`) is still read here, with its `pos`, so a reader
    /// paging back from before that placement neither misses nor repeats it.
    #[allow(clippy::too_many_arguments)]
    fn tail(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, boundary: Pos, from: &TailFrom<'_>, n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// The receipt of the side the message names, never another side's.
    /// Needs: a receipt is read from the side the message names only.
    fn receipt(&self, own: Own, view: &Self::View<'_>, key: &DeliveryKey) -> Result<Option<Receipt>, Fault>;

    /// The receipt of `key` that this unit's side wrote, found also when the message is no
    /// longer here; none when the message is here and names another side. With it, whether
    /// the message is here.
    fn held(&self, own: Own, unit: &Self::Unit<'_>, key: &DeliveryKey) -> Result<Option<(Receipt, bool)>, Fault>;

    /// Writes the receipt of `key` in this unit's side: a new one only for a message here
    /// that names this side; a change only to this side's row.
    /// Needs: the receipt this unit read cannot change before it commits.
    fn put_receipt(&self, own: Own, unit: &mut Self::Unit<'_>, key: &DeliveryKey, receipt: &Receipt) -> Result<(), Fault>;

    /// Whether a delivery to the agent is in progress: a receipt of the side its message
    /// names, or one whose message left P (it holds the agent until it is ended).
    /// Needs: serial with every other acceptance for the same agent, so that two units
    /// cannot both find none and both accept.
    fn busy(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<bool, Fault>;

    /// The waiting message (no receipt) of `who` written in P with the lowest `ord`.
    fn first_input(&self, own: Own, view: &Self::View<'_>, who: &Addressed) -> Result<Option<Waiting>, Fault>;

    /// The channels where `who` has messages written in a machine stream (within its project
    /// and its intent, when it has them).
    fn spoken_channels(&self, own: Own, view: &Self::View<'_>, who: &Addressed) -> Result<Vec<ChannelKey>, Fault>;

    /// The first waiting message written in a machine stream for one of `codes` in the
    /// channel: of those `orderer` placed, the first by the `pos` it gave them; when it placed
    /// none that waits, or the channel has no orderer now (`orderer` none), the first by time
    /// and id. Its cost does not grow with what was handed over before: the
    /// backend may start where [`Port::settle`] found everything settled.
    fn head(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, orderer: Option<&Side>, codes: &[Code]) -> Result<Option<Waiting>, Fault>;

    /// After this unit inserted a receipt of a message in `channel` (`orderer`: the side that
    /// orders it now, if any): notes, for each of `codes`, how far the code's machine-stream
    /// messages there are settled (each with the receipt of the side it names, whichever unit
    /// asks), so that [`Port::head`] starts there. What it
    /// notes is derived from chat's records and decides nothing: whether a message waits is
    /// its receipt's alone. A backend whose `head` keeps within its bound without it does
    /// nothing here; the rules never read its answer.
    /// Needs: the same unit as the receipt's insert; a backend that keeps what it notes
    /// forgets it when a stream's whole content replaces a copy (the store's derived tables).
    fn settle(&self, own: Own, unit: &mut Self::Unit<'_>, channel: &ChannelKey, orderer: Option<&Side>, codes: &[Code]) -> Result<(), Fault>;

    /// Up to `limit` messages written in P that name `side` and have no receipt, by `ord`,
    /// after `after`.
    fn inputs_for(&self, own: Own, view: &Self::View<'_>, side: &Side, after: Option<Ord>, limit: u32) -> Result<Vec<Waiting>, Fault>;

    /// The receipts in progress that `side` wrote, with whether their message is here.
    fn in_progress(&self, own: Own, view: &Self::View<'_>, side: &Side) -> Result<Vec<(DeliveryKey, Receipt, bool)>, Fault>;

    /// What the turn is bound to, from the receipts of the side each one's message names (or
    /// whose message left P) alone.
    /// Needs: serial with every other binding of the turn (a confirmation, a turn's end).
    fn bound_to(&self, own: Own, view: &Self::View<'_>, turn: &Turn) -> Result<Bound, Fault>;

    /// Whether the agent posted in the place in that turn.
    fn posted_in(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, turn: &Turn) -> Result<bool, Fault>;

    /// Whether a message re-sends `id`.
    /// Needs: serial with every other resend of the same message.
    fn resent(&self, own: Own, view: &Self::View<'_>, id: &MessageId) -> Result<bool, Fault>;

    /// Sets the user's request to void the message.
    /// Needs: the receipt the caller found absent cannot appear before the unit commits.
    fn void(&self, own: Own, unit: &mut Self::Unit<'_>, id: &MessageId) -> Result<(), Fault>;

    /// Moves the user's read position of a place up to `upto`; it never moves back.
    fn put_read(&self, own: Own, unit: &mut Self::Unit<'_>, channel: &ChannelKey, root: Option<&MessageId>, upto: Pos) -> Result<(), Fault>;

    /// The next place after `after` (none: the first) that has a placed message for the user,
    /// with the side that placed it.
    fn mention_place_after(&self, own: Own, view: &Self::View<'_>, after: Option<&MentionPlace>) -> Result<Option<MentionPlace>, Fault>;

    /// How many messages for the user in the place lie after the user's read position there.
    /// It visits those only.
    fn unread_in(&self, own: Own, view: &Self::View<'_>, place: &MentionPlace) -> Result<u32, Fault>;

    /// Calls `f` after every committed change to chat's records, made here or not.
    fn watch(&self, own: Own, f: Box<dyn Fn(ChatChanged) + Send + Sync>);
}
