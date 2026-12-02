//! `delivery` (delivery.md): everything sent to an agent, from written to dealt with. It is
//! the only writer of a delivery's state. Every change goes through [`step`], the one
//! function the rows of the transition table map onto ([`ROWS`]); what a row writes besides
//! the state (the fence, the settling of what waits on the same object, the notice to the
//! sender, the sweep, `more`) is in its [`Change`], and this module carries it out in the
//! same unit.
//!
//! What it reads of other owners comes through two seams the caller hands it, until those
//! owners are built: [`Objects`] (what `agents` and `inputs` say of a delivery's object, the
//! fence's columns, the take-back and the content of a thing that is not a message) and
//! [`Notices`] (row 24's message, [`ChatNotices`] through chat). Messages are chat's: their
//! arrival reads what chat addressed to the side, their take-back chat's `void_at`, their
//! prompt chat's one form.
//!
//! The consumer (the daemon's side of the sidecar connection) calls, on its side:
//! [`Deliveries::arrive_messages`] and [`Deliveries::arrive`] when things come, then tells
//! the agents in [`Done::more`] `more`; [`Deliveries::take`] on a `take`, and sends `ask`
//! with what it returns (committed `handed` already); [`Deliveries::owed`] after a `hello`;
//! [`Deliveries::report`] and [`Deliveries::turn_ended`] for the sidecar's notices;
//! [`Deliveries::dead`], [`Deliveries::died`] and [`Deliveries::swept`] for a generation
//! known dead and its sweep; [`Deliveries::claim`], [`Deliveries::gone`],
//! [`Deliveries::take_back`] and [`Deliveries::take_backs`] when objects and things change.

mod posts;
pub mod sqlite;
mod store;
mod table;

use std::collections::BTreeSet;

pub use posts::ChatNotices;
pub use store::{Delivery, DeliveryChanged, Origin};
pub use table::{Change, Event, FileShows, Kind, NotWritten, Object, ROWS, Reason, Report, Row, Sender, State, TurnEnd, step};

use workriver_chat::{Chat, ChatStore, Posts, Recipient, Source, Turn};
use workriver_unit::{Backend, Fault, FaultKind, Side};

use crate::access::Facts;
use crate::ids::{AgentId, IntentId, MessageId, ProjectId, ThingId};
use store::{Own, Port};

/// `delivery`'s storage port, as a bound: its methods are not reachable through it (code.md
/// 4.5 item 2), as with `merges`.
pub trait DeliveryStore: Port {}

impl<B: Port> DeliveryStore for B {}

const O: Own = Own(());

/// How many rows one read of a list takes.
const PAGE: u32 = 64;

