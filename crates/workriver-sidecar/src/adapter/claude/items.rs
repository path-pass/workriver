//! Items (sidecar.md 5B.3): one content block is one item, named `<message id>:<index>`, the
//! message's id from `message_start` and the index from the block's events. A block's start is
//! the model's output (`ModelOutput`); its deltas are `delta` rows that keep no frame (4.1,
//! decision 99); its `assistant` frame, which comes while the block is open (5A.3 row 7), is
//! its `message`, `reasoning` or `tool` row. A tool's result is its `tool` row completed. An
//! `assistant` frame with an `error` field is the CLI's own word on a failed call, never the
//! model's (5A.3 row 5): a shown notice.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::Claude;
use crate::adapter::{Fact, other, row};

#[derive(Debug, Default)]
pub(super) struct Items {
    /// The message being streamed, by its id.
    message: Option<String>,
    /// The index of its block open now.
    open: Option<u64>,
    /// Each tool use reported started and not yet completed, by its id: its item and its kind.
    calls: HashMap<String, (String, &'static str)>,
}

/// The kind of a tool's row, by the tool's name.
fn tool_kind(name: &str) -> &'static str {
    match name {
        "Bash" => "command",
        "Edit" | "Write" | "NotebookEdit" => "file",
        "WebSearch" | "WebFetch" => "web",
        n if n.starts_with("mcp__") => "mcp",
        _ => "other",
    }
}

/// A row with the frame's source, when it is a sub-agent's (the vendor's schema:
/// `parent_tool_use_id`, `agent_id`).
fn sourced(frame: &Value, kind: &str, mut body: Value) -> Fact {
    let source = frame.get("agent_id").filter(|v| !v.is_null()).or_else(|| frame.get("parent_tool_use_id").filter(|v| !v.is_null()));
    if let (Some(s), Some(b)) = (source, body.as_object_mut()) {
        b.insert("source".into(), s.clone());
    }
    row(kind, body)
}

impl Claude {
    fn item_name(&self) -> String {
        format!("{}:{}", self.items.message.as_deref().unwrap_or_default(), self.items.open.unwrap_or_default())
    }

    /// A `stream_event`.
    pub(super) fn stream(&mut self, frame: &Value) -> Vec<Fact> {
        let event = frame.get("event").unwrap_or(&Value::Null);
        match event.get("type").and_then(Value::as_str) {
            Some("message_start") => {
                self.items.message = event.pointer("/message/id").and_then(Value::as_str).map(str::to_owned);
                Vec::new()
            }
            Some("content_block_start") => {
                self.items.open = event.get("index").and_then(Value::as_u64);
                self.turns.open.clone().map(|turn| Fact::ModelOutput { turn }).into_iter().collect()
            }
            Some("content_block_delta") => {
                let d = event.get("delta").unwrap_or(&Value::Null);
                let piece = d.get("text").or_else(|| d.get("thinking")).or_else(|| d.get("partial_json"));
                let mut facts = vec![Fact::Streamed];
                if let Some(text) = piece {
                    facts.push(row("delta", json!({"item": self.item_name(), "text": text})));
                }
                facts
            }
            Some("content_block_stop" | "message_delta" | "message_stop") => Vec::new(),
            _ => vec![other(frame.clone())],
        }
    }

    /// An `assistant` frame: the open block, as its row; one with `error`, a shown notice.
    pub(super) fn assistant(&mut self, frame: &Value) -> Vec<Fact> {
        let blocks = frame.pointer("/message/content").and_then(Value::as_array).cloned().unwrap_or_default();
        if frame.get("error").is_some_and(|e| !e.is_null()) {
            let text: String = blocks.iter().filter_map(|b| b.get("text").and_then(Value::as_str)).collect();
            return vec![Fact::Notice { text, level: "error".into(), show: true }];
        }
        let item = self.item_name();
        blocks
            .iter()
            .map(|b| match b.get("type").and_then(Value::as_str) {
                Some("text") => sourced(frame, "message", json!({"item": item, "text": b.get("text")})),
                Some("thinking") => sourced(frame, "reasoning", json!({"item": item, "text": b.get("thinking")})),
                Some("tool_use") => {
                    let name = b.get("name").and_then(Value::as_str).unwrap_or_default();
                    let kind = tool_kind(name);
                    if let Some(id) = b.get("id").and_then(Value::as_str) {
                        self.items.calls.insert(id.to_owned(), (item.clone(), kind));
                    }
                    sourced(frame, "tool", json!({"item": item, "call": b.get("id"), "tool": kind, "phase": "started", "title": name, "input": b.get("input")}))
                }
                _ => other(frame.clone()),
            })
            .collect()
    }

    /// A `user` frame that is not our echo: each tool result completes its tool's row; any
    /// other content is the frame, whole.
    pub(super) fn tool_results(&mut self, frame: &Value) -> Vec<Fact> {
        let content = frame.pointer("/message/content").and_then(Value::as_array).cloned().unwrap_or_default();
        let results: Vec<&Value> = content.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_result")).collect();
        if results.is_empty() {
            return vec![other(frame.clone())];
        }
        results
            .into_iter()
            .map(|b| {
                let call = b.get("tool_use_id").and_then(Value::as_str).unwrap_or_default();
                let (item, kind) = self.items.calls.remove(call).unwrap_or_else(|| (call.to_owned(), "other"));
                sourced(frame, "tool", json!({"item": item, "call": call, "tool": kind, "phase": "completed", "output": b.get("content"), "error": b.get("is_error")}))
            })
            .collect()
    }
}
