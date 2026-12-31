//! What workriver tells of an agent (chat.md 7), as its kind and values: `message.said` holds it
//! beside the text, for the page to say in the reader's language. Only the service writes it. The
//! agents, the CLI and the logs read the English of [`fmt::Display`], which is the text.

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::work::{Cause, NotGiven};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct AgentNotice {
    pub agent: String,
    /// What happened to it; none when only `answers` are told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub event: Option<AgentEvent>,
    /// The user's answers that waited for it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<NotGiven>>", optional)]
    pub answers: Vec<NotGiven>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum AgentEvent {
    Stopped { why: Cause },
    StartedAgain { generation: u32 },
    DidNotStart,
    /// It stopped soon after its start, `times` in a row, and is not started again.
    KeepsStopping { times: u32 },
    OutOfQuota,
    /// `left`: the processes of it that are still there, by pid.
    Closed { left: Vec<u32> },
}

impl AgentNotice {
    /// The notice a stored one is; none for a kind this build does not know: its text is shown.
    pub fn of(stored: &str) -> Option<AgentNotice> {
        serde_json::from_str(stored).ok()
    }

    pub fn stored(&self) -> String {
        serde_json::to_string(self).expect("a notice is plain fields")
    }
}

impl fmt::Display for AgentNotice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let a = &self.agent;
        match &self.event {
            None => {}
            Some(AgentEvent::Stopped { why }) => write!(f, "Agent {a} stopped: {why}.")?,
            Some(AgentEvent::StartedAgain { generation }) => write!(f, "Agent {a} stopped and is being started again (generation {generation}).")?,
            Some(AgentEvent::DidNotStart) => write!(f, "Agent {a} could not start.")?,
            Some(AgentEvent::KeepsStopping { times }) => write!(f, "Agent {a} stopped soon after its start {times} times in a row and is not started again.")?,
            Some(AgentEvent::OutOfQuota) => write!(f, "Agent {a} cannot be used now: its harness is out of quota.")?,
            Some(AgentEvent::Closed { left }) if left.is_empty() => write!(f, "Agent {a} was closed.")?,
            Some(AgentEvent::Closed { left }) => write!(f, "Agent {a} was closed; still there: {}.", left.iter().map(u32::to_string).collect::<Vec<_>>().join(", "))?,
        }
        for (i, answer) in self.answers.iter().enumerate() {
            if i > 0 || self.event.is_some() { f.write_str(" ")? }
            write!(f, "{answer}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_notice_is_read_as_its_kind_and_an_unknown_one_is_none() {
        let answer = NotGiven { message: "m1".into(), gate: "g1".into(), task: "t1".into() };
        let read = "The user's answer to gate g1, put before task t1, may not have reached its agent: read it with `workriver output show m1` and see to what it asks.";
        let n = |event, answers| AgentNotice { agent: "a1".into(), event, answers };
        for (notice, text) in [
            (n(Some(AgentEvent::Stopped { why: Cause::ProcessGone }), vec![]), "Agent a1 stopped: its process is gone.".to_string()),
            (n(Some(AgentEvent::Closed { left: vec![4, 5] }), vec![]), "Agent a1 was closed; still there: 4, 5.".to_string()),
            (n(Some(AgentEvent::Closed { left: vec![] }), vec![answer.clone()]), format!("Agent a1 was closed. {read}")),
            (n(None, vec![answer.clone(), answer]), format!("{read} {read}")),
        ] {
            assert_eq!(notice.to_string(), text);
            assert_eq!(AgentNotice::of(&notice.stored()), Some(notice));
        }
        for unknown in ["", "Agent a1 stopped.", r#"{"agent":"a1","event":{"kind":"a_later_one"}}"#, r#"{"kind":"reminder","waited":null}"#] {
            assert_eq!(AgentNotice::of(unknown), None);
        }
    }
}
