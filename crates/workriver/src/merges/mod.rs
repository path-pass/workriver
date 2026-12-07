//! `merges` (code.md 4.3): merge requests and their results (README 5.6).
//!
//! It owns `merge_request` and `merge_result`, the team's machine's: the team merges, so the
//! team records. Its commands are permissions.md T12, T13 and T13a; its read is R9, with what
//! a request shows. There is no queue, no turn and no sending back: the manager answers a
//! request in the intent's channel. Whether a commit was reviewed is shown, never enforced.

mod posts;
pub mod sqlite;
mod store;

pub use posts::ChatPosts;
pub use store::{MergeRequest, MergeResult, Outcome, RequestState, Way};

use store::{Own, Port};
use std::collections::{HashMap, HashSet};

use workriver_unit::{Backend, Fault, Side};

use crate::access::chat::{self, Place, Poster};
use crate::access::{Action, Caller, Error, Row, Target, Why, authorize};
use crate::delivery::{Done, More};
use crate::ids::{IntentId, LineId, MergeRequestId, MessageId, ProjectId, TaskId};
use crate::projects::{Here, Model, ProjectsStore};
use crate::work::{self, FindingState, Intent, LineState, WorkStore};

/// `merges`' storage port, as a bound: every backend that implements the port, inside
/// `merges`, has it. Its methods are not reachable through it (code.md 4.5 item 2): each
/// takes a witness whose constructor is visible only inside `merges`, in a module no other
/// module of the crate can name, so neither a sibling module nor another crate can make one.
///
/// ```compile_fail,E0277
/// // A generic caller holding the bound cannot make the witness a port method takes.
/// fn around<B: workriver::merges::MergesStore>(b: &B) {
///     b.watch(Default::default(), Box::new(|_| {}));
/// }
/// ```
///
/// ```compile_fail
/// // Nor can code outside implement the port: the trait with its methods has no name there.
/// struct Elsewhere;
/// impl workriver::merges::store::Port for Elsewhere {}
/// ```
pub trait MergesStore: Port {}

impl<B: Port> MergesStore for B {}

/// The witness every port call carries.
const O: Own = Own(());

/// The messages `merges` posts, each in the unit that writes its record, all in the intent's
/// channel (chat.md 7), each showing that record; each takes who posts ([`Poster`]: the
/// author's chat scope as `access` builds it, the side the unit was opened for). [`ChatPosts`] writes them through the chat crate. Each
/// returns the message's id and what its delivery row, written in the same unit, asks after
/// the commit. A post chat refuses refuses the command.
pub trait Posts<B: Backend>: Send + Sync {
    /// A request, to the manager; it shows the request.
    fn requested(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, request: &MergeRequest) -> Result<(MessageId, Done), Error>;
    /// A result, to the manager; it shows the result, which the request's id keys.
    fn result(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, request: &MergeRequest, result: &MergeResult) -> Result<(MessageId, Done), Error>;
}

/// `merges` over one backend, with where it runs and what it posts through.
pub struct Merges<'a, B: Backend> {
    pub b: &'a B,
    pub here: &'a Here,
    pub posts: &'a dyn Posts<B>,
}

/// Who a command's posts are by, in the unit opened for its side: built with the rest, but
/// answered for only when the command posts, so one that posts nothing needs no chat scope.
type Author = Result<Poster, Error>;

fn author(p: &crate::access::Principal<'_>, side: &Side) -> Result<Author, Error> {
    Ok(chat::scope(p).map(|scope| Poster { scope, side: side.clone() }))
}

fn found<T>(what: &str, id: &impl std::fmt::Display, t: Option<T>) -> Result<T, Error> {
    t.ok_or_else(|| Error::Missing(Why::new("not_found", format!("{what} {id}")).with("what", &what).with("id", &id)))
}

fn nonempty(what: &str, s: &str) -> Result<(), Error> {
    if s.trim().is_empty() { Err(Error::Invalid(Why::new("empty", format!("{what} is empty")).with("what", &what))) } else { Ok(()) }
}

fn intent_of<B: WorkStore>(b: &B, view: &B::View<'_>, id: &IntentId) -> Result<Intent, Error> {
    found("intent", id, work::intent(b, view, id)?)
}

