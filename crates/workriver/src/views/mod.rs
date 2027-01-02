//! `views` (code.md 4.3, page.md 21.2; owns nothing): what one view of the page reads from
//! several owners, assembled in one read view from their read functions, one answer. A view
//! asks `access` once per part of its response (page.md 21.2 rule 1).
//!
//! One line a view.

pub mod agent;
pub mod intent;
pub mod brief;
pub mod machine;
pub mod diff;
pub mod find;
pub mod halted;
pub mod names;
pub mod needs;
pub mod outputs;
pub mod put_off;
pub mod said;

use crate::store::Sqlite;
use workriver_unit::{Backend, Fault, FaultKind};

use std::collections::{BTreeMap, HashMap};
use std::time::{Instant, SystemTime};

use workriver_chat::{Author, Channel, Chat, Message};
use workriver_sidecar::protocol::Background;

use crate::access::chat as access_chat;
use crate::access::{Action, Caller, Error, Target, Who, Why, authorize};
use crate::agents::looks::Looks;
use crate::agents::{self, Agent, CloseOutcome, Harness};
use crate::delivery::{self, Delivery};
use crate::files::{self, Attachment, Owner};
use crate::ids::{AgentId, ApprovalId, AttachmentId, FindingId, IntentId, LineId, MachineId, MessageId, ProjectId, RepositoryId, RulesId, ScheduleId, TaskId, ThingId, TodoId};
use crate::inputs::{self, ApprovalView, question};
use crate::merges::{self, MergeView};
use crate::projects::{self, Audience, Machine, ProjectView, Repository, Schedule, ScheduleState, Todo};
use intent::Again;
use crate::work::{self, Intent, Line, RecordKind, Standing, TaskDetail, TaskState, Team};

type View<'v> = <Sqlite as Backend>::View<'v>;

/// The record a card's message shows, a part by the record's own row (rule 1): absent when
/// its row refuses the caller. The message names it, so a record that is not there is a
/// broken store, never an absence and never the request's own "not found".
fn card<T>(message: &MessageId, r: Result<T, Error>) -> Result<Option<T>, Error> {
    match r {
        Err(Error::Missing(why)) => Err(Fault::new(FaultKind::Broken, format!("message {message} shows a record that is not there: {why}")).into()),
        r => part(r),
    }
}

/// An addition of a response (rule 1): what the caller may read of it, or `None` when its row
/// refuses the caller, which leaves it out of the answer and refuses nothing else.
fn part<T>(r: Result<T, Error>) -> Result<Option<T>, Error> {
    match r {
        Ok(t) => Ok(Some(t)),
        Err(Error::NotAllowed(_)) => Ok(None),
        Err(e) => Err(e),
    }
}


/// A row of `projects` (R1, the user's): the project, its manager's line (R12), how many of
/// its intents are under way and how many ended, and its needs-you number (page.md 4, 6.1).
pub struct ProjectRow {
    pub project: ProjectView,
    pub manager: AgentParts,
    pub under_way: u32,
    pub ended: u32,
    pub needs: u32,
}

/// What is wrong with the agent's machine, for the words beside a delivery.
fn away(b: &Sqlite, view: &View<'_>, agent: &Agent) -> Result<Option<said::Away>, Fault> {
    if let Some(m) = agents::closed_by_removal(b, view, agent)? { return Ok(Some(said::Away::Removed(m))) }
    let Some(machine) = &agent.machine else { return Ok(None) };
    Ok(projects::cut_off(b, view, machine)?.map(|(name, _)| said::Away::CutOff(name)))
}

/// `projects`: the open projects' rows, and the footer's counts of machines (page.md 4).
pub struct Projects {
    pub items: Vec<ProjectRow>,
    pub machines: needs::Machines,
}

pub fn projects(b: &Sqlite, view: &View<'_>, chat: &workriver_chat::Chat<Sqlite>, c: &Caller<'_, Sqlite>, looks: &Looks, now: Instant) -> Result<Projects, Error> {
    let open = projects::open_projects(b, view, c)?;
    let counts = needs::counts(b, view, chat, c, &open.iter().map(|p| p.id.clone()).collect())?;
    let items = open
        .into_iter()
        .map(|project| {
            let under_way = work::count_intents(b, view, c, &project.id, work::Phase::UnderWay)?;
            let ended = work::count_intents(b, view, c, &project.id, work::Phase::Ended)?;
            let manager = agent_parts(b, view, c, looks, now, agents::manager_of(b, view, c, &project.id)?)?;
            Ok(ProjectRow { needs: counts.of_project(&project.id), manager, under_way, ended, project })
        })
        .collect::<Result<_, Error>>()?;
    Ok(Projects { items, machines: needs::machines(b, view, c)? })
}

/// A request of a project's list (R9), named for the page: its intent's number and title (R4)
/// and its repository's name (R2a), each kind read once for the list (page.md 6.1).
pub struct ProjectMerge {
    pub merge: MergeView,
    pub intent_no: i64,
    pub intent_title: String,
    pub repository_name: String,
}

