//! What an agent asks the user and does not wait for (sidecar.md 5.5; Codex's
//! `request_user_input_async`): a card in the conversation, made from its output row. An answer
//! is the user's message to that agent, posted under the card's own id as its draft, so a card
//! is answered once.

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use workriver_chat::{Chat, ChatStore, Quiet, RecordRef};
use workriver_unit::{Fault, FaultKind};

use super::{Agent, AgentsStore, O, access_chat, notice_place, reference};
use crate::access::Error;
use crate::ids::AgentId;
use crate::work::{self, RecordKind, WorkStore};

/// What a card asks and when: `message.said` holds it beside the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Asked {
    pub questions: Vec<Question>,
    /// When the agent asked; the card is written when its output arrives.
    pub at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Question {
    pub title: String,
    /// Empty: it is answered in words.
    #[serde(default, deserialize_with = "none_is_empty", skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub options: Vec<String>,
}

/// Codex says `null` of a question with no choices.
fn none_is_empty<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

impl Asked {
    /// What a stored card asks; none when it is not one.
    pub fn of(stored: &str) -> Option<Asked> {
        serde_json::from_str(stored).ok()
    }
}

/// A whole `message` row of an agent's output, as its copy is given it.
pub struct Row<'a> {
    pub seq: u64,
    pub at: &'a str,
    pub body: &'a str,
}

/// The part of a row's body a card is made of; a row without it, or with a form this build does
/// not read, is only output.
#[derive(Deserialize)]
struct Body {
    text: String,
    questions: Vec<Question>,
}

/// The draft of the card made of row `seq` of start `generation`.
fn draft(file: &str, generation: u32, seq: u64) -> String {
    format!("question:{file}:{generation}:{seq}")
}

/// The start in which the question was asked whose card has `draft`.
pub fn asked_in(draft: &str) -> Option<u32> {
    draft.strip_prefix("question:")?.rsplit(':').nth(1)?.parse().ok()
}

/// Posts the card of each of `rows` that asks something, once: `file`, `generation` and the
/// row's number name it. One whose content chat refuses is left out, so that the rows after it
/// are still copied; a fault is the caller's, before the copy goes past the row.
pub fn cards<'r, B: AgentsStore + WorkStore + ChatStore>(b: &B, chat: &Chat<B>, agent: &AgentId, file: &str, generation: u32, rows: impl Iterator<Item = Row<'r>>) -> Result<(), Fault> {
    for row in rows {
        let Ok(Body { text, questions }) = serde_json::from_str(row.body) else { continue };
        if questions.is_empty() {
            continue;
        }
        let asked = Asked { questions, at: row.at.to_string() };
        match card(b, chat, agent, &draft(file, generation, row.seq), &text, &asked) {
            Ok(()) => {}
            Err(Error::Fault(f)) => return Err(f),
            Err(e) => tracing::warn!(%agent, generation, seq = row.seq, error = %e, "a question has no card"),
        }
    }
    Ok(())
}

/// The agent's message to the user, under `draft`, where the agent is.
fn card<B: AgentsStore + WorkStore + ChatStore>(b: &B, chat: &Chat<B>, agent: &AgentId, draft: &str, text: &str, asked: &Asked) -> Result<(), Error> {
    b.write(|unit| {
        let view = B::view(unit);
        let a: Agent = b.agent(O, view, agent)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("agent {agent}, whose output this is, is not here")))?;
        let blind = a.blind.as_ref().map(|t| work::blind_task(b, view, t)).transpose()?;
        let by = access_chat::scope_of(&reference(&a), blind.as_ref())?;
        if chat.drafted(view, &by, draft)?.is_some() {
            return Ok(());
        }
        let place = notice_place(b, view, &a)?;
        let said = serde_json::to_string(asked).expect("a question is plain fields");
        let record = RecordRef { said: Some(said), ..RecordKind::Question.record(&a.id) };
        chat.post_quiet(unit, &by, place, text, Quiet::Human, Some(record), Some(draft))?;
        Ok(())
    })
}
