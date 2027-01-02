//! `merges` through its outward functions over the real SQLite backend: permissions.md T12,
//! T13, T13a and R9, each allowed in its state and refused for other principals,
//! outside its scope and outside its state; who writes what of a merge; what a request
//! shows (README 5.6; README 9.1 item 12).

mod node;

use node::world::*;
use node::*;
use workriver::access::{self, Error, Role};
use workriver::ids::{LineId, MergeRequestId, MessageId, RepositoryId, TaskId};
use workriver::merges::{self, *};
use workriver::projects::{self, MergeYes};
use workriver::work::{self, Delivery, FindingState, GateOption, Kind, LineEdit, NewLine, NewTask, Verdict};
use workriver_unit::Backend;

fn not_allowed<T: std::fmt::Debug>(r: Result<T, Error>) {
    assert!(matches!(r, Err(Error::NotAllowed(_))), "{r:?}");
}

fn invalid<T: std::fmt::Debug>(r: Result<T, Error>, says: &str) {
    match r {
        Err(Error::Invalid(why)) => assert!(why.contains(says), "{why:?} does not say {says:?}"),
        other => panic!("{other:?} is not refused as invalid"),
    }
}

fn shown(w: &World, c: &Calling, id: &MergeRequestId) -> MergeView {
    w.n.b.read(|v| merges::show(w.n.b, v, c, id)).unwrap()
}

/// A project that needs no yes of the user's: the tests of the request itself.
fn world() -> World {
    let w = World::new();
    w.merges_need(MergeYes::None);
    w
}

/// What the request shows.
fn shows(v: MergeView) -> Shows {
    v.shows
}

/// A closed line of the team in `repository`, ready for a request.
fn closed_line(w: &World, t: &Team, repository: &RepositoryId) -> LineId {
    let line = w.line(t, repository);
    let _ = w.work().close_line(&t.tl, &line, "the line's handoff").unwrap();
    line
}

#[test]
fn both_merge_commits_need_full_ids() {
    let w = world();
    let t = w.team("one");
    let line = closed_line(&w, &t, &w.remote);
    let m = w.merges();
    let id = m.request(&t.tl, &line, "feat/x", &sha("candidate")).unwrap();
    for bad in [
        "abc123", "HEAD", &"A".repeat(40), &"z".repeat(40), &format!("{}\n", "a".repeat(40)),
        &"a".repeat(39), &"a".repeat(41), &"a".repeat(63), &"a".repeat(65),
    ] {
        invalid(m.request(&t.tl, &line, "feat/x", bad), "candidate commit must be a full id (40 or 64 lowercase hex digits)");
        invalid(m.done(&t.tl, &id, bad, Way::Other), "resulting commit must be a full id (40 or 64 lowercase hex digits)");
    }
    assert_eq!(w.n.posted("merge_requested").len(), 1);
    assert!(w.n.posted("merge_result").is_empty());
}

#[test]
fn both_merge_commits_take_40_or_64_hex_digits() {
    let w = world();
    let t = w.team("one");
    let line = closed_line(&w, &t, &w.remote);
    for length in [40, 64] {
        let candidate = "ab01".repeat(length / 4);
        let result = "f9".repeat(length / 2);
        let id = w.merges().request(&t.tl, &line, "feat/x", &candidate).unwrap();
        w.merges().done(&t.tl, &id, &result, Way::Other).unwrap();
        let recorded = shown(&w, &w.user, &id).result.unwrap();
        assert_eq!(recorded.request_sha, candidate);
        assert_eq!(recorded.outcome, Outcome::Merged { sha: result, how: Way::Other });
    }
}

#[test]
fn the_whole_path_request_done_and_who_writes_what() {
    let w = world();
    let t = w.team("one");
    let line = closed_line(&w, &t, &w.remote);
    let id = w.merges().request(&t.tl, &line, "feat/x", &sha("aaa111")).unwrap();
    let posted = w.n.posted("merge_requested");
    assert_eq!((posted.len(), posted[0].recipient.as_deref(), posted[0].intent.as_ref()), (1, Some("manager"), Some(&t.intent)));
    let v = shown(&w, &t.tl, &id);
    assert_eq!((v.request.state, v.result), (RequestState::Requested, None));
    // Why it failed has to say something: refused, a real reason can still follow.
    for unseen in ["", " ", "\u{200B}", "\u{200D}\u{1b}"] {
        invalid(w.merges().failed(&t.tl, &id, unseen), "the note is empty");
    }
    // The result is the team's machine's, and prompts the manager.
    let _ = w.merges().done(&t.tl, &id, &sha("bbb222"), Way::MergeCommit).unwrap();
    assert_eq!(w.n.posted("merge_result")[0].recipient.as_deref(), Some("manager"));
    let v = shown(&w, &w.user, &id);
    assert_eq!(v.request.state, RequestState::Requested);
    let r = v.result.unwrap();
    // Both commits: the candidate that was merged and the one that resulted.
    assert_eq!((r.request_sha, &r.outcome, &r.repository), (sha("aaa111"), &Outcome::Merged { sha: sha("bbb222"), how: Way::MergeCommit }, &w.remote));
    // Run again after a crash: recorded once. A different second result: refused.
    let _ = w.merges().done(&t.tl, &id, &sha("bbb222"), Way::MergeCommit).unwrap();
    assert_eq!(w.n.posted("merge_result").len(), 1);
    invalid(w.merges().failed(&t.tl, &id, "it did not"), "has a result");
    invalid(w.merges().withdraw(&t.tl, &id), "has a result");
}

#[test]
fn who_may_do_what_of_a_merge() {
    let w = world();
    let t = w.team("one");
    let line = closed_line(&w, &t, &w.remote);
    let (_, wc) = w.worker(&t, &workriver::projects::Model { harness: "codex".into(), model: None });
    // The request and its result are the teamlead's; never a manager's or the user's.
    not_allowed(w.merges().request(&w.mc, &line, "feat/x", &sha("a1")));
    not_allowed(w.merges().request(&w.user, &line, "feat/x", &sha("a1")));
    not_allowed(w.merges().request(&wc, &line, "feat/x", &sha("a1")));
    let id = w.merges().request(&t.tl, &line, "feat/x", &sha("a1")).unwrap();
    not_allowed(w.merges().done(&w.mc, &id, &sha("b1"), Way::FastForward));
    not_allowed(w.merges().failed(&w.mc, &id, "x"));
    not_allowed(w.merges().withdraw(&w.mc, &id));
    // Another project's manager: outside its scope.
    let other = projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &projects::NewProject { title: "two".into(), manager: model("claude", None), lead: model("codex", None) }).unwrap();
    let om = w.n.put_agent(Role::Manager, &other, None, &w.n.me, &model("claude", None));
    let omc = w.n.caller_of(&om);
    not_allowed(w.n.b.read(|v| merges::show(w.n.b, v, &omc, &id)));
    // A teamlead of another intent may not read it (substitution).
    let u = w.team("two");
    not_allowed(w.n.b.read(|v| merges::show(w.n.b, v, &u.tl, &id)));
    // Nor settle it (T13, T13a: the teamlead of its intent): on one machine, the intent's scope
    // is what keeps two teams apart.
    not_allowed(w.merges().withdraw(&u.tl, &id));
    not_allowed(w.merges().done(&u.tl, &id, &sha("b1"), Way::FastForward));
    not_allowed(w.merges().failed(&u.tl, &id, "x"));
}

#[test]
fn a_request_needs_a_closed_line_and_a_commit() {
    let w = world();
    let t = w.team("one");
    let open = w.line(&t, &w.remote);
    invalid(w.merges().request(&t.tl, &open, "feat/x", &sha("a1")), "not closed");
    let line = closed_line(&w, &t, &w.remote);
    invalid(w.merges().request(&t.tl, &line, "feat/x", " "), "candidate commit is empty");
}

#[test]
fn t12_a_spike_is_never_requested_for_a_merge() {
    let w = world();
    let t = w.team("one");
    let requests = || w.n.raw().query_row("SELECT COUNT(*) FROM merge_request", [], |r| r.get::<_, i64>(0)).unwrap();
    // A spike line, closed: refused whatever branch the request names.
    let spike = w.work().add_line(&t.tl, &t.intent, &new_line(&w.remote, "spike/try")).unwrap();
    let _ = w.work().close_line(&t.tl, &spike, "measured").unwrap();
    invalid(w.merges().request(&t.tl, &spike, "feat/try", &sha("a1")), "spike");
    invalid(w.merges().request(&t.tl, &spike, "spike/try", &sha("a1")), "spike");
    // A line of work, requested under a spike's branch: refused too.
    let line = closed_line(&w, &t, &w.remote);
    invalid(w.merges().request(&t.tl, &line, "spike/x", &sha("a1")), "spike");
    assert_eq!(requests(), 0, "no request is written");
    let _ = w.merges().request(&t.tl, &line, "feat/x", &sha("a1")).unwrap();
    assert_eq!(requests(), 1);
}

