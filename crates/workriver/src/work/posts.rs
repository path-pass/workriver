//! `work`'s [`Posts`] over the chat crate (chat.md 6 and 7). Each message is posted in the
//! unit that writes its record, routed there by `access`, and carries the record it shows.
//! A record card has no recipient; a notice has its one. Who posts is the [`Poster`] the
//! command made where it opened the unit: its scope, its turn (certain, or none: chat.md 4;
//! workriver's own posts none). A message to an agent or a role has its delivery written by
//! chat in the same unit; a card, or a message to the user, has none.

use workriver_chat::{Channel, Chat, ChatStore, Quiet, RecordRef};

use super::{Finding, Posts, WorkStore, team_of};
use crate::access::chat::{self, Place, PlaceFacts, Poster, Recipient};
use crate::access::{AgentRef, Error};
use crate::ids::{FindingId, IntentId, LineId, MessageId, RulesId, ScheduleId, TaskId, TeamId, TodoId};
use crate::projects::ProjectsStore;

/// The kind of record a card shows (page.md 8), as the chat crate stores it and the wire
/// names it: one list, of every module's posts. A task's kinds name its event, not only the
/// task, so the page draws the card without reading who sent it to whom; each carries the
/// task (R7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum RecordKind {
    /// A task made: its thread's root.
    Task,
    Assigned,
    Delivered,
    /// A gate waits for the user.
    Gate,
    /// A gate answered, to the teamlead, or to the agent whose task it was put before.
    GateAnswered,
    Finding,
    /// Something was added to what a task asks.
    TaskNoted,
    /// A task that is no longer needed.
    TaskDropped,
    /// A gate put before a task, in that task's thread; the record is the gate.
    TaskHeld,
    /// Something was added to a finding.
    FindingNoted,
    /// The user decided a finding, to the teamlead; once its team has finished, to the manager too.
    FindingDecided,
    /// A line closed, with its handoff.
    Line,
    /// A team finished, with its handoff.
    Team,
    Intent,
    /// A to-do started.
    Todo,
    /// A text of the project's rules: the manager suggests it, or it came in force, or was
    /// declined.
    Rules,
    /// A run of a schedule: workriver's message to the manager, with the instruction.
    Schedule,
    /// A schedule the manager suggests, or what the user answered. Never a run.
    ScheduleSuggestion,
    MergeRequest,
    MergeResult,
    /// A change was found in its base with no yes of the user's; the record is the line.
    FoundMerged,
    /// A system message about an agent.
    Agent,
    Approval,
    /// What an agent asks the user and does not wait for; the record is the agent.
    Question,
    /// Something the user sent that did not get through.
    DeliveryFailed,
}

impl RecordKind {
    /// Its name, as stored and as on the wire: serde's, the one spelling.
    pub fn code(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(str::to_string)).expect("a unit variant is written as its name")
    }

    /// The kind a stored name is, if it is one.
    pub fn of(code: &str) -> Option<RecordKind> {
        serde_json::from_value(serde_json::Value::String(code.to_string())).ok()
    }

    /// The record of this kind with this id, as a message carries it.
    pub fn record(self, id: impl ToString) -> RecordRef {
        RecordRef { kind: self.code(), id: id.to_string(), said: None }
    }

    /// One of a task's events, whose card carries the task.
    pub fn is_task(self) -> bool {
        matches!(self, RecordKind::Task | RecordKind::Assigned | RecordKind::Delivered | RecordKind::Gate | RecordKind::GateAnswered | RecordKind::TaskNoted | RecordKind::TaskDropped | RecordKind::TaskHeld)
    }
}

/// What an agent reads under the head of a run that the user asked back: never in the run's own
/// text, which can be cut. Nobody asks back another message on that record.
pub(crate) fn asked_back(m: &workriver_chat::Message) -> Option<&'static str> {
    let run = m.record.as_ref().is_some_and(|r| RecordKind::of(&r.kind) == Some(RecordKind::Schedule));
    (run && m.void_requested).then_some("The user asked this run back: start nothing from it.")
}

/// `work`'s posts written through `chat`. `node` puts it together.
pub struct ChatPosts<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
}

/// One post: where, what, about which record; a notice also to whom.
struct Post<'p> {
    place: &'p Place,
    agent: Option<&'p AgentRef>,
    text: &'p str,
    kind: RecordKind,
    id: String,
}

impl<B: ChatStore + WorkStore + ProjectsStore> ChatPosts<'_, B> {
    /// A notice to an agent or a role, routed by `access`: chat writes its delivery in the
    /// same unit.
    fn post(&self, unit: &mut B::Unit<'_>, by: &Poster, to: Recipient, p: Post<'_>) -> Result<MessageId, Error> {
        let team = match &p.place.channel {
            Channel::Intent(i) => team_of(self.b, B::view(unit), i)?,
            Channel::Project(_) => None,
        };
        let routed = chat::routing(&by.scope, p.place, Some(&to), &PlaceFacts { team }, p.agent)?;
        let record = p.kind.record(p.id);
        Ok(routed.post(self.chat, unit, &by.scope, p.place.clone(), p.text, Some(record), None)?)
    }

    /// A record card has no recipient or delivery.
    fn card(&self, unit: &mut B::Unit<'_>, by: &Poster, p: Post<'_>) -> Result<MessageId, Error> {
        let record = p.kind.record(p.id);
        Ok(self.chat.post_quiet(unit, &by.scope, p.place.clone(), p.text, Quiet::Nobody, Some(record), None)?)
    }
}

