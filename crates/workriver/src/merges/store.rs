//! The port of `merges` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. A merge request and its result are the team's machine's: a
//! unit that writes them is opened for that machine's side. The `merge` row (the place in
//! the order, the turn, a sending back) is the project's: its unit is opened for the
//! project's side (data.md 2; README 5.6).

use workriver_unit::{Backend, Fault};

use crate::ids::{IntentId, LineId, MachineId, MergeId, MergeRequestId, RepositoryId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// Its line's, copied so that the project's queue reads it without the line.
    pub repository: RepositoryId,
    pub branch: String,
    /// The exact candidate commit.
    pub head_sha: String,
    pub state: RequestState,
    /// The machine whose record this is: the team's, which wrote it.
    pub machine: MachineId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeState {
    Queued,
    Turn,
    Returned,
}

/// The manager's coordination of one merge request. It holds no result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Merge {
    pub id: MergeId,
    pub request: MergeRequestId,
    /// The candidate commit the manager saw.
    pub request_sha: String,
    pub state: MergeState,
    /// Why it was sent back, or what to take in first.
    pub note: Option<String>,
}

/// How a merge went in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// What the team recorded of a merge: at most one per request on a machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeResult {
    pub request: MergeRequestId,
    /// The machine whose record this is; the page reads the one of the request's machine.
    pub machine: MachineId,
    pub repository: RepositoryId,
    /// The candidate that was merged or tried.
    pub request_sha: String,
    pub outcome: Outcome,
}

/// What changed of `merges`' records. A notice may say more than changed, never less.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MergesChanged {
    pub requests: bool,
    /// The order and the turns.
    pub merges: bool,
    pub results: bool,
}

pub trait MergesStore: Backend {
    /// Writes a request as `request.machine`'s record: the unit must be opened for that side.
    fn insert_request(&self, unit: &mut Self::Unit<'_>, request: &MergeRequest) -> Result<(), Fault>;
    /// Writes a request's state.
    fn update_request(&self, unit: &mut Self::Unit<'_>, request: &MergeRequest) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn request(&self, view: &Self::View<'_>, id: &MergeRequestId) -> Result<Option<MergeRequest>, Fault>;
    /// An intent's requests, in the order they were made.
    /// Needs: read in a unit, no other unit adds one before it commits (`team finish`).
    fn requests_of(&self, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<MergeRequest>, Fault>;

    fn insert_merge(&self, unit: &mut Self::Unit<'_>, merge: &Merge) -> Result<(), Fault>;
    /// Writes a merge row's state and note.
    fn update_merge(&self, unit: &mut Self::Unit<'_>, merge: &Merge) -> Result<(), Fault>;
    /// The `merge` row of a request, if one is here.
    /// Needs: read in a unit, no other unit writes one for that request before it commits.
    fn merge_of(&self, view: &Self::View<'_>, request: &MergeRequestId) -> Result<Option<Merge>, Fault>;

    /// Writes a result as `result.machine`'s record: the unit must be opened for that side.
    fn insert_result(&self, unit: &mut Self::Unit<'_>, result: &MergeResult) -> Result<(), Fault>;
    /// The result `machine` recorded for `request`, never another machine's.
    /// Needs: read in a unit, no other unit records one before it commits (one result).
    fn result(&self, view: &Self::View<'_>, request: &MergeRequestId, machine: &MachineId) -> Result<Option<MergeResult>, Fault>;

    /// Calls `f` after every committed change to these records, outside the unit.
    fn watch(&self, f: Box<dyn Fn(MergesChanged) + Send + Sync>);
}
