//! `work` through its outward functions over the real SQLite backend: permissions.md
//! W8-W17, T1-T11, X1, X2, X17 and the team's part of X11, the reads R4-R8, each allowed in
//! its state and refused for other principals, outside its scope and outside its state;
//! data.md 2's writer of each record; README 5.1-5.5 (README 9.1 items 7-11, 14, 31).

mod node;

use node::world::*;
use node::*;
use workriver::access::{Caller, Error, Role};
use workriver::ids::{AgentId, FindingId, Fresh, InputId, IntentId, TaskId};
use workriver::projects::{self, Here, NewProject};
use workriver::work::{self, *};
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

fn intent_of(w: &World, id: &IntentId) -> Intent {
    w.n.b.read(|v| work::show_intent(w.n.b, v, &w.user, id)).unwrap()
}

/// The intent's teamlead: the row made with the intent (data.md 6.1).
fn lead_of(w: &World, id: &IntentId) -> AgentId {
    w.n.b.read(|v| workriver::agents::role(w.n.b, v, &w.project, Some(id))).unwrap().expect("the teamlead's row").id
}

/// Who wrote each close of `agent`, in the order written: `workriver` for workriver's own.
fn closes_of(w: &World, agent: &AgentId) -> Vec<String> {
    let raw = w.n.raw();
    let mut q = raw.prepare(r#"SELECT "by" FROM delivery WHERE kind = 'close' AND agent_id = ?1 ORDER BY no"#).unwrap();
    q.query_map([agent.as_str()], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

fn team_of(w: &World, id: &IntentId) -> Option<work::Team> {
    w.n.b.read(|v| work::show_team(w.n.b, v, &w.user, id)).unwrap()
}

fn task_of(w: &World, c: &Calling, id: &TaskId) -> Result<TaskDetail, Error> {
    w.n.b.read(|v| work::show_task(w.n.b, v, w.n.others, c, id))
}

fn wr() -> Calling {
    Caller::workriver()
}

fn other_project(w: &World) -> workriver::ids::ProjectId {
    let new = NewProject { title: "two".into(), manager: model("claude", None), lead: model("codex", None) };
    projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &new).unwrap()
}

// --- intents (W8-W17) ---

#[test]
fn w8_the_user_or_the_manager_makes_an_intent_in_the_project_stream() {
    let w = World::new();
    let notices = node::Notices::default();
    let s = notices.clone();
    work::watch(w.n.b, Box::new(move || s.heard()));
    let one = w.work().add_intent(&w.user, &w.project, &new_intent("one")).unwrap();
    let two = w.work().add_intent(&w.mc, &w.project, &new_intent("two")).unwrap();
    assert_eq!(notices.take(), 2);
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
    // A project archived.
    projects::archive_project(w.n.b, &w.user, &other).unwrap();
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
    workriver::agents::remove_machine(w.n.b, &w.user, &w.n.me, &mid(B)).unwrap();
    invalid(w.work().delegate(&w.mc, &id, &mid(B), None, None), "not registered");
    w.work().delegate(&w.mc, &id, &w.n.me, None, Some("the note")).unwrap();
    let i = intent_of(&w, &id);
    assert_eq!((i.title.as_str(), i.rank, i.state, i.machine.as_ref()), ("one, better", 7, IntentState::Delegated, Some(&w.n.me)));
    assert_eq!((i.lead, i.brief.as_deref()), (model("claude", Some("opus")), Some("the note")));
    // W10 and W12 only in a draft; W9 and W11 also delegated, not after it ended.
    invalid(w.work().set_lead(&w.mc, &id, &model("codex", None)), "not a draft");
    invalid(w.work().delegate(&w.mc, &id, &w.n.me, None, None), "not a draft");
    w.work().rank_intent(&w.mc, &id, 3).unwrap();
    let _ = w.work().abandon(&w.mc, &id, Some("no longer")).unwrap();
    invalid(w.work().edit_intent(&w.mc, &id, &edit), "Abandoned");
    invalid(w.work().rank_intent(&w.mc, &id, 1), "Abandoned");
    invalid(w.work().abandon(&w.mc, &id, None), "Abandoned");
    // A teamlead or a worker may not.
    let t = w.team("t");
    not_allowed(w.work().edit_intent(&t.tl, &t.intent, &edit));
    not_allowed(w.work().rank_intent(&t.tl, &t.intent, 1));
}

/// W11 bounds a rank as W18 does (`projects::MOST_RANK`); a new intent after one ranked at
/// the bound is made as ever.
#[test]
fn w11_a_rank_beyond_the_bound_is_refused() {
    let w = World::new();
    let id = w.intent("one");
    for rank in [projects::MOST_RANK + 1, -projects::MOST_RANK - 1, i64::MAX, i64::MIN] {
        match w.work().rank_intent(&w.mc, &id, rank) {
            Err(Error::Invalid(why)) => assert_eq!(why.code(), "rank.out_of_range", "{rank}: {why:?}"),
            other => panic!("{rank}: {other:?} is not refused as out of range"),
        }
    }
    assert_eq!(intent_of(&w, &id).rank, 1, "a refused rank writes nothing");
    w.work().rank_intent(&w.mc, &id, -projects::MOST_RANK).unwrap();
    w.work().rank_intent(&w.mc, &id, projects::MOST_RANK).unwrap();
    assert_eq!(intent_of(&w, &id).rank, projects::MOST_RANK);
    let two = w.intent("two");
    assert_eq!(intent_of(&w, &two).rank, 2);
}

#[test]
fn w15_superseding_is_one_unit_and_the_new_teamlead_reads_the_old_intent() {
    let w = World::new();
    let old = w.team("old");
    let first_task = w.task(&old, Kind::Research, None);
    assert_eq!(task_of(&w, &old.tl, &first_task).unwrap().task.no, 1);
    let new = w.work().supersede(&w.mc, &old.intent, &new_intent("new"), Some("wrong machine")).unwrap();
    assert_eq!(intent_of(&w, &old.intent).state, IntentState::Abandoned);
    assert_eq!(intent_of(&w, &new).supersedes.as_ref(), Some(&old.intent));
    // R4: the new intent's teamlead reads the intent it supersedes; a worker does not.
    w.work().delegate(&w.mc, &new, &w.n.me, None, None).unwrap();
    w.pass();
    let lead = lead_of(&w, &new);
    assert_eq!(w.n.teamleads(&new), vec![(lead.clone(), 1, Life::Starting)], "X1 claimed it");
    w.n.set_life(&lead, "running", false);
    let tl = w.n.caller_of(&w.n.stand_agent(&lead));
    assert_eq!(w.n.b.read(|v| work::show_intent(w.n.b, v, &tl, &old.intent)).unwrap().id, old.intent);
    let worker = w.n.put_agent(Role::Worker, &w.project, Some(&new), &w.n.me, &model("codex", None));
    let wc = w.n.caller_of(&worker);
    not_allowed(w.n.b.read(|v| work::show_intent(w.n.b, v, &wc, &old.intent)));
    w.launched(&new, Ok(()));
    let task = w.work().add_task(&tl, &new, &new_task(Kind::Research, "retry")).unwrap();
    assert_eq!(task_of(&w, &tl, &task).unwrap().task.no, 1);
    assert_ne!(task, first_task);
    let split = w.work().split(&w.mc, &new, &new_intent("part")).unwrap();
    let current = w.work().supersede(&w.mc, &new, &new_intent("third attempt"), None).unwrap();
    let _ = w.work().abandon(&w.mc, &split, None).unwrap(); // An abandoned intent with no successor still appears.
    let current_row = intent_of(&w, &current);
    assert_eq!(current_row.supersedes.as_ref(), Some(&new));
    assert_eq!((intent_of(&w, &old.intent).no, intent_of(&w, &new).no, current_row.no, intent_of(&w, &split).no), (1, 1, 1, 2));
    let all = w.n.b.read(|v| work::intents(w.n.b, v, &w.user, &w.project)).unwrap();
    assert_eq!(all, [current_row, intent_of(&w, &split)]);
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
fn x1_starts_a_team_once() {
    let w = World::new();
    let id = w.intent("one");
    let lead = lead_of(&w, &id);
    // Not delegated: nothing.
    w.pass();
    assert_eq!((team_of(&w, &id), w.n.teamleads(&id)), (None, vec![(lead.clone(), 0, Life::Closed)]));
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    let team = team_of(&w, &id).unwrap();
    assert_eq!((team.state, team.tried, &team.machine), (TeamState::Starting, 0, &w.n.me));
    assert_eq!(w.n.teamleads(&id), vec![(lead.clone(), 1, Life::Starting)]);
    // Again: nothing more (a reaction is safe to run again).
    w.pass();
    assert_eq!(team_of(&w, &id), Some(team));
    assert_eq!(w.n.teamleads(&id), vec![(lead, 1, Life::Starting)]);
    // A delegation to another machine starts nothing here.
    let elsewhere = w.intent("elsewhere");
    w.n.work(&Here { me: mid(B) }).delegate(&w.mc, &elsewhere, &mid(B), None, None).unwrap();
    w.pass();
    assert_eq!((team_of(&w, &elsewhere), w.n.teamleads(&elsewhere)), (None, vec![(lead_of(&w, &elsewhere), 0, Life::Closed)]));
}

#[test]
fn x11_a_failed_launch_fails_the_team_and_w13_starts_it_again() {
    let w = World::new();
    let id = w.intent("one");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    let lead = lead_of(&w, &id);
    // W13 before anything failed or stopped: refused.
    invalid(w.work().start_team_again(&w.user, &id), "neither closed nor stopped");
    w.launched(&id, Err("codex is not installed"));
    w.n.set_life(&lead, "stopped", false);
    let team = team_of(&w, &id).unwrap();
    assert_eq!((team.state, team.fail_reason.as_deref()), (TeamState::Failed, Some("codex is not installed")));
    // Nothing starts a failed team by itself.
    w.pass();
    assert_eq!(w.n.teamleads(&id), vec![(lead.clone(), 1, Life::Stopped)]);
    // A teamlead or a worker may not start it again; the manager may.
    let worker = w.n.put_agent(Role::Worker, &w.project, Some(&id), &w.n.me, &model("codex", None));
    not_allowed(w.work().start_team_again(&w.n.caller_of(&worker), &id));
    assert_eq!(w.work().start_team_again(&w.mc, &id).unwrap(), 1);
    assert_eq!(intent_of(&w, &id).start_by, Some(By::Agent(w.manager.id.clone())));
    // X1 acts on the raised try: the same teamlead, its next generation.
    w.pass();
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
    w.n.set_life(&t.lead.id, "closed", true);
    invalid(w.work().start_team_again(&w.mc, &t.intent), "only the user");
    // A raise by the manager (made before the user's close, say) does not start it either.
    w.n.set_life(&t.lead.id, "stopped", false);
    w.work().start_team_again(&w.mc, &t.intent).unwrap();
    w.n.set_life(&t.lead.id, "closed", true);
    w.pass();
    assert_eq!(w.n.teamleads(&t.intent), vec![(t.lead.id.clone(), 1, Life::Closed)]);
    // The user's newer start does.
    assert_eq!(w.work().start_team_again(&w.user, &t.intent).unwrap(), 2);
    w.pass();
    assert_eq!(w.n.teamleads(&t.intent), vec![(t.lead.id.clone(), 2, Life::Starting)]);
    // The team was working: it stays working while its teamlead starts again.
    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Working);
}

#[test]
fn x1_a_teamlead_the_user_closed_is_not_started_again_when_its_close_has_ended_effect_and_a_newer_request_starts_it() {
    let w = World::new();
    let t = w.team("one");
    // A request not taken up yet (the manager's, while the teamlead was stopped): the user's
    // close takes the mark up to it.
    w.n.set_life(&t.lead.id, "stopped", false);
    w.work().start_team_again(&w.mc, &t.intent).unwrap();
    w.n.set_life(&t.lead.id, "closed", true);
    let state: String = w.n.raw().query_row("SELECT state FROM delivery WHERE kind = 'close' AND agent_id = ?1", [t.lead.id.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(state, "effect", "the close has ended: no read of the closes not ended sees it");
    let generation = w.n.row_of(&t.lead.id).generation;
    w.pass();
    assert_eq!(w.n.row_of(&t.lead.id).generation, generation, "the mark: no request is newer than the user's close");
    // The user's request, newer than the close, starts it.
    w.work().start_team_again(&w.user, &t.intent).unwrap();
    w.pass();
    assert_eq!(w.n.row_of(&t.lead.id).generation, generation + 1, "a start request newer than the close starts it");
}

#[test]
fn x2_stops_the_team_of_an_abandoned_intent_and_closes_its_agents() {
    let w = World::new();
    let t = w.team("one");
    let (worker, _) = w.worker(&t, &model("codex", None));
    // Not abandoned: nothing.
    w.pass();
    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Working);
    assert!(closes_of(&w, &t.lead.id).is_empty() && closes_of(&w, &worker.id).is_empty());
    let _ = w.work().abandon(&w.mc, &t.intent, None).unwrap();
    // One pass: the team is stopped, then each of its agents not closed gets workriver's
    // close, each in its own unit.
    w.pass();
    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Stopped);
    assert_eq!((closes_of(&w, &t.lead.id), closes_of(&w, &worker.id)), (vec!["workriver".to_string()], vec!["workriver".to_string()]));
    // The closes are found again from the rows: run again, nothing is closed twice.
    w.pass();
    assert_eq!((closes_of(&w, &t.lead.id).len(), closes_of(&w, &worker.id).len()), (1, 1));
}

// --- lines (T2-T4) ---

#[test]
fn t2_a_line_names_its_repository_and_a_local_path_only_on_its_machine() {
    let w = World::new();
    let t = w.team("one");
    let remote = w.line(&t, Some(&w.remote));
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
    let theirs = projects::add_repository(w.n.b, &w.user, &other, "app", &projects::Source::Remote { url: "https://example.org/b.git".into() }).unwrap();
    not_allowed(w.work().add_line(&t.tl, &t.intent, &NewLine { title: "x".into(), repository: Some(theirs), ..NewLine::default() }));
    // Only the teamlead.
    let (_, wc) = w.worker(&t, &model("codex", None));
    for c in [&w.user, &w.mc, &wc] {
        not_allowed(w.work().add_line(c, &t.intent, &NewLine { title: "x".into(), ..NewLine::default() }));
    }
}

#[test]
fn t2_a_lines_branch_is_its_own_and_named_by_its_kind() {
    let w = World::new();
    let t = w.team("one");
    let line = |branch: &str, base: Option<&str>| NewLine { title: "x".into(), repository: Some(w.remote.clone()), branch: Some(branch.into()), base: base.map(str::to_string), ..NewLine::default() };
    // add: never its base (nor the base's upstream), and feat/, fix/, chore/ or spike/ and a name.
    invalid(w.work().add_line(&t.tl, &t.intent, &line("main", Some("main"))), "must not be its base");
    invalid(w.work().add_line(&t.tl, &t.intent, &line("feat/a", Some("origin/feat/a"))), "must not be its base");
    for bad in ["topic", "feat/", "feature/a", "main"] {
        invalid(w.work().add_line(&t.tl, &t.intent, &line(bad, None)), "feat/, fix/, chore/ or spike/");
    }
    let mut made = Vec::new();
    for good in ["feat/a", "fix/b", "chore/c", "spike/d"] {
        made.push(w.work().add_line(&t.tl, &t.intent, &line(good, Some("main"))).unwrap());
    }
    // edit: the same, against the line's base as it would be after the edit.
    let l = &made[0];
    invalid(w.work().edit_line(&t.tl, l, &LineEdit { branch: Some("main".into()), ..LineEdit::default() }), "must not be its base");
    invalid(w.work().edit_line(&t.tl, l, &LineEdit { base: Some("feat/a".into()), ..LineEdit::default() }), "must not be its base");
    invalid(w.work().edit_line(&t.tl, l, &LineEdit { branch: Some("wip".into()), ..LineEdit::default() }), "feat/, fix/, chore/ or spike/");
    w.work().edit_line(&t.tl, l, &LineEdit { branch: Some("fix/a".into()), base: Some("develop".into()), ..LineEdit::default() }).unwrap();
    let now = w.n.b.read(|v| work::show_line(w.n.b, v, &t.tl, l)).unwrap();
    assert_eq!((now.branch.as_deref(), now.base.as_deref()), (Some("fix/a"), Some("develop")));
}

#[test]
fn w3_a_repository_with_an_open_line_is_neither_edited_nor_removed() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    let open_line = |v: &<workriver::store::Sqlite as Backend>::View<'_>, r: &workriver::ids::RepositoryId| work::open_line_in(w.n.b, v, r);
    invalid(projects::remove_repository(w.n.b, &w.user, &w.remote, open_line), "is open");
    let _ = w.work().close_line(&t.tl, &line, "the handoff").unwrap();
    projects::remove_repository(w.n.b, &w.user, &w.remote, open_line).unwrap();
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
    let new = NewTask { after: vec![first.clone(), first.clone()], ..new_task(Kind::Research, "look") };
    let second = w.work().add_task(&t.tl, &t.intent, &new).unwrap();
    let d = task_of(&w, &t.tl, &second).unwrap();
    let announced = w.n.posted("task_made");
    assert_eq!(announced.len(), 2);
    assert_eq!(d.task.title, "look");
    assert_eq!(announced[1].text, "A task was created.");
    assert_eq!((&d.task.thread_root, announced[1].intent.as_ref(), announced[1].root.as_ref()), (&announced[1].id, Some(&t.intent), None));
    assert_eq!((d.task.no, d.task.state, d.after.clone()), (2, TaskState::Todo, vec![first.clone()]));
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

/// The kinds of task and their sub-kinds, as the present version has them (its `prepare_task`
/// and `shape`): a review with no reviewer is a code review, a gate says its kind, the others
/// have none; what may be done blind; only a review reviews.
#[test]
fn t5_a_task_is_of_a_kind_and_a_review_and_a_gate_of_a_kind_of_their_own() {
    let w = World::new();
    let t = w.team("one");
    let add = |kind, subkind: Option<&str>, blind| w.work().add_task(&t.tl, &t.intent, &NewTask { subkind: subkind.map(str::to_string), blind, ..new_task(kind, "x") });
    let stored = |id: &TaskId| {
        let d = task_of(&w, &w.user, id).unwrap().task;
        (d.kind, d.subkind)
    };
    for (kind, given, kept) in [
        (Kind::Implement, None, None),
        (Kind::Design, None, None),
        (Kind::Research, None, None),
        (Kind::Tests, None, None),
        (Kind::Review, None, Some("code-review")),
        (Kind::Review, Some("code-review"), Some("code-review")),
        (Kind::Review, Some("security-review"), Some("security-review")),
        (Kind::Review, Some("architecture-review"), Some("architecture-review")),
        (Kind::Gate, Some("deploy"), Some("deploy")),
        (Kind::Gate, Some("test"), Some("test")),
        (Kind::Gate, Some("decide"), Some("decide")),
    ] {
        assert_eq!(stored(&add(kind, given, false).unwrap()), (kind, kept.map(str::to_string)));
    }
    invalid(add(Kind::Gate, None, false), "a gate needs its kind: deploy, test or decide");
    invalid(add(Kind::Gate, Some("code-review"), false), "a gate's kind is deploy, test or decide, not \"code-review\"");
    invalid(add(Kind::Review, Some("decide"), false), "a review's kind is code-review, security-review or architecture-review, not \"decide\"");
    for kind in [Kind::Implement, Kind::Design, Kind::Research, Kind::Tests] {
        invalid(add(kind, Some("test"), false), "only a review or a gate has a kind of its own");
    }
    for kind in [Kind::Review, Kind::Tests, Kind::Research, Kind::Design] {
        let id = add(kind, None, true).unwrap();
        assert!(task_of(&w, &w.user, &id).unwrap().task.blind, "{kind:?}");
    }
    for (kind, subkind) in [(Kind::Implement, None), (Kind::Gate, Some("test"))] {
        invalid(add(kind, subkind, true), "blind is for looking at work without being told about it: a review, tests, research or design task");
    }
    let of = w.task(&t, Kind::Implement, None);
    invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { reviews: Some(of), ..new_task(Kind::Tests, "x") }), "only a review reviews a task");
}

/// Who made a task, when it was made, started and delivered: written by those operations and
/// by no later one.
#[test]
fn a_task_says_who_made_it_and_when_it_was_started_and_delivered() {
    let w = World::new();
    let t = w.team("one");
    let task = w.task(&t, Kind::Implement, None);
    let at = || {
        let d = task_of(&w, &w.user, &task).unwrap().task;
        (d.made_by, d.times.made, d.times.started, d.times.delivered)
    };
    let (by, made, started, delivered) = at();
    assert_eq!((by, started, delivered), (Some(By::Agent(t.lead.id.clone())), None, None));
    w.work().start_task(&t.tl, &task).unwrap();
    let (_, _, started, delivered) = at();
    assert!(started.as_ref() >= Some(&made) && delivered.is_none(), "{made} {started:?}");
    w.work().deliver(&t.tl, &task, &note("done")).unwrap();
    let after = at();
    assert!(after.2 == started && after.3 >= started, "{after:?}");
    // Delivered, what it asks is not rewritten: none of them changes.
    invalid(w.work().edit_task(&t.tl, &task, &TaskEdit { title: Some("another".into()), ..TaskEdit::default() }), "workriver task note");
    assert_eq!(at(), after);
    // One dropped before it was started has neither.
    let dropped = w.task(&t, Kind::Implement, None);
    w.work().drop_task(&t.tl, &dropped, "not needed").unwrap();
    let d = task_of(&w, &w.user, &dropped).unwrap().task;
    assert_eq!((d.times.started, d.times.delivered), (None, None));
}

/// Tests report what they found as a review does, and may name the commit they ran on; a
/// design and research have neither.
#[test]
fn t9_tests_deliver_findings_and_need_no_commit_and_a_design_has_neither() {
    let w = World::new();
    let t = w.team("one");
    let found = || Delivery { findings: vec![finding(Level::P2, "it fails twice")], ..note("ran them") };
    let started = |kind| {
        let id = w.task(&t, kind, None);
        w.work().start_task(&t.tl, &id).unwrap();
        id
    };
    let tests = started(Kind::Tests);
    invalid(w.work().deliver(&t.tl, &tests, &Delivery { reviewed_sha: Some("HEAD".into()), ..found() }), "the commit the tests ran on must be a full id");
    let ids = w.work().deliver(&t.tl, &tests, &found()).unwrap();
    // Decided and followed by its fix, as a review's.
    w.work().decide(&t.tl, &ids[0], FindingState::Accepted, Some("right")).unwrap();
    w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![ids[0].clone()], ..new_task(Kind::Implement, "fix") }).unwrap();
    for kind in [Kind::Implement, Kind::Design, Kind::Research] {
        let id = started(kind);
        invalid(w.work().deliver(&t.tl, &id, &found()), "findings belong to a review or tests task; record a review task and deliver them there");
        invalid(w.work().deliver(&t.tl, &id, &Delivery { reviewed_sha: Some(sha("a")), ..note("done") }), "only a review or tests task names a commit");
        invalid(w.work().deliver(&t.tl, &id, &note(" ")), "delivery note is empty");
        w.work().deliver(&t.tl, &id, &note("done")).unwrap();
    }
}

/// A worker made for blind tests, design or research has a blind reviewer's bounds (R8), for
/// its whole life.
#[test]
fn a_blind_task_of_each_kind_has_a_worker_of_its_own_that_reaches_nothing_else() {
    for kind in [Kind::Review, Kind::Tests, Kind::Design, Kind::Research] {
        let w = World::new();
        let t = w.team("one");
        w.installed(&["claude"]);
        let other = w.task(&t, Kind::Implement, None);
        let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, after: vec![other.clone()], ..new_task(kind, "blind") }).unwrap();
        let (worker, _) = w.worker(&t, &model("codex", None));
        invalid(w.work().assign(&t.tl, &blind, &worker.id), "only to a worker made for it");
        invalid(w.work().start_task(&t.tl, &blind), "never takes a blind task");
        let new = NewWorker { name: "alone".into(), harness: "claude".into(), model: None, dir: None };
        let made = w.work().assign_new(&t.tl, &blind, &new).unwrap();
        let c = w.n.caller_of(&w.n.stand_agent(&made));
        let bounds = |when: &str| {
            assert_eq!(w.n.bind(&c).unwrap(), workriver::access::Who::BlindWorker, "{kind:?} {when}");
            not_allowed(task_of(&w, &c, &other));
            let seen = w.n.b.read(|v| work::tasks(w.n.b, v, &c, &t.intent)).unwrap();
            assert_eq!(seen.iter().map(|d| d.task.id.clone()).collect::<Vec<_>>(), [blind.clone()], "{kind:?} {when}");
            assert_eq!(task_of(&w, &c, &blind).unwrap().task.made_by, None, "{kind:?} {when}: names nobody");
            // Its evidence is its own alone, so it is not told how much there is in all.
            assert_eq!(task_of(&w, &c, &blind).unwrap().task.amended, None, "{kind:?} {when}");
            not_allowed(w.work().start_task(&c, &other));
            not_allowed(w.work().add_task(&c, &t.intent, &new_task(Kind::Research, "x")));
        };
        bounds("before");
        w.work().start_task(&c, &blind).unwrap();
        w.work().deliver(&c, &blind, &Delivery { reviewed_sha: (kind == Kind::Review).then(|| sha("a")), ..note("done") }).unwrap();
        bounds("after");
    }
}

