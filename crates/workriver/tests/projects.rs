//! `projects` through its outward functions over the real SQLite backend: permissions.md
//! W1-W7, W18, L1, L2-L4's `hub` row, X24, and the reads R1, R2, R2a, R3, R21, each
//! allowed in its state, refused for other principals, outside its scope and outside its
//! state; and data.md 2's writer of each record (README 9.1 items 7, 8, 25, 31).

mod node;

use std::path::Path;

use node::*;
use workriver::access::{BlindTask, Caller, Error, Role};
use workriver::ids::{IntentId, MessageId, ProjectId, RepositoryId, TaskId, TodoId};
use workriver::projects::{self, *};
use workriver_store::Sqlite;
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
    here: Here<Sqlite>,
    user: Calling,
    project: ProjectId,
    other: ProjectId,
    /// An intent of `project`, as `work` will know it.
    intent: IntentId,
    manager: Calling,
    other_manager: Calling,
    teamlead: Calling,
    worker: Calling,
    blind: Calling,
    other_worker: Calling,
}

fn world() -> World {
    let n = Node::new(A);
    let here = n.serving();
    let user = n.user_caller();
    let project = projects::add_project(&n.b, &here, &user, &new_project("one")).unwrap();
    let other = projects::add_project(&n.b, &here, &user, &new_project("two")).unwrap();
    let intent = IntentId::new();
    let manager = n.agent_caller(&agent(Role::Manager, &project, None, &n.me), None);
    let other_manager = n.agent_caller(&agent(Role::Manager, &other, None, &n.me), None);
    let teamlead = n.agent_caller(&agent(Role::Teamlead, &project, Some(&intent), &n.me), None);
    let worker = n.agent_caller(&agent(Role::Worker, &project, Some(&intent), &n.me), None);
    let blind_task = BlindTask { task: TaskId::new(), intent: intent.clone(), thread_root: MessageId::new() };
    let blind = n.agent_caller(&agent(Role::Worker, &project, Some(&intent), &n.me), Some(blind_task));
    let other_worker = n.agent_caller(&agent(Role::Worker, &other, Some(&IntentId::new()), &n.me), None);
    World { n, here, user, project, other, intent, manager, other_manager, teamlead, worker, blind, other_worker }
}

impl World {
    /// Every principal but the user, for "refused for every other principal".
    fn others(&self) -> Vec<Calling> {
        vec![self.manager.clone(), self.teamlead.clone(), self.worker.clone(), self.blind.clone(), self.n.sidecar_caller(&agent(Role::Worker, &self.project, None, &self.n.me)), self.n.peer_caller(B), Caller::workriver()]
    }
}

/// W18 with `work`'s read of an intent's project, until `work` is built: the world's intent.
fn add_todo(w: &World, c: &Calling, intent: Option<&IntentId>, text: &str) -> Result<TodoId, Error> {
    projects::add_todo(&w.n.b, &w.here, c, &w.project, intent, text, |_, i| Ok((i == &w.intent).then(|| w.project.clone())))
}

#[test]
fn w1_the_user_makes_a_project_on_the_page_machine_in_the_project_stream() {
    let n = Node::new(A);
    let here = n.serving();
    let notices = n.project_notices();
    let before = n.packets();
    let id = projects::add_project(&n.b, &here, &n.user_caller(), &new_project("one")).unwrap();
    // data.md 2: a project is the project stream's; one transaction, one packet.
    assert_eq!(n.packets(), (before.0 + 1, before.1));
    assert_eq!(notices.lock().unwrap().last().map(|c| c.projects), Some(true));
    let p = rd::show_project(&n, &n.user_caller(), &id).unwrap();
    assert_eq!((p.title.as_str(), p.state), ("one", ProjectState::Open));
    let counters = rd::project(&n, &id);
    assert_eq!((counters.start_try, counters.manager_closed_try), (0, None));
    assert_eq!(rd::open_projects(&n, &n.user_caller()).unwrap(), vec![p]);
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
    let user = n.user_caller();
    // No page machine on record, no service.
    invalid(projects::add_project(&n.b, &n.not_serving(), &user, &new_project("x")), "page machine");
    let here = n.serving();
    // The service stopped.
    invalid(projects::add_project(&n.b, &n.not_serving(), &user, &new_project("x")), "page machine");
    // A higher page machine remembered than the one applied here (sync.md 5.1, first row).
    n.remember(2, &mid(B));
    invalid(projects::add_project(&n.b, &here, &user, &new_project("x")), "page machine");
    // The same number held by another machine.
    n.remember(1, &mid(B));
    invalid(projects::add_project(&n.b, &here, &user, &new_project("x")), "page machine");
    n.remember(1, &n.me.clone());
    assert!(projects::add_project(&n.b, &here, &user, &new_project("x")).is_ok());
    // Nothing refused was written.
    assert_eq!(rd::open_projects(&n, &user).unwrap().len(), 1);
}

