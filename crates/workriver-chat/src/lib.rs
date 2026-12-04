//! Chat of the next model (docs/design/next/chat.md): channels and threads, messages with
//! at most one @ and the order number of one to an agent, publication order, the user's read
//! position, and what `delivery` needs of a message (it keeps every delivery's state itself,
//! delivery.md).
//!
//! The crate knows no task, agent, intent or page. What it cannot look up reaches it as
//! arguments: [`Scope`] (who acts, what it may read and where it may post, as rules; the page
//! machine now), [`Routing`] (the recipient, its side, the input's `ord`), the author's turn,
//! and [`TeamOf`] (an intent channel's project and team machine), given once to
//! [`Chat::new`]. Its rules are generic over the backend and see only chat's port, which
//! nothing outside the crate can call or implement: outside, [`ChatStore`] is a bound and
//! nothing more, and each port method takes a witness only this crate makes.
//!
//! ```compile_fail,E0277
//! // A generic caller holding the bound cannot make the witness a port method takes.
//! fn around<B: workriver_chat::ChatStore>(b: &B) {
//!     b.watch(Default::default(), Box::new(|_| {}));
//! }
//! ```
//!
//! ```compile_fail,E0603
//! // Nor can a crate outside implement the port: the trait with its methods has no name
//! // there.
//! struct Elsewhere;
//! impl workriver_chat::store::Port for Elsewhere {}
//! ```
//!
//! The module [`sqlite`] implements the port for the SQLite backend and is the only one that
//! names `workriver-store`. State it owns: its three tables and, in memory, the subscribers.

pub mod sqlite;

mod model;
mod store;
mod text;

use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use workriver_unit::{Fault, FaultKind, Side};

pub use model::*;
pub use store::ChatChanged;

/// Calls `f` after every committed change to chat's records, outside the unit: `node`
/// connects the other owners' reactions to it once, as to every owner's notice (code.md 4.5).
pub fn watch<B: ChatStore>(b: &B, f: Box<dyn Fn(ChatChanged) + Send + Sync>) {
    b.watch(OWN, f)
}

use store::{Came, ChannelKey, Cut, MentionFrom, MentionPlace, NewMessage, Own, Port, TailFrom};

/// Chat's storage port, as a bound: every backend that implements the port, inside this crate,
/// has it. Its methods are not reachable through it.
pub trait ChatStore: Port {}

impl<B: Port> ChatStore for B {}

/// The most messages one read returns (perf.md 3 item 1: pages of 50; no call reads a whole
/// channel).
pub const MOST_PER_PAGE: u32 = 200;

const OWN: Own = Own(());

const CUT: Cut = Cut { whole_up_to: text::LONG, prefix: text::PREFIX_BYTES };

/// Chat over a backend that implements its port. It holds the backend, `team_of`, and its
/// subscribers.
pub struct Chat<B: ChatStore> {
    b: Arc<B>,
    team_of: TeamOf<B>,
    /// The user's pages listening for changes; one that was dropped is let go at the next
    /// notice.
    subscribers: Arc<Mutex<Vec<Weak<Slot>>>>,
}

/// One subscriber's pending notice: at most one, the changes since it last looked merged in.
struct Slot {
    pending: Mutex<Option<ChatChanged>>,
    ready: Condvar,
}

/// The changes the user's page hears of, after commits; each says where to look. While it is
/// not read it holds one pending notice, not one per commit.
pub struct Subscription(Arc<Slot>);

