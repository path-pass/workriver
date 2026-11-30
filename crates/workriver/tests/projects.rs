//! `projects` through its outward functions over the real SQLite backend: permissions.md
//! W1-W7, W18, L1, L2-L4's `hub` row, X24, and the reads R1, R2, R2a, R3, R21, each
//! allowed in its state, refused for other principals, outside its scope and outside its
//! state; and data.md 2's writer of each record (README 9.1 items 7, 8, 25, 31).

mod node;

use std::path::Path;

use node::*;
use workriver::access::{BlindTask, Error, Principal, Role};
use workriver::ids::{IntentId, MessageId, ProjectId, RepositoryId, TaskId};
use workriver::projects::{self, *};
use workriver_unit::{Backend, Fault};

fn model(h: &str) -> Model {
    Model { harness: h.into(), model: None }
}

fn new_project(title: &str) -> NewProject {
    NewProject { title: title.into(), manager: model("claude"), lead: model("codex"), approvals: Approvals::Ask }
}

fn remote(url: &str) -> Source {
    Source::Remote { url: url.into() }
}

fn not_allowed<T: std::fmt::Debug>(r: Result<T, Error>) {
    assert!(matches!(r, Err(Error::NotAllowed(_))), "{r:?}");
}

fn invalid<T: std::fmt::Debug>(r: Result<T, Error>, says: &str) {
    match r {
        Err(Error::Invalid(why)) => assert!(why.contains(says), "{why:?} does not say {says:?}"),
        other => panic!("{other:?} is not refused as invalid"),
    }
}

fn no_line(_: &<workriver_store::Sqlite as workriver_unit::Backend>::View<'_>, _: &RepositoryId) -> Result<bool, Fault> {
    Ok(false)
}

/// A page machine serving, with one project, and the agents of permissions.md section 2.
struct World {
    n: Node,
    here: Here,
    user: Principal,
    project: ProjectId,
    other: ProjectId,
    manager: Principal,
    other_manager: Principal,
    teamlead: Principal,
    worker: Principal,
    blind: Principal,
    other_worker: Principal,
}

fn world() -> World {
    let n = Node::new(A);
    let here = n.serving();
    let user = n.user();
    let project = projects::add_project(&n.b, &here, &user, &new_project("one")).unwrap();
    let other = projects::add_project(&n.b, &here, &user, &new_project("two")).unwrap();
    let intent = IntentId::new();
    let manager = n.agent(&agent(Role::Manager, &project, None, &n.me), None);
    let other_manager = n.agent(&agent(Role::Manager, &other, None, &n.me), None);
    let teamlead = n.agent(&agent(Role::Teamlead, &project, Some(&intent), &n.me), None);
    let worker = n.agent(&agent(Role::Worker, &project, Some(&intent), &n.me), None);
    let blind_task = BlindTask { task: TaskId::new(), intent: intent.clone(), thread_root: MessageId::new() };
    let blind = n.agent(&agent(Role::Worker, &project, Some(&intent), &n.me), Some(blind_task));
    let other_worker = n.agent(&agent(Role::Worker, &other, Some(&IntentId::new()), &n.me), None);
    World { n, here, user, project, other, manager, other_manager, teamlead, worker, blind, other_worker }
}

impl World {
    /// Every principal but the user, for "refused for every other principal".
    fn others(&self) -> Vec<Principal> {
        vec![self.manager.clone(), self.teamlead.clone(), self.worker.clone(), self.blind.clone(), self.n.sidecar(&agent(Role::Worker, &self.project, None, &self.n.me)), self.n.peer(B), Principal::workriver()]
    }
}

#[test]
fn w1_the_user_makes_a_project_on_the_page_machine_in_the_project_stream() {
    let n = Node::new(A);
    let here = n.serving();
    let notices = n.project_notices();
    let before = n.packets();
    let id = projects::add_project(&n.b, &here, &n.user(), &new_project("one")).unwrap();
    // data.md 2: a project is the project stream's; one transaction, one packet.
    assert_eq!(n.packets(), (before.0 + 1, before.1));
    assert_eq!(notices.lock().unwrap().last().map(|c| c.projects), Some(true));
    let p = projects::show_project(&n.b, &n.user(), &id).unwrap();
    assert_eq!((p.title.as_str(), p.state, p.start_try, p.manager_closed_try), ("one", ProjectState::Open, 0, None));
    assert_eq!(projects::open_projects(&n.b, &n.user()).unwrap(), vec![p]);
}

