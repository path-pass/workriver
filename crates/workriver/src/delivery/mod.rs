//! `delivery` (delivery.md): everything sent to an agent, from written to dealt with. It is
//! the only writer of a delivery's state. Every change goes through [`step`], the one
//! function the rows of the transition table map onto ([`ROWS`]); what a row writes besides
//! the state (the fence, the settling of what waits on the same object, the notice to the
//! sender, the sweep, `more`) is in its [`Change`], and this module carries it out in the
//! same unit.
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
//! - An attempt is of (agent, generation): a new agent comes with none recorded.
//! - What is known only grows, for the reply too.
//!
//! What it reads of other owners comes through two seams the caller hands it, until those
//! owners are built: [`Objects`] (what `agents` and `inputs` say of a delivery's object, the
//! fence's columns, the take-back and the content of a thing that is not a message) and
//! [`Notices`] (row 24's message, [`ChatNotices`] through chat). Messages are chat's.
//!
//! The consumer calls, in its unit of the side: [`Deliveries::arrive_messages`] and
//! [`Deliveries::arrive`] when things come; [`Deliveries::take`] on a `take`, and sends the
//! `ask` it returns after the commit; [`Deliveries::owed`] after a `hello`;
//! [`Deliveries::report`], [`Deliveries::turn_ended`] and [`Deliveries::closed`] for the
//! sidecar's notices; [`Deliveries::posted`] in the unit of a post certain of its turn;
//! [`Deliveries::dead`] and [`Deliveries::swept`] for a generation known dead and its sweep;
//! [`Deliveries::claim`], [`Deliveries::gone`], [`Deliveries::take_back`] and
//! [`Deliveries::take_backs`] when objects and things change. After each it tells the agents
//! of [`Done::more`] `more`, starts the sweeps of [`Done::sweep`], and tries [`Done::held`]
//! again when the stream that lacked their notice's place changes.

mod posts;
pub mod sqlite;
mod store;
mod table;

use std::collections::BTreeSet;

pub use posts::ChatNotices;
pub use store::{Delivery, DeliveryChanged, Obj, Origin};
pub use table::{Change, Event, Evidence, FileShows, Kind, Left, NotWritten, Object, ROWS, Reason, Report, Row, Sender, State, TurnEnd, evidence, step};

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