#[test]
fn t6_to_t9_a_task_is_assigned_started_and_delivered_with_a_note() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", Some("gpt-5")));
    let task = w.task(&t, Kind::Implement, None);
    // Unassigned: the worker cannot start it.
    not_allowed(w.work().start_task(&wc, &task));
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    let _ = w.work().start_task(&wc, &task).unwrap();
    invalid(w.work().start_task(&wc, &task), "not a task to start");
    // No note: refused. Findings are a review's.
    invalid(w.work().deliver(&wc, &task, &note(" ")), "delivery note is empty");
    let with_findings = Delivery { findings: vec![finding(Level::P2, "x")], ..note("done") };
    invalid(w.work().deliver(&wc, &task, &with_findings), "findings belong to a review or tests task");
    w.n.set_runs_model(&worker.id, Some("gpt-5-2026"));
    let _ = w.work().deliver(&wc, &task, &note("done, 12 passed")).unwrap();
    let d = task_of(&w, &w.user, &task).unwrap();
    let posted = w.n.posted("delivered");
    assert_eq!((posted.len(), posted[0].recipient.as_deref(), posted[0].root.as_ref()), (1, Some("teamlead"), Some(&d.task.thread_root)));
    assert_eq!((d.task.state, d.task.delivery.as_ref()), (TaskState::Delivered, Some(&posted[0].id)));
    // What it was started with and what the harness reported it ran.
    assert_eq!((d.task.asked, d.task.ran_model.as_deref()), (Some(model("codex", Some("gpt-5"))), Some("gpt-5-2026")));
    invalid(w.work().deliver(&wc, &task, &note("again")), "not doing");
    // A teamlead delivers what it holds; an unassigned task it starts becomes its own.
    let own = w.task(&t, Kind::Research, None);
    let _ = w.work().start_task(&t.tl, &own).unwrap();
    let _ = w.work().deliver(&t.tl, &own, &note("found it")).unwrap();
    // Not reported: none.
    assert_eq!(task_of(&w, &w.user, &own).unwrap().task.ran_model, None);
    // Another worker of the intent may not touch the first's task.
    let (_, other) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    not_allowed(w.work().start_task(&other, &task));
    // An agent that is closed, of another intent, or a gate: not assigned.
    let u = w.team("two");
    let (stranger, _) = w.worker(&u, &model("codex", None));
    not_allowed(w.work().assign(&t.tl, &task, &stranger.id));
    let (gone, _) = w.worker(&t, &model("codex", None));
    w.n.set_life(&gone.id, "closed", false);
    invalid(w.work().assign(&t.tl, &task, &gone.id), "is closed");
    let gate = w.task(&t, Kind::Gate, None);
    invalid(w.work().assign(&t.tl, &gate, &worker.id), "gate");
}

#[test]
fn a_review_names_a_full_lowercase_commit() {
    let w = World::new();
    let t = w.team("one");
    let work = w.work();
    let review = w.task(&t, Kind::Review, None);
    work.start_task(&t.tl, &review).unwrap();
    let deliver = |id: &str| work.deliver(&t.tl, &review, &Delivery { reviewed_sha: Some(id.into()), ..note("checked") });
    for bad in [
        "abc123", "HEAD", &"A".repeat(64), &"g".repeat(40), &format!("{}\n", "a".repeat(40)),
        &"a".repeat(39), &"a".repeat(41), &"a".repeat(63), &"a".repeat(65),
    ] {
        invalid(deliver(bad), "reviewed commit must be a full id (40 or 64 lowercase hex digits)");
    }
    let id = "abcd1234".repeat(5);
    deliver(&id).unwrap();
    assert_eq!(task_of(&w, &w.user, &review).unwrap().task.reviewed_sha, Some(id));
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
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    let _ = w.work().start_task(&rc, &review).unwrap();
    invalid(w.work().deliver(&rc, &review, &note("looked")), "reviewed commit is empty");
    let d = Delivery {
        note: "three findings".into(),
        findings: vec![finding(Level::P1, "a"), finding(Level::P2, "b"), finding(Level::P3, "c")],
        reviewed_sha: Some(sha("abc123")),
    };
    let found = w.work().deliver(&rc, &review, &d).unwrap();
    let detail = task_of(&w, &w.user, &review).unwrap();
    assert_eq!((detail.task.reviewed_sha, detail.findings.len(), detail.findings[2].no), (Some(sha("abc123")), 3, 3));
    // T11: the teamlead only; open only; the three decisions.
    not_allowed(w.work().decide(&rc, &found[0], FindingState::Accepted, None));
    not_allowed(w.work().decide(&w.mc, &found[0], FindingState::Accepted, None));
    invalid(w.work().decide(&t.tl, &found[0], FindingState::Open, None), "accepts, rejects, defers or revises");
    w.work().decide(&t.tl, &found[0], FindingState::Accepted, Some("fix it")).unwrap();
    w.work().decide(&t.tl, &found[1], FindingState::Rejected, Some("not so")).unwrap();
    w.work().decide(&t.tl, &found[2], FindingState::Deferred, Some("right")).unwrap();
    invalid(w.work().decide(&t.tl, &found[0], FindingState::Rejected, Some("right")), "not open");
    // A fix: a task caused by an accepted finding, which then names it.
    invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![found[1].clone()], ..new_task(Kind::Implement, "fix") }), "not accepted");
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![found[0].clone()], line: Some(line), ..new_task(Kind::Implement, "fix") }).unwrap();
    let detail = task_of(&w, &w.user, &review).unwrap();
    assert_eq!(detail.findings.iter().map(|f| f.state).collect::<Vec<_>>(), vec![
        FindingState::Accepted,
        FindingState::Rejected,
        FindingState::Deferred
    ]);
    assert_eq!(task_of(&w, &w.user, &fix).unwrap().task.causes, [found[0].clone()]);
}

#[test]
fn t10_evidence_and_notes_on_a_task_not_dropped() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    // Before it is the worker's: not its task.
    not_allowed(w.work().add_evidence(&wc, &task, "cargo test", "12 passed", None));
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    w.work().add_evidence(&wc, &task, "cargo test", "1 failed, 12 passed", Some(work::Outcome::Failed)).unwrap();
    w.work().add_evidence(&t.tl, &task, "cargo clippy", "clean", Some(work::Outcome::Passed)).unwrap();
    // A command line that does not say what came of it: nothing is made up.
    w.work().add_evidence(&wc, &task, "cargo doc", "done", None).unwrap();
    w.work().add_note(&wc, &task, "the store needs a fix too").unwrap();
    let d = task_of(&w, &t.tl, &task).unwrap();
    assert_eq!(d.evidence.iter().map(|e| (e.command.as_str(), &e.by)).collect::<Vec<_>>(), vec![("cargo test", &worker.id), ("cargo clippy", &t.lead.id), ("cargo doc", &worker.id)]);
    assert_eq!(d.evidence.iter().map(|e| e.outcome).collect::<Vec<_>>(), vec![Some(work::Outcome::Failed), Some(work::Outcome::Passed), None]);
    assert_eq!(d.notes.len(), 1);
    not_allowed(w.work().add_note(&w.mc, &task, "x"));
    // The user adds to what is asked, but records no check of an agent's.
    not_allowed(w.work().add_evidence(&w.user, &task, "cargo test", "ok", None));
    w.work().drop_task(&t.tl, &task, "not needed").unwrap();
    invalid(w.work().add_note(&wc, &task, "late"), "dropped");
    invalid(w.work().drop_task(&t.tl, &task, "not needed"), "Dropped");
}

/// What the teamlead reads with the newest delivery of `task`, and how many messages deliver it.
fn told(w: &World, task: &TaskId) -> (String, usize) {
    let all: Vec<_> = ["delivered", "task_amended"].iter().flat_map(|k| w.n.posted(k)).filter(|m| m.record.as_deref() == Some(task.as_str())).collect();
    assert!(all.iter().all(|m| m.recipient.as_deref() == Some("teamlead")));
    let newest = task_of(w, &w.user, task).unwrap().task.delivery.unwrap();
    (w.n.b.read(|v| work::delivered_with(w.n.b, v, &newest, task)).unwrap().unwrap_or_default(), all.len())
}

/// `task deliver --amend` is for a delivered task that is no gate, of a working team, by its agent
/// or its teamlead; what it may bring depends on the kind and on who brings it.
#[test]
fn t10_who_may_amend_a_delivery_and_when() {
    use workriver::work::Amendment;
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let (_, other) = w.worker(&t, &model("codex", None));
    let noted = |s: &str| Amendment { note: Some(s.into()), ..Amendment::default() };
    let amend = |c: &Calling, id: &TaskId, a: &Amendment| w.work().amend(c, id, a, &Default::default());
    let task = w.task(&t, Kind::Implement, None);
    let gate = w.task(&t, Kind::Gate, None);
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    let no = "is not a delivered task; only a delivered task can be amended";
    invalid(amend(&t.tl, &gate, &noted("x")), no);
    invalid(amend(&wc, &task, &noted("x")), no);
    w.work().start_task(&wc, &task).unwrap();
    invalid(amend(&wc, &task, &noted("x")), no);
    w.work().deliver(&wc, &task, &note("done")).unwrap();
    for c in [&other, &w.mc, &w.user] {
        not_allowed(amend(c, &task, &noted("x")));
    }
    let one = || vec![finding(Level::P2, "f")];
    for (a, says) in [
        (Amendment::default(), "nothing to amend"),
        (noted("\u{200d}"), "the delivery note is empty"),
        (Amendment { findings: Some(one()), ..Amendment::default() }, "findings belong to a review or tests task"),
        (Amendment { add: one(), ..Amendment::default() }, "findings belong to a review or tests task"),
        (Amendment { findings: Some(one()), add: one(), ..Amendment::default() }, "not both"),
    ] {
        invalid(amend(&wc, &task, &a), says);
    }
    assert_eq!((told(&w, &task).1, task_of(&w, &w.user, &task).unwrap().task.amended), (1, None), "nothing refused is written");
    amend(&wc, &task, &noted("by its agent")).unwrap();
    amend(&t.tl, &task, &noted("by its teamlead")).unwrap();
    assert_eq!(told(&w, &task), ("The delivery was amended: the note. This takes the place of the one before. No checks run.".into(), 3));
    w.work().drop_task(&t.tl, &gate, "no").unwrap();
    w.n.raw().execute("UPDATE team SET state = 'finished' WHERE intent_id = ?1", [t.intent.as_str()]).unwrap();
    assert!(amend(&wc, &task, &noted("late")).is_err());
    assert_eq!(told(&w, &task).1, 3);
}

/// Who corrects which part, of a task that is blind and of one that is not: findings their
/// reviewer alone, so that they are always the task's agent's; a blind task its own agent alone.
#[test]
fn t10_findings_are_the_reviewers_and_a_blind_task_its_own_agents_to_correct() {
    use workriver::work::Amendment;
    for blind in [false, true] {
        let w = World::new();
        let t = w.team("one");
        let review = w.work().add_task(&t.tl, &t.intent, &NewTask { blind, ..new_task(Kind::Review, "r") }).unwrap();
        let mine = if blind { w.blind_worker(&t, &review, &model("codex", None)).1 } else {
            let (a, c) = w.worker(&t, &model("codex", None));
            w.work().assign(&t.tl, &review, &a.id).unwrap();
            c
        };
        w.work().start_task(&mine, &review).unwrap();
        let mut check = w.work().add_evidence(&mine, &review, "cargo test", "1 failed", Some(Outcome::Failed)).unwrap();
        w.work().deliver(&mine, &review, &Delivery { findings: vec![finding(Level::P2, "a")], reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap();
        let of = |note: Option<&str>, findings: Option<&str>, add: Option<&str>| Amendment { note: note.map(Into::into), findings: findings.map(|f| vec![finding(Level::P2, f)]), add: add.map(|f| finding(Level::P2, f)).into_iter().collect() };
        let (reviewers, own) = ("are its reviewer's to change", "a blind task is corrected only by its own agent");
        for (by, lead) in [(&t.tl, true), (&mine, false)] {
            for (part, a, whose) in [("note", of(Some("x"), None, None), None), ("findings", of(None, Some("x"), None), Some(reviewers)), ("more findings", of(None, None, Some("y")), Some(reviewers)), ("both", of(Some("y"), Some("z"), None), Some(reviewers))] {
                let got = w.work().amend(by, &review, &a, &Default::default());
                match if blind { Some(own) } else { whose }.filter(|_| lead) {
                    Some(why) => { invalid(got, why); }
                    None => { got.unwrap_or_else(|e| panic!("{part}, blind {blind}, teamlead {lead}: {e:?}")); }
                }
            }
            let got = w.work().add_evidence_with(by, &review, "cargo test", if lead { "2 passed" } else { "3 passed" }, Some(Outcome::Passed), &[], Some(&check));
            if blind && lead { invalid(got, own); } else { check = got.unwrap(); }
        }
    }
}

/// A finding that was replaced takes no addition, whichever is first: asked in the write itself.
#[test]
fn t10_an_addition_and_a_replacement_one_after_the_other_in_either_order() {
    use workriver::work::Amendment;
    for replaced_first in [false, true] {
        let w = World::new();
        let t = w.team("one");
        let (review, ids, rc) = found(&w, &t, &[Level::P2]);
        let replace = || w.work().amend(&rc, &review, &Amendment { findings: Some(vec![finding(Level::P2, "b")]), ..Amendment::default() }, &Default::default()).unwrap();
        let add = || w.work().add_note_with(&w.user, &NoteOn::Finding(&ids[0]), "x", &[]);
        let may = || w.n.b.read(|v| w.work().may_add_note(v, &w.user, &NoteOn::Finding(&ids[0]), "x"));
        if replaced_first { replace(); }
        assert_eq!((may().is_ok(), add().is_ok()), (!replaced_first, !replaced_first));
        assert_eq!(w.n.posted("finding_noted").len(), usize::from(!replaced_first), "a refused one is told to nobody");
        if !replaced_first { replace(); }
        assert!(matches!(may(), Err(Error::Missing(_))) && matches!(add(), Err(Error::Missing(_))));
    }
}

/// The number a finding had stays its own, whatever lists come after: an old card or a late notice
/// names it as it did.
#[test]
fn t10_a_finding_keeps_its_number_when_its_list_is_replaced() {
    use workriver::work::Amendment;
    let w = World::new();
    let t = w.team("one");
    let (review, mut all, rc) = found(&w, &t, &[Level::P2, Level::P1, Level::P2]);
    let name = |id: &FindingId| w.n.b.read(|v| work::noted_with(w.n.b, v, id)).unwrap().unwrap();
    let names = |all: &[FindingId]| all.iter().map(name).collect::<Vec<_>>();
    let mut had = names(&all);
    for text in ["b", "c"] {
        let list = Amendment { findings: Some(vec![finding(Level::P2, text), finding(Level::P2, text)]), ..Amendment::default() };
        let new = w.work().amend(&rc, &review, &list, &Default::default()).unwrap();
        assert_eq!(names(&all), had, "{text}");
        had.extend(["P2-1", "P2-2"].map(|n| format!("Added to finding {n} of task {review}.")));
        all.extend(new);
        assert_eq!(names(&all), had, "{text}");
    }
    let more = w.work().amend(&rc, &review, &Amendment { add: vec![finding(Level::P2, "d")], ..Amendment::default() }, &Default::default()).unwrap();
    assert_eq!(names(&more), [format!("Added to finding P2-3 of task {review}.")]);
}

/// A correction is one new message with the whole of what is delivered now; the one before stays
/// with its text and what it counted then. The same one again writes nothing.
#[test]
fn t10_an_amendment_is_told_once_and_leaves_the_delivery_before_as_it_was() {
    use workriver::work::Amendment;
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let review = w.task(&t, Kind::Review, None);
    let _ = w.work().assign(&t.tl, &review, &worker.id).unwrap();
    w.work().start_task(&wc, &review).unwrap();
    let check = w.work().add_evidence(&wc, &review, "cargo test", "1 failed", Some(Outcome::Failed)).unwrap();
    let old = w.work().deliver(&wc, &review, &Delivery { findings: vec![finding(Level::P1, "a"), finding(Level::P2, "b")], reviewed_sha: Some(sha("c1")), ..note("first") }).unwrap();
    let first = task_of(&w, &w.user, &review).unwrap().task;
    let said = |id: &workriver_chat::MessageId| w.n.b.read(|v| work::delivered_with(w.n.b, v, id, &review)).unwrap().unwrap();
    let before = said(first.delivery.as_ref().unwrap());
    assert_eq!(before, "Evidence: 0 passed, 1 failed. Findings: P1 1, P2 1.");
    let head = |what: &str| format!("The delivery was amended: {what}. This takes the place of the one before. ");

    // Its findings, replaced: a list of its own, numbered from 1 as a first one; the others show nowhere.
    let a = Amendment { findings: Some(vec![finding(Level::P2, "c")]), ..Amendment::default() };
    let new = w.work().amend(&wc, &review, &a, &Default::default()).unwrap();
    assert_eq!(told(&w, &review), (head("its findings, now 1") + "Evidence: 0 passed, 1 failed. Findings: P2 1.", 2));
    let d = task_of(&w, &w.user, &review).unwrap();
    assert_eq!(d.findings.iter().map(|f| (f.id.clone(), f.no, f.place)).collect::<Vec<_>>(), [(new[0].clone(), 1, 1)]);
    assert_eq!((d.task.reviewed_sha.clone(), d.task.state, d.task.times.delivered.is_some(), d.task.amended.is_some()), (first.reviewed_sha.clone(), TaskState::Delivered, true, true));
    assert_eq!(w.n.posted("task_amended")[0].text, "first", "the note as it stands");
    assert_eq!(w.work().amend(&wc, &review, &a, &Default::default()).unwrap(), new, "given again: the same findings");
    for c in [&t.tl, &w.user] {
        assert!(matches!(w.work().decide(c, &old[0], FindingState::Accepted, Some("x")), Err(Error::Invalid(_))));
    }
    assert!(matches!(w.work().add_note_with(&wc, &NoteOn::Finding(&old[0]), "x", &[]), Err(Error::Missing(_))));

    // A check, in the place of another.
    let instead = |of: &workriver::ids::EvidenceId, says: &str| w.work().add_evidence_with(&wc, &review, "cargo test", says, Some(Outcome::Passed), &[], Some(of));
    let now = instead(&check, "12 passed").unwrap();
    assert_eq!(told(&w, &review), (head("a check") + "Evidence: 1 passed, 0 failed. Findings: P2 1.", 3));
    assert_eq!(instead(&check, "12 passed").unwrap(), now, "given again");
    invalid(instead(&check, "13 passed"), "was replaced by");
    assert_eq!(task_of(&w, &w.user, &review).unwrap().evidence.iter().map(|e| e.id.clone()).collect::<Vec<_>>(), [now]);
    // The note and more findings at once: one message.
    let a = Amendment { note: Some("second".into()), add: vec![finding(Level::P2, "d")], ..Amendment::default() };
    let added = w.work().amend(&wc, &review, &a, &Default::default()).unwrap();
    assert_eq!(told(&w, &review), (head("the note, 1 finding added") + "Evidence: 1 passed, 0 failed. Findings: P2 2.", 4));
    assert_eq!(w.work().amend(&wc, &review, &a, &Default::default()).unwrap(), added);
    assert_eq!(told(&w, &review).1, 4);
    assert_eq!(said(first.delivery.as_ref().unwrap()), before, "what the first one counted then");
    assert_eq!((w.n.posted("delivered")[0].text.as_str(), w.n.posted("task_amended").last().unwrap().text.as_str()), ("first", "second"));
}

/// Findings are replaced only while nothing was decided of any; more are added whatever was, by
/// the agent that found the first ones.
#[test]
fn t10_what_was_decided_of_a_finding_is_never_undone_by_an_amendment() {
    use workriver::work::Amendment;
    for (state, replaced) in [("open", true), ("accepted", false), ("rejected", false), ("deferred", false), ("revised", false), ("scheduled", false), ("done", false), ("dropped", false)] {
        let w = World::new();
        let t = w.team("one");
        let (review, ids, rc) = found(&w, &t, &[Level::P1, Level::P2]);
        w.n.raw().execute("UPDATE finding SET state = ?1 WHERE id = ?2", [state, ids[1].as_str()]).unwrap();
        let of = |findings: Option<Vec<NewFinding>>, add: Vec<NewFinding>| Amendment { note: None, findings, add };
        let more = of(None, vec![finding(Level::P2, "more")]);
        w.work().amend(&rc, &review, &more, &Default::default()).unwrap();
        let now = || task_of(&w, &w.user, &review).unwrap().findings.iter().map(|f| (f.text.clone(), f.no, f.place)).collect::<Vec<_>>();
        let had = now();
        assert_eq!((had.len(), &had[2]), (3, &("more".to_string(), 3, 2)), "{state}");
        let got = w.work().amend(&rc, &review, &of(Some(Vec::new()), Vec::new()), &Default::default());
        if replaced {
            got.unwrap();
            assert_eq!(now(), [], "{state}: none any more");
        } else {
            invalid(got, "are already decided, so they cannot be replaced; add new ones with");
            assert_eq!(now(), had, "{state}");
        }
    }
}

/// T10 on a finding, whatever was decided of it: its reviewer and the teamlead add to it, each
/// told of what the other's work needs; the finding itself stays as it was reported.
#[test]
fn t10_a_finding_is_added_to_after_it_is_decided() {
    let w = World::new();
    let t = w.team("one");
    let (reviewer, rc) = w.worker(&t, &model("claude", None));
    let (fixer, fc) = w.worker(&t, &model("codex", None));
    let review = w.task(&t, Kind::Review, None);
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    w.work().start_task(&rc, &review).unwrap();
    let f = w.work().deliver(&rc, &review, &Delivery { findings: vec![finding(Level::P1, "bypass"), finding(Level::P1, "other")], reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap();
    w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("right")).unwrap();
    let caused = |kind, blind| w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], blind, ..new_task(kind, "fix") }).unwrap();
    let (fix, done, _nobodys, blind) = (caused(Kind::Implement, false), caused(Kind::Implement, false), caused(Kind::Implement, false), caused(Kind::Review, true));
    let _ = w.blind_worker(&t, &blind, &model("codex", None));
    let _ = w.work().assign(&t.tl, &done, &fixer.id).unwrap();
    w.work().start_task(&fc, &done).unwrap();
    w.work().deliver(&fc, &done, &note("done")).unwrap();
    let _ = w.work().assign(&t.tl, &fix, &fixer.id).unwrap();

    let add = |c, text: &str| w.work().add_note_with(c, &NoteOn::Finding(&f[0]), text, &[]);
    for c in [&fc, &w.mc] {
        not_allowed(add(c, "I would rather not"));
    }
    invalid(add(&rc, " "), "a note needs its text");
    assert!(matches!(w.work().add_note_with(&rc, &NoteOn::Finding(&FindingId::new()), "x", &[]), Err(Error::Missing(_))));
    assert_eq!(w.n.posted("finding_noted").len(), 0, "a refused one tells nobody");
    add(&rc, "test an expired token").unwrap();
    add(&t.tl, "and a revoked one").unwrap();
    w.work().add_note(&rc, &review, "of the task").unwrap();

    let d = task_of(&w, &w.user, &review).unwrap();
    assert_eq!((d.findings[0].text.as_str(), d.findings[0].state), ("bypass", FindingState::Accepted));
    let said = |f: &FindingId| d.additions.iter().filter(|n| n.finding.as_ref() == Some(f)).map(|n| (n.by.clone(), n.text.as_str())).collect::<Vec<_>>();
    assert_eq!(said(&f[0]), [(By::Agent(reviewer.id.clone()), "test an expired token"), (By::Agent(t.lead.id.clone()), "and a revoked one")], "oldest first");
    assert_eq!(said(&f[1]), []);
    assert_eq!(d.notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["of the task"], "not among the task's own");
    // The teamlead has the reviewer's words; who works on what it caused is told to read it.
    let told = w.n.posted("finding_noted");
    let to = |m: &node::stand::Msg| (m.author.clone(), m.recipient.clone().unwrap(), m.root.clone().unwrap());
    let root = |id: &TaskId| task_of(&w, &w.user, id).unwrap().task.thread_root;
    let to_fixer = ("system".to_string(), fixer.id.to_string(), root(&fix));
    assert_eq!(told.iter().map(to).collect::<Vec<_>>(), [(reviewer.id.to_string(), "teamlead".into(), root(&review)), to_fixer.clone(), to_fixer]);
    assert_eq!(told[0].text, "test an expired token");
    assert!(told[1].text.contains(&format!("workriver task show {fix} --full")) && !told[1].text.contains("expired"), "{}", told[1].text);
    assert!(told.iter().all(|m| m.record.as_deref() == Some(f[0].as_str())));
}

