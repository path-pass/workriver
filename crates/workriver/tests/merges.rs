//! `merges` through its outward functions over the real SQLite backend: permissions.md T12,
//! T13, T13a, W19-W21 and R9, each allowed in its state and refused for other principals,
//! outside its scope and outside its state; who writes what of a merge; what a request
//! shows (README 5.6; README 9.1 item 12).

mod node;

use node::world::*;
use node::*;
use workriver::access::{Error, Role};
use workriver::ids::{LineId, MergeRequestId, RepositoryId};
use workriver::merges::{self, *};
use workriver::projects::{self, Source};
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

/// What the request shows; its line must be here.
fn shows(v: MergeView) -> Shows {
    match v.shows {
        Showing::Available(s) => s,
        Showing::NotAvailable => panic!("reviews not available"),
    }
}

/// A closed line of the team in `repository`, ready for a request.
fn closed_line(w: &World, t: &Team, repository: &RepositoryId) -> LineId {
    let line = w.line(t, Some(repository));
    w.work().close_line(&t.tl, &line, "the line's handoff").unwrap();
    line
}

#[test]
fn the_whole_path_request_queue_turn_done_and_who_writes_what() {
    let w = World::new();
    let t = w.team("one");
    let line = closed_line(&w, &t, &w.remote);
    let before = w.n.packets();
    let id = w.merges().request(&t.tl, &line, "feat/x", "aaa111").unwrap();
    // The request is the team's machine's.
    assert_eq!(w.n.packets(), (before.0, before.1 + 1));
    let posted = w.n.posted("merge_requested");
    assert_eq!((posted.len(), posted[0].recipient.as_deref(), posted[0].intent.as_ref()), (1, Some("manager"), Some(&t.intent)));
    assert_eq!(shown(&w, &w.mc, &id).shown, Shown::Requested);
    // The order and the turn are the project stream's.
    let before = w.n.packets();
    w.merges().queue(&w.mc, &id).unwrap();
    w.merges().turn(&w.mc, &id).unwrap();
    assert_eq!(w.n.packets(), (before.0 + 2, before.1));
    let turn = w.n.posted("merge_turn");
    assert_eq!((turn.len(), turn[0].recipient.as_deref()), (1, Some("teamlead")));
    let v = shown(&w, &t.tl, &id);
    assert_eq!((v.shown, v.merge.as_ref().map(|m| m.request_sha.as_str())), (Shown::Turn, Some("aaa111")));
    // The result is the team's machine's, and prompts the manager.
    let before = w.n.packets();
    w.merges().done(&t.tl, &id, "bbb222", Way::MergeCommit).unwrap();
    assert_eq!(w.n.packets(), (before.0, before.1 + 1));
    assert_eq!(w.n.posted("merge_result")[0].recipient.as_deref(), Some("manager"));
    let v = shown(&w, &w.user, &id);
    assert_eq!(v.shown, Shown::Merged { with_turn: true });
    let r = v.result.unwrap();
    // Both commits: the candidate that was merged and the one that resulted.
    assert_eq!((r.request_sha.as_str(), &r.outcome, &r.repository), ("aaa111", &Outcome::Merged { sha: "bbb222".into(), how: Way::MergeCommit }, &w.remote));
    // Run again after a crash: recorded once. A different second result: refused.
    w.merges().done(&t.tl, &id, "bbb222", Way::MergeCommit).unwrap();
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
    not_allowed(w.merges().request(&w.mc, &line, "feat/x", "a1"));
    not_allowed(w.merges().request(&w.user, &line, "feat/x", "a1"));
    not_allowed(w.merges().request(&wc, &line, "feat/x", "a1"));
    let id = w.merges().request(&t.tl, &line, "feat/x", "a1").unwrap();
    not_allowed(w.merges().done(&w.mc, &id, "b1", Way::FastForward));
    not_allowed(w.merges().failed(&w.mc, &id, "x"));
    not_allowed(w.merges().withdraw(&w.mc, &id));
    // The order is the manager's or the user's; never a teamlead's.
    not_allowed(w.merges().queue(&t.tl, &id));
    not_allowed(w.merges().turn(&t.tl, &id));
    not_allowed(w.merges().send_back(&t.tl, &id, "x"));
    // Not serving: refused as a state.
    invalid(w.n.merges(&w.n.not_serving()).queue(&w.mc, &id), "page machine");
    // Another project's manager: outside its scope.
    let other = projects::add_project(w.n.b, &w.here, &w.user, &projects::NewProject { title: "two".into(), manager: model("claude", None), lead: model("codex", None), approvals: projects::Approvals::Ask }).unwrap();
    let om = w.n.put_agent(Role::Manager, &other, None, &w.n.me, &model("claude", None));
    let omc = w.n.caller_of(&om);
    not_allowed(w.merges().queue(&omc, &id));
    not_allowed(w.n.b.read(|v| merges::show(w.n.b, v, &omc, &id)));
    // A teamlead of another intent may not read it (substitution).
    let u = w.team("two");
    not_allowed(w.n.b.read(|v| merges::show(w.n.b, v, &u.tl, &id)));
    not_allowed(w.n.b.read(|v| merges::queue(w.n.b, v, &t.tl, &w.project, None, 200)));
}

