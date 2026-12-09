//! The one place where a sidecar's frames meet the delivery module (sidecar.md 3.3, 3.4):
//! an `entry` is read into the statement it is ([`statement`]), and every delivery given is
//! written as the item a `give` carries ([`given`]). Nothing here decides a delivery's
//! state: the sidecar states it, and the delivery module records it (delivery.md R6).

use workriver_sidecar::protocol::{self as p, ToDaemon};

use super::runtime::{CloseOutcome, Process};
use workriver_unit::{Fault, FaultKind};

use crate::delivery::{Answer, Given, State, Statement, What};
use crate::inputs;

/// The statement an `entry` is; none for every other frame.
pub fn statement(frame: &ToDaemon) -> Option<Statement> {
    let ToDaemon::Entry(e) = frame else { return None };
    let (state, reason) = match &e.state {
        p::EntryState::Todo => (State::Waiting, None),
        p::EntryState::Begun => (State::Begun, None),
        p::EntryState::Ended { result, reason } => {
            let state = match result {
                p::EntryResult::Effect => State::Effect,
                p::EntryResult::NotDone => State::NotDone,
                p::EntryResult::Unknown => State::Unknown,
                p::EntryResult::TakenBack => State::TakenBack,
            };
            (state, reason.clone())
        }
    };
    Some(Statement { id: e.id.clone(), state, reason, generation: e.generation, turn: e.turn })
}

/// A close's outcome as the frame carries it, in `agents`' terms.
pub fn close_outcome(o: &p::CloseOutcome) -> CloseOutcome {
    let list = |v: &[p::Process]| v.iter().map(|p| Process { pid: p.pid, start: p.start.clone(), marker: p.marker.clone(), why: p.why.clone() }).collect();
    CloseOutcome { ended: list(&o.ended), alive: list(&o.alive), unverifiable: list(&o.unverifiable), incomplete: o.incomplete.clone() }
}

/// A delivery as the item a `give` carries (sidecar.md 3.4): its kind is the name of what it
/// asks.
pub fn given(g: &Given) -> p::Given {
    let (kind, what) = match &g.what {
        What::Prompt { text } => ("prompt", serde_json::json!({ "prompt": { "text": text } })),
        What::Stop { generation, turn } => ("stop", serde_json::json!({ "stop": { "generation": generation, "turn": turn } })),
        What::Answer { generation, request, answer } => {
            let answer = match answer {
                Answer::Option(id) => serde_json::json!({ "option": id }),
                Answer::Form(v) => v.clone(),
            };
            ("answer", serde_json::json!({ "answer": { "generation": generation, "request": request, "answer": answer } }))
        }
        What::Close { generation } => ("close", serde_json::json!({ "close": { "generation": generation } })),
    };
    p::Given { id: g.id.clone(), kind: kind.to_string(), what, order_no: g.order_no, no: g.no, void: g.void, begun: g.begun }
}

/// The `give` of these deliveries.
pub fn give(deliveries: &[Given]) -> p::FromDaemon {
    p::FromDaemon::Give { deliveries: deliveries.iter().map(given).collect() }
}


/// A request as a frame states it (S3, and each of S1's pending set), in `inputs`' terms: it
/// offers options or a form, exactly one. A frame of our own sidecar that offers both or
/// neither is a fault of the build.
pub fn request(p: &p::Pending) -> Result<inputs::Request, Fault> {
    let offer = match (&p.options, &p.form) {
        (Some(options), None) => inputs::Offer::Options(options.iter().map(|c| inputs::Choice { id: c.id.clone(), label: c.label.clone() }).collect()),
        (None, Some(form)) => inputs::Offer::Form(form.clone()),
        _ => return Err(Fault::new(FaultKind::Broken, format!("request {} offers options and a form, or neither", p.request))),
    };
    Ok(inputs::Request {
        request: p.request,
        turn: p.turn,
        source: p.source.clone(),
        kind: p.kind.clone(),
        summary: p.summary.clone(),
        why: p.why.clone(),
        why_kind: p.why_kind.clone(),
        offer,
    })
}

/// How a request ended, as a frame says it (S4), in `inputs`' terms.
pub fn settled(s: p::Settled) -> inputs::Settled {
    match s {
        p::Settled::Answered => inputs::Settled::Answered,
        p::Settled::Withdrawn => inputs::Settled::Withdrawn,
        p::Settled::Gone => inputs::Settled::Gone,
    }
}
