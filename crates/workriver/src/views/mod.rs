//! `views` (code.md 4.3, page.md 21.2; owns nothing): what one view of the page reads from
//! several owners, assembled in one read view from their read functions, one answer. A view
//! asks `access` once per part of its response (page.md 21.2 rule 1).
//!
//! One line a view.

pub mod diff;

use workriver_store::Sqlite;
use workriver_unit::{Backend, Fault, FaultKind};

use workriver_chat::Message;

use crate::access::{Action, Caller, Error, Target, authorize};
use crate::agents::{self, Agent, CloseOutcome, Harness};
use crate::delivery::{self, Delivery};
use crate::ids::{AgentId, ApprovalId, IntentId, MachineId, ProjectId, TaskId, TodoId};
use crate::inputs::{self, ApprovalView};
use crate::merges::{self, MergeView};
use crate::projects::{self, Machine, ProjectView, Repository, Todo};
use crate::work::{self, Intent, Line, TaskDetail, Team};

type View<'v> = <Sqlite as Backend>::View<'v>;

/// An addition of a response (rule 1): what the caller may read of it, or `None` when its row
/// refuses the caller, which leaves it out of the answer and refuses nothing else.
fn part<T>(r: Result<T, Error>) -> Result<Option<T>, Error> {
    match r {
        Ok(t) => Ok(Some(t)),
        Err(Error::NotAllowed(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The record a card shows, a part by the record's own row (rule 1): absent when its row
/// refuses the caller, and when the record is not here (yet): a card's message is read whole
/// either way. A fault is never an absence.
fn card<T>(r: Result<T, Error>) -> Result<Option<T>, Error> {
    match r {
        Ok(t) => Ok(Some(t)),
        Err(Error::NotAllowed(_) | Error::Missing(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// `projects/{id}`: the project (R2), and its repositories (R2a).
pub struct ProjectParts {
    pub project: ProjectView,
    pub repositories: Option<Vec<Repository>>,
}

pub fn project(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &ProjectId) -> Result<ProjectParts, Error> {
    let project = projects::show_project(b, view, c, id)?;
    let repositories = part(projects::repositories(b, view, c, id))?;
    Ok(ProjectParts { project, repositories })
}

/// `intents/{id}`: the intent (R4); its team (R5), its lines (R6) and its merge requests
/// with their results (R9), each read whole (an intent's lines and requests are bounded:
/// 120 lines at most in the year set, page.md 14.1). The counts of its tasks by state (R7)
/// are A3b's.
pub struct IntentParts {
    pub intent: Intent,
    pub team: Option<Option<Team>>,
    pub lines: Option<Vec<Line>>,
    pub merges: Option<Vec<MergeView>>,
}

pub fn intent(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &IntentId) -> Result<IntentParts, Error> {
    let intent = work::show_intent(b, view, c, id)?;
    let team = part(work::show_team(b, view, c, id))?;
    let lines = part(work::lines(b, view, c, id))?;
    let merges = part(merges::of_intent(b, view, c, id))?;
    Ok(IntentParts { intent, team, lines, merges })
}

/// `agents`, `agents/{id}`: R12's base (the row), and what its last close found, R19's part
/// (the user; a teamlead for an agent of its intent): `None` when R19 refuses the caller.
pub struct AgentParts {
    pub agent: Agent,
    pub close_outcome: Option<Option<CloseOutcome>>,
    /// R24's part: the user's stops and closes not ended, and the last that ended.
    pub orders: Option<Vec<Delivery>>,
}

fn agent_parts(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, agent: Agent) -> Result<AgentParts, Error> {
    let p = c.principal(view)?;
    let close_outcome = part(authorize(&p, Action::ReadLeftovers, &Target::agent(agents::reference(&agent))).map(|_| ()))?
        .map(|()| agent.close_outcome.as_deref().map(|text| CloseOutcome::of_json(text).ok_or_else(|| Error::Fault(Fault::new(FaultKind::Broken, format!("agent {}: its recorded close outcome cannot be read", agent.id))))).transpose())
        .transpose()?;
    let orders = part(authorize(&p, Action::ReadReceipt, &Target::none()).map(|_| ()))?.map(|()| delivery::user_orders(b, view, &agent.id)).transpose()?;
    Ok(AgentParts { agent, close_outcome, orders })
}

pub fn agent(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &AgentId) -> Result<AgentParts, Error> {
    let a = agents::show_agent(b, view, c, id)?;
    agent_parts(b, view, c, a)
}

/// A project's (or an intent's) live agents, or its closed ones (`closed`), each as
/// [`agent`].
pub fn agents(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, project: &ProjectId, intent: Option<&IntentId>, closed: bool) -> Result<Vec<AgentParts>, Error> {
    agents::list_agents(b, view, c, project, intent, closed)?.into_iter().map(|a| agent_parts(b, view, c, a)).collect()
}

/// `approvals/{id}`: R10, the request with its answers and their deliveries' states. Its
/// whole request (R11) is its own route.
pub fn approval(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &ApprovalId) -> Result<ApprovalView, Error> {
    inputs::show_approval(b, view, c, id)
}

/// `machines`: R3, each machine with its harness rows (R3 too). The output files' sizes (R13)
/// are A4's.
pub struct MachineParts {
    pub machine: Machine,
    pub harnesses: Vec<Harness>,
}

pub fn machines(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>) -> Result<Vec<MachineParts>, Error> {
    projects::machines(b, view, c)?.into_iter().map(|m| Ok(MachineParts { harnesses: agents::harnesses(b, view, c, &m.id)?, machine: m })).collect()
}

/// One machine as [`machines`] has it: a write's receipt.
pub fn machine(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &MachineId) -> Result<MachineParts, Error> {
    let machine = projects::show_machine(b, view, c, id)?;
    Ok(MachineParts { harnesses: agents::harnesses(b, view, c, id)?, machine })
}

/// `chat`, `messages/{id}`, `messages?ids=`: R14, what each message holds; for a card of a
/// task, the task by its own row (R7; R8 for a blind worker's own); for a card of a started
/// to-do, the to-do by its own row (R21), which names the intent it became; each absent when
/// its row refuses the caller; for a card of a request, the request with its answers by its
/// own row (R10). A2 adds a gate's answers (R24).
pub struct MessageParts {
    pub message: Message,
    pub task: Option<TaskParts>,
    pub todo: Option<Todo>,
    pub approval: Option<ApprovalView>,
}

/// A task by R7 (R8), and a gate's answers with their receipts as R24's part: the user's
/// alone, absent for anyone else (rule 1).
#[derive(Debug)]
pub struct TaskParts {
    pub detail: TaskDetail,
    pub answers: Option<Vec<inputs::GateAnswer>>,
}

pub fn task(b: &Sqlite, view: &View<'_>, others: &dyn work::Others<Sqlite>, c: &Caller<'_, Sqlite>, id: &TaskId) -> Result<TaskParts, Error> {
    let detail = work::show_task(b, view, others, c, id)?;
    let answers = if detail.task.kind == work::Kind::Gate { card(inputs::gate_answers(b, view, c, id))? } else { None };
    Ok(TaskParts { detail, answers })
}

pub fn messages(b: &Sqlite, view: &View<'_>, others: &dyn work::Others<Sqlite>, c: &Caller<'_, Sqlite>, messages: Vec<Message>) -> Result<Vec<MessageParts>, Error> {
    messages
        .into_iter()
        .map(|message| {
            let task = match message.record.as_ref().filter(|r| r.kind == "task").map(|r| TaskId::parse(&r.id)) {
                Some(Ok(id)) => card(task(b, view, others, c, &id))?,
                _ => None,
            };
            let todo = match message.record.as_ref().filter(|r| r.kind == "todo").map(|r| TodoId::parse(&r.id)) {
                Some(Ok(id)) => card(projects::show_todo(b, view, c, &id))?,
                _ => None,
            };
            let approval = match message.record.as_ref().filter(|r| r.kind == "approval") {
                Some(r) => {
                    let id = ApprovalId::parse(&r.id).map_err(|_| Fault::new(FaultKind::Broken, format!("message {}: the request it shows is named {:?}", message.id, r.id)))?;
                    card(inputs::show_approval(b, view, c, &id))?
                }
                None => None,
            };
            Ok(MessageParts { message, task, todo, approval })
        })
        .collect()
}
