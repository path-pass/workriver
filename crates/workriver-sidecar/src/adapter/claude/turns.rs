//! Turns (sidecar.md 5B.1): a prompt is one `user` frame with a UUID of its own write and
//! `priority: "later"`; Claude names no turn, so the adapter names them, `c1`, `c2`, ... for
//! its own life. A turn begins at `command_lifecycle` `started` naming a prompt of ours (it
//! comes before the model is asked; the echo comes only with the model's first reply, and an
//! interrupt before it ends the turn with no echo at all: 5A.3 rows 4 and 11, cases `f6` and
//! `s5`), and nothing else begins one. The next `result` ends it, and what the turn held (its
//! items, whether it was interrupted) ends with it. The interrupt names no turn; one that
//! meets a turn's end stops neither that turn nor the next (`s14`).

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::Claude;
use super::items::Items;
use super::wire::Call;
use crate::adapter::{Fact, HarnessEnd, Out, UnusableOf, line, other};
use crate::launch::Guide;

#[derive(Debug, Default)]
pub(super) struct Turns {
    /// The last turn named: `c<last>`.
    last: u32,
    /// Each prompt prepared and not yet begun: its UUID, its entry. A UUID is one write's
    /// (Claude does not run a UUID it has seen again: 5A.3 row 3).
    written: HashMap<String, String>,
    /// The turn begun and not yet ended.
    pub(super) open: Option<Turn>,
    /// Taken at the next turn's start. An unanswered failure leaves this
    /// unknown unless the rewind confirms what was kept.
    pub(super) previous: Option<Previous>,
    rewind: Option<Rewind>,
    rewind_disabled: bool,
}

#[derive(Debug)]
pub(super) enum Previous {
    Empty,
    Resumed,
    Answer(String),
}

impl Previous {
    /// Only the first rewind after resume relies on the reply itself to
    /// identify the preceding answer. Later replies must name that same ID.
    fn confirmed(self, reply: &Value) -> Option<Self> {
        let preceding = reply.get("precedingAssistantUuid")?;
        match self {
            Self::Empty => (preceding.is_null() && reply["lastKeptUuids"] == json!([])).then_some(Self::Empty),
            Self::Resumed => {
                let id = preceding.as_str().filter(|s| !s.is_empty())?;
                (reply["lastKeptUuids"].as_array()?.last()? == id).then(|| Self::Answer(id.to_owned()))
            }
            Self::Answer(ref id) => (preceding == id).then_some(self),
        }
    }
}

impl Turns {
    pub(super) fn new(resumed: bool) -> Self {
        Self { previous: Some(if resumed { Previous::Resumed } else { Previous::Empty }), ..Self::default() }
    }
}

/// The history we expect to keep and the one write that can be due meanwhile.
#[derive(Debug)]
struct Rewind {
    turn: String,
    target: String,
    previous: Previous,
    held: Option<Vec<u8>>,
}

/// A turn of ours, from its `started` to its `result`.
#[derive(Debug, Default)]
pub(super) struct Turn {
    pub(super) name: String,
    uuid: String,
    pub(super) previous: Option<Previous>,
    /// An interrupt was written while it ran.
    interrupted: bool,
    pub(super) items: Items,
    pub(super) error: Option<String>,
    pub(super) named_limit: bool,
    pub(super) spoke: bool,
}