#[test]
fn a_request_needs_a_closed_line_that_names_a_repository() {
    let w = World::new();
    let t = w.team("one");
    let open = w.line(&t, Some(&w.remote));
    invalid(w.merges().request(&t.tl, &open, "feat/x", "a1"), "not closed");
    let plain = w.line(&t, None);
    w.work().close_line(&t.tl, &plain, "h").unwrap();
    invalid(w.merges().request(&t.tl, &plain, "", "a1"), "names no repository");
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
    w.work().close_line(&t.tl, &spike, "measured").unwrap();
    invalid(w.merges().request(&t.tl, &spike, "feat/try", "a1"), "spike");
    invalid(w.merges().request(&t.tl, &spike, "spike/try", "a1"), "spike");
    // A line of work, requested under a spike's branch: refused too.
    let line = closed_line(&w, &t, &w.remote);
    invalid(w.merges().request(&t.tl, &line, "spike/x", "a1"), "spike");
    assert_eq!(requests(), 0, "no request is written");
    w.merges().request(&t.tl, &line, "feat/x", "a1").unwrap();
    assert_eq!(requests(), 1);
}

#[test]
fn recorded_not_refused_two_turns_a_result_without_a_turn_and_a_turn_crossed_by_a_withdrawal() {
    let w = World::new();
    let t = w.team("one");
    let u = w.team("two");
    let a = w.merges().request(&t.tl, &closed_line(&w, &t, &w.remote), "feat/a", "a1").unwrap();
    let b = w.merges().request(&u.tl, &closed_line(&w, &u, &w.remote), "feat/b", "b1").unwrap();
    // Two requests with the turn at once; a turn given without asking the user.
    for id in [&a, &b] {
        w.merges().queue(&w.mc, id).unwrap();
        w.merges().turn(&w.mc, id).unwrap();
    }
    assert_eq!((shown(&w, &w.mc, &a).shown, shown(&w, &w.mc, &b).shown), (Shown::Turn, Shown::Turn));
    // A result recorded without a turn: shown as that.
    let c = w.merges().request(&t.tl, &closed_line(&w, &t, &w.remote), "feat/c", "c1").unwrap();
    w.merges().done(&t.tl, &c, "c2", Way::FastForward).unwrap();
    assert_eq!(shown(&w, &w.mc, &c).shown, Shown::Merged { with_turn: false });
    // A turn or a sending back that crosses a result changes nothing on the page; here
    // the page machine refuses it, since the result is here.
    invalid(w.merges().queue(&w.mc, &c), "has a result here");
    // A turn given, then the team withdraws: shown as that.
    w.merges().withdraw(&u.tl, &b).unwrap();
    assert_eq!(shown(&w, &w.mc, &b).shown, Shown::Withdrawn { turn_given: true });
    invalid(w.merges().turn(&w.mc, &b), "withdrawn here");
    invalid(w.merges().withdraw(&u.tl, &b), "withdrawn");
    invalid(w.merges().done(&u.tl, &b, "x", Way::Other), "withdrawn");
}

