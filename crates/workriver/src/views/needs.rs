//! What waits for the user (page.md 7.2, 4; the user's alone, R1): "needs you" and the left
//! column's numbers, from the owners' reads in one view.
//!
//! The kinds built here: a gate waiting (`work`), an approval pending and a question that waits
//! (`inputs`), a change of the rules suggested (`projects`), an unread
//! message to the user (chat, A3a), a sign-in expired (`agents`), a quota used up while messages
//! wait for it (`agents`, `delivery`), a machine cut off for two minutes while work waits for it
//! (`projects`, `agents`), a task its agent stopped on and an
//! intent whose teamlead does not run, a manager not started again ([`halted`]): never stored, worked out at each read; and a
//! review whose findings are the user's to decide ([`ToDecide`]).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use workriver_chat::{Channel, Chat, MOST_PER_PAGE, Message, Scope, UnreadAt, Within};
use crate::store::Sqlite;
use workriver_unit::{Backend, Fault, FaultKind};

use super::Messages;
use super::halted::{self, Halted};
use crate::access::{self, Action, Caller, Error, Target, authorize};
use crate::agents::{self, Agent, AgentState};
use crate::delivery;
use crate::ids::{AgentId, FindingId, IntentId, MachineId, MessageId, ProjectId, TaskId};
use crate::inputs::{self, Asked, question};
use crate::projects;
use crate::work::{self, Decider, FindingState, Intent, Level, Line, Phase, Task};

type View<'v> = <Sqlite as Backend>::View<'v>;

/// A gate waiting for the user: its task, its page name, its intent, its line, since when.
pub struct Gate {
    pub task: Task,
    pub name: String,
    pub project: ProjectId,
    pub line: Line,
    pub since: String,
    /// Its card's message (page.md 7.2: the row opens it where it is).
    pub card: MessageId,
}

/// An approval pending (page.md 7.2): the request (R10) without its answers, which the row
/// does not draw (its card does), its agent's name, the task its agent is doing with its page
/// name (none for a manager, or an agent doing none), its project and its intent (none for a
/// manager's), since when; and whether an answer to it is on its way, from whichever window.
pub struct Pending {
    pub request: inputs::Approval,
    pub answering: bool,
    pub agent: String,
    pub task: Option<(TaskId, String)>,
    pub project: ProjectId,
    pub intent: Option<IntentId>,
    pub since: String,
}

/// A question that waits (page.md 7.2): how it stands, its agent, the title of the intent its card
/// is in, the task that agent is doing with its page name, the first thing its card asks and how
/// many more, since when.
pub struct Asking {
    pub row: question::Row,
    pub agent: Agent,
    pub intent_title: Option<String>,
    pub task: Option<(TaskId, String)>,
    pub title: String,
    pub more: u32,
    pub since: String,
}

/// One row per machine and harness while an agent there, not closed, cannot use its harness for
/// one reason: since when (the earliest), how many agents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unusable {
    pub machine: MachineId,
    pub harness: String,
    pub since: SystemTime,
    pub agents: u32,
}

/// How long a machine is cut off before the user is told.
const CUT_OFF_FOR: Duration = Duration::from_secs(120);

/// A machine cut off for [`CUT_OFF_FOR`] or longer: since when, and how much work waits for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CutOff {
    pub machine: MachineId,
    pub name: String,
    pub since: SystemTime,
    pub agents: u32,
}

/// A review with open findings that are the user's to decide: the intent says so, or its
/// teamlead does not run.
pub struct ToDecide {
    pub task: Task,
    pub name: String,
    pub project: ProjectId,
    /// How many are open of each level, P1 first.
    pub open: [u32; 3],
    /// How many of them their reviewer suggests a decision for.
    pub suggested: u32,
    /// The first of the highest level: what the row opens.
    pub finding: FindingId,
    /// Since its delivery.
    pub since: String,
}