#[test]
fn a_withdrawn_request_is_withdrawn_once_and_takes_no_result() {
    let w = world();
    let u = w.team("two");
    let b = w.merges().request(&u.tl, &closed_line(&w, &u, &w.remote), "feat/x", &sha("b1")).unwrap();
    w.merges().withdraw(&u.tl, &b).unwrap();
    assert_eq!(shown(&w, &w.mc, &b).request.state, RequestState::Withdrawn);
    invalid(w.merges().withdraw(&u.tl, &b), "withdrawn");
    invalid(w.merges().done(&u.tl, &b, &sha("x"), Way::Other), "withdrawn");
}

#[test]
fn two_intents_one_merges_first_the_other_takes_it_in_and_requests_again() {
    let w = world();
    let one = w.team("one");
    let two = w.team("two");
    let line_two = closed_line(&w, &two, &w.remote);
    let r1 = w.merges().request(&one.tl, &closed_line(&w, &one, &w.remote), "feat/x", &sha("o1")).unwrap();
    let r2 = w.merges().request(&two.tl, &line_two, "feat/x", &sha("t1")).unwrap();
    let _ = w.merges().done(&one.tl, &r1, &sha("o2"), Way::FastForward).unwrap();
    // The team takes the trunk in on its line and makes a new request for a new commit.
    w.work().reopen_line(&two.tl, &line_two).unwrap();
    let _ = w.work().close_line(&two.tl, &line_two, "rebased").unwrap();
    w.merges().withdraw(&two.tl, &r2).unwrap();
    let r3 = w.merges().request(&two.tl, &line_two, "feat/x", &sha("t2")).unwrap();
    let _ = w.merges().done(&two.tl, &r3, &sha("t3"), Way::MergeCommit).unwrap();
    let all = w.n.b.read(|v| merges::of_intent(w.n.b, v, &two.tl, &two.intent)).unwrap();
    assert_eq!(all.iter().map(|v| (v.request.state, v.result.as_ref().map(|r| r.outcome.clone()))).collect::<Vec<_>>(), vec![
        (RequestState::Withdrawn, None),
        (RequestState::Requested, Some(Outcome::Merged { sha: sha("t3"), how: Way::MergeCommit })),
    ]);
}

#[test]
fn an_intents_requests_in_two_repositories_show_together() {
    let w = world();
    let one = w.team("one");
    // An intent with requests in two repositories; one merged while the other failed.
    let a = w.merges().request(&one.tl, &closed_line(&w, &one, &w.remote), "feat/x", &sha("a1")).unwrap();
    let b = w.merges().request(&one.tl, &closed_line(&w, &one, &w.local_here), "feat/x", &sha("b1")).unwrap();
    let _ = w.merges().done(&one.tl, &a, &sha("a2"), Way::FastForward).unwrap();
    let _ = w.merges().failed(&one.tl, &b, "the tests fail on the trunk").unwrap();
    let together = w.n.b.read(|v| merges::of_intent(w.n.b, v, &w.user, &one.intent)).unwrap();
    assert_eq!(together.iter().map(|v| (v.request.id.clone(), v.request.repository.clone())).collect::<Vec<_>>(), vec![(a, w.remote.clone()), (b, w.local_here.clone())]);
    assert_eq!(together.iter().map(|v| v.result.as_ref().unwrap().outcome.clone()).collect::<Vec<_>>(), vec![
        Outcome::Merged { sha: sha("a2"), how: Way::FastForward },
        Outcome::Failed { note: "the tests fail on the trunk".into() },
    ]);
}

/// Tests that named the commit they ran on stand with its reviews as tests, those that named
/// none do not; what they found counts with the line's findings.
#[test]
fn tests_run_on_a_requests_commit_are_told_from_its_reviews() {
    let w = world();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let (reviewer, rc) = w.worker(&t, &model("codex", None));
    let _ = w.work().close_line(&t.tl, &line, "h").unwrap();
    let id = w.merges().request(&t.tl, &line, "feat/x", &sha("c1")).unwrap();
    w.work().reopen_line(&t.tl, &line).unwrap();
    let mut listed = Vec::new();
    for (kind, on, found, open) in [(Kind::Tests, None, 1, 1), (Kind::Tests, Some("c1"), 1, 2), (Kind::Review, Some("c1"), 1, 3), (Kind::Tests, Some("c1"), 0, 3)] {
        let (agent, by) = if kind == Kind::Tests { (&worker, &wc) } else { (&reviewer, &rc) };
        let task = w.task(&t, kind, Some(&line));
        let _ = w.work().assign(&t.tl, &task, &agent.id).unwrap();
        let _ = w.work().start_task(by, &task).unwrap();
        let findings = (0..found).map(|_| finding(workriver::work::Level::P2, "x")).collect();
        w.work().deliver(by, &task, &Delivery { outputs: vec!["one".into()], findings, reviewed_sha: on.map(sha) }).unwrap();
        if on.is_some() {
            listed.push((task, kind));
        }
        let v = shows(shown(&w, &w.mc, &id));
        assert_eq!(v.reviews.iter().map(|r| (r.task.clone(), r.kind)).collect::<Vec<_>>(), listed);
        assert_eq!((v.findings.open, v.findings.unhandled), (open, open));
    }
}

#[test]
fn a_request_shows_its_reviews_findings_and_models_and_is_never_refused_for_them() {
    let w = world();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let other = w.line(&t, &w.remote);
    let (worker, wc) = w.worker(&t, &model("codex", Some("gpt-5")));
    let (reviewer, rc) = w.worker(&t, &model("codex", Some("gpt-5")));
    let implement = w.delivered(&t, Kind::Implement, Some(&line), &worker.id, &wc, None);
    let _ = w.work().close_line(&t.tl, &line, "h").unwrap();
    // No review of this commit: shown, not refused.
    let id = w.merges().request(&t.tl, &line, "feat/x", &sha("c1")).unwrap();
    let v = shows(shown(&w, &w.mc, &id));
    assert!(v.reviews.is_empty());
    let ran = &v.implementations;
    assert_eq!(ran.len(), 1);
    assert_eq!((ran[0].task.clone(), ran[0].asked.clone(), ran[0].ran_model.clone()), (implement.clone(), Some(model("codex", Some("gpt-5"))), None));
    assert_eq!(ran[0].no, w.n.b.read(|v| Ok::<_, Error>(workriver::work::show_task(w.n.b, v, w.n.others, &w.user, &implement))).unwrap().unwrap().task.no);
    // A review on the implementer's model, of this commit, with a finding; a review of
    // another line with the same commit is not counted.
    w.n.set_runs_model(&reviewer.id, Some("gpt-5-real"));
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { line: Some(line.clone()), reviews: Some(implement), ..w.new_task(&t, Kind::Review, "review") }).unwrap();
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    let _ = w.work().start_task(&rc, &review).unwrap();
    let found = w
        .work()
        .deliver(&rc, &review, &Delivery { outputs: vec!["one".into()], findings: vec![finding(workriver::work::Level::P2, "x")], reviewed_sha: Some(sha("c1")) })
        .unwrap();
    w.delivered(&t, Kind::Review, Some(&other), &reviewer.id, &rc, Some(&sha("c1")));
    let v = shows(shown(&w, &w.mc, &id));
    assert_eq!(v.reviews.iter().map(|r| (r.task.clone(), r.ran_model.clone())).collect::<Vec<_>>(), vec![(review, Some("gpt-5-real".into()))]);
    assert_eq!((v.findings.open, v.findings.unhandled), (1, 1));
    // Accepted with its fix not delivered: still unhandled; once delivered, handled.
    w.work().decide(&t.tl, &found[0], workriver::work::FindingState::Accepted, Some("right")).unwrap();
    w.work().reopen_line(&t.tl, &line).unwrap();
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![found[0].clone()], line: Some(line.clone()), ..w.new_task(&t, Kind::Implement, "fix") }).unwrap();
    let f = shows(shown(&w, &w.mc, &id)).findings;
    assert_eq!((f.accepted, f.unhandled), (1, 1));
    let _ = w.work().assign(&t.tl, &fix, &worker.id).unwrap();
    let _ = w.work().start_task(&wc, &fix).unwrap();
    let _ = w.work().deliver(&wc, &fix, &note("fixed")).unwrap();
    assert_eq!(shows(shown(&w, &w.mc, &id)).findings.unhandled, 0);
}

