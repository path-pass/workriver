//! R18. Resolve the caller and all the parts of its brief in the supplied view.
use std::collections::{BTreeSet, HashMap};
use workriver_chat::{self as chat, Channel, Chat, Message, Place};
use workriver_unit::{Fault, FaultKind};

use super::{MachineParts, View, machines, needs};
use crate::access::{self, Action, Caller, Error, Target, Who, Why, authorize};
use crate::agents::{self, Agent};
use crate::delivery;
use crate::files;
use crate::ids::{AgentId, MessageId, IntentId, ProjectId};
use crate::inputs::{Approval, Asked, question};
use crate::merges::{self, MergeView};
use crate::projects::{self, BriefRules, MergeYes, ProjectView, Repository, RepositoryState, Schedule, Todo};
use crate::store::Sqlite;
use crate::work::{self, Intent, Task};

pub const ROWS: usize = 30;

pub struct Manager {
    pub agent: Agent,
    pub rules: Vec<BriefRules>,
    pub project: ProjectView,
    pub repositories: Vec<Repository>,
    pub intents: Vec<Intent>,
    pub merges: Vec<MergeView>,
    pub todos: Vec<Todo>,
    /// The active, the paused, then the suggestions that wait.
    pub schedules: Vec<Schedule>,
    pub gates: Vec<Task>,
    pub approvals: Vec<Approval>,
    pub questions: Vec<Asking>,
    pub machines: Vec<MachineParts>,
    pub messages: Messages,
}

/// A question of the agent's own that waits for the user.
pub type Asking = (question::Row, Message, Asked);

/// A message, its head and how many files it has.
pub type Post = (Message, String, usize);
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
    pub rules: Vec<BriefRules>,
    pub project: String,
    pub merge_yes: MergeYes,
    pub intent: Intent,
    pub source: Option<String>,
    pub team: work::Team,
    pub repositories: Vec<Repository>,
    pub harnesses: Vec<agents::Harness>,
    pub lines: Vec<work::Line>,
    pub tasks: Vec<Task>,
    pub previews: HashMap<MessageId, (Message, usize)>,
    pub findings: Vec<work::Finding>,
    pub gates: Vec<Task>,
    pub approvals: Vec<Approval>,
    pub questions: Vec<Asking>,
    pub merges: Vec<MergeView>,
    pub agents: Vec<Agent>,
    pub messages: Messages,
    pub notes: Vec<work::Note>,
}

