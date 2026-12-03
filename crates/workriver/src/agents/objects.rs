//! `agents`' answer to the delivery module's [`Objects`] (delivery.md section 2, "the object
//! is gone when", and 4.1's reasons): an agent's present generation, whether it is closed
//! (a close of it arrived, which is the keeper's own rows: [`super::Closes`]), its turn, a
//! role's holder, and a close's start counter, as this side's rows show them. It only reads.
//! What only `inputs` holds (an answer's request, a take-back of a thing with a row of its
//! own) it asks of [`Others`].

use workriver_chat::{ChatStore, Recipient};
use workriver_unit::{Fault, FaultKind};

use super::store::Own;
use super::{Agent, AgentState, AgentsStore, Others, Role, closes, keeper, start_try};
use crate::delivery::{Answer, Delivery, DeliveryStore, Kind, Object, Objects, Reason};
use crate::ids::{AgentId, MachineId};
use crate::projects::ProjectsStore;
use crate::work::{self, TeamState, WorkStore};

const O: Own = Own(());

/// The delivery module's seam over `agents`' rows, for the sides this machine keeps.
pub struct AgentObjects<'a, B: workriver_unit::Backend> {
    pub b: &'a B,
    /// This machine: a teamlead's role is held on its team's machine, a manager's here.
    pub me: &'a MachineId,
    pub others: &'a dyn Others<B>,
}

impl<B: AgentsStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore> AgentObjects<'_, B> {
    /// The holder of a role (delivery.md 4.1): the agent with that role on this side whose
    /// present generation has no close arrived; none otherwise.
    fn holder(&self, view: &B::View<'_>, d: &Delivery, role: &Recipient) -> Result<Option<Agent>, Fault> {
        let a = match role {
            Recipient::Manager => self.b.manager(O, view, &d.project, self.me)?,
            Recipient::Teamlead => match &d.intent {
                Some(i) => match work::team(self.b, view, i, self.me)?.and_then(|t| t.lead) {
                    Some(lead) => self.b.agent(O, view, &lead)?.filter(|a| a.role == Role::Teamlead),
                    None => None,
                },
                None => None,
            },
            _ => None,
        };
        match a {
            Some(a) if a.state != AgentState::Closed && !closes(self.b, view, &a)?.closed() => Ok(Some(a)),
            _ => Ok(None),
        }
    }

    /// The team of the intent a role's message is in is stopped (its intent abandoned or gone).
    fn intent_stopped(&self, view: &B::View<'_>, d: &Delivery) -> Result<bool, Fault> {
        Ok(match &d.intent {
            Some(i) => work::team(self.b, view, i, self.me)?.is_some_and(|t| t.state == TeamState::Stopped),
            None => false,
        })
    }

    fn team_stopped(&self, view: &B::View<'_>, a: &Agent) -> Result<bool, Fault> {
        Ok(match &a.intent {
            Some(i) => work::team(self.b, view, i, &a.machine)?.is_some_and(|t| t.state == TeamState::Stopped),
            None => false,
        })
    }
}

impl<B: AgentsStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore> Objects<B> for AgentObjects<'_, B> {
    fn object(&self, view: &B::View<'_>, d: &Delivery) -> Result<Object, Fault> {
        let role = matches!(d.recipient, Some(Recipient::Teamlead | Recipient::Manager));
        let named: Option<AgentId> = match (&d.agent, &d.recipient) {
            (Some(a), _) => Some(a.clone()),
            (None, Some(Recipient::Agent(a))) => Some(a.clone()),
            (None, Some(r @ (Recipient::Teamlead | Recipient::Manager))) => match self.holder(view, d, r)? {
                Some(h) => Some(h.id),
                // Row 9: a teamlead's intent is abandoned (its team stopped): no holder comes.
                None if *r == Recipient::Teamlead && self.intent_stopped(view, d)? => return Ok(Object::Gone(vec![Reason::IntentAbandoned])),
                None => return Ok(Object::NoHolder),
            },
            _ => None,
        };
        let Some(a) = named.map(|id| self.b.agent(O, view, &id)).transpose()?.flatten() else { return Ok(Object::Gone(vec![Reason::NoTarget])) };
        let present = a.generation;
        let generation = d.generation.unwrap_or(present);
        let moved = if generation < present { Reason::AgentRestarted } else { Reason::NoTarget };
        if d.kind == Kind::Close {
            return Ok(if a.closed_generation == Some(generation) && a.close_outcome.is_some() {
                Object::Done
            } else if generation != present {
                Object::Gone(vec![moved])
            } else {
                Object::There(a.id)
            });
        }
        let mut gone = Vec::new();
        if a.state == AgentState::Closed || closes(self.b, view, &a)?.closed() {
            gone.push(Reason::AgentClosed);
        }
        if generation != present {
            gone.push(moved);
        }
        match d.kind {
            // A stop's turn is over only by an end the row records (inputs.md 2.4): a later
            // turn, that turn's end recorded, or the generation known dead. A row lost, starting
            // or waiting for quota does not say: the stop waits.
            Kind::Stop => {
                let turn = d.turn.unwrap_or(0);
                if turn > a.turn {
                    gone.push(Reason::NoTarget);
                } else if turn < a.turn || a.ended_turn.is_some_and(|e| e >= turn) || a.state == AgentState::Stopped {
                    gone.push(Reason::TurnEnded);
                }
            }
            Kind::Answer => {
                if let Some(r) = d.request
                    && crate::delivery::answered(self.b, view, &keeper(&a), &a.id, generation, r)?
                {
                    gone.push(Reason::AlreadyAnswered);
                }
                gone.extend(self.others.request_gone(view, d)?);
            }
            Kind::Message if self.team_stopped(view, &a)? => gone.push(Reason::IntentAbandoned),
            _ => {}
        }
        if !gone.is_empty() {
            // A role whose holder is closed has no holder: the message waits unclaimed.
            if role && gone == [Reason::AgentClosed] {
                return Ok(Object::NoHolder);
            }
            return Ok(Object::Gone(gone));
        }
        Ok(Object::There(a.id))
    }

    fn void(&self, view: &B::View<'_>, d: &Delivery) -> Result<bool, Fault> {
        match d.origin {
            crate::delivery::Origin::Local => Ok(false),
            crate::delivery::Origin::Row => self.others.void(view, d),
        }
    }

    fn answer(&self, view: &B::View<'_>, d: &Delivery) -> Result<Option<Answer>, Fault> {
        self.others.answer(view, d)
    }

    fn start_try(&self, view: &B::View<'_>, close: &Delivery) -> Result<Option<i64>, Fault> {
        let Some(id) = &close.agent else { return Ok(None) };
        match self.b.agent(O, view, id)? {
            Some(a) => start_try(self.b, view, &a).map_err(fault),
            None => Ok(None),
        }
    }
}

fn fault(e: crate::access::Error) -> Fault {
    match e {
        crate::access::Error::Fault(f) => f,
        other => Fault::new(FaultKind::Refused, other.to_string()),
    }
}
