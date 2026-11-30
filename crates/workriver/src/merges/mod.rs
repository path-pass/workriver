//! `merges` (code.md 4.3): merge requests, the project's order of them, and their results
//! (README 5.6).
//!
//! It owns `merge_request` and `merge_result` (the team's machine's: the team merges, so the
//! team records) and `merge` (the project stream's: the manager coordinates). Its commands
//! are permissions.md T12, T13 and T13a on the team's machine and W19-W21 on the page
//! machine; its read is R9, with what a request shows.
//!
//! Nothing of the workflow is enforced, only recorded and shown: whether one request has
//! the turn at a time, whether the user was asked, whether a team merges without a turn (a
//! result without a turn is recorded and shown as that), and whether a commit was reviewed.
//! What the page shows of a request is read from its three rows; none copies another, and a
//! result always shows over the `merge` row's state.

pub mod sqlite;
mod store;

pub use store::{Merge, MergeRequest, MergeResult, MergeState, MergesChanged, MergesStore, Outcome, RequestState, Way};

use workriver_unit::{Backend, Fault, Side};

use crate::access::chat::Author;
use crate::access::{Action, Caller, Error, Place, Principal, Row, Target, authorize};
use crate::ids::{AgentId, IntentId, LineId, MergeId, MergeRequestId, MessageId, ProjectId, TaskId};
use crate::projects::{Here, Model, ProjectsStore, require_serving};
use crate::work::{self, FindingState, Intent, Kind, LineState, TaskState, TeamState, WorkStore};

/// The messages `merges` posts, each in the unit that writes its record, all in the intent's
/// channel. OPEN: the chat crate's `post`, wired in `node`.
pub trait Posts<B: Backend>: Send + Sync {
    /// A request, to the manager.
    fn requested(&self, unit: &mut B::Unit<'_>, channel: &Place, by: &Author, request: &MergeRequest) -> Result<MessageId, Fault>;
    /// "Your turn", to the teamlead.
    fn turn(&self, unit: &mut B::Unit<'_>, channel: &Place, by: &Author, request: &MergeRequest) -> Result<MessageId, Fault>;
    /// A sending back with what to take in first, to the teamlead.
    fn returned(&self, unit: &mut B::Unit<'_>, channel: &Place, by: &Author, request: &MergeRequest, note: &str) -> Result<MessageId, Fault>;
    /// A result, to the manager.
    fn result(&self, unit: &mut B::Unit<'_>, channel: &Place, by: &Author, request: &MergeRequest, result: &MergeResult) -> Result<MessageId, Fault>;
}

/// `merges` over one backend, with where it runs and what it posts through.
pub struct Merges<'a, B: Backend> {
    pub b: &'a B,
    pub here: &'a Here<B>,
    pub posts: &'a dyn Posts<B>,
}

fn found<T>(what: &str, id: &impl std::fmt::Display, t: Option<T>) -> Result<T, Error> {
    t.ok_or_else(|| Error::Missing(format!("{what} {id}")))
}

fn nonempty(what: &str, s: &str) -> Result<(), Error> {
    if s.trim().is_empty() { Err(Error::Invalid(format!("{what} is empty"))) } else { Ok(()) }
}

/// Who writes a post: the acting agent, or the user.
fn author(by: &Option<AgentId>) -> Author {
    match by {
        Some(a) => Author::Agent(a.clone()),
        None => Author::Human,
    }
}

fn intent_of<B: WorkStore>(b: &B, view: &B::View<'_>, id: &IntentId) -> Result<Intent, Error> {
    found("intent", id, work::intent(b, view, id)?)
}

impl<B: MergesStore + WorkStore + ProjectsStore> Merges<'_, B> {
    /// A team-machine write of one request: binds, resolves, authorizes, checks that the
    /// caller's agent row is on this machine.
    /// `f` gets the acting agent: the principal stays in its view.
    fn team_side<T>(&self, c: &Caller<'_, B>, id: &MergeRequestId, action: Action, f: impl Fn(&mut B::Unit<'_>, Option<AgentId>, &Row, Intent, MergeRequest) -> Result<T, Error>) -> Result<T, Error> {
        self.b.write(&Side::Machine(self.here.me.clone()), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let request = found("merge request", id, self.b.request(view, id)?)?;
            let intent = intent_of(self.b, view, &request.intent)?;
            let row = authorize(&p, action, &Target::intent(&intent.project, &intent.id))?;
            self.on_this_machine(&p, row)?;
            if request.machine != self.here.me {
                return Err(Error::Invalid(format!("{row}: merge request {id} is machine {}'s", request.machine)));
            }
            let by = p.agent_id().cloned();
            f(unit, by, row, intent, request)
        })
    }