/// `projects/{id}/merges`: R9's list, each request named, in one order (page.md 14.1 and
/// 21.2): by its intent's rank, then by request id. Requests of intents of equal rank are one
/// run by request id (the page groups them by intent itself, section 6.1). An R9 reader of a
/// project's list (the user, its manager) reads its intents and its repositories.
pub fn project_merges(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, project: &ProjectId) -> Result<Vec<ProjectMerge>, Error> {
    let list = merges::of_project(b, view, c, project)?;
    if list.is_empty() {
        return Ok(Vec::new());
    }
    let mut ids: Vec<IntentId> = list.iter().map(|m| m.request.intent.clone()).collect();
    ids.sort();
    ids.dedup();
    let intents: HashMap<IntentId, Intent> = work::intents_in(b, view, &ids)?.into_iter().map(|i| (i.id.clone(), i)).collect();
    let repositories: HashMap<RepositoryId, String> = projects::repositories(b, view, c, project)?.into_iter().map(|r| (r.id, r.name)).collect();
    let mut named = list
        .into_iter()
        .map(|merge| {
            let r = &merge.request;
            let i = intents.get(&r.intent).ok_or_else(|| Fault::new(FaultKind::Broken, format!("merge request {} names intent {}, which is not here", r.id, r.intent)))?;
            let repository_name = repositories.get(&r.repository).cloned().ok_or_else(|| Fault::new(FaultKind::Broken, format!("merge request {} names repository {}, which is not its project's", r.id, r.repository)))?;
            Ok((i.rank, ProjectMerge { intent_no: i.no, intent_title: i.title.clone(), repository_name, merge }))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    named.sort_by(|(a, x), (b, y)| a.cmp(b).then_with(|| x.merge.request.id.cmp(&y.merge.request.id)));
    Ok(named.into_iter().map(|(_, m)| m).collect())
}

/// A schedule (R28), with its last run: when it was sent, and what became of it (section 9).
pub struct ScheduleParts {
    pub schedule: Schedule,
    pub last: Option<(Message, said::Said)>,
}

/// `projects/{id}/schedules` (R28, the user's): the active, the paused and the suggestions that
/// wait, in the order made.
pub fn schedules(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, project: &ProjectId) -> Result<Vec<ScheduleParts>, Error> {
    schedule_parts(b, view, chat, c, projects::project_schedules(b, view, c, project)?)
}

/// `projects/{id}/schedules/{schedule}` (R28, the user's): a suggestion, whatever became of it.
pub fn suggestion(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, project: &ProjectId, id: &ScheduleId) -> Result<ScheduleParts, Error> {
    let s = projects::project_suggestion(b, view, c, project, id)?;
    Ok(schedule_parts(b, view, chat, c, vec![s])?.remove(0))
}

fn schedule_parts(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, all: Vec<Schedule>) -> Result<Vec<ScheduleParts>, Error> {
    let ids: Vec<MessageId> = all.iter().filter_map(|s| s.last.clone()).collect();
    let scope = access_chat::scope(&c.principal(view)?)?;
    let mut runs = Vec::new();
    for batch in ids.chunks(workriver_chat::MOST_PER_PAGE as usize) {
        runs.extend(chat.beginnings(view, &scope, batch)?);
    }
    let mut said = deliveries(b, view, c, runs.iter().map(|m| (&m.id, false, m.void_requested)))?;
    let mut runs: HashMap<MessageId, Message> = runs.into_iter().map(|m| (m.id.clone(), m)).collect();
    all.into_iter()
        .map(|schedule| {
            let last = schedule.last.as_ref().map(|run| {
                let missing = || Fault::new(FaultKind::Broken, format!("the last run {run} of schedule {} is not there with its delivery", schedule.id));
                Ok::<_, Error>((runs.remove(run).ok_or_else(missing)?, said.remove(run.as_str()).ok_or_else(missing)?))
            });
            Ok(ScheduleParts { last: last.transpose()?, schedule })
        })
        .collect()
}

/// `projects/{id}/sidebar` (R1, R4: the user's): the intents under way in rank order, each
/// with its needs-you number; how many have ended; the other projects' needs-you number
/// (page.md 4, "← 所有项目").
pub struct Sidebar {
    pub intents: Vec<intent::Line>,
    pub ended: u32,
    pub others: u32,
}

pub fn sidebar(b: &Sqlite, view: &View<'_>, chat: &workriver_chat::Chat<Sqlite>, others: &dyn work::Others<Sqlite>, c: &Caller<'_, Sqlite>, project: &ProjectId) -> Result<Sidebar, Error> {
    let counts = needs::counts(b, view, chat, c, &needs::open(b, view, c)?)?;
    let p = c.principal(view)?;
    let rows = work::intents_of(b, view, c, project, Some(work::Phase::UnderWay))?;
    let ids: Vec<_> = rows.iter().filter(|i| i.state == work::IntentState::Delegated).map(|i| i.id.clone()).collect();
    let teams: HashMap<_, _> = work::teams_of(b, view, &ids)?.into_iter().map(|t| (t.intent.clone(), t)).collect();
    let leads = agents::teamleads_of(b, view, &ids)?;
    let leads: HashMap<_, _> = leads.iter().filter_map(|(a, c)| a.intent().map(|id| (id, (a, c)))).collect();
    let open = is_open(b, view, project)?;
    let intents = rows.into_iter().map(|i| {
        let n = counts.of_intent(&i.id);
        let but_lead = n - u32::from(counts.leadless.contains(&i.id));
        let team = teams.get(&i.id);
        let lead = leads.get(&i.id).copied();
        // Its word says why the teamlead does not run; its number counts that row too.
        Ok::<_, Error>(intent::Line { needs: n, ..intent::line(b, view, others, &p, open, i, team, lead, but_lead)? })
    }).collect::<Result<_, _>>()?;
    let ended = work::count_intents(b, view, c, project, work::Phase::Ended)?;
    let others = counts.projects.iter().filter(|(p, _)| *p != project).map(|(_, n)| n).sum();
    Ok(Sidebar { intents, ended, others })
}

/// `projects/{id}/intents?state=ended` (R4): what has ended, each with what may be done to it.
pub fn ended(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, project: &ProjectId) -> Result<Vec<intent::Line>, Error> {
    let rows = work::intents_of(b, view, c, project, Some(work::Phase::Ended))?;
    let open = is_open(b, view, project)?;
    Ok(rows.into_iter().map(|i| intent::Line::ended(i, open)).collect::<Result<_, _>>()?)
}

fn is_open(b: &Sqlite, view: &View<'_>, project: &ProjectId) -> Result<bool, Fault> {
    Ok(projects::project(b, view, project)?.is_some_and(|p| p.state == projects::ProjectState::Open))
}

/// `projects/{id}`: the project (R2), its manager's line (R12: an R2 reader reads its
/// project's agents) and its repositories (R2a).
pub struct ProjectParts {
    pub project: ProjectView,
    pub manager: AgentParts,
    pub repositories: Option<Vec<Repository>>,
}

pub fn project(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, looks: &Looks, now: Instant, id: &ProjectId) -> Result<ProjectParts, Error> {
    let project = projects::show_project(b, view, c, id)?;
    let manager = agent_parts(b, view, c, looks, now, agents::manager_of(b, view, c, id)?)?;
    let repositories = part(projects::repositories(b, view, c, id))?;
    Ok(ProjectParts { project, manager, repositories })
}

/// `intents/{id}`: the intent (R4); its team (R5), its lines (R6) and its merge requests
/// with their results (R9), each read whole (an intent's lines and requests are bounded:
/// 120 lines at most in the year set, page.md 14.1); and the counts of its tasks by state
/// (R7).
pub struct IntentParts {
    pub intent: Intent,
    pub team: Option<Option<Team>>,
    pub lines: Option<Vec<Line>>,
    /// Where each of them that is open stands.
    pub standings: HashMap<LineId, Standing>,
    pub merges: Option<Vec<MergeView>>,
    pub task_counts: Option<Vec<(TaskState, i64)>>,
}

pub fn intent(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &IntentId) -> Result<IntentParts, Error> {
    let intent = work::show_intent(b, view, c, id)?;
    let team = part(work::show_team(b, view, c, id))?;
    let lines = part(work::lines(b, view, c, id))?;
    let standings = if lines.is_some() { work::standings(b, view, id)? } else { HashMap::new() };
    let merges = part(merges::of_intent(b, view, c, id))?;
    let task_counts = part(work::task_counts(b, view, c, &intent))?;
    Ok(IntentParts { intent, team, lines, standings, merges, task_counts })
}

/// `agents`, `agents/{id}`: R12's base (the row, and its line by 5.3's table as far as the
/// row and its machine's looks give it), and what its last close found with the previous
/// run's leftovers, R19's part (the user; a teamlead for an agent of its intent): `None` when
/// R19 refuses the caller.
pub struct AgentParts {
    pub agent: Agent,
    pub start_again: bool,
    pub move_automatic: Option<bool>,
    pub stopped_on: Option<String>,
    /// The removed machine that alone keeps it from being started again.
    pub removed_machine: Option<String>,
    /// Since when its machine has been cut off, whatever the agent's own state.
    pub cut_off: Option<SystemTime>,
    pub situation: agent::Situation,
    pub file_refusal: Option<agent::FileRefusal>,
    pub close_outcome: Option<Option<CloseOutcome>>,
    pub leftovers: Option<usize>,
    /// R24's part: the user's stops and closes not ended, and the last that ended.
    pub orders: Option<Vec<Delivery>>,
    /// R24's part (widened): the message it is held at and how many wait (page.md 5.3).
    pub waits: Option<delivery::Hold>,
    /// What an idle agent's harness runs in the background, for the user alone.
    pub background: Option<Background>,
}

fn agent_parts(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, looks: &Looks, now: Instant, agent: Agent) -> Result<AgentParts, Error> {
    let p = c.principal(view)?;
    let close_outcome = part(authorize(&p, Action::ReadLeftovers, &Target::agent(agents::reference(&agent))).map(|_| ()))?
        .map(|()| agent.close_outcome.as_deref().map(|text| CloseOutcome::of_json(text).ok_or_else(|| Error::Fault(Fault::new(FaultKind::Broken, format!("agent {}: its recorded close outcome cannot be read", agent.id))))).transpose())
        .transpose()?;
    let read = close_outcome.as_ref().and_then(Option::as_ref);
    // Rows 5's count is R19's: a caller it refuses sees row 6 for a closed agent.
    let look = looks.of(&agent.id, agent.generation);
    let closes = agents::closes(b, view, &agent)?;
    let situation = agent::situation(&agent, &closes, read, &look, now);
    let mut move_automatic = None;
    let again = match &agent.scope {
        agents::RoleScope::Manager if p.who() == Who::User && agents::manager_ended(&agent) => {
            if agents::claimable(&agent, &closes)
                && let Some(pr) = projects::project(b, view, &agent.project)?.filter(|pr| pr.state == projects::ProjectState::Open) {
                move_automatic = Some(agents::automatic(&agent, &closes, &pr));
            }
            Again::on(b, view, agent.machine.as_ref())?
        }
        agents::RoleScope::Teamlead(id) if matches!(p.who(), Who::User | Who::Manager) => {
            let i = work::show_intent(b, view, c, id)?;
            let team = work::show_team(b, view, c, id)?;
            intent::restart(b, view, &p, &i, team.as_ref(), &agent, &closes)?
        }
        _ => Again::No,
    };
    let start_again = matches!(again, Again::Yes);
    let removed_machine = match again { Again::Removed(name) => Some(name), _ => None };
    let cut_off = match &agent.machine {
        Some(m) => projects::cut_off(b, view, m)?.map(|(_, since)| since),
        None => None,
    };
    let file_refusal = look.file_older.then_some(agent::FileRefusal::Older);
    let leftovers = close_outcome.as_ref().map(|o| agent::leftovers(&agent, o.as_ref()));
    let receipts = part(authorize(&p, Action::ReadReceipt, &Target::none()).map(|_| ()))?;
    let orders = receipts.map(|()| delivery::user_orders(b, view, &agent.id)).transpose()?;
    let waits = receipts.map(|()| delivery::waiting(b, view, &agent.id).map(|rows| delivery::Hold::of(&rows))).transpose()?;
    let stopped_on = if agent.scope == agents::RoleScope::Manager && agent.state == agents::AgentState::Stopped {
        match agents::start_machine(b, view, &agent, agent.generation)? {
            Some(id) if Some(&id) != agent.machine.as_ref() => part(projects::show_machine(b, view, c, &id))?.map(|m| m.name),
            _ => None,
        }
    } else { None };
    let situation = if agent.machine_removed() && agents::closed_by_removal(b, view, &agent)?.is_none() {
        agent::Situation::Closed { by: closes.arrived }
    } else { situation };
    let shown = p.who() == Who::User && situation == agent::Situation::Idle && agent.unusable_reason.is_none();
    let background = look.background.filter(|_| shown);
    Ok(AgentParts { agent, start_again, move_automatic, stopped_on, removed_machine, cut_off, situation, file_refusal, close_outcome, leftovers, orders, waits, background })
}

/// `looks`: what this machine last showed of its agents' starts; `now`: the time it is read at.
pub fn agent(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, looks: &Looks, now: Instant, id: &AgentId) -> Result<AgentParts, Error> {
    let a = agents::show_agent(b, view, c, id)?;
    agent_parts(b, view, c, looks, now, a)
}

/// A project's (or an intent's) live agents, or its closed ones (`closed`), each as
/// [`agent`].
pub fn agents(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, looks: &Looks, now: Instant, project: &ProjectId, intent: Option<&IntentId>, closed: bool) -> Result<Vec<AgentParts>, Error> {
    agents::list_agents(b, view, c, project, intent, closed)?.into_iter().map(|a| agent_parts(b, view, c, looks, now, a)).collect()
}

/// `approvals/{id}`: R10, the request with its answers and their deliveries' states. Its
/// whole request (R11) is its own route.
pub fn approval(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &ApprovalId) -> Result<ApprovalParts, Error> {
    let request = inputs::show_approval(b, view, c, id)?;
    approval_parts(b, view, c, request)
}

/// A request as R10 gives it, and what each of its answers says (section 9) when the caller
/// may read that (R24, the user's): `said` is in the order of `request.answers`.
pub struct ApprovalParts {
    pub request: ApprovalView,
    pub said: Option<Vec<said::Said>>,
}

/// R24's part of a request the caller was given by R10: each answer's delivery in section 9's
/// words, by the one function a message's has (an answer has no place in its agent's line and
/// is never taken back); `None` for anyone but the user.
pub fn approval_parts(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, request: ApprovalView) -> Result<ApprovalParts, Error> {
    match authorize(&c.principal(view)?, Action::ReadReceipt, &Target::none()) {
        Ok(_) => {}
        Err(Error::NotAllowed(_)) => return Ok(ApprovalParts { request, said: None }),
        Err(e) => return Err(e),
    }
    let things: Vec<ThingId> = request.answers.iter().map(|(a, _)| a.id.clone()).collect();
    let rows: BTreeMap<ThingId, delivery::Timed> = delivery::of_things(b, view, &things)?.into_iter().map(|t| (t.row.thing.clone(), t)).collect();
    let id = &request.approval.id;
    let agent = agents::agent(b, view, &request.approval.agent)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("the agent of approval {id} is not here")))?;
    let away = away(b, view, &agent)?;
    let said = things
        .iter()
        .map(|t| {
            let row = rows.get(t).ok_or_else(|| Fault::new(FaultKind::Broken, format!("answer {t} of approval {id} has no delivery")))?;
            said::said(row, None, &agent, away.clone(), false, false)
        })
        .collect::<Result<Vec<_>, Fault>>()?;
    Ok(ApprovalParts { request, said: Some(said) })
}