// --- the fix round: the reviews' findings and README 9.1's new cases ---

#[test]
fn an_accepted_finding_is_handled_when_any_of_its_fixes_is_delivered() {
    // Code review P2 (T5/T11/R9). One to be revised as well: it is accepted with another fix.
    for (decision, note_of_it) in [(FindingState::Accepted, "right"), (FindingState::Revised, "in another way")] {
        let w = world();
        let t = w.team("one");
        let line = w.line(&t, &w.remote);
        let (reviewer, rc) = w.worker(&t, &model("codex", None));
        let review = w.work().add_task(&t.tl, &t.intent, &NewTask { line: Some(line.clone()), ..w.new_task(&t, Kind::Review, "r") }).unwrap();
        let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
        let _ = w.work().start_task(&rc, &review).unwrap();
        let f = w
            .work()
            .deliver(&rc, &review, &Delivery { outputs: vec!["n".into()], findings: vec![finding(workriver::work::Level::P2, "x")], reviewed_sha: Some(sha("c1")) })
            .unwrap();
        w.work().decide(&t.tl, &f[0], decision, Some(note_of_it)).unwrap();
        let first = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], line: Some(line.clone()), ..w.new_task(&t, Kind::Implement, "fix") }).unwrap();
        w.work().drop_task(&t.tl, &first, "not needed").unwrap();
        let second = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], line: Some(line.clone()), ..w.new_task(&t, Kind::Implement, "fix again") }).unwrap();
        // What the user reads in a gate for another commit, before they answer: the findings are the whole line's.
        let gate = w.ask_to_merge(&t, &line, &sha("c2")).unwrap();
        let read = || w.n.b.read(|v| workriver::views::task_alone(w.n.b, v, w.n.others, w.n.chat, &w.user, &gate)).unwrap().0.merge.unwrap().shows;
        let counts = |unhandled| FindingCounts { accepted: 1, unhandled, ..FindingCounts::default() };
        assert_eq!((read().reviews.len(), read().findings), (0, counts(1)), "{decision:?}");
        let _ = w.work().start_task(&t.tl, &second).unwrap();
        let _ = w.work().deliver(&t.tl, &second, &note("fixed")).unwrap();
        assert_eq!(read().findings, counts(0), "{decision:?}");
        let _ = w.work().close_line(&t.tl, &line, "h").unwrap();
        let r = w.merges().request(&t.tl, &line, "feat/x", &sha("c1")).unwrap();
        assert_eq!(shows(shown(&w, &w.mc, &r)).findings, counts(0));
    }
}

// --- fix round 2 ---

/// Requests made straight into the store: `n` of them on one line, for successive commits.
/// The commands would make the same rows one unit each.
fn bulk_requests(w: &World, t: &Team, line: &LineId, n: usize) {
    let conn = w.n.raw();
    conn.execute_batch("BEGIN").unwrap();
    for k in 0..n {
        node::store::merge_request(&conn, MergeRequestId::new().as_str(), line.as_str(), t.intent.as_str(), w.remote.as_str(), &sha(&format!("c{k}")));
    }
    conn.execute_batch("COMMIT").unwrap();
}

#[test]
fn a_requests_summary_is_read_for_its_commit_alone() {
    // Review 2, P2-4: a long line, twenty requests for successive commits.
    let w = world();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let (worker, wc) = w.worker(&t, &model("codex", None));
    for _ in 0..3 {
        w.delivered(&t, Kind::Implement, Some(&line), &worker.id, &wc, None);
    }
    w.delivered(&t, Kind::Review, Some(&line), &worker.id, &wc, Some(&sha("c7")));
    w.delivered(&t, Kind::Review, Some(&line), &worker.id, &wc, Some(&sha("c3")));
    let _ = w.work().close_line(&t.tl, &line, "h").unwrap();
    bulk_requests(&w, &t, &line, 20);
    let requests = w.n.b.read(|v| merges::of_intent(w.n.b, v, &w.mc, &t.intent)).unwrap();
    assert_eq!(requests.len(), 20);
    for v in &requests {
        let s = shows(v.clone());
        let want = usize::from(v.request.head_sha == sha("c7") || v.request.head_sha == sha("c3"));
        assert_eq!(s.reviews.len(), want, "{}", v.request.head_sha);
    }
    // What the line's implementations ran is read whole, on every request of the line.
    for v in &requests {
        assert_eq!(shows(v.clone()).implementations.len(), 3);
    }
}

/// page.md 21.2, the table's merges row (and 21.7's `merges_are_by_rank_then_request` through
/// the route): every request of the project in one order, its intent's rank and then the
/// request's id.
#[test]
fn a_projects_requests_are_by_rank_then_request() {
    let w = world();
    for n in 0..200 {
        w.intent(&format!("empty {n}"));
    }
    assert!(w.n.b.read(|v| merges::of_project(w.n.b, v, &w.mc, &w.project)).unwrap().is_empty());
    let high = w.team("high");
    let low = w.team("low");
    // The low-ranked intent's request is made first.
    let q = w.merges().request(&low.tl, &closed_line(&w, &low, &w.remote), "feat/x", &sha("q1")).unwrap();
    let a = w.merges().request(&high.tl, &closed_line(&w, &high, &w.remote), "feat/x", &sha("a1")).unwrap();
    let b = w.merges().request(&high.tl, &closed_line(&w, &high, &w.remote), "feat/x", &sha("b1")).unwrap();
    let read = w.n.b.read(|v| workriver::views::project_merges(w.n.b, v, &w.mc, &w.project)).unwrap();
    assert_eq!(read.into_iter().map(|m| m.merge.request.id).collect::<Vec<_>>(), vec![a, b, q]);
    // R9: the project's manager and the user; a teamlead is refused.
    not_allowed(w.n.b.read(|v| merges::of_project(w.n.b, v, &high.tl, &w.project)));
    assert!(w.n.b.read(|v| merges::of_project(w.n.b, v, &w.user, &w.project)).is_ok());
}

/// A project's list reads each kind of record once for the whole list (page.md 6.1, the
/// manager's answer of P7's plan: the implementations by one named read over the list's
/// lines; its intents' numbers and titles and its repositories' names likewise): as many
/// statements for requests of five intents, on five lines, as for one.
#[test]
fn a_projects_list_reads_its_lines_together_however_many() {
    let w = world();
    let measure = |w: &World| w.n.b.read(|v| Ok::<_, Error>(statements(v, || drop(workriver::views::project_merges(w.n.b, v, &w.mc, &w.project).unwrap())))).unwrap();
    let one = |w: &World, name: &str| {
        let t = w.team(name);
        let line = w.line(&t, &w.remote);
        let (worker, wc) = w.worker(&t, &model("codex", None));
        w.delivered(&t, Kind::Implement, Some(&line), &worker.id, &wc, None);
        let _ = w.work().close_line(&t.tl, &line, "h").unwrap();
        w.merges().request(&t.tl, &line, "feat/x", &sha(&format!("{name}1"))).unwrap();
    };
    one(&w, "first");
    let alone = measure(&w);
    for name in ["second", "third", "fourth", "fifth"] {
        one(&w, name);
    }
    assert_eq!(measure(&w), alone);
    let read = w.n.b.read(|v| workriver::views::project_merges(w.n.b, v, &w.mc, &w.project)).unwrap();
    assert!(read.iter().all(|m| m.merge.shows.implementations.len() == 1), "each request shows its own line's implementation");
    // Each by its intent's number and title and its repository's name.
    let intents = w.n.b.read(|v| workriver::work::intents_of(w.n.b, v, &w.mc, &w.project, None)).unwrap();
    let repositories = w.n.b.read(|v| projects::repositories(w.n.b, v, &w.mc, &w.project)).unwrap();
    for m in &read {
        let i = intents.iter().find(|i| i.id == m.merge.request.intent).unwrap();
        let r = repositories.iter().find(|r| r.id == m.merge.request.repository).unwrap();
        assert_eq!((m.intent_no, m.intent_title.as_str(), m.repository_name.as_str()), (i.no, i.title.as_str(), r.name.as_str()));
    }
}

