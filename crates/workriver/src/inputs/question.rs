//! What an agent asks the user and does not wait for (chat.md 7): a card in the conversation,
//! by `chat post --ask` or made of Codex's output (`agents::question`), and the row that says how
//! it stands. The user's answer is their message to who asked, its draft the card's id and, from
//! the second opening on, that opening's number. Whether an open question still waits is stored
//! nowhere: [`may_wait`] says it, for every list, number and refusal.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize};
use ts_rs::TS;
use workriver_chat::{Chat, ChatStore, Message, Quiet, RecordRef, clean, one_line};
use workriver_unit::Fault;

use super::store::Own;
use super::{InputsStore, Post};
use crate::access::chat::{self as access_chat, Channel, Place, Recipient, Scope};
use crate::access::{Action, AgentRef, Caller, Error, Target, Why, authorize};
use crate::agents::{self, AgentState, AgentsStore};
use crate::ids::{AgentId, IntentId, MessageId, ProjectId};
use crate::projects::{self, ProjectsStore};
use crate::work::{self, By, Phase, RecordKind, WorkStore, options::{COUNT, MAX_LABEL}};

const O: Own = Own(());

/// The questions of `--ask` an agent may have that wait.
const MOST: usize = 8;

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

    /// The first thing it asks, which names it in a list.
    pub fn title(&self) -> &str {
        self.questions.first().map_or("", |q| &q.title)
    }
}

/// `Answered`: by this message of the user's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Open,
    Answered(MessageId),
    Settled,
}

/// How the question of `card` stands: who asked, and where its card is. `opening` is one more each
/// time an answer came to nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub card: MessageId,
    pub agent: AgentId,
    pub project: ProjectId,
    pub intent: Option<IntentId>,
    pub state: State,
    pub opening: u32,
}

impl Row {
    pub fn answer(&self) -> Option<&MessageId> {
        match &self.state {
            State::Answered(m) => Some(m),
            _ => None,
        }
    }
}

/// What a question stands or falls with: who asks, and the project and the intent its card is in.
type Of<'a> = (&'a AgentId, &'a ProjectId, Option<&'a IntentId>);

/// Which of these questions may wait for the user: the agent is not closed, the intent is under
/// way, the project is open. **The one place that says so.** Nothing is written when one of these
/// ends, so a question waits again when it goes on.
fn may_wait<B: AgentsStore + WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, of: &[Of<'_>]) -> Result<Vec<bool>, Fault> {
    if of.is_empty() {
        return Ok(vec![]);
    }
    let agents: Vec<_> = of.iter().map(|q| q.0.clone()).collect::<BTreeSet<_>>().into_iter().collect();
    let agents: BTreeSet<_> = agents::agents_in(b, view, &agents)?.into_iter().filter(|a| a.state != AgentState::Closed).map(|a| a.id).collect();
    let intents: Vec<_> = of.iter().filter_map(|q| q.2.cloned()).collect::<BTreeSet<_>>().into_iter().collect();
    let intents: BTreeSet<_> = work::intents_in(b, view, &intents)?.into_iter().filter(|i| i.state.phase() == Phase::UnderWay).map(|i| i.id).collect();
    let projects: BTreeSet<_> = projects::open_projects_here(b, view)?.into_iter().map(|p| p.id).collect();
    Ok(of.iter().map(|(agent, project, intent)| agents.contains(*agent) && projects.contains(*project) && intent.is_none_or(|i| intents.contains(i))).collect())
}

/// `rows`, each with whether it may wait.
fn looked_at<B: AgentsStore + WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, rows: Vec<Row>) -> Result<impl Iterator<Item = (Row, bool)> + use<B>, Fault> {
    let may = may_wait(b, view, &rows.iter().map(|q| (&q.agent, &q.project, q.intent.as_ref())).collect::<Vec<_>>())?;
    Ok(rows.into_iter().zip(may))
}

/// The questions that wait for the user, all or one agent's, oldest first.
pub fn waiting<B: InputsStore + AgentsStore + WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, agent: Option<&AgentId>) -> Result<Vec<Row>, Fault> {
    Ok(looked_at(b, view, b.open_questions(O, view, agent)?)?.filter_map(|(q, may)| may.then_some(q)).collect())
}

/// Those of `cards` that are a question's, each with whether it may wait.
pub fn of_cards<B: InputsStore + AgentsStore + WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, cards: &[MessageId]) -> Result<BTreeMap<MessageId, (Row, bool)>, Fault> {
    let rows = if cards.is_empty() { vec![] } else { b.questions_in(O, view, cards)? };
    Ok(looked_at(b, view, rows)?.map(|q| (q.0.card.clone(), q)).collect())
}

fn one<B: InputsStore + AgentsStore + WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, card: &MessageId) -> Result<Option<(Row, bool)>, Fault> {
    Ok(of_cards(b, view, std::slice::from_ref(card))?.remove(card))
}

