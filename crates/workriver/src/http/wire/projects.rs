//! Projects, their repositories, rules, schedules and machines, and to-dos, as the API answers
//! them (R1 to R3, R21, R28).

use serde::Serialize;
use ts_rs::TS;

use super::chat::Said;
use super::ms;
use crate::ids::{RepositoryId, RulesId, ScheduleId, TodoId};
use crate::projects::{self, Audience, MachineState, MergeYes, ProjectState, RepositoryState, ScheduleRule, ScheduleState, Size, TodoState};
use crate::views::{self, needs};

/// What an agent runs: its harness, and the model if one was named.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Model {
    pub harness: String,
    pub model: Option<String>,
}

impl From<&projects::Model> for Model {
    fn from(m: &projects::Model) -> Model {
        Model { harness: m.harness.clone(), model: m.model.clone() }
    }
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Project {
    pub id: String,
    pub title: String,
    pub state: ProjectState,
    pub manager: Model,
    pub lead: Model,
    pub merge_yes: MergeYes,
}

impl From<&projects::ProjectView> for Project {
    fn from(p: &projects::ProjectView) -> Project {
        Project { id: p.id.to_string(), title: p.title.clone(), state: p.state, manager: (&p.manager).into(), lead: (&p.lead).into(), merge_yes: p.merge_yes }
    }
}

/// Where a repository's code is.
#[derive(Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Source {
    Remote { url: String },
    Local { path: String, machine: String },
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Repository {
    pub id: RepositoryId,
    pub project: String,
    pub name: String,
    pub source: Source,
    pub state: RepositoryState,
}

impl From<&projects::Repository> for Repository {
    fn from(r: &projects::Repository) -> Repository {
        let source = match &r.source {
            projects::Source::Remote { url } => Source::Remote { url: url.clone() },
            projects::Source::Local { path, machine } => Source::Local { path: path.clone(), machine: machine.to_string() },
        };
        Repository { id: r.id.clone(), project: r.project.to_string(), name: r.name.clone(), source, state: r.state }
    }
}

/// One of a project's three texts of rules (R2b): the version in force, and the suggestion that
/// waits for the user.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Rules {
    pub audience: Audience,
    /// 0: this text was never in force. A text the user emptied keeps its number.
    pub version: i64,
    pub text: String,
    /// When that version came in force; none at version 0.
    pub since: Option<String>,
    pub suggestion: Option<RulesSuggestion>,
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct RulesSuggestion {
    pub id: RulesId,
    /// The version it becomes when it is accepted.
    pub no: i64,
    pub text: String,
    /// Who suggested it.
    pub agent: String,
    /// Its message, with the reason, in the project's channel.
    pub message: String,
}

impl From<&projects::TextRules> for Rules {
    fn from(r: &projects::TextRules) -> Rules {
        let suggestion = r.proposed.as_ref().and_then(|p| {
            let by = p.suggested.as_ref()?;
            Some(RulesSuggestion { id: p.id.clone(), no: p.no, text: p.text.clone(), agent: by.agent.to_string(), message: by.message.to_string() })
        });
        Rules { audience: r.audience, version: r.version(), text: r.text().to_string(), since: r.in_force.as_ref().map(|f| f.updated_at.clone()), suggestion }
    }
}

/// A schedule of a project, or one its manager suggests (R28).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Schedule {
    pub id: ScheduleId,
    /// The instruction, whole.
    pub text: String,
    pub rule: ScheduleRule,
    pub state: ScheduleState,
    /// When the next run is due; none while it is paused. Past: it waits for the last run to
    /// end, or is about to be sent.
    pub next_at_ms: Option<u64>,
    pub last: Option<LastRun>,
    /// Whose words it is: of a suggestion the user has not accepted. Once accepted, it is the
    /// user's.
    pub suggested: Option<ScheduleBy>,
}

/// Who suggested a schedule.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct ScheduleBy {
    pub agent: String,
    /// Its message, with the reason, in the project's channel.
    pub message: String,
}

/// A schedule's last run: its message, when it was sent, and what became of it. `said.word` says
/// whether it has ended, `said.take_back` that it was asked back.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct LastRun {
    pub message: String,
    pub sent_at: String,
    pub said: Said,
}

impl From<&views::ScheduleParts> for Schedule {
    fn from(p: &views::ScheduleParts) -> Schedule {
        let s = &p.schedule;
        let last = p.last.as_ref().map(|(m, said)| LastRun { message: m.id.to_string(), sent_at: m.created_at.clone(), said: said.into() });
        // One that was in force counts from a time.
        let by = s.suggested.as_ref().filter(|_| s.counts_from.is_none());
        let suggested = by.map(|by| ScheduleBy { agent: by.agent.to_string(), message: by.message.to_string() });
        Schedule { id: s.id.clone(), text: s.text.clone(), rule: s.rule.clone(), state: s.state, next_at_ms: s.next_at.as_ref().map(ms), last, suggested }
    }
}

/// A harness row of a machine (R3): what was found, its version, the behaviour test's result
/// and when its quota was last seen used up.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Harness {
    pub harness: String,
    pub path: Option<String>,
    pub version: Option<String>,
    /// JSON text, as the harness said it.
    pub models: Option<String>,
    pub seen_at_ms: u64,
    pub passed_version: Option<String>,
    pub check_result: Option<String>,
    pub check_summary: Option<String>,
    pub checked_at_ms: Option<u64>,
    pub quota_seen_at_ms: Option<u64>,
}

