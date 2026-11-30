//! `work`'s [`Posts`] over the chat crate (chat.md 6 and 7). Each message is posted in the
//! unit that writes its record, routed there by `access`, and carries the record it shows.
//! A record card has no recipient; a notice has its one. A post in a unit of the page
//! machine's side takes its `ord` from the inputs' counter in that unit; a post in a unit of
//! a team's machine takes none.
//!
//! OPEN: the commands do not carry their author's turn yet (the entry knows it, N2), so every
//! post here is written with none: certain or nothing (chat.md 4).

use workriver_chat::{AuthorTurn, Channel, Chat, ChatStore, RecordRef};

use super::{Finding, Posts, WorkStore, team_of};
use crate::access::chat::{self, Place, PlaceFacts, Recipient, Scope};
use crate::access::{AgentRef, Error};
use crate::ids::{IntentId, LineId, MessageId, TaskId, TeamId};
use crate::inputs::Counter;
use crate::projects::ProjectsStore;

/// `work`'s posts written through `chat`, with the inputs' counter for those of the page
/// machine's side. `node` puts it together.
pub struct ChatPosts<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
    pub counter: &'a dyn Counter<B>,
}

/// The side the unit of a post writes for, as the command that opened it knows.
#[derive(Clone, Copy)]
enum UnitSide {
    /// The page machine's: the post takes an `ord`.
    Project,
    /// A team's machine.
    Machine,
}

/// One post: where, to whom, what, about which record.
struct Post<'p> {
    place: &'p Place,
    to: Option<Recipient>,
    agent: Option<&'p AgentRef>,
    text: &'p str,
    kind: &'static str,
    id: String,
    side: UnitSide,
}

impl<B: ChatStore + WorkStore + ProjectsStore> ChatPosts<'_, B> {
    fn post(&self, unit: &mut B::Unit<'_>, by: &Scope, p: Post<'_>) -> Result<MessageId, Error> {
        let team = match &p.place.channel {
            Channel::Intent(i) => team_of(self.b, B::view(unit), i)?,
            Channel::Project(_) => None,
        };
        let mut routing = chat::routing(by, p.place, p.to.as_ref(), &PlaceFacts { team }, p.agent)?;
        if let UnitSide::Project = p.side {
            routing.ord = Some(self.counter.next_ord(unit)?);
        }
        let record = RecordRef { kind: p.kind.into(), id: p.id };
        Ok(self.chat.post(unit, by, p.place.clone(), p.text, routing, AuthorTurn(None), Some(record))?)
    }
}

impl<B: ChatStore + WorkStore + ProjectsStore> Posts<B> for ChatPosts<'_, B> {
    fn task_made(&self, unit: &mut B::Unit<'_>, by: &Scope, channel: &Place, task: &TaskId, title: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Post { place: channel, to: None, agent: None, text: title, kind: "task", id: task.to_string(), side: UnitSide::Machine })
    }

    fn assigned(&self, unit: &mut B::Unit<'_>, by: &Scope, thread: &Place, task: &TaskId, agent: &AgentRef) -> Result<MessageId, Error> {
        let to = Some(Recipient::Agent(agent.id.clone()));
        self.post(unit, by, Post { place: thread, to, agent: Some(agent), text: "Assigned to you.", kind: "task", id: task.to_string(), side: UnitSide::Machine })
    }

    fn delivered(&self, unit: &mut B::Unit<'_>, by: &Scope, thread: &Place, task: &TaskId, note: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Post { place: thread, to: Some(Recipient::Teamlead), agent: None, text: note, kind: "task", id: task.to_string(), side: UnitSide::Machine })
    }

    fn finding(&self, unit: &mut B::Unit<'_>, by: &Scope, thread: &Place, _: &TaskId, finding: &Finding) -> Result<MessageId, Error> {
        self.post(unit, by, Post { place: thread, to: None, agent: None, text: &finding.text, kind: "finding", id: finding.id.to_string(), side: UnitSide::Machine })
    }

    fn line_closed(&self, unit: &mut B::Unit<'_>, by: &Scope, channel: &Place, line: &LineId, handoff: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Post { place: channel, to: Some(Recipient::Manager), agent: None, text: handoff, kind: "line", id: line.to_string(), side: UnitSide::Machine })
    }

    fn team_finished(&self, unit: &mut B::Unit<'_>, by: &Scope, channel: &Place, team: &TeamId, handoff: &str) -> Result<MessageId, Error> {
        self.post(unit, by, Post { place: channel, to: Some(Recipient::Manager), agent: None, text: handoff, kind: "team", id: team.to_string(), side: UnitSide::Machine })
    }

    fn gate_waits(&self, unit: &mut B::Unit<'_>, by: &Scope, thread: &Place, task: &TaskId) -> Result<MessageId, Error> {
        self.post(unit, by, Post { place: thread, to: Some(Recipient::Human), agent: None, text: "A gate waits for you.", kind: "task", id: task.to_string(), side: UnitSide::Machine })
    }

    fn intent_ended(&self, unit: &mut B::Unit<'_>, by: &Scope, channel: &Place, intent: &IntentId, superseded_by: Option<&IntentId>) -> Result<MessageId, Error> {
        let text = match superseded_by {
            Some(n) => format!("The intent is superseded by intent {n}."),
            None => "The intent is abandoned.".to_string(),
        };
        self.post(unit, by, Post { place: channel, to: Some(Recipient::Teamlead), agent: None, text: &text, kind: "intent", id: intent.to_string(), side: UnitSide::Project })
    }
}