#[test]
fn w1_is_refused_for_every_other_principal() {
    let w = world();
    for p in w.others() {
        not_allowed(projects::add_project(&w.n.b, &w.here, &p, &new_project("x")));
    }
}

#[test]
fn section_3_writes_need_the_page_machine_serving() {
    let n = Node::new(A);
    let user = n.user();
    // No page machine on record, no service.
    invalid(projects::add_project(&n.b, &n.not_serving(), &user, &new_project("x")), "page machine");
    let here = n.serving();
    // The service stopped.
    invalid(projects::add_project(&n.b, &Here { service_runs: false, ..here.clone() }, &user, &new_project("x")), "page machine");
    // A higher page machine remembered than the one applied here (sync.md 5.1, first row).
    let higher = Here { remembered: Some(PageMachine { n: 2, machine: mid(B) }), ..here.clone() };
    invalid(projects::add_project(&n.b, &higher, &user, &new_project("x")), "page machine");
    // The same number held by another machine.
    let other = Here { remembered: Some(PageMachine { n: 1, machine: mid(B) }), ..here.clone() };
    invalid(projects::add_project(&n.b, &other, &user, &new_project("x")), "page machine");
    assert!(projects::add_project(&n.b, &here, &user, &new_project("x")).is_ok());
    // Nothing refused was written.
    assert_eq!(projects::open_projects(&n.b, &user).unwrap().len(), 1);
}

#[test]
fn w1_validates_what_it_is_given() {
    let n = Node::new(A);
    let here = n.serving();
    invalid(projects::add_project(&n.b, &here, &n.user(), &new_project(" ")), "title");
    invalid(projects::add_project(&n.b, &here, &n.user(), &NewProject { manager: model(""), ..new_project("x") }), "harness");
}

#[test]
fn w2_edits_a_project_that_is_not_archived() {
    let w = world();
    let edit = ProjectEdit { title: Some("renamed".into()), lead: Some(Model { harness: "claude".into(), model: Some("opus".into()) }), approvals: Some(Approvals::Auto), ..ProjectEdit::default() };
    projects::edit_project(&w.n.b, &w.here, &w.user, &w.project, &edit).unwrap();
    let p = projects::show_project(&w.n.b, &w.user, &w.project).unwrap();
    assert_eq!((p.title.as_str(), p.lead.model.as_deref(), p.approvals, p.manager.harness.as_str()), ("renamed", Some("opus"), Approvals::Auto, "claude"));
    for p in w.others() {
        not_allowed(projects::edit_project(&w.n.b, &w.here, &p, &w.project, &edit));
    }
    projects::archive_project(&w.n.b, &w.here, &w.user, &w.project).unwrap();
    invalid(projects::edit_project(&w.n.b, &w.here, &w.user, &w.project, &edit), "archived");
    assert!(matches!(projects::edit_project(&w.n.b, &w.here, &w.user, &ProjectId::new(), &edit), Err(Error::Missing(_))));
}

#[test]
fn w5_archives_an_open_project_once() {
    let w = world();
    for p in w.others() {
        not_allowed(projects::archive_project(&w.n.b, &w.here, &p, &w.project));
    }
    projects::archive_project(&w.n.b, &w.here, &w.user, &w.project).unwrap();
    invalid(projects::archive_project(&w.n.b, &w.here, &w.user, &w.project), "not open");
    let open: Vec<ProjectId> = projects::open_projects(&w.n.b, &w.user).unwrap().into_iter().map(|p| p.id).collect();
    assert_eq!(open, vec![w.other.clone()]);
}

