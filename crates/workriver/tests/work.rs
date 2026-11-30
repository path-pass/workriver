//! `work` through its outward functions over the real SQLite backend: permissions.md
//! W8-W17, T1-T11, X1, X2, X17 and the team's part of X11, the reads R4-R8, each allowed in
//! its state and refused for other principals, outside its scope and outside its state;
//! data.md 2's writer of each record; README 5.1-5.5 (README 9.1 items 7-11, 14, 31).

mod node;

use node::world::*;
use node::*;
use workriver::access::{Caller, Error, Principal, Role};
use workriver::ids::{InputId, IntentId, TaskId};
use workriver::projects::{self, Approvals, NewProject};
use workriver::work::{self, *};
use workriver_unit::{Backend, Side};

fn not_allowed<T: std::fmt::Debug>(r: Result<T, Error>) {
    assert!(matches!(r, Err(Error::NotAllowed(_))), "{r:?}");
}

fn invalid<T: std::fmt::Debug>(r: Result<T, Error>, says: &str) {
    match r {
        Err(Error::Invalid(why)) => assert!(why.contains(says), "{why:?} does not say {says:?}"),
        other => panic!("{other:?} is not refused as invalid"),
    }
}

fn intent_of(w: &World, id: &IntentId) -> Intent {
    w.n.b.read(|v| work::show_intent(w.n.b, v, &w.user, id)).unwrap()
}

fn team_of(w: &World, id: &IntentId) -> Option<work::Team> {
    w.n.b.read(|v| work::show_team(w.n.b, v, &w.user, id)).unwrap()
}

fn task_of(w: &World, c: &Calling, id: &TaskId) -> Result<TaskDetail, Error> {
    w.n.b.read(|v| work::show_task(w.n.b, v, c, id))
}

fn wr() -> Calling {
    Caller::workriver()
}

fn other_project(w: &World) -> workriver::ids::ProjectId {
    let new = NewProject { title: "two".into(), manager: model("claude", None), lead: model("codex", None), approvals: Approvals::Auto };
    projects::add_project(w.n.b, &w.here, &w.user, &new).unwrap()
}

// --- intents (W8-W17) ---

#[test]
fn w8_the_user_or_the_manager_makes_an_intent_in_the_project_stream() {
    let w = World::new();
    let notices = {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let s = std::sync::Arc::clone(&seen);
        WorkStore::watch(w.n.b, Box::new(move |c| s.lock().unwrap().push(c)));
        seen
    };
    let before = w.n.packets();
    let one = w.work().add_intent(&w.user, &w.project, &new_intent("one")).unwrap();
    let two = w.work().add_intent(&w.mc, &w.project, &new_intent("two")).unwrap();
    // data.md 2: an intent is the project stream's, one packet each.
    assert_eq!(w.n.packets(), (before.0 + 2, before.1));
    assert_eq!(notices.lock().unwrap().iter().filter(|c| c.intents).count(), 2);
    let (one, two) = (intent_of(&w, &one), intent_of(&w, &two));
    assert_eq!((one.no, two.no, one.state), (1, 2, IntentState::Draft));
    // The teamlead's harness and model are copied from the project.
    assert_eq!(one.lead, model("codex", Some("gpt-lead")));
    assert_eq!(w.n.b.read(|v| work::intents(w.n.b, v, &w.mc, &w.project)).unwrap().len(), 2);
}

#[test]
fn w8_is_refused_for_other_principals_outside_its_scope_and_its_state() {
    let w = World::new();
    let t = w.team("t");
    let (_, wc) = w.worker(&t, &model("codex", None));
    for c in [t.tl.clone(), wc, w.n.sidecar_caller(&t.lead), wr()] {
        not_allowed(w.work().add_intent(&c, &w.project, &new_intent("x")));
    }
    // A manager of another project: outside its scope.
    let other = other_project(&w);
    let om = w.n.put_agent(Role::Manager, &other, None, &w.n.me, &model("claude", None));
    not_allowed(w.work().add_intent(&w.n.caller_of(&om), &w.project, &new_intent("x")));
    // Not on the page machine serving; a project archived.
    invalid(w.n.work(&w.n.not_serving()).add_intent(&w.user, &w.project, &new_intent("x")), "page machine");
    projects::archive_project(w.n.b, &w.here, &w.user, &other).unwrap();
    invalid(w.work().add_intent(&w.user, &other, &new_intent("x")), "not open");
}