/// The reviews to decide in the open projects (`open`), the highest finding first, then the
/// oldest. `undecided`: the intents whose teamlead does not run ([`Halted::undecided`]).
fn to_decide(b: &Sqlite, view: &View<'_>, open: &BTreeSet<ProjectId>, undecided: &BTreeSet<IntentId>) -> Result<Vec<ToDecide>, Error> {
    let intents: BTreeMap<IntentId, Intent> = work::delegated_in(b, view, open)?
        .into_iter()
        .filter(|i| i.findings == Decider::User || undecided.contains(&i.id))
        .map(|i| (i.id.clone(), i))
        .collect();
    let mut by: BTreeMap<TaskId, Vec<work::Finding>> = BTreeMap::new();
    for f in work::findings_in(b, view, &intents.keys().cloned().collect::<Vec<_>>(), &[FindingState::Open])? {
        by.entry(f.task.clone()).or_default().push(f);
    }
    let mut out = Vec::new();
    for task in work::tasks_in(b, view, &by.keys().cloned().collect::<Vec<_>>())? {
        let found = &by[&task.id];
        let open = [Level::P1, Level::P2, Level::P3].map(|l| found.iter().filter(|f| f.level == l).count() as u32);
        let Some(first) = found.iter().min_by_key(|f| (f.level as u8, f.no)) else { continue };
        let since = task.times.delivered.clone().ok_or_else(|| Fault::new(FaultKind::Broken, format!("task {} has findings and was not delivered", task.id)))?;
        let i = &intents[&task.intent];
        out.push(ToDecide { name: super::names::task_name(i.no, task.no), project: i.project.clone(), open, suggested: found.iter().filter(|f| f.suggestion.is_some()).count() as u32, finding: first.id.clone(), since, task });
    }
    out.sort_by_key(|r| (r.open.iter().position(|n| *n > 0), r.since.clone(), r.task.id.clone()));
    Ok(out)
}

/// "Needs you": gates, approvals, sign-ins and quotas whole, oldest first; the unread messages' first page and
/// where the next starts, a position of the `unread` list over every place (page.md 21.2
/// rule 4).
pub struct Needs {
    /// The same open projects that scope the unread list, including its later pages.
    pub project_titles: BTreeMap<String, String>,
    pub gates: Vec<Gate>,
    pub approvals: Vec<Pending>,
    pub questions: Vec<Asking>,
    /// The changes of the projects' rules that are suggested (W2c).
    pub rules: Vec<projects::Rules>,
    pub halted: Halted,
    pub findings: Vec<ToDecide>,
    pub messages: Messages,
    pub next: Option<UnreadAt>,
    pub sign_in: Vec<Unusable>,
    pub quota: Vec<Unusable>,
    pub cut_off: Vec<CutOff>,
}

/// The user alone reads what waits for the user (R1).
fn the_user(view: &View<'_>, c: &Caller<'_, Sqlite>) -> Result<Scope, Error> {
    let p = c.principal(view)?;
    authorize(&p, Action::ReadSidebar, &Target::none())?;
    access::chat::scope(&p)
}

/// The projects whose things wait for the user: the open ones. What waits in an archived
/// project is in no row and no number (decided by the user 2026-12-09); archiving is not
/// refused for it.
pub fn open(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>) -> Result<BTreeSet<ProjectId>, Error> {
    Ok(projects::open_projects(b, view, c)?.into_iter().map(|p| p.id).collect())
}

/// The intents of `ids`, by id: a fault when one is not here, since what names it is.
fn intents_of(b: &Sqlite, view: &View<'_>, mut ids: Vec<IntentId>) -> Result<BTreeMap<IntentId, Intent>, Error> {
    ids.sort();
    ids.dedup();
    let got: BTreeMap<IntentId, Intent> = work::intents_in(b, view, &ids)?.into_iter().map(|i| (i.id.clone(), i)).collect();
    match ids.iter().find(|i| !got.contains_key(*i)) {
        Some(i) => Err(Fault::new(FaultKind::Broken, format!("intent {i} is named and not here")).into()),
        None => Ok(got),
    }
}

/// The sign-in rows: every machine's agents not closed whose reason is `sign_in`, by machine
/// and harness, earliest first.
fn sign_ins(b: &Sqlite, view: &View<'_>) -> Result<Vec<Unusable>, Error> {
    grouped(agents::unusable_for(b, view, agents::SIGN_IN)?)
}

