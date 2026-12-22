//! R18. Resolve the caller and all the parts of its brief in the supplied view.
use std::collections::{BTreeSet, HashMap};
use workriver_chat::{self as chat, Channel, Chat, Message, Place};
use workriver_unit::{Fault, FaultKind};

use super::{MachineParts, View, machines, needs};
use crate::access::{self, Action, Caller, Error, Target, Who, Why, authorize};
use crate::agents::{self, Agent};
use crate::delivery;
use crate::ids::{MessageId, IntentId, TaskId};
use crate::inputs::Approval;
use crate::merges::{self, MergeView};
use crate::projects::{self, ProjectView, Repository, Todo};
use crate::store::Sqlite;
use crate::work::{self, Intent, Task};

pub const ROWS: usize = 30;

pub struct Manager {
    pub agent: Agent,
    pub project: ProjectView,
    pub repositories: Vec<Repository>,
    pub intents: Vec<Intent>,
    pub merges: Vec<MergeView>,
    pub todos: Vec<Todo>,
    pub gates: Vec<Task>,
    pub approvals: Vec<Approval>,
    pub machines: Vec<MachineParts>,
    pub messages: Messages,
}

pub type Post = (Message, Option<chat::Role>);
pub struct Messages {
    pub waiting: Vec<Post>,
    pub more_waiting: usize,
    pub recent: Vec<Post>,
}

pub enum Brief {
    Manager(Manager),
    Lead(Lead),
    Worker(Worker),
    Handoff(String),
}

pub struct Lead {
    pub agent: Agent,
    pub project: String,
    pub intent: Intent,
    pub source: Option<String>,
    pub team: work::Team,
    pub repositories: Vec<Repository>,
    pub harnesses: Vec<agents::Harness>,
    pub lines: Vec<work::Line>,
    pub tasks: Vec<Task>,
    pub previews: HashMap<MessageId, Message>,
    pub findings: Vec<work::Finding>,
    pub gates: Vec<Task>,
    pub approvals: Vec<Approval>,
    pub merges: Vec<MergeView>,
    pub agents: Vec<Agent>,
    pub messages: Messages,
    pub notes: Vec<work::Note>,
}

pub struct Worker {
    pub agent: Agent,
    pub intent: IntentId,
    pub tasks: Vec<Task>,
    pub dependencies: Vec<(TaskId, TaskId, Message)>,
    pub more_dependencies: usize,
    pub messages: Messages,
}

fn missing() -> Fault { Fault::new(FaultKind::Broken, "a record for the brief is missing") }

