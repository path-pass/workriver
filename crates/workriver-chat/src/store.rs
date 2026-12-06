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

/// How a list reads a long text: whole up to `whole_up_to` bytes; past that its first
/// `prefix` bytes, marked long (the rules cut it to characters and lines).
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    pub whole_up_to: usize,
    pub prefix: usize,
}

/// A place that has messages for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionPlace {
    pub channel: ChannelKey,
    pub root: Option<MessageId>,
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
    /// Messages.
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
    /// Writes a new message, with an id, a time and its `pos` made here, and returns the id.
    /// Its `pos` is one above the highest of its channel (chat.md 3.1). Refused (a program
    /// error) when the `ord` does not go with the unit's side: a unit of the page machine's
    /// side writes a message with an `ord`, a machine's unit one without; and when a root is
    /// given that is not a main-line message of the same channel here.
    /// Needs: serial with every other post in the channel.
    fn put_message(&self, own: Own, unit: &mut Self::Unit<'_>, m: &NewMessage<'_>) -> Result<MessageId, Fault>;

    /// One message, whole.
    fn message(&self, own: Own, view: &Self::View<'_>, id: &MessageId) -> Result<Option<Message>, Fault>;

    /// The messages here among `ids`, each read as a list reads a text (`cut`). One read for
    /// the whole batch; in no particular order.
    fn messages_in(&self, own: Own, view: &Self::View<'_>, ids: &[MessageId], cut: Cut) -> Result<Vec<Message>, Fault>;

    /// Up to `n` messages of a place at or below `upto`, newest first: the main line (`root`
    /// none), or a thread (its root, which must be a main-line message, and its replies).
    #[allow(clippy::too_many_arguments)]
    fn back(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, upto: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// Up to `n` messages of a place after `after`, oldest first, as [`Port::back`] reads
    /// them the other way.
    #[allow(clippy::too_many_arguments)]
    fn forward(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: Option<&MessageId>, after: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// For each root of the channel among `roots`, how many replies its thread has; roots
    /// with none are left out. One read for the batch.
    fn replies(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, roots: &[MessageId]) -> Result<Vec<(MessageId, u32)>, Fault>;

    /// Up to `n` messages for the user in a place, after the user's read position there and
    /// after `after`, by `pos`.
    fn unread_rows(&self, own: Own, view: &Self::View<'_>, place: &MentionPlace, after: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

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

    /// The next place from `from` that has a message for the user, in the unread index's
    /// order.
    fn mention_place_after(&self, own: Own, view: &Self::View<'_>, from: MentionFrom<'_>) -> Result<Option<MentionPlace>, Fault>;

    /// How many messages for the user in the place lie after the user's read position there.
    /// It visits those only.
    fn unread_in(&self, own: Own, view: &Self::View<'_>, place: &MentionPlace) -> Result<u32, Fault>;

    /// Calls `f` after every committed change to chat's records, made here or not.
    fn watch(&self, own: Own, f: Box<dyn Fn(ChatChanged) + Send + Sync>);
}
