//! Chat of the next model (docs/design/next/chat.md): channels and threads, messages with
//! at most one @ and the order number of one to an agent, publication order, the user's read
//! position, and what `delivery` needs of a message (it keeps every delivery's state itself,
//! delivery.md).
//!
//! The crate knows no task, agent, intent or page. What it cannot look up reaches it as
//! arguments: [`Scope`] (who acts, what it may read and where it may post, as rules),
//! the recipient ([`Addressee`] for a post that has a delivery, [`Quiet`] for one that has
//! none), the author's turn, [`TeamOf`] (an intent channel's project) and [`Deliver`] (what
//! writes a post's delivery, in the unit of the post), given once to [`Chat::new`]. A
//! [`Reader`] has no `Deliver` and cannot post. A message gets its
//! `pos` in the unit that posts it (chat.md 3.1); every read, cursor and unread count counts
//! in `pos`. Its rules are generic over the backend and see only chat's port, which nothing
//! outside the crate can call: outside, [`ChatStore`] is a bound, and each port method takes a
//! witness only this crate makes.
//!
//! ```compile_fail,E0277
//! // A generic caller holding the bound cannot make the witness a port method takes.
//! fn around<B: workriver_chat::ChatStore>(b: &B) {
//!     b.watch(Default::default(), Box::new(|_| {}));
//! }
//! ```
//!
//! The port is implemented for the SQLite backend in the store, with every other port
//! (code.md 4.1 rule 2), which receives the witness and never makes one. State it owns: its
//! two tables.

#![deny(unused_must_use)]

pub mod store;

mod model;
mod text;
mod words;

use std::collections::BTreeSet;
use std::sync::Arc;

use workriver_unit::{Fault, FaultKind};

pub use model::*;
pub use store::ChatChanged;
pub use text::{beginning, clean, one_line, shows_nothing};
pub use words::Words;

/// Calls `f` after every committed change to chat's records, outside the unit: `node`
/// connects the other owners' reactions to it once, as to every owner's notice (code.md 4.5).
pub fn watch<B: ChatStore>(b: &B, f: Box<dyn Fn(ChatChanged) + Send + Sync>) {
    b.watch(OWN, f)
}

use store::{ChannelKey, Cut, MentionFrom, MentionPlace, NewMessage, Over, Own, Port};

/// Chat's storage port, as a bound: every backend that implements the port, inside this crate,
/// has it. Its methods are not reachable through it.
pub trait ChatStore: Port {}

impl<B: Port> ChatStore for B {}

/// The most messages one read returns (perf.md 3 item 1: pages of 50; no call reads a whole
/// channel).
pub const MOST_PER_PAGE: u32 = 200;

const OWN: Own = Own(());

const CUT: Cut = Cut { whole_up_to: text::LONG, prefix: text::PREFIX_BYTES };

/// What writes the delivery of a post to an agent or a role, called by chat in the unit of
/// the post with the chat it is called from (chat.md 4). It may hold state; it may post (a
/// notice to the sender), which calls it again.
pub struct Deliver<B: ChatStore>(Arc<DeliverFn<B>>);