pub fn read(b: &Sqlite, v: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, handoff: bool) -> Result<Brief, Error> {
    let p = c.principal(v)?;
    authorize(&p, Action::ReadBrief, &p.agent().cloned().map_or_else(Target::none, Target::agent))?;
    let me = p.agent().ok_or_else(missing)?;
    let no_handoff = || Error::NotAllowed(Why::new("brief.no_handoff", "no source handoff is available to you"));
    if handoff && p.who() != Who::Teamlead { return Err(no_handoff()) }
    let agent = agents::agent(b,v,&me.id)?.ok_or_else(missing)?;
    let scope = access::chat::scope(&p)?;
    let id = &me.project;
    if let Some(i) = p.intent() {
        let channel = Channel::Intent(i.clone());
        if p.who() == Who::Teamlead {
            let intent = work::show_intent(b,v,c,i)?;
            // Only the handoff named by the source team. Never use this read scope for R14.
            let mut source = None;
            if let Some(old) = intent.supersedes.as_ref().or(intent.split_from.as_ref()) {
                let from = work::show_intent(b,v,c,old)?;
                if let Some(machine) = from.machine
                    && let Some(m) = work::team(b,v,old,&machine)?.and_then(|t| t.handoff) {
                    let read = chat::Places::Thread { intent: old.clone(), root: m.clone() };
                    source = Some(chat.full(v,&chat::Scope { read, ..scope.clone() },m)?.text);
                }
            }
            if handoff { return source.map(Brief::Handoff).ok_or_else(no_handoff) }
            let team = work::show_team(b,v,c,i)?.ok_or_else(missing)?;
            let project = projects::project(b,v,id)?.ok_or_else(missing)?.title;
            let repositories = projects::repositories(b,v,c,id)?;
            let harnesses = agents::harnesses(b,v,c,&team.machine)?;
            let lines = work::lines(b,v,c,i)?;
            let rows = work::tasks(b,v,c,i)?;
            let (findings,notes) = work::for_lead(b,v,i,&me.id,&rows)?;
            let tasks: Vec<_> = rows.into_iter().map(|r| r.task).collect();
            let gates = tasks.iter().filter(|t| t.state == work::TaskState::Waiting).cloned().collect();
            let ids: Vec<_> = lines.iter().take(ROWS).filter_map(|l| l.handoff.clone())
                .chain(tasks.iter().take(ROWS).filter_map(|t| t.delivery.clone())).collect();
            let previews: HashMap<_,_> = chat.beginnings(v,&scope,&ids)?.into_iter().map(|m| (m.id.clone(),m)).collect();
            if previews.len() != ids.len() { return Err(missing().into()) }
            let merges = merges::of_intent(b,v,c,i)?;
            let mut agents = agents::list_agents(b,v,c,id,Some(i),false)?;
            agents.extend(agents::list_agents(b,v,c,id,Some(i),true)?);
            agents.retain(|a| a.id != me.id);
            let mut approvals = Vec::new();
            for (pending,a) in needs::waiting(b,v,&BTreeSet::from([id.clone()]))? {
                if a.intent() == Some(i) {
                    authorize(&p, Action::ReadApproval, &Target::agent(agents::reference(&a)))?;
                    approvals.push(pending.approval);
                }
            }
            let recent = chat.read(v,&scope,Place::main(channel),None,10)?.messages;
            let messages = messages(b,v,chat,Some(me),&scope,recent)?;
            return Ok(Brief::Lead(Lead { agent,project,intent,source,team,repositories,harnesses,lines,tasks,previews,
                findings,gates,approvals,merges,agents,messages,notes }));
        }

        // R8 already restricts the blind reader to its one task, even after delivery.
        let rows = work::tasks(b,v,c,i)?;
        let blind = p.blind().is_some();
        let mut links = Vec::new();
        if !blind {
            let prior: HashMap<_,_> = rows.iter().filter_map(|r| r.task.delivery.as_ref()
                .map(|m| (&r.task.id,(r.task.no,m)))).collect();
            for r in rows.iter().filter(|r| mine(&r.task,&me.id)).take(ROWS) {
                let mut deps: Vec<_> = r.after.iter().filter_map(|a| prior.get(a).map(|(n,m)| (*n,a,*m))).collect();
                deps.sort_by_key(|d| d.0);
                links.extend(deps.into_iter().map(|(_,a,m)| (r.task.id.clone(),a.clone(),m.clone())));
            }
        }
        let more_dependencies = links.len().saturating_sub(ROWS);
        links.truncate(ROWS);
        let ids: Vec<_> = links.iter().map(|d| d.2.clone()).collect();
        let texts = chat.whole(v,&scope,&ids)?;
        if texts.len() != ids.len() { return Err(missing().into()) }
        let dependencies = links.into_iter().zip(texts).map(|((task,after,_),m)| (task,after,m)).collect();
        let tasks: Vec<_> = rows.into_iter().map(|r| r.task).filter(|t| blind || mine(t,&me.id)).collect();
        let roots: Vec<_> = tasks.iter().take(ROWS).map(|t| t.thread_root.clone()).collect();
        let recent = chat.threads(v,&scope,channel,&roots,10)?;
        let messages = messages(b,v,chat,(!blind).then_some(me),&scope,recent)?;
        return Ok(Brief::Worker(Worker { agent,intent:i.clone(),tasks,dependencies,more_dependencies,messages }));
    }
    let project = projects::show_project(b, v, c, id)?;
    let repositories = projects::repositories(b, v, c, id)?;
    let intents = work::intents_of(b, v, c, id, Some(work::Phase::UnderWay))?;
    let mut merges = Vec::new();
    for i in &intents {
        merges.extend(merges::of_intent(b, v, c, &i.id)?);
    }
    let todos = projects::open_todos(b, v, c, id)?.items;
    let machines = machines(b, v, c)?;

    // Share the page's selection of pending records, never its user-only view.
    let own = BTreeSet::from([id.clone()]);
    let mut gates = Vec::new();
    for g in work::waiting_gates(b, v, &own)? {
        authorize(&p, Action::ReadTasks, &Target::intent(id, &g.task.intent))?;
        gates.push(g.task);
    }
    let mut approvals = Vec::new();
    for (pending, a) in needs::waiting(b, v, &own)? {
        authorize(&p, Action::ReadApproval, &Target::agent(agents::reference(&a)))?;
        approvals.push(pending.approval);
    }

    let recent = chat.read(v, &scope, Place::main(Channel::Project(id.clone())), None, 10)?.messages;
    let messages = messages(b,v,chat,Some(me),&scope,recent)?;
    Ok(Brief::Manager(Manager { agent, project, repositories, intents, merges, todos, gates, approvals, machines, messages }))
}

fn mine(t: &Task, id: &crate::ids::AgentId) -> bool {
    t.agent.as_ref() == Some(id) && matches!(t.state,work::TaskState::Todo|work::TaskState::Doing)
}

fn messages(b: &Sqlite, v: &View<'_>, chat: &Chat<Sqlite>, me: Option<&access::AgentRef>, scope: &chat::Scope, recent: Vec<Message>) -> Result<Messages,Error> {
    let rows = match me {
        Some(a) => delivery::waiting(b,v,&a.id)?,
        None => Vec::new(),
    };
    let mut rows = rows.into_iter().filter(|t| t.row.kind == delivery::Kind::Message);
    let ids = rows.by_ref().take(ROWS).map(|t| MessageId::parse(t.row.thing.as_str()).map_err(|_| missing())).collect::<Result<Vec<_>, _>>()?;
    let more_waiting = rows.count();
    let waiting = chat.beginnings(v,scope,&ids)?;
    if waiting.len() != ids.len() { return Err(missing().into()) }
    let authors: Vec<_> = waiting.iter().chain(&recent).filter_map(|m| match &m.author {
        chat::Author::Agent(id) => Some(id.clone()), _ => None,
    }).collect();
    let roles: HashMap<_,_> = agents::agents_in(b,v,&authors)?.into_iter().map(|a| (a.id.clone(),a.role())).collect();
    let with_role = |m: Message| -> Result<_, Fault> {
        let role = match &m.author {
            chat::Author::Agent(id) => Some(*roles.get(id).ok_or_else(missing)?),
            _ => None,
        };
        Ok((m,role))
    };
    let waiting = waiting.into_iter().map(with_role).collect::<Result<_, _>>()?;
    let recent = recent.into_iter().map(with_role).collect::<Result<_, _>>()?;
    Ok(Messages { waiting, more_waiting, recent })
}