fn invalid<T>(code: &'static str, said: impl Into<String>, name: &'static str, id: &MessageId) -> Result<T, Error> {
    Err(Error::Invalid(Why::new(code, said.into()).with(name, id)))
}

fn elsewhere<T>() -> Result<T, Error> {
    Err(workriver_chat::Error::Refused(workriver_chat::Refusal::RootElsewhere).into())
}

/// Refuses what is no longer open, and says how it stands.
fn open(q: &Row, may_wait: bool) -> Result<(), Error> {
    let id = &q.card;
    match &q.state {
        State::Answered(m) => Err(Error::Invalid(Why::new("inputs.question_answered", format!("Question {id} was answered by the user: message {m}.")).with("question", id).with("message", m))),
        State::Settled => invalid("inputs.question_settled", format!("Question {id} was settled by its asker."), "question", id),
        State::Open if !may_wait => invalid("inputs.question_over", format!("Question {id} is over: its agent, its intent or its project has ended."), "question", id),
        State::Open => Ok(()),
    }
}

fn intent_of(place: &Place) -> Option<&IntentId> {
    match &place.channel {
        Channel::Intent(i) => Some(i),
        Channel::Project(_) => None,
    }
}

/// Posts the card of a question, a message to nobody, and writes its row, in the caller's unit
/// (W23a, T18a, X9a). `by` is `agent`'s scope.
#[allow(clippy::too_many_arguments)]
pub(crate) fn put<B: InputsStore + ChatStore>(b: &B, chat: &Chat<B>, unit: &mut B::Unit<'_>, by: &Scope, agent: &AgentRef, place: Place, text: &str, asked: &Asked, draft: Option<&str>) -> Result<MessageId, Error> {
    let said = serde_json::to_string(asked).expect("a question is plain fields");
    let record = RecordRef { said: Some(said), ..RecordKind::Question.record(&agent.id) };
    let intent = intent_of(&place).cloned();
    let card = chat.post_quiet(unit, by, place, text, Quiet::Nobody, Some(record), draft)?;
    b.insert_question(O, unit, &Row { card: card.clone(), agent: agent.id.clone(), project: agent.project.clone(), intent, state: State::Open, opening: 1 })?;
    Ok(card)
}

/// Whether the question of `card` was asked by `--ask`, and not by Codex's tool: only its asker
/// settles it, it counts among the eight, and its thread has no second message of its asker's.
pub fn by_command(card: &Message) -> bool {
    card.draft.as_deref().and_then(agents::question::asked_in).is_none()
}

fn asked_by_command<B: ChatStore>(chat: &Chat<B>, view: &B::View<'_>, card: &MessageId) -> Result<Option<Message>, Error> {
    Ok(chat.given(view, card)?.filter(by_command))
}

/// W23a, T18a: `agent`'s post with `--ask`, authorized at its place. Its text is the background.
pub(super) fn ask<B: InputsStore + AgentsStore + WorkStore + ProjectsStore + ChatStore>(b: &B, chat: &Chat<B>, unit: &mut B::Unit<'_>, by: &Scope, agent: &AgentRef, p: &Post, ask: &Question) -> Result<MessageId, Error> {
    let wrong = |why: &str| Err(Error::Invalid(Why::new("inputs.question_invalid", why)));
    if p.place.root.is_some() || p.to.is_some() {
        return wrong("A question opens a topic of its own: name no thread and no recipient.");
    }
    let ask = Question { title: clean(&ask.title), options: ask.options.iter().map(|o| clean(o)).collect() };
    let differ = ask.options.iter().collect::<BTreeSet<_>>().len() == ask.options.len();
    let count = ask.options.is_empty() || COUNT.contains(&ask.options.len());
    if !count || !differ || !std::iter::once(&ask.title).chain(&ask.options).all(|t| one_line(t, MAX_LABEL)) {
        return wrong("Ask one matter in one line of at most 200 characters, with 2 to 8 different options or none.");
    }
    let view = B::view(unit);
    if may_wait(b, view, &[(&agent.id, &agent.project, intent_of(&p.place))])? != [true] {
        return Err(Error::Invalid(Why::new("inputs.question_over", "Nothing waits for the user here: this intent or its project has ended.")));
    }
    let mut waits = Vec::new();
    for q in waiting(b, view, Some(&agent.id))? {
        let Some(m) = asked_by_command(chat, view, &q.card)? else { continue };
        let asked = m.record.and_then(|r| Asked::of(&r.said?)).is_some_and(|a| a.questions.iter().any(|q| q.title == ask.title));
        if asked {
            return invalid("inputs.question_open", format!("You asked this already: message {}. It waits for the user.", q.card), "question", &q.card);
        }
        waits.push(q.card.to_string());
    }
    if waits.len() >= MOST {
        let ids = waits.join(", ");
        return Err(Error::Invalid(Why::new("inputs.questions_full", format!("You have {} open questions: message {ids}. Settle one, or wait for an answer.", waits.len())).with("questions", &ids)));
    }
    let text = if workriver_chat::shows_nothing(&p.text) { ask.title.clone() } else { format!("{}\n\n{}", ask.title, p.text) };
    let asked = Asked { questions: vec![ask], at: humantime::format_rfc3339_millis(crate::ids::now()).to_string() };
    put(b, chat, unit, by, agent, p.place.clone(), &text, &asked, p.draft.as_ref().map(|d| d.as_str()))
}

