//! The Claude adapter (sidecar.md 5B): Claude Code's direct CLI in print mode, stream-json both
//! ways. The one place that knows Claude. Built only on what a checked point of
//! `tests/claude_real.rs` showed of 2.1.340 (5A), the offline sign-in runs (5B.4)
//! and the vendor's schema where a frame is named so.
//!
//! - [`wire`]: our control requests and their responses.
//! - [`session`]: the command line, the handshake, "up".
//! - [`turns`]: prompts, the adapter's own turn names, the interrupt, the turn's end.
//! - [`items`]: content blocks of a turn as event rows, their deltas, tool results.
//! - [`requests`]: the CLI's requests: a tool's use and a question opened, the rest refused at
//!   once; `Resolved` at the frame that ends one; a denial as a shown notice (5B.7).
//!
//! Before model output, a failed subscription sign-in or a named limit rejection
//! puts the message back (5B.4). The version is recorded and shown, never tested.

mod items;
mod requests;
mod session;
mod turns;
mod wire;

use serde_json::Value;
use uuid::Uuid;

use super::{Adapter, Command, Fact, HarnessRequest, Out, Requests, Span, other};
use crate::launch::{Guide, Launch};
use crate::protocol::Background;
use wire::Call;

/// The Claude adapter of one generation.
pub struct Claude {
    launch: Launch,
    /// The session: for a start, the id this adapter gives the CLI; for a resume, the launch's.
    session: String,
    /// Only a resume before the handshake can report a missing session (5B.2).
    resuming: bool,
    calls: wire::Calls,
    subscription: bool,
    /// The reason already reported, until the model answers (5B.4).
    marked: Option<&'static str>,
    turns: turns::Turns,
    /// The requests reported, by the adapter's number (14.1.3, rule E).
    requests: Requests<requests::Kept>,
}

impl Claude {
    /// Made with the launch the host started the harness with. The harness's environment
    /// reaches the tool's shell by inheritance (5A.3 row 1, `s10`): the adapter passes none.
    pub fn new(launch: &Launch) -> Claude {
        Claude {
            launch: launch.clone(),
            session: launch.resume.clone().unwrap_or_else(|| Uuid::now_v7().to_string()),
            resuming: launch.resume.is_some(),
            calls: wire::Calls::default(),
            subscription: false,
            marked: None,
            turns: turns::Turns::default(),
            requests: Requests::default(),
        }
    }

    /// A `control_response`: to `initialize`, "up" or the failure; to an interrupt, nothing
    /// (it proves the write and nothing more, 5.2). To no request of ours: the CLI's success
    /// echo of our answer to one of its requests (s4), which ends it ([`requests`]); else the
    /// frame, whole (an error naming a request of the CLI's was never measured, and ends none).
    fn response(&mut self, frame: &Value, out: &mut Out) -> Vec<Fact> {
        let Some((id, result)) = wire::response(frame) else { return vec![other(frame.clone())] };
        match self.calls.answered(id) {
            Some(Call::Initialize) => {
                self.resuming = false;
                self.initialized(result)
            }
            Some(Call::Interrupt) => Vec::new(),
            Some(Call::Rewind) if self.turns.rewind.is_none() => {
                let reply = result.unwrap_or(&Value::Null);
                let rewound = reply["rewound"].as_bool().map_or("unknown", |b| if b { "true" } else { "false" });
                let removed = reply["removedUserMessageUuids"].as_array().map_or_else(|| "unknown".to_owned(), |ids| ids.len().to_string());
                vec![Fact::Log(format!("late Claude rewind reply: rewound={rewound}, {removed} user message(s) removed"))]
            }
            Some(Call::Rewind) => self.rewound(result.ok(), out),
            None => match result.map(|_| self.ended(id)) {
                Ok(facts) if !facts.is_empty() => facts,
                _ => vec![other(frame.clone())],
            },
        }
    }