impl<B: MergesStore + WorkStore + ProjectsStore> Merges<'_, B> {
    /// A team-machine write of one request: binds, resolves, authorizes, checks that the
    /// caller's agent row is on this machine. `f` gets the author's scope: the principal
    /// stays in its view.
    fn team_side<T>(&self, c: &Caller<'_, B>, id: &MergeRequestId, action: Action, f: impl Fn(&mut B::Unit<'_>, Author, &Row, Intent, MergeRequest) -> Result<T, Error>) -> Result<T, Error> {
        let side = Side::Machine(self.here.me.clone());
        self.b.write(&side, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let request = found("merge request", id, self.b.request(O, view, id)?)?;
            let intent = intent_of(self.b, view, &request.intent)?;
            let row = authorize(&p, action, &Target::intent(&intent.project, &intent.id))?;
            work::require_on_machine(&p, &self.here.me, row)?;
            if request.machine != self.here.me {
                return Err(Error::Invalid(format!("{row}: merge request {id} is machine {}'s", request.machine).into()));
            }
            let by = author(&p, &side)?;
            f(unit, by, row, intent, request)
        })
    }

    /// T12 `merge request`: the teamlead; the team working; the line closed (so it has a
    /// handoff) and naming a repository; never a spike (its line's branch or the one named).
    /// Names one exact candidate commit; a line that moved is a new request. Posts it to the
    /// manager in the intent's channel. Returns the request, and the agents to tell `more`.
    pub fn request(&self, c: &Caller<'_, B>, line: &LineId, branch: &str, head_sha: &str) -> Result<(MergeRequestId, More), Error> {
        let side = Side::Machine(self.here.me.clone());
        self.b.write(&side, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let l = found("line", line, work::line(self.b, view, line)?)?;
            let intent = intent_of(self.b, view, &l.intent)?;
            let row = authorize(&p, Action::MergeRequest, &Target::intent(&intent.project, &intent.id))?;
            work::require_on_machine(&p, &self.here.me, row)?;
            work::require_working(self.b, view, &self.here.me, row, &intent.id)?;
            let by = author(&p, &side)?;
            if l.state != LineState::Closed {
                return Err(Error::Invalid(format!("{row}: line {} is {:?}, not closed", l.no, l.state).into()));
            }
            let Some(repository) = l.repository.clone() else {
                return Err(Error::Invalid(format!("{row}: line {} names no repository: it has nothing to merge", l.no).into()));
            };
            nonempty("the branch", branch)?;
            nonempty("the candidate commit", head_sha)?;
            // A spike is an experiment: never merged, by its line's branch or the one named.
            if let Some(spike) = [l.branch.as_deref(), Some(branch)].into_iter().flatten().find(|b| work::is_spike(b)) {
                return Err(Error::Invalid(format!("{row}: {spike} is a spike's branch; a spike is never merged").into()));
            }
            let request = MergeRequest {
                id: MergeRequestId::new(),
                line: line.clone(),
                intent: intent.id.clone(),
                repository,
                branch: branch.to_string(),
                head_sha: head_sha.to_string(),
                state: RequestState::Requested,
                machine: self.here.me.clone(),
            };
            self.b.insert_request(O, unit, &request)?;
            let (_, done) = self.posts.requested(unit, &by?, &work::channel(&intent), &request)?;
            Ok((request.id, done.more))
        })
    }

    /// T13 `merge withdraw`: the teamlead; `requested`, with no result.
    pub fn withdraw(&self, c: &Caller<'_, B>, id: &MergeRequestId) -> Result<(), Error> {
        self.team_side(c, id, Action::MergeWithdraw, |unit, _, row, _, mut request| {
            if request.state != RequestState::Requested {
                return Err(Error::Invalid(format!("{row}: merge request {id} is withdrawn").into()));
            }
            if self.b.result(O, B::view(unit), id, &request.machine)?.is_some() {
                return Err(Error::Invalid(format!("{row}: merge request {id} has a result").into()));
            }
            request.state = RequestState::Withdrawn;
            self.b.update_request(O, unit, &request)?;
            Ok(())
        })
    }

    /// T13a `merge done --sha --how`: the teamlead records that the team merged the
    /// request's commit, with the commit that resulted. Keyed by the request: the same result again records nothing more.
    /// Returns the agents to tell `more`.
    pub fn done(&self, c: &Caller<'_, B>, id: &MergeRequestId, sha: &str, how: Way) -> Result<More, Error> {
        nonempty("the resulting commit", sha)?;
        self.record(c, id, Outcome::Merged { sha: sha.to_string(), how })
    }

    /// T13a `merge failed --note`: the teamlead records that the team could not merge, and
    /// why. As `merge done`.
    pub fn failed(&self, c: &Caller<'_, B>, id: &MergeRequestId, note: &str) -> Result<More, Error> {
        nonempty("the note", note)?;
        self.record(c, id, Outcome::Failed { note: note.to_string() })
    }

    fn record(&self, c: &Caller<'_, B>, id: &MergeRequestId, outcome: Outcome) -> Result<More, Error> {
        self.team_side(c, id, Action::MergeResult, |unit, by, row, intent, request| {
            let view = B::view(unit);
            if let Some(r) = self.b.result(O, view, id, &request.machine)? {
                return if r.outcome == outcome { Ok(More::new()) } else { Err(Error::Invalid(format!("{row}: merge request {id} has a result already").into())) };
            }
            work::require_working(self.b, view, &self.here.me, row, &intent.id)?;
            if request.state != RequestState::Requested {
                return Err(Error::Invalid(format!("{row}: merge request {id} is withdrawn").into()));
            }
            let result = MergeResult { request: id.clone(), machine: request.machine.clone(), repository: request.repository.clone(), request_sha: request.head_sha.clone(), outcome: outcome.clone() };
            self.b.insert_result(O, unit, &result)?;
            let (_, done) = self.posts.result(unit, &by?, &work::channel(&intent), &request, &result)?;
            Ok(done.more)
        })
    }

}

