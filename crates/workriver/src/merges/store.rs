//! The port of `merges` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice (README 5.6). The module is private: outside `merges` the port is the bound
//! [`super::MergesStore`] and nothing more, and every method takes [`Own`], which only
//! `merges` can make (code.md 4.5 item 2).

use workriver_unit::{Backend, Fault};

use crate::ids::{IntentId, LineId, MergeRequestId, ProjectId, RepositoryId};

/// The witness of a call from inside `merges`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::merges) ());

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename = "MergeRequestState", export_to = "wire.ts")]
pub enum RequestState {
    Requested,
    Withdrawn,
}

/// A teamlead's request to merge one exact pushed commit of a closed line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeRequest {
    pub id: MergeRequestId,
    pub line: LineId,
    pub intent: IntentId,
    /// Its intent's, which never changes: copied so that a project's requests are read
    /// without the intent.
    pub project: ProjectId,
    /// Its line's, copied so that a project's requests are read without the line.
    pub repository: RepositoryId,
    pub branch: String,
    /// The exact candidate commit.
    pub head_sha: String,
    pub state: RequestState,
}

/// How a merge went in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename = "MergeHow", export_to = "wire.ts")]
pub enum Way {
    FastForward,
    MergeCommit,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The commit that resulted, and how.
    Merged { sha: String, how: Way },
    /// Why it failed.
    Failed { note: String },
}

/// What the team recorded of a merge: at most one per request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeResult {
    pub request: MergeRequestId,
    pub repository: RepositoryId,
    /// The candidate that was merged or tried.
    pub request_sha: String,
    pub outcome: Outcome,
}

/// `merges`' port: its reads and writes, in its own terms. Only `merges` names it.
pub trait Port: Backend {
    /// Writes a request.
    fn insert_request(&self, own: Own, unit: &mut Self::Unit<'_>, request: &MergeRequest) -> Result<(), Fault>;
    /// Writes a request's state.
    fn update_request(&self, own: Own, unit: &mut Self::Unit<'_>, request: &MergeRequest) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn request(&self, own: Own, view: &Self::View<'_>, id: &MergeRequestId) -> Result<Option<MergeRequest>, Fault>;
    /// An intent's requests in the order they were made, by id.
    fn requests(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<MergeRequest>, Fault>;
    /// A project's requests by id, across every attempt of its intents.
    fn project_requests(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<Vec<MergeRequest>, Fault>;
    /// Whether an intent has a request `requested` with no result.
    /// Needs: read in a unit, no other unit adds one before it commits (`team finish`).
    fn unsettled(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<bool, Fault>;

    /// A request of `line` for `commit`, `requested` with no result: any, when there are several.
    /// Needs: read in a unit, no other unit adds or ends one before it commits (T5).
    fn outstanding(&self, own: Own, view: &Self::View<'_>, intent: &IntentId, line: &LineId, commit: &str) -> Result<Option<MergeRequestId>, Fault>;

    /// Writes a result.
    fn insert_result(&self, own: Own, unit: &mut Self::Unit<'_>, result: &MergeResult) -> Result<(), Fault>;
    /// The result recorded for `request`.
    /// Needs: read in a unit, no other unit records one before it commits (one result).
    fn result(&self, own: Own, view: &Self::View<'_>, request: &MergeRequestId) -> Result<Option<MergeResult>, Fault>;

    /// The results of `requests`.
    fn results_of(&self, own: Own, view: &Self::View<'_>, requests: &[MergeRequestId]) -> Result<Vec<MergeResult>, Fault>;

    /// Calls `f` after every commit that changed one of these tables, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn() + Send + Sync>);
}