/// R11 reads a whole request from the copy. The change is absent
/// without R13 and null while its tool row has yet to arrive.
pub struct RequestParts {
    pub approval: ApprovalId,
    pub request: workriver_sidecar::file::Row,
    pub item: Option<Option<workriver_sidecar::file::Row>>,
}

pub fn approval_request(b: &Sqlite, c: &Caller<'_, Sqlite>, output: &crate::store::output::Output, id: &ApprovalId) -> Result<RequestParts, Error> {
    let (approval, change) = b.read(|view| {
        let approval = inputs::show_approval(b, view, c, id)?.approval;
        authorize(&c.principal(view)?, Action::ReadApprovalRequest, &Target::none())?;
        let change = approval.kind == "file" && match agents::output::readable(b, view, c, &approval.agent) {
            Ok(_) => true,
            Err(Error::NotAllowed(_)) => false,
            Err(e) => return Err(e),
        };
        Ok::<_, Error>((approval, change))
    })?;
    let (request, tool) = output.request(&approval.agent, approval.generation, approval.request, change).map_err(Fault::from)?
        .ok_or_else(|| Error::Missing(Why::new("inputs.request_not_here", format!("the request of approval {id} has not arrived")).with("approval", id)))?;
    Ok(RequestParts { approval: approval.id, request, item: change.then_some(tool) })
}

