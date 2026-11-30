//! Chat of the next model (docs/design/next/chat.md): channels and threads, messages with
//! at most one @, the three orders, delivery to agents with its receipts, the user's read
//! position.
//!
//! The crate knows no task, agent, intent or page. What it cannot look up reaches it as
//! arguments: [`Scope`] (who acts, what it may read and where it may post, the page machine
//! now), [`Routing`] (the recipient and its side, the input's `ord`), the author's turn. Its
//! rules are generic over the backend and see only chat's port, [`ChatStore`], in
//! [`store`]; the module [`sqlite`] implements it for the SQLite backend and is the only
//! one that names `workriver-store`.
//!
//! State it owns: its four tables (behind the port) and, in memory, the subscribers.

pub mod sqlite;
pub mod store;

mod model;
mod text;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use workriver_unit::Side;

pub use model::*;
pub use store::{ChatChanged, ChatStore};

use store::{ChannelKey, Cut, NewMessage, Waiting};

/// The most messages one read returns (perf.md 3 item 1: pages of 50; no call reads a whole
/// channel).
pub const MOST_PER_PAGE: u32 = 200;

const CUT: Cut = Cut { whole_up_to: text::LONG, beginning: text::BEGINNING_CHARS };

/// Chat over a backend that implements its port. It holds the backend and its subscribers.
pub struct Chat<B: ChatStore> {
    b: Arc<B>,
    /// The user's pages listening for changes; a closed one is dropped at the next notice.
    subscribers: Arc<Mutex<Vec<Sender<ChatChanged>>>>,
}

/// The changes the user's page hears of, after each commit; each says where to look.
pub struct Subscription(Receiver<ChatChanged>);

impl Subscription {
    /// A change heard already, if any.
    pub fn try_next(&self) -> Option<ChatChanged> {
        self.0.try_recv().ok()
    }

    /// The next change, waiting at most `wait`.
    pub fn next_within(&self, wait: Duration) -> Option<ChatChanged> {
        self.0.recv_timeout(wait).ok()
    }
}