#[test]
fn two_intents_one_merges_first_the_other_is_sent_back_and_requests_again() {
    let w = World::new();
    let one = w.team("one");
    let two = w.team("two");
    let line_two = closed_line(&w, &two, &w.remote);
    let r1 = w.merges().request(&one.tl, &closed_line(&w, &one, &w.remote), "feat/one", "o1").unwrap();
    let r2 = w.merges().request(&two.tl, &line_two, "feat/two", "t1").unwrap();
    for id in [&r1, &r2] {
        w.merges().queue(&w.mc, id).unwrap();
    }
    invalid(w.merges().queue(&w.mc, &r1), "in the order already");
    w.merges().turn(&w.mc, &r1).unwrap();
    invalid(w.merges().send_back(&w.mc, &r2, ""), "note is empty");
    w.merges().send_back(&w.mc, &r2, "take intent one's result in first").unwrap();
    let back = w.n.posted("merge_returned");
    assert_eq!((back.len(), back[0].recipient.as_deref(), back[0].intent.as_ref()), (1, Some("teamlead"), Some(&two.intent)));
    w.merges().done(&one.tl, &r1, "o2", Way::FastForward).unwrap();
    let v = shown(&w, &w.mc, &r2);
    assert_eq!((v.shown, v.merge.unwrap().note.as_deref()), (Shown::Returned, Some("take intent one's result in first")));
    invalid(w.merges().send_back(&w.mc, &r2, "again"), "Returned");
    // The team takes the trunk in on its line and makes a new request for a new commit.
    w.work().reopen_line(&two.tl, &line_two).unwrap();
    w.work().close_line(&two.tl, &line_two, "rebased").unwrap();
    w.merges().withdraw(&two.tl, &r2).unwrap();
    let r3 = w.merges().request(&two.tl, &line_two, "feat/two", "t2").unwrap();
    w.merges().queue(&w.mc, &r3).unwrap();
    w.merges().turn(&w.mc, &r3).unwrap();
    w.merges().done(&two.tl, &r3, "t3", Way::MergeCommit).unwrap();
    let all = w.n.b.read(|v| merges::of_intent(w.n.b, v, &two.tl, &two.intent, None, 200)).unwrap().items;
    assert_eq!(all.iter().map(|v| v.shown).collect::<Vec<_>>(), vec![Shown::Withdrawn { turn_given: false }, Shown::Merged { with_turn: true }]);
}

