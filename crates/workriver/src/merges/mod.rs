//! `merges` (code.md 4.3): merge requests and their results (README 5.6).
//!
//! It owns `merge_request` and `merge_result`: the team merges, so the team's teamlead
//! records. Its commands are permissions.md T12, T13 and T13a; its read is R9, with what
//! a request shows. There is no queue, no turn and no sending back: the manager answers a
//! request in the intent's channel. Whether a commit was reviewed is shown, never enforced.

mod posts;
pub(crate) mod store;

pub use posts::{ChatPosts, FoundMerged};
pub use store::{MergeRequest, MergeResult, Outcome, RequestState, Way};

use store::{Own, Port};
use std::collections::HashMap;

use workriver_unit::{Backend, Fault};

use crate::access::chat::{self, Place, Poster};
use crate::access::{Action, Caller, Error, Row, Target, Why, authorize};
use crate::ids::{IntentId, LineId, MachineId, MergeRequestId, MessageId, ProjectId, TaskId};
use crate::projects::{self, Here, MergeYes, Model, ProjectsStore};
use crate::work::{self, FindingState, GateResult, Intent, Line, LineState, WorkStore};

/// `merges`' storage port, as a bound: every backend that implements the port has it. Its
/// methods are not reachable through it (code.md 4.5 item 2): each takes a witness whose
/// constructor is visible only inside `merges`, so neither a sibling module nor another crate
/// can make one.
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
/// author's chat scope as `access` builds it). [`ChatPosts`] writes them through the chat
/// crate. Each
/// returns the message's id and what its delivery row, written in the same unit, asks after
/// the commit. A post chat refuses refuses the command.
pub trait Posts<B: Backend>: Send + Sync {
    /// A request, to the manager; it shows the request.
    fn requested(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, request: &MergeRequest) -> Result<MessageId, Error>;
    /// A result, to the manager; it shows the result, which the request's id keys.
    fn result(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, request: &MergeRequest, result: &MergeResult) -> Result<MessageId, Error>;
    /// X26, to the user, who alone it is for: no agent is prompted. Once for each line and commit,
    /// by its draft; none when it was said before.
    fn found_merged(&self, unit: &mut B::Unit<'_>, by: &Poster, channel: &Place, line: &LineId, found: &FoundMerged) -> Result<Option<MessageId>, Error>;
}

/// `merges` over one backend, with where it runs and what it posts through.
pub struct Merges<'a, B: Backend> {
    pub b: &'a B,
    pub here: &'a Here,
    pub posts: &'a dyn Posts<B>,
}

/// Who a command's posts are by: built with the rest, but
/// answered for only when the command posts, so one that posts nothing needs no chat scope.
type Author = Result<Poster, Error>;

fn author(p: &crate::access::Principal<'_>) -> Result<Author, Error> {
    Ok(chat::scope(p).map(|scope| Poster { scope }))
}

fn found<T>(what: &str, id: &impl std::fmt::Display, t: Option<T>) -> Result<T, Error> {
    t.ok_or_else(|| Error::Missing(Why::new("not_found", format!("{what} {id}")).with("what", &what).with("id", &id)))
}

fn nonempty(what: &str, s: &str) -> Result<(), Error> {
    if workriver_chat::shows_nothing(s) { Err(Error::Invalid(Why::new("empty", format!("{what} is empty")).with("what", &what))) } else { Ok(()) }
}

fn intent_of<B: WorkStore>(b: &B, view: &B::View<'_>, id: &IntentId) -> Result<Intent, Error> {
    found("intent", id, work::intent(b, view, id)?)
}

