//! Section 9 through chat (delivery.md): one system message to whoever sent a delivery that
//! ended `not_done` or `unknown`, posted in the unit that records the end. Its recipient is
//! the sender (the user: it @s the user; an agent: a message to it, whose own delivery chat
//! writes in the same unit), its record the failed thing (`delivery_failed`).
//!
//! It is posted where the sender did it (decision 127): a message's own place; an answer's
//! where its request was asked; a stop's or a close's where its agent is. The whole place,
//! its root included, and the routing to the sender are resolved before anything is
//! written. Each read of a record another stream writes has three answers (data.md 5.5):
//! here; not here yet, which is [`Error::NotYet`], and the statement that ends the delivery
//! is not applied at all; or here and wrong, which is a fault.

use workriver_chat::{self as wc, Author, Channel, Chat, ChatStore, Place, RecordRef, Recipient, Refusal};
use workriver_unit::{Fault, FaultKind};

use super::row::{Kind, Sender, State, reason};
use super::{Delivery, Error, Notices, Things};
use crate::access::chat::{self, PlaceFacts};
use crate::access::{self, Facts, Principal};
use crate::ids::MessageId;
use crate::projects::ProjectsStore;
use crate::work::{WorkStore, team_of};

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
    match &d.reason {
        Some(r) => format!("{what} {how}: {}.", r.replace('_', " ")),
        None => format!("{what} {how}."),
    }
}

impl<B: ChatStore + WorkStore + ProjectsStore> Notices<B> for ChatNotices<'_, B> {
    fn failed(&self, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<(), Error> {
        let view = B::view(unit);
        let scope = chat::scope(&Principal::workriver()).map_err(fault)?;
        // The system reads every place: a message here that it may not read is wrong.
        let found = |m: &MessageId| -> Result<Place, Error> {
            let read = self.chat.place_of(view, &scope, m).map_err(|e| fault(e.into()))?.here_or(Error::NotYet)?;
            Ok(read.ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {m}, where the notice of {} goes, is here and the system may not read it", d.thing)))?)
        };
        let (sender, place) = match d.kind {
            Kind::Message => {
                let m = MessageId::parse(d.thing.as_str()).map_err(|_| Fault::new(FaultKind::Broken, format!("the message delivery {} names no message", d.thing)))?;
                let a = self.chat.addressed_one(view, &m).map_err(|e| fault(e.into()))?.ok_or_else(|| Error::NotYet(format!("message {m}")))?;
                let sender = match a.author {
                    Author::Human => Sender::User,
                    Author::System => Sender::System,
                    Author::Agent(id) => Sender::Agent(id),
                };
                (sender, found(&m)?)
            }
            Kind::Answer => (by(d)?, found(&self.things.card(view, &d.thing)?)?),
            Kind::Stop | Kind::Close => (by(d)?, self.things.place_for(view, &d.agent)?),
        };
        let (to, agent) = match &sender {
            // Nobody is told of what the system sent (section 9).
            Sender::System => return Ok(()),
            Sender::User => (Recipient::Human, None),
            Sender::Agent(a) => (Recipient::Agent(a.clone()), Some(self.facts.agent(view, a)?.here_or(Error::NotYet)?.agent)),
        };
        if let Some(root) = &place.root {
            found(root)?;
        }
        let team = match &place.channel {
            Channel::Intent(i) => team_of(self.b, view, i)?.here_or(Error::NotYet)?,
            Channel::Project(_) => None,
        };
        // Every row routing reads is here: what it refuses is wrong.
        let routed = chat::routing(&scope, &place, Some(&to), &PlaceFacts { team }, agent.as_ref()).map_err(fault)?;
        let record = RecordRef { kind: "delivery_failed".into(), id: d.thing.to_string() };
        match routed.post(self.chat, unit, &scope, place, &text(d), Some(record), None) {
            Ok(_) => Ok(()),
            // The notice's own delivery could not resolve its place in this copy yet.
            Err(wc::Error::Refused(Refusal::NotHere)) => Err(Error::NotYet(format!("the place of the notice of {}", d.thing))),
            Err(e) => Err(fault(e.into()).into()),
        }
    }
}

/// Who asked for a `local` row.
fn by(d: &Delivery) -> Result<Sender, Fault> {
    d.by.clone().ok_or_else(|| Fault::new(FaultKind::Broken, format!("the {} {} names nobody who asked", d.kind.code(), d.thing)))
}
