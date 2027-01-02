//! Items (sidecar.md 4.3): Codex's items as `message`, `reasoning` and `tool` rows; their
//! streamed deltas as `delta` rows, which keep no frame (4.1, decision 99) and say what their
//! text is a piece of (`of`). A file change's changes are one unified diff. A `tool` row has
//! no `pid`: Codex's `processId` names no process (M6, "The command's process"). An
//! asynchronous question is an agent message: a `message` row that keeps what it asks (5.5).

use serde_json::{Value, json};

use super::{Codex, other, turns::Compaction};
use crate::adapter::{Event, Fact, picture, row};
use crate::protocol::Background;

/// The item kinds the model begins: each that starts is `ModelOutput` of its harness turn; the
/// core takes the first in a message's turn as its evidence (5.2, decision 180). Not the user's
/// own item.
const MODEL: &[&str] = &["agentMessage", "plan", "reasoning", "commandExecution", "fileChange", "mcpToolCall", "dynamicToolCall"];

/// The streamed deltas, each a piece of the text of the item it names, with what that text is
/// (4.3 `of`): a plan's is a `message`'s (its `phase` says plan), a command's and a file
/// change's are their tool's `output`.
const DELTAS: &[(&str, &str)] = &[
    ("item/agentMessage/delta", "message"),
    ("item/plan/delta", "message"),
    ("item/reasoning/summaryTextDelta", "reasoning"),
    ("item/reasoning/textDelta", "reasoning"),
    ("item/commandExecution/outputDelta", "output"),
    ("item/fileChange/outputDelta", "output"),
];

/// An item's id longer than this is not kept (the longest measured has 41 bytes), and no more
/// open commands than this are, the oldest dropped: Codex runs 64 at most, and ended the item of
/// each one measured.
const ID: usize = 128;
const OPEN: usize = 256;

/// The commands of our thread whose item has not completed, in the order they started, each
/// with its text. One of a turn that ended runs on in the background, an interrupted turn's too.
#[derive(Debug, Default)]
pub(super) struct Commands(Vec<(String, Option<String>)>);

impl Commands {
    /// What is open after this item; none when it changed nothing.
    fn item(&mut self, started: bool, item: &Value) -> Option<Fact> {
        let id = item["id"].as_str().filter(|i| i.len() <= ID)?;
        let at = self.0.iter().position(|(i, _)| i == id);
        match (started, at) {
            (true, None) => {
                if self.0.len() == OPEN {
                    self.0.remove(0);
                }
                // What Codex says is in the shell's line, when that is one command.
                let text = match item["commandActions"].as_array().map(Vec::as_slice) {
                    Some([one]) => &one["command"],
                    _ => &item["command"],
                };
                self.0.push((id.to_owned(), text.as_str().and_then(Background::line)));
            }
            (false, Some(at)) => {
                self.0.remove(at);
            }
            _ => return None,
        }
        let text = self.0.iter().find_map(|(_, t)| t.as_deref()).unwrap_or_default();
        Some(Fact::Background(Background::new(text, self.0.len() as u32)))
    }
}

/// A delta line: it keeps no frame, and gives its piece as a `delta` row. None for any other,
/// and for one with no piece or that does not name its thread, its turn and its item: it keeps its
/// frame. An empty name is none, so no two are of one item for what neither names.
pub(super) fn delta(method: &str, params: &Value) -> Option<Vec<Fact>> {
    let (_, of) = DELTAS.iter().find(|(m, _)| *m == method)?;
    let name = |key: &str| params.get(key)?.as_str().filter(|name| !name.is_empty());
    let within = json!([name("threadId")?, name("turnId")?]);
    let body = json!({"item": name("itemId")?, "of": of, "text": params.get("delta")?.as_str()?});
    Some(vec![Fact::Streamed, Fact::Output(Event { kind: "delta".into(), body, within, ..Event::default() })])
}

