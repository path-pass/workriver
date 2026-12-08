//! The one place where a sidecar's frames meet the delivery module (delivery.md section 5.1;
//! sidecar.md 3.3, 3.4, 4.2): every frame of a bound sidecar is read into the delivery entry
//! it is ([`entry`], one match), and every delivery handed is written as the
//! request a sidecar reads ([`request`]). Nothing here decides a delivery's state: the
//! delivery module's table does, from the entry.

use workriver_sidecar::protocol::{self as p, Decoded, ToDaemon};

use super::runtime::{CloseOutcome, Process};
use crate::delivery::{self, Turn, Ask, Carries, Deliveries, DeliveryStore, Done, NotWritten, Of, Reason, Report, Situation, What};
use crate::ids::AgentId;
use crate::projects::ProjectsStore;
use workriver_chat::ChatStore;

/// What one frame of a bound sidecar is to its keeper: the delivery entry, or nothing of a
/// delivery's (what it says of the agent alone is runtime.md 12.3's, in the consumer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// `take` (row 7): the situation it states.
    Take(Situation),
    /// `outcome`, `used` (rows 13 to 16, 14a, 21, 25): the report about the delivery its action
    /// id names.
    Report { action: String, report: Report },
    /// `turn_ended` (row 9): the stops of that turn that wait are `moot`.
    TurnEnded { turn: u32 },
    /// `pending_settled` (row 9): the request ended, so what waits to answer it is gone.
    RequestGone { request: u64, reason: Reason },
    /// `stopped` (rows 17, 9, 10): the start is gone, one entry with `closed` and a death.
    HarnessGone,
    /// `closed` (rows 13, 6c, then 9 and 10): the generation's processes are gone.
    Closed(CloseOutcome),
    /// `hello`, `state`, `unusable`, `usable`, `pending_added`, `notice`, `compacted`, `head`: nothing of a
    /// delivery's.
    Nothing,
}

/// The entry a frame is. The one match from the protocol to the delivery module.
pub fn entry(frame: &ToDaemon) -> Entry {
    match frame {
        ToDaemon::Take { free, turn, open } => Entry::Take(Situation { free: *free, turn: *turn, open: open.clone() }),
        ToDaemon::Outcome { action, how, .. } => Entry::Report { action: action.clone(), report: report(*how) },
        ToDaemon::Used { action, turn, .. } => Entry::Report { action: action.clone(), report: Report::Used { turn: *turn } },
        ToDaemon::TurnEnded { turn, .. } => Entry::TurnEnded { turn: *turn },
        ToDaemon::PendingSettled { request, how, .. } => Entry::RequestGone { request: *request, reason: settled(*how) },
        ToDaemon::Stopped { .. } => Entry::HarnessGone,
        ToDaemon::Closed { outcome, .. } => Entry::Closed(close_outcome(outcome)),
        ToDaemon::Hello(_) | ToDaemon::State { .. } | ToDaemon::Unusable { .. } | ToDaemon::Usable { .. } | ToDaemon::PendingAdded(_) | ToDaemon::Notice { .. } | ToDaemon::Compacted { .. } | ToDaemon::Head { .. } => Entry::Nothing,
        // Commit 8's step A: the frame is defined and no sidecar sends it before step B;
        // step D's data side states it (`Deliveries::stated`), and this arm goes with the table.
        ToDaemon::Entry(_) => Entry::Nothing,
    }
}

/// The event position a frame moves (sidecar.md 3.5): its `seq`, for a frame that is an event
/// row; none for `hello`, `take`, `head`, and for an outcome given again from the record,
/// which is applied but neither checked against the position nor moves it. A frame the daemon
/// cannot read moves it past the `seq` it carries.
pub fn position(frame: &Decoded<ToDaemon>) -> Option<u64> {
    match frame {
        Decoded::Known(ToDaemon::Outcome { again: true, .. }) => None,
        Decoded::Known(f) => f.seq(),
        Decoded::Unknown { seq, .. } => *seq,
    }
}

/// The identity of the report a frame is (sidecar.md 3.5): its `seq` whatever it moves, an
/// outcome given again included. What a binding that ended on it is counted by.
pub fn seq(frame: &Decoded<ToDaemon>) -> Option<u64> {
    match frame {
        Decoded::Known(f) => f.seq(),
        Decoded::Unknown { seq, .. } => *seq,
    }
}

