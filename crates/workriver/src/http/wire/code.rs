//! A line's code as the API answers it (R17): its diff, a page of files at a time, and a file
//! read whole; and what there is of the copy it is read from.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use workriver_scan::mirror::Reason;

use super::{Page, ms};
use crate::ids::LineId;
use crate::projects::{Machine, MachineState};

/// A changed file with git's patch of it, or `omitted` with none.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct FilePatch {
    pub path: String,
    /// git's letter for the change.
    pub status: String,
    pub add: u32,
    pub del: u32,
    pub omitted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub patch: Option<String>,
}

impl From<&workriver_scan::FilePatch> for FilePatch {
    fn from(f: &workriver_scan::FilePatch) -> FilePatch {
        FilePatch { path: f.path.clone(), status: f.status.clone(), add: f.add, del: f.del, omitted: f.omitted, patch: f.patch.clone() }
    }
}

/// A commit as it is named, without its content.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Commit {
    pub hash: String,
    pub subject: String,
    pub author: String,
    pub date: String,
    /// The task its message's trailer names.
    pub task: Option<String>,
    /// What it changed: in the reading with no patches alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub changed: Option<CommitChanged>,
}

/// What a commit changed, against its first parent.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct CommitChanged {
    /// It has more than one parent.
    pub merge: bool,
    pub files: usize,
    pub add: u64,
    pub del: u64,
    /// Its files' paths, none of a merge's; fewer than `files` when the answer had no room for more.
    pub paths: Vec<String>,
}

impl From<&workriver_scan::Named> for Commit {
    fn from(n: &workriver_scan::Named) -> Commit {
        Commit { hash: n.hash.clone(), subject: n.subject.clone(), author: n.author.clone(), date: n.date.clone(), task: n.task.clone(), changed: None }
    }
}

/// A path the line changed, and git's letter for the change.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct PathChanged {
    pub path: String,
    pub status: String,
}

/// A line's diff (R17): its two commits, where this reading is, a page of its files; on the
/// first page of the line's own diff, its commits and every path it changed.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct LineDiff {
    pub line: LineId,
    pub from: String,
    pub to: String,
    /// Where this reading is, for a file read whole in it: its two commits.
    pub reading: String,
    pub files: Page<FilePatch>,
    /// The pair of commits read, by the id [`CodeCopy::Held`] has: another id there is newer code.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pair: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub commits: Option<Vec<Commit>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub more_commits: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub paths: Option<Vec<PathChanged>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub more_paths: Option<usize>,
    /// The one commit read, when one was named.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub commit: Option<String>,
}

/// One file of a reading, whole.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct WholeFile {
    pub line: LineId,
    pub from: String,
    pub to: String,
    pub file: FilePatch,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub commit: Option<String>,
}

/// What there is of a line's code (R17): the copy it is read from, what the line's machine last
/// failed at, and where that machine is.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct LineCode {
    pub line: LineId,
    pub copy: CodeCopy,
    /// Said on the connection the machine has now; one that is not connected says nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub failed: Option<CodeReason>,
    /// None: the line's intent is on no machine.
    pub machine: Option<CodeMachine>,
}

/// What the data service's copy has of a line.
#[derive(Serialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum CodeCopy {
    /// Nothing has arrived yet.
    None,
    /// `current`: of the line as it is defined now; else its branch or its base was changed since.
    Held { pair: String, current: bool },
    /// With no reason, what is there for the line is no pair of commits.
    Unreadable {
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        reason: Option<CodeReason>,
    },
}

/// Why code was not copied, or a copy not read: the kind as `workriver_scan::mirror::Reason`
/// has it, and what it has beside.
#[derive(Serialize, Deserialize, TS)]
#[ts(export_to = "wire.ts", optional_fields)]
pub struct CodeReason {
    pub kind: String,
    /// The name of the machine it is so on: the line's, or the always-on one, which has the copies.
    #[serde(default)]
    pub machine: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<String>,
    /// Git's own words, and so another machine's text: the user's alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl CodeReason {
    pub fn of(why: Reason, machine: &str, user: bool) -> CodeReason {
        let required = (why == Reason::NoGit).then(|| workriver_scan::REQUIRED.to_string());
        let mut of: CodeReason = serde_json::to_value(why).and_then(serde_json::from_value).expect("a reason is a kind and texts");
        of.machine = machine.into();
        of.required = of.required.or(required);
        of.detail = of.detail.filter(|_| user);
        of
    }
}

/// The machine a line's code comes from.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct CodeMachine {
    pub id: String,
    pub name: String,
    pub link: MachineLink,
}

/// Whether new code can come from a machine now.
#[derive(Debug, PartialEq, Serialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum MachineLink {
    Connected,
    /// Connected, and its workriver is from before it could send code.
    TooOld,
    CutOff { since_ms: u64 },
    NeverConnected,
    Removed,
}

impl MachineLink {
    /// `sends`: of its connection, whether it can send code; none without one.
    pub fn of(m: &Machine, sends: Option<bool>) -> MachineLink {
        match sends {
            _ if m.state == MachineState::Removed => MachineLink::Removed,
            Some(true) => MachineLink::Connected,
            Some(false) => MachineLink::TooOld,
            None if m.command_table.is_none() => MachineLink::NeverConnected,
            // Cut off this moment, and not recorded yet.
            None => MachineLink::CutOff { since_ms: ms(&m.heard_at.unwrap_or_else(crate::ids::now)) },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_a_machine_is_by_its_row_and_its_connection() {
        let at = |state, ever: bool, cut: Option<u64>, sends| {
            let m = Machine {
                id: crate::ids::MachineId::parse("0193a000-0000-7000-8000-00000000000b").unwrap(), name: "b".into(), local: false, state, command_table: ever.then(|| "t".into()), service_start: None,
                heard_at: cut.map(|s| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s)), version: None,
            };
            MachineLink::of(&m, sends)
        };
        let active = MachineState::Active;
        assert_eq!(at(active, true, None, Some(true)), MachineLink::Connected);
        assert_eq!(at(active, true, None, Some(false)), MachineLink::TooOld);
        assert_eq!(at(active, false, None, None), MachineLink::NeverConnected);
        assert_eq!(at(active, true, Some(7), None), MachineLink::CutOff { since_ms: 7_000 });
        assert!(matches!(at(active, true, None, None), MachineLink::CutOff { since_ms } if since_ms > 7_000), "this moment");
        for sends in [None, Some(true)] {
            assert_eq!(at(MachineState::Removed, true, Some(7), sends), MachineLink::Removed);
        }
    }

    #[test]
    fn a_reason_has_its_kind_and_gits_words_for_the_user_alone() {
        let of = |why: Reason, user| serde_json::to_value(CodeReason::of(why, "b", user)).unwrap();
        let refused = Reason::Refused { detail: "hook declined".into() };
        assert_eq!(of(refused.clone(), true), serde_json::json!({"kind": "refused", "machine": "b", "detail": "hook declined"}));
        assert_eq!(of(refused, false), serde_json::json!({"kind": "refused", "machine": "b"}));
        let old = Reason::GitTooOld { found: "2.40.1".into(), required: "2.45".into() };
        assert_eq!(of(old, false), serde_json::json!({"kind": "git_too_old", "machine": "b", "found": "2.40.1", "required": "2.45"}));
        assert_eq!(of(Reason::NoGit, false), serde_json::json!({"kind": "no_git", "machine": "b", "required": "2.45"}));
        assert_eq!(of(Reason::NotOurs, false), serde_json::json!({"kind": "not_ours", "machine": "b"}));
    }
}
