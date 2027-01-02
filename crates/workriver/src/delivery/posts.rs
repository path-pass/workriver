//! Section 9 through chat (delivery.md): a failure notice is one system message posted
//! in the unit that records the end. Its recipient is
//! the sender (the user: it @s the user; an agent: a message to it, whose own delivery chat
//! writes in the same unit), its record the failed thing (`delivery_failed`).
//!
//! It is posted where the sender did it (decision 127): a message's own place; an answer's
//! where its request was asked; a stop's or a close's where its agent is. The whole place,
//! its root included, and the routing to the sender are resolved before anything is
//! written. Every record it reads is named by a row of ours: one that is not there, or does
//! not fit, is a fault, and the statement that ends the delivery is not applied at all.

use workriver_chat::{Author, Channel, Chat, ChatStore, Place, Recipient};
use workriver_unit::{Fault, FaultKind};

use super::row::{Kind, Sender, State, reason};
use super::{Delivery, Notices, Things};
use crate::access::chat::{self, PlaceFacts};
use crate::access::{self, Facts, Principal};
use crate::ids::{MessageId, ScheduleId};
use crate::inputs::{InputsStore, question};
use crate::projects::{self, ProjectsStore};
use crate::work::{RecordKind, WorkStore, not_given, team_of};

/// `delivery`'s notices written through chat, with the agents' rows for routing to an agent
/// and where an agent is. `node` puts it together.
pub struct ChatNotices<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
    pub facts: &'a dyn Facts<B>,
    pub things: &'a dyn Things<B>,
}

fn fault(e: access::Error) -> Fault {
    match e {
        access::Error::Fault(f) => f,
        other => Fault::new(FaultKind::Refused, format!("the notice of a delivery that did not get through: {other}")),
    }
}

fn text(d: &Delivery) -> String {
    let what = match d.kind {
        Kind::Message => format!("Your message {}", d.thing),
        Kind::Answer => format!("Your answer {}", d.thing),
        Kind::Stop => format!("Your stop {}", d.thing),
        Kind::Close => format!("Your close {}", d.thing),
    };
    let how = match (d.state, d.reason.as_deref()) {
        (State::Unknown, _) => "cannot be confirmed",
        (_, Some(reason::REFUSED | reason::NO_OUTPUT)) => "did not take effect",
        _ => "was not delivered",
    };
    // An entry's reason is the sidecar's text. Only the codes we know have words here.
    match d.reason.as_deref() {
        Some(r @ (reason::REFUSED | reason::NO_OUTPUT | reason::TURN_ENDED | reason::REQUEST_ENDED | reason::CANNOT_READ | reason::NOT_VISIBLE)) => format!("{what} {how}: {}.", r.replace('_', " ")),
        _ => format!("{what} {how}."),
    }
}

/// The message a delivery of kind `message` is of.
fn message_of(d: &Delivery) -> Result<MessageId, Fault> {
    MessageId::parse(d.thing.as_str()).map_err(|_| Fault::new(FaultKind::Broken, format!("the message delivery {} names no message", d.thing)))
}

impl<B: ChatStore + WorkStore + ProjectsStore + InputsStore> Notices<B> for ChatNotices<'_, B> {
    fn came_to_nothing(&self, unit: &mut B::Unit<'_>, message: &MessageId) -> Result<(), Fault> {
        question::reopen(self.b, unit, message)
    }

    fn begun(&self, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<(), Fault> {
        if d.kind != Kind::Message {
            return Ok(());
        }
        let m = message_of(d)?;
        let m = self.chat.given(B::view(unit), &m).map_err(|e| fault(e.into()))?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {m}, which began, is not there")))?;
        let Some(run) = m.record.filter(|r| RecordKind::of(&r.kind) == Some(RecordKind::Schedule) && !m.void_requested) else { return Ok(()) };
        let schedule = ScheduleId::parse(&run.id).map_err(|_| Fault::new(FaultKind::Broken, format!("the run {} names no schedule", m.id)))?;
        projects::schedule_begun(self.b, unit, &schedule, crate::ids::now())
    }

    fn failed(&self, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<(), Fault> {
        let view = B::view(unit);
        let scope = chat::scope(&Principal::workriver()).map_err(fault)?;
        // The system reads every place: a message here that it may not read is wrong.
        let found = |m: &MessageId| -> Result<Place, Fault> {
            let read = self.chat.place_of(view, &scope, m).map_err(|e| fault(e.into()))?;
            read.ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {m}, where the notice of {} goes, is there and the system may not read it", d.thing)))
        };
        let mut left = String::new();
        let (sender, place) = match d.kind {
            Kind::Message => {
                let m = message_of(d)?;
                let a = self.chat.addressed_one(view, &m).map_err(|e| fault(e.into()))?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {m}, which the delivery {} names, is not there", d.thing)))?;
                let sender = match a.author {
                    Author::Human => Sender::User,
                    Author::System => Sender::System,
                    Author::Agent(id) => Sender::Agent(id),
                };
                if matches!(a.recipient, Recipient::Agent(_)) && sender == Sender::System {
                    left = not_given(self.b, view, &[m.clone()])?.iter().map(|x| format!(" {x}")).collect();
                }
                (sender, found(&m)?)
            }
            Kind::Answer => (by(d)?, found(&self.things.card(view, &d.thing)?)?),
            // The delivery records the result, but there was nothing left to stop.
            Kind::Stop if d.state == State::NotDone && d.reason.as_deref() == Some(reason::TURN_ENDED) => return Ok(()),
            Kind::Stop | Kind::Close => (by(d)?, self.things.place_for(view, &d.agent)?),
        };
        let (to, agent) = match &sender {
            // The user's answer that an agent waits for is its teamlead's to see to.
            Sender::System if !left.is_empty() => (Recipient::Teamlead, None),
            // Nobody is told of what else the system sent (section 9).
            Sender::System => return Ok(()),
            Sender::User => (Recipient::Human, None),
            Sender::Agent(a) => (Recipient::Agent(a.clone()), Some(self.facts.agent(view, a)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("agent {a}, the sender of {}, is not there", d.thing)))?.agent)),
        };
        if let Some(root) = &place.root {
            found(root)?;
        }
        let team = match &place.channel {
            Channel::Intent(i) => team_of(self.b, view, i)?,
            Channel::Project(_) => None,
        };
        // Every row routing reads is here: what it refuses is wrong.
        let routed = chat::routing(&scope, &place, Some(&to), &PlaceFacts { team }, agent.as_ref()).map_err(fault)?;
        let record = RecordKind::DeliveryFailed.record(&d.thing);
        let text = if left.is_empty() { text(d) } else { left.trim_start().to_string() };
        routed.post(self.chat, unit, &scope, place, &text, Some(record), None).map(drop).map_err(|e| fault(e.into()))
    }
}

/// Who asked for a `local` row.
fn by(d: &Delivery) -> Result<Sender, Fault> {
    d.by.clone().ok_or_else(|| Fault::new(FaultKind::Broken, format!("the {} {} names nobody who asked", d.kind.code(), d.thing)))
}
