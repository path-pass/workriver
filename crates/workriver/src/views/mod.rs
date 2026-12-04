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
use crate::agents::{self, Agent, AgentAt, CloseOutcome, Harness};
use crate::ids::{AgentId, IntentId, MachineId, ProjectId, TaskId, TodoId};
use crate::merges::{self, MergeView};
use crate::projects::{self, Machine, ProjectView, Repository, Todo};
use crate::work::{self, Intent, Line, Page, TaskAt, TaskDetail, Team};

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
    let lines = part(all(|at| work::lines(b, view, c, id, at.as_ref(), work::MOST_PER_PAGE)))?;
    let merges = part(all(|at| merges::of_intent(b, view, c, id, at.as_ref(), merges::MOST_PER_PAGE)))?;
    Ok(IntentParts { intent, team, lines, merges })
}

/// Every page of a read, from the first until one says it is the end (rule 4), in the one
/// view.
fn all<T, K>(mut read: impl FnMut(Option<K>) -> Result<work::Page<T, K>, Error>) -> Result<Vec<T>, Error> {
    let mut items = Vec::new();
    let mut at = None;
    loop {
        let page = read(at)?;
        items.extend(page.items);
        match page.next {
            Some(next) => at = Some(next),
            None => return Ok(items),
        }
    }
}

/// `intents/{id}/tasks`: R7 (R8 for a blind worker) a page of up to `limit` tasks, the API's
/// bound of 500 (page.md 14.1) in this one view: `work`'s own pages of at most its bound one
/// after another, each with its children read in a batch within their own bounds.
pub fn tasks(b: &Sqlite, view: &View<'_>, others: &dyn work::Others<Sqlite>, c: &Caller<'_, Sqlite>, intent: &IntentId, at: Option<&TaskAt>, limit: u32) -> Result<Page<TaskDetail, TaskAt>, Error> {
    let mut items: Vec<TaskDetail> = Vec::new();
    let mut at = at.cloned();
    loop {
        let want = (limit as usize - items.len()).min(work::MOST_PER_PAGE as usize) as u32;
        let page = work::tasks(b, view, others, c, intent, at.as_ref(), want)?;
        items.extend(page.items);
        match page.next {
            Some(next) if items.len() < limit as usize => at = Some(next),
            next => return Ok(Page { items, next }),
        }
    }
}

/// `agents`, `agents/{id}`: R12's base (the row), and what its last close found, R19's part
/// (the user; a teamlead for an agent of its intent): `None` when R19 refuses the caller.
pub struct AgentParts {
    pub agent: Agent,
    pub close_outcome: Option<Option<CloseOutcome>>,
}

fn agent_parts(view: &View<'_>, c: &Caller<'_, Sqlite>, agent: Agent) -> Result<AgentParts, Error> {
    let p = c.principal(view)?;
    let close_outcome = part(authorize(&p, Action::ReadLeftovers, &Target::agent(agents::reference(&agent))).map(|_| ()))?
        .map(|()| agent.close_outcome.as_deref().map(|text| CloseOutcome::of_json(text).ok_or_else(|| Error::Fault(Fault::new(FaultKind::Broken, format!("agent {}: its recorded close outcome cannot be read", agent.id))))).transpose())
        .transpose()?;
    Ok(AgentParts { agent, close_outcome })
}

pub fn agent(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &AgentId) -> Result<AgentParts, Error> {
    let a = agents::show_agent(b, view, c, id)?;
    agent_parts(view, c, a)
}

/// A page of a project's (or an intent's) live agents, or of its closed ones (`closed`), each
/// as [`agent`]; `next` only when a row follows, read in this view (rule 4).
#[allow(clippy::too_many_arguments)]
pub fn agents(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, project: &ProjectId, intent: Option<&IntentId>, closed: bool, at: Option<&AgentAt>, limit: u32) -> Result<Page<AgentParts, AgentAt>, Error> {
    let rows = agents::list_agents(b, view, c, project, intent, closed, at, limit)?;
    let next = match rows.last() {
        Some((key, _)) if rows.len() == limit as usize => (!agents::list_agents(b, view, c, project, intent, closed, Some(key), 1)?.is_empty()).then(|| key.clone()),
        _ => None,
    };
    let items = rows.into_iter().map(|(_, a)| agent_parts(view, c, a)).collect::<Result<_, _>>()?;
    Ok(Page { items, next })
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
/// its row refuses the caller. A2 adds a gate's answers (R24) and an approval's row (R10).
pub struct MessageParts {
    pub message: Message,
    pub task: Option<TaskDetail>,
    pub todo: Option<Todo>,
}

pub fn messages(b: &Sqlite, view: &View<'_>, others: &dyn work::Others<Sqlite>, c: &Caller<'_, Sqlite>, messages: Vec<Message>) -> Result<Vec<MessageParts>, Error> {
    messages
        .into_iter()
        .map(|message| {
            let task = match message.record.as_ref().filter(|r| r.kind == "task").map(|r| TaskId::parse(&r.id)) {
                Some(Ok(id)) => card(work::show_task(b, view, others, c, &id))?,
                _ => None,
            };
            let todo = match message.record.as_ref().filter(|r| r.kind == "todo").map(|r| TodoId::parse(&r.id)) {
                Some(Ok(id)) => card(projects::show_todo(b, view, c, &id))?,
                _ => None,
            };
            Ok(MessageParts { message, task, todo })
        })
        .collect()
}
