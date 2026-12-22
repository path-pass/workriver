//! GET /api/brief (R18). No selector: the start's credential names the caller.
use std::collections::HashSet;
use std::sync::Arc;

use axum::{Json, extract::State};
use serde::Serialize;
use ts_rs::TS;
use workriver_unit::Backend;
use workriver_chat as chat;

use super::{Entry, answer::{Answer, Called, blocking}};
use super::wire::{agents::Role, chat::{Author, Place}, merges::{MergeOutcome, MergeResult},
    ms, projects::{Project, Repository, Source}};
use crate::ids::{ApprovalId, LineId, MachineId, MergeRequestId, RepositoryId, TaskId, TodoId};
use crate::{merges::RequestState, projects::MachineState, views::brief, work::IntentState};

pub(super) async fn read(State(e): State<Arc<Entry>>, called: Called) -> Answer<ManagerBrief> {
    blocking(move || {
        let b = e.parts.b;
        b.read(|v| {
            let manager = brief::manager(b, v, e.parts.chat, &called.caller)?;
            // Only the in-process test runtime has no link and runs locally.
            let connected = match e.parts.link {
                Some(link) => link.connected(),
                None => HashSet::from([e.parts.me.clone()]),
            };
            Ok(Json(ManagerBrief::new(manager, &connected)))
        })
    }).await
}

/// Nine lists of 30 and ten recent messages. Each row fits 2 KiB (at most four
/// 256-byte strings, the rest fixed keys, ids, enums and numbers). With 32 KiB
/// for identity, project and framing, at most 592 KiB. No embedded bodies.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ManagerBrief {
    agent: BriefAgent,
    project: Project,
    repositories: BriefList<Repository>,
    intents: BriefList<BriefIntent>,
    merges: BriefList<BriefMerge>,
    todos: BriefList<BriefTodo>,
    gates: BriefList<BriefGate>,
    approvals: BriefList<BriefApproval>,
    machines: BriefList<BriefMachine>,
    harnesses: BriefList<BriefHarness>,
    waiting: BriefList<BriefMessage>,
    recent: Vec<BriefMessage>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefAgent {
    id: String,
    name: String,
    role: Role,
    generation: u32,
    turn: u32,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefIntent {
    id: String,
    title: String,
    state: IntentState,
    machine: Option<String>,
    cut_off: Option<bool>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefMerge {
    id: MergeRequestId,
    intent: String,
    repository: RepositoryId,
    line: LineId,
    branch: String,
    head_sha: String,
    state: RequestState,
    result: Option<MergeResult>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefTodo { id: TodoId, title: String }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefGate { id: TaskId, intent: String, title: String }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefApproval { id: ApprovalId, agent: String }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefMachine { id: String, name: String, state: MachineState, cut_off: bool }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefHarness {
    machine: String,
    harness: String,
    installed: bool,
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    quota_seen_at_ms: Option<u64>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefMessage {
    id: String,
    place: Place,
    author: Author,
    recipient: Option<String>,
    created_at: String,
    text: String,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefList<T> { items: Vec<T>, more: usize }

fn list<T, U>(rows: impl IntoIterator<Item = T>, show: impl Fn(T) -> U) -> BriefList<U> {
    let mut rows = rows.into_iter();
    let items = rows.by_ref().take(brief::ROWS).map(show).collect();
    BriefList { items, more: rows.count() }
}

// Count the bytes serde_json writes, including both quotes. Keep whole characters
// and reserve space for the mark only when a cut is needed.
fn preview(s: &str, long: bool) -> String {
    let mark = "[cut]";
    let mut bytes = 2;
    let mut end = 0;
    for (at, c) in s.char_indices() {
        if matches!(c, '\r' | '\n') { return format!("{}{mark}", &s[..end]); }
        bytes += match c {
            '"' | '\\' | '\x08' | '\x0c' | '\t' => 2,
            '\x00'..='\x1f' => 6,
            _ => c.len_utf8(),
        };
        if bytes > 256 { return format!("{}{mark}", &s[..end]); }
        if bytes + mark.len() <= 256 { end = at + c.len_utf8(); }
    }
    if long { format!("{}{mark}", &s[..end]) } else { s.to_owned() }
}

fn short(s: &str) -> String { preview(s, false) }

fn message(m: chat::Message) -> BriefMessage {
    let author = match m.author {
        chat::Author::Human => Author::User,
        chat::Author::Agent(id) => Author::Agent { agent: id.to_string() },
        chat::Author::System => Author::System,
    };
    BriefMessage {
        id: m.id.to_string(), place: (&m.place).into(), author,
        recipient: m.recipient.as_ref().map(|r| r.code()),
        created_at: short(&m.created_at), text: preview(&m.text, m.long),
    }
}

impl ManagerBrief {
    fn new(m: brief::Manager, connected: &HashSet<MachineId>) -> Self {
        let a = m.agent;
        let agent = BriefAgent { id: a.id.to_string(), name: short(&a.name), role: a.role().into(), generation: a.generation, turn: a.turn };
        let mut project = Project::from(&m.project);
        project.title = short(&project.title);
        for model in [&mut project.manager, &mut project.lead] {
            model.harness = short(&model.harness);
            model.model = model.model.as_deref().map(short);
        }
        let repositories = list(&m.repositories, |r| {
            let mut repo = Repository::from(r);
            repo.name = short(&repo.name);
            match &mut repo.source {
                Source::Remote { url } => *url = short(url),
                Source::Local { path, .. } => *path = short(path),
            }
            repo
        });
        let intents = list(m.intents, |i| BriefIntent {
            id: i.id.to_string(), title: short(&i.title), state: i.state,
            machine: i.machine.as_ref().map(ToString::to_string),
            cut_off: i.machine.as_ref().map(|id| !connected.contains(id)),
        });
        let merges = list(m.merges, |v| {
            let r = v.request;
            let mut result = v.result.as_ref().map(MergeResult::from);
            if let Some(x) = &mut result {
                x.request_sha = short(&x.request_sha);
                match &mut x.outcome {
                    MergeOutcome::Merged { sha, .. } => *sha = short(sha),
                    MergeOutcome::Failed { note } => *note = short(note),
                }
            }
            BriefMerge { id: r.id, intent: r.intent.to_string(), repository: r.repository, line: r.line,
                branch: short(&r.branch), head_sha: short(&r.head_sha), state: r.state, result }
        });
        let todos = list(m.todos, |t| BriefTodo { id: t.id, title: short(&t.title) });
        let gates = list(m.gates, |t| BriefGate { id: t.id, intent: t.intent.to_string(), title: short(&t.title) });
        let approvals = list(m.approvals, |a| BriefApproval { id: a.id, agent: a.agent.to_string() });
        let machines = list(m.machines.iter().map(|x| &x.machine), |x| BriefMachine {
            id: x.id.to_string(), name: short(&x.name), state: x.state, cut_off: !connected.contains(&x.id),
        });
        let harnesses = list(m.machines.iter().flat_map(|x| &x.harnesses), |h| BriefHarness {
            machine: h.machine.to_string(), harness: short(&h.harness), installed: h.installed(),
            version: h.version.as_deref().map(short), quota_seen_at_ms: h.quota_seen_at.as_ref().map(ms),
        });
        let waiting = BriefList { items: m.waiting.into_iter().map(message).collect(), more: m.more_waiting };
        let recent = m.recent.into_iter().map(message).collect();
        Self { agent, project, repositories, intents, merges, todos, gates, approvals, machines, harnesses, waiting, recent }
    }
}