/// The table's merges row at equal ranks: by the request's id, whichever intent it is of.
#[test]
fn at_equal_ranks_requests_are_by_their_id() {
    let w = world();
    let x = w.team("x");
    let y = w.team("y");
    w.work().rank_intent(&w.mc, &x.intent, 5).unwrap();
    w.work().rank_intent(&w.mc, &y.intent, 5).unwrap();
    let x1 = w.merges().request(&x.tl, &closed_line(&w, &x, &w.remote), "feat/x", &sha("x1")).unwrap();
    let y1 = w.merges().request(&y.tl, &closed_line(&w, &y, &w.remote), "feat/x", &sha("y1")).unwrap();
    let x2 = w.merges().request(&x.tl, &closed_line(&w, &x, &w.remote), "feat/x", &sha("x2")).unwrap();
    let mut want = vec![x1, y1, x2];
    want.sort();
    let seen = w.n.b.read(|v| workriver::views::project_merges(w.n.b, v, &w.mc, &w.project)).unwrap();
    assert_eq!(seen.into_iter().map(|m| m.merge.request.id).collect::<Vec<_>>(), want);
}

// --- the user's yes ---

/// The whole text of a refusal.
fn why<T: std::fmt::Debug>(r: Result<T, Error>) -> String {
    match r {
        Err(Error::Invalid(why)) => why.text().to_string(),
        other => panic!("{other:?} is not refused as invalid"),
    }
}

fn no_of(w: &World, line: &LineId) -> i64 {
    w.n.b.read(|v| work::show_line(w.n.b, v, &w.user, line)).unwrap().no
}

fn drop_gate(w: &World, t: &Team, gate: &TaskId) {
    w.work().drop_task(&t.tl, gate, "not needed").unwrap();
}

/// T12 where nobody asked the user of `commit`.
fn never_asked(w: &World, line: &LineId, commit: &str) -> String {
    format!("T12: this project needs the user's yes, and the user has not been asked about merging {commit} on line {}. Ask with a merge gate: workriver guide merge. If that guide names none, update workriver on this machine", no_of(w, line))
}

#[test]
fn a_request_without_the_users_yes_says_what_is_there_and_what_to_do() {
    let w = World::new();
    let t = w.team("one");
    let line = closed_line(&w, &t, &w.remote);
    let no = no_of(&w, &line);
    // Two commits that differ in the last digit alone: what is shown of them in short is the same.
    let one = sha("c1");
    let two = format!("{}{}", &one[..one.len() - 1], if one.ends_with('0') { '1' } else { '0' });
    let request = |branch: &str, commit: &str| w.merges().request(&t.tl, &line, branch, commit);
    let asked = |commit: &str| why(request("feat/x", commit));
    assert_eq!(asked(&one), never_asked(&w, &line, &one));
    // No answer yet, whatever the gate waits for: a task under way, one that was dropped, the user.
    let unanswered = |gate: &TaskId| format!("T12: gate {gate} asks about {one} and has no answer yet: workriver task show {gate}. Request the merge only after a yes");
    let review = w.task(&t, Kind::Review, Some(&line));
    let after = NewTask { subkind: Some("merge".into()), commit: Some(one.clone()), after: vec![review.clone()], ..new_task_on(Some(line.clone()), Kind::Gate, "merge it?") };
    let gate = w.work().add_task(&t.tl, &t.intent, &after).unwrap();
    w.pass();
    assert_eq!(asked(&one), unanswered(&gate));
    drop_gate(&w, &t, &review);
    w.pass();
    assert_eq!(asked(&one), unanswered(&gate));
    // A dropped gate is as none.
    drop_gate(&w, &t, &gate);
    assert_eq!(asked(&one), never_asked(&w, &line, &one));
    let first = w.ask_to_merge(&t, &line, &one).unwrap();
    w.pass();
    assert_eq!(asked(&one), unanswered(&first));
    w.answer(&first, Verdict::Problem("name it better".into()));
    assert_eq!(asked(&one), format!("T12: the user said no to merging {one} on line {no}, in gate {first}: workriver task show {first}. Do what the note asks; only if the merge is still wanted, ask with a new merge gate: workriver guide merge"));
    // The no holds until a yes to a new gate: it is not dropped with its gate.
    invalid(w.work().drop_task(&t.tl, &first, "not needed"), "is Answered; only work not done yet is dropped");
    let second = w.ask_to_merge(&t, &line, &one).unwrap();
    assert_eq!(asked(&one), unanswered(&second));
    w.answer(&second, Verdict::Done(None));
    assert_eq!(asked(&two), format!("T12: the user's yes in gate {second} is for another commit of line {no}, not for {two}. Ask about {two}: workriver guide merge"));
    assert_eq!(why(request("feat/y", &one)), format!("T12: feat/y is not the branch of line {no}, which is feat/x"));
    assert!(w.n.posted("merge_requested").is_empty());
    let other = w.ask_to_merge(&t, &line, &two).unwrap();
    assert_eq!(asked(&two), format!("T12: gate {other} asks about {two} and has no answer yet: workriver task show {other}. Request the merge only after a yes"));
    // The yes is for that commit, also after a try that failed.
    for _ in 0..2 {
        let id = request("feat/x", &one).unwrap();
        w.merges().failed(&t.tl, &id, "the target moved").unwrap();
    }
}

/// What the table says of a line and a commit: whether a request is taken and whether another gate
/// is made, under each state of the switch and turned to it with the gate already there.
#[test]
fn the_switch_decides_only_where_the_line_has_no_gate_for_the_commit() {
    use MergeYes::{None as Off, User as On};
    for (before, now) in [(On, On), (Off, Off), (On, Off), (Off, On)] {
        let w = World::new();
        let t = w.team("one");
        w.merges_need(before);
        let free = now == Off;
        let states: [(&str, &[&str], bool, bool); 7] = [
            ("none", &[], free, true),
            ("to do", &["ask"], false, false),
            ("waiting", &["ask", "wait"], false, false),
            ("a no", &["ask", "no"], false, true),
            ("a yes", &["ask", "yes"], true, false),
            ("dropped", &["ask", "wait", "drop"], free, true),
            ("dropped after a no", &["ask", "no", "ask", "drop"], false, true),
        ];
        // Two lines of each: a request taken would stand in a gate's way, and a gate in a request's.
        let mut made = Vec::new();
        for (name, steps, taken, another) in states {
            let lines = [0, 1].map(|_| closed_line(&w, &t, &w.remote));
            for line in &lines {
                let mut gate = None;
                for step in steps {
                    match *step {
                        "ask" => gate = Some(w.ask_to_merge(&t, line, &sha(name)).unwrap()),
                        "wait" => w.pass(),
                        "no" => w.answer(gate.as_ref().unwrap(), Verdict::Problem("not yet".into())),
                        "yes" => w.answer(gate.as_ref().unwrap(), Verdict::Done(None)),
                        _ => drop_gate(&w, &t, gate.as_ref().unwrap()),
                    }
                }
            }
            made.push((name, lines, taken, another));
        }
        w.merges_need(now);
        for (name, [one, two], taken, another) in made {
            let request = w.merges().request(&t.tl, &one, "feat/x", &sha(name));
            assert_eq!(request.is_ok(), taken, "{before:?} then {now:?}, {name}: {request:?}");
            let gate = w.ask_to_merge(&t, &two, &sha(name));
            assert_eq!(gate.is_ok(), another, "{before:?} then {now:?}, {name}: {gate:?}");
        }
    }
}

/// An answer is for one line, and only a merge gate asks for it.
#[test]
fn a_yes_on_another_line_or_in_another_gate_does_not_count() {
    let w = World::new();
    let t = w.team("one");
    let (one, two) = (closed_line(&w, &t, &w.remote), closed_line(&w, &t, &w.remote));
    let c = sha("c1");
    let gate = w.ask_to_merge(&t, &one, &c).unwrap();
    w.answer(&gate, Verdict::Done(None));
    for kind in ["test", "decide", "deploy"] {
        let gate = w.work().add_task(&t.tl, &t.intent, &NewTask { subkind: Some(kind.into()), text: format!("merge {c}?"), ..new_task_on(Some(two.clone()), Kind::Gate, "merge it?") }).unwrap();
        w.answer(&gate, Verdict::Done(Some("yes, merge it".into())));
    }
    assert_eq!(why(w.merges().request(&t.tl, &two, "feat/x", &c)), never_asked(&w, &two, &c));
    // Switched off, a no on one line says nothing of another.
    let said_no = w.ask_to_merge(&t, &one, &sha("c2")).unwrap();
    w.answer(&said_no, Verdict::Problem("no".into()));
    w.merges_need(MergeYes::None);
    w.merges().request(&t.tl, &two, "feat/x", &sha("c2")).unwrap();
}