/// T7, W38: who dropped a task, when and why, on its row; the reason needed; the user's own beside
/// the teamlead's, nobody else's; what it does not touch.
#[test]
fn a_dropped_task_says_who_when_and_why() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    w.work().start_task(&wc, &task).unwrap();
    let after = w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![task.clone()], ..new_task(Kind::Implement, "after") }).unwrap();
    let dropped = |id: &TaskId| task_of(&w, &w.user, id).unwrap().task.dropped;
    for c in [&wc, &w.mc] {
        not_allowed(w.work().drop_task(c, &task, "mine"));
    }
    for c in [&t.tl, &w.user] {
        invalid(w.work().drop_task(c, &task, " \u{200b}\n"), "dropping a task needs a reason");
    }
    assert_eq!((dropped(&task), w.n.posted("task_dropped").len()), (None, 0), "a refused one writes and tells nothing");

    w.work().drop_task(&w.user, &task, "superseded by the other one").unwrap();
    let d = dropped(&task).unwrap();
    assert_eq!((d.by, d.why.as_str(), d.at.is_empty()), (By::Human, "superseded by the other one", false));
    // Its agent and the teamlead, once each, in its thread, with the user's words.
    let told = w.n.posted("task_dropped");
    let root = task_of(&w, &w.user, &task).unwrap().task.thread_root;
    assert_eq!(told.iter().map(|m| (m.author.as_str(), m.recipient.clone().unwrap(), m.root.clone().unwrap())).collect::<Vec<_>>(),
        [("system", "teamlead".to_string(), root.clone()), ("system", worker.id.to_string(), root)]);
    assert!(told.iter().all(|m| m.text.starts_with(&format!("The user dropped this task at {}.", d.at)) && m.text.ends_with("\n\nsuperseded by the other one") && m.record.as_deref() == Some(task.as_str())), "{told:?}");
    assert!(told[1].text.contains("stop working on it and do not deliver it"), "{}", told[1].text);
    // Sent again after an answer that did not arrive: done already, told once. Another reason, or another's: refused.
    w.work().drop_task(&w.user, &task, " superseded by the other one\n").unwrap();
    invalid(w.work().drop_task(&w.user, &task, "no, another"), "is Dropped");
    invalid(w.work().drop_task(&t.tl, &task, "superseded by the other one"), "is Dropped");
    assert_eq!((w.n.posted("task_dropped").len(), dropped(&task).unwrap()), (2, Dropped { by: By::Human, at: d.at, why: d.why }));
    invalid(w.work().deliver(&wc, &task, &note("late")).map(|_| ()), "Dropped");
    assert_eq!(task_of(&w, &w.user, &after).unwrap().task.state, TaskState::Todo, "what comes after it stays");

    // The teamlead's own: its agent hears it from the teamlead, the teamlead nothing.
    let _ = w.work().assign(&t.tl, &after, &worker.id).unwrap();
    w.work().drop_task(&t.tl, &after, "the first is enough").unwrap();
    let told = w.n.posted("task_dropped");
    assert_eq!((told.len(), told[2].author.clone(), told[2].recipient.clone()), (3, t.lead.id.to_string(), Some(worker.id.to_string())));
    assert_eq!(dropped(&after).unwrap().by, By::Agent(t.lead.id.clone()));
    // The teamlead's own task, dropped by it: nobody is told.
    let own = w.task(&t, Kind::Implement, None);
    w.work().start_task(&t.tl, &own).unwrap();
    w.work().drop_task(&t.tl, &own, "x").unwrap();
    // A gate that waits, by the user; a delivered task, by nobody.
    let gate = w.task(&t, Kind::Gate, None);
    w.pass();
    w.work().drop_task(&w.user, &gate, "tried it already").unwrap();
    assert_eq!(w.n.posted("task_dropped").len(), 4, "a gate has no agent: the teamlead alone");
    let done = w.task(&t, Kind::Implement, None);
    let _ = w.work().assign(&t.tl, &done, &worker.id).unwrap();
    w.work().start_task(&wc, &done).unwrap();
    w.work().deliver(&wc, &done, &note("done")).unwrap();
    invalid(w.work().drop_task(&w.user, &done, "late"), "is Delivered; only work not done yet is dropped");
    // An intent that is over takes no act of the user's on its tasks.
    let open = w.task(&t, Kind::Implement, None);
    let _ = w.work().abandon(&w.user, &t.intent, None).unwrap();
    invalid(w.work().drop_task(&w.user, &open, "over"), "not delegated");
    invalid(w.work().add_note(&w.user, &open, "over"), "not delegated");
}

/// Who hears of the user's drop, and what the teamlead is told of the agent, by whose the task is:
/// nobody's, an agent's, a closed agent's, the teamlead's own. Each once, with when it was dropped as it is
/// kept, and nothing said to have been sent that was not.
#[test]
fn a_drop_by_the_user_is_told_to_who_can_act_on_it() {
    let stop = "stop working on it and do not deliver it";
    let plan = "Plan again what comes after it";
    for (whose, to, said, unsaid) in [
        ("nobody's", vec!["teamlead"], vec![plan], vec!["agent", "stop"]),
        ("an agent's", vec!["teamlead", "agent"], vec![plan, "its agent is told to stop"], vec![stop]),
        ("a closed agent's", vec!["teamlead"], vec![plan, "its agent is closed and is not told"], vec!["told to stop"]),
        ("the teamlead's", vec!["teamlead"], vec![plan, stop], vec!["its agent"]),
    ] {
        let w = World::new();
        let t = w.team("one");
        let (worker, wc) = w.worker(&t, &model("codex", None));
        let task = w.task(&t, Kind::Implement, None);
        match whose {
            "nobody's" => {}
            "the teamlead's" => w.work().start_task(&t.tl, &task).unwrap(),
            _ => {
                let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
                w.work().start_task(&wc, &task).unwrap();
            }
        }
        if whose == "a closed agent's" {
            w.n.raw().execute("UPDATE agent SET state = 'closed' WHERE id = ?1", [worker.id.as_str()]).unwrap();
        }
        w.work().drop_task(&w.user, &task, "superseded").unwrap();
        let at = task_of(&w, &w.user, &task).unwrap().task.dropped.unwrap().at;
        let told = w.n.posted("task_dropped");
        let name = |r: &str| if r == worker.id.to_string() { "agent".to_string() } else { r.to_string() };
        assert_eq!(told.iter().map(|m| name(m.recipient.as_ref().unwrap())).collect::<Vec<_>>(), to, "{whose}");
        for m in &told {
            assert!(m.text.starts_with(&format!("The user dropped this task at {at}.")) && m.text.ends_with("\n\nsuperseded"), "{whose}: {}", m.text);
        }
        let lead = &told[0].text;
        assert!(said.iter().all(|s| lead.contains(s)) && !unsaid.iter().any(|s| lead.contains(s)), "{whose}: {lead}");
        if let Some(agent) = told.get(1) {
            assert!(agent.text.contains(stop) && !agent.text.contains(plan), "{}", agent.text);
        }
    }
}

/// What the user adds to a task the teamlead works on itself is told to it once, as who does it,
/// and an addition to the finding that caused it names that task.
#[test]
fn a_teamlead_that_does_the_work_hears_of_an_addition_as_who_does_it() {
    let w = World::new();
    let t = w.team("one");
    let (_, f, _) = found(&w, &t, &[Level::P1]);
    w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("right")).unwrap();
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], ..new_task(Kind::Implement, "fix") }).unwrap();
    w.work().start_task(&t.tl, &fix).unwrap();
    w.work().add_note(&w.user, &fix, "in dark too").unwrap();
    let told = w.n.posted("task_noted");
    assert_eq!(told.iter().map(|m| m.recipient.as_deref().unwrap()).collect::<Vec<_>>(), ["teamlead"]);
    assert!(told[0].text.contains("it is part of the task now") && told[0].text.contains(&format!("workriver task show {fix} --full")), "{}", told[0].text);
    w.work().add_note_with(&w.user, &NoteOn::Finding(&f[0]), "on tablets", &[]).unwrap();
    let told = w.n.posted("finding_noted");
    assert_eq!(told.iter().map(|m| m.recipient.as_deref().unwrap()).collect::<Vec<_>>(), ["teamlead"]);
    assert!(told[0].text.contains(&format!("Your task {fix} must meet it too.")) && told[0].text.ends_with("\n\non tablets"), "{}", told[0].text);
}

/// Whoever adds to a finding, a teamlead that itself does what it caused is told which of its tasks
/// must meet it, once and in workriver's words, apart from the writer's; never where a blind
/// reviewer reads. A blind task it caused, one done and another agent's are not named to it.
#[test]
fn a_reviewer_s_addition_names_the_teamlead_its_own_tasks_that_must_meet_it() {
    for blind in [false, true] {
        let w = World::new();
        let t = w.team("one");
        let review = w.work().add_task(&t.tl, &t.intent, &NewTask { blind, ..new_task(Kind::Review, "read it") }).unwrap();
        let (reviewer, rc) = if blind { w.blind_worker(&t, &review, &model("codex", None)) } else { w.worker(&t, &model("codex", None)) };
        if !blind {
            let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
        }
        w.work().start_task(&rc, &review).unwrap();
        let f = w.work().deliver(&rc, &review, &Delivery { findings: vec![finding(Level::P1, "x")], reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap();
        w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("right")).unwrap();
        let add = |text: &str| w.work().add_note_with(&rc, &NoteOn::Finding(&f[0]), text, &[]).unwrap();
        let told = || w.n.posted("finding_noted").into_iter().map(|m| (m.author, m.recipient.unwrap(), m.root.is_some(), m.text)).collect::<Vec<_>>();
        let caused = |k: Kind, blind: bool| w.work().add_task(&t.tl, &t.intent, &NewTask { blind, causes: vec![f[0].clone()], ..new_task(k, "fix") }).unwrap();
        // Nothing of its own yet: the reviewer's words alone.
        let _ = caused(Kind::Review, true);
        add("one");
        assert_eq!(told(), [(reviewer.id.to_string(), "teamlead".into(), true, "one".into())], "blind: {blind}");
        let (done, one, two) = (caused(Kind::Implement, false), caused(Kind::Implement, false), caused(Kind::Implement, false));
        for own in [&done, &one, &two] {
            w.work().start_task(&t.tl, own).unwrap();
        }
        w.work().deliver(&t.tl, &done, &note("done")).unwrap();
        add("two");
        let now = told();
        assert_eq!(now.len(), 3, "{now:?}");
        assert_eq!(now[1], (reviewer.id.to_string(), "teamlead".into(), true, "two".into()), "blind: {blind}");
        let (author, to, in_thread, text) = &now[2];
        assert_eq!((author.as_str(), to.as_str(), *in_thread), ("system", "teamlead", !blind));
        assert!(text.contains(one.as_str()) && text.contains(two.as_str()) && !text.contains(done.as_str()) && !text.contains("two."), "{text}");
        // The teamlead's own words are not told to it.
        w.work().add_note_with(&t.tl, &NoteOn::Finding(&f[0]), "three", &[]).unwrap();
        assert_eq!(told().len(), 3, "blind: {blind}");
    }
}

/// W39: the user adds to what a task asks while it is not done, and to a finding whatever became of
/// it; who works on it and the teamlead are told, with files as any note's.
#[test]
fn the_user_adds_to_a_task_and_to_a_finding() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    let told = |kind: &str| w.n.posted(kind).into_iter().map(|m| (m.author, m.recipient.unwrap(), m.text)).collect::<Vec<_>>();
    // Not started: its agent reads it at `task show`, the teamlead hears of it.
    w.work().add_note(&w.user, &task, "in both languages").unwrap();
    assert_eq!(told("task_noted").iter().map(|m| m.1.as_str()).collect::<Vec<_>>(), ["teamlead"]);
    w.work().start_task(&wc, &task).unwrap();
    w.work().add_note(&w.user, &task, "and in dark").unwrap();
    // The teamlead's own is told to its agent alone, by the teamlead; its agent's to nobody.
    w.work().add_note(&t.tl, &task, "with a test").unwrap();
    w.work().add_note(&wc, &task, "found one more").unwrap();
    let all = told("task_noted");
    let (lead, agent) = (t.lead.id.to_string(), worker.id.to_string());
    assert_eq!(all[1..].iter().map(|m| (m.0.as_str(), m.1.as_str())).collect::<Vec<_>>(), [("system", "teamlead"), ("system", agent.as_str()), (lead.as_str(), agent.as_str())]);
    assert!(all[2].2.contains(&format!("workriver task show {task} --full")) && all[2].2.ends_with("\n\nand in dark"), "{}", all[2].2);
    let notes: Vec<_> = task_of(&w, &wc, &task).unwrap().notes.into_iter().map(|n| (n.by, n.text)).collect();
    let by = |b: By, s: &str| (b, s.to_string());
    assert_eq!(notes, [by(By::Human, "in both languages"), by(By::Human, "and in dark"), by(By::Agent(t.lead.id.clone()), "with a test"), by(By::Agent(worker.id.clone()), "found one more")]);
    // Delivered work is judged as it was asked.
    w.work().deliver(&wc, &task, &note("done")).unwrap();
    invalid(w.work().add_note(&w.user, &task, "one more"), "is Delivered; what it asked is not changed after that");

    // A finding of a blind review, decided: the intent's channel has the user's words, for its reviewer reads its thread.
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Review, "b") }).unwrap();
    let (reviewer, bc) = w.blind_worker(&t, &blind, &model("codex", None));
    w.work().start_task(&bc, &blind).unwrap();
    // A blind worker is told of what is added to its own task, and reads it.
    w.work().add_note(&w.user, &blind, "look at the cold start too").unwrap();
    assert_eq!(told("task_noted").last().unwrap().1, reviewer.id.to_string());
    assert_eq!(task_of(&w, &bc, &blind).unwrap().notes.into_iter().map(|n| n.text).collect::<Vec<_>>(), ["look at the cold start too"]);
    let f = w.work().deliver(&bc, &blind, &Delivery { findings: vec![finding(Level::P2, "x")], reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap();
    w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("right")).unwrap();
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], ..new_task(Kind::Implement, "fix") }).unwrap();
    let _ = w.work().assign(&t.tl, &fix, &worker.id).unwrap();
    w.work().add_note_with(&w.user, &NoteOn::Finding(&f[0]), "on tablets too", &[]).unwrap();
    let noted = w.n.posted("finding_noted");
    assert_eq!(noted.iter().map(|m| (m.author.as_str(), m.recipient.clone().unwrap(), m.root.is_some())).collect::<Vec<_>>(), [("system", "teamlead".to_string(), false), ("system", agent, true)]);
    assert!(noted[0].text.ends_with("\n\non tablets too") && !noted[1].text.contains("tablets"), "{noted:?}");
    let seen = |c| task_of(&w, c, &blind).unwrap().additions.into_iter().map(|n| (n.by, n.text)).collect::<Vec<_>>();
    assert_eq!((seen(&t.tl), seen(&bc)), (vec![by(By::Human, "on tablets too")], vec![]), "a blind reviewer does not read what others add to its findings");
    // The intent over, its findings are still added to; nobody is there to be told.
    let _ = w.work().abandon(&w.user, &t.intent, None).unwrap();
    w.work().add_note_with(&w.user, &NoteOn::Finding(&f[0]), "for later", &[]).unwrap();
    assert_eq!((seen(&t.tl).len(), w.n.posted("finding_noted").len()), (2, 2));
}

/// T5: what a task asks is rewritten until it is started, a gate until it waits; then it is added to.
#[test]
fn what_a_started_task_asks_is_not_rewritten() {
    let w = World::new();
    let t = w.team("one");
    let (task, gate) = (w.task(&t, Kind::Implement, None), w.task(&t, Kind::Gate, None));
    let edit = |id: &TaskId| w.work().edit_task(&t.tl, id, &TaskEdit { text: Some("otherwise".into()), ..TaskEdit::default() });
    edit(&task).unwrap();
    edit(&gate).unwrap();
    w.work().start_task(&t.tl, &task).unwrap();
    w.pass();
    for id in [&task, &gate] {
        invalid(edit(id), "workriver task note");
    }
}

/// R8: a blind reviewer adds to its own finding, and reads back what it added itself alone; of its own task, everything added.
#[test]
fn a_blind_reviewer_reads_only_its_own_additions() {
    let w = World::new();
    let t = w.team("one");
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Review, "b") }).unwrap();
    let (row, bc) = w.blind_worker(&t, &blind, &model("codex", None));
    w.work().start_task(&bc, &blind).unwrap();
    let f = w.work().deliver(&bc, &blind, &Delivery { findings: vec![finding(Level::P2, "x")], reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap();
    for (c, text) in [(&t.tl, "the lead's"), (&bc, "its own")] {
        w.work().add_note_with(c, &NoteOn::Finding(&f[0]), text, &[]).unwrap();
    }
    w.work().add_note(&bc, &blind, "on the task").unwrap();
    let read = |c| { let d = task_of(&w, c, &blind).unwrap(); (d.notes.len(), d.additions.into_iter().map(|n| n.text).collect::<Vec<_>>()) };
    assert_eq!(read(&bc), (1, vec!["its own".to_string()]));
    assert_eq!(read(&t.tl), (1, vec!["the lead's".to_string(), "its own".into()]));
    assert_eq!(w.n.posted("finding_noted").len(), 1, "the lead's is told to nobody: {}", row.id);
}

/// The fourth decision: how it is to be fixed is said, and it leads to work as an accepted one.
#[test]
fn t11_revise_needs_a_note_and_leads_to_work() {
    let w = World::new();
    let t = w.team("one");
    let (reviewer, rc) = w.worker(&t, &model("claude", None));
    let review = w.task(&t, Kind::Review, None);
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    w.work().start_task(&rc, &review).unwrap();
    let f = w.work().deliver(&rc, &review, &Delivery { findings: vec![finding(Level::P2, "a list is slow")], reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap().remove(0);
    for blank in [None, Some(" ")] {
        invalid(w.work().decide(&t.tl, &f, FindingState::Revised, blank), "revise needs a note saying how it is to be fixed");
    }
    not_allowed(w.work().decide(&rc, &f, FindingState::Revised, Some("mine")));
    w.work().decide(&t.tl, &f, FindingState::Revised, Some("Use a set")).unwrap();
    w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f.clone()], ..new_task(Kind::Implement, "fix") }).unwrap();
    let d = task_of(&w, &w.user, &review).unwrap().findings.remove(0);
    assert_eq!((d.state, d.decided_note.as_deref()), (FindingState::Revised, Some("Use a set")));
}

/// A delivered review of `team` with one finding a level given; its reviewer and what it found.
fn found(w: &World, t: &node::world::Team, levels: &[Level]) -> (TaskId, Vec<FindingId>, Calling) {
    let (reviewer, rc) = w.worker(t, &model("claude", None));
    let review = w.task(t, Kind::Review, None);
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    w.work().start_task(&rc, &review).unwrap();
    let ids = w.work().deliver(&rc, &review, &Delivery { findings: levels.iter().map(|l| finding(*l, "x")).collect(), reviewed_sha: Some(sha("c1")), ..note("n") }).unwrap();
    (review, ids, rc)
}

/// W36: the user decides any finding and changes any decision; whose it is follows from the
/// caller alone; the teamlead is told what it changes and what was already made for it.
#[test]
fn w36_the_user_decides_a_finding_and_changes_a_decision() {
    let w = World::new();
    let t = w.team("one");
    let (review, f, rc) = found(&w, &t, &[Level::P1, Level::P2]);
    let row = |k: usize| task_of(&w, &w.user, &review).unwrap().findings.remove(k);
    let decide = |c, k: usize, to, note| w.work().decide(c, &f[k], to, note);
    // An open one, with no reason needed; told once, by workriver, in the review's thread.
    // A note of what chat takes away is none.
    for note in [None, Some(" \u{200b}")] {
        invalid(decide(&w.user, 1, FindingState::Revised, note), "revise needs a note");
    }
    decide(&w.user, 1, FindingState::Rejected, None).unwrap();
    assert_eq!((row(1).state, row(1).decided_by, row(1).decided_note, row(1).decided_before), (FindingState::Rejected, Some(By::Human), None, None));
    let told = || w.n.posted("finding_decided");
    let of = |m: &node::stand::Msg| (m.author.clone(), m.recipient.clone().unwrap(), m.root.clone(), m.record.clone());
    assert_eq!(told().iter().map(of).collect::<Vec<_>>(), [("system".into(), "teamlead".into(), Some(task_of(&w, &w.user, &review).unwrap().task.thread_root), Some(f[1].to_string()))]);
    assert!(told()[0].text.starts_with("The user rejected finding P2-1.\nNo work is needed"), "{}", told()[0].text);
    // The teamlead's own: with its reason, once, and nobody is told.
    invalid(decide(&t.tl, 0, FindingState::Accepted, Some(" \u{200b}")), "needs its reason");
    decide(&t.tl, 0, FindingState::Accepted, Some("real")).unwrap();
    assert_eq!((row(0).decided_by, row(0).decided_at.is_some(), told().len()), (Some(By::Agent(t.lead.id.clone())), true, 1));
    for k in [0, 1] {
        invalid(decide(&t.tl, k, FindingState::Deferred, Some("later")), "only the user changes a decision");
    }
    for c in [&rc, &w.mc] {
        not_allowed(decide(c, 0, FindingState::Rejected, Some("mine")));
    }
    // The user changes it: the earlier one is kept, and what was made for it is named.
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone()], ..new_task(Kind::Implement, "fix") }).unwrap();
    invalid(decide(&w.user, 0, FindingState::Accepted, None), "already Accepted");
    decide(&w.user, 0, FindingState::Revised, Some("Use a set")).unwrap();
    assert_eq!((row(0).state, row(0).decided_by, row(0).decided_before), (FindingState::Revised, Some(By::Human), Some(FindingState::Accepted)));
    let text = told()[1].text.clone();
    for part in ["fixed their way", "it was accepted); the user's decision stands. Work already handed out for it: ", &format!("{fix} (todo). Stop or adjust"), "\n\nUse a set"] {
        assert!(text.contains(part), "{part}\n--\n{text}");
    }
    assert_eq!(task_of(&w, &w.user, &fix).unwrap().task.state, TaskState::Todo, "the work itself is the teamlead's to stop");
    // Sent again after a lost answer, it is no change; nor is it one with what chat takes away.
    let once = (row(0).decided_at, row(0).decided_before, told().len());
    for same in ["Use a set", " Use a\u{200b} set "] {
        decide(&w.user, 0, FindingState::Revised, Some(same)).unwrap();
        assert_eq!((row(0).decided_at, row(0).decided_before, told().len()), once);
    }
    decide(&w.user, 1, FindingState::Rejected, None).unwrap();
    assert_eq!((row(1).decided_before, told().len()), (None, once.2));
    // Another note is, and so is the teamlead's own words said by the user.
    decide(&w.user, 0, FindingState::Revised, Some("Use a map")).unwrap();
    assert_eq!((row(0).decided_note.as_deref(), told().len()), (Some("Use a map"), once.2 + 1));
    let (_, g, _) = found(&w, &t, &[Level::P1]);
    for c in [&t.tl, &w.user] {
        w.work().decide(c, &g[0], FindingState::Revised, Some("Use a list")).unwrap();
    }
    let g = w.n.b.read(|v| work::show_finding(w.n.b, v, &w.user, &g[0])).unwrap();
    assert_eq!((g.decided_by, g.decided_before), (Some(By::Human), Some(FindingState::Revised)));
}

