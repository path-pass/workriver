//! The development build's one writer of delivery rows in any state (page.md 21.3, A0): the
//! generator's seeded deliveries and the test stand's fixtures write through it, so the rows
//! are written by `delivery` itself, through its own port. A new row takes the side's next
//! arrival number, as an arrival does; nothing checks a state's history.

use workriver_unit::{Fault, Side};

use super::store::{Delivery, Obj};
use super::table::{Kind, State};
use super::{DeliveryStore, O};
use crate::ids::AgentId;

/// Writes `d` as the unit's side's row: a new one with the side's next arrival number (the
/// one given is not used), or what may change of the side's row for the same thing.
pub fn put_delivery<B: DeliveryStore>(b: &B, unit: &mut B::Unit<'_>, d: &Delivery) -> Result<(), Fault> {
    if b.get(O, B::view(unit), &d.side, &d.thing)?.is_some() {
        return b.update(O, unit, d);
    }
    let arrival_no = b.next_arrival(O, unit)?;
    b.put(O, unit, &Delivery { arrival_no, ..d.clone() })
}

/// The side's close rows of `agent`, of generations 1 to `generation`, in any state.
pub fn closes<B: DeliveryStore>(b: &B, view: &B::View<'_>, side: &Side, agent: &AgentId, generation: u32) -> Result<Vec<Delivery>, Fault> {
    let states = [State::Unclaimed, State::Waiting, State::Handed, State::Taken, State::Effect, State::NoEffect, State::Unknown, State::TakenBack, State::Moot];
    let mut all = Vec::new();
    for g in 1..=generation {
        let o = Obj { kind: Kind::Close, agent: agent.clone(), generation: Some(g), turn: None, request: None };
        let mut after = None;
        loop {
            let page = b.of_object(O, view, side, &o, &states, after, 200)?;
            let Some(last) = page.last() else { break };
            after = Some(last.arrival_no);
            all.extend(page);
        }
    }
    Ok(all)
}

/// The side's `waiting` rows of `agent`, in the order they are taken.
pub fn waiting<B: DeliveryStore>(b: &B, view: &B::View<'_>, side: &Side, agent: &AgentId) -> Result<Vec<Delivery>, Fault> {
    let mut all: Vec<Delivery> = Vec::new();
    loop {
        let after = all.last().map(|d| (d.order_no, d.arrival_no));
        let page = b.waiting(O, view, side, agent, after, 200)?;
        if page.is_empty() {
            return Ok(all);
        }
        all.extend(page);
    }
}
