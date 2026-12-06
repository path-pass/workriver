//! The port of `merges` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. A merge request and its result are the team's machine's: a
//! unit that writes them is opened for that machine's side (README 5.6). The module is private: outside `merges` the port
//! is the bound [`super::MergesStore`] and nothing more, and every method takes [`Own`],
//! which only `merges` can make (code.md 4.5 item 2).

use workriver_unit::{Backend, Fault, Where};

use crate::ids::{IntentId, LineId, MachineId, MergeRequestId, ProjectId, RepositoryId};

/// The witness of a call from inside `merges`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::merges) ());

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
    /// Its line's, copied so that a project's requests are read without the line.
    pub repository: RepositoryId,
    pub branch: String,
    /// The exact candidate commit.
    pub head_sha: String,
    pub state: RequestState,
    /// The machine whose record this is: the team's, which wrote it.
    pub machine: MachineId,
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

/// What changed of `merges`' records, and where (code.md 4.5, "Notices that say where"). A
/// notice may say more than changed, never less.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergesChanged {
    pub requests: bool,
    pub results: bool,
    pub places: Where,
}

/// `merges`' port: its reads and writes, in its own terms. Only `merges` names it.
pub trait Port: Backend {
    /// Writes a request as `request.machine`'s record: the unit must be opened for that side.
    fn insert_request(&self, own: Own, unit: &mut Self::Unit<'_>, request: &MergeRequest) -> Result<(), Fault>;
    /// Writes a request's state.
    fn update_request(&self, own: Own, unit: &mut Self::Unit<'_>, request: &MergeRequest) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn request(&self, own: Own, view: &Self::View<'_>, id: &MergeRequestId) -> Result<Option<MergeRequest>, Fault>;
    /// An intent's requests in the order they were made, by id.
    fn requests(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<Vec<MergeRequest>, Fault>;
    /// A project's requests by intent rank, then request id, across every attempt.
    fn project_requests(&self, own: Own, view: &Self::View<'_>, project: &ProjectId) -> Result<Vec<MergeRequest>, Fault>;
    /// Whether an intent has a request `requested` with no result of its own machine here.
    /// Needs: read in a unit, no other unit adds one before it commits (`team finish`).
    fn unsettled(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<bool, Fault>;

    /// Writes a result as `result.machine`'s record: the unit must be opened for that side.
    fn insert_result(&self, own: Own, unit: &mut Self::Unit<'_>, result: &MergeResult) -> Result<(), Fault>;
    /// The result `machine` recorded for `request`, never another machine's.
    /// Needs: read in a unit, no other unit records one before it commits (one result).
    fn result(&self, own: Own, view: &Self::View<'_>, request: &MergeRequestId, machine: &MachineId) -> Result<Option<MergeResult>, Fault>;

    /// The results of `requests`, each the one its request's own machine recorded.
    fn results_of(&self, own: Own, view: &Self::View<'_>, requests: &[MergeRequestId]) -> Result<Vec<MergeResult>, Fault>;

    /// Calls `f` after every committed change to these records, outside the unit.
    fn watch(&self, own: Own, f: Box<dyn Fn(MergesChanged) + Send + Sync>);
}
