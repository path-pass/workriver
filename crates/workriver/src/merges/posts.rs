//! `merges`' [`Posts`] over the chat crate (chat.md 7): every notice in the intent's channel,
//! posted in the unit that writes its record, routed there by `access`, carrying the record
//! it is about: a request its request, a result the result (keyed by its request). Who
//! posts is the [`Poster`] the command made where it opened the unit: its scope. Each
//! message's delivery is written by chat in the same unit.

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use workriver_chat::{Channel, Chat, ChatStore, Quiet, RecordRef};

use super::{MergeRequest, MergeResult, Outcome, Posts};
use crate::access::Error;
use crate::access::chat::{self, Addressee, Place, PlaceFacts, Poster, Recipient};
use crate::ids::{LineId, MessageId};
use crate::projects::ProjectsStore;
use crate::work::{RecordKind, WorkStore, team_of};

/// What X26's message says, as values: `message.said` holds them beside the text, as an agent's
/// notice is held, for the page to say in the reader's language. The text is the English of
/// [`fmt::Display`], for the agents, the CLI and the logs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct FoundMerged {
    /// The line's number, which agents know it by.
    pub line: i64,
    /// The line's branch, which the page knows it by. It and the base are names an agent gave: for the
    /// page, and not in the text, which quotes no agent.
    pub branch: String,
    pub commit: String,
    pub base: String,
    /// The name of the machine that found it.
    pub machine: String,
}

impl FoundMerged {
    /// What a stored one says; none when it is not one.
    pub fn of(stored: &str) -> Option<FoundMerged> {
        serde_json::from_str(stored).ok()
    }
}

impl fmt::Display for FoundMerged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let FoundMerged { line, commit, machine, .. } = self;
        write!(f, "Commit {commit} is in the base of its line, and there is no yes of the user's for it: the last copied change of line {line}, found on machine {machine}.")
    }
}

/// `merges`' posts written through `chat`. `node` puts it together.
pub struct ChatPosts<'a, B: ChatStore> {
    pub b: &'a B,
    pub chat: &'a Chat<B>,
}

impl<B: ChatStore + WorkStore + ProjectsStore> ChatPosts<'_, B> {
    /// A post to the manager: chat writes its delivery in the same unit.
    fn post(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, to: Addressee, text: &str, record: RecordRef) -> Result<MessageId, Error> {
        let team = match &channel.channel {
            Channel::Intent(i) => team_of(self.b, B::view(unit), i)?,
            Channel::Project(_) => None,
        };
        let routed = chat::routing(&by.scope, channel, Some(&Recipient::from(to)), &PlaceFacts { team }, None)?;
        Ok(routed.post(self.chat, unit, &by.scope, channel.clone(), text, Some(record), None)?)
    }
}

impl<B: ChatStore + WorkStore + ProjectsStore> Posts<B> for ChatPosts<'_, B> {
    fn requested(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, request: &MergeRequest) -> Result<MessageId, Error> {
        let text = format!("Merge request: branch {} at {}.", request.branch, request.head_sha);
        let record = RecordKind::MergeRequest.record(&request.id);
        self.post(unit, by, channel, Addressee::Manager, &text, record)
    }

    fn result(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, request: &MergeRequest, result: &MergeResult) -> Result<MessageId, Error> {
        let text = match &result.outcome {
            Outcome::Merged { sha, .. } => format!("Merged branch {} as {sha}.", request.branch),
            Outcome::Failed { note } => format!("Could not merge branch {}: {note}", request.branch),
        };
        let record = RecordKind::MergeResult.record(&result.request);
        self.post(unit, by, channel, Addressee::Manager, &text, record)
    }

    fn found_merged(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, line: &LineId, found: &FoundMerged) -> Result<Option<MessageId>, Error> {
        let draft = format!("found_merged:{line}:{}", found.commit);
        if self.chat.drafted(B::view(unit), &by.scope, &draft)?.is_some() {
            return Ok(None);
        }
        let said = serde_json::to_string(found).expect("what was found is plain fields");
        let record = RecordRef { said: Some(said), ..RecordKind::FoundMerged.record(line) };
        Ok(Some(self.chat.post_quiet(unit, &by.scope, channel.clone(), &found.to_string(), Quiet::Human, Some(record), Some(&draft))?))
    }
}