#[test]
fn w9_to_w12_edit_rank_lead_and_delegate_in_their_states() {
    let w = World::new();
    let id = w.intent("one");
    let edit = IntentEdit { title: Some("one, better".into()), brief: Some("rules".into()), ..IntentEdit::default() };
    w.work().edit_intent(&w.mc, &id, &edit).unwrap();
    w.work().set_lead(&w.user, &id, &model("claude", Some("opus"))).unwrap();
    w.work().rank_intent(&w.mc, &id, 7).unwrap();
    // W12: the machine must be registered and active.
    invalid(w.work().delegate(&w.mc, &id, &mid(C), None, None), "not registered");
    projects::remove_machine(w.n.b, &w.here, &w.user, &mid(B)).unwrap();
    invalid(w.work().delegate(&w.mc, &id, &mid(B), None, None), "not registered");
    w.work().delegate(&w.mc, &id, &w.n.me, None, Some("the note")).unwrap();
    let i = intent_of(&w, &id);
    assert_eq!((i.title.as_str(), i.rank, i.state, i.machine.as_ref()), ("one, better", 7, IntentState::Delegated, Some(&w.n.me)));
    assert_eq!((i.lead, i.brief.as_deref()), (model("claude", Some("opus")), Some("the note")));
    // W10 and W12 only in a draft; W9 and W11 also delegated, not after it ended.
    invalid(w.work().set_lead(&w.mc, &id, &model("codex", None)), "not a draft");
    invalid(w.work().delegate(&w.mc, &id, &w.n.me, None, None), "not a draft");
    w.work().rank_intent(&w.mc, &id, 3).unwrap();
    w.work().abandon(&w.mc, &id, Some("no longer")).unwrap();
    invalid(w.work().edit_intent(&w.mc, &id, &edit), "Abandoned");
    invalid(w.work().rank_intent(&w.mc, &id, 1), "Abandoned");
    invalid(w.work().abandon(&w.mc, &id, None), "Abandoned");
    // A teamlead or a worker may not.
    let t = w.team("t");
    not_allowed(w.work().edit_intent(&t.tl, &t.intent, &edit));
    not_allowed(w.work().rank_intent(&t.tl, &t.intent, 1));
}

#[test]
fn w15_superseding_is_one_packet_and_the_new_teamlead_reads_the_old_intent() {
    let w = World::new();
    let old = w.team("old");
    let before = w.n.packets();
    let new = w.work().supersede(&w.mc, &old.intent, &new_intent("new"), Some("wrong machine")).unwrap();
    // README 9.1 item 14: one packet, in the project stream.
    assert_eq!(w.n.packets(), (before.0 + 1, before.1));
    assert_eq!(intent_of(&w, &old.intent).state, IntentState::Abandoned);
    assert_eq!(intent_of(&w, &new).supersedes.as_ref(), Some(&old.intent));
    // R4: the new intent's teamlead reads the intent it supersedes; a worker does not.
    w.work().delegate(&w.mc, &new, &w.n.me, None, None).unwrap();
    let lead = w.work().start_team(&wr(), &new).unwrap().unwrap();
    w.n.set_life(&lead, "running", false, None);
    let tl = w.n.caller_of(&w.n.stand_agent(&lead));
    assert_eq!(w.n.b.read(|v| work::show_intent(w.n.b, v, &tl, &old.intent)).unwrap().id, old.intent);
    let worker = w.n.put_agent(Role::Worker, &w.project, Some(&new), &w.n.me, &model("codex", None));
    let wc = w.n.caller_of(&worker);
    not_allowed(w.n.b.read(|v| work::show_intent(w.n.b, v, &wc, &old.intent)));
    // The old one is no longer draft or delegated.
    invalid(w.work().supersede(&w.mc, &old.intent, &new_intent("again"), None), "Abandoned");
}

#[test]
fn w16_split_needs_a_delegated_source() {
    let w = World::new();
    let draft = w.intent("draft");
    invalid(w.work().split(&w.mc, &draft, &new_intent("part")), "not delegated");
    let t = w.team("t");
    let part = w.work().split(&w.user, &t.intent, &new_intent("part")).unwrap();
    assert_eq!(intent_of(&w, &part).split_from.as_ref(), Some(&t.intent));
    not_allowed(w.work().split(&t.tl, &t.intent, &new_intent("x")));
}

// --- the team (X1, X2, X11, W13) ---

#[test]
fn x1_starts_a_team_once_with_project_state_current() {
    let w = World::new();
    let id = w.intent("one");
    // Not delegated, or delegated to another machine: nothing.
    assert_eq!(w.work().start_team(&wr(), &id).unwrap(), None);
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    // The gate: project state not current holds it back.
    w.n.flag("gate_closed", true);
    assert_eq!(w.work().start_team(&wr(), &id).unwrap(), None);
    assert_eq!(team_of(&w, &id), None);
    w.n.flag("gate_closed", false);
    assert_eq!(w.work().teams_to_start().unwrap(), vec![id.clone()]);
    let before = w.n.packets();
    let lead = w.work().start_team(&wr(), &id).unwrap().expect("a team to start");
    // The team and the teamlead's claim: one unit of this machine's stream.
    assert_eq!(w.n.packets(), (before.0, before.1 + 1));
    let team = team_of(&w, &id).unwrap();
    assert_eq!((team.state, team.lead.as_ref(), team.tried, &team.machine), (TeamState::Starting, Some(&lead), 0, &w.n.me));
    assert_eq!(w.n.teamleads(&id), vec![(lead.clone(), 1, Life::Starting)]);
    // Again: nothing more (a reaction is safe to run again).
    assert_eq!(w.work().start_team(&wr(), &id).unwrap(), None);
    assert!(w.work().teams_to_start().unwrap().is_empty());
    assert_eq!(w.n.teamleads(&id).len(), 1);
    // Only workriver itself runs it.
    not_allowed(w.work().start_team(&w.user, &id));
    not_allowed(w.work().start_team(&w.mc, &id));
    // A delegation to another machine starts nothing here.
    let elsewhere = w.intent("elsewhere");
    w.work().delegate(&w.mc, &elsewhere, &mid(B), None, None).unwrap();
    assert_eq!(w.work().start_team(&wr(), &elsewhere).unwrap(), None);
}

