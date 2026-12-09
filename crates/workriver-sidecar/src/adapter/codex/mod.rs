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

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{Adapter, Command, Environment, Event, Fact, HarnessRequest, Out, Requests, Span};
use crate::launch::{Guide, Launch};
use wire::{Call, Frame};

/// The Codex adapter of one generation.
pub struct Codex {
    launch: Launch,
    environment: Environment,
    calls: wire::Calls,
    session: session::Session,
    turns: turns::Turns,
    /// The requests reported, by the adapter's number (14.1.3, rule E).
    requests: Requests,
    /// The kind of each request reported, by the same number: what an answer is dispatched by.
    kinds: BTreeMap<u64, requests::Kind>,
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
            requests: Requests::default(),
            kinds: BTreeMap::new(),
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
            Some(Call::Limits) => self.limits_read(result),
            // Its frame row is what a revert's reply leaves, taken or refused (section 10).
            Some(Call::Revert) => self.reverted(result, out),
            Some(Call::Approve { instance }) => self.approved(instance, result),
            // A reply to no call of ours: kept as it came.
            None => vec![other(native.clone())],
        }
    }

    fn notification(&mut self, method: &str, params: &Value, native: &Value, out: &mut Out) -> Vec<Fact> {
        if let Some(facts) = self.turn_frame(method, params, out) {
            return facts;
        }
        if let Some(facts) = items::delta(method, params) {
            return facts;
        }
        match method {
            "item/started" | "item/completed" => self.item(method == "item/started", params, native),
            "error" => self.error(params),
            "thread/compacted" => vec![Fact::Compacted],
            "serverRequest/resolved" => self.resolved(params),
            "item/autoApprovalReview/completed" => self.reviewed(params, native),
            // Read for nothing, or for what another frame says: the frame row keeps them
            // (4.1). `account/rateLimits/updated` decides nothing (8.2).
            "thread/started" | "thread/status/changed" | "thread/reverted" | "account/rateLimits/updated" | "thread/settings/updated" | "remoteControl/status/changed" | "mcpServer/startupStatus/updated" | "skills/changed" | "turn/plan/updated" | "item/reasoning/summaryPartAdded" | "item/autoApprovalReview/started" | "warning" | "configWarning" | "deprecationNotice" => Vec::new(),
            _ => vec![other(native.clone())],
        }
    }
}

/// An `other` row: a frame this adapter has no kind for, whole (4.3).
fn other(native: Value) -> Fact {
    Fact::Output(Event { kind: "other".into(), body: json!({"native": native}) })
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
            Some(Frame::Notification { method, params }) => {
                self.turns.heard(method, params);
                self.notification(method, params, &v, out)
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
