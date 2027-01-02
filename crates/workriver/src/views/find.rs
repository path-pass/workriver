//! Searching the chats by words (chat.md 10; permissions.md R29): one pass over the messages of the
//! caller's places, newest first. Each text is matched as it comes, and with a gate's making the gate.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use workriver_chat::{Author, Channel, Chat, Message, Passed, Sought, Words};
use workriver_unit::{Fault, FaultKind};

use super::{Records, View, heads};
use crate::access::{Action, Caller, Error, Target, authorize, chat as access_chat};
use crate::files;
use crate::ids::{DraftId, IntentId, MessageId, TaskId};
use crate::inputs::question::{self, Asked, Question};
use crate::store::Sqlite;
use crate::work::{self, GateResult, Kind, RecordKind, Task, TaskState};

/// What is asked. `sought.told` and `sought.of` are the search's own to fill.
pub struct Search {
    pub words: Words,
    /// One conversation with its threads, or none for all the caller may read.
    pub channel: Option<Channel>,
    pub sought: Sought,
    /// The most hits shown.
    pub limit: usize,
}

/// What is answered, the newest hit first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// How many were found, also those not shown.
    pub found: usize,
    /// How many texts were read.
    pub read: usize,
    /// The time of the last message read, when the time for reading was over there.
    pub back_to: Option<String>,
    /// Where to go on, when there is more.
    pub before: Option<String>,
}

/// One message, or the gate made with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub message: String,
    pub created_at: String,
    /// The title of its intent.
    pub intent: Option<String>,
    pub excerpt: String,
    pub of: Of,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Of {
    Message {
        head: String,
        /// What the reader must know of whose words they are.
        marks: Vec<String>,
        /// What a notice is about: what it is, and what it is called.
        about: Option<(String, String)>,
        files: usize,
    },
    Gate {
        id: String,
        title: String,
        /// How it was answered, and the option picked, the asking agent's words.
        stands: String,
        picked: Option<String>,
    },
}

/// Notices of workriver's that may hold words the user wrote with an act of theirs: a filter, no
/// proof of who wrote.
const TOLD: [RecordKind; 6] = [RecordKind::GateAnswered, RecordKind::FindingDecided, RecordKind::FindingNoted, RecordKind::TaskNoted, RecordKind::TaskDropped, RecordKind::Intent];

/// A hit as it was passed.
struct Seen {
    at: Passed,
    gate: Option<Task>,
    excerpt: String,
}

/// R29. `time` says after each message whether to read on: the answer is what was found by then.
pub fn find(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, s: &Search, time: &dyn Fn() -> bool) -> Result<Found, Error> {
    let p = c.principal(view)?;
    // By role: a worker may read the places of its teamlead (R14).
    authorize(&p, Action::FindChat, &p.agent().map_or_else(Target::none, |a| Target::agent(a.clone())))?;
    let scope = access_chat::scope(&p)?;
    let sought = Sought {
        told: TOLD.map(RecordKind::code).to_vec(),
        // One author's words hold no gate: the message of its making is workriver's.
        of: s.sought.by.is_none().then(|| RecordKind::Task.code()),
        ..s.sought.clone()
    };
    let (mut shown, mut found, mut read, mut stopped) = (Vec::new(), 0, 0, None);
    chat.pass(view, &scope, s.channel.clone(), &sought, &mut |at| {
        let gate = match &at.of {
            Some(task) => gate_made(b, view, &at, task)?,
            None => None,
        };
        let asked = at.asks.as_deref().and_then(Asked::of);
        let message: Vec<&str> = at.text.as_deref().into_iter().chain(asked.iter().flat_map(|a| &a.questions).flat_map(parts)).collect();
        let of_gate: Vec<&str> = gate.iter().flat_map(|g| [g.title.as_str(), &g.text].into_iter().chain(g.options.iter().map(|o| o.label.as_str()))).collect();
        read += usize::from(at.text.is_some()) + usize::from(gate.is_some());
        // One message is one hit: the gate's, where both match.
        let gate_found = gate.is_some() && s.words.stand_in(&of_gate);
        if gate_found || s.words.stand_in(&message) {
            found += 1;
            if shown.len() < s.limit {
                let excerpt = s.words.excerpt(if gate_found { &of_gate } else { &message });
                shown.push(Seen { excerpt, gate: gate.filter(|_| gate_found), at: at.clone() });
            }
        }
        let more = time();
        if !more {
            stopped = Some(at);
        }
        Ok(more)
    })?;
    let before = if found > shown.len() { shown.last().map(|h| h.at.id.to_string()) } else { stopped.as_ref().map(|at| at.id.to_string()) };
    Ok(Found { hits: hits(b, view, chat, c, shown)?, found, read, back_to: stopped.map(|at| at.created_at), before })
}

/// What a question of a card says.
fn parts(q: &Question) -> impl Iterator<Item = &str> {
    std::iter::once(q.title.as_str()).chain(q.options.iter().map(String::as_str))
}