#[test]
fn x11_a_failed_launch_fails_the_team_and_w13_starts_it_again() {
    let w = World::new();
    let id = w.intent("one");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    let lead = w.work().start_team(&wr(), &id).unwrap().unwrap();
    // W13 before anything failed or stopped: refused.
    invalid(w.work().start_team_again(&w.user, &id), "neither closed nor stopped");
    w.launched(&id, Err("codex is not installed"));
    w.n.set_life(&lead, "stopped", false, None);
    let team = team_of(&w, &id).unwrap();
    assert_eq!((team.state, team.fail_reason.as_deref()), (TeamState::Failed, Some("codex is not installed")));
    // A teamlead or a worker may not start it again; the manager may.
    let worker = w.n.put_agent(Role::Worker, &w.project, Some(&id), &w.n.me, &model("codex", None));
    not_allowed(w.work().start_team_again(&w.n.caller_of(&worker), &id));
    assert_eq!(w.work().start_team_again(&w.mc, &id).unwrap(), 1);
    assert_eq!(intent_of(&w, &id).start_by, Some(StartBy::Agent(w.manager.id.clone())));
    // X1 acts on the raised try: the same teamlead, its next generation.
    assert_eq!(w.work().start_team(&wr(), &id).unwrap(), Some(lead.clone()));
    assert_eq!(w.n.teamleads(&id), vec![(lead, 2, Life::Starting)]);
    let team = team_of(&w, &id).unwrap();
    assert_eq!((team.state, team.tried, team.fail_reason), (TeamState::Starting, 1, None));
    w.launched(&id, Ok(()));
    assert_eq!(team_of(&w, &id).unwrap().state, TeamState::Working);
}

#[test]
fn w13_what_the_user_closed_only_the_user_starts_again() {
    let w = World::new();
    let t = w.team("one");
    w.n.set_life(&t.lead.id, "closed", true, Some(0));
    invalid(w.work().start_team_again(&w.mc, &t.intent), "only the user");
    // A raise by the manager (made before the user's close, say) does not start it either.
    w.n.set_life(&t.lead.id, "stopped", false, None);
    w.work().start_team_again(&w.mc, &t.intent).unwrap();
    w.n.set_life(&t.lead.id, "closed", true, Some(0));
    assert_eq!(w.work().start_team(&wr(), &t.intent).unwrap(), None);
    // The user's newer start does.
    assert_eq!(w.work().start_team_again(&w.user, &t.intent).unwrap(), 2);
    assert_eq!(w.work().start_team(&wr(), &t.intent).unwrap(), Some(t.lead.id.clone()));
    // The team was working: it stays working while its teamlead starts again.
    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Working);
}

#[test]
fn x2_stops_the_team_of_an_abandoned_intent_and_names_its_agents_to_close() {
    let w = World::new();
    let t = w.team("one");
    let (worker, _) = w.worker(&t, &model("codex", None));
    // Not abandoned: nothing.
    assert!(w.work().teams_to_stop().unwrap().is_empty());
    assert_eq!(w.work().stop_team(&wr(), &t.intent).unwrap(), Vec::new());
    w.work().abandon(&w.mc, &t.intent, None).unwrap();
    assert_eq!(w.work().teams_to_stop().unwrap(), vec![t.intent.clone()]);
    w.n.flag("gate_closed", true);
    assert!(w.work().stop_team(&wr(), &t.intent).unwrap().is_empty());
    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Working);
    w.n.flag("gate_closed", false);
    let mut close = w.work().stop_team(&wr(), &t.intent).unwrap();
    close.sort();
    let mut want = vec![t.lead.id.clone(), worker.id.clone()];
    want.sort();
    assert_eq!(close, want);
    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Stopped);
    assert!(w.work().stop_team(&wr(), &t.intent).unwrap().is_empty());
    not_allowed(w.work().stop_team(&w.user, &t.intent));
}

// --- lines (T2-T4) ---

#[test]
fn t2_a_line_names_its_repository_and_a_local_path_only_on_its_machine() {
    let w = World::new();
    let t = w.team("one");
    let before = w.n.packets();
    let remote = w.line(&t, Some(&w.remote));
    // data.md 2: a line is the team's machine's.
    assert_eq!(w.n.packets(), (before.0, before.1 + 1));
    let local = w.line(&t, Some(&w.local_here));
    let plain = w.line(&t, None);
    let lines = w.n.b.read(|v| work::lines(w.n.b, v, &t.tl, &t.intent)).unwrap();
    assert_eq!(lines.iter().map(|l| (l.id.clone(), l.no, l.repository.clone())).collect::<Vec<_>>(), vec![
        (remote, 1, Some(w.remote.clone())),
        (local, 2, Some(w.local_here.clone())),
        (plain, 3, None)
    ]);
    // A local path of another machine: refused, with the reason.
    let new = NewLine { title: "infra".into(), repository: Some(w.local_b.clone()), ..NewLine::default() };
    invalid(w.work().add_line(&t.tl, &t.intent, &new), "local path on machine");
    // A line that produces no code names no branch.
    let new = NewLine { title: "x".into(), branch: Some("b".into()), ..NewLine::default() };
    invalid(w.work().add_line(&t.tl, &t.intent, &new), "no repository");
    // A repository of another project: outside the teamlead's scope.
    let other = other_project(&w);
    let theirs = projects::add_repository(w.n.b, &w.here, &w.user, &other, "app", &projects::Source::Remote { url: "https://example.org/b.git".into() }).unwrap();
    not_allowed(w.work().add_line(&t.tl, &t.intent, &NewLine { title: "x".into(), repository: Some(theirs), ..NewLine::default() }));
    // Only the teamlead.
    let (_, wc) = w.worker(&t, &model("codex", None));
    for c in [&w.user, &w.mc, &wc] {
        not_allowed(w.work().add_line(c, &t.intent, &NewLine { title: "x".into(), ..NewLine::default() }));
    }
}