/// Findings put off, as the present version has them (its `deferred_batches`): several done
/// together are told the teamlead once and `scheduled`, and are `done` when a task they caused
/// is delivered; or one is dropped, with its reason. All the user's alone (W37).
#[test]
fn w37_findings_put_off_are_done_together_or_dropped_by_the_user() {
    let w = World::new();
    let t = w.team("one");
    let (first, f, rc) = found(&w, &t, &[Level::P1, Level::P2, Level::P3]);
    let (second, g, _) = found(&w, &t, &[Level::P2]);
    let row = |id: &FindingId| w.n.b.read(|v| work::show_finding(w.n.b, v, &w.user, id)).unwrap();
    let state = |id: &FindingId| row(id).state;
    let off = |c: &Calling, id: &FindingId| w.work().decide(c, id, FindingState::Deferred, Some("later")).unwrap();
    let together = |c: &Calling, of: &[&FindingId]| w.work().together(c, &of.iter().map(|f| (*f).clone()).collect::<Vec<_>>());
    let refused = |of: &[&FindingId], why: &str| invalid(together(&w.user, of), why);
    let drop = |c: &Calling, of: &[&FindingId], why: &str| w.work().drop_findings(c, &of.iter().map(|f| (*f).clone()).collect::<Vec<_>>(), why);
    let told = || w.n.posted("intent_ended").into_iter().filter(|m| m.text.contains("put off")).collect::<Vec<_>>();
    for (c, id) in [(&t.tl, &f[0]), (&w.user, &f[1]), (&t.tl, &g[0])] {
        off(c, id);
    }
    // Nobody else: not the teamlead that put one off, its reviewer or the manager.
    for c in [&t.tl, &rc, &w.mc] {
        not_allowed(together(c, &[&f[0]]));
        not_allowed(drop(c, &[&f[0]], "mine"));
    }
    invalid(together(&w.user, &[]), "at least one finding");
    invalid(together(&w.user, &[&f[0], &f[2]]), "not deferred");
    assert_eq!((state(&f[0]), told().len()), (FindingState::Deferred, 0), "none of a part of them");
    let other = w.team("two");
    let (_, foreign, _) = found(&w, &other, &[Level::P1, Level::P2]);
    foreign.iter().for_each(|id| off(&other.tl, id));
    invalid(together(&w.user, &[&f[0], &foreign[0]]), "of one intent");
    // Picked together: whose decision it was stays; one message, in the intent's channel.
    assert!(together(&w.user, &[&f[0], &g[0], &f[0]]).unwrap());
    assert_eq!((state(&f[0]), state(&g[0]), state(&f[1])), (FindingState::Scheduled, FindingState::Scheduled, FindingState::Deferred));
    assert_eq!((row(&f[0]).decided_by, row(&f[0]).decided_note.as_deref()), (Some(By::Agent(t.lead.id.clone())), Some("later")));
    let m = told();
    assert_eq!((m.len(), m[0].author.as_str(), m[0].recipient.as_deref(), m[0].root.clone()), (1, "system", Some("teamlead"), None));
    for part in [format!("P1-1 {} of task {first}", f[0]), format!("P2-1 {} of task {second}", g[0]), format!("--cause {} --cause {}", f[0], g[0])] {
        assert!(m[0].text.contains(&part), "{part}\n--\n{}", m[0].text);
    }
    // Sent again after a lost answer, it is no change; decided it is no longer.
    assert!(!together(&w.user, &[&f[0], &g[0]]).unwrap());
    assert_eq!(told().len(), 1);
    // Each scheduled apart, they were never sent together: of two intents that is refused.
    assert!(together(&w.user, &[&foreign[0]]).unwrap());
    refused(&[&f[0], &foreign[0]], "of one intent");
    for c in [&w.user, &t.tl] {
        invalid(w.work().decide(c, &f[0], FindingState::Rejected, Some("no")), if std::ptr::eq(c, &w.user) { "no longer changed" } else { "not open" });
    }
    // One task for both; started it changes nothing, delivered they are done.
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let fix = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[0].clone(), g[0].clone()], ..new_task(Kind::Design, "fix") }).unwrap();
    let _ = w.work().assign(&t.tl, &fix, &worker.id).unwrap();
    w.work().start_task(&wc, &fix).unwrap();
    assert_eq!(state(&f[0]), FindingState::Scheduled);
    w.work().deliver(&wc, &fix, &note("both")).unwrap();
    assert_eq!((state(&f[0]), state(&g[0]), row(&f[0]).decided_note.as_deref()), (FindingState::Done, FindingState::Done, Some("later")));
    invalid(drop(&w.user, &[&f[0]], "x"), "only deferred or scheduled");
    // An accepted one a delivered task answers stays accepted.
    w.work().decide(&w.user, &f[2], FindingState::Accepted, None).unwrap();
    let again = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[2].clone()], ..new_task(Kind::Design, "again") }).unwrap();
    let _ = w.work().assign(&t.tl, &again, &worker.id).unwrap();
    w.work().start_task(&wc, &again).unwrap();
    w.work().deliver(&wc, &again, &note("it")).unwrap();
    assert_eq!(state(&f[2]), FindingState::Accepted);
    // Dropped, deferred or scheduled: with its reason, which is its note, and what it was.
    for why in ["", " \u{200b}"] {
        invalid(drop(&w.user, &[&f[1]], why), "needs a reason");
    }
    together(&w.user, &[&f[1]]).unwrap();
    let late = w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[1].clone()], ..new_task(Kind::Implement, "late") }).unwrap();
    w.work().drop_task(&t.tl, &late, "not needed").unwrap();
    assert_eq!(state(&f[1]), FindingState::Scheduled, "a dropped task leaves it to be done");
    for _ in 0..2 {
        drop(&w.user, &[&f[1]], "obsolete ").unwrap();
    }
    let d = row(&f[1]);
    assert_eq!((d.state, d.decided_by, d.decided_note.as_deref(), d.decided_before), (FindingState::Dropped, Some(By::Human), Some("obsolete"), Some(FindingState::Scheduled)));
    invalid(drop(&w.user, &[&f[1]], "another"), "only deferred or scheduled");
    invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { causes: vec![f[1].clone()], ..new_task(Kind::Implement, "no") }), "not accepted");
    // An intent that ended has nobody to do them; they may still be dropped.
    w.work().abandon(&w.user, &other.intent, None).unwrap();
    refused(&[&foreign[1]], "not under way");
    drop(&w.user, &[&foreign[1]], "gone").unwrap();
}

/// A drop's reason is kept with each finding: refused, none of them dropped, when all of it
/// together passes what one command may add; then the review could no longer be read.
#[test]
fn w37_a_reason_for_many_findings_must_fit_with_each() {
    let w = World::new();
    let t = w.team("one");
    let (_, f, _) = found(&w, &t, &[Level::P3; 6]);
    let state = || f.iter().map(|id| w.n.b.read(|v| work::show_finding(w.n.b, v, &w.user, id)).unwrap()).map(|f| (f.state, f.decided_note.map(|n| n.len()))).collect::<Vec<_>>();
    for id in &f {
        w.work().decide(&w.user, id, FindingState::Deferred, None).unwrap();
    }
    let before = state();
    // Twice each, picked twice they are still six.
    let twice: Vec<FindingId> = f.iter().chain(&f).cloned().collect();
    let most = (work::TEXTS_MOST / 6) - 2;
    for reason in ["x".repeat(900 * 1024), "x".repeat(most + 1), "\"".repeat(most / 2 + 1)] {
        invalid(w.work().drop_findings(&w.user, &twice, &reason), "a reason for 6 findings");
        assert_eq!(state(), before);
    }
    w.work().drop_findings(&w.user, &twice, &"x".repeat(most)).unwrap();
    assert_eq!(state(), vec![(FindingState::Dropped, Some(most)); 6]);
}

/// Many findings put off of one review, of an intent with a long goal: neither the list nor an
/// act on them holds the goal or the review's text once for each.
#[test]
fn w37_many_findings_of_one_review_hold_its_intent_once() {
    const LONG: usize = 900 * 1024;
    let w = World::new();
    let t = w.team("one");
    let (review, f, _) = found(&w, &t, &[Level::P3; 60]);
    for id in &f {
        w.work().decide(&w.user, id, FindingState::Deferred, None).unwrap();
    }
    for (sql, id) in [("UPDATE intent SET title = ?2 WHERE id = ?1", t.intent.as_str()), ("UPDATE intent SET goal = ?2 WHERE id = ?1", t.intent.as_str()), ("UPDATE task SET text = ?2 WHERE id = ?1", review.as_str())] {
        assert_eq!(w.n.raw().execute(sql, [id, "x".repeat(LONG).as_str()]).unwrap(), 1);
    }
    let within = |what: &str, most: usize, f: &dyn Fn()| {
        let held = held::most(f);
        assert!(held < most * LONG, "{what}: {held} bytes at once");
    };
    // The measure sees what it is to see.
    assert!(held::most(&|| drop(vec!["x".repeat(LONG); 8])) >= 8 * LONG);
    within("the list", 8, &|| {
        let (rows, of) = w.n.b.read(|v| workriver::views::put_off::put_off(w.n.b, v, &w.user, &w.project)).unwrap();
        assert_eq!((rows.len(), of.len(), of[0].intent.no), (60, 1, 1));
    });
    within("done together", 8, &|| assert!(w.work().together(&w.user, &f).unwrap()));
    within("dropped", 8, &|| w.work().drop_findings(&w.user, &f, "over").unwrap());
}

/// The most bytes the test's own thread holds at once while something runs.
mod held {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local!(static HELD: Cell<(isize, isize)> = const { Cell::new((0, 0)) });

    fn add(n: isize) {
        let _ = HELD.try_with(|h| {
            let now = h.get().0 + n;
            h.set((now, h.get().1.max(now)));
        });
    }

    struct Counted;
    // SAFETY: every call is the system allocator's own; the count allocates nothing.
    unsafe impl GlobalAlloc for Counted {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            add(l.size() as isize);
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            add(-(l.size() as isize));
            unsafe { System.dealloc(p, l) }
        }
    }
    #[global_allocator]
    static COUNTED: Counted = Counted;

    pub fn most(f: &dyn Fn()) -> usize {
        HELD.with(|h| h.set((0, 0)));
        f();
        HELD.with(|h| h.get().1) as usize
    }
}

/// One task for several findings, of several reviews: kept in the order given, once each, and
/// named by each of them; one that may not lead to work refuses them all.
#[test]
fn t5_a_task_answers_several_findings_of_several_reviews() {
    let w = World::new();
    let t = w.team("one");
    let ((first, f, _), (second, g, _)) = (found(&w, &t, &[Level::P1, Level::P2]), found(&w, &t, &[Level::P1]));
    for x in [&f[0], &g[0]] {
        w.work().decide(&t.tl, x, FindingState::Accepted, Some("real")).unwrap();
    }
    let add = |causes: Vec<FindingId>| w.work().add_task(&t.tl, &t.intent, &NewTask { causes, ..new_task(Kind::Implement, "fix") });
    let tasks = || w.n.b.read(|v| work::tasks(w.n.b, v, &w.user, &t.intent)).unwrap().len();
    let before = tasks();
    invalid(add(vec![g[0].clone(), f[1].clone()]), "not accepted");
    let other = w.team("two");
    let (_, foreign, _) = found(&w, &other, &[Level::P1]);
    w.work().decide(&other.tl, &foreign[0], FindingState::Accepted, Some("real")).unwrap();
    invalid(add(vec![g[0].clone(), foreign[0].clone()]), "another intent");
    assert_eq!(tasks(), before, "none is made of a part of them");
    let fix = add(vec![g[0].clone(), f[0].clone(), g[0].clone()]).unwrap();
    assert_eq!(task_of(&w, &w.user, &fix).unwrap().task.causes, [g[0].clone(), f[0].clone()]);
    for (review, of) in [(&first, &f[0]), (&second, &g[0])] {
        let d = task_of(&w, &w.user, review).unwrap();
        assert_eq!(w.n.b.read(|v| work::led_to(w.n.b, v, &d)).unwrap().get(of), Some(&vec![fix.clone()]));
    }
    // Decided otherwise by the user: the one task is named.
    w.work().decide(&w.user, &g[0], FindingState::Rejected, None).unwrap();
    assert!(w.n.posted("finding_decided")[0].text.contains(&format!("{fix} (todo)")));
}

/// Whose an intent's findings are to decide is the user's alone to say, and it holds.
#[test]
fn the_user_alone_says_who_decides_an_intents_findings() {
    let w = World::new();
    let t = w.team("one");
    let (_, f, _) = found(&w, &t, &[Level::P1]);
    let set = |c, findings| w.work().edit_intent(c, &t.intent, &IntentEdit { findings: Some(findings), ..IntentEdit::default() });
    let told = || w.n.posted("intent_ended").into_iter().filter(|m| m.text.contains("findings of this intent")).map(|m| (m.author, m.recipient, m.text)).collect::<Vec<_>>();
    // Told to the teamlead, once for each change.
    for _ in 0..2 {
        set(&w.user, work::Decider::User).unwrap();
        let m = told();
        assert_eq!((m.len(), m[0].0.as_str(), m[0].1.as_deref()), (1, "system", Some("teamlead")));
        assert!(m[0].2.starts_with("The user now decides the findings of this intent"), "{}", m[0].2);
    }
    invalid(set(&w.mc, work::Decider::Teamlead), "only the user says who decides");
    not_allowed(set(&t.tl, work::Decider::Teamlead));
    // The manager's other edits leave it as it is.
    w.work().edit_intent(&w.mc, &t.intent, &IntentEdit { brief: Some("b".into()), ..IntentEdit::default() }).unwrap();
    invalid(w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("real")), "the user's to decide");
    w.work().decide(&w.user, &f[0], FindingState::Accepted, None).unwrap();
    let (_, g, _) = found(&w, &t, &[Level::P1]);
    set(&w.user, work::Decider::Teamlead).unwrap();
    w.work().decide(&t.tl, &g[0], FindingState::Accepted, Some("real")).unwrap();
    assert!(told()[1].2.starts_with("You decide the findings of this intent again"), "{}", told()[1].2);
}

#[test]
fn a_blind_review_reaches_its_own_task_and_thread_only() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let implement = w.delivered(&t, Kind::Implement, None, &worker.id, &wc, None);
    // A blind review is given only to a worker made for it (T6a); T6 refuses it.
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: Some(implement.clone()), ..new_task(Kind::Review, "blind review") }).unwrap();
    invalid(w.work().assign(&t.tl, &blind, &worker.id), "only to a worker made for it");
    let (reviewer, rc) = w.blind_worker(&t, &blind, &model("claude", None));
    // Bound now, the reviewer is a blind worker (its own row says so).
    assert_eq!(w.n.bind(&rc).unwrap(), workriver::access::Who::BlindWorker);
    // It has its one task: another blind review or an ordinary task is refused.
    let another = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Review, "another") }).unwrap();
    invalid(w.work().assign(&t.tl, &another, &reviewer.id), "only to a worker made for it");
    let ordinary = w.task(&t, Kind::Research, None);
    invalid(w.work().assign(&t.tl, &ordinary, &reviewer.id), "it has its one task");
    // R8: a list returns that one task; another task is refused.
    let seen = w.n.b.read(|v| work::tasks(w.n.b, v, &rc, &t.intent)).unwrap();
    assert_eq!(seen.iter().map(|d| d.task.id.clone()).collect::<Vec<_>>(), vec![blind.clone()]);
    not_allowed(task_of(&w, &rc, &implement));
    // What it wrote itself, whole; the teamlead's evidence on it, not.
    let _ = w.work().start_task(&rc, &blind).unwrap();
    w.work().add_evidence(&rc, &blind, "read the diff", "two problems", None).unwrap();
    w.work().add_evidence(&t.tl, &blind, "the teamlead's", "x", None).unwrap();
    let mine = task_of(&w, &rc, &blind).unwrap();
    assert_eq!(mine.evidence.iter().map(|e| e.command.as_str()).collect::<Vec<_>>(), vec!["read the diff"]);
    assert_eq!(mine.task.reviews.as_ref(), Some(&implement));
    let _ = w.work().deliver(&rc, &blind, &Delivery { reviewed_sha: Some(sha("abc")), ..note("done") }).unwrap();
    // After delivering, still a blind worker: the same answers (permissions.md 2).
    assert_eq!(w.n.bind(&rc).unwrap(), workriver::access::Who::BlindWorker);
    not_allowed(task_of(&w, &rc, &implement));
}

#[test]
fn x13_adding_one_program_leaves_the_other_row_intact() {
    let w = World::new();
    let rows = || w.n.b.read(|v| workriver::agents::harnesses(w.n.b, v, &w.user, &w.n.me)).unwrap();
    w.installed(&["codex"]);
    let before = rows().pop().unwrap();
    w.installed(&["claude"]);
    let after = rows();
    assert!(after.iter().any(|h| h.harness == "claude"));
    assert!(after.contains(&before), "{after:?}");
}

#[test]
fn a_worker_claim_reserves_the_name_in_just_its_intent() {
    let w = World::new();
    let (one, two) = (w.team("one"), w.team("two"));
    w.installed(&["codex"]);
    let row = workriver::access::rows().iter().find(|r| r.id == "T14").unwrap();
    let claim = |t: &node::world::Team, name: &str| {
        let new = NewWorker { name: name.into(), harness: "codex".into(), model: None, dir: None };
        w.n.b.write(|u| workriver::agents::claim_worker(w.n.b, u, &w.n.me, row, &w.project, &t.intent, &new, &t.lead.id, None))
    };
    invalid(claim(&one, "teamlead"), "is taken");
    let id = claim(&one, "builder").unwrap();
    invalid(claim(&one, "builder"), "is taken");
    claim(&two, "builder").unwrap();
    w.n.set_life(&id, "closed", false);
    invalid(claim(&one, "builder"), "is taken");
}

#[test]
fn t6a_makes_a_blind_reviews_worker_and_gives_it_the_review_in_one_unit() {
    let w = World::new();
    let t = w.team("one");
    w.installed(&["claude"]);
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let implement = w.delivered(&t, Kind::Implement, None, &worker.id, &wc, None);
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: Some(implement.clone()), ..new_task(Kind::Review, "blind review") }).unwrap();
    let new = NewWorker { name: "reviewer".into(), harness: "claude".into(), model: Some("opus".into()), dir: None };
    // Refused for every principal but its intent's teamlead.
    let u = w.team("two");
    for c in [&w.user, &w.mc, &wc, &u.tl] {
        not_allowed(w.work().assign_new(c, &blind, &new));
    }
    // Only a blind review, never another task: an ordinary review, an implement task.
    let open = w.work().add_task(&t.tl, &t.intent, &NewTask { reviews: Some(implement.clone()), ..new_task(Kind::Review, "open review") }).unwrap();
    invalid(w.work().assign_new(&t.tl, &open, &new), "not a blind task waiting for its worker");
    invalid(w.work().assign_new(&t.tl, &w.task(&t, Kind::Implement, None), &new), "not a blind task waiting for its worker");
    // A harness not installed here: refused with the list of what is; no agent row, the
    // review unassigned (one unit).
    let before = w.n.b.read(|v| workriver::agents::facts_of(w.n.b, v, &t.intent)).unwrap().len();
    invalid(w.work().assign_new(&t.tl, &blind, &NewWorker { harness: "gemini".into(), ..new.clone() }), "available: claude");
    assert_eq!(w.n.b.read(|v| workriver::agents::facts_of(w.n.b, v, &t.intent)).unwrap().len(), before, "no agent row");
    assert_eq!(task_of(&w, &t.tl, &blind).unwrap().task.agent, None, "the review unassigned");
    // A name taken in the intent.
    let taken = w.n.facts_of(&worker.id).agent;
    let name = w.n.row_of(&taken.id).name;
    invalid(w.work().assign_new(&t.tl, &blind, &NewWorker { name, ..new.clone() }), "is taken");
    // Made: a worker of the intent, made for this review from its first write, starting; the
    // review its; "assigned to you" in its thread, to it.
    let made = w.work().assign_new(&t.tl, &blind, &new).unwrap();
    let row = w.n.row_of(&made);
    assert_eq!((row.role(), row.intent(), row.blind.as_ref(), row.state), (Role::Worker, Some(&t.intent), Some(&blind), workriver::agents::AgentState::Starting));
    let start = row.start.clone().expect("a worker is made started");
    assert_eq!((start.harness.as_str(), start.model.as_deref(), start.started_by), ("claude", Some("opus"), workriver::agents::By::Agent { agent: t.lead.id.clone() }));
    let d = task_of(&w, &t.tl, &blind).unwrap();
    assert_eq!(d.task.agent.as_ref(), Some(&made));
    let assigned = w.n.posted("assigned");
    let last = assigned.last().unwrap();
    assert_eq!((last.root.as_ref(), last.recipient.as_deref()), (Some(&d.task.thread_root), Some(made.as_str())));
    // Bound, it is a blind worker.
    let rc = w.n.caller_of(&w.n.stand_agent(&made));
    assert_eq!(w.n.bind(&rc).unwrap(), workriver::access::Who::BlindWorker);
    // Once assigned the review keeps that worker, even closed.
    w.n.set_life(&made, "closed", false);
    invalid(w.work().assign_new(&t.tl, &blind, &NewWorker { name: "again".into(), ..new.clone() }), "not a blind task waiting for its worker");
}

/// data.md 2 (services.md 11.3 step 1): the stand's claims of a teamlead (X1) and of a blind
/// review's worker (T6a) take the agent's machine from the intent's delegation, not from the
/// machine that makes them.
#[test]
fn the_stands_claims_take_the_agents_machine_from_the_intent() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let implement = w.delivered(&t, Kind::Implement, None, &worker.id, &wc, None);
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: Some(implement), ..new_task(Kind::Review, "blind review") }).unwrap();
    let there = mid(B);
    w.n.raw().execute("UPDATE intent SET machine_id = ?1 WHERE id = ?2", [there.as_str(), t.intent.as_str()]).unwrap();
    // Claude installed on B alone, as B would have synced it.
    w.installed(&["claude"]);
    node::store::move_harness(&w.n.raw(), "claude", w.n.me.as_str(), there.as_str());
    // A teamlead never started, of an intent delegated to B: its first start writes B.
    let other = w.intent("two");
    w.n.raw().execute("UPDATE intent SET machine_id = ?1 WHERE id = ?2", [there.as_str(), other.as_str()]).unwrap();
    let lead = w.n.b.write(|u| w.n.others.claim_teamlead(u, &w.project, &other, &model("codex", None))).unwrap();
    assert_eq!(w.n.row_of(&lead).machine, Some(there.clone()), "the teamlead runs where its intent is delegated");
    let row = workriver::access::rows().iter().find(|r| r.id == "T6a").unwrap();
    let new = NewWorker { name: "reviewer".into(), harness: "claude".into(), model: None, dir: None };
    let made = w.n.b.write(|u| w.n.others.claim_worker(u, row, &w.project, &t.intent, &new, &t.lead.id, &blind)).unwrap();
    assert_eq!(w.n.row_of(&made).machine, Some(there), "the blind worker runs where its intent is delegated");
}

// --- gates (X17, X5's part) ---

#[test]
fn x17_a_gate_waits_when_its_predecessors_are_delivered_and_x5_answers_it() {
    let w = World::new();
    let t = w.team("one");
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let before = w.task(&t, Kind::Implement, None);
    let gate = w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![before.clone()], ..new_task(Kind::Gate, "try it") }).unwrap();
    // Its predecessor not delivered: it stays `todo`.
    w.pass();
    assert_eq!(task_of(&w, &w.user, &gate).unwrap().task.state, TaskState::Todo);
    let _ = w.work().assign(&t.tl, &before, &worker.id).unwrap();
    let _ = w.work().start_task(&wc, &before).unwrap();
    let _ = w.work().deliver(&wc, &before, &note("done")).unwrap();
    // Delivered: the next pass makes it wait, and a pass again posts nothing more.
    w.pass();
    w.pass();
    let posted = w.n.posted("gate_waits");
    assert_eq!((posted.len(), posted[0].recipient.as_deref()), (1, None));
    assert_eq!(task_of(&w, &w.user, &gate).unwrap().task.state, TaskState::Waiting);
    // W26's part in `work`, in the unit `inputs` opens: waiting → answered, with the answer;
    // a second answer is not accepted and leaves the first.
    let answer = InputId::new();
    assert_eq!(w.n.b.write(|u| w.work().answer_gate(u, &gate, &Verdict::Done(None), &answer)).unwrap().map(|_| ()), Ok(()));
    let d = task_of(&w, &w.user, &gate).unwrap();
    assert_eq!((d.task.state, d.task.result, d.task.answer), (TaskState::Answered, Some(GateResult::Done), Some(answer.clone())));
    let again = w.n.b.write(|u| w.work().answer_gate(u, &gate, &Verdict::Problem("no".into()), &InputId::new())).unwrap();
    assert_eq!(again.unwrap_err(), GateRefusal::AlreadyAnswered);
    let d = task_of(&w, &w.user, &gate).unwrap();
    assert_eq!((d.task.result, d.task.answer), (Some(GateResult::Done), Some(answer)));
}