impl From<&crate::agents::Harness> for Harness {
    fn from(h: &crate::agents::Harness) -> Harness {
        Harness {
            harness: h.harness.clone(),
            path: h.path.clone(),
            version: h.version.clone(),
            models: h.models.clone(),
            seen_at_ms: ms(&h.seen_at),
            passed_version: h.passed_version.clone(),
            check_result: h.check_result.clone(),
            check_summary: h.check_summary.clone(),
            checked_at_ms: h.checked_at.as_ref().map(ms),
            quota_seen_at_ms: h.quota_seen_at.as_ref().map(ms),
        }
    }
}

/// A harness of a machine whose sign-in expired, while an agent there is not closed.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct SignIn {
    pub harness: String,
    pub since_ms: u64,
    pub agents: u32,
}

/// A machine's harness that agents there cannot use now, for the reason its list says ("needs
/// you"): since when, and how many agents.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct MachineUnusable {
    pub machine: String,
    pub harness: String,
    pub since_ms: u64,
    pub agents: u32,
}

impl From<&needs::Unusable> for MachineUnusable {
    fn from(s: &needs::Unusable) -> MachineUnusable {
        MachineUnusable { machine: s.machine.to_string(), harness: s.harness.clone(), since_ms: ms(&s.since), agents: s.agents }
    }
}

/// A machine cut off with work waiting: since when, and how many agents, the starts it has not
/// taken included.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct MachineCutOff {
    pub machine: String,
    pub name: String,
    pub since_ms: u64,
    pub agents: u32,
}

impl From<&needs::CutOff> for MachineCutOff {
    fn from(c: &needs::CutOff) -> MachineCutOff {
        MachineCutOff { machine: c.machine.to_string(), name: c.name.clone(), since_ms: ms(&c.since), agents: c.agents }
    }
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct MachineRefusal {
    at_ms: u64,
    reason: crate::http::answer::Refused,
}

impl From<crate::link::server::Refusal> for MachineRefusal {
    fn from(r: crate::link::server::Refusal) -> Self {
        let refusal = crate::http::answer::Refusal::from(crate::access::Error::Invalid(r.reason));
        Self { at_ms: ms(&r.at), reason: refusal.body().refused }
    }
}

/// A machine (R3) with its harness rows; in the user's answer, its harnesses' expired
/// sign-ins too.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub state: MachineState,
    pub version: Option<String>,
    pub connected: bool,
    pub ever_connected: bool,
    pub heard_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub connection_refused: Option<MachineRefusal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub command_refused: Option<MachineRefusal>,
    /// The name it gives ssh for the always-on machine.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ssh: Option<String>,
    /// Its data directory, for the command that upgrades it. Null when install.sh would not take it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub data: Option<Option<String>>,
    pub harnesses: Vec<Harness>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sign_in: Option<Vec<SignIn>>,
    /// The sweeps a removed machine left without an answer.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<super::inputs::Sweep>>", optional)]
    pub unanswered: Vec<super::inputs::Sweep>,
}

impl From<&views::MachineParts> for Machine {
    fn from(m: &views::MachineParts) -> Machine {
        let x = &m.machine;
        let sign_in = m.sign_in.as_ref().map(|s| s.iter().map(|r| SignIn { harness: r.harness.clone(), since_ms: ms(&r.since), agents: r.agents }).collect());
        Machine { id: x.id.to_string(), name: x.name.clone(), state: x.state,
            connected: false, ever_connected: x.command_table.is_some(), heard_at_ms: x.heard_at.as_ref().map(ms), version: x.version.clone(),
            connection_refused: None, command_refused: None, ssh: None, data: None, harnesses: m.harnesses.iter().map(Harness::from).collect(), sign_in,
            unanswered: m.unanswered.iter().map(|s| super::inputs::Sweep::of(s, true)).collect() }
    }
}

/// Who added a to-do: the user, or an agent (the manager).
#[derive(Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum AddedBy {
    User,
    Agent { agent: String },
}

/// A to-do as R21 returns it: who added it, when it was made and last written (an archived
/// one's `updated_at` is when it was archived).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Todo {
    pub id: TodoId,
    pub project: String,
    pub title: String,
    pub text: String,
    pub size: Option<Size>,
    pub rank: i64,
    pub added_by: AddedBy,
    pub state: TodoState,
    pub intent: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<&projects::Todo> for Todo {
    fn from(t: &projects::Todo) -> Todo {
        let added_by = match &t.added_by {
            projects::AddedBy::Human => AddedBy::User,
            projects::AddedBy::Agent(id) => AddedBy::Agent { agent: id.to_string() },
        };
        Todo {
            id: t.id.clone(),
            project: t.project.to_string(),
            title: t.title.clone(),
            text: t.text.clone(),
            size: t.size,
            rank: t.rank,
            added_by,
            state: t.state,
            intent: t.intent.as_ref().map(ToString::to_string),
            created_at: t.created_at.clone(),
            updated_at: t.updated_at.clone(),
        }
    }
}
