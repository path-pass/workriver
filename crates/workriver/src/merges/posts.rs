//! `merges`' [`Posts`] over the chat crate (chat.md 7): every notice in the intent's channel,
//! posted in the unit that writes its record, routed there by `access`, carrying the record
//! it is about: a request its request, a result the result (keyed by its request). Who
//! posts is the [`Poster`] the command made where it opened the unit: its scope and the
//! unit's side, the team's machine's, so a post takes no `ord`.

use workriver_chat::{Channel, Chat, ChatStore, RecordRef};

use super::{MergeRequest, MergeResult, Outcome, Posts};
use crate::access::Error;
use crate::access::chat::{self, Place, PlaceFacts, Poster, Recipient};
use crate::ids::MessageId;
use crate::projects::ProjectsStore;
use crate::work::{WorkStore, team_of};

/// `merges`' posts written through `chat`. `node` puts it together.
pub struct ChatPosts<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
}

impl<B: ChatStore + WorkStore + ProjectsStore> ChatPosts<'_, B> {
    fn post(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, to: Recipient, text: &str, record: RecordRef) -> Result<MessageId, Error> {
        let team = match &channel.channel {
            Channel::Intent(i) => team_of(self.b, B::view(unit), i)?.here_or(|w| Error::Missing(w.into()))?,
            Channel::Project(_) => None,
        };
        let routing = chat::routing(&by.scope, channel, Some(&to), &PlaceFacts { team }, None)?;
        Ok(self.chat.post(unit, &by.scope, channel.clone(), text, routing, Some(record))?)
    }
}

impl<B: ChatStore + WorkStore + ProjectsStore> Posts<B> for ChatPosts<'_, B> {
    fn requested(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, request: &MergeRequest) -> Result<MessageId, Error> {
        let text = format!("Merge request: branch {} at {}.", request.branch, request.head_sha);
        let record = RecordRef { kind: "merge_request".into(), id: request.id.to_string() };
        self.post(unit, by, channel, Recipient::Manager, &text, record)
    }

    fn result(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, request: &MergeRequest, result: &MergeResult) -> Result<MessageId, Error> {
        let text = match &result.outcome {
            Outcome::Merged { sha, .. } => format!("Merged branch {} as {sha}.", request.branch),
            Outcome::Failed { note } => format!("Could not merge branch {}: {note}", request.branch),
        };
        let record = RecordRef { kind: "merge_result".into(), id: result.request.to_string() };
        self.post(unit, by, channel, Recipient::Manager, &text, record)
    }
}