#[test]
fn a_gate_whose_predecessor_was_dropped_does_not_wait_and_shows_it() {
    let w = World::new();
    let t = w.team("one");
    let before = w.task(&t, Kind::Implement, None);
    let gate = w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![before.clone()], ..new_task(Kind::Gate, "try it") }).unwrap();
    w.work().drop_task(&t.tl, &before, "not needed").unwrap();
    w.pass();
    let d = task_of(&w, &t.tl, &gate).unwrap();
    assert_eq!((d.task.state, d.predecessor_dropped), (TaskState::Todo, true));
    // The teamlead may drop a gate.
    w.work().drop_task(&t.tl, &gate, "not needed").unwrap();
}

// --- team finish (T1) and the fence ---

/// A team with everything settled, ready to finish: a delivered task, a closed line.
fn settled(w: &World) -> node::world::Team {
    let t = w.team("one");
    let line = w.line(&t, None);
    let task = w.task(&t, Kind::Research, None);
    let _ = w.work().start_task(&t.tl, &task).unwrap();
    let _ = w.work().deliver(&t.tl, &task, &note("done")).unwrap();
    let _ = w.work().close_line(&t.tl, &line, "the line's handoff").unwrap();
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
    w.work().drop_task(&t.tl, &open, "not needed").unwrap();
    let gate = w.task(&t, Kind::Gate, None);
    w.pass();
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "Waiting");
    w.work().drop_task(&t.tl, &gate, "not needed").unwrap();
    // An open line.
    let line = w.line(&t, None);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "is open");
    w.work().drop_line(&t.tl, &line).unwrap();
    // Two pending requests of the teamlead: the finish waits until neither needs the user's answer.
    w.n.ask(&t.lead.id, 1);
    w.n.ask(&t.lead.id, 2);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "pending");
    w.n.settle(&t.lead.id, 1);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "pending");
    w.n.settle(&t.lead.id, 2);
    // A live worker; a launch under way.
    let (worker, _) = w.worker(&t, &model("codex", None));
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "not closed");
    w.n.set_life(&worker.id, "starting", false);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "Starting");
    w.n.set_life(&worker.id, "closed", false);
    // A merge request with no result and not withdrawn.
    let code = w.line(&t, Some(&w.remote));
    let _ = w.work().close_line(&t.tl, &code, "h").unwrap();
    let request = w.merges().request(&t.tl, &code, "feat/x", &sha("c0ffee")).unwrap();
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "merge request");
    w.merges().withdraw(&t.tl, &request).unwrap();
    // Only the teamlead.
    not_allowed(w.work().finish_team(&w.mc, &t.intent, "h"));
    not_allowed(w.work().finish_team(&w.user, &t.intent, "h"));
    let msg = w.work().finish_team(&t.tl, &t.intent, "what the team did").unwrap();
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
    let _ = w.work().assign(&t.tl, &task, &worker.id).unwrap();
    let code = w.line(&t, Some(&w.remote));
    let _ = w.work().close_line(&t.tl, &code, "h").unwrap();
    w.work().drop_task(&t.tl, &task, "not needed").unwrap();
    let todo = w.task(&t, Kind::Research, None);
    w.work().drop_task(&t.tl, &todo, "not needed").unwrap();
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Review, "b") }).unwrap();
    w.work().drop_task(&t.tl, &review, "not needed").unwrap();
    w.n.set_life(&worker.id, "closed", false);
    let _ = w.work().finish_team(&t.tl, &t.intent, "done").unwrap();
    invalid(w.work().add_task(&t.tl, &t.intent, &new_task(Kind::Implement, "late")), "not working");
    invalid(w.work().add_line(&t.tl, &t.intent, &NewLine { title: "late".into(), ..NewLine::default() }), "not working");
    invalid(w.work().reopen_line(&t.tl, &code), "not working");
    invalid(w.work().assign(&t.tl, &todo, &worker.id), "not working");
    w.installed(&["codex"]);
    invalid(w.work().assign_new(&t.tl, &review, &NewWorker { name: "late".into(), harness: "codex".into(), model: None, dir: None }), "not working");
    invalid(w.work().start_task(&t.tl, &todo), "not working");
    invalid(w.merges().request(&t.tl, &code, "feat/x", &sha("c0ffee")), "not working");
    invalid(w.work().finish_team(&t.tl, &t.intent, "again"), "not working");
    // Nothing starts a finished team again.
    w.n.set_life(&t.lead.id, "stopped", false);
    let generation = w.n.row_of(&t.lead.id).generation;
    w.pass();
    assert_eq!(w.n.teamleads(&t.intent), vec![(t.lead.id.clone(), generation, Life::Stopped)]);
}

#[test]
fn a_finish_and_a_launch_one_wins_in_either_order() {
    // The launch first: its row is written `starting` before it spawns, and refuses the finish.
    let w = World::new();
    let t = settled(&w);
    let (worker, _) = w.worker(&t, &model("codex", None));
    w.n.set_life(&worker.id, "starting", false);
    invalid(w.work().finish_team(&t.tl, &t.intent, "h"), "not closed");
    // The finish first: the fence refuses what adds work after it.
    let w = World::new();
    let t = settled(&w);
    let _ = w.work().finish_team(&t.tl, &t.intent, "h").unwrap();
    invalid(w.work().add_task(&t.tl, &t.intent, &new_task(Kind::Implement, "x")), "not working");
}

// --- intent done (W17) ---

#[test]
fn w17_intent_done_needs_the_finished_team_every_agent_closed_and_no_approval() {
    let w = World::new();
    let t = settled(&w);
    not_allowed(w.work().done(&t.tl, &t.intent, None));
    invalid(w.work().done(&w.mc, &t.intent, None), "has not finished");
    let _ = w.work().finish_team(&t.tl, &t.intent, "done").unwrap();
    // An agent not closed; a request it asked after the finish, by a turn still running.
    w.n.set_life(&t.lead.id, "running", false);
    invalid(w.work().done(&w.mc, &t.intent, None), "not closed");
    w.n.ask(&t.lead.id, 1);
    w.n.set_life(&t.lead.id, "closed", false);
    invalid(w.work().done(&w.mc, &t.intent, None), "pending");
    w.n.settle(&t.lead.id, 1);
    w.work().done(&w.mc, &t.intent, Some("shipped")).unwrap();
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
    invalid(w.work().drop_task(&fc, &task, "not needed"), "not on this machine");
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
            assert_eq!(work::team_of(w.n.b, v, &t.intent)?, Some((w.project.clone(), w.n.me.clone())));
            assert_eq!(work::team_of(w.n.b, v, &draft)?, None, "a draft has no team");
            assert_eq!(work::team_of(w.n.b, v, &IntentId::new())?, None, "an id that names no intent has no team");
            let gone = work::blind_task(w.n.b, v, &workriver::ids::TaskId::new());
            assert!(matches!(gone, Err(ref f) if f.kind == workriver_unit::FaultKind::Broken), "a blind review an agent's row names is there: {gone:?}");
            Ok::<_, workriver_unit::Fault>(())
        })
        .unwrap();
}

// --- the fix round: the reviews' findings and README 9.1's new cases ---

#[test]
fn x2_a_kill_between_stopped_and_the_closes_finds_every_agent_again() {
    // README 9.1; robustness P1-1, code review P1 (X2), architecture P2-1.
    let w = World::new();
    let t = w.team("one");
    let (worker, _) = w.worker(&t, &model("codex", None));
    let _ = w.work().abandon(&w.mc, &t.intent, None).unwrap();
    w.pass();
    assert_eq!(team_of(&w, &t.intent).unwrap().state, TeamState::Stopped);
    // What a kill between the stop and the closes leaves: an agent of the stopped team, not
    // closed, with no close written. The next pass (as at the daemon's start) finds it in the
    // rows, and closes none of the others twice.
    let (late, _) = w.worker(&t, &model("codex", None));
    w.pass();
    assert_eq!((closes_of(&w, &t.lead.id).len(), closes_of(&w, &worker.id).len(), closes_of(&w, &late.id)), (1, 1, vec!["workriver".to_string()]));
}

#[test]
fn x1_a_second_start_request_after_the_claim_is_refused_and_makes_no_second_launch() {
    // README 9.1; robustness P2-1: the user's machine and the team's machine apart. With one
    // store a request cannot cross the claim: the second is refused (W13).
    let w = World::new();
    let id = w.intent("remote");
    let here = Here { me: mid(B) };
    w.n.work(&here).delegate(&w.mc, &id, &here.me, None, None).unwrap();
    w.pass_on(&here);
    let lead = lead_of(&w, &id);
    w.n.b.write(|u| work::launched(w.n.b, u, &here.me, &id, Err("no harness"))).unwrap();
    w.n.set_life(&lead, "stopped", false);
    w.work().start_team_again(&w.user, &id).unwrap();
    w.pass_on(&here);
    invalid(w.work().start_team_again(&w.user, &id), "neither closed nor stopped");
    w.pass_on(&here);
    // One spawn for one generation.
    assert_eq!(w.n.teamleads(&id), vec![(lead, 2, Life::Starting)]);
    let bu = w.n.user_of();
    let team = w.n.b.read(|v| work::show_team(w.n.b, v, &bu, &id)).unwrap().unwrap();
    assert_eq!((team.state, team.tried), (TeamState::Starting, 1));
}

#[test]
fn x11_a_failed_restart_of_a_working_teams_teamlead_keeps_the_team_working_with_the_reason() {
    // Robustness P2-2, code review P2 (X1/X11).
    let w = World::new();
    let t = w.team("one");
    w.n.set_life(&t.lead.id, "stopped", false);
    w.work().start_team_again(&w.user, &t.intent).unwrap();
    w.pass();
    assert_eq!(w.n.teamleads(&t.intent), vec![(t.lead.id.clone(), 2, Life::Starting)]);
    w.launched(&t.intent, Err("harness unavailable"));
    let team = team_of(&w, &t.intent).unwrap();
    assert_eq!((team.state, team.fail_reason.as_deref()), (TeamState::Working, Some("harness unavailable")));
    // The next claim empties the reason.
    w.n.set_life(&t.lead.id, "stopped", false);
    w.work().start_team_again(&w.user, &t.intent).unwrap();
    w.pass();
    assert_eq!(w.n.teamleads(&t.intent), vec![(t.lead.id.clone(), 3, Life::Starting)]);
    assert_eq!(team_of(&w, &t.intent).unwrap().fail_reason, None);
}

#[test]
fn x11_a_launch_completing_for_a_stopped_team_leaves_it_stopped() {
    // README 9.1.
    let w = World::new();
    let id = w.intent("one");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    assert_eq!(team_of(&w, &id).unwrap().state, TeamState::Starting);
    let _ = w.work().abandon(&w.mc, &id, None).unwrap();
    w.pass();
    assert_eq!(team_of(&w, &id).unwrap().state, TeamState::Stopped);
    w.launched(&id, Ok(()));
    assert_eq!(team_of(&w, &id).unwrap().state, TeamState::Stopped);
}

/// code.md 2 rule 7 through the pass: a target whose row cannot be read fails that target
/// alone, pass after pass, and keeps no other waiting. One team's row is broken (its handoff
/// is not an id): X1 still starts the team of an intent delegated after it, and X17 still
/// makes the other team's gate wait; the broken team's own targets are reported failed.
#[test]
fn a_target_whose_row_cannot_be_read_fails_alone_and_the_other_targets_are_done() {
    let w = World::new();
    let (one, two) = (w.team("one"), w.team("two"));
    let (gate_one, gate_two) = (w.task(&one, Kind::Gate, None), w.task(&two, Kind::Gate, None));
    w.n.raw().execute("UPDATE team SET handoff_message_id = 'not an id' WHERE intent_id = ?1", [one.intent.as_str()]).unwrap();
    let three = w.intent("three");
    w.work().delegate(&w.mc, &three, &w.n.me, None, None).unwrap();
    for pass in 1..=2 {
        let failures = w.pass_failing(&w.here);
        for target in [format!("start a team: {}: ", one.intent), format!("make a gate wait: {gate_one}: ")] {
            assert!(failures.iter().any(|f| f.starts_with(&target)), "pass {pass}: {target} failed alone: {failures:?}");
        }
        assert!(failures.iter().all(|f| !f.contains(three.as_str()) && !f.contains(gate_two.as_str())), "pass {pass}: {failures:?}");
        assert_eq!(w.n.teamleads(&three), vec![(lead_of(&w, &three), 1, Life::Starting)], "pass {pass}: X1 started the team delegated after the broken one");
        assert_eq!(task_of(&w, &w.user, &gate_two).unwrap().task.state, TaskState::Waiting, "pass {pass}: X17 made the other gate wait");
        assert_eq!(task_of(&w, &w.user, &gate_one).unwrap().task.state, TaskState::Todo, "pass {pass}");
    }
}

#[test]
fn w13_is_refused_for_an_ended_team_and_for_a_manager_after_the_users_close() {
    // Robustness P2-3, code review P2 (W13).
    let w = World::new();
    let t = w.team("one");
    let _ = w.work().finish_team(&t.tl, &t.intent, "handoff").unwrap();
    w.n.set_life(&t.lead.id, "closed", false);
    invalid(w.work().start_team_again(&w.user, &t.intent), "Finished");
    // A failed team whose teamlead the user closed: the manager may not, the user may.
    let id = w.intent("two");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    let lead = lead_of(&w, &id);
    w.launched(&id, Err("no harness"));
    w.n.set_life(&lead, "closed", true);
    invalid(w.work().start_team_again(&w.mc, &id), "only the user");
    assert_eq!(w.work().start_team_again(&w.user, &id).unwrap(), 1);
}

/// X17's own unit checks again what its candidate read found: between that read and the
/// unit that writes, one gate's intent is abandoned and another's team stops working (a
/// store barrier: the commit of the first gate's wait, which comes before both). Neither
/// waits nor gets a card; the first does.
#[test]
fn x17_a_gate_whose_intent_ends_or_whose_team_stops_after_the_candidate_read_asks_nothing() {
    // README 9.1; robustness P2-4, code review P2 (X17), architecture P3-2.
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let w = World::new();
    let (one, two, three) = (w.team("one"), w.team("two"), w.team("three"));
    let gates = [w.task(&one, Kind::Gate, None), w.task(&two, Kind::Gate, None), w.task(&three, Kind::Gate, None)];
    let (armed, fired) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    {
        let (armed, fired, db) = (armed.clone(), fired.clone(), w.n.data.join("workriver.sqlite"));
        let (first, two, three) = (gates[0].to_string(), two.intent.to_string(), three.intent.to_string());
        w.n.b.on_commit(move |tables, _| {
            if !armed.load(Ordering::SeqCst) || fired.load(Ordering::SeqCst) || !tables.contains(&"task") {
                return;
            }
            let raw = workriver::store::rusqlite::Connection::open(&db).unwrap();
            let state: String = raw.query_row("SELECT state FROM task WHERE id = ?1", [&first], |r| r.get(0)).unwrap();
            if state != "waiting" {
                return;
            }
            fired.store(true, Ordering::SeqCst);
            raw.execute("UPDATE intent SET state = 'abandoned' WHERE id = ?1", [&two]).unwrap();
            raw.execute("UPDATE team SET state = 'stopped' WHERE intent_id = ?1", [&three]).unwrap();
        });
    }
    armed.store(true, Ordering::SeqCst);
    let _ = w.pass_failing(&w.here);
    assert!(fired.load(Ordering::SeqCst), "the barrier ran between the candidate read and the later gates' units");
    let state = |g: &TaskId| task_of(&w, &w.user, g).unwrap().task;
    assert_eq!(state(&gates[0]).state, TaskState::Waiting);
    for g in &gates[1..] {
        let task = state(g);
        assert_eq!((task.state, task.card.is_some()), (TaskState::Todo, false), "{g}");
    }
    assert_eq!(w.n.posted("gate_waits").len(), 1, "one card, the first gate's");
}

#[test]
fn a_blind_review_is_never_the_teamleads() {
    // README 9.1; code review P1 (T6/T8).
    let w = World::new();
    let t = w.team("one");
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Review, "b") }).unwrap();
    invalid(w.work().assign(&t.tl, &blind, &t.lead.id), "only to a worker made for it");
    invalid(w.work().start_task(&t.tl, &blind), "never takes a blind task");
    let d = task_of(&w, &t.tl, &blind).unwrap();
    assert_eq!((d.task.state, d.task.agent), (TaskState::Todo, None));
    // The teamlead's next call still binds as the teamlead.
    assert_eq!(w.n.bind(&t.tl).unwrap(), workriver::access::Who::Teamlead);
}

#[test]
fn display_numbers_at_their_end_are_a_fault_not_a_panic() {
    // Robustness P3-1.
    let w = World::new();
    let t = w.team("one");
    let conn = w.n.raw();
    conn.execute("UPDATE intent SET no = ?1 WHERE id = ?2", workriver::store::rusqlite::params![i64::MAX, t.intent.as_str()]).unwrap();
    assert!(matches!(w.work().add_intent(&w.user, &w.project, &new_intent("next")), Err(Error::Fault(_))));
    let task = w.task(&t, Kind::Research, None);
    conn.execute("UPDATE task SET no = ?1 WHERE id = ?2", workriver::store::rusqlite::params![i64::MAX, task.as_str()]).unwrap();
    assert!(matches!(w.work().add_task(&t.tl, &t.intent, &new_task(Kind::Research, "x")), Err(Error::Fault(_))));
    let line = w.line(&t, None);
    conn.execute("UPDATE line SET no = ?1 WHERE id = ?2", workriver::store::rusqlite::params![i64::MAX, line.as_str()]).unwrap();
    assert!(matches!(w.work().add_line(&t.tl, &t.intent, &NewLine { title: "x".into(), ..NewLine::default() }), Err(Error::Fault(_))));
}

#[test]
fn the_posts_the_text_requires_are_made_with_their_records() {
    // Code review P2 (T6/T9/W14/W15/X9), architecture P2-2.
    let w = World::new();
    let t = w.team("one");
    let (reviewer, rc) = w.worker(&t, &model("codex", None));
    let review = w.task(&t, Kind::Review, None);
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    let assigned = w.n.posted("assigned");
    assert_eq!((assigned.len(), assigned[0].recipient.as_deref(), assigned[0].record.as_deref()), (1, Some(reviewer.id.as_str()), Some(review.as_str())));
    let _ = w.work().start_task(&rc, &review).unwrap();
    let found = w.work().deliver(&rc, &review, &Delivery { note: "one".into(), findings: vec![finding(Level::P2, "x")], reviewed_sha: Some(sha("c")) }).unwrap();
    let (delivered, cards) = (w.n.posted("delivered"), w.n.posted("finding"));
    assert_eq!((delivered.len(), delivered[0].author.as_str()), (1, reviewer.id.as_str()));
    assert_eq!((cards.len(), cards[0].recipient.as_deref(), cards[0].record.as_deref()), (1, None, Some(found[0].as_str())));
    let line = w.line(&t, None);
    let _ = w.work().close_line(&t.tl, &line, "h").unwrap();
    assert_eq!(w.n.posted("line_closed")[0].record.as_deref(), Some(line.as_str()));
    // Abandoning and superseding a delegated intent tell its teamlead; a draft tells nobody.
    let draft = w.intent("draft");
    let _ = w.work().abandon(&w.mc, &draft, None).unwrap();
    assert!(w.n.posted("intent_ended").is_empty());
    let _ = w.work().abandon(&w.mc, &t.intent, None).unwrap();
    let u = w.team("two");
    let new = w.work().supersede(&w.user, &u.intent, &new_intent("three"), None).unwrap();
    let ended = w.n.posted("intent_ended");
    assert_eq!(ended.iter().map(|m| (m.record.clone(), m.recipient.clone(), m.text.clone())).collect::<Vec<_>>(), vec![
        (Some(t.intent.to_string()), Some("teamlead".into()), "The intent is abandoned.".into()),
        (Some(u.intent.to_string()), Some("teamlead".into()), format!("The intent is superseded by intent {new}."))
    ]);
    assert_eq!((ended[0].author.as_str(), ended[1].author.as_str()), (w.manager.id.as_str(), "human"));
}

#[test]
fn r8_returns_the_causing_findings_id_to_a_blind_reviewer() {
    // Code review P3 (R8).
    let w = World::new();
    let t = w.team("one");
    let (reviewer, rc) = w.worker(&t, &model("codex", None));
    let review = w.task(&t, Kind::Review, None);
    let _ = w.work().assign(&t.tl, &review, &reviewer.id).unwrap();
    let _ = w.work().start_task(&rc, &review).unwrap();
    let f = w.work().deliver(&rc, &review, &Delivery { note: "n".into(), findings: vec![finding(Level::P2, "x")], reviewed_sha: Some(sha("c1")) }).unwrap();
    w.work().decide(&t.tl, &f[0], FindingState::Accepted, Some("right")).unwrap();
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, causes: vec![f[0].clone()], ..new_task(Kind::Review, "b") }).unwrap();
    let (_, oc) = w.blind_worker(&t, &blind, &model("codex", None));
    assert_eq!(task_of(&w, &oc, &blind).unwrap().task.causes, [f[0].clone()]);
}

#[test]
fn r6_and_r7_read_a_line_and_the_commit_and_delivery_note_of_its_review() {
    // Code review P3 (R6/R7/5.4).
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    let (a, ac) = w.worker(&t, &model("codex", None));
    let review = w.delivered(&t, Kind::Review, Some(&line), &a.id, &ac, Some(&sha("c1")));
    let one: Line = w.n.b.read(|v| work::show_line(w.n.b, v, &t.tl, &line)).unwrap();
    assert_eq!(one.id, line);
    assert_eq!(w.n.b.read(|v| work::lines(w.n.b, v, &w.mc, &t.intent)).unwrap(), [one]);
    let detail = task_of(&w, &w.user, &review).unwrap();
    assert_eq!((detail.task.reviewed_sha, detail.delivery_note.as_deref()), (Some(sha("c1")), Some("done")));
    let u = w.team("two");
    not_allowed(w.n.b.read(|v| work::show_line(w.n.b, v, &u.tl, &line)));
}

#[test]
fn r7_an_intents_tasks_come_whole_with_all_their_children() {
    // Robustness P2-8, now with lists whole (services.md 4.3).
    let w = World::new();
    let t = w.team("one");
    let made: Vec<TaskId> = (0..5).map(|_| w.task(&t, Kind::Research, None)).collect();
    for n in 0..60 {
        w.work().add_evidence(&t.tl, &made[0], &format!("check {n}"), "ok", None).unwrap();
    }
    w.work().add_evidence(&t.tl, &made[2], "another check", "ok", None).unwrap();
    let listed = w.n.b.read(|v| work::tasks(w.n.b, v, &w.user, &t.intent)).unwrap();
    assert_eq!(listed.iter().map(|d| d.task.id.clone()).collect::<Vec<_>>(), made);
    let details: Vec<TaskDetail> = made.iter().map(|id| task_of(&w, &w.user, id).unwrap()).collect();
    assert_eq!(details[0].evidence.iter().map(|e| e.command.clone()).collect::<Vec<_>>(), (0..60).map(|n| format!("check {n}")).collect::<Vec<_>>());
    assert!(details[1].evidence.is_empty());
    assert_eq!(details[2].evidence.iter().map(|e| e.command.as_str()).collect::<Vec<_>>(), ["another check"]);
}

// --- fix round 2 ---

/// A team on machine B for an intent delegated to it, its first launch failed:
/// the setting of a retry crossing a launch.
fn failed_on_b(w: &World) -> (Here, IntentId, workriver::ids::AgentId) {
    let id = w.intent("remote");
    let here = Here { me: mid(B) };
    w.n.work(&here).delegate(&w.mc, &id, &here.me, None, None).unwrap();
    w.pass_on(&here);
    let lead = lead_of(w, &id);
    w.n.b.write(|u| work::launched(w.n.b, u, &here.me, &id, Err("no harness"))).unwrap();
    w.n.set_life(&lead, "stopped", false);
    (here, id, lead)
}