/// `machines`: R3, each machine with its harness rows (R3 too). The output files' sizes (R13)
/// are `machines/{id}/processes`' (`machine::of_machine`).
pub struct MachineParts {
    pub machine: Machine,
    pub harnesses: Vec<Harness>,
    /// The user's alone, as "needs you" is (permissions.md R3): per harness, while an agent
    /// there, not closed, carries an expired sign-in, since when and how many agents (page.md
    /// 6.2, 14.1), earliest first. None in an agent's answer.
    pub sign_in: Option<Vec<needs::Unusable>>,
    /// The user's: the sweeps a removed machine left without an answer.
    pub unanswered: Vec<inputs::Sweep>,
}

fn unanswered(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, m: &Machine) -> Result<Vec<inputs::Sweep>, Error> {
    if m.state != projects::MachineState::Removed {
        return Ok(Vec::new());
    }
    Ok(part(inputs::open_sweeps(b, view, c, &m.id))?.unwrap_or_default())
}

pub fn machines(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>) -> Result<Vec<MachineParts>, Error> {
    let machines = projects::machines(b, view, c)?;
    let mut sign_in = match c.principal(view)?.who() {
        Who::User => Some(needs::sign_ins_by_machine(b, view)?),
        _ => None,
    };
    machines
        .into_iter()
        .map(|m| Ok(MachineParts { harnesses: agents::harnesses(b, view, c, &m.id)?, sign_in: sign_in.as_mut().map(|s| s.remove(m.id.as_str()).unwrap_or_default()), unanswered: unanswered(b, view, c, &m)?, machine: m }))
        .collect()
}