#[test]
fn w3_a_repository_with_an_open_line_is_neither_edited_nor_removed() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    let open_line = |v: &<workriver_store::Sqlite as Backend>::View<'_>, r: &workriver::ids::RepositoryId| work::open_line_in(w.n.b, v, r);
    invalid(projects::remove_repository(w.n.b, &w.here, &w.user, &w.remote, open_line), "is open");
    w.work().close_line(&t.tl, &line, "the handoff").unwrap();
    projects::remove_repository(w.n.b, &w.here, &w.user, &w.remote, open_line).unwrap();
    // A removed repository takes no new line, and an existing line's edit is refused.
    invalid(w.work().add_line(&t.tl, &t.intent, &NewLine { title: "x".into(), repository: Some(w.remote.clone()), ..NewLine::default() }), "removed");
    w.work().reopen_line(&t.tl, &line).unwrap();
    invalid(w.work().edit_line(&t.tl, &line, &LineEdit { branch: Some("b2".into()), ..LineEdit::default() }), "removed");
}

#[test]
fn t3_a_line_closes_with_a_handoff_to_the_manager_and_t4_reopens_it() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    w.work().edit_line(&t.tl, &line, &LineEdit { title: Some("renamed".into()), base: Some("main".into()), ..LineEdit::default() }).unwrap();
    invalid(w.work().close_line(&t.tl, &line, "  "), "handoff is empty");
    invalid(w.work().reopen_line(&t.tl, &line), "not closed");
    let msg = w.work().close_line(&t.tl, &line, "what was done").unwrap();
    let posted = w.n.posted("line_closed");
    assert_eq!(posted.len(), 1);
    assert_eq!((&posted[0].id, posted[0].recipient.as_deref(), posted[0].intent.as_ref(), posted[0].root.as_ref()), (&msg, Some("manager"), Some(&t.intent), None));
    let l = w.n.b.read(|v| work::lines(w.n.b, v, &w.user, &t.intent)).unwrap().remove(0);
    assert_eq!((l.title.as_str(), l.base.as_deref(), l.state, l.handoff.as_ref()), ("renamed", Some("main"), LineState::Closed, Some(&msg)));
    invalid(w.work().close_line(&t.tl, &line, "again"), "not open");
    invalid(w.work().drop_line(&t.tl, &line), "not open");
    w.work().reopen_line(&t.tl, &line).unwrap();
    w.work().drop_line(&t.tl, &line).unwrap();
    not_allowed(w.work().reopen_line(&w.mc, &line));
}

// --- tasks (T5-T11) ---

#[test]
fn t5_a_task_is_announced_and_its_thread_is_under_that_message() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    let first = w.task(&t, Kind::Implement, Some(&line));
    let before = w.n.packets();
    let new = NewTask { after: vec![first.clone(), first.clone()], ..new_task(Kind::Research, "look") };
    let second = w.work().add_task(&t.tl, &t.intent, &new).unwrap();
    assert_eq!(w.n.packets(), (before.0, before.1 + 1));
    let d = task_of(&w, &t.tl, &second).unwrap();
    let announced = w.n.posted("task_made");
    assert_eq!(announced.len(), 2);
    assert_eq!((&d.task.thread_root, announced[1].intent.as_ref(), announced[1].root.as_ref()), (&announced[1].id, Some(&t.intent), None));
    assert_eq!((d.task.no, d.task.state, d.after.clone()), (2, TaskState::Todo, vec![first.clone()]));
    // Only a review is blind or reviews.
    invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Implement, "x") }), "only a review");
    // A task of another intent cannot be named.
    let u = w.team("two");
    let theirs = w.task(&u, Kind::Implement, None);
    invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![theirs], ..new_task(Kind::Implement, "x") }), "another intent");
    // T5 is the teamlead's, for its own intent.
    let (_, wc) = w.worker(&t, &model("codex", None));
    for c in [&w.user, &w.mc, &wc, &u.tl] {
        not_allowed(w.work().add_task(c, &t.intent, &new_task(Kind::Implement, "x")));
    }
    w.work().edit_task(&t.tl, &second, &TaskEdit { text: Some("look harder".into()), ..TaskEdit::default() }).unwrap();
    assert_eq!(task_of(&w, &w.user, &second).unwrap().task.text, "look harder");
}

