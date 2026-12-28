//! `merges` through its outward functions over the real SQLite backend: permissions.md T12,
//! T13, T13a and R9, each allowed in its state and refused for other principals,
//! outside its scope and outside its state; who writes what of a merge; what a request
//! shows (README 5.6; README 9.1 item 12).

mod node;

use node::world::*;
use node::*;
use workriver::access::{Error, Role};
use workriver::ids::{LineId, MergeRequestId, RepositoryId};
use workriver::merges::{self, *};
use workriver::projects;
use workriver::work::{Delivery, Kind, NewLine, NewTask};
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

/// What the request shows.
fn shows(v: MergeView) -> Shows {
    v.shows
}

/// A closed line of the team in `repository`, ready for a request.
fn closed_line(w: &World, t: &Team, repository: &RepositoryId) -> LineId {
    let line = w.line(t, Some(repository));
    let _ = w.work().close_line(&t.tl, &line, "the line's handoff").unwrap();
    line
}

#[test]
fn both_merge_commits_need_full_ids() {
    let w = World::new();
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
    let w = World::new();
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
    let w = World::new();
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
    let w = World::new();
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
fn a_request_needs_a_closed_line_that_names_a_repository() {
    let w = World::new();
    let t = w.team("one");
    let open = w.line(&t, Some(&w.remote));
    invalid(w.merges().request(&t.tl, &open, "feat/x", &sha("a1")), "not closed");
    let plain = w.line(&t, None);
    let _ = w.work().close_line(&t.tl, &plain, "h").unwrap();
    invalid(w.merges().request(&t.tl, &plain, "", &sha("a1")), "names no repository");
    let line = closed_line(&w, &t, &w.remote);
    invalid(w.merges().request(&t.tl, &line, "feat/x", " "), "candidate commit is empty");
}

#[test]
fn t12_a_spike_is_never_requested_for_a_merge() {
    let w = World::new();
    let t = w.team("one");
    let requests = || w.n.raw().query_row("SELECT COUNT(*) FROM merge_request", [], |r| r.get::<_, i64>(0)).unwrap();
    // A spike line, closed: refused whatever branch the request names.
    let spike = w.work().add_line(&t.tl, &t.intent, &NewLine { title: "try".into(), repository: Some(w.remote.clone()), branch: Some("spike/try".into()), ..NewLine::default() }).unwrap();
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
    let w = World::new();
    let u = w.team("two");
    let b = w.merges().request(&u.tl, &closed_line(&w, &u, &w.remote), "feat/b", &sha("b1")).unwrap();
    w.merges().withdraw(&u.tl, &b).unwrap();
    assert_eq!(shown(&w, &w.mc, &b).request.state, RequestState::Withdrawn);
    invalid(w.merges().withdraw(&u.tl, &b), "withdrawn");
    invalid(w.merges().done(&u.tl, &b, &sha("x"), Way::Other), "withdrawn");
}

#[test]
fn two_intents_one_merges_first_the_other_takes_it_in_and_requests_again() {
    let w = World::new();
    let one = w.team("one");
    let two = w.team("two");
    let line_two = closed_line(&w, &two, &w.remote);
    let r1 = w.merges().request(&one.tl, &closed_line(&w, &one, &w.remote), "feat/one", &sha("o1")).unwrap();
    let r2 = w.merges().request(&two.tl, &line_two, "feat/two", &sha("t1")).unwrap();
    let _ = w.merges().done(&one.tl, &r1, &sha("o2"), Way::FastForward).unwrap();
    // The team takes the trunk in on its line and makes a new request for a new commit.
    w.work().reopen_line(&two.tl, &line_two).unwrap();
    let _ = w.work().close_line(&two.tl, &line_two, "rebased").unwrap();
    w.merges().withdraw(&two.tl, &r2).unwrap();
    let r3 = w.merges().request(&two.tl, &line_two, "feat/two", &sha("t2")).unwrap();
    let _ = w.merges().done(&two.tl, &r3, &sha("t3"), Way::MergeCommit).unwrap();
    let all = w.n.b.read(|v| merges::of_intent(w.n.b, v, &two.tl, &two.intent)).unwrap();
    assert_eq!(all.iter().map(|v| (v.request.state, v.result.as_ref().map(|r| r.outcome.clone()))).collect::<Vec<_>>(), vec![
        (RequestState::Withdrawn, None),
        (RequestState::Requested, Some(Outcome::Merged { sha: sha("t3"), how: Way::MergeCommit })),
    ]);
}

#[test]
fn an_intents_requests_in_two_repositories_show_together() {
    let w = World::new();
    let one = w.team("one");
    // An intent with requests in two repositories; one merged while the other failed.
    let a = w.merges().request(&one.tl, &closed_line(&w, &one, &w.remote), "feat/a", &sha("a1")).unwrap();
    let b = w.merges().request(&one.tl, &closed_line(&w, &one, &w.local_here), "feat/b", &sha("b1")).unwrap();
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
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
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
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    let other = w.line(&t, Some(&w.remote));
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
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { line: Some(line.clone()), reviews: Some(implement), ..new_task(Kind::Review, "review") }).unwrap();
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
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![found[0].clone()], line: Some(line.clone()), ..new_task(Kind::Implement, "fix") }).unwrap();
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
    // Code review P2 (T5/T11/R9).
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    let (reviewer, rc) = w.worker(&t, &model("codex", None));
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { line: Some(line.clone()), ..new_task(Kind::Review, "r") }).unwrap();
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    let _ = w.work().start_task(&rc, &review).unwrap();
    let f = w
        .work()
        .deliver(&rc, &review, &Delivery { outputs: vec!["n".into()], findings: vec![finding(workriver::work::Level::P2, "x")], reviewed_sha: Some(sha("c1")) })
        .unwrap();
    w.work().decide(&t.tl, &f[0], workriver::work::FindingState::Accepted, Some("right")).unwrap();
    let first = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], line: Some(line.clone()), ..new_task(Kind::Implement, "fix") }).unwrap();
    w.work().drop_task(&t.tl, &first, "not needed").unwrap();
    let second = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], line: Some(line.clone()), ..new_task(Kind::Implement, "fix again") }).unwrap();
    let _ = w.work().start_task(&t.tl, &second).unwrap();
    let _ = w.work().deliver(&t.tl, &second, &note("fixed")).unwrap();
    let _ = w.work().close_line(&t.tl, &line, "h").unwrap();
    let r = w.merges().request(&t.tl, &line, "b", &sha("c1")).unwrap();
    assert_eq!(shows(shown(&w, &w.mc, &r)).findings, FindingCounts { accepted: 1, ..FindingCounts::default() });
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
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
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
    let w = World::new();
    for n in 0..200 {
        w.intent(&format!("empty {n}"));
    }
    assert!(w.n.b.read(|v| merges::of_project(w.n.b, v, &w.mc, &w.project)).unwrap().is_empty());
    let high = w.team("high");
    let low = w.team("low");
    // The low-ranked intent's request is made first.
    let q = w.merges().request(&low.tl, &closed_line(&w, &low, &w.remote), "q", &sha("q1")).unwrap();
    let a = w.merges().request(&high.tl, &closed_line(&w, &high, &w.remote), "a", &sha("a1")).unwrap();
    let b = w.merges().request(&high.tl, &closed_line(&w, &high, &w.remote), "b", &sha("b1")).unwrap();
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
    let w = World::new();
    let measure = |w: &World| w.n.b.read(|v| Ok::<_, Error>(statements(v, || drop(workriver::views::project_merges(w.n.b, v, &w.mc, &w.project).unwrap())))).unwrap();
    let one = |w: &World, name: &str| {
        let t = w.team(name);
        let line = w.line(&t, Some(&w.remote));
        let (worker, wc) = w.worker(&t, &model("codex", None));
        w.delivered(&t, Kind::Implement, Some(&line), &worker.id, &wc, None);
        let _ = w.work().close_line(&t.tl, &line, "h").unwrap();
        w.merges().request(&t.tl, &line, name, &sha(&format!("{name}1"))).unwrap();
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
    let w = World::new();
    let x = w.team("x");
    let y = w.team("y");
    w.work().rank_intent(&w.mc, &x.intent, 5).unwrap();
    w.work().rank_intent(&w.mc, &y.intent, 5).unwrap();
    let x1 = w.merges().request(&x.tl, &closed_line(&w, &x, &w.remote), "x1", &sha("x1")).unwrap();
    let y1 = w.merges().request(&y.tl, &closed_line(&w, &y, &w.remote), "y1", &sha("y1")).unwrap();
    let x2 = w.merges().request(&x.tl, &closed_line(&w, &x, &w.remote), "x2", &sha("x2")).unwrap();
    let mut want = vec![x1, y1, x2];
    want.sort();
    let seen = w.n.b.read(|v| workriver::views::project_merges(w.n.b, v, &w.mc, &w.project)).unwrap();
    assert_eq!(seen.into_iter().map(|m| m.merge.request.id).collect::<Vec<_>>(), want);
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