#[test]
fn w6_starts_the_manager_again_only_when_it_is_closed_or_stopped() {
    let w = world();
    let ended = |yes: bool| move |_: &<workriver_store::Sqlite as workriver_unit::Backend>::View<'_>| Ok::<_, Fault>(yes);
    invalid(projects::start_manager_again(&w.n.b, &w.here, &w.user, &w.project, ended(false)), "neither closed nor stopped");
    // What the user closed the manager cannot start again (README 9.1 item 25).
    for p in w.others() {
        not_allowed(projects::start_manager_again(&w.n.b, &w.here, &p, &w.project, ended(true)));
    }
    // X24, then the user's start-again: the manager is wanted again only then (X12).
    projects::remember_manager_closed(&w.n.b, &w.here, &Principal::workriver(), &w.project, 0).unwrap();
    let p = projects::show_project(&w.n.b, &w.user, &w.project).unwrap();
    assert_eq!(p.manager_closed_try, Some(0));
    assert!(!projects::manager_wanted(&p));
    assert_eq!(projects::start_manager_again(&w.n.b, &w.here, &w.user, &w.project, ended(true)), Ok(1));
    assert!(projects::manager_wanted(&projects::show_project(&w.n.b, &w.user, &w.project).unwrap()));
}

#[test]
fn x24_is_workriver_s_alone_and_never_lowers_the_fence() {
    let w = world();
    not_allowed(projects::remember_manager_closed(&w.n.b, &w.here, &w.user, &w.project, 0));
    not_allowed(projects::remember_manager_closed(&w.n.b, &w.here, &w.manager, &w.project, 0));
    invalid(projects::remember_manager_closed(&w.n.b, &Here { service_runs: false, ..w.here.clone() }, &Principal::workriver(), &w.project, 0), "page machine");
    projects::remember_manager_closed(&w.n.b, &w.here, &Principal::workriver(), &w.project, 3).unwrap();
    projects::remember_manager_closed(&w.n.b, &w.here, &Principal::workriver(), &w.project, 1).unwrap();
    assert_eq!(projects::show_project(&w.n.b, &w.user, &w.project).unwrap().manager_closed_try, Some(3));
}

#[test]
fn x12_a_project_s_manager_is_wanted_unless_the_user_closed_it_and_did_not_start_it_again() {
    let w = world();
    let mut p = projects::show_project(&w.n.b, &w.user, &w.project).unwrap();
    assert!(projects::manager_wanted(&p));
    p.manager_closed_try = Some(p.start_try);
    assert!(!projects::manager_wanted(&p));
    p.start_try += 1;
    assert!(projects::manager_wanted(&p));
    p.state = ProjectState::Archived;
    assert!(!projects::manager_wanted(&p));
}

#[test]
fn w3_a_project_has_a_list_of_repositories_and_one_is_a_list_of_one() {
    let w = world();
    let before = w.n.packets();
    let one = projects::add_repository(&w.n.b, &w.here, &w.user, &w.other, "app", &remote("git@example.org:a/app.git")).unwrap();
    let only = projects::repositories(&w.n.b, &w.user, &w.other).unwrap();
    assert_eq!(only.iter().map(|r| &r.id).collect::<Vec<_>>(), vec![&one]);
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    let local = Source::Local { path: "/src/lib".into(), machine: mid(B) };
    projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "app", &remote("https://example.org/app.git")).unwrap();
    projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "lib", &local).unwrap();
    let two = projects::repositories(&w.n.b, &w.user, &w.project).unwrap();
    assert_eq!(two.iter().map(|r| (r.name.as_str(), &r.source, r.state)).collect::<Vec<_>>(), vec![
        ("app", &remote("https://example.org/app.git"), RepositoryState::Active),
        ("lib", &local, RepositoryState::Active)
    ]);
    // Every repository row is the project stream's.
    assert_eq!(w.n.packets(), (before.0 + 4, before.1));
    for p in w.others() {
        not_allowed(projects::add_repository(&w.n.b, &w.here, &p, &w.project, "x", &remote("u")));
    }
}