#[test]
fn the_queue_is_the_projects_across_its_repositories() {
    let w = World::new();
    let third = projects::add_repository(w.n.b, &w.here, &w.user, &w.project, "web", &Source::Remote { url: "https://example.org/web.git".into() }).unwrap();
    let one = w.team("one");
    let two = w.team("two");
    // An intent with requests in two repositories; one merged while the other failed.
    let a = w.merges().request(&one.tl, &closed_line(&w, &one, &w.remote), "feat/a", "a1").unwrap();
    let b = w.merges().request(&one.tl, &closed_line(&w, &one, &w.local_here), "feat/b", "b1").unwrap();
    let c = w.merges().request(&two.tl, &closed_line(&w, &two, &third), "feat/c", "c1").unwrap();
    // The manager's own order across them: the third repository first.
    for id in [&c, &a, &b] {
        w.merges().queue(&w.mc, id).unwrap();
        w.merges().turn(&w.mc, id).unwrap();
    }
    w.merges().done(&one.tl, &a, "a2", Way::FastForward).unwrap();
    w.merges().failed(&one.tl, &b, "the tests fail on the trunk").unwrap();
    let queue = w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, None, 200)).unwrap().items;
    assert_eq!(queue.iter().map(|v| (v.request.id.clone(), v.request.repository.clone())).collect::<Vec<_>>(), vec![
        (c.clone(), third),
        (a.clone(), w.remote.clone()),
        (b.clone(), w.local_here.clone())
    ]);
    let together = w.n.b.read(|v| merges::of_intent(w.n.b, v, &w.user, &one.intent, None, 200)).unwrap().items;
    assert_eq!(together.iter().map(|v| v.shown).collect::<Vec<_>>(), vec![Shown::Merged { with_turn: true }, Shown::Failed { with_turn: true }]);
    assert_eq!(together[1].result.as_ref().unwrap().outcome, Outcome::Failed { note: "the tests fail on the trunk".into() });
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
    w.work().close_line(&t.tl, &line, "h").unwrap();
    // No review of this commit: shown, not refused.
    let id = w.merges().request(&t.tl, &line, "feat/x", "c1").unwrap();
    let v = shows(shown(&w, &w.mc, &id));
    assert!(v.reviews.is_empty());
    let ran = w.n.b.read(|v| merges::implementations(w.n.b, v, &w.mc, &id, None, 200)).unwrap().items;
    assert_eq!(ran.len(), 1);
    assert_eq!((ran[0].asked.clone(), ran[0].ran_model.clone()), (Some(model("codex", Some("gpt-5"))), None));
    // A review on the implementer's model, of this commit, with a finding; a review of
    // another line with the same commit is not counted.
    w.n.set_runs_model(&reviewer.id, Some("gpt-5-real"));
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { line: Some(line.clone()), reviews: Some(implement), ..new_task(Kind::Review, "review") }).unwrap();
    w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    w.work().start_task(&rc, &review).unwrap();
    let found = w
        .work()
        .deliver(&rc, &review, &Delivery { note: "one".into(), findings: vec![workriver::work::NewFinding { level: workriver::work::Level::P2, text: "x".into() }], reviewed_sha: Some("c1".into()) })
        .unwrap();
    w.delivered(&t, Kind::Review, Some(&other), &reviewer.id, &rc, Some("c1"));
    let v = shows(shown(&w, &w.mc, &id));
    assert_eq!(v.reviews.iter().map(|r| (r.task.clone(), r.ran_model.clone())).collect::<Vec<_>>(), vec![(review, Some("gpt-5-real".into()))]);
    assert_eq!((v.findings.open, v.findings.unhandled), (1, 1));
    // Accepted with its fix not delivered: still unhandled; once delivered, handled.
    w.work().decide(&t.tl, &found[0], workriver::work::FindingState::Accepted, None).unwrap();
    w.work().reopen_line(&t.tl, &line).unwrap();
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { cause: Some(found[0].clone()), line: Some(line.clone()), ..new_task(Kind::Implement, "fix") }).unwrap();
    let f = shows(shown(&w, &w.mc, &id)).findings;
    assert_eq!((f.accepted, f.unhandled), (1, 1));
    w.work().assign(&t.tl, &fix, &worker.id).unwrap();
    w.work().start_task(&wc, &fix).unwrap();
    w.work().deliver(&wc, &fix, &note("fixed")).unwrap();
    assert_eq!(shows(shown(&w, &w.mc, &id)).findings.unhandled, 0);
}

// --- the fix round: the reviews' findings and README 9.1's new cases ---

#[test]
fn a_turn_crossing_a_result_does_not_turn_it_into_merged_with_the_turn() {
    // README 9.1; robustness P2-5, code review P2 (T13a/W20/W21/R9).
    let w = World::new();
    let b = Node::new(B);
    let id = w.intent("remote");
    w.work().delegate(&w.mc, &id, &b.me, None, None).unwrap();
    copy(&w.n, &b, &workriver_store::Stream::PROJECT);
    let here = b.not_serving();
    let (work, merges) = (b.work(&here), b.merges(&here));
    let lead = work.start_team(&workriver::access::Caller::workriver(), &id).unwrap().unwrap();
    b.b.write(&workriver_unit::Side::Machine(b.me.clone()), |u| workriver::work::launched(b.b, u, &workriver::access::Principal::workriver(), &b.me, &id, Ok(()))).unwrap();
    b.set_life(&lead, "running", false, None);
    let tl = b.caller_of(&b.stand_agent(&lead));
    let line = work.add_line(&tl, &id, &workriver::work::NewLine { title: "l".into(), repository: Some(w.remote.clone()), ..Default::default() }).unwrap();
    work.close_line(&tl, &line, "ready").unwrap();
    let r = merges.request(&tl, &line, "topic", "candidate").unwrap();
    copy(&b, &w.n, b.b.machine());
    // The page gives the turn; before it reaches B, B records the merge.
    w.merges().queue(&w.mc, &r).unwrap();
    w.merges().turn(&w.mc, &r).unwrap();
    merges.done(&tl, &r, "result", Way::MergeCommit).unwrap();
    copy(&b, &w.n, b.b.machine());
    copy(&w.n, &b, &workriver_store::Stream::PROJECT);
    assert_eq!(shown(&w, &w.mc, &r).shown, Shown::Merged { with_turn: false });
    assert_eq!(b.b.read(|v| merges::show(b.b, v, &tl, &r)).unwrap().shown, Shown::Merged { with_turn: false });
}

