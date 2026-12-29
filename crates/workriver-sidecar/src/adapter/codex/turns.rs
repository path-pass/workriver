//! Turns (sidecar.md 5.2 to 5.4): a prompt is `turn/start` with the entry's id; the harness
//! turn is named once per id, by whichever frame names it first; the echo and the success
//! reply name it as the entry's (`Echo`, `Accepted`) and end nothing; the interrupt, whose reply settles nothing; the end with the
//! turn's last usage and diff. And the revert (section 10): a turn that failed "cannot be used
//! now" in which no item but the user's own started or completed, still the tip, is removed
//! from the thread, so the try that follows puts one copy of the message before the model.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::Codex;
use super::quota;
use super::wire::{self, Call};
use crate::adapter::{Fact, HarnessEnd, Out, UnusableOf};
use crate::launch::Guide;

pub(super) enum Compaction {
    Item,
    Legacy,
}

#[derive(Debug, Default)]
pub(super) struct Turns {
    /// Every harness turn named so far: a later frame of it names nothing again (5.2).
    named: HashSet<String>,
    /// The turn named last: the thread's tip, as far as this start has seen.
    tip: Option<String>,
    /// The turns named by a frame that an empty failed turn does not consist of: never
    /// reverted (section 10).
    spoke: HashSet<String>,
    /// The turn an error of the list was read for (8.2).
    unusable: Option<String>,
    /// The `turn/start` asked for while a revert had no reply: its entry and its parameters.
    held: Option<(String, Value)>,
    /// The last usage and diff each running turn reported (5.4).
    usage: HashMap<String, Value>,
    diff: HashMap<String, Value>,
    /// Completed items minus legacy notifications per running (thread, turn) (5.4).
    compactions: HashMap<(String, String), i64>,
}

impl Turns {
    /// Pair the two forms one for one. Only the item has an id, so the protocol cannot
    /// distinguish a duplicate from two different compactions in one turn reported one
    /// in each form. The manager accepted counting those two as one: an undercount in
    /// a case nobody has seen is preferable to a double count.
    /// A report without threadId or turnId (neither form's schema allows one) pairs under
    /// the empty id; turn/completed never removes that balance, so such reports pair across turns.
    pub(super) fn compacted(&mut self, params: &Value, form: Compaction) -> Option<Fact> {
        let of = |k: &str| params.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
        let step = match form {
            Compaction::Item => 1,
            Compaction::Legacy => -1,
        };
        let balance = self.compactions.entry((of("threadId"), of("turnId"))).or_default();
        *balance += step;
        (*balance * step > 0).then_some(Fact::Compacted)
    }

    /// Whether `turn` is named now for the first time; it is then the tip.
    fn named(&mut self, turn: &str) -> bool {
        let new = !turn.is_empty() && self.named.insert(turn.to_owned());
        if new {
            self.tip = Some(turn.to_owned());
        }
        new
    }

    /// The fact that names `turn`, the first time only.
    fn name(&mut self, turn: &str) -> Option<Fact> {
        self.named(turn).then(|| Fact::TurnStarted { turn: turn.to_owned() })
    }

    /// A notification or a request of the harness: one that names a turn (`turnId`, or
    /// `turn.id`) and is not of the frames an empty failed turn consists of marks the turn:
    /// the revert leaves it (section 10).
    pub(super) fn heard(&mut self, method: &str, params: &Value) {
        let turn = params.get("turnId").or_else(|| params.pointer("/turn/id")).and_then(Value::as_str);
        if let Some(turn) = turn.filter(|_| !of_an_empty_turn(method, params)) {
            self.spoke.insert(turn.to_owned());
        }
    }
}

/// The frames an empty failed turn consists of, as 0.174.0 sent them for a turn that failed
/// at once with the usage error (T7, section 10): its start, the user's own item, the error
/// and its end. (The reply to our `turn/start` names it too, and is a reply, not heard.)
fn of_an_empty_turn(method: &str, params: &Value) -> bool {
    match method {
        "turn/started" | "turn/completed" | "error" => true,
        "item/started" | "item/completed" => params.pointer("/item/type").and_then(Value::as_str) == Some("userMessage"),
        _ => false,
    }
}

impl Codex {
    /// The guide, when the core asks for it, goes before the delivery's text, which follows
    /// unchanged (5.1, M10). Held while a revert has no reply.
    pub(super) fn write_prompt(&mut self, entry: &str, text: &str, guide: Option<&Guide>, out: &mut Out) {
        let text = match guide {
            Some(g) => format!("{}\n\n{text}", g.text),
            None => text.to_owned(),
        };
        let params = json!({"threadId": self.session.thread(), "input": [{"type": "text", "text": text}], "clientUserMessageId": entry});
        if self.calls.reverting() {
            self.turns.held = Some((entry.to_owned(), params));
        } else {
            self.calls.call("turn/start", params, Call::Prompt { entry: entry.to_owned() }, out);
        }
    }