/// A request already made goes on when the switch is turned on, and so does one of a line opened again;
/// a line that is over takes no new one.
#[test]
fn what_was_requested_goes_on_and_a_dropped_line_takes_nothing() {
    let w = world();
    let t = w.team("one");
    let (one, two) = (closed_line(&w, &t, &w.remote), closed_line(&w, &t, &w.remote));
    let done = w.merges().request(&t.tl, &one, "feat/x", &sha("c1")).unwrap();
    let withdrawn = w.merges().request(&t.tl, &two, "feat/x", &sha("c1")).unwrap();
    w.merges_need(MergeYes::User);
    assert_eq!(why(w.merges().request(&t.tl, &one, "feat/x", &sha("c1"))), never_asked(&w, &one, &sha("c1")));
    // While it goes on the user is not asked about its commit, with the switch on as with it off.
    assert_eq!(why(w.ask_to_merge(&t, &one, &sha("c1"))), format!("T5: merge request {done} for {} on line {} has no result. Withdraw it before you ask: workriver merge withdraw {done}", sha("c1"), no_of(&w, &one)));
    w.work().reopen_line(&t.tl, &one).unwrap();
    w.merges().done(&t.tl, &done, &sha("m1"), Way::MergeCommit).unwrap();
    let again = w.ask_to_merge(&t, &one, &sha("c1")).unwrap();
    drop_gate(&w, &t, &again);
    w.merges().withdraw(&t.tl, &withdrawn).unwrap();
    // Dropped while its gate waits: the yes that follows opens nothing.
    let gate = w.ask_to_merge(&t, &one, &sha("c2")).unwrap();
    w.pass();
    w.work().drop_line(&t.tl, &one, "another way").unwrap();
    w.answer(&gate, Verdict::Done(None));
    let no = no_of(&w, &one);
    assert_eq!(why(w.merges().request(&t.tl, &one, "feat/x", &sha("c2"))), format!("T12: line {no} is Dropped, not closed"));
    assert_eq!(why(w.ask_to_merge(&t, &one, &sha("c3"))), format!("T5: line {no} is dropped: no merge of it can be requested any more"));
}

/// Dropping a line stops what is not requested yet, and no request already made. What is said of it with an answer
/// is true of each of its gates: of the last one, and of the one whose own request goes on to its result.
#[test]
fn a_dropped_line_s_earlier_request_goes_on() {
    let w = World::new();
    let t = w.team("one");
    let line = closed_line(&w, &t, &w.remote);
    let yes = w.ask_to_merge(&t, &line, &sha("c1")).unwrap();
    w.answer(&yes, Verdict::Done(None));
    let first = w.merges().request(&t.tl, &line, "feat/x", &sha("c1")).unwrap();
    w.work().reopen_line(&t.tl, &line).unwrap();
    let second = w.ask_to_merge(&t, &line, &sha("c2")).unwrap();
    w.pass();
    w.work().drop_line(&t.tl, &line, "another way").unwrap();
    w.answer(&second, Verdict::Done(None));
    for gate in [&yes, &second] {
        let told = w.n.b.read(|v| workriver::views::task_alone(w.n.b, v, w.n.others, w.n.chat, &w.user, gate)).unwrap().0.told;
        let told: Vec<String> = told.into_values().filter_map(|t| t.2).collect();
        assert!(matches!(&told[..], [said] if said.contains(" The line is dropped: no merge of it can be requested any more.\n")), "{told:?}");
    }
    assert!(why(w.merges().request(&t.tl, &line, "feat/x", &sha("c2"))).contains("is Dropped, not closed"));
    w.merges().done(&t.tl, &first, &sha("m1"), Way::MergeCommit).unwrap();
    assert!(shown(&w, &w.user, &first).result.is_some());
}

#[test]
fn t5_a_merge_gate_that_cannot_be_asked_is_refused_and_says_why() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let no = no_of(&w, &line);
    let c = sha("c1");
    let ask = |new: NewTask| w.work().add_task(&t.tl, &t.intent, &new);
    let merge = |commit: Option<&str>| NewTask { subkind: Some("merge".into()), commit: commit.map(Into::into), ..new_task_on(Some(line.clone()), Kind::Gate, "merge it?") };
    assert_eq!(why(ask(merge(None))), "T5: a merge gate names the commit it asks about: --commit SHA, the full id");
    for bad in ["abc123", "HEAD", "feat/x", &"A".repeat(40), &"a".repeat(41), &format!("{}\n", "a".repeat(40))] {
        assert_eq!(why(ask(merge(Some(bad)))), "the commit to merge must be a full id (40 or 64 lowercase hex digits)", "{bad}");
    }
    for (kind, subkind) in [(Kind::Gate, Some("test")), (Kind::Gate, Some("decide")), (Kind::Gate, Some("deploy")), (Kind::Review, None), (Kind::Implement, None)] {
        let new = NewTask { commit: Some(c.clone()), subkind: subkind.map(Into::into), ..new_task_on(Some(line.clone()), kind, "x") };
        assert_eq!(why(ask(new)), "T5: only a merge gate takes --commit", "{kind:?} {subkind:?}");
    }
    let choice = |id: &str| GateOption { id: id.into(), label: id.into(), needs_note: false };
    invalid(ask(NewTask { options: vec![choice("yes"), choice("no")], ..merge(Some(&c)) }), "options are for a decide gate");
    let spike = w.work().add_line(&t.tl, &t.intent, &new_line(&w.remote, "spike/try")).unwrap();
    assert_eq!(why(w.ask_to_merge(&t, &spike, &c)), "T5: spike/try is a spike's branch; a spike is never merged");
    let held = w.task(&t, Kind::Implement, Some(&line));
    assert_eq!(why(ask(NewTask { line: None, blocks: Some(held), ..merge(Some(&c)) })), "T5a: a merge gate is not put before a task: give it --line");
    // One question at a time of one commit, and none after a yes.
    let gate = w.ask_to_merge(&t, &line, &c).unwrap();
    for _ in 0..2 {
        assert_eq!(why(w.ask_to_merge(&t, &line, &c)), format!("T5: gate {gate} already asks about {c} on line {no}: workriver task show {gate}. To ask in another way, drop it first"));
        w.pass();
    }
    w.ask_to_merge(&t, &line, &sha("c2")).unwrap();
    w.answer(&gate, Verdict::Done(None));
    let said_yes = format!("T5: the user already said yes to merging {c} on line {no}, in gate {gate}. Request the merge, unless a request for it is open already");
    assert_eq!(why(w.ask_to_merge(&t, &line, &c)), said_yes);
    let _ = w.work().close_line(&t.tl, &line, "the line's handoff").unwrap();
    w.merges().request(&t.tl, &line, "feat/x", &c).unwrap();
    assert_eq!(why(w.ask_to_merge(&t, &line, &c)), said_yes);
}

/// A no never stands beside a live request, whichever of the two was written first.
#[test]
fn a_merge_gate_and_a_request_for_one_commit_are_never_both_open() {
    let w = world();
    let t = w.team("one");
    let line = closed_line(&w, &t, &w.remote);
    let no = no_of(&w, &line);
    let c = sha("c1");
    let request = || w.merges().request(&t.tl, &line, "feat/x", &c);
    let open = |id: &MergeRequestId| assert_eq!(why(w.ask_to_merge(&t, &line, &c)), format!("T5: merge request {id} for {c} on line {no} has no result. Withdraw it before you ask: workriver merge withdraw {id}"));
    // The request first: an older one too, when a later one is over.
    let (older, later) = (request().unwrap(), request().unwrap());
    w.merges().withdraw(&t.tl, &later).unwrap();
    open(&older);
    w.ask_to_merge(&t, &line, &sha("c2")).unwrap();
    w.merges().failed(&t.tl, &older, "the target moved").unwrap();
    // The gate first.
    let gate = w.ask_to_merge(&t, &line, &c).unwrap();
    assert!(why(request()).contains("has no answer yet"));
    drop_gate(&w, &t, &gate);
    let withdrawn = request().unwrap();
    open(&withdrawn);
    w.merges().withdraw(&t.tl, &withdrawn).unwrap();
    w.ask_to_merge(&t, &line, &c).unwrap();
}

#[test]
fn only_the_teamlead_makes_a_merge_gate() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let u = w.team("two");
    let merge = NewTask { subkind: Some("merge".into()), commit: Some(sha("c1")), ..new_task_on(Some(line.clone()), Kind::Gate, "merge it?") };
    for c in [&wc, &w.mc, &w.user, &u.tl] {
        not_allowed(w.work().add_task(c, &t.intent, &merge));
    }
    // What a worker may put before its own task is not one.
    let task = w.task(&t, Kind::Implement, Some(&line));
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    let before = NewTask { line: None, blocks: Some(task), ..merge };
    assert_eq!(why(w.work().add_task(&wc, &t.intent, &before)), "T5a: a merge gate is not put before a task: give it --line");
}