/// The gate whose making the message tells of, if it is one's: of its intent, and its thread's root.
fn gate_made(b: &Sqlite, view: &View<'_>, at: &Passed, task: &str) -> Result<Option<Task>, Fault> {
    let id = TaskId::parse(task).map_err(|_| broken(&at.id))?;
    let task = work::tasks_in(b, view, &[id])?.pop();
    Ok(task.filter(|t| t.kind == Kind::Gate && Some(&t.intent) == at.intent.as_ref() && t.thread_root == at.id))
}

fn broken(message: &MessageId) -> Fault {
    Fault::new(FaultKind::Broken, format!("message {message}: what it names is not here"))
}

/// What is said of each hit, read for those shown alone.
fn hits(b: &Sqlite, view: &View<'_>, chat: &Chat<Sqlite>, c: &Caller<'_, Sqlite>, shown: Vec<Seen>) -> Result<Vec<Hit>, Error> {
    let ids: Vec<MessageId> = shown.iter().filter(|h| h.gate.is_none()).map(|h| h.at.id.clone()).collect();
    let messages: BTreeMap<MessageId, Message> = chat.beginnings(view, &access_chat::scope(&c.principal(view)?)?, &ids)?.into_iter().map(|m| (m.id.clone(), m)).collect();
    let heads = heads(b, view, messages.values(), false)?;
    let files = files::of_messages(b, view, &ids)?;
    // The card a post of the user's answers is in its draft, also once the question is open again.
    let card = |m: &Message| m.draft.as_deref().filter(|_| m.author == Author::Human).and_then(|d| DraftId::parse(d).ok()).map(|d| d.opening().0);
    let questions = question::of_cards(b, view, &messages.values().filter_map(card).collect::<Vec<_>>())?;
    let intents: BTreeSet<IntentId> = shown.iter().filter_map(|h| h.at.intent.clone()).collect();
    let titles: BTreeMap<IntentId, String> = work::named_intents(b, view, c, &intents.into_iter().collect::<Vec<_>>())?.into_iter().map(|(i, _)| (i.id, i.title)).collect();
    let mut records = Records::default();
    shown
        .into_iter()
        .map(|Seen { at, gate, excerpt }| {
            let of = match gate {
                Some(g) => {
                    let (stands, picked) = stands(&g);
                    Of::Gate { id: g.id.to_string(), stands: stands.into(), picked, title: g.title }
                }
                None => {
                    let m = messages.get(&at.id).ok_or_else(|| broken(&at.id))?;
                    let kind = m.record.as_ref().and_then(|r| RecordKind::of(&r.kind));
                    let marks = [
                        (m.author == Author::System && kind.is_some_and(|k| TOLD.contains(&k)), "a notice, which may hold the user's words"),
                        (m.author == Author::Human && m.void_requested, "the user asked it back: no instruction of theirs"),
                        (card(m).is_some_and(|q| questions.contains_key(&q)), "an answer: the question and its choices are the asking agent's words"),
                    ];
                    Of::Message {
                        head: heads.of(m)?,
                        marks: marks.into_iter().filter(|(holds, _)| *holds).map(|(_, mark)| mark.to_string()).collect(),
                        about: about(b, view, c, &mut records, m, kind)?,
                        files: files.get(&m.id).map_or(0, Vec::len),
                    }
                }
            };
            Ok(Hit { intent: at.intent.as_ref().and_then(|i| titles.get(i).cloned()), message: at.id.to_string(), created_at: at.created_at, excerpt, of })
        })
        .collect()
}

/// How a gate was answered, and the option picked.
fn stands(g: &Task) -> (&'static str, Option<String>) {
    match (g.state, g.result) {
        (TaskState::Dropped, _) => ("dropped", None),
        (_, None) => ("not answered", None),
        (_, Some(GateResult::Done)) => ("answered: done", None),
        (_, Some(GateResult::Problem)) => ("answered: a problem", None),
        (_, Some(GateResult::Answered)) => match g.options.iter().find(|o| Some(&o.id) == g.picked.as_ref()) {
            Some(o) => ("answered with the option (an agent's words)", Some(o.label.clone())),
            None => ("answered with none of its options: its note says what", None),
        },
    }
}

/// What the task or the finding of a message is called, by its own row.
fn about(b: &Sqlite, view: &View<'_>, c: &Caller<'_, Sqlite>, records: &mut Records, m: &Message, kind: Option<RecordKind>) -> Result<Option<(String, String)>, Error> {
    let (Some(kind), Some(r)) = (kind, &m.record) else { return Ok(None) };
    let finding = matches!(kind, RecordKind::Finding | RecordKind::FindingNoted | RecordKind::FindingDecided);
    if !finding && !kind.is_task() {
        return Ok(None);
    }
    records.read(b, view, c, &m.id, kind, &r.id)?;
    let named = if finding {
        records.findings.get(&r.id).and_then(Option::as_ref).map(|f| ("finding", f.name()))
    } else {
        records.tasks.get(&r.id).and_then(Option::as_ref).map(|t| (if t.kind == Kind::Gate { "gate" } else { "task" }, t.title.clone()))
    };
    Ok(named.map(|(what, name)| (what.to_string(), name)))
}