/// One machine as [`machines`] has it: a write's receipt, which reads only that machine.
pub fn machine(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, id: &MachineId) -> Result<MachineParts, Error> {
    let machine = projects::show_machine(b, view, c, id)?;
    let sign_in = match c.principal(view)?.who() {
        Who::User => Some(needs::sign_ins_on(b, view, id)?),
        _ => None,
    };
    Ok(MachineParts { harnesses: agents::harnesses(b, view, c, id)?, sign_in, unanswered: unanswered(b, view, c, &machine)?, machine })
}

/// `chat`, `messages/{id}`, `messages?ids=`: R14, what each message holds; the record a card
/// shows is the list's (`Records`). For the user, what became of a message sent to an agent (R24, page.md
/// section 9): absent for anyone else and for a message with no delivery. A2 adds a gate's
/// answers (R24).
#[derive(Clone)]
pub struct MessageParts {
    pub head: Option<String>,
    pub message: Message,
    /// The kind of the record a card shows, as read (none for a message that is no card).
    pub kind: Option<RecordKind>,
    /// Its files' rows, in the order posted: R16 is the message's own right, so they are a
    /// part of what the message holds (rule 1's table, `chat`).
    pub attachments: Vec<Attachment>,
    pub delivery: Option<said::Said>,
    /// The notice of what the user sent and did not get through (`delivery_failed`), R24's
    /// part: how it ended, and what it was.
    pub failed: Option<Failed>,
    /// What this card asks (`question`): how it stands, whether it may wait, and the user's answer.
    pub question: Option<(question::Row, bool)>,
    pub answer: Option<Box<MessageParts>>,
}

/// What a notice of a delivery that did not get through shows (page.md 8.1): the thing's
/// delivery in section 9's words (its kind, its agent, the word, the reason), and for an answer
/// the card of the request it answered, where the page leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub said: said::Said,
    pub card: Option<MessageId>,
}

/// A task by R7 (R8), and a gate's answers with their receipts as R24's part: the user's
/// alone, absent for anyone else (rule 1).
#[derive(Debug)]
pub struct TaskParts {
    pub detail: TaskDetail,
    pub answers: Option<Vec<inputs::GateAnswer>>,
    /// The finding that caused it, by its own review's row (R7). The task's own read alone
    /// fills it ([`task_alone`]): a conversation's cards do not draw it.
    pub causes: Vec<work::Finding>,
    /// What was added to that finding.
    pub cause_notes: Vec<work::Note>,
    /// The tasks its findings led to, in the task's own read too; none for a blind worker, who
    /// reads no other task (R8).
    pub led_to: Option<HashMap<FindingId, Vec<TaskId>>>,
    /// Of each answer that was accepted, by the message that tells the teamlead: its files, what
    /// became of it (section 9) and its text, whole. In the task's own read.
    pub told: BTreeMap<MessageId, (Vec<Attachment>, Option<said::Said>, Option<String>)>,
    /// The files of its delivery, its evidence, its findings, the finding that caused it and
    /// the notes of all of them, by the record they belong to. In the task's own read: of the records given here alone.
    pub files: BTreeMap<Owner, Vec<Attachment>>,
    /// Of a merge gate: what its commit and its line show (R9). In the task's own read.
    pub merge: Option<merges::Asked>,
}

pub fn task(b: &Sqlite, view: &View<'_>, others: &dyn work::Others<Sqlite>, c: &Caller<'_, Sqlite>, id: &TaskId) -> Result<TaskParts, Error> {
    let detail = work::show_task(b, view, others, c, id)?;
    let answers = if detail.task.kind == work::Kind::Gate { part(inputs::gate_answers(b, view, c, id))? } else { None };
    Ok(TaskParts { detail, answers, causes: Vec::new(), cause_notes: Vec::new(), led_to: None, told: BTreeMap::new(), files: BTreeMap::new(), merge: None })
}