/// A merge gate shows what a request for its commit shows, and the last yes the line had before it: that of
/// another commit, never one that came after it, nor one that was no yes.
#[test]
fn a_merge_gate_shows_what_a_request_for_its_commit_does_and_the_yes_before_it() {
    let w = world();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let (worker, wc) = w.worker(&t, &model("codex", Some("m1")));
    let build = w.delivered(&t, Kind::Implement, Some(&line), &worker.id, &wc, None);
    let (one, two, three) = (sha("c1"), sha("c2"), sha("c3"));
    let review = w.delivered(&t, Kind::Review, Some(&line), &worker.id, &wc, Some(&one));
    let asked = |c: &Calling, gate: &TaskId| w.n.b.read(|v| workriver::views::task_alone(w.n.b, v, w.n.others, w.n.chat, c, gate)).unwrap().0.merge;
    assert_eq!(asked(&w.user, &build), None, "no merge gate");
    let first = w.ask_to_merge(&t, &line, &one).unwrap();
    let a = asked(&w.user, &first).unwrap();
    assert_eq!((a.shows.implementations.iter().map(|r| &r.task).collect::<Vec<_>>(), a.shows.reviews.iter().map(|r| &r.task).collect::<Vec<_>>(), a.before), (vec![&build], vec![&review], None));
    w.answer(&first, Verdict::Done(None));
    // A no to another commit is no yes; the yes is still the one before.
    let no = w.ask_to_merge(&t, &line, &two).unwrap();
    w.answer(&no, Verdict::Problem("not yet".into()));
    let second = w.ask_to_merge(&t, &line, &three).unwrap();
    let before = Some(Agreed { gate: first.clone(), no: w.n.b.read(|v| work::show_task(w.n.b, v, w.n.others, &w.user, &first)).unwrap().task.no, commit: one.clone() });
    for (gate, before) in [(&first, None), (&no, before.clone()), (&second, before)] {
        for who in [&w.user, &w.mc, &t.tl, &wc] {
            let a = asked(who, gate).unwrap();
            assert_eq!(a.before, before);
            assert_eq!(a.shows.reviews.len(), usize::from(*gate == first), "the reviews of its own commit");
        }
    }
    let _ = w.work().close_line(&t.tl, &line, "the handoff").unwrap();
    let request = w.merges().request(&t.tl, &line, "feat/x", &one).unwrap();
    assert_eq!(asked(&w.user, &first).unwrap().shows, shows(shown(&w, &w.user, &request)));
}

/// The yes before a gate is the last one the user gave before they answered it, or up to now while it has no
/// answer, whichever gate was made first, and whatever the answers' ids are: one is made before its answer is
/// recorded, and a clock can step back.
#[test]
fn the_yes_before_a_gate_goes_by_when_it_was_given() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let [one, two, open] = ["c1", "c2", "c3"].map(|c| w.ask_to_merge(&t, &line, &sha(c)).unwrap());
    let before = |gate: &TaskId| w.n.b.read(|v| workriver::views::task_alone(w.n.b, v, w.n.others, w.n.chat, &w.user, gate)).unwrap().0.merge.unwrap().before.map(|b| b.gate);
    w.answer(&two, Verdict::Done(None));
    assert_eq!([&one, &two, &open].map(before), [Some(two.clone()), None, Some(two.clone())]);
    w.answer(&one, Verdict::Done(None));
    assert_eq!([&one, &two, &open].map(before), [Some(two.clone()), None, Some(one.clone())]);
    let last = "ffffffff-ffff-7fff-bfff-ffffffffffff";
    for sql in ["UPDATE gate_answer SET id = ?1 WHERE id = (SELECT answer_id FROM task WHERE id = ?2)", "UPDATE task SET answer_id = ?1 WHERE id = ?2"] {
        assert_eq!(w.n.raw().execute(sql, [last, two.as_str()]).unwrap(), 1);
    }
    assert_eq!([&one, &two, &open].map(before), [Some(two.clone()), None, Some(one.clone())], "the first answer has the last id");
    w.answer(&open, Verdict::Problem("no".into()));
    assert_eq!([&one, &two, &open].map(before), [Some(two), None, Some(one)]);
}

/// The teamlead is told that no yes is needed only while the gate can still be dropped for it.
#[test]
fn that_no_yes_is_needed_is_said_only_while_the_gate_has_no_answer() {
    let w = world();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let hint = |gate: &TaskId| w.n.b.read(|v| work::yes_not_needed(w.n.b, v, &t.tl, &work::show_task(w.n.b, v, w.n.others, &t.tl, gate)?.task)).unwrap();
    for (commit, verdict) in [("c1", Some(Verdict::Problem("no".into()))), ("c2", Some(Verdict::Done(None))), ("c3", None)] {
        let gate = w.ask_to_merge(&t, &line, &sha(commit)).unwrap();
        assert!(hint(&gate), "to do");
        w.pass();
        assert!(hint(&gate), "it waits");
        match &verdict {
            Some(v) => w.answer(&gate, v.clone()),
            None => drop_gate(&w, &t, &gate),
        }
        assert!(!hint(&gate), "{verdict:?}");
    }
}

/// What the user says yes to is in the gate's own read: the line's branch and base as they stood when it
/// was made, for from then on they stay, and the repository by its name.
#[test]
fn a_merge_gate_says_by_itself_what_goes_into_what() {
    let w = World::new();
    let t = w.team("one");
    let edited = |repository: &RepositoryId| {
        let line = w.work().add_line(&t.tl, &t.intent, &NewLine { base: "staging".into(), ..new_line(repository, "feat/old") }).unwrap();
        w.work().edit_line(&t.tl, &line, &LineEdit { branch: Some("feat/x".into()), base: Some("main".into()), ..LineEdit::default() }).unwrap();
        line
    };
    for (repository, name) in [(&w.remote, "app"), (&w.local_here, "tools")] {
        let gate = w.ask_to_merge(&t, &edited(repository), &sha("c1")).unwrap();
        for c in [&w.user, &w.mc, &t.tl] {
            let a = w.n.b.read(|v| workriver::views::task_alone(w.n.b, v, w.n.others, w.n.chat, c, &gate)).unwrap().0.merge.unwrap();
            assert_eq!((a.branch.as_str(), a.base.as_str(), a.repository.as_str()), ("feat/x", "main", name));
        }
    }
}

/// The yes is for what the user was shown: the line's branch and base stay while it has a merge gate.
#[test]
fn t2_a_line_with_a_merge_gate_keeps_its_branch_and_base() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, &w.remote);
    let no = no_of(&w, &line);
    let edit = |e: LineEdit| w.work().edit_line(&t.tl, &line, &e);
    let branch = |b: &str| LineEdit { branch: Some(b.into()), ..LineEdit::default() };
    let base = |b: &str| LineEdit { base: Some(b.into()), ..LineEdit::default() };
    let kept = |gate: &TaskId| {
        for e in [branch("feat/y"), base("release"), LineEdit { title: Some("another".into()), ..base("release") }] {
            assert_eq!(why(edit(e)), format!("T2: line {no} has merge gate {gate}, so its branch and base stay as the user was shown them. For another target make a new line; a gate without an answer can be dropped"));
        }
        edit(LineEdit { title: Some("a better title".into()), worktree: Some("/srv/w".into()), ..base("main") }).unwrap();
        edit(branch("feat/x")).unwrap();
        let l = w.n.b.read(|v| work::show_line(w.n.b, v, &w.user, &line)).unwrap();
        assert_eq!((l.title.as_str(), l.branch.as_str(), l.base.as_str()), ("a better title", "feat/x", "main"));
    };
    let gate = w.ask_to_merge(&t, &line, &sha("c1")).unwrap();
    kept(&gate);
    w.pass();
    kept(&gate);
    drop_gate(&w, &t, &gate);
    edit(base("release")).unwrap();
    edit(base("main")).unwrap();
    let gate = w.ask_to_merge(&t, &line, &sha("c1")).unwrap();
    w.answer(&gate, Verdict::Done(None));
    kept(&gate);
    let _ = w.work().close_line(&t.tl, &line, "the line's handoff").unwrap();
    kept(&gate);
    w.work().reopen_line(&t.tl, &line).unwrap();
    kept(&gate);
}