#[test]
fn w1_validates_what_it_is_given() {
    let n = Node::new(A);
    let here = n.serving();
    invalid(projects::add_project(&n.b, &here, &n.user_caller(), &new_project(" ")), "title");
    invalid(projects::add_project(&n.b, &here, &n.user_caller(), &NewProject { manager: model(""), ..new_project("x") }), "harness");
}

#[test]
fn w2_edits_a_project_that_is_not_archived() {
    let w = world();
    let edit = ProjectEdit { title: Some("renamed".into()), lead: Some(Model { harness: "claude".into(), model: Some("opus".into()) }), approvals: Some(Approvals::Auto), ..ProjectEdit::default() };
    projects::edit_project(&w.n.b, &w.here, &w.user, &w.project, &edit).unwrap();
    let p = rd::show_project(&w.n, &w.user, &w.project).unwrap();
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
    let open: Vec<ProjectId> = rd::open_projects(&w.n, &w.user).unwrap().into_iter().map(|p| p.id).collect();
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
    projects::remember_manager_closed(&w.n.b, &w.here, &Caller::workriver(), &w.project, 0).unwrap();
    let p = rd::project(&w.n, &w.project);
    assert_eq!(p.manager_closed_try, Some(0));
    assert!(!projects::manager_wanted(&p));
    assert_eq!(projects::start_manager_again(&w.n.b, &w.here, &w.user, &w.project, ended(true)), Ok(1));
    assert!(projects::manager_wanted(&rd::project(&w.n, &w.project)));
}

#[test]
fn x24_is_workriver_s_alone_and_never_lowers_the_fence() {
    let w = world();
    not_allowed(projects::remember_manager_closed(&w.n.b, &w.here, &w.user, &w.project, 0));
    not_allowed(projects::remember_manager_closed(&w.n.b, &w.here, &w.manager, &w.project, 0));
    invalid(projects::remember_manager_closed(&w.n.b, &w.n.not_serving(), &Caller::workriver(), &w.project, 0), "page machine");
    projects::remember_manager_closed(&w.n.b, &w.here, &Caller::workriver(), &w.project, 3).unwrap();
    projects::remember_manager_closed(&w.n.b, &w.here, &Caller::workriver(), &w.project, 1).unwrap();
    assert_eq!(rd::project(&w.n, &w.project).manager_closed_try, Some(3));
}

#[test]
fn x12_a_project_s_manager_is_wanted_unless_the_user_closed_it_and_did_not_start_it_again() {
    let w = world();
    let mut p = rd::project(&w.n, &w.project);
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
    let only = rd::repositories(&w.n, &w.user, &w.other).unwrap();
    assert_eq!(only.iter().map(|r| &r.id).collect::<Vec<_>>(), vec![&one]);
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    let local = Source::Local { path: "/src/lib".into(), machine: mid(B) };
    projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "app", &remote("https://example.org/app.git")).unwrap();
    projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "lib", &local).unwrap();
    let two = rd::repositories(&w.n, &w.user, &w.project).unwrap();
    assert_eq!(two.iter().map(|r| (r.name.as_str(), &r.source, r.state)).collect::<Vec<_>>(), vec![
        ("app", &remote("https://example.org/app.git"), RepositoryState::Active),
        ("lib", &local, RepositoryState::Active)
    ]);
    // Every repository row is the project stream's.
    assert_eq!(w.n.packets(), (before.0 + 4, before.1));
    for p in w.others() {
        not_allowed(projects::add_repository(&w.n.b, &w.here, &p, &w.project, "x", &remote("https://example.org/u.git")));
    }
}

