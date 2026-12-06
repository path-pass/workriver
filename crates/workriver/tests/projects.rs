//! `projects` through its outward functions over the real SQLite backend: permissions.md
//! W1-W7, W18, L1, L2-L4's `hub` row, and the reads R1, R2, R2a, R3, R21, each
//! allowed in its state, refused for other principals, outside its scope and outside its
//! state; and data.md 2's writer of each record (README 9.1 items 7, 8, 25, 31).

mod node;

use std::path::Path;

use node::*;
use workriver::access::{BlindTask, Caller, Error, Role};
use workriver::ids::{Fresh, IntentId, ProjectId, RepositoryId, TaskId, TodoId};
use workriver::projects::TodoStarts;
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
    manager_id: workriver::ids::AgentId,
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
    let project = projects::add_project(n.b, &here, &user, &new_project("one")).unwrap();
    let other = projects::add_project(n.b, &here, &user, &new_project("two")).unwrap();
    let intent = IntentId::new();
    let manager_row = agent(Role::Manager, &project, None, &n.me);
    let manager = n.agent_caller(&manager_row, None);
    let manager_id = manager_row.id.clone();
    let other_manager = n.agent_caller(&agent(Role::Manager, &other, None, &n.me), None);
    let teamlead = n.agent_caller(&agent(Role::Teamlead, &project, Some(&intent), &n.me), None);
    let worker = n.agent_caller(&agent(Role::Worker, &project, Some(&intent), &n.me), None);
    let blind_task = BlindTask { task: TaskId::new(), intent: intent.clone(), thread_root: message_id() };
    let blind = n.agent_caller(&agent(Role::Worker, &project, Some(&intent), &n.me), Some(blind_task));
    let other_worker = n.agent_caller(&agent(Role::Worker, &other, Some(&IntentId::new()), &n.me), None);
    World { n, here, user, project, other, intent, manager, manager_id, other_manager, teamlead, worker, blind, other_worker }
}

impl World {
    /// Every principal but the user, for "refused for every other principal".
    fn others(&self) -> Vec<Calling> {
        vec![self.manager.clone(), self.teamlead.clone(), self.worker.clone(), self.blind.clone(), self.n.sidecar_caller(&agent(Role::Worker, &self.project, None, &self.n.me)), self.n.peer_caller(B), Caller::workriver()]
    }
}

/// W18 `todo add` of a to-do titled `title`, with no text and no size.
fn add_todo(w: &World, c: &Calling, title: &str) -> Result<TodoId, Error> {
    projects::add_todo(w.n.b, &w.here, c, &w.project, &NewTodo { title: title.into(), ..NewTodo::default() })
}

fn todo(w: &World, id: &TodoId) -> Todo {
    w.n.b.read(|v| projects::show_todo(w.n.b, v, &w.user, id)).unwrap()
}

#[test]
fn w1_the_user_makes_a_project_on_the_page_machine_in_the_project_stream() {
    let n = Node::new(A);
    let here = n.serving();
    let notices = n.project_notices();
    let before = n.packets();
    let id = projects::add_project(n.b, &here, &n.user_caller(), &new_project("one")).unwrap();
    // data.md 2: a project is the project stream's; one transaction, one packet.
    assert_eq!(n.packets(), (before.0 + 1, before.1));
    assert_eq!(notices.lock().unwrap().last().map(|c| c.projects), Some(true));
    let p = rd::show_project(&n, &n.user_caller(), &id).unwrap();
    assert_eq!((p.title.as_str(), p.state), ("one", ProjectState::Open));
    let counters = rd::project(&n, &id);
    assert_eq!(counters.start_try, 0);
    // data.md 2: its manager's machine is a column, written at the make: the machine that
    // makes it (services.md 11.3 step 1).
    assert_eq!(counters.machine, n.me);
    assert_eq!(rd::open_projects(&n, &n.user_caller()).unwrap(), vec![p]);
}

#[test]
fn w1_is_refused_for_every_other_principal() {
    let w = world();
    for p in w.others() {
        not_allowed(projects::add_project(w.n.b, &w.here, &p, &new_project("x")));
    }
}

#[test]
fn section_3_writes_need_the_page_machine_serving() {
    let n = Node::new(A);
    let user = n.user_caller();
    // No page machine on record, no service.
    invalid(projects::add_project(n.b, &n.not_serving(), &user, &new_project("x")), "page machine");
    let here = n.serving();
    // The service stopped.
    invalid(projects::add_project(n.b, &n.not_serving(), &user, &new_project("x")), "page machine");
    // A higher page machine remembered than the one applied here (sync.md 5.1, first row).
    n.remember(2, &mid(B));
    invalid(projects::add_project(n.b, &here, &user, &new_project("x")), "page machine");
    // The same number held by another machine.
    n.remember(1, &mid(B));
    invalid(projects::add_project(n.b, &here, &user, &new_project("x")), "page machine");
    n.remember(1, &n.me.clone());
    assert!(projects::add_project(n.b, &here, &user, &new_project("x")).is_ok());
    // Nothing refused was written.
    assert_eq!(rd::open_projects(&n, &user).unwrap().len(), 1);
}