/// The quota rows: as the sign-in rows, of the agents a message waits for. A sidecar asks its
/// harness, or tries, only while one waits (delivery.md 5): with none the fact stays after the
/// quota is back, and nobody waits for it. The message it is tried with counts as waiting.
/// One whose process ended has no sidecar to ask: its row is that of what stopped (`halted`).
fn quotas(b: &Sqlite, view: &View<'_>) -> Result<Vec<Unusable>, Error> {
    let mut out = agents::unusable_for(b, view, agents::QUOTA)?;
    out.retain(|a| a.state != AgentState::Stopped);
    let waits = delivery::message_waits(b, view, &out.iter().map(|a| a.id.clone()).collect::<Vec<_>>())?;
    grouped(out.into_iter().filter(|a| waits.contains(&a.id)).collect())
}

/// One machine's sign-in rows: a write's receipt of that machine, which reads only its own.
pub fn sign_ins_on(b: &Sqlite, view: &View<'_>, machine: &MachineId) -> Result<Vec<Unusable>, Error> {
    grouped(agents::unusable_on(b, view, machine)?.into_iter().filter(|a| a.unusable_reason.as_deref() == Some(agents::SIGN_IN)).collect())
}

/// Every machine's sign-in rows, by machine and harness, in one read: the machines' list
/// shows each machine its own. The user's alone, as "needs you" is (permissions.md R3).
pub fn sign_ins_by_machine(b: &Sqlite, view: &View<'_>) -> Result<BTreeMap<String, Vec<Unusable>>, Error> {
    let mut by: BTreeMap<String, Vec<Unusable>> = BTreeMap::new();
    for r in sign_ins(b, view)? {
        by.entry(r.machine.as_str().to_string()).or_default().push(r);
    }
    Ok(by)
}

/// Agents whose harness cannot be used, as one row per machine and harness: since the earliest,
/// how many; earliest first.
fn grouped(agents: Vec<Agent>) -> Result<Vec<Unusable>, Error> {
    let mut rows: BTreeMap<(String, String), Unusable> = BTreeMap::new();
    for a in agents {
        let (machine, harness, since) = unusable(&a)?;
        let row = rows.entry((machine.as_str().to_string(), harness.clone())).or_insert(Unusable { machine, harness, since, agents: 0 });
        row.since = row.since.min(since);
        row.agents += 1;
    }
    let mut out: Vec<Unusable> = rows.into_values().collect();
    out.sort_by_key(|r| r.since);
    Ok(out)
}

/// An agent's machine, harness and since when it cannot use it: a row that carries the reason
/// was started, so it has all three (data.md 6.1).
fn unusable(a: &Agent) -> Result<(MachineId, String, SystemTime), Fault> {
    let broken = |what: &str| Fault::new(FaultKind::Broken, format!("agent {} cannot use its harness and has no {what}", a.id));
    Ok((a.machine.clone().ok_or_else(|| broken("machine"))?, a.start.as_ref().ok_or_else(|| broken("start"))?.harness.clone(), a.unusable_since.ok_or_else(|| broken("time"))?))
}

/// The machines cut off long enough at `now` with work waiting for them, the longest first. In
/// no project: a machine serves them all.
fn cut_off(b: &Sqlite, view: &View<'_>, now: SystemTime) -> Result<Vec<CutOff>, Error> {
    let mut out = Vec::new();
    for m in projects::all_machines(b, view)? {
        let Some(since) = m.cut_off().filter(|since| *since + CUT_OFF_FOR <= now) else { continue };
        let agents = agents::waiting_on(b, view, &m.id)?;
        if agents > 0 { out.push(CutOff { machine: m.id, name: m.name, since, agents }); }
    }
    out.sort_by_key(|c| c.since);
    Ok(out)
}

/// When each machine cut off now has been so for [`CUT_OFF_FOR`]: the moments [`cut_off`]
/// changes with no write, and those of [`halted::fall_due`], for the change stream. Work is
/// not asked: a write that changes it is told of by its own notice.
pub fn fall_due(b: &Sqlite, view: &View<'_>) -> Result<Vec<SystemTime>, Fault> {
    let mut due = halted::fall_due(b, view)?;
    due.extend(projects::all_machines(b, view)?.iter().filter_map(projects::Machine::cut_off).map(|since| since + CUT_OFF_FOR));
    Ok(due)
}