/// `how` in delivery's terms (delivery.md 5.1).
pub fn report(how: p::How) -> Report {
    match how {
        p::How::Done(p::Done::Prompted { turn }) => Report::Prompted { turn },
        p::How::Done(p::Done::Interrupted { .. }) => Report::Interrupted,
        p::How::Done(p::Done::AlreadyEnded) => Report::AlreadyEnded,
        p::How::Done(p::Done::Answered) => Report::Answered,
        p::How::Refused => Report::Refused,
        p::How::NotWritten(why) => Report::NotWritten(not_written(why)),
        p::How::InDoubt(_) => Report::InDoubt,
    }
}

fn not_written(why: p::Unwritten) -> NotWritten {
    match why {
        p::Unwritten::Closed => NotWritten::Closed,
        p::Unwritten::HarnessGone => NotWritten::HarnessGone,
        p::Unwritten::RequestEnded => NotWritten::RequestEnded,
        p::Unwritten::CannotRead => NotWritten::CannotRead,
        p::Unwritten::InProgress => NotWritten::InProgress,
        p::Unwritten::NothingToStop => NotWritten::NothingToStop,
    }
}

/// Why what waits to answer a request is gone when the request settled (delivery.md 4.1): an
/// answer took effect; or the request ended otherwise. Where both apply the module stores the
/// first of 4.1's order.
fn settled(how: p::Settled) -> Reason {
    match how {
        p::Settled::Answered => Reason::AlreadyAnswered,
        p::Settled::Withdrawn | p::Settled::Gone => Reason::RequestEnded,
    }
}

/// A close's outcome as the frame carries it, in `agents`' terms.
pub fn close_outcome(o: &p::CloseOutcome) -> CloseOutcome {
    let list = |v: &[p::Process]| v.iter().map(|p| Process { pid: p.pid, start: p.start.clone(), marker: p.marker.clone(), why: p.why.clone() }).collect();
    CloseOutcome { ended: list(&o.ended), alive: list(&o.alive), unverifiable: list(&o.unverifiable), incomplete: o.incomplete.clone() }
}

/// The situation of a sidecar that has stated none yet, at its binding: only a close's
/// condition is met ("always", B1), so a close that waits is handed in the unit that binds
/// (delivery.md section 7, a close while starting).
pub fn binding() -> Situation {
    Situation::default()
}

/// What a sidecar stated it carries, in delivery's terms.
pub fn carries(c: &p::Carries) -> Carries {
    Carries { what: c.what.clone(), answers: c.answers.clone() }
}

/// A delivery handed, as the request the sidecar reads (sidecar.md 3.4).
pub fn request(ask: &Ask) -> p::Request {
    let what = match &ask.what {
        What::Prompt { text } => p::What::Prompt { text: text.clone() },
        What::Stop { turn } => p::What::Stop { turn: *turn },
        What::Answer { request, answer } => p::What::Answer {
            request: *request,
            answer: match answer {
                delivery::Answer::Option(id) => serde_json::json!({ "option": id }),
                delivery::Answer::Form(v) => v.clone(),
            },
        },
        What::Close => p::What::Close,
    };
    p::Request { action: ask.action.clone(), generation: ask.generation, what }
}

/// Applies one entry of `agent`'s sidecar of `generation` in the caller's unit of the side
/// that keeps its deliveries, which checked the binding. The ask a `take` gives is published
/// after that unit commits.
pub fn apply<B: DeliveryStore + ChatStore + ProjectsStore>(d: &Deliveries<'_, B>, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, carried: &Carries, entry: &Entry) -> Result<(Option<Ask>, Done), delivery::Error> {
    let none = |()| Ok((None, Done::default()));
    match entry {
        Entry::Take(s) => d.take(unit, agent, generation, s, carried),
        Entry::Report { action, report } => none(d.report(unit, agent, action, report.clone())?),
        Entry::TurnEnded { turn } => none(d.turn_ended(unit, &Turn { agent: agent.clone(), generation, n: *turn })?),
        Entry::RequestGone { request, reason } => none(d.gone(unit, &Of::Request { agent: agent.clone(), generation, request: *request }, *reason)?),
        Entry::HarnessGone => none(d.harness_gone(unit, agent, generation)?),
        Entry::Closed(_) => Ok((None, d.closed(unit, agent, generation)?)),
        Entry::Nothing => none(()),
    }
}
