//! "Needs you" (page.md 7.2, 14.1): `GET /api/needs?limit=`, the user's alone (R1). Gates waiting,
//! approvals pending (R10, without their answers: the row draws none), questions that wait, changes
//! of the rules suggested and sign-ins expired come whole, oldest first, as do the tasks an agent
//! stopped on, the intents whose teamlead does not run and the projects whose manager is not
//! started again; the unread messages to the user come as the first page of the `unread` list over
//! every place, by conversation and then `pos` (21.2 rule 4), with `next` to go on by
//! `GET /api/unread?after=`. The machines cut off with work waiting come whole, the longest first.
//! A backup that fails is one row, until one is done or the user pauses or deletes it.
//! What the service itself keeps failing at is one line, of this process's memory
//! ([`crate::agents::failing`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use serde::Serialize;
use serde_json::json;
use ts_rs::TS;
use workriver_unit::Backend;
use workriver_chat as wc;

use super::Entry;
use super::answer::{Answer, Called, blocking};
use super::projects::{Params, limit};
use super::wire::{self, agents::Role, chat::MessagePage, inputs::Request, projects::{MachineCutOff, MachineUnusable}, work::Line};
use crate::ids::{FindingId, JobId, RulesId, TaskId};
use crate::jobs;
use crate::projects::Audience;
use crate::views;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/needs", get(needs))
}

/// A gate that waits for the user: its task, the intent and project it is of, its line,
/// since when, and its card's message.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct GateNeed {
    task: TaskId,
    name: String,
    /// The gate's own kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    subkind: Option<String>,
    /// It offers options.
    choice: bool,
    /// A merge gate's: the commit it asks about.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    commit: Option<String>,
    title: String,
    intent: String,
    project: String,
    line: Line,
    since: String,
    card: String,
}

/// A task named by its id and its name.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct TaskName {
    id: TaskId,
    name: String,
}

/// An intent named by its id and its title.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct IntentTitle {
    id: String,
    title: String,
}

/// A request that waits for the user: the request, its agent and the agent's name, its task,
/// the intent and project it is of, since when.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ApprovalNeed {
    approval: Request,
    agent: String,
    agent_name: String,
    task: Option<TaskName>,
    intent: Option<String>,
    project: String,
    since: String,
}

/// A question that waits for the user: its card's message, who asks with their role and task, the
/// intent and project its card is in, the first thing it asks and how many more, since when.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct QuestionNeed {
    message: String,
    agent: String,
    agent_name: String,
    role: Role,
    task: Option<TaskName>,
    intent: Option<IntentTitle>,
    project: String,
    title: String,
    more: u32,
    since: String,
}

/// A change of a project's rules the manager suggests: the suggestion, the text it is of, and the
/// message that shows it.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct RulesNeed {
    id: RulesId,
    project: String,
    audience: Audience,
    message: String,
    since: String,
}

/// A task its agent stopped on without delivering: idle and its teamlead told, or `gone`.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct StoppedNeed {
    task: TaskId,
    name: String,
    title: String,
    intent: String,
    project: String,
    agent: String,
    agent_name: String,
    gone: bool,
    #[ts(type = "number")]
    since_ms: u64,
}

/// An intent whose teamlead does not run, and the left column's word for why.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct LeadNeed {
    intent: String,
    no: i64,
    title: String,
    project: String,
    shown: views::intent::Shown,
    /// How many times in a row it stopped soon after its start, when it is not started again.
    tries: Option<u32>,
    #[ts(type = "number")]
    since_ms: u64,
}

/// A project whose manager stopped soon after its start so many times in a row that it is not
/// started again, and why the last time.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ManagerNeed {
    project: String,
    reason: crate::work::Cause,
    tries: u32,
    #[ts(type = "number")]
    since_ms: u64,
}

/// A review whose open findings are the user's to decide.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct FindingsNeed {
    task: TaskId,
    name: String,
    title: String,
    blind: bool,
    intent: String,
    project: String,
    /// How many are open of each level, P1 first.
    open: [u32; 3],
    /// How many of them come with a suggestion.
    suggested: u32,
    /// The first of the highest level.
    finding: FindingId,
    since: String,
}

/// The data service keeps failing at the same thing: the machine it runs on, where its log is,
/// and since when.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Failing {
    machine: String,
    #[ts(type = "number")]
    since_ms: u64,
}

/// The backup's last finished run failed: why, and since when it has.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct JobNeed {
    job: JobId,
    failed: jobs::Failed,
    #[ts(type = "number")]
    since_ms: u64,
}

impl From<&jobs::Failing> for JobNeed {
    fn from(f: &jobs::Failing) -> JobNeed {
        JobNeed { job: f.job.clone(), failed: f.why.clone(), since_ms: wire::ms(&f.since) }
    }
}

