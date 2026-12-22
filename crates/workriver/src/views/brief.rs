//! R18. Resolve the caller and all the parts of its brief in the supplied view.
use std::collections::BTreeSet;
use workriver_chat::{self as chat, Channel, Chat, Message, Place};
use workriver_unit::{Fault, FaultKind};

use super::{MachineParts, View, machines, needs};
use crate::access::{self, Action, Caller, Error, Target, Who, Why, authorize};
use crate::agents::{self, Agent};
use crate::delivery;
use crate::ids::MessageId;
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
    pub waiting: Vec<(Message, Option<chat::Role>)>,
    pub more_waiting: usize,
    pub recent: Vec<(Message, Option<chat::Role>)>,
}

pub fn manager(b: &Sqlite, v: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>) -> Result<Manager, Error> {
    let p = c.principal(v)?;
    authorize(&p, Action::ReadBrief, &p.agent().cloned().map_or_else(Target::none, Target::agent))?;
    let Some(me) = p.agent().filter(|_| p.who() == Who::Manager) else {
        return Err(Error::NotAllowed(Why::new("brief.manager_only",
            format!("only a manager has a brief yet; you are a {}", p.who()))));
    };
    let id = &me.project;
    let agent = agents::show_agent(b, v, c, &me.id)?;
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

    // R18 grants only the caller's unfinished message deliveries. R14 reads the messages.
    let scope = access::chat::scope(&p)?;
    let mut rows = delivery::waiting(b, v, &me.id)?.into_iter().filter(|t| t.row.kind == delivery::Kind::Message);
    let ids = rows.by_ref().take(ROWS).map(|t| MessageId::parse(t.row.thing.as_str())
        .map_err(|_| Fault::new(FaultKind::Broken, "a message delivery has no message id"))).collect::<Result<Vec<_>, _>>()?;
    let more_waiting = rows.count();
    let waiting = chat.beginnings(v, &scope, &ids)?;
    if waiting.len() != ids.len() {
        return Err(Fault::new(FaultKind::Broken, "a waiting message could not be read").into());
    }
    let recent = chat.read(v, &scope, Place::main(Channel::Project(id.clone())), None, 10)?.messages;
    let with_role = |m: Message| -> Result<_, Fault> {
        let role = match &m.author {
            chat::Author::Agent(id) => Some(agents::agent(b, v, id)?
                .ok_or_else(|| Fault::new(FaultKind::Broken, "a message author is missing"))?.role()),
            _ => None,
        };
        Ok((m, role))
    };
    let waiting = waiting.into_iter().map(with_role).collect::<Result<_, _>>()?;
    let recent = recent.into_iter().map(with_role).collect::<Result<_, _>>()?;
    Ok(Manager { agent, project, repositories, intents, merges, todos, gates, approvals, machines, waiting, more_waiting, recent })
}