/// The task's own read (`tasks/{id}`): [`task`] with the finding that caused it, and the names
/// (page.md 3.4) of the ids in its texts and of the agents that wrote them. A blind worker
/// gets neither: each of the two reads refuses it (R8).
pub fn task_alone(b: &Sqlite, view: &View<'_>, others: &dyn work::Others<Sqlite>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, id: &TaskId) -> Result<(TaskParts, Option<BTreeMap<String, names::Named>>), Error> {
    let mut parts = task(b, view, others, c, id)?;
    parts.merge = part(merges::asked(b, view, c, &parts.detail.task))?.flatten();
    for f in &parts.detail.task.causes {
        if let Some(f) = part(work::show_finding(b, view, c, f))? {
            parts.cause_notes.extend(work::additions(b, view, c, &f)?);
            parts.causes.push(f);
        }
    }
    let d = &parts.detail;
    let notes = || d.notes.iter().chain(&d.additions).chain(&parts.cause_notes);
    let owners: Vec<Owner> = d.task.delivery.iter().chain(d.more.iter().map(|h| &h.output.id)).cloned().map(Owner::Message)
        .chain(d.evidence.iter().map(|e| Owner::Evidence(e.id.clone())))
        .chain(d.findings.iter().chain(&parts.causes).map(|f| Owner::Finding(f.id.clone())))
        .chain(notes().map(|n| Owner::Note(n.id.clone())))
        .collect();
    parts.files = files::of(b, view, &owners)?;
    let told: Vec<MessageId> = parts.answers.iter().flatten().filter_map(|a| a.receipt.as_ref().ok().cloned()).collect();
    if !told.is_empty() {
        let (mut files, mut said) = (files::of_messages(b, view, &told)?, deliveries(b, view, c, told.iter().map(|m| (m, false, false)))?);
        // As who it went to was given it (`delivery`): the same line of workriver's own, the same form.
        let mut texts = HashMap::new();
        for m in chat.whole(view, &access_chat::scope(&c.principal(view)?)?, &told)? {
            let text = m.form(None, false, Some(&work::answered_with(b, view, id, &m.id, matches!(m.recipient, Some(workriver_chat::Recipient::Agent(_))))?));
            texts.insert(m.id, text);
        }
        parts.told = told.into_iter().map(|m| { let of = (files.remove(&m).unwrap_or_default(), said.remove(m.as_str()), texts.remove(&m)); (m, of) }).collect();
    }
    let d = &parts.detail;
    let notes = || d.notes.iter().chain(&d.additions).chain(&parts.cause_notes);
    let found = d.findings.iter().chain(&parts.causes).flat_map(|f| [Some(f.text.as_str()), Some(f.impact.as_str()), f.suggestion.as_ref().map(|s| s.reason.as_str()), f.decided_note.as_deref()]).flatten();
    let answers = parts.answers.iter().flatten().filter_map(|a| a.verdict.note());
    fn agent(by: &work::By) -> Option<&str> { match by { work::By::Agent(a) => Some(a.as_str()), work::By::Human => None } }
    let writers = notes().filter_map(|n| agent(&n.by)).chain(d.evidence.iter().map(|e| e.by.as_str())).chain(d.task.agent.as_ref().map(AgentId::as_str)).chain(d.findings.iter().chain(&parts.causes).filter_map(|f| f.decided_by.as_ref().and_then(agent))).chain(d.task.made_by.as_ref().and_then(agent)).chain(d.task.dropped.as_ref().and_then(|d| agent(&d.by)));
    let texts = std::iter::once(d.task.text.as_str()).chain(d.task.dropped.as_ref().map(|d| d.why.as_str())).chain(d.delivery_note.as_deref()).chain(d.more.iter().filter_map(|h| h.text.as_deref())).chain(notes().map(|n| n.text.as_str())).chain(found).chain(answers).chain(writers);
    let names = names::of_texts(b, view, c, texts)?;
    if names.is_some() {
        parts.led_to = Some(work::led_to(b, view, &parts.detail)?);
    }
    Ok((parts, names))
}

/// R16: the row of the file `id`, when the caller may read the record it belongs to, by that
/// record's own read, which refuses as it does: a message through the caller's chat scope
/// (R14), evidence, a finding and a note as their task gives them (R7, R8).
pub fn attachment(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, id: &AttachmentId) -> Result<Attachment, Error> {
    let p = c.principal(view)?;
    let a = files::row(b, view, id)?;
    if let Owner::Message(m) = &a.owner {
        let m = chat.full(view, &access_chat::scope(&p)?, m.clone())?;
        authorize(&p, Action::ReadAttachment, &Target { message: Some(m.id.clone()), ..Target::place(&m.project, m.place.clone()) })?;
    } else {
        work::may_read_file_of(b, view, c, &a.owner)?;
    }
    Ok(a)
}

/// A list of messages with what is read for the list as a whole: the records their cards show,
/// and the names of the ids in their texts (page.md 3.4), absent for a blind worker (rule 1, R8).
pub struct Messages {
    pub items: Vec<MessageParts>,
    pub records: Records,
    pub names: Option<BTreeMap<String, names::Named>>,
}

// Resolve the senders in one batch for the brief and the agent's message reads.
struct Heads { roles: HashMap<AgentId, workriver_chat::Role>, blind: bool }

fn heads<'a>(b: &Sqlite, view: &View<'_>, messages: impl Iterator<Item = &'a Message>, blind: bool)
    -> Result<Heads, Fault> {
    let ids: Vec<_> = messages.filter_map(|m| match &m.author {
        Author::Agent(id) => Some(id.clone()), _ => None,
    }).collect();
    let roles: HashMap<_,_> = agents::agents_in(b,view,&ids)?.into_iter().map(|a| (a.id.clone(),a.role())).collect();
    Ok(Heads { roles, blind })
}

impl Heads {
    fn of(&self, m: &Message) -> Result<String, Fault> {
        let role = match &m.author {
            Author::Agent(id) => Some(*self.roles.get(id).ok_or_else(|| Fault::new(FaultKind::Broken, "message author is missing"))?),
            _ => None,
        };
        let head = m.head(role, self.blind);
        Ok(match work::asked_back(m) {
            Some(line) => format!("{head}\n[workriver] {line}"),
            None => head,
        })
    }
}

/// Records by id, each read once: none when the record's own row refuses the caller.
pub type Read<T> = BTreeMap<String, Option<T>>;