type DeliverFn<B> = dyn Fn(&Chat<B>, &mut <B as workriver_unit::Backend>::Unit<'_>, &Addressed) -> Result<()> + Send + Sync;

impl<B: ChatStore> Deliver<B> {
    pub fn new(f: impl Fn(&Chat<B>, &mut B::Unit<'_>, &Addressed) -> Result<()> + Send + Sync + 'static) -> Deliver<B> {
        Deliver(Arc::new(f))
    }
}

/// A chat that only reads: it has no [`Deliver`], so it has no way to post.
pub struct Reads;

/// Chat for reading only ([`Chat::reader`]).
pub type Reader<B> = Chat<B, Reads>;

/// Chat over a backend that implements its port. It holds the backend, `team_of` and, for a
/// chat that posts, what writes a post's delivery.
pub struct Chat<B: ChatStore, P = Deliver<B>> {
    b: Arc<B>,
    team_of: TeamOf<B>,
    deliver: P,
}

/// What a scope is asked to hold: a place, or a stored message (its id and its place).
enum Holds<'a> {
    Place(&'a Place),
    Message(&'a MessageId, &'a Place),
}

impl<B: ChatStore> Chat<B> {
    /// Chat over `b`, with `work`'s answer to "which project has this intent" and what writes
    /// a post's delivery.
    pub fn new(b: Arc<B>, team_of: TeamOf<B>, deliver: Deliver<B>) -> Chat<B> {
        Chat { b, team_of, deliver }
    }

    /// Posts a message to an agent or a role in the caller's unit (chat.md sections 2 and 3)
    /// and writes its delivery in the same unit through [`Deliver`]. Returns its id.
    #[allow(clippy::too_many_arguments)]
    pub fn post_to(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, text: &str, to: Addressee, record: Option<RecordRef>, draft: Option<&str>) -> Result<MessageId> {
        let recipient = Recipient::from(to);
        let (id, key, author) = self.write(tx, scope, &place, text, Some(&recipient), record, draft)?;
        let order_no = order_no(&scope.who);
        (self.deliver.0)(self, tx, &Addressed { message: id.clone(), recipient, project: key.project, place, author, order_no, void: false })?;
        Ok(id)
    }

    /// Posts a message to the user or to nobody in the caller's unit: it has no delivery.
    #[allow(clippy::too_many_arguments)]
    pub fn post_quiet(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, text: &str, to: Quiet, record: Option<RecordRef>, draft: Option<&str>) -> Result<MessageId> {
        if scope.who == Who::Human && to == Quiet::Nobody {
            return refuse(Refusal::Routing("a post of the user has a recipient"));
        }
        Ok(self.write(tx, scope, &place, text, to.recipient().as_ref(), record, draft)?.0)
    }

    /// The message the scope's author posted under `draft`, if one is: the post of that draft
    /// (page.md P5). Read in the unit that would post it again, so that two posts of one draft
    /// cannot both write; a second write under one draft is refused by the store.
    pub fn drafted(&self, read: &B::View<'_>, scope: &Scope, draft: &str) -> Result<Option<MessageId>> {
        Ok(self.b.drafted(OWN, read, &scope.who.author(), draft)?)
    }

    /// Writes a message: one above its channel's highest `pos`, in this unit, under `draft`
    /// when the one post function of a text the user or an agent writes gives the page's draft
    /// id (page.md P5; whether it was posted before is that function's question,
    /// [`Chat::drafted`], asked in its unit). A text that shows nothing is refused.
    #[allow(clippy::too_many_arguments)]
    fn write(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: &Place, text: &str, recipient: Option<&Recipient>, record: Option<RecordRef>, draft: Option<&str>) -> Result<(MessageId, ChannelKey, Author)> {
        let author = scope.who.author();
        let key = self.reach(B::view(tx), &scope.post, place)?;
        self.check_root(B::view(tx), &key, place)?;
        let text = text::clean(text);
        if text::shows_nothing(&text) {
            return refuse(Refusal::EmptyText);
        }
        fits(&key, recipient)?;
        let id = self.b.put_message(OWN, tx, &NewMessage {
            channel: &key,
            root: place.root.as_ref(),
            author: &author,
            kind: if record.is_some() { Kind::System } else { Kind::Text },
            text: &text,
            record: record.as_ref(),
            recipient,
            order_no: recipient.filter(|r| **r != Recipient::Human).map(|_| order_no(&scope.who)),
            draft,
        })?;
        Ok((id, key, author))
    }

    /// The user asks to take back a message of theirs to an agent or a role (inputs.md 1.5):
    /// `void_at` is set, and its delivery is told in the same unit (delivery.md section 7, a take-back).
    pub fn request_void(&self, tx: &mut B::Unit<'_>, scope: &Scope, message: MessageId) -> Result<()> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let Some(m) = self.b.message(OWN, B::view(tx), &message)? else { return refuse(Refusal::NoSuchMessage) };
        if !self.may_read(B::view(tx), scope, &m)? {
            return refuse(Refusal::OutOfScope);
        }
        if m.author != Author::Human || m.recipient.is_none() || m.recipient == Some(Recipient::Human) {
            return refuse(Refusal::NotVoidable);
        }
        self.void(tx, &m)
    }

    /// The user asks back a message workriver sent for them on a record of `kind`, a run of a
    /// schedule: as [`Chat::request_void`], which refuses it. Who may is the caller's to check.
    pub fn ask_back(&self, tx: &mut B::Unit<'_>, message: &MessageId, kind: &str) -> Result<()> {
        let Some(m) = self.b.message(OWN, B::view(tx), message)? else { return refuse(Refusal::NoSuchMessage) };
        if m.author != Author::System || m.record.as_ref().is_none_or(|r| r.kind != kind) {
            return refuse(Refusal::NotVoidable);
        }
        self.void(tx, &m)
    }

    fn void(&self, tx: &mut B::Unit<'_>, m: &Message) -> Result<()> {
        let id = &m.id;
        if !m.void_requested {
            self.b.void(OWN, tx, id)?;
        }
        let a = self.b.addressed_one(OWN, B::view(tx), id)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {id}: to an agent or a role and not addressed")))?;
        (self.deliver.0)(self, tx, &a)
    }
}

impl<B: ChatStore> Reader<B> {
    /// Chat over `b` that only reads.
    pub fn reader(b: Arc<B>, team_of: TeamOf<B>) -> Reader<B> {
        Chat { b, team_of, deliver: Reads }
    }
}

impl<B: ChatStore, P> Chat<B, P> {

    /// The channel of a place, when it is usable: a project's always, an intent's once
    /// `team_of` answers.
    fn info(&self, view: &B::View<'_>, channel: &Channel) -> Result<Option<ChannelKey>> {
        Ok(match channel {
            Channel::Project(p) => Some(ChannelKey { project: p.clone(), intent: None }),
            Channel::Intent(i) => (self.team_of)(&self.b, view, i)?.map(|project| ChannelKey { project, intent: Some(i.clone()) }),
        })
    }

    /// The channel of a stored message (its project is stored with it). Rows that are here
    /// and contradict each other, a message whose project is not its intent's, are a fault,
    /// never a channel nobody may read.
    fn info_of(&self, view: &B::View<'_>, m: &Message) -> Result<Option<ChannelKey>> {
        match self.info(view, &m.place.channel)? {
            Some(key) if key.project != m.project => {
                Err(Fault::new(FaultKind::Broken, format!("message {}: its project is not the project of its intent", m.id)).into())
            }
            read => Ok(read),
        }
    }

    /// Whether `places` holds a place or a message of the channel `key`: section 5's rule,
    /// [`Places::holds`], with the channel's project as chat found it.
    fn holds(places: &Places, key: &ChannelKey, what: Holds<'_>) -> bool {
        match what {
            Holds::Place(place) => places.holds(Some(&key.project), place, None),
            Holds::Message(id, place) => places.holds(Some(&key.project), place, Some(id)),
        }
    }

    /// The usable channel of `place` within `places`, or the refusal.
    fn reach(&self, view: &B::View<'_>, places: &Places, place: &Place) -> Result<ChannelKey> {
        match self.info(view, &place.channel)? {
            Some(key) if Self::holds(places, &key, Holds::Place(place)) => Ok(key),
            _ => refuse(Refusal::OutOfScope),
        }
    }

    /// Whether `scope` may read the message now.
    fn may_read(&self, view: &B::View<'_>, scope: &Scope, m: &Message) -> Result<bool> {
        Ok(self.info_of(view, m)?.is_some_and(|key| Self::holds(&scope.read, &key, Holds::Message(&m.id, &m.place))))
    }

    /// A thread's root: a main-line message of the same channel, here.
    fn check_root(&self, view: &B::View<'_>, key: &ChannelKey, place: &Place) -> Result<()> {
        let Some(root) = &place.root else { return Ok(()) };
        match self.b.message(OWN, view, root)? {
            Some(r) if r.place.channel != place.channel || r.project != key.project => refuse(Refusal::RootElsewhere),
            Some(r) if r.place.root.is_some() => refuse(Refusal::RootIsReply),
            Some(_) => Ok(()),
            None => refuse(Refusal::RootElsewhere),
        }
    }

    /// Moves the user's read position of a place (chat.md 3.3).
    pub fn mark_read(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, upto: Pos) -> Result<()> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let key = self.reach(B::view(tx), &scope.read, &place)?;
        Ok(self.b.put_read(OWN, tx, &key, place.root.as_ref(), upto)?)
    }

    /// For `delivery`: one message to an agent or a role, by id, so that every unit that
    /// moves its delivery towards an agent reads its take-back first (delivery.md section 7). None
    /// when it is not here.
    pub fn addressed_one(&self, read: &B::View<'_>, message: &MessageId) -> Result<Option<Addressed>> {
        Ok(self.b.addressed_one(OWN, read, message)?)
    }

    /// For `delivery`: the message an agent is given, whose `form` is what it reads
    /// (chat.md 3.2). None when it is not here.
    pub fn given(&self, read: &B::View<'_>, message: &MessageId) -> Result<Option<Message>> {
        Ok(self.b.message(OWN, read, message)?)
    }

    /// Whether the user wrote in the thread `place` after the message `after`, for a caller who may post there.
    pub fn user_wrote(&self, read: &B::View<'_>, place: &Place, after: &MessageId) -> Result<bool> {
        let (Some(key), Some(root)) = (self.info(read, &place.channel)?, &place.root) else { return Ok(false) };
        Ok(self.b.user_wrote(OWN, read, &key, root, after)?)
    }

    /// A message's place, when `scope` may read the message: whether a recipient may see the
    /// message it is given, and where a notice about it goes. None when `scope` may not read
    /// it. Its ids are those a delivery holds: one that names no message is a broken store.
    pub fn place_of(&self, read: &B::View<'_>, scope: &Scope, message: &MessageId) -> Result<Option<Place>> {
        let m = self.b.message(OWN, read, message)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {message}, which a delivery names, is not there")))?;
        Ok(self.may_read(read, scope, &m)?.then_some(m.place))
    }

    /// The checks every read of a place makes, in this order: the place within the scope's
    /// reach; a thread's root.
    fn open(&self, read: &B::View<'_>, scope: &Scope, place: &Place) -> Result<ChannelKey> {
        let key = self.reach(read, &scope.read, place)?;
        self.check_root(read, &key, place)?;
        Ok(key)
    }

    /// The messages of a page as a reader gets them: a long text as its beginning, and each
    /// root of the channel with its count of replies, and for the user whether one is unread.
    fn finish(&self, read: &B::View<'_>, scope: &Scope, key: &ChannelKey, mut got: Vec<Message>) -> Result<Vec<Message>> {
        for m in &mut got {
            if m.long {
                m.text = text::beginning(&m.text);
            }
        }
        let roots: Vec<MessageId> = got.iter().filter(|m| m.place.root.is_none()).map(|m| m.id.clone()).collect();
        if !roots.is_empty() {
            let counts = self.b.replies(OWN, read, key, &roots)?;
            for m in got.iter_mut().filter(|m| m.place.root.is_none()) {
                let n = counts.iter().find(|(r, _)| *r == m.id).map_or_else(Replies::default, |(_, n)| *n);
                m.replies = Some(Replies { unread: n.unread && scope.who == Who::Human, ..n });
            }
        }
        Ok(got)
    }

    /// Both directions from a named message require that very conversation.
    fn anchor(&self, read: &B::View<'_>, scope: &Scope, key: &ChannelKey, place: &Place, at: MessageId) -> Result<Message> {
        let Some(m) = self.b.messages_in(OWN, read, std::slice::from_ref(&at), CUT)?.pop() else { return refuse(Refusal::NoSuchMessage) };
        let in_place = m.place == *place || (place.root.as_ref() == Some(&m.id) && m.place == Place::main(place.channel.clone()));
        if !in_place || m.project != key.project || !Self::holds(&scope.read, key, Holds::Message(&m.id, &m.place)) {
            return refuse(Refusal::NoSuchMessage);
        }
        Ok(m)
    }

    /// Strictly before a message, with the same paging rules as an older cursor.
    pub fn read_older_than(&self, read: &B::View<'_>, scope: &Scope, place: Place, at: MessageId, limit: u32) -> Result<Page> {
        let key = self.open(read, scope, &place)?;
        let m = self.anchor(read, scope, &key, &place, at)?;
        self.back(read, scope, key, place, Some(Cursor(Mark::Back(m.pos))), limit)
    }

    /// One page of a place, oldest first: at most `limit` messages before `before` by `pos`
    /// (none: back from the newest). A long text comes with its beginning only. `before` is an
    /// `older` a page gave; a forward cursor is refused.
    pub fn read(&self, read: &B::View<'_>, scope: &Scope, place: Place, before: Option<Cursor>, limit: u32) -> Result<Page> {
        let key = self.open(read, scope, &place)?;
        self.back(read, scope, key, place, before, limit)
    }

    fn back(&self, read: &B::View<'_>, scope: &Scope, key: ChannelKey, place: Place, before: Option<Cursor>, limit: u32) -> Result<Page> {
        let limit = limit.clamp(1, MOST_PER_PAGE);
        let upto = match &before {
            None => Pos::MAX,
            Some(Cursor(Mark::Back(pos))) => pos - 1,
            Some(Cursor(Mark::Forward(_))) => return refuse(Refusal::WrongWay),
        };
        let mut got = self.b.back(OWN, read, &key, place.root.as_ref(), upto, limit + 1, CUT)?;
        let more = got.len() > limit as usize;
        got.truncate(limit as usize);
        let older = more.then(|| Cursor(Mark::Back(got.last().expect("more than the limit").pos)));
        // Read up to its newest message; with nothing before the cursor, up to where it stands.
        let reached = Cursor(Mark::Forward(got.first().map_or(if upto == Pos::MAX { 0 } else { upto }, |m| m.pos)));
        let newer = before.is_some().then(|| reached.clone());
        got.reverse();
        Ok(Page { messages: self.finish(read, scope, &key, got)?, older, newer, upto: reached })
    }

    /// A page around `at`, wherever it is in the place's order (chat.md 4): about half the page
    /// older than it, it, and the rest newer; fewer on one side, more on the other. A message
    /// the scope may not read, of another place, or not here, is no such message.
    pub fn read_around(&self, read: &B::View<'_>, scope: &Scope, place: Place, at: MessageId, limit: u32) -> Result<Page> {
        let key = self.open(read, scope, &place)?;
        let limit = limit.clamp(1, MOST_PER_PAGE);
        let root = place.root.as_ref();
        let m = self.anchor(read, scope, &key, &place, at)?;
        let older = self.b.back(OWN, read, &key, root, m.pos - 1, limit, CUT)?;
        let newer = self.b.forward(OWN, read, &key, root, m.pos, limit, CUT)?;
        let room = limit as usize - 1;
        let take_new = newer.len().min(room - older.len().min(room / 2));
        let take_old = older.len().min(room - take_new);
        let older_cursor = (older.len() > take_old).then(|| Cursor(Mark::Back(if take_old == 0 { m.pos } else { older[take_old - 1].pos })));
        let more = newer.len() > take_new;
        let upto = Cursor(Mark::Forward(if take_new == 0 { m.pos } else { newer[take_new - 1].pos }));
        let mut got: Vec<Message> = older.into_iter().take(take_old).collect();
        got.reverse();
        got.push(m);
        got.extend(newer.into_iter().take(take_new));
        Ok(Page { messages: self.finish(read, scope, &key, got)?, older: older_cursor, newer: more.then(|| upto.clone()), upto })
    }

    /// A page forward from `after`, a `newer` or an `upto` a page gave (chat.md 4): the
    /// messages past its `pos`, oldest first. A backward cursor is refused.
    pub fn read_after(&self, read: &B::View<'_>, scope: &Scope, place: Place, after: Cursor, limit: u32) -> Result<Page> {
        let key = self.open(read, scope, &place)?;
        let limit = limit.clamp(1, MOST_PER_PAGE);
        let Cursor(Mark::Forward(from)) = after else { return refuse(Refusal::WrongWay) };
        let mut got = self.b.forward(OWN, read, &key, place.root.as_ref(), from, limit + 1, CUT)?;
        let more = got.len() > limit as usize;
        got.truncate(limit as usize);
        let upto = Cursor(Mark::Forward(got.last().map_or(from, |m| m.pos)));
        // Where its first message stands, back: reading from it may find nothing older.
        let older = got.first().map(|m| Cursor(Mark::Back(m.pos)));
        Ok(Page { messages: self.finish(read, scope, &key, got)?, older, newer: more.then(|| upto.clone()), upto })
    }

    /// The last messages of several threads of one channel in publication order.
    pub fn threads(&self, read: &B::View<'_>, scope: &Scope, channel: Channel, roots: &[MessageId], limit: u32) -> Result<Vec<Message>> {
        if roots.is_empty() { return Ok(Vec::new()) }
        let Some(key) = self.info(read, &channel)? else { return refuse(Refusal::OutOfScope) };
        for root in roots {
            if !scope.read.holds(Some(&key.project), &Place::thread(channel.clone(), root.clone()), None) {
                return refuse(Refusal::OutOfScope);
            }
        }
        let mut got = self.b.threads(OWN, read, &key, roots, limit.clamp(1, MOST_PER_PAGE), CUT)?;
        got.reverse();
        self.finish(read, scope, &key, got)
    }

    /// One message, whole.
    pub fn full(&self, read: &B::View<'_>, scope: &Scope, message: MessageId) -> Result<Message> {
        let Some(m) = self.b.message(OWN, read, &message)? else { return refuse(Refusal::NoSuchMessage) };
        match self.info_of(read, &m)? {
            Some(key) if Self::holds(&scope.read, &key, Holds::Message(&m.id, &m.place)) => Ok(m),
            _ => refuse(Refusal::OutOfScope),
        }
    }

    /// Several messages by id, each as a page gives it: a long text as its beginning, marked
    /// long, a root with its count of replies (chat.md 4, `beginnings`). The scope is checked
    /// for each message on its own: one it may not read and an id that names no message are
    /// left out alike, and neither is an error: the page asks again when chat's records change.
    /// In the order asked. One read for the batch, and `team_of` and the count of replies once
    /// per channel; at most [`MOST_PER_PAGE`] ids.
    pub fn beginnings(&self, read: &B::View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<Message>> {
        self.batch(read, scope, messages, CUT)
    }

    /// Like beginnings, without the page's cut for a long message.
    pub fn whole(&self, read: &B::View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<Message>> {
        self.batch(read, scope, messages, Cut { whole_up_to: i64::MAX as usize, prefix: 0 })
    }

    /// For a search (chat.md 10): calls `f` with each message `scope` may read, or of `channel`
    /// alone, the one with the largest id first, until it gives false. Only an agent's scope: the
    /// user's holds more than one project.
    pub fn pass(&self, read: &B::View<'_>, scope: &Scope, channel: Option<Channel>, sought: &Sought, f: &mut dyn FnMut(Passed) -> std::result::Result<bool, Fault>) -> Result<()> {
        let channel = match (channel, &scope.read) {
            (None, Places::Project(p)) => return Ok(self.b.pass(OWN, read, Over::Project(p), sought, f)?),
            (None, Places::Intent(i)) => Channel::Intent(i.clone()),
            (Some(named), _) => named,
            (None, Places::All | Places::Thread { .. }) => return refuse(Refusal::OutOfScope),
        };
        let key = self.reach(read, &scope.read, &Place::main(channel))?;
        Ok(self.b.pass(OWN, read, Over::Channel(&key), sought, f)?)
    }

    fn batch(&self, read: &B::View<'_>, scope: &Scope, messages: &[MessageId], cut: Cut) -> Result<Vec<Message>> {
        if messages.len() > MOST_PER_PAGE as usize {
            return refuse(Refusal::TooMany);
        }
        if messages.is_empty() {
            return Ok(Vec::new());
        }
        let mut channels: Vec<(Channel, Option<ChannelKey>)> = Vec::new();
        let mut kept: Vec<(ChannelKey, Vec<Message>)> = Vec::new();
        for m in self.b.messages_in(OWN, read, messages, cut)? {
            let key = match channels.iter().find(|(c, _)| *c == m.place.channel) {
                Some((_, key)) => key.clone(),
                None => {
                    let key = self.info(read, &m.place.channel)?;
                    channels.push((m.place.channel.clone(), key.clone()));
                    key
                }
            };
            let Some(key) = key.filter(|k| k.project == m.project) else { continue };
            if !Self::holds(&scope.read, &key, Holds::Message(&m.id, &m.place)) {
                continue;
            }
            match kept.iter_mut().find(|(k, _)| *k == key) {
                Some((_, ms)) => ms.push(m),
                None => kept.push((key, vec![m])),
            }
        }
        let mut seen: Vec<Message> = Vec::new();
        for (key, ms) in kept {
            seen.extend(self.finish(read, scope, &key, ms)?);
        }
        Ok(messages.iter().filter_map(|id| seen.iter().find(|m| &m.id == id).cloned()).collect())
    }

    /// The place of a row of the unread index, and its channel when the scope reads it
    /// (`known` keeps the last channel looked up).
    fn unread_place(&self, read: &B::View<'_>, scope: &Scope, place: &MentionPlace, known: &mut Option<(ChannelKey, Option<ChannelKey>)>) -> Result<Option<ChannelKey>> {
        let channel = match &place.channel.intent {
            Some(i) => Channel::Intent(i.clone()),
            None => Channel::Project(place.channel.project.clone()),
        };
        if known.as_ref().is_none_or(|(k, _)| *k != place.channel) {
            *known = Some((place.channel.clone(), self.info(read, &channel)?));
        }
        let at = Place { channel, root: place.root.clone() };
        Ok(match known {
            Some((_, Some(key))) if *key == place.channel && Self::holds(&scope.read, key, Holds::Place(&at)) => Some(key.clone()),
            _ => None,
        })
    }

    /// The next place with unread rows of `project`, in the unread index's order: after
    /// `last` when that is one of the project's, else the project's first.
    fn next_of(&self, read: &B::View<'_>, project: &ProjectId, last: Option<&MentionPlace>) -> Result<Option<MentionPlace>> {
        let from = match last {
            Some(l) if l.channel.project == *project => MentionFrom::After(l),
            _ => MentionFrom::Project(project),
        };
        Ok(self.b.mention_place_after(OWN, read, from)?.filter(|p| p.channel.project == *project))
    }

    /// The user's unread messages in these projects, per place that has any (chat.md 3.3).
    /// Each place's count starts at the user's read position there, so a place read to its
    /// end costs one probe.
    pub fn unread(&self, read: &B::View<'_>, scope: &Scope, projects: &BTreeSet<ProjectId>) -> Result<Vec<Unread>> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let mut all = Vec::new();
        let mut known = None;
        for project in projects {
            let mut last = None;
            while let Some(place) = self.next_of(read, project, last.as_ref())? {
                if self.unread_place(read, scope, &place, &mut known)?.is_some() {
                    let count = self.b.unread_in(OWN, read, &place)?;
                    if count > 0 {
                        let channel = match &place.channel.intent {
                            Some(i) => Channel::Intent(i.clone()),
                            None => Channel::Project(place.channel.project.clone()),
                        };
                        all.push(Unread { place: Place { channel, root: place.root.clone() }, count });
                    }
                }
                last = Some(place);
            }
        }
        Ok(all)
    }

    /// The user's unread messages themselves, in pages (chat.md 4, `unread_messages`;
    /// permissions.md R15 says which, R14 reads each): in the unread index's order, by
    /// conversation and then `pos`, after `after`. A place the scope may not read, or whose
    /// channel is not usable, is left out.
    pub fn unread_messages(&self, read: &B::View<'_>, scope: &Scope, within: Within, after: Option<UnreadAt>, limit: u32) -> Result<Unreads> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let limit = limit.clamp(1, MOST_PER_PAGE);
        let want = limit as usize + 1;
        let start = after.map(|a| (MentionPlace { channel: ChannelKey { project: a.project, intent: a.intent }, root: a.root }, a.pos));
        let mut rows: Vec<(MentionPlace, ChannelKey, Message)> = Vec::new();
        let mut known = None;
        // Each place's rows, when the scope reads the place and its channel is here.
        let mut take = |rows: &mut Vec<(MentionPlace, ChannelKey, Message)>, place: &MentionPlace, from: Pos| -> Result<()> {
            if let Some(key) = self.unread_place(read, scope, place, &mut known)? {
                for m in self.b.unread_rows(OWN, read, place, from, (want - rows.len()) as u32, CUT)? {
                    rows.push((place.clone(), key.clone(), m));
                }
            }
            Ok(())
        };
        let projects = match within {
            Within::Place(p) => {
                if let Some(key) = self.info(read, &p.channel)? {
                    let place = MentionPlace { channel: key, root: p.root.clone() };
                    let from = match &start {
                        Some((s, pos)) if *s == place => *pos,
                        Some(_) => return refuse(Refusal::WrongWay),
                        None => 0,
                    };
                    take(&mut rows, &place, from)?;
                }
                BTreeSet::new()
            }
            Within::Project(p) => {
                if start.as_ref().is_some_and(|(s, _)| s.channel.project != p) {
                    return refuse(Refusal::WrongWay);
                }
                BTreeSet::from([p])
            }
            // A position in a project no longer among them goes on after it: its rows are
            // not these projects' now.
            Within::Projects(set) => set,
        };
        let mut last = None;
        if let Some((s, pos)) = start.filter(|_| !projects.is_empty()) {
            if projects.contains(&s.channel.project) {
                take(&mut rows, &s, pos)?;
            }
            last = Some(s);
        }
        for project in &projects {
            if last.as_ref().is_some_and(|l: &MentionPlace| *project < l.channel.project) {
                continue;
            }
            while rows.len() < want {
                let Some(place) = self.next_of(read, project, last.as_ref())? else { break };
                take(&mut rows, &place, 0)?;
                last = Some(place);
            }
        }
        let more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        let next = match rows.last() {
            Some((place, _, m)) if more => Some(UnreadAt { project: place.channel.project.clone(), intent: place.channel.intent.clone(), root: place.root.clone(), pos: m.pos }),
            _ => None,
        };
        // Each place's rows finished together: a long text's beginning, a root's count.
        let mut messages = Vec::with_capacity(rows.len());
        let mut rows = rows.into_iter().peekable();
        while let Some((place, key, m)) = rows.next() {
            let mut group = vec![m];
            while let Some((_, _, m)) = rows.next_if(|(p, _, _)| *p == place) {
                group.push(m);
            }
            messages.extend(self.finish(read, scope, &key, group)?);
        }
        Ok(Unreads { messages, next })
    }

}

/// The order number `post` writes (chat.md 2; delivery.md 6): of a message to an agent or a
/// role, from who writes it: the user and the system 1000, a manager 2000, a teamlead 3000, a
/// worker 4000. None for the user as recipient and for no recipient.
fn order_no(who: &Who) -> u32 {
    match who {
        Who::Human | Who::System => 1000,
        Who::Agent { role: Role::Manager, .. } => 2000,
        Who::Agent { role: Role::Teamlead, .. } => 3000,
        Who::Agent { role: Role::Worker, .. } => 4000,
    }
}

/// Whether the recipient fits the channel (chat.md 2): the teamlead is an intent channel's.
fn fits(key: &ChannelKey, recipient: Option<&Recipient>) -> Result<()> {
    match recipient {
        Some(Recipient::Teamlead) if key.intent.is_none() => refuse(Refusal::Routing("the teamlead is an intent channel's")),
        _ => Ok(()),
    }
}

