//! The one place where a sidecar's frames meet the delivery module (sidecar.md 3.3, 3.4):
//! an `entry` is read into the statement it is ([`statement`]), and every delivery given is
//! written as the item a `give` carries ([`given`]). Nothing here decides a delivery's
//! state: the sidecar states it, and the delivery module records it (delivery.md R6).

use workriver_sidecar::protocol::{self as p, Decoded, ToDaemon};

use super::runtime::{CloseOutcome, Process};
use crate::delivery::{Answer, Given, State, Statement, What};

/// The statement an `entry` is; none for every other frame, and for an ended entry that
/// names no result (logged: the sidecar is another process).
pub fn statement(frame: &ToDaemon) -> Option<Statement> {
    let ToDaemon::Entry(e) = frame else { return None };
    let state = match (e.state, e.result) {
        (p::EntryState::Todo, _) => State::Waiting,
        (p::EntryState::Begun, _) => State::Begun,
        (p::EntryState::Ended, Some(p::EntryResult::Effect)) => State::Effect,
        (p::EntryState::Ended, Some(p::EntryResult::NotDone)) => State::NotDone,
        (p::EntryState::Ended, Some(p::EntryResult::Unknown)) => State::Unknown,
        (p::EntryState::Ended, Some(p::EntryResult::TakenBack)) => State::TakenBack,
        (p::EntryState::Ended, None) => {
            tracing::warn!(id = %e.id, "an ended entry names no result: nothing is recorded");
            return None;
        }
    };
    Some(Statement { id: e.id.clone(), state, reason: e.reason.clone(), generation: e.generation, turn: e.turn })
}

/// The event position a frame moves (sidecar.md 3.5): its `seq`, for a frame that is an event
/// row; none for `hello`, `head` and `entry`. A frame the daemon cannot read moves it past
/// the `seq` it carries.
pub fn position(frame: &Decoded<ToDaemon>) -> Option<u64> {
    match frame {
        Decoded::Known(f) => f.seq(),
        Decoded::Unknown { seq, .. } => *seq,
    }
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