fn usage(frame: &Value) -> Option<Value> {
    let mut spent = Map::new();
    for key in ["usage", "modelUsage"] {
        if let Some(field) = frame.get(key).filter(|v| v.is_object()) {
            spent.insert(key.into(), field.clone());
        }
    }
    if let Some(cost) = frame.get("total_cost_usd").filter(|v| v.is_number()) {
        spent.insert("total_cost_usd".into(), cost.clone());
    }
    (!spent.is_empty()).then_some(Value::Object(spent))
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
        let prompt = line(&json!({"type": "user", "uuid": uuid, "session_id": "", "parent_tool_use_id": null, "message": {"role": "user", "content": text}, "priority": "later"}));
        if let Some(rewind) = &mut self.turns.rewind {
            rewind.held = Some(prompt);
        } else {
            out.write(prompt);
        }
        self.turns.written.insert(uuid, entry.to_owned());
    }

    /// `command_lifecycle`: `started` of a prompt of ours begins a turn and names it as the
    /// entry's (`Echo`); it ends nothing. `queued`, `completed` and `cancelled` say nothing, nor does a
    /// `started` of a UUID not ours; any other state is the frame, whole.
    pub(super) fn lifecycle(&mut self, frame: &Value) -> Vec<Fact> {
        match frame.get("state").and_then(Value::as_str) {
            Some("started") => {}
            Some("queued" | "completed" | "cancelled") => return Vec::new(),
            _ => return vec![other(frame.clone())],
        }
        let Some((uuid, entry)) = frame.get("command_uuid").and_then(Value::as_str).and_then(|u| self.turns.written.remove_entry(u)) else { return Vec::new() };
        self.turns.last += 1;
        let name = format!("c{}", self.turns.last);
        self.turns.open = Some(Turn { name: name.clone(), uuid, previous: self.turns.previous.take(), ..Turn::default() });
        vec![Fact::TurnStarted { turn: name.clone() }, Fact::Echo { entry, turn: name }]
    }

    /// The core stops only a turn the adapter named, so one is open; when its `result` came
    /// meanwhile, the interrupt stops nothing (`s14`) and marks nothing.
    pub(super) fn interrupt(&mut self, out: &mut Out) {
        self.calls.call(json!({"subtype": "interrupt"}), Call::Interrupt, out);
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
    /// shown notice (4.5) unless the same mark already stands (5B.4). Otherwise
    /// `Completed`. The words are the result's alone, from `errors` or `result`. In
    /// every failed turn measured the result holds them: `s6`'s four errors and `p5` in
    /// `result`, the same text as the CLI's error frame before it; `sa` in `errors`. Its usage
    /// as it came. With no turn open it says nothing.
    pub(super) fn result(&mut self, frame: &Value, out: &mut Out) -> Vec<Fact> {
        let Some(turn) = self.turns.open.take() else { return Vec::new() };
        let mut facts = Vec::new();
        let how = if turn.interrupted && frame["subtype"] == "error_during_execution" {
            HarnessEnd::Interrupted
        } else if frame["is_error"].as_bool() == Some(true) {
            let mut words = frame["errors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
            if words.trim().is_empty() {
                words = frame["result"].as_str().unwrap_or_default().to_owned();
            }
            let reason = match turn.error.as_deref() {
                Some("authentication_failed") if self.subscription => Some("sign_in"),
                Some("rate_limit") if turn.named_limit => Some("quota"),
                _ => None,
            };
            let mut text = (!words.trim().is_empty()).then_some(words);
            if let Some(reason) = reason.filter(|_| !turn.spoke && !turn.interrupted) {
                // No later prompt written. The conditional flag let 2.1.346
                // remove even an answered prompt (5B.4).
                if !self.turns.rewind_disabled
                    && self.turns.written.is_empty()
                    && let Some(previous) = turn.previous
                {
                    self.calls.call(json!({"subtype": "rewind_conversation", "target_message_uuid": turn.uuid}), Call::Rewind, out);
                    self.turns.rewind = Some(Rewind { turn: turn.name.clone(), target: turn.uuid, previous, held: None });
                }
                facts.push(Fact::Unusable { reason: reason.into(), text: text.clone(), of: UnusableOf::Turn { turn: turn.name.clone() } });
                if self.marked == Some(reason) {
                    text = None;
                } else {
                    self.marked = text.as_ref().map(|_| reason);
                }
            }
            if let Some(text) = text {
                facts.push(Fact::Notice { text, level: "error".into(), show: true });
            }
            HarnessEnd::Failed
        } else {
            HarnessEnd::Completed
        };
        facts.push(Fact::TurnEnded { turn: turn.name, how, usage: usage(frame), diff: None });
        facts
    }

    /// A reply or the next minute releases the write. A late reply finds
    /// nothing pending. Only the user list says which prompts were removed.
    pub(super) fn rewound(&mut self, reply: Option<&Value>, out: &mut Out) -> Vec<Fact> {
        let Some(rewind) = self.turns.rewind.take() else { return Vec::new() };
        let kept = reply.filter(|r| r["rewound"] == true && r["removedUserMessageUuids"] == json!([rewind.target]))
            .and_then(|r| rewind.previous.confirmed(r));
        if let Some(prompt) = rewind.held {
            out.write(prompt);
        }
        if let Some(previous) = kept {
            self.turns.previous.get_or_insert(previous);
            vec![Fact::Reverted { turn: rewind.turn }]
        } else {
            self.turns.rewind_disabled = true;
            vec![Fact::Log(format!("Claude rewind of {} unconfirmed, disabling rewind for this generation", rewind.turn))]
        }
    }
}