impl Subscription {
    /// What changed since the last look, if anything.
    pub fn try_next(&self) -> Option<ChatChanged> {
        self.0.pending.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// The next change, waiting at most `wait`.
    pub fn next_within(&self, wait: Duration) -> Option<ChatChanged> {
        let until = Instant::now() + wait;
        let mut pending = self.0.pending.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(c) = pending.take() {
                return Some(c);
            }
            let left = until.checked_duration_since(Instant::now())?;
            pending = self.0.ready.wait_timeout(pending, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

/// What chat needs of a channel: its project, its intent, the side that orders it.
#[derive(Clone, Debug)]
struct Info {
    key: ChannelKey,
    orderer: Side,
}

/// Messages read back, newest first: the first `tail` of them from the unplaced tail of a
/// reading whose highest placed `pos` was `top`, the rest placed.
struct Run {
    got: Vec<Message>,
    tail: usize,
    top: Pos,
}

impl Run {
    /// Where reading back goes on past message `i`.
    fn older(&self, i: usize) -> Mark {
        let m = &self.got[i];
        if i < self.tail {
            match TailKey::of(m) {
                TailKey::Ord { ord, created_at, id } => Mark::TailOrd { ord, created_at, id, top: self.top },
                TailKey::Rest { created_at, id } => Mark::TailRest { created_at, id, top: self.top },
            }
        } else {
            Mark::Placed(m.pos.expect("a placed message has its pos"))
        }
    }

    /// Where reading forward goes on past message `i`, through the order: in the tail, past it
    /// with the placed read up to `top`; placed, past its `pos`, with the whole tail still to
    /// read. `seen`: the newest arrival in the place now.
    fn newer(&self, i: usize, seen: Option<Arrival>) -> Mark {
        let m = &self.got[i];
        if i < self.tail {
            Mark::After { pos: self.top, tail: Some(TailKey::of(m)), seen }
        } else {
            Mark::After { pos: m.pos.expect("a placed message has its pos"), tail: None, seen }
        }
    }
}

/// Where a forward reading stands in the unplaced tail: nothing of it given yet, given up to a
/// message's place in it, or all of it (the end).
enum TailAt {
    Start,
    After(TailKey),
    End,
}

impl TailAt {
    /// Whether an unplaced message with this key was passed: at or before the place reached.
    fn passed(&self, key: &TailKey) -> bool {
        match self {
            TailAt::Start => false,
            TailAt::After(k) => !key.after(k),
            TailAt::End => true,
        }
    }

    /// The forward cursor at `pos`, here in the tail, with `seen`.
    fn mark(self, pos: Pos, seen: Option<Arrival>) -> Mark {
        match self {
            TailAt::Start => Mark::After { pos, tail: None, seen },
            TailAt::After(k) => Mark::After { pos, tail: Some(k), seen },
            TailAt::End => Mark::Arrived { pos, seen },
        }
    }
}

/// What a scope is asked to hold: a place, or a stored message (its id and its place).
enum Holds<'a> {
    Place(&'a Place),
    Message(&'a MessageId, &'a Place),
}

impl<B: ChatStore> Chat<B> {
    /// Chat over `b`, with `work`'s answer to "which project and team has this intent". It
    /// watches chat's records for its subscribers; the watcher lives as long as the backend
    /// (one `Chat` per process).
    pub fn new(b: Arc<B>, team_of: TeamOf<B>) -> Chat<B> {
        let subscribers: Arc<Mutex<Vec<Weak<Slot>>>> = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&subscribers);
        b.watch(
            OWN,
            Box::new(move |c| {
                heard.lock().unwrap_or_else(PoisonError::into_inner).retain(|w| match w.upgrade() {
                    Some(slot) => {
                        let mut pending = slot.pending.lock().unwrap_or_else(PoisonError::into_inner);
                        *pending = Some(match pending.take() {
                            Some(p) => p.with(c.clone()),
                            None => c.clone(),
                        });
                        slot.ready.notify_all();
                        true
                    }
                    None => false,
                })
            }),
        );
        Chat { b, team_of, subscribers }
    }

    /// The channel of a place, when it is usable: a project's always, an intent's once
    /// `team_of` answers.
    fn info(&self, view: &B::View<'_>, channel: &Channel) -> Result<Read<Option<Info>>> {
        Ok(match channel {
            Channel::Project(p) => Read::Here(Some(Info { key: ChannelKey { project: p.clone(), intent: None }, orderer: Side::Project })),
            Channel::Intent(i) => (self.team_of)(&self.b, view, i)?.map(|t| t.map(|(project, team)| Info { key: ChannelKey { project, intent: Some(i.clone()) }, orderer: Side::Machine(team) })),
        })
    }

    /// The channel of a stored message (its project is stored with it). Rows that are here
    /// and contradict each other, a message whose project is not its intent's, are a fault,
    /// never a channel nobody may read.
    fn info_of(&self, view: &B::View<'_>, m: &Message) -> Result<Read<Option<Info>>> {
        match self.info(view, &m.place.channel)? {
            Read::Here(Some(i)) if i.key.project != m.project => {
                Err(Fault::new(FaultKind::Broken, format!("message {}: its project is not the project of its intent", m.id)).into())
            }
            read => Ok(read),
        }
    }

    /// Whether `places` holds a place or a message of the channel `info`: section 5's rule,
    /// [`Places::holds`], with the channel's project as chat found it.
    fn holds(places: &Places, info: &Info, what: Holds<'_>) -> bool {
        match what {
            Holds::Place(place) => places.holds(Some(&info.key.project), place, None),
            Holds::Message(id, place) => places.holds(Some(&info.key.project), place, Some(id)),
        }
    }

    /// The usable channel of `place` within `places`, or the refusal.
    fn reach(&self, view: &B::View<'_>, places: &Places, place: &Place) -> Result<Info> {
        match self.info(view, &place.channel)? {
            Read::NotHere(_) => refuse(Refusal::NotHere),
            Read::Here(Some(info)) if Self::holds(places, &info, Holds::Place(place)) => Ok(info),
            Read::Here(_) => refuse(Refusal::OutOfScope),
        }
    }

    /// Whether `scope` may read the message now; not here when its channel's intent is not.
    fn may_read(&self, view: &B::View<'_>, scope: &Scope, m: &Message) -> Result<Read<bool>> {
        Ok(self.info_of(view, m)?.map(|info| info.is_some_and(|info| Self::holds(&scope.read, &info, Holds::Message(&m.id, &m.place)))))
    }

    /// A thread's root: a main-line message of the same channel, here.
    fn check_root(&self, view: &B::View<'_>, info: &Info, place: &Place) -> Result<()> {
        let Some(root) = &place.root else { return Ok(()) };
        match self.b.message(OWN, view, root, None)? {
            Some(r) if r.place.channel != place.channel || r.project != info.key.project => refuse(Refusal::RootElsewhere),
            Some(r) if r.place.root.is_some() => refuse(Refusal::RootIsReply),
            Some(_) => Ok(()),
            None => refuse(Refusal::RootElsewhere),
        }
    }

    /// Posts a message in the caller's unit and returns its id (chat.md sections 2 and 3).
    #[allow(clippy::too_many_arguments)]
    pub fn post(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, text: &str, routing: Routing, turn: AuthorTurn, record: Option<RecordRef>) -> Result<MessageId> {
        if let Some(t) = &turn.0
            && scope.agent().is_none_or(|(id, _)| *id != t.agent)
        {
            return refuse(Refusal::TurnOfAnother);
        }
        let info = self.reach(B::view(tx), &scope.post, &place)?;
        self.check_root(B::view(tx), &info, &place)?;
        let text = text::clean(text);
        if text.trim().is_empty() {
            return refuse(Refusal::EmptyText);
        }
        if scope.who == Who::Human && routing.recipient.is_none() {
            return refuse(Refusal::Routing("a post of the user has a recipient"));
        }
        fits(&info, routing.recipient.as_ref(), routing.side.as_ref())?;
        let author = scope.who.author();
        let order_no = order_no(&scope.who, routing.recipient.as_ref());
        let id = self.b.put_message(OWN, tx, &NewMessage {
            channel: &info.key,
            root: place.root.as_ref(),
            author: &author,
            turn: turn.0.as_ref().map(|t| (t.generation, t.n)),
            kind: if record.is_some() { Kind::System } else { Kind::Text },
            text: &text,
            record: record.as_ref(),
            recipient: routing.recipient.as_ref(),
            side: routing.side.as_ref(),
            ord: routing.ord,
            order_no,
            resend_of: None,
        })?;
        self.b.place(OWN, tx, &id, &info.orderer)?;
        Ok(id)
    }

    /// The user re-sends their own message whose delivery ended and did not get through
    /// (`ended_unseen`, as `delivery` says): a new message in the same place, with the same
    /// text and recipient, `resend_of` the original. Built and not offered: resending is not
    /// done (the user's decision 113, chat.md 4).
    pub fn resend(&self, tx: &mut B::Unit<'_>, scope: &Scope, message: MessageId, routing: Routing, ended_unseen: bool) -> Result<MessageId> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let view = B::view(tx);
        let Some(m) = self.b.message(OWN, view, &message, None)? else { return refuse(Refusal::NoSuchMessage) };
        let info = match self.info_of(view, &m)? {
            Read::NotHere(_) => return refuse(Refusal::NotHere),
            Read::Here(Some(info)) if Self::holds(&scope.post, &info, Holds::Message(&m.id, &m.place)) => info,
            Read::Here(_) => return refuse(Refusal::OutOfScope),
        };
        resendable(&m, ended_unseen, self.b.resent(OWN, view, &m.id)?)?;
        if routing.recipient != m.recipient {
            return refuse(Refusal::Routing("a resend goes to the original's recipient"));
        }
        if routing.ord.is_none() {
            return refuse(Refusal::Routing("a resend is an input of the user: written for the page machine's side, with its ord"));
        }
        fits(&info, routing.recipient.as_ref(), routing.side.as_ref())?;
        let id = self.b.put_message(OWN, tx, &NewMessage {
            channel: &info.key,
            root: m.place.root.as_ref(),
            author: &Author::Human,
            turn: None,
            kind: Kind::Text,
            text: &m.text,
            record: None,
            recipient: routing.recipient.as_ref(),
            side: routing.side.as_ref(),
            ord: routing.ord,
            order_no: m.order_no,
            resend_of: Some(&m.id),
        })?;
        self.b.place(OWN, tx, &id, &info.orderer)?;
        Ok(id)
    }

    /// The user asks to take back a message of theirs to an agent or a role (inputs.md 1.5);
    /// the side that keeps its delivery decides what became of it (delivery.md 4.2).
    pub fn request_void(&self, tx: &mut B::Unit<'_>, scope: &Scope, message: MessageId) -> Result<()> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let Some(m) = self.b.message(OWN, B::view(tx), &message, None)? else { return refuse(Refusal::NoSuchMessage) };
        match self.may_read(B::view(tx), scope, &m)? {
            Read::NotHere(_) => return refuse(Refusal::NotHere),
            Read::Here(false) => return refuse(Refusal::OutOfScope),
            Read::Here(true) => {}
        }
        if m.author != Author::Human || m.recipient.is_none() || m.recipient == Some(Recipient::Human) {
            return refuse(Refusal::NotVoidable);
        }
        if !m.void_requested {
            self.b.void(OWN, tx, &message)?;
        }
        Ok(())
    }

    /// The side [`Chat::mark_read`]'s unit is opened for: the read positions (`chat_read`)
    /// are the project stream's (P), written on the page machine. The caller asks chat, never
    /// works it out.
    pub fn read_positions_side(&self) -> Side {
        Side::Project
    }

    /// Moves the user's read position of a place (chat.md 3.3), under the page machine the
    /// page was loaded under, in a unit opened for [`Chat::read_positions_side`].
    pub fn mark_read(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, upto: Pos, hub: Hub) -> Result<()> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        if hub != scope.hub {
            return refuse(Refusal::OtherPageMachine);
        }
        let info = self.reach(B::view(tx), &scope.read, &place)?;
        Ok(self.b.put_read(OWN, tx, &info.key, place.root.as_ref(), upto)?)
    }

    /// For `delivery`, on the recipient's side: up to `limit` messages to an agent or a role
    /// that name `side`, of `source`, after `from`, in the order they came to this side
    /// (chat.md 4). It returns messages whose role has no holder too: who holds a role is not
    /// chat's to know.
    pub fn addressed(&self, read: &B::View<'_>, side: &Side, source: Source, from: Option<Seen>, limit: u32) -> Result<Vec<Addressed>> {
        Ok(self.b.addressed(OWN, read, side, source, from, limit.min(MOST_PER_PAGE))?)
    }

    /// For `delivery`: one message to an agent or a role as `addressed` gives it, by id, so
    /// that every unit that moves its delivery towards an agent reads its take-back first
    /// (delivery.md 4.2). None when it is not here.
    pub fn addressed_one(&self, read: &B::View<'_>, message: &MessageId) -> Result<Option<Addressed>> {
        Ok(self.b.addressed_one(OWN, read, message)?)
    }

    /// For `delivery`'s reaction to take-backs: up to `limit` messages to an agent or a role
    /// that name `side` and whose take-back was asked, by id after `after`.
    pub fn voided(&self, read: &B::View<'_>, side: &Side, after: Option<&MessageId>, limit: u32) -> Result<Vec<Addressed>> {
        Ok(self.b.voided(OWN, read, side, after, limit.min(MOST_PER_PAGE))?)
    }

    /// The one form a message is handed in (chat.md 3.2): a head workriver writes (who said
    /// it, with `role`, the sender's role from the records; the place; the message's id), then
    /// the text as it is. None when the message is not here.
    pub fn form(&self, read: &B::View<'_>, message: &MessageId, role: Option<Role>) -> Result<Option<String>> {
        let Some(m) = self.b.message(OWN, read, message, None)? else { return Ok(None) };
        let who = match (&m.author, role) {
            (Author::Human, _) => "the user".to_string(),
            (Author::System, _) => "workriver".to_string(),
            (Author::Agent(id), Some(r)) => format!("agent {id} ({})", r.as_str()),
            (Author::Agent(id), None) => format!("agent {id}"),
        };
        let channel = match &m.place.channel {
            Channel::Project(p) => format!("the channel of project {p}"),
            Channel::Intent(i) => format!("the channel of intent {i}"),
        };
        let place = match &m.place.root {
            Some(root) => format!("{channel}, in the thread of message {root}"),
            None => channel,
        };
        Ok(Some(format!("From {who}, in {place}; message {}.\n\n{}", m.id, m.text)))
    }

    /// Whether `turn` answered `message` (chat.md 3.2): `answered` when its agent posted in
    /// the message's place in that turn; `not_answered` only when the sidecar saw the turn's
    /// posts completely (`posts`) and none is there; `ended` otherwise, and when the message
    /// is not here.
    pub fn replied(&self, read: &B::View<'_>, message: &MessageId, turn: &Turn, posts: Posts) -> Result<Reply> {
        let Some(m) = self.b.message(OWN, read, message, None)? else { return Ok(Reply::Ended) };
        let intent = match &m.place.channel {
            Channel::Intent(i) => Some(i.clone()),
            Channel::Project(_) => None,
        };
        let channel = ChannelKey { project: m.project.clone(), intent };
        Ok(if self.b.posted_in(OWN, read, &channel, m.place.root.as_ref(), turn)? {
            Reply::Answered
        } else if posts == Posts::Complete {
            Reply::NotAnswered
        } else {
            Reply::Ended
        })
    }

    /// A message's place, when `scope` may read the message (chat.md 3.2): where a post that
    /// names no place goes, once `delivery` named the message its author's turn was taken in;
    /// whether a recipient may see the message it is given. Three answers: here, and the place
    /// or none when `scope` may not read it; or not here, the message or its channel's intent.
    pub fn place_of(&self, read: &B::View<'_>, scope: &Scope, message: &MessageId) -> Result<Read<Option<Place>>> {
        let Some(m) = self.b.message(OWN, read, message, None)? else { return Ok(Read::NotHere(format!("message {message}"))) };
        Ok(self.may_read(read, scope, &m)?.map(|may| may.then_some(m.place)))
    }

    /// The checks every read of a place makes, in this order: the page machine the page was
    /// loaded under; the place within the scope's reach; the position given, if any
    /// ([`Chat::current`]); a thread's root. A position read in another content is the
    /// invalid-position refusal before anything else of it is looked at, even when that content
    /// took the thread's root with it (page.md 21.2 rule 4). Answers the view's content epoch.
    fn open(&self, read: &B::View<'_>, scope: &Scope, place: &Place, hub: &Hub, at: Option<&Cursor>) -> Result<(Info, i64)> {
        if *hub != scope.hub {
            return refuse(Refusal::OtherPageMachine);
        }
        let info = self.reach(read, &scope.read, place)?;
        let epoch = match at {
            Some(at) => self.current(read, at)?,
            None => self.b.epoch(OWN, read)?,
        };
        self.check_root(read, &info, place)?;
        Ok((info, epoch))
    }

    /// Up to `want` messages of a place back from `from` (none: the newest), newest first.
    /// Going back gives the tail as it is now (the live tail; chat.md 4 and page.md 21.2 rule 4
    /// say it in the same words). A backward reading gives what is not placed now, then what is
    /// placed at or below `top`, the highest `pos` when the reading began. A message placed
    /// since the reading began is placed past `top`, so going back does not give it; going on
    /// from the `upto` held gives it, at its place. So going back alone can pass over a message
    /// that was there when the reading began, and going back together with going on from that
    /// `upto` passes over nothing.
    fn back(&self, read: &B::View<'_>, info: &Info, root: Option<&MessageId>, from: Option<&Mark>, want: u32) -> Result<Run> {
        let (from, top) = match from {
            None => (Some(TailFrom::Newest), self.b.top(OWN, read, &info.key, &info.orderer)?),
            Some(Mark::TailOrd { ord, created_at, id, top }) => (Some(TailFrom::Ord { ord: *ord, created_at, id }), *top),
            Some(Mark::TailRest { created_at, id, top }) => (Some(TailFrom::Rest { created_at, id }), *top),
            Some(Mark::Placed(pos)) => (None, pos.checked_sub(1).ok_or_else(|| Fault::new(FaultKind::Broken, "a stored position at the lowest integer"))?),
            Some(Mark::After { .. } | Mark::Arrived { .. }) => return refuse(Refusal::WrongWay),
        };
        let mut got = match &from {
            Some(from) => self.b.tail(OWN, read, &info.key, root, from, want, CUT)?,
            None => Vec::new(),
        };
        let tail = got.len();
        if got.len() < want as usize {
            got.extend(self.b.placed(OWN, read, &info.key, root, &info.orderer, top, want - got.len() as u32, CUT)?);
        }
        Ok(Run { got, tail, top })
    }

    /// Up to `want` messages of a place forward from the two positions, oldest first: the
    /// placed after `pos`, then the tail (what is not placed now) after `tail`; and how many of
    /// them are placed.
    fn forward(&self, read: &B::View<'_>, info: &Info, root: Option<&MessageId>, pos: Pos, tail: Option<&TailKey>, want: u32) -> Result<(Vec<Message>, usize)> {
        let mut got = self.b.placed_after(OWN, read, &info.key, root, &info.orderer, pos, want, CUT)?;
        let placed = got.len();
        if got.len() < want as usize {
            got.extend(self.b.tail_after(OWN, read, &info.key, root, tail, want - got.len() as u32, CUT)?);
        }
        Ok((got, placed))
    }

    /// The content epoch of `read`, when `at` was read in it and, going forward, the arrival
    /// it holds is still the message it names (page.md 21.2 rule 4): otherwise the position is
    /// gone. One check for every position, back or forward.
    fn current(&self, read: &B::View<'_>, at: &Cursor) -> Result<i64> {
        let epoch = self.b.epoch(OWN, read)?;
        if at.1 != epoch {
            return refuse(Refusal::Gone);
        }
        if let Mark::After { seen: Some(s), .. } | Mark::Arrived { seen: Some(s), .. } = &at.0
            && self.b.arrival_of(OWN, read, &s.id)? != Some(s.at)
        {
            return refuse(Refusal::Gone);
        }
        Ok(epoch)
    }

    /// One page forward from `pos`, `tail` and `seen` (chat.md 4), at most `limit` messages,
    /// in the order a page shows them; whether more remains; where it was read up to.
    ///
    /// First what came here after `seen` that the reader passed: a body behind its place at or
    /// below `pos`, an unplaced message the tail's place is at or past. It looks at no more
    /// than `limit` arrivals; when there are more, `seen` moves to the last it looked at (what
    /// it looked at and did not give lies ahead of the reader: placed past `pos`, or in the
    /// tail past its place) and the page ends there. Otherwise `seen` moves to the newest
    /// arrival, and the page goes on through the order: the placed past `pos`, then the tail
    /// past its place. So everything a page gives came at or before the `seen` it returns, and
    /// what came after is looked at by the next page.
    #[allow(clippy::too_many_arguments)]
    fn onward(&self, read: &B::View<'_>, info: &Info, root: Option<&MessageId>, mut pos: Pos, mut tail: TailAt, seen: Option<Arrival>, limit: u32) -> Result<(Vec<Message>, bool, Mark)> {
        let limit = limit as usize;
        let mut came = self.b.arrivals(OWN, read, &info.key, root, seen.as_ref().map_or(0, |s| s.at), limit as u32 + 1)?;
        let more_came = came.len() > limit;
        came.truncate(limit);
        let ids: Vec<MessageId> = came.iter().map(|(a, _)| a.id.clone()).collect();
        let found = if ids.is_empty() { Vec::new() } else { self.b.messages_in(OWN, read, &ids, CUT)? };
        let mut got = Vec::new();
        for (a, how) in &came {
            let Some((m, orders)) = found.iter().find(|(m, _)| m.id == a.id) else { continue };
            let mut m = m.clone();
            m.pos = orders.iter().find(|(by, _)| *by == info.orderer).map(|(_, q)| *q);
            let passed = match (how, m.pos) {
                (Came::BehindItsPlace, Some(q)) => q <= pos,
                (Came::Unplaced, None) => tail.passed(&TailKey::of(&m)),
                _ => false,
            };
            if passed {
                got.push(m);
            }
        }
        if more_came {
            let last = came.last().map(|(a, _)| a.clone());
            got.sort_by(shown);
            return Ok((got, true, tail.mark(pos, last)));
        }
        let seen = self.b.last_arrival(OWN, read, &info.key, root)?;
        let room = limit - got.len();
        let mut walk = self.b.placed_after(OWN, read, &info.key, root, &info.orderer, pos, room as u32 + 1, CUT)?;
        let placed = walk.len();
        if walk.len() <= room && !matches!(tail, TailAt::End) {
            let from = match &tail {
                TailAt::After(k) => Some(k),
                _ => None,
            };
            walk.extend(self.b.tail_after(OWN, read, &info.key, root, from, (room + 1 - walk.len()) as u32, CUT)?);
        }
        let more = walk.len() > room;
        walk.truncate(room);
        for (i, m) in walk.iter().enumerate() {
            if i < placed {
                pos = m.pos.expect("a placed message has its pos");
            } else {
                tail = TailAt::After(TailKey::of(m));
            }
        }
        got.extend(walk);
        got.sort_by(shown);
        Ok((got, more, if more { tail.mark(pos, seen) } else { Mark::Arrived { pos, seen } }))
    }

    /// The messages of a page as a reader gets them: a long text as its beginning, and each
    /// root of the channel with its count of placed replies.
    fn finish(&self, read: &B::View<'_>, info: &Info, mut got: Vec<Message>) -> Result<Vec<Message>> {
        for m in &mut got {
            if m.long {
                m.text = text::beginning(&m.text);
            }
        }
        let roots: Vec<MessageId> = got.iter().filter(|m| m.place.root.is_none()).map(|m| m.id.clone()).collect();
        if !roots.is_empty() {
            let counts = self.b.replies(OWN, read, &info.key, &roots, &info.orderer)?;
            for m in got.iter_mut().filter(|m| m.place.root.is_none()) {
                m.replies = Some(counts.iter().find(|(r, _)| *r == m.id).map_or(0, |(_, n)| *n));
            }
        }
        Ok(got)
    }

    /// One page of a place, oldest first: at most `limit` messages before `before`, reading
    /// back from the newest through the unplaced tail, then the placed messages by `pos`. A
    /// long text comes with its beginning only. `before` is an `older` a page gave; a forward
    /// cursor is refused.
    pub fn read(&self, read: &B::View<'_>, scope: &Scope, place: Place, before: Option<Cursor>, limit: u32, hub: Hub) -> Result<Page> {
        let (info, epoch) = self.open(read, scope, &place, &hub, before.as_ref())?;
        let limit = limit.clamp(1, MOST_PER_PAGE);
        if let Some(Cursor(Mark::After { .. } | Mark::Arrived { .. }, _)) = &before {
            return refuse(Refusal::WrongWay);
        }
        let run = self.back(read, &info, place.root.as_ref(), before.as_ref().map(|c| &c.0), limit + 1)?;
        let more = run.got.len() > limit as usize;
        let n = run.got.len().min(limit as usize);
        let older = if more { Some(Cursor(run.older(n - 1), epoch)) } else { None };
        let (newer, upto) = match (&before, run.got.first()) {
            // From the newest: the end, read up to the highest placed and the newest arrival.
            (None, _) => (None, Cursor(Mark::Arrived { pos: run.top, seen: self.b.last_arrival(OWN, read, &info.key, place.root.as_ref())? }, epoch)),
            (Some(_), Some(_)) => {
                let at = Cursor(run.newer(0, self.b.last_arrival(OWN, read, &info.key, place.root.as_ref())?), epoch);
                (Some(at.clone()), at)
            }
            // Nothing before the cursor: read up to where it stands.
            (Some(Cursor(mark, _)), None) => {
                let seen = self.b.last_arrival(OWN, read, &info.key, place.root.as_ref())?;
                let at = Cursor(match mark {
                    Mark::TailOrd { ord, created_at, id, top } => Mark::After { pos: *top, tail: Some(TailKey::Ord { ord: *ord, created_at: created_at.clone(), id: id.clone() }), seen },
                    Mark::TailRest { created_at, id, top } => Mark::After { pos: *top, tail: Some(TailKey::Rest { created_at: created_at.clone(), id: id.clone() }), seen },
                    Mark::Placed(pos) => Mark::After { pos: pos - 1, tail: None, seen },
                    Mark::After { .. } | Mark::Arrived { .. } => unreachable!("refused above"),
                }, epoch);
                (Some(at.clone()), at)
            }
        };
        let mut got = run.got;
        got.truncate(n);
        got.reverse();
        Ok(Page { messages: self.finish(read, &info, got)?, older, newer, upto, hub })
    }

    /// A page around `at`, wherever it is in the place's order (chat.md 4): about half the page
    /// older than it, it, and the rest newer; fewer on one side, more on the other. A message
    /// the scope may not read, of another place, or not here, is no such message.
    pub fn read_around(&self, read: &B::View<'_>, scope: &Scope, place: Place, at: MessageId, limit: u32, hub: Hub) -> Result<Page> {
        let (info, epoch) = self.open(read, scope, &place, &hub, None)?;
        let limit = limit.clamp(1, MOST_PER_PAGE);
        let root = place.root.as_ref();
        let Some((mut m, orders)) = self.b.messages_in(OWN, read, std::slice::from_ref(&at), CUT)?.pop() else { return refuse(Refusal::NoSuchMessage) };
        let in_place = m.place == place || (place.root.as_ref() == Some(&m.id) && m.place == Place::main(place.channel.clone()));
        if !in_place || m.project != info.key.project || !Self::holds(&scope.read, &info, Holds::Message(&m.id, &m.place)) {
            return refuse(Refusal::NoSuchMessage);
        }
        m.pos = orders.iter().find(|(by, _)| *by == info.orderer).map(|(_, pos)| *pos);
        // Back from just before it, and on from just after it: placed, by `pos` and then the
        // whole tail; in the tail, through the tail and then the placed, or on through the tail.
        let (from, pos, tail) = match m.pos {
            Some(q) => (Mark::Placed(q), q, None),
            None => {
                let top = self.b.top(OWN, read, &info.key, &info.orderer)?;
                let from = match TailKey::of(&m) {
                    TailKey::Ord { ord, created_at, id } => Mark::TailOrd { ord, created_at, id, top },
                    TailKey::Rest { created_at, id } => Mark::TailRest { created_at, id, top },
                };
                (from, top, Some(TailKey::of(&m)))
            }
        };
        let seen = self.b.last_arrival(OWN, read, &info.key, root)?;
        let older = self.back(read, &info, root, Some(&from), limit)?;
        let (newer, placed) = self.forward(read, &info, root, pos, tail.as_ref(), limit)?;
        let room = limit as usize - 1;
        let take_new = newer.len().min(room - older.got.len().min(room / 2));
        let take_old = older.got.len().min(room - take_new);
        let older_cursor = if older.got.len() > take_old {
            Some(Cursor(if take_old == 0 { from } else { older.older(take_old - 1) }, epoch))
        } else {
            None
        };
        let more = newer.len() > take_new;
        let upto = Cursor(past(pos, tail, &newer[..take_new], placed.min(take_new), more, seen), epoch);
        let mut got: Vec<Message> = older.got.into_iter().take(take_old).collect();
        got.reverse();
        got.push(m);
        got.extend(newer.into_iter().take(take_new));
        Ok(Page { messages: self.finish(read, &info, got)?, older: older_cursor, newer: more.then(|| upto.clone()), upto, hub })
    }

    /// A page forward from `after`, a `newer` or an `upto` a page gave (chat.md 4): through
    /// the order, the placed past its first position, then the tail past its second; at the
    /// end, the placed past its `pos` and then every message that came here after it and is
    /// not placed past that `pos`. A backward cursor is refused, and one whose message is
    /// gone.
    pub fn read_after(&self, read: &B::View<'_>, scope: &Scope, place: Place, after: Cursor, limit: u32, hub: Hub) -> Result<Page> {
        let (info, epoch) = self.open(read, scope, &place, &hub, Some(&after))?;
        let limit = limit.clamp(1, MOST_PER_PAGE);
        let root = place.root.as_ref();
        let (pos, tail, seen) = match &after.0 {
            Mark::After { pos, tail, seen } => (*pos, tail.clone().map_or(TailAt::Start, TailAt::After), seen.clone()),
            Mark::Arrived { pos, seen } => (*pos, TailAt::End, seen.clone()),
            _ => return refuse(Refusal::WrongWay),
        };
        let (got, more, upto) = self.onward(read, &info, root, pos, tail, seen, limit)?;
        let upto = Cursor(upto, epoch);
        // Where its first message stands, back: reading from it may find nothing older.
        let older = got.first().map(|m| match m.pos {
            Some(q) => Cursor(Mark::Placed(q), epoch),
            None => Cursor(
                match TailKey::of(m) {
                    TailKey::Ord { ord, created_at, id } => Mark::TailOrd { ord, created_at, id, top: pos },
                    TailKey::Rest { created_at, id } => Mark::TailRest { created_at, id, top: pos },
                },
                epoch,
            ),
        });
        Ok(Page { messages: self.finish(read, &info, got)?, older, newer: more.then(|| upto.clone()), upto, hub })
    }

    /// One message, whole.
    pub fn full(&self, read: &B::View<'_>, scope: &Scope, message: MessageId) -> Result<Message> {
        let Some(m) = self.b.message(OWN, read, &message, None)? else { return refuse(Refusal::NoSuchMessage) };
        match self.info_of(read, &m)? {
            Read::NotHere(_) => refuse(Refusal::NotHere),
            Read::Here(Some(info)) if Self::holds(&scope.read, &info, Holds::Message(&m.id, &m.place)) => Ok(self.b.message(OWN, read, &message, Some(&info.orderer))?.unwrap_or(m)),
            Read::Here(_) => refuse(Refusal::OutOfScope),
        }
    }

    /// Several messages by id, each as a page gives it: a long text as its beginning, marked
    /// long; with its place in its channel's order (chat.md 4,
    /// `beginnings`). The scope is checked for each message on its own: one it may not read
    /// and one that is not here (or whose channel's intent is not) are left out alike, and
    /// neither is an error: the page asks again when chat's records change. In the order
    /// asked. One read for the batch, and `team_of` once per channel; at most
    /// [`MOST_PER_PAGE`] ids.
    pub fn beginnings(&self, read: &B::View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<Message>> {
        if messages.len() > MOST_PER_PAGE as usize {
            return refuse(Refusal::TooMany);
        }
        if messages.is_empty() {
            return Ok(Vec::new());
        }
        let mut channels: Vec<(Channel, Read<Option<Info>>)> = Vec::new();
        let mut seen: Vec<Message> = Vec::new();
        for (mut m, orders) in self.b.messages_in(OWN, read, messages, CUT)? {
            let info = match channels.iter().find(|(c, _)| *c == m.place.channel) {
                Some((_, info)) => info.clone(),
                None => {
                    let info = self.info(read, &m.place.channel)?;
                    channels.push((m.place.channel.clone(), info.clone()));
                    info
                }
            };
            let Read::Here(Some(info)) = info.map(|i| i.filter(|i| i.key.project == m.project)) else { continue };
            if !Self::holds(&scope.read, &info, Holds::Message(&m.id, &m.place)) {
                continue;
            }
            m.pos = orders.iter().find(|(by, _)| *by == info.orderer).map(|(_, pos)| *pos);
            if m.long {
                m.text = text::beginning(&m.text);
            }
            seen.push(m);
        }
        Ok(messages.iter().filter_map(|id| seen.iter().find(|m| &m.id == id).cloned()).collect())
    }

    /// The user's unread messages, per place that has any (chat.md 3.3). Each place's count
    /// starts at the user's read position there, so a place read to its end costs one probe.
    pub fn unread(&self, read: &B::View<'_>, scope: &Scope) -> Result<Vec<Unread>> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let mut all = Vec::new();
        let mut after = None;
        let mut known: Option<(ChannelKey, Read<Option<Info>>)> = None;
        while let Some(place) = self.b.mention_place_after(OWN, read, after.as_ref().map_or(MentionFrom::Start, MentionFrom::After))? {
            let channel = match &place.channel.intent {
                Some(i) => Channel::Intent(i.clone()),
                None => Channel::Project(place.channel.project.clone()),
            };
            if known.as_ref().is_none_or(|(k, _)| *k != place.channel) {
                known = Some((place.channel.clone(), self.info(read, &channel)?));
            }
            let at = Place { channel, root: place.root.clone() };
            // A place whose channel's intent is not here yet is counted when it is.
            if let Some((_, Read::Here(Some(info)))) = &known
                && info.key == place.channel
                && info.orderer == place.orderer
                && Self::holds(&scope.read, info, Holds::Place(&at))
            {
                let count = self.b.unread_in(OWN, read, &place)?;
                if count > 0 {
                    all.push(Unread { place: at, count });
                }
            }
            after = Some(place);
        }
        Ok(all)
    }

    /// The user's unread messages themselves, in pages (chat.md 4, `unread_messages`;
    /// permissions.md R15 says which, R14 reads each): in the mention index's order, by
    /// conversation and then `pos`, after `after`. A place the scope may not read, or whose
    /// channel's intent is not here, is left out.
    pub fn unread_messages(&self, read: &B::View<'_>, scope: &Scope, within: Within, after: Option<UnreadAt>, limit: u32, hub: Hub) -> Result<Unreads> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        if hub != scope.hub {
            return refuse(Refusal::OtherPageMachine);
        }
        let limit = limit.clamp(1, MOST_PER_PAGE);
        let want = limit as usize + 1;
        let epoch = self.b.epoch(OWN, read)?;
        if after.as_ref().is_some_and(|a| a.epoch != epoch) {
            return refuse(Refusal::Gone);
        }
        let start = after.map(|a| (MentionPlace { channel: ChannelKey { project: a.project, intent: a.intent }, root: a.root, orderer: a.orderer }, a.pos, a.id));
        // The position names its row: one whose message is no longer at its place is refused
        // (rule 4), whatever the read position did since; and one read in another content
        // epoch, above.
        if let Some((place, pos, id)) = &start
            && !self.b.unread_at(OWN, read, place, *pos, id)?
        {
            return refuse(Refusal::Gone);
        }
        let start = start.map(|(place, pos, _)| (place, pos));
        let mut rows: Vec<(MentionPlace, Info, Message)> = Vec::new();
        let mut known: Option<(ChannelKey, Read<Option<Info>>)> = None;
        // Each place's rows, when the scope reads the place and its channel is here.
        let mut take = |rows: &mut Vec<(MentionPlace, Info, Message)>, place: &MentionPlace, from: Pos| -> Result<()> {
            let channel = match &place.channel.intent {
                Some(i) => Channel::Intent(i.clone()),
                None => Channel::Project(place.channel.project.clone()),
            };
            if known.as_ref().is_none_or(|(k, _)| *k != place.channel) {
                known = Some((place.channel.clone(), self.info(read, &channel)?));
            }
            let at = Place { channel, root: place.root.clone() };
            if let Some((_, Read::Here(Some(info)))) = &known
                && info.key == place.channel
                && info.orderer == place.orderer
                && Self::holds(&scope.read, info, Holds::Place(&at))
            {
                for m in self.b.unread_rows(OWN, read, place, from, (want - rows.len()) as u32, CUT)? {
                    rows.push((place.clone(), info.clone(), m));
                }
            }
            Ok(())
        };
        match &within {
            Within::Place(p) => {
                if let Read::Here(Some(info)) = self.info(read, &p.channel)? {
                    let place = MentionPlace { channel: info.key, root: p.root.clone(), orderer: info.orderer };
                    let from = match start {
                        Some((s, pos)) if s == place => pos,
                        Some(_) => return refuse(Refusal::WrongWay),
                        None => 0,
                    };
                    take(&mut rows, &place, from)?;
                }
            }
            Within::Project(_) | Within::All => {
                let project = match &within {
                    Within::Project(p) => Some(p),
                    _ => None,
                };
                let mut last = None;
                if let Some((s, pos)) = start {
                    if project.is_some_and(|p| *p != s.channel.project) {
                        return refuse(Refusal::WrongWay);
                    }
                    take(&mut rows, &s, pos)?;
                    last = Some(s);
                }
                while rows.len() < want {
                    let from = match (&last, project) {
                        (Some(l), _) => MentionFrom::After(l),
                        (None, Some(p)) => MentionFrom::Project(p),
                        (None, None) => MentionFrom::Start,
                    };
                    let Some(place) = self.b.mention_place_after(OWN, read, from)? else { break };
                    if project.is_some_and(|p| *p != place.channel.project) {
                        break;
                    }
                    take(&mut rows, &place, 0)?;
                    last = Some(place);
                }
            }
        }
        let more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        let next = match rows.last() {
            Some((place, _, m)) if more => Some(UnreadAt {
                project: place.channel.project.clone(),
                intent: place.channel.intent.clone(),
                root: place.root.clone(),
                orderer: place.orderer.clone(),
                pos: m.pos.expect("an unread row has its pos"),
                id: m.id.clone(),
                epoch,
            }),
            _ => None,
        };
        // Each place's rows finished together: a long text's beginning, a root's count.
        let mut messages = Vec::with_capacity(rows.len());
        let mut rows = rows.into_iter().peekable();
        while let Some((place, info, m)) = rows.next() {
            let mut group = vec![m];
            while let Some((_, _, m)) = rows.next_if(|(p, _, _)| *p == place) {
                group.push(m);
            }
            messages.extend(self.finish(read, &info, group)?);
        }
        Ok(Unreads { messages, next, hub })
    }

    /// The user's page hears of every change to chat's records after it commits.
    pub fn subscribe(&self, scope: &Scope) -> Result<Subscription> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let slot = Arc::new(Slot { pending: Mutex::new(None), ready: Condvar::new() });
        self.subscribers.lock().unwrap_or_else(PoisonError::into_inner).push(Arc::downgrade(&slot));
        Ok(Subscription(slot))
    }

    /// The module's own reaction, in a unit of `side`: places at most `limit` messages that
    /// another stream wrote in the channels `side` orders (the project channels for the page
    /// machine's side, a machine's intents' channels for it), in the order the user wrote
    /// inputs in; answers how many. The reaction calls it again, in a new unit, while it
    /// answers `limit`. Safe to run again.
    pub fn order_arrived(&self, tx: &mut B::Unit<'_>, side: &Side, limit: u32) -> Result<u32> {
        let intents = matches!(side, Side::Machine(_));
        let mut placed = 0;
        let mut after: Option<ChannelKey> = None;
        while placed < limit {
            let Some(channel) = self.b.channel_after(OWN, B::view(tx), intents, after.as_ref())? else { break };
            let mine = match (&channel.intent, side) {
                (None, Side::Project) => true,
                // Not here yet: placed by a later run, when the intent's row has come.
                (Some(i), Side::Machine(me)) => match (self.team_of)(&self.b, B::view(tx), i)? {
                    Read::Here(t) => t.is_some_and(|(project, team)| project == channel.project && team == *me),
                    Read::NotHere(_) => false,
                },
                _ => false,
            };
            if mine {
                placed += self.b.place_arrived(OWN, tx, &channel, side, limit - placed)?;
            }
            after = Some(channel);
        }
        Ok(placed)
    }
}

/// The order number `post` writes (chat.md 2; delivery.md 6): of a message to an agent or a
/// role, from who writes it: the user and the system 1000, a manager 2000, a teamlead 3000, a
/// worker 4000. None for the user as recipient and for no recipient.
fn order_no(who: &Who, recipient: Option<&Recipient>) -> Option<u32> {
    match recipient {
        None | Some(Recipient::Human) => None,
        Some(_) => Some(match who {
            Who::Human | Who::System => 1000,
            Who::Agent { role: Role::Manager, .. } => 2000,
            Who::Agent { role: Role::Teamlead, .. } => 3000,
            Who::Agent { role: Role::Worker, .. } => 4000,
        }),
    }
}

/// Whether the recipient and its side fit each other and the channel (chat.md 2).
fn fits(info: &Info, recipient: Option<&Recipient>, side: Option<&Side>) -> Result<()> {
    match (recipient, side) {
        (None | Some(Recipient::Human), None) => Ok(()),
        (None | Some(Recipient::Human), Some(_)) => refuse(Refusal::Routing("no side answers for the user or for nobody")),
        (Some(Recipient::Manager), Some(Side::Project)) => Ok(()),
        (Some(Recipient::Manager), _) => refuse(Refusal::Routing("the manager answers on the page machine's side")),
        (Some(Recipient::Teamlead), Some(s)) if info.key.intent.is_some() && *s == info.orderer => Ok(()),
        (Some(Recipient::Teamlead), _) => refuse(Refusal::Routing("the teamlead is an intent channel's, on its team's machine")),
        (Some(Recipient::Agent(_)), Some(_)) => Ok(()),
        (Some(Recipient::Agent(_)), None) => refuse(Refusal::Routing("a recipient agent needs the side that answers for it")),
    }
}

/// Whether the user may re-send `m` (chat.md 4, `resend`), as decision 71 read it before
/// decision 113 set resending aside: only the user's own message, whose delivery did not get
/// through (`ended_unseen`, `delivery`'s word), once per message (a resend is itself
/// eligible).
fn resendable(m: &Message, ended_unseen: bool, resent_already: bool) -> Result<()> {
    if m.author != Author::Human {
        return refuse(Refusal::NotResendable("only the user's own message is resent"));
    }
    if !ended_unseen {
        return refuse(Refusal::NotResendable("its delivery got through or has not ended"));
    }
    if resent_already {
        return refuse(Refusal::NotResendable("it was resent already"));
    }
    Ok(())
}

/// The forward cursor past `taken` (the first `placed` of them placed) through the order, from
/// the two positions given: through the order while more remains; at the end, through arrival
/// from `seen`, the newest arrival when the reading forward began (chat.md 4), so what arrived
/// during it is read again rather than lost.
fn past(mut pos: Pos, mut tail: Option<TailKey>, taken: &[Message], placed: usize, more: bool, seen: Option<Arrival>) -> Mark {
    for (i, m) in taken.iter().enumerate() {
        if i < placed {
            pos = m.pos.expect("a placed message has its pos");
        } else {
            tail = Some(TailKey::of(m));
        }
    }
    if more { Mark::After { pos, tail, seen } } else { Mark::Arrived { pos, seen } }
}

/// The order a page shows messages in: the placed by `pos`, then the unplaced tail in its
/// order.
fn shown(a: &Message, b: &Message) -> std::cmp::Ordering {
    use std::cmp::Ordering::{Equal, Greater, Less};
    match (a.pos, b.pos) {
        (Some(p), Some(q)) => p.cmp(&q),
        (Some(_), None) => Less,
        (None, Some(_)) => Greater,
        (None, None) => {
            let (x, y) = (TailKey::of(a), TailKey::of(b));
            if x.after(&y) {
                Greater
            } else if y.after(&x) {
                Less
            } else {
                Equal
            }
        }
    }
}
