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
use crate::ids::{IntentId, LineId, MessageId, TaskId, TeamId, TodoId};
use crate::projects::ProjectsStore;

/// Which event of a task a message shows (page.md 8.1), as its record's kind: the card names
/// the event, not only the task, so the page draws it without reading who sent it to whom.
/// Each carries the task (R7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskPost {
    /// The task made: its thread's root.
    Made,
    Assigned,
    Delivered,
    /// A gate waits for the user.
    Gate,
    /// A gate answered, to the teamlead.
    GateAnswered,
}

impl TaskPost {
    pub const ALL: [TaskPost; 5] = [TaskPost::Made, TaskPost::Assigned, TaskPost::Delivered, TaskPost::Gate, TaskPost::GateAnswered];

    pub fn code(self) -> &'static str {
        match self {
            TaskPost::Made => "task",
            TaskPost::Assigned => "assigned",
            TaskPost::Delivered => "delivered",
            TaskPost::Gate => "gate",
            TaskPost::GateAnswered => "gate_answered",
        }
    }

    /// The event a record's kind names, if it is a task's.
    pub fn of(kind: &str) -> Option<TaskPost> {
        TaskPost::ALL.into_iter().find(|p| p.code() == kind)
    }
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
    kind: &'static str,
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
        let record = RecordRef { kind: p.kind.into(), id: p.id };
        Ok(routed.post(self.chat, unit, &by.scope, p.place.clone(), p.text, Some(record), None)?)
    }

    /// A record card, to the user or to nobody: no delivery.
    fn card(&self, unit: &mut B::Unit<'_>, by: &Poster, to: Quiet, p: Post<'_>) -> Result<MessageId, Error> {
        let record = RecordRef { kind: p.kind.into(), id: p.id };
        Ok(self.chat.post_quiet(unit, &by.scope, p.place.clone(), p.text, to, Some(record), None)?)
    }
}

impl<B: ChatStore + WorkStore + ProjectsStore> Posts<B> for ChatPosts<'_, B> {
    fn task_made(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, task: &TaskId, title: &str) -> Result<MessageId, Error> {
        self.card(unit, by, Quiet::Nobody, Post { place: channel, agent: None, text: title, kind: TaskPost::Made.code(), id: task.to_string() })
    }

    fn assigned(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, agent: &AgentRef) -> Result<MessageId, Error> {
        self.post(unit, by, Recipient::Agent(agent.id.clone()), Post { place: thread, agent: Some(agent), text: "Assigned to you.", kind: TaskPost::Assigned.code(), id: task.to_string() })
    }

    fn delivered(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, note: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Recipient::Teamlead, Post { place: thread, agent: None, text: note, kind: TaskPost::Delivered.code(), id: task.to_string() })
    }

    fn finding(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, _: &TaskId, finding: &Finding) -> Result<MessageId, Error> {
        self.card(unit, by, Quiet::Nobody, Post { place: thread, agent: None, text: &finding.text, kind: "finding", id: finding.id.to_string() })
    }

    fn line_closed(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, line: &LineId, handoff: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Recipient::Manager, Post { place: channel, agent: None, text: handoff, kind: "line", id: line.to_string() })
    }

    fn team_finished(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, team: &TeamId, handoff: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Recipient::Manager, Post { place: channel, agent: None, text: handoff, kind: "team", id: team.to_string() })
    }

    fn gate_waits(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId) -> Result<MessageId, Error> {
        self.card(unit, by, Quiet::Human, Post { place: thread, agent: None, text: "A gate waits for you.", kind: TaskPost::Gate.code(), id: task.to_string() })
    }

    fn gate_answered(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, text: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Recipient::Teamlead, Post { place: thread, agent: None, text, kind: TaskPost::GateAnswered.code(), id: task.to_string() })
    }

    fn intent_ended(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId, superseded_by: Option<&IntentId>) -> Result<MessageId, Error> {
        let text = match superseded_by {
            Some(n) => format!("The intent is superseded by intent {n}."),
            None => "The intent is abandoned.".to_string(),
        };
        self.post(unit, by, Recipient::Teamlead, Post { place: channel, agent: None, text: &text, kind: "intent", id: intent.to_string() })
    }

    fn todo_started(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, todo: &TodoId, text: &str) -> Result<MessageId, Error> {
        self.card(unit, by, Quiet::Nobody, Post { place: channel, agent: None, text, kind: "todo", id: todo.to_string() })
    }
}