#[test]
fn t6_to_t9_a_task_is_assigned_started_and_delivered_with_a_note() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", Some("gpt-5")));
    let task = w.task(&t, Kind::Implement, None);
    // Unassigned: the worker cannot start it.
    not_allowed(w.work().start_task(&wc, &task));
    w.work().assign(&t.tl, &task, &worker.id).unwrap();
    w.work().start_task(&wc, &task).unwrap();
    invalid(w.work().start_task(&wc, &task), "not a task to start");
    // No note: refused. Findings are a review's.
    invalid(w.work().deliver(&wc, &task, &note(" ")), "delivery note is empty");
    let with_findings = Delivery { findings: vec![NewFinding { level: Level::P2, text: "x".into() }], ..note("done") };
    invalid(w.work().deliver(&wc, &task, &with_findings), "only a review");
    w.n.set_runs_model(&worker.id, Some("gpt-5-2026"));
    w.work().deliver(&wc, &task, &note("done, 12 passed")).unwrap();
    let d = task_of(&w, &w.user, &task).unwrap();
    let posted = w.n.posted("delivered");
    assert_eq!((posted.len(), posted[0].recipient.as_deref(), posted[0].root.as_ref()), (1, Some("teamlead"), Some(&d.task.thread_root)));
    assert_eq!((d.task.state, d.task.delivery.as_ref()), (TaskState::Delivered, Some(&posted[0].id)));
    // What it was started with and what the harness reported it ran.
    assert_eq!((d.task.asked, d.task.ran_model.as_deref()), (Some(model("codex", Some("gpt-5"))), Some("gpt-5-2026")));
    invalid(w.work().deliver(&wc, &task, &note("again")), "not doing");
    // A teamlead delivers what it holds; an unassigned task it starts becomes its own.
    let own = w.task(&t, Kind::Research, None);
    w.work().start_task(&t.tl, &own).unwrap();
    w.work().deliver(&t.tl, &own, &note("found it")).unwrap();
    // Not reported: none.
    assert_eq!(task_of(&w, &w.user, &own).unwrap().task.ran_model, None);
    // Another worker of the intent may not touch the first's task.
    let (_, other) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    w.work().assign(&t.tl, &task, &worker.id).unwrap();
    not_allowed(w.work().start_task(&other, &task));
    // An agent that is closed, of another intent, or a gate: not assigned.
    let u = w.team("two");
    let (stranger, _) = w.worker(&u, &model("codex", None));
    not_allowed(w.work().assign(&t.tl, &task, &stranger.id));
    let (gone, _) = w.worker(&t, &model("codex", None));
    w.n.set_life(&gone.id, "closed", false, None);
    invalid(w.work().assign(&t.tl, &task, &gone.id), "is closed");
    let gate = w.task(&t, Kind::Gate, None);
    invalid(w.work().assign(&t.tl, &gate, &worker.id), "gate");
}

#[test]
fn t9_a_review_delivers_its_findings_and_commit_and_t11_decides_them() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let (reviewer, rc) = w.worker(&t, &model("claude", None));
    let implement = w.delivered(&t, Kind::Implement, Some(&line), &worker.id, &wc, None);
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { line: Some(line.clone()), reviews: Some(implement.clone()), ..new_task(Kind::Review, "review") }).unwrap();
    w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    w.work().start_task(&rc, &review).unwrap();
    invalid(w.work().deliver(&rc, &review, &note("looked")), "reviewed commit is empty");
    let d = Delivery {
        note: "three findings".into(),
        findings: vec![NewFinding { level: Level::P1, text: "a".into() }, NewFinding { level: Level::P2, text: "b".into() }, NewFinding { level: Level::P3, text: "c".into() }],
        reviewed_sha: Some("abc123".into()),
    };
    let found = w.work().deliver(&rc, &review, &d).unwrap();
    let detail = task_of(&w, &w.user, &review).unwrap();
    assert_eq!((detail.task.reviewed_sha.as_deref(), detail.findings.len(), detail.findings[2].no), (Some("abc123"), 3, 3));
    // T11: the teamlead only; open only; the three decisions.
    not_allowed(w.work().decide(&rc, &found[0], FindingState::Accepted, None));
    not_allowed(w.work().decide(&w.mc, &found[0], FindingState::Accepted, None));
    invalid(w.work().decide(&t.tl, &found[0], FindingState::Open, None), "accepts, rejects or defers");
    w.work().decide(&t.tl, &found[0], FindingState::Accepted, Some("fix it")).unwrap();
    w.work().decide(&t.tl, &found[1], FindingState::Rejected, Some("not so")).unwrap();
    w.work().decide(&t.tl, &found[2], FindingState::Deferred, None).unwrap();
    invalid(w.work().decide(&t.tl, &found[0], FindingState::Rejected, None), "not open");
    // A fix: a task caused by an accepted finding, which then names it.
    invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { cause: Some(found[1].clone()), ..new_task(Kind::Implement, "fix") }), "not accepted");
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { cause: Some(found[0].clone()), line: Some(line), ..new_task(Kind::Implement, "fix") }).unwrap();
    let detail = task_of(&w, &w.user, &review).unwrap();
    assert_eq!(detail.findings.iter().map(|f| (f.state, f.fix_task.clone())).collect::<Vec<_>>(), vec![
        (FindingState::Accepted, Some(fix.clone())),
        (FindingState::Rejected, None),
        (FindingState::Deferred, None)
    ]);
    assert_eq!(task_of(&w, &w.user, &fix).unwrap().task.cause.as_ref(), Some(&found[0]));
}

