//! Agents as the API answers them (R12, R19, R24's parts): an agent's row and its situation,
//! what waits for it, the processes of an agent or a machine, a machine's load, an agent's
//! output.

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;

use super::inputs::Sweep;
use super::ms;
use crate::access;
use crate::agents::{self, AgentNotice, AgentState, By, CloseOutcome, Listed, ListedForm};
use crate::code::{Git, Taken};
use crate::delivery::{self, Kind as DeliveryKind, State as DeliveryState};
use crate::work::Cause;
use crate::views::agent::{FileRefusal, Situation, WaitingRow};
use crate::views::said::{self, TakeBack, Word};
use crate::views::{AgentParts, machine};
use workriver_sidecar::file::Item;

/// An agent's role. The chat crate's `Role` carries no wire type (it takes no serde): this is
/// its spelling on the wire, one arm per role.
#[derive(Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Role {
    Manager,
    Teamlead,
    Worker,
}

impl From<access::Role> for Role {
    fn from(r: access::Role) -> Role {
        match r {
            access::Role::Manager => Role::Manager,
            access::Role::Teamlead => Role::Teamlead,
            access::Role::Worker => Role::Worker,
        }
    }
}

/// R12's base of an agent: its row. Never what its close found ([`Agent`]'s `close_outcome`,
/// R19's part).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct AgentRow {
    pub id: String,
    pub machine: Option<String>,
    pub project: String,
    pub intent: Option<String>,
    pub role: Role,
    pub name: String,
    pub harness: Option<String>,
    pub model: Option<String>,
    pub runs_model: Option<String>,
    pub runs_version: Option<String>,
    pub generation: u32,
    pub turn: u32,
    pub state: AgentState,
    pub state_since_ms: u64,
    /// As its harness said it: shown as itself (wire.md 3).
    pub unusable_reason: Option<String>,
    pub unusable_since_ms: Option<u64>,
    /// None for a role's row never started (data.md 6.1).
    pub started_by: Option<By>,
    pub closed_generation: Option<u32>,
    pub start_error: Option<Cause>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub harness_error: Option<agents::HarnessError>,
    pub blind: Option<String>,
}

impl From<&agents::Agent> for AgentRow {
    fn from(a: &agents::Agent) -> AgentRow {
        AgentRow {
            id: a.id.to_string(),
            machine: a.machine.as_ref().map(ToString::to_string),
            project: a.project.to_string(),
            intent: a.intent().map(ToString::to_string),
            role: a.role().into(),
            name: a.name.clone(),
            harness: a.start.as_ref().map(|s| s.harness.clone()),
            model: a.start.as_ref().and_then(|s| s.model.clone()),
            runs_model: a.runs_model.clone(),
            runs_version: a.runs_version.clone(),
            generation: a.generation,
            turn: a.turn,
            state: a.state,
            state_since_ms: ms(&a.state_since),
            unusable_reason: a.unusable_reason.clone(),
            unusable_since_ms: a.unusable_since.as_ref().map(ms),
            started_by: a.start.as_ref().map(|s| s.started_by.clone()),
            closed_generation: a.closed_generation,
            start_error: a.start_error.as_deref().map(Cause::of),
            harness_error: a.harness_error,
            blind: a.blind.as_ref().map(ToString::to_string),
        }
    }
}

/// The message an agent's harness holds now, and since when.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Held {
    pub message: String,
    pub since: Option<String>,
}

/// What waits for an agent: the message it holds, and how many wait behind it.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Waits {
    pub held: Option<Held>,
    pub waiting: u32,
}

/// A stop or a close the user ordered, with its delivery's state and words.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Order {
    pub id: String,
    pub kind: DeliveryKind,
    pub generation: Option<u32>,
    pub turn: Option<u32>,
    pub state: DeliveryState,
    pub reason: Option<String>,
    pub word: Word,
}

impl From<&delivery::Delivery> for Order {
    fn from(d: &delivery::Delivery) -> Order {
        Order { id: d.thing.to_string(), kind: d.kind, generation: d.generation, turn: d.turn, state: d.state, reason: d.reason.clone(), word: said::word(d) }
    }
}

