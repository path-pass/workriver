//! Chat's storage port and its change notice (code.md 4.5). The rules of the crate call this
//! and nothing else of storage; a backend implements it once, in the store (SQLite: the store's
//! module `chat`, code.md 4.1 rule 2).
//!
//! The module is public so that the store can implement the port. Each method takes [`Own`],
//! which only this crate can make, so no code outside it, generic code holding
//! [`crate::ChatStore`] included, can call one (code.md 4.5 item 2).

use workriver_unit::{Backend, Fault};

use crate::model::{Addressed, Author, IntentId, Kind, Message, MessageId, Passed, Pos, ProjectId, Recipient, RecordRef, Replies, Sought};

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
    pub kind: Kind,
    pub text: &'a str,
    pub record: Option<&'a RecordRef>,
    pub recipient: Option<&'a Recipient>,
    /// The order number, for a message to an agent or a role (chat.md 2).
    pub order_no: Option<u32>,
    /// The page's draft id, for the user's post (page.md P5): one message per author and draft.
    pub draft: Option<&'a str>,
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

/// Where the search for the next place with messages for the user starts: at the first of a
/// project, or after a place.
#[derive(Clone, Copy, Debug)]
pub enum MentionFrom<'a> {
    Project(&'a ProjectId),
    After(&'a MentionPlace),
}

/// What a search passes over: every channel of a project, or one channel.
#[derive(Clone, Copy, Debug)]
pub enum Over<'a> {
    Project(&'a ProjectId),
    Channel(&'a ChannelKey),
}

/// That one of chat's tables changed (code.md 4.5; services.md U21), and whether messages
/// did: it may say more than changed, never less.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatChanged {
    /// Messages.
    pub messages: bool,
}

/// Chat's port: its reads and writes, in its own terms. Only this crate names it.
pub trait Port: Backend {
    /// Writes a new message, with an id, a time and its `pos` made here, and returns the id.
    /// Its `pos` is one above the highest of its channel (chat.md 3.1). Refused (a program
    /// error) when a root is given that is not a main-line message of the same channel here.
    /// Needs: serial with every other post in the channel.
    fn put_message(&self, own: Own, unit: &mut Self::Unit<'_>, m: &NewMessage<'_>) -> Result<MessageId, Fault>;
    /// The message `author` posted under `draft`.
    /// Needs: read in the unit that would post it, no other unit posts before it commits.
    fn drafted(&self, own: Own, view: &Self::View<'_>, author: &Author, draft: &str) -> Result<Option<MessageId>, Fault>;

    /// Whether the user wrote in the thread of `root` after the message `after` of its channel.
    fn user_wrote(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, root: &MessageId, after: &MessageId) -> Result<bool, Fault>;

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

    /// The latest messages across these threads, roots included, newest first.
    fn threads(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, roots: &[MessageId], n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// For each root of the channel among `roots`, how many replies its thread has, how many of
    /// them are not between agents ([`Message::between_agents`]), and whether one to the user
    /// lies after the user's read position there; roots with none are left out. One read for
    /// the batch.
    fn replies(&self, own: Own, view: &Self::View<'_>, channel: &ChannelKey, roots: &[MessageId]) -> Result<Vec<(MessageId, Replies)>, Fault>;

    /// Up to `n` messages for the user in a place, after the user's read position there and
    /// after `after`, by `pos`.
    fn unread_rows(&self, own: Own, view: &Self::View<'_>, place: &MentionPlace, after: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault>;

    /// One message to an agent or a role, by id; none when it is not here or has no agent or
    /// role as recipient.
    fn addressed_one(&self, own: Own, view: &Self::View<'_>, id: &MessageId) -> Result<Option<Addressed>, Fault>;

    /// Sets the user's request to void the message. Delivery decides what became of it
    /// (delivery.md section 7, a take-back).
    fn void(&self, own: Own, unit: &mut Self::Unit<'_>, id: &MessageId) -> Result<(), Fault>;

    /// Moves the user's read position of a place up to `upto`; it never moves back.
    fn put_read(&self, own: Own, unit: &mut Self::Unit<'_>, channel: &ChannelKey, root: Option<&MessageId>, upto: Pos) -> Result<(), Fault>;

    /// The next place from `from` that has a message for the user, in the unread index's
    /// order.
    fn mention_place_after(&self, own: Own, view: &Self::View<'_>, from: MentionFrom<'_>) -> Result<Option<MentionPlace>, Fault>;

    /// How many messages for the user in the place lie after the user's read position there.
    /// It visits those only.
    fn unread_in(&self, own: Own, view: &Self::View<'_>, place: &MentionPlace) -> Result<u32, Fault>;

    /// Calls `f` with the messages there, the one with the largest id first, until it gives false.
    /// What is elsewhere never reaches it. A text, and what goes with it, is read only when sought.
    fn pass(&self, own: Own, view: &Self::View<'_>, over: Over<'_>, sought: &Sought, f: &mut dyn FnMut(Passed) -> Result<bool, Fault>) -> Result<(), Fault>;

    /// Calls `f` after every committed change to chat's records, made here or not.
    fn watch(&self, own: Own, f: Box<dyn Fn(ChatChanged) + Send + Sync>);
}