#[test]
fn x1_a_retry_after_the_launch_completed_is_refused() {
    // Review 2, P2-1: a second retry after the first was claimed and its launch completed on
    // B. (The second retry while the launch is still starting is
    // x1_a_second_start_request_after_the_claim_is_refused_and_makes_no_second_launch.)
    let w = World::new();
    let (here, id, lead) = failed_on_b(&w);
    w.work().start_team_again(&w.user, &id).unwrap();
    w.pass_on(&here);
    assert_eq!(w.n.teamleads(&id), vec![(lead.clone(), 2, Life::Starting)]);
    w.n.b.write(|u| work::launched(w.n.b, u, &here.me, &id, Ok(()))).unwrap();
    w.n.set_life(&lead, "running", false);
    // A second retry, as from a page that still shows the failed team.
    invalid(w.work().start_team_again(&w.user, &id), "neither closed nor stopped");
    w.pass_on(&here);
    assert_eq!(w.n.teamleads(&id), vec![(lead, 2, Life::Running)]);
    let bu = w.n.user_of();
    let team = w.n.b.read(|v| work::show_team(w.n.b, v, &bu, &id)).unwrap().unwrap();
    assert_eq!((team.state, team.tried), (TeamState::Working, 1));
}

#[test]
fn a_blind_reviewer_always_reaches_its_own_evidence() {
    // Review 2, P2-2: what the reader may not see is left out; what it may see is all there.
    let w = World::new();
    let t = w.team("one");
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Review, "b") }).unwrap();
    let (_, rc) = w.blind_worker(&t, &blind, &model("codex", None));
    for n in 0..60 {
        w.work().add_evidence(&t.tl, &blind, &format!("lead {n}"), "x", None).unwrap();
    }
    w.work().add_evidence(&rc, &blind, "mine", "ok", None).unwrap();
    let d = task_of(&w, &rc, &blind).unwrap();
    assert_eq!(d.evidence.iter().map(|e| e.command.as_str()).collect::<Vec<_>>(), vec!["mine"]);
    // What was added to its own task is part of what it asks.
    w.work().add_note(&t.tl, &blind, "the lead's").unwrap();
    assert_eq!(task_of(&w, &rc, &blind).unwrap().notes.len(), 1);
    // The teamlead sees all of it.
    let lead = task_of(&w, &t.tl, &blind).unwrap();
    assert_eq!((lead.evidence.len(), lead.evidence.last().map(|e| e.command.as_str()), lead.notes.len()), (61, Some("mine"), 1));
}

#[test]
fn r7_reads_the_tasks_dependencies_with_their_state_at_once() {
    // Review 2, P3-1: gates sharing one dropped predecessor, read in one list.
    let w = World::new();
    let t = w.team("one");
    let first = w.task(&t, Kind::Implement, None);
    let gates: Vec<TaskId> = (0..3).map(|_| w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![first.clone()], ..new_task(Kind::Gate, "g") }).unwrap()).collect();
    w.work().drop_task(&t.tl, &first, "not needed").unwrap();
    let page = w.n.b.read(|v| work::tasks(w.n.b, v, &w.user, &t.intent)).unwrap();
    let dropped: Vec<TaskId> = page.iter().filter(|d| task_of(&w, &w.user, &d.task.id).unwrap().predecessor_dropped).map(|d| d.task.id.clone()).collect();
    assert_eq!(dropped, gates);
    assert!(page.iter().filter(|d| gates.contains(&d.task.id)).all(|d| d.after == vec![first.clone()]));
}

#[test]
fn r4_and_r6_come_whole_in_their_order() {
    // Review 2, P3-2.
    let w = World::new();
    let made: Vec<IntentId> = (0..5).map(|n| w.intent(&format!("i{n}"))).collect();
    let seen: Vec<IntentId> = w.n.b.read(|v| work::intents(w.n.b, v, &w.mc, &w.project)).unwrap().into_iter().map(|i| i.id).collect();
    assert_eq!(seen, made);
    let t = w.team("lines");
    let lines: Vec<workriver::ids::LineId> = (0..5).map(|_| w.line(&t, None)).collect();
    let seen: Vec<workriver::ids::LineId> = w.n.b.read(|v| work::lines(w.n.b, v, &t.tl, &t.intent)).unwrap().into_iter().map(|l| l.id).collect();
    assert_eq!(seen, lines);
}

#[test]
fn t8_taking_an_unassigned_task_makes_the_assignment_reply() {
    // Review 2, P3-3 (chat.md 6: when the task gets an agent).
    let w = World::new();
    let t = w.team("one");
    let task = w.task(&t, Kind::Research, None);
    let _ = w.work().start_task(&t.tl, &task).unwrap();
    let replies = w.n.posted("assigned");
    assert_eq!((replies.len(), replies[0].recipient.as_deref(), replies[0].record.as_deref()), (1, Some(t.lead.id.as_str()), Some(task.as_str())));
    // A task that already had its agent gets no second reply when started.
    let (worker, wc) = w.worker(&t, &model("codex", None));
    let other = w.task(&t, Kind::Research, None);
    let _ = w.work().assign(&t.tl, &other, &worker.id).unwrap();
    let _ = w.work().start_task(&wc, &other).unwrap();
    assert_eq!(w.n.posted("assigned").len(), 2);
}

// --- fix round 3 ---

#[test]
fn x1_the_users_start_after_the_users_close_is_not_hidden_by_a_managers_later_one() {
    // Review 3, P2-2. B's team failed. The user closes the teamlead (at try 0); then a start
    // by the user and one by the manager are asked, in either order, with or without B's X1
    // run between the two. The manager's is refused (W13); the user's is newer than the
    // user's close: one launch, whatever the order, and the team leaves the start list.
    for user_first in [true, false] {
        for together in [true, false] {
            let w = World::new();
            let (here, id, lead) = failed_on_b(&w);
                    w.n.set_life(&lead, "closed", true);
            let order = if user_first { [&w.user, &w.mc] } else { [&w.mc, &w.user] };
            for c in order {
                let r = w.work().start_team_again(c, &id);
                if std::ptr::eq(c, &w.mc) {
                    assert!(r.is_err(), "the manager's start is refused, user first: {user_first}, together: {together}");
                } else {
                    r.unwrap();
                }
                if !together {
                    w.pass_on(&here);
                }
            }
            w.pass_on(&here);
            w.pass_on(&here);
            // One launch: one generation claimed after the close.
            let case = format!("user first: {user_first}, together: {together}");
            assert_eq!(w.n.teamleads(&id), vec![(lead.clone(), 2, Life::Starting)], "{case}");
            let bu = w.n.user_of();
            let team = w.n.b.read(|v| work::show_team(w.n.b, v, &bu, &id)).unwrap().unwrap();
            assert_eq!((team.state, team.tried), (TeamState::Starting, 1), "{case}");
        }
    }
}

#[test]
fn x1_a_managers_start_after_the_users_close_is_refused_and_starts_nothing() {
    // Review 3, P2-2: only a newer start by the user starts a teamlead the user closed. The
    // manager's request after the close is refused (W13): nothing starts, and the team is not
    // on the start list until the user's request.
    let w = World::new();
    let (here, id, lead) = failed_on_b(&w);
    w.n.set_life(&lead, "closed", true);
    invalid(w.work().start_team_again(&w.mc, &id), "only the user starts it again");
    w.pass_on(&here);
    assert_eq!(w.n.teamleads(&id), vec![(lead.clone(), 1, Life::Closed)]);
    w.work().start_team_again(&w.user, &id).unwrap();
    w.pass_on(&here);
    assert_eq!(w.n.teamleads(&id), vec![(lead, 2, Life::Starting)]);
}

#[test]
fn r7_a_blind_reviewer_reads_all_that_was_added_to_its_task() {
    // Review 3, P3-1: 51 notes of the teamlead on the blind task.
    let w = World::new();
    let t = w.team("one");
    let blind = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, ..new_task(Kind::Review, "b") }).unwrap();
    let (_, rc) = w.blind_worker(&t, &blind, &model("codex", None));
    for _ in 0..51 {
        w.work().add_note(&t.tl, &blind, "the lead's").unwrap();
    }
    assert_eq!(task_of(&w, &rc, &blind).unwrap().notes.len(), 51);
    assert_eq!(task_of(&w, &t.tl, &blind).unwrap().notes.len(), 51);
}

/// page.md 14.1: the sidebar lists the intents under way (draft, delegated) and the ended
/// list the done and abandoned, each in rank order, each a current attempt.
#[test]
fn the_intents_under_way_and_the_ended_are_two_lists() {
    let w = World::new();
    let draft = w.work().add_intent(&w.mc, &w.project, &new_intent("draft")).unwrap();
    let gone = w.work().add_intent(&w.mc, &w.project, &new_intent("gone")).unwrap();
    let t = w.team("delegated");
    let _ = w.work().abandon(&w.mc, &gone, None).unwrap();
    let list = |phase: Option<Phase>| -> Vec<IntentId> { w.n.b.read(|v| work::intents_of(w.n.b, v, &w.user, &w.project, phase)).unwrap().into_iter().map(|i| i.id).collect() };
    let under_way = list(Some(Phase::UnderWay));
    assert!(under_way.contains(&draft) && under_way.contains(&t.intent) && !under_way.contains(&gone), "{under_way:?}");
    assert_eq!(list(Some(Phase::Ended)), vec![gone.clone()]);
    assert_eq!(list(None).len(), under_way.len() + 1);
    // R4: a worker of another project's intent is refused either list.
    let (_, wc) = w.worker(&t, &model("codex", None));
    assert!(matches!(w.n.b.read(|v| work::intents_of(w.n.b, v, &wc, &w.project, Some(Phase::Ended))), Err(Error::NotAllowed(_))));
}

// --- a role's row, made with its intent (data.md 6.1) ---

/// The teamlead's row of `intent`, as `agents` holds it.
fn lead_row(w: &World, intent: &IntentId) -> Option<workriver::agents::Agent> {
    w.n.b.read(|v| workriver::agents::role(w.n.b, v, &w.project, Some(intent))).unwrap()
}

fn intents(w: &World) -> i64 {
    w.n.raw().query_row("SELECT COUNT(*) FROM intent", [], |r| r.get(0)).unwrap()
}

/// Each of the four that make an intent (W8, W15, W16, W18a's draft) makes its teamlead's row
/// in the same unit: `closed` at start 0, with no machine, harness, directory or starter; and
/// a row that cannot be written fails the intent with it.
#[test]
fn each_maker_of_an_intent_makes_its_teamleads_row_in_its_unit() {
    let w = World::new();
    let source = w.intent("source");
    w.work().delegate(&w.mc, &source, &w.n.me, None, None).unwrap();
    let old = w.intent("old");
    let todo = projects::add_todo(w.n.b, &w.mc, &w.project, &projects::NewTodo { title: "a to-do".into(), text: "its text".into(), size: None }).unwrap();
    let makers: Vec<(&str, Box<dyn Fn() -> Result<IntentId, Error> + '_>)> = vec![
        ("add", Box::new(|| w.work().add_intent(&w.mc, &w.project, &node::world::new_intent("added")))),
        ("supersede", Box::new(|| w.work().supersede(&w.mc, &old, &node::world::new_intent("after"), None))),
        ("split", Box::new(|| w.work().split(&w.mc, &source, &node::world::new_intent("split")))),
        ("draft", Box::new(|| projects::start_todo(w.n.b, &w.mc, &todo, &w.work()).map(|s| s.intent))),
    ];
    for (name, make) in &makers {
        // The row cannot be written: the intent is not made either.
        w.n.raw().execute_batch("CREATE TRIGGER no_lead BEFORE INSERT ON agent WHEN NEW.role = 'teamlead' BEGIN SELECT RAISE(ABORT, 'no teamlead row here'); END;").unwrap();
        let before = intents(&w);
        let e = make().expect_err(name);
        assert!(e.to_string().contains("no teamlead row here"), "{name}: {e}");
        assert_eq!(intents(&w), before, "{name}: no intent without its teamlead's row");
        w.n.raw().execute_batch("DROP TRIGGER no_lead;").unwrap();
        let id = make().unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = lead_row(&w, &id).unwrap_or_else(|| panic!("{name}: the teamlead's row"));
        assert_eq!(
            (r.role(), r.state, r.generation, r.machine, r.start, r.session),
            (Role::Teamlead, workriver::agents::AgentState::Closed, 0, None, None, None),
            "{name}"
        );
    }
}

/// runtime.md 12.4: a role's row never started has no close and is claimed as one closed: X1
/// claims the very row made with the intent, at start 1, with what it is started with.
#[test]
fn a_role_never_started_is_claimed_as_a_closed_agent() {
    let w = World::new();
    let id = w.intent("one");
    let made = lead_row(&w, &id).unwrap();
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    let lead = made.id;
    let r = w.n.row_of(&lead);
    let start = r.start.clone().expect("a claim writes its start");
    assert_eq!((r.state, r.generation, r.machine.as_ref(), start.started_by), (workriver::agents::AgentState::Starting, 1, Some(&w.n.me), workriver::agents::By::Workriver));
    assert_eq!(start.harness, intent_of(&w, &id).lead.harness);
    assert_eq!(std::path::PathBuf::from(start.dir), workriver::projects::project_dir(w.n.dir.path(), &w.project), "where this machine's data puts the project");
    assert_eq!(w.n.teamleads(&id).len(), 1, "one teamlead's row for the intent");
}

/// `start_team`'s branch for a teamlead starting, or running because a launch claimed for an
/// earlier `start_try` completed since: it only takes `tried` up, and claims nothing.
#[test]
fn x1_a_teamlead_starting_or_running_only_takes_tried_up() {
    let w = World::new();
    let id = w.intent("one");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    w.pass();
    let lead = lead_of(&w, &id);
    let raise = || w.n.raw().execute("UPDATE intent SET start_try = start_try + 1 WHERE id = ?1", [id.as_str()]).unwrap();
    // Starting: a newer request is taken as answered by the launch under way.
    raise();
    w.pass();
    assert_eq!(team_of(&w, &id).unwrap().tried, intent_of(&w, &id).start_try);
    // Running: the same.
    w.launched(&id, Ok(()));
    w.n.set_life(&lead, "running", false);
    raise();
    w.pass();
    assert_eq!(team_of(&w, &id).unwrap().tried, intent_of(&w, &id).start_try);
    assert_eq!(w.n.teamleads(&id), vec![(lead, 1, Life::Running)], "no new start was claimed");
}

/// agents-cli.md 5.2: W12 writes "This intent is delegated to you." in its own unit, once per
/// delegation, to the teamlead in the intent's channel, by workriver, naming the intent; a
/// draft has none. It waits for the teamlead's first start, which X1 claims after.
#[test]
fn w12_tells_the_teamlead_once_that_the_intent_is_delegated_to_it() {
    let w = World::new();
    let id = w.intent("one");
    assert!(w.n.posted("delegated").is_empty(), "a draft tells nobody");
    w.work().delegate(&w.mc, &id, &w.n.me, None, None).unwrap();
    let told = w.n.posted("delegated");
    assert_eq!(told.iter().map(|m| (m.intent.clone(), m.root.clone(), m.author.as_str(), m.recipient.as_deref(), m.record.as_deref())).collect::<Vec<_>>(), vec![(Some(id.clone()), None, "system", Some("teamlead"), Some(id.as_str()))]);
    let lead = lead_of(&w, &id);
    let waiting = w.n.b.read(|v| workriver::delivery::waiting(w.n.b, v, &lead)).unwrap();
    assert_eq!(waiting.len(), 1, "it waits for the teamlead, never started");
    w.pass();
    w.pass();
    assert_eq!(w.n.posted("delegated").len(), 1, "X1 writes none");
}

// --- the lines whose code is copied (machines.md 5.2) ---

/// The lines of this machine that are copied when what ended before `since` is not.
fn copied(w: &World, machine: &workriver::ids::MachineId, since: std::time::SystemTime) -> Vec<Copied> {
    w.n.b.read(|v| work::copied_lines(w.n.b, v, machine, since)).unwrap()
}

/// Sets when `line` ended to `ago` before now.
fn ended(w: &World, line: &workriver::ids::LineId, ago: std::time::Duration) {
    let at = humantime::format_rfc3339_millis(std::time::SystemTime::now() - ago).to_string();
    w.n.b.write(|u| Ok::<_, workriver_unit::Fault>(assert_eq!(u.conn().execute("UPDATE line SET ended_at = ?2 WHERE id = ?1", [line.as_str(), &at]).unwrap(), 1))).unwrap();
}

const HOUR: std::time::Duration = std::time::Duration::from_secs(3600);

#[test]
fn a_machines_copied_lines_are_its_open_ones_and_those_ended_since_with_a_repository_and_a_branch() {
    let w = World::new();
    let (t, other) = (w.team("t"), w.team("other"));
    let now = std::time::SystemTime::now();
    let [open, recent, old, dropped] = [(); 4].map(|()| w.line(&t, Some(&w.remote)));
    w.line(&t, None);
    let unnamed = NewLine { title: "no branch yet".into(), repository: Some(w.remote.clone()), ..NewLine::default() };
    w.work().add_line(&t.tl, &t.intent, &unnamed).unwrap();
    let elsewhere = w.line(&other, Some(&w.remote));
    w.n.b.write(|u| Ok::<_, workriver_unit::Fault>(u.conn().execute("UPDATE intent SET machine_id = ?2 WHERE id = ?1", [other.intent.as_str(), B]).unwrap())).unwrap();
    for l in [&recent, &old] {
        w.work().close_line(&t.tl, l, "the handoff").unwrap();
    }
    w.work().drop_line(&t.tl, &dropped).unwrap();
    ended(&w, &recent, HOUR);
    ended(&w, &old, 25 * HOUR);
    ended(&w, &dropped, 23 * HOUR);
    let ids = |machine, since| {
        let mut ids: Vec<_> = copied(&w, machine, since).into_iter().map(|c| c.line.id).collect();
        ids.sort();
        ids
    };
    let mut expected = vec![open.clone(), recent.clone(), dropped.clone()];
    expected.sort();
    assert_eq!(ids(&w.n.me, now - 24 * HOUR), expected);
    assert_eq!(ids(&w.n.me, now), [open], "by the caller's clock, not the store's");
    assert_eq!(ids(&mid(B), now - 24 * HOUR), [elsewhere], "each machine its own");
}

#[test]
fn a_lines_end_is_when_it_was_closed_or_dropped_until_it_is_reopened() {
    let w = World::new();
    let t = w.team("t");
    let (closed, dropped) = (w.line(&t, Some(&w.remote)), w.line(&t, Some(&w.remote)));
    let end = |id: &workriver::ids::LineId| copied(&w, &w.n.me, std::time::UNIX_EPOCH).into_iter().find(|c| c.line.id == *id).unwrap().ended_at;
    assert_eq!((end(&closed), end(&dropped)), (None, None));
    // The store writes milliseconds.
    let before = std::time::SystemTime::now() - std::time::Duration::from_millis(1);
    w.work().close_line(&t.tl, &closed, "the handoff").unwrap();
    w.work().drop_line(&t.tl, &dropped).unwrap();
    for id in [&closed, &dropped] {
        assert!(end(id).is_some_and(|at| at >= before && at <= std::time::SystemTime::now()));
    }
    // An edit after the end moves `updated_at` and not this.
    ended(&w, &closed, HOUR);
    let at = end(&closed);
    w.work().edit_line(&t.tl, &closed, &LineEdit { title: Some("a better title".into()), ..LineEdit::default() }).unwrap();
    assert_eq!(end(&closed), at);
    w.work().reopen_line(&t.tl, &closed).unwrap();
    assert_eq!(end(&closed), None);
    w.work().close_line(&t.tl, &closed, "again").unwrap();
    assert!(end(&closed) > at, "a second end has its own time");
}

/// The tasks of one team by the numbers of the present version's tests, each made by its
/// teamlead, who does them all.
struct Designing<'a> {
    w: &'a World,
    t: node::world::Team,
}

impl Designing<'_> {
    fn add(&self, kind: Kind, after: &[&TaskId], more: NewTask) -> TaskId {
        let subkind = (kind == Kind::Gate).then(|| "decide".to_string());
        self.w.work().add_task(&self.t.tl, &self.t.intent, &NewTask { kind, subkind, after: after.iter().map(|a| (*a).clone()).collect(), ..more }).unwrap()
    }
    fn plain(&self, kind: Kind, after: &[&TaskId]) -> TaskId {
        self.add(kind, after, new_task(kind, &format!("{kind:?}")))
    }
    fn review(&self, of: &TaskId) -> TaskId {
        self.add(Kind::Review, &[], NewTask { reviews: Some(of.clone()), ..new_task(Kind::Review, "review") })
    }
    fn answering(&self, kind: Kind, finding: &FindingId) -> TaskId {
        self.w.work().decide(&self.t.tl, finding, FindingState::Accepted, Some("right")).unwrap();
        self.add(kind, &[], NewTask { causes: vec![finding.clone()], ..new_task(kind, "answers a finding") })
    }
    fn revising(&self, of: &TaskId, after: &[&TaskId]) -> TaskId {
        self.add(Kind::Design, after, NewTask { revises: Some(of.clone()), ..new_task(Kind::Design, "revises a design") })
    }
    fn done(&self, id: &TaskId) -> Vec<FindingId> {
        let review = task_of(self.w, &self.t.tl, id).unwrap().task.kind == Kind::Review;
        self.w.work().start_task(&self.t.tl, id).unwrap();
        let findings = if review { vec![finding(Level::P2, "x")] } else { vec![] };
        self.w.work().deliver(&self.t.tl, id, &Delivery { note: format!("note of {id}"), findings, reviewed_sha: review.then(|| sha("a")) }).unwrap()
    }
    /// The user's answer to a gate, and what the teamlead is told.
    fn answer(&self, gate: &TaskId, v: Verdict) -> String {
        self.w.pass();
        self.w.n.b.write(|u| self.w.work().answer_gate(u, gate, &v, &InputId::new())).unwrap().unwrap();
        self.w.n.posted("gate_answered").pop().unwrap().text
    }
    fn earlier(&self, c: &Calling, id: &TaskId) -> Vec<Earlier> {
        self.history(c, id).earlier
    }
    fn history(&self, c: &Calling, id: &TaskId) -> work::History {
        self.w.n.b.read(|v| {
            let d = work::show_task(self.w.n.b, v, self.w.n.others, c, id)?;
            work::earlier(self.w.n.b, v, self.w.n.others, c, &d)
        }).unwrap()
    }
    fn before(&self, id: &TaskId) -> Vec<TaskId> {
        self.earlier(&self.t.tl, id).into_iter().map(|e| e.task).collect()
    }
    fn only(&self, id: &TaskId) -> Earlier {
        let mut all = self.earlier(&self.t.tl, id);
        assert_eq!(all.len(), 1, "{all:?}");
        all.remove(0)
    }
}