#[test]
fn the_queue_is_in_the_order_the_manager_queued_b_before_a() {
    // README 9.1; robustness P2-6, code review P2 (W19/R9).
    let w = World::new();
    let one = w.team("one");
    let two = w.team("two");
    let a = w.merges().request(&one.tl, &closed_line(&w, &one, &w.remote), "a", "a1").unwrap();
    let b = w.merges().request(&two.tl, &closed_line(&w, &two, &w.local_here), "b", "b1").unwrap();
    let c = w.merges().request(&one.tl, &closed_line(&w, &one, &w.remote), "c", "c1").unwrap();
    w.merges().queue(&w.mc, &b).unwrap();
    w.merges().queue(&w.mc, &a).unwrap();
    let read = |at: Option<&QueueAt>, limit| {
        let page = w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, at, limit)).unwrap();
        (page.items.into_iter().map(|v| v.request.id).collect::<Vec<_>>(), page.next)
    };
    // B then A; C, not queued yet, after them.
    assert_eq!(read(None, 200).0, vec![b.clone(), a.clone(), c.clone()]);
    // A request sent back keeps its number.
    w.merges().send_back(&w.mc, &b, "later").unwrap();
    assert_eq!(read(None, 200), (vec![b.clone(), a.clone(), c.clone()], None));
    // In pages, each going on from the one before.
    let (first, at) = read(None, 1);
    assert_eq!(first, vec![b.clone()]);
    let (second, at) = read(at.as_ref(), 1);
    assert_eq!(second, vec![a.clone()]);
    let (third, at) = read(at.as_ref(), 1);
    assert_eq!((third, at), (vec![c.clone()], None));
    let numbers: Vec<i64> = [&b, &a].iter().map(|id| shown(&w, &w.mc, id).merge.unwrap().queue_no).collect();
    assert_eq!(numbers, vec![1, 2]);
}

#[test]
fn a_request_whose_line_is_not_here_shows_reviews_not_available() {
    // Robustness P2-7.
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    w.delivered(&t, Kind::Review, Some(&line), &t.lead.id, &t.tl, Some("head"));
    w.work().close_line(&t.tl, &line, "ready").unwrap();
    let r = w.merges().request(&t.tl, &line, "topic", "head").unwrap();
    assert_eq!(shows(shown(&w, &w.user, &r)).reviews.len(), 1);
    w.n.raw().execute("DELETE FROM line WHERE id = ?1", [line.as_str()]).unwrap();
    let v = shown(&w, &w.user, &r);
    assert_eq!((v.shows, v.shown), (Showing::NotAvailable, Shown::Requested));
}

#[test]
fn an_accepted_finding_is_handled_when_any_of_its_fixes_is_delivered() {
    // Code review P2 (T5/T11/R9).
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    let (reviewer, rc) = w.worker(&t, &model("codex", None));
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { line: Some(line.clone()), ..new_task(Kind::Review, "r") }).unwrap();
    w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    w.work().start_task(&rc, &review).unwrap();
    let f = w
        .work()
        .deliver(&rc, &review, &Delivery { note: "n".into(), findings: vec![workriver::work::NewFinding { level: workriver::work::Level::P2, text: "x".into() }], reviewed_sha: Some("c1".into()) })
        .unwrap();
    w.work().decide(&t.tl, &f[0], workriver::work::FindingState::Accepted, None).unwrap();
    let first = w.work().add_task(&t.tl, &t.intent, &NewTask { cause: Some(f[0].clone()), line: Some(line.clone()), ..new_task(Kind::Implement, "fix") }).unwrap();
    w.work().drop_task(&t.tl, &first).unwrap();
    let second = w.work().add_task(&t.tl, &t.intent, &NewTask { cause: Some(f[0].clone()), line: Some(line.clone()), ..new_task(Kind::Implement, "fix again") }).unwrap();
    w.work().start_task(&t.tl, &second).unwrap();
    w.work().deliver(&t.tl, &second, &note("fixed")).unwrap();
    w.work().close_line(&t.tl, &line, "h").unwrap();
    let r = w.merges().request(&t.tl, &line, "b", "c1").unwrap();
    assert_eq!(shows(shown(&w, &w.mc, &r)).findings, FindingCounts { accepted: 1, ..FindingCounts::default() });
}

