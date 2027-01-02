//! The wire (sidecar.md 5.1): newline-delimited JSON-RPC over the harness's pipes. Our calls
//! are numbered 1, 2, ... and each reply is matched to the call it answers by that number
//! and by nothing else; the harness's own requests have ids of its own, in another space.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::adapter::Out;

/// What a call of ours was, kept until its reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Call {
    Initialize,
    Start,
    Resume,
    Prompt { entry: String },
    Interrupt,
    /// The sentence after a compaction (5.4).
    Remind,
    Limits,
    Revert { turn: String },
    /// The answer to a `denied` card, request `instance` (5.5).
    Approve { instance: u64 },
}

#[derive(Debug, Default)]
pub(super) struct Calls {
    last: u64,
    pending: BTreeMap<u64, Call>,
}

impl Calls {
    pub(super) fn reverting(&self) -> bool {
        self.pending.values().any(|call| matches!(call, Call::Revert { .. }))
    }

    /// Writes a call and keeps what it was under its id.
    pub(super) fn call(&mut self, method: &str, params: Value, what: Call, out: &mut Out) {
        self.last += 1;
        self.pending.insert(self.last, what);
        out.write(line(&json!({"id": self.last, "method": method, "params": params})));
    }

    /// The call a reply of `id` answers, once: none for an id of no call of ours, or one
    /// already answered.
    pub(super) fn answered(&mut self, id: &Value) -> Option<Call> {
        self.pending.remove(&id.as_u64()?)
    }
}

/// A notification of ours: no id, no reply.
pub(super) fn notify(method: &str, out: &mut Out) {
    out.write(line(&json!({"method": method})));
}

pub(super) use crate::adapter::line;

/// One line of the harness, by its shape.
pub(super) enum Frame<'a> {
    /// A reply to a call: its result, or its error (a reply with neither is an error of no
    /// words, never a success).
    Reply { id: &'a Value, result: Result<&'a Value, &'a Value> },
    /// A request of the harness's own: its id, its method and its parameters. Its id is a
    /// string or an integer of int64 (the schema's `RequestId`); a frame with another id is
    /// no request: nothing can address a reply to it.
    Request { id: &'a Value, method: &'a str, params: &'a Value },
    Notification { method: &'a str, params: &'a Value },
}

static NOTHING: Value = Value::Null;

pub(super) fn frame(v: &Value) -> Option<Frame<'_>> {
    let method = v.get("method").and_then(Value::as_str);
    match (v.get("id"), method) {
        (Some(id), Some(method)) if id.is_string() || id.is_i64() => Some(Frame::Request { id, method, params: v.get("params").unwrap_or(&NOTHING) }),
        (Some(_), Some(_)) => None,
        (Some(id), None) => Some(Frame::Reply {
            id,
            result: match (v.get("result"), v.get("error")) {
                (Some(r), None) => Ok(r),
                (_, Some(e)) => Err(e),
                (None, None) => Err(&NOTHING),
            },
        }),
        (None, Some(method)) => Some(Frame::Notification { method, params: v.get("params").unwrap_or(&NOTHING) }),
        (None, None) => None,
    }
}

/// An error reply's own words: its message when it has one, else the error as it came.
pub(super) fn words(error: &Value) -> String {
    match error.get("message").and_then(Value::as_str) {
        Some(m) => m.to_owned(),
        None => error.to_string(),
    }
}
