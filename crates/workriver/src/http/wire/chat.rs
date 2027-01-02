//! Messages as the API answers them (R14 with its parts), what a delivery says (page.md
//! section 9), and what ids and typed names name (page.md 3.4).

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use workriver_chat as wc;

use super::inputs::Approval;
use super::ms;
use crate::inputs::{Asked, question};
use crate::agents::{AgentNotice, AgentState};
use crate::delivery::Kind as DeliveryKind;
use crate::ids::{AttachmentId, FindingId, TaskId, TodoId};
use crate::merges::FoundMerged;
use crate::projects::{Audience, ScheduleState};
use crate::views::said::{self, TakeBack, Word};
use crate::views::names::{Named, Resolved};
use crate::views::{self, MessageParts, Messages, Read};
use crate::work::{Counted, FindingState, GateResult, Kind, RecordKind, TaskState};

/// A channel: a project's or an intent's.
#[derive(Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Channel {
    Project { id: String },
    Intent { id: String },
}

/// Where a message is: its channel, and the thread's root when it is in one.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Place {
    pub channel: Channel,
    pub root: Option<String>,
}

impl From<&wc::Place> for Place {
    fn from(p: &wc::Place) -> Place {
        let channel = match &p.channel {
            wc::Channel::Project(id) => Channel::Project { id: id.to_string() },
            wc::Channel::Intent(id) => Channel::Intent { id: id.to_string() },
        };
        Place { channel, root: p.root.as_ref().map(ToString::to_string) }
    }
}

/// Who wrote a message.
#[derive(Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Author {
    User,
    Agent { agent: String },
    System,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum MessageKind {
    Text,
    System,
}

/// A message's record (a card): its kind and id. What the card draws of it is in the list's
/// `Records`, under that id, and absent there when the record's own row refuses the caller.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Record {
    pub kind: RecordKind,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub failed: Option<Failed>,
    /// What the text says of an agent, by its kind; none on a record from before the kinds.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub notice: Option<AgentNotice>,
    /// What the text says of a merge found without the user's yes.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub merged: Option<FoundMerged>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub question: Option<QuestionCard>,
}

/// How a question stands; `over`: open, and its agent, its intent or its project has ended.
#[derive(Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum QuestionState {
    Open,
    Answered,
    Settled,
    Over,
}

/// What an agent asks the user and does not wait for (page.md 8.4), and the user's answer. An
/// answer is a message under the draft `ID` of its card, from the second `opening` on `ID:2`.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct QuestionCard {
    #[serde(flatten)]
    pub asked: Asked,
    pub state: QuestionState,
    pub opening: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub answer: Option<Box<Message>>,
}

/// The records that the cards of a list show, by id: each once, however many messages name it.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Records {
    pub tasks: BTreeMap<String, TaskCard>,
    pub findings: BTreeMap<String, FindingCard>,
    pub todos: BTreeMap<String, TodoCard>,
    /// The user's alone.
    pub rules: BTreeMap<String, RulesCard>,
    /// The suggested schedules, by id; empty for an agent (R28 is the user's).
    pub schedules: BTreeMap<String, ScheduleCard>,
    pub approvals: BTreeMap<String, Approval>,
}

impl From<&views::Records> for Records {
    fn from(r: &views::Records) -> Records {
        fn cards<'t, T, C: From<&'t T>>(read: &'t Read<T>) -> BTreeMap<String, C> {
            read.iter().filter_map(|(id, t)| Some((id.clone(), t.as_ref()?.into()))).collect()
        }
        Records { tasks: cards(&r.tasks), findings: cards(&r.findings), todos: cards(&r.todos), rules: cards(&r.rules), schedules: cards(&r.schedules), approvals: cards(&r.approvals) }
    }
}

/// What a card draws of its task, not
/// what the task asks, its notes or anything else of its own read (`tasks/{id}`).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct TaskCard {
    pub id: TaskId,
    pub intent: String,
    pub no: i64,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub subkind: Option<String>,
    pub title: String,
    pub state: TaskState,
    pub agent: Option<String>,
    pub thread_root: String,
    pub reviewed_sha: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub counted: Option<Counted>,
    pub result: Option<GateResult>,
    /// A gate that offers options.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub choice: bool,
    /// The words of the option its answer picked; none for Other, whose words are the answer's note.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub picked: Option<String>,
}

impl From<&crate::work::Task> for TaskCard {
    fn from(t: &crate::work::Task) -> TaskCard {
        TaskCard {
            id: t.id.clone(),
            intent: t.intent.to_string(),
            no: t.no,
            kind: t.kind,
            subkind: t.subkind.clone(),
            title: t.title.clone(),
            state: t.state,
            agent: t.agent.as_ref().map(ToString::to_string),
            thread_root: t.thread_root.to_string(),
            reviewed_sha: t.reviewed_sha.clone(),
            counted: t.counted.clone(),
            result: t.result,
            choice: !t.options.is_empty(),
            picked: t.options.iter().find(|o| Some(&o.id) == t.picked.as_ref()).map(|o| o.label.clone()),
        }
    }
}