impl<B: MergesStore + WorkStore + ProjectsStore> Merges<'_, B> {
    /// A team's write of one request: binds, resolves, authorizes, checks that the caller's
    /// agent row is on this machine. `f` gets the author's scope: the principal
    /// stays in its view.
    fn team_side<T: serde::Serialize>(&self, c: &Caller<'_, B>, id: &MergeRequestId, action: Action, f: impl Fn(&mut B::Unit<'_>, Author, &Row, Intent, MergeRequest) -> Result<T, Error>) -> Result<T, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let request = found("merge request", id, self.b.request(O, view, id)?)?;
            let intent = intent_of(self.b, view, &request.intent)?;
            let row = authorize(&p, action, &Target::intent(&intent.project, &intent.id))?;
            work::require_on_machine(&p, intent.target_machine()?, row)?;
            let by = author(&p)?;
            f(unit, by, row, intent, request)
        })
    }

    /// T12 `merge request`: the teamlead; the team working; the line closed (so it has a
    /// handoff); never a spike (its line's branch or the one named); the user's yes where
    /// [`Merges::agreed`] asks for it; the branch the line's own.
    /// Names one exact candidate commit; a line that moved is a new request. Posts it to the
    /// manager in the intent's channel. Returns the request.
    pub fn request(&self, c: &Caller<'_, B>, line: &LineId, branch: &str, head_sha: &str) -> Result<MergeRequestId, Error> {
        c.write(self.b, |unit| {
            let view = B::view(unit);
            let p = c.principal(view)?;
            let l = found("line", line, work::line(self.b, view, line)?)?;
            let intent = intent_of(self.b, view, &l.intent)?;
            let row = authorize(&p, Action::MergeRequest, &Target::intent(&intent.project, &intent.id))?;
            work::require_on_machine(&p, intent.target_machine()?, row)?;
            work::require_working(self.b, view, intent.target_machine()?, row, &intent.id)?;
            let by = author(&p)?;
            if l.state != LineState::Closed {
                return Err(Error::Invalid(format!("{row}: line {} is {:?}, not closed", l.no, l.state).into()));
            }
            nonempty("the branch", branch)?;
            work::require_commit("the candidate commit", head_sha)?;
            // A spike is an experiment: never merged, by its line's branch or the one named.
            if let Some(spike) = [l.branch.as_str(), branch].into_iter().find(|b| work::is_spike(b)) {
                return Err(Error::Invalid(format!("{row}: {spike} is a spike's branch; a spike is never merged").into()));
            }
            self.agreed(view, row, &l, &intent, head_sha)?;
            if branch != l.branch {
                return Err(Error::Invalid(format!("{row}: {branch} is not the branch of line {}, which is {}", l.no, l.branch).into()));
            }
            let request = MergeRequest {
                id: MergeRequestId::new(),
                line: line.clone(),
                intent: intent.id.clone(),
                project: intent.project.clone(),
                repository: l.repository,
                branch: branch.to_string(),
                head_sha: head_sha.to_string(),
                state: RequestState::Requested,
            };
            self.b.insert_request(O, unit, &request)?;
            self.posts.requested(unit, &by?, &work::channel(&intent), &request)?;
            Ok(request.id)
        })
    }

    /// T12: whether the user stands in the way of merging `commit` of `line`. The line's gate for
    /// that commit says it; only without one does the project say whether a yes is needed.
    fn agreed(&self, view: &B::View<'_>, row: &Row, line: &Line, intent: &Intent, commit: &str) -> Result<(), Error> {
        let gates = work::merge_gates(self.b, view, &line.id)?;
        let no = line.no;
        let why = match work::asked_to_merge(&gates, commit).map(|g| (&g.id, g.result)) {
            Some((_, Some(GateResult::Done))) => return Ok(()),
            Some((gate, None)) => format!("gate {gate} asks about {commit} and has no answer yet: workriver task show {gate}. Request the merge only after a yes"),
            Some((gate, Some(_))) => format!("the user said no to merging {commit} on line {no}, in gate {gate}: workriver task show {gate}. Do what the note asks; only if the merge is still wanted, ask with a new merge gate: workriver guide merge"),
            None if found("project", &intent.project, projects::project(self.b, view, &intent.project)?)?.merge_yes == MergeYes::None => return Ok(()),
            None => match gates.iter().rfind(|g| g.result == Some(GateResult::Done)) {
                Some(gate) => format!("the user's yes in gate {} is for another commit of line {no}, not for {commit}. Ask about {commit}: workriver guide merge", gate.id),
                None => format!("this project needs the user's yes, and the user has not been asked about merging {commit} on line {no}. Ask with a merge gate: workriver guide merge. If that guide names none, update workriver on this machine"),
            },
        };
        Err(Error::Invalid(format!("{row}: {why}").into()))
    }

    /// T13 `merge withdraw`: the teamlead; `requested`, with no result.
    pub fn withdraw(&self, c: &Caller<'_, B>, id: &MergeRequestId) -> Result<(), Error> {
        self.team_side(c, id, Action::MergeWithdraw, |unit, _, row, _, mut request| {
            if request.state != RequestState::Requested {
                return Err(Error::Invalid(format!("{row}: merge request {id} is withdrawn").into()));
            }
            if self.b.result(O, B::view(unit), id)?.is_some() {
                return Err(Error::Invalid(format!("{row}: merge request {id} has a result").into()));
            }
            request.state = RequestState::Withdrawn;
            self.b.update_request(O, unit, &request)?;
            Ok(())
        })
    }

    /// T13a `merge done --sha --how`: the teamlead records that the team merged the
    /// request's commit, with the commit that resulted. Keyed by the request: the same result again records nothing more.
    pub fn done(&self, c: &Caller<'_, B>, id: &MergeRequestId, sha: &str, how: Way) -> Result<(), Error> {
        work::require_commit("the resulting commit", sha)?;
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
            if let Some(r) = self.b.result(O, view, id)? {
                return if r.outcome == outcome { Ok(()) } else { Err(Error::Invalid(format!("{row}: merge request {id} has a result already").into())) };
            }
            work::require_working(self.b, view, intent.target_machine()?, row, &intent.id)?;
            if request.state != RequestState::Requested {
                return Err(Error::Invalid(format!("{row}: merge request {id} is withdrawn").into()));
            }
            let result = MergeResult { request: id.clone(), repository: request.repository.clone(), request_sha: request.head_sha.clone(), outcome: outcome.clone() };
            self.b.insert_result(O, unit, &result)?;
            self.posts.result(unit, &by?, &work::channel(&intent), &request, &result)?;
            Ok(())
        })
    }

    /// X26: `machine` found `commit` in the base of `line`: the head of the change the copy holds,
    /// which was found by `branch` and `base`. Tells the user, unless the line is no longer open,
    /// that machine's and so defined; the project needs no yes; the user said yes to this commit
    /// for this base; the line has a request for it that was neither withdrawn nor failed; or it was said before.
    pub fn found_merged(&self, machine: &MachineId, line: &LineId, (branch, base): (&str, &str), commit: &str) -> Result<Option<MessageId>, Error> {
        self.b.write(|unit| {
            let view = B::view(unit);
            let l = found("line", line, work::line(self.b, view, line)?)?;
            let intent = intent_of(self.b, view, &l.intent)?;
            if l.state != LineState::Open || intent.machine.as_ref() != Some(machine) || (l.branch.as_str(), l.base.as_str()) != (branch, base) {
                return Ok(None);
            }
            if found("project", &intent.project, projects::project(self.b, view, &intent.project)?)?.merge_yes == MergeYes::None {
                return Ok(None);
            }
            if work::agreed_to_merge(self.b, view, &l, commit)? {
                return Ok(None);
            }
            let mut requests = self.b.requests(O, view, &intent.id)?;
            requests.retain(|r| r.line == *line && r.head_sha == commit && r.state == RequestState::Requested);
            let ids: Vec<_> = requests.into_iter().map(|r| r.id).collect();
            // One that did not fail has no result yet, or was merged.
            let failed = self.b.results_of(O, view, &ids)?.iter().filter(|r| matches!(r.outcome, Outcome::Failed { .. })).count();
            if failed != ids.len() {
                return Ok(None);
            }
            let machine = found("machine", machine, projects::machine(self.b, view, machine)?)?.name;
            let merged = FoundMerged { line: l.no, branch: l.branch, commit: commit.to_string(), base: l.base, machine };
            self.posts.found_merged(unit, &work::system()?, &work::channel(&intent), line, &merged)
        })
    }
}

