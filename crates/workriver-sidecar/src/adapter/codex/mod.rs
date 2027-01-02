//! The Codex adapter (sidecar.md section 5; 14.1.3, commit 5): `codex app-server` on stdio.
//! The one place that knows Codex. It is built only on what a checked point of the use cases
//! (`tests/codex_real.rs`) showed (rule M); what no point showed takes the cautious branch
//! that already exists, and gets no branch of its own.
//!
//! - [`wire`]: our calls, their replies, the encoding.
//! - [`session`]: the handshake, the thread's start or resume.
//! - [`turns`]: prompts, the harness turn's name, the interrupt, the turn's end, and the
//!   revert of a turn that failed "cannot be used now" with no item but the user's own
//!   (section 10).
//! - [`items`]: items and deltas as event rows.
//! - [`quota`]: the errors that say Codex cannot be used now, and the read that says it can
//!   again (8.2).
//! - [`requests`]: Codex's requests: the three approvals and a question opened, the rest
//!   refused at once; `Resolved` at `serverRequest/resolved` (5.5).
//! - [`denied`]: a denial by the automatic review as a card, its answer a call of ours (5.5).
//!
//! Nothing reads the version (14.1.3, "The version"): it is taken from the handshake, recorded
//! and shown, and no branch asks it.

mod denied;
mod items;
mod quota;
mod requests;
mod session;
mod turns;
mod wire;

use serde_json::{Value, json};

use super::{Adapter, COMPACTED, Command, Environment, Fact, HarnessRequest, Out, Requests, Span, other};
use crate::launch::{Guide, Launch};
use wire::{Call, Frame};

/// The Codex adapter of one generation.
pub struct Codex {
    launch: Launch,
    environment: Environment,
    calls: wire::Calls,
    session: session::Session,
    turns: turns::Turns,
    commands: items::Commands,
    /// The requests reported, by the adapter's number (14.1.3, rule E).
    requests: Requests<requests::Kind>,
}

impl Codex {
    /// Made with the launch and the environment the host started the harness with (rule C).
    pub fn new(launch: &Launch, environment: &Environment) -> Codex {
        Codex {
            launch: launch.clone(),
            environment: environment.clone(),
            calls: wire::Calls::default(),
            session: session::Session::default(),
            turns: turns::Turns::default(),
            commands: items::Commands::default(),
            requests: Requests::default(),
        }
    }

    /// `native`: the frame.
    fn reply(&mut self, id: &Value, result: Result<&Value, &Value>, native: &Value, out: &mut Out) -> Vec<Fact> {
        match self.calls.answered(id) {
            Some(Call::Initialize) => self.initialized(result, out),
            Some(Call::Start) => self.started(result),
            Some(Call::Resume) => self.resumed(result, out),
            Some(Call::Prompt { entry }) => self.prompted(&entry, result),
            // Either reply proves the write and nothing more: a stop's result is given at its
            // write or at its turn's end, and a reply settles nothing (5.2).
            Some(Call::Interrupt) => Vec::new(),
            // A reminder and no more: refused once its turn has ended, and never written again.
            Some(Call::Remind) => Vec::new(),
            Some(Call::Limits) => self.limits_read(result),
            // Its frame row is what a revert's reply leaves, taken or refused (section 10).
            Some(Call::Revert { turn }) => self.reverted(turn, result, out),
            Some(Call::Approve { instance }) => self.approved(instance, result),
            // A reply to no call of ours: kept as it came.
            None => vec![other(native.clone())],
        }
    }

    /// Whether a frame is of another thread than ours: a sub-agent's comes on our connection,
    /// under its own `threadId` (5.2). Not one that names no thread, nor any before "up".
    fn elsewhere(&self, params: &Value) -> bool {
        let thread = params.get("threadId").and_then(Value::as_str);
        thread.is_some() && self.session.given().is_some_and(|ours| thread != Some(ours))
    }