/// What a card draws of its finding.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct FindingCard {
    pub id: FindingId,
    pub task: TaskId,
    /// Its level and its place within it, `P2-1`.
    pub name: String,
    pub state: FindingState,
}

impl From<&crate::work::Finding> for FindingCard {
    fn from(f: &crate::work::Finding) -> FindingCard {
        FindingCard { id: f.id.clone(), task: f.task.clone(), name: f.name(), state: f.state }
    }
}

/// What a card draws of its to-do: the intent it was started as.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct TodoCard {
    pub id: TodoId,
    pub intent: Option<String>,
}

impl From<&crate::projects::Todo> for TodoCard {
    fn from(t: &crate::projects::Todo) -> TodoCard {
        TodoCard { id: t.id.clone(), intent: t.intent.as_ref().map(ToString::to_string) }
    }
}

/// What a card draws of a suggested change of the project's rules, past ones too: which of the
/// three texts it is for. Whether it still waits is R2b's (`projects/{id}/rules`).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct RulesCard {
    pub audience: Audience,
}

impl From<&Audience> for RulesCard {
    fn from(a: &Audience) -> RulesCard {
        RulesCard { audience: *a }
    }
}

/// What a suggested schedule's card draws of it: what became of it.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct ScheduleCard {
    pub state: ScheduleState,
}

impl From<&ScheduleState> for ScheduleCard {
    fn from(state: &ScheduleState) -> ScheduleCard {
        ScheduleCard { state: *state }
    }
}

/// What did not get through, on its `delivery_failed` card: its words, and the card of the
/// thing that failed when it has one.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Failed {
    pub said: Said,
    pub card: Option<String>,
}

/// A file of a message, its row (R16 by its message's): what the page shows and asks
/// `attachments/{id}` for.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Attachment {
    pub id: AttachmentId,
    pub name: String,
    pub mime: String,
    pub size: u64,
}

impl From<&crate::files::Attachment> for Attachment {
    fn from(a: &crate::files::Attachment) -> Attachment {
        Attachment { id: a.id.clone(), name: a.name.clone(), mime: a.mime.clone(), size: a.size }
    }
}

/// A message as `chat`, `messages/{id}` and `messages?ids=` answer it (rule 1): what it holds
/// (R14), its files, which record it shows (`record`), and its delivery's words when the caller
/// may read them.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Message {
    pub id: String,
    pub project: String,
    pub place: Place,
    pub author: Author,
    pub kind: MessageKind,
    pub text: String,
    pub long: bool,
    pub record: Option<Record>,
    /// `human`, `manager`, `teamlead` or `agent:<id>`.
    pub recipient: Option<String>,
    pub created_at: String,
    pub pos: i64,
    /// A root's: its thread's replies, and those of them the page does not fold (chat.md 3.4).
    pub replies: Option<u32>,
    pub replies_shown: Option<u32>,
    /// Whether the user has unread replies there (chat.md 3.3): said to the user alone, when so.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub replies_unread: bool,
    pub draft: Option<String>,
    pub attachments: Vec<Attachment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub delivery: Option<Said>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub head: Option<String>,
}

impl From<&MessageParts> for Message {
    fn from(p: &MessageParts) -> Message {
        let m = &p.message;
        let author = match &m.author {
            wc::Author::Human => Author::User,
            wc::Author::Agent(a) => Author::Agent { agent: a.to_string() },
            wc::Author::System => Author::System,
        };
        let kind = match m.kind {
            wc::Kind::Text => MessageKind::Text,
            wc::Kind::System => MessageKind::System,
        };
        let record = m.record.as_ref().zip(p.kind).map(|(r, kind)| Record {
            kind,
            id: r.id.clone(),
            failed: p.failed.as_ref().map(|f| Failed { said: (&f.said).into(), card: f.card.as_ref().map(ToString::to_string) }),
            notice: r.said.as_deref().and_then(AgentNotice::of),
            merged: r.said.as_deref().and_then(FoundMerged::of),
            question: p.question.as_ref().zip(r.said.as_deref().and_then(Asked::of)).map(|((q, may_wait), asked)| QuestionCard {
                asked,
                state: match q.state {
                    question::State::Open if *may_wait => QuestionState::Open,
                    question::State::Open => QuestionState::Over,
                    question::State::Answered(_) => QuestionState::Answered,
                    question::State::Settled => QuestionState::Settled,
                },
                opening: q.opening,
                answer: p.answer.as_deref().map(|a| Box::new(a.into())),
            }),
        });
        Message {
            id: m.id.to_string(),
            head: p.head.clone(),
            project: m.project.to_string(),
            place: (&m.place).into(),
            author,
            kind,
            text: m.text.clone(),
            long: m.long,
            record,
            recipient: m.recipient.as_ref().map(|r| r.code()),
            created_at: m.created_at.clone(),
            pos: m.pos,
            replies: m.replies.map(|r| r.all),
            replies_shown: m.replies.map(|r| r.shown),
            replies_unread: m.replies.is_some_and(|r| r.unread),
            draft: m.draft.clone(),
            attachments: p.attachments.iter().map(Attachment::from).collect(),
            delivery: p.delivery.as_ref().map(Said::from),
        }
    }
}