// --- reads (R9) ---
//
// A list reads only what it shows: each kind of record once for the whole list (results,
// which lines are here, the reviews of the list's commits, the line's
// finding counts), never per request, and never a line's whole history.

/// What one task of the line was started with and what its harness reported it ran: none
/// for "not reported".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    pub task: TaskId,
    pub asked: Option<Model>,
    pub ran_model: Option<String>,
}

/// The findings of the line's reviews, by state. Unhandled: open, and accepted with no
/// delivered task whose cause it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindingCounts {
    pub open: usize,
    pub accepted: usize,
    pub rejected: usize,
    pub deferred: usize,
    pub unhandled: usize,
}

/// What a request shows beside its state (README 5.6): nothing of it refuses a request.
/// What the line's implementation tasks were started with and ran is read with
/// [`implementations`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shows {
    /// The delivered review tasks of this line whose reviewed commit is this request's;
    /// empty: "no review of this commit".
    pub reviews: Vec<Ran>,
    pub findings: FindingCounts,
}

/// What a request's line lets it show: when the line is not in this copy, "reviews not
/// available", never "no review" and no zero counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Showing {
    Available(Shows),
    NotAvailable,
}

/// A merge request as R9 returns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeView {
    pub request: MergeRequest,
    /// The result the request's own machine recorded.
    pub result: Option<MergeResult>,
    pub shows: Showing,
}

fn ran(t: &work::Task) -> Ran {
    Ran { task: t.id.clone(), asked: t.asked.clone(), ran_model: t.ran_model.clone() }
}

