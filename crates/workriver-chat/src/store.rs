//! Chat's storage port and its change notice (code.md 4.5). The rules of the crate call this
//! and nothing else of storage; every backend implements it once, inside this crate (SQLite:
//! [`crate::sqlite`]).
//!
//! The module is private: outside the crate the port is the bound [`crate::ChatStore`] and
//! nothing more. Each method takes [`Own`], which only this crate can make, so not even
//! generic code holding that bound can call one (code.md 4.5 item 2).

use workriver_unit::{Backend, Fault, Side, Where};

use crate::model::{Addressed, Author, IntentId, Kind, Message, MessageId, Ord, Pos, ProjectId, Recipient, RecordRef, Seen, Source, Turn};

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
    /// The order number, for a message to an agent or a role (chat.md 2).
    pub order_no: Option<u32>,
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

/// Where a message came to this copy: its place in the order of arrival here (SQLite: the
/// local rowid of `message`), and the message, which names it (page.md 21.2 rule 4: a position
/// names its row, and one whose row is gone is refused).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    pub at: i64,
    pub id: MessageId,
}

/// A message's place in the unplaced tail's order: those without an `ord` first, by time and
/// id; then those with one, by `ord`, time and id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TailKey {
    Rest { created_at: String, id: MessageId },
    Ord { ord: Ord, created_at: String, id: MessageId },
}

impl TailKey {
    /// The key of a message in the tail.
    pub fn of(m: &Message) -> TailKey {
        match m.ord {
            Some(ord) => TailKey::Ord { ord, created_at: m.created_at.clone(), id: m.id.clone() },
            None => TailKey::Rest { created_at: m.created_at.clone(), id: m.id.clone() },
        }
    }

    /// Whether `self` comes after `o` in the tail's order.
    pub fn after(&self, o: &TailKey) -> bool {
        match (self, o) {
            (TailKey::Ord { .. }, TailKey::Rest { .. }) => true,
            (TailKey::Rest { .. }, TailKey::Ord { .. }) => false,
            (TailKey::Rest { created_at: a, id: x }, TailKey::Rest { created_at: b, id: y }) => (a, x.as_str()) > (b, y.as_str()),
            (TailKey::Ord { ord: p, created_at: a, id: x }, TailKey::Ord { ord: q, created_at: b, id: y }) => (p, a, x.as_str()) > (q, b, y.as_str()),
        }
    }
}

/// A place that has placed messages for the user, and the side whose order holds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionPlace {
    pub channel: ChannelKey,
    pub root: Option<MessageId>,
    pub orderer: Side,
}

/// Where the search for the next place with messages for the user starts: at the first,
/// at the first of a project, or after a place.
#[derive(Clone, Copy, Debug)]
pub enum MentionFrom<'a> {
    Start,
    Project(&'a ProjectId),
    After(&'a MentionPlace),
}

/// What changed in chat's records, and where (code.md 4.5, "Notices that say where"); it may
/// say more than changed, never less.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatChanged {
    /// Messages, or their place in a channel's order.
    pub messages: bool,
    pub read_positions: bool,
    pub places: Where,
}

impl ChatChanged {
    pub(crate) fn any(&self) -> bool {
        self.messages || self.read_positions
    }