#[test]
fn w3_a_repository_s_name_is_a_plain_directory_name_free_in_its_project() {
    let w = world();
    let add = |name: &str| projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, name, &remote("u"));
    invalid(add(".local"), ".local");
    invalid(add("app.worktrees"), ".worktrees");
    for bad in ["", ".", "..", "a/b"] {
        invalid(add(bad), "plain directory name");
    }
    let app = add("app").unwrap();
    invalid(add("app"), "already has");
    // A removed repository keeps its name: the places follow from it.
    projects::remove_repository(&w.n.b, &w.here, &w.user, &app, no_line).unwrap();
    invalid(add("app"), "already has");
    // The same name in another project is free.
    assert!(projects::add_repository(&w.n.b, &w.here, &w.user, &w.other, "app", &remote("u")).is_ok());
}

#[test]
fn w3_a_local_path_is_absolute_and_on_a_registered_machine() {
    let w = world();
    let add = |s: Source| projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "lib", &s);
    invalid(add(Source::Local { path: "/src/lib".into(), machine: mid(B) }), "not registered");
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    invalid(add(Source::Local { path: "src/lib".into(), machine: mid(B) }), "absolute");
    invalid(add(remote(" ")), "URL");
    projects::remove_machine(&w.n.b, &w.here, &w.user, &mid(B)).unwrap();
    invalid(add(Source::Local { path: "/src/lib".into(), machine: mid(B) }), "not registered");
}

#[test]
fn w3_a_source_is_edited_and_a_repository_removed_only_with_no_open_line_in_it() {
    let w = world();
    let app = projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "app", &remote("old")).unwrap();
    let open = |_: &<workriver_store::Sqlite as workriver_unit::Backend>::View<'_>, r: &RepositoryId| Ok::<_, Fault>(r == &app);
    invalid(projects::edit_repository(&w.n.b, &w.here, &w.user, &app, &remote("new"), open), "open");
    invalid(projects::remove_repository(&w.n.b, &w.here, &w.user, &app, open), "open");
    for p in w.others() {
        not_allowed(projects::edit_repository(&w.n.b, &w.here, &p, &app, &remote("new"), no_line));
        not_allowed(projects::remove_repository(&w.n.b, &w.here, &p, &app, no_line));
    }
    projects::edit_repository(&w.n.b, &w.here, &w.user, &app, &remote("new"), no_line).unwrap();
    let r = &projects::repositories(&w.n.b, &w.user, &w.project).unwrap()[0];
    assert_eq!((r.name.as_str(), &r.source), ("app", &remote("new")));
    projects::remove_repository(&w.n.b, &w.here, &w.user, &app, no_line).unwrap();
    invalid(projects::edit_repository(&w.n.b, &w.here, &w.user, &app, &remote("newer"), no_line), "removed");
    invalid(projects::remove_repository(&w.n.b, &w.here, &w.user, &app, no_line), "removed");
}

#[test]
fn r2a_repositories_are_read_within_the_project() {
    let w = world();
    projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "app", &remote("u")).unwrap();
    for p in [&w.user, &w.manager, &w.teamlead, &w.worker] {
        assert_eq!(projects::repositories(&w.n.b, p, &w.project).unwrap().len(), 1, "{:?}", p.who());
    }
    // Outside its scope; a blind worker; the services.
    for p in [&w.other_manager, &w.other_worker, &w.blind, &Principal::workriver(), &w.n.peer(B)] {
        not_allowed(projects::repositories(&w.n.b, p, &w.project));
    }
}

#[test]
fn a_repository_s_places_follow_from_its_project_and_name() {
    let data = Path::new("/data");
    let project = ProjectId::new();
    let pdir = data.join("repos").join(project.as_str());
    let r = |source: Source| Repository { id: RepositoryId::new(), project: project.clone(), name: "app".into(), source, state: RepositoryState::Active };
    let remote = r(remote("u"));
    assert_eq!(projects::places(data, &remote, &mid(A)), Some(Places { base: pdir.join("app"), worktrees: pdir.join("app.worktrees") }));
    let local = r(Source::Local { path: "/src/app".into(), machine: mid(B) });
    assert_eq!(projects::places(data, &local, &mid(B)), Some(Places { base: "/src/app".into(), worktrees: pdir.join("app.worktrees") }));
    // A local path of another machine cannot be used here.
    assert_eq!(projects::places(data, &local, &mid(A)), None);
    assert_eq!(projects::local_dir(data, &project), pdir.join(".local"));
    assert_eq!(projects::manager_dir(data, &project), data.join("projects").join(project.as_str()));
}