impl<B: ChatStore + WorkStore + ProjectsStore> Posts<B> for ChatPosts<'_, B> {
    fn task_made(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, task: &TaskId) -> Result<MessageId, Error> {
        self.card(unit, by, Post { place: channel, agent: None, text: "A task was created.", kind: RecordKind::Task, id: task.to_string() })
    }

    fn assigned(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, agent: &AgentRef) -> Result<MessageId, Error> {
        let text = "Assigned to you.\nUse the task id above for T. Run `workriver task start T` if todo, \
                    then `workriver task show T --full`, and read each input it names with `workriver output show ID`. Record each check you run with \
                    `workriver task evidence T --command CHECK --result RESULT --passed` (or `--failed`). After the work, \
                    deliver as the end of `task show` says. See `workriver guide task`.";
        self.post(unit, by, Recipient::Agent(agent.id.clone()), Post { place: thread, agent: Some(agent), text, kind: RecordKind::Assigned, id: task.to_string() })
    }

    fn given_away(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, former: &AgentRef) -> Result<MessageId, Error> {
        let text = format!("Task {task} is no longer yours: it was given to another agent. Stop work on it. Leave everything in place, \
                            work not committed too: neither commit nor discard it. Say in this thread which directory and which branch it is in.");
        self.post(unit, by, Recipient::Agent(former.id.clone()), Post { place: thread, agent: Some(former), text: &text, kind: RecordKind::Agent, id: former.id.to_string() })
    }

    fn delivered(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, text: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Recipient::Teamlead, Post { place: thread, agent: None, text, kind: RecordKind::Delivered, id: task.to_string() })
    }

    fn delivered_too(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, text: &str) -> Result<MessageId, Error> {
        self.card(unit, by, Post { place: thread, agent: None, text, kind: RecordKind::Delivered, id: task.to_string() })
    }

    fn finding(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, _: &TaskId, finding: &Finding) -> Result<MessageId, Error> {
        self.card(unit, by, Post { place: thread, agent: None, text: &finding.text, kind: RecordKind::Finding, id: finding.id.to_string() })
    }

    fn finding_noted(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, finding: &FindingId, text: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Recipient::Teamlead, Post { place: thread, agent: None, text, kind: RecordKind::FindingNoted, id: finding.to_string() })
    }

    fn finding_decided(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, to: Recipient, finding: &FindingId, text: &str) -> Result<MessageId, Error> {
        self.post(unit, by, to, Post { place: thread, agent: None, text, kind: RecordKind::FindingDecided, id: finding.to_string() })
    }

    fn task_told(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, kind: RecordKind, agent: Option<&AgentRef>, text: &str) -> Result<MessageId, Error> {
        let to = agent.map_or(Recipient::Teamlead, |a| Recipient::Agent(a.id.clone()));
        self.post(unit, by, to, Post { place: thread, agent, text, kind, id: task.to_string() })
    }

    fn cause_noted(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, finding: &FindingId, task: &TaskId, agent: &AgentRef) -> Result<MessageId, Error> {
        let text = format!("Something was added to the finding that caused your task {task}. Your work must meet it too: run `workriver task show {task} --full`.");
        self.post(unit, by, Recipient::Agent(agent.id.clone()), Post { place: thread, agent: Some(agent), text: &text, kind: RecordKind::FindingNoted, id: finding.to_string() })
    }

    fn line_closed(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, line: &LineId, handoff: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Recipient::Manager, Post { place: channel, agent: None, text: handoff, kind: RecordKind::Line, id: line.to_string() })
    }

    fn team_finished(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, team: &TeamId, handoff: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Recipient::Manager, Post { place: channel, agent: None, text: handoff, kind: RecordKind::Team, id: team.to_string() })
    }

    fn gate_waits(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId) -> Result<MessageId, Error> {
        self.card(unit, by, Post { place: thread, agent: None, text: "A gate waits for you.", kind: RecordKind::Gate, id: task.to_string() })
    }

    fn gate_answered(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, agent: Option<&AgentRef>, text: &str) -> Result<MessageId, Error> {
        self.task_told(unit, by, thread, task, RecordKind::GateAnswered, agent, text)
    }

    fn delegated(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId) -> Result<MessageId, Error> {
        self.post(unit, by, Recipient::Teamlead, Post { place: channel, agent: None, text: "This intent is delegated to you.", kind: RecordKind::Intent, id: intent.to_string() })
    }

    fn lead_told(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId, text: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Recipient::Teamlead, Post { place: channel, agent: None, text, kind: RecordKind::Intent, id: intent.to_string() })
    }

    fn intent_ended(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId, superseded_by: Option<&IntentId>) -> Result<MessageId, Error> {
        let text = match superseded_by {
            Some(n) => format!("The intent is superseded by intent {n}."),
            None => "The intent is abandoned.".to_string(),
        };
        self.post(unit, by, Recipient::Teamlead, Post { place: channel, agent: None, text: &text, kind: RecordKind::Intent, id: intent.to_string() })
    }

    fn todo_started(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, todo: &TodoId, text: &str) -> Result<MessageId, Error> {
        self.card(unit, by, Post { place: channel, agent: None, text, kind: RecordKind::Todo, id: todo.to_string() })
    }

    fn rules(&self, unit: &mut B::Unit<'_>, by: &Poster, place: &Place, to: Option<Recipient>, rules: &RulesId, text: &str) -> Result<MessageId, Error> {
        let post = Post { place, agent: None, text, kind: RecordKind::Rules, id: rules.to_string() };
        match to {
            Some(to) => self.post(unit, by, to, post),
            None => self.card(unit, by, post),
        }
    }

    fn schedule_suggestion(&self, unit: &mut B::Unit<'_>, by: &Poster, place: &Place, to: Recipient, schedule: &ScheduleId, text: &str) -> Result<MessageId, Error> {
        self.post(unit, by, to, Post { place, agent: None, text, kind: RecordKind::ScheduleSuggestion, id: schedule.to_string() })
    }
}
