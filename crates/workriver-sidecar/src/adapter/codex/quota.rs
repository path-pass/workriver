//! When Codex cannot be used now (sidecar.md 8.2): the errors of its list, and the one read
//! that says it can be used again. The core asks, at its two moments; the adapter reads
//! nothing by itself.

use serde_json::{Value, json};

use super::Codex;
use super::wire::{self, Call};
use crate::adapter::{Fact, Out};

/// The words that, with `codexErrorInfo: "unauthorized"`, say the sign-in expired (8.2):
/// English text of 0.174.0, measured. `unauthorized` with any other words is not on the list.
const SIGN_IN_EXPIRED: &str = "Your access token could not be refreshed because your refresh token has expired. Please log out and sign in again.";

/// The reason an error says Codex cannot be used now, when it is on the list: `quota` by its
/// class, `sign_in` by the measured pair of class and words.
pub(super) fn reason_of(error: &Value) -> Option<&'static str> {
    let info = error.get("codexErrorInfo").and_then(Value::as_str);
    let message = error.get("message").and_then(Value::as_str);
    match (info, message) {
        (Some("usageLimitExceeded"), _) => Some("quota"),
        (Some("unauthorized"), Some(SIGN_IN_EXPIRED)) => Some("sign_in"),
        _ => None,
    }
}

/// `Unusable` of an error on the list, with its own words: of the harness turn `turn` that
/// failed so, or, none, of the write the error answered.
pub(super) fn unusable(error: &Value, turn: Option<String>) -> Option<Fact> {
    reason_of(error).map(|reason| Fact::Unusable { reason: reason.into(), text: Some(wire::words(error)), turn })
}

impl Codex {
    /// `quota` has a read: `account/rateLimits/read`. `sign_in` has none.
    pub(super) fn ask_usable(&mut self, reason: &str, out: &mut Out) -> bool {
        let read = reason == "quota";
        if read {
            self.calls.call("account/rateLimits/read", json!({}), Call::Limits, out);
        }
        read
    }

    /// Usable is one thing only: `ordinaryUsageAllowed` is `true`. `false`, null and a read
    /// that fails say nothing.
    pub(super) fn limits_read(&mut self, result: Result<&Value, &Value>) -> Vec<Fact> {
        match result {
            Ok(read) if read.get("ordinaryUsageAllowed") == Some(&Value::Bool(true)) => vec![Fact::Usable],
            _ => Vec::new(),
        }
    }
}
