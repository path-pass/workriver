//! A line's code as the API answers it (R17): its diff, a page of files at a time, and a file
//! read whole.

use serde::Serialize;
use ts_rs::TS;

use super::Page;
use crate::ids::LineId;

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