    /// Both, joined: the kinds by "or", the places by union.
    pub(crate) fn with(mut self, o: ChatChanged) -> ChatChanged {
        self.messages |= o.messages;
        self.read_positions |= o.read_positions;
        self.places.join(o.places);
        self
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

    /// One message, whole, with its place in the order `orderer` gave.
    fn message(&self, own: Own, view: &Self::View<'_>, id: &MessageId, orderer: Option<&Side>) -> Result<Option<Message>, Fault>;

    /// The messages here among `ids`, each read as a list reads a text (`cut`), with every
    /// order row it has, by the side that wrote it
    /// (the rules keep the one of the channel's orderer, which `team_of` says). One read for
    /// the whole batch; in no particular order.
    fn messages_in(&self, own: Own, view: &Self::View<'_>, ids: &[MessageId], cut: Cut) -> Result<Vec<WithOrders>, Fault>;

    /// Up to `n` placed messages of a place at or below `upto`, newest first: the main line
    /// (`root` none), or a thread (its root, which must be a main-line message, and its
    /// replies). Only `orderer`'s order counts; a placement whose message is not here is left
    /// out.
    #[allow(clippy::too_many_arguments)]
    fn placed(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, upto: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// Up to `n` placed messages of a place after `after`, oldest first, as [`Port::placed`]
    /// reads them the other way.
    #[allow(clippy::too_many_arguments)]
    fn placed_after(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, after: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// Up to `n` messages of a place that another stream wrote and `orderer` has not placed,
    /// after `from` (none: from the first) in the tail's order, oldest first.
    #[allow(clippy::too_many_arguments)]
    fn tail_after(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, from: Option<&TailKey>, n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// Up to `n` messages of a place that came to this copy after `after` (0: from the
    /// first), in the order they came, each with its arrival: those `orderer` has not placed
    /// (another stream wrote them), and those it placed at or below `upto`; not those it placed
    /// above `upto`.
    #[allow(clippy::too_many_arguments)]
    fn arrived_after(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, upto: Pos, after: i64, n: u32, cut: Cut) -> Result<Vec<(Message, i64)>, Fault>;

    /// The message of a place that came to this copy last; none when the place has none.
    fn last_arrival(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>) -> Result<Option<Arrival>, Fault>;

    /// Where the message came to this copy; none when it is not here.
    fn arrival_of(&self, own: Own, view: &Self::View<'_>, id: &MessageId) -> Result<Option<i64>, Fault>;

    /// Brings the backend's record of what is not placed up to every message and order row
    /// that came to this copy, in the caller's unit; what came since it last looked costs, not
    /// the history. A read is right without it, and slower by what it has not looked at.
    fn note(&self, own: Own, unit: &mut Self::Unit<'_>) -> Result<(), Fault>;

    /// For each root of the channel among `roots`, how many replies of its thread `orderer`
    /// placed whose message is here; roots with none are left out. One read for the batch.
    fn replies(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, roots: &[MessageId], orderer: &Side) -> Result<Vec<(MessageId, u32)>, Fault>;

    /// Up to `n` messages for the user in a place, after the user's read position there and
    /// after `after`, by `pos`, each with its `pos`; a row whose message is not here is left
    /// out.
    fn unread_rows(&self, own: Own, view: &Self::View<'_>, place: &MentionPlace, after: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// Whether the user's message `id` is at `pos` in the place, for the user, and here.
    fn unread_at(&self, own: Own, view: &Self::View<'_>, place: &MentionPlace, pos: Pos, id: &MessageId) -> Result<bool, Fault>;

    /// The highest `pos` `orderer` has given in the channel, or 0.
    fn top(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, orderer: &Side) -> Result<Pos, Fault>;

    /// Up to `n` messages of a place that another stream wrote and `orderer` had not placed
    /// at or below `boundary`, newest first in the order it places them, from `from`. A
    /// message placed since (above `boundary`) is still read here, with its `pos`, so a reader
    /// paging back from before that placement neither misses nor repeats it.
    #[allow(clippy::too_many_arguments)]
    fn tail(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, boundary: Pos, from: &TailFrom<'_>, n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// Up to `limit` messages that name `side` (their `recipient_side`) and have an agent or a
    /// role as recipient, of `source`, after `from`, in the order they came to this side: those
    /// written in P by `ord`, those of a machine stream by the backend's order of arrival.
    fn addressed(&self, own: Own, view: &Self::View<'_>, side: &Side, source: Source, from: Option<Seen>, limit: u32) -> Result<Vec<Addressed>, Fault>;

    /// One message as [`Port::addressed`] gives it, by id; none when it is not here or has no
    /// agent or role as recipient.
    fn addressed_one(&self, own: Own, view: &Self::View<'_>, id: &MessageId) -> Result<Option<Addressed>, Fault>;

    /// Up to `limit` messages that name `side`, with an agent or a role as recipient, whose
    /// take-back was asked, by id after `after`.
    fn voided(&self, own: Own, view: &Self::View<'_>, side: &Side, after: Option<&MessageId>, limit: u32) -> Result<Vec<Addressed>, Fault>;

    /// Whether the agent posted in the place in that turn.
    fn posted_in(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, turn: &Turn) -> Result<bool, Fault>;

    /// Whether a message re-sends `id`.
    /// Needs: serial with every other resend of the same message.
    fn resent(&self, own: Own, view: &Self::View<'_>, id: &MessageId) -> Result<bool, Fault>;

    /// Sets the user's request to void the message. The side that keeps its delivery decides
    /// what became of it (delivery.md 4.2).
    fn void(&self, own: Own, unit: &mut Self::Unit<'_>, id: &MessageId) -> Result<(), Fault>;

    /// Moves the user's read position of a place up to `upto`; it never moves back.
    fn put_read(&self, own: Own, unit: &mut Self::Unit<'_>, channel: &ChannelKey, root: Option<&MessageId>, upto: Pos) -> Result<(), Fault>;

    /// The next place from `from` that has a placed message for the user, with the side that
    /// placed it, in the mention index's order.
    fn mention_place_after(&self, own: Own, view: &Self::View<'_>, from: MentionFrom<'_>) -> Result<Option<MentionPlace>, Fault>;

    /// How many messages for the user in the place lie after the user's read position there.
    /// It visits those only.
    fn unread_in(&self, own: Own, view: &Self::View<'_>, place: &MentionPlace) -> Result<u32, Fault>;

    /// Calls `f` after every committed change to chat's records, made here or not.
    fn watch(&self, own: Own, f: Box<dyn Fn(ChatChanged) + Send + Sync>);
}
