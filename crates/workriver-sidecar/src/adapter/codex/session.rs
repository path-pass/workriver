//! The session (sidecar.md 5.1): the handshake, the thread's resume and its fall back to a
//! start, and "up". Nothing of Codex's configuration is read here: whether its question
//! feature is on is read by the machine service at its start, never by a sidecar (14.1.3).

use serde_json::{Map, Value, json};

use super::Codex;
use super::wire::{self, Call};
use crate::adapter::{Fact, Out};

#[derive(Debug, Default)]
pub(super) struct Session {
    /// From `userAgent`, when it parses.
    version: Option<String>,
    /// The thread, once a start or a resume gave it.
    thread: Option<String>,
}

impl Session {
    /// The thread: a prompt or a stop is written only after "up" (4.4).
    pub(super) fn thread(&self) -> &str {
        self.given().expect("a thread before up")
    }

    /// The thread, once a start or a resume gave it: what a line of the harness reaches may
    /// come before "up".
    pub(super) fn given(&self) -> Option<&str> {
        self.thread.as_deref()
    }
}

/// `<client>/<version> (...)`: the version, when there is one.
fn version_of(agent: &str) -> Option<String> {
    let (_, rest) = agent.split_once('/')?;
    rest.split(' ').next().filter(|v| !v.is_empty()).map(str::to_owned)
}

impl Codex {
    pub(super) fn handshake(&mut self, out: &mut Out) {
        let params = json!({"clientInfo": {"name": "workriver", "version": env!("CARGO_PKG_VERSION")}, "capabilities": {"experimentalApi": true}});
        self.calls.call("initialize", params, Call::Initialize, out);
    }

    pub(super) fn initialized(&mut self, result: Result<&Value, &Value>, out: &mut Out) -> Vec<Fact> {
        let hello = match result {
            Ok(r) => r,
            Err(e) => return vec![Fact::Failed { reason: wire::words(e) }],
        };
        self.session.version = hello.get("userAgent").and_then(Value::as_str).and_then(version_of);
        wire::notify("initialized", out);
        match self.launch.resume.clone() {
            Some(thread) => {
                let mut p = self.thread_params();
                p.insert("threadId".into(), json!(thread));
                p.insert("excludeTurns".into(), json!(true));
                self.calls.call("thread/resume", Value::Object(p), Call::Resume, out);
            }
            None => self.start(out),
        }
        Vec::new()
    }

    fn start(&mut self, out: &mut Out) {
        let p = self.thread_params();
        self.calls.call("thread/start", Value::Object(p), Call::Start, out);
    }

    /// What both calls carry: the folder, the mode's three parameters (every agent runs under
    /// `auto`, whatever its launch says: 5.1), the tool shell's environment from the value the
    /// adapter was made with (M19), the model the launch names, and the guide as developer
    /// instructions (M10). Codex goes on with the model a thread last ran when its resume names
    /// none (M23). A resumed thread keeps its old guide until its next compaction and from then
    /// on has the one given at the resume, or none (M24).
    fn thread_params(&self) -> Map<String, Value> {
        let set: Map<String, Value> = self.environment.vars().iter().map(|(n, v)| (n.clone(), json!(v))).collect();
        let mut p = json!({
            "cwd": self.launch.dir,
            "sandbox": "workspace-write",
            "approvalPolicy": "on-request",
            "approvalsReviewer": "auto_review",
            "config": {"shell_environment_policy.set": set},
        });
        if let Some(m) = &self.launch.model {
            p["model"] = json!(m);
        }
        if let Some(g) = &self.launch.guide {
            p["developerInstructions"] = json!(g.text);
        }
        match p {
            Value::Object(m) => m,
            _ => unreachable!("an object literal"),
        }
    }

    /// The reply to `thread/start`: up with the guide it was given, or the launch's failure
    /// with Codex's own words, whole, whatever the error is (5.1).
    pub(super) fn started(&mut self, result: Result<&Value, &Value>) -> Vec<Fact> {
        match result {
            Ok(r) => {
                let guide = self.launch.guide.as_ref().map(|g| g.hash.clone());
                self.up(r, guide)
            }
            Err(e) => vec![Fact::Failed { reason: wire::words(e) }],
        }
    }

    /// The reply to `thread/resume`; a failed resume falls back to a new thread.
    pub(super) fn resumed(&mut self, result: Result<&Value, &Value>, out: &mut Out) -> Vec<Fact> {
        match result {
            Ok(r) => self.up(r, None),
            Err(_) => {
                self.start(out);
                Vec::new()
            }
        }
    }

    fn up(&mut self, reply: &Value, guide: Option<String>) -> Vec<Fact> {
        let Some(thread) = reply.pointer("/thread/id").and_then(Value::as_str) else {
            return vec![Fact::Failed { reason: format!("Codex's reply names no thread: {reply}") }];
        };
        self.session.thread = Some(thread.to_owned());
        let model = reply.get("model").and_then(Value::as_str).map(str::to_owned);
        vec![Fact::Up { session: thread.to_owned(), model, version: self.session.version.clone(), guide }]
    }
}