// --- reads (R9) ---
//
// A list reads only what it shows: each kind of record once for the whole list (results,
// which lines are here, the reviews of the list's commits, the lines' implementation tasks,
// the lines' finding counts), never per request.

/// What one task of the line was started with and what its harness reported it ran: none
/// for "not reported". Its number names it on the page (`i14#5`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    pub task: TaskId,
    pub no: i64,
    pub kind: work::Kind,
    /// A review's own kind.
    pub subkind: Option<String>,
    pub asked: Option<Model>,
    pub ran_model: Option<String>,
}

/// The findings of the line's reviews and tests, by state. Unhandled: open, and accepted with no
/// delivered task whose cause it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindingCounts {
    pub open: usize,
    pub accepted: usize,
    pub rejected: usize,
    pub deferred: usize,
    pub unhandled: usize,
}

/// What a request shows beside its state (README 5.6, page.md 6.1): nothing of it refuses a
/// request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shows {
    /// The line's implementation tasks, by number, then id.
    pub implementations: Vec<Ran>,
    /// The delivered reviews of this line whose reviewed commit is this request's, and the
    /// tests run on it; none of them a review: "no review of this commit".
    pub reviews: Vec<Ran>,
    pub findings: FindingCounts,
}

/// What a merge gate shows beside what it asks: what would go into what, what a request for its commit
/// shows, and the last yes the user gave on the line before they answered it, which is for another commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// Of the line, which keeps both while it has a merge gate (T2).
    pub branch: String,
    pub base: String,
    /// The repository's name.
    pub repository: String,
    /// The line was dropped: nothing of it will be merged, whatever the answer.
    pub dropped: bool,
    pub shows: Shows,
    pub before: Option<Agreed>,
}