pub struct Worker {
    pub agent: Agent,
    pub rules: Vec<BriefRules>,
    pub intent: IntentId,
    pub tasks: Vec<Task>,
    pub project: Option<ProjectId>,
    /// None for a blind worker, as `waiting`.
    pub questions: Option<Vec<Asking>>,
    pub waiting: Option<Vec<Post>>,
    pub more_waiting: usize,
    pub recent: Vec<Post>,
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
    let blind = p.blind().is_some();
    let rules = projects::brief_rules(b,v,&p)?;
    let questions = || needs::cards(v,chat,&scope,question::waiting(b,v,Some(&me.id))?);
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
            let projects::Project { title: project, merge_yes, .. } = projects::project(b,v,id)?.ok_or_else(missing)?;
            // Those a line can be added in: what `--repository` is taken from.
            let mut repositories = projects::repositories(b,v,c,id)?;
            repositories.retain(|r| r.state == RepositoryState::Active);
            let harnesses = agents::harnesses(b,v,c,&team.machine)?;
            let lines = work::lines(b,v,c,i)?;
            let rows = work::tasks(b,v,c,i)?;
            let (findings,notes) = work::for_lead(b,v,i,&me.id,&rows)?;
            let tasks: Vec<_> = rows.into_iter().map(|r| r.task).collect();
            let gates = tasks.iter().filter(|t| t.state == work::TaskState::Waiting).cloned().collect();
            let ids: Vec<_> = lines.iter().take(ROWS).filter_map(|l| l.handoff.clone())
                .chain(tasks.iter().take(ROWS).filter_map(|t| t.delivery.clone())).collect();
            let files = files::of_messages(b,v,&ids)?;
            let previews: HashMap<_,_> = chat.beginnings(v,&scope,&ids)?.into_iter().map(|m| { let n = files.get(&m.id).map_or(0,Vec::len); (m.id.clone(),(m,n)) }).collect();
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
            let messages = messages(b, v, chat, &me.id, blind, &scope, recent)?;
            return Ok(Brief::Lead(Lead { agent,rules,project,merge_yes,intent,source,team,repositories,harnesses,lines,tasks,previews,
                findings,gates,approvals,questions:questions()?,merges,agents,messages,notes }));
        }

        // R8 already restricts the blind reader to its one task, even after delivery.
        let rows = work::tasks(b,v,c,i)?;
        let tasks: Vec<_> = rows.into_iter().map(|r| r.task).filter(|t| blind || mine(t,&me.id)).collect();
        let roots: Vec<_> = tasks.iter().take(ROWS).map(|t| t.thread_root.clone()).collect();
        let recent = chat.threads(v,&scope,channel,&roots,10)?;
        let Messages { waiting, more_waiting, recent } = messages(b, v, chat, &me.id, blind, &scope, recent)?;
        let (project, questions, waiting) = if blind { (None, None, None) } else { (Some(id.clone()), Some(questions()?), Some(waiting)) };
        return Ok(Brief::Worker(Worker {
            agent, rules, intent: i.clone(), tasks, project, questions, waiting, more_waiting, recent,
        }));
    }
    let project = projects::show_project(b, v, c, id)?;
    let repositories = projects::repositories(b, v, c, id)?;
    let intents = work::intents_of(b, v, c, id, Some(work::Phase::UnderWay))?;
    let mut merges = Vec::new();
    for i in &intents {
        merges.extend(merges::of_intent(b, v, c, &i.id)?);
    }
    let todos = projects::open_todos(b, v, c, id)?.items;
    let schedules = projects::brief_schedules(b, v, &p)?;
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
    let messages = messages(b, v, chat, &me.id, blind, &scope, recent)?;
    Ok(Brief::Manager(Manager { agent, rules, project, repositories, intents, merges, todos, schedules, gates, approvals, questions: questions()?, machines, messages }))
}

fn mine(t: &Task, id: &AgentId) -> bool {
    t.agent.as_ref() == Some(id) && matches!(t.state,work::TaskState::Todo|work::TaskState::Doing)
}

fn messages(b: &Sqlite, v: &View<'_>, chat: &Chat<Sqlite>, me: &AgentId, blind: bool, scope: &chat::Scope, recent: Vec<Message>) -> Result<Messages,Error> {
    let rows = if blind { Vec::new() } else { delivery::waiting(b, v, me)? };
    let mut rows = rows.into_iter().filter(|t| t.row.kind == delivery::Kind::Message);
    let ids = rows.by_ref().take(ROWS).map(|t| MessageId::parse(t.row.thing.as_str()).map_err(|_| missing())).collect::<Result<Vec<_>, _>>()?;
    let more_waiting = rows.count();
    let waiting = chat.beginnings(v,scope,&ids)?;
    if waiting.len() != ids.len() { return Err(missing().into()) }
    let head = super::heads(b, v, waiting.iter().chain(&recent), blind)?;
    let files = files::of_messages(b, v, &waiting.iter().chain(&recent).map(|m| m.id.clone()).collect::<Vec<_>>())?;
    let with_head = |m: Message| head.of(&m).map(|h| { let n = files.get(&m.id).map_or(0, Vec::len); (m,h,n) });
    let waiting = waiting.into_iter().map(with_head).collect::<Result<_, _>>()?;
    let recent = recent.into_iter().map(with_head).collect::<Result<_, _>>()?;
    Ok(Messages { waiting, more_waiting, recent })
}
