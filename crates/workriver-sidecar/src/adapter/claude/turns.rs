//! Turns (sidecar.md 5B.2): a prompt is one `user` frame with a UUID of its own write and
//! `priority: "later"`; Claude names no turn, so the adapter names them, `c1`, `c2`, ... for
//! its own life. A turn begins at `command_lifecycle` `started` naming a prompt of ours (it
//! comes before the model is asked; the echo comes only with the model's first reply, and an
//! interrupt before it ends the turn with no echo at all: 5A.3 rows 4 and 11, cases `f6` and
//! `s5`), and nothing else begins one. The next `result` ends it. The interrupt names no turn.

use std::collections::HashMap;

use serde_json::{Value, json};
use uuid::Uuid;

use super::Claude;
use super::wire::Call;
use crate::adapter::{Fact, HarnessEnd, Out, line};
use crate::launch::Guide;

#[derive(Debug, Default)]
pub(super) struct Turns {
    /// The last turn named: `c<last>`.
    last: u32,
    /// Each prompt written and not yet begun: its UUID, its entry. A UUID is one write's
    /// (Claude does not run a UUID it has seen again: 5A.3 row 3).
    written: HashMap<String, String>,
    /// The turn begun and not yet ended.
    pub(super) open: Option<String>,
    /// An interrupt was written while the open turn ran.
    interrupted: bool,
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
    /// entry's (`Echo`); it ends nothing. Every other state, and a UUID not ours, says nothing.
    pub(super) fn lifecycle(&mut self, frame: &Value) -> Vec<Fact> {
        if frame.get("state").and_then(Value::as_str) != Some("started") {
            return Vec::new();
        }
        let Some(entry) = frame.get("command_uuid").and_then(Value::as_str).and_then(|u| self.turns.written.remove(u)) else { return Vec::new() };
        self.turns.last += 1;
        let turn = format!("c{}", self.turns.last);
        self.turns.open = Some(turn.clone());
        self.turns.interrupted = false;
        vec![Fact::TurnStarted { turn: turn.clone() }, Fact::Echo { entry, turn }]
    }

    pub(super) fn interrupt(&mut self, out: &mut Out) {
        self.calls.call("interrupt", Call::Interrupt, out);
        self.turns.interrupted = true;
    }

    /// `result` ends the open turn: `Interrupted` when it ends `error_during_execution` after
    /// an interrupt of ours; `Failed` when it is marked an error, the error a shown notice
    /// (4.5); else `Completed`. Its usage as it came. With no turn open it says nothing.
    pub(super) fn result(&mut self, frame: &Value) -> Vec<Fact> {
        let Some(turn) = self.turns.open.take() else { return Vec::new() };
        let interrupted = std::mem::take(&mut self.turns.interrupted);
        let usage = json!({"usage": frame.get("usage"), "modelUsage": frame.get("modelUsage"), "total_cost_usd": frame.get("total_cost_usd")});
        let mut facts = Vec::new();
        let how = if interrupted && frame.get("subtype").and_then(Value::as_str) == Some("error_during_execution") {
            HarnessEnd::Interrupted
        } else if frame.get("is_error") == Some(&Value::Bool(true)) {
            // Its `errors` are its own words (sa: `auto` unable to check an action). Its
            // `result` is not: on a failed call it repeats the CLI's message, which came as an
            // `assistant` frame with `error` and is a notice already (s6; the product case P5).
            let errors: Vec<&str> = frame.get("errors").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
            if !errors.is_empty() {
                facts.push(Fact::Notice { text: errors.join("\n"), level: "error".into(), show: true });
            }
            HarnessEnd::Failed
        } else {
            HarnessEnd::Completed
        };
        facts.push(Fact::TurnEnded { turn, how, usage: Some(usage), diff: None });
        facts
    }
}
