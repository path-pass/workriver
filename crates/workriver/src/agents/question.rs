//! What Codex asks the user and does not wait for (sidecar.md 5.5; its
//! `request_user_input_async`): the card of such an output row. What a card is, and how a
//! question stands, is [`crate::inputs::question`]'s.

use serde::Deserialize;
use workriver_chat::{Chat, ChatStore, shows_nothing};
use workriver_unit::{Fault, FaultKind};

use super::{Agent, AgentsStore, O, access_chat, notice_place, reference};
use crate::access::Error;
use crate::ids::AgentId;
use crate::inputs::{Asked, InputsStore, Question, question};
use crate::work::{self, WorkStore};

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

/// Each run of line ends and control characters is one space: a quote of it is always one line.
fn line(text: &str) -> String {
    let breaks = |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}');
    let mut out = String::with_capacity(text.len());
    for (n, part) in text.split(breaks).enumerate() {
        if n > 0 && !out.ends_with(' ') && !part.is_empty() { out.push(' ') }
        out.push_str(part);
    }
    out
}

/// Posts the card of each of `rows` that asks something, once: `file`, `generation` and the
/// row's number name it. One whose content chat refuses is left out, so that the rows after it
/// are still copied; a fault is the caller's, before the copy goes past the row.
pub fn cards<'r, B: AgentsStore + InputsStore + WorkStore + ChatStore>(b: &B, chat: &Chat<B>, agent: &AgentId, file: &str, generation: u32, rows: impl Iterator<Item = Row<'r>>) -> Result<(), Fault> {
    for row in rows {
        let Ok(Body { text, questions }) = serde_json::from_str(row.body) else { continue };
        if questions.is_empty() {
            continue;
        }
        let questions = questions.into_iter().map(|q| Question { title: line(&q.title), options: q.options.iter().map(|o| line(o)).collect() }).collect();
        let asked = Asked { questions, at: row.at.to_string() };
        // Of a text that shows nothing the card says the first title that does.
        let text = std::iter::once(&text).chain(asked.questions.iter().map(|q| &q.title)).find(|t| !shows_nothing(t)).unwrap_or(&text);
        match card(b, chat, agent, &draft(file, generation, row.seq), text, &asked) {
            Ok(()) => {}
            Err(Error::Fault(f)) => return Err(f),
            Err(e) => tracing::warn!(%agent, generation, seq = row.seq, error = %e, "a question has no card"),
        }
    }
    Ok(())
}

/// The agent's question, its card under `draft`, where the agent is.
fn card<B: AgentsStore + InputsStore + WorkStore + ChatStore>(b: &B, chat: &Chat<B>, agent: &AgentId, draft: &str, text: &str, asked: &Asked) -> Result<(), Error> {
    b.write(|unit| {
        let view = B::view(unit);
        let a: Agent = b.agent(O, view, agent)?.ok_or_else(|| Fault::new(FaultKind::Broken, format!("agent {agent}, whose output this is, is not here")))?;
        let blind = a.blind.as_ref().map(|t| work::blind_task(b, view, t)).transpose()?;
        let by = access_chat::scope_of(&reference(&a), blind.as_ref())?;
        if chat.drafted(view, &by, draft)?.is_some() {
            return Ok(());
        }
        let place = notice_place(b, view, &a)?;
        question::put(b, chat, unit, &by, &reference(&a), place, text, asked, Some(draft)).map(drop)
    })
}