/// An agent as `agents` and `agents/{id}` answer it (rule 1): R12's base and its situation;
/// R19's part, what its last close found (null when no close was accounted for), present only
/// when R19 allows the caller; the user's receipts (its orders, what waits for it).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Agent {
    #[serde(flatten)]
    pub row: AgentRow,
    pub situation: Situation,
    pub start_again: bool,
    /// The removed machine that alone keeps it from being started again, by its name.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub removed_machine: Option<String>,
    /// Since when its machine has been cut off, whatever the agent's own state.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cut_off_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub file_refusal: Option<FileRefusal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub close_outcome: Option<Option<CloseOutcome>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub leftovers: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub waits: Option<Waits>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub orders: Option<Vec<Order>>,
    // Present when the user can move this manager. Will it start by itself?
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub move_automatic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stopped_on: Option<String>,
    /// What runs in the background of an idle agent, for the user alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub background: Option<Background>,
}

/// An idle agent's background commands: the first one's text, as its harness gives it, and
/// how many run.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Background {
    pub text: String,
    pub count: u32,
}

impl From<&AgentParts> for Agent {
    fn from(a: &AgentParts) -> Agent {
        Agent {
            row: (&a.agent).into(),
            situation: a.situation.clone(),
            start_again: a.start_again,
            move_automatic: a.move_automatic,
            stopped_on: a.stopped_on.clone(),
            removed_machine: a.removed_machine.clone(),
            cut_off_ms: a.cut_off.as_ref().map(ms),
            file_refusal: a.file_refusal,
            close_outcome: a.close_outcome.clone(),
            leftovers: a.leftovers,
            waits: a.waits.as_ref().map(|w| Waits { held: w.held.as_ref().map(|t| Held { message: t.row.thing.to_string(), since: t.begun_at.clone() }), waiting: w.waiting }),
            orders: a.orders.as_ref().map(|o| o.iter().map(Order::from).collect()),
            background: a.background.as_ref().map(|b| Background { text: b.text().to_owned(), count: b.count() }),
        }
    }
}

/// A message, an answer, a stop or a close that waits for an agent (R24's list).
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct WaitingItem {
    pub id: String,
    pub kind: DeliveryKind,
    pub sender: String,
    pub state: DeliveryState,
    pub message: Option<String>,
    pub first_line: Option<String>,
    /// In place of `first_line`: workriver's notice of an agent, by its kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub notice: Option<AgentNotice>,
    pub generation: Option<u32>,
    pub turn: Option<u32>,
    pub created_at: String,
    pub begun_at: Option<String>,
    pub take_back: Option<TakeBack>,
}

impl From<&WaitingRow> for WaitingItem {
    fn from(w: &WaitingRow) -> WaitingItem {
        let d = &w.row.row;
        WaitingItem {
            id: d.thing.to_string(),
            kind: d.kind,
            sender: w.sender.clone(),
            state: d.state,
            message: w.message.as_ref().map(ToString::to_string),
            first_line: w.first_line.clone(),
            notice: w.notice.clone(),
            generation: d.generation,
            turn: d.turn,
            created_at: w.row.created_at.clone(),
            begun_at: w.row.begun_at.clone(),
            take_back: w.take_back,
        }
    }
}

/// The processes of an agent or a machine as listed: its entries, whether the list is
/// whole, and (the user's) what it could not read.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Processes {
    pub items: Vec<ListedForm>,
    pub complete: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub incomplete: Option<Vec<String>>,
}

impl From<&machine::Shown> for Processes {
    fn from(l: &machine::Shown) -> Processes {
        Processes { items: l.entries.iter().map(Listed::form).collect(), complete: l.complete, incomplete: l.incomplete.clone() }
    }
}

/// An agent's output file and its size.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct OutputFile {
    pub agent: String,
    pub size: u64,
}