impl<B: ChatStore> Chat<B> {
    /// Chat over `b`; it watches chat's records for its subscribers.
    pub fn new(b: Arc<B>) -> Chat<B> {
        let subscribers: Arc<Mutex<Vec<Sender<ChatChanged>>>> = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&subscribers);
        b.watch(Box::new(move |c| heard.lock().unwrap_or_else(PoisonError::into_inner).retain(|s| s.send(c).is_ok())));
        Chat { b, subscribers }
    }

    pub fn backend(&self) -> &B {
        &self.b
    }

    /// Posts a message in the caller's unit and returns its id (chat.md sections 2 and 3).
    ///
    /// `place` none: an agent answers in the place of the message that started its turn,
    /// only when `turn` is certain and that turn is the one a delivery was bound to.
    #[allow(clippy::too_many_arguments)]
    pub fn post(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Option<Place>, text: &str, routing: Routing, turn: AuthorTurn, record: Option<RecordRef>) -> Result<MessageId> {
        let author = scope.who.author();
        if let Some(t) = &turn.0
            && scope.agent().is_none_or(|(id, _)| *id != t.agent)
        {
            return refuse(Refusal::TurnOfAnother);
        }
        let bound = match &turn.0 {
            Some(t) => self.b.bound_to(B::view(tx), t)?,
            None => None,
        };
        let place = match (place, &bound) {
            (Some(p), _) => p,
            (None, Some(b)) => b.place.clone(),
            (None, None) => return refuse(Refusal::NoPlace),
        };
        let Some(area) = scope.posting(&place) else { return refuse(Refusal::OutOfScope) };
        if let Some(root) = &place.root {
            match self.b.message(B::view(tx), root, None)? {
                None => return refuse(Refusal::RootElsewhere),
                Some(r) if r.place.channel != place.channel || r.project != *area.project() => return refuse(Refusal::RootElsewhere),
                Some(r) if r.place.root.is_some() => return refuse(Refusal::RootIsReply),
                Some(_) => {}
            }
        }
        let text = text::clean(text);
        if text.trim().is_empty() {
            return refuse(Refusal::EmptyText);
        }
        let (recipient, side) = route(&scope.who, area, routing.recipient, routing.side)?;
        let channel = key(area);
        let id = self.b.put_message(tx, &NewMessage {
            channel: &channel,
            root: place.root.as_ref(),
            author: &author,
            turn: turn.0.as_ref().map(|t| (t.generation, t.n)),
            kind: if record.is_some() { Kind::System } else { Kind::Text },
            text: &text,
            record: record.as_ref(),
            recipient: recipient.as_ref(),
            side: side.as_ref(),
            ord: routing.ord,
        })?;
        self.b.place(tx, &id, &area.orderer())?;
        // A post that certainly belongs to a turn that ended without a visible answer.
        if let Some(b) = bound
            && b.receipt.outcome == Some(Outcome::Ended)
            && b.place == place
        {
            self.b.put_receipt(tx, &b.key, &Receipt { outcome: Some(Outcome::Answered), ..b.receipt })?;
        }
        Ok(id)
    }

    /// The user asks to void a message of theirs that has no receipt yet (inputs.md 1.5);
    /// the side that answers decides.
    pub fn request_void(&self, tx: &mut B::Unit<'_>, scope: &Scope, message: MessageId) -> Result<()> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let Some(m) = self.b.message(B::view(tx), &message, None)? else { return refuse(Refusal::NoSuchMessage) };
        if !scope.may_read(&m.id, &m.place) {
            return refuse(Refusal::OutOfScope);
        }
        let Some(recipient) = m.recipient.clone().filter(|r| *r != Recipient::Human) else { return refuse(Refusal::NotVoidable) };
        if m.author != Author::Human || self.b.receipt(B::view(tx), &DeliveryKey { message: m.id.clone(), recipient })?.is_some() {
            return refuse(Refusal::NotVoidable);
        }
        if !m.void_requested {
            self.b.void(tx, &message)?;
        }
        Ok(())
    }

    /// Moves the user's read position of a place (chat.md 3.3), under the page machine the
    /// page was loaded under.
    pub fn mark_read(&self, tx: &mut B::Unit<'_>, scope: &Scope, place: Place, upto: Pos, hub: Hub) -> Result<()> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        if hub != scope.hub {
            return refuse(Refusal::OtherPageMachine);
        }
        let Some(area) = scope.reading(&place) else { return refuse(Refusal::OutOfScope) };
        Ok(self.b.put_read(tx, &key(area), place.root.as_ref(), upto)?)
    }

    /// The next message to hand to the idle agent, or none: one, never a list, and none while
    /// an earlier delivery to it is accepted and not yet issued (chat.md 3 and 4).
    ///
    /// Inputs of the page machine's side first, by `ord`; then the others: within a channel
    /// by `pos`, between channels by time, then id.
    pub fn next_for(&self, read: &B::View<'_>, scope: &Scope, agent: AgentId) -> Result<Option<Pending>> {
        let Some((id, role)) = scope.agent() else { return refuse(Refusal::Delivery("the scope is not the agent's")) };
        if *id != agent {
            return refuse(Refusal::Delivery("the scope is not the agent's"));
        }
        if self.b.has_unissued(read, &agent)? {
            return Ok(None);
        }
        let managed: Vec<ProjectId> = match role {
            Role::Manager => scope.read.iter().filter(|a| matches!(a, Area::Project(_))).map(|a| a.project().clone()).collect(),
            _ => Vec::new(),
        };
        let led: Vec<ChannelKey> = match role {
            Role::Teamlead => scope.read.iter().filter(|a| matches!(a, Area::Intent { .. })).map(key).collect(),
            _ => Vec::new(),
        };
        let Some(next) = first(self.b.waiting(read, &agent, &managed, &led)?) else { return Ok(None) };
        let key = DeliveryKey { message: next.id.clone(), recipient: next.recipient.clone() };
        let message = self.b.message(read, &next.id, None)?.filter(|m| scope.may_read(&m.id, &m.place));
        Ok(Some(Pending { key, message }))
    }

    /// The recipient's side takes the delivery up for `agent` in `generation` (inputs.md
    /// 1.3 step 1) and answers what it recorded. Accepting asks the scope again: a message
    /// the agent may no longer read is `not_visible`; a voided one is `voided`. A receipt
    /// that exists is kept as it is.
    pub fn accept(&self, tx: &mut B::Unit<'_>, scope: &Scope, d: DeliveryKey, agent: AgentId, generation: u32, outcome: Accept) -> Result<Accept> {
        let Some(m) = self.b.message(B::view(tx), &d.message, None)? else { return refuse(Refusal::NoSuchMessage) };
        if m.recipient.as_ref() != Some(&d.recipient) {
            return refuse(Refusal::Delivery("the message has another recipient"));
        }
        if let Some(r) = self.b.receipt(B::view(tx), &d)? {
            return Ok(match r.progress {
                Progress::NotAccepted => Accept::NotAccepted(r.reason.unwrap_or(Reason::NoTarget)),
                _ => Accept::Accepted,
            });
        }
        let Some((id, role)) = scope.agent() else { return refuse(Refusal::Delivery("the scope is not the agent's")) };
        let fits = match &d.recipient {
            Recipient::Agent(named) => *named == agent,
            Recipient::Manager => role == Role::Manager,
            Recipient::Teamlead => role == Role::Teamlead,
            Recipient::Human => false,
        };
        if *id != agent || !fits {
            return refuse(Refusal::Delivery("the agent is not the message's recipient"));
        }
        if let Accept::NotAccepted(r) = outcome
            && r.is_unconfirmed()
        {
            return refuse(Refusal::Delivery("not a reason for not accepting"));
        }
        let decided = if m.void_requested {
            Accept::NotAccepted(Reason::Voided)
        } else if !scope.may_read(&m.id, &m.place) {
            Accept::NotAccepted(Reason::NotVisible)
        } else {
            outcome
        };
        let (progress, reason) = match decided {
            Accept::Accepted => (Progress::Accepted, None),
            Accept::NotAccepted(r) => (Progress::NotAccepted, Some(r)),
        };
        self.b.put_receipt(tx, &d, &Receipt { agent, generation, turn: None, progress, reason, outcome: None })?;
        Ok(decided)
    }

    /// The runtime confirms the prompt was given and started `turn`: the turn is bound now,
    /// from what the runtime returned (inputs.md 1.3 step 4). A final `unconfirmed` may
    /// become `confirmed` this way; nothing else changes a final receipt.
    pub fn confirm(&self, tx: &mut B::Unit<'_>, d: DeliveryKey, turn: Turn, outcome: Confirm) -> Result<()> {
        let Confirm::Handed = outcome;
        let Some(r) = self.b.receipt(B::view(tx), &d)? else { return refuse(Refusal::Delivery("no receipt to confirm")) };
        if r.agent != turn.agent || r.generation != turn.generation {
            return refuse(Refusal::Delivery("the turn is of another agent or generation"));
        }
        match r.progress {
            Progress::NotAccepted => refuse(Refusal::Delivery("the delivery was not accepted")),
            Progress::Confirmed if r.turn == Some(turn.n) => Ok(()),
            Progress::Confirmed => refuse(Refusal::Delivery("the delivery is bound to another turn")),
            Progress::Accepted | Progress::Unconfirmed => {
                let bound = Receipt { turn: Some(turn.n), progress: Progress::Confirmed, reason: None, outcome: Some(Outcome::Handed), ..r };
                Ok(self.b.put_receipt(tx, &d, &bound)?)
            }
        }
    }

    /// The delivery ended without a confirmation, final, with its code (inputs.md 1.2). Only
    /// an accepted delivery changes.
    pub fn end_unconfirmed(&self, tx: &mut B::Unit<'_>, d: DeliveryKey, reason: Reason) -> Result<()> {
        if !reason.is_unconfirmed() {
            return refuse(Refusal::Delivery("not a reason for ending unconfirmed"));
        }
        let Some(r) = self.b.receipt(B::view(tx), &d)? else { return refuse(Refusal::Delivery("no receipt to end")) };
        if r.progress != Progress::Accepted {
            return Ok(());
        }
        Ok(self.b.put_receipt(tx, &d, &Receipt { progress: Progress::Unconfirmed, reason: Some(reason), ..r })?)
    }

    /// A turn ended. It settles only the delivery it names, when that receipt's agent and
    /// generation are the turn's and no other turn is bound to it (chat.md 3.2): `answered`
    /// when the agent posted in that turn in the message's place; `not_answered` only when
    /// the sidecar saw the turn's posts completely; `ended` otherwise. A turn the harness
    /// started by itself (`by` none) settles nothing.
    pub fn turn_ended(&self, tx: &mut B::Unit<'_>, turn: Turn, by: Option<DeliveryKey>, posts: Posts) -> Result<()> {
        let Some(d) = by else { return Ok(()) };
        let Some(r) = self.b.receipt(B::view(tx), &d)? else { return Ok(()) };
        let matches = r.agent == turn.agent && r.generation == turn.generation && r.turn.is_none_or(|n| n == turn.n);
        if !matches || r.progress == Progress::NotAccepted {
            return Ok(());
        }
        let Some(m) = self.b.message(B::view(tx), &d.message, None)? else { return Ok(()) };
        let channel = ChannelKey { project: m.project.clone(), channel: m.place.channel.clone() };
        let found = if self.b.posted_in(B::view(tx), &channel, m.place.root.as_ref(), &turn)? {
            Outcome::Answered
        } else if posts == Posts::Complete {
            Outcome::NotAnswered
        } else {
            Outcome::Ended
        };
        let outcome = match (r.progress, r.outcome) {
            // Settled already: `ended` may still become `answered`, never `not_answered`.
            (Progress::Confirmed, Some(Outcome::Answered | Outcome::NotAnswered)) => return Ok(()),
            (Progress::Confirmed, Some(Outcome::Ended)) if found != Outcome::Answered => return Ok(()),
            _ => found,
        };
        let settled = Receipt { turn: Some(turn.n), progress: Progress::Confirmed, reason: None, outcome: Some(outcome), ..r };
        Ok(self.b.put_receipt(tx, &d, &settled)?)
    }

    /// One page of a place, oldest first: up to `limit` placed messages before `before`, and
    /// on the newest page the messages not placed yet (chat.md 3.1). A long text comes with
    /// its beginning only.
    pub fn read(&self, read: &B::View<'_>, scope: &Scope, place: Place, before: Option<Pos>, limit: u32, hub: Hub) -> Result<Page> {
        if hub != scope.hub {
            return refuse(Refusal::OtherPageMachine);
        }
        let Some(area) = scope.reading(&place) else { return refuse(Refusal::OutOfScope) };
        let (channel, orderer) = (key(area), area.orderer());
        let limit = limit.clamp(1, MOST_PER_PAGE);
        let mut messages = self.b.page(read, &channel, place.root.as_ref(), &orderer, before, limit + 1, CUT)?;
        let more = messages.len() > limit as usize;
        messages.truncate(limit as usize);
        messages.reverse();
        let mut unplaced = match before {
            None => self.b.unplaced(read, &channel, place.root.as_ref(), &orderer, CUT)?,
            Some(_) => Vec::new(),
        };
        for m in messages.iter_mut().chain(unplaced.iter_mut()) {
            if m.long {
                m.text = text::beginning(&m.text);
            }
        }
        Ok(Page { messages, more, unplaced, hub })
    }

    /// One message, whole.
    pub fn full(&self, read: &B::View<'_>, scope: &Scope, message: MessageId) -> Result<Message> {
        let Some(m) = self.b.message(read, &message, None)? else { return refuse(Refusal::NoSuchMessage) };
        let Some(area) = scope.read.iter().find(|a| a.holds_message(&m.id, &m.place)) else { return refuse(Refusal::OutOfScope) };
        if m.project != *area.project() {
            return refuse(Refusal::OutOfScope);
        }
        Ok(self.b.message(read, &message, Some(&area.orderer()))?.unwrap_or(m))
    }

    /// The user's unread messages, per place that has any (chat.md 3.3).
    pub fn unread(&self, read: &B::View<'_>, scope: &Scope) -> Result<Vec<Unread>> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let mut all = Vec::new();
        let mut seen = HashSet::new();
        for area in scope.read.iter().filter(|a| !matches!(a, Area::Thread { .. })) {
            if !seen.insert(area.channel()) {
                continue;
            }
            for (root, count) in self.b.unread(read, &key(area), &area.orderer())? {
                all.push(Unread { place: Place { channel: area.channel(), root }, count });
            }
        }
        Ok(all)
    }

    /// The user's page hears of every change to chat's records after it commits.
    pub fn subscribe(&self, scope: &Scope) -> Result<Subscription> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let (tx, rx) = mpsc::channel();
        self.subscribers.lock().unwrap_or_else(PoisonError::into_inner).push(tx);
        Ok(Subscription(rx))
    }

    /// The module's own reaction: in a unit of a side that orders channels, places the
    /// messages of those channels that arrived from another stream, in the order the user
    /// wrote inputs in; answers how many. `scope` is workriver's own on that side; its post
    /// areas are the channels to look at. Safe to run again.
    pub fn order_arrived(&self, tx: &mut B::Unit<'_>, scope: &Scope) -> Result<u32> {
        let mut placed = 0;
        let mut seen = HashSet::new();
        for area in &scope.post {
            if seen.insert(area.channel()) {
                placed += self.b.place_arrived(tx, &key(area), &area.orderer())?;
            }
        }
        Ok(placed)
    }
}