#[test]
fn w3_a_repository_s_name_is_a_plain_directory_name_free_in_its_project() {
    let w = world();
    let add = |name: &str| projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, name, &remote("https://example.org/u.git"));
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
    assert!(projects::add_repository(&w.n.b, &w.here, &w.user, &w.other, "app", &remote("https://example.org/u.git")).is_ok());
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
    let app = projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "app", &remote("https://example.org/old.git")).unwrap();
    let open = |_: &<workriver_store::Sqlite as workriver_unit::Backend>::View<'_>, r: &RepositoryId| Ok::<_, Fault>(r == &app);
    invalid(projects::edit_repository(&w.n.b, &w.here, &w.user, &app, &remote("https://example.org/new.git"), open), "open");
    invalid(projects::remove_repository(&w.n.b, &w.here, &w.user, &app, open), "open");
    for p in w.others() {
        not_allowed(projects::edit_repository(&w.n.b, &w.here, &p, &app, &remote("https://example.org/new.git"), no_line));
        not_allowed(projects::remove_repository(&w.n.b, &w.here, &p, &app, no_line));
    }
    projects::edit_repository(&w.n.b, &w.here, &w.user, &app, &remote("https://example.org/new.git"), no_line).unwrap();
    let r = &rd::repositories(&w.n, &w.user, &w.project).unwrap()[0];
    assert_eq!((r.name.as_str(), &r.source), ("app", &remote("https://example.org/new.git")));
    projects::remove_repository(&w.n.b, &w.here, &w.user, &app, no_line).unwrap();
    invalid(projects::edit_repository(&w.n.b, &w.here, &w.user, &app, &remote("https://example.org/newer.git"), no_line), "removed");
    invalid(projects::remove_repository(&w.n.b, &w.here, &w.user, &app, no_line), "removed");
}

#[test]
fn r2a_repositories_are_read_within_the_project() {
    let w = world();
    projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "app", &remote("https://example.org/u.git")).unwrap();
    for p in [&w.user, &w.manager, &w.teamlead, &w.worker] {
        assert_eq!(rd::repositories(&w.n, p, &w.project).unwrap().len(), 1, "{:?}", w.n.bind(p));
    }
    // Outside its scope; a blind worker; the services.
    for p in [&w.other_manager, &w.other_worker, &w.blind, &Caller::workriver(), &w.n.peer_caller(B)] {
        not_allowed(rd::repositories(&w.n, p, &w.project));
    }
}

#[test]
fn a_repository_s_places_follow_from_its_project_and_name() {
    let data = Path::new("/data");
    let project = ProjectId::new();
    let pdir = data.join("repos").join(project.as_str());
    let r = |source: Source| Repository { id: RepositoryId::new(), project: project.clone(), name: "app".into(), source, state: RepositoryState::Active };
    let remote = r(remote("https://example.org/u.git"));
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
    let m = rd::machines(&w.n, &w.user).unwrap();
    assert_eq!(m.iter().map(|m| (m.name.as_str(), m.state)).collect::<Vec<_>>(), vec![("b again", MachineState::Active)]);
}

#[test]
fn r3_machines_are_read_by_the_user_and_agents_but_not_a_blind_worker() {
    let w = world();
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    for p in [&w.user, &w.manager, &w.teamlead, &w.worker, &w.other_worker] {
        assert_eq!(rd::machines(&w.n, p).unwrap().len(), 1);
    }
    for p in [&w.blind, &Caller::workriver(), &w.n.peer_caller(B)] {
        not_allowed(rd::machines(&w.n, p));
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
    let mine = add_todo(&w, &w.manager, None, "note the open merge").unwrap();
    let intent = w.intent.clone();
    add_todo(&w, &w.user, Some(&intent), "ask about it").unwrap();
    not_allowed(add_todo(&w, &w.other_manager, None, "x"));
    for p in [&w.teamlead, &w.worker, &w.blind] {
        not_allowed(add_todo(&w, p, None, "x"));
    }
    invalid(add_todo(&w, &w.manager, None, ""), "empty");
    not_allowed(projects::done_todo(&w.n.b, &w.here, &w.other_manager, &mine));
    projects::done_todo(&w.n.b, &w.here, &w.manager, &mine).unwrap();
    projects::done_todo(&w.n.b, &w.here, &w.manager, &mine).unwrap();
    let todos = rd::todos(&w.n, &w.manager, &w.project).unwrap();
    assert_eq!(todos.iter().map(|t| (t.text.as_str(), t.state, t.intent.as_ref())).collect::<Vec<_>>(), vec![
        ("note the open merge", TodoState::Done, None),
        ("ask about it", TodoState::Open, Some(&intent))
    ]);
    for p in [&w.other_manager, &w.teamlead, &w.worker, &w.blind] {
        not_allowed(rd::todos(&w.n, p, &w.project));
    }
}

#[test]
fn r2_a_project_is_read_by_the_user_and_its_manager() {
    let w = world();
    assert!(rd::show_project(&w.n, &w.manager, &w.project).is_ok());
    for p in [&w.other_manager, &w.teamlead, &w.worker, &w.blind] {
        not_allowed(rd::show_project(&w.n, p, &w.project));
    }
    for p in [&w.manager, &w.teamlead, &w.worker] {
        not_allowed(rd::open_projects(&w.n, p));
    }
}

#[test]
fn l1_a_route_is_local_and_the_user_s_on_any_machine() {
    let w = world();
    let not_serving = w.n.not_serving();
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
    assert_eq!(w.n.b.read(|v| projects::route(&w.n.b, v, &mid(B))).unwrap().map(|r| r.ssh), Some("user@b.example".into()));
}

#[test]
fn l2_to_l4_the_page_machine_number_goes_up_by_one_at_each_take() {
    let n = Node::new(A);
    let user = n.user_caller();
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
    let manager = n.agent_caller(&agent(Role::Manager, &ProjectId::new(), None, &n.me), None);
    for p in [manager, n.peer_caller(B), Caller::workriver()] {
        not_allowed(projects::take_page_machine(&n.b, &here, &p, How::Switch));
    }
}

#[test]
fn every_change_reaches_the_watchers_after_commit() {
    let w = world();
    let notices = w.n.project_notices();
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "app", &remote("https://example.org/u.git")).unwrap();
    add_todo(&w, &w.user, None, "t").unwrap();
    projects::set_machine_approvals(&w.n.b, &w.here, &w.user, &w.project, &mid(B), None).unwrap();
    let _ = add_todo(&w, &w.teamlead, None, "refused");
    let got = notices.lock().unwrap().clone();
    let one = |f: fn(&ProjectsChanged) -> bool| got.iter().filter(|c| f(c)).count();
    assert_eq!(got.len(), 4, "{got:?}");
    assert_eq!((one(|c| c.machines), one(|c| c.repositories), one(|c| c.todos), one(|c| c.projects)), (1, 1, 1, 1));
}