    fn system(&mut self, frame: &Value) -> Vec<Fact> {
        match frame.get("subtype").and_then(Value::as_str) {
            Some("compact_boundary") => vec![Fact::Compacted],
            Some("permission_denied") => self.denied(frame),
            Some("init") => match frame["model"].as_str() {
                Some(model) if !model.is_empty() => vec![Fact::Model(model.to_owned())],
                _ => Vec::new(),
            },
            Some("background_tasks_changed") => [vec![other(frame.clone())], background(&frame["tasks"])].concat(),
            // Read for nothing: the frame row keeps them (4.1).
            Some("status" | "api_retry" | "thinking_tokens") => Vec::new(),
            _ => vec![other(frame.clone())],
        }
    }
}

/// The whole list of what runs in the background, which the CLI sends at each change, also in a
/// turn it began itself (5B.3): its shell commands, but for the CLI's own (`ambient`). A list
/// that cannot be read says nothing of what runs, and is no empty one.
fn background(tasks: &Value) -> Vec<Fact> {
    let Some(tasks) = tasks.as_array() else {
        return vec![Fact::Log("a list of Claude's background tasks could not be read".into()), Fact::Background(None)];
    };
    let commands = || tasks.iter().filter(|t| t["task_type"] == "local_bash" && t["ambient"] != true);
    // The CLI puts the whole command there when the model gave no description.
    let text = commands().filter_map(|t| t["description"].as_str()).find(|d| !d.trim().is_empty()).unwrap_or_default();
    vec![Fact::Background(Background::new(text, commands().count() as u32))]
}

impl Adapter for Claude {
    /// The harness's per-session variables inherited from another session are replaced by the
    /// CLI's own (5A.3 row 1, `f4`): nothing is removed.
    fn command(&self, launch: &Launch) -> Command {
        Command { program: launch.harness_path.clone(), args: self.args(launch), remove: Vec::new() }
    }

    fn begin(&mut self, out: &mut Out) {
        self.handshake(out);
    }

    fn prompt(&mut self, entry: &str, text: &str, guide: Option<&Guide>, out: &mut Out) {
        self.write_prompt(entry, text, guide, out);
    }

    fn stop(&mut self, _span: &Span, out: &mut Out) {
        self.interrupt(out);
    }

    fn answer(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out) -> bool {
        self.reply_to(request, payload, out)
    }

    fn read(&mut self, line: &[u8], out: &mut Out) -> Vec<Fact> {
        let Ok(frame) = serde_json::from_slice::<Value>(line) else {
            return vec![other(Value::String(String::from_utf8_lossy(line).into_owned()))];
        };
        match frame.get("type").and_then(Value::as_str) {
            Some("control_response") => self.response(&frame, out),
            Some("control_request") => self.request(&frame, out),
            Some("control_cancel_request") => match frame.get("request_id").and_then(Value::as_str) {
                Some(id) => self.ended(id),
                None => vec![other(frame.clone())],
            },
            Some("command_lifecycle") => self.lifecycle(&frame),
            Some("stream_event") => self.stream(&frame),
            Some("assistant") => self.assistant(&frame),
            Some("rate_limit_event") => {
                let info = &frame["rate_limit_info"];
                if let Some(turn) = &mut self.turns.open {
                    turn.named_limit |= info["status"] == "rejected" && info["rateLimitType"].as_str().is_some_and(|s| !s.is_empty());
                }
                vec![other(frame)]
            }
            // Our prompt's echo: the turn was named at its start.
            Some("user") if frame.get("isReplay") == Some(&Value::Bool(true)) => Vec::new(),
            Some("user") => self.tool_results(&frame),
            Some("result") => self.result(&frame, out),
            Some("system") => self.system(&frame),
            _ => vec![other(frame)],
        }
    }

    /// Neither reason has a reliable read. The core tries the waiting message (8.2).
    fn ask(&mut self, _reason: &str, _out: &mut Out) -> bool {
        false
    }

    fn minute(&mut self, out: &mut Out) -> Vec<Fact> {
        // The first tick can follow the request immediately.
        if let Some(r) = self.turns.rewind.as_mut() && !r.ticked {
            r.ticked = true;
            return Vec::new();
        }
        self.rewound(None, out)
    }
}
