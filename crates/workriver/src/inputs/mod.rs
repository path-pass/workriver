//! `inputs` (code.md 4.3): what the user does on the page that acts on a task or an agent,
//! and the requests an agent's harness asks the user (inputs.md).
//!
//! It owns `approval`, `approval_answer`, `gate_answer` and `sweep`. What is sent to an agent
//! (a message, an answer, a stop, a close) is a delivery, `delivery`'s row, written in the
//! input's own unit; a gate answer and a sweep carry their receipt in their own row
//! (inputs.md 1.1).
//!
//! A request is opened, settled and marked gone by the reactions X19 and X16, which `agents`
//! runs in the unit that applies its sidecar's notice or moves its start (permissions.md 7.1,
//! 7.3): one module writes `approval` (code.md 4.1 rule 5). Its card, the message that shows
//! it to the user, is posted in that unit by whoever calls [`raise`] (X9).

pub mod sqlite;
mod store;

pub use store::{Approval, ApprovalState, Choice, Offer, Settled};

use store::{Own, Port};
use workriver_unit::{Fault, FaultKind};

use crate::ids::{AgentId, ApprovalId, IntentId, MessageId};

/// `inputs`' storage port, as a bound: every backend that implements the port, inside
/// `inputs`, has it. Its methods are not reachable through it (code.md 4.5 item 2): each
/// takes a witness whose constructor is visible only inside `inputs`.
///
/// ```compile_fail,E0277
/// // A generic caller holding the bound cannot make the witness a port method takes.
/// fn around<B: workriver::inputs::InputsStore>(b: &B) {
///     b.watch(Default::default(), Box::new(|| {}));
/// }
/// ```
pub trait InputsStore: Port {}

impl<B: Port> InputsStore for B {}

/// The witness every port call carries.
const O: Own = Own(());

/// A request as the sidecar states it (S3, and each of S1's pending set).
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub request: u64,
    pub turn: u32,
    pub source: Option<String>,
    pub kind: String,
    pub summary: String,
    pub why: Option<String>,
    pub why_kind: Option<String>,
    pub offer: Offer,
}

/// X19, a request stated (S3, or in a `hello`'s pending set, S1), in the caller's unit: a
/// request of `agent`'s start `generation` that has no row gets one, `pending`, with its card,
/// which `card` posts in that unit (X9) and which shows the new request's id. One that has a
/// row is left as it is, settled or not: stating it again adds nothing.
pub fn raise<B: InputsStore, E: From<Fault>>(
    b: &B,
    unit: &mut B::Unit<'_>,
    agent: &AgentId,
    generation: u32,
    r: Request,
    card: impl FnOnce(&mut B::Unit<'_>, &ApprovalId, &str) -> Result<MessageId, E>,
) -> Result<(), E> {
    if b.approval_of(O, B::view(unit), agent, generation, r.request)?.is_some() {
        return Ok(());
    }
    let id = ApprovalId::new();
    let card = card(unit, &id, &format!("Waiting for your answer: {}", r.summary))?;
    let a = Approval {
        id,
        agent: agent.clone(),
        generation,
        request: r.request,
        turn: r.turn,
        source: r.source,
        kind: r.kind,
        summary: r.summary,
        why: r.why,
        why_kind: r.why_kind,
        offer: r.offer,
        state: ApprovalState::Pending,
        card,
    };
    Ok(b.insert_approval(O, unit, &a)?)
}

/// X19, a request settled (S4), in the caller's unit: a pending request takes how it ended;
/// a settled one does not change (the notice repeated, in a replay). A request the sidecar
/// never stated is a fault of the build: it states every request it settles first.
pub fn settle<B: InputsStore>(b: &B, unit: &mut B::Unit<'_>, agent: &AgentId, generation: u32, request: u64, how: Settled) -> Result<(), Fault> {
    let a = b
        .approval_of(O, B::view(unit), agent, generation, request)?
        .ok_or_else(|| Fault::new(FaultKind::Broken, format!("request {request} of agent {agent} generation {generation} is settled and was never stated")))?;
    b.settle(O, unit, &a.id, how)?;
    Ok(())
}

/// X16, in the caller's unit: `agent`'s requests of its starts up to `through` that are still
/// pending are `gone`. Called in the unit that moves the agent to a new start and in the one
/// that accounts for a start's close: no request of a start that is over stays pending.
pub fn gone<B: InputsStore>(b: &B, unit: &mut B::Unit<'_>, agent: &AgentId, through: u32) -> Result<(), Fault> {
    for a in b.pending_of(O, B::view(unit), agent)?.into_iter().filter(|a| a.generation <= through) {
        b.settle(O, unit, &a.id, Settled::Gone)?;
    }
    Ok(())
}

/// Whether a request of `agent` is pending (runtime.md 6: it waits on the user).
pub fn pending_of<B: InputsStore>(b: &B, view: &B::View<'_>, agent: &AgentId) -> Result<bool, Fault> {
    Ok(!b.pending_of(O, view, agent)?.is_empty())
}

/// Whether a request of an agent of `intent` is pending: `team finish` and `intent done`
/// wait for it (W17, T1).
pub fn pending_in<B: InputsStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<bool, Fault> {
    b.pending_in(O, view, intent)
}

/// Calls `f` after every committed change to `inputs`' records, outside the unit: `node`
/// connects the reactions and the page service once.
pub fn watch<B: InputsStore>(b: &B, f: Box<dyn Fn() + Send + Sync>) {
    b.watch(O, f)
}
