//! GET /api/brief (R18). No selector: the start's credential names the caller.
use std::collections::HashSet;
use std::sync::Arc;

use axum::{Extension, Json, extract::{Query,State}};
use crate::{agents, inputs::question, work, projects};
use serde::Serialize;
use ts_rs::TS;
use workriver_unit::Backend;
use workriver_chat as chat;

use super::{Entry, answer::{Answer, Called, blocking}};
use super::wire::ms;
use short::Short;
use crate::link::server::Server;
use crate::ids::{AgentId, ApprovalId, IntentId, LineId, MachineId, MergeRequestId, ProjectId, RepositoryId, ScheduleId, TaskId, TodoId};
use crate::{merges::{Outcome, RequestState, Way}, projects::{BriefRules, MachineState, MergeYes, Model, RepositoryState, ScheduleState, Source}, views::brief, work::IntentState};

pub(super) async fn read(State(e): State<Arc<Entry>>, called: Called, Extension(link): Extension<Arc<Server>>, Query(q): super::projects::Params) -> Answer<Brief> {
    blocking(move || {
        let b = e.parts.b;
        b.read(|v| {
            Ok(Json(match brief::read(b,v,e.parts.chat,&called.caller,q.contains_key("handoff"))? {
                brief::Brief::Manager(m) => Brief::Manager(ManagerBrief::new(m,&link.connected())),
                brief::Brief::Lead(l) => Brief::Teamlead(LeadBrief::new(l)),
                brief::Brief::Worker(w) => Brief::Worker(WorkerBrief::new(w)),
                brief::Brief::Handoff(handoff) => Brief::Handoff { handoff },
            }))
        })
    }).await
}

#[derive(Serialize, TS)]
#[serde(untagged)]
#[ts(export_to = "wire.ts")]
pub(super) enum Brief {
    Manager(ManagerBrief), Teamlead(LeadBrief), Worker(WorkerBrief), Handoff { handoff: String },
}

