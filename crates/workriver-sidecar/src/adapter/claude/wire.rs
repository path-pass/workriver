//! The wire (sidecar.md 5B.1): one JSON object a line on the CLI's stdin and stdout. Our two
//! control requests (`initialize`, `interrupt`) carry ids of ours, `wr-1`, `wr-2`, ..., and
//! each `control_response` is matched to the request it answers by that id and by nothing
//! else. The CLI's own requests carry ids of its own, never of that form (s4); our reply to
//! one, and the CLI's echo of it, carry the CLI's id.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::adapter::{Out, line};

/// What a control request of ours was, kept until its response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Call {
    Initialize,
    Interrupt,
}

#[derive(Debug, Default)]
pub(super) struct Calls {
    last: u64,
    pending: BTreeMap<String, Call>,
}

impl Calls {
    /// Writes a control request of `subtype` and keeps what it was under its id.
    pub(super) fn call(&mut self, subtype: &str, what: Call, out: &mut Out) {
        self.last += 1;
        let id = format!("wr-{}", self.last);
        out.write(line(&json!({"type": "control_request", "request_id": id, "request": {"subtype": subtype}})));
        self.pending.insert(id, what);
    }

    /// The request a response of `id` answers, once: none for an id of no request of ours, or
    /// one already answered.
    pub(super) fn answered(&mut self, id: &str) -> Option<Call> {
        self.pending.remove(id)
    }
}

/// A `control_response`: the id it answers, and its `response` for a success or its error's
/// words. No error response was seen (5A); the vendor's schema has it, in
/// `@anthropic-ai/claude-agent-sdk` 0.3.337, `sdk.d.ts`:
///
/// ```text
/// export declare type SDKControlResponse = {
///     type: 'control_response';
///     response: ControlResponse | ControlErrorResponse;
/// /** The request failed or was rejected (unknown subtype, invalid arguments, or an error
///  *  while handling it). */
/// declare type ControlErrorResponse = {
///     subtype: 'error';
///     /** The request_id of the control_request this answers. */
///     request_id: string;
///     /** Human-readable failure description. */
///     error: string;
/// /** The request was handled. */
/// declare type ControlResponse = {
///     subtype: 'success';
///     request_id: string;
///     response?: Record<string, unknown>;
/// ```
///
/// A response of any other subtype is an error of its own words, never a success.
pub(super) fn response(frame: &Value) -> Option<(&str, Result<&Value, String>)> {
    static NOTHING: Value = Value::Null;
    let r = frame.get("response")?;
    let id = r.get("request_id")?.as_str()?;
    let result = match r.get("subtype").and_then(Value::as_str) {
        Some("success") => Ok(r.get("response").unwrap_or(&NOTHING)),
        _ => Err(match r.get("error").and_then(Value::as_str) {
            Some(e) => e.to_owned(),
            None => r.to_string(),
        }),
    };
    Some((id, result))
}

/// Our reply to a request of the CLI, as s4 answered every one it measured.
pub(super) fn reply(request_id: &str, response: &Value) -> Vec<u8> {
    line(&json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": response}}))
}

/// Our refusal of a request of the CLI: the schema's `ControlErrorResponse` (above), as s12
/// refused an MCP server's form.
pub(super) fn refusal(request_id: &str, error: &str) -> Vec<u8> {
    line(&json!({"type": "control_response", "response": {"subtype": "error", "request_id": request_id, "error": error}}))
}
