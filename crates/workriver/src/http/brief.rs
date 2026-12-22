//! GET /api/brief (R18). No selector: the start's credential names the caller.
use std::collections::HashSet;
use std::sync::Arc;

use axum::{Extension, Json, extract::State};
use serde::Serialize;
use ts_rs::TS;
use workriver_unit::Backend;
use workriver_chat as chat;

use super::{Entry, answer::{Answer, Called, blocking}};
use super::wire::{agents::Role, ms};
use short::Short;
use crate::link::server::Server;
use crate::ids::{AgentId, ApprovalId, IntentId, LineId, MachineId, MergeRequestId, MessageId, ProjectId, RepositoryId, TaskId, TodoId};
use crate::{merges::{Outcome, RequestState, Way}, projects::{MachineState, Model, ProjectState, RepositoryState, Source}, views::brief, work::IntentState};

pub(super) async fn read(State(e): State<Arc<Entry>>, called: Called, Extension(link): Extension<Arc<Server>>) -> Answer<ManagerBrief> {
    blocking(move || {
        let b = e.parts.b;
        b.read(|v| {
            let manager = brief::manager(b, v, e.parts.chat, &called.caller)?;
            Ok(Json(ManagerBrief::new(manager, &link.connected())))
        })
    }).await
}

// Every free text field is Short. A reply Head has only ids and fixed words. The remaining String fields are machine ids assigned
// by the service, canonical UUIDs of 36 bytes. MachineId has no Serialize impl.

