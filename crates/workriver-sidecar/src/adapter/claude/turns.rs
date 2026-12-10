//! Turns (sidecar.md 5B.1): a prompt is one `user` frame with a UUID of its own write and
//! `priority: "later"`; Claude names no turn, so the adapter names them, `c1`, `c2`, ... for
//! its own life. A turn begins at `command_lifecycle` `started` naming a prompt of ours (it
//! comes before the model is asked; the echo comes only with the model's first reply, and an
//! interrupt before it ends the turn with no echo at all: 5A.3 rows 4 and 11, cases `f6` and
//! `s5`), and nothing else begins one. The next `result` ends it, and what the turn held (its
//! items, whether it was interrupted) ends with it. The interrupt names no turn; one that
//! meets a turn's end stops neither that turn nor the next (`s14`).

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::Claude;
use super::items::Items;
use super::wire::Call;
use crate::adapter::{Fact, HarnessEnd, Out, line, other};
use crate::launch::Guide;

#[derive(Debug, Default)]
pub(super) struct Turns {
    /// The last turn named: `c<last>`.
    last: u32,
    /// Each prompt written and not yet begun: its UUID, its entry. A UUID is one write's
    /// (Claude does not run a UUID it has seen again: 5A.3 row 3).
    written: HashMap<String, String>,
    /// The turn begun and not yet ended.
    pub(super) open: Option<Turn>,
}

/// A turn of ours, from its `started` to its `result`.
#[derive(Debug)]
pub(super) struct Turn {
    pub(super) name: String,
    /// An interrupt was written while it ran.
    interrupted: bool,
    pub(super) items: Items,
}

/// A `result` frame, by the fields the vendor's schema requires (`SDKResultSuccess`,
/// `SDKResultError` of `@anthropic-ai/claude-agent-sdk` 0.3.337) of the two subtypes measured:
/// `success` (also a failed call's and `auto` unable to check an action's, with `is_error`:
/// 5A.3 row 6) and `error_during_execution` (an interrupted turn's). A frame that does not
/// decode ends nothing.
#[derive(Deserialize)]
#[serde(tag = "subtype")]
enum Ended {
    #[serde(rename = "success")]
    Success {
        is_error: bool,
        result: String,
        /// Not in the schema's `SDKResultSuccess`; measured: null on a failed call (`s6`,
        /// `p5`), the words on `auto` unable to check an action (`sa`).
        errors: Option<Vec<String>>,
        #[serde(flatten)]
        spent: Spent,
    },
    #[serde(rename = "error_during_execution")]
    Execution {
        is_error: bool,
        errors: Vec<String>,
        #[serde(flatten)]
        spent: Spent,
    },
}

#[derive(Deserialize)]
struct Spent {
    usage: Map<String, Value>,
    #[serde(rename = "modelUsage")]
    model_usage: Map<String, Value>,
    total_cost_usd: f64,
}

impl Claude {
    /// The guide, when the core asks for it, goes before the delivery's text, which follows
    /// unchanged (5.1's third row).
    pub(super) fn write_prompt(&mut self, entry: &str, text: &str, guide: Option<&Guide>, out: &mut Out) {
        let text = match guide {
            Some(g) => format!("{}\n\n{text}", g.text),
            None => text.to_owned(),
        };
        let uuid = Uuid::now_v7().to_string();
        out.write(line(&json!({"type": "user", "uuid": uuid, "session_id": "", "parent_tool_use_id": null, "message": {"role": "user", "content": text}, "priority": "later"})));
        self.turns.written.insert(uuid, entry.to_owned());
    }

    /// `command_lifecycle`: `started` of a prompt of ours begins a turn and names it as the
    /// entry's (`Echo`); it ends nothing. `queued` and `completed` say nothing, nor does a
    /// `started` of a UUID not ours; any other state is the frame, whole.
    pub(super) fn lifecycle(&mut self, frame: &Value) -> Vec<Fact> {
        match frame.get("state").and_then(Value::as_str) {
            Some("started") => {}
            Some("queued" | "completed") => return Vec::new(),
            _ => return vec![other(frame.clone())],
        }
        let Some(entry) = frame.get("command_uuid").and_then(Value::as_str).and_then(|u| self.turns.written.remove(u)) else { return Vec::new() };
        self.turns.last += 1;
        let name = format!("c{}", self.turns.last);
        self.turns.open = Some(Turn { name: name.clone(), interrupted: false, items: Items::default() });
        vec![Fact::TurnStarted { turn: name.clone() }, Fact::Echo { entry, turn: name }]
    }

    /// The core stops only a turn the adapter named, so one is open; when its `result` came
    /// meanwhile, the interrupt stops nothing (`s14`) and marks nothing.
    pub(super) fn interrupt(&mut self, out: &mut Out) {
        self.calls.call("interrupt", Call::Interrupt, out);
        self.interrupted();
    }

    /// The open turn is being stopped by a write of ours: an interrupt, or a deny with
    /// `interrupt` (s4); its `error_during_execution` is then `Interrupted`.
    pub(super) fn interrupted(&mut self) {
        if let Some(t) = self.turns.open.as_mut() {
            t.interrupted = true;
        }
    }

    /// `result` ends the open turn: `Interrupted` when it ends `error_during_execution` after
    /// an interrupt of ours; else `Failed` when it is marked an error (`is_error`), its words a
    /// shown notice (4.5); else `Completed`. The words are the result's alone: its `errors`, else its `result`. In
    /// every failed turn measured the result holds them: `s6`'s four errors and `p5` in
    /// `result`, the same text as the CLI's error frame before it; `sa` in `errors`. Its usage
    /// as it came. With no turn open it says nothing.
    pub(super) fn result(&mut self, frame: &Value) -> Vec<Fact> {
        let Ok(ended) = Ended::deserialize(frame) else { return vec![other(frame.clone())] };
        let Some(turn) = self.turns.open.take() else { return Vec::new() };
        let (how, words, spent) = match ended {
            Ended::Execution { spent, .. } if turn.interrupted => (HarnessEnd::Interrupted, String::new(), spent),
            Ended::Execution { is_error, errors, spent } => (if is_error { HarnessEnd::Failed } else { HarnessEnd::Completed }, errors.join("\n"), spent),
            Ended::Success { is_error, result, errors, spent } => {
                let errors = errors.unwrap_or_default();
                let how = if is_error { HarnessEnd::Failed } else { HarnessEnd::Completed };
                (how, if errors.is_empty() { result } else { errors.join("\n") }, spent)
            }
        };
        let mut facts = Vec::new();
        if matches!(how, HarnessEnd::Failed) && !words.is_empty() {
            facts.push(Fact::Notice { text: words, level: "error".into(), show: true });
        }
        let usage = json!({"usage": spent.usage, "modelUsage": spent.model_usage, "total_cost_usd": spent.total_cost_usd});
        facts.push(Fact::TurnEnded { turn: turn.name, how, usage: Some(usage), diff: None });
        facts
    }
}
