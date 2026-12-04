//! `delivery` (delivery.md): everything sent to an agent, from written to dealt with. It is
//! the only writer of a delivery's state. Every change goes through [`step`], the one
//! function the rows of the transition table map onto ([`ROWS`]); what a row writes besides
//! the state (the settling of what waits on the same object or the same agent, the notice to
//! the sender, the sweep, `more`) is in its [`Change`], and this module carries it out in the
//! same unit. That a close of a generation arrived and was not withdrawn is its row and
//! nothing else ([`governing_close`]): there is no second record of it.
//!
//! Delivery opens no unit of its own: every entry that writes takes the caller's unit, so the
//! consumer's check of the present binding and the change it allows are one write, and what
//! is to be sent (an [`Ask`], `more`, a sweep) is sent by the caller after that unit commits.
//!
//! Four rules hold everywhere, each written once:
//! - One hand ([`Deliveries::take`] and the daemon's attempt in [`Deliveries::dead`]): the
//!   first by (order number, arrival number) of what can be attempted, its take-back read
//!   first (4.2), B5's exclusion read from the rows of its object.
//! - One way into waiting: what arrives, is claimed or comes back to waiting has its object
//!   resolved the same way first: its take-back, its object as its owner shows it, and for a
//!   message whether the recipient may see its place (4.1's `not_visible`).
//! - An attempt is of (agent, generation): each one recorded stays, whoever holds the
//!   delivery after; a sidecar takes only what no attempt of its agent was recorded for at
//!   its generation or later (B4).
//! - What is known only grows: the reply, and the turn an echo names.
//! - An event is applied whole or not at all. A read of a record another stream writes has
//!   three answers ([`workriver_unit::Read`]): here (and then yes or no), not here yet, or here and wrong.
//!   Not here is never taken as no: the entry answers [`Error::NotYet`] and the caller rolls
//!   its unit back, keeps the position that acknowledges the event, and tries again when that
//!   stream changes. Here and wrong is a fault, never "not yet".
//! - One vocabulary of evidence (B3): a dead generation's file is read into the reports the
//!   sidecar would have sent ([`File`]), and they go through the same table.
//!
//! What it reads of other owners comes through two seams the caller hands it, until those
//! owners are built: [`Objects`] (what `agents` and `inputs` say of a delivery's object, a
//! close's start counter, the take-back and the content of a thing that is not a message) and
//! [`Notices`] (row 24's message, [`ChatNotices`] through chat). Messages are chat's.
//!
//! The consumer calls, in its unit of the side: [`Deliveries::arrive_messages`] and
//! [`Deliveries::arrive`] when things come; [`Deliveries::take`] on a `take`, and sends the
//! `ask` it returns after the commit; [`Deliveries::owed`] after a `hello`;
//! [`Deliveries::report`] and [`Deliveries::turn_ended`] for the sidecar's notices,
//! [`Deliveries::closed`] for its `closed` and [`Deliveries::harness_gone`] for its
//! `stopped`; [`Deliveries::posted`] in the unit of a post certain of its turn;
//! [`Deliveries::dead`] and [`Deliveries::swept`] for a generation known dead and its sweep;
//! [`Deliveries::claim_one`], [`Deliveries::gone`], [`Deliveries::take_back`] and
//! [`Deliveries::take_backs`] when objects and things change. After each it tells the agents
//! of [`Done::more`] `more` and starts the sweeps of [`Done::sweep`].

#[cfg(feature = "dev")]
pub mod dev;
mod posts;
pub mod sqlite;
mod store;
mod table;

use std::collections::BTreeSet;

pub use posts::ChatNotices;
pub use store::{Delivery, DeliveryChanged, Obj, Origin};
pub use table::{Change, Event, Evidence, File, Kind, Left, NotWritten, Object, ROWS, Reason, Report, Row, Sender, State, TurnEnd, evidence, step, teaches};

use workriver_chat::{Chat, ChatStore, Posts, Recipient, Reply, Source, Turn};
use workriver_unit::{Backend, Fault, FaultKind, Side};

use crate::access::Facts;
use crate::ids::{AgentId, IntentId, MessageId, ProjectId, ThingId};
use crate::projects::ProjectsStore;
use store::{Own, Port};

/// `delivery`'s storage port, as a bound: its methods are not reachable through it (code.md
/// 4.5 item 2), as with `merges`.
pub trait DeliveryStore: Port {}

impl<B: Port> DeliveryStore for B {}

const O: Own = Own(());

/// How many rows one read of a list takes.
const PAGE: u32 = 64;

const IN_PROGRESS: &[State] = &[State::Handed, State::Taken];