/// Nine lists of 30 and ten recent messages. Each row fits 2 KiB (at most four
/// 256-byte strings, the rest fixed keys, ids, enums and numbers). With 32 KiB
/// for identity, project and framing, at most 592 KiB. No embedded bodies.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ManagerBrief {
    agent: BriefAgent,
    project: BriefProject,
    repositories: BriefList<BriefRepository>,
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
    #[ts(type = "string")]
    id: AgentId,
    name: Short,
    role: Role,
    generation: u32,
    turn: u32,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefProject {
    #[ts(type = "string")]
    id: ProjectId,
    title: Short,
    state: ProjectState,
    manager: BriefModel,
    lead: BriefModel,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefModel { harness: Short, model: Option<Short> }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefRepository {
    id: RepositoryId,
    name: Short,
    source: BriefSource,
    state: RepositoryState,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
#[serde(tag = "kind", rename_all = "snake_case")]
enum BriefSource {
    Remote { url: Short },
    Local { path: Short, machine: String },
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefIntent {
    #[ts(type = "string")]
    id: IntentId,
    title: Short,
    state: IntentState,
    machine: Option<String>,
    cut_off: Option<bool>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefMerge {
    id: MergeRequestId,
    #[ts(type = "string")]
    intent: IntentId,
    repository: RepositoryId,
    line: LineId,
    branch: Short,
    head_sha: Short,
    state: RequestState,
    result: Option<BriefResult>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefResult { request_sha: Short, outcome: BriefOutcome }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
#[serde(rename_all = "snake_case")]
enum BriefOutcome {
    Merged { sha: Short, how: Way },
    Failed { note: Short },
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefTodo { id: TodoId, title: Short }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefGate { id: TaskId, #[ts(type = "string")] intent: IntentId, title: Short }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefApproval { id: ApprovalId, #[ts(type = "string")] agent: AgentId }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefMachine { id: String, name: Short, state: MachineState, cut_off: bool }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefHarness {
    machine: String,
    harness: Short,
    installed: bool,
    version: Option<Short>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    quota_seen_at_ms: Option<u64>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefMessage {
    #[ts(type = "string")]
    id: MessageId,
    head: Head,
    recipient: Option<Short>,
    created_at: Short,
    text: Short,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefList<T> { items: Vec<T>, more: usize }

fn list<T, U>(rows: impl IntoIterator<Item = T>, show: impl Fn(T) -> U) -> BriefList<U> {
    let mut rows = rows.into_iter();
    let items = rows.by_ref().take(brief::ROWS).map(show).collect();
    BriefList { items, more: rows.count() }
}

// Keep the unchecked tuple constructor out of the wire conversions.
mod short {
    use super::{Serialize, TS};

    #[derive(Serialize, TS)]
    #[serde(transparent)]
    #[ts(type = "string", export_to = "wire.ts")]
    pub(super) struct Short(String);

    impl Short {
        pub(super) fn new(s: &str) -> Self { Self::text(s, false) }
        pub(super) fn text(s: &str, long: bool) -> Self { Self(preview(s, long)) }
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
}

// Six UUIDs, teamlead, delivery_failed, --project and the fixed words and separators.
// A reply address must stay whole, even when longer than a Short.
#[derive(TS)]
#[ts(type = "string", export_to = "wire.ts")]
struct Head(String);

impl Serialize for Head {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.0.len() > 331 { return Err(serde::ser::Error::custom("message head too long")); }
        s.serialize_str(&self.0)
    }
}

fn message((m, role): (chat::Message, Option<chat::Role>)) -> BriefMessage {
    BriefMessage {
        head: Head(m.head(role)), id: m.id,
        recipient: m.recipient.as_ref().map(|r| Short::new(&r.code())),
        created_at: Short::new(&m.created_at), text: Short::text(&m.text, m.long),
    }
}

impl ManagerBrief {
    fn new(m: brief::Manager, connected: &HashSet<MachineId>) -> Self {
        let a = m.agent;
        let agent = BriefAgent { role: a.role().into(), id: a.id, name: Short::new(&a.name), generation: a.generation, turn: a.turn };
        let model = |m: &Model| BriefModel {
            harness: Short::new(&m.harness), model: m.model.as_deref().map(Short::new),
        };
        let p = m.project;
        let project = BriefProject {
            id: p.id, title: Short::new(&p.title), state: p.state,
            manager: model(&p.manager), lead: model(&p.lead),
        };
        let repositories = list(m.repositories, |r| BriefRepository {
            id: r.id, name: Short::new(&r.name), state: r.state,
            source: match r.source {
                Source::Remote { url } => BriefSource::Remote { url: Short::new(&url) },
                Source::Local { path, machine } => BriefSource::Local { path: Short::new(&path), machine: machine.to_string() },
            },
        });
        let intents = list(m.intents, |i| BriefIntent {
            id: i.id, title: Short::new(&i.title), state: i.state,
            machine: i.machine.as_ref().map(ToString::to_string),
            cut_off: i.machine.as_ref().map(|id| !connected.contains(id)),
        });
        let merges = list(m.merges, |v| {
            let r = v.request;
            let result = v.result.map(|x| BriefResult {
                request_sha: Short::new(&x.request_sha),
                outcome: match x.outcome {
                    Outcome::Merged { sha, how } => BriefOutcome::Merged { sha: Short::new(&sha), how },
                    Outcome::Failed { note } => BriefOutcome::Failed { note: Short::new(&note) },
                },
            });
            BriefMerge { id: r.id, intent: r.intent, repository: r.repository, line: r.line,
                branch: Short::new(&r.branch), head_sha: Short::new(&r.head_sha), state: r.state, result }
        });
        let todos = list(m.todos, |t| BriefTodo { id: t.id, title: Short::new(&t.title) });
        let gates = list(m.gates, |t| BriefGate { id: t.id, intent: t.intent, title: Short::new(&t.title) });
        let approvals = list(m.approvals, |a| BriefApproval { id: a.id, agent: a.agent });
        let machines = list(m.machines.iter().map(|x| &x.machine), |x| BriefMachine {
            id: x.id.to_string(), name: Short::new(&x.name), state: x.state, cut_off: !connected.contains(&x.id),
        });
        let harnesses = list(m.machines.iter().flat_map(|x| &x.harnesses), |h| BriefHarness {
            machine: h.machine.to_string(), harness: Short::new(&h.harness), installed: h.installed(),
            version: h.version.as_deref().map(Short::new), quota_seen_at_ms: h.quota_seen_at.as_ref().map(ms),
        });
        let waiting = BriefList { items: m.waiting.into_iter().map(message).collect(), more: m.more_waiting };
        let recent = m.recent.into_iter().map(message).collect();
        Self { agent, project, repositories, intents, merges, todos, gates, approvals, machines, harnesses, waiting, recent }
    }
}

#[test]
fn short_json_edges() {
    let check = |s: &str, long: bool, expected: &str| {
        let json = serde_json::to_string(&Short::text(s, long)).unwrap();
        assert_eq!(json, serde_json::to_string(expected).unwrap());
        assert!(json.len() <= 256);
    };
    for n in [253, 254] {
        check(&"a".repeat(n), false, &"a".repeat(n));
    }
    let full = format!("{}[cut]", "a".repeat(249));
    check(&"a".repeat(255), false, &full);
    check(&format!("{}\"", "a".repeat(253)), false, &full);
    check(&format!("{}\x01", "a".repeat(249)), false, &full);
    let prefix = "a".repeat(248);
    check(&format!("{prefix}中abcd"), false, &format!("{prefix}[cut]"));
    check("one\ntwo", false, "one[cut]");
    check("one", true, "one[cut]");
}

#[test]
fn a_full_reply_head_is_never_cut() {
    use crate::ids::Fresh;
    let (project, agent) = (ProjectId::new(), AgentId::new());
    let (id, root, record) = (workriver_unit::new_id(), workriver_unit::new_id(), workriver_unit::new_id());
    let m = chat::Message {
        id: MessageId::parse(&id).unwrap(), project: project.clone(),
        place: chat::Place::thread(chat::Channel::Project(project.clone()), MessageId::parse(&root).unwrap()),
        author: chat::Author::Agent(agent.clone()), kind: chat::Kind::Text, text: "body".into(),
        long: false, record: Some(crate::work::RecordKind::DeliveryFailed.record(&record)),
        recipient: None, order_no: None, void_requested: false, created_at: String::new(),
        pos: 1, draft: None, replies: None,
    };
    let want = format!("[workriver] from agent {agent} (teamlead) · message {id} · about delivery_failed {record} · reply: --project {project} --thread {root} --to agent:{agent}");
    assert_eq!(want.len(), 331);
    let role = Some(chat::Role::Teamlead);
    assert_eq!(m.form(role), format!("{want}\n\nbody"));
    let row = serde_json::to_value(message((m, role))).unwrap();
    assert_eq!(row["head"], want);
}