// --- review round 1 ---

#[test]
fn w3_names_are_unique_and_reserved_without_regard_to_case() {
    let w = world();
    let add = |name: &str| projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, name, &remote("https://example.org/r.git"));
    add("Client").unwrap();
    invalid(add("client"), "already has");
    invalid(add(".LOCAL"), ".local");
    invalid(add("app.WorkTrees"), ".worktrees");
}

#[test]
fn w3_a_machine_local_path_is_not_a_remote_source() {
    let w = world();
    for url in ["/src/client", "./client", "../client", "~/client", "file:///src/client", "src/client"] {
        invalid(projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "client", &remote(url)), "local path");
    }
    for url in ["https://example.org/a.git", "ssh://git@example.org/a.git", "git@example.org:a/b.git"] {
        let name = format!("r{}", url.len());
        assert!(projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, &name, &remote(url)).is_ok(), "{url}");
    }
}

#[test]
fn a_stored_repository_name_or_path_that_breaks_the_rules_is_broken_storage() {
    for (name, kind, source, machine) in [("a/b", "remote", "https://example.org/a.git", None), ("app", "local", "src/manual", Some(B))] {
        let w = world();
        w.n.raw()
            .execute(
                "INSERT INTO repository(id, owner, created_at, updated_at, project_id, name, source_kind, source, source_machine, state)
                 VALUES (?1, 'hub', '2026-12-01T00:00:00.000Z', '2026-12-01T00:00:00.000Z', ?2, ?3, ?4, ?5, ?6, 'active')",
                workriver_store::rusqlite::params![RepositoryId::new().as_str(), w.project.as_str(), name, kind, source, machine],
            )
            .unwrap();
        let r = rd::repositories(&w.n, &w.user, &w.project);
        assert!(matches!(&r, Err(Error::Fault(f)) if f.kind == workriver_unit::FaultKind::Broken), "{name} {source}: {r:?}");
    }
}

#[test]
fn a_caller_is_bound_in_the_unit_so_a_close_or_a_blind_assignment_before_it_is_seen() {
    let w = world();
    let row = agent(Role::Manager, &w.project, None, &w.n.me);
    let manager = w.n.agent_caller(&row, None);
    // The manager is closed after the entry made its caller and before the write's unit.
    w.n.facts.close(&row.id);
    let r = add_todo(&w, &manager, None, "late");
    assert!(matches!(&r, Err(Error::NotAuthenticated(why)) if why.contains("closed")), "{r:?}");
    // A worker given a blind review after its caller was made reads as a blind worker.
    let row = agent(Role::Worker, &w.project, Some(&w.intent), &w.n.me);
    let worker = w.n.agent_caller(&row, None);
    assert!(rd::repositories(&w.n, &worker, &w.project).is_ok());
    w.n.facts.set_blind(&row.id, Some(BlindTask { task: TaskId::new(), intent: w.intent.clone(), thread_root: MessageId::new() }));
    not_allowed(rd::repositories(&w.n, &worker, &w.project));
}

