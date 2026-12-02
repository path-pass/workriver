//! Row 24 through chat (delivery.md section 10): one system message to whoever sent a
//! delivery that did not get through, posted in the unit that writes its end. Its recipient
//! is the sender (the user: it @s the user; an agent: a message to it, which is a delivery of
//! its own), its record the failed thing (`delivery_failed`). A message's notice is in that
//! message's place; an answer's, a stop's or a close's in the channel of the agent's intent
//! (the project's channel for a manager), in no thread.

use workriver_chat::{AuthorTurn, Channel, Chat, ChatStore, Place, RecordRef, Recipient};
use workriver_unit::{Fault, FaultKind, Side};

use super::{Delivery, Kind, Notices, Sender, State};
use crate::access::chat::{self, PlaceFacts};
use crate::access::{Error, Facts, Principal};
use crate::inputs::Counter;
use crate::projects::ProjectsStore;
use crate::work::{WorkStore, team_of};

/// `delivery`'s notices written through chat, with the inputs' counter for those of the page
/// machine's side and the agents' rows for routing to an agent. `node` puts it together.
pub struct ChatNotices<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
    pub counter: &'a dyn Counter<B>,
    pub facts: &'a dyn Facts<B>,
}

fn fault(e: Error) -> Fault {
    match e {
        Error::Fault(f) => f,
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
    let how = match d.state {
        State::NoEffect => "did not take effect",
        State::Unknown => "cannot be confirmed",
        _ => "was not delivered",
    };
    match d.reason {
        Some(r) => format!("{what} {how}: {}.", r.code().replace('_', " ")),
        None => format!("{what} {how}."),
    }
}

impl<B: ChatStore + WorkStore + ProjectsStore> Notices<B> for ChatNotices<'_, B> {
    fn failed(&self, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<(), Fault> {
        let view = B::view(unit);
        let (to, agent) = match &d.by {
            // Row 24 tells nobody of what the system sent (B7); that is `step`'s to decide.
            Sender::System => return Err(Fault::new(FaultKind::Broken, format!("a notice for {}, which the system sent", d.thing))),
            Sender::User => (Recipient::Human, None),
            Sender::Agent(a) => (Recipient::Agent(a.clone()), self.facts.agent(view, a)?.map(|r| r.agent)),
        };
        let scope = chat::scope(self.b, view, &Principal::workriver()).map_err(fault)?;
        let channel = match &d.intent {
            Some(i) => Channel::Intent(i.clone()),
            None => Channel::Project(d.project.clone()),
        };
        let own_place = match d.kind {
            Kind::Message => {
                let id = crate::ids::MessageId::parse(d.thing.as_str()).map_err(|_| Fault::new(FaultKind::Broken, format!("message delivery {} names no message", d.thing)))?;
                self.chat.place_of(view, &scope, &id).map_err(|e| fault(e.into()))?
            }
            _ => None,
        };
        let place = own_place.unwrap_or(Place { channel, root: None });
        let team = match &place.channel {
            Channel::Intent(i) => team_of(self.b, view, i)?,
            Channel::Project(_) => None,
        };
        let mut routing = chat::routing(&scope, &place, Some(&to), &PlaceFacts { team }, agent.as_ref()).map_err(fault)?;
        if d.side == Side::Project {
            routing.ord = Some(self.counter.next_ord(unit)?);
        }
        let record = RecordRef { kind: "delivery_failed".into(), id: d.thing.to_string() };
        self.chat.post(unit, &scope, place, &text(d), routing, AuthorTurn(None), Some(record)).map_err(|e| fault(e.into()))?;
        Ok(())
    }
}