/// What the owners of a delivery's object say of it, and the fence's record (inputs.md 2.4),
/// which is the agent's row. `agents` and `inputs` implement it when they are built.
pub trait Objects<B: Backend>: Send + Sync {
    /// The object of `d` now, as this side's rows show it (delivery.md section 2, "the
    /// object is gone when"; section 4.1's reasons): for a message to an agent, that agent;
    /// for a role, its holder or none; an answer's request, a stop's turn, a close's
    /// generation. Whether a recipient may see a message's place is delivery's to ask.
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
/// or `moot`, posted in the unit that writes the end. False when this copy cannot place it
/// (data.md 5.5: a stream it needs is not here as it will be): then the end is not written.
pub trait Notices<B: Backend>: Send + Sync {
    fn failed(&self, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<bool, Fault>;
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

/// A thing that is not a message, as it arrives: an answer, a stop or a close, from its row
/// in P or written on its side (`local`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewThing {
    pub kind: Kind,
    pub thing: ThingId,
    pub origin: Origin,
    pub by: Sender,
    pub project: ProjectId,
    /// The intent of the agent it is for (none: a manager).
    pub intent: Option<IntentId>,
    pub agent: AgentId,
    pub generation: u32,
    pub turn: Option<u32>,
    pub request: Option<u64>,
    /// Where the sender did it (decision 127): an answer's, the card of the request it
    /// answers; none for a stop or a close, which are done where the agent is.
    pub at: Option<MessageId>,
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

/// What the caller does after the unit commits: tell these agents' sidecars `more`, start
/// the sweep of these generations (section 9), and try these again when the stream that
/// lacked their notice's place changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub more: BTreeSet<AgentId>,
    pub sweep: Vec<(AgentId, u32)>,
    /// Ends not written because this copy cannot place their notice yet (data.md 5.5): the
    /// deliveries stay as they are, for the reaction to a change of that stream to try again.
    pub held: Vec<ThingId>,
}

impl Done {
    fn and(&mut self, other: Done) {
        self.more.extend(other.more);
        for s in other.sweep {
            if !self.sweep.contains(&s) {
                self.sweep.push(s);
            }
        }
        self.held.extend(other.held);
    }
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
    /// unit; nothing when the table has no such arrow. An end whose notice cannot be placed in
    /// this copy is not written ([`Done::held`]). A change into `waiting` goes the one way into
    /// waiting.
    fn apply(&self, unit: &mut B::Unit<'_>, d: &mut Delivery, event: &Event, done: &mut Done) -> Result<(), Fault> {
        let Some(c) = step(Some(d.state), d.kind, event, &d.by) else { return Ok(()) };
        let mut next = d.clone();
        if let Some(to) = c.to {
            next.state = to;
            next.reason = c.reason;
            if let Some(a) = &c.agent {
                // An attempt is of (agent, generation): a new agent has none recorded.
                next.agent = a.clone();
                next.handed_to = None;
            }
            next.taken_in = c.turn.or(next.taken_in);
            next.handed_to = c.handed_to.or(next.handed_to);
            next.not_made += u32::from(c.not_made);
            if to == State::Moot {
                next.reason = self.first_reason(B::view(unit), &next, c.reason)?;
            }
        }
        if c.notify && !self.notices.failed(unit, &next)? {
            done.held.push(d.thing.clone());
            return Ok(());
        }
        if c.to.is_some() {
            self.b.update(O, unit, &next)?;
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
    fn first_reason(&self, view: &B::View<'_>, d: &Delivery, given: Option<Reason>) -> Result<Option<Reason>, Fault> {
        let shown = match self.objects.object(view, d)? {
            Object::Gone(reasons) => reasons,
            _ => Vec::new(),
        };
        Ok(given.into_iter().chain(shown).min())
    }

    /// What a row writes besides the state, in the same unit.
    fn carry_out(&self, unit: &mut B::Unit<'_>, d: &Delivery, c: &Change, done: &mut Done) -> Result<(), Fault> {
        if let (true, Some(a)) = (c.more, &d.agent) {
            done.more.insert(a.clone());
        }
        if let (true, Some(a), Some(g)) = (c.sweep, &d.agent, d.handed_to)
            && !done.sweep.contains(&(a.clone(), g))
        {
            done.sweep.push((a.clone(), g));
        }
        if c.fence {
            self.objects.fence(unit, d)?;
            let agent = d.agent.clone().ok_or_else(|| broken(format!("the close {} names no agent", d.thing)))?;
            self.agent_gone(unit, &agent, Reason::AgentClosed, done)?;
        }
        if c.unfence
            && let Some(o) = d.object()
            && self.b.of_object(O, B::view(unit), &d.side, &o, &[State::Waiting, State::Handed], None, 1)?.is_empty()
        {
            self.objects.unfence(unit, d)?;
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
    fn resolve(&self, view: &B::View<'_>, d: &Delivery) -> Result<(bool, Object), Fault> {
        let void = self.void(view, d)?;
        let object = match self.objects.object(view, d)? {
            // A message is the one thing whose content the recipient is given to read.
            Object::There(a) if d.kind == Kind::Message => {
                let Some(row) = self.facts.agent(view, &a)? else { return Ok((void, Object::Gone(vec![Reason::NoTarget]))) };
                let blind = self.facts.blind(view, &a)?;
                let scope = crate::access::chat::scope_of(self.b, view, &row.agent, blind.as_ref()).map_err(access_fault)?;
                if self.chat.place_of(view, &scope, &d.message()?).map_err(chat_fault)?.is_some() { Object::There(a) } else { Object::Gone(vec![Reason::NotVisible]) }
            }
            other => other,
        };
        Ok((void, object))
    }

    /// The one way into waiting, after a claim or a return: the object resolved, and what
    /// that shows applied.
    fn enter(&self, unit: &mut B::Unit<'_>, d: &mut Delivery, done: &mut Done) -> Result<(), Fault> {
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
    fn agent_gone(&self, unit: &mut B::Unit<'_>, agent: &AgentId, reason: Reason, done: &mut Done) -> Result<(), Fault> {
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
    fn arrive_row(&self, unit: &mut B::Unit<'_>, mut d: Delivery, void: bool) -> Result<Done, Fault> {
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
        if c.notify && !self.notices.failed(unit, &d)? {
            done.held.push(d.thing.clone());
            return Ok(done);
        }
        d.arrival_no = self.b.next_arrival(O, unit)?;
        self.b.put(O, unit, &d)?;
        self.carry_out(unit, &d, &c, &mut done)?;
        Ok(done)
    }

    /// Arrival of the messages chat addressed to the unit's side (section 4.1): what was
    /// written in P when `project_current` (in `ord` order), then the machine streams' (in the
    /// order they came here); at most `limit` in all. Each source is read from this side's
    /// bound in the unit that gives the rows and moves the bound. A message whose arrival is
    /// held (its notice has no place in this copy) stops its source there, to be tried again.
    pub fn arrive_messages(&self, unit: &mut B::Unit<'_>, project_current: bool, limit: u32) -> Result<Done, Fault> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let mut left = limit;
        let sources: &[Source] = if project_current { &[Source::Project, Source::Machine] } else { &[Source::Machine] };
        'sources: for &source in sources {
            while left > 0 {
                let asked = left.min(PAGE);
                let view = B::view(unit);
                let from = self.b.seen(O, view, &side, source)?.map(workriver_chat::Seen);
                let batch = self.chat.addressed(view, &side, source, from, asked).map_err(chat_fault)?;
                for a in &batch {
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
                        at: Some(a.message.clone()),
                        order_no: a.order_no,
                        arrival_no: 0,
                        state: State::Waiting,
                        reason: None,
                        handed_to: None,
                        not_made: 0,
                        reply: None,
                        taken_in: None,
                    };
                    let got = self.arrive_row(unit, d, a.void)?;
                    let held = !got.held.is_empty();
                    done.and(got);
                    if held {
                        continue 'sources;
                    }
                    self.b.put_seen(O, unit, source, a.mark.0)?;
                    left -= 1;
                }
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
            request: t.request,
            at: t.at.clone(),
            order_no,
            arrival_no: 0,
            state: State::Waiting,
            reason: None,
            handed_to: None,
            not_made: 0,
            reply: None,
            taken_in: None,
        };
        self.arrive_row(unit, d, false)
    }

    /// Row 3, and row 9 for a role whose holder or intent went: a role's unclaimed messages
    /// in a channel go the one way into waiting, page by page.
    pub fn claim(&self, unit: &mut B::Unit<'_>, role: &Recipient, project: &ProjectId, intent: Option<&IntentId>) -> Result<Done, Fault> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let mut after = None;
        loop {
            let page = self.b.unclaimed(O, B::view(unit), &side, role, project, intent, after, PAGE)?;
            for d in &page {
                self.enter(unit, &mut d.clone(), &mut done)?;
            }
            if page.len() < PAGE as usize {
                return Ok(done);
            }
            after = page.last().map(|d| d.arrival_no);
        }
    }

    /// Applies `event` to every row of an object in `states`, page by page.
    fn each_of(&self, unit: &mut B::Unit<'_>, o: &Obj, states: &[State], event: &Event, done: &mut Done) -> Result<(), Fault> {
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
    pub fn gone(&self, unit: &mut B::Unit<'_>, of: &Of, reason: Reason) -> Result<Done, Fault> {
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
    fn waiting_of(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, event: &dyn Fn(&Delivery) -> Event, done: &mut Done) -> Result<(), Fault> {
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

    /// Rows 9 and 10: the agent's harness died at `generation` (its sidecar lives): what
    /// waits of its answers and stops went with it; its messages and closes wait.
    pub fn died(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<Done, Fault> {
        let mut done = Done::default();
        self.waiting_of(unit, agent, generation, &|_| Event::Death, &mut done)?;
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
    pub fn take_back(&self, unit: &mut B::Unit<'_>, thing: &ThingId) -> Result<(Option<State>, Done), Fault> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let Some(mut d) = self.b.get(O, B::view(unit), &side, thing)? else { return Ok((None, done)) };
        self.apply(unit, &mut d, &Event::TakeBack, &mut done)?;
        Ok((Some(d.state), done))
    }

    /// The keeper's reaction to take-backs of messages (section 4.2): at most `limit` of the
    /// withdrawals that still have a delivery that can move, each ended.
    pub fn take_backs(&self, unit: &mut B::Unit<'_>, limit: u32) -> Result<Done, Fault> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        for mut d in self.b.withdrawn(O, B::view(unit), &side, limit.min(PAGE))? {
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
    fn hand(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, by: &By<'_>, done: &mut Done) -> Result<Option<(Delivery, Option<What>)>, Fault> {
        let side = self.b.unit_side(O, unit);
        let mut after = None;
        loop {
            let page = self.b.waiting(O, B::view(unit), &side, agent, after, PAGE)?;
            for d in &page {
                let (meets, possible) = match by {
                    // A sidecar's attempt: its condition, what it carries, and one attempt of a
                    // delivery per generation (an attempt not made is tried by the next).
                    By::Sidecar(s, c) => (d.meets(generation, s), c.what.iter().any(|w| w == d.kind.carried_as()) && d.handed_to.is_none_or(|h| h < generation)),
                    // The daemon's: what the dead generation left for it (B1's table).
                    By::Daemon => (d.kind.left() == Left::Daemon && d.generation == Some(generation), true),
                };
                if d.kind == Kind::Message && !meets {
                    return Ok(None);
                }
                if !(meets && possible) || self.excluded(B::view(unit), d)? {
                    continue;
                }
                let mut d = d.clone();
                if self.void(B::view(unit), &d)? {
                    self.apply(unit, &mut d, &Event::TakeBack, done)?;
                    continue;
                }
                let what = match by {
                    By::Sidecar(_, c) => {
                        let Some(what) = self.what(B::view(unit), &d)? else { continue };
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
    pub fn take(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, s: &Situation, carries: &Carries) -> Result<(Option<Ask>, Done), Fault> {
        let mut done = Done::default();
        let got = self.hand(unit, agent, generation, &By::Sidecar(s, carries), &mut done)?;
        let ask = got.and_then(|(d, what)| what.map(|what| Ask { action: d.action(), generation, what }));
        Ok((ask, done))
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
                let request = d.request.ok_or_else(|| broken(format!("the answer {} names no request", d.thing)))?;
                self.objects.answer(view, d)?.map(|answer| What::Answer { request, answer })
            }
            Kind::Stop => Some(What::Stop { turn: d.turn.ok_or_else(|| broken(format!("the stop {} names no turn", d.thing)))? }),
            Kind::Close => Some(What::Close),
        })
    }

    /// Row 12: what was handed to `generation` and has not ended, every one, close first.
    /// It is read page by page; what it owes is every request.
    pub fn owed(&self, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32) -> Result<Vec<Ask>, Fault> {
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
            if let Some(what) = self.what(view, &d)? {
                asks.push(Ask { action: d.action(), generation, what });
            }
        }
        Ok(asks)
    }

    /// The delivery an action id names, of the agent and handed to `generation`.
    fn named(&self, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32, action: &str) -> Result<Option<Delivery>, Fault> {
        let Some(thing) = thing_of(action) else { return Ok(None) };
        Ok(self.b.get(O, view, side, &thing)?.filter(|d| d.action() == action && d.agent.as_ref() == Some(agent) && d.handed_to == Some(generation)))
    }

    /// Rows 11, 13 to 16, 21, 25: the sidecar of `generation` reports of the delivery its
    /// action id names, in the caller's unit. A report of another generation, or one that
    /// names no delivery of the agent, is no evidence about it and changes nothing.
    pub fn report(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, action: &str, report: Report) -> Result<Done, Fault> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        if let Some(mut d) = self.named(B::view(unit), &side, agent, generation, action)? {
            self.apply(unit, &mut d, &Event::Report(report), &mut done)?;
        }
        Ok(done)
    }

    /// The sidecar's `closed` (row 13): a fact of the generation, so every close handed to it
    /// takes effect, and each settles what waits of it once.
    pub fn closed(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<Done, Fault> {
        let mut done = Done::default();
        let o = Obj { kind: Kind::Close, agent: agent.clone(), generation: Some(generation), turn: None, request: None };
        self.each_of(unit, &o, &[State::Handed], &Event::Report(Report::Closed), &mut done)?;
        Ok(done)
    }

    /// Row 18a: the sweep of `generation` ended what it left; in the unit that records what
    /// is left alive.
    pub fn swept(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<Done, Fault> {
        let mut done = Done::default();
        let o = Obj { kind: Kind::Close, agent: agent.clone(), generation: Some(generation), turn: None, request: None };
        self.each_of(unit, &o, &[State::Handed], &Event::Swept, &mut done)?;
        Ok(done)
    }

    /// `turn_ended` (rows 21 to 23, 25 and 9): evidence about everything the generation took
    /// in that turn, joined by the keeper's own rows (B3): each message whose echo named the
    /// turn ends by how it ended and its reply grows by whether the turn answered it; each stop
    /// of the turn that was taken (or whose end is `unknown`) by whether `stopped_by` names it;
    /// a stop of the turn that waits is `moot`. A stop still handed was not taken: the end of
    /// its turn is no evidence about it.
    pub fn turn_ended(&self, unit: &mut B::Unit<'_>, turn: &Turn, how: TurnEnd, stopped_by: Option<&str>, posts: Posts) -> Result<Done, Fault> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let (agent, g) = (&turn.agent, turn.generation);
        let mut after = None;
        loop {
            let page = self.b.turn_messages(O, B::view(unit), &side, agent, g, turn.n, after, PAGE)?;
            for d in &page {
                let mut d = d.clone();
                self.apply(unit, &mut d, &Event::Report(Report::TurnEnded { how, by_this: true }), &mut done)?;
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
    fn reply(&self, unit: &mut B::Unit<'_>, d: &mut Delivery, turn: &Turn, posts: Posts) -> Result<(), Fault> {
        let shown = self.chat.replied(B::view(unit), &d.message()?, turn, posts).map_err(chat_fault)?;
        let grown = grows(d.reply, shown);
        if grown != d.reply {
            d.reply = grown;
            self.b.update(O, unit, d)?;
        }
        Ok(())
    }

    /// In the unit of a post certain of its turn: the reply of the one message taken in that
    /// turn grows by it, once the turn's end has written one (before, the end reads it).
    pub fn posted(&self, unit: &mut B::Unit<'_>, turn: &Turn) -> Result<(), Fault> {
        let side = self.b.unit_side(O, unit);
        if let [d] = self.b.turn_messages(O, B::view(unit), &side, &turn.agent, turn.generation, turn.n, None, 2)?.as_slice()
            && d.reply.is_some()
        {
            self.reply(unit, &mut d.clone(), turn, Posts::Unknown)?;
        }
        Ok(())
    }

    /// Rows 9, 10, 17, 18: `agent`'s `generation` is known dead, one event for everything of
    /// it, in the caller's unit: what was handed to it ends by what its file shows (`file`,
    /// the reader's, given each delivery); what waits of it goes as the table gives; then the
    /// daemon makes the attempt at its close by the one hand. Its sweep is in [`Done::sweep`].
    pub fn dead(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, file: &dyn Fn(&Delivery) -> FileShows) -> Result<Done, Fault> {
        let side = self.b.unit_side(O, unit);
        let mut done = Done::default();
        let mut after = None;
        loop {
            let page = self.b.handed_to(O, B::view(unit), &side, agent, generation, IN_PROGRESS, after, PAGE)?;
            for d in &page {
                self.apply(unit, &mut d.clone(), &Event::Dead(file(d)), &mut done)?;
            }
            if page.len() < PAGE as usize {
                break;
            }
            after = page.last().map(|d| d.arrival_no);
        }
        self.waiting_of(unit, agent, generation, &|d| Event::Dead(file(d)), &mut done)?;
        self.hand(unit, agent, generation, &By::Daemon, &mut done)?;
        Ok(done)
    }

    /// Row 17a: what was handed to the agent's `generation` on a former page machine cannot
    /// be known.
    pub fn not_knowable(&self, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32) -> Result<Done, Fault> {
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
