//! Items (sidecar.md 4.3): Codex's items as `message`, `reasoning` and `tool` rows; their
//! streamed deltas as `delta` rows, which keep no frame (4.1, decision 99). A `tool` row has
//! no `pid`: Codex's `processId` names no process (M6, "The command's process"). An
//! asynchronous question is an agent message, and is the `message` row it is (5.5).

use serde_json::{Value, json};

use super::{Codex, other};
use crate::adapter::{Event, Fact};

/// The item kinds the model begins: the first that starts in a harness turn after a prompt's
/// write is `ModelOutput`, the evidence of the message in that turn (5.2, decision 180). Not the
/// user's own item.
const MODEL: &[&str] = &["agentMessage", "plan", "reasoning", "commandExecution", "fileChange", "mcpToolCall", "dynamicToolCall"];

/// The streamed deltas, each a piece of the text of the item it names.
const DELTAS: &[&str] = &[
    "item/agentMessage/delta",
    "item/plan/delta",
    "item/reasoning/summaryTextDelta",
    "item/reasoning/textDelta",
    "item/commandExecution/outputDelta",
    "item/fileChange/outputDelta",
];

/// A delta line: it keeps no frame, and gives its piece as a `delta` row. None for any other.
pub(super) fn delta(method: &str, params: &Value) -> Option<Vec<Fact>> {
    DELTAS.contains(&method).then(|| {
        let body = json!({"item": params.get("itemId"), "text": params.get("delta")});
        vec![Fact::Streamed, row("delta", body)]
    })
}

fn row(kind: &str, body: Value) -> Fact {
    Fact::Output(Event { kind: kind.into(), body })
}

/// The texts of a list, joined: a reasoning's summary or its content.
fn joined(v: Option<&Value>) -> String {
    v.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
}

impl Codex {
    /// `item/started` (`started`) or `item/completed` of `params.item`; `native`: the frame.
    pub(super) fn item(&mut self, started: bool, params: &Value, native: &Value) -> Vec<Fact> {
        let item = params.get("item").unwrap_or(&Value::Null);
        let turn = params.get("turnId").and_then(Value::as_str).unwrap_or_default().to_owned();
        let kind = item.get("type").and_then(Value::as_str).unwrap_or_default();
        if kind == "userMessage" {
            return self.echo(item, &turn);
        }
        let id = item.get("id").cloned().unwrap_or(Value::Null);
        let phase = if started { "started" } else { "completed" };
        let tool = |tool: &str, title: Value, extra: Value| {
            let mut body = json!({"item": id, "tool": tool, "phase": phase, "title": title});
            if let (Some(b), Some(e)) = (body.as_object_mut(), extra.as_object()) {
                b.extend(e.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())));
            }
            row("tool", body)
        };
        let made = match (kind, started) {
            ("agentMessage", false) => Some(row("message", json!({"item": id, "text": item.get("text"), "phase": item.get("phase")}))),
            ("plan", false) => Some(row("message", json!({"item": id, "text": item.get("text"), "phase": "plan"}))),
            ("reasoning", false) => {
                let summary = joined(item.get("summary"));
                let text = if summary.is_empty() { joined(item.get("content")) } else { summary };
                Some(row("reasoning", json!({"item": id, "text": text})))
            }
            ("agentMessage" | "plan" | "reasoning", true) => None,
            ("commandExecution", _) => Some(tool("command", item["command"].clone(), json!({"input": item.get("command"), "output": item.get("aggregatedOutput"), "exit": item.get("exitCode")}))),
            ("fileChange", _) => {
                let paths: Vec<&str> = item.get("changes").and_then(Value::as_array).into_iter().flatten().filter_map(|c| c.get("path").and_then(Value::as_str)).collect();
                Some(tool("file", json!(paths.join(", ")), json!({"diff": item.get("changes")})))
            }
            ("mcpToolCall", _) => {
                let title = format!("{}/{}", item["server"].as_str().unwrap_or_default(), item["tool"].as_str().unwrap_or_default());
                Some(tool("mcp", json!(title), json!({"input": item.get("arguments"), "output": item.get("result").filter(|r| !r.is_null()).or(item.get("error"))})))
            }
            ("dynamicToolCall", _) => Some(tool("other", item["tool"].clone(), json!({"input": item.get("arguments"), "output": item.get("contentItems")}))),
            ("webSearch", _) => Some(tool("web", item["query"].clone(), json!({}))),
            // An item of a kind this adapter does not map: whole, once it completes.
            (_, false) => Some(other(native.clone())),
            (_, true) => None,
        };
        // For the revert, any item but the user's own is the model's, on the list below or not
        // (section 10): what no point showed takes the cautious branch.
        self.turns.spoke_in(&turn);
        let mut facts: Vec<Fact> = made.into_iter().collect();
        if started && MODEL.contains(&kind) && self.turns.output_in(&turn) {
            facts.push(Fact::ModelOutput { turn });
        }
        facts
    }
}