/// README 5.6, in any order: what a team and the user do to two lines and two commits, at random, against
/// what the table says of each step. A request is taken, a gate made, and a branch or base changed exactly
/// when it says so; after every step no open request stands beside a gate with no answer or a no.
#[test]
fn no_order_of_steps_takes_a_request_the_user_did_not_agree_to() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Gate { Open, No, Yes, Dropped }
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Request { Open, Over }
    // A generator of its own, so that a walk that fails is walked again as it was.
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut pick = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % n as u64).unwrap()
    };
    let (mut taken, mut refused, mut asked, mut unasked) = (0, 0, 0, 0);
    for walk in 0..WALKS {
        let w = World::new();
        let t = w.team("one");
        let lines = [0, 1].map(|_| w.line(&t, &w.remote));
        let mut line_state = [work::LineState::Open; 2];
        let mut place = [["feat/x", "main"]; 2];
        let mut on = true;
        // Each of a line (its place in `lines`) and a commit, in the order made.
        let mut gates: Vec<(usize, usize, TaskId, Gate)> = Vec::new();
        let mut requests: Vec<(usize, usize, MergeRequestId, Request)> = Vec::new();
        let mut steps: Vec<String> = Vec::new();
        for _ in 0..STEPS {
            let (l, c) = (pick(2), pick(2));
            let (line, commit) = (&lines[l], sha(&format!("c{c}")));
            let stands = |gates: &[(usize, usize, TaskId, Gate)]| gates.iter().rfind(|g| (g.0, g.1) == (l, c) && g.3 != Gate::Dropped).map(|g| g.3);
            let open = |requests: &[(usize, usize, MergeRequestId, Request)]| requests.iter().any(|r| (r.0, r.1, r.3) == (l, c, Request::Open));
            match pick(12) {
                0 | 1 => {
                    let may = line_state[l] != work::LineState::Dropped && matches!(stands(&gates), None | Some(Gate::No)) && !open(&requests);
                    let made = w.ask_to_merge(&t, line, &commit);
                    steps.push(format!("ask l{l} c{c}: {}", made.is_ok()));
                    assert_eq!(made.is_ok(), may, "walk {walk}: {steps:#?} {made:?}");
                    if let Ok(g) = made { asked += 1; gates.push((l, c, g, Gate::Open)) } else { unasked += 1 }
                }
                2 | 3 => {
                    let may = line_state[l] == work::LineState::Closed && match stands(&gates) { Some(g) => g == Gate::Yes, None => !on };
                    let made = w.merges().request(&t.tl, line, place[l][0], &commit);
                    steps.push(format!("request l{l} c{c}: {}", made.is_ok()));
                    assert_eq!(made.is_ok(), may, "walk {walk}: {steps:#?} {made:?}");
                    if let Ok(r) = made { taken += 1; requests.push((l, c, r, Request::Open)) } else { refused += 1 }
                }
                4 | 5 => if let Some(g) = gates.iter_mut().find(|g| (g.0, g.1, g.3) == (l, c, Gate::Open)) {
                    let yes = pick(2) == 0;
                    steps.push(format!("answer l{l} c{c}: {yes}"));
                    w.answer(&g.2, if yes { Verdict::Done(None) } else { Verdict::Problem("no".into()) });
                    g.3 = if yes { Gate::Yes } else { Gate::No };
                },
                // By the teamlead or by the user; an answer is not dropped.
                6 => if let Some(g) = gates.iter_mut().rfind(|g| (g.0, g.1) == (l, c) && g.3 != Gate::Dropped) {
                    let by = if pick(2) == 0 { &t.tl } else { &w.user };
                    let dropped = w.work().drop_task(by, &g.2, "not now");
                    steps.push(format!("drop the gate of l{l} c{c}: {}", dropped.is_ok()));
                    assert_eq!(dropped.is_ok(), g.3 == Gate::Open, "walk {walk}: {steps:#?}");
                    if dropped.is_ok() { g.3 = Gate::Dropped }
                },
                7 => if let Some(r) = requests.iter_mut().find(|r| (r.0, r.3) == (l, Request::Open)) {
                    let how = pick(3);
                    steps.push(format!("end a request of l{l}: {how}"));
                    match how {
                        0 => w.merges().withdraw(&t.tl, &r.2).unwrap(),
                        1 => w.merges().failed(&t.tl, &r.2, "the push failed").unwrap(),
                        _ => w.merges().done(&t.tl, &r.2, &sha("m"), Way::MergeCommit).unwrap(),
                    }
                    r.3 = Request::Over;
                },
                8 => {
                    let n = pick(8);
                    let (now, done) = match line_state[l] {
                        // Seldom, for nothing follows it.
                        work::LineState::Open if n == 0 => (work::LineState::Dropped, w.work().drop_line(&t.tl, line, "another way").is_ok()),
                        work::LineState::Open => (work::LineState::Closed, w.work().close_line(&t.tl, line, "the handoff").is_ok()),
                        // Nor often: no request is taken of an open one.
                        work::LineState::Closed if n > 2 => (work::LineState::Closed, w.work().close_line(&t.tl, line, "again").is_err()),
                        work::LineState::Closed => (work::LineState::Open, w.work().reopen_line(&t.tl, line).is_ok()),
                        work::LineState::Dropped => (work::LineState::Dropped, w.work().reopen_line(&t.tl, line).is_err()),
                    };
                    steps.push(format!("l{l} is {now:?}"));
                    assert!(done, "walk {walk}: {steps:#?}");
                    line_state[l] = now;
                }
                9 => {
                    let to = [["feat/x", "feat/y"][pick(2)], ["main", "release"][pick(2)]];
                    let free = to == place[l] || gates.iter().all(|g| g.0 != l || g.3 == Gate::Dropped);
                    let edited = w.work().edit_line(&t.tl, line, &LineEdit { branch: Some(to[0].into()), base: Some(to[1].into()), ..LineEdit::default() });
                    steps.push(format!("l{l} is {to:?}: {}", edited.is_ok()));
                    assert_eq!(edited.is_ok(), free, "walk {walk}: {steps:#?} {edited:?}");
                    if free { place[l] = to }
                }
                _ => {
                    on = pick(3) != 0;
                    steps.push(format!("the switch is on: {on}"));
                    w.merges_need(if on { MergeYes::User } else { MergeYes::None });
                }
            }
            // By the records alone, whatever was worked out above.
            let beside: i64 = w.n.raw().query_row(
                "SELECT count(*) FROM merge_request r JOIN task g ON g.line_id = r.line_id AND g.reviewed_sha = r.head_sha AND g.subkind = 'merge' AND g.state <> 'dropped'
                 WHERE r.state = 'requested' AND NOT EXISTS (SELECT 1 FROM merge_result x WHERE x.request_id = r.id) AND g.result IS NOT 'done'
                   AND NOT EXISTS (SELECT 1 FROM task y WHERE y.line_id = g.line_id AND y.reviewed_sha = g.reviewed_sha AND y.subkind = 'merge' AND y.result = 'done' AND y.no > g.no)",
                [], |r| r.get(0)).unwrap();
            assert_eq!(beside, 0, "walk {walk}: a request stands beside a gate without a yes: {steps:#?}");
        }
    }
    assert!([taken, refused, asked, unasked].iter().all(|n| *n > WALKS), "each was tried");
}

const WALKS: usize = 12;
const STEPS: usize = 60;

/// What this machine reports of an open line: `commit` in the line's base, by the definition a
/// test's line has.
fn found(w: &World, line: &LineId, commit: &str) -> Option<MessageId> {
    w.merges().found_merged(&w.n.me, line, ("feat/x", "main"), commit).unwrap()
}