#[test]
fn t10_evidence_and_notes_on_a_task_not_dropped() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    // Before it is the worker's: not its task.
    not_allowed(w.work().add_evidence(&wc, &task, "cargo test", "12 passed"));
    w.work().assign(&t.tl, &task, &worker.id).unwrap();
    w.work().add_evidence(&wc, &task, "cargo test", "12 passed").unwrap();
    w.work().add_evidence(&t.tl, &task, "cargo clippy", "clean").unwrap();
    w.work().add_note(&wc, &task, "the store needs a fix too").unwrap();
    let d = task_of(&w, &t.tl, &task).unwrap();
    assert_eq!(d.evidence.iter().map(|e| (e.command.as_str(), &e.by)).collect::<Vec<_>>(), vec![("cargo test", &worker.id), ("cargo clippy", &t.lead.id)]);
    assert_eq!(d.notes.len(), 1);
    not_allowed(w.work().add_note(&w.user, &task, "x"));
    not_allowed(w.work().add_note(&w.mc, &task, "x"));
    w.work().drop_task(&t.tl, &task).unwrap();
    invalid(w.work().add_note(&wc, &task, "late"), "dropped");
    invalid(w.work().drop_task(&t.tl, &task), "Dropped");
}

#[test]
fn a_blind_review_reaches_its_own_task_and_thread_only() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let (reviewer, rc) = w.worker(&t, &model("claude", None));
    let implement = w.delivered(&t, Kind::Implement, None, &worker.id, &wc, None);
    // An agent given a blind review while holding ordinary tasks.
    let ordinary = w.task(&t, Kind::Research, None);
    w.work().assign(&t.tl, &ordinary, &reviewer.id).unwrap();
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: Some(implement.clone()), ..new_task(Kind::Review, "blind review") }).unwrap();
    w.work().assign(&t.tl, &blind, &reviewer.id).unwrap();
    // Bound now, the reviewer is a blind worker (work answers the binding's fact).
    assert_eq!(w.n.bind(&rc).unwrap(), workriver::access::Who::BlindWorker);
    // A second undelivered blind review: refused.
    let another = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Review, "another") }).unwrap();
    invalid(w.work().assign(&t.tl, &another, &reviewer.id), "another undelivered blind review");
    // R8: a list returns that one task; another task is refused; its ordinary task too.
    let seen = w.n.b.read(|v| work::tasks(w.n.b, v, &rc, &t.intent)).unwrap();
    assert_eq!(seen.iter().map(|d| d.task.id.clone()).collect::<Vec<_>>(), vec![blind.clone()]);
    not_allowed(task_of(&w, &rc, &implement));
    not_allowed(w.work().start_task(&rc, &ordinary));
    // What it wrote itself, whole; the teamlead's evidence on it, not.
    w.work().start_task(&rc, &blind).unwrap();
    w.work().add_evidence(&rc, &blind, "read the diff", "two problems").unwrap();
    w.work().add_evidence(&t.tl, &blind, "the teamlead's", "x").unwrap();
    let mine = task_of(&w, &rc, &blind).unwrap();
    assert_eq!(mine.evidence.iter().map(|e| e.command.as_str()).collect::<Vec<_>>(), vec!["read the diff"]);
    assert_eq!(mine.task.reviews.as_ref(), Some(&implement));
    w.work().deliver(&rc, &blind, &Delivery { reviewed_sha: Some("abc".into()), ..note("done") }).unwrap();
    // After delivering, an ordinary worker again.
    assert_eq!(w.n.bind(&rc).unwrap(), workriver::access::Who::Worker);
    assert_eq!(task_of(&w, &rc, &implement).unwrap().task.id, implement);
}

// --- gates (X17, X5's part) ---

#[test]
fn x17_a_gate_waits_when_its_predecessors_are_delivered_and_x5_answers_it() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let before = w.task(&t, Kind::Implement, None);
    let gate = w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![before.clone()], ..new_task(Kind::Gate, "try it") }).unwrap();
    assert_eq!(w.work().gates_to_wait().unwrap(), vec![gate.clone()]);
    assert!(!w.work().make_gate_wait(&wr(), &gate).unwrap());
    w.work().assign(&t.tl, &before, &worker.id).unwrap();
    w.work().start_task(&wc, &before).unwrap();
    w.work().deliver(&wc, &before, &note("done")).unwrap();
    assert!(w.work().make_gate_wait(&wr(), &gate).unwrap());
    assert!(w.work().make_gate_wait(&wr(), &gate).unwrap());
    let posted = w.n.posted("gate_waits");
    assert_eq!((posted.len(), posted[0].recipient.as_deref()), (1, Some("user")));
    assert_eq!(task_of(&w, &w.user, &gate).unwrap().task.state, TaskState::Waiting);
    not_allowed(w.work().make_gate_wait(&w.user, &gate));
    // inputs' X5, in its unit: waiting → answered, with the answer.
    let answer = InputId::new();
    let me = w.n.me.clone();
    w.n.b.write(&Side::Machine(me), |u| work::answer_gate(w.n.b, u, &Principal::workriver(), &gate, GateResult::Pass, &answer)).unwrap();
    let d = task_of(&w, &w.user, &gate).unwrap();
    assert_eq!((d.task.state, d.task.result, d.task.answer), (TaskState::Answered, Some(GateResult::Pass), Some(answer.clone())));
    let again = w.n.b.write(&Side::Machine(w.n.me.clone()), |u| work::answer_gate(w.n.b, u, &Principal::workriver(), &gate, GateResult::Fail, &answer));
    invalid(again, "not a waiting gate");
}

#[test]
fn a_gate_whose_predecessor_was_dropped_does_not_wait_and_shows_it() {
    let w = World::new();
    let t = w.team("one");
    let before = w.task(&t, Kind::Implement, None);
    let gate = w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![before.clone()], ..new_task(Kind::Gate, "try it") }).unwrap();
    w.work().drop_task(&t.tl, &before).unwrap();
    assert!(!w.work().make_gate_wait(&wr(), &gate).unwrap());
    let d = task_of(&w, &t.tl, &gate).unwrap();
    assert_eq!((d.task.state, d.predecessor_dropped), (TaskState::Todo, true));
    // The teamlead may drop a gate.
    w.work().drop_task(&t.tl, &gate).unwrap();
}