/// A yes of the user's to merging a line's commit: the gate, its number, and the commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agreed {
    pub gate: TaskId,
    pub no: i64,
    pub commit: String,
}

/// A merge request as R9 returns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeView {
    pub request: MergeRequest,
    /// The result the request's teamlead recorded.
    pub result: Option<MergeResult>,
    pub shows: Shows,
}

fn ran(t: &work::Task) -> Ran {
    Ran { task: t.id.clone(), no: t.no, kind: t.kind, subkind: t.subkind.clone(), asked: t.asked.clone(), ran_model: t.ran_model.clone() }
}

/// The views of a list of requests: every other record read once for the list.
fn views<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, list: Vec<MergeRequest>) -> Result<Vec<MergeView>, Fault> {
    if list.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<MergeRequestId> = list.iter().map(|r| r.id.clone()).collect();
    let mut results: HashMap<MergeRequestId, MergeResult> = b.results_of(O, view, &ids)?.into_iter().map(|r| (r.request.clone(), r)).collect();
    let shows = shows(b, view, &list.iter().map(|r| (r.line.clone(), r.head_sha.clone())).collect::<Vec<_>>())?;
    Ok(list.into_iter().zip(shows).map(|(request, shows)| MergeView { result: results.remove(&request.id), shows, request }).collect())
}

/// What each (line, commit) of `of` shows, in their order.
fn shows<B: WorkStore>(b: &B, view: &B::View<'_>, of: &[(LineId, String)]) -> Result<Vec<Shows>, Fault> {
    let mut lines: Vec<LineId> = of.iter().map(|(line, _)| line.clone()).collect();
    lines.sort();
    lines.dedup();
    let mut commits = of.to_vec();
    commits.sort();
    commits.dedup();
    let reviews = work::reviews_of(b, view, &commits)?;
    let implementations = work::implementations_of(b, view, &lines)?;
    let mut counts: HashMap<LineId, FindingCounts> = HashMap::new();
    for (line, state, handled, n) in work::finding_counts(b, view, &lines)? {
        let c = counts.entry(line).or_default();
        let n = usize::try_from(n).unwrap_or(usize::MAX);
        match state {
            FindingState::Open => {
                c.open += n;
                c.unhandled += n;
            }
            FindingState::Accepted | FindingState::Revised => {
                c.accepted += n;
                if !handled {
                    c.unhandled += n;
                }
            }
            // Put off, and what became of it since: it holds no merge.
            FindingState::Done => c.accepted += n,
            FindingState::Rejected | FindingState::Dropped => c.rejected += n,
            FindingState::Deferred | FindingState::Scheduled => c.deferred += n,
        }
    }
    // Each line's implementations and each commit's reviews, indexed once, in their order.
    let mut by_line: HashMap<&LineId, Vec<Ran>> = HashMap::new();
    for t in &implementations {
        by_line.entry(&t.line).or_default().push(ran(t));
    }
    let mut by_commit: HashMap<(&LineId, &str), Vec<Ran>> = HashMap::new();
    for t in &reviews {
        if let Some(sha) = t.reviewed_sha.as_deref() {
            by_commit.entry((&t.line, sha)).or_default().push(ran(t));
        }
    }
    Ok(of
        .iter()
        .map(|(line, commit)| Shows {
            implementations: by_line.get(line).cloned().unwrap_or_default(),
            reviews: by_commit.get(&(line, commit.as_str())).cloned().unwrap_or_default(),
            findings: counts.get(line).copied().unwrap_or_default(),
        })
        .collect())
}