/// What the owners of a delivery's object say of it, and the fence's record (inputs.md 2.4),
/// which is the agent's row. `agents` and `inputs` implement it when they are built.
pub trait Objects<B: Backend>: Send + Sync {
    /// The object of `d` now, as this side's rows show it (delivery.md section 2, "the
    /// object is gone when"; section 4.1's reasons): for a message to an agent, that agent;
    /// for a role, its holder or none; an answer's request, a stop's turn, a close's
    /// generation.
    fn object(&self, view: &B::View<'_>, d: &Delivery) -> Result<Object, Fault>;
    /// Whether the take-back of `d`'s thing was asked, for a thing that is not a message
    /// (its row's `void_at`). A local thing has none.
    fn void(&self, view: &B::View<'_>, d: &Delivery) -> Result<bool, Fault>;
    /// The answer `d` carries, as its row holds it.
    fn answer(&self, view: &B::View<'_>, d: &Delivery) -> Result<Option<Answer>, Fault>;
    /// Writes the fence for a close that arrived (row 6), in its unit.
    fn fence(&self, unit: &mut B::Unit<'_>, close: &Delivery) -> Result<(), Fault>;
    /// Lifts it (row 8), in the take-back's unit.
    fn unfence(&self, unit: &mut B::Unit<'_>, close: &Delivery) -> Result<(), Fault>;
}

/// Row 24: one system message to whoever sent a delivery that ended `no_effect`, `unknown`
/// or `moot`, posted in the unit that writes the end.
pub trait Notices<B: Backend>: Send + Sync {
    fn failed(&self, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<(), Fault>;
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
    Answer { request: String, answer: Answer },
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
    pub open: Vec<String>,
}

/// What a sidecar stated in `hello` it can carry out (`carries`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carries {
    pub what: Vec<String>,
    pub answers: Vec<String>,
}

/// A thing that is not a message, as it arrives: an answer, a stop or a close, from its row
/// in P or written on its side (`local`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewThing {
    pub kind: Kind,
    pub thing: ThingId,
    pub origin: Origin,
    pub by: Sender,
    pub project: ProjectId,
    pub intent: Option<IntentId>,
    pub agent: AgentId,
    pub generation: u32,
    pub turn: Option<u32>,
    pub request: Option<String>,
}

/// An object that is gone (row 9), as its owner records its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Of {
    /// Every waiting delivery of the agent (a role's message goes back unclaimed).
    Agent(AgentId),
    Request { agent: AgentId, generation: u32, request: String },
    Turn { agent: AgentId, generation: u32, turn: u32 },
    /// A role's messages that wait unclaimed, in a channel.
    Role { role: Recipient, project: ProjectId, intent: Option<IntentId> },
}

/// What the caller does after the unit: tell these agents' sidecars `more`, and start the
/// sweep of these generations (section 9).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub more: BTreeSet<AgentId>,
    pub sweep: Vec<(AgentId, u32)>,
}

impl Delivery {
    /// The action id the sidecar carries (sidecar.md 3.4).
    pub fn action(&self) -> String {
        match self.kind {
            Kind::Message => format!("prompt:{}/{}", self.thing, self.recipient.as_ref().map(Recipient::code).unwrap_or_default()),
            Kind::Answer | Kind::Stop => format!("order:{}", self.thing),
            Kind::Close => format!("close:{}/{}", self.agent.as_ref().map(|a| a.to_string()).unwrap_or_default(), self.generation.unwrap_or_default()),
        }
    }

    /// The object B5's exclusion is about: a message's agent; an answer's request, a stop's
    /// turn and a close's generation, each of its agent.
    fn object(&self) -> (Kind, Option<&AgentId>, Option<u32>, Option<u32>, Option<&str>) {
        match self.kind {
            Kind::Message => (self.kind, self.agent.as_ref(), None, None, None),
            Kind::Answer => (self.kind, self.agent.as_ref(), self.generation, None, self.request.as_deref()),
            Kind::Stop => (self.kind, self.agent.as_ref(), self.generation, self.turn, None),
            Kind::Close => (self.kind, self.agent.as_ref(), self.generation, None, None),
        }
    }

    /// An attempt of its kind on its object holds another: a message handed or taken, any
    /// other kind handed.
    fn holds(&self) -> bool {
        self.state == State::Handed || (self.kind == Kind::Message && self.state == State::Taken)
    }

    /// B5's condition, as the situation of the sidecar of `generation` states it (B1's
    /// table): a message when free; an answer when its request is open; a stop when its
    /// turn runs; a close always. The object names a generation for all but a message.
    fn meets(&self, generation: u32, s: &Situation) -> bool {
        let this = self.generation.is_none_or(|g| g == generation);
        this && match self.kind {
            Kind::Message => s.free,
            Kind::Answer => s.open.iter().any(|o| Some(o.as_str()) == self.request.as_deref()),
            Kind::Stop => s.turn.is_some() && s.turn == self.turn,
            Kind::Close => true,
        }
    }

    fn message(&self) -> Result<MessageId, Fault> {
        MessageId::parse(self.thing.as_str()).map_err(|_| Fault::new(FaultKind::Broken, format!("the message delivery {} names no message", self.thing)))
    }
}

fn chat_fault(e: workriver_chat::Error) -> Fault {
    match e {
        workriver_chat::Error::Fault(f) => f,
        workriver_chat::Error::Refused(r) => Fault::new(FaultKind::Refused, format!("chat: {r}")),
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
    /// The sender's role, for the head of a prompt.
    pub facts: &'a dyn Facts<B>,
}

impl<B: DeliveryStore + ChatStore> Deliveries<'_, B> {
    /// Applies `event` to `d` by [`step`], writes it and carries out what the row writes
    /// besides. Nothing when the table has no such arrow.
    fn apply(&self, unit: &mut B::Unit<'_>, d: &mut Delivery, event: &Event, done: &mut Done) -> Result<(), Fault> {
        let Some(c) = step(Some(d.state), d.kind, event, &d.by) else { return Ok(()) };
        if let Some(to) = c.to {
            d.state = to;
            d.reason = c.reason;
            if let Some(a) = &c.agent {
                d.agent = a.clone();
            }
            d.turn = c.turn.or(d.turn);
            d.handed_to = c.handed_to.or(d.handed_to);
            d.not_made += u32::from(c.not_made);
            self.b.update(O, unit, d)?;
        }
        self.carry_out(unit, d, &c, done)
    }

    /// What a row writes besides the state, in the same unit.
    fn carry_out(&self, unit: &mut B::Unit<'_>, d: &Delivery, c: &Change, done: &mut Done) -> Result<(), Fault> {
        if c.notify {
            self.notices.failed(unit, d)?;
        }
        if let (true, Some(a)) = (c.more, &d.agent) {
            done.more.insert(a.clone());
        }
        if let (true, Some(a), Some(g)) = (c.sweep, &d.agent, d.handed_to) {
            done.sweep.push((a.clone(), g));
        }
        if c.fence {
            self.objects.fence(unit, d)?;
            let agent = d.agent.clone().ok_or_else(|| broken(format!("the close {} names no agent", d.thing)))?;
            self.agent_gone(unit, &d.side, &agent, Reason::AgentClosed, done)?;
        }
        if c.unfence {
            let agent = d.agent.clone().ok_or_else(|| broken(format!("the close {} names no agent", d.thing)))?;
            let view = B::view(unit);
            let mut others = self.b.in_progress(O, view, &d.side, &agent)?;
            others.extend(self.all_waiting(view, &d.side, &agent)?);
            if !others.iter().any(|o| o.kind == Kind::Close && o.generation == d.generation) {
                self.objects.unfence(unit, d)?;
            }
        }
        if c.settle {
            // What waits on the same object is no longer possible, or is known true.
            let event = match d.kind {
                Kind::Answer => Event::Gone(Reason::AlreadyAnswered),
                Kind::Stop => Event::Gone(Reason::TurnEnded),
                Kind::Close => Event::CloseDone,
                Kind::Message => return Ok(()),
            };
            let Some(agent) = &d.agent else { return Ok(()) };
            for mut w in self.all_waiting(B::view(unit), &d.side, agent)? {
                if w.object() == d.object() {
                    self.apply(unit, &mut w, &event, done)?;
                }
            }
        }
        Ok(())
    }

    fn all_waiting(&self, view: &B::View<'_>, side: &Side, agent: &AgentId) -> Result<Vec<Delivery>, Fault> {
        let mut all: Vec<Delivery> = Vec::new();
        loop {
            let after = all.last().map(|d| (d.order_no, d.arrival_no));
            let page = self.b.waiting(O, view, side, agent, after, PAGE)?;
            let last = page.len() < PAGE as usize;
            all.extend(page);
            if last {
                return Ok(all);
            }
        }
    }

    /// Row 9 for every waiting delivery of the agent but its closes: a role's message goes
    /// back unclaimed (B1: its object is the role), the rest is `moot`.
    fn agent_gone(&self, unit: &mut B::Unit<'_>, side: &Side, agent: &AgentId, reason: Reason, done: &mut Done) -> Result<(), Fault> {
        for mut w in self.all_waiting(B::view(unit), side, agent)? {
            let event = match w.recipient {
                Some(Recipient::Manager | Recipient::Teamlead) => Event::HolderGone,
                _ => Event::Gone(reason),
            };
            self.apply(unit, &mut w, &event, done)?;
        }
        Ok(())
    }

    /// Rows 6 to 6c: gives a thing its row on the unit's side, once.
    fn arrive_row(&self, unit: &mut B::Unit<'_>, mut d: Delivery, void: bool) -> Result<Done, Fault> {
        let mut done = Done::default();
        if self.b.get(O, B::view(unit), &d.side, &d.thing)?.is_some() {
            return Ok(done);
        }
        let object = self.objects.object(B::view(unit), &d)?;
        let event = Event::Arrive { void, object };
        let c = step(None, d.kind, &event, &d.by).ok_or_else(|| broken(format!("no arrival for {:?} {} on {event:?}", d.kind, d.thing)))?;
        d.state = c.to.ok_or_else(|| broken(format!("an arrival of {} with no state", d.thing)))?;
        d.reason = c.reason;
        if let Some(a) = &c.agent {
            d.agent = a.clone();
        }
        d.arrival_no = self.b.next_arrival(O, unit)?;
        self.b.put(O, unit, &d)?;
        self.carry_out(unit, &d, &c, &mut done)?;
        Ok(done)
    }

    /// Arrival of the messages chat addressed to `side` (section 4.1): what was written in P
    /// when `project_current` (in `ord` order), then the machine streams' (in the order they
    /// came here); each in a unit of its own, at most `limit` in all.
    pub fn arrive_messages(&self, side: &Side, project_current: bool, limit: u32) -> Result<Done, Fault> {
        let mut done = Done::default();
        let mut left = limit;
        let sources: &[Source] = if project_current { &[Source::Project, Source::Machine] } else { &[Source::Machine] };
        for &source in sources {
            while left > 0 {
                let asked = left.min(PAGE);
                let batch = self.b.read(|v| {
                    let from = self.b.seen(O, v, source)?.map(workriver_chat::Seen);
                    self.chat.addressed(v, side, source, from, asked).map_err(chat_fault)
                })?;
                for a in &batch {
                    let got = self.b.write(side, |unit| {
                        let view = B::view(unit);
                        // The take-back as it is now, read in the unit that decides.
                        let void = self.chat.addressed_one(view, &a.message).map_err(chat_fault)?.is_some_and(|now| now.void);
                        let d = Delivery {
                            kind: Kind::Message,
                            thing: ThingId::parse(a.message.as_str()).map_err(|_| broken(format!("message {} is no thing id", a.message)))?,
                            side: side.clone(),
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
                            order_no: a.order_no,
                            arrival_no: 0,
                            state: State::Waiting,
                            reason: None,
                            handed_to: None,
                            not_made: 0,
                            reply: None,
                        };
                        let got = self.arrive_row(unit, d, void)?;
                        self.b.put_seen(O, unit, source, a.mark.0)?;
                        Ok::<_, Fault>(got)
                    })?;
                    done.more.extend(got.more);
                    done.sweep.extend(got.sweep);
                }
                left -= batch.len() as u32;
                if batch.len() < asked as usize {
                    break;
                }
            }
        }
        Ok(done)
    }

    /// Arrival of an answer, a stop or a close (rows 6 to 6c), in the caller's unit of the
    /// side that keeps it: the unit that writes a local thing, or one for a thing of P.
    pub fn arrive(&self, unit: &mut B::Unit<'_>, t: &NewThing) -> Result<Done, Fault> {
        let order_no = t.kind.order_no().ok_or_else(|| Fault::new(FaultKind::Refused, "a message arrives from chat"))?;
        let d = Delivery {
            kind: t.kind,
            thing: t.thing.clone(),
            side: self.b.unit_side(O, unit),
            origin: t.origin,
            by: t.by.clone(),
            recipient: None,
            project: t.project.clone(),
            intent: t.intent.clone(),
            agent: Some(t.agent.clone()),
            generation: Some(t.generation),
            turn: t.turn,
            request: t.request.clone(),
            order_no,
            arrival_no: 0,
            state: State::Waiting,
            reason: None,
            handed_to: None,
            not_made: 0,
            reply: None,
        };
        let void = t.origin == Origin::Row && self.objects.void(B::view(unit), &d)?;
        self.arrive_row(unit, d, void)
    }

    /// Row 3, and row 9 for a role that ended: a role's unclaimed messages in a channel get
    /// its holder now, each in a unit of its own that reads its take-back first (row 4).
    pub fn claim(&self, side: &Side, role: &Recipient, project: &ProjectId, intent: Option<&IntentId>) -> Result<Done, Fault> {
        let mut done = Done::default();
        let mut after = None;
        loop {
            let page = self.b.read(|v| self.b.unclaimed(O, v, side, role, project, intent, after, PAGE))?;
            for d in &page {
                let got = self.b.write(side, |unit| {
                    let mut done = Done::default();
                    let Some(mut d) = self.b.get(O, B::view(unit), side, &d.thing)? else { return Ok::<_, Fault>(done) };
                    let event = if self.void(B::view(unit), &d)? {
                        Event::TakeBack
                    } else {
                        match self.objects.object(B::view(unit), &d)? {
                            Object::There(a) => Event::Claim(a),
                            Object::Gone(reasons) => Event::Gone(reasons.into_iter().min().unwrap_or(Reason::NoTarget)),
                            Object::NoHolder | Object::Done => return Ok(done),
                        }
                    };
                    self.apply(unit, &mut d, &event, &mut done)?;
                    Ok(done)
                })?;
                done.more.extend(got.more);
            }
            if page.len() < PAGE as usize {
                return Ok(done);
            }
            after = page.last().map(|d| d.arrival_no);
        }
    }

    /// Row 9: an object is gone, in the unit that records its end.
    pub fn gone(&self, unit: &mut B::Unit<'_>, of: &Of, reason: Reason) -> Result<Done, Fault> {
        let mut done = Done::default();
        let side = self.b.unit_side(O, unit);
        match of {
            Of::Agent(agent) => self.agent_gone(unit, &side, agent, reason, &mut done)?,
            Of::Request { agent, generation, request } => {
                for mut w in self.all_waiting(B::view(unit), &side, agent)? {
                    if w.kind == Kind::Answer && w.generation == Some(*generation) && w.request.as_deref() == Some(request) {
                        self.apply(unit, &mut w, &Event::Gone(reason), &mut done)?;
                    }
                }
            }
            Of::Turn { agent, generation, turn } => {
                for mut w in self.all_waiting(B::view(unit), &side, agent)? {
                    if w.kind == Kind::Stop && w.generation == Some(*generation) && w.turn == Some(*turn) {
                        self.apply(unit, &mut w, &Event::Gone(reason), &mut done)?;
                    }
                }
            }
            Of::Role { role, project, intent } => loop {
                let page = self.b.unclaimed(O, B::view(unit), &side, role, project, intent.as_ref(), None, PAGE)?;
                for mut d in page.clone() {
                    self.apply(unit, &mut d, &Event::Gone(reason), &mut done)?;
                }
                if page.len() < PAGE as usize {
                    break;
                }
            },
        }
        Ok(done)
    }

    /// Rows 9 and 10: the agent's harness died at `generation`: what waits of its answers
    /// and stops went with it; its messages and closes wait.
    pub fn died(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<Done, Fault> {
        let mut done = Done::default();
        let side = self.b.unit_side(O, unit);
        for mut w in self.all_waiting(B::view(unit), &side, agent)? {
            if w.generation.is_none_or(|g| g == generation) {
                self.apply(unit, &mut w, &Event::Death, &mut done)?;
            }
        }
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
    pub fn take_back(&self, side: &Side, thing: &ThingId) -> Result<Option<State>, Fault> {
        self.b.write(side, |unit| {
            let Some(mut d) = self.b.get(O, B::view(unit), side, thing)? else { return Ok(None) };
            self.apply(unit, &mut d, &Event::TakeBack, &mut Done::default())?;
            Ok(Some(d.state))
        })
    }

    /// The keeper's reaction to take-backs of messages (section 4.2): at most `limit` of
    /// those whose take-back was asked, each that still waits ended in a unit of its own.
    pub fn take_backs(&self, side: &Side, limit: u32) -> Result<Done, Fault> {
        let mut after: Option<MessageId> = None;
        let mut seen = 0;
        while seen < limit {
            let page = self.b.read(|v| self.chat.voided(v, side, after.as_ref(), (limit - seen).min(PAGE)).map_err(chat_fault))?;
            for a in &page {
                let thing = ThingId::parse(a.message.as_str()).map_err(|_| broken(format!("message {} is no thing id", a.message)))?;
                self.take_back(side, &thing)?;
            }
            seen += page.len() as u32;
            match page.last() {
                Some(a) if page.len() == PAGE as usize => after = Some(a.message.clone()),
                _ => break,
            }
        }
        Ok(Done::default())
    }

    /// Row 7: the bound sidecar of `agent`'s `generation` takes, stating its situation and
    /// what it carries. Commits `handed` for the first by (order number, arrival number) of
    /// those it can attempt now, and returns it; none when there is none. A waiting thing
    /// whose take-back was asked is taken back on the way (row 8).
    pub fn take(&self, side: &Side, agent: &AgentId, generation: u32, s: &Situation, carries: &Carries) -> Result<Option<Ask>, Fault> {
        self.b.write(side, |unit| {
            let mut done = Done::default();
            let busy: Vec<Delivery> = self.b.in_progress(O, B::view(unit), side, agent)?;
            let mut after = None;
            loop {
                let page = self.b.waiting(O, B::view(unit), side, agent, after, PAGE)?;
                for d in &page {
                    let fits = d.handed_to.is_none_or(|h| h < generation)
                        && carries.what.iter().any(|w| w == d.kind.carried_as())
                        && d.meets(generation, s)
                        && !busy.iter().any(|b| b.holds() && b.object() == d.object());
                    if !fits {
                        continue;
                    }
                    let mut d = d.clone();
                    if self.void(B::view(unit), &d)? {
                        self.apply(unit, &mut d, &Event::TakeBack, &mut done)?;
                        continue;
                    }
                    let Some(what) = self.what(B::view(unit), &d)? else { continue };
                    if let What::Answer { answer, .. } = &what
                        && !carries.answers.iter().any(|a| a == answer.shape())
                    {
                        continue;
                    }
                    self.apply(unit, &mut d, &Event::Hand { generation, daemon: false }, &mut done)?;
                    return Ok(Some(Ask { action: d.action(), generation, what }));
                }
                if page.len() < PAGE as usize {
                    return Ok(None);
                }
                after = page.last().map(|d| (d.order_no, d.arrival_no));
            }
        })
    }

    /// The content of a request; none when its thing is gone.
    fn what(&self, view: &B::View<'_>, d: &Delivery) -> Result<Option<What>, Fault> {
        Ok(match d.kind {
            Kind::Message => {
                let id = d.message()?;
                let role = match self.chat.addressed_one(view, &id).map_err(chat_fault)?.map(|a| a.author) {
                    Some(workriver_chat::Author::Agent(a)) => self.facts.agent(view, &a)?.map(|r| r.agent.role),
                    _ => None,
                };
                self.chat.form(view, &id, role).map_err(chat_fault)?.map(|text| What::Prompt { text })
            }
            Kind::Answer => {
                let request = d.request.clone().ok_or_else(|| broken(format!("the answer {} names no request", d.thing)))?;
                self.objects.answer(view, d)?.map(|answer| What::Answer { request, answer })
            }
            Kind::Stop => Some(What::Stop { turn: d.turn.ok_or_else(|| broken(format!("the stop {} names no turn", d.thing)))? }),
            Kind::Close => Some(What::Close),
        })
    }

    /// Row 12: what was handed to `generation` and has not ended, close first.
    pub fn owed(&self, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32) -> Result<Vec<Ask>, Fault> {
        let mut asks = Vec::new();
        for d in self.b.in_progress(O, view, side, agent)? {
            if d.handed_to == Some(generation)
                && let Some(what) = self.what(view, &d)?
            {
                asks.push(Ask { action: d.action(), generation, what });
            }
        }
        Ok(asks)
    }

    /// The delivery an action id names, of the agent and handed to `generation`.
    fn named(&self, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32, action: &str) -> Result<Option<Delivery>, Fault> {
        let found = if let Some(rest) = action.strip_prefix("close:") {
            let mut all = self.b.in_progress(O, view, side, agent)?;
            all.extend(self.b.unknown(O, view, side, agent, generation)?);
            all.into_iter().find(|d| d.kind == Kind::Close && d.action() == format!("close:{rest}"))
        } else {
            let id = action.strip_prefix("prompt:").and_then(|r| r.split('/').next()).or_else(|| action.strip_prefix("order:"));
            match id.and_then(|i| ThingId::parse(i).ok()) {
                Some(thing) => self.b.get(O, view, side, &thing)?.filter(|d| d.action() == action),
                None => None,
            }
        };
        Ok(found.filter(|d| d.agent.as_ref() == Some(agent) && d.handed_to == Some(generation)))
    }

    /// Rows 11, 13 to 16, 21, 25: the sidecar of `generation` reports of the delivery its
    /// action id names. A report of another generation, or one that names no delivery of
    /// the agent, is no evidence about it and changes nothing.
    pub fn report(&self, side: &Side, agent: &AgentId, generation: u32, action: &str, report: Report) -> Result<Done, Fault> {
        self.b.write(side, |unit| {
            let mut done = Done::default();
            if let Some(mut d) = self.named(B::view(unit), side, agent, generation, action)? {
                self.apply(unit, &mut d, &Event::Report(report.clone()), &mut done)?;
            }
            Ok(done)
        })
    }

    /// `turn_ended` (rows 13, 14, 22, 23, 25 and 9): the message it names by `by_action`
    /// ends by how the turn ended and records whether the turn answered it; each stop of
    /// that turn handed to the generation (or `unknown`) by whether `stopped_by` names it;
    /// a stop of the turn that still waits is `moot`.
    pub fn turn_ended(&self, side: &Side, turn: &Turn, how: TurnEnd, by_action: Option<&str>, stopped_by: Option<&str>, posts: Posts) -> Result<Done, Fault> {
        self.b.write(side, |unit| {
            let mut done = Done::default();
            let (agent, g) = (&turn.agent, turn.generation);
            if let Some(a) = by_action
                && let Some(mut d) = self.named(B::view(unit), side, agent, g, a)?.filter(|d| d.kind == Kind::Message && d.turn == Some(turn.n))
            {
                self.apply(unit, &mut d, &Event::Report(Report::TurnEnded { how, by_this: true }), &mut done)?;
                d.reply = Some(self.chat.replied(B::view(unit), &d.message()?, turn, posts).map_err(chat_fault)?);
                self.b.update(O, unit, &d)?;
            }
            let mut stops = self.b.in_progress(O, B::view(unit), side, agent)?;
            stops.extend(self.b.unknown(O, B::view(unit), side, agent, g)?);
            for mut d in stops.into_iter().filter(|d| d.kind == Kind::Stop && d.generation == Some(g) && d.turn == Some(turn.n) && d.handed_to == Some(g)) {
                let by_this = stopped_by == Some(d.action().as_str());
                self.apply(unit, &mut d, &Event::Report(Report::TurnEnded { how, by_this }), &mut done)?;
            }
            let of = Of::Turn { agent: agent.clone(), generation: g, turn: turn.n };
            let gone = self.gone(unit, &of, Reason::TurnEnded)?;
            done.more.extend(gone.more);
            Ok(done)
        })
    }

    /// Rows 17 and 18: `agent`'s `generation` is known dead. What was handed to it ends by
    /// what its file shows (`file`, the reader's, given each delivery); a close handed to it
    /// or waiting for it is the daemon's to make, and its sweep is in [`Done::sweep`].
    pub fn dead(&self, side: &Side, agent: &AgentId, generation: u32, file: &dyn Fn(&Delivery) -> FileShows) -> Result<Done, Fault> {
        self.b.write(side, |unit| {
            let mut done = Done::default();
            for mut d in self.b.in_progress(O, B::view(unit), side, agent)?.into_iter().filter(|d| d.handed_to == Some(generation)) {
                if d.kind == Kind::Close {
                    done.sweep.push((agent.clone(), generation));
                    continue;
                }
                let shows = file(&d);
                self.apply(unit, &mut d, &Event::Dead(shows), &mut done)?;
            }
            if done.sweep.is_empty()
                && let Some(mut close) = self.all_waiting(B::view(unit), side, agent)?.into_iter().find(|d| d.kind == Kind::Close && d.generation == Some(generation))
            {
                self.apply(unit, &mut close, &Event::Hand { generation, daemon: true }, &mut done)?;
            }
            Ok(done)
        })
    }

    /// Row 18a: the sweep of `generation` ended what it left.
    pub fn swept(&self, side: &Side, agent: &AgentId, generation: u32) -> Result<Done, Fault> {
        self.b.write(side, |unit| {
            let mut done = Done::default();
            for mut d in self.b.in_progress(O, B::view(unit), side, agent)?.into_iter().filter(|d| d.kind == Kind::Close && d.handed_to == Some(generation)) {
                self.apply(unit, &mut d, &Event::Swept, &mut done)?;
            }
            Ok(done)
        })
    }

    /// Row 17a: what was handed to the agent on a former page machine cannot be known.
    pub fn not_knowable(&self, side: &Side, agent: &AgentId) -> Result<Done, Fault> {
        self.b.write(side, |unit| {
            let mut done = Done::default();
            for mut d in self.b.in_progress(O, B::view(unit), side, agent)? {
                self.apply(unit, &mut d, &Event::NotKnowable, &mut done)?;
            }
            Ok(done)
        })
    }

    /// A thing's delivery on a side.
    pub fn delivery(&self, view: &B::View<'_>, side: &Side, thing: &ThingId) -> Result<Option<Delivery>, Fault> {
        self.b.get(O, view, side, thing)
    }

    /// The message the agent took in that turn (row 11), which is where its post without a
    /// place goes (`access::chat::post_place`).
    pub fn bound(&self, view: &B::View<'_>, side: &Side, turn: &Turn) -> Result<Option<MessageId>, Fault> {
        self.b.turn_message(O, view, side, &turn.agent, turn.generation, turn.n)?.map(|d| d.message()).transpose()
    }

    /// Calls `f` after every committed change to the deliveries.
    pub fn watch(&self, f: Box<dyn Fn(DeliveryChanged) + Send + Sync>) {
        Port::watch(self.b, O, f);
    }
}