    /// The reply to `turn/start`: a success names the turn it gives (M2: for a prompt that
    /// joined a running turn, that turn) as the entry's, as its echo does, and ends nothing; an
    /// error is the prompt's refusal, or, of the list, "cannot be used now" (8.2).
    pub(super) fn prompted(&mut self, entry: &str, result: Result<&Value, &Value>) -> Vec<Fact> {
        match result {
            Ok(r) => {
                let turn = r.pointer("/turn/id").and_then(Value::as_str).unwrap_or_default();
                let named = self.turns.name(turn);
                let ours = (!turn.is_empty()).then(|| Fact::Accepted { entry: entry.to_owned(), turn: turn.to_owned() });
                named.into_iter().chain(ours).collect()
            }
            Err(e) => vec![quota::unusable(e, UnusableOf::Write { entry: entry.to_owned() }).unwrap_or_else(|| Fact::Refused { entry: entry.to_owned(), error: wire::words(e) })],
        }
    }

    /// The `error` notification: one of the list is `Unusable` at once, before its turn's end
    /// (8.2); any other is the failed turn's, which its end gives.
    pub(super) fn error(&mut self, params: &Value) -> Vec<Fact> {
        let turn = params.get("turnId").and_then(Value::as_str).unwrap_or_default().to_owned();
        let Some(fact) = params.get("error").and_then(|e| quota::unusable(e, UnusableOf::Turn { turn: turn.clone() })) else { return Vec::new() };
        self.turns.unusable = Some(turn);
        vec![fact]
    }

    /// A frame of a turn: its start, its end, its usage and its diff. None for any other.
    pub(super) fn turn_frame(&mut self, method: &str, params: &Value, out: &mut Out) -> Option<Vec<Fact>> {
        let of = |p: &str| params.pointer(p).and_then(Value::as_str).unwrap_or_default().to_owned();
        Some(match method {
            "turn/started" => self.turns.name(&of("/turn/id")).into_iter().collect(),
            "turn/completed" => {
                let turn = of("/turn/id");
                // An end names its turn too: a reply read after it runs nothing again.
                self.turns.named(&turn);
                let (usage, diff) = (self.turns.usage.remove(&turn), self.turns.diff.remove(&turn));
                // This bounds memory: no report of a turn follows its turn/completed, so none sees the removal.
                self.turns.compactions.remove(&(of("/threadId"), turn.clone()));
                let how = match params.pointer("/turn/status").and_then(Value::as_str) {
                    Some("interrupted") => HarnessEnd::Interrupted,
                    Some("failed") => HarnessEnd::Failed,
                    _ => HarnessEnd::Completed,
                };
                let mut facts = Vec::new();
                if how == HarnessEnd::Failed {
                    // The failed turn's error is a notice (4.5).
                    let error = params.pointer("/turn/error").map(wire::words).unwrap_or_else(|| "the turn failed and Codex gave no error".into());
                    facts.push(Fact::Notice { text: error, level: "error".into(), show: true });
                }
                // The error of the list is its own turn's: another turn's end leaves it.
                let unusable = self.turns.unusable.take_if(|u| *u == turn).is_some();
                // A line read before "up" has no thread to revert.
                if how == HarnessEnd::Failed
                    && unusable
                    && !self.turns.spoke.contains(&turn)
                    && self.turns.tip.as_deref() == Some(turn.as_str())
                    && let Some(thread) = self.session.given()
                {
                    self.calls.call("thread/revert", json!({"threadId": thread, "beforeTurnId": turn}), Call::Revert { turn: turn.clone() }, out);
                }
                facts.push(Fact::TurnEnded { turn, how, usage, diff });
                facts
            }
            "thread/tokenUsage/updated" => {
                self.turns.usage.insert(of("/turnId"), params.get("tokenUsage").cloned().unwrap_or(Value::Null));
                Vec::new()
            }
            "turn/diff/updated" => {
                self.turns.diff.insert(of("/turnId"), params.get("diff").cloned().unwrap_or(Value::Null));
                Vec::new()
            }
            _ => return None,
        })
    }

    /// The last outstanding revert's reply releases the held `turn/start`. A
    /// success removed the turn from the thread: its id names nothing any more, here or in
    /// the core (`Reverted`).
    pub(super) fn reverted(&mut self, turn: String, result: Result<&Value, &Value>, out: &mut Out) -> Vec<Fact> {
        if !self.calls.reverting() && let Some((entry, params)) = self.turns.held.take() {
            self.calls.call("turn/start", params, Call::Prompt { entry }, out);
        }
        match result {
            Ok(_) => {
                self.turns.named.remove(&turn);
                vec![Fact::Reverted { turn }]
            }
            Err(_) => Vec::new(),
        }
    }

    /// The echo: the user's item that carries an entry's id, at its start or its end. It names
    /// its turn and ends nothing.
    pub(super) fn echo(&mut self, item: &Value, turn: &str) -> Vec<Fact> {
        match item.get("clientId").and_then(Value::as_str) {
            Some(entry) => {
                self.turns.named(turn);
                vec![Fact::Echo { entry: entry.to_owned(), turn: turn.to_owned() }]
            }
            None => Vec::new(),
        }
    }
}