/// The present version's `designs_their_gates_and_their_revisions`: which design a gate asks
/// about, through reviews only; which design revises which; which stands in a design's place.
#[test]
fn designs_their_gates_and_their_revisions() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let older = d.plain(Kind::Design, &[]);
    let design = d.plain(Kind::Design, &[&older]);
    let review = d.review(&design);
    let gate = d.plain(Kind::Gate, &[&review]);
    let build = d.plain(Kind::Implement, &[&gate]);
    let code = d.review(&build);
    let merge = d.plain(Kind::Gate, &[&code]);
    assert!(d.before(&build).is_empty(), "none delivered yet");
    let of = |id: &TaskId, all: &[Earlier]| all.iter().find(|e| &e.task == id).cloned().unwrap();
    d.done(&older);
    d.done(&design);
    let on_design = d.done(&review);
    assert_eq!(d.before(&build), [older.clone(), design.clone()]);
    assert!(d.before(&older).is_empty());
    let all = d.earlier(&d.t.tl, &build);
    // The older design was asked about by nobody; the other by the gate through its review.
    assert_eq!((of(&older, &all).gate, of(&design, &all).gate, of(&design, &all).confirmed), (None, Some(gate.clone()), None));
    assert!(of(&design, &d.earlier(&d.t.tl, &review)).under_review && !of(&older, &d.earlier(&d.t.tl, &review)).under_review);
    // The gate says which design it asked about, and what to do next.
    let told = d.answer(&gate, Verdict::Problem("tokens belong in the keychain".into()));
    assert!(told.starts_with(&format!("The user did not confirm the design {design} in gate {gate}: revise the design.\nNext: a revised design task after this gate: `workriver task add {} --kind design --revises {design} --after {gate} ", d.t.intent)), "{told}");
    assert!(told.ends_with("\n\ntokens belong in the keychain") && !told.contains(older.as_str()), "{told}");
    assert_eq!(of(&design, &d.earlier(&d.t.tl, &build)).confirmed, Some(false));
    // A question to merge, asked after the work, is about no design.
    d.done(&build);
    let on_code = d.done(&code);
    assert_eq!(d.answer(&merge, Verdict::Done(None)), format!("The user confirmed gate {merge}.\nNext: do what it asked about, as the user decided."));
    assert_eq!(of(&design, &d.earlier(&d.t.tl, &build)).gate, Some(gate.clone()));

    // A design answering a finding about the code revises nothing.
    let other = d.answering(Kind::Design, &on_code[0]);
    assert_eq!(of(&design, &d.earlier(&d.t.tl, &build)).at_work.map(|r| r.task), None);
    d.done(&other);
    assert_eq!(d.before(&build), [older.clone(), design.clone()]);
    // One answering its review does, until it is dropped; it is itself shown what it revises.
    let dropped = d.answering(Kind::Design, &on_design[0]);
    assert_eq!(of(&design, &d.earlier(&d.t.tl, &build)).at_work.map(|r| r.task), Some(dropped.clone()));
    assert_eq!(of(&older, &d.earlier(&d.t.tl, &build)).at_work.map(|r| r.task), None);
    w.work().drop_task(&d.t.tl, &dropped, "not needed").unwrap();
    assert_eq!(of(&design, &d.earlier(&d.t.tl, &build)).at_work.map(|r| r.task), None);
    // One said to revise it does too.
    let second = d.revising(&design, &[&gate]);
    let seen = of(&design, &d.earlier(&d.t.tl, &second));
    assert!(seen.revises && seen.at_work.is_none() && seen.confirmed == Some(false), "{seen:?}");
    // Delivered, it stands in the old one's place for every task after that, and for itself not.
    d.done(&second);
    assert_eq!((d.before(&build), d.before(&second)), (vec![older.clone(), second.clone()], vec![older.clone(), design.clone()]));
    let stands = of(&second, &d.earlier(&d.t.tl, &build));
    assert_eq!((stands.in_place_of, stands.gate, stands.note), (Some(design.clone()), None, Some((format!("note of {second}"), false))));
    // Asked again: its gate is its own, and a third takes the place of both, once.
    let again = d.plain(Kind::Gate, &[&second]);
    d.answer(&again, Verdict::Problem("no".into()));
    let third = d.revising(&second, &[&again]);
    assert_eq!(d.before(&build), [older.clone(), second.clone()], "the third is not delivered yet");
    // Before and after its delivery the third sees the one it revises, once, as that.
    let history = || {
        let all = d.earlier(&d.t.tl, &third);
        assert_eq!(all.iter().map(|e| e.task.clone()).collect::<Vec<_>>(), [older.clone(), second.clone()]);
        let seen = of(&second, &all);
        assert_eq!((seen.revises, seen.in_place_of, seen.confirmed, seen.at_work.map(|r| r.task)), (true, Some(design.clone()), Some(false), None));
    };
    history();
    d.done(&third);
    history();
    let last = d.plain(Kind::Implement, &[&design, &third]);
    assert_eq!((d.before(&build), d.before(&last)), (vec![older.clone(), third.clone()], vec![older, third]));
}

/// A design's own read says how it stands: the latest gate that asks about it, the user's answer,
/// that it was amended since, and what revises it. Not before its delivery, of no other kind.
#[test]
fn a_delivered_design_says_how_it_stands_itself() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let design = d.plain(Kind::Design, &[]);
    let own = |id: &TaskId| d.history(&d.t.tl, id).own.map(|e| (e.gate, e.confirmed, e.amended_since, e.replaced_by.map(|r| r.task), e.at_work.map(|r| r.task)));
    assert_eq!(own(&design), None, "not delivered");
    d.done(&design);
    assert_eq!(own(&design), Some((None, None, false, None, None)), "it follows nothing, and still says so");
    let gate = d.plain(Kind::Gate, &[&design]);
    assert_eq!(own(&design), Some((Some(gate.clone()), None, false, None, None)));
    w.pass();
    w.work().amend(&d.t.tl, &design, &work::Amendment { note: Some("another".into()), ..Default::default() }, &Default::default()).unwrap();
    assert_eq!(own(&design), Some((Some(gate.clone()), None, true, None, None)));
    d.answer(&gate, Verdict::Problem("no".into()));
    let next = d.revising(&design, &[&gate]);
    let refused = |by: Option<&TaskId>, at_work: Option<&TaskId>| Some((Some(gate.clone()), Some(false), true, by.cloned(), at_work.cloned()));
    assert_eq!(own(&design), refused(None, Some(&next)));
    d.done(&next);
    assert_eq!(own(&design), refused(Some(&next), None));
    let again = d.plain(Kind::Gate, &[&next]);
    d.answer(&again, Verdict::Done(None));
    assert_eq!(own(&next), Some((Some(again), Some(true), false, None, None)));
    let look = d.plain(Kind::Research, &[&next]);
    d.done(&look);
    assert_eq!((own(&look), own(&gate)), (None, None));
}

/// What stands in a design's place is one rule: the design itself, a gate made now and a later
/// task name the same one, whatever order its revisions are delivered in; the one at work is
/// said apart, and never to the task that revises it.
#[test]
fn a_design_and_all_that_follow_it_name_the_same_revision() {
    // Two revisions of one design; the later made stands once it is delivered, else the other.
    for later_first in [true, false] {
        let w = World::new();
        let d = Designing { w: &w, t: w.team("one") };
        let design = d.plain(Kind::Design, &[]);
        d.done(&design);
        let (one, two) = (d.revising(&design, &[]), d.revising(&design, &[]));
        let seen = |by: Option<&TaskId>, at_work: Option<&TaskId>| {
            let own = d.history(&d.t.tl, &design).own.unwrap();
            assert_eq!((own.replaced_by.map(|r| r.task), own.at_work.map(|r| r.task)), (by.cloned(), at_work.cloned()));
            let stands = by.unwrap_or(&design);
            assert_eq!(&d.only(&d.plain(Kind::Implement, &[&design])).task, stands, "a later task");
            let gate = d.plain(Kind::Gate, &[&design]);
            w.pass();
            assert_eq!(d.history(&d.t.tl, &gate).asks.unwrap()[0].task, *stands, "a gate made now");
            w.work().drop_task(&d.t.tl, &gate, "asked for the test").unwrap();
            for r in [&one, &two] {
                let of = d.only(r);
                assert_eq!((of.task, of.revises, of.replaced_by, of.at_work), (design.clone(), true, None, None), "the revision itself");
            }
        };
        seen(None, Some(&two));
        if later_first {
            d.done(&two);
            seen(Some(&two), Some(&one));
            d.done(&one);
        } else {
            d.done(&one);
            seen(Some(&one), Some(&two));
            d.done(&two);
        }
        seen(Some(&two), None);
        // A chain: at work on the one that stands, then in its place; the one between says the same.
        let third = d.revising(&two, &[]);
        seen(Some(&two), Some(&third));
        assert_eq!(d.history(&d.t.tl, &two).own.unwrap().at_work, Some(Revision { task: third.clone(), title: "revises a design".into() }));
        let dropped = d.revising(&two, &[]);
        w.work().drop_task(&d.t.tl, &dropped, "not needed").unwrap();
        d.done(&third);
        seen(Some(&third), None);
        assert_eq!(d.history(&d.t.tl, &two).own.unwrap().replaced_by.unwrap().task, third);
        // One that another of the same design came before is replaced by nothing of its own.
        let own = d.history(&d.t.tl, &one).own.unwrap();
        assert_eq!((own.replaced_by, own.at_work), (None, None));
    }
}

/// The first task named in `--after` is the main one, whatever its id or number, in the list and
/// in the task's own read; one that follows nothing has none.
#[test]
fn the_first_task_named_is_the_main_one() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let (a, b, c) = (d.plain(Kind::Research, &[]), d.plain(Kind::Research, &[]), d.plain(Kind::Research, &[]));
    for named in [[&a, &b, &c], [&c, &a, &b], [&b, &c, &a]] {
        let t = d.plain(Kind::Implement, &named);
        let one = task_of(&w, &d.t.tl, &t).unwrap();
        let row = w.n.b.read(|v| work::tasks(w.n.b, v, &d.t.tl, &d.t.intent)).unwrap().into_iter().find(|r| r.task.id == t).unwrap();
        assert_eq!((one.main.as_ref(), row.main.as_ref()), (Some(named[0]), Some(named[0])));
        assert_eq!((&one.after[0], &row.after[0], one.after.len()), (named[0], named[0], 3));
    }
    assert_eq!(task_of(&w, &d.t.tl, &a).unwrap().main, None);
}

/// An edge says no revision: a design after the gate at which two were not confirmed takes the
/// place of the one it was said to revise, and of neither when nothing was said. The message
/// names both, and that each needs its own.
#[test]
fn a_revision_is_said_and_never_read_from_an_edge() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let (a, b) = (d.plain(Kind::Design, &[]), d.plain(Kind::Design, &[]));
    d.done(&a);
    d.done(&b);
    let gate = d.plain(Kind::Gate, &[&a, &b]);
    let told = d.answer(&gate, Verdict::Problem("a is wrong".into()));
    assert!(told.starts_with(&format!("The user did not confirm the design {a}, {b} in gate {gate}")) && told.contains("--revises DESIGN --after") && told.contains("(one for each of them that changes)"), "{told}");
    let apart = d.plain(Kind::Design, &[&gate]);
    d.done(&apart);
    assert_eq!(d.before(&d.plain(Kind::Implement, &[&apart])), [a.clone(), b.clone(), apart.clone()]);
    let c = d.revising(&a, &[&gate]);
    d.done(&c);
    assert_eq!(d.before(&d.plain(Kind::Implement, &[&c])), [b.clone(), c.clone()]);
    // A finding revises the design its review names, not one the review also comes after.
    let review = d.add(Kind::Review, &[&b], NewTask { reviews: Some(c.clone()), ..new_task(Kind::Review, "review") });
    let found = d.done(&review);
    let e = d.answering(Kind::Design, &found[0]);
    d.done(&e);
    assert_eq!(d.before(&d.plain(Kind::Implement, &[&e])), [b.clone(), e]);

    // One for findings about two designs has to say which: neither is it because it comes first.
    // Several findings of one design, a revision said, and work of another kind need nothing.
    let two = |on: &TaskId| (0..2).map(|_| { let f = d.done(&d.review(on)).remove(0); w.work().decide(&d.t.tl, &f, FindingState::Accepted, Some("right")).unwrap(); f }).collect::<Vec<_>>();
    let (of_a, of_b) = (two(&a), two(&b));
    let made = |kind: Kind, causes: &[&FindingId], revises: Option<&TaskId>| w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { causes: causes.iter().map(|f| (*f).clone()).collect(), revises: revises.cloned(), ..new_task(kind, "answers") });
    for causes in [[&of_a[0], &of_b[0]], [&of_b[0], &of_a[0]]] {
        let no = made(Kind::Design, &causes, None).unwrap_err().to_string();
        assert!(no.contains("about different designs") && no.contains("--revises"), "{no}");
        made(Kind::Design, &causes, Some(&b)).unwrap();
        made(Kind::Implement, &causes, None).unwrap();
    }
    made(Kind::Design, &[&of_a[0], &of_a[1]], None).unwrap();

    // Only a design revises, only a design, of the same intent.
    let other = Designing { w: &w, t: w.team("two") };
    let refused = |kind: Kind, of: &TaskId| w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { revises: Some(of.clone()), ..new_task(kind, "no") }).unwrap_err().to_string();
    assert!(refused(Kind::Implement, &a).contains("only a design revises"));
    assert!(refused(Kind::Design, &review).contains("only a design revises"));
    assert!(refused(Kind::Design, &other.plain(Kind::Design, &[])).contains("of another intent"));
}

/// A gate asks about what is delivered: a design its review names that is unfinished or dropped
/// is not in the answer, and the answer is not that design's when it is delivered later.
#[test]
fn a_gate_binds_only_a_delivered_design() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    for dropped in [false, true] {
        let design = d.plain(Kind::Design, &[]);
        if dropped {
            w.work().drop_task(&d.t.tl, &design, "not needed").unwrap();
        }
        let review = d.review(&design);
        d.done(&review);
        let gate = d.plain(Kind::Gate, &[&review]);
        assert_eq!(d.history(&d.t.tl, &gate).asks, None, "it does not ask yet");
        assert_eq!(d.answer(&gate, Verdict::Done(None)), format!("The user confirmed gate {gate}.\nNext: do what it asked about, as the user decided."));
        let build = d.plain(Kind::Implement, &[&gate]);
        assert!(d.before(&build).is_empty());
        if !dropped {
            d.done(&design);
            let seen = d.only(&build);
            assert_eq!((seen.task, seen.gate, seen.confirmed), (design.clone(), None, None), "the answer was before its delivery");
            let h = d.history(&d.t.tl, &gate);
            assert_eq!((h.asks, h.earlier.len()), (Some(vec![]), 1), "it asked about none, and says so");
        }
    }
}

/// A gate put after the review of an older version asks about the newest delivered one: the
/// worker that is kept, the answer and the next task all name it. One delivered while the gate
/// waits is not what the user was shown.
#[test]
fn a_gate_and_all_that_follow_it_name_the_same_revision() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let kept = |x: &workriver::access::AgentRef| w.n.b.read(|v| work::awaited(w.n.b, v, &x.id)).unwrap();
    let ((x1, c1), (x2, c2)) = (w.worker(&d.t, &model("codex", None)), w.worker(&d.t, &model("codex", None)));
    let first = w.delivered(&d.t, Kind::Design, None, &x1.id, &c1, None);
    let review = d.review(&first);
    let found = d.done(&review);
    let second = d.answering(Kind::Design, &found[0]);
    w.work().assign(&d.t.tl, &second, &x2.id).unwrap();
    w.work().start_task(&c2, &second).unwrap();
    w.work().deliver(&c2, &second, &note("the second")).unwrap();
    let gate = d.plain(Kind::Gate, &[&review]);
    let build = d.plain(Kind::Implement, &[&gate]);
    for waits in [false, true] {
        if waits {
            w.pass();
        }
        assert_eq!((kept(&x1), kept(&x2)), (false, true));
        let seen = d.only(&build);
        assert_eq!((seen.task, seen.gate, seen.confirmed), (second.clone(), Some(gate.clone()), None));
    }
    // The gate's own read names what it asks about, apart from the rest; what comes later is
    // not that, before the answer and after it.
    let own = |asked: Option<bool>, others: &[TaskId]| {
        let h = d.history(&d.t.tl, &gate);
        let asks = h.asks.expect("a gate that waits says what it asks about");
        assert_eq!(asks.iter().map(|e| (e.task.clone(), e.gate.clone(), e.confirmed, e.note.clone().unwrap().0)).collect::<Vec<_>>(), [(second.clone(), Some(gate.clone()), asked, "the second".to_string())]);
        assert_eq!(h.earlier.into_iter().map(|e| e.task).collect::<Vec<_>>(), others);
    };
    own(None, &[]);
    let third = d.revising(&second, &[]);
    d.done(&third);
    own(None, std::slice::from_ref(&third));
    assert!(kept(&x2), "the gate still asks about the second");
    let told = d.answer(&gate, Verdict::Done(None));
    assert!(told.starts_with(&format!("The user confirmed the design {second} in gate {gate}.")), "{told}");
    assert!(!kept(&x2));
    own(Some(true), std::slice::from_ref(&third));
    let seen = d.only(&build);
    assert_eq!((seen.task, seen.gate, seen.confirmed, seen.in_place_of), (third, None, None, Some(second)), "nobody was asked about the third");
}

/// What had begun on a delivery stays with it when that is amended, and says so; what had not yet
/// begun reads the new one. The teamlead is told what to do about the first, and the same again.
#[test]
fn what_began_on_a_delivery_stays_with_it_when_it_is_amended() {
    use workriver::work::Amendment;
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Gate { None, Todo, Waiting, Answered }
    for gate_is in [Gate::None, Gate::Todo, Gate::Waiting, Gate::Answered] {
        for started in [false, true] {
            let at = format!("{gate_is:?}, review started: {started}");
            let w = World::new();
            let d = Designing { w: &w, t: w.team("one") };
            let design = d.plain(Kind::Design, &[]);
            d.done(&design);
            // The review stands beside the gate, so that each has its own state.
            let review = d.review(&design);
            if started {
                w.work().start_task(&d.t.tl, &review).unwrap();
            }
            let gate = (gate_is != Gate::None).then(|| d.plain(Kind::Gate, &[&design]));
            if gate_is == Gate::Waiting { w.pass(); }
            if gate_is == Gate::Answered { d.answer(gate.as_ref().unwrap(), Verdict::Done(None)); }
            let old = format!("note of {design}");
            let read_earlier = || d.history(&d.t.tl, &review).read_earlier;
            assert!(!read_earlier(), "{at}");
            w.work().amend(&d.t.tl, &design, &Amendment { note: Some("amended".into()), ..Amendment::default() }, &Default::default()).unwrap();

            let g = gate.as_ref().map(ToString::to_string).unwrap_or_default();
            let mut says = Vec::new();
            if started { says.push(format!("Review {review} started on the delivery before.")); }
            let again = if started { "add the review again and a new decide gate after it" } else { "add a new decide gate" };
            match gate_is {
                Gate::Waiting => says.push(format!("Gate {g} waits and still asks the user about the delivery before. If the change matters to the answer: drop it (`workriver task drop {g} --reason \"...\"`), then {again}.")),
                Gate::Answered => {
                    says.push(format!("The user answered gate {g} about the delivery before, and the answer stays with that one."));
                    says.push(format!("If the change matters to {}, ask for it again.", if started { "the review" } else { "the answer" }));
                }
                _ if started => says.push("If the change matters to the review, ask for it again.".into()),
                _ => {}
            }
            let all = [vec!["The delivery was amended: the note. This takes the place of the one before.".to_string()], says].concat().join(" ");
            assert_eq!(told(&w, &design).0, all, "{at}");

            // Started after it, a review reads the new one.
            if !started { w.work().start_task(&d.t.tl, &review).unwrap(); }
            assert_eq!(read_earlier(), started, "{at}");
            assert_eq!(told(&w, &design).0, all, "{at}: given again it says the same");

            let Some(gate) = gate else { continue };
            if gate_is == Gate::Todo { w.pass(); }
            let late = matches!(gate_is, Gate::Waiting | Gate::Answered);
            let asks = || d.history(&d.t.tl, &gate).asks.unwrap().into_iter().map(|e| (e.note.unwrap().0, e.confirmed, e.amended_since)).collect::<Vec<_>>();
            let text = if late { old } else { "amended".to_string() };
            assert_eq!(asks(), [(text.clone(), (gate_is == Gate::Answered).then_some(true), late)], "{at}");
            if gate_is != Gate::Answered {
                let line = format!("\nAmended after the gate began to wait, so that the answer is about the delivery before: {design}.");
                assert_eq!(d.answer(&gate, Verdict::Done(None)).ends_with(&line), late, "{at}");
            }
            assert_eq!(asks(), [(text, Some(true), late)], "{at}: the answer stays with what was shown");
            // A later task reads the design as it stands, and that the user confirmed the one before.
            let seen = d.only(&d.plain(Kind::Implement, &[&gate]));
            assert_eq!((seen.note.unwrap().0.as_str(), seen.gate, seen.confirmed, seen.amended_since), ("amended", Some(gate), Some(true), late), "{at}");
        }
    }
}

/// Each is named with the delivery it is bound to, whatever was corrected: what began on the one
/// just replaced, and what began on one before that, apart; and what a correction said, it says again.
#[test]
fn what_began_is_named_with_the_delivery_it_is_bound_to() {
    use workriver::work::Amendment;
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    // A task whose list of findings can be replaced, corrected in its checks, its note and its list.
    let t = d.review(&{ let i = d.plain(Kind::Design, &[]); d.done(&i); i });
    d.done(&t);
    let on_it = || d.add(Kind::Review, &[], NewTask { reviews: Some(t.clone()), ..new_task(Kind::Review, "of it") });
    // A round: a review started, a gate answered and one that waits, all on what is delivered now.
    let design = d.plain(Kind::Design, &[]);
    d.done(&design);
    let round = |of: &TaskId| {
        let review = d.review(of);
        w.work().start_task(&d.t.tl, &review).unwrap();
        let (answered, waits) = (d.plain(Kind::Gate, &[of]), d.plain(Kind::Gate, &[of]));
        d.answer(&answered, Verdict::Done(None));
        (review, answered, waits)
    };
    let amend = |of: &TaskId, a: Amendment| w.work().amend(&d.t.tl, of, &a, &Default::default()).map(|_| told(&w, of).0).unwrap();
    let noted = |n: &str| Amendment { note: Some(n.into()), ..Amendment::default() };
    let rest = |waits: &[&TaskId]| waits.iter().map(|g| format!("If the change matters to the answer: drop it (`workriver task drop {g} --reason \"...\"`), then add the review again and a new decide gate after it.")).collect::<Vec<_>>();

    let (r1, a1, w1) = round(&design);
    let first = amend(&design, noted("b"));
    assert!(first.contains(&format!("Review {r1} started on the delivery before. The user answered gate {a1} about the delivery before, and the answer stays with that one. Gate {w1} waits and still asks the user about the delivery before. {}", rest(&[&w1])[0])) && !first.contains("still earlier"), "{first}");
    let (r2, a2, w2) = round(&design);
    let r0 = d.review(&design);
    let second = amend(&design, noted("c"));
    for says in [
        format!("Review {r2} started on the delivery before. Review {r1} started on a still earlier delivery."),
        format!("The user answered gate {a1} about a still earlier delivery, and the answer stays with that one."),
        format!("The user answered gate {a2} about the delivery before, and the answer stays with that one."),
        format!("Gate {w1} waits and still asks the user about a still earlier delivery. {}", rest(&[&w1])[0]),
        format!("Gate {w2} waits and still asks the user about the delivery before. {}", rest(&[&w2])[0]),
    ] {
        assert!(second.contains(&says), "{says}\n{second}");
    }
    assert!(!second.contains(r0.as_str()), "one not started reads the new one: {second}");
    assert_eq!(told(&w, &design).0, second, "given again it says the same");
    // A check corrected alone makes a delivery too.
    let check = w.work().add_evidence(&d.t.tl, &design, "check", "1 failed", None).unwrap();
    w.work().start_task(&d.t.tl, &r0).unwrap();
    w.work().add_evidence_with(&d.t.tl, &design, "check", "ok", None, &[], Some(&check)).unwrap();
    let third = told(&w, &design).0;
    assert!(third.contains(&format!("Review {r0} started on the delivery before. Review {r1}, {r2} started on a still earlier delivery.")) && third.matches("the delivery before").count() == 1, "{third}");

    // The findings replaced: the same.
    let one = on_it();
    w.work().start_task(&d.t.tl, &one).unwrap();
    let list = || Amendment { findings: Some(vec![finding(Level::P1, "another")]), ..Amendment::default() };
    let said = amend(&t, list());
    assert!(said.contains(&format!("Review {one} started on the delivery before.")), "{said}");
    let two = on_it();
    w.work().start_task(&d.t.tl, &two).unwrap();
    let said = amend(&t, Amendment { findings: Some(vec![finding(Level::P1, "a third")]), ..Amendment::default() });
    assert!(said.contains(&format!("Review {two} started on the delivery before. Review {one} started on a still earlier delivery.")), "{said}");
}

/// A blind review is told nothing of what became of what it reviews; its readers are.
#[test]
fn a_blind_review_is_not_told_that_it_read_an_earlier_delivery() {
    use workriver::work::Amendment;
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let work = d.plain(Kind::Implement, &[]);
    d.done(&work);
    let review = d.add(Kind::Review, &[], NewTask { reviews: Some(work.clone()), blind: true, ..new_task(Kind::Review, "blind") });
    let (_, blind) = w.blind_worker(&d.t, &review, &model("codex", None));
    w.work().start_task(&blind, &review).unwrap();
    w.work().amend(&d.t.tl, &work, &Amendment { note: Some("amended".into()), ..Amendment::default() }, &Default::default()).unwrap();
    let read = |c: &Calling| (d.history(c, &review).read_earlier, task_of(&w, c, &review).unwrap().task.read.is_some());
    assert_eq!((read(&blind), read(&d.t.tl), read(&w.user)), ((false, false), (true, true), (true, true)));
}

