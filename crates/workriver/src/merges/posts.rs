//! `merges`' [`Posts`] over the chat crate (chat.md 7): every notice in the intent's channel,
//! posted in the unit that writes its record, routed there by `access`, carrying the record
//! it is about: a request its request, a turn and a sending back the `merge` row they
//! change, a result the result (keyed by its request). Who posts is the [`Poster`] the
//! command made where it opened the unit: its scope, its turn (certain, or none: chat.md 4),
//! and the unit's side. A post in a unit of the page machine's side (the manager's calls)
//! takes its `ord` from the inputs' counter in that unit; one of the team's machine none.

use workriver_chat::{Channel, Chat, ChatStore, RecordRef};
use workriver_unit::{Fault, FaultKind, Side};

use super::{Merge, MergeRequest, MergeResult, Outcome, Posts};
use crate::access::Error;
use crate::access::chat::{self, Place, PlaceFacts, Poster, Recipient};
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

impl<B: ChatStore + WorkStore + ProjectsStore> ChatPosts<'_, B> {
    fn post(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, to: Recipient, text: &str, record: RecordRef) -> Result<MessageId, Error> {
        let team = match &channel.channel {
            Channel::Intent(i) => team_of(self.b, B::view(unit), i)?.here_or(|w| Error::Missing(w.into()))?,
            Channel::Project(_) => None,
        };
        let mut routing = chat::routing(&by.scope, channel, Some(&to), &PlaceFacts { team }, None)?;
        if by.side == Side::Project {
            routing.ord = Some(self.counter.next_ord(unit)?);
        }
        Ok(self.chat.post(unit, &by.scope, channel.clone(), text, routing, by.turn.clone(), Some(record))?)
    }
}

fn merge_card(m: &Merge) -> RecordRef {
    RecordRef { kind: "merge".into(), id: m.id.to_string() }
}

impl<B: ChatStore + WorkStore + ProjectsStore> Posts<B> for ChatPosts<'_, B> {
    fn requested(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, request: &MergeRequest) -> Result<MessageId, Error> {
        let text = format!("Merge request: branch {} at {}.", request.branch, request.head_sha);
        let record = RecordRef { kind: "merge_request".into(), id: request.id.to_string() };
        self.post(unit, by, channel, Recipient::Manager, &text, record)
    }

    fn turn(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, request: &MergeRequest, merge: &Merge) -> Result<MessageId, Error> {
        let text = format!("Your turn to merge branch {}.", request.branch);
        self.post(unit, by, channel, Recipient::Teamlead, &text, merge_card(merge))
    }

    fn returned(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, merge: &Merge) -> Result<MessageId, Error> {
        let note = merge.note.as_deref().ok_or_else(|| Fault::new(FaultKind::Broken, format!("merge {} is sent back with no note", merge.id)))?;
        self.post(unit, by, channel, Recipient::Teamlead, note, merge_card(merge))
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