    fn notification(&mut self, method: &str, params: &Value, native: &Value, out: &mut Out) -> Vec<Fact> {
        // Of another thread, what speaks of a turn is its frame row and an item its own row: no
        // turn of ours starts, ends or is told of by either (5.2). The rest is read as ours is: a
        // delta's row, the word on a request, a review's card.
        if self.elsewhere(params) {
            match (method, params.pointer("/item/type").and_then(Value::as_str)) {
                ("turn/started" | "turn/completed" | "error" | "thread/tokenUsage/updated" | "turn/diff/updated" | "thread/compacted", _) => return Vec::new(),
                // The echo of a prompt, and a compaction: each would be counted of ours.
                ("item/started" | "item/completed", Some("userMessage" | "contextCompaction")) => return Vec::new(),
                ("item/started" | "item/completed", _) => {
                    let mut facts = self.item(method == "item/started", params, native);
                    facts.retain(|f| matches!(f, Fact::Output(_)));
                    return facts;
                }
                _ => {}
            }
        } else {
            self.turns.heard(method, params);
        }
        if let Some(facts) = self.turn_frame(method, params, out) {
            return facts;
        }
        if let Some(facts) = items::delta(method, params) {
            return facts;
        }
        let facts = match method {
            "item/started" | "item/completed" => self.item(method == "item/started", params, native),
            "error" => self.error(params),
            "thread/compacted" => self.turns.compacted(params, turns::Compaction::Legacy).into_iter().collect(),
            "serverRequest/resolved" => self.resolved(params),
            "item/autoApprovalReview/completed" => self.reviewed(params, native),
            // Read for nothing, or for what another frame says: the frame row keeps them
            // (4.1). `account/rateLimits/updated` decides nothing (8.2).
            "thread/started" | "thread/status/changed" | "thread/reverted" | "account/rateLimits/updated" | "thread/settings/updated" | "remoteControl/status/changed" | "mcpServer/startupStatus/updated" | "skills/changed" | "turn/plan/updated" | "turn/moderationMetadata" | "item/reasoning/summaryPartAdded" | "item/autoApprovalReview/started" | "warning" | "configWarning" | "deprecationNotice" => Vec::new(),
            _ => vec![other(native.clone())],
        };
        if facts.iter().any(|f| matches!(f, Fact::Compacted)) {
            // No id of ours: its echo is no message's (5.4).
            let sentence = json!({"threadId": params["threadId"], "expectedTurnId": params["turnId"], "input": [{"type": "text", "text": COMPACTED}]});
            self.calls.call("turn/steer", sentence, Call::Remind, out);
        }
        facts
    }
}

impl Adapter for Codex {
    fn command(&self, launch: &Launch) -> Command {
        // The thread's id a Codex tool runs with (M5) is not passed on to the harness started
        // from inside such a tool (2.4).
        Command { program: launch.harness_path.clone(), args: ["app-server", "--listen", "stdio://"].map(Into::into).to_vec(), remove: vec!["CODEX_THREAD_ID".into()] }
    }

    fn begin(&mut self, out: &mut Out) {
        self.handshake(out);
    }

    fn prompt(&mut self, entry: &str, text: &str, guide: Option<&Guide>, out: &mut Out) {
        self.write_prompt(entry, text, guide, out);
    }

    fn stop(&mut self, span: &Span, out: &mut Out) {
        let params = json!({"threadId": self.session.thread(), "turnId": span.harness_turn});
        self.calls.call("turn/interrupt", params, Call::Interrupt, out);
    }

    fn answer(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out) -> bool {
        self.reply_to(request, payload, out)
    }

    fn read(&mut self, line: &[u8], out: &mut Out) -> Vec<Fact> {
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            return vec![other(Value::String(String::from_utf8_lossy(line).into_owned()))];
        };
        match wire::frame(&v) {
            Some(Frame::Reply { id, result }) => self.reply(id, result, &v, out),
            Some(Frame::Notification { method, params }) => self.notification(method, params, &v, out),
            // Codex waits for the answer to a sub-agent's as it does for ours, so it is opened
            // the same; it names no turn, whose end would not be read (5.2).
            Some(Frame::Request { id, method, params }) if self.elsewhere(params) => {
                let mut params = params.clone();
                params["turnId"] = Value::Null;
                self.request(id, method, &params, &v, out)
            }
            Some(Frame::Request { id, method, params }) => {
                self.turns.heard(method, params);
                self.request(id, method, params, &v, out)
            }
            None => vec![other(v.clone())],
        }
    }

    fn ask(&mut self, reason: &str, out: &mut Out) -> bool {
        self.ask_usable(reason, out)
    }
}