fn key(area: &Area) -> ChannelKey {
    ChannelKey { project: area.project().clone(), channel: area.channel() }
}

/// The one recipient and its side (chat.md 2, "Who the recipient is").
fn route(who: &Who, area: &Area, recipient: Option<Recipient>, side: Option<Side>) -> Result<(Option<Recipient>, Option<Side>)> {
    let routed = match (who, recipient, side) {
        (Who::Human, None, None) => {
            let (r, s) = area.owner();
            (Some(r), Some(s))
        }
        (Who::Human, Some(Recipient::Human), _) => return refuse(Refusal::Routing("the user cannot @ the user")),
        (_, Some(Recipient::Human), None) => (Some(Recipient::Human), None),
        (_, None, None) => (None, None),
        (_, Some(Recipient::Manager), Some(Side::Project)) => (Some(Recipient::Manager), Some(Side::Project)),
        (_, Some(Recipient::Manager), _) => return refuse(Refusal::Routing("the manager answers on the page machine's side")),
        (_, Some(r @ (Recipient::Agent(_) | Recipient::Teamlead)), Some(s)) => (Some(r), Some(s)),
        (_, Some(Recipient::Human) | None, Some(_)) => return refuse(Refusal::Routing("no side answers for the user or for nobody")),
        (_, Some(_), None) => return refuse(Refusal::Routing("a recipient agent needs the side that answers for it")),
    };
    Ok(routed)
}

/// The hand-over order of chat.md 3 over what waits.
fn first(waiting: Vec<Waiting>) -> Option<Waiting> {
    if let Some(input) = waiting.iter().filter(|w| w.ord.is_some()).min_by_key(|w| w.ord) {
        return Some(input.clone());
    }
    // Each channel's earliest by its order, then the earliest of those by time and id.
    let mut heads: HashMap<&ChannelKey, &Waiting> = HashMap::new();
    for w in &waiting {
        let head = heads.entry(&w.channel).or_insert(w);
        let earlier = match (w.pos, head.pos) {
            (Some(a), Some(b)) => a < b,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => (&w.created_at, &w.id) < (&head.created_at, &head.id),
        };
        if earlier {
            *head = w;
        }
    }
    heads.into_values().min_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id))).cloned()
}
