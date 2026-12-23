//! Items (sidecar.md 5B.3): one content block of a turn of ours is one item, named
//! `<message id>:<index>`, the message's id from `message_start` and the index from the
//! block's start. A block's start is the model's output (`ModelOutput`); its deltas are `delta`
//! rows that keep no frame (4.1, decision 99), each saying what its text is a piece of (`of`: a
//! text block's `message`, a thinking's `reasoning`, a tool use's `input`, as JSON); its `assistant` frame, which comes while the
//! block is open (5A.3 row 7), is its `message`, `reasoning` or `tool` row. A tool's result is
//! its `tool` row completed. What these hold belongs to the turn and ends with it. An
//! `assistant` frame with an `error` field is the CLI's own word on a failed call, never the
//! model's (5A.3 row 5): its words are the turn's `result`'s, and the frame gives nothing. A
//! frame that cannot be named from what was shown before it (no turn of ours open, no block
//! open, a tool use not reported started) is the frame, whole.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::Claude;
use super::turns::{Previous, Turn};
use crate::adapter::{Fact, other, row};

#[derive(Debug, Default)]
pub(super) struct Items {
    /// The message being streamed, by its id.
    message: Option<String>,
    /// The index of its block open now.
    block: Option<u64>,
    /// Each tool use of the turn reported started, by its id: its item and its kind.
    calls: HashMap<String, (String, &'static str)>,
}

impl Items {
    /// The open block's item.
    fn open(&self) -> Option<String> {
        Some(format!("{}:{}", self.message.as_deref()?, self.block?))
    }

    /// The item of the tool use `call`, when it was reported started in this turn.
    pub(super) fn item_of(&self, call: &str) -> Option<String> {
        self.calls.get(call).map(|(item, _)| item.clone())
    }
}

/// The kind of a tool's row, by the tool's name.
pub(super) fn tool_kind(name: &str) -> &'static str {
    match name {
        "Bash" => "command",
        "Edit" | "Write" | "NotebookEdit" => "file",
        "WebSearch" | "WebFetch" => "web",
        n if n.starts_with("mcp__") => "mcp",
        _ => "other",
    }
}

impl Claude {
    /// A `stream_event`, of the open turn.
    pub(super) fn stream(&mut self, frame: &Value) -> Vec<Fact> {
        let Some(Turn { name, items, spoke, .. }) = self.turns.open.as_mut() else { return vec![other(frame.clone())] };
        let event = frame.get("event").unwrap_or(&Value::Null);
        match (event.get("type").and_then(Value::as_str), event.get("index").and_then(Value::as_u64)) {
            (Some("message_start"), _) => match event.pointer("/message/id").and_then(Value::as_str) {
                Some(id) => {
                    items.message = Some(id.to_owned());
                    Vec::new()
                }
                None => vec![other(frame.clone())],
            },
            (Some("content_block_start"), Some(index)) if items.message.is_some() => {
                items.block = Some(index);
                *spoke = true;
                self.marked = None;
                vec![Fact::ModelOutput { turn: name.clone() }]
            }
            (Some("content_block_delta"), Some(index)) if items.block == Some(index) => {
                let d = event.get("delta").unwrap_or(&Value::Null);
                let mut facts = vec![Fact::Streamed];
                let piece = [("text", "message"), ("thinking", "reasoning"), ("partial_json", "input")].into_iter().find_map(|(field, of)| Some((d.get(field)?, of)));
                if let (Some(item), Some((text, of))) = (items.open(), piece) {
                    facts.push(row("delta", json!({"item": item, "of": of, "text": text})));
                }
                facts
            }
            (Some("content_block_stop"), Some(index)) if items.block == Some(index) => {
                items.block = None;
                Vec::new()
            }
            (Some("message_delta" | "message_stop"), _) => Vec::new(),
            _ => vec![other(frame.clone())],
        }
    }

    /// An `assistant` frame of the open turn: the open block, as its row. One with `error`
    /// keeps the class for the turn's end. Only the `result` says its words.
    pub(super) fn assistant(&mut self, frame: &Value) -> Vec<Fact> {
        // Include the CLI's own turns. An assistant inside our turn without
        // its block start is unplaced: no preceding answer is known then.
        let answer = || frame["uuid"].as_str().filter(|s| !s.is_empty()).map(|s| Previous::Answer(s.to_owned()));
        let Some(turn) = self.turns.open.as_mut() else {
            if frame["error"].is_null() {
                self.turns.previous = answer();
            }
            return vec![other(frame.clone())];
        };
        if !frame["error"].is_null() {
            turn.error = frame["error"].as_str().map(str::to_owned);
            return Vec::new();
        }
        turn.previous = None;
        let items = &mut turn.items;
        let (Some(item), Some([b])) = (items.open(), frame.pointer("/message/content").and_then(Value::as_array).map(Vec::as_slice)) else {
            self.turns.previous = None;
            return vec![other(frame.clone())];
        };
        self.turns.previous = answer();
        match b.get("type").and_then(Value::as_str) {
            Some("text") => vec![row("message", json!({"item": item, "text": b.get("text")}))],
            Some("thinking") => vec![row("reasoning", json!({"item": item, "text": b.get("thinking")}))],
            Some("tool_use") => match (b.get("id").and_then(Value::as_str), b.get("name").and_then(Value::as_str)) {
                (Some(id), Some(name)) => {
                    let kind = tool_kind(name);
                    items.calls.insert(id.to_owned(), (item.clone(), kind));
                    vec![row("tool", json!({"item": item, "call": id, "tool": kind, "phase": "started", "title": name, "input": b.get("input")}))]
                }
                _ => vec![other(frame.clone())],
            },
            _ => vec![other(frame.clone())],
        }
    }

    /// A `user` frame of the open turn that is not our echo: each tool result completes its
    /// tool's row. A frame with anything else, or a result of a tool use not reported started,
    /// is the frame, whole.
    pub(super) fn tool_results(&mut self, frame: &Value) -> Vec<Fact> {
        let Some(Turn { items, .. }) = self.turns.open.as_mut() else { return vec![other(frame.clone())] };
        let content = frame.pointer("/message/content").and_then(Value::as_array).cloned().unwrap_or_default();
        let rows: Option<Vec<Fact>> = content
            .iter()
            .map(|b| match (b.get("type").and_then(Value::as_str), b.get("tool_use_id").and_then(Value::as_str)) {
                (Some("tool_result"), Some(call)) => items.calls.get(call).map(|(item, kind)| row("tool", json!({"item": item, "call": call, "tool": kind, "phase": "completed", "output": b.get("content"), "error": b.get("is_error")}))),
                _ => None,
            })
            .collect();
        match rows {
            Some(rows) if !rows.is_empty() => rows,
            _ => vec![other(frame.clone())],
        }
    }
}
