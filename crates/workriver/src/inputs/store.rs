//! The port of `inputs` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. The module is private: outside `inputs` the port is the
//! bound [`super::InputsStore`] and nothing more, and every method takes [`Own`], which only
//! `inputs` can make (code.md 4.5 item 2).

use workriver_unit::{Backend, Fault};

use crate::agents::{CloseOutcome, Listed};
use crate::delivery::Answer;
use crate::ids::{AgentId, ApprovalId, InputId, IntentId, MachineId, MessageId, ProjectId, TaskId, ThingId};
use crate::work::{GateRefusal, Verdict};

/// The witness of a call from inside `inputs`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::inputs) ());

/// One option of a request, as the sidecar named it: a known option by its `id`, the page
/// writes its text; `label` only for one the adapter has no id for (sidecar.md 3.3, 5.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: Option<String>,
}

/// What a request offers: options to pick one of, or a form to fill (inputs.md 2.3).
#[derive(Clone, Debug, PartialEq)]
pub enum Offer {
    Options(Vec<Choice>),
    Form(serde_json::Value),
}

/// How a request ended (X19, X16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    Answered,
    Withdrawn,
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalState {
    Pending,
    Settled(Settled),
}

/// A request of an agent's start, asked of the user (inputs.md 2.3): `(agent, generation,
/// request)` names it and is unique.
#[derive(Clone, Debug, PartialEq)]
pub struct Approval {
    pub id: ApprovalId,
    pub agent: AgentId,
    pub generation: u32,
    /// The `seq` of its `request` event in the agent's file (sidecar.md 5.5).
    pub request: u64,
    pub turn: u32,
    pub source: Option<String>,
    pub kind: String,
    pub summary: String,
    pub why: Option<String>,
    pub why_kind: Option<String>,
    pub offer: Offer,
    pub state: ApprovalState,
    /// The message that shows it to the user, written in its own unit (X9).
    pub card: MessageId,
}

/// A request pending that waits for the user (page.md 7.2): its agent's project and intent (a
/// manager's has none), and since when.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub approval: Approval,
    pub project: ProjectId,
    pub intent: Option<IntentId>,
    pub since: String,
}

/// The user's answer to a request (inputs.md 2.3): its id is its delivery's thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub id: ThingId,
    pub approval: ApprovalId,
    pub answer: Answer,
}

/// A gate answer and its receipt, one row (inputs.md 2.2): `Ok` is `confirmed`, its result
/// the answer's own; `Err` is `not_accepted` with its reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateAnswer {
    pub id: InputId,
    pub task: TaskId,
    pub verdict: Verdict,
    pub receipt: Result<(), GateRefusal>,
}

/// A user's sweep and its receipt, one row (inputs.md 2.4): the processes as the page listed
/// them, never empty; `report` none while it is `accepted`, and the machine's report once it
/// is `confirmed`: each process ended, alive or unverifiable with why, and what it could not
/// read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sweep {
    pub id: InputId,
    pub machine: MachineId,
    pub processes: Vec<Listed>,
    pub report: Option<CloseOutcome>,
}

/// `inputs`' port: its reads and writes, in its own terms. Only `inputs` names it.
pub trait Port: Backend {
    /// Writes a request.
    fn insert_approval(&self, own: Own, unit: &mut Self::Unit<'_>, a: &Approval) -> Result<(), Fault>;
    /// The request `(agent, generation, request)`.
    /// Needs: read in a unit, no other unit writes it before that unit commits.
    fn approval_of(&self, own: Own, view: &Self::View<'_>, agent: &AgentId, generation: u32, request: u64) -> Result<Option<Approval>, Fault>;
    /// The request `id`.
    fn approval(&self, own: Own, view: &Self::View<'_>, id: &ApprovalId) -> Result<Option<Approval>, Fault>;
    /// Writes an answer.
    fn insert_answer(&self, own: Own, unit: &mut Self::Unit<'_>, a: &Answered) -> Result<(), Fault>;
    /// The answer whose delivery is `thing`.
    fn answered(&self, own: Own, view: &Self::View<'_>, thing: &ThingId) -> Result<Option<Answered>, Fault>;
    /// The answers to the request `approval`, in the order written.
    fn answers_of(&self, own: Own, view: &Self::View<'_>, approval: &ApprovalId) -> Result<Vec<Answered>, Fault>;
    /// Writes a gate answer with its receipt.
    fn insert_gate_answer(&self, own: Own, unit: &mut Self::Unit<'_>, a: &GateAnswer) -> Result<(), Fault>;
    /// The answers to the task `task`, in the order written (their written number).
    fn gate_answers_of(&self, own: Own, view: &Self::View<'_>, task: &TaskId) -> Result<Vec<GateAnswer>, Fault>;
    /// The gate answer `id`.
    fn gate_answer(&self, own: Own, view: &Self::View<'_>, id: &InputId) -> Result<Option<GateAnswer>, Fault>;
    /// Writes a sweep, `accepted`.
    fn insert_sweep(&self, own: Own, unit: &mut Self::Unit<'_>, s: &Sweep) -> Result<(), Fault>;
    /// The sweep `id`.
    fn sweep(&self, own: Own, view: &Self::View<'_>, id: &InputId) -> Result<Option<Sweep>, Fault>;
    /// `machine`'s sweeps still `accepted`, in the order written (their written number).
    fn owed(&self, own: Own, view: &Self::View<'_>, machine: &MachineId) -> Result<Vec<Sweep>, Fault>;
    /// Confirms the sweep `id` with the machine's report if it is `accepted`; whether it was.
    fn confirm(&self, own: Own, unit: &mut Self::Unit<'_>, id: &InputId, report: &CloseOutcome) -> Result<bool, Fault>;
    /// Settles a request that is pending; whether it was.
    fn settle(&self, own: Own, unit: &mut Self::Unit<'_>, id: &ApprovalId, how: Settled) -> Result<bool, Fault>;
    /// `agent`'s pending requests, by id.
    fn pending_of(&self, own: Own, view: &Self::View<'_>, agent: &AgentId) -> Result<Vec<Approval>, Fault>;
    /// The requests pending of agents of `projects` that are a manager's or of an intent
    /// under way, oldest first.
    fn waiting(&self, own: Own, view: &Self::View<'_>, projects: &[ProjectId]) -> Result<Vec<Waiting>, Fault>;
    /// Whether a request of an agent of `intent` is pending.
    /// Needs: read in a unit, none is opened before it commits (`team finish`, `intent done`).
    fn pending_in(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<bool, Fault>;

    /// Calls `f` after every commit that changed one of these tables, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn() + Send + Sync>);
}