    fn on_this_machine(&self, p: &Principal<'_>, row: &Row) -> Result<(), Error> {
        match p.agent() {
            Some(a) if a.machine == self.here.me => Ok(()),
            _ => Err(Error::Invalid(format!("{row}: the caller's agent row is not on this machine"))),
        }
    }

    fn working(&self, view: &B::View<'_>, row: &Row, intent: &IntentId) -> Result<(), Error> {
        match work::team(self.b, view, intent, &self.here.me)? {
            Some(t) if t.state == TeamState::Working => Ok(()),
            Some(t) => Err(Error::Invalid(format!("{row}: the team of intent {intent} is {:?}, not working", t.state))),
            None => Err(Error::Invalid(format!("{row}: intent {intent} has no team on this machine"))),
        }
    }

    /// T12 `merge request`: the teamlead; the team working; the line closed (so it has a
    /// handoff) and naming a repository. Names one exact candidate commit; a line that moved
    /// is a new request. Posts it to the manager in the intent's channel.
    pub fn request(&self, c: &Caller<'_, B>, line: &LineId, branch: &str, head_sha: &str) -> Result<MergeRequestId, Error> {
        self.b.write(&Side::Machine(self.here.me.clone()), |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let l = found("line", line, work::line(self.b, view, line)?)?;
            let intent = intent_of(self.b, view, &l.intent)?;
            let row = authorize(&p, Action::MergeRequest, &Target::intent(&intent.project, &intent.id))?;
            self.on_this_machine(&p, row)?;
            self.working(view, row, &intent.id)?;
            let by = author(&p.agent_id().cloned());
            if l.state != LineState::Closed {
                return Err(Error::Invalid(format!("{row}: line {} is {:?}, not closed", l.no, l.state)));
            }
            let Some(repository) = l.repository.clone() else {
                return Err(Error::Invalid(format!("{row}: line {} names no repository: it has nothing to merge", l.no)));
            };
            nonempty("the branch", branch)?;
            nonempty("the candidate commit", head_sha)?;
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
            self.b.insert_request(unit, &request)?;
            self.posts.requested(unit, &work::channel(&intent), &by, &request)?;
            Ok(request.id)
        })
    }

    /// T13 `merge withdraw`: the teamlead; `requested`, with no result.
    pub fn withdraw(&self, c: &Caller<'_, B>, id: &MergeRequestId) -> Result<(), Error> {
        self.team_side(c, id, Action::MergeWithdraw, |unit, _, row, _, mut request| {
            if request.state != RequestState::Requested {
                return Err(Error::Invalid(format!("{row}: merge request {id} is withdrawn")));
            }
            if self.b.result(B::view(unit), id, &request.machine)?.is_some() {
                return Err(Error::Invalid(format!("{row}: merge request {id} has a result")));
            }
            request.state = RequestState::Withdrawn;
            self.b.update_request(unit, &request)?;
            Ok(())
        })
    }

    /// T13a `merge done --sha --how`: the teamlead records that the team merged the
    /// request's commit, with the commit that resulted. Whether it had the turn is not
    /// checked. Keyed by the request: the same result again records nothing more.
    pub fn done(&self, c: &Caller<'_, B>, id: &MergeRequestId, sha: &str, how: Way) -> Result<(), Error> {
        nonempty("the resulting commit", sha)?;
        self.record(c, id, Outcome::Merged { sha: sha.to_string(), how })
    }

    /// T13a `merge failed --note`: the teamlead records that the team could not merge, and
    /// why. As `merge done`.
    pub fn failed(&self, c: &Caller<'_, B>, id: &MergeRequestId, note: &str) -> Result<(), Error> {
        nonempty("the note", note)?;
        self.record(c, id, Outcome::Failed { note: note.to_string() })
    }

    fn record(&self, c: &Caller<'_, B>, id: &MergeRequestId, outcome: Outcome) -> Result<(), Error> {
        self.team_side(c, id, Action::MergeResult, |unit, by, row, intent, request| {
            let view = B::view(unit);
            if let Some(r) = self.b.result(view, id, &request.machine)? {
                return if r.outcome == outcome { Ok(()) } else { Err(Error::Invalid(format!("{row}: merge request {id} has a result already"))) };
            }
            self.working(view, row, &intent.id)?;
            if request.state != RequestState::Requested {
                return Err(Error::Invalid(format!("{row}: merge request {id} is withdrawn")));
            }
            let result = MergeResult { request: id.clone(), machine: request.machine.clone(), repository: request.repository.clone(), request_sha: request.head_sha.clone(), outcome: outcome.clone() };
            self.b.insert_result(unit, &result)?;
            self.posts.result(unit, &work::channel(&intent), &author(&by), &request, &result)?;
            Ok(())
        })
    }

    /// A page-machine write of one request's `merge` row: binds, resolves the request as
    /// synced here, authorizes, checks serving; the request not withdrawn here and with no
    /// result here.
    fn page<T>(&self, c: &Caller<'_, B>, id: &MergeRequestId, action: Action, f: impl Fn(&mut B::Unit<'_>, Option<AgentId>, &Row, Intent, MergeRequest, Option<Merge>) -> Result<T, Error>) -> Result<T, Error> {
        self.b.write(&Side::Project, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let request = found("merge request", id, self.b.request(view, id)?)?;
            let intent = intent_of(self.b, view, &request.intent)?;
            let row = authorize(&p, action, &Target::intent(&intent.project, &intent.id))?;
            require_serving(self.b, view, self.here, row)?;
            if self.b.result(view, id, &request.machine)?.is_some() {
                return Err(Error::Invalid(format!("{row}: merge request {id} has a result here")));
            }
            let merge = self.b.merge_of(view, id)?;
            let by = p.agent_id().cloned();
            f(unit, by, row, intent, request, merge)
        })
    }

    /// W19 `merge queue`: the user or the project's manager gives the request its place in
    /// the order; `requested`, with no `merge` row yet. Records the commit it saw.
    pub fn queue(&self, c: &Caller<'_, B>, id: &MergeRequestId) -> Result<MergeId, Error> {
        self.page(c, id, Action::MergeQueue, |unit, _, row, _, request, merge| {
            if request.state != RequestState::Requested {
                return Err(Error::Invalid(format!("{row}: merge request {id} is withdrawn here")));
            }
            if merge.is_some() {
                return Err(Error::Invalid(format!("{row}: merge request {id} is in the order already")));
            }
            let merge = Merge { id: MergeId::new(), request: id.clone(), request_sha: request.head_sha.clone(), state: MergeState::Queued, note: None };
            self.b.insert_merge(unit, &merge)?;
            Ok(merge.id)
        })
    }

    /// W20 `merge turn`: `queued` or `returned`; the request not withdrawn here. Posts "your
    /// turn" to the teamlead. Whether another request has the turn, and whether the user
    /// was asked, are not checked.
    pub fn turn(&self, c: &Caller<'_, B>, id: &MergeRequestId) -> Result<(), Error> {
        self.page(c, id, Action::MergeTurn, |unit, by, row, intent, request, merge| {
            if request.state != RequestState::Requested {
                return Err(Error::Invalid(format!("{row}: merge request {id} is withdrawn here")));
            }
            let mut merge = match merge {
                Some(m) if matches!(m.state, MergeState::Queued | MergeState::Returned) => m,
                Some(m) => return Err(Error::Invalid(format!("{row}: merge request {id} is {:?}", m.state))),
                None => return Err(Error::Invalid(format!("{row}: merge request {id} is not in the order"))),
            };
            merge.state = MergeState::Turn;
            self.b.update_merge(unit, &merge)?;
            self.posts.turn(unit, &work::channel(&intent), &author(&by), &request)?;
            Ok(())
        })
    }

    /// W21 `merge return`: `queued` or `turn`; with a note, what to take in first. Posts it to
    /// the teamlead.
    pub fn send_back(&self, c: &Caller<'_, B>, id: &MergeRequestId, note: &str) -> Result<(), Error> {
        self.page(c, id, Action::MergeReturn, |unit, by, row, intent, request, merge| {
            nonempty("the note", note)?;
            let mut merge = match merge {
                Some(m) if matches!(m.state, MergeState::Queued | MergeState::Turn) => m,
                Some(m) => return Err(Error::Invalid(format!("{row}: merge request {id} is {:?}", m.state))),
                None => return Err(Error::Invalid(format!("{row}: merge request {id} is not in the order"))),
            };
            merge.state = MergeState::Returned;
            merge.note = Some(note.to_string());
            self.b.update_merge(unit, &merge)?;
            self.posts.returned(unit, &work::channel(&intent), &author(&by), &request, note)?;
            Ok(())
        })
    }
}

