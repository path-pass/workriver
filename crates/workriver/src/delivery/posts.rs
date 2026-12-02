//! Row 24 through chat (delivery.md section 10): one system message to whoever sent a
//! delivery that did not get through, posted in the unit that writes its end. Its recipient
//! is the sender (the user: it @s the user; an agent: a message to it, which is a delivery of
//! its own), its record the failed thing (`delivery_failed`).
//!
//! It is posted where the sender did it (decision 127): at the place of the message the act
//! was made at (`Delivery::at`: a message itself, an answer the card of its request), or,
//! for an act made at no message (a stop, a close), in the channel where its agent is, in no
//! thread. The whole place, its root included, is resolved before anything is written: what
//! this copy does not hold yet (data.md 5.5) is [`Error::NotYet`], and the event that ends the
//! delivery is not applied at all; a place that is there but wrong, or a storage error, is a
//! fault.

use workriver_chat::{AuthorTurn, Channel, Chat, ChatStore, Place, RecordRef, Recipient};
use workriver_unit::{Fault, FaultKind, Side};

use super::{Delivery, Error, Kind, Notices, Sender, State};
use crate::access::chat::{self, PlaceFacts};
use crate::access::{self, Facts, Principal};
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

/// What routing cannot resolve in this copy yet: the channel's team, the recipient's row.
fn not_here(e: &access::Error) -> bool {
    matches!(e, access::Error::Invalid(_) | access::Error::Missing(_))
}

impl<B: ChatStore + WorkStore + ProjectsStore> Notices<B> for ChatNotices<'_, B> {
    fn failed(&self, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<(), Error> {
        let view = B::view(unit);
        let (to, agent) = match &d.by {
            // Row 24 tells nobody of what the system sent (B7); that is `step`'s to decide.
            Sender::System => return Err(Fault::new(FaultKind::Broken, format!("a notice for {}, which the system sent", d.thing)).into()),
            Sender::User => (Recipient::Human, None),
            Sender::Agent(a) => (Recipient::Agent(a.clone()), self.facts.agent(view, a)?.map(|r| r.agent)),
        };
        let scope = chat::scope(self.b, view, &Principal::workriver()).map_err(fault)?;
        // The system reads every place: a message it cannot find is not in this copy yet.
        let found = |m: &crate::ids::MessageId| -> Result<Place, Error> {
            self.chat.place_of(view, &scope, m).map_err(|e| fault(e.into()))?.ok_or_else(|| Error::NotYet(format!("message {m}, where the notice of {} goes", d.thing)))
        };
        let place = match &d.at {
            Some(m) => found(m)?,
            None => Place { channel: d.intent.clone().map_or_else(|| Channel::Project(d.project.clone()), Channel::Intent), root: None },
        };
        if let Some(root) = &place.root {
            found(root)?;
        }
        let team = match &place.channel {
            Channel::Intent(i) => team_of(self.b, view, i)?,
            Channel::Project(_) => None,
        };
        let mut routing = match chat::routing(&scope, &place, Some(&to), &PlaceFacts { team }, agent.as_ref()) {
            Ok(r) => r,
            Err(e) if not_here(&e) => return Err(Error::NotYet(format!("the place of the notice of {}: {e}", d.thing))),
            Err(e) => return Err(fault(e).into()),
        };
        if d.side == Side::Project {
            routing.ord = Some(self.counter.next_ord(unit)?);
        }
        let record = RecordRef { kind: "delivery_failed".into(), id: d.thing.to_string() };
        self.chat.post(unit, &scope, place, &text(d), routing, AuthorTurn(None), Some(record)).map_err(|e| fault(e.into()))?;
        Ok(())
    }
}