// --- team finish (T1) and the fence ---

/// A team with everything settled, ready to finish: a delivered task, a closed line.
fn settled(w: &World) -> node::world::Team {
    let t = w.team("one");
    let line = w.line(&t, None);
    let task = w.task(&t, Kind::Research, None);
    w.work().start_task(&t.tl, &task).unwrap();
    w.work().deliver(&t.tl, &task, &note("done")).unwrap();
    w.work().close_line(&t.tl, &line, "the line's handoff").unwrap();
    t
}

#[test]
fn t1_team_finish_is_refused_until_everything_is_settled() {
    let w = World::new();
    let t = settled(&w);
    invalid(w.work().finish_team(&t.tl, &t.intent, ""), "handoff is empty");
    // An open task; a waiting gate.
    let open = w.task(&t, Kind::Implement, None);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "Todo");
    w.work().drop_task(&t.tl, &open).unwrap();
    let gate = w.task(&t, Kind::Gate, None);
    assert!(w.work().make_gate_wait(&wr(), &gate).unwrap());
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "Waiting");
    w.work().drop_task(&t.tl, &gate).unwrap();
    // An open line.
    let line = w.line(&t, None);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "is open");
    w.work().drop_line(&t.tl, &line).unwrap();
    // A pending approval.
    w.n.flag(&format!("pending:{}", t.intent), true);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "pending");
    w.n.flag(&format!("pending:{}", t.intent), false);
    // A live worker; a launch under way.
    let (worker, _) = w.worker(&t, &model("codex", None));
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "not closed");
    w.n.set_life(&worker.id, "starting", false, None);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "Starting");
    w.n.set_life(&worker.id, "closed", false, None);
    // A merge request with no result and not withdrawn.
    let code = w.line(&t, Some(&w.remote));
    w.work().close_line(&t.tl, &code, "h").unwrap();
    let request = w.merges().request(&t.tl, &code, "feat/x", "c0ffee").unwrap();
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "merge request");
    w.merges().withdraw(&t.tl, &request).unwrap();
    // Only the teamlead.
    not_allowed(w.work().finish_team(&w.mc, &t.intent, "h"));
    not_allowed(w.work().finish_team(&w.user, &t.intent, "h"));
    let before = w.n.packets();
    let msg = w.work().finish_team(&t.tl, &t.intent, "what the team did").unwrap();
    assert_eq!(w.n.packets(), (before.0, before.1 + 1));
    let posted = w.n.posted("team_finished");
    assert_eq!((posted.len(), &posted[0].id, posted[0].recipient.as_deref(), posted[0].root.as_ref()), (1, &msg, Some("manager"), None));
    let team = team_of(&w, &t.intent).unwrap();
    assert_eq!((team.state, team.handoff), (TeamState::Finished, Some(msg)));
}

#[test]
fn after_team_finish_everything_that_adds_work_is_fenced() {
    let w = World::new();
    let t = settled(&w);
    let (worker, _) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    w.work().assign(&t.tl, &task, &worker.id).unwrap();
    let code = w.line(&t, Some(&w.remote));
    w.work().close_line(&t.tl, &code, "h").unwrap();
    w.work().drop_task(&t.tl, &task).unwrap();
    let todo = w.task(&t, Kind::Research, None);
    w.work().drop_task(&t.tl, &todo).unwrap();
    w.n.set_life(&worker.id, "closed", false, None);
    w.work().finish_team(&t.tl, &t.intent, "done").unwrap();
    invalid(w.work().add_task(&t.tl, &t.intent, &new_task(Kind::Implement, "late")), "not working");
    invalid(w.work().add_line(&t.tl, &t.intent, &NewLine { title: "late".into(), ..NewLine::default() }), "not working");
    invalid(w.work().reopen_line(&t.tl, &code), "not working");
    invalid(w.work().assign(&t.tl, &todo, &worker.id), "not working");
    invalid(w.work().start_task(&t.tl, &todo), "not working");
    invalid(w.merges().request(&t.tl, &code, "feat/x", "c0ffee"), "not working");
    invalid(w.work().finish_team(&t.tl, &t.intent, "again"), "not working");
    // Nothing starts a finished team again.
    w.n.set_life(&t.lead.id, "stopped", false, None);
    assert_eq!(w.work().start_team(&wr(), &t.intent).unwrap(), None);
}

#[test]
fn a_finish_and_a_launch_one_wins_in_either_order() {
    // The launch first: its row is written `starting` before it spawns, and refuses the finish.
    let w = World::new();
    let t = settled(&w);
    let (worker, _) = w.worker(&t, &model("codex", None));
    w.n.set_life(&worker.id, "starting", false, None);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "not closed");
    // The finish first: the fence refuses what adds work after it.
    let w = World::new();
    let t = settled(&w);
    w.work().finish_team(&t.tl, &t.intent, "h").unwrap();
    invalid(w.work().add_task(&t.tl, &t.intent, &new_task(Kind::Implement, "x")), "not working");
}

// --- intent done (W17) ---