// --- fix round 2 ---

/// Requests made straight into the store: `n` of them on one line, for successive commits,
/// none queued. The commands would make the same rows one unit each.
fn bulk_requests(w: &World, t: &Team, line: &LineId, n: usize) {
    let conn = w.n.raw();
    conn.execute_batch("BEGIN").unwrap();
    for k in 0..n {
        conn.execute(
            "INSERT INTO merge_request(id, owner, created_at, updated_at, line_id, intent_id, repository_id, branch, head_sha, state)
             VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), ?3, ?4, ?5, 'b', ?6, 'requested')",
            workriver_store::rusqlite::params![MergeRequestId::new().as_str(), w.n.me.as_str(), line.as_str(), t.intent.as_str(), w.remote.as_str(), format!("c{k}")],
        )
        .unwrap();
    }
    conn.execute_batch("COMMIT").unwrap();
}

#[test]
fn the_queues_tail_is_paged_and_its_continuation_reads_no_earlier_intent_again() {
    // Review 2, P2-3.
    let w = World::new();
    let one = w.team("one");
    let two = w.team("two");
    let a = w.merges().request(&one.tl, &closed_line(&w, &one, &w.remote), "a", "a1").unwrap();
    let b = w.merges().request(&one.tl, &closed_line(&w, &one, &w.remote), "b", "b1").unwrap();
    let c = w.merges().request(&two.tl, &closed_line(&w, &two, &w.remote), "c", "c1").unwrap();
    let q = w.merges().request(&two.tl, &closed_line(&w, &two, &w.remote), "q", "q1").unwrap();
    w.merges().queue(&w.mc, &q).unwrap();
    // The first intent's requests still belong to the queue after a successor takes its number.
    w.work().supersede(&w.mc, &one.intent, &new_intent("retry"), None).unwrap();
    // The queue, then the tail by intent rank and as made, a page of one at a time.
    let mut seen = Vec::new();
    let mut at: Option<QueueAt> = None;
    loop {
        let page = w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, at.as_ref(), 1)).unwrap();
        seen.extend(page.items.into_iter().map(|v| v.request.id));
        match page.next {
            Some(next) => at = Some(next),
            None => break,
        }
    }
    assert_eq!(seen, vec![q, a, b.clone(), c.clone()]);
    // A tail of 2,000 in one intent: a page of one holds one, and the next page goes on.
    let line = closed_line(&w, &two, &w.remote);
    bulk_requests(&w, &two, &line, 2000);
    // Up to C a page of one at a time, then a page of three after it: the new requests.
    let mut at: Option<QueueAt> = None;
    loop {
        let page = w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, at.as_ref(), 1)).unwrap();
        assert_eq!(page.items.len(), 1);
        at = page.next;
        if page.items[0].request.id == c {
            break;
        }
    }
    let page = w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, at.as_ref(), 3)).unwrap();
    assert_eq!(page.items.len(), 3);
    assert!(page.items.iter().all(|v| v.request.intent == two.intent && v.request.id != c && v.request.id != b));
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
    w.delivered(&t, Kind::Review, Some(&line), &worker.id, &wc, Some("c7"));
    w.delivered(&t, Kind::Review, Some(&line), &worker.id, &wc, Some("c3"));
    w.work().close_line(&t.tl, &line, "h").unwrap();
    bulk_requests(&w, &t, &line, 20);
    let queue = w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project, None, 200)).unwrap().items;
    assert_eq!(queue.len(), 20);
    for v in &queue {
        let s = shows(v.clone());
        let want = usize::from(v.request.head_sha == "c7" || v.request.head_sha == "c3");
        assert_eq!(s.reviews.len(), want, "{}", v.request.head_sha);
    }
    // What the line's implementations ran is read a page at a time.
    let id = &queue[0].request.id;
    let first = w.n.b.read(|v| merges::implementations(w.n.b, v, &w.mc, id, None, 2)).unwrap();
    assert_eq!(first.items.len(), 2);
    let rest = w.n.b.read(|v| merges::implementations(w.n.b, v, &w.mc, id, first.next.as_ref(), 2)).unwrap();
    assert_eq!((rest.items.len(), rest.next), (1, None));
}