// --- reads (R9) ---

/// The state a request shows, read from its three rows. A result shows over the `merge`
/// row's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Requested,
    Queued,
    Turn,
    Returned,
    /// Withdrawn; and whether it had been given the turn (a turn that crossed it).
    Withdrawn { turn_given: bool },
    /// Merged; and whether it had the turn when the result was recorded.
    Merged { with_turn: bool },
    Failed { with_turn: bool },
}

/// What one task of the line was started with and what its harness reported it ran: none
/// for "not reported".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    pub task: TaskId,
    pub asked: Option<Model>,
    pub ran_model: Option<String>,
}

/// The findings of the line's reviews, by state. Unhandled: open, and accepted whose fix
/// task is not delivered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindingCounts {
    pub open: usize,
    pub accepted: usize,
    pub rejected: usize,
    pub deferred: usize,
    pub unhandled: usize,
}

/// What a request shows beside its state (README 5.6): nothing of it refuses a request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shows {
    /// The delivered review tasks of this line whose reviewed commit is this request's;
    /// empty: "no review of this commit".
    pub reviews: Vec<Ran>,
    /// The implementation tasks of this line.
    pub implementations: Vec<Ran>,
    pub findings: FindingCounts,
}

/// A merge request as R9 returns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeView {
    pub request: MergeRequest,
    pub merge: Option<Merge>,
    /// The result the request's own machine recorded.
    pub result: Option<MergeResult>,
    pub shown: Shown,
    pub shows: Shows,
}

