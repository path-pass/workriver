//! `delivery` (delivery.md): everything sent to an agent, one row per thing, and what its
//! sidecar stated of it. The data service records and judges nothing itself (R6): a row
//! that is not ended takes what is stated, an ended row never changes, and the one state not
//! written from a statement is a close's of a start that is over (R8).
//!
//! It opens no unit of its own: every entry that writes takes the caller's unit. What a unit
//! writes is raised on it ([`Port::raise`]) and given to the agent's sidecar after the commit
//! ([`Deliveries::on_given`]; R2), and every delivery not ended is given at every `hello`
//! ([`Deliveries::given`]).
//!
//! The functions: [`Deliveries::write`] (a stop, a close, an answer, in the unit that writes
//! it), [`Deliveries::of_message`] (a message to an agent or a role, in the unit of its post,
//! through the [`deliverer`] chat is given), [`Deliveries::given`] and
//! [`Deliveries::given_one`] (what a `give` carries), [`Deliveries::stated`] (an `entry`)
//! and [`Deliveries::swept`] and [`start_over`] (R8). Others read [`closes_open`] and
//! [`closes_of`]; the page reads [`of_things`] and [`line`] (page.md section 9, 5.3).
//!
//! What it reads of other owners comes through two seams the caller hands it: [`Things`]
//! (an answer's content and where its request was asked, where an agent is) and [`Notices`]
//! (section 9's message, [`ChatNotices`] through chat). Messages are chat's.

#[cfg(feature = "dev")]
pub mod dev;
mod posts;
mod row;
pub(crate) mod store;

pub use posts::ChatNotices;
pub use row::{Kind, Sender, State, close_id, order_id, prompt_id, reason, thing_of};
pub use store::{Delivery, OnGiven, Origin, Timed};

use std::collections::{BTreeSet, HashMap};

use workriver_chat::{Addressed, Author, Chat, ChatStore, Deliver, Place, Recipient};
use workriver_unit::{Backend, Fault, FaultKind};

use crate::access::Facts;
use crate::agents::{self, AgentsStore};
use crate::ids::{AgentId, DraftId, MessageId, ThingId};
use crate::inputs::InputsStore;
use crate::projects::ProjectsStore;
use crate::work::RecordKind;
use store::{Change, Own, Port};

/// `delivery`'s storage port, as a bound: its methods are not reachable through it (code.md
/// 4.5 item 2), as with `merges`.
pub trait DeliveryStore: Port {}

impl<B: Port> DeliveryStore for B {}

const O: Own = Own(());