/// `needs` (page.md 7.2, 14.1): the user's.
pub fn needs(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, limit: u32) -> Result<Needs, Error> {
    let scope = the_user(view, c)?;
    let projects = projects::open_projects(b, view, c)?;
    let open = projects.iter().map(|p| p.id.clone()).collect();
    let project_titles = projects.into_iter().map(|p| (p.id.to_string(), p.title)).collect();
    let waiting = work::waiting_gates(b, view, &open)?;
    let intents = intents_of(b, view, waiting.iter().map(|g| g.task.intent.clone()).collect())?;
    // The gates' lines, read together by their distinct ids.
    let mut ids: Vec<_> = waiting.iter().map(|g| g.task.line.clone()).collect();
    ids.sort();
    ids.dedup();
    let lines: BTreeMap<_, Line> = work::lines_in(b, view, &ids)?.into_iter().map(|l| (l.id.clone(), l)).collect();
    let mut gates = Vec::new();
    for g in waiting {
        let intent = &intents[&g.task.intent];
        let l = &g.task.line;
        let line = lines.get(l).cloned().ok_or_else(|| Fault::new(FaultKind::Broken, format!("gate {} names line {l}, which is not here", g.task.id)))?;
        gates.push(Gate { name: super::names::task_name(intent.no, g.task.no), project: intent.project.clone(), line, since: g.since, card: g.card, task: g.task });
    }
    let now = crate::ids::machine_now();
    let approvals = approvals(b, view, &open)?;
    let questions = questions(b, view, chat, &scope)?;
    let asking = approvals.iter().map(|a| &a.request.agent).chain(questions.iter().map(|q| &q.agent.id)).cloned().collect();
    let halted = halted::halted(b, view, &open, &asking, now)?;
    let rules = projects::suggestions(b, view, &open)?;
    let findings = to_decide(b, view, &open, &halted.undecided)?;
    let unread = chat.unread_messages(view, &scope, Within::Projects(open), None, limit)?;
    let messages = super::messages(b, view, chat, c, unread.messages)?;
    Ok(Needs { project_titles, gates, approvals, questions, rules, halted, findings, messages, next: unread.next, sign_in: sign_ins(b, view)?, quota: quotas(b, view)?, cut_off: cut_off(b, view, now)? })
}

/// The requests pending that wait for the user, oldest first, each with its agent: one of an
/// agent of an open project (`open`), a manager's or of an intent under way (page.md 7.2: what
/// waits in an abandoned intent needs nobody). From `inputs`' pending requests alone, by their
/// agents' rows and their intents' (`agents`, `work`).
pub(super) fn waiting(b: &Sqlite, view: &View<'_>, open: &BTreeSet<ProjectId>) -> Result<Vec<(inputs::Waiting, Agent)>, Error> {
    let waiting = inputs::waiting(b, view)?;
    let mut ids: Vec<AgentId> = waiting.iter().map(|w| w.approval.agent.clone()).collect();
    ids.sort();
    ids.dedup();
    let agents: BTreeMap<AgentId, Agent> = agents::agents_in(b, view, &ids)?.into_iter().map(|a| (a.id.clone(), a)).collect();
    let intents = intents_of(b, view, agents.values().filter_map(|a| a.intent().cloned()).collect())?;
    let mut out = Vec::new();
    for w in waiting {
        let agent = agents.get(&w.approval.agent).ok_or_else(|| Fault::new(FaultKind::Broken, format!("approval {} names agent {}, which is not here", w.approval.id, w.approval.agent)))?;
        let under_way = agent.intent().is_none_or(|i| intents[i].state.phase() == Phase::UnderWay);
        if open.contains(&agent.project) && under_way {
            out.push((w, agent.clone()));
        }
    }
    Ok(out)
}