/// Eleven lists of 30 and ten recent messages. Each row fits 2 KiB (at most four
/// 256-byte strings, the rest fixed keys, ids, enums and numbers). With 32 KiB
/// for identity, project, suggestions and framing, at most 712 KiB. The three texts of rules
/// are its only bodies, 16 KiB each: 760 KiB.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct ManagerBrief {
    agent: BriefAgent,
    rules: Vec<BriefRules>,
    project: BriefProject,
    repositories: BriefList<BriefRepository>,
    intents: BriefList<BriefIntent>,
    merge_yes: MergeYes,
    merges: BriefList<BriefMerge>,
    todos: BriefList<BriefTodo>,
    /// The active, then the paused.
    schedules: BriefList<BriefSchedule>,
    /// The schedules it suggested that wait for the user: a few at the most.
    suggestions: Vec<BriefSuggestion>,
    gates: BriefList<BriefGate>,
    approvals: BriefList<BriefApproval>,
    questions: BriefList<BriefQuestion>,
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
    generation: u32,
    turn: u32,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefProject {
    #[ts(type = "string")]
    id: ProjectId,
    title: Short,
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

/// Never its instruction: a run brings that, and `chat show` prints the last one whole.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefSchedule { state: ScheduleState, rule: String, last: Option<String> }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefSuggestion { id: ScheduleId, message: String }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefGate { id: TaskId, #[ts(type = "string")] intent: IntentId, title: Short }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefApproval { id: ApprovalId, #[ts(type = "string")] agent: AgentId }

/// A question of the agent's own that waits; `settles`: it asked by `--ask`, and can settle it.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefQuestion { id: String, title: Short, settles: bool }

fn questions(rows: Vec<brief::Asking>) -> BriefList<BriefQuestion> {
    list(rows, |(q, card, asked)| BriefQuestion { id: q.card.to_string(), title: Short::new(asked.title()), settles: question::by_command(&card) })
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefMachine { id: String, name: Short, state: MachineState, cut_off: bool }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefHarness {
    machine: String,
    harness: Short,
    version: Option<Short>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    quota_seen_at_ms: Option<u64>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefMessage {
    id: String,
    head: Head,
    #[serde(flatten)]
    preview: BriefText,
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
        pub(super) fn new(s: &str) -> Self { Self::text(s, false).0 }
        pub(super) fn text(s: &str, long: bool) -> (Self,bool) {
            let cut = long || prefix(s,256,true).1;
            let text = if cut {
                let mark = "[cut]";
                format!("{}{mark}", prefix(s,256-mark.len(),true).0)
            } else { s.to_owned() };
            (Self(text),cut)
        }
    }

    // Count the bytes serde_json writes, including both quotes. Keep whole characters
    // and reserve space for the mark only when a cut is needed.
    pub(super) fn prefix(s: &str, limit: usize, line: bool) -> (&str,bool) {
        let mut bytes = 2;
        for (at,c) in s.char_indices() {
            if line && matches!(c, '\r' | '\n') { return (&s[..at],true) }
            bytes += match c {
                '"' | '\\' | '\x08' | '\x0c' | '\t' | '\n' | '\r' => 2,
                '\x00'..='\x1f' => 6,
                _ => c.len_utf8(),
            };
            if bytes > limit { return (&s[..at],true) }
        }
        (s,false)
    }
}

// Never cut a reply address. The maximum is 335 bytes before JSON quotes:
// six UUIDs, teamlead, schedule_suggestion, --project and the fixed words and separators.
// See a_full_reply_head_is_never_cut.
#[derive(Serialize, TS)]
#[ts(type = "string", export_to = "wire.ts")]
struct Head(String);

fn message((m, head, files): brief::Post) -> BriefMessage {
    BriefMessage {
        id: m.id.to_string(), head: Head(head),
        preview: BriefText::of(&m, files),
    }
}

fn merge(v: crate::merges::MergeView) -> BriefMerge {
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
}

fn harness(h: &agents::Harness) -> BriefHarness {
    BriefHarness {
        machine: h.machine.to_string(), harness: Short::new(&h.harness),
        version: h.version.as_deref().map(Short::new), quota_seen_at_ms: h.quota_seen_at.as_ref().map(ms),
    }
}

impl ManagerBrief {
    fn new(m: brief::Manager, connected: &HashSet<MachineId>) -> Self {
        let agent = identity(&m.agent);
        let model = |m: &Model| BriefModel {
            harness: Short::new(&m.harness), model: m.model.as_deref().map(Short::new),
        };
        let p = m.project;
        let project = BriefProject {
            id: p.id, title: Short::new(&p.title),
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
        let merges = list(m.merges, merge);
        let todos = list(m.todos, |t| BriefTodo { id: t.id, title: Short::new(&t.title) });
        let suggestions = m.schedules.iter().filter(|s| s.state == ScheduleState::Proposed)
            .filter_map(|s| Some(BriefSuggestion { id: s.id.clone(), message: s.suggested.as_ref()?.message.to_string() })).collect();
        let schedules = list(m.schedules.iter().filter(|s| s.state != ScheduleState::Proposed), |s| BriefSchedule {
            state: s.state, rule: s.rule.to_string(), last: s.last.as_ref().map(ToString::to_string),
        });
        let gates = list(m.gates, |t| BriefGate { id: t.id, intent: t.intent, title: Short::new(&t.title) });
        let approvals = list(m.approvals, |a| BriefApproval { id: a.id, agent: a.agent });
        let machines = list(m.machines.iter().map(|x| &x.machine), |x| BriefMachine {
            id: x.id.to_string(), name: Short::new(&x.name), state: x.state, cut_off: !connected.contains(&x.id),
        });
        let harnesses = list(m.machines.iter().flat_map(|x| &x.harnesses), harness);
        let waiting = BriefList { items: m.messages.waiting.into_iter().map(message).collect(), more: m.messages.more_waiting };
        let recent = m.messages.recent.into_iter().map(message).collect();
        Self { agent, rules: m.rules, merge_yes: p.merge_yes, project, repositories, intents, merges, todos, schedules, suggestions, gates, approvals, questions: questions(m.questions), machines, harnesses, waiting, recent }
    }
}

#[test]
fn short_json_edges() {
    let check = |s: &str, long: bool, expected: &str| {
        let json = serde_json::to_string(&Short::text(s, long).0).unwrap();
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
    use crate::ids::{Fresh, MessageId};
    let (project, agent) = (ProjectId::new(), AgentId::new());
    let (id, root, record) = (workriver_unit::new_id(), workriver_unit::new_id(), workriver_unit::new_id());
    let m = chat::Message {
        id: MessageId::parse(&id).unwrap(), project: project.clone(),
        place: chat::Place::thread(chat::Channel::Project(project.clone()), MessageId::parse(&root).unwrap()),
        author: chat::Author::Agent(agent.clone()), kind: chat::Kind::Text, text: "body".into(),
        long: false, record: Some(crate::work::RecordKind::ScheduleSuggestion.record(&record)),
        recipient: None, order_no: None, void_requested: false, created_at: String::new(),
        pos: 1, draft: None, replies: None,
    };
    let want = format!("[workriver] from agent {agent} (teamlead) · message {id} · about schedule_suggestion {record} · reply: --project {project} --thread {root} --to agent:{agent}");
    assert_eq!(want.len(), 335);
    let role = Some(chat::Role::Teamlead);
    assert_eq!(m.form(role, false, None), format!("{want}\n\nbody"));
    let head = m.head(role, false);
    let row = serde_json::to_value(message((m, head, 0))).unwrap();
    assert_eq!(row["head"], want);
}

// A worker has one text of rules and at most 30 tasks. A lead has two texts of rules and
// three other bodies besides at most 30 findings. Each body is bounded separately from its
// row; a text of rules is bounded as it is saved, and never cut.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefBody { text: String, cut: bool }

fn body(s: &str) -> BriefBody {
    let (text,cut) = short::prefix(s,projects::BRIEF_TEXT_MOST,false);
    BriefBody { text: text.into(), cut }
}

fn identity(a: &agents::Agent) -> BriefAgent {
    BriefAgent { id:a.id.clone(), name:Short::new(&a.name), generation:a.generation, turn:a.turn }
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct AssignedTask {
    id: TaskId, title: Short, kind: work::Kind, state: work::TaskState, thread: String,
    #[serde(flatten)]
    body: BriefBody,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct ThreadMessage { task: TaskId, message: BriefMessage }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct WorkerBrief {
    agent: BriefAgent,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<BriefRules>>", optional)]
    rules: Vec<BriefRules>,
    intent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    project: Option<String>,
    tasks: BriefList<AssignedTask>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    questions: Option<BriefList<BriefQuestion>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    waiting: Option<BriefList<BriefMessage>>,
    recent: Vec<ThreadMessage>,
}

impl WorkerBrief {
    fn new(w: brief::Worker) -> Self {
        let recent = w.recent.into_iter().map(|(m,head,files)| {
            let root = m.place.root.as_ref().unwrap_or(&m.id);
            let task = w.tasks.iter().find(|t| t.thread_root == *root).expect("one of the threads read").id.clone();
            ThreadMessage { task, message:message((m,head,files)) }
        }).collect();
        Self {
            agent: identity(&w.agent), rules:w.rules, intent:w.intent.to_string(), project:w.project.map(|id| id.to_string()),
            tasks:list(w.tasks,|t| AssignedTask { id:t.id, title:Short::new(&t.title), kind:t.kind,
                state:t.state, thread:t.thread_root.to_string(), body:body(&t.text) }),
            questions:w.questions.map(questions),
            waiting:w.waiting.map(|rows| BriefList { items:rows.into_iter().map(message).collect(),more:w.more_waiting }),
            recent,
        }
    }
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefPaths { id: RepositoryId, name: Short, base: Option<Short>, worktrees: Option<Short> }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefText { text: Short, cut: bool, files: usize }

impl BriefText {
    fn of(m: &chat::Message, files: usize) -> Self {
        let (text,cut) = Short::text(&m.text,m.long);
        Self { text, cut, files }
    }
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefPreview { id: String, #[serde(flatten)] preview: BriefText }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefLine {
    id: LineId, title: Short, state: work::LineState, repository: RepositoryId,
    branch: Short, handoff: Option<BriefPreview>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefTask {
    id: TaskId, title: Short, kind: work::Kind, state: work::TaskState,
    agent: Option<String>, blind: bool, line: LineId, delivery: Option<BriefPreview>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefFinding { id: String, task: TaskId, level: work::Level, body: BriefBody }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefNote { task: TaskId, text: Short }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
struct BriefMember { #[serde(flatten)] agent: BriefAgent, state: agents::AgentState }

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct LeadBrief {
    agent: BriefAgent,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<BriefRules>>", optional)]
    rules: Vec<BriefRules>,
    state: agents::AgentState, project: String, project_title: Short,
    intent: String, title: Short, goal: BriefBody, brief: Option<BriefBody>, model: BriefModel,
    source: Option<BriefBody>, supersedes: Option<String>, split_from: Option<String>,
    repositories: BriefList<BriefPaths>, local: Short, harnesses: BriefList<BriefHarness>,
    team: work::TeamState, lines: BriefList<BriefLine>, tasks: BriefList<BriefTask>,
    decider: work::Decider, findings: BriefList<BriefFinding>, finding_tasks: BriefList<TaskId>,
    gates: BriefList<BriefGate>, approvals: BriefList<BriefApproval>, questions: BriefList<BriefQuestion>, merge_yes: MergeYes, merges: BriefList<BriefMerge>,
    agents: BriefList<BriefMember>, waiting: BriefList<BriefMessage>, recent: Vec<BriefMessage>, notes: Vec<BriefNote>,
}

impl LeadBrief {
    fn new(l: brief::Lead) -> Self {
        let i = l.intent;
        let dir = std::path::Path::new(&l.agent.start.as_ref().expect("a caller has a start").dir);
        let path = |p: &std::path::Path| Short::new(&p.to_string_lossy());
        let repositories = list(l.repositories,|r| {
            let places = projects::places(dir,&r,&l.team.machine);
            BriefPaths { id:r.id, name:Short::new(&r.name), base:places.as_ref().map(|p| path(&p.base)),
                worktrees:places.as_ref().map(|p| path(&p.worktrees)) }
        });
        let preview = |id: chat::MessageId| {
            let (m,files) = &l.previews[&id];
            BriefPreview { id:id.to_string(), preview:BriefText::of(m,*files) }
        };
        let mut tail: Vec<_> = l.findings.iter().skip(brief::ROWS).map(|f| f.task.clone()).collect();
        tail.dedup(); // Findings of a task are consecutive.
        Self {
            agent:identity(&l.agent), rules:l.rules, state:l.agent.state, project:i.project.to_string(), project_title:Short::new(&l.project),
            intent:i.id.to_string(), title:Short::new(&i.title), goal:body(&i.goal), brief:i.brief.as_deref().map(body),
            model:BriefModel { harness:Short::new(&i.lead.harness),model:i.lead.model.as_deref().map(Short::new) },
            supersedes:i.supersedes.map(|s| s.to_string()), split_from:i.split_from.map(|s| s.to_string()),
            source:l.source.as_deref().map(body), repositories, local:path(&dir.join(".local")),
            harnesses:list(l.harnesses.iter(), harness), team:l.team.state,
            lines:list(l.lines,|r| BriefLine { id:r.id, title:Short::new(&r.title), state:r.state,
                repository:r.repository, branch:Short::new(&r.branch), handoff:r.handoff.map(preview) }),
            tasks:list(l.tasks,|t| BriefTask { id:t.id,title:Short::new(&t.title),kind:t.kind,state:t.state,
                agent:t.agent.map(|a| a.to_string()),blind:t.blind,line:t.line,delivery:t.delivery.map(preview) }),
            decider:i.findings,findings:list(l.findings,|f| BriefFinding { id:f.id.to_string(),task:f.task,level:f.level,body:body(&f.text) }),
            finding_tasks:list(tail,|t|t),
            gates:list(l.gates,|t| BriefGate { id:t.id,intent:t.intent,title:Short::new(&t.title) }),
            approvals:list(l.approvals,|a| BriefApproval { id:a.id,agent:a.agent }),
            questions:questions(l.questions),
            merge_yes:l.merge_yes, merges:list(l.merges,merge),
            agents:list(l.agents,|a| BriefMember { agent:identity(&a),state:a.state }),
            waiting:BriefList { items:l.messages.waiting.into_iter().map(message).collect(),more:l.messages.more_waiting },
            recent:l.messages.recent.into_iter().map(message).collect(),
            notes:l.notes.into_iter().map(|n| BriefNote { task:n.task.expect("task notes only"),text:Short::new(&n.text) }).collect(),
        }
    }
}