/// What `agents` and `inputs` say of a thing that is not a message, and where an agent is.
/// It only reads.
pub trait Things<B: Backend>: Send + Sync {
    /// The answer an answer's row holds: written in its delivery's unit, so always there.
    fn answer(&self, view: &B::View<'_>, thing: &ThingId) -> Result<Answer, Fault>;
    /// The card of the request an answer answers: its failure notice goes where the card is
    /// (decision 127).
    fn card(&self, view: &B::View<'_>, thing: &ThingId) -> Result<MessageId, Fault>;
    /// Where `agent` is: its doing task's thread, else its intent's channel, else its
    /// project's.
    fn place_for(&self, view: &B::View<'_>, agent: &AgentId) -> Result<Place, Fault>;
    /// What workriver says with `message`, a notice of `record`, in its own words: of a
    /// task's delivery its counts; of a gate's answer what is next for `to`, who it is given to. The
    /// same each time the message is given.
    fn said_with(&self, view: &B::View<'_>, message: &MessageId, to: &Recipient, record: &workriver_chat::RecordRef) -> Result<Option<String>, Fault>;
    /// How many files `message` has.
    fn files(&self, view: &B::View<'_>, message: &MessageId) -> Result<usize, Fault>;
}

/// What follows from a statement, in the unit that records it.
pub trait Notices<B: Backend>: Send + Sync {
    /// Section 9: whom to tell of a delivery that ended `not_done` or `unknown`. Chat posts the
    /// notice, if any.
    fn failed(&self, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<(), Fault>;
    /// What a message to an agent was for when it ended `not_done` or `taken_back`: the question it
    /// answers is open again (`inputs`).
    fn came_to_nothing(&self, unit: &mut B::Unit<'_>, message: &MessageId) -> Result<(), Fault>;
    /// The delivery began, or its begin was told again: a schedule's run covers the times that
    /// passed (runtime.md 6.1).
    fn begun(&self, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<(), Fault>;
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

/// An answer to a request, in one of the shapes a request takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Option(String),
    Form(serde_json::Value),
}

/// What a delivery asks (sidecar.md 3.4's `what`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// `asked_for`: the start in which its recipient asked, without waiting, what it answers.
    Prompt { text: String, asked_for: Option<u32> },
    Stop { generation: u32, turn: u32 },
    Answer { generation: u32, request: u64, answer: Answer },
    Close { generation: u32 },
}

/// One delivery as a `give` carries it (sidecar.md 3.4): its kind is what it asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    pub id: String,
    pub what: What,
    pub order_no: u32,
    pub no: i64,
    /// A message the user asked to take back.
    pub void: bool,
    /// The row is `begun`: a start that is over had it.
    pub begun: bool,
}

/// What a thing that is not a message is about: each names its object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Answer { request: u64 },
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

    /// Its order number (delivery.md R4). A message's is its writer's, which chat writes with
    /// the message.
    pub fn order_no(&self) -> u32 {
        match self {
            Order::Close => 100,
            Order::Stop { .. } => 200,
            Order::Answer { .. } => 300,
        }
    }
}

/// A stop, a close or an answer, as it is written: for `agent`'s start `generation`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct New {
    pub order: Order,
    pub thing: ThingId,
    pub origin: Origin,
    pub by: Sender,
    pub agent: AgentId,
    pub generation: u32,
}

/// What a sidecar stated of one entry (sidecar.md 3.3's `entry`), in delivery's terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    pub id: String,
    pub state: State,
    pub reason: Option<String>,
    pub generation: Option<u32>,
    pub turn: Option<u32>,
}

/// A close's end when what it asks is so (R8).
const EFFECT: Change<'static> = Change { state: State::Effect, reason: None, generation: None, turn: None };

/// The closes of `agent` not ended: what the machine service is asked to carry out for a
/// start whose sidecar is dead (R8).
pub fn closes_open<B: DeliveryStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<Vec<Delivery>, Fault> {
    Ok(b.not_ended(O, view, agent)?.into_iter().map(|t| t.row).filter(|d| d.kind == Kind::Close).collect())
}

/// The rows of these things, those that have one, in no order: a page's messages' states
/// (page.md section 9).
pub fn of_things<B: DeliveryStore>(b: &B, view: &B::View<'_>, things: &[ThingId]) -> Result<Vec<Timed>, Fault> {
    b.of_things(O, view, things)
}

/// The places of one agent's waiting messages, from its rows not ended in the order of R4's
/// two numbers (delivery.md section 9; page.md 5.3), each computed once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    places: HashMap<ThingId, u32>,
}

impl Line {
    /// The line of an agent's rows not ended, by (order number, written number): among the
    /// waiting messages the sidecar's condition is one (the agent is free), so R4's numbers
    /// are their order.
    pub fn new(rows: Vec<Timed>) -> Line {
        Line { places: rows.into_iter().map(|t| t.row).filter(Line::has_place).map(|d| d.thing).zip(1..).collect() }
    }

    /// Whether a row has a place in its agent's line: a waiting message.
    pub fn has_place(d: &Delivery) -> bool {
        d.kind == Kind::Message && d.state == State::Waiting
    }

    /// A waiting message's place among the agent's waiting messages, from 1.
    pub fn place(&self, thing: &ThingId) -> Option<u32> {
        self.places.get(thing).copied()
    }
}

/// `agent`'s line: one read of its rows not ended.
pub fn line<B: DeliveryStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<Line, Fault> {
    Ok(Line::new(b.not_ended(O, view, agent)?))
}

/// What waits for `agent` (page.md 5.3; R24 widened): its rows not ended, in R4's order (the
/// order number, then the written number), the order its sidecar takes them in.
pub fn waiting<B: DeliveryStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<Vec<Timed>, Fault> {
    b.not_ended(O, view, agent)
}

/// Which of `agents` have a message not ended, in one read: what waits for a harness that
/// cannot be used now (page.md 7.2). One begun is being tried (section 5 of delivery.md).
pub fn message_waits<B: DeliveryStore>(b: &B, view: &B::View<'_>, agents: &[AgentId]) -> Result<BTreeSet<AgentId>, Fault> {
    b.message_waits(O, view, agents)
}

/// What an agent's rows not ended say of it (page.md 5.3, "what waits for the agent"): the
/// message it is held at, `begun` and its evidence not come (delivery.md 5: a free agent has
/// none, so there is one at most), and how many rows wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    pub held: Option<Timed>,
    pub waiting: u32,
}

impl Hold {
    pub fn of(rows: &[Timed]) -> Hold {
        let held = rows.iter().find(|t| t.row.kind == Kind::Message && t.row.state == State::Begun).cloned();
        Hold { held, waiting: rows.iter().filter(|t| t.row.state == State::Waiting).count() as u32 }
    }
}

/// R8: every close of `agent`'s start `generation` not ended is `effect`, what it asks being
/// so; an ended one takes nothing (R6). Called in the unit that accounts for that start, and
/// in the unit that writes a close of a start already over (`agents::close_by_user`): no
/// close ever waits on a start that is over.
pub fn start_over<B: DeliveryStore>(b: &B, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<(), Fault> {
    for c in b.closes_of(O, B::view(unit), agent, generation)?.into_iter().filter(|c| !c.state.ended()) {
        b.change(O, unit, agent, &c.thing, &EFFECT)?;
    }
    Ok(())
}

/// The user's stops and closes of `agent` that are not ended, then the last that ended
/// (R24's part of an agent, page.md 14.1), by written number.
pub fn user_orders<B: DeliveryStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<Vec<Delivery>, Fault> {
    b.user_orders(O, view, agent)
}

/// The closes of `agent`'s start `generation`, ended or not, the user's first, then by
/// written number: who closed that start (runtime.md 12.4).
pub fn closes_of<B: DeliveryStore>(b: &B, view: &B::View<'_>, agent: &AgentId, generation: u32) -> Result<Vec<Delivery>, Fault> {
    b.closes_of(O, view, agent, generation)
}

/// All closes of a set of starts, the governing close of each first.
pub(crate) fn closes_in<B: DeliveryStore>(b: &B, view: &B::View<'_>, starts: &[(AgentId, u32)]) -> Result<Vec<Delivery>, Fault> {
    b.closes_in(O, view, starts)
}

/// `delivery` over one backend, with the seams it reads and posts through.
pub struct Deliveries<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
    pub things: &'a dyn Things<B>,
    pub notices: &'a dyn Notices<B>,
    /// The agents' rows: a sender's role for a prompt's head, a recipient's scope.
    pub facts: &'a dyn Facts<B>,
}

/// What chat calls to write the delivery of a post to an agent or a role, in the unit of
/// the post (chat.md 4), and again when the user takes one back: `delivery` around the chat
/// it is called from. `node` and the tests' world build it once, by this function.
pub fn deliverer<B>(b: &'static B, things: &'static dyn Things<B>, facts: &'static dyn Facts<B>) -> Deliver<B>
where
    B: DeliveryStore + ChatStore + AgentsStore + ProjectsStore + InputsStore + crate::work::WorkStore + 'static,
{
    Deliver::new(move |chat: &Chat<B>, unit: &mut B::Unit<'_>, a: &Addressed| {
        let notices = ChatNotices { b, chat, facts, things };
        Deliveries { b, chat, things, notices: &notices, facts }.of_message(unit, a).map_err(workriver_chat::Error::Fault)
    })
}

/// The only insert: a new row with the next written number, raised to be given.
fn insert<B: DeliveryStore>(b: &B, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<Delivery, Fault> {
    let d = b.put(O, unit, d)?;
    b.raise(O, unit, &d.thing, &d.agent)?;
    Ok(d)
}

/// The row of a thing: what another owner reads of the delivery it wrote (an answer's state).
pub fn of_thing<B: DeliveryStore>(b: &B, view: &B::View<'_>, thing: &ThingId) -> Result<Option<Delivery>, Fault> {
    b.get(O, view, thing)
}

/// A stop, a close or an answer, `waiting`, in the caller's unit. Returns its row. What
/// [`Deliveries::write`] writes, for a writer that holds the store alone (`agents`' user's
/// close, which takes its mark up in the same unit).
pub fn write<B: DeliveryStore>(b: &B, unit: &mut B::Unit<'_>, t: &New) -> Result<Delivery, Fault> {
    let kind = t.order.kind();
    let (turn, request) = match t.order {
        Order::Answer { request } => (None, Some(request)),
        Order::Stop { turn } => (Some(turn), None),
        Order::Close => (None, None),
    };
    insert(b, unit, &Delivery {
        kind,
        thing: t.thing.clone(),
        origin: t.origin,
        by: Some(t.by.clone()),
        agent: t.agent.clone(),
        generation: Some(t.generation),
        turn,
        request,
        order_no: t.order.order_no(),
        no: 0,
        state: State::Waiting,
        reason: None,
    })
}

impl<B: DeliveryStore + ChatStore + AgentsStore> Deliveries<'_, B> {
    /// A stop, a close or an answer, `waiting`, in the caller's unit. Returns its row.
    pub fn write(&self, unit: &mut B::Unit<'_>, t: &New) -> Result<Delivery, Fault> {
        write(self.b, unit, t)
    }

    /// A message to an agent or a role, in the unit of its post: its row `waiting` for the
    /// agent (a role's: the agent of that role, one for its life), or `not_done
    /// not_visible` when that agent may not read the message's place, its sender told. One it is
    /// given is something new to it, unless it is a reminder (runtime.md 6). A
    /// take-back only raises the row: it is given again, now void (delivery.md 7).
    pub fn of_message(&self, unit: &mut B::Unit<'_>, a: &Addressed) -> Result<(), Fault>
    where
        B: crate::work::WorkStore,
    {
        let thing = ThingId::parse(a.message.as_str()).map_err(|_| broken(format!("message {} is no thing id", a.message)))?;
        if a.void {
            // The row names its agent; a message whose delivery was never written has none to
            // give again.
            return match self.b.get(O, B::view(unit), &thing)? {
                Some(d) => self.b.raise(O, unit, &thing, &d.agent),
                None => Ok(()),
            };
        }
        let view = B::view(unit);
        let agent = match &a.recipient {
            Recipient::Agent(id) => id.clone(),
            Recipient::Manager | Recipient::Teamlead => {
                let intent = match (&a.recipient, &a.place.channel) {
                    (Recipient::Teamlead, workriver_chat::Channel::Intent(i)) => Some(i),
                    (Recipient::Teamlead, _) => return Err(broken(format!("message {} is to a teamlead outside an intent", a.message))),
                    _ => None,
                };
                agents::role(self.b, view, &a.project, intent)?.ok_or_else(|| broken(format!("message {} is to a role with no row", a.message)))?.id
            }
            Recipient::Human => return Err(broken(format!("message {} to the user was given to delivery", a.message))),
        };
        // A message is the one thing whose content the recipient is given to read. Its
        // recipient is an agent of ours: one that is not there is a fault.
        let row = self.facts.agent(view, &agent)?.ok_or_else(|| broken(format!("message {} is to agent {agent}, which is not there", a.message)))?;
        let blind = row.blind.as_ref().map(|t| self.facts.blind(view, t)).transpose()?;
        let scope = crate::access::chat::scope_of(&row.agent, blind.as_ref()).map_err(access_fault)?;
        let visible = self.chat.place_of(view, &scope, &a.message).map_err(chat_fault)?.is_some();
        let d = insert(self.b, unit, &Delivery {
            kind: Kind::Message,
            thing,
            origin: Origin::Row,
            by: None,
            agent,
            generation: None,
            turn: None,
            request: None,
            order_no: a.order_no,
            no: 0,
            state: if visible { State::Waiting } else { State::NotDone },
            reason: (!visible).then(|| reason::NOT_VISIBLE.to_string()),
        })?;
        if !visible {
            self.notices.failed(unit, &d)?;
        } else if !self.is_reminder(B::view(unit), &a.message)? {
            agents::news(self.b, unit, &d.agent)?;
        }
        Ok(())
    }

    /// Whether `message` is an idle reminder, which is nothing new to who gets it (runtime.md 6).
    fn is_reminder(&self, view: &B::View<'_>, message: &MessageId) -> Result<bool, Fault> {
        let m = self.chat.given(view, message).map_err(chat_fault)?;
        Ok(m.and_then(|m| m.record).and_then(|r| r.said).as_deref() == Some(agents::REMINDER_SAID))
    }

    /// What a `give` carries of `d`.
    fn given_of(&self, view: &B::View<'_>, d: &Delivery) -> Result<Given, Fault> {
        let missing = || broken(format!("the content of {} {} is not there", d.kind.code(), d.thing));
        let named = |what: Option<u32>, of: &str| what.ok_or_else(|| broken(format!("the {} {} names no {of}", d.kind.code(), d.thing)));
        let (what, id, void) = match d.kind {
            Kind::Message => {
                let m = MessageId::parse(d.thing.as_str()).map_err(|_| broken(format!("the message delivery {} names no message", d.thing)))?;
                let a = self.chat.addressed_one(view, &m).map_err(chat_fault)?.ok_or_else(missing)?;
                let role = match &a.author {
                    Author::Agent(by) => Some(self.facts.agent(view, by)?.ok_or_else(|| broken(format!("agent {by}, the author of message {m}, is not there")))?.agent.role),
                    _ => None,
                };
                let blind = self.facts.agent(view, &d.agent)?.ok_or_else(missing)?.blind.is_some();
                let message = self.chat.given(view, &m).map_err(chat_fault)?.ok_or_else(missing)?;
                let said = message.record.as_ref().map(|r| self.things.said_with(view, &m, &a.recipient, r)).transpose()?.flatten();
                // Never a file's name: this line is workriver's own.
                let files = Some(self.things.files(view, &m)?).filter(|n| *n > 0).map(|n| format!("Files: {n}. `workriver chat show {m}` gives you your own copies."));
                let said: Vec<_> = said.into_iter().chain(files).collect();
                let text = message.form(role, blind, (!said.is_empty()).then(|| said.join(" ")).as_deref());
                (What::Prompt { text, asked_for: self.asked_for(view, &message, &d.agent)? }, prompt_id(&d.thing, &a.recipient.code()), a.void)
            }
            Kind::Answer => {
                let request = d.request.ok_or_else(|| broken(format!("the answer {} names no request", d.thing)))?;
                let answer = self.things.answer(view, &d.thing)?;
                (What::Answer { generation: named(d.generation, "start")?, request, answer }, order_id(&d.thing), false)
            }
            Kind::Stop => (What::Stop { generation: named(d.generation, "start")?, turn: named(d.turn, "turn")? }, order_id(&d.thing), false),
            Kind::Close => (What::Close { generation: named(d.generation, "start")? }, close_id(&d.thing), false),
        };
        Ok(Given { id, what, order_no: d.order_no, no: d.no, void, begun: d.state == State::Begun })
    }

    /// The start in which `agent` asked, and did not wait for, the question `message` is the
    /// user's answer to: its draft begins with the id of that question's card (chat.md 7).
    fn asked_for(&self, view: &B::View<'_>, message: &workriver_chat::Message, agent: &AgentId) -> Result<Option<u32>, Fault> {
        let card = message.draft.as_deref().and_then(|d| DraftId::parse(d).ok()).filter(|_| message.author == Author::Human).map(|d| d.opening().0);
        let card = card.map(|c| self.chat.given(view, &c).map_err(chat_fault)).transpose()?.flatten();
        let card = card.filter(|c| c.author == Author::Agent(agent.clone()) && c.record.as_ref().is_some_and(|r| r.kind == RecordKind::Question.code()));
        Ok(card.and_then(|c| agents::question::asked_in(c.draft.as_deref()?)))
    }

    /// Every delivery of `agent` not ended, with its content, by (order number, written
    /// number): what a `give` after `hello` carries (R2).
    pub fn given(&self, view: &B::View<'_>, agent: &AgentId) -> Result<Vec<Given>, Fault> {
        self.b.not_ended(O, view, agent)?.iter().map(|t| self.given_of(view, &t.row)).collect()
    }

    /// The delivery of `thing` with its content, if it is not ended: what a `give` after the
    /// commit that raised it (with its agent) carries. A thing with no row, or an ended one,
    /// gives nothing.
    pub fn given_one(&self, view: &B::View<'_>, thing: &ThingId) -> Result<Option<Given>, Fault> {
        match self.b.get(O, view, thing)? {
            Some(d) if !d.state.ended() => Ok(Some(self.given_of(view, &d)?)),
            _ => Ok(None),
        }
    }

    /// What `agent`'s sidecar stated of one entry (R6), in the caller's unit: a row of that
    /// agent that is not ended takes it; an ended row, and an id the agent has no row for,
    /// are left. Section 9 decides whom to tell of a `not_done` or `unknown` end. Every
    /// id stated came from a `give` of this service: one that names no thing is broken.
    /// Return only a well-formed id absent from the whole database (machines.md 7.3).
    pub fn stated(&self, unit: &mut B::Unit<'_>, agent: &AgentId, s: &Statement) -> Result<Option<ThingId>, Fault> {
        let thing = thing_of(&s.id).ok_or_else(|| broken(format!("agent {agent} stated an entry {:?} that names no delivery", s.id)))?;
        let change = Change { state: s.state, reason: s.reason.as_deref(), generation: s.generation, turn: s.turn };
        if !self.b.change(O, unit, agent, &thing, &change)? {
            let Some(row) = self.b.get(O, B::view(unit), &thing)? else { return Ok(Some(thing)) };
            tracing::info!(%agent, %thing, other = row.agent != *agent, ended = row.state.ended(), "delivery left unchanged");
            return Ok(None);
        }
        let changed = |unit: &B::Unit<'_>| self.b.get(O, B::view(unit), &thing)?.ok_or_else(|| broken(format!("the delivery {thing} just changed is not there")));
        match s.state {
            State::NotDone | State::Unknown | State::TakenBack => {
                let d = changed(unit)?;
                if s.state != State::Unknown && let (Kind::Message, Ok(m)) = (d.kind, MessageId::parse(thing.as_str())) {
                    self.notices.came_to_nothing(unit, &m)?;
                }
                if s.state != State::TakenBack {
                    self.notices.failed(unit, &d)?;
                }
            }
            State::Begun => self.notices.begun(unit, &changed(unit)?)?,
            State::Waiting | State::Effect => {}
        }
        Ok(None)
    }

    /// R8: the machine service ended what `agent`'s dead start left, under the close
    /// `thing`'s id: whether that close is `agent`'s and not ended. The unit that accounts for
    /// the start ends it ([`start_over`]).
    pub fn swept(&self, view: &B::View<'_>, agent: &AgentId, generation: u32, thing: &ThingId) -> Result<bool, Fault> {
        Ok(self.b.get(O, view, thing)?.is_some_and(|d|
            d.kind == Kind::Close && d.agent == *agent && d.generation == Some(generation) && !d.state.ended()))
    }

    /// R8, in the unit that accounts for `agent`'s start `generation`: [`start_over`].
    pub fn start_over(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<(), Fault> {
        start_over(self.b, unit, agent, generation)
    }

    /// The row of a thing.
    pub fn delivery(&self, view: &B::View<'_>, thing: &ThingId) -> Result<Option<Delivery>, Fault> {
        self.b.get(O, view, thing)
    }

    /// Calls `f` after every committed change to `delivery`'s rows, outside the unit.
    pub fn watch(&self, f: Box<dyn Fn() + Send + Sync>) {
        Port::watch(self.b, O, f)
    }

    /// Calls `f` after every commit that raised things, with each once and the agent it is
    /// delivered to: what to give (R2).
    pub fn on_given(&self, f: OnGiven) {
        self.b.raised(O, f)
    }
}
