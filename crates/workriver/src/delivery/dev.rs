//! The development build's reads of delivery rows (page.md 21.3, A0): the generator's and the
//! test stand's. Rows are written and ended only through [`super::Deliveries`], as in the
//! product.

use workriver_unit::Fault;

use super::row::{Kind, Sender, State};
use super::store::{Change, Delivery, Origin};
use super::{DeliveryStore, O, Order};
use crate::ids::{AgentId, ThingId};

/// The `waiting` messages of `agent`, in the order they are taken.
pub fn waiting<B: DeliveryStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<Vec<Delivery>, Fault> {
    b.waiting(O, view, agent)
}

/// Every delivery of `agent` not ended, in the order a `give` carries them.
pub fn not_ended<B: DeliveryStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<Vec<Delivery>, Fault> {
    b.not_ended(O, view, agent)
}

/// A close of `agent`'s start `generation` by `by`, written carried out: the test stand's
/// fixture of a start closed (data.md 6.1: who closed a start is its closes).
pub fn closed<B: DeliveryStore>(b: &B, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, by: Sender) -> Result<ThingId, Fault> {
    let thing = ThingId::new();
    b.put(O, unit, &Delivery { kind: Kind::Close, thing: thing.clone(), origin: Origin::Local, by: Some(by), agent: agent.clone(), generation: Some(generation), turn: None, request: None, order_no: Order::Close.order_no(), no: 0, state: State::Effect, reason: None })?;
    Ok(thing)
}

/// The close `thing` of `agent` carried out (`effect`), as the machine service ends one (R8):
/// the test stand's fixture of a close written by its one writer and carried out.
pub fn carried_out<B: DeliveryStore>(b: &B, unit: &mut B::Unit<'_>, agent: &AgentId, thing: &ThingId) -> Result<(), Fault> {
    let change = Change { state: State::Effect, reason: None, generation: None, turn: None };
    if !b.change(O, unit, agent, thing, &change)? {
        return Err(Fault::new(workriver_unit::FaultKind::Broken, format!("the close {thing} of agent {agent} is not one to carry out")));
    }
    Ok(())
}