#[test]
fn w18_a_to_do_s_intent_is_resolved_in_its_unit_and_of_its_project() {
    let w = world();
    let r = add_todo(&w, &w.user, Some(&IntentId::new()), "an intent not here");
    assert!(matches!(r, Err(Error::Missing(_))), "{r:?}");
    let r = projects::add_todo(&w.n.b, &w.here, &w.user, &w.project, Some(&w.intent), "elsewhere", |_, _| Ok(Some(w.other.clone())));
    invalid(r, "another project");
    assert!(add_todo(&w, &w.user, Some(&w.intent), "here").is_ok());
}

#[test]
fn reads_share_the_caller_s_view_for_one_snapshot() {
    let w = world();
    projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, "app", &remote("https://example.org/app.git")).unwrap();
    add_todo(&w, &w.manager, None, "one").unwrap();
    let (project, repositories, todos) = w
        .n
        .b
        .read(|v| Ok::<_, Error>((projects::show_project(&w.n.b, v, &w.manager, &w.project)?, projects::repositories(&w.n.b, v, &w.manager, &w.project)?, projects::open_todos(&w.n.b, v, &w.manager, &w.project)?)))
        .unwrap();
    assert_eq!((project.title.as_str(), repositories.len(), todos.len()), ("one", 1, 1));
}

#[test]
fn r21_to_dos_come_in_pages_and_the_open_ones_directly() {
    let w = world();
    let ids: Vec<TodoId> = (0..5).map(|i| add_todo(&w, &w.manager, None, &format!("t{i}")).unwrap()).collect();
    projects::done_todo(&w.n.b, &w.here, &w.manager, &ids[0]).unwrap();
    projects::done_todo(&w.n.b, &w.here, &w.manager, &ids[3]).unwrap();
    let page = |after: Option<&TodoId>| w.n.b.read(|v| projects::todos(&w.n.b, v, &w.manager, &w.project, after, 2)).unwrap();
    let first = page(None);
    assert_eq!(first.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["t0", "t1"]);
    assert_eq!(page(Some(&first[1].id)).iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["t2", "t3"]);
    assert_eq!(page(Some(&ids[4])), vec![]);
    let open = w.n.b.read(|v| projects::open_todos(&w.n.b, v, &w.manager, &w.project)).unwrap();
    assert_eq!(open.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["t1", "t2", "t4"]);
    // A page after a to-do of another project.
    let theirs = projects::add_todo(&w.n.b, &w.here, &w.user, &w.other, None, "x", |_, _| Ok(None)).unwrap();
    let r = w.n.b.read(|v| projects::todos(&w.n.b, v, &w.manager, &w.project, Some(&theirs), 2));
    invalid(r, "another project");
    not_allowed(w.n.b.read(|v| projects::open_todos(&w.n.b, v, &w.other_manager, &w.project)));
}

// --- review round 2 ---

#[test]
fn w3_a_name_s_worktrees_directory_is_a_file_name_too() {
    let w = world();
    let add = |name: &str| projects::add_repository(&w.n.b, &w.here, &w.user, &w.project, name, &remote("https://example.org/a.git"));
    // 245 bytes and `.worktrees` make 255, the longest file name.
    assert!(add(&"a".repeat(245)).is_ok());
    invalid(add(&"b".repeat(246)), "too long");
}

#[test]
fn r3_machines_are_listed_by_name_not_by_when_they_were_registered() {
    let w = world();
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(C), "c").unwrap();
    projects::add_machine(&w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    let names: Vec<String> = rd::machines(&w.n, &w.user).unwrap().into_iter().map(|m| m.name).collect();
    assert_eq!(names, ["b", "c"]);
}

#[test]
fn r21_to_dos_keep_the_order_they_were_written_whatever_the_clock_says() {
    let w = world();
    let first = add_todo(&w, &w.manager, None, "first").unwrap();
    // The clock steps back before the second is written.
    w.n.raw().execute("UPDATE todo SET created_at = '2999-01-01T00:00:00.000Z' WHERE id = ?1", [first.as_str()]).unwrap();
    add_todo(&w, &w.manager, None, "second").unwrap();
    let texts: Vec<String> = rd::todos(&w.n, &w.manager, &w.project).unwrap().into_iter().map(|t| t.text).collect();
    assert_eq!(texts, ["first", "second"]);
    let after_first = w.n.b.read(|v| projects::todos(&w.n.b, v, &w.manager, &w.project, Some(&first), 10)).unwrap();
    assert_eq!(after_first.into_iter().map(|t| t.text).collect::<Vec<_>>(), ["second"]);
}