/// What the owners of a delivery's object say of it. It only reads. `agents` and `inputs`
/// implement it when they are built.
pub trait Objects<B: Backend>: Send + Sync {
    /// The object of `d` now, as this side's rows show it (delivery.md section 2, "the
    /// object is gone when"; section 4.1's reasons): for a message to an agent, that agent;
    /// for a role, its holder or none; an answer's request, a stop's turn, a close's
    /// generation. Whether a recipient may see a message's place is delivery's to ask.
    fn object(&self, view: &B::View<'_>, d: &Delivery) -> Result<Object, Fault>;
    /// Whether the take-back of `d`'s thing was asked, for a thing that is not a message
    /// (its row's `void_at`). A local thing has none.
    fn void(&self, view: &B::View<'_>, d: &Delivery) -> Result<bool, Fault>;
    /// The answer `d` carries, as its row holds it; none when that row is not in this copy
    /// yet (an answer always has one).
    fn answer(&self, view: &B::View<'_>, d: &Delivery) -> Result<Option<Answer>, Fault>;
    /// The start counter a close records at its arrival (runtime.md 12.4): its agent's
    /// intent's, or its project's for a manager, as it stands now.
    fn start_try(&self, view: &B::View<'_>, close: &Delivery) -> Result<Option<i64>, Fault>;
}

/// Whether `agent`'s `generation` has something unsettled on `side` (runtime.md 12.4): a
/// delivery handed to it still in progress, a close of it that waits or is handed, an answer
/// or a stop of it that waits; and when that generation is `closed` (its close accounted
/// for), anything that waits for the agent at all, which row 9 ends. A new generation is
/// claimed, and a new holder takes, only when there is none, read in the claiming unit.
pub fn unsettled<B: DeliveryStore>(b: &B, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32, closed: bool) -> Result<bool, Fault> {
    let o = Obj { kind: Kind::Close, agent: agent.clone(), generation: Some(generation), turn: None, request: None };
    Ok(!b.handed_to(O, view, side, agent, generation, IN_PROGRESS, None, 1)?.is_empty()
        || !b.of_object(O, view, side, &o, &[State::Waiting, State::Handed], None, 1)?.is_empty()
        || b.waits(O, view, side, agent, (!closed).then_some(generation))?)
}

/// The close of `agent`'s `generation` that governs on `side` (runtime.md 12.4): of those that
/// arrived and were not withdrawn (waiting, handed or carried out), the user's, else the first
/// to arrive; one read over all of them. That a close arrived is this row and no record
/// besides (B1).
pub fn governing_close<B: DeliveryStore>(b: &B, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32) -> Result<Option<Delivery>, Fault> {
    b.governing_close(O, view, side, agent, generation)
}

/// Whether the user closed a manager of `project` by a close on P that stands (waiting,
/// handed or carried out) at a start counter not below `start_try` (runtime.md 12.4, X12): read
/// from the rows, so a close taken back leaves nothing behind.
pub fn user_closed_manager<B: DeliveryStore>(b: &B, view: &B::View<'_>, project: &ProjectId, start_try: i64) -> Result<bool, Fault> {
    b.user_closed(O, view, &Side::Project, project, start_try)
}

/// An answer to `request` of `agent`'s `generation` took effect on `side` (4.1
/// `already_answered`): the keeper's own rows say it, whatever `inputs` has read yet.
pub fn answered<B: DeliveryStore>(b: &B, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32, request: u64) -> Result<bool, Fault> {
    let o = Obj { kind: Kind::Answer, agent: agent.clone(), generation: Some(generation), turn: None, request: Some(request) };
    Ok(!b.of_object(O, view, side, &o, &[State::Effect], None, 1)?.is_empty())
}

/// Row 24: one system message to whoever sent a delivery that ended `no_effect`, `unknown`
/// or `moot`, posted in the unit that writes the end. [`Error::NotYet`] when this copy
/// cannot resolve its place (data.md 5.5: a stream it needs is not here as it will be).
pub trait Notices<B: Backend>: Send + Sync {
    fn failed(&self, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<(), Error>;
}

/// Why an entry wrote nothing.
#[derive(Debug)]
pub enum Error {
    /// Something the event needs cannot be resolved in this copy yet (data.md 5.5): not a
    /// fault. The caller rolls its unit back and tries again when that stream changes.
    NotYet(String),
    Fault(Fault),
}

impl From<Fault> for Error {
    fn from(f: Fault) -> Error {
        Error::Fault(f)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotYet(what) => write!(f, "not yet: {what}"),
            Error::Fault(e) => write!(f, "{e}"),
        }
    }
}

fn not_yet(what: String) -> Error {
    Error::NotYet(what)
}

/// An answer to a request, in one of the shapes a sidecar states it carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Option(String),
    Form(serde_json::Value),
}

impl Answer {
    fn shape(&self) -> &'static str {
        match self {
            Answer::Option(_) => "option",
            Answer::Form(_) => "form",
        }
    }
}

/// What a request asks the sidecar to do (sidecar.md 3.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Prompt { text: String },
    Stop { turn: u32 },
    Answer { request: u64, answer: Answer },
    Close,
}

/// One delivery as `ask` and `owed` carry it: committed `handed` to `generation` first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub action: String,
    pub generation: u32,
    pub what: What,
}

/// The situation a sidecar states in `take` (delivery.md section 2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Situation {
    pub free: bool,
    pub turn: Option<u32>,
    pub open: Vec<u64>,
}

/// What a sidecar stated in `hello` it can carry out (`carries`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carries {
    pub what: Vec<String>,
    pub answers: Vec<String>,
}

/// What a thing that is not a message is about, by its kind: each names its object, and an
/// answer the card of the request it answers, which is where it was given (decision 127).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Answer { request: u64, card: MessageId },
    Stop { turn: u32 },
    Close,
}

impl Order {
    pub fn kind(&self) -> Kind {
        match self {
            Order::Answer { .. } => Kind::Answer,
            Order::Stop { .. } => Kind::Stop,
            Order::Close => Kind::Close,
        }
    }
}

/// A thing that is not a message, as it arrives: an answer, a stop or a close, from its row
/// in P or written on its side (`local`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewThing {
    pub order: Order,
    pub thing: ThingId,
    pub origin: Origin,
    pub by: Sender,
    pub project: ProjectId,
    /// The intent of the agent it is for (none: a manager).
    pub intent: Option<IntentId>,
    pub agent: AgentId,
    pub generation: u32,
}

/// An object that is gone (row 9), as its owner records its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Of {
    /// Every waiting delivery of the agent (a role's message goes back unclaimed).
    Agent(AgentId),
    Request { agent: AgentId, generation: u32, request: u64 },
    Turn { agent: AgentId, generation: u32, turn: u32 },
    /// A role's messages that wait unclaimed, in a channel.
    Role { role: Recipient, project: ProjectId, intent: Option<IntentId> },
}

/// One page of a bounded read and where the next one starts: `next` is none only when the read
/// reached the end. A caller goes on from `next` and never infers the end from how many items
/// came; a provider that reads fewer than it was asked says so here, never silently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paged<T, C> {
    pub items: Vec<T>,
    pub next: Option<C>,
}

impl<T, C> Paged<T, C> {
    /// A page from `items` read with one more than `limit` asked: that one, if it came, says
    /// another page follows `key` of the last kept.
    pub(crate) fn of(mut items: Vec<T>, limit: u32, key: impl Fn(&T) -> C) -> Paged<T, C> {
        let next = if items.len() > limit as usize {
            items.truncate(limit as usize);
            items.last().map(key)
        } else {
            None
        };
        Paged { items, next }
    }
}

/// A key of what is owed: an agent and a generation (none: a message waiting for the agent).
pub type OwingKey = (AgentId, Option<u32>);

/// A role's channel with a message unclaimed.
pub type Channel = (Recipient, ProjectId, Option<IntentId>);

/// How many a bounded read of this module gives in one page, whatever more is asked.
fn bounded(limit: u32) -> u32 {
    limit.clamp(1, PAGE)
}

/// A message addressed to a side, as arrival reads it: from which source, and whether it has
/// its row there already.
#[derive(Clone, Debug)]
pub struct ToArrive {
    pub source: Source,
    pub addressed: workriver_chat::Addressed,
    pub here: bool,
}

/// A message's id as the thing id its delivery has.
fn message_thing(m: &MessageId) -> Result<ThingId, Fault> {
    ThingId::parse(m.as_str()).map_err(|_| broken(format!("message {m} is no thing id")))
}

/// What the caller does after the unit commits: tell these agents' sidecars `more`, and
/// start these sweeps (section 9).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub more: BTreeSet<AgentId>,
    pub sweep: Vec<Sweep>,
}

/// A sweep of a dead generation for the close handed to it (row 18): it runs under the
/// close's action id, which makes it idempotent (section 9) and names the close its end
/// settles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sweep {
    pub agent: AgentId,
    pub generation: u32,
    pub action: String,
}

/// Who makes the attempt (B5): the sidecar of a living generation, which states its situation
/// and what it carries; or the daemon, for what a dead generation left.
enum By<'s> {
    Sidecar(&'s Situation, &'s Carries),
    Daemon,
}

impl Delivery {
    /// The action id the sidecar carries (sidecar.md 3.4): it names this delivery.
    pub fn action(&self) -> String {
        match self.kind {
            Kind::Message => format!("prompt:{}/{}", self.thing, self.recipient.as_ref().map(Recipient::code).unwrap_or_default()),
            Kind::Answer | Kind::Stop => format!("order:{}", self.thing),
            Kind::Close => format!("close:{}", self.thing),
        }
    }

