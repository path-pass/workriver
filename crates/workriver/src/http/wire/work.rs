//! An intent's work as the API answers it: the intent (R4), its team (R5), its lines (R6),
//! its tasks with what they hold (R7), and a gate's answers (R24).

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;

use super::chat::{Attachment, Said};
use super::inputs::GateAnswer;
use super::projects::Model;
use crate::inputs;
use crate::files::Owner;
use crate::ids::{EvidenceId, FindingId, LineId, NoteId, TaskId};
use crate::projects::Size;
use crate::views::TaskParts;
use crate::work::{self, FindingState, GateResult, IntentState, Kind, LineState, Level, Outcome, TaskState, TeamState};

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Intent {
    pub id: String,
    pub project: String,
    pub no: i64,
    pub title: String,
    pub goal: String,
    pub state: IntentState,
    pub rank: i64,
    pub size: Option<Size>,
    pub machine: Option<String>,
    pub brief: Option<String>,
    pub lead: Model,
    pub supersedes: Option<String>,
    pub split_from: Option<String>,
    pub close_note: Option<String>,
    /// Who decides its findings.
    pub findings: work::Decider,
}

impl From<&work::Intent> for Intent {
    fn from(i: &work::Intent) -> Intent {
        Intent {
            id: i.id.to_string(),
            project: i.project.to_string(),
            no: i.no,
            title: i.title.clone(),
            goal: i.goal.clone(),
            state: i.state,
            rank: i.rank,
            size: i.size,
            machine: i.machine.as_ref().map(ToString::to_string),
            brief: i.brief.clone(),
            lead: (&i.lead).into(),
            supersedes: i.supersedes.as_ref().map(ToString::to_string),
            split_from: i.split_from.as_ref().map(ToString::to_string),
            close_note: i.close_note.clone(),
            findings: i.findings,
        }
    }
}

/// A team, with `lead`, its intent's teamlead: the role's row, read by its role.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Team {
    pub id: String,
    pub intent: String,
    pub machine: String,
    pub state: TeamState,
    pub lead: String,
    pub tried: i64,
    pub fail_reason: Option<String>,
    pub handoff: Option<String>,
}