/// W22: the question that the user's post `p` answers, which its draft names. None when it names
/// none, and for the same post again, whose reply was lost: under its draft is the answer that
/// stands. Its place, its thread and its recipient are the question's own.
pub(super) fn answered_by<B: InputsStore + AgentsStore + WorkStore + ProjectsStore + ChatStore>(b: &B, chat: &Chat<B>, view: &B::View<'_>, user: &Scope, p: &Post) -> Result<Option<MessageId>, Error> {
    let Some(draft) = &p.draft else { return Ok(None) };
    let (card, opening) = draft.opening();
    let Some((q, may_wait)) = one(b, view, &card)? else { return Ok(None) };
    let own = chat.place_of(view, user, &card)?.map(|at| Place::thread(at.channel, at.root.unwrap_or(card.clone())));
    if own.as_ref() != Some(&p.place) || p.to != Some(Recipient::Agent(q.agent.clone())) {
        return elsewhere();
    }
    if let State::Answered(m) = &q.state
        && chat.drafted(view, user, draft.as_str())?.as_ref() == Some(m)
        && chat.given(view, m)?.is_some_and(|a| a.text == clean(&p.text))
    {
        return Ok(None);
    }
    open(&q, may_wait)?;
    if q.opening != opening {
        return invalid("inputs.question_opening", format!("Question {card} was opened again since this answer was written."), "question", &card);
    }
    Ok(Some(card))
}

/// Whoever put a question or a gate before the user in the thread `place` writes no second message
/// to the user beside it while it waits, unless the user wrote there since.
pub(super) fn beside<B: InputsStore + AgentsStore + WorkStore + ProjectsStore + ChatStore>(b: &B, chat: &Chat<B>, view: &B::View<'_>, agent: &AgentRef, place: &Place) -> Result<(), Error> {
    let Some(root) = &place.root else { return Ok(()) };
    let (waits, since) = if let Some((q, true)) = one(b, view, root)?
        && q.state == State::Open
        && q.agent == agent.id
        && asked_by_command(chat, view, root)?.is_some()
    {
        (Why::new("inputs.waits_in_thread", format!("Question {root} waits for the user here. To change it: workriver chat settle {root}, then ask again.")).with("question", root), String::new())
    } else {
        let gates = work::waiting_gates(b, view, &[agent.project.clone()].into())?;
        let Some(g) = gates.into_iter().find(|g| g.task.thread_root == *root && g.task.made_by == Some(By::Agent(agent.id.clone()))) else { return Ok(()) };
        let id = &g.task.id;
        (Why::new("inputs.waits_in_thread", format!("Gate {id} waits for the user here. Add to it with: workriver task note")).with("gate", id), g.since)
    };
    if chat.user_wrote(view, place, &since)? { Ok(()) } else { Err(Error::Invalid(waits)) }
}

/// W23b, T18b: who asked the question of `card` settles it, which says nothing of an answer: the
/// user answered in words, or it is no longer needed. Settled already, it is the same again.
pub fn settle<B: InputsStore + AgentsStore + WorkStore + ProjectsStore + ChatStore>(b: &B, chat: &Chat<B>, c: &Caller<'_, B>, card: &MessageId) -> Result<(), Error> {
    c.write(b, |unit| {
        let view = B::view(unit);
        let p = c.principal(view)?;
        let scope = access_chat::scope(&p)?;
        let Some((q, may_wait)) = one(b, view, card)? else { return elsewhere() };
        if chat.place_of(view, &scope, card)?.is_none() {
            return elsewhere();
        }
        // Codex's own names no agent here, so it is refused to everyone as another's is.
        let asker = asked_by_command(chat, view, card)?.map(|_| agents::agent(b, view, &q.agent)).transpose()?.flatten();
        authorize(&p, Action::QuestionSettle, &asker.map_or_else(Target::none, |a| Target::agent(agents::reference(&a))))?;
        if q.state == State::Settled {
            return Ok(());
        }
        open(&q, may_wait)?;
        Ok(b.settle_question(O, unit, card)?)
    })
}

/// X16a, in the unit that records how the delivery of `message` ended: it came to nothing, so the
/// question it still answers is open once more.
pub(crate) fn reopen<B: InputsStore>(b: &B, unit: &mut B::Unit<'_>, message: &MessageId) -> Result<(), Fault> {
    b.reopen_question(O, unit, message)
}