/// A file change's changes as one unified diff (4.3): each file under its header, an update's
/// hunks as Codex gives them (kept whole when they bring their own header), an added or a
/// deleted file's content as one hunk of added or removed lines.
fn unified(changes: Option<&Value>) -> String {
    let mut out = String::new();
    for c in changes.and_then(Value::as_array).into_iter().flatten() {
        let path = c.get("path").and_then(Value::as_str).unwrap_or_default();
        let diff = c.get("diff").and_then(Value::as_str).unwrap_or_default();
        let kind = c.pointer("/kind/type").and_then(Value::as_str).unwrap_or_default();
        let lines = |mark: char| diff.lines().map(|l| format!("{mark}{l}\n")).collect::<String>();
        let count = diff.lines().count();
        match kind {
            "add" => out.push_str(&format!("--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{count} @@\n{}", lines('+'))),
            "delete" => out.push_str(&format!("--- a/{path}\n+++ /dev/null\n@@ -1,{count} +0,0 @@\n{}", lines('-'))),
            _ => {
                if !diff.starts_with("--- ") {
                    let to = c.pointer("/kind/move_path").and_then(Value::as_str).unwrap_or(path);
                    out.push_str(&format!("--- a/{path}\n+++ b/{to}\n"));
                }
                out.push_str(diff);
                if !diff.is_empty() && !diff.ends_with('\n') {
                    out.push('\n');
                }
            }
        }
    }
    out
}

/// The texts of a list, joined: a reasoning's summary or its content.
fn joined(v: Option<&Value>) -> String {
    v.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect()
}

/// The pictures in the `content` of an MCP call's result: `{type: "image", data, mimeType}`, each
/// by its place in the row's `output`.
fn pictures(result: &Value) -> Vec<(usize, String)> {
    let is = |b: &Value| b["type"] == "image" && picture(b, &["type", "data", "mimeType"], "mimeType");
    result["content"].as_array().into_iter().flatten().enumerate().filter(|(_, b)| is(b)).map(|(n, _)| (n, format!("/output/content/{n}"))).collect()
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
            ("contextCompaction", false) => self.turns.compacted(params, Compaction::Item),
            ("agentMessage", false) => {
                let mut body = json!({"item": id, "text": item.get("text"), "phase": item.get("phase")});
                if item["delivery"] == "async" && let Some(questions) = item.get("questions") {
                    body["questions"] = questions.clone();
                }
                Some(row("message", body))
            }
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
                Some(tool("file", json!(paths.join(", ")), json!({"diff": Some(unified(item.get("changes"))).filter(|d| !d.is_empty())})))
            }
            ("mcpToolCall", _) => {
                let title = format!("{}/{}", item["server"].as_str().unwrap_or_default(), item["tool"].as_str().unwrap_or_default());
                let mut call = tool("mcp", json!(title), json!({"input": item.get("arguments"), "output": item.get("result").filter(|r| !r.is_null()).or(item.get("error"))}));
                if let Fact::Output(e) = &mut call && !started && item["status"] == "completed" {
                    e.pictures = pictures(&item["result"]);
                }
                Some(call)
            }
            ("dynamicToolCall", _) => Some(tool("other", item["tool"].clone(), json!({"input": item.get("arguments"), "output": item.get("contentItems")}))),
            ("webSearch", _) => Some(tool("web", item["query"].clone(), json!({}))),
            // An item of a kind this adapter does not map: whole, once it completes.
            (_, false) => Some(other(native.clone())),
            (_, true) => None,
        };
        let mut facts: Vec<Fact> = made.into_iter().collect();
        if started && MODEL.contains(&kind) {
            facts.push(Fact::ModelOutput { turn });
        }
        // A sub-agent's items come here too, under its own thread.
        if kind == "commandExecution" && self.session.given().is_some_and(|ours| params["threadId"] == ours) {
            facts.extend(self.commands.item(started, item));
        }
        facts
    }
}