fn shown(request: &MergeRequest, merge: Option<&Merge>, result: Option<&MergeResult>) -> Shown {
    let turn = merge.is_some_and(|m| m.state == MergeState::Turn);
    if let Some(r) = result {
        return match r.outcome {
            Outcome::Merged { .. } => Shown::Merged { with_turn: turn },
            Outcome::Failed { .. } => Shown::Failed { with_turn: turn },
        };
    }
    if request.state == RequestState::Withdrawn {
        return Shown::Withdrawn { turn_given: turn };
    }
    match merge.map(|m| m.state) {
        None => Shown::Requested,
        Some(MergeState::Queued) => Shown::Queued,
        Some(MergeState::Turn) => Shown::Turn,
        Some(MergeState::Returned) => Shown::Returned,
    }
}

fn shows<B: WorkStore>(b: &B, view: &B::View<'_>, request: &MergeRequest) -> Result<Shows, Fault> {
    let Some(line) = work::line(b, view, &request.line)? else { return Ok(Shows::default()) };
    let tasks = work::tasks_of_line(b, view, &line)?;
    let ran = |t: &work::Task| Ran { task: t.id.clone(), asked: t.asked.clone(), ran_model: t.ran_model.clone() };
    let mut out = Shows {
        reviews: tasks.iter().filter(|t| t.kind == Kind::Review && t.state == TaskState::Delivered && t.reviewed_sha.as_deref() == Some(&request.head_sha)).map(ran).collect(),
        implementations: tasks.iter().filter(|t| t.kind == Kind::Implement).map(ran).collect(),
        findings: FindingCounts::default(),
    };
    for review in tasks.iter().filter(|t| t.kind == Kind::Review) {
        for f in work::findings_of(b, view, &review.id)? {
            let c = &mut out.findings;
            match f.state {
                FindingState::Open => {
                    c.open += 1;
                    c.unhandled += 1;
                }
                FindingState::Accepted => {
                    c.accepted += 1;
                    let fixed = match &f.fix_task {
                        Some(t) => work::task(b, view, t)?.is_some_and(|t| t.state == TaskState::Delivered),
                        None => false,
                    };
                    if !fixed {
                        c.unhandled += 1;
                    }
                }
                FindingState::Rejected => c.rejected += 1,
                FindingState::Deferred => c.deferred += 1,
            }
        }
    }
    Ok(out)
}