/// R9 what a merge gate shows, for who reads the merge requests of its intent; none for any other task.
pub fn asked<B: WorkStore + ProjectsStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, gate: &work::Task) -> Result<Option<Asked>, Error> {
    let (work::Kind::Gate, Some(commit)) = (gate.kind, &gate.reviewed_sha) else { return Ok(None) };
    let intent = intent_of(b, view, &gate.intent)?;
    authorize(&c.principal(view)?, Action::ReadMerges, &Target::intent(&intent.project, &intent.id))?;
    let line = found("line", &gate.line, work::line(b, view, &gate.line)?)?;
    let repository = found("repository", &line.repository, projects::repository(b, view, &line.repository)?)?.name;
    // An answer's id is made when it is given, so their order is the answers'.
    let given = |g: &work::Task| g.result == Some(GateResult::Done) && gate.answer.as_ref().is_none_or(|own| g.answer.as_ref() < Some(own));
    let before = work::merge_gates(b, view, &gate.line)?.into_iter().filter(given).max_by(|x, y| x.answer.cmp(&y.answer));
    Ok(Some(Asked {
        dropped: line.state == LineState::Dropped,
        branch: line.branch,
        base: line.base,
        repository,
        shows: shows(b, view, &[(gate.line.clone(), commit.clone())])?.remove(0),
        before: before.and_then(|g| Some(Agreed { no: g.no, commit: g.reviewed_sha?, gate: g.id })),
    }))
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

/// R9 an intent's merge requests, together, in the order they were made (by id).
pub fn of_intent<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, intent: &IntentId) -> Result<Vec<MergeView>, Error> {
    let p = c.principal(view)?;
    let i = intent_of(b, view, intent)?;
    authorize(&p, Action::ReadMerges, &Target::intent(&i.project, intent))?;
    Ok(views(b, view, b.requests(O, view, intent)?)?)
}

/// R9 every merge request of a project, by request id. The page's order (page.md 14.1 and
/// 21.2, its intent's rank first) is put by `views`, which reads the intents to name them.
pub fn of_project<B: MergesStore + WorkStore>(b: &B, view: &B::View<'_>, c: &Caller<'_, B>, project: &ProjectId) -> Result<Vec<MergeView>, Error> {
    let p = c.principal(view)?;
    authorize(&p, Action::ReadMerges, &Target::project(project))?;
    Ok(views(b, view, b.project_requests(O, view, project)?)?)
}

/// Whether an intent has a merge request with no result and not withdrawn (`team finish`, README 5.2 condition 5).
pub fn unsettled<B: MergesStore>(b: &B, view: &B::View<'_>, intent: &IntentId) -> Result<bool, Fault> {
    b.unsettled(O, view, intent)
}

/// A request of `line` for `commit`, neither withdrawn nor with a result: no merge gate is made beside
/// it (T5).
pub(crate) fn outstanding<B: MergesStore>(b: &B, view: &B::View<'_>, line: &Line, commit: &str) -> Result<Option<MergeRequestId>, Fault> {
    b.outstanding(O, view, &line.intent, &line.id, commit)
}

/// Calls `f` after every committed change to `merges`' records, outside the unit: `node`
/// connects the reactions and the page service once.
pub fn watch<B: MergesStore>(b: &B, f: Box<dyn Fn() + Send + Sync>) {
    b.watch(O, f)
}
