//! Cause a start did not happen, or an agent stopped: `agent.start_error` and `team.fail_reason`
//! hold one of workriver's own reasons as its kind and its values, for the page to say in the
//! reader's language. An agent and the logs read the English of [`fmt::Display`].

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum Cause {
    HarnessExited,
    ProcessGone,
    HarnessNotUp,
    SidecarExited,
    /// The launch's deadline passed before its sidecar was started.
    TooLate,
    HarnessNotAdded { agent: String, machine: String, harness: String },
    HarnessCannotRun { agent: String, machine: String, harness: String },
    /// Its machine's workriver is older than the data service's.
    MachineOlder { machine: String },
    /// The data service's is older than its machine's.
    MachineNewer { machine: String },
    MachineRemoved,
    /// What the program that ended said itself.
    Reported { text: String },
    /// Shown as it is: the system's own errors, a record from before the kinds, and a kind this
    /// build does not know. Stored as its text alone.
    Text { text: String },
}

/// How a removed machine was recorded before the kinds: its word in the left column is read from it.
const REMOVED: &str = "its machine was removed";

impl Cause {
    pub fn stored(&self) -> String {
        match self {
            Cause::Text { text } => text.clone(),
            _ => serde_json::to_string(self).expect("a reason is plain text fields"),
        }
    }

    /// The reason a stored one is. Never refused: what is not a kind is its text.
    pub fn of(stored: &str) -> Cause {
        match serde_json::from_str(stored) {
            Ok(why) => why,
            Err(_) if stored == REMOVED => Cause::MachineRemoved,
            Err(_) => Cause::Text { text: stored.to_string() },
        }
    }
}

impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Cause::HarnessExited => f.write_str("its harness exited"),
            Cause::ProcessGone => f.write_str("its process is gone"),
            Cause::HarnessNotUp => f.write_str("the harness did not come up"),
            Cause::SidecarExited => f.write_str("the sidecar exited before its harness came up"),
            Cause::TooLate => f.write_str("the launch deadline passed before its sidecar was started"),
            Cause::HarnessNotAdded { agent, machine, harness } => write!(f, "Cannot start {agent} on {machine}. {harness} has not been added."),
            Cause::HarnessCannotRun { agent, machine, harness } => write!(f, "Cannot start {agent} on {machine}. {harness} was not found or cannot be run."),
            Cause::MachineOlder { machine } => write!(f, "Update workriver on {machine}: it is older than where the data service runs."),
            Cause::MachineNewer { machine } => write!(f, "Update workriver where the data service runs: {machine} has a newer one."),
            Cause::MachineRemoved => f.write_str(REMOVED),
            Cause::Reported { text } | Cause::Text { text } => f.write_str(text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Cause;

    #[test]
    fn a_stored_reason_is_read_as_its_kind_and_anything_else_as_its_text() {
        let m = || "desk".to_string();
        for why in [
            Cause::HarnessExited, Cause::ProcessGone, Cause::HarnessNotUp, Cause::SidecarExited, Cause::TooLate, Cause::MachineRemoved,
            Cause::HarnessNotAdded { agent: "a".into(), machine: m(), harness: "codex".into() },
            Cause::HarnessCannotRun { agent: "a".into(), machine: m(), harness: "codex".into() },
            Cause::MachineOlder { machine: m() }, Cause::MachineNewer { machine: m() },
            Cause::Reported { text: "exit\n\"1\"".into() }, Cause::Text { text: "no space left".into() },
        ] {
            assert_eq!(Cause::of(&why.stored()), why);
        }
        assert_eq!(Cause::of("its machine was removed"), Cause::MachineRemoved);
        for old in ["its process is gone", "", "{", "1", r#"{"kind":"a_later_one","n":1}"#, r#"{"kind":"machine_older"}"#] {
            assert_eq!(Cause::of(old), Cause::Text { text: old.into() });
            assert_eq!(Cause::of(old).to_string(), old);
        }
    }
}