/// "Needs you" (R22): the gates, the requests, the unread messages a page at a time, the
/// expired sign-ins, the quotas used up, the machines cut off with work waiting, the backup that
/// fails, and whether
/// the service itself keeps failing.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Needs {
    project_titles: BTreeMap<String, String>,
    gates: Vec<GateNeed>,
    approvals: Vec<ApprovalNeed>,
    questions: Vec<QuestionNeed>,
    rules: Vec<RulesNeed>,
    stopped: Vec<StoppedNeed>,
    leads: Vec<LeadNeed>,
    managers: Vec<ManagerNeed>,
    findings: Vec<FindingsNeed>,
    messages: MessagePage,
    sign_in: Vec<MachineUnusable>,
    /// The quotas used up, of the agents a message waits for alone.
    quota: Vec<MachineUnusable>,
    cut_off: Vec<MachineCutOff>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    failing: Option<Failing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    job: Option<JobNeed>,
}

async fn needs(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer<Needs> {
    let limit = if q.contains_key("limit") { limit(&q, wc::MOST_PER_PAGE)? } else { 50 };
    blocking(move || {
        let b = e.parts.b;
        let got = b.read(|v| views::needs::needs(b, v, e.parts.chat, &called.caller, limit))?;
        let gates = got
            .gates
            .iter()
            .map(|g| GateNeed {
                task: g.task.id.clone(),
                name: g.name.clone(),
                subkind: g.task.subkind.clone(),
                choice: !g.task.options.is_empty(),
                commit: g.task.reviewed_sha.clone(),
                title: g.task.title.clone(),
                intent: g.task.intent.to_string(),
                project: g.project.to_string(),
                line: (&g.line).into(),
                since: g.since.clone(),
                card: g.card.to_string(),
            })
            .collect();
        let approvals = got
            .approvals
            .iter()
            .map(|a| ApprovalNeed {
                approval: (&a.request).into(),
                agent: a.request.agent.to_string(),
                agent_name: a.agent.clone(),
                task: a.task.as_ref().map(|(id, name)| TaskName { id: id.clone(), name: name.clone() }),
                intent: a.intent.as_ref().map(ToString::to_string),
                project: a.project.to_string(),
                since: a.since.clone(),
            })
            .collect();
        let questions = got
            .questions
            .iter()
            .map(|q| QuestionNeed {
                message: q.row.card.to_string(),
                agent: q.agent.id.to_string(),
                agent_name: q.agent.name.clone(),
                role: q.agent.role().into(),
                task: q.task.as_ref().map(|(id, name)| TaskName { id: id.clone(), name: name.clone() }),
                intent: q.row.intent.as_ref().zip(q.intent_title.as_ref()).map(|(id, title)| IntentTitle { id: id.to_string(), title: title.clone() }),
                project: q.row.project.to_string(),
                title: q.title.clone(),
                more: q.more,
                since: q.since.clone(),
            })
            .collect();
        let rules = got
            .rules
            .iter()
            .filter_map(|r| r.suggested.as_ref().map(|s| RulesNeed { id: r.id.clone(), project: r.project.to_string(), audience: r.audience, message: s.message.to_string(), since: r.updated_at.clone() }))
            .collect();
        let stopped = got
            .halted
            .stopped
            .iter()
            .map(|s| StoppedNeed {
                task: s.task.id.clone(),
                name: s.name.clone(),
                title: s.task.title.clone(),
                intent: s.task.intent.to_string(),
                project: s.project.to_string(),
                agent: s.agent.to_string(),
                agent_name: s.agent_name.clone(),
                gone: s.gone,
                since_ms: wire::ms(&s.since),
            })
            .collect();
        let leads = got
            .halted
            .leadless
            .iter()
            .map(|l| LeadNeed { intent: l.intent.id.to_string(), no: l.intent.no, title: l.intent.title.clone(), project: l.intent.project.to_string(), shown: l.shown.clone(), tries: l.tries, since_ms: wire::ms(&l.since) })
            .collect();
        let managers = got
            .halted
            .managers
            .iter()
            .map(|m| ManagerNeed { project: m.project.to_string(), reason: m.reason.clone(), tries: m.tries, since_ms: wire::ms(&m.since) })
            .collect();
        let findings = got
            .findings
            .iter()
            .map(|r| FindingsNeed { task: r.task.id.clone(), name: r.name.clone(), title: r.task.title.clone(), blind: r.task.blind, intent: r.task.intent.to_string(), project: r.project.to_string(), open: r.open, suggested: r.suggested, finding: r.finding.clone(), since: r.since.clone() })
            .collect();
        let failing = e.parts.agents.failing.since(crate::ids::machine_now()).map(|since| Failing { machine: e.parts.me.to_string(), since_ms: wire::ms(&since) });
        let next = got.next.map(|n| wire::position("unread", "all", json!(n.to_text())));
        Ok(axum::Json(Needs { project_titles: got.project_titles, gates, approvals, questions, rules, stopped, leads, managers, findings, messages: MessagePage::of(&got.messages, next), sign_in: got.sign_in.iter().map(MachineUnusable::from).collect(), quota: got.quota.iter().map(MachineUnusable::from).collect(), cut_off: got.cut_off.iter().map(MachineCutOff::from).collect(), failing, job: got.job.as_ref().map(JobNeed::from) }))
    })
    .await
}