/// Every gate that still asks about a result keeps its agent, whichever is answered first and
/// whatever a later one says.
#[test]
fn any_open_gate_about_a_result_keeps_its_agent() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let kept = |x: &workriver::access::AgentRef| w.n.b.read(|v| work::awaited(w.n.b, v, &x.id)).unwrap();
    for (kind, first) in [(Kind::Design, 0), (Kind::Research, 1)] {
        let (x, c) = w.worker(&d.t, &model("codex", None));
        let result = w.delivered(&d.t, kind, None, &x.id, &c, None);
        let gates = [d.plain(Kind::Gate, &[&result]), d.plain(Kind::Gate, &[&result])];
        w.pass();
        d.answer(&gates[first], Verdict::Done(None));
        assert!(kept(&x), "{kind:?}: the other gate still asks");
        // Each says its own answer of the result, not the other's.
        let said = |g: &TaskId| d.history(&d.t.tl, g).asks.unwrap()[0].confirmed;
        assert_eq!((said(&gates[first]), said(&gates[1 - first])), (Some(true), None));
        if first == 0 { d.answer(&gates[1], Verdict::Done(None)); } else { w.work().drop_task(&d.t.tl, &gates[0], "not needed").unwrap(); }
        assert!(!kept(&x), "{kind:?}: none asks any more");
    }
}

/// Two revisions of one design made side by side: each is shown the design it revises, not
/// the other's, before and after its own delivery; and so for two findings of one review.
#[test]
fn each_of_two_revisions_sees_the_design_it_revises() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let oldest = d.plain(Kind::Design, &[]);
    d.done(&oldest);
    let first = d.revising(&oldest, &[]);
    d.done(&first);
    let review = d.review(&first);
    w.work().start_task(&d.t.tl, &review).unwrap();
    let two = ["x", "y"].map(|text| finding(Level::P2, text)).to_vec();
    let found = w.work().deliver(&d.t.tl, &review, &Delivery { note: "two".into(), findings: two, reviewed_sha: Some(sha("a")) }).unwrap();
    let pairs = [
        [d.revising(&first, &[]), d.revising(&first, &[&oldest])],
        [d.answering(Kind::Design, &found[0]), d.answering(Kind::Design, &found[1])],
    ];
    for [one, other] in pairs {
        d.done(&one);
        for delivered in [false, true] {
            if delivered {
                d.done(&other);
            }
            let seen = d.only(&other);
            assert_eq!((seen.task, seen.revises, seen.note.unwrap().0), (first.clone(), true, format!("note of {first}")));
        }
    }
}

/// A gate after a gate asks once that one is answered, as in the present version, and is about
/// no design the first one asked about.
#[test]
fn a_gate_after_an_answered_gate_waits() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let design = d.plain(Kind::Design, &[]);
    d.done(&design);
    let first = d.plain(Kind::Gate, &[&design]);
    let second = d.plain(Kind::Gate, &[&first]);
    let state = |t: &TaskId| task_of(&w, &d.t.tl, t).unwrap().task.state;
    w.pass();
    assert_eq!((state(&first), state(&second)), (TaskState::Waiting, TaskState::Todo));
    d.answer(&first, Verdict::Done(None));
    w.pass();
    assert_eq!(state(&second), TaskState::Waiting);
    assert!(d.answer(&second, Verdict::Done(None)).starts_with(&format!("The user confirmed gate {second}.")));
}

/// Reviews that follow each other by both links are walked once each: a walk of every path would
/// take 2^40 steps.
#[test]
fn a_gate_after_many_linked_reviews_is_asked_at_once() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let design = d.plain(Kind::Design, &[]);
    d.done(&design);
    let mut last = design.clone();
    for _ in 0..40 {
        last = d.add(Kind::Review, &[&last, &design], NewTask { reviews: Some(last.clone()), ..new_task(Kind::Review, "review") });
        d.done(&last);
    }
    let gate = d.plain(Kind::Gate, &[&last]);
    assert!(d.answer(&gate, Verdict::Done(None)).starts_with(&format!("The user confirmed the design {design} in gate {gate}.")));
}

/// A design on one line, its gate and its revision on another, the work on both: the line does
/// not matter to what a gate asks about nor to what stands in a design's place.
#[test]
fn a_design_its_gate_and_its_revision_across_two_lines() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let (one, two) = (w.line(&d.t, None), w.line(&d.t, None));
    assert_ne!(one, two);
    let on = |line: &workriver::ids::LineId, kind: Kind, after: &[&TaskId], revises: Option<&TaskId>| d.add(kind, after, NewTask { line: Some(line.clone()), revises: revises.cloned(), ..new_task(kind, "on a line") });
    let design = on(&one, Kind::Design, &[], None);
    d.done(&design);
    let gate = on(&two, Kind::Gate, &[&design], None);
    let (here, there) = (on(&one, Kind::Implement, &[&gate], None), on(&two, Kind::Implement, &[&gate], None));
    assert!(d.answer(&gate, Verdict::Problem("no".into())).starts_with(&format!("The user did not confirm the design {design} in gate {gate}")));
    let revised = on(&two, Kind::Design, &[&gate], Some(&design));
    for build in [&here, &there] {
        let seen = d.only(build);
        assert_eq!((seen.task, seen.confirmed, seen.at_work.map(|r| r.task)), (design.clone(), Some(false), Some(revised.clone())));
    }
    d.done(&revised);
    let again = on(&one, Kind::Gate, &[&revised], None);
    d.answer(&again, Verdict::Done(None));
    for build in [&here, &there] {
        let seen = d.only(build);
        assert_eq!((seen.task, seen.confirmed, seen.in_place_of), (revised.clone(), Some(true), Some(design.clone())));
    }
}

/// The present version's `design_tasks_decide_gates_and_revised_findings` for what is told: a
/// confirmed design's gate names the design and the next step; a gate of another kind keeps
/// its words, though it follows a design; one not confirmed and about no design says so.
#[test]
fn the_answer_of_a_decide_gate_says_what_was_decided() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let design = d.plain(Kind::Design, &[]);
    d.done(&design);
    let confirm = d.plain(Kind::Gate, &[&design]);
    let told = d.answer(&confirm, Verdict::Done(Some("go".into())));
    assert!(told.starts_with(&format!("The user confirmed the design {design} in gate {confirm}.\nNext: hand out the implementation accordingly, after this gate: `workriver task add {} --kind implement --after {confirm} ", d.t.intent)) && told.ends_with("\n\ngo"), "{told}");
    let deploy = w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { subkind: Some("deploy".into()), after: vec![design], ..new_task(Kind::Gate, "deploy") }).unwrap();
    assert_eq!(d.answer(&deploy, Verdict::Done(None)), "The user answered the gate: done.");
    let research = d.plain(Kind::Research, &[]);
    d.done(&research);
    let asks = d.plain(Kind::Gate, &[&research]);
    assert_eq!(d.answer(&asks, Verdict::Problem("which one?".into())), format!("The user did not confirm gate {asks}.\nNext: the work behind it waits until what the user says is dealt with.\n\nwhich one?"));
}

/// The present version's `the_agent_of_a_result_is_kept...`: the agent of a delivered design or
/// research is awaited while the latest gate that asks about it is not answered, found through
/// its reviews; not once it is answered or dropped, nor with no gate.
#[test]
fn a_results_gate_is_found_through_its_reviews_and_keeps_its_agent() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let kept = |x: &workriver::access::AgentRef| w.n.b.read(|v| work::awaited(w.n.b, v, &x.id)).unwrap();
    for kind in [Kind::Design, Kind::Research, Kind::Implement] {
        let (x, xc) = w.worker(&d.t, &model("codex", None));
        let result = w.delivered(&d.t, kind, None, &x.id, &xc, None);
        assert!(!kept(&x), "nobody is asked");
        let review = d.review(&result);
        let gate = d.plain(Kind::Gate, &[&review]);
        assert_eq!(kept(&x), kind != Kind::Implement, "{kind:?}");
        w.work().drop_task(&d.t.tl, &gate, "not needed").unwrap();
        assert!(!kept(&x));
        d.done(&review);
        let again = d.plain(Kind::Gate, &[&review]);
        assert_eq!(kept(&x), kind != Kind::Implement, "asked again");
        d.answer(&again, Verdict::Done(None));
        assert!(!kept(&x));
    }
}

/// A blind worker is told of no other task: nothing of what was designed before its own.
#[test]
fn a_blind_worker_is_not_told_of_the_designs_before_its_task() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let design = d.plain(Kind::Design, &[]);
    d.done(&design);
    let blind = d.add(Kind::Tests, &[&design], NewTask { blind: true, ..new_task(Kind::Tests, "blind") });
    let (_, c) = w.blind_worker(&d.t, &blind, &model("claude", None));
    assert_eq!(d.only(&blind).task, design, "its teamlead is");
    assert!(d.earlier(&c, &blind).is_empty());
    // Nor, of a design of its own, of the gate that asks about it.
    let own = d.add(Kind::Design, &[], NewTask { blind: true, ..new_task(Kind::Design, "blind") });
    let (_, c) = w.blind_worker(&d.t, &own, &model("claude", None));
    d.plain(Kind::Gate, &[&own]);
    w.work().start_task(&c, &own).unwrap();
    w.work().deliver(&c, &own, &Delivery { note: "so".into(), findings: vec![], reviewed_sha: None }).unwrap();
    assert!(d.history(&d.t.tl, &own).own.unwrap().gate.is_some() && d.history(&c, &own).own.is_none());
}

/// An intent's list says which implement tasks were delivered with no check run; of no other
/// kind, and no more once one is recorded.
#[test]
fn the_list_says_which_delivered_work_has_no_check() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let (built, design, open) = (d.plain(Kind::Implement, &[]), d.plain(Kind::Design, &[]), d.plain(Kind::Implement, &[]));
    d.done(&built);
    d.done(&design);
    let untested = || w.n.b.read(|v| work::tasks(w.n.b, v, &d.t.tl, &d.t.intent)).unwrap().into_iter().filter(|r| r.untested).map(|r| r.task.id).collect::<Vec<_>>();
    assert_eq!(untested(), [built.clone()], "not {design}, nor {open}");
    w.work().add_evidence(&d.t.tl, &built, "cargo test", "12 passed", None).unwrap();
    assert!(untested().is_empty());
}

fn option(id: &str, label: &str) -> GateOption {
    GateOption { id: id.into(), label: label.into(), needs_note: false }
}

fn two_options() -> Vec<GateOption> {
    vec![option("merge", "核对通过后合并并推送"), GateOption { needs_note: true, ..option("hold", "Not yet") }]
}

/// The present version's `only_the_subset_built_from_good_options_is_accepted`, of a list that is
/// no A2UI: when the gate is made and when it is edited, by the same rule; a refusal writes nothing.
#[test]
fn a_gate_offers_only_a_good_list() {
    let w = World::new();
    let t = w.team("one");
    let gate = |options: Vec<GateOption>| NewTask { subkind: Some("decide".into()), options, ..new_task(Kind::Gate, "which?") };
    let made = w.work().add_task(&t.tl, &t.intent, &gate(two_options())).unwrap();
    let offered = |id: &TaskId| task_of(&w, &t.tl, id).unwrap().task.options;
    assert_eq!(offered(&made), two_options());
    let list = |ids: &[&str]| ids.iter().map(|id| option(id, "x")).collect::<Vec<_>>();
    let label = |label: &str| vec![option("a", label), option("b", "B")];
    let nine: Vec<String> = (0..9).map(|k| format!("o{k}")).collect();
    let nine: Vec<&str> = nine.iter().map(String::as_str).collect();
    let long = "a".repeat(33);
    let cases = [
        (list(&["a"]), "a choice has 2 to 8 options, not 1"),
        (list(&nine), "a choice has 2 to 8 options, not 9"),
        (list(&["A", "b"]), "an option's ID is 1 to 32 of [a-z0-9-], not \"A\""),
        (list(&["", "b"]), "an option's ID is 1 to 32 of [a-z0-9-], not \"\""),
        (list(&["b", &long]), "an option's ID is 1 to 32 of [a-z0-9-], not \"aaa"),
        (list(&["a", "other"]), "an option's ID may not be other: workriver adds Other with a note to every choice itself"),
        (list(&["a", "b", "a"]), "option a is given twice"),
        (label(" "), "option a's label is one line of 1 to 200 characters"),
        (label("\u{2060}"), "option a's label"),
        (label("\u{200D}\u{200C} "), "option a's label"),
        (label("two\nlines"), "option a's label"),
        (label("two\u{2028}lines"), "option a's label"),
        (label(&"长".repeat(201)), "option a's label"),
    ];
    for (options, says) in cases {
        invalid(w.work().add_task(&t.tl, &t.intent, &gate(options.clone())), says);
        invalid(w.work().edit_task(&t.tl, &made, &TaskEdit { options: Some(options), ..TaskEdit::default() }).map(|_| ()), says);
    }
    let tasks = w.n.b.read(|v| work::tasks(w.n.b, v, &t.tl, &t.intent)).unwrap();
    assert_eq!((tasks.iter().filter(|r| r.task.kind == Kind::Gate).count(), offered(&made)), (1, two_options()), "a refusal writes nothing");
    for good in [list(&nine[..8]), label(&"长".repeat(200)), label("👩\u{200D}🚀"), list(&["a", &long[..32]])] {
        w.work().edit_task(&t.tl, &made, &TaskEdit { options: Some(good.clone()), ..TaskEdit::default() }).unwrap();
        assert_eq!(offered(&made), good, "the whole list anew");
    }
    // An edit of something else leaves them; an empty list takes them away.
    w.work().edit_task(&t.tl, &made, &TaskEdit { title: Some("another".into()), ..TaskEdit::default() }).unwrap();
    assert!(!offered(&made).is_empty());
    w.work().edit_task(&t.tl, &made, &TaskEdit { options: Some(vec![]), ..TaskEdit::default() }).unwrap();
    assert!(offered(&made).is_empty());
}

/// Options are a decide gate's: any other kind of task and any other gate is refused, made or edited.
#[test]
fn only_a_decide_gate_offers_options() {
    let w = World::new();
    let t = w.team("one");
    let kinds = [Kind::Implement, Kind::Review, Kind::Design, Kind::Research, Kind::Tests];
    let all = kinds.map(|k| (k, new_task(k, "x").subkind)).into_iter().chain(["test", "deploy"].map(|s| (Kind::Gate, Some(s.to_string()))));
    let reviewed = w.work().add_task(&t.tl, &t.intent, &new_task(Kind::Implement, "reviewed")).unwrap();
    for (kind, subkind) in all {
        let new = NewTask { subkind, reviews: (kind == Kind::Review).then(|| reviewed.clone()), ..new_task(kind, "x") };
        let says = "options are for a decide gate: --kind gate --gate decide --option ID=LABEL";
        invalid(w.work().add_task(&t.tl, &t.intent, &NewTask { options: two_options(), ..new.clone() }), says);
        let made = w.work().add_task(&t.tl, &t.intent, &new).unwrap();
        invalid(w.work().edit_task(&t.tl, &made, &TaskEdit { options: Some(two_options()), ..TaskEdit::default() }), says);
        // Emptied, it is refused as well, and what came with it is not written.
        invalid(w.work().edit_task(&t.tl, &made, &TaskEdit { options: Some(vec![]), title: Some("another".into()), ..TaskEdit::default() }), says);
        assert_eq!(task_of(&w, &t.tl, &made).unwrap().task.title, "x");
    }
}

/// A pick is no go: a gate that asks about a design, directly or through reviews and in whatever
/// state the design is, offers none. After anything else it may, and the design before that is
/// not asked about.
#[test]
fn a_design_is_confirmed_with_no_options() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let ask = |after: &TaskId, options: bool| w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { subkind: Some("decide".into()), after: vec![after.clone()], options: if options { two_options() } else { vec![] }, ..new_task(Kind::Gate, "?") });
    for state in ["todo", "delivered", "dropped"] {
        let design = d.plain(Kind::Design, &[]);
        let review = d.review(&design);
        let second = d.plain(Kind::Review, &[&review]);
        match state {
            "delivered" => _ = d.done(&design),
            "dropped" => w.work().drop_task(&d.t.tl, &design, "no").unwrap(),
            _ => {}
        }
        for after in [&design, &review, &second] {
            let says = "a design is confirmed with a decide gate without --option; put the choices in --text";
            invalid(ask(after, true), says);
            let gate = ask(after, false).unwrap();
            invalid(w.work().edit_task(&d.t.tl, &gate, &TaskEdit { options: Some(two_options()), ..TaskEdit::default() }), says);
        }
        for kind in [Kind::Implement, Kind::Research, Kind::Tests, Kind::Gate] {
            ask(&d.plain(kind, &[&design]), true).unwrap();
        }
    }
}

/// What follows a question depends on the pick: nothing is put after a gate that offers options
/// while it is open, and a gate something follows already offers none.
#[test]
fn nothing_follows_a_question_until_it_is_answered() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let ask = || d.add(Kind::Gate, &[], NewTask { options: two_options(), ..new_task(Kind::Gate, "?") });
    let after = |gate: &TaskId| w.work().add_task(&d.t.tl, &d.t.intent, &NewTask { after: vec![gate.clone()], ..new_task(Kind::Implement, "next") });
    let says = "asks the user to choose; add what follows once it is answered";
    let (todo, dropped, answered) = (ask(), ask(), ask());
    invalid(after(&todo), says);
    w.work().drop_task(&d.t.tl, &dropped, "no").unwrap();
    after(&dropped).unwrap();
    w.pass();
    assert_eq!(task_of(&w, &d.t.tl, &answered).unwrap().task.state, TaskState::Waiting);
    invalid(after(&answered), says);
    // It is asked: its list stays as the user reads it.
    invalid(w.work().edit_task(&d.t.tl, &answered, &TaskEdit { options: Some(vec![]), ..TaskEdit::default() }), "");
    d.answer(&answered, Verdict::Answered { option: "merge".into(), note: None });
    after(&answered).unwrap();
    // The other way round: a gate that something follows.
    let first = d.plain(Kind::Implement, &[]);
    let gate = d.plain(Kind::Gate, &[&first]);
    let next = after(&gate).unwrap();
    let edit = || w.work().edit_task(&d.t.tl, &gate, &TaskEdit { options: Some(two_options()), ..TaskEdit::default() });
    invalid(edit(), "follows it already; what follows a question is added once it is answered");
    w.work().drop_task(&d.t.tl, &next, "no").unwrap();
    edit().unwrap();
}

/// What follows a question is one thing, whichever of the two was there first: what is put after
/// it, and a review of it.
#[test]
fn what_follows_a_question_is_the_same_in_both_orders() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let first = d.plain(Kind::Implement, &[]);
    let other = d.plain(Kind::Implement, &[]);
    let review = |of: &TaskId, after: &[&TaskId]| NewTask { reviews: Some(of.clone()), after: after.iter().map(|t| (*t).clone()).collect(), ..new_task(Kind::Review, "r") };
    type Next<'a> = Box<dyn Fn(&TaskId) -> NewTask + 'a>;
    let table: [(&str, Next<'_>); 3] = [
        ("after", Box::new(|g| NewTask { after: vec![g.clone()], ..new_task(Kind::Implement, "n") })),
        ("reviews", Box::new(|g| review(g, &[]))),
        ("a review of another, after it", Box::new(|g| review(&other, &[g]))),
    ];
    for (name, next) in table {
        let add = |g: &TaskId| w.work().add_task(&d.t.tl, &d.t.intent, &next(g));
        let gate = |options| d.add(Kind::Gate, &[&first], NewTask { options, ..new_task(Kind::Gate, "?") });
        let question = gate(two_options());
        let got = add(&question);
        assert!(matches!(&got, Err(Error::Invalid(why)) if why.to_string().contains("asks the user to choose; add what follows once it is answered")), "{name}: {got:?}");
        let plain = gate(vec![]);
        add(&plain).unwrap();
        let got = w.work().edit_task(&d.t.tl, &plain, &TaskEdit { options: Some(two_options()), ..TaskEdit::default() });
        assert!(matches!(&got, Err(Error::Invalid(why)) if why.to_string().contains("follows it already")), "{name}: {got:?}");
    }
}

/// Every text that has to say something is refused when nothing of it is seen: spaces, control
/// characters, marks that hide, and joiners alone. A joiner within a text stays.
#[test]
fn a_required_text_is_one_that_shows_something() {
    for unseen in ["", " \n\t", "\u{200D}", "\u{200C}", "\u{200B}\u{2060}", "\u{FEFF} \u{200D}\u{202E}", "\u{0}\u{1b}"] {
        assert!(workriver_chat::shows_nothing(unseen), "{unseen:?}");
    }
    for seen in ["x", "\u{200D}x", "👩\u{200D}🚀", "‹›"] {
        assert!(!workriver_chat::shows_nothing(seen), "{seen:?}");
    }
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let task = d.plain(Kind::Implement, &[]);
    let no = "\u{200D}\u{1b}";
    invalid(w.work().drop_task(&d.t.tl, &task, no), "needs a reason");
    invalid(w.work().add_note(&d.t.tl, &task, no).map(|_| ()), "needs its text");
    invalid(w.work().add_task(&d.t.tl, &d.t.intent, &new_task(Kind::Implement, no)), "the title is empty");
    let review = d.review(&task);
    let (x, xc) = w.worker(&d.t, &model("codex", None));
    let _ = w.work().assign(&d.t.tl, &review, &x.id).unwrap();
    w.work().start_task(&xc, &review).unwrap();
    let deliver = |note: &str, f: NewFinding| w.work().deliver(&xc, &review, &Delivery { note: note.into(), findings: vec![f], reviewed_sha: Some(sha("a1")) });
    invalid(deliver(no, finding(Level::P2, "a")).map(|_| ()), "the delivery note is empty");
    invalid(deliver("seen", NewFinding { impact: no.into(), ..finding(Level::P2, "a") }).map(|_| ()), "impact");
    let f = deliver("seen", finding(Level::P2, "a")).unwrap().remove(0);
    invalid(w.work().decide(&w.user, &f, FindingState::Revised, Some(no)).map(|_| ()), "revise needs a note");
    let _ = w.work().decide(&w.user, &f, FindingState::Deferred, Some(no)).unwrap();
    invalid(w.work().drop_findings(&w.user, &[f], no), "needs a reason");
}

/// What the teamlead is told of a pick: the option by its id and never by the words it was given,
/// the note, what the gate asked about, and that nothing starts from it. Research asked so is
/// not said to be unconfirmed.
#[test]
fn a_pick_is_told_by_its_id_with_what_the_gate_asked_about() {
    let w = World::new();
    let d = Designing { w: &w, t: w.team("one") };
    let research = d.plain(Kind::Research, &[]);
    d.done(&research);
    let gate = d.add(Kind::Gate, &[&research], NewTask { options: two_options(), ..new_task(Kind::Gate, "which way?") });
    let told = d.answer(&gate, Verdict::Answered { option: "hold".into(), note: Some("after the release".into()) });
    assert_eq!(told, format!("The user answered gate {gate}, which asked about {research}, with option `hold`; its words: `workriver task show {gate}`.\nNext: do what that option says, within the question; add its task with `--after {gate}`. Nothing follows from the answer by itself.\n\nafter the release"));
    let t = task_of(&w, &d.t.tl, &gate).unwrap().task;
    assert_eq!((t.state, t.result, t.picked.as_deref(), t.asks), (TaskState::Answered, Some(GateResult::Answered), Some("hold"), vec![work::Asked { task: research.clone(), delivery: task_of(&w, &d.t.tl, &research).unwrap().task.delivery.unwrap() }]));
    let next = d.plain(Kind::Implement, &[&gate]);
    let seen = d.only(&next);
    assert_eq!((seen.task, seen.gate, seen.confirmed), (research, None, None));
    // About nothing, with none of its options.
    let gate = d.add(Kind::Gate, &[], NewTask { options: two_options(), ..new_task(Kind::Gate, "which way?") });
    let told = d.answer(&gate, Verdict::Answered { option: OTHER.into(), note: Some("ask the team first".into()) });
    assert_eq!(told, format!("The user answered gate {gate} with none of its options: Other (`other`), with a note saying what to do instead.\nNext: do what the note says, within the question; add its task with `--after {gate}`. Nothing follows from the answer by itself.\n\nask the team first"));
    // A problem is told as at any gate.
    let gate = d.add(Kind::Gate, &[], NewTask { options: two_options(), ..new_task(Kind::Gate, "which way?") });
    assert_eq!(d.answer(&gate, Verdict::Problem("the question is wrong".into())), format!("The user did not confirm gate {gate}.\nNext: the work behind it waits until what the user says is dealt with.\n\nthe question is wrong"));
}