    /// The object B5's exclusion is about and the seeks of evidence are by: a message's agent;
    /// an answer's request, a stop's turn and a close's generation, each of its agent.
    pub fn object(&self) -> Option<Obj> {
        let agent = self.agent.clone()?;
        let (generation, turn, request) = match self.kind {
            Kind::Message => (None, None, None),
            Kind::Answer => (self.generation, None, self.request),
            Kind::Stop => (self.generation, self.turn, None),
            Kind::Close => (self.generation, None, None),
        };
        Some(Obj { kind: self.kind, agent, generation, turn, request })
    }

    /// B5's condition, as the situation of the sidecar of `generation` states it (B1's
    /// table): a message when free; an answer when its request is open; a stop when its
    /// turn runs; a close always. The object names a generation for all but a message.
    fn meets(&self, generation: u32, s: &Situation) -> bool {
        let this = self.generation.is_none_or(|g| g == generation);
        this && match self.kind {
            Kind::Message => s.free,
            Kind::Answer => self.request.is_some_and(|r| s.open.contains(&r)),
            Kind::Stop => s.turn.is_some() && s.turn == self.turn,
            Kind::Close => true,
        }
    }

    fn message(&self) -> Result<MessageId, Fault> {
        MessageId::parse(self.thing.as_str()).map_err(|_| broken(format!("the message delivery {} names no message", self.thing)))
    }
}

/// The thing an action id names (sidecar.md 3.4): `prompt:<message>/<recipient>`,
/// `order:<thing>`, `close:<thing>`.
fn thing_of(action: &str) -> Option<ThingId> {
    let id = action.strip_prefix("prompt:").and_then(|r| r.split('/').next()).or_else(|| action.strip_prefix("order:")).or_else(|| action.strip_prefix("close:"))?;
    ThingId::parse(id).ok()
}

/// What a reply is known to be only grows (chat.md 3.2): `answered` is certain and stays;
/// `ended` and `not_answered` are each what a turn's end showed, and neither replaces the
/// other; nothing known is replaced by less.
fn grows(old: Option<Reply>, new: Reply) -> Option<Reply> {
    match (old, new) {
        (None, n) | (Some(_), n @ Reply::Answered) => Some(n),
        (Some(o), _) => Some(o),
    }
}

fn chat_fault(e: workriver_chat::Error) -> Fault {
    match e {
        workriver_chat::Error::Fault(f) => f,
        workriver_chat::Error::Refused(r) => Fault::new(FaultKind::Refused, format!("chat: {r}")),
    }
}

fn access_fault(e: crate::access::Error) -> Fault {
    match e {
        crate::access::Error::Fault(f) => f,
        other => Fault::new(FaultKind::Refused, format!("a recipient's scope: {other}")),
    }
}

fn broken(what: String) -> Fault {
    Fault::new(FaultKind::Broken, what)
}

/// `delivery` over one backend, with the seams it reads and posts through.
pub struct Deliveries<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
    pub objects: &'a dyn Objects<B>,
    pub notices: &'a dyn Notices<B>,
    /// The agents' rows: a sender's role for a prompt's head, a recipient's scope.
    pub facts: &'a dyn Facts<B>,
}

