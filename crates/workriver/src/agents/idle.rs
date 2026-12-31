//! How long an idle agent has waited (runtime.md 6): since when nothing new came to it, and from
//! when the idle reminders' thresholds count. It is read from what is on record, so it holds over
//! a restart. `state_since` alone says neither: the turn that answers a reminder moves it, and so
//! does a lost connection.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use workriver_chat::{Chat, ChatStore};

use super::{Agent, RoleScope, broken};
use crate::access::Error;
use crate::delivery::{self, DeliveryStore};
use crate::ids::{AgentId, MessageId};
use crate::work::{self, WorkStore};

/// One wait of an agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Wait {
    /// The last new thing that came to it, never after `from`: a reminder sent since is one of
    /// this wait's.
    pub new: SystemTime,
    /// The thresholds count from here: when it became idle, later by the time it worked since on
    /// reminders alone.
    pub from: SystemTime,
}

/// What `message.said` keeps of a reminder: that it is one, and the wait of the agent it is sent
/// to, when that one was idle.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Mark {
    Reminder { waited: Option<Waited> },
}

/// A [`Wait`] after the turn `turn` of the start `generation`.
#[derive(Serialize, Deserialize)]
struct Waited {
    generation: u32,
    turn: u32,
    new: String,
    from: String,
}

fn stored(t: SystemTime) -> String {
    humantime::format_rfc3339_micros(t).to_string()
}

fn time(s: &str) -> Result<SystemTime, Error> {
    humantime::parse_rfc3339(s).map_err(|_| broken(format!("a wait has a time that is not RFC 3339: {s}")))
}

/// The mark of a reminder sent to an agent that is idle, with its wait; without one, to any other.
pub(super) fn mark(to: Option<(&Agent, Wait)>) -> String {
    let waited = to.map(|(a, w)| Waited { generation: a.generation, turn: a.turn, new: stored(w.new), from: stored(w.from) });
    serde_json::to_string(&Mark::Reminder { waited }).expect("a mark is plain fields")
}

/// The wait `a`, idle, is in. A gate it waited for that ended, and a task it handed in, are new
/// things too, whoever began the turn.
pub(super) fn wait<B: DeliveryStore + WorkStore + ChatStore>(b: &B, chat: &Chat<B>, view: &B::View<'_>, a: &Agent) -> Result<Wait, Error> {
    let w = after_turn(b, chat, view, &a.id, (a.generation, a.turn), a.state_since)?;
    let gate = match &a.scope {
        RoleScope::Teamlead(intent) => work::gates_in(b, view, intent)?.ended,
        _ => work::gate_ended(b, view, &a.id)?,
    };
    // It hands a task in while it works: its wait begins after that, when it became idle.
    let handed_in = work::handed_in(b, view, &a.id)?.map(|at| at.min(a.state_since));
    Ok(match gate.max(handed_in) {
        Some(at) if at > w.new => Wait { new: at, from: at.max(a.state_since) },
        _ => w,
    })
}

/// The wait after a turn (its start's generation, its number) that ended at `end`. A turn begun by
/// a reminder goes on with the one before it, without the time the turn took.
fn after_turn<B: DeliveryStore + ChatStore>(b: &B, chat: &Chat<B>, view: &B::View<'_>, agent: &AgentId, (generation, turn): (u32, u32), end: SystemTime) -> Result<Wait, Error> {
    let message = if turn == 0 { None } else { delivery::last_in_turn(b, view, agent, generation, turn)? };
    // No message: the harness began it by itself.
    let Some(message) = message else { return Ok(Wait { new: end, from: end }) };
    // After a cut the end can be heard before the beginning, which is then recorded later.
    let begun = message.begun_at.as_deref().map(time).transpose()?.map_or(end, |at| at.min(end));
    let id = MessageId::parse(message.row.thing.as_str()).map_err(|_| broken(format!("the message delivery {} names no message", message.row.thing)))?;
    let said = chat.given(view, &id)?.and_then(|m| m.record).and_then(|r| r.said);
    let Some(Mark::Reminder { waited }) = said.and_then(|s| serde_json::from_str(&s).ok()) else { return Ok(Wait { new: begun, from: end }) };
    let before = match waited {
        Some(w) if (w.generation, w.turn) == (generation, turn - 1) => Wait { new: time(&w.new)?, from: time(&w.from)? },
        _ => after_turn(b, chat, view, agent, (generation, turn - 1), begun)?,
    };
    Ok(Wait { new: before.new, from: before.from + end.duration_since(begun).unwrap_or_default() })
}