/// The records that the cards of a list show, beside its messages: each is held once however
/// many messages name it, and a message holds no more of its record than the kind and the id.
#[derive(Default)]
pub struct Records {
    /// By R7 (R8 for a blind worker's own).
    pub tasks: Read<work::Task>,
    /// By R7, its task's row.
    pub findings: Read<work::Finding>,
    /// By R21; it names the intent it became.
    pub todos: Read<Todo>,
    /// By R2b, the user's: which text of the project's rules each is a version of.
    pub rules: Read<Audience>,
    /// By R28, the user's: what became of each suggested schedule.
    pub schedules: Read<ScheduleState>,
    /// By R10, each with its answers.
    pub approvals: Read<ApprovalParts>,
    /// The tasks read for their findings alone, by R7 as those of cards are: no card names one,
    /// so none is part of an answer.
    parents: Read<work::Task>,
}

fn once<T>(seen: &mut Read<T>, id: &str, read: impl FnOnce() -> Result<Option<T>, Error>) -> Result<(), Error> {
    if !seen.contains_key(id) {
        seen.insert(id.to_string(), read()?);
    }
    Ok(())
}

impl Records {
    /// The record the card of `message` shows, read unless it was. An id that does not parse is
    /// a broken store, as one that names no record is (`card`).
    fn read(&mut self, b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, message: &MessageId, kind: RecordKind, id: &str) -> Result<(), Error> {
        let bad = |_| Fault::new(FaultKind::Broken, format!("message {message}: the record it shows is named {id:?}"));
        match kind {
            k if k.is_task() => {
                let parent = self.parents.remove(id);
                once(&mut self.tasks, id, || match parent {
                    Some(read) => Ok(read),
                    None => card(message, work::task_card(b, view, c, &TaskId::parse(id).map_err(bad)?)),
                })
            }
            RecordKind::Finding | RecordKind::FindingNoted | RecordKind::FindingDecided => {
                let (tasks, parents) = (&self.tasks, &mut self.parents);
                once(&mut self.findings, id, || {
                    let f = work::finding_card(b, view, c, &FindingId::parse(id).map_err(bad)?, move |of| {
                        if let Some(read) = tasks.get(of.as_str()) {
                            return Ok(read.as_ref());
                        }
                        once(parents, of.as_str(), || card(message, work::task_card(b, view, c, of)))?;
                        Ok(parents[of.as_str()].as_ref())
                    });
                    Ok(card(message, f)?.flatten())
                })
            }
            RecordKind::Todo => once(&mut self.todos, id, || card(message, projects::show_todo(b, view, c, &TodoId::parse(id).map_err(bad)?))),
            RecordKind::Rules => once(&mut self.rules, id, || card(message, projects::rules_audience(b, view, c, &RulesId::parse(id).map_err(bad)?))),
            RecordKind::ScheduleSuggestion => once(&mut self.schedules, id, || card(message, projects::suggestion_state(b, view, c, &ScheduleId::parse(id).map_err(bad)?))),
            RecordKind::Approval => once(&mut self.approvals, id, || {
                card(message, inputs::show_approval(b, view, c, &ApprovalId::parse(id).map_err(bad)?))?.map(|request| approval_parts(b, view, c, request)).transpose()
            }),
            _ => Ok(()),
        }
    }
}