/// A machine's processes, its agents' output files and their total, the names of the agents
/// they are of, and (the user's) its sweeps.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct MachineProcesses {
    #[serde(flatten)]
    pub listing: Processes,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub incomplete_by_agent: Option<BTreeMap<String, Vec<String>>>,
    pub files: Vec<OutputFile>,
    pub total: u64,
    pub names: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sweeps: Option<Vec<Sweep>>,
    /// Absent when it is not known: an older machine, or a git that did not answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub git: Option<Git>,
    /// Of the always-on machine alone, where the copies of the code are.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub copies: Option<Taken>,
}

impl From<&machine::MachineProcesses> for MachineProcesses {
    fn from(m: &machine::MachineProcesses) -> MachineProcesses {
        MachineProcesses {
            listing: (&m.listing).into(),
            incomplete_by_agent: m.incomplete_by_agent.as_ref().map(|by| by.iter().map(|(a, lines)| (a.to_string(), lines.clone())).collect()),
            files: m.files.iter().map(|(a, size)| OutputFile { agent: a.to_string(), size: *size }).collect(),
            total: m.total,
            names: m.names.iter().map(|(a, name)| (a.to_string(), name.clone())).collect(),
            sweeps: m.sweeps.as_ref().map(|s| s.iter().map(|s| Sweep::of(s, false)).collect()),
            git: m.git.clone(),
            copies: None,
        }
    }
}

/// A machine's load: its samples of the last hour, oldest first, a step apart, and why the
/// last reading failed when it did.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Load {
    pub step_seconds: u64,
    pub samples: Vec<crate::metrics::Sample>,
    pub error: Option<String>,
}

/// A row of an agent's output as the page draws it: whole (its frame as text when asked,
/// page.md 5.3), larger than a page alone (its sizes), or unreadable (its place alone).
#[derive(Serialize, TS)]
#[serde(untagged)]
#[ts(export_to = "wire.ts")]
pub enum OutputItem {
    Row {
        file: String,
        seq: u64,
        generation: u32,
        turn: u32,
        kind: String,
        at: String,
        #[ts(type = "unknown")]
        body: serde_json::Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        raw: Option<String>,
    },
    Large { file: String, seq: u64, generation: u32, turn: u32, kind: String, at: String, large: LargeSizes },
    Unreadable {
        file: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        generation: Option<u32>,
        seq: u64,
        unreadable: bool,
    },
}

/// The sizes of a row too large for a page: its body and its frame, in bytes.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct LargeSizes {
    pub body: usize,
    pub raw: usize,
}

impl From<&(agents::output::At,Item)> for OutputItem {
    fn from((key,i): &(agents::output::At,Item)) -> OutputItem {
        let file = key.file.clone();
        match i {
            Item::Row(r) => OutputItem::Row {
                file, seq: r.seq,
                generation: r.generation,
                turn: r.turn,
                kind: r.kind.clone(),
                at: r.at.clone(),
                body: r.body.clone(),
                raw: r.raw.as_ref().map(|raw| String::from_utf8_lossy(raw).into_owned()),
            },
            Item::Large { seq, generation, turn, kind, at, body, raw } => {
                OutputItem::Large { file, seq: *seq, generation: *generation, turn: *turn, kind: kind.clone(), at: at.clone(), large: LargeSizes { body: *body, raw: *raw } }
            }
            Item::Unreadable { seq, .. } => OutputItem::Unreadable { file, generation: key.generation, seq: *seq, unreadable: true },
        }
    }
}

/// A page of an agent's output (R13): its rows, where it was read up to forward, the
/// positions of more each way while more remains, and whether its file was replaced.
/// When stopped, "source" means the machine could not read the file.
/// Otherwise the reason is the data service's refusal verbatim.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct OutputPage {
    pub items: Vec<OutputItem>,
    pub upto: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub older: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub newer: Option<String>,
    /// There only when it was.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub file_changed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stopped: Option<String>,
}

/// One row of the output with its frame.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct OutputRow {
    pub item: OutputItem,
}

/// What the output route answers: a page, or one row.
#[derive(Serialize, TS)]
#[serde(untagged)]
#[ts(export_to = "wire.ts")]
pub enum Output {
    Page(OutputPage),
    Row(OutputRow),
}
