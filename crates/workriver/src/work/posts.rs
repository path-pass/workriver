//! `work`'s [`Posts`] over the chat crate (chat.md 6 and 7). Each message is posted in the
//! unit that writes its record, routed there by `access`, and carries the record it shows.
//! A record card has no recipient; a notice has its one. Who posts is the [`Poster`] the
//! command made where it opened the unit: its scope, its turn (certain, or none: chat.md 4;
//! workriver's own posts none). A message to an agent or a role has its delivery row written
//! by `delivery` in the same unit; a card, or a message to the user, has none and gives its
//! id alone.

use workriver_chat::{Channel, Chat, ChatStore, Posted, RecordRef};

use super::{Finding, Posts, WorkStore, broken, team_of};
use crate::access::chat::{self, Place, PlaceFacts, Poster, Recipient};
use crate::access::{AgentRef, Error};
use crate::delivery::{Deliveries, DeliveryStore, More};
use crate::ids::{IntentId, LineId, MessageId, TaskId, TeamId, TodoId};
use crate::projects::ProjectsStore;

/// `work`'s posts written through `chat`, each with its delivery row. `node` puts it
/// together.
pub struct ChatPosts<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
    pub deliveries: &'a Deliveries<'a, B>,
}

/// One post: where, to whom, what, about which record.
struct Post<'p> {
    place: &'p Place,
    to: Option<Recipient>,
    agent: Option<&'p AgentRef>,
    text: &'p str,
    kind: &'static str,
    id: String,
}

impl<B: ChatStore + WorkStore + ProjectsStore + DeliveryStore> ChatPosts<'_, B> {
    /// Routes and posts `p`: what chat wrote.
    fn write(&self, unit: &mut B::Unit<'_>, by: &Poster, p: Post<'_>) -> Result<Posted, Error> {
        let team = match &p.place.channel {
            Channel::Intent(i) => team_of(self.b, B::view(unit), i)?.here_or(|w| Error::Missing(w.into()))?,
            Channel::Project(_) => None,
        };
        let routing = chat::routing(&by.scope, p.place, p.to.as_ref(), &PlaceFacts { team }, p.agent)?;
        let record = RecordRef { kind: p.kind.into(), id: p.id };
        Ok(self.chat.post(unit, &by.scope, p.place.clone(), p.text, routing, Some(record))?)
    }

    /// A post to an agent or a role, with its delivery row in the same unit: the message's id
    /// and whose sidecars to tell `more` after the commit (an arrival has no sweep:
    /// [`crate::delivery::Done::into_parts`]).
    fn post(&self, unit: &mut B::Unit<'_>, by: &Poster, p: Post<'_>) -> Result<(MessageId, More), Error> {
        let posted = self.write(unit, by, p)?;
        let (id, done) = self.deliveries.arrive_posted(unit, posted)?;
        let (more, _) = done.into_parts();
        Ok((id, more))
    }

    /// A post to the user or to nobody: no delivery row, so nothing to tell after the commit.
    /// Its recipient comes only from the routing the caller's `Post` asks for (none, or the
    /// user), so chat writes no delivery row's source; one it did write is broken, and fails
    /// the post and the unit with it.
    fn card(&self, unit: &mut B::Unit<'_>, by: &Poster, p: Post<'_>) -> Result<MessageId, Error> {
        match self.write(unit, by, p)?.take() {
            (id, None) => Ok(id),
            (id, Some(a)) => Err(broken(format!("message {id} has no delivery row to write, and chat addressed it to {:?}", a.recipient))),
        }
    }
}

impl<B: ChatStore + WorkStore + ProjectsStore + DeliveryStore> Posts<B> for ChatPosts<'_, B> {
    fn task_made(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, task: &TaskId, title: &str) -> Result<MessageId, Error> {
        self.card(unit, by, Post { place: channel, to: None, agent: None, text: title, kind: "task", id: task.to_string() })
    }

    fn assigned(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, agent: &AgentRef) -> Result<(MessageId, More), Error> {
        let to = Some(Recipient::Agent(agent.id.clone()));
        self.post(unit, by, Post { place: thread, to, agent: Some(agent), text: "Assigned to you.", kind: "task", id: task.to_string() })
    }

    fn delivered(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId, note: &str) -> Result<(MessageId, More), Error> {
        self.post(unit, by, Post { place: thread, to: Some(Recipient::Teamlead), agent: None, text: note, kind: "task", id: task.to_string() })
    }

    fn finding(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, _: &TaskId, finding: &Finding) -> Result<MessageId, Error> {
        self.card(unit, by, Post { place: thread, to: None, agent: None, text: &finding.text, kind: "finding", id: finding.id.to_string() })
    }

    fn line_closed(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, line: &LineId, handoff: &str) -> Result<(MessageId, More), Error> {
        self.post(unit, by, Post { place: channel, to: Some(Recipient::Manager), agent: None, text: handoff, kind: "line", id: line.to_string() })
    }

    fn team_finished(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, team: &TeamId, handoff: &str) -> Result<(MessageId, More), Error> {
        self.post(unit, by, Post { place: channel, to: Some(Recipient::Manager), agent: None, text: handoff, kind: "team", id: team.to_string() })
    }

    fn gate_waits(&self, unit: &mut B::Unit<'_>, by: &Poster, thread: &Place, task: &TaskId) -> Result<MessageId, Error> {
        self.card(unit, by, Post { place: thread, to: Some(Recipient::Human), agent: None, text: "A gate waits for you.", kind: "task", id: task.to_string() })
    }

    fn intent_ended(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, intent: &IntentId, superseded_by: Option<&IntentId>) -> Result<(MessageId, More), Error> {
        let text = match superseded_by {
            Some(n) => format!("The intent is superseded by intent {n}."),
            None => "The intent is abandoned.".to_string(),
        };
        self.post(unit, by, Post { place: channel, to: Some(Recipient::Teamlead), agent: None, text: &text, kind: "intent", id: intent.to_string() })
    }

    fn todo_started(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, todo: &TodoId, text: &str) -> Result<MessageId, Error> {
        self.card(unit, by, Post { place: channel, to: None, agent: None, text, kind: "todo", id: todo.to_string() })
    }
}