pub fn messages(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, mut messages: Vec<Message>) -> Result<Messages, Error> {
    let p = c.principal(view)?;
    // The answers to the questions among them are read as they are, then each put on its card.
    let listed = messages.len();
    let asked: Vec<MessageId> = messages.iter().filter(|m| m.record.as_ref().is_some_and(|r| RecordKind::of(&r.kind) == Some(RecordKind::Question))).map(|m| m.id.clone()).collect();
    let questions = question::of_cards(b, view, &asked)?;
    let answers: Vec<MessageId> = questions.values().filter_map(|(q, _)| q.answer().cloned()).collect();
    if !answers.is_empty() {
        messages.extend(chat.beginnings(view, &access_chat::scope(&p)?, &answers)?);
    }
    // The ids in the texts, and each agent that wrote one and each intent whose conversation
    // holds one: a list over several places ("needs you") has no conversation to name them by.
    let also: Vec<String> = messages
        .iter()
        .flat_map(|m| {
            let author = match &m.author {
                Author::Agent(a) => Some(a.to_string()),
                _ => None,
            };
            let intent = match &m.place.channel {
                Channel::Intent(i) => Some(i.to_string()),
                Channel::Project(_) => None,
            };
            author.into_iter().chain(intent)
        })
        .collect();
    let head = p.agent().map(|_| heads(b, view, messages.iter(), p.blind().is_some())).transpose()?;
    let said = deliveries(b, view, c, messages.iter().map(|m| (&m.id, m.author == Author::Human, m.void_requested)))?;
    let failed = failures(b, view, c, &messages)?;
    let files = files::of_messages(b, view, &messages.iter().map(|m| m.id.clone()).collect::<Vec<_>>())?;
    let mut records = Records::default();
    let mut items = messages
        .into_iter()
        .map(|message| {
            // A kind that is none of ours is a broken store.
            let kind = match &message.record {
                Some(r) => {
                    let kind = RecordKind::of(&r.kind).ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {}: the record it shows is of the kind {:?}", message.id, r.kind)))?;
                    records.read(b, view, c, &message.id, kind, &r.id)?;
                    Some(kind)
                }
                None => None,
            };
            // A message named twice is answered twice, each whole.
            let delivery = said.get(message.id.as_str()).cloned();
            let failed = failed.get(message.id.as_str()).cloned();
            // A message named twice is answered twice, each with its files.
            let attachments = files.get(&message.id).cloned().unwrap_or_default();
            let head = head.as_ref().map(|heads| heads.of(&message)).transpose()?;
            Ok(MessageParts { message, head, kind, attachments, delivery, failed, question: None, answer: None })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let names = names::of_texts(b, view, c, items.iter().map(|p| p.message.text.as_str()).chain(also.iter().map(String::as_str)))?;
    let answers = items.split_off(listed);
    for card in items.iter_mut().filter(|m| m.kind == Some(RecordKind::Question)) {
        let stands = questions.get(&card.message.id).ok_or_else(|| Fault::new(FaultKind::Broken, format!("the question {} has no row", card.message.id)))?;
        card.answer = answers.iter().find(|a| Some(&a.message.id) == stands.0.answer()).cloned().map(Box::new);
        card.question = Some(stands.clone());
    }
    Ok(Messages { items, records, names })
}

/// R24, the user's alone: for each of these messages that is a notice of a delivery that did
/// not get through (`delivery_failed`, whose record names the thing), what that delivery says
/// and what it was, by message id; nothing for anyone else. One read of the rows.
fn failures(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, messages: &[Message]) -> Result<BTreeMap<String, Failed>, Error> {
    let notices: Vec<(&Message, ThingId)> = messages
        .iter()
        .filter_map(|m| m.record.as_ref().filter(|r| RecordKind::of(&r.kind) == Some(RecordKind::DeliveryFailed)).map(|r| (m, r)))
        .map(|(m, r)| ThingId::parse(&r.id).map(|t| (m, t)).map_err(|_| Fault::new(FaultKind::Broken, format!("message {}: the record it shows is named {:?}", m.id, r.id))))
        .collect::<Result<_, Fault>>()?;
    if notices.is_empty() {
        return Ok(BTreeMap::new());
    }
    match authorize(&c.principal(view)?, Action::ReadReceipt, &Target::none()) {
        Ok(_) => {}
        Err(Error::NotAllowed(_)) => return Ok(BTreeMap::new()),
        Err(e) => return Err(e),
    }
    let things: Vec<ThingId> = notices.iter().map(|(_, t)| t.clone()).collect();
    let rows: BTreeMap<ThingId, delivery::Timed> = delivery::of_things(b, view, &things)?.into_iter().map(|t| (t.row.thing.clone(), t)).collect();
    let mut ids: Vec<AgentId> = rows.values().map(|t| t.row.agent.clone()).collect();
    ids.sort();
    ids.dedup();
    let agents: BTreeMap<AgentId, Agent> = agents::agents_in(b, view, &ids)?.into_iter().map(|a| (a.id.clone(), a)).collect();
    let mut out = BTreeMap::new();
    for (m, thing) in notices {
        let t = rows.get(&thing).ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {} is the notice of {thing}, which has no delivery", m.id)))?;
        let agent = agents.get(&t.row.agent).ok_or_else(|| Fault::new(FaultKind::Broken, format!("agent {} of the delivery of {thing} is not here", t.row.agent)))?;
        let card = match t.row.kind {
            delivery::Kind::Answer => Some(inputs::card_of(b, view, &thing)?),
            delivery::Kind::Message | delivery::Kind::Stop | delivery::Kind::Close => None,
        };
        out.insert(m.id.to_string(), Failed { said: said::said(t, None, agent, away(b, view, agent)?, false, false)?, card });
    }
    Ok(out)
}

/// R24, the user's alone: what each of these messages that has a delivery says (page.md
/// section 9), by message id; nothing for anyone else. One read of the rows, and per agent
/// they name its row; per agent of a waiting message, its line (page.md 19 item 6). Each of
/// `messages` with whether it is the user's own and whether its take-back was asked.
fn deliveries<'m>(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, messages: impl Iterator<Item = (&'m MessageId, bool, bool)>) -> Result<BTreeMap<String, said::Said>, Error> {
    let p = c.principal(view)?;
    match authorize(&p, Action::ReadReceipt, &Target::none()) {
        Ok(_) => {}
        Err(Error::NotAllowed(_)) => return Ok(BTreeMap::new()),
        Err(e) => return Err(e),
    }
    // A message's id is its thing's (delivery.md section 4).
    let by_id: BTreeMap<&str, (bool, bool)> = messages.map(|(m, own, void)| (m.as_str(), (own, void))).collect();
    let things = by_id
        .keys()
        .map(|m| ThingId::parse(m).map_err(|_| Fault::new(FaultKind::Broken, format!("message {m} is no thing id"))))
        .collect::<Result<Vec<_>, Fault>>()?;
    let rows = delivery::of_things(b, view, &things)?;
    let mut ids: Vec<AgentId> = rows.iter().map(|t| t.row.agent.clone()).collect();
    ids.sort();
    ids.dedup();
    let agents: BTreeMap<AgentId, Agent> = agents::agents_in(b, view, &ids)?.into_iter().map(|a| (a.id.clone(), a)).collect();
    let mut waiting: Vec<&AgentId> = rows.iter().filter(|t| delivery::Line::has_place(&t.row)).map(|t| &t.row.agent).collect();
    waiting.sort();
    waiting.dedup();
    let lines = waiting.into_iter().map(|id| Ok((id.clone(), delivery::line(b, view, id)?))).collect::<Result<BTreeMap<_, _>, Fault>>()?;
    let mut out = BTreeMap::new();
    for t in &rows {
        let thing = t.row.thing.as_str();
        let (own, void) = *by_id.get(thing).ok_or_else(|| Fault::new(FaultKind::Broken, format!("the delivery of {thing} was read for no message asked")))?;
        let agent = agents.get(&t.row.agent).ok_or_else(|| Fault::new(FaultKind::Broken, format!("agent {} of the delivery of {thing} is not here", t.row.agent)))?;
        let place = lines.get(&t.row.agent).and_then(|l| l.place(&t.row.thing));
        out.insert(thing.to_string(), said::said(t, place, agent, away(b, view, agent)?, own, void)?);
    }
    Ok(out)
}
