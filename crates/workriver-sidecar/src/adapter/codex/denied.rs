//! A denial by Codex's automatic review, as a card (sidecar.md 5.5, the user's decision 92;
//! 14.1.3, commit 7; under `auto` only). `item/autoApprovalReview/completed` with `denied` opens
//! a request that holds nothing, with a time limit and one option, `approve_retry`; its answer
//! is a call of ours, `thread/approveGuardianDeniedAction`, whose reply is the adapter's word
//! on it: `{}` `Resolved`, an error `AnswerRefused` (rule E). A review that timed out is a
//! notice. No request of Codex's is open for either (M20, M21), so neither is owed a
//! `serverRequest/resolved`.

use std::time::Duration;

use serde_json::{Value, json};

use super::Codex;
use super::requests::Kind;
use super::wire::{self, Call};
use crate::adapter::{Asked, Fact, HarnessRequest, Offer, Out};

/// How long a `denied` card is open (the user's decision 100): then the core settles it
/// `withdrawn`, nothing written. The one place it is set.
pub(super) const LIMIT: Duration = Duration::from_secs(60);

fn text(v: &Value, pointer: &str) -> Option<String> {
    v.pointer(pointer).and_then(Value::as_str).map(str::to_owned)
}

/// What a card or a notice says the review was about: the command, else the action's type
/// (the fields of other actions were not measured, 5.5).
fn summary(params: &Value) -> String {
    text(params, "/action/command").or_else(|| text(params, "/action/type")).unwrap_or_default()
}

/// `camelCase` as `snake_case`.
fn snake(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The action's keys whose values are names of Codex's own enums, `snake_case` in the
/// assessment: `type` (`GuardianAssessmentAction` is `#[serde(tag = "type", rename_all =
/// "snake_case")]`), `source` (`GuardianCommandSource`) and `protocol`
/// (`NetworkApprovalProtocol`), all `snake_case` in codex-rs/protocol/src/approvals.rs at
/// rust-v0.174.0.
const NAMES: [&str; 3] = ["type", "source", "protocol"];

/// The assessment as Codex's own terminal builds it from the notice (M20: the notice's body
/// sent unchanged is refused): the action's keys and the values of [`NAMES`] in `snake_case`,
/// the review's three fields beside the action when they are there. Measured accepted by the
/// binary for a command, an execve, a patch, a network access and an MCP tool call (the D6
/// case); a refusal of another is `AnswerRefused`.
fn assessment(params: &Value) -> Value {
    let action: serde_json::Map<String, Value> = params
        .get("action")
        .and_then(Value::as_object)
        .map(|a| a.iter().map(|(k, v)| (snake(k), if NAMES.contains(&k.as_str()) { v.as_str().map_or(v.clone(), |s| json!(snake(s))) } else { v.clone() })).collect())
        .unwrap_or_default();
    let mut e = json!({
        "id": params.get("reviewId"),
        "turn_id": params.get("turnId"),
        "started_at_ms": params.get("startedAtMs"),
        "completed_at_ms": params.get("completedAtMs"),
        "status": "denied",
        "decision_source": params.get("decisionSource"),
        "action": action,
    });
    for (k, n) in [("riskLevel", "risk_level"), ("userAuthorization", "user_authorization"), ("rationale", "rationale")] {
        if let Some(v) = params.pointer(&format!("/review/{k}")).filter(|v| !v.is_null()) {
            e[n] = v.clone();
        }
    }
    e
}

impl Codex {
    /// `item/autoApprovalReview/completed`: a card for `denied`, a notice for `timedOut`, nothing
    /// for the rest (the frame row keeps it).
    pub(super) fn reviewed(&mut self, params: &Value, native: &Value) -> Vec<Fact> {
        match params.pointer("/review/status").and_then(Value::as_str) {
            Some("denied") => self.denied(params, native),
            Some("timedOut") => vec![Fact::Notice { text: format!("Codex's automatic review of this did not finish in time, so it was not done: {}", summary(params)), level: "warning".into(), show: true }],
            _ => Vec::new(),
        }
    }

    fn denied(&mut self, params: &Value, native: &Value) -> Vec<Fact> {
        let instance = self.requests.made();
        self.kinds.insert(instance, Kind::Denied);
        // The option's payload is the call its answer makes, whole: the adapter keeps nothing
        // of the card, and the core hands the payload back with the answer.
        let call = json!({"threadId": params.get("threadId"), "event": assessment(params)});
        vec![Fact::Request(Box::new(Asked {
            instance,
            id: params.get("reviewId").cloned().unwrap_or(Value::Null),
            turn: text(params, "/turnId"),
            kind: Kind::Denied.name().into(),
            item: text(params, "/targetItemId"),
            summary: summary(params),
            why: text(params, "/review/rationale"),
            why_kind: Some("auto_review".into()),
            source: None,
            options: vec![Offer { id: "approve_retry".into(), label: None, payload: call }],
            form: None,
            native: native.clone(),
            // Codex waits on nothing: the command is declined and the turn goes on (5.5).
            holds: false,
            expires: Some(LIMIT),
        }))]
    }

    /// The answer to a card: the call its option holds. A reply to it is to come.
    pub(super) fn approve(&mut self, request: &HarnessRequest, payload: &Value, out: &mut Out) -> bool {
        self.calls.call("thread/approveGuardianDeniedAction", payload.clone(), Call::Approve { instance: request.instance }, out);
        true
    }

    /// The reply to that call: `Resolved` at a result, `AnswerRefused` and Codex's words at an
    /// error.
    pub(super) fn approved(&mut self, instance: u64, result: Result<&Value, &Value>) -> Vec<Fact> {
        match result {
            Ok(_) => vec![Fact::Resolved { instance }],
            Err(e) => vec![Fact::AnswerRefused { instance }, Fact::Notice { text: format!("Codex refused the retry: {}", wire::words(e)), level: "warning".into(), show: true }],
        }
    }
}
