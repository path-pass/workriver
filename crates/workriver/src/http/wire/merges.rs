//! Merge requests as the API answers them (R9): each with its result and what it shows.

use serde::Serialize;
use ts_rs::TS;

use super::projects::Model;
use crate::ids::{LineId, MergeRequestId, RepositoryId, TaskId};
use crate::merges::{self, MergeView, Outcome, RequestState, Way};
use crate::work::Kind;

/// How a merge went: in as a commit, and how; or not, with why.
#[derive(Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum MergeOutcome {
    Merged { sha: String, how: Way },
    Failed { note: String },
}

#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct MergeResult {
    pub repository: RepositoryId,
    pub request_sha: String,
    pub outcome: MergeOutcome,
}

impl From<&merges::MergeResult> for MergeResult {
    fn from(r: &merges::MergeResult) -> MergeResult {
        let outcome = match &r.outcome {
            Outcome::Merged { sha, how } => MergeOutcome::Merged { sha: sha.clone(), how: *how },
            Outcome::Failed { note } => MergeOutcome::Failed { note: note.clone() },
        };
        MergeResult { repository: r.repository.clone(), request_sha: r.request_sha.clone(), outcome }
    }
}

/// A task of the request's line: its number, what it was started with and what it ran.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Ran {
    pub task: TaskId,
    pub no: i64,
    /// Under `reviews` also the tests run on the commit, which are no review of it.
    pub kind: Kind,
    /// A review's own kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub subkind: Option<String>,
    pub asked: Option<Model>,
    pub ran_model: Option<String>,
}

impl From<&merges::Ran> for Ran {
    fn from(r: &merges::Ran) -> Ran {
        Ran { task: r.task.clone(), no: r.no, kind: r.kind, subkind: r.subkind.clone(), asked: r.asked.as_ref().map(Model::from), ran_model: r.ran_model.clone() }
    }
}

/// The findings of the line's reviews and tests, by what was decided of them.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct FindingCounts {
    pub open: usize,
    pub accepted: usize,
    pub rejected: usize,
    pub deferred: usize,
    pub unhandled: usize,
}

/// What a request shows (page.md 6.1): its line's implementation tasks and reviews, and the
/// reviews' findings counted.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct Shows {
    pub implementations: Vec<Ran>,
    pub reviews: Vec<Ran>,
    pub findings: FindingCounts,
}

impl From<&merges::Shows> for Shows {
    fn from(s: &merges::Shows) -> Shows {
        let f = &s.findings;
        Shows {
            implementations: s.implementations.iter().map(Ran::from).collect(),
            reviews: s.reviews.iter().map(Ran::from).collect(),
            findings: FindingCounts { open: f.open, accepted: f.accepted, rejected: f.rejected, deferred: f.deferred, unhandled: f.unhandled },
        }
    }
}

/// What a merge gate shows beside what it asks: what would go into what, by its line's branch and base and
/// its repository's name; what a request for its commit shows; and the last yes the user gave on the line
/// before they answered it, which is for another commit.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct MergeAsked {
    pub branch: String,
    pub base: String,
    pub repository: String,
    /// The line was dropped: no merge of it can be requested any more, whatever the answer.
    pub dropped: bool,
    pub shows: Shows,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub before: Option<MergeAgreed>,
}

/// A yes of the user's to merging a commit: the gate, its number, and the commit.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct MergeAgreed {
    pub gate: TaskId,
    pub no: i64,
    pub commit: String,
}

impl From<&merges::Asked> for MergeAsked {
    fn from(a: &merges::Asked) -> MergeAsked {
        MergeAsked {
            branch: a.branch.clone(),
            base: a.base.clone(),
            repository: a.repository.clone(),
            dropped: a.dropped,
            shows: Shows::from(&a.shows),
            before: a.before.as_ref().map(|b| MergeAgreed { gate: b.gate.clone(), no: b.no, commit: b.commit.clone() }),
        }
    }
}

/// A merge request as the page reads it.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub struct MergeRequest {
    pub id: MergeRequestId,
    pub line: LineId,
    pub intent: String,
    pub repository: RepositoryId,
    pub branch: String,
    pub head_sha: String,
    pub state: RequestState,
    pub result: Option<MergeResult>,
    pub shows: Shows,
}

impl From<&MergeView> for MergeRequest {
    fn from(v: &MergeView) -> MergeRequest {
        let r = &v.request;
        MergeRequest {
            id: r.id.clone(),
            line: r.line.clone(),
            intent: r.intent.to_string(),
            repository: r.repository.clone(),
            branch: r.branch.clone(),
            head_sha: r.head_sha.clone(),
            state: r.state,
            result: v.result.as_ref().map(MergeResult::from),
            shows: Shows::from(&v.shows),
        }
    }
}