#[test]
fn w1_validates_what_it_is_given() {
    let n = Node::new(A);
    let here = n.serving();
    invalid(projects::add_project(n.b, &here, &n.user_caller(), &new_project(" ")), "title");
    invalid(projects::add_project(n.b, &here, &n.user_caller(), &NewProject { manager: model(""), ..new_project("x") }), "harness");
}

#[test]
fn w2_edits_a_project_that_is_not_archived() {
    let w = world();
    let edit = ProjectEdit { title: Some("renamed".into()), lead: Some(Model { harness: "claude".into(), model: Some("opus".into()) }), approvals: Some(Approvals::Auto), ..ProjectEdit::default() };
    projects::edit_project(w.n.b, &w.here, &w.user, &w.project, &edit).unwrap();
    let p = rd::show_project(&w.n, &w.user, &w.project).unwrap();
    assert_eq!((p.title.as_str(), p.lead.model.as_deref(), p.approvals, p.manager.harness.as_str()), ("renamed", Some("opus"), Approvals::Auto, "claude"));
    for p in w.others() {
        not_allowed(projects::edit_project(w.n.b, &w.here, &p, &w.project, &edit));
    }
    projects::archive_project(w.n.b, &w.here, &w.user, &w.project).unwrap();
    invalid(projects::edit_project(w.n.b, &w.here, &w.user, &w.project, &edit), "archived");
    assert!(matches!(projects::edit_project(w.n.b, &w.here, &w.user, &ProjectId::new(), &edit), Err(Error::Missing(_))));
}

#[test]
fn w5_archives_an_open_project_once() {
    let w = world();
    for p in w.others() {
        not_allowed(projects::archive_project(w.n.b, &w.here, &p, &w.project));
    }
    projects::archive_project(w.n.b, &w.here, &w.user, &w.project).unwrap();
    invalid(projects::archive_project(w.n.b, &w.here, &w.user, &w.project), "not open");
    let open: Vec<ProjectId> = rd::open_projects(&w.n, &w.user).unwrap().into_iter().map(|p| p.id).collect();
    assert_eq!(open, vec![w.other.clone()]);
}

#[test]
fn w6_starts_the_manager_again_only_when_it_is_closed_or_stopped() {
    let w = world();
    let ended = |yes: bool| move |_: &<workriver_store::Sqlite as workriver_unit::Backend>::View<'_>| Ok::<_, Fault>(yes);
    invalid(projects::start_manager_again(w.n.b, &w.here, &w.user, &w.project, ended(false)), "neither closed nor stopped");
    // What the user closed the manager cannot start again (README 9.1 item 25).
    for p in w.others() {
        not_allowed(projects::start_manager_again(w.n.b, &w.here, &p, &w.project, ended(true)));
    }
    assert_eq!(projects::start_manager_again(w.n.b, &w.here, &w.user, &w.project, ended(true)), Ok(1));
}