impl Team {
    pub fn of(t: &work::Team, lead: &crate::ids::AgentId) -> Team {
        Team {
            id: t.id.to_string(),
            intent: t.intent.to_string(),
            machine: t.machine.to_string(),
            state: t.state,
            lead: lead.to_string(),
            tried: t.tried,
            fail_reason: t.fail_reason.clone(),
            handoff: t.handoff.as_ref().map(ToString::to_string),
        }
    }
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Line {
    pub id: LineId,
    pub intent: String,
    pub no: i64,
    pub title: String,
    pub repository: Option<String>,
    pub branch: Option<String>,
    pub base: Option<String>,
    pub worktree: Option<String>,
    pub state: LineState,
    pub handoff: Option<String>,
}

impl From<&work::Line> for Line {
    fn from(l: &work::Line) -> Line {
        Line {
            id: l.id.clone(),
            intent: l.intent.to_string(),
            no: l.no,
            title: l.title.clone(),
            repository: l.repository.as_ref().map(ToString::to_string),
            branch: l.branch.clone(),
            base: l.base.clone(),
            worktree: l.worktree.clone(),
            state: l.state,
            handoff: l.handoff.as_ref().map(ToString::to_string),
        }
    }
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Evidence {
    pub id: EvidenceId,
    pub task: TaskId,
    pub by: String,
    pub command: String,
    pub result: String,
    pub outcome: Option<Outcome>,
    /// Its files, in the task's own read; absent when it has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Attachment>>")]
    pub files: Vec<Attachment>,
}

impl From<&work::Evidence> for Evidence {
    fn from(e: &work::Evidence) -> Evidence {
        Evidence { id: e.id.clone(), task: e.task.clone(), by: e.by.to_string(), command: e.command.clone(), result: e.result.clone(), outcome: e.outcome, files: Vec::new() }
    }
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Finding {
    pub id: FindingId,
    pub task: TaskId,
    pub no: i64,
    pub level: Level,
    pub text: String,
    /// What happens if it is left.
    pub impact: String,
    /// Where it shows: file paths, as text.
    pub places: Vec<String>,
    /// What its reviewer suggests be decided.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub suggestion: Option<work::Suggestion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub external: Option<work::External>,
    pub state: FindingState,
    pub decided_note: Option<String>,
    /// Whose the decision is, `user` or an agent's id, and when.
    pub decided_by: Option<String>,
    pub decided_at: Option<String>,
    /// What it was before the user changed it.
    pub decided_before: Option<FindingState>,
    /// Its level and its place within it, `P2-1`.
    pub name: String,
    /// Every task it caused: in its review's own read.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub leads_to: Option<Vec<TaskId>>,
    /// The same for a command line of an earlier build, which knows of one (`one_of`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub fix_task: Option<String>,
    /// Its files, in the task's own read; absent when it has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Attachment>>")]
    pub files: Vec<Attachment>,
    /// What was added to it, oldest first, in the task's own read; absent when nothing was.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Note>>")]
    pub notes: Vec<Note>,
}

/// What a command line of an earlier build, which knows of one only, is given of `all`: the one;
/// of several, in its place, that it must be updated to show them. It prints this as it is.
fn one_of<T: ToString>(all: &[T]) -> Option<String> {
    match all {
        [] => None,
        [one] => Some(one.to_string()),
        _ => Some(format!("(one of {}: this workriver is too old to show them; update it, then read this again)", all.len())),
    }
}

fn by(b: &work::By) -> String {
    match b {
        work::By::Human => "user".into(),
        work::By::Agent(a) => a.to_string(),
    }
}

impl From<&work::Finding> for Finding {
    fn from(f: &work::Finding) -> Finding {
        Finding { id: f.id.clone(), task: f.task.clone(), no: f.no, level: f.level, text: f.text.clone(), impact: f.impact.clone(), places: f.places.clone(), suggestion: f.suggestion.clone(), external: f.external.clone(), state: f.state, decided_note: f.decided_note.clone(), decided_by: f.decided_by.as_ref().map(by), decided_at: f.decided_at.clone(), decided_before: f.decided_before, name: f.name(), leads_to: None, fix_task: None, files: Vec::new(), notes: Vec::new() }
    }
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Note {
    pub id: NoteId,
    pub intent: String,
    pub task: Option<TaskId>,
    /// `user` or an agent's id.
    pub by: String,
    pub text: String,
    /// When it was added.
    pub at: String,
    /// Its files, in the task's own read; absent when it has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Attachment>>")]
    pub files: Vec<Attachment>,
}

impl From<&work::Note> for Note {
    fn from(n: &work::Note) -> Note {
        Note { id: n.id.clone(), intent: n.intent.to_string(), task: n.task.clone(), by: by(&n.by), text: n.text.clone(), at: n.at.clone(), files: Vec::new() }
    }
}

/// A task as an intent's list gives it (R7; R8 for a blind worker, its one task): what the
/// flow, the agents view, a thread's head and `@` completion read of it. Everything else is
/// the detail's ([`TaskDetail`], `GET /api/tasks/{id}`).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct TaskRow {
    pub id: TaskId,
    pub intent: String,
    pub no: i64,
    pub line: Option<LineId>,
    pub kind: Kind,
    /// A review's or a gate's own kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub subkind: Option<String>,
    pub title: String,
    pub state: TaskState,
    pub agent: Option<String>,
    pub blind: bool,
    /// A gate that offers options: it asks which, not whether.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub choice: bool,
    /// The tasks it comes after, the main one first.
    pub after: Vec<TaskId>,
    /// The main one of them: the first that was named when the task was made.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub main: Option<TaskId>,
    /// In an intent's list: an implement task delivered with no check run.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub untested: bool,
}

impl TaskRow {
    fn of(t: &work::Task, after: &[TaskId], main: Option<&TaskId>) -> TaskRow {
        TaskRow {
            id: t.id.clone(),
            intent: t.intent.to_string(),
            no: t.no,
            line: t.line.clone(),
            kind: t.kind,
            subkind: t.subkind.clone(),
            title: t.title.clone(),
            state: t.state,
            agent: t.agent.as_ref().map(ToString::to_string),
            blind: t.blind,
            choice: !t.options.is_empty(),
            after: after.to_vec(),
            main: main.cloned(),
            untested: false,
        }
    }
}

impl From<&work::TaskRow> for TaskRow {
    fn from(r: &work::TaskRow) -> TaskRow {
        TaskRow { untested: r.untested, ..TaskRow::of(&r.task, &r.after, r.main.as_ref()) }
    }
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Dropped {
    /// `user` or an agent's id.
    pub by: String,
    pub at: String,
    pub why: String,
}

/// A task whole (R7; R8 for a blind worker: what `work` left of it is what is here): its row
/// and what it holds.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct TaskDetail {
    #[serde(flatten)]
    pub row: TaskRow,
    pub text: String,
    pub thread_root: String,
    /// Who made it, `user` or an agent's id; absent for a blind worker.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub made_by: Option<String>,
    pub made_at: String,
    /// Who dropped it, when, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub dropped: Option<Dropped>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub started_at: Option<String>,
    /// When it was first delivered.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub delivered_at: Option<String>,
    pub reviews: Option<TaskId>,
    pub reviewed_sha: Option<String>,
    /// The design it was said to revise.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub revises: Option<TaskId>,
    pub causes: Vec<FindingId>,
    /// The findings that caused it, whole, when they are several: in the task's own read, for a reader of their
    /// reviews. One alone is `cause_finding`: each is sent once, whatever its size.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Finding>>")]
    pub cause_findings: Vec<Finding>,
    /// `causes` for a command line of an earlier build, which knows of one (`one_of`).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub cause: Option<String>,
    /// The one finding that caused it, whole; as an earlier build knows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cause_finding: Option<Box<Finding>>,
    pub asked: Option<Model>,
    pub ran_model: Option<String>,
    pub delivery: Option<String>,
    /// When its delivery was last corrected; absent for a blind worker.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub amended_at: Option<String>,
    pub result: Option<GateResult>,
    /// A gate's options, in the order given, and the one picked (`other`: none of them).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<work::GateOption>>")]
    pub options: Vec<work::GateOption>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub picked: Option<String>,
    pub delivery_note: Option<String>,
    /// The files of its delivery, in the task's own read; absent when it has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Attachment>>")]
    pub delivery_files: Vec<Attachment>,
    pub evidence: Vec<Evidence>,
    pub findings: Vec<Finding>,
    pub notes: Vec<Note>,
    pub predecessor_dropped: bool,
    /// A gate's answers, each with its receipt, when they are its part (R24).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub answers: Option<Vec<GateAnswer>>,
    /// What was designed and found before it, in the task's own read; absent when there is none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Earlier>>")]
    pub earlier: Vec<Earlier>,
    /// Of a `decide` gate that waits or is answered, in its own read: what it asks the user
    /// about, as written when it began to wait; empty: no delivered design. `earlier` is then
    /// what it does not ask about.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub asks: Option<Vec<Earlier>>,
    // The delivery is longer than the beginning returned with the task.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub delivery_long: Option<bool>,
    /// Of a review, in its own read: it started on a delivery that was amended since; else absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub read_earlier: Option<bool>,
    /// Of a delivered design, in its own read; none for a blind worker.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub standing: Option<Standing>,
}

/// A design that revises another, by its title.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Revision {
    pub task: TaskId,
    pub title: String,
}

impl From<&work::Revision> for Revision {
    fn from(r: &work::Revision) -> Revision {
        Revision { task: r.task.clone(), title: r.title.clone() }
    }
}

/// A design or research delivered before a task (task-panel.md 2.15).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts", optional_fields)]
pub struct Earlier {
    pub task: TaskId,
    pub kind: Kind,
    pub title: String,
    /// The agent that delivered it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The note is longer than the beginning given.
    pub note_long: bool,
    pub files: Vec<Attachment>,
    /// The gate that asks the user about a design, and whether the user confirmed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate: Option<TaskId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confirmed: Option<bool>,
    /// It was amended after that gate began to wait, which asks about the delivery before; else absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amended_since: Option<bool>,
    /// The task that is read reviews it, or revises it.
    pub under_review: bool,
    pub revises: bool,
    /// The delivered design that stands in its place, and the one at work on a newer version.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<Revision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_work: Option<Revision>,
    /// The design it revises itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub in_place_of: Option<TaskId>,
}

impl Earlier {
    fn of(e: &work::Earlier, files: &[crate::files::Attachment]) -> Earlier {
        Earlier {
            task: e.task.clone(),
            kind: e.kind,
            title: e.title.clone(),
            by: e.by.as_ref().map(ToString::to_string),
            delivery: e.delivery.as_ref().map(ToString::to_string),
            note: e.note.as_ref().map(|(text, _)| text.clone()),
            note_long: e.note.as_ref().is_some_and(|(_, long)| *long),
            files: files.iter().map(Attachment::from).collect(),
            gate: e.gate.clone(),
            confirmed: e.confirmed,
            amended_since: e.amended_since.then_some(true),
            under_review: e.under_review,
            revises: e.revises,
            replaced_by: e.replaced_by.as_ref().map(Revision::from),
            at_work: e.at_work.as_ref().map(Revision::from),
            in_place_of: e.in_place_of.clone(),
        }
    }
}

/// How a delivered design stands: the latest gate that asks the user about it and what was
/// answered, as a later task is told of it, the delivered design that stands in its place, and the
/// one at work on a newer version. Their names are in the answer's `names`.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Standing {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub gate: Option<TaskId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub confirmed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub amended_since: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub replaced_by: Option<TaskId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub at_work: Option<TaskId>,
}

impl From<&work::Earlier> for Standing {
    fn from(e: &work::Earlier) -> Standing {
        Standing { gate: e.gate.clone(), confirmed: e.confirmed, amended_since: e.amended_since.then_some(true), replaced_by: e.replaced_by.as_ref().map(|r| r.task.clone()), at_work: e.at_work.as_ref().map(|r| r.task.clone()) }
    }
}

impl From<&work::TaskDetail> for TaskDetail {
    fn from(d: &work::TaskDetail) -> TaskDetail {
        let t = &d.task;
        TaskDetail {
            row: TaskRow::of(t, &d.after, d.main.as_ref()),
            text: t.text.clone(),
            thread_root: t.thread_root.to_string(),
            made_by: t.made_by.as_ref().map(by),
            made_at: t.times.made.clone(),
            dropped: t.dropped.as_ref().map(|d| Dropped { by: by(&d.by), at: d.at.clone(), why: d.why.clone() }),
            started_at: t.times.started.clone(),
            delivered_at: t.times.delivered.clone(),
            reviews: t.reviews.clone(),
            reviewed_sha: t.reviewed_sha.clone(),
            revises: t.revises.clone(),
            causes: t.causes.clone(),
            cause_findings: Vec::new(),
            cause: one_of(&t.causes),
            cause_finding: None,
            asked: t.asked.as_ref().map(Model::from),
            ran_model: t.ran_model.clone(),
            delivery: t.delivery.as_ref().map(ToString::to_string),
            amended_at: t.amended.clone(),
            result: t.result,
            options: t.options.clone(),
            picked: t.picked.clone(),
            delivery_note: d.delivery_note.clone(),
            delivery_long: d.delivery_long.then_some(true),
            delivery_files: Vec::new(),
            evidence: d.evidence.iter().map(Evidence::from).collect(),
            findings: d.findings.iter().map(Finding::from).collect(),
            notes: d.notes.iter().map(Note::from).collect(),
            predecessor_dropped: d.predecessor_dropped,
            answers: None,
            earlier: Vec::new(),
            asks: None,
            read_earlier: None,
            standing: None,
        }
    }
}

impl From<&TaskParts> for TaskDetail {
    fn from(t: &TaskParts) -> TaskDetail {
        let led_to = |f: &work::Finding| t.led_to.as_ref().map(|l| l.get(&f.id).cloned().unwrap_or_default());
        let answer = |a: &inputs::GateAnswer| {
            let told = a.receipt.as_ref().ok().and_then(|m| t.told.get(m));
            GateAnswer { files: told.map(|(files, ..)| files.iter().map(Attachment::from).collect()), said: told.and_then(|(_, said, _)| said.as_ref().map(Said::from)), told: told.and_then(|(.., text)| text.clone()), ..GateAnswer::from(a) }
        };
        let files = |of: Owner| t.files.get(&of).map(|f| f.iter().map(Attachment::from).collect()).unwrap_or_default();
        let note = |n: &work::Note| Note { files: files(Owner::Note(n.id.clone())), ..Note::from(n) };
        let added = |f: &work::Finding| t.detail.additions.iter().chain(&t.cause_notes).filter(|n| n.finding.as_ref() == Some(&f.id)).map(note).collect();
        let finding = |f: &work::Finding| Finding { files: files(Owner::Finding(f.id.clone())), notes: added(f), ..Finding::from(f) };
        TaskDetail {
            delivery_files: t.detail.task.delivery.clone().map(|m| files(Owner::Message(m))).unwrap_or_default(),
            evidence: t.detail.evidence.iter().map(|e| Evidence { files: files(Owner::Evidence(e.id.clone())), ..Evidence::from(e) }).collect(),
            answers: t.answers.as_ref().map(|a| a.iter().map(answer).collect()),
            notes: t.detail.notes.iter().map(note).collect(),
            cause_findings: if t.causes.len() > 1 { t.causes.iter().map(finding).collect() } else { Vec::new() },
            cause_finding: if let [one] = &t.causes[..] { Some(Box::new(finding(one))) } else { None },
            earlier: t.earlier.iter().map(|(e, files)| Earlier::of(e, files)).collect(),
            asks: t.asks.as_ref().map(|a| a.iter().map(|(e, files)| Earlier::of(e, files)).collect()),
            read_earlier: t.read_earlier.then_some(true),
            standing: t.own.as_ref().map(Standing::from),
            findings: t.detail.findings.iter().map(|f| { let to = led_to(f); Finding { fix_task: to.as_deref().and_then(one_of), leads_to: to, ..finding(f) } }).collect(),
            ..TaskDetail::from(&t.detail)
        }
    }
}

/// An intent's tasks counted by state (R7): each state it has.
pub type TaskCounts = BTreeMap<TaskState, i64>;

pub fn task_counts(counts: &[(TaskState, i64)]) -> TaskCounts {
    counts.iter().copied().collect()
}