#[test]
fn w7_machines_are_registered_removed_and_registered_again() {
    let w = world();
    for p in w.others() {
        not_allowed(projects::add_machine(&w.n.b, &w.here, &p, &mid(B), "b"));
    }
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    invalid(projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b"), "registered already");
    invalid(projects::add_machine(&w.n.b, &w.here, &w.user, &mid(C), ""), "name");
    for p in w.others() {
        not_allowed(projects::remove_machine(&w.n.b, &w.here, &p, &mid(B)));
    }
    projects::remove_machine(&w.n.b, &w.here, &w.user, &mid(B)).unwrap();
    invalid(projects::remove_machine(&w.n.b, &w.here, &w.user, &mid(B)), "removed");
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b again").unwrap();
    let m = projects::machines(&w.n.b, &w.user).unwrap();
    assert_eq!(m.iter().map(|m| (m.name.as_str(), m.state)).collect::<Vec<_>>(), vec![("b again", MachineState::Active)]);
}

#[test]
fn r3_machines_are_read_by_the_user_and_agents_but_not_a_blind_worker() {
    let w = world();
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    for p in [&w.user, &w.manager, &w.teamlead, &w.worker, &w.other_worker] {
        assert_eq!(projects::machines(&w.n.b, p).unwrap().len(), 1);
    }
    for p in [&w.blind, &Principal::workriver(), &w.n.peer(B)] {
        not_allowed(projects::machines(&w.n.b, p));
    }
}

#[test]
fn w4_the_approval_mode_is_the_project_s_or_that_machine_s() {
    let w = world();
    let mode = || w.n.b.read(|v| projects::approvals_for(&w.n.b, v, &w.project, &mid(B))).unwrap();
    invalid(projects::set_machine_approvals(&w.n.b, &w.here, &w.user, &w.project, &mid(B), Some(Approvals::Auto)), "not registered");
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    assert_eq!(mode(), Approvals::Ask);
    for p in w.others() {
        not_allowed(projects::set_machine_approvals(&w.n.b, &w.here, &p, &w.project, &mid(B), Some(Approvals::Auto)));
    }
    projects::set_machine_approvals(&w.n.b, &w.here, &w.user, &w.project, &mid(B), Some(Approvals::Auto)).unwrap();
    assert_eq!(mode(), Approvals::Auto);
    assert_eq!(w.n.b.read(|v| projects::approvals_for(&w.n.b, v, &w.project, &mid(A))).unwrap(), Approvals::Ask);
    projects::set_machine_approvals(&w.n.b, &w.here, &w.user, &w.project, &mid(B), None).unwrap();
    assert_eq!(mode(), Approvals::Ask);
}

#[test]
fn w18_to_dos_are_the_user_s_and_the_project_s_manager_s() {
    let w = world();
    let mine = projects::add_todo(&w.n.b, &w.here, &w.manager, &w.project, None, "note the open merge").unwrap();
    let intent = IntentId::new();
    projects::add_todo(&w.n.b, &w.here, &w.user, &w.project, Some(&intent), "ask about it").unwrap();
    not_allowed(projects::add_todo(&w.n.b, &w.here, &w.other_manager, &w.project, None, "x"));
    for p in [&w.teamlead, &w.worker, &w.blind] {
        not_allowed(projects::add_todo(&w.n.b, &w.here, p, &w.project, None, "x"));
    }
    invalid(projects::add_todo(&w.n.b, &w.here, &w.manager, &w.project, None, ""), "empty");
    not_allowed(projects::done_todo(&w.n.b, &w.here, &w.other_manager, &mine));
    projects::done_todo(&w.n.b, &w.here, &w.manager, &mine).unwrap();
    projects::done_todo(&w.n.b, &w.here, &w.manager, &mine).unwrap();
    let todos = projects::todos(&w.n.b, &w.manager, &w.project).unwrap();
    assert_eq!(todos.iter().map(|t| (t.text.as_str(), t.state, t.intent.as_ref())).collect::<Vec<_>>(), vec![
        ("note the open merge", TodoState::Done, None),
        ("ask about it", TodoState::Open, Some(&intent))
    ]);
    for p in [&w.other_manager, &w.teamlead, &w.worker, &w.blind] {
        not_allowed(projects::todos(&w.n.b, p, &w.project));
    }
}

#[test]
fn r2_a_project_is_read_by_the_user_and_its_manager() {
    let w = world();
    assert!(projects::show_project(&w.n.b, &w.manager, &w.project).is_ok());
    for p in [&w.other_manager, &w.teamlead, &w.worker, &w.blind] {
        not_allowed(projects::show_project(&w.n.b, p, &w.project));
    }
    for p in [&w.manager, &w.teamlead, &w.worker] {
        not_allowed(projects::open_projects(&w.n.b, p));
    }
}

#[test]
fn l1_a_route_is_local_and_the_user_s_on_any_machine() {
    let w = world();
    let not_serving = Here { service_runs: false, ..w.here.clone() };
    assert!(matches!(projects::set_route(&w.n.b, &not_serving, &w.user, &mid(B), "b.example"), Err(Error::Missing(_))));
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    for p in w.others() {
        not_allowed(projects::set_route(&w.n.b, &not_serving, &p, &mid(B), "b.example"));
    }
    let notices = w.n.project_notices();
    let before = w.n.packets();
    projects::set_route(&w.n.b, &not_serving, &w.user, &mid(B), "b.example").unwrap();
    projects::set_route(&w.n.b, &not_serving, &w.user, &mid(B), "user@b.example").unwrap();
    // Local: no packet in any stream, yet a notice.
    assert_eq!(w.n.packets(), before);
    assert_eq!(notices.lock().unwrap().iter().filter(|c| c.routes).count(), 2);
    assert_eq!(projects::route(&w.n.b, &mid(B)).unwrap().map(|r| r.ssh), Some("user@b.example".into()));
}

#[test]
fn l2_to_l4_the_page_machine_number_goes_up_by_one_at_each_take() {
    let n = Node::new(A);
    let user = n.user();
    let here = n.not_serving();
    let newest = || n.b.read(|v| projects::newest_hub(&n.b, v)).unwrap();
    assert_eq!(newest(), None);
    invalid(projects::take_page_machine(&n.b, &here, &user, How::Switch), "first");
    let before = n.packets();
    assert_eq!(projects::take_page_machine(&n.b, &here, &user, How::First), Ok(1));
    invalid(projects::take_page_machine(&n.b, &here, &user, How::First), "not the first");
    assert_eq!(projects::take_page_machine(&n.b, &here, &user, How::Switch), Ok(2));
    assert_eq!(projects::take_page_machine(&n.b, &here, &user, How::Emergency), Ok(3));
    assert_eq!(projects::take_page_machine(&n.b, &here, &user, How::Keep), Ok(4));
    let h = newest().unwrap();
    assert_eq!((h.n, &h.machine, h.how), (4, &n.me, How::Keep));
    // The hub rows are the project stream's.
    assert_eq!(n.packets(), (before.0 + 4, before.1));
    let manager = n.agent(&agent(Role::Manager, &ProjectId::new(), None, &n.me), None);
    for p in [manager, n.peer(B), Principal::workriver()] {
        not_allowed(projects::take_page_machine(&n.b, &here, &p, How::Switch));
    }
}

#[test]
fn every_change_reaches_the_watchers_after_commit() {
    let w = world();
    let notices = w.n.project_notices();
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "app", &remote("u")).unwrap();
    projects::add_todo(&w.n.b, &w.here, &w.user, &w.project, None, "t").unwrap();
    projects::set_machine_approvals(&w.n.b, &w.here, &w.user, &w.project, &mid(B), None).unwrap();
    let _ = projects::add_todo(&w.n.b, &w.here, &w.teamlead, &w.project, None, "refused");
    let got = notices.lock().unwrap().clone();
    let one = |f: fn(&ProjectsChanged) -> bool| got.iter().filter(|c| f(c)).count();
    assert_eq!(got.len(), 4, "{got:?}");
    assert_eq!((one(|c| c.machines), one(|c| c.repositories), one(|c| c.todos), one(|c| c.projects)), (1, 1, 1, 1));
}
