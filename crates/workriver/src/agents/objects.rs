//! `agents`' answer to the delivery module's [`Objects`] (delivery.md section 2, "the object
//! is gone when", and 4.1's reasons): an agent's present generation, its fence, its turn, and
//! a role's holder, as this side's rows show them; and the fence itself (inputs.md 2.4), which
//! is the agent's row. What only `inputs` holds (an answer's request, a take-back of a thing
//! with a row of its own) it asks of [`Others`].

use workriver_chat::{ChatStore, Recipient};
use workriver_unit::{Fault, FaultKind};

use super::store::Own;
use super::{Agent, AgentState, AgentsStore, By, Others, Role, fence, start_try};
use crate::delivery::{Answer, Delivery, Kind, Object, Objects, Reason, Sender};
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

/// Who a close's sender is, as the fence records it.
fn by(s: &Sender) -> By {
    match s {
        Sender::User => By::Human,
        Sender::Agent(a) => By::Agent(a.clone()),
        Sender::System => By::Workriver,
    }
}

impl<B: AgentsStore + WorkStore + ProjectsStore + ChatStore> AgentObjects<'_, B> {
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
        Ok(a.filter(|a| !a.fenced() && a.state != AgentState::Closed))
    }

    fn team_stopped(&self, view: &B::View<'_>, a: &Agent) -> Result<bool, Fault> {
        Ok(match &a.intent {
            Some(i) => work::team(self.b, view, i, &a.machine)?.is_some_and(|t| t.state == TeamState::Stopped),
            None => false,
        })
    }
}

impl<B: AgentsStore + WorkStore + ProjectsStore + ChatStore> Objects<B> for AgentObjects<'_, B> {
    fn object(&self, view: &B::View<'_>, d: &Delivery) -> Result<Object, Fault> {
        let role = matches!(d.recipient, Some(Recipient::Teamlead | Recipient::Manager));
        let named: Option<AgentId> = match (&d.agent, &d.recipient) {
            (Some(a), _) => Some(a.clone()),
            (None, Some(Recipient::Agent(a))) => Some(a.clone()),
            (None, Some(r @ (Recipient::Teamlead | Recipient::Manager))) => match self.holder(view, d, r)? {
                Some(h) => Some(h.id),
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
        if a.fenced() || a.state == AgentState::Closed {
            gone.push(Reason::AgentClosed);
        }
        if generation != present {
            gone.push(moved);
        }
        match d.kind {
            // A stop's turn runs while the row's turn is it and the row is working or blocked.
            Kind::Stop => {
                let turn = d.turn.unwrap_or(0);
                if turn > a.turn {
                    gone.push(Reason::NoTarget);
                } else if turn < a.turn || !matches!(a.state, AgentState::Working | AgentState::Blocked) {
                    gone.push(Reason::TurnEnded);
                }
            }
            Kind::Answer => gone.extend(self.others.request_gone(view, d)?),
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

    /// The fence of the close's generation, in the arrival's unit. A close of the user's takes
    /// over a fence not yet accounted for, and records the start counter as it stands now, so
    /// a later close of the user's is never lost behind an earlier one (runtime.md 12.4).
    fn fence(&self, unit: &mut B::Unit<'_>, close: &Delivery) -> Result<(), Fault> {
        let (Some(id), Some(g)) = (&close.agent, close.generation) else { return Err(Fault::new(FaultKind::Broken, format!("the close {} names no agent and generation", close.thing))) };
        let Some(mut a) = self.b.agent(O, B::view(unit), id)?.filter(|a| a.generation == g) else { return Ok(()) };
        let who = by(&close.by);
        if a.fenced() {
            if who == By::Human && a.closed_by != Some(By::Human) {
                a.closed_by = Some(By::Human);
                a.closed_try = start_try(self.b, B::view(unit), &a).map_err(fault)?;
                self.b.update_agent(O, unit, &a)?;
            }
            return Ok(());
        }
        fence(self.b, unit, a, who).map(drop).map_err(fault)
    }

    /// Lifts the fence of a close taken back before anything of it was attempted (row 8).
    fn unfence(&self, unit: &mut B::Unit<'_>, close: &Delivery) -> Result<(), Fault> {
        let (Some(id), Some(g)) = (&close.agent, close.generation) else { return Ok(()) };
        let Some(mut a) = self.b.agent(O, B::view(unit), id)? else { return Ok(()) };
        if a.closed_generation != Some(g) || a.close_outcome.is_some() {
            return Ok(());
        }
        a.closed_by = None;
        a.closed_generation = None;
        a.closed_try = None;
        self.b.update_agent(O, unit, &a)
    }
}

fn fault(e: crate::access::Error) -> Fault {
    match e {
        crate::access::Error::Fault(f) => f,
        other => Fault::new(FaultKind::Refused, other.to_string()),
    }
}