/// The views of a list of requests: every other record read once for the list.
fn views<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, list: Vec<MergeRequest>) -> Result<Vec<MergeView>, Fault> {
    if list.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<MergeRequestId> = list.iter().map(|r| r.id.clone()).collect();
    let results: HashMap<MergeRequestId, MergeResult> = b.results_of(O, view, &ids)?.into_iter().map(|r| (r.request.clone(), r)).collect();
    let mut lines: Vec<LineId> = list.iter().map(|r| r.line.clone()).collect();
    lines.sort();
    lines.dedup();
    let here: HashSet<LineId> = work::lines_here(b, view, &lines)?.into_iter().collect();
    let mut commits: Vec<(LineId, String)> = list.iter().filter(|r| here.contains(&r.line)).map(|r| (r.line.clone(), r.head_sha.clone())).collect();
    commits.sort();
    commits.dedup();
    let reviews = if commits.is_empty() { Vec::new() } else { work::reviews_of(b, view, &commits)? };
    let present: Vec<LineId> = lines.into_iter().filter(|l| here.contains(l)).collect();
    let mut counts: HashMap<LineId, FindingCounts> = HashMap::new();
    if !present.is_empty() {
        for (line, state, handled, n) in work::finding_counts(b, view, &present)? {
            let c = counts.entry(line).or_default();
            let n = usize::try_from(n).unwrap_or(usize::MAX);
            match state {
                FindingState::Open => {
                    c.open += n;
                    c.unhandled += n;
                }
                FindingState::Accepted => {
                    c.accepted += n;
                    if !handled {
                        c.unhandled += n;
                    }
                }
                FindingState::Rejected => c.rejected += n,
                FindingState::Deferred => c.deferred += n,
            }
        }
    }
    Ok(list
        .into_iter()
        .map(|request| {
            let result = results.get(&request.id).cloned();
            let shows = if here.contains(&request.line) {
                Showing::Available(Shows {
                    reviews: reviews.iter().filter(|t| t.line.as_ref() == Some(&request.line) && t.reviewed_sha.as_deref() == Some(&request.head_sha)).map(ran).collect(),
                    findings: counts.get(&request.line).copied().unwrap_or_default(),
                })
            } else {
                Showing::NotAvailable
            };
            MergeView { shows, request, result }
        })
        .collect())
}

/// R9 one merge request, with its result and what it shows: the
/// user; the project's manager; the intent's teamlead and workers.
pub fn show<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &MergeRequestId) -> Result<MergeView, Error> {
    let p = c.principal(view)?;
    let request = found("merge request", id, b.request(O, view, id)?)?;
    let intent = intent_of(b, view, &request.intent)?;
    authorize(&p, Action::ReadMerges, &Target::intent(&intent.project, &intent.id))?;
    Ok(views(b, view, vec![request])?.remove(0))
}

/// R9, what a request's line's implementation tasks were started with and what their
/// harness reported they ran, by task number, then id.
pub fn implementations<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &MergeRequestId) -> Result<Vec<Ran>, Error> {
    let p = c.principal(view)?;
    let request = found("merge request", id, b.request(O, view, id)?)?;
    let intent = intent_of(b, view, &request.intent)?;
    authorize(&p, Action::ReadMerges, &Target::intent(&intent.project, &intent.id))?;
    Ok(work::implementations(b, view, &request.line)?.iter().map(ran).collect())
}

/// R9 an intent's merge requests, together, in the order they were made (by id).
pub fn of_intent<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, intent: &IntentId) -> Result<Vec<MergeView>, Error> {
    let p = c.principal(view)?;
    let i = intent_of(b, view, intent)?;
    authorize(&p, Action::ReadMerges, &Target::intent(&i.project, intent))?;
    Ok(views(b, view, b.requests(O, view, intent)?)?)
}

/// R9 every merge request of a project in one order (page.md 14.1 and 21.2, the page's
/// merges): by its intent's rank, then by request id. Requests of intents of equal rank are
/// one run by request id (the page groups them by intent itself, section 6.1).
pub fn of_project<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId) -> Result<Vec<MergeView>, Error> {
    let p = c.principal(view)?;
    authorize(&p, Action::ReadMerges, &Target::project(project))?;
    Ok(views(b, view, b.project_requests(O, view, project)?)?)
}

/// Whether an intent has a merge request with no result and not withdrawn, as synced here
/// (`team finish`, README 5.2 condition 5).
pub fn unsettled<B: MergesStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<bool, Fault> {
    b.unsettled(O, view, intent)
}

/// Calls `f` after every committed change to `merges`' records, outside the unit: `node`
/// connects the reactions and the page service once.
pub fn watch<B: MergesStore>(b: &B, f: Box<dyn Fn() + Send + Sync>) {
    b.watch(O, f)
}
