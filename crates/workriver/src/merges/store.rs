//! The port of `merges` (code.md 4.5): its records and their reads and writes, in its own
//! terms, and its change notice. A merge request and its result are the team's machine's: a
//! unit that writes them is opened for that machine's side. The `merge` row (the place in
//! the order, the turn, a sending back) is the project's: its unit is opened for the
//! project's side (data.md 2; README 5.6). The module is private: outside `merges` the port
//! is the bound [`super::MergesStore`] and nothing more, and every method takes [`Own`],
//! which only `merges` can make (code.md 4.5 item 2).

use workriver_unit::{Backend, Fault};

use crate::ids::{IntentId, LineId, MachineId, MergeId, MergeRequestId, ProjectId, RepositoryId};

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
    /// Its place in the project's order: one above the highest of the project stream, taken
    /// when the row is made and not changed.
    pub queue_no: i64,
    /// The project of the request's intent, copied so that the queue is read without it.
    pub project: ProjectId,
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
    /// Whether this machine's copy of the request's `merge` row said `turn` when the result
    /// was written: what the team saw. Never changed.
    pub with_turn: bool,
}

/// What changed of `merges`' records. A notice may say more than changed, never less.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MergesChanged {
    pub requests: bool,
    /// The order and the turns.
    pub merges: bool,
    pub results: bool,
}

/// `merges`' port: its reads and writes, in its own terms. Only `merges` names it.
pub trait Port: Backend {
    /// Writes a request as `request.machine`'s record: the unit must be opened for that side.
    fn insert_request(&self, own: Own, unit: &mut Self::Unit<'_>, request: &MergeRequest) -> Result<(), Fault>;
    /// Writes a request's state.
    fn update_request(&self, own: Own, unit: &mut Self::Unit<'_>, request: &MergeRequest) -> Result<(), Fault>;
    /// Needs: read in a unit, it cannot change before that unit commits.
    fn request(&self, own: Own, view: &Self::View<'_>, id: &MergeRequestId) -> Result<Option<MergeRequest>, Fault>;
    /// A page of an intent's requests in the order they were made, by id: after the id
    /// `after`, at most `limit`.
    fn requests_page(&self, own: Own, view: &Self::View<'_>, intent: &IntentId, after: Option<&MergeRequestId>, limit: u32) -> Result<Vec<MergeRequest>, Fault>;
    /// A page of an intent's requests with no `merge` row here, in the order they were made,
    /// by id: after the id `after`, at most `limit`.
    fn unqueued_page(&self, own: Own, view: &Self::View<'_>, intent: &IntentId, after: Option<&MergeRequestId>, limit: u32) -> Result<Vec<MergeRequest>, Fault>;
    /// The first request (by id) with no `merge` row here of each of `intents` that has one.
    fn first_unqueued(&self, own: Own, view: &Self::View<'_>, intents: &[IntentId]) -> Result<Vec<(IntentId, MergeRequestId)>, Fault>;
    /// Whether an intent has a request `requested` with no result of its own machine here.
    /// Needs: read in a unit, no other unit adds one before it commits (`team finish`).
    fn unsettled(&self, own: Own, view: &Self::View<'_>, intent: &IntentId) -> Result<bool, Fault>;

    fn insert_merge(&self, own: Own, unit: &mut Self::Unit<'_>, merge: &Merge) -> Result<(), Fault>;
    /// Writes a merge row's state and note; its number stays.
    fn update_merge(&self, own: Own, unit: &mut Self::Unit<'_>, merge: &Merge) -> Result<(), Fault>;
    /// The `merge` row of a request, if one is here.
    /// Needs: read in a unit, no other unit writes one for that request before it commits.
    fn merge_of(&self, own: Own, view: &Self::View<'_>, request: &MergeRequestId) -> Result<Option<Merge>, Fault>;
    /// The `merge` rows here of `requests`.
    fn merges_of(&self, own: Own, view: &Self::View<'_>, requests: &[MergeRequestId]) -> Result<Vec<Merge>, Fault>;
    /// The highest `queue_no` of every `merge` row here.
    /// Needs: serial with every other taker of a number (the project's side writes alone).
    fn last_queue_no(&self, own: Own, view: &Self::View<'_>) -> Result<Option<i64>, Fault>;
    /// A page of a project's queue: its `merge` rows by `queue_no`, then request id, each with
    /// its request (one not here is left out), after the place `after`, at most `limit`.
    fn queued(&self, own: Own, view: &Self::View<'_>, project: &ProjectId, after: Option<(i64, &MergeRequestId)>, limit: u32) -> Result<Vec<(MergeRequest, Merge)>, Fault>;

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