impl<B: DeliveryStore + ChatStore + ProjectsStore> Deliveries<'_, B> {
    /// Applies `event` to `d` by [`step`] and carries out what the row writes besides, in the
    /// unit; nothing when the table has no such arrow. A change into `waiting` goes the one
    /// way into waiting.
    fn apply(&self, unit: &mut B::Unit<'_>, d: &mut Delivery, event: &Event, done: &mut Done) -> Result<(), Error> {
        let Some(c) = step(Some(d.state), d.kind, event, &d.by) else { return Ok(()) };
        let mut next = d.clone();
        if let Some(to) = c.to {
            next.state = to;
            next.reason = c.reason;
            if let Some(a) = &c.agent {
                next.agent = a.clone();
            }
            next.handed_to = c.handed_to.or(next.handed_to);
            next.not_made += u32::from(c.not_made);
            if to == State::Moot {
                next.reason = self.first_reason(B::view(unit), &next, c.reason)?;
            }
        }
        if c.notify {
            self.notices.failed(unit, &next)?;
        }
        if c.to.is_some() {
            self.b.update(O, unit, &next)?;
        }
        // B4: the attempt is recorded, of (agent, generation), and stays.
        if let (Some(g), Some(a)) = (c.handed_to, &next.agent) {
            self.b.attempt(O, unit, &next.thing, a, g)?;
        }
        *d = next;
        self.carry_out(unit, d, &c, done)?;
        if c.to == Some(State::Waiting) {
            self.enter(unit, d, done)?;
        }
        Ok(())
    }

    /// Section 4.1: of the reasons that apply, the first in its order is stored: the one the
    /// evidence gives and those the object's owner shows now.
    fn first_reason(&self, view: &B::View<'_>, d: &Delivery, given: Option<Reason>) -> Result<Option<Reason>, Error> {
        let shown = match self.objects.object(view, d)? {
            Object::Gone(reasons) => reasons,
            _ => Vec::new(),
        };
        Ok(given.into_iter().chain(shown).min())
    }

    /// What a row writes besides the state, in the same unit.
    fn carry_out(&self, unit: &mut B::Unit<'_>, d: &Delivery, c: &Change, done: &mut Done) -> Result<(), Error> {
        if let (true, Some(a)) = (c.more, &d.agent) {
            done.more.insert(a.clone());
        }
        if let (true, Some(a), Some(g)) = (c.sweep, &d.agent, d.handed_to) {
            let s = Sweep { agent: a.clone(), generation: g, action: d.action() };
            if !done.sweep.contains(&s) {
                done.sweep.push(s);
            }
        }
        if c.agent_closed {
            let agent = d.agent.clone().ok_or_else(|| broken(format!("the close {} names no agent", d.thing)))?;
            self.agent_closed(unit, &agent, done)?;
        }
        if c.settle
            && let (Some(event), Some(o)) = (d.kind.settles(), d.object())
        {
            // Section 7: what waits on the same object is settled once, page by page; what that
            // gives settles nothing of its own (`step`).
            self.each_of(unit, &o, &[State::Waiting], &event, done)?;
        }
        Ok(())
    }

    /// The object of `d` as it is now: its take-back, then its object as its owner shows it,
    /// and for a message whether the recipient may see its place (chat.md 5, by the scope rule
    /// chat reads with): one that may not is `not_visible`.
    fn resolve(&self, view: &B::View<'_>, d: &Delivery) -> Result<(bool, Object), Error> {
        let void = self.void(view, d)?;
        let object = match self.objects.object(view, d)? {
            // A message is the one thing whose content the recipient is given to read.
            // Each read has three answers: what is not here yet is not "no" (`not_visible` only
            // from rows that are here), and what is here and wrong is a fault.
            Object::There(a) if d.kind == Kind::Message => {
                let row = self.facts.agent(view, &a)?.here_or(Error::NotYet)?;
                let blind = self.facts.blind(view, &a)?.here_or(Error::NotYet)?;
                let scope = crate::access::chat::scope_of(self.b, view, &row.agent, blind.as_ref()).map_err(access_fault)?;
                match self.chat.place_of(view, &scope, &d.message()?).map_err(chat_fault)?.here_or(Error::NotYet)? {
                    Some(_) => Object::There(a),
                    None => Object::Gone(vec![Reason::NotVisible]),
                }
            }
            other => other,
        };
        Ok((void, object))
    }

    /// The one way into waiting, after a claim or a return: the object resolved, and what
    /// that shows applied.
    fn enter(&self, unit: &mut B::Unit<'_>, d: &mut Delivery, done: &mut Done) -> Result<(), Error> {
        let (void, object) = self.resolve(B::view(unit), d)?;
        let event = match object {
            _ if void => Event::TakeBack,
            Object::Gone(reasons) => Event::Gone(reasons.into_iter().min().unwrap_or(Reason::NoTarget)),
            Object::NoHolder if d.agent.is_some() => Event::HolderGone,
            Object::There(a) if d.agent.is_none() => Event::Claim(a),
            Object::Done => Event::CloseDone,
            _ => return Ok(()),
        };
        self.apply(unit, d, &event, done)
    }

    /// Row 9 for every waiting delivery of the agent, page by page: a role's message goes back
    /// unclaimed (B1: its object is the role), the rest is `moot`; a close has no such row.
    fn agent_gone(&self, unit: &mut B::Unit<'_>, agent: &AgentId, reason: Reason, done: &mut Done) -> Result<(), Error> {
        let side = self.b.unit_side(O, unit);
        let mut after = None;
        loop {
            let page = self.b.waiting(O, B::view(unit), &side, agent, after, PAGE)?;
            for w in &page {
                let event = match w.recipient {
                    Some(Recipient::Manager | Recipient::Teamlead) => Event::HolderGone,
                    _ => Event::Gone(reason),
                };
                self.apply(unit, &mut w.clone(), &event, done)?;
            }
            if page.len() < PAGE as usize {
                return Ok(());
            }
            after = page.last().map(|w| (w.order_no, w.arrival_no));
        }
    }

    /// Rows 6 to 6c: gives a thing its row on the unit's side, once, its object resolved the
    /// one way.
    fn arrive_row(&self, unit: &mut B::Unit<'_>, mut d: Delivery, void: bool) -> Result<Done, Error> {
        let mut done = Done::default();
        if self.b.get(O, B::view(unit), &d.side, &d.thing)?.is_some() {
            return Ok(done);
        }
        let (also_void, object) = self.resolve(B::view(unit), &d)?;
        let event = Event::Arrive { void: void || also_void, object };
        let c = step(None, d.kind, &event, &d.by).ok_or_else(|| broken(format!("no arrival for {:?} {} on {event:?}", d.kind, d.thing)))?;
        d.state = c.to.ok_or_else(|| broken(format!("an arrival of {} with no state", d.thing)))?;
        d.reason = c.reason;
        if let Some(a) = &c.agent {
            d.agent = a.clone();
        }
        if d.kind == Kind::Close {
            d.closed_try = self.objects.start_try(B::view(unit), &d)?;
        }
        if c.notify {
            self.notices.failed(unit, &d)?;
        }
        d.arrival_no = self.b.next_arrival(O, unit)?;
        self.b.put(O, unit, &d)?;
        self.carry_out(unit, &d, &c, &mut done)?;
        Ok(done)
    }

    /// The sources arrival on a side reads, in order (section 4.1): what was written in P first
    /// when `project_current`, then the machine streams' in the order they came here.
    pub fn sources(project_current: bool) -> &'static [Source] {
        if project_current { &[Source::Project, Source::Machine] } else { &[Source::Machine] }
    }

    /// The bound of arrival on `side` in `source` (`delivery_seen`): every message addressed
    /// to the side up to it has its row there.
    pub fn arrived_to(&self, view: &B::View<'_>, side: &Side, source: Source) -> Result<Option<i64>, Fault> {
        self.b.seen(O, view, side, source)
    }

    /// What arrival on `side` reads of `source` after the mark `from` (section 4.1): at most
    /// `limit` messages addressed to the side, each with whether it has its row there already.
    /// Every record read counts, those that arrived before included, so a read is bounded
    /// whatever lies behind a message that cannot arrive yet. Each arrives in its own unit
    /// ([`Deliveries::arrive_message`]).
    pub fn to_arrive(&self, view: &B::View<'_>, side: &Side, source: Source, from: Option<i64>, limit: u32) -> Result<Paged<ToArrive, i64>, Error> {
        let limit = bounded(limit);
        let mut batch = self.chat.addressed(view, side, source, from.map(workriver_chat::Seen), limit + 1).map_err(chat_fault)?;
        let more = batch.len() > limit as usize;
        batch.truncate(limit as usize);
        let mut out = Vec::with_capacity(batch.len());
        for a in batch {
            let here = self.b.get(O, view, side, &message_thing(&a.message)?)?.is_some();
            out.push(ToArrive { source, addressed: a, here });
        }
        let next = out.last().filter(|_| more).map(|t| t.addressed.mark.0);
        Ok(Paged { items: out, next })
    }

    /// One message's arrival (rows 6 to 6c) on the unit's side, once; the bound of its source
    /// moves to it when `bound` (everything before it in that source arrived). A message that
    /// cannot arrive yet holds itself only: the caller goes on with the next, its bound not
    /// moved.
    pub fn arrive_message(&self, unit: &mut B::Unit<'_>, t: &ToArrive, bound: bool) -> Result<Done, Error> {
        let side = self.b.unit_side(O, unit);
        let a = &t.addressed;
        let d = Delivery {
            kind: Kind::Message,
            thing: message_thing(&a.message)?,
            side,
            origin: Origin::Row,
            by: match &a.author {
                workriver_chat::Author::Human => Sender::User,
                workriver_chat::Author::System => Sender::System,
                workriver_chat::Author::Agent(id) => Sender::Agent(id.clone()),
            },
            recipient: Some(a.recipient.clone()),
            project: a.project.clone(),
            intent: match &a.place.channel {
                workriver_chat::Channel::Intent(i) => Some(i.clone()),
                workriver_chat::Channel::Project(_) => None,
            },
            agent: None,
            generation: None,
            turn: None,
            request: None,
            at: Some(a.message.clone()),
            order_no: a.order_no,
            arrival_no: 0,
            state: State::Waiting,
            reason: None,
            handed_to: None,
            not_made: 0,
            reply: None,
            taken_in: None,
            closed_try: None,
        };
        let done = self.arrive_row(unit, d, a.void)?;
        if bound {
            self.b.put_seen(O, unit, t.source, a.mark.0)?;
        }
        Ok(done)
    }

    /// Arrival of every source from its bound, at most `limit` messages read, all in the
    /// caller's one unit (a tool's and a test's; the daemon gives each its own unit).
    pub fn arrive_messages(&self, unit: &mut B::Unit<'_>, project_current: bool, limit: u32) -> Result<Done, Error> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let mut left = limit;
        for &source in Self::sources(project_current) {
            let mut from = self.b.seen(O, B::view(unit), &side, source)?;
            while left > 0 {
                let page = self.to_arrive(B::view(unit), &side, source, from, left.min(PAGE))?;
                for t in &page.items {
                    let got = self.arrive_message(unit, t, true)?;
                    done.more.extend(got.more);
                }
                left -= page.items.len() as u32;
                match page.next {
                    Some(n) => from = Some(n),
                    None => break,
                }
            }
        }
        Ok(done)
    }

    /// The deliveries on `side` whose take-back the reaction has left to do (section 4.2):
    /// at most `limit`, each ended in its own unit ([`Deliveries::take_back`]).
    pub fn withdrawn(&self, view: &B::View<'_>, side: &Side, after: Option<i64>, limit: u32) -> Result<Paged<ThingId, i64>, Fault> {
        let limit = bounded(limit);
        let page = Paged::of(self.b.withdrawn(O, view, side, after, limit + 1)?, limit, |d| d.arrival_no);
        Ok(Paged { items: page.items.into_iter().map(|d| d.thing).collect(), next: page.next })
    }

    /// Arrival of an answer, a stop or a close (rows 6 to 6c), in the caller's unit of the
    /// side that keeps it: the unit that writes a local thing, or one for a thing of P.
    pub fn arrive(&self, unit: &mut B::Unit<'_>, t: &NewThing) -> Result<Done, Error> {
        let kind = t.order.kind();
        let order_no = kind.order_no().ok_or_else(|| broken(format!("{kind:?} has no order number of its kind")))?;
        let (turn, request, at) = match &t.order {
            Order::Answer { request, card } => (None, Some(*request), Some(card.clone())),
            Order::Stop { turn } => (Some(*turn), None, None),
            Order::Close => (None, None, None),
        };
        let d = Delivery {
            kind,
            thing: t.thing.clone(),
            side: self.b.unit_side(O, unit),
            origin: t.origin,
            by: t.by.clone(),
            recipient: None,
            project: t.project.clone(),
            intent: t.intent.clone(),
            agent: Some(t.agent.clone()),
            generation: Some(t.generation),
            turn,
            request,
            at,
            order_no,
            arrival_no: 0,
            state: State::Waiting,
            reason: None,
            handed_to: None,
            not_made: 0,
            reply: None,
            taken_in: None,
            closed_try: None,
        };
        self.arrive_row(unit, d, false)
    }

    /// A role's `unclaimed` messages in a channel on `side`, at most `limit` after `after`
    /// (their arrival numbers): each is claimed, or ended, in its own unit
    /// ([`Deliveries::claim_one`]).
    #[allow(clippy::too_many_arguments)]
    pub fn unclaimed(&self, view: &B::View<'_>, side: &Side, role: &Recipient, project: &ProjectId, intent: Option<&IntentId>, after: Option<i64>, limit: u32) -> Result<Paged<Delivery, i64>, Fault> {
        let limit = bounded(limit);
        Ok(Paged::of(self.b.unclaimed(O, view, side, role, project, intent, after, limit + 1)?, limit, |d| d.arrival_no))
    }

    /// Every `unclaimed` message of a channel claimed or ended, all in the caller's one unit (a
    /// tool's and a test's; the daemon gives each its own unit).
    pub fn claim(&self, unit: &mut B::Unit<'_>, role: &Recipient, project: &ProjectId, intent: Option<&IntentId>) -> Result<Done, Error> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let mut after = None;
        loop {
            let page = self.unclaimed(B::view(unit), &side, role, project, intent, after, PAGE)?;
            for d in &page.items {
                let got = self.claim_one(unit, &d.thing)?;
                done.more.extend(got.more);
                done.sweep.extend(got.sweep);
            }
            match page.next {
                Some(n) => after = Some(n),
                None => return Ok(done),
            }
        }
    }

    /// Row 3, and row 9 for a role whose holder or intent went, for one message: if it is still
    /// `unclaimed` it goes the one way into waiting, its notice (if it ends) in the same unit.
    pub fn claim_one(&self, unit: &mut B::Unit<'_>, thing: &ThingId) -> Result<Done, Error> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        if let Some(mut d) = self.b.get(O, B::view(unit), &side, thing)?.filter(|d| d.state == State::Unclaimed) {
            self.enter(unit, &mut d, &mut done)?;
        }
        Ok(done)
    }

    /// Applies `event` to every row of an object in `states`, page by page.
    fn each_of(&self, unit: &mut B::Unit<'_>, o: &Obj, states: &[State], event: &Event, done: &mut Done) -> Result<(), Error> {
        let side = self.b.unit_side(O, unit);
        let mut after = None;
        loop {
            let page = self.b.of_object(O, B::view(unit), &side, o, states, after, PAGE)?;
            for d in &page {
                self.apply(unit, &mut d.clone(), event, done)?;
            }
            if page.len() < PAGE as usize {
                return Ok(());
            }
            after = page.last().map(|d| d.arrival_no);
        }
    }

    /// Row 9: an object is gone, in the unit that records its end.
    pub fn gone(&self, unit: &mut B::Unit<'_>, of: &Of, reason: Reason) -> Result<Done, Error> {
        let mut done = Done::default();
        let event = Event::Gone(reason);
        match of {
            Of::Agent(agent) => self.agent_gone(unit, agent, reason, &mut done)?,
            Of::Request { agent, generation, request } => {
                let o = Obj { kind: Kind::Answer, agent: agent.clone(), generation: Some(*generation), turn: None, request: Some(*request) };
                self.each_of(unit, &o, &[State::Waiting], &event, &mut done)?;
            }
            Of::Turn { agent, generation, turn } => {
                let o = Obj { kind: Kind::Stop, agent: agent.clone(), generation: Some(*generation), turn: Some(*turn), request: None };
                self.each_of(unit, &o, &[State::Waiting], &event, &mut done)?;
            }
            Of::Role { role, project, intent } => {
                let side = self.b.unit_side(O, unit);
                let mut after = None;
                loop {
                    let page = self.b.unclaimed(O, B::view(unit), &side, role, project, intent.as_ref(), after, PAGE)?;
                    for d in &page {
                        self.apply(unit, &mut d.clone(), &event, &mut done)?;
                    }
                    if page.len() < PAGE as usize {
                        break;
                    }
                    after = page.last().map(|d| d.arrival_no);
                }
            }
        }
        Ok(done)
    }

    /// Applies `event` to what waits of `generation` of the agent, page by page: its answers,
    /// stops and closes. A message waits for the agent, not a generation (row 10), and
    /// messages are last in the order, so the walk ends at the first.
    fn waiting_of(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, event: &dyn Fn(&Delivery) -> Event, done: &mut Done) -> Result<(), Error> {
        let side = self.b.unit_side(O, unit);
        let mut after = None;
        loop {
            let page = self.b.waiting(O, B::view(unit), &side, agent, after, PAGE)?;
            for d in &page {
                if d.kind == Kind::Message {
                    return Ok(());
                }
                if d.generation == Some(generation) {
                    self.apply(unit, &mut d.clone(), &event(d), done)?;
                }
            }
            if page.len() < PAGE as usize {
                return Ok(());
            }
            after = page.last().map(|d| (d.order_no, d.arrival_no));
        }
    }

    /// Rows 9 and 10, the one entry for "the harness of this generation is gone", which the
    /// sidecar's `stopped` and `closed` and a generation known dead all reach: what waits of
    /// its answers and stops went with it (B1); its messages wait for the agent, and its
    /// closes are decided by their own evidence (`closed`) or by the daemon (`dead`).
    pub fn harness_gone(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<Done, Error> {
        let mut done = Done::default();
        self.waiting_of(unit, agent, generation, &|_| Event::HarnessGone, &mut done)?;
        Ok(done)
    }

    fn void(&self, view: &B::View<'_>, d: &Delivery) -> Result<bool, Fault> {
        match d.kind {
            Kind::Message => Ok(self.chat.addressed_one(view, &d.message()?).map_err(chat_fault)?.is_some_and(|a| a.void)),
            _ if d.origin == Origin::Row => self.objects.void(view, d),
            _ => Ok(false),
        }
    }

    /// Rows 4, 8 and 20: the sender takes a thing back; the answer is the state it is in
    /// after (`handed` or `taken`: already handed). None when the thing has not arrived
    /// here: its arrival is row 6b.
    pub fn take_back(&self, unit: &mut B::Unit<'_>, thing: &ThingId) -> Result<(Option<State>, Done), Error> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let Some(mut d) = self.b.get(O, B::view(unit), &side, thing)? else { return Ok((None, done)) };
        self.apply(unit, &mut d, &Event::TakeBack, &mut done)?;
        Ok((Some(d.state), done))
    }

    /// The keeper's reaction to take-backs of messages (section 4.2): at most `limit` of the
    /// withdrawals that still have a delivery that can move, each ended.
    pub fn take_backs(&self, unit: &mut B::Unit<'_>, limit: u32) -> Result<Done, Error> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        for mut d in self.b.withdrawn(O, B::view(unit), &side, None, limit.min(PAGE))? {
            self.apply(unit, &mut d, &Event::TakeBack, &mut done)?;
        }
        Ok(done)
    }

    /// B5's exclusion, from the keeper's own rows: an attempt on the object is in progress.
    fn excluded(&self, view: &B::View<'_>, d: &Delivery) -> Result<bool, Fault> {
        let Some(o) = d.object() else { return Ok(false) };
        Ok(!self.b.of_object(O, view, &d.side, &o, IN_PROGRESS, None, 1)?.is_empty())
    }

    /// The one hand (rows 7 and 18): commits `handed` to `generation` for the first by (order
    /// number, arrival number) of the agent's waiting deliveries that `by` can attempt now,
    /// and gives it with its content. On the way: one with no attempt possible is passed; a
    /// take-back already asked ends its delivery (row 8). Messages are last in the order and
    /// share one condition (data.md 6.2): when theirs is not met the walk stops there.
    fn hand(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, by: &By<'_>, done: &mut Done) -> Result<Option<(Delivery, Option<What>)>, Error> {
        let side = self.b.unit_side(O, unit);
        let mut after = None;
        loop {
            let page = self.b.waiting(O, B::view(unit), &side, agent, after, PAGE)?;
            for d in &page {
                let meets = match by {
                    By::Sidecar(s, _) => d.meets(generation, s),
                    // The daemon's: what the dead generation left for it (B1's table).
                    By::Daemon => d.kind.left() == Left::Daemon && d.generation == Some(generation),
                };
                if d.kind == Kind::Message && !meets {
                    return Ok(None);
                }
                if !meets || self.excluded(B::view(unit), d)? {
                    continue;
                }
                // A sidecar's attempt: what it carries, and no attempt recorded for its agent
                // at its generation or later (B4: an attempt not made is tried by the next).
                if let By::Sidecar(_, c) = by
                    && (!c.what.iter().any(|w| w == d.kind.carried_as()) || self.b.attempted(O, B::view(unit), &d.side, &d.thing, agent, generation)?)
                {
                    continue;
                }
                let mut d = d.clone();
                if self.void(B::view(unit), &d)? {
                    self.apply(unit, &mut d, &Event::TakeBack, done)?;
                    continue;
                }
                let what = match by {
                    By::Sidecar(_, c) => {
                        let what = self.what(B::view(unit), &d)?;
                        if let What::Answer { answer, .. } = &what
                            && !c.answers.iter().any(|a| a == answer.shape())
                        {
                            continue;
                        }
                        Some(what)
                    }
                    By::Daemon => None,
                };
                self.apply(unit, &mut d, &Event::Hand { generation, daemon: matches!(by, By::Daemon) }, done)?;
                if d.state == State::Handed {
                    return Ok(Some((d, what)));
                }
            }
            if page.len() < PAGE as usize {
                return Ok(None);
            }
            after = page.last().map(|d| (d.order_no, d.arrival_no));
        }
    }

    /// Row 7: the bound sidecar of `agent`'s `generation` takes, stating its situation and
    /// what it carries; in the caller's unit, which checked that binding. The `ask` it returns
    /// is sent after that unit commits.
    pub fn take(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, s: &Situation, carries: &Carries) -> Result<(Option<Ask>, Done), Error> {
        let mut done = Done::default();
        let got = self.hand(unit, agent, generation, &By::Sidecar(s, carries), &mut done)?;
        let ask = got.and_then(|(d, what)| what.map(|what| Ask { action: d.action(), generation, what }));
        Ok((ask, done))
    }

    /// The content of a request. A thing always has one; when its source cannot be read in
    /// this copy it is not yet here.
    fn what(&self, view: &B::View<'_>, d: &Delivery) -> Result<What, Error> {
        let missing = || not_yet(format!("the content of {:?} {}", d.kind, d.thing));
        Ok(match d.kind {
            Kind::Message => {
                let id = d.message()?;
                let role = match self.chat.addressed_one(view, &id).map_err(chat_fault)?.map(|a| a.author) {
                    Some(workriver_chat::Author::Agent(a)) => Some(self.facts.agent(view, &a)?.here_or(Error::NotYet)?.agent.role),
                    _ => None,
                };
                What::Prompt { text: self.chat.form(view, &id, role).map_err(chat_fault)?.ok_or_else(missing)? }
            }
            Kind::Answer => {
                let request = d.request.ok_or_else(|| broken(format!("the answer {} names no request", d.thing)))?;
                What::Answer { request, answer: self.objects.answer(view, d)?.ok_or_else(missing)? }
            }
            Kind::Stop => What::Stop { turn: d.turn.ok_or_else(|| broken(format!("the stop {} names no turn", d.thing)))? },
            Kind::Close => What::Close,
        })
    }

    /// Row 12: what was handed to `generation` and has not ended, every one, close first.
    /// It is read page by page; what it owes is every request, whole: when one's content
    /// cannot be read in this copy the answer is [`Error::NotYet`], never a shorter list.
    pub fn owed(&self, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32) -> Result<Vec<Ask>, Error> {
        let mut all = Vec::new();
        let mut after = None;
        loop {
            let page = self.b.handed_to(O, view, side, agent, generation, IN_PROGRESS, after, PAGE)?;
            after = page.last().map(|d| d.arrival_no);
            let last = page.len() < PAGE as usize;
            all.extend(page);
            if last {
                break;
            }
        }
        all.sort_by_key(|d| (d.order_no, d.arrival_no));
        let mut asks = Vec::new();
        for d in all {
            asks.push(Ask { action: d.action(), generation, what: self.what(view, &d)? });
        }
        Ok(asks)
    }

    /// The delivery an action id names, of the agent and handed to `generation`.
    fn named(&self, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32, action: &str) -> Result<Option<Delivery>, Error> {
        let Some(thing) = thing_of(action) else { return Ok(None) };
        Ok(self.b.get(O, view, side, &thing)?.filter(|d| d.action() == action && d.agent.as_ref() == Some(agent) && d.handed_to == Some(generation)))
    }

    /// Rows 11, 13 to 16, 21, 25: the sidecar of `generation` reports of the delivery its
    /// action id names, in the caller's unit. A report of another generation, one that names
    /// no delivery of the agent, or one whose turn is not the turn known of it, is no evidence
    /// about it and changes nothing. The turn a report names is known from then on (B3),
    /// whatever the state: a late echo after `in_doubt` still binds its turn.
    pub fn report(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, action: &str, report: Report) -> Result<Done, Error> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let Some(mut d) = self.named(B::view(unit), &side, agent, generation, action)? else { return Ok(done) };
        self.reported(unit, &mut d, report, &mut done)?;
        Ok(done)
    }

    /// The one path of a report about `d`, the sidecar's or one its file proves (B3): the turn
    /// it names is checked against the one known, or taught where the report is evidence for
    /// that (row 11); then the table, and what it settles, in the caller's unit. A report of
    /// another turn than the one known is about something else and proves nothing of `d`.
    fn reported(&self, unit: &mut B::Unit<'_>, d: &mut Delivery, report: Report, done: &mut Done) -> Result<(), Error> {
        if let Some(turn) = report.turn() {
            match (d.taken_in, teaches(d.kind, d.state, &report)) {
                (Some(known), _) if known != turn => return Ok(()),
                (Some(_), _) => {}
                (None, Some(t)) => {
                    d.taken_in = Some(t);
                    self.b.update(O, unit, d)?;
                }
                // A turn with nothing known to join it to is evidence of nothing.
                (None, None) => return Ok(()),
            }
        }
        self.apply(unit, d, &Event::Report(report), done)
    }

    /// The sidecar's `closed` (rows 6c, 13), or the pass for a generation the agent's row shows
    /// closed: the processes of the generation are gone, so every close of it that has not
    /// ended, waiting or handed, is known true, in one paged pass, none settling anything of
    /// its own; its harness is gone with them ([`Deliveries::harness_gone`]); and the agent
    /// is closed ([`Deliveries::agent_closed`]).
    pub fn closed(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<Done, Error> {
        let mut done = Done::default();
        let o = Obj { kind: Kind::Close, agent: agent.clone(), generation: Some(generation), turn: None, request: None };
        self.each_of(unit, &o, &[State::Waiting, State::Handed], &Event::CloseDone, &mut done)?;
        let gone = self.harness_gone(unit, agent, generation)?;
        done.more.extend(gone.more);
        self.agent_closed(unit, agent, &mut done)?;
        Ok(done)
    }

    /// Row 18a: the sweep of `generation` under the close's action id `action` ended what it
    /// left; in the unit that records what is left alive. Evidence names its delivery (B3):
    /// only while that close is handed to `generation` (its sweep in progress) do the closes
    /// of it handed take effect and the agent is closed ([`Deliveries::agent_closed`]); a
    /// sweep's end that matches no such close changes nothing.
    pub fn swept(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, action: &str) -> Result<Done, Error> {
        let mut done = Done::default();
        if !self.sweeping(B::view(unit), &self.b.unit_side(O, unit), agent, generation, action)? {
            return Ok(done);
        }
        let o = Obj { kind: Kind::Close, agent: agent.clone(), generation: Some(generation), turn: None, request: None };
        self.each_of(unit, &o, &[State::Handed], &Event::Swept, &mut done)?;
        self.agent_closed(unit, agent, &mut done)?;
        Ok(done)
    }

    /// Whether the close `action` names is handed to `generation` of `agent` on `side`: its
    /// sweep is in progress (row 18).
    pub fn sweeping(&self, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32, action: &str) -> Result<bool, Fault> {
        let Some(thing) = thing_of(action) else { return Ok(false) };
        Ok(self.b.get(O, view, side, &thing)?.is_some_and(|d| d.kind == Kind::Close && d.state == State::Handed && d.action() == action && d.agent.as_ref() == Some(agent) && d.handed_to == Some(generation)))
    }

    /// "The agent is closed", one event however it came about (a close's arrival, row 6; its
    /// sidecar's own `closed`; the sweep's end): what waits for it ends by row 9, `moot`,
    /// `agent_closed`, its sender told, and a role's message goes back unclaimed.
    fn agent_closed(&self, unit: &mut B::Unit<'_>, agent: &AgentId, done: &mut Done) -> Result<(), Error> {
        self.agent_gone(unit, agent, Reason::AgentClosed, done)
    }

    /// `turn_ended` (rows 21 to 23, 25 and 9): evidence about everything the generation took
    /// in that turn, joined by the keeper's own rows (B3): each message whose echo named the
    /// turn ends by how it ended and its reply grows by whether the turn answered it; each stop
    /// of the turn that was taken (or whose end is `unknown`) by whether `stopped_by` names it;
    /// a stop of the turn that waits is `moot`. A stop still handed was not taken: the end of
    /// its turn is no evidence about it.
    pub fn turn_ended(&self, unit: &mut B::Unit<'_>, turn: &Turn, how: TurnEnd, stopped_by: Option<&str>, posts: Posts) -> Result<Done, Error> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let (agent, g) = (&turn.agent, turn.generation);
        let mut after = None;
        loop {
            let page = self.b.turn_messages(O, B::view(unit), &side, agent, g, turn.n, after, PAGE)?;
            for d in &page {
                let mut d = d.clone();
                // A message's end is by how the turn ended alone: naming is a stop's.
                self.apply(unit, &mut d, &Event::Report(Report::TurnEnded { how, by_this: false }), &mut done)?;
                self.reply(unit, &mut d, turn, posts)?;
            }
            if page.len() < PAGE as usize {
                break;
            }
            after = page.last().map(|d| d.arrival_no);
        }
        let o = Obj { kind: Kind::Stop, agent: agent.clone(), generation: Some(g), turn: Some(turn.n), request: None };
        let mut after = None;
        loop {
            let page = self.b.of_object(O, B::view(unit), &side, &o, &[State::Taken, State::Unknown], after, PAGE)?;
            for d in &page {
                let by_this = stopped_by == Some(d.action().as_str());
                self.apply(unit, &mut d.clone(), &Event::Report(Report::TurnEnded { how, by_this }), &mut done)?;
            }
            if page.len() < PAGE as usize {
                break;
            }
            after = page.last().map(|d| d.arrival_no);
        }
        self.each_of(unit, &o, &[State::Waiting], &Event::Gone(Reason::TurnEnded), &mut done)?;
        Ok(done)
    }

    /// Writes what the turn showed of a message's reply, as it grows.
    fn reply(&self, unit: &mut B::Unit<'_>, d: &mut Delivery, turn: &Turn, posts: Posts) -> Result<(), Error> {
        let shown = self.chat.replied(B::view(unit), &d.message()?, turn, posts).map_err(chat_fault)?;
        let grown = grows(d.reply, shown);
        if grown != d.reply {
            d.reply = grown;
            self.b.update(O, unit, d)?;
        }
        Ok(())
    }

    /// In the unit of a post certain of its turn: the reply of every message taken in that
    /// turn grows by it (chat reads whether the post is in that message's place), once the
    /// turn's end has written one (before, the end reads it). Choosing a place for a post that
    /// names none is another question ([`Deliveries::bound`]).
    pub fn posted(&self, unit: &mut B::Unit<'_>, turn: &Turn) -> Result<(), Error> {
        let side = self.b.unit_side(O, unit);
        let mut after = None;
        loop {
            let page = self.b.turn_messages(O, B::view(unit), &side, &turn.agent, turn.generation, turn.n, after, PAGE)?;
            for d in page.iter().filter(|d| d.reply.is_some()) {
                self.reply(unit, &mut d.clone(), turn, Posts::Unknown)?;
            }
            if page.len() < PAGE as usize {
                return Ok(());
            }
            after = page.last().map(|d| d.arrival_no);
        }
    }

    /// Rows 9, 10, 17, 18: `agent`'s `generation` is known dead, one event for everything of
    /// it, in the caller's unit: what was handed to it ends by what its file shows (`file`,
    /// the reader's, given each delivery, in the reports' own terms), a close handed to it
    /// being swept (row 18, [`Done::sweep`]); its harness is gone with it
    /// ([`Deliveries::harness_gone`]). The daemon's attempt at a close that waits is its own
    /// entry ([`Deliveries::daemon_take`]).
    pub fn dead(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, file: &dyn Fn(&Delivery) -> File) -> Result<Done, Error> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let mut after = None;
        loop {
            let page = self.b.handed_to(O, B::view(unit), &side, agent, generation, IN_PROGRESS, after, PAGE)?;
            for d in &page {
                let mut d = d.clone();
                let file = file(&d);
                // What the file proves goes the live report's one path, in order; what is
                // still in progress after it ends by how far the record went (row 17).
                if let File::Proves(reports) = &file {
                    for r in reports {
                        self.reported(unit, &mut d, r.clone(), &mut done)?;
                    }
                }
                if d.state.in_progress() {
                    self.apply(unit, &mut d, &Event::Dead(file), &mut done)?;
                }
            }
            if page.len() < PAGE as usize {
                break;
            }
            after = page.last().map(|d| d.arrival_no);
        }
        let gone = self.harness_gone(unit, agent, generation)?;
        done.more.extend(gone.more);
        Ok(done)
    }

    /// Row 18: the daemon makes the attempt at what `agent`'s `generation`, known dead and with
    /// no sidecar bound, left for it (a close that waits) by the one hand, in the caller's
    /// unit. Its sweep is in [`Done::sweep`]. Nothing when one is in progress (B5): a close
    /// handed to a dead generation is its sweep in progress.
    pub fn daemon_take(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<Done, Error> {
        let mut done = Done::default();
        self.hand(unit, agent, generation, &By::Daemon, &mut done)?;
        Ok(done)
    }

    /// What the keeper's rows on `side` may owe that only the daemon's pass acts on, page by
    /// page after `after` ([`DeliveryStore`]'s `owing`): each agent and generation with a
    /// delivery that has not ended (in progress, a close open, an answer or a stop waiting),
    /// and each agent with a message waiting (no generation). The pass reads the agent's row
    /// to know whether its object is gone.
    pub fn owing(&self, view: &B::View<'_>, side: &Side, after: Option<(&AgentId, Option<u32>)>, limit: u32) -> Result<Paged<OwingKey, OwingKey>, Fault> {
        let limit = bounded(limit);
        Ok(Paged::of(self.b.owing(O, view, side, after, limit + 1)?, limit, Clone::clone))
    }

    /// Whether something other than a close is in progress handed to `agent`'s `generation` on
    /// `side`.
    pub fn in_progress(&self, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32) -> Result<bool, Fault> {
        Ok(self.b.handed_to(O, view, side, agent, generation, IN_PROGRESS, None, PAGE)?.iter().any(|d| d.kind != Kind::Close))
    }

    /// The closes of `agent`'s `generation` on `side` that are handed: each its sweep in
    /// progress when the generation is dead (row 18).
    pub fn sweeps(&self, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32) -> Result<Vec<Sweep>, Fault> {
        let o = Obj { kind: Kind::Close, agent: agent.clone(), generation: Some(generation), turn: None, request: None };
        Ok(self.b.of_object(O, view, side, &o, &[State::Handed], None, PAGE)?.into_iter().map(|d| Sweep { agent: agent.clone(), generation, action: d.action() }).collect())
    }

    /// Whether an answer or a stop of `agent`'s `generation` waits on `side`.
    pub fn waits_of(&self, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32) -> Result<bool, Fault> {
        self.b.waits(O, view, side, agent, Some(generation))
    }

    /// The channels with a role's message `unclaimed` on `side`, page by page after `after`.
    pub fn roles_unclaimed(&self, view: &B::View<'_>, side: &Side, after: Option<&Channel>, limit: u32) -> Result<Paged<Channel, Channel>, Fault> {
        let limit = bounded(limit);
        Ok(Paged::of(self.b.roles_unclaimed(O, view, side, after, limit + 1)?, limit, Clone::clone))
    }

    /// Row 17a: what was handed to the agent's `generation` on a former page machine cannot
    /// be known.
    pub fn not_knowable(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<Done, Error> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let mut after = None;
        loop {
            let page = self.b.handed_to(O, B::view(unit), &side, agent, generation, IN_PROGRESS, after, PAGE)?;
            for d in &page {
                self.apply(unit, &mut d.clone(), &Event::NotKnowable, &mut done)?;
            }
            if page.len() < PAGE as usize {
                return Ok(done);
            }
            after = page.last().map(|d| d.arrival_no);
        }
    }

    /// A thing's delivery on a side.
    pub fn delivery(&self, view: &B::View<'_>, side: &Side, thing: &ThingId) -> Result<Option<Delivery>, Fault> {
        self.b.get(O, view, side, thing)
    }

    /// The message the agent took in that turn (row 11), which is where its post without a
    /// place goes (`access::chat::post_place`): only when exactly one was taken in it
    /// (chat.md 3.2: only with certainty).
    pub fn bound(&self, view: &B::View<'_>, side: &Side, turn: &Turn) -> Result<Option<MessageId>, Fault> {
        match self.b.turn_messages(O, view, side, &turn.agent, turn.generation, turn.n, None, 2)?.as_slice() {
            [d] => d.message().map(Some),
            _ => Ok(None),
        }
    }

    /// Calls `f` after every committed change to the deliveries.
    pub fn watch(&self, f: Box<dyn Fn(DeliveryChanged) + Send + Sync>) {
        Port::watch(self.b, O, f);
    }
}