/// What stands beside a delivery's words.
#[derive(Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Beside {
    /// The agent's state as its line has it; `started` false for a role never started.
    Agent { state: AgentState, started: bool },
    /// Its harness cannot be used now: why (as the harness said it) and since when.
    Unusable { reason: String, since_ms: u64 },
    /// A waiting message's place among its agent's waiting messages, from 1.
    Place { place: u32 },
    /// Its agent's machine was removed: the machine's name.
    MachineRemoved { machine: String },
    /// Its agent's machine is cut off: the machine's name.
    MachineCutOff { machine: String },
}

/// What a delivery says (page.md section 9), as codes: the dictionaries hold the words.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Said {
    pub kind: DeliveryKind,
    pub agent: String,
    pub word: Word,
    pub reason: Option<String>,
    pub beside: Option<Beside>,
    /// The row's time, as text: since when it waits or is in progress.
    pub since: Option<String>,
    pub take_back: Option<TakeBack>,
}

impl From<&said::Said> for Said {
    fn from(s: &said::Said) -> Said {
        let beside = s.beside.as_ref().map(|b| match b {
            said::Beside::Agent { state, started } => Beside::Agent { state: *state, started: *started },
            said::Beside::Unusable { reason, since } => Beside::Unusable { reason: reason.clone(), since_ms: ms(since) },
            said::Beside::Place(n) => Beside::Place { place: *n },
            said::Beside::MachineRemoved(machine) => Beside::MachineRemoved { machine: machine.clone() },
            said::Beside::MachineCutOff(machine) => Beside::MachineCutOff { machine: machine.clone() },
        });
        Said { kind: s.kind, agent: s.agent.to_string(), word: s.word, reason: s.reason.clone(), beside, since: s.since.clone(), take_back: s.take_back }
    }
}

/// What an id names (page.md 3.4): its kind, its page name, its title and whether it is an
/// earlier attempt; or that it is not here.
#[derive(Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Name {
    Intent { name: String, title: String, project: String, earlier: bool },
    Task { name: String, title: String, project: String, intent: String, earlier: bool },
    Agent { name: String },
    NotHere,
}

impl From<&Named> for Name {
    fn from(n: &Named) -> Name {
        match n {
            Named::Intent { name, title, project, earlier } => Name::Intent { name: name.clone(), title: title.clone(), project: project.to_string(), earlier: *earlier },
            Named::Task { name, title, project, intent, earlier } => Name::Task { name: name.clone(), title: title.clone(), project: project.to_string(), intent: intent.to_string(), earlier: *earlier },
            Named::Agent { name } => Name::Agent { name: name.clone() },
            Named::NotHere => Name::NotHere,
        }
    }
}

/// The names map of a list of messages, by id; none for a reader who gets none (rule 1:
/// absent, not empty).
#[derive(Serialize, TS)]
#[serde(transparent)]
#[ts(export_to = "wire.ts")]
pub struct Names(BTreeMap<String, Name>);

pub fn names(m: &Messages) -> Option<Names> {
    m.names.as_ref().map(Names::from)
}

impl From<&BTreeMap<String, Named>> for Names {
    fn from(names: &BTreeMap<String, Named>) -> Names {
        Names(names.iter().map(|(id, n)| (id.clone(), Name::from(n))).collect())
    }
}

/// A list of messages with the names its texts use.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct MessageItems {
    pub items: Vec<Message>,
    pub records: Records,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub names: Option<Names>,
}

impl From<&Messages> for MessageItems {
    fn from(m: &Messages) -> MessageItems {
        MessageItems { items: m.items.iter().map(Message::from).collect(), records: (&m.records).into(), names: names(m) }
    }
}

/// A page of messages with the names its texts use; `next` absent at the end.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct MessagePage {
    pub items: Vec<Message>,
    pub records: Records,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub next: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub names: Option<Names>,
}

impl MessagePage {
    pub fn of(m: &Messages, next: Option<String>) -> MessagePage {
        MessagePage { items: m.items.iter().map(Message::from).collect(), records: (&m.records).into(), next, names: names(m) }
    }
}

/// A typed name as it resolved (page.md 3.4 (b)): what it names, or that it names nothing
/// here.
#[derive(Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Resolution {
    Intent { name: String, id: String, title: String },
    Task { name: String, id: String, title: String },
    NotHere { name: String },
}

impl Resolution {
    pub fn of(name: &str, r: Option<&Resolved>) -> Resolution {
        let name = name.to_string();
        match r {
            Some(Resolved::Intent { id, title }) => Resolution::Intent { name, id: id.to_string(), title: title.clone() },
            Some(Resolved::Task { id, title }) => Resolution::Task { name, id: id.to_string(), title: title.clone() },
            None => Resolution::NotHere { name },
        }
    }
}
