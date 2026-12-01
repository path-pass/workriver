//! Chat of the next model (docs/design/next/chat.md): channels and threads, messages with
//! at most one @, the three orders, delivery to agents with its receipts, the user's read
//! position.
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
//! names `workriver-store`. State it owns: its four tables and one local table derived from
//! them, `chat_settled` (behind the port; NOTES, Deviations), and, in memory, the subscribers.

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

use store::{Addressed, Bound, ChannelKey, Code, Cut, InTurn as InTurnPlace, NewMessage, Own, Port, TailFrom, Waiting, answering};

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
                        *pending = Some(pending.map_or(c, |p| p.with(c)));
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
    fn info(&self, view: &B::View<'_>, channel: &Channel) -> Result<Option<Info>> {
        Ok(match channel {
            Channel::Project(p) => Some(Info { key: ChannelKey { project: p.clone(), intent: None }, orderer: Side::Project }),
            Channel::Intent(i) => (self.team_of)(&self.b, view, i)?.map(|(project, team)| Info { key: ChannelKey { project, intent: Some(i.clone()) }, orderer: Side::Machine(team) }),
        })
    }

    /// The channel of a stored message (its project is stored with it).
    fn info_of(&self, view: &B::View<'_>, m: &Message) -> Result<Option<Info>> {
        Ok(self.info(view, &m.place.channel)?.filter(|i| i.key.project == m.project))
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
            Some(info) if Self::holds(places, &info, Holds::Place(place)) => Ok(info),
            _ => refuse(Refusal::OutOfScope),
        }
    }

    /// Whether `scope` may read the message now.
    fn may_read(&self, view: &B::View<'_>, scope: &Scope, m: &Message) -> Result<bool> {
        Ok(self.info_of(view, m)?.is_some_and(|info| Self::holds(&scope.read, &info, Holds::Message(&m.id, &m.place))))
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
            resend_of: None,
        })?;
        self.b.place(OWN, tx, &id, &info.orderer)?;
        // A post that certainly belongs to a turn that ended without a visible answer.
        if let Some(t) = &turn.0
            && let Bound::One(b) = self.b.bound_to(OWN, B::view(tx), t)?
            && b.receipt.outcome == Some(Outcome::Ended)
            && b.place == Some((info.key.clone(), place.root.clone()))
        {
            self.b.put_receipt(OWN, tx, &b.key, &Receipt { outcome: Some(Outcome::Answered), ..b.receipt })?;
        }
        Ok(id)
    }

    /// The user re-sends their own message whose delivery ended final and possibly unseen
    /// (chat.md 4, `resend`): a new message in the same place, with the same text and
    /// recipient, `resend_of` the original.
    pub fn resend(&self, tx: &mut B::Unit<'_>, scope: &Scope, message: MessageId, routing: Routing) -> Result<MessageId> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let view = B::view(tx);
        let Some(m) = self.b.message(OWN, view, &message, None)? else { return refuse(Refusal::NoSuchMessage) };
        let info = match self.info_of(view, &m)? {
            Some(info) if Self::holds(&scope.post, &info, Holds::Message(&m.id, &m.place)) => info,
            _ => return refuse(Refusal::OutOfScope),
        };
        resendable(&m, self.b.resent(OWN, view, &m.id)?)?;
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
            resend_of: Some(&m.id),
        })?;
        self.b.place(OWN, tx, &id, &info.orderer)?;
        Ok(id)
    }

    /// The user asks to void a message of theirs that has no receipt yet (inputs.md 1.5);
    /// the side that answers decides.
    pub fn request_void(&self, tx: &mut B::Unit<'_>, scope: &Scope, message: MessageId) -> Result<()> {
        if scope.who != Who::Human {
            return refuse(Refusal::NotTheUser);
        }
        let Some(m) = self.b.message(OWN, B::view(tx), &message, None)? else { return refuse(Refusal::NoSuchMessage) };
        if !self.may_read(B::view(tx), scope, &m)? {
            return refuse(Refusal::OutOfScope);
        }
        if m.author != Author::Human || m.recipient.is_none() || m.recipient == Some(Recipient::Human) || m.receipt.is_some() {
            return refuse(Refusal::NotVoidable);
        }
        if !m.void_requested {
            self.b.void(OWN, tx, &message)?;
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
        let info = self.reach(B::view(tx), &scope.read, &place)?;
        Ok(self.b.put_read(OWN, tx, &info.key, place.root.as_ref(), upto)?)
    }

    /// The messages written in P that name `side` and have no receipt, by `ord`, after
    /// `after`, at most `limit`; none while inputs are held (chat.md 4, `waiting`).
    pub fn waiting(&self, read: &B::View<'_>, side: &Side, inputs: Inputs, after: Option<Ord>, limit: u32) -> Result<Vec<Pending>> {
        if inputs == Inputs::Held || limit == 0 {
            return Ok(Vec::new());
        }
        let found = self.b.inputs_for(OWN, read, side, after, limit.min(MOST_PER_PAGE))?;
        found.into_iter().map(|w| Ok(Pending { key: DeliveryKey { message: w.id.clone(), recipient: w.recipient }, input: true, ord: w.ord, message: self.b.message(OWN, read, &w.id, None)? })).collect()
    }

    /// The next message to hand to the agent of `scope`, or none: one, never a list, and none
    /// while a delivery to it is in progress (chat.md 3 and 4).
    ///
    /// Inputs written in P first, by `ord` (passed over while held); then the others: the
    /// earliest by time and id, and of its channel the earliest by `pos`.
    pub fn next_for(&self, read: &B::View<'_>, scope: &Scope, inputs: Inputs) -> Result<Option<Pending>> {
        let Some((agent, role)) = scope.agent() else { return refuse(Refusal::Delivery("the scope is not an agent's")) };
        if self.b.busy(OWN, read, agent)? {
            return Ok(None);
        }
        // A role's messages wait here only when they name the side that answers for it now: a
        // message for the teamlead of a team that moved names the former machine, which alone
        // writes its receipt (chat.md 3.2); it is not offered here and does not block.
        let mut who = vec![Addressed { recipient: Recipient::Agent(agent.clone()), project: None, intent: None, side: None }];
        match (role, &scope.read) {
            (Role::Manager, Places::Project(p)) => who.push(Addressed { recipient: Recipient::Manager, project: Some(p.clone()), intent: None, side: Some(Side::Project) }),
            (Role::Teamlead, Places::Intent(i)) => {
                if let Some(info) = self.info(read, &Channel::Intent(i.clone()))? {
                    who.push(Addressed { recipient: Recipient::Teamlead, project: Some(info.key.project), intent: Some(i.clone()), side: Some(info.orderer) });
                }
            }
            _ => {}
        }
        let mut next: Option<Waiting> = None;
        if inputs == Inputs::Open {
            for w in &who {
                if let Some(c) = self.b.first_input(OWN, read, w)?
                    && next.as_ref().is_none_or(|n| c.ord < n.ord)
                {
                    next = Some(c);
                }
            }
        }
        if next.is_none() {
            next = self.spoken_head(read, &who)?;
        }
        let Some(next) = next else { return Ok(None) };
        let message = match self.b.message(OWN, read, &next.id, None)? {
            Some(m) if self.may_read(read, scope, &m)? => Some(m),
            _ => None,
        };
        Ok(Some(Pending { key: DeliveryKey { message: next.id, recipient: next.recipient }, input: next.ord.is_some(), ord: next.ord, message }))
    }

    /// The hand-over order of the messages written in machine streams (chat.md 3): within a
    /// channel the `pos` its orderer gave them and nothing else (an unplaced one after the
    /// placed); between channels each channel's head by time, then id. A role's
    /// code is sought only in the channels its scope's rule covers. Messages its orderer has not
    /// placed, and those of a channel whose orderer cannot be found now, come by time and id.
    fn spoken_head(&self, read: &B::View<'_>, who: &[Addressed]) -> Result<Option<Waiting>> {
        let mut heads: Vec<Waiting> = Vec::new();
        let mut seen: Vec<ChannelKey> = Vec::new();
        for w in who {
            for channel in self.b.spoken_channels(OWN, read, w)? {
                if seen.contains(&channel) {
                    continue;
                }
                seen.push(channel.clone());
                let at = match &channel.intent {
                    Some(i) => Channel::Intent(i.clone()),
                    None => Channel::Project(channel.project.clone()),
                };
                let codes: Vec<Code> = who.iter().filter(|a| a.covers(&channel)).map(|a| (a.recipient.clone(), a.side.clone())).collect();
                // A channel with no orderer now (its intent's delegation is gone) has no order
                // to read: its messages wait by time and id, each offered without its body, so
                // that accepting it records `not_visible` (chat.md 4).
                let orderer = self.info(read, &at)?.filter(|i| i.key == channel).map(|i| i.orderer);
                let head = self.b.head(OWN, read, &channel, orderer.as_ref(), &codes)?;
                heads.extend(head);
            }
        }
        Ok(heads.into_iter().min_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id))))
    }

    /// The recipient's side takes the delivery up (chat.md 3.2 and 4, `accept`). Only
    /// [`Taken::Accepted`] lets the runtime prompt.
    /// Needs (through the port): serial with every other `accept` for the same agent.
    pub fn accept(&self, tx: &mut B::Unit<'_>, d: DeliveryKey, target: Option<Target<'_>>, outcome: Accept, inputs: Inputs) -> Result<Taken> {
        if let Some(r) = self.b.receipt(OWN, B::view(tx), &d)? {
            return Ok(Taken::Already(r));
        }
        let Some(m) = self.b.message(OWN, B::view(tx), &d.message, None)? else {
            // The message left P; the receipt this side wrote for it is still the answer.
            return match self.b.held(OWN, tx, &d)? {
                Some((r, _)) => Ok(Taken::Already(r)),
                None => refuse(Refusal::NoSuchMessage),
            };
        };
        if m.recipient.as_ref() != Some(&d.recipient) || d.recipient == Recipient::Human {
            return refuse(Refusal::Delivery("the message has another recipient"));
        }
        if let Accept::NotAccepted(r) = outcome
            && r.is_unconfirmed()
        {
            return refuse(Refusal::Delivery("not a reason for not accepting"));
        }
        let agent = match &target {
            Some(t) => {
                let Some((id, role)) = t.scope.agent() else { return refuse(Refusal::Delivery("the target's scope is not an agent's")) };
                let holds = match &d.recipient {
                    Recipient::Agent(named) => named == id,
                    Recipient::Manager => role == Role::Manager && t.scope.read == Places::Project(m.project.clone()),
                    Recipient::Teamlead => role == Role::Teamlead && matches!((&t.scope.read, &m.place.channel), (Places::Intent(i), Channel::Intent(c)) if i == c),
                    Recipient::Human => false,
                };
                if !holds {
                    return refuse(Refusal::Delivery("the target is not the message's recipient"));
                }
                Some(id.clone())
            }
            None => match outcome {
                Accept::NotAccepted(r) if r.names_no_agent() => None,
                _ => return refuse(Refusal::Delivery("with no target only a refusal that names no agent is taken")),
            },
        };
        if inputs == Inputs::Held && m.ord.is_some() {
            return Ok(Taken::Later);
        }
        if let Some(a) = &agent
            && self.b.busy(OWN, B::view(tx), a)?
        {
            return Ok(Taken::Later);
        }
        let decided = if m.void_requested {
            Accept::NotAccepted(Reason::Voided)
        } else if let Some(t) = &target
            && !self.may_read(B::view(tx), t.scope, &m)?
        {
            Accept::NotAccepted(Reason::NotVisible)
        } else {
            outcome
        };
        let orderer = self.info_of(B::view(tx), &m)?.map(|i| i.orderer);
        let (channel, codes) = settled_codes(&m, &d, target.as_ref().map(|t| t.scope), orderer.as_ref());
        let target = agent.zip(target.map(|t| t.generation));
        let (receipt, taken) = match decided {
            Accept::Accepted => (Receipt { target, turn: None, progress: Progress::Accepted, reason: None, outcome: None }, Taken::Accepted),
            Accept::NotAccepted(r) => (Receipt { target, turn: None, progress: Progress::NotAccepted, reason: Some(r), outcome: None }, Taken::NotAccepted(r)),
        };
        self.b.put_receipt(OWN, tx, &d, &receipt)?;
        self.b.settle(OWN, tx, &channel, orderer.as_ref(), &codes)?;
        Ok(taken)
    }

    /// The receipt of `d` this unit's side holds, for a step after the acceptance; every such
    /// step comes through here. One in progress whose message left P is ended `input_lost`
    /// here, whatever the step (chat.md 3.2): it answers [`After::Lost`] then, and the step
    /// does nothing more.
    fn after(&self, tx: &mut B::Unit<'_>, d: &DeliveryKey) -> Result<After> {
        let Some((r, here)) = self.b.held(OWN, tx, d)? else { return Ok(After::None) };
        if r.in_progress() && !here {
            self.b.put_receipt(OWN, tx, d, &Receipt { progress: Progress::Unconfirmed, reason: Some(Reason::InputLost), ..r })?;
            return Ok(After::Lost);
        }
        Ok(After::Held(r, here))
    }

    /// The prompt was handed on and no confirmation came: `accepted` becomes `unconfirmed`
    /// with no reason; every other receipt stays as it is.
    pub fn reconciling(&self, tx: &mut B::Unit<'_>, d: DeliveryKey) -> Result<()> {
        let r = match self.after(tx, &d)? {
            After::Held(r, _) => r,
            After::Lost => return Ok(()),
            After::None => return refuse(Refusal::Delivery("no receipt here")),
        };
        if r.progress != Progress::Accepted {
            return Ok(());
        }
        Ok(self.b.put_receipt(OWN, tx, &d, &Receipt { progress: Progress::Unconfirmed, reason: None, ..r })?)
    }

    /// The runtime confirms the prompt was given and started `turn`: the turn is bound now,
    /// from what the runtime returned, as chat.md 3.2's table allows.
    pub fn confirm(&self, tx: &mut B::Unit<'_>, d: DeliveryKey, turn: Turn, outcome: Confirm) -> Result<()> {
        let Confirm::Handed = outcome;
        let r = match self.after(tx, &d)? {
            After::Held(r, _) => r,
            After::Lost => return Ok(()),
            After::None => return refuse(Refusal::Delivery("no receipt to confirm")),
        };
        if r.target != Some((turn.agent.clone(), turn.generation)) {
            return refuse(Refusal::Delivery("the turn is of another agent or generation"));
        }
        if !self.binds(tx, &turn, &d)? {
            return refuse(Refusal::Delivery("the turn is bound to another delivery"));
        }
        match r.progress {
            Progress::Confirmed if r.turn == Some(turn.n) => Ok(()),
            Progress::Confirmed => refuse(Refusal::Delivery("the delivery is bound to another turn")),
            _ if promotable(&r) => {
                let bound = Receipt { turn: Some(turn.n), progress: Progress::Confirmed, reason: None, outcome: Some(Outcome::Handed), ..r };
                Ok(self.b.put_receipt(OWN, tx, &d, &bound)?)
            }
            _ => refuse(Refusal::Delivery("the receipt is final")),
        }
    }

    /// A delivery in progress ends without a confirmation, final, with its code (inputs.md
    /// 1.2). A final receipt stays as it is.
    pub fn end_unconfirmed(&self, tx: &mut B::Unit<'_>, d: DeliveryKey, reason: Reason) -> Result<()> {
        let r = match self.after(tx, &d)? {
            After::Held(r, _) => r,
            After::Lost => return Ok(()),
            After::None => return refuse(Refusal::Delivery("no receipt to end")),
        };
        if !reason.is_unconfirmed() {
            return refuse(Refusal::Delivery("not a reason for ending unconfirmed"));
        }
        if !r.in_progress() {
            return Ok(());
        }
        Ok(self.b.put_receipt(OWN, tx, &d, &Receipt { progress: Progress::Unconfirmed, reason: Some(reason), ..r })?)
    }

    /// A turn ended. It settles only the delivery it names, when that receipt's agent and
    /// generation are the turn's and no other turn is bound to it (chat.md 3.2): `answered`
    /// when the agent posted in that turn in the message's place; `not_answered` only when
    /// the sidecar saw the turn's posts completely; `ended` otherwise, and always when the
    /// message is gone. A turn the harness started by itself (`by` none) settles nothing.
    pub fn turn_ended(&self, tx: &mut B::Unit<'_>, turn: Turn, by: Option<DeliveryKey>, posts: Posts) -> Result<()> {
        let Some(d) = by else { return Ok(()) };
        let After::Held(r, here) = self.after(tx, &d)? else { return Ok(()) };
        let matches = r.target == Some((turn.agent.clone(), turn.generation)) && r.turn.is_none_or(|n| n == turn.n);
        if !matches || !(r.progress == Progress::Confirmed || promotable(&r)) || !self.binds(tx, &turn, &d)? {
            return Ok(());
        }
        let message = if here { self.b.message(OWN, B::view(tx), &d.message, None)? } else { None };
        let found = match message {
            None => Outcome::Ended,
            Some(m) => {
                let intent = match &m.place.channel {
                    Channel::Intent(i) => Some(i.clone()),
                    Channel::Project(_) => None,
                };
                let channel = ChannelKey { project: m.project.clone(), intent };
                if self.b.posted_in(OWN, B::view(tx), &channel, m.place.root.as_ref(), &turn)? {
                    Outcome::Answered
                } else if posts == Posts::Complete {
                    Outcome::NotAnswered
                } else {
                    Outcome::Ended
                }
            }
        };
        let outcome = match (r.progress, r.outcome) {
            // Settled already: `ended` may still become `answered`, never `not_answered`.
            (Progress::Confirmed, Some(Outcome::Answered | Outcome::NotAnswered)) => return Ok(()),
            (Progress::Confirmed, Some(Outcome::Ended)) if found != Outcome::Answered => return Ok(()),
            _ => found,
        };
        let settled = Receipt { turn: Some(turn.n), progress: Progress::Confirmed, reason: None, outcome: Some(outcome), ..r };
        Ok(self.b.put_receipt(OWN, tx, &d, &settled)?)
    }

    /// Whether `turn` may be bound to `d`: it is bound to nothing yet, or to `d` alone. One
    /// turn has one delivery (chat.md 3.2).
    fn binds(&self, tx: &mut B::Unit<'_>, turn: &Turn, d: &DeliveryKey) -> Result<bool> {
        Ok(match self.b.bound_to(OWN, B::view(tx), turn)? {
            Bound::Nothing => true,
            Bound::One(b) => b.key == *d,
            Bound::Several => false,
        })
    }

    /// Every delivery in progress whose receipt `side` wrote, at most one per agent, each
    /// saying whether its message is still here (chat.md 4, `in_progress`).
    pub fn in_progress(&self, read: &B::View<'_>, side: &Side) -> Result<Vec<InProgress>> {
        Ok(self.b.in_progress(OWN, read, side)?.into_iter().map(|(key, receipt, message_here)| InProgress { key, receipt, message_here }).collect())
    }

    /// One page of a place, oldest first: at most `limit` messages before `before`, reading
    /// back from the newest through the unplaced tail, then the placed messages by `pos`. A
    /// long text comes with its beginning only.
    pub fn read(&self, read: &B::View<'_>, scope: &Scope, place: Place, before: Option<Cursor>, limit: u32, hub: Hub) -> Result<Page> {
        if hub != scope.hub {
            return refuse(Refusal::OtherPageMachine);
        }
        let info = self.reach(read, &scope.read, &place)?;
        self.check_root(read, &info, &place)?;
        let limit = limit.clamp(1, MOST_PER_PAGE);
        let want = limit + 1;
        let root = place.root.as_ref();
        // The tail first (as it was when the reading began), then the placed messages below it.
        let (from, top) = match &before {
            None => (Some(TailFrom::Newest), self.b.top(OWN, read, &info.key, &info.orderer)?),
            Some(Cursor(Mark::TailOrd { ord, created_at, id, top })) => (Some(TailFrom::Ord { ord: *ord, created_at, id }), *top),
            Some(Cursor(Mark::TailRest { created_at, id, top })) => (Some(TailFrom::Rest { created_at, id }), *top),
            Some(Cursor(Mark::Placed(pos))) => (None, pos.checked_sub(1).ok_or_else(|| Fault::new(FaultKind::Broken, "a stored position at the lowest integer"))?),
        };
        let tail = match &from {
            Some(from) => self.b.tail(OWN, read, &info.key, root, &info.orderer, top, from, want, CUT)?,
            None => Vec::new(),
        };
        let in_tail = tail.len();
        let mut got = tail;
        if got.len() < want as usize {
            got.extend(self.b.placed(OWN, read, &info.key, root, &info.orderer, top, want - got.len() as u32, CUT)?);
        }
        let more = got.len() > limit as usize;
        got.truncate(limit as usize);
        let older = match (more, got.last()) {
            (true, Some(m)) if got.len() <= in_tail => Some(Cursor(match m.ord {
                Some(ord) => Mark::TailOrd { ord, created_at: m.created_at.clone(), id: m.id.clone(), top },
                None => Mark::TailRest { created_at: m.created_at.clone(), id: m.id.clone(), top },
            })),
            (true, Some(m)) => Some(Cursor(Mark::Placed(m.pos.expect("a placed message has its pos")))),
            _ => None,
        };
        got.reverse();
        for m in &mut got {
            if m.long {
                m.text = text::beginning(&m.text);
            }
        }
        Ok(Page { messages: got, older, hub })
    }

    /// One message, whole.
    pub fn full(&self, read: &B::View<'_>, scope: &Scope, message: MessageId) -> Result<Message> {
        let Some(m) = self.b.message(OWN, read, &message, None)? else { return refuse(Refusal::NoSuchMessage) };
        match self.info_of(read, &m)? {
            Some(info) if Self::holds(&scope.read, &info, Holds::Message(&m.id, &m.place)) => Ok(self.b.message(OWN, read, &message, Some(&info.orderer))?.unwrap_or(m)),
            _ => refuse(Refusal::OutOfScope),
        }
    }

    /// Several messages by id, each as a page gives it: a long text as its beginning, marked
    /// long; with its place in its channel's order and its receipt (chat.md 4,
    /// `beginnings`). The scope is checked for each message on its own: one it may not read
    /// and one that is not here are left out alike, and neither is an error. In the order
    /// asked. One read for the batch, and `team_of` once per channel; at most
    /// [`MOST_PER_PAGE`] ids.
    pub fn beginnings(&self, read: &B::View<'_>, scope: &Scope, messages: &[MessageId]) -> Result<Vec<Message>> {
        if messages.len() > MOST_PER_PAGE as usize {
            return refuse(Refusal::TooMany);
        }
        if messages.is_empty() {
            return Ok(Vec::new());
        }
        let mut channels: Vec<(Channel, Option<Info>)> = Vec::new();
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
            let Some(info) = info.filter(|i| i.key.project == m.project) else { continue };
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
        let mut known: Option<(ChannelKey, Option<Info>)> = None;
        while let Some(place) = self.b.mention_place_after(OWN, read, after.as_ref())? {
            let channel = match &place.channel.intent {
                Some(i) => Channel::Intent(i.clone()),
                None => Channel::Project(place.channel.project.clone()),
            };
            if known.as_ref().is_none_or(|(k, _)| *k != place.channel) {
                known = Some((place.channel.clone(), self.info(read, &channel)?));
            }
            let at = Place { channel, root: place.root.clone() };
            if let Some((_, Some(info))) = &known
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

    /// The place of the delivery this turn is bound to, when that is certain and the agent may
    /// read it (chat.md 3.2): where an answer that names no place goes.
    pub fn answer_place(&self, read: &B::View<'_>, scope: &Scope, turn: &Turn) -> Result<Option<Place>> {
        if scope.agent().is_none_or(|(id, _)| *id != turn.agent) {
            return refuse(Refusal::TurnOfAnother);
        }
        let Bound::One(InTurnPlace { place: Some((key, root)), .. }) = self.b.bound_to(OWN, read, turn)? else { return Ok(None) };
        let channel = match &key.intent {
            Some(i) => Channel::Intent(i.clone()),
            None => Channel::Project(key.project.clone()),
        };
        let place = Place { channel, root };
        Ok(match self.info(read, &place.channel)? {
            Some(info) if info.key == key && Self::holds(&scope.read, &info, Holds::Place(&place)) => Some(place),
            _ => None,
        })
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
                (Some(i), Side::Machine(me)) => (self.team_of)(&self.b, B::view(tx), i)?.is_some_and(|(project, team)| project == channel.project && team == *me),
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

/// The channel of `m` and the codes whose settled bounds a receipt of `d` moves: the
/// message's own and, with a target, every code of that agent that covers the channel (its
/// id, and its role's where its scope's rule covers the channel). They move on together, so
/// that neither code's lookup walks again what was handed over under the other.
fn settled_codes(m: &Message, d: &DeliveryKey, scope: Option<&Scope>, orderer: Option<&Side>) -> (ChannelKey, Vec<Code>) {
    let intent = match &m.place.channel {
        Channel::Intent(i) => Some(i.clone()),
        Channel::Project(_) => None,
    };
    let channel = ChannelKey { project: m.project.clone(), intent };
    let mut codes = vec![d.recipient.clone()];
    if let Some((id, role)) = scope.and_then(Scope::agent) {
        let role_code = match (role, &scope.map(|s| &s.read)) {
            (Role::Manager, Some(Places::Project(p))) if *p == channel.project => Some(Recipient::Manager),
            (Role::Teamlead, Some(Places::Intent(i))) if channel.intent.as_ref() == Some(i) => Some(Recipient::Teamlead),
            _ => None,
        };
        for c in [Some(Recipient::Agent(id.clone())), role_code].into_iter().flatten() {
            if !codes.contains(&c) {
                codes.push(c);
            }
        }
    }
    (channel, codes.into_iter().map(|c| { let side = answering(&c, orderer); (c, side) }).collect())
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

/// A receipt that a confirmation or a matching turn's end may still make `confirmed`:
/// in progress, or final `no_echo` / `agent_gone` (chat.md 3.2's table).
fn promotable(r: &Receipt) -> bool {
    r.in_progress() || (r.progress == Progress::Unconfirmed && matches!(r.reason, Some(Reason::NoEcho | Reason::AgentGone)))
}

/// Whether the user may re-send `m` (chat.md 4, `resend`), as read until the user answers the
/// two open questions: only the user's own message, and once per message (a resend is itself
/// eligible). The other readings change this function only.
fn resendable(m: &Message, resent_already: bool) -> Result<()> {
    if m.author != Author::Human {
        return refuse(Refusal::NotResendable("only the user's own message is resent"));
    }
    let final_unseen = m.receipt.as_ref().is_some_and(|r| r.progress == Progress::Unconfirmed && matches!(r.reason, Some(Reason::NoEcho | Reason::AgentGone | Reason::NotIssued)));
    if !final_unseen {
        return refuse(Refusal::NotResendable("its delivery is not final no_echo, agent_gone or not_issued"));
    }
    if resent_already {
        return refuse(Refusal::NotResendable("it was resent already"));
    }
    Ok(())
}

/// A receipt as a step after the acceptance finds it.
enum After {
    /// None on this side.
    None,
    /// It was in progress and its message left P: it was ended `input_lost` just now.
    Lost,
    /// The receipt, and whether its message is here.
    Held(Receipt, bool),
}
