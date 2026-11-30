//! `merges`' [`Posts`] over the chat crate (chat.md 7): every notice in the intent's channel,
//! posted in the unit that writes its record, routed there by `access`, carrying the request
//! it is about. The manager's calls (a turn, a sending back) are written on the page
//! machine's side and take their `ord` from the inputs' counter in that unit; the team's (a
//! request, a result) on its machine, with none.
//!
//! OPEN: the commands do not carry their author's turn yet (the entry knows it, N2), so every
//! post here is written with none.

use workriver_chat::{AuthorTurn, Channel, Chat, ChatStore, RecordRef};

use super::{MergeRequest, MergeResult, Outcome, Posts};
use crate::access::Error;
use crate::access::chat::{self, Place, PlaceFacts, Recipient, Scope};
use crate::ids::MessageId;
use crate::inputs::Counter;
use crate::projects::ProjectsStore;
use crate::work::{WorkStore, team_of};

/// `merges`' posts written through `chat`, with the inputs' counter for those of the page
/// machine's side. `node` puts it together.
pub struct ChatPosts<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
    pub counter: &'a dyn Counter<B>,
}

/// One notice: to whom, what, about which record, and whether its unit is of the page
/// machine's side (then it takes an `ord`).
struct Notice<'p> {
    to: Recipient,
    text: &'p str,
    record: RecordRef,
    on_project: bool,
}

impl<B: ChatStore + WorkStore + ProjectsStore> ChatPosts<'_, B> {
    fn post(&self, unit: &mut B::Unit<'_>, by: &Scope, channel: &Place, n: Notice<'_>) -> Result<MessageId, Error> {
        let Notice { to, text, record, on_project } = n;
        let team = match &channel.channel {
            Channel::Intent(i) => team_of(self.b, B::view(unit), i)?,
            Channel::Project(_) => None,
        };
        let mut routing = chat::routing(by, channel, Some(&to), &PlaceFacts { team }, None)?;
        if on_project {
            routing.ord = Some(self.counter.next_ord(unit)?);
        }
        Ok(self.chat.post(unit, by, channel.clone(), text, routing, AuthorTurn(None), Some(record))?)
    }
}

fn request_card(r: &MergeRequest) -> RecordRef {
    RecordRef { kind: "merge_request".into(), id: r.id.to_string() }
}

impl<B: ChatStore + WorkStore + ProjectsStore> Posts<B> for ChatPosts<'_, B> {
    fn requested(&self, unit: &mut B::Unit<'_>, by: &Scope, channel: &Place, request: &MergeRequest) -> Result<MessageId, Error> {
        let text = format!("Merge request: branch {} at {}.", request.branch, request.head_sha);
        self.post(unit, by, channel, Notice { to: Recipient::Manager, text: &text, record: request_card(request), on_project: false })
    }

    fn turn(&self, unit: &mut B::Unit<'_>, by: &Scope, channel: &Place, request: &MergeRequest) -> Result<MessageId, Error> {
        let text = format!("Your turn to merge branch {}.", request.branch);
        self.post(unit, by, channel, Notice { to: Recipient::Teamlead, text: &text, record: request_card(request), on_project: true })
    }

    fn returned(&self, unit: &mut B::Unit<'_>, by: &Scope, channel: &Place, request: &MergeRequest, note: &str) -> Result<MessageId, Error> {
        self.post(unit, by, channel, Notice { to: Recipient::Teamlead, text: note, record: request_card(request), on_project: true })
    }

    fn result(&self, unit: &mut B::Unit<'_>, by: &Scope, channel: &Place, request: &MergeRequest, result: &MergeResult) -> Result<MessageId, Error> {
        let text = match &result.outcome {
            Outcome::Merged { sha, .. } => format!("Merged branch {} as {sha}.", request.branch),
            Outcome::Failed { note } => format!("Could not merge branch {}: {note}", request.branch),
        };
        let record = RecordRef { kind: "merge_result".into(), id: request.id.to_string() };
        self.post(unit, by, channel, Notice { to: Recipient::Manager, text: &text, record, on_project: false })
    }
}
