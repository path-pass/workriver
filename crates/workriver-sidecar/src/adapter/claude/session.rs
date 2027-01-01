//! The session (sidecar.md 5B.1): the command line, the handshake, and "up" at the handshake's
//! answer, which comes before any input (5A.3 row 2). With an input, `system/init` names
//! the session's model.

use std::ffi::OsString;

use serde_json::{Value, json};

use super::Claude;
use super::wire::Call;
use crate::adapter::{COMPACTED, Fact, Out};
use crate::launch::Launch;

/// The flags of every start and resume, before the settings, the model, the guide and the
/// session (5A.3 row 1: the whole line is taken). Every agent runs under `auto` (the user's
/// decision).
const LINE: [&str; 12] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--include-partial-messages",
    "--replay-user-messages",
    "--permission-prompt-tool",
    "stdio",
    "--permission-mode",
    "auto",
];

impl Claude {
    /// The arguments: [`LINE`], the settings, the model, the guide, then for a resume `--resume
    /// <session>`, for a start `--session-id <ours>` (never both: the CLI refuses `--session-id`
    /// with `--resume`). The settings are one hook, which prints [`COMPACTED`] into the turn that
    /// goes on after a compaction; the user's and the project's own hooks run beside it. A resumed
    /// session keeps its old guide until its next compaction and from then on holds the one given
    /// at the resume, or none (5A.3 row 17).
    pub(super) fn args(&self, launch: &Launch) -> Vec<OsString> {
        let mut a: Vec<OsString> = LINE.iter().map(Into::into).collect();
        let hook = json!({"type": "command", "command": format!("echo '{COMPACTED}'")});
        a.extend(["--settings".into(), json!({"hooks": {"SessionStart": [{"matcher": "compact", "hooks": [hook]}]}}).to_string().into()]);
        if let Some(m) = &launch.model {
            a.extend(["--model".into(), m.into()]);
        }
        if let Some(g) = &launch.guide {
            a.extend(["--append-system-prompt".into(), g.text.clone().into()]);
        }
        match &launch.resume {
            Some(session) => a.extend(["--resume".into(), session.into()]),
            None => a.extend(["--session-id".into(), self.session.clone().into()]),
        }
        a
    }

    pub(super) fn handshake(&mut self, out: &mut Out) {
        self.calls.call(json!({"subtype": "initialize"}), Call::Initialize, out);
    }

    /// The handshake's answer: "up", with the session of the command line, the version, the
    /// model the launch names as the handshake resolves it, and the guide's hash for a new
    /// session. An error answer is the launch's failure in Claude's own words.
    pub(super) fn initialized(&mut self, result: Result<&Value, String>) -> Vec<Fact> {
        let hello = match result {
            Ok(h) => h,
            Err(reason) => return vec![Fact::Failed { reason }],
        };
        let account = &hello["account"];
        self.subscription = account["apiProvider"] == "firstParty" && account["apiKeySource"].as_str().is_none_or(str::is_empty);
        let version = hello.get("claude_code_version").and_then(Value::as_str).map(str::to_owned);
        let resolved = |value: &str| {
            hello.get("models").and_then(Value::as_array).into_iter().flatten().find(|m| m.get("value").and_then(Value::as_str) == Some(value)).and_then(|m| m.get("resolvedModel")).and_then(Value::as_str).map(str::to_owned)
        };
        // The list resolves a requested alias. Its default cannot tell us what the
        // session runs when Claude Code chooses from its own settings.
        let model = self.launch.model.as_ref().map(|m| resolved(m).unwrap_or_else(|| m.clone()));
        let guide = match self.launch.resume {
            Some(_) => None,
            None => self.launch.guide.as_ref().map(|g| g.hash.clone()),
        };
        vec![Fact::Up { session: self.session.clone(), model, version, guide }]
    }
}
