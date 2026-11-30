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
use workriver::work::{Delivery, Kind, NewTask};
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
    not_allowed(w.n.b.read(|v| merges::queue(w.n.b, v, &t.tl, &w.project)));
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
    let all = w.n.b.read(|v| merges::of_intent(w.n.b, v, &two.tl, &two.intent)).unwrap();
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
    let queue = w.n.b.read(|v| merges::queue(w.n.b, v, &w.mc, &w.project)).unwrap();
    assert_eq!(queue.iter().map(|v| (v.request.id.clone(), v.request.repository.clone())).collect::<Vec<_>>(), vec![
        (a.clone(), w.remote.clone()),
        (b.clone(), w.local_here.clone()),
        (c.clone(), third)
    ]);
    let together = w.n.b.read(|v| merges::of_intent(w.n.b, v, &w.user, &one.intent)).unwrap();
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
    let v = shown(&w, &w.mc, &id);
    assert!(v.shows.reviews.is_empty());
    assert_eq!(v.shows.implementations.len(), 1);
    assert_eq!((v.shows.implementations[0].asked.clone(), v.shows.implementations[0].ran_model.clone()), (Some(model("codex", Some("gpt-5"))), None));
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
    let v = shown(&w, &w.mc, &id);
    assert_eq!(v.shows.reviews.iter().map(|r| (r.task.clone(), r.ran_model.clone())).collect::<Vec<_>>(), vec![(review, Some("gpt-5-real".into()))]);
    assert_eq!((v.shows.findings.open, v.shows.findings.unhandled), (1, 1));
    // Accepted with its fix not delivered: still unhandled; once delivered, handled.
    w.work().decide(&t.tl, &found[0], workriver::work::FindingState::Accepted, None).unwrap();
    w.work().reopen_line(&t.tl, &line).unwrap();
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { cause: Some(found[0].clone()), line: Some(line.clone()), ..new_task(Kind::Implement, "fix") }).unwrap();
    assert_eq!((shown(&w, &w.mc, &id).shows.findings.accepted, shown(&w, &w.mc, &id).shows.findings.unhandled), (1, 1));
    w.work().assign(&t.tl, &fix, &worker.id).unwrap();
    w.work().start_task(&wc, &fix).unwrap();
    w.work().deliver(&wc, &fix, &note("fixed")).unwrap();
    assert_eq!(shown(&w, &w.mc, &id).shows.findings.unhandled, 0);
}
