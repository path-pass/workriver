//! Row 24 through chat (delivery.md section 10): one system message to whoever sent a
//! delivery that did not get through, posted in the unit that writes its end. Its recipient
//! is the sender (the user: it @s the user; an agent: a message to it, which is a delivery of
//! its own, which chat writes in the same unit), its record
//! the failed thing (`delivery_failed`).
//!
//! It is posted where the sender did it (decision 127): at the place of the message the act
//! was made at (`Delivery::at`: a message itself, an answer the card of its request), or,
//! for an act made at no message (a stop, a close), in the channel where its agent is, in no
//! thread. The whole place, its root included, and the routing to the sender are resolved
//! before anything is written. Each read of a record another stream writes has three answers
//! (data.md 5.5): here; not here yet, which is [`Error::NotYet`], and the event that ends the
//! delivery is not applied at all; or here and wrong (a message the system may not read, a
//! routing the rows refuse), which is a fault, as a storage error is.

use workriver_chat::{self as wc, Channel, Chat, ChatStore, Place, RecordRef, Recipient, Refusal};
use workriver_unit::{Fault, FaultKind};

use super::{Delivery, Error, Kind, Notices, Sender, State};
use crate::access::chat::{self, PlaceFacts};
use crate::access::{self, Facts, Principal};
use crate::projects::ProjectsStore;
use crate::work::{WorkStore, team_of};

/// `delivery`'s notices written through chat, with the agents' rows for routing to an agent.
/// `node` puts it together.
pub struct ChatNotices<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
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

impl<B: ChatStore + WorkStore + ProjectsStore> Notices<B> for ChatNotices<'_, B> {
    fn failed(&self, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<(), Error> {
        let view = B::view(unit);
        let (to, agent) = match &d.by {
            // Row 24 tells nobody of what the system sent (B7); that is `step`'s to decide.
            Sender::System => return Err(Fault::new(FaultKind::Broken, format!("a notice for {}, which the system sent", d.thing)).into()),
            Sender::User => (Recipient::Human, None),
            Sender::Agent(a) => (Recipient::Agent(a.clone()), Some(self.facts.agent(view, a)?.here_or(Error::NotYet)?.agent)),
        };
        let scope = chat::scope(&Principal::workriver()).map_err(fault)?;
        // The system reads every place: a message here that it may not read is wrong.
        let found = |m: &crate::ids::MessageId| -> Result<Place, Error> {
            let read = self.chat.place_of(view, &scope, m).map_err(|e| fault(e.into()))?.here_or(Error::NotYet)?;
            Ok(read.ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {m}, where the notice of {} goes, is here and the system may not read it", d.thing)))?)
        };
        let place = match &d.at {
            Some(m) => found(m)?,
            None => Place { channel: d.intent.clone().map_or_else(|| Channel::Project(d.project.clone()), Channel::Intent), root: None },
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
        match routed.post(self.chat, unit, &scope, place, &text(d), Some(record)) {
            Ok(_) => Ok(()),
            // The notice's own delivery could not resolve its place in this copy yet.
            Err(wc::Error::Refused(Refusal::NotHere)) => Err(Error::NotYet(format!("the place of the notice of {}", d.thing))),
            Err(e) => Err(fault(e.into()).into()),
        }
    }
}