fn view_of<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, request: MergeRequest) -> Result<MergeView, Fault> {
    let merge = b.merge_of(view, &request.id)?;
    let result = b.result(view, &request.id, &request.machine)?;
    Ok(MergeView { shown: shown(&request, merge.as_ref(), result.as_ref()), shows: shows(b, view, &request)?, request, merge, result })
}

/// R9 one merge request, with its place in the order, its result and what it shows: the
/// user; the project's manager; the intent's teamlead and workers.
pub fn show<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, id: &MergeRequestId) -> Result<MergeView, Error> {
    let p = c.principal(view)?;
    let request = found("merge request", id, b.request(view, id)?)?;
    let intent = intent_of(b, view, &request.intent)?;
    authorize(&p, Action::ReadMerges, &Target::intent(&intent.project, &intent.id))?;
    Ok(view_of(b, view, request)?)
}

/// R9 an intent's merge requests, together, in the order they were made.
pub fn of_intent<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, intent: &IntentId) -> Result<Vec<MergeView>, Error> {
    let p = c.principal(view)?;
    let i = intent_of(b, view, intent)?;
    authorize(&p, Action::ReadMerges, &Target::intent(&i.project, intent))?;
    b.requests_of(view, intent)?.into_iter().map(|r| Ok(view_of(b, view, r)?)).collect()
}

/// R9 the queue of a whole project, across its repositories and intents (each entry carries
/// its repository): the user; the project's manager. By intent rank, then as made.
pub fn queue<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId) -> Result<Vec<MergeView>, Error> {
    let p = c.principal(view)?;
    authorize(&p, Action::ReadMerges, &Target::project(project))?;
    let mut out = Vec::new();
    for intent in work::intents_of(b, view, project)? {
        for r in b.requests_of(view, &intent.id)? {
            out.push(view_of(b, view, r)?);
        }
    }
    Ok(out)
}

/// Whether an intent has a merge request with no result and not withdrawn, as synced here
/// (`team finish`, README 5.2 condition 5).
pub fn unsettled<B: MergesStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<bool, Fault> {
    for r in b.requests_of(view, intent)? {
        if r.state == RequestState::Requested && b.result(view, &r.id, &r.machine)?.is_none() {
            return Ok(true);
        }
    }
    Ok(false)
}
