//! The port of `inputs` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. The module is private: outside `inputs` the port is the
//! bound [`super::InputsStore`] and nothing more, and every method takes [`Own`], which only
//! `inputs` can make (code.md 4.5 item 2).

use workriver_unit::{Backend, Fault};

use crate::access::AgentRef;
use crate::agents::{CloseOutcome, Listed};
use crate::delivery::Answer;
use super::question::Row;
use crate::ids::{AgentId, ApprovalId, InputId, IntentId, MachineId, MessageId, TaskId, ThingId};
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename = "SettledHow", export_to = "wire.ts")]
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
    /// Where what it asks for runs, as its harness said it (sidecar.md 5.5); none when it did not.
    pub cwd: Option<String>,
    pub why: Option<String>,
    pub why_kind: Option<String>,
    pub offer: Offer,
    pub state: ApprovalState,
    /// The message that shows it to the user, written in its own unit (X9).
    pub card: MessageId,
}

/// A request pending (page.md 7.2), since when, and the answers written to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    pub approval: Approval,
    pub since: String,
    pub answers: Vec<ThingId>,
}

/// The user's answer to a request (inputs.md 2.3): its id is its delivery's thing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answered {
    pub id: ThingId,
    pub approval: ApprovalId,
    pub answer: Answer,
}

/// A gate answer and its receipt, one row (inputs.md 2.2): `Ok` is `confirmed`, its result the
/// answer's own, with the message that tells the teamlead, whose files are the answer's; `Err`
/// is `not_accepted` with its reason. `at`: when it was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateAnswer {
    pub id: InputId,
    pub task: TaskId,
    pub verdict: Verdict,
    pub receipt: Result<MessageId, GateRefusal>,
    pub at: String,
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
    /// Writes a gate answer with its receipt; the row written, with its time.
    fn insert_gate_answer(&self, own: Own, unit: &mut Self::Unit<'_>, id: InputId, task: TaskId, verdict: Verdict, receipt: Result<MessageId, GateRefusal>) -> Result<GateAnswer, Fault>;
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
    /// Every request pending, oldest first.
    fn waiting(&self, own: Own, view: &Self::View<'_>) -> Result<Vec<Waiting>, Fault>;

    /// Writes the row of the question of `card`, which `agent` asks: open, at its first opening.
    fn insert_question(&self, own: Own, unit: &mut Self::Unit<'_>, card: &MessageId, agent: &AgentRef, intent: Option<&IntentId>) -> Result<(), Fault>;
    /// Those of `cards` that are a question's, in no order.
    /// Needs: read in a unit, no other unit writes one before that unit commits.
    fn questions_in(&self, own: Own, view: &Self::View<'_>, cards: &[MessageId]) -> Result<Vec<Row>, Fault>;
    /// The questions open, all or `agent`'s, oldest first.
    fn open_questions(&self, own: Own, view: &Self::View<'_>, agent: Option<&AgentId>) -> Result<Vec<Row>, Fault>;
    /// The open question of `card` is answered by `message`.
    fn answer_question(&self, own: Own, unit: &mut Self::Unit<'_>, card: &MessageId, message: &MessageId) -> Result<(), Fault>;
    /// The open question of `card` is settled.
    fn settle_question(&self, own: Own, unit: &mut Self::Unit<'_>, card: &MessageId) -> Result<(), Fault>;
    /// The question answered by `message`, if one is, is open at its next opening.
    fn reopen_question(&self, own: Own, unit: &mut Self::Unit<'_>, message: &MessageId) -> Result<(), Fault>;

    /// Calls `f` after every commit that changed one of these tables, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn() + Send + Sync>);
}

/// A test of the port over the store's SQLite implementation, which takes the witness only
/// this module can make.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{Entry, Found, ListedAs};
    use crate::ids::Fresh;
    use crate::store::inputs::{V1, v1};
    use crate::store::{Schema, Sqlite, Version};

    /// The gate answers of a task and the sweeps owed to a machine are read in the order they
    /// were written, whatever their ids say (data.md 3: no order is taken from ids). Each
    /// second row here has an id that sorts before the first's, as an id made before a writer
    /// that took the store after another would. Red: read by id.
    #[test]
    fn gate_answers_and_sweeps_are_read_in_the_order_written_not_by_id() {
        const O: Own = Own(());
        let dir = tempfile::TempDir::new().unwrap();
        let schema = Schema::new(vec![Version { tables: V1.to_vec(), step: v1 }]).unwrap();
        let b = Sqlite::open(&dir.path().join("db.sqlite"), &schema).unwrap();
        let (late, early) = (InputId::parse("0193a000-0000-7000-8000-0000000000ff").unwrap(), InputId::parse("0193a000-0000-7000-8000-000000000001").unwrap());
        let task = TaskId::parse("0193a000-0000-7000-8000-0000000000aa").unwrap();
        let machine = MachineId::parse("0193a000-0000-7000-8000-0000000000bb").unwrap();
        let listed = Listed { machine: machine.clone(), entry: Entry { pid: 7, start: 1, boot: "b".into(), found: Found::Record, agent: AgentId::new(), sidecar: false, fence: None, command: "codex".into() }, listed: ListedAs::Leftover };
        for id in [&late, &early] {
            let sweep = Sweep { id: id.clone(), machine: machine.clone(), processes: vec![listed.clone()], report: None };
            b.write(|u| {
                b.insert_gate_answer(O, u, id.clone(), task.clone(), Verdict::Done(None), Err(GateRefusal::NotWaiting))?;
                b.insert_sweep(O, u, &sweep)
            })
            .unwrap();
        }
        let gates = b.read(|v| b.gate_answers_of(O, v, &task)).unwrap();
        assert_eq!(gates.iter().map(|g| &g.id).collect::<Vec<_>>(), vec![&late, &early], "gate answers as written");
        let owed = b.read(|v| b.owed(O, v, &machine)).unwrap();
        assert_eq!(owed.iter().map(|s| &s.id).collect::<Vec<_>>(), vec![&late, &early], "sweeps owed as written");
    }
}