/// X26: one message for each line and commit, to the user alone, where the line is; read, it needs
/// the user no more.
#[test]
fn x26_a_merge_without_a_yes_is_told_to_the_user_once() {
    let w = World::new();
    let t = w.team("one");
    let (line, other) = (w.line(&t, &w.remote), w.line(&t, &w.remote));
    let (no, c) = (no_of(&w, &line), sha("c1"));
    let id = found(&w, &line, &c).expect("it is told");
    for _ in 0..2 {
        assert_eq!(found(&w, &line, &c), None, "once");
    }
    let posted = w.n.posted("found_merged");
    let m = &posted[0];
    assert_eq!((posted.len(), &m.id, m.intent.as_ref(), &m.root, m.author.as_str(), m.recipient.as_deref(), m.record.as_deref()), (1, &id, Some(&t.intent), &None, "system", Some("user"), Some(line.as_str())));
    let machine: String = w.n.raw().query_row("SELECT name FROM machine WHERE id = ?1", [w.n.me.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(m.text, format!("Commit {c} is in the base of its line, and there is no yes of the user's for it: the last copied change of line {no}, found on machine {machine}."));
    let (said, orders): (String, i64) = w.n.raw().query_row("SELECT said, (SELECT count(*) FROM delivery WHERE thing_id = message.id) FROM message WHERE id = ?1", [id.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(FoundMerged::of(&said), Some(FoundMerged { line: no, branch: "feat/x".into(), commit: c.clone(), base: "main".into(), machine }));
    assert_eq!(orders, 0, "nobody is prompted");
    // Another commit of the line, and the same one of another line, are each another merge.
    assert!(found(&w, &line, &sha("c2")).is_some() && found(&w, &other, &c).is_some());

    let unread = || {
        let scope = access::chat::scope(&access::Principal::workriver()).map(|s| workriver_chat::Scope { who: workriver_chat::Who::Human, ..s }).unwrap();
        (w.n.b.read(|v| w.n.chat.unread(v, &scope, &[w.project.clone()].into())).unwrap().iter().map(|u| u.count).sum::<u32>(), scope)
    };
    let (waiting, scope) = unread();
    assert_eq!(waiting, 3);
    let last: i64 = w.n.raw().query_row("SELECT max(pos) FROM message WHERE intent_id = ?1", [t.intent.as_str()], |r| r.get(0)).unwrap();
    w.n.b.write(|u| w.n.chat.mark_read(u, &scope, workriver_chat::Place::main(workriver_chat::Channel::Intent(t.intent.clone())), last)).unwrap();
    assert_eq!((unread().0, found(&w, &line, &c)), (0, None), "read, it is not said again");
}

/// X26: what the user and the team said of the line and the commit: a yes, or a request that is
/// neither withdrawn nor failed, also one from while no yes was needed.
#[test]
fn x26_a_yes_or_a_standing_request_for_the_commit_is_enough() {
    let w = World::new();
    let t = w.team("one");
    let later = sha("c2");
    let gate = |line: &LineId, commit: &str| w.ask_to_merge(&t, line, commit).unwrap();
    let yes = |line: &LineId, commit: &str| w.answer(&gate(line, commit), Verdict::Done(None));
    // A request is made of a closed line, and a report counts of an open one.
    let request = |line: &LineId, commit: &str| {
        let _ = w.work().close_line(&t.tl, line, "the line's handoff").unwrap();
        w.merges_need(MergeYes::None);
        let id = w.merges().request(&t.tl, line, "feat/x", commit).unwrap();
        w.merges_need(MergeYes::User);
        w.work().reopen_line(&t.tl, line).unwrap();
        id
    };
    let fail = |id: &MergeRequestId| w.merges().failed(&t.tl, id, "the target moved").unwrap();
    type Step<'a> = &'a dyn Fn(&LineId, &str);
    let cases: [(&str, Step, bool); 12] = [
        ("a yes", &|l, c| yes(l, c), false),
        ("a no, then a yes", &|l, c| { w.answer(&gate(l, c), Verdict::Problem("not yet".into())); yes(l, c) }, false),
        ("a yes and a merge that failed", &|l, c| { yes(l, c); fail(&request(l, c)) }, false),
        ("a yes for a later commit", &|l, _| yes(l, &later), true),
        ("no answer yet", &|l, c| { gate(l, c); w.pass() }, true),
        ("a no", &|l, c| w.answer(&gate(l, c), Verdict::Problem("not yet".into())), true),
        ("a request outstanding", &|l, c| { request(l, c); }, false),
        ("a request done", &|l, c| w.merges().done(&t.tl, &request(l, c), &sha("m1"), Way::MergeCommit).unwrap(), false),
        ("one failed and one outstanding", &|l, c| { fail(&request(l, c)); request(l, c); }, false),
        ("a request withdrawn", &|l, c| w.merges().withdraw(&t.tl, &request(l, c)).unwrap(), true),
        ("a request that failed", &|l, c| fail(&request(l, c)), true),
        ("a request for a later commit", &|l, _| { request(l, &later); }, true),
    ];
    for (i, (name, step, told)) in cases.into_iter().enumerate() {
        let (line, c) = (w.line(&t, &w.remote), sha(&format!("d{i}")));
        step(&line, &c);
        assert_eq!(found(&w, &line, &c).is_some(), told, "{name}");
    }
}

/// X26: the yes is to this commit going into this base, so one on any line of the same repository and
/// base is enough; a request on another line is not.
#[test]
fn x26_a_yes_for_the_commit_counts_from_any_line_of_the_same_repository_and_base() {
    let w = World::new();
    let (t, other) = (w.team("one"), w.team("two"));
    let release = |t: &Team, repository: &RepositoryId| w.work().add_line(&t.tl, &t.intent, &NewLine { base: "release".into(), ..new_line(repository, "feat/y") }).unwrap();
    type Step<'a> = &'a dyn Fn(&str);
    let asked = |t: &Team, line: &LineId, commit: &str, verdict: Verdict| w.answer(&w.ask_to_merge(t, line, commit).unwrap(), verdict);
    let yes = |t: &Team, line: &LineId, commit: &str| asked(t, line, commit, Verdict::Done(None));
    let cases: [(&str, Step, bool); 7] = [
        ("a yes on another line", &|c| yes(&t, &w.line(&t, &w.remote), c), false),
        ("a yes on a line of another intent", &|c| yes(&other, &w.line(&other, &w.remote), c), false),
        ("a yes for another base", &|c| yes(&t, &release(&t, &w.remote), c), true),
        ("a yes in another repository", &|c| yes(&t, &w.line(&t, &w.local_here), c), true),
        ("a yes for another commit", &|_| yes(&t, &w.line(&t, &w.remote), &sha("c9")), true),
        ("a no on another line", &|c| asked(&t, &w.line(&t, &w.remote), c, Verdict::Problem("not yet".into())), true),
        ("a request on another line", &|c| {
            let line = closed_line(&w, &t, &w.remote);
            w.merges_need(MergeYes::None);
            w.merges().request(&t.tl, &line, "feat/x", c).unwrap();
            w.merges_need(MergeYes::User);
        }, true),
    ];
    for (i, (name, step, told)) in cases.into_iter().enumerate() {
        let (line, c) = (w.line(&t, &w.remote), sha(&format!("d{i}")));
        step(&c);
        assert_eq!(found(&w, &line, &c).is_some(), told, "{name}");
    }
}

/// X26: a report that does not count, for what was so when it came, is as none: the same one counts
/// once it is so no more.
#[test]
fn x26_a_report_that_does_not_count_uses_up_nothing() {
    let w = World::new();
    let t = w.team("one");
    let c = sha("c1");
    let edit = |l: &LineId, e: LineEdit| w.work().edit_line(&t.tl, l, &e).unwrap();
    let base = |b: &str| LineEdit { base: Some(b.into()), ..LineEdit::default() };
    let branch = |b: &str| LineEdit { branch: Some(b.into()), ..LineEdit::default() };
    let elsewhere = |l: &LineId, m: &str| { w.n.raw().execute("UPDATE intent SET machine_id = ?2 WHERE id = (SELECT intent_id FROM line WHERE id = ?1)", [l.as_str(), m]).unwrap(); };
    type Step<'a> = &'a dyn Fn(&LineId);
    let cases: [(&str, Step, Step); 5] = [
        ("the switch is off", &|_| w.merges_need(MergeYes::None), &|_| w.merges_need(MergeYes::User)),
        ("the line is closed", &|l| { let _ = w.work().close_line(&t.tl, l, "the line's handoff").unwrap(); }, &|l| w.work().reopen_line(&t.tl, l).unwrap()),
        ("another base", &|l| edit(l, base("release")), &|l| edit(l, base("main"))),
        ("another branch", &|l| edit(l, branch("feat/y")), &|l| edit(l, branch("feat/x"))),
        ("another machine's", &|l| elsewhere(l, B), &|l| elsewhere(l, A)),
    ];
    for (name, before, after) in cases {
        let line = w.line(&t, &w.remote);
        before(&line);
        assert_eq!(found(&w, &line, &c), None, "{name}");
        after(&line);
        assert!(found(&w, &line, &c).is_some(), "no more: {name}");
    }
    let dropped = w.line(&t, &w.remote);
    w.work().drop_line(&t.tl, &dropped, "another way").unwrap();
    assert_eq!(found(&w, &dropped, &c), None);
    assert!(w.merges().found_merged(&w.n.me, &LineId::new(), ("feat/x", "main"), &c).is_err(), "no such line");
}

/// README 9.1 item 12. The entry tests check the command tree, its help and all embedded guides.
#[test]
fn schema_holds_no_merge_queue_or_turn() {
    let w = World::new();
    let c = w.n.raw();
    let columns: Vec<(String, String)> = c
        .prepare("SELECT m.name, p.name FROM sqlite_master m JOIN pragma_table_info(m.name) p WHERE m.type = 'table'")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert!(columns.iter().any(|(t, _)| t == "merge_request"), "the schema is read");
    for (table, column) in &columns {
        assert_ne!(table, "merge", "a table of a merge's order");
        assert!(!column.contains("queue"), "{table}.{column}");
        assert!(!(table.starts_with("merge") && column.contains("turn")), "{table}.{column}");
    }
}