/// page.md 21.2, the table's merges row (and 21.7's
/// `merges_are_by_rank_then_request_queued_or_not` through the route): every request of the
/// project in one order, its intent's rank and then the request's id, queued or not.
#[test]
fn a_projects_requests_are_by_rank_then_request_queued_or_not() {
    let w = World::new();
    let high = w.team("high");
    let low = w.team("low");
    // The low-ranked intent's request is made first and queued; the high-ranked one's is not.
    let q = w.merges().request(&low.tl, &closed_line(&w, &low, &w.remote), "q", "q1").unwrap();
    w.merges().queue(&w.mc, &q).unwrap();
    let a = w.merges().request(&high.tl, &closed_line(&w, &high, &w.remote), "a", "a1").unwrap();
    let b = w.merges().request(&high.tl, &closed_line(&w, &high, &w.remote), "b", "b1").unwrap();
    let read = |limit: u32| {
        let mut seen = Vec::new();
        let mut at = None;
        loop {
            let page = w.n.b.read(|v| merges::of_project(w.n.b, v, &w.mc, &w.project, at.as_ref(), limit)).unwrap();
            assert!(page.items.len() <= limit as usize);
            seen.extend(page.items.into_iter().map(|v| v.request.id));
            match page.next {
                Some(next) => at = Some(next),
                None => break,
            }
        }
        seen
    };
    assert_eq!(read(1), vec![a.clone(), b.clone(), q.clone()]);
    assert_eq!(read(2), vec![a.clone(), b.clone(), q.clone()]);
    assert_eq!(read(50), vec![a, b, q]);
    // R9: the project's manager and the user; a teamlead is refused.
    not_allowed(w.n.b.read(|v| merges::of_project(w.n.b, v, &high.tl, &w.project, None, 50)));
    assert!(w.n.b.read(|v| merges::of_project(w.n.b, v, &w.user, &w.project, None, 50)).is_ok());
}

/// The table's merges row at equal ranks: by the request's id, whichever intent it is of, and
/// so across pages of any size.
#[test]
fn at_equal_ranks_requests_are_by_their_id() {
    let w = World::new();
    let x = w.team("x");
    let y = w.team("y");
    w.work().rank_intent(&w.mc, &x.intent, 5).unwrap();
    w.work().rank_intent(&w.mc, &y.intent, 5).unwrap();
    let x1 = w.merges().request(&x.tl, &closed_line(&w, &x, &w.remote), "x1", "x1").unwrap();
    let y1 = w.merges().request(&y.tl, &closed_line(&w, &y, &w.remote), "y1", "y1").unwrap();
    let x2 = w.merges().request(&x.tl, &closed_line(&w, &x, &w.remote), "x2", "x2").unwrap();
    let mut want = vec![x1, y1, x2];
    want.sort();
    for limit in [1, 2, 50] {
        let mut seen = Vec::new();
        let mut at = None;
        loop {
            let page = w.n.b.read(|v| merges::of_project(w.n.b, v, &w.mc, &w.project, at.as_ref(), limit)).unwrap();
            seen.extend(page.items.into_iter().map(|v| v.request.id));
            match page.next {
                Some(next) => at = Some(next),
                None => break,
            }
        }
        assert_eq!(seen, want, "{limit} a page");
    }
}