/// The approvals pending in the open projects (`open`), oldest first, each with its agent's
/// name and the task its agent is doing.
fn approvals(b: &Sqlite, view: &View<'_>, open: &BTreeSet<ProjectId>) -> Result<Vec<Pending>, Error> {
    let waiting = waiting(b, view, open)?;
    let doing = doing(b, view, waiting.iter().map(|(_, a)| &a.id))?;
    let answers: Vec<_> = waiting.iter().flat_map(|(w, _)| w.answers.iter().cloned()).collect();
    let on_its_way: BTreeSet<_> = delivery::of_things(b, view, &answers)?.into_iter().filter(|t| matches!(t.row.state, delivery::State::Waiting | delivery::State::Begun)).map(|t| t.row.thing).collect();
    Ok(waiting
        .into_iter()
        .map(|(w, agent)| Pending { answering: w.answers.iter().any(|a| on_its_way.contains(a)), intent: agent.intent().cloned(), task: doing.get(&agent.id).cloned(), agent: agent.name, project: agent.project, since: w.since, request: w.approval })
        .collect())
}

/// The cards of these questions and what they ask, read together.
pub(super) fn cards(view: &View<'_>, chat: &Chat<Sqlite>, scope: &Scope, questions: Vec<question::Row>) -> Result<Vec<(question::Row, Message, Asked)>, Error> {
    let mut out = Vec::with_capacity(questions.len());
    for rows in questions.chunks(MOST_PER_PAGE as usize) {
        let cards = chat.beginnings(view, scope, &rows.iter().map(|q| q.card.clone()).collect::<Vec<_>>())?;
        let mut cards: BTreeMap<MessageId, Message> = cards.into_iter().map(|m| (m.id.clone(), m)).collect();
        for q in rows {
            let asked = cards.remove(&q.card).and_then(|m| Some((Asked::of(m.record.as_ref()?.said.as_deref()?)?, m)));
            let (asked, card) = asked.ok_or_else(|| Fault::new(FaultKind::Broken, format!("the card of question {} is not here, or asks nothing", q.card)))?;
            out.push((q.clone(), card, asked));
        }
    }
    Ok(out)
}

/// The questions that wait, oldest first, read together: their agents, intents, tasks and cards.
fn questions(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, scope: &Scope) -> Result<Vec<Asking>, Error> {
    let waiting = question::waiting(b, view, None)?;
    let doing = doing(b, view, waiting.iter().map(|q| &q.agent))?;
    let agents = waiting.iter().map(|q| q.agent.clone()).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>();
    let agents: BTreeMap<AgentId, Agent> = agents::agents_in(b, view, &agents)?.into_iter().map(|a| (a.id.clone(), a)).collect();
    let intents = intents_of(b, view, waiting.iter().filter_map(|q| q.intent.clone()).collect())?;
    Ok(cards(view, chat, scope, waiting)?
        .into_iter()
        .map(|(row, card, asked)| Asking { agent: agents[&row.agent].clone(), intent_title: row.intent.as_ref().map(|i| intents[i].title.clone()), task: doing.get(&row.agent).cloned(), title: asked.title().into(), more: asked.questions.len().saturating_sub(1) as u32, since: card.created_at, row })
        .collect())
}

/// The task each of these agents is doing, its first by number, with its page name.
fn doing<'a>(b: &Sqlite, view: &View<'_>, agents: impl Iterator<Item = &'a AgentId>) -> Result<BTreeMap<AgentId, (TaskId, String)>, Error> {
    let ids = agents.cloned().collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>();
    let mut doing: BTreeMap<AgentId, Task> = BTreeMap::new();
    for t in work::doing_in(b, view, &ids)? {
        let agent = t.agent.clone().ok_or_else(|| Fault::new(FaultKind::Broken, format!("task {} is doing and held by no agent", t.id)))?;
        doing.entry(agent).or_insert(t);
    }
    let intents = intents_of(b, view, doing.values().map(|t| t.intent.clone()).collect())?;
    Ok(doing.into_iter().map(|(agent, t)| (agent, (t.id, super::names::task_name(intents[&t.intent].no, t.no)))).collect())
}