#[test]
fn w3_a_project_has_a_list_of_repositories_and_one_is_a_list_of_one() {
    let w = world();
    let before = w.n.packets();
    let one = projects::add_repository(w.n.b, &w.here, &w.user, &w.other, "app", &remote("git@example.org:a/app.git")).unwrap();
    let only = rd::repositories(&w.n, &w.user, &w.other).unwrap();
    assert_eq!(only.iter().map(|r| &r.id).collect::<Vec<_>>(), vec![&one]);
    projects::add_machine(w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    let local = Source::Local { path: "/src/lib".into(), machine: mid(B) };
    projects::add_repository(w.n.b, &w.here, &w.user, &w.project, "app", &remote("https://example.org/app.git")).unwrap();
    projects::add_repository(w.n.b, &w.here, &w.user, &w.project, "lib", &local).unwrap();
    let two = rd::repositories(&w.n, &w.user, &w.project).unwrap();
    assert_eq!(two.iter().map(|r| (r.name.as_str(), &r.source, r.state)).collect::<Vec<_>>(), vec![
        ("app", &remote("https://example.org/app.git"), RepositoryState::Active),
        ("lib", &local, RepositoryState::Active)
    ]);
    // Every repository row is the project stream's.
    assert_eq!(w.n.packets(), (before.0 + 4, before.1));
    for p in w.others() {
        not_allowed(projects::add_repository(w.n.b, &w.here, &p, &w.project, "x", &remote("https://example.org/u.git")));
    }
}

#[test]
fn w3_a_repository_s_name_is_a_plain_directory_name_free_in_its_project() {
    let w = world();
    let add = |name: &str| projects::add_repository(w.n.b, &w.here, &w.user, &w.project, name, &remote("https://example.org/u.git"));
    invalid(add(".local"), ".local");
    invalid(add("app.worktrees"), ".worktrees");
    for bad in ["", ".", "..", "a/b"] {
        invalid(add(bad), "plain directory name");
    }
    let app = add("app").unwrap();
    invalid(add("app"), "already has");
    // A removed repository keeps its name: the places follow from it.
    projects::remove_repository(w.n.b, &w.here, &w.user, &app, no_line).unwrap();
    invalid(add("app"), "already has");
    // The same name in another project is free.
    assert!(projects::add_repository(w.n.b, &w.here, &w.user, &w.other, "app", &remote("https://example.org/u.git")).is_ok());
}

#[test]
fn w3_a_local_path_is_absolute_and_on_a_registered_machine() {
    let w = world();
    let add = |s: Source| projects::add_repository(w.n.b, &w.here, &w.user, &w.project, "lib", &s);
    invalid(add(Source::Local { path: "/src/lib".into(), machine: mid(B) }), "not registered");
    projects::add_machine(w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    invalid(add(Source::Local { path: "src/lib".into(), machine: mid(B) }), "absolute");
    invalid(add(remote(" ")), "URL");
    projects::remove_machine(w.n.b, &w.here, &w.user, &mid(B)).unwrap();
    invalid(add(Source::Local { path: "/src/lib".into(), machine: mid(B) }), "not registered");
}

#[test]
fn w3_a_source_is_edited_and_a_repository_removed_only_with_no_open_line_in_it() {
    let w = world();
    let app = projects::add_repository(w.n.b, &w.here, &w.user, &w.project, "app", &remote("https://example.org/old.git")).unwrap();
    let open = |_: &<workriver_store::Sqlite as workriver_unit::Backend>::View<'_>, r: &RepositoryId| Ok::<_, Fault>(r == &app);
    invalid(projects::edit_repository(w.n.b, &w.here, &w.user, &app, &remote("https://example.org/new.git"), open), "open");
    invalid(projects::remove_repository(w.n.b, &w.here, &w.user, &app, open), "open");
    for p in w.others() {
        not_allowed(projects::edit_repository(w.n.b, &w.here, &p, &app, &remote("https://example.org/new.git"), no_line));
        not_allowed(projects::remove_repository(w.n.b, &w.here, &p, &app, no_line));
    }
    projects::edit_repository(w.n.b, &w.here, &w.user, &app, &remote("https://example.org/new.git"), no_line).unwrap();
    let r = &rd::repositories(&w.n, &w.user, &w.project).unwrap()[0];
    assert_eq!((r.name.as_str(), &r.source), ("app", &remote("https://example.org/new.git")));
    projects::remove_repository(w.n.b, &w.here, &w.user, &app, no_line).unwrap();
    invalid(projects::edit_repository(w.n.b, &w.here, &w.user, &app, &remote("https://example.org/newer.git"), no_line), "removed");
    invalid(projects::remove_repository(w.n.b, &w.here, &w.user, &app, no_line), "removed");
}

#[test]
fn r2a_repositories_are_read_within_the_project() {
    let w = world();
    projects::add_repository(w.n.b, &w.here, &w.user, &w.project, "app", &remote("https://example.org/u.git")).unwrap();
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
        not_allowed(projects::add_machine(w.n.b, &w.here, &p, &mid(B), "b"));
    }
    projects::add_machine(w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    invalid(projects::add_machine(w.n.b, &w.here, &w.user, &mid(B), "b"), "registered already");
    invalid(projects::add_machine(w.n.b, &w.here, &w.user, &mid(C), ""), "name");
    for p in w.others() {
        not_allowed(projects::remove_machine(w.n.b, &w.here, &p, &mid(B)));
    }
    projects::remove_machine(w.n.b, &w.here, &w.user, &mid(B)).unwrap();
    invalid(projects::remove_machine(w.n.b, &w.here, &w.user, &mid(B)), "removed");
    projects::add_machine(w.n.b, &w.here, &w.user, &mid(B), "b again").unwrap();
    let m = rd::machines(&w.n, &w.user).unwrap();
    assert_eq!(m.iter().map(|m| (m.name.as_str(), m.state)).collect::<Vec<_>>(), vec![("b again", MachineState::Active)]);
}

#[test]
fn r3_machines_are_read_by_the_user_and_agents_but_not_a_blind_worker() {
    let w = world();
    projects::add_machine(w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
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
    let mode = || w.n.b.read(|v| projects::approvals_for(w.n.b, v, &w.project, &mid(B))).unwrap();
    invalid(projects::set_machine_approvals(w.n.b, &w.here, &w.user, &w.project, &mid(B), Some(Approvals::Auto)), "not registered");
    projects::add_machine(w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    assert_eq!(mode(), Approvals::Ask);
    for p in w.others() {
        not_allowed(projects::set_machine_approvals(w.n.b, &w.here, &p, &w.project, &mid(B), Some(Approvals::Auto)));
    }
    projects::set_machine_approvals(w.n.b, &w.here, &w.user, &w.project, &mid(B), Some(Approvals::Auto)).unwrap();
    assert_eq!(mode(), Approvals::Auto);
    assert_eq!(w.n.b.read(|v| projects::approvals_for(w.n.b, v, &w.project, &mid(A))).unwrap(), Approvals::Ask);
    projects::set_machine_approvals(w.n.b, &w.here, &w.user, &w.project, &mid(B), None).unwrap();
    assert_eq!(mode(), Approvals::Ask);
}

#[test]
fn w18_to_dos_are_the_user_s_and_the_project_s_manager_s() {
    let w = world();
    let mine = add_todo(&w, &w.manager, "note the open merge").unwrap();
    let theirs = add_todo(&w, &w.user, "ask about it").unwrap();
    not_allowed(add_todo(&w, &w.other_manager, "x"));
    for p in [&w.teamlead, &w.worker, &w.blind, &w.other_worker] {
        not_allowed(add_todo(&w, p, "x"));
        not_allowed(projects::edit_todo(w.n.b, &w.here, p, &mine, &TodoEdit { title: Some("y".into()), ..TodoEdit::default() }));
        not_allowed(projects::rank_todo(w.n.b, &w.here, p, &mine, 9));
        not_allowed(projects::archive_todo(w.n.b, &w.here, p, &mine));
        not_allowed(projects::start_todo(w.n.b, &w.here, p, &mine, &w.n.work(&w.here)));
        not_allowed(rd::todos(&w.n, p, &w.project));
        not_allowed(rd::archived(&w.n, p, &w.project));
        not_allowed(w.n.b.read(|v| projects::show_todo(w.n.b, v, p, &mine)));
    }
    invalid(add_todo(&w, &w.manager, " "), "empty");
    let todos = rd::todos(&w.n, &w.manager, &w.project).unwrap();
    assert_eq!(todos.iter().map(|t| (t.title.as_str(), &t.added_by, t.state)).collect::<Vec<_>>(), vec![
        ("note the open merge", &AddedBy::Agent(w.manager_id.clone()), TodoState::Open),
        ("ask about it", &AddedBy::Human, TodoState::Open)
    ]);
    // The other project's manager writes, starts and reads none of this project's.
    not_allowed(projects::archive_todo(w.n.b, &w.here, &w.other_manager, &theirs));
    not_allowed(projects::start_todo(w.n.b, &w.here, &w.other_manager, &theirs, &w.n.work(&w.here)));
    not_allowed(rd::todos(&w.n, &w.other_manager, &w.project));
    // Restore is W18 too: the other principals are refused it.
    projects::archive_todo(w.n.b, &w.here, &w.user, &theirs).unwrap();
    for p in [&w.other_manager, &w.teamlead, &w.worker, &w.blind] {
        not_allowed(projects::restore_todo(w.n.b, &w.here, p, &theirs));
    }
}

#[test]
fn w18_needs_the_to_do_in_its_state_and_the_project_open() {
    let w = world();
    let t = add_todo(&w, &w.user, "a").unwrap();
    invalid(projects::restore_todo(w.n.b, &w.here, &w.user, &t), "is open, not archived");
    projects::archive_todo(w.n.b, &w.here, &w.user, &t).unwrap();
    for r in [
        projects::edit_todo(w.n.b, &w.here, &w.user, &t, &TodoEdit { text: Some("x".into()), ..TodoEdit::default() }),
        projects::rank_todo(w.n.b, &w.here, &w.user, &t, 3),
        projects::archive_todo(w.n.b, &w.here, &w.user, &t),
        projects::start_todo(w.n.b, &w.here, &w.user, &t, &w.n.work(&w.here)).map(|_| ()),
    ] {
        invalid(r, "is archived, not open");
    }
    projects::restore_todo(w.n.b, &w.here, &w.user, &t).unwrap();
    projects::archive_project(w.n.b, &w.here, &w.user, &w.project).unwrap();
    invalid(add_todo(&w, &w.user, "b"), "is not open");
    invalid(projects::start_todo(w.n.b, &w.here, &w.user, &t, &w.n.work(&w.here)), "is not open");
    invalid(projects::archive_todo(w.n.b, &w.here, &w.user, &t), "is not open");
}

#[test]
fn a_todo_is_added_edited_ranked() {
    let w = world();
    let a = projects::add_todo(w.n.b, &w.here, &w.user, &w.project, &NewTodo { title: "a".into(), text: "why a".into(), size: Some(Size::S) }).unwrap();
    let b = add_todo(&w, &w.manager, "b").unwrap();
    let c = add_todo(&w, &w.manager, "c").unwrap();
    let ta = todo(&w, &a);
    assert_eq!((ta.title.as_str(), ta.text.as_str(), ta.size, ta.state, ta.intent.clone(), &ta.added_by), ("a", "why a", Some(Size::S), TodoState::Open, None, &AddedBy::Human));
    // Each new one goes at the end of the order.
    let order = |w: &World| rd::todos(&w.n, &w.user, &w.project).unwrap().into_iter().map(|t| t.title).collect::<Vec<_>>();
    assert_eq!(order(&w), ["a", "b", "c"]);
    assert!(todo(&w, &a).rank < todo(&w, &b).rank && todo(&w, &b).rank < todo(&w, &c).rank);
    // An edit writes what it names and keeps the rest; a null size takes the size away.
    projects::edit_todo(w.n.b, &w.here, &w.manager, &a, &TodoEdit { title: Some("a2".into()), ..TodoEdit::default() }).unwrap();
    let t = todo(&w, &a);
    assert_eq!((t.title.as_str(), t.text.as_str(), t.size), ("a2", "why a", Some(Size::S)));
    projects::edit_todo(w.n.b, &w.here, &w.user, &a, &TodoEdit { text: Some("now".into()), size: Some(Some(Size::L)), ..TodoEdit::default() }).unwrap();
    assert_eq!((todo(&w, &a).text.as_str(), todo(&w, &a).size), ("now", Some(Size::L)));
    projects::edit_todo(w.n.b, &w.here, &w.user, &a, &TodoEdit { size: Some(None), ..TodoEdit::default() }).unwrap();
    assert_eq!(todo(&w, &a).size, None);
    invalid(projects::edit_todo(w.n.b, &w.here, &w.user, &a, &TodoEdit { title: Some("".into()), ..TodoEdit::default() }), "empty");
    // A rank moves it; the same rank again is no move (its rank number stays).
    projects::rank_todo(w.n.b, &w.here, &w.manager, &c, todo(&w, &a).rank - 1).unwrap();
    assert_eq!(order(&w), ["c", "a2", "b"]);
    let ranked = todo(&w, &c).ranked;
    assert!(ranked > todo(&w, &b).ranked, "a move takes a new rank number");
    projects::rank_todo(w.n.b, &w.here, &w.manager, &c, todo(&w, &c).rank).unwrap();
    assert_eq!(todo(&w, &c).ranked, ranked);
}

#[test]
fn archive_and_restore_to_the_end() {
    let w = world();
    let ids: Vec<TodoId> = ["a", "b", "c"].iter().map(|t| add_todo(&w, &w.user, t).unwrap()).collect();
    projects::archive_todo(w.n.b, &w.here, &w.manager, &ids[0]).unwrap();
    // Archived, it is kept, out of the open list and in the archived one.
    let t = todo(&w, &ids[0]);
    assert_eq!((t.state, t.title.as_str()), (TodoState::Archived, "a"));
    let titles = |t: Vec<Todo>| t.into_iter().map(|t| t.title).collect::<Vec<_>>();
    assert_eq!(titles(rd::todos(&w.n, &w.user, &w.project).unwrap()), ["b", "c"]);
    assert_eq!(titles(rd::archived(&w.n, &w.user, &w.project).unwrap()), ["a"]);
    let count = w.n.b.read(|v| projects::open_todos(w.n.b, v, &w.user, &w.project, None, 50)).unwrap().archived;
    assert_eq!(count, 1);
    // Restored, it is open again at the end of the order, where it was first no more.
    projects::restore_todo(w.n.b, &w.here, &w.user, &ids[0]).unwrap();
    assert_eq!(titles(rd::todos(&w.n, &w.user, &w.project).unwrap()), ["b", "c", "a"]);
    assert!(rd::archived(&w.n, &w.user, &w.project).unwrap().is_empty());
    assert_eq!(todo(&w, &ids[0]).state, TodoState::Open);
    // The end of the order: after the last open one, even when the last was archived.
    projects::archive_todo(w.n.b, &w.here, &w.user, &ids[2]).unwrap();
    projects::archive_todo(w.n.b, &w.here, &w.user, &ids[1]).unwrap();
    projects::restore_todo(w.n.b, &w.here, &w.user, &ids[2]).unwrap();
    assert_eq!(titles(rd::todos(&w.n, &w.user, &w.project).unwrap()), ["a", "c"]);
}

/// A rank is bounded where it is accepted, and appending (a new to-do, a restore) at the
/// end, one above the highest open rank, never overflows.
#[test]
fn a_rank_beyond_the_bound_is_refused_and_appending_after_the_bound_works() {
    let w = world();
    let a = add_todo(&w, &w.user, "a").unwrap();
    let b = add_todo(&w, &w.user, "b").unwrap();
    for rank in [MOST_RANK + 1, -MOST_RANK - 1, i64::MAX, i64::MIN] {
        match projects::rank_todo(w.n.b, &w.here, &w.user, &a, rank) {
            Err(Error::Invalid(why)) => assert_eq!(why.code(), "rank.out_of_range", "{rank}: {why:?}"),
            other => panic!("{rank}: {other:?} is not refused as out of range"),
        }
    }
    assert_eq!(todo(&w, &a).rank, 1, "a refused rank writes nothing");
    projects::rank_todo(w.n.b, &w.here, &w.user, &a, -MOST_RANK).unwrap();
    projects::rank_todo(w.n.b, &w.here, &w.user, &a, MOST_RANK).unwrap();
    projects::archive_todo(w.n.b, &w.here, &w.user, &b).unwrap();
    let c = add_todo(&w, &w.user, "c").unwrap();
    projects::restore_todo(w.n.b, &w.here, &w.user, &b).unwrap();
    let order = rd::todos(&w.n, &w.user, &w.project).unwrap().into_iter().map(|t| t.title).collect::<Vec<_>>();
    assert_eq!(order, ["a", "c", "b"]);
    assert_eq!((todo(&w, &c).rank, todo(&w, &b).rank), (MOST_RANK + 1, MOST_RANK + 2));
}

#[test]
fn a_reading_of_todos_leaves_out_what_was_ranked_after_it_began() {
    let w = world();
    let ids: Vec<TodoId> = (0..4).map(|i| add_todo(&w, &w.user, &format!("t{i}")).unwrap()).collect();
    let first = w.n.b.read(|v| projects::open_todos(w.n.b, v, &w.user, &w.project, None, 2)).unwrap().page;
    assert_eq!(first.items.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["t0", "t1"]);
    let at = first.next.clone().expect("it goes on");
    // After the reading began: t0, read already, moves to the end; t3 moves before the place;
    // a new one is added. None of them is read in the rest of this reading.
    let last = todo(&w, &ids[3]).rank;
    projects::rank_todo(w.n.b, &w.here, &w.user, &ids[0], last + 10).unwrap();
    projects::rank_todo(w.n.b, &w.here, &w.user, &ids[3], -5).unwrap();
    add_todo(&w, &w.user, "new").unwrap();
    let rest = w.n.b.read(|v| projects::open_todos(w.n.b, v, &w.user, &w.project, Some(&at), 50)).unwrap().page;
    assert_eq!(rest.items.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["t2"]);
    assert!(rest.next.is_none());
    // A reading that begins now reads each once.
    let titles: Vec<String> = rd::todos(&w.n, &w.user, &w.project).unwrap().into_iter().map(|t| t.title).collect();
    assert_eq!(titles, ["t3", "t1", "t2", "t0", "new"]);
}

#[test]
fn a_started_todo_is_never_written_again() {
    let w = world();
    let t = projects::add_todo(w.n.b, &w.here, &w.manager, &w.project, &NewTodo { title: "share notes".into(), text: "a link to a note".into(), size: Some(Size::M) }).unwrap();
    let started = projects::start_todo(w.n.b, &w.here, &w.manager, &t, &w.n.work(&w.here)).unwrap();
    let before = todo(&w, &t);
    assert_eq!((before.state, before.intent.as_ref()), (TodoState::Started, Some(&started.intent)));
    // permissions.md section 8: `todo start` twice on one to-do is one intent; the second is
    // refused, and so is every other write of it.
    let w2 = w.n.work(&w.here);
    for r in [
        projects::start_todo(w.n.b, &w.here, &w.user, &t, &w2).map(|_| ()),
        projects::edit_todo(w.n.b, &w.here, &w.user, &t, &TodoEdit { title: Some("x".into()), ..TodoEdit::default() }),
        projects::rank_todo(w.n.b, &w.here, &w.user, &t, 1),
        projects::archive_todo(w.n.b, &w.here, &w.user, &t),
        projects::restore_todo(w.n.b, &w.here, &w.user, &t),
    ] {
        invalid(r, "is started");
    }
    assert_eq!(todo(&w, &t), before, "a started to-do is not written again");
    let intents: i64 = w.n.raw().query_row("SELECT count(*) FROM intent WHERE project_id = ?1", [w.project.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(intents, 1, "one intent");
    // It is in neither list.
    assert!(rd::todos(&w.n, &w.user, &w.project).unwrap().is_empty());
    assert!(rd::archived(&w.n, &w.user, &w.project).unwrap().is_empty());
}

#[test]
fn start_is_one_packet() {
    let w = world();
    let t = projects::add_todo(w.n.b, &w.here, &w.user, &w.project, &NewTodo { title: "share notes".into(), text: "a link to a note".into(), size: Some(Size::L) }).unwrap();
    let before = w.n.packets();
    let started = projects::start_todo(w.n.b, &w.here, &w.user, &t, &w.n.work(&w.here)).unwrap();
    // data.md 6.1: one transaction in the project stream.
    assert_eq!(w.n.packets(), (before.0 + 1, before.1));
    // The draft with the to-do's title, its text as the goal and its size.
    let i = w.n.b.read(|v| workriver::work::show_intent(w.n.b, v, &w.user, &started.intent)).unwrap();
    assert_eq!((i.title.as_str(), i.goal.as_str(), i.size, i.state, i.project.clone(), i.no), ("share notes", "a link to a note", Some(Size::L), workriver::work::IntentState::Draft, w.project.clone(), started.no));
    // The to-do started, naming it; the card in the project channel, showing the to-do.
    let t2 = todo(&w, &t);
    assert_eq!((t2.state, t2.intent.as_ref()), (TodoState::Started, Some(&started.intent)));
    let (channel, root, author, kind, record_kind, record_id, recipient, text): (String, Option<String>, String, String, String, String, Option<String>, String) = w
        .n
        .raw()
        .query_row(
            "SELECT m.project_id || '/' || coalesce(m.intent_id, ''), m.thread_root, m.author, m.kind, m.record_kind, m.record_id, m.recipient, m.text FROM message m WHERE m.id = ?1",
            [started.card.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
        )
        .unwrap();
    assert_eq!((channel == format!("{}/", w.project.as_str()), root, author.as_str(), kind.as_str(), record_kind.as_str(), record_id.as_str(), recipient), (true, None, "system", "system", "todo", t.as_str(), None));
    assert_eq!(text, format!("<@human> started the to-do \u{201c}share notes\u{201d} as intent {}.", started.no));
}

/// What W18a's parts are given by: `work`'s draft, and a card that is refused.
struct NoCard<'a>(workriver::work::Work<'a, Sqlite>);

impl TodoStarts<Sqlite> for NoCard<'_> {
    fn draft(&self, unit: &mut <Sqlite as Backend>::Unit<'_>, project: &ProjectId, title: &str, goal: &str, size: Option<Size>) -> Result<(IntentId, i64), Error> {
        self.0.draft(unit, project, title, goal, size)
    }

    fn card(&self, _: &mut <Sqlite as Backend>::Unit<'_>, _: &ProjectId, _: &TodoId, _: &str) -> Result<workriver::ids::MessageId, Error> {
        Err(Error::Invalid("the card is refused".into()))
    }
}

#[test]
fn a_start_refused_in_any_part_writes_nothing() {
    let w = world();
    let t = add_todo(&w, &w.user, "share notes").unwrap();
    let before = (w.n.packets(), todo(&w, &t));
    invalid(projects::start_todo(w.n.b, &w.here, &w.user, &t, &NoCard(w.n.work(&w.here))), "the card is refused");
    assert_eq!((w.n.packets(), todo(&w, &t)), before, "no to-do started");
    let (intents, cards): (i64, i64) = w.n.raw().query_row("SELECT (SELECT count(*) FROM intent), (SELECT count(*) FROM message WHERE record_kind = 'todo')", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((intents, cards), (0, 0), "no draft, no card");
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
    assert!(matches!(projects::set_route(w.n.b, &not_serving, &w.user, &mid(B), "b.example"), Err(Error::Missing(_))));
    projects::add_machine(w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    for p in w.others() {
        not_allowed(projects::set_route(w.n.b, &not_serving, &p, &mid(B), "b.example"));
    }
    let notices = w.n.project_notices();
    let before = w.n.packets();
    projects::set_route(w.n.b, &not_serving, &w.user, &mid(B), "b.example").unwrap();
    projects::set_route(w.n.b, &not_serving, &w.user, &mid(B), "user@b.example").unwrap();
    // Local: no packet in any stream, yet a notice.
    assert_eq!(w.n.packets(), before);
    assert_eq!(notices.lock().unwrap().iter().filter(|c| c.routes).count(), 2);
    assert_eq!(w.n.b.read(|v| projects::route(w.n.b, v, &mid(B))).unwrap().map(|r| r.ssh), Some("user@b.example".into()));
}

#[test]
fn l2_to_l4_the_page_machine_number_goes_up_by_one_at_each_take() {
    let n = Node::new(A);
    let user = n.user_caller();
    let here = n.not_serving();
    let newest = || n.b.read(|v| projects::newest_hub(n.b, v)).unwrap();
    assert_eq!(newest(), None);
    invalid(projects::take_page_machine(n.b, &here, &user, How::Switch), "first");
    let before = n.packets();
    assert_eq!(projects::take_page_machine(n.b, &here, &user, How::First), Ok(1));
    invalid(projects::take_page_machine(n.b, &here, &user, How::First), "not the first");
    assert_eq!(projects::take_page_machine(n.b, &here, &user, How::Switch), Ok(2));
    assert_eq!(projects::take_page_machine(n.b, &here, &user, How::Emergency), Ok(3));
    assert_eq!(projects::take_page_machine(n.b, &here, &user, How::Keep), Ok(4));
    let h = newest().unwrap();
    assert_eq!((h.n, &h.machine, h.how), (4, &n.me, How::Keep));
    // The hub rows are the project stream's.
    assert_eq!(n.packets(), (before.0 + 4, before.1));
    let manager = n.agent_caller(&agent(Role::Manager, &ProjectId::new(), None, &n.me), None);
    for p in [manager, n.peer_caller(B), Caller::workriver()] {
        not_allowed(projects::take_page_machine(n.b, &here, &p, How::Switch));
    }
}

#[test]
fn every_change_reaches_the_watchers_after_commit() {
    let w = world();
    let notices = w.n.project_notices();
    projects::add_machine(w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    projects::add_repository(w.n.b, &w.here, &w.user, &w.project, "app", &remote("https://example.org/u.git")).unwrap();
    add_todo(&w, &w.user, "t").unwrap();
    projects::set_machine_approvals(w.n.b, &w.here, &w.user, &w.project, &mid(B), None).unwrap();
    let _ = add_todo(&w, &w.teamlead, "refused");
    let got = notices.lock().unwrap().clone();
    let one = |f: fn(&ProjectsChanged) -> bool| got.iter().filter(|c| f(c)).count();
    assert_eq!(got.len(), 4, "{got:?}");
    assert_eq!((one(|c| c.machines), one(|c| c.repositories), one(|c| c.todos), one(|c| c.projects)), (1, 1, 1, 1));
}

// --- review round 1 ---

#[test]
fn w3_names_are_unique_and_reserved_without_regard_to_case() {
    let w = world();
    let add = |name: &str| projects::add_repository(w.n.b, &w.here, &w.user, &w.project, name, &remote("https://example.org/r.git"));
    add("Client").unwrap();
    invalid(add("client"), "already has");
    invalid(add(".LOCAL"), ".local");
    invalid(add("app.WorkTrees"), ".worktrees");
}

#[test]
fn w3_a_machine_local_path_is_not_a_remote_source() {
    let w = world();
    for url in ["/src/client", "./client", "../client", "~/client", "file:///src/client", "src/client"] {
        invalid(projects::add_repository(w.n.b, &w.here, &w.user, &w.project, "client", &remote(url)), "local path");
    }
    for url in ["https://example.org/a.git", "ssh://git@example.org/a.git", "git@example.org:a/b.git"] {
        let name = format!("r{}", url.len());
        assert!(projects::add_repository(w.n.b, &w.here, &w.user, &w.project, &name, &remote(url)).is_ok(), "{url}");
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
    let r = add_todo(&w, &manager, "late");
    assert!(matches!(&r, Err(Error::NotAuthenticated(why)) if why.contains("closed")), "{r:?}");
    // A worker given a blind review after its caller was made reads as a blind worker.
    let row = agent(Role::Worker, &w.project, Some(&w.intent), &w.n.me);
    let worker = w.n.agent_caller(&row, None);
    assert!(rd::repositories(&w.n, &worker, &w.project).is_ok());
    w.n.facts.set_blind(&row.id, Some(BlindTask { task: TaskId::new(), intent: w.intent.clone(), thread_root: message_id() }));
    not_allowed(rd::repositories(&w.n, &worker, &w.project));
}

#[test]
fn reads_share_the_caller_s_view_for_one_snapshot() {
    let w = world();
    projects::add_repository(w.n.b, &w.here, &w.user, &w.project, "app", &remote("https://example.org/app.git")).unwrap();
    add_todo(&w, &w.manager, "one").unwrap();
    let (project, repositories, todos) = w
        .n
        .b
        .read(|v| Ok::<_, Error>((projects::show_project(w.n.b, v, &w.manager, &w.project)?, projects::repositories(w.n.b, v, &w.manager, &w.project)?, projects::open_todos(w.n.b, v, &w.manager, &w.project, None, 50)?)))
        .unwrap();
    assert_eq!((project.title.as_str(), repositories.len(), todos.page.items.len()), ("one", 1, 1));
}

#[test]
fn r21_open_to_dos_come_in_rank_order_and_archived_ones_newest_first_in_pages() {
    let w = world();
    let ids: Vec<TodoId> = (0..5).map(|i| add_todo(&w, &w.manager, &format!("t{i}")).unwrap()).collect();
    projects::archive_todo(w.n.b, &w.here, &w.manager, &ids[0]).unwrap();
    projects::archive_todo(w.n.b, &w.here, &w.manager, &ids[3]).unwrap();
    let titles = |t: Vec<Todo>| t.into_iter().map(|t| t.title).collect::<Vec<_>>();
    assert_eq!(titles(rd::todos(&w.n, &w.manager, &w.project).unwrap()), ["t1", "t2", "t4"]);
    assert_eq!(titles(rd::archived(&w.n, &w.manager, &w.project).unwrap()), ["t3", "t0"], "newest first");
    let open = w.n.b.read(|v| projects::open_todos(w.n.b, v, &w.manager, &w.project, None, 2)).unwrap();
    assert_eq!((open.page.items.len(), open.page.next.is_some(), open.archived), (2, true, 2));
    // A position read up to a to-do of another project is no position of this list.
    let theirs = projects::add_todo(w.n.b, &w.here, &w.user, &w.other, &NewTodo { title: "x".into(), ..NewTodo::default() }).unwrap();
    let at = TodoAt { rank: 1, id: theirs, epoch: 100 };
    invalid(w.n.b.read(|v| projects::open_todos(w.n.b, v, &w.manager, &w.project, Some(&at), 2)), "no longer in this list");
    not_allowed(w.n.b.read(|v| projects::open_todos(w.n.b, v, &w.other_manager, &w.project, None, 2)));
}

#[test]
fn r21_to_dos_keep_their_rank_whatever_the_clock_says() {
    let w = world();
    let first = add_todo(&w, &w.manager, "first").unwrap();
    // The clock steps back before the second is written.
    w.n.raw().execute("UPDATE todo SET created_at = '2999-01-01T00:00:00.000Z' WHERE id = ?1", [first.as_str()]).unwrap();
    add_todo(&w, &w.manager, "second").unwrap();
    let titles: Vec<String> = rd::todos(&w.n, &w.manager, &w.project).unwrap().into_iter().map(|t| t.title).collect();
    assert_eq!(titles, ["first", "second"]);
}

// --- review round 2 ---

#[test]
fn w3_a_name_s_worktrees_directory_is_a_file_name_too() {
    let w = world();
    let add = |name: &str| projects::add_repository(w.n.b, &w.here, &w.user, &w.project, name, &remote("https://example.org/a.git"));
    // 245 bytes and `.worktrees` make 255, the longest file name.
    assert!(add(&"a".repeat(245)).is_ok());
    invalid(add(&"b".repeat(246)), "too long");
}

#[test]
fn r3_machines_are_listed_by_name_not_by_when_they_were_registered() {
    let w = world();
    projects::add_machine(w.n.b, &w.here, &w.user, &mid(C), "c").unwrap();
    projects::add_machine(w.n.b, &w.here, &w.user, &mid(B), "b").unwrap();
    let names: Vec<String> = rd::machines(&w.n, &w.user).unwrap().into_iter().map(|m| m.name).collect();
    assert_eq!(names, ["b", "c"]);
}