#[test]
fn w17_intent_done_needs_the_finished_team_its_handoff_here_every_agent_closed_and_no_approval() {
    let w = World::new();
    let t = settled(&w);
    not_allowed(w.work().done(&t.tl, &t.intent, None));
    invalid(w.work().done(&w.mc, &t.intent, None), "has not finished");
    let handoff = w.work().finish_team(&t.tl, &t.intent, "done").unwrap();
    // The handoff without its order row here.
    w.n.set_ordered(&handoff, false);
    w.n.set_life(&t.lead.id, "closed", false, None);
    invalid(w.work().done(&w.mc, &t.intent, None), "order row");
    w.n.set_ordered(&handoff, true);
    // An agent not closed.
    w.n.set_life(&t.lead.id, "running", false, None);
    invalid(w.work().done(&w.mc, &t.intent, None), "not closed");
    w.n.set_life(&t.lead.id, "closed", false, None);
    // A pending approval; a copy not based.
    w.n.flag(&format!("pending:{}", t.intent), true);
    invalid(w.work().done(&w.mc, &t.intent, None), "pending");
    w.n.flag(&format!("pending:{}", t.intent), false);
    w.n.flag(&format!("stale:{}", w.n.me), true);
    invalid(w.work().done(&w.mc, &t.intent, None), "not based");
    w.n.flag(&format!("stale:{}", w.n.me), false);
    let before = w.n.packets();
    w.work().done(&w.mc, &t.intent, Some("shipped")).unwrap();
    assert_eq!(w.n.packets(), (before.0 + 1, before.1));
    assert_eq!(intent_of(&w, &t.intent).state, IntentState::Done);
    invalid(w.work().done(&w.mc, &t.intent, None), "not delegated");
    // A draft is never done, only abandoned.
    let draft = w.intent("draft");
    invalid(w.work().done(&w.user, &draft, None), "not delegated");
}

// --- the rest of permissions.md section 5, and the reads ---

#[test]
fn section_5_is_refused_for_an_agent_whose_row_is_on_another_machine() {
    let w = World::new();
    let t = w.team("one");
    let task = w.task(&t, Kind::Implement, None);
    let far = w.n.put_agent(Role::Teamlead, &w.project, Some(&t.intent), &mid(B), &model("codex", None));
    let fc = w.n.caller_of(&far);
    invalid(w.work().add_task(&fc, &t.intent, &new_task(Kind::Implement, "x")), "not on this machine");
    invalid(w.work().drop_task(&fc, &task), "not on this machine");
    invalid(w.work().finish_team(&fc, &t.intent, "h"), "not on this machine");
}

#[test]
fn reads_r4_to_r7_in_their_scopes() {
    let w = World::new();
    let t = w.team("one");
    let u = w.team("two");
    let task = w.task(&t, Kind::Implement, None);
    let (_, wc) = w.worker(&t, &model("codex", None));
    let (_, uc) = w.worker(&u, &model("codex", None));
    for c in [&w.user, &w.mc, &t.tl, &wc] {
        assert_eq!(w.n.b.read(|v| work::show_intent(w.n.b, v, c, &t.intent)).unwrap().id, t.intent);
        assert!(w.n.b.read(|v| work::show_team(w.n.b, v, c, &t.intent)).unwrap().is_some());
        assert!(w.n.b.read(|v| work::lines(w.n.b, v, c, &t.intent)).is_ok());
        assert_eq!(w.n.b.read(|v| work::tasks(w.n.b, v, c, &t.intent)).unwrap().len(), 1);
        assert!(task_of(&w, c, &task).is_ok());
    }
    // A worker or a teamlead of another intent: outside its scope (substitution).
    for c in [&u.tl, &uc] {
        not_allowed(w.n.b.read(|v| work::show_intent(w.n.b, v, c, &t.intent)));
        not_allowed(w.n.b.read(|v| work::show_team(w.n.b, v, c, &t.intent)));
        not_allowed(w.n.b.read(|v| work::lines(w.n.b, v, c, &t.intent)));
        not_allowed(w.n.b.read(|v| work::tasks(w.n.b, v, c, &t.intent)));
        not_allowed(task_of(&w, c, &task));
    }
    // The list of a project's intents: the user and its manager only.
    not_allowed(w.n.b.read(|v| work::intents(w.n.b, v, &t.tl, &w.project)));
    let peer = w.n.peer_caller(B);
    not_allowed(w.n.b.read(|v| work::show_intent(w.n.b, v, &peer, &t.intent)));
    not_allowed(w.n.b.read(|v| work::show_intent(w.n.b, v, &wr(), &t.intent)));
}

#[test]
fn work_answers_the_facts_others_ask_of_it() {
    let w = World::new();
    let t = w.team("one");
    let draft = w.intent("draft");
    w.n.b
        .read(|v| {
            assert_eq!(work::intent_project(w.n.b, v, &t.intent)?, Some(w.project.clone()));
            assert_eq!(work::intent_machine(w.n.b, v, &t.intent)?, Some(w.n.me.clone()));
            assert_eq!(work::intent_machine(w.n.b, v, &draft)?, None);
            assert_eq!(work::blind_task(w.n.b, v, &t.lead.id)?, None);
            Ok::<_, workriver_unit::Fault>(())
        })
        .unwrap();
    // projects' W18 names an intent of the project through work's read.
    projects::add_todo(w.n.b, &w.here, &w.mc, &w.project, Some(&t.intent), "later", |v, i| work::intent_project(w.n.b, v, i)).unwrap();
}