/// How many things wait for the user in each scope (page.md 4, the needs-you number): gates
/// waiting, approvals pending, questions that wait, changes of the rules suggested, tasks and teams
/// that stand still ([`halted`]), reviews to decide ([`ToDecide`]) and unread messages to the user,
/// by project (over its channel and all its intents) and by intent (its channel and threads). A
/// manager's approval, which has no intent, counts for its project alone.
#[derive(Default)]
pub struct Counts {
    pub projects: BTreeMap<ProjectId, u32>,
    pub intents: BTreeMap<IntentId, u32>,
    /// The intents whose number counts their teamlead that does not run.
    pub leadless: BTreeSet<IntentId>,
}

impl Counts {
    pub fn of_project(&self, p: &ProjectId) -> u32 {
        self.projects.get(p).copied().unwrap_or(0)
    }

    pub fn of_intent(&self, i: &IntentId) -> u32 {
        self.intents.get(i).copied().unwrap_or(0)
    }

    fn add(&mut self, project: &ProjectId, intent: Option<&IntentId>, n: u32) {
        *self.projects.entry(project.clone()).or_default() += n;
        if let Some(i) = intent {
            *self.intents.entry(i.clone()).or_default() += n;
        }
    }
}

/// The needs-you numbers of the open projects (`open`, as [`open`] reads them) and their
/// intents, for the user.
pub fn counts(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, open: &BTreeSet<ProjectId>) -> Result<Counts, Error> {
    let scope = the_user(view, c)?;
    let gates = work::waiting_gates(b, view, open)?;
    let unread = chat.unread(view, &scope, open)?;
    let named = gates.iter().map(|g| g.task.intent.clone()).chain(unread.iter().filter_map(|u| match &u.place.channel {
        Channel::Intent(i) => Some(i.clone()),
        Channel::Project(_) => None,
    }));
    let intents = intents_of(b, view, named.collect())?;
    let mut counts = Counts::default();
    for g in &gates {
        counts.add(&intents[&g.task.intent].project, Some(&g.task.intent), 1);
    }
    let asking = waiting(b, view, open)?;
    for (_, a) in &asking {
        counts.add(&a.project, a.intent(), 1);
    }
    let questions = question::waiting(b, view, None)?;
    for q in &questions {
        counts.add(&q.project, q.intent.as_ref(), 1);
    }
    for r in projects::suggestions(b, view, open)? {
        counts.add(&r.project, None, 1);
    }
    let asking = asking.into_iter().map(|(_, a)| a.id).chain(questions.into_iter().map(|q| q.agent)).collect();
    let halted = halted::halted(b, view, open, &asking, crate::ids::machine_now())?;
    for s in &halted.stopped {
        counts.add(&s.project, Some(&s.task.intent), 1);
    }
    for r in to_decide(b, view, open, &halted.undecided)? {
        counts.add(&r.project, Some(&r.task.intent), 1);
    }
    for l in halted.leadless {
        counts.add(&l.intent.project, Some(&l.intent.id), 1);
        counts.leadless.insert(l.intent.id);
    }
    for m in halted.managers {
        counts.add(&m.project, None, 1);
    }
    for u in &unread {
        match &u.place.channel {
            Channel::Project(p) => counts.add(p, None, u.count),
            Channel::Intent(i) => counts.add(&intents[i].project, Some(i), u.count),
        }
    }
    Ok(counts)
}

/// The footer's counts of machines (page.md 4).
pub struct Machines {
    /// With an agent, not closed, whose sign-in expired.
    pub signed_out: u32,
    pub cut_off: u32,
    /// With either, each once.
    pub troubled: u32,
    /// Added and never connected: no trouble.
    pub unconnected: u32,
}

pub fn machines(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>) -> Result<Machines, Error> {
    let all = projects::machines(b, view, c)?;
    let signed_out: BTreeSet<String> = sign_ins(b, view)?.into_iter().map(|r| r.machine.to_string()).collect();
    let cut_off: BTreeSet<String> = all.iter().filter(|m| m.cut_off().is_some()).map(|m| m.id.to_string()).collect();
    let unconnected = all.iter().filter(|m| m.state == projects::MachineState::Active && m.command_table.is_none()).count();
    Ok(Machines { troubled: signed_out.union(&cut_off).count() as u32, signed_out: signed_out.len() as u32, cut_off: cut_off.len() as u32, unconnected: unconnected as u32 })
}
