//! An agent as the page reads it beyond its row (page.md 5.3, 14.1): what waits for it, in the
//! order its sidecar takes it in (R24 widened: the user's alone).

use workriver_chat::{Author, Chat, Message};
use workriver_store::Sqlite;
use workriver_unit::{Fault, FaultKind};

use super::View;
use crate::access::{self, Action, Caller, Error, Target, authorize};
use crate::agents;
use crate::delivery::{self, Kind, Sender, Timed};
use crate::ids::{AgentId, MessageId};
use crate::inputs;

/// One row of an agent's waiting list (page.md 5.3): the delivery not ended, who sent it, and
/// the message it refers to in the conversation (a message itself; an answer's request card),
/// with that message's first line. A stop and a close refer to no message: they name their
/// start (and a stop its turn). No place number (the user, 2026-12-09).
pub struct WaitingRow {
    pub row: Timed,
    pub sender: String,
    pub message: Option<MessageId>,
    pub first_line: Option<String>,
}

/// `agents/{id}/waiting`: R12's base (the agent), and R24 widened: every delivery of it that
/// has not ended, whoever sent it, in R4's order. Refused (R24) to anyone but the user.
pub fn waiting(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, id: &AgentId) -> Result<Vec<WaitingRow>, Error> {
    let a = agents::show_agent(b, view, c, id)?;
    let p = c.principal(view)?;
    authorize(&p, Action::ReadReceipt, &Target::agent(agents::reference(&a)))?;
    let rows = delivery::waiting(b, view, id)?;
    let refers: Vec<Option<MessageId>> = rows.iter().map(|t| refers_to(b, view, t)).collect::<Result<_, Fault>>()?;
    let scope = access::chat::scope(&p)?;
    let asked: Vec<MessageId> = refers.iter().flatten().cloned().collect();
    let mut read: Vec<Message> = Vec::new();
    for batch in asked.chunks(workriver_chat::MOST_PER_PAGE as usize) {
        read.extend(chat.beginnings(view, &scope, batch).map_err(|e| Fault::new(FaultKind::Broken, format!("the messages agent {id} waits on cannot be read: {e}")))?);
    }
    rows.into_iter()
        .zip(refers)
        .map(|(row, message)| {
            let m = message.as_ref().map(|m| read.iter().find(|r| &r.id == m).ok_or_else(|| Fault::new(FaultKind::Broken, format!("message {m}, which agent {id} waits on, is not here")))).transpose()?;
            // A message's sender is its author; a `local` row's, its `by`.
            let sender = match (row.row.kind, m) {
                (Kind::Message, Some(m)) => author(&m.author),
                _ => row.row.by.as_ref().map(Sender::code).ok_or_else(|| Fault::new(FaultKind::Broken, format!("delivery {} names no sender", row.row.thing)))?,
            };
            let first_line = m.map(|m| m.text.lines().next().unwrap_or("").to_string());
            Ok(WaitingRow { row, sender, message, first_line })
        })
        .collect()
}

/// The message a delivery refers to in the conversation: a message's own id; an answer's
/// request card; none for a stop or a close.
fn refers_to(b: &Sqlite, view: &View<'_>, t: &Timed) -> Result<Option<MessageId>, Fault> {
    match t.row.kind {
        Kind::Message => MessageId::parse(t.row.thing.as_str()).map(Some).map_err(|_| Fault::new(FaultKind::Broken, format!("message delivery {} is no message id", t.row.thing))),
        Kind::Answer => inputs::card_of(b, view, &t.row.thing).map(Some),
        Kind::Stop | Kind::Close => Ok(None),
    }
}

/// A message's author as a delivery's sender is written (`human`, `workriver`, an agent's id).
fn author(a: &Author) -> String {
    match a {
        Author::Human => Sender::User.code(),
        Author::System => Sender::System.code(),
        Author::Agent(id) => Sender::Agent(id.clone()).code(),
    }
}
