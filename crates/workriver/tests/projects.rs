//! `projects` through its outward functions over the real SQLite backend: permissions.md
//! W1-W3, W5-W7, W18, and the reads R1, R2, R2a, R3, R21, each
//! allowed in its state, refused for other principals, outside its scope and outside its
//! state; and data.md 2's writer of each record (README 9.1 items 7, 8, 25, 31).

mod node;

use std::path::Path;

use node::*;
use workriver::access::{BlindTask, Caller, Error, Role};
use workriver::ids::{Fresh, IntentId, ProjectId, RepositoryId, TaskId, TodoId};
use workriver::projects::TodoStarts;
use workriver::projects::{self, *};
use workriver::store::Sqlite;
use workriver_unit::{Backend, Fault};

fn model(h: &str) -> Model {
    Model { harness: h.into(), model: None }
}

fn new_project(title: &str) -> NewProject {
    NewProject { title: title.into(), manager: model("claude"), lead: model("codex") }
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

fn no_line(_: &<workriver::store::Sqlite as workriver_unit::Backend>::View<'_>, _: &RepositoryId) -> Result<bool, Fault> {
    Ok(false)
}

/// A machine with one project, and the agents of permissions.md section 2.
struct World {
    n: Node,
    here: Here,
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
    let here = n.here();
    let user = n.user_caller();
    let project = projects::add_project(n.b, &here, &user, &workriver::agents::RoleRows(n.b), &new_project("one")).unwrap();
    let other = projects::add_project(n.b, &here, &user, &workriver::agents::RoleRows(n.b), &new_project("two")).unwrap();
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
        vec![self.manager.clone(), self.teamlead.clone(), self.worker.clone(), self.blind.clone(), self.n.sidecar_caller(&agent(Role::Worker, &self.project, None, &self.n.me)), Caller::workriver()]
    }
}

/// W18 `todo add` of a to-do titled `title`, with no text and no size.
fn add_todo(w: &World, c: &Calling, title: &str) -> Result<TodoId, Error> {
    projects::add_todo(w.n.b, c, &w.project, &NewTodo { title: title.into(), ..NewTodo::default() })
}

fn todo(w: &World, id: &TodoId) -> Todo {
    w.n.b.read(|v| projects::show_todo(w.n.b, v, &w.user, id)).unwrap()
}

#[test]
fn w1_the_user_makes_a_project_in_the_project_stream() {
    let n = Node::new(A);
    let here = n.here();
    let notices = n.project_notices();
    let id = projects::add_project(n.b, &here, &n.user_caller(), &workriver::agents::RoleRows(n.b), &new_project("one")).unwrap();
    assert_eq!(notices.take(), 1);
    let p = rd::show_project(&n, &n.user_caller(), &id).unwrap();
    assert_eq!((p.title.as_str(), p.state), ("one", ProjectState::Open));
    let counters = rd::project(&n, &id);
    assert_eq!(counters.start_try, 0);
    // data.md 2, decision 185: the project is on no machine; its manager's row, made with
    // it, is on the machine that makes it.
    let user = n.user_caller();
    let manager = n.b.read(|v| workriver::agents::manager_of(n.b, v, &user, &id)).unwrap();
    assert_eq!(manager.machine, Some(n.me.clone()));
    assert_eq!(rd::open_projects(&n, &n.user_caller()).unwrap(), vec![p]);
}

#[test]
fn w1_is_refused_for_every_other_principal() {
    let w = world();
    for p in w.others() {
        not_allowed(projects::add_project(w.n.b, &w.here, &p, &workriver::agents::RoleRows(w.n.b), &new_project("x")));
    }
}

#[test]
fn w1_validates_what_it_is_given() {
    let n = Node::new(A);
    let here = n.here();
    invalid(projects::add_project(n.b, &here, &n.user_caller(), &workriver::agents::RoleRows(n.b), &new_project(" ")), "title");
    invalid(projects::add_project(n.b, &here, &n.user_caller(), &workriver::agents::RoleRows(n.b), &NewProject { manager: model(""), ..new_project("x") }), "harness");
}

#[test]
fn w2_edits_a_project_that_is_not_archived() {
    let w = world();
    let edit = ProjectEdit { title: Some("renamed".into()), lead: Some(Model { harness: "claude".into(), model: Some("opus".into()) }), ..ProjectEdit::default() };
    projects::edit_project(w.n.b, &w.user, &w.project, &edit).unwrap();
    let p = rd::show_project(&w.n, &w.user, &w.project).unwrap();
    assert_eq!((p.title.as_str(), p.lead.model.as_deref(), p.manager.harness.as_str()), ("renamed", Some("opus"), "claude"));
    for p in w.others() {
        not_allowed(projects::edit_project(w.n.b, &p, &w.project, &edit));
    }
    projects::archive_project(w.n.b, &w.user, &w.project).unwrap();
    invalid(projects::edit_project(w.n.b, &w.user, &w.project, &edit), "archived");
    assert!(matches!(projects::edit_project(w.n.b, &w.user, &ProjectId::new(), &edit), Err(Error::Missing(_))));
}

#[test]
fn w5_archives_an_open_project_once() {
    let w = world();
    for p in w.others() {
        not_allowed(projects::archive_project(w.n.b, &p, &w.project));
    }
    projects::archive_project(w.n.b, &w.user, &w.project).unwrap();
    invalid(projects::archive_project(w.n.b, &w.user, &w.project), "not open");
    let open: Vec<ProjectId> = rd::open_projects(&w.n, &w.user).unwrap().into_iter().map(|p| p.id).collect();
    assert_eq!(open, vec![w.other.clone()]);
}

#[test]
fn w6_starts_the_manager_again_only_when_it_is_closed_or_stopped() {
    let w = world();
    let ended = |yes: bool| move |_: &<workriver::store::Sqlite as workriver_unit::Backend>::View<'_>| Ok::<_, Error>(yes);
    invalid(projects::start_manager_again(w.n.b, &w.user, &w.project, ended(false)), "neither closed nor stopped");
    // What the user closed the manager cannot start again (README 9.1 item 25).
    for p in w.others() {
        not_allowed(projects::start_manager_again(w.n.b, &p, &w.project, ended(true)));
    }
    assert_eq!(projects::start_manager_again(w.n.b, &w.user, &w.project, ended(true)), Ok(1));
}

#[test]
fn w3_a_project_has_a_list_of_repositories_and_one_is_a_list_of_one() {
    let w = world();
    let one = projects::add_repository(w.n.b, &w.user, &w.other, "app", &remote("git@example.org:a/app.git")).unwrap();
    let only = rd::repositories(&w.n, &w.user, &w.other).unwrap();
    assert_eq!(only.iter().map(|r| &r.id).collect::<Vec<_>>(), vec![&one]);
    projects::add_machine(w.n.b, &w.user, &mid(B), "b").unwrap();
    let local = Source::Local { path: "/src/lib".into(), machine: mid(B) };
    projects::add_repository(w.n.b, &w.user, &w.project, "app", &remote("https://example.org/app.git")).unwrap();
    projects::add_repository(w.n.b, &w.user, &w.project, "lib", &local).unwrap();
    let two = rd::repositories(&w.n, &w.user, &w.project).unwrap();
    assert_eq!(two.iter().map(|r| (r.name.as_str(), &r.source, r.state)).collect::<Vec<_>>(), vec![
        ("app", &remote("https://example.org/app.git"), RepositoryState::Active),
        ("lib", &local, RepositoryState::Active)
    ]);
    for p in w.others() {
        not_allowed(projects::add_repository(w.n.b, &p, &w.project, "x", &remote("https://example.org/u.git")));
    }
}

#[test]
fn w3_a_repository_s_name_is_a_plain_directory_name_free_in_its_project() {
    let w = world();
    let add = |name: &str| projects::add_repository(w.n.b, &w.user, &w.project, name, &remote("https://example.org/u.git"));
    invalid(add(".local"), ".local");
    invalid(add("app.worktrees"), ".worktrees");
    for bad in ["", ".", "..", "a/b"] {
        invalid(add(bad), "plain directory name");
    }
    let app = add("app").unwrap();
    invalid(add("app"), "already has");
    // A removed repository keeps its name: the places follow from it.
    projects::remove_repository(w.n.b, &w.user, &app, no_line).unwrap();
    invalid(add("app"), "already has");
    // The same name in another project is free.
    assert!(projects::add_repository(w.n.b, &w.user, &w.other, "app", &remote("https://example.org/u.git")).is_ok());
}

#[test]
fn w3_a_local_path_is_absolute_and_on_a_registered_machine() {
    let w = world();
    let add = |s: Source| projects::add_repository(w.n.b, &w.user, &w.project, "lib", &s);
    invalid(add(Source::Local { path: "/src/lib".into(), machine: mid(B) }), "not registered");
    projects::add_machine(w.n.b, &w.user, &mid(B), "b").unwrap();
    invalid(add(Source::Local { path: "src/lib".into(), machine: mid(B) }), "absolute");
    invalid(add(remote(" ")), "URL");
    workriver::agents::remove_machine(w.n.b, &w.user, &w.n.me, &mid(B)).unwrap();
    invalid(add(Source::Local { path: "/src/lib".into(), machine: mid(B) }), "not registered");
}

#[test]
fn w3_a_source_is_edited_and_a_repository_removed_only_with_no_open_line_in_it() {
    let w = world();
    let app = projects::add_repository(w.n.b, &w.user, &w.project, "app", &remote("https://example.org/old.git")).unwrap();
    let open = |_: &<workriver::store::Sqlite as workriver_unit::Backend>::View<'_>, r: &RepositoryId| Ok::<_, Fault>(r == &app);
    invalid(projects::edit_repository(w.n.b, &w.user, &app, &remote("https://example.org/new.git"), open, |_, _| Ok(())), "open");
    invalid(projects::remove_repository(w.n.b, &w.user, &app, open), "open");
    for p in w.others() {
        not_allowed(projects::edit_repository(w.n.b, &p, &app, &remote("https://example.org/new.git"), no_line, |_, _| Ok(())));
        not_allowed(projects::remove_repository(w.n.b, &p, &app, no_line));
    }
    projects::edit_repository(w.n.b, &w.user, &app, &remote("https://example.org/new.git"), no_line, |_, _| Ok(())).unwrap();
    let r = &rd::repositories(&w.n, &w.user, &w.project).unwrap()[0];
    assert_eq!((r.name.as_str(), &r.source), ("app", &remote("https://example.org/new.git")));
    projects::remove_repository(w.n.b, &w.user, &app, no_line).unwrap();
    invalid(projects::edit_repository(w.n.b, &w.user, &app, &remote("https://example.org/newer.git"), no_line, |_, _| Ok(())), "removed");
    invalid(projects::remove_repository(w.n.b, &w.user, &app, no_line), "removed");
}

#[test]
fn r2a_repositories_are_read_within_the_project() {
    let w = world();
    projects::add_repository(w.n.b, &w.user, &w.project, "app", &remote("https://example.org/u.git")).unwrap();
    for p in [&w.user, &w.manager, &w.teamlead, &w.worker] {
        assert_eq!(rd::repositories(&w.n, p, &w.project).unwrap().len(), 1, "{:?}", w.n.bind(p));
    }
    // Outside its scope; a blind worker; the services.
    for p in [&w.other_manager, &w.other_worker, &w.blind, &Caller::workriver()] {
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
    assert_eq!(projects::places(&pdir, &remote, &mid(A)), Some(Places { base: pdir.join("app"), worktrees: pdir.join("app.worktrees") }));
    let local = r(Source::Local { path: "/src/app".into(), machine: mid(B) });
    assert_eq!(projects::places(&pdir, &local, &mid(B)), Some(Places { base: "/src/app".into(), worktrees: pdir.join("app.worktrees") }));
    // A local path of another machine cannot be used here.
    assert_eq!(projects::places(&pdir, &local, &mid(A)), None);
    assert_eq!(projects::local_dir(data, &project), pdir.join(".local"));
    assert_eq!(projects::manager_dir(data, &project), data.join("projects").join(project.as_str()));
}

#[test]
fn w7_machines_are_registered_and_removed_and_an_id_is_never_used_again() {
    let w = world();
    for p in w.others() {
        not_allowed(projects::add_machine(w.n.b, &p, &mid(B), "b"));
    }
    projects::add_machine(w.n.b, &w.user, &mid(B), "b").unwrap();
    invalid(projects::add_machine(w.n.b, &w.user, &mid(B), "b"), "registered already");
    invalid(projects::add_machine(w.n.b, &w.user, &mid(C), ""), "name");
    for p in w.others() {
        not_allowed(workriver::agents::remove_machine(w.n.b, &p, &w.n.me, &mid(B)));
    }
    workriver::agents::remove_machine(w.n.b, &w.user, &w.n.me, &mid(B)).unwrap();
    invalid(workriver::agents::remove_machine(w.n.b, &w.user, &w.n.me, &mid(B)), "removed");
    // services.md 6.5: a machine joined again is a new machine, with a new id.
    invalid(projects::add_machine(w.n.b, &w.user, &mid(B), "b again"), "registered already");
    let m = rd::machines(&w.n, &w.user).unwrap();
    assert_eq!(m.iter().map(|m| (m.name.as_str(), m.state)).collect::<Vec<_>>(), vec![("b", MachineState::Removed)]);
}

/// services.md 10: this machine's own row cannot be removed, whoever asks and whatever the
/// page shows.
#[test]
fn w7_this_machine_s_own_row_is_not_removed() {
    let w = world();
    let me = w.n.me.clone();
    projects::add_machine(w.n.b, &w.user, &me, "here").unwrap();
    let e = workriver::agents::remove_machine(w.n.b, &w.user, &me, &me).unwrap_err();
    assert_eq!(e.code(), "projects.machine_here", "{e:?}");
    assert_eq!(rd::machines(&w.n, &w.user).unwrap().iter().find(|m| m.id == me).map(|m| m.state), Some(MachineState::Active));
}

/// The machines' list reads every machine's expired sign-ins in one statement, as many for
/// three machines as for one, and gives each machine its own; an agent's list has none.
#[test]
fn r3_the_machines_sign_ins_are_read_once_and_are_the_user_s() {
    const D: &str = "0193a000-0000-7000-8000-00000000000d";
    let w = world();
    let signed_out = |machine: &workriver::ids::MachineId, since: &str| {
        let a = w.n.put_agent(Role::Worker, &w.project, Some(&w.intent), machine, &model("codex"));
        w.n.raw().execute("UPDATE agent SET unusable_reason = 'sign_in', unusable_since = ?1 WHERE id = ?2", workriver::store::rusqlite::params![since, a.id.as_str()]).unwrap();
    };
    let list = |c: &Calling| w.n.b.read(|v| workriver::views::machines(w.n.b, v, c)).unwrap();
    let agent_reads = || w.n.b.read(|v| Ok::<_, Error>(statements_holding(v, "FROM agent ", || drop(workriver::views::machines(w.n.b, v, &w.user).unwrap())))).unwrap();
    projects::add_machine(w.n.b, &w.user, &mid(B), "b").unwrap();
    signed_out(&mid(B), "2026-01-02T00:00:00Z");
    let one = agent_reads();
    projects::add_machine(w.n.b, &w.user, &mid(C), "c").unwrap();
    projects::add_machine(w.n.b, &w.user, &mid(D), "d").unwrap();
    signed_out(&mid(C), "2026-01-01T00:00:00Z");
    signed_out(&mid(C), "2026-01-03T00:00:00Z");
    assert_eq!((one, agent_reads()), (1, 1), "one read of the agents, whatever the machines");
    let by: Vec<_> = list(&w.user).into_iter().map(|m| (m.machine.id.as_str().to_string(), m.sign_in.unwrap().iter().map(|r| (r.harness.clone(), r.agents)).collect::<Vec<_>>())).collect();
    assert_eq!(by, vec![(mid(B).as_str().into(), vec![("codex".into(), 1)]), (mid(C).as_str().into(), vec![("codex".into(), 2)]), (mid(D).as_str().into(), vec![])]);
    for p in [&w.manager, &w.teamlead, &w.worker, &w.other_worker] {
        assert!(list(p).iter().all(|m| m.sign_in.is_none()), "an agent's list carries no sign-in");
    }
}

#[test]
fn r3_machines_are_read_by_the_user_and_agents_but_not_a_blind_worker() {
    let w = world();
    projects::add_machine(w.n.b, &w.user, &mid(B), "b").unwrap();
    for p in [&w.user, &w.manager, &w.teamlead, &w.worker, &w.other_worker] {
        assert_eq!(rd::machines(&w.n, p).unwrap().len(), 1);
    }
    for p in [&w.blind, &Caller::workriver()] {
        not_allowed(rd::machines(&w.n, p));
    }
}

#[test]
fn w18_to_dos_are_the_user_s_and_the_project_s_manager_s() {
    let w = world();
    let mine = add_todo(&w, &w.manager, "note the open merge").unwrap();
    let theirs = add_todo(&w, &w.user, "ask about it").unwrap();
    not_allowed(add_todo(&w, &w.other_manager, "x"));
    for p in [&w.teamlead, &w.worker, &w.blind, &w.other_worker] {
        not_allowed(add_todo(&w, p, "x"));
        not_allowed(projects::edit_todo(w.n.b, p, &mine, &TodoEdit { title: Some("y".into()), ..TodoEdit::default() }));
        not_allowed(projects::rank_todo(w.n.b, p, &mine, 9));
        not_allowed(projects::archive_todo(w.n.b, p, &mine));
        not_allowed(projects::start_todo(w.n.b, p, &mine, &w.n.work(&w.here)));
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
    not_allowed(projects::archive_todo(w.n.b, &w.other_manager, &theirs));
    not_allowed(projects::start_todo(w.n.b, &w.other_manager, &theirs, &w.n.work(&w.here)));
    not_allowed(rd::todos(&w.n, &w.other_manager, &w.project));
    // Restore is W18 too: the other principals are refused it.
    projects::archive_todo(w.n.b, &w.user, &theirs).unwrap();
    for p in [&w.other_manager, &w.teamlead, &w.worker, &w.blind] {
        not_allowed(projects::restore_todo(w.n.b, p, &theirs));
    }
}

#[test]
fn w18_needs_the_to_do_in_its_state_and_the_project_open() {
    let w = world();
    let t = add_todo(&w, &w.user, "a").unwrap();
    invalid(projects::restore_todo(w.n.b, &w.user, &t), "is open, not archived");
    projects::archive_todo(w.n.b, &w.user, &t).unwrap();
    for r in [
        projects::edit_todo(w.n.b, &w.user, &t, &TodoEdit { text: Some("x".into()), ..TodoEdit::default() }),
        projects::rank_todo(w.n.b, &w.user, &t, 3),
        projects::archive_todo(w.n.b, &w.user, &t),
        projects::start_todo(w.n.b, &w.user, &t, &w.n.work(&w.here)).map(|_| ()),
    ] {
        invalid(r, "is archived, not open");
    }
    projects::restore_todo(w.n.b, &w.user, &t).unwrap();
    projects::archive_project(w.n.b, &w.user, &w.project).unwrap();
    invalid(add_todo(&w, &w.user, "b"), "is not open");
    invalid(projects::start_todo(w.n.b, &w.user, &t, &w.n.work(&w.here)), "is not open");
    invalid(projects::archive_todo(w.n.b, &w.user, &t), "is not open");
}

#[test]
fn a_todo_is_added_edited_ranked() {
    let w = world();
    let a = projects::add_todo(w.n.b, &w.user, &w.project, &NewTodo { title: "a".into(), text: "why a".into(), size: Some(Size::S) }).unwrap();
    let b = add_todo(&w, &w.manager, "b").unwrap();
    let c = add_todo(&w, &w.manager, "c").unwrap();
    let ta = todo(&w, &a);
    assert_eq!((ta.title.as_str(), ta.text.as_str(), ta.size, ta.state, ta.intent.clone(), &ta.added_by), ("a", "why a", Some(Size::S), TodoState::Open, None, &AddedBy::Human));
    // Each new one goes at the end of the order.
    let order = |w: &World| rd::todos(&w.n, &w.user, &w.project).unwrap().into_iter().map(|t| t.title).collect::<Vec<_>>();
    assert_eq!(order(&w), ["a", "b", "c"]);
    assert!(todo(&w, &a).rank < todo(&w, &b).rank && todo(&w, &b).rank < todo(&w, &c).rank);
    // An edit writes what it names and keeps the rest; a null size takes the size away.
    projects::edit_todo(w.n.b, &w.manager, &a, &TodoEdit { title: Some("a2".into()), ..TodoEdit::default() }).unwrap();
    let t = todo(&w, &a);
    assert_eq!((t.title.as_str(), t.text.as_str(), t.size), ("a2", "why a", Some(Size::S)));
    projects::edit_todo(w.n.b, &w.user, &a, &TodoEdit { text: Some("now".into()), size: Some(Some(Size::L)), ..TodoEdit::default() }).unwrap();
    assert_eq!((todo(&w, &a).text.as_str(), todo(&w, &a).size), ("now", Some(Size::L)));
    projects::edit_todo(w.n.b, &w.user, &a, &TodoEdit { size: Some(None), ..TodoEdit::default() }).unwrap();
    assert_eq!(todo(&w, &a).size, None);
    invalid(projects::edit_todo(w.n.b, &w.user, &a, &TodoEdit { title: Some("".into()), ..TodoEdit::default() }), "empty");
    // A rank moves it.
    projects::rank_todo(w.n.b, &w.manager, &c, todo(&w, &a).rank - 1).unwrap();
    assert_eq!(order(&w), ["c", "a2", "b"]);
}

#[test]
fn archive_and_restore_to_the_end() {
    let w = world();
    let ids: Vec<TodoId> = ["a", "b", "c"].iter().map(|t| add_todo(&w, &w.user, t).unwrap()).collect();
    projects::archive_todo(w.n.b, &w.manager, &ids[0]).unwrap();
    // Archived, it is kept, out of the open list and in the archived one.
    let t = todo(&w, &ids[0]);
    assert_eq!((t.state, t.title.as_str()), (TodoState::Archived, "a"));
    let titles = |t: Vec<Todo>| t.into_iter().map(|t| t.title).collect::<Vec<_>>();
    assert_eq!(titles(rd::todos(&w.n, &w.user, &w.project).unwrap()), ["b", "c"]);
    assert_eq!(titles(rd::archived(&w.n, &w.user, &w.project).unwrap()), ["a"]);
    let count = w.n.b.read(|v| projects::open_todos(w.n.b, v, &w.user, &w.project)).unwrap().archived;
    assert_eq!(count, 1);
    // Restored, it is open again at the end of the order, where it was first no more.
    projects::restore_todo(w.n.b, &w.user, &ids[0]).unwrap();
    assert_eq!(titles(rd::todos(&w.n, &w.user, &w.project).unwrap()), ["b", "c", "a"]);
    assert!(rd::archived(&w.n, &w.user, &w.project).unwrap().is_empty());
    assert_eq!(todo(&w, &ids[0]).state, TodoState::Open);
    // The end of the order: after the last open one, even when the last was archived.
    projects::archive_todo(w.n.b, &w.user, &ids[2]).unwrap();
    projects::archive_todo(w.n.b, &w.user, &ids[1]).unwrap();
    projects::restore_todo(w.n.b, &w.user, &ids[2]).unwrap();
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
        match projects::rank_todo(w.n.b, &w.user, &a, rank) {
            Err(Error::Invalid(why)) => assert_eq!(why.code(), "rank.out_of_range", "{rank}: {why:?}"),
            other => panic!("{rank}: {other:?} is not refused as out of range"),
        }
    }
    assert_eq!(todo(&w, &a).rank, 1, "a refused rank writes nothing");
    projects::rank_todo(w.n.b, &w.user, &a, -MOST_RANK).unwrap();
    projects::rank_todo(w.n.b, &w.user, &a, MOST_RANK).unwrap();
    projects::archive_todo(w.n.b, &w.user, &b).unwrap();
    let c = add_todo(&w, &w.user, "c").unwrap();
    projects::restore_todo(w.n.b, &w.user, &b).unwrap();
    let order = rd::todos(&w.n, &w.user, &w.project).unwrap().into_iter().map(|t| t.title).collect::<Vec<_>>();
    assert_eq!(order, ["a", "c", "b"]);
    assert_eq!((todo(&w, &c).rank, todo(&w, &b).rank), (MOST_RANK + 1, MOST_RANK + 2));
}

#[test]
fn a_started_todo_is_never_written_again() {
    let w = world();
    let t = projects::add_todo(w.n.b, &w.manager, &w.project, &NewTodo { title: "share notes".into(), text: "a link to a note".into(), size: Some(Size::M) }).unwrap();
    let started = projects::start_todo(w.n.b, &w.manager, &t, &w.n.work(&w.here)).unwrap();
    let before = todo(&w, &t);
    assert_eq!((before.state, before.intent.as_ref()), (TodoState::Started, Some(&started.intent)));
    // permissions.md section 8: `todo start` twice on one to-do is one intent; the second is
    // refused, and so is every other write of it.
    let w2 = w.n.work(&w.here);
    for r in [
        projects::start_todo(w.n.b, &w.user, &t, &w2).map(|_| ()),
        projects::edit_todo(w.n.b, &w.user, &t, &TodoEdit { title: Some("x".into()), ..TodoEdit::default() }),
        projects::rank_todo(w.n.b, &w.user, &t, 1),
        projects::archive_todo(w.n.b, &w.user, &t),
        projects::restore_todo(w.n.b, &w.user, &t),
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
fn start_is_one_unit() {
    let w = world();
    let t = projects::add_todo(w.n.b, &w.user, &w.project, &NewTodo { title: "share notes".into(), text: "a link to a note".into(), size: Some(Size::L) }).unwrap();
    let started = projects::start_todo(w.n.b, &w.user, &t, &w.n.work(&w.here)).unwrap();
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
    assert_eq!(text, format!("<@human> started the to-do as intent {}.", started.intent));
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
    let before = todo(&w, &t);
    invalid(projects::start_todo(w.n.b, &w.user, &t, &NoCard(w.n.work(&w.here))), "the card is refused");
    assert_eq!(todo(&w, &t), before, "no to-do started");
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
fn every_change_reaches_the_watchers_after_commit() {
    let w = world();
    let notices = w.n.project_notices();
    projects::add_machine(w.n.b, &w.user, &mid(B), "b").unwrap();
    projects::add_repository(w.n.b, &w.user, &w.project, "app", &remote("https://example.org/u.git")).unwrap();
    add_todo(&w, &w.user, "t").unwrap();
    projects::edit_project(w.n.b, &w.user, &w.project, &ProjectEdit { title: Some("t".into()), ..ProjectEdit::default() }).unwrap();
    let _ = add_todo(&w, &w.teamlead, "refused");
    // One for each committed change; the refused one commits nothing.
    assert_eq!(notices.take(), 4);
}

// --- review round 1 ---

#[test]
fn w3_names_are_unique_and_reserved_without_regard_to_case() {
    let w = world();
    let add = |name: &str| projects::add_repository(w.n.b, &w.user, &w.project, name, &remote("https://example.org/r.git"));
    add("Client").unwrap();
    invalid(add("client"), "already has");
    invalid(add(".LOCAL"), ".local");
    invalid(add("app.WorkTrees"), ".worktrees");
}

#[test]
fn w3_a_machine_local_path_is_not_a_remote_source() {
    let w = world();
    for url in ["/src/client", "./client", "../client", "~/client", "file:///src/client", "src/client"] {
        invalid(projects::add_repository(w.n.b, &w.user, &w.project, "client", &remote(url)), "local path");
    }
    for url in ["https://example.org/a.git", "ssh://git@example.org/a.git", "git@example.org:a/b.git"] {
        let name = format!("r{}", url.len());
        assert!(projects::add_repository(w.n.b, &w.user, &w.project, &name, &remote(url)).is_ok(), "{url}");
    }
}

#[test]
fn a_stored_repository_name_or_path_that_breaks_the_rules_is_broken_storage() {
    for (name, kind, source, machine) in [("a/b", "remote", "https://example.org/a.git", None), ("app", "local", "src/manual", Some(B))] {
        let w = world();
        node::store::repository(&w.n.raw(), RepositoryId::new().as_str(), w.project.as_str(), name, kind, source, machine);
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
    projects::add_repository(w.n.b, &w.user, &w.project, "app", &remote("https://example.org/app.git")).unwrap();
    add_todo(&w, &w.manager, "one").unwrap();
    let (project, repositories, todos) = w
        .n
        .b
        .read(|v| Ok::<_, Error>((projects::show_project(w.n.b, v, &w.manager, &w.project)?, projects::repositories(w.n.b, v, &w.manager, &w.project)?, projects::open_todos(w.n.b, v, &w.manager, &w.project)?)))
        .unwrap();
    assert_eq!((project.title.as_str(), repositories.len(), todos.items.len()), ("one", 1, 1));
}

#[test]
fn r21_open_to_dos_come_in_rank_order_and_archived_ones_newest_first() {
    let w = world();
    let ids: Vec<TodoId> = (0..5).map(|i| add_todo(&w, &w.manager, &format!("t{i}")).unwrap()).collect();
    projects::archive_todo(w.n.b, &w.manager, &ids[0]).unwrap();
    projects::archive_todo(w.n.b, &w.manager, &ids[3]).unwrap();
    let titles = |t: Vec<Todo>| t.into_iter().map(|t| t.title).collect::<Vec<_>>();
    assert_eq!(titles(rd::todos(&w.n, &w.manager, &w.project).unwrap()), ["t1", "t2", "t4"]);
    assert_eq!(titles(rd::archived(&w.n, &w.manager, &w.project).unwrap()), ["t3", "t0"], "newest first");
    let open = w.n.b.read(|v| projects::open_todos(w.n.b, v, &w.manager, &w.project)).unwrap();
    assert_eq!((open.items.len(), open.archived), (3, 2));
    not_allowed(w.n.b.read(|v| projects::open_todos(w.n.b, v, &w.other_manager, &w.project)));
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
    let add = |name: &str| projects::add_repository(w.n.b, &w.user, &w.project, name, &remote("https://example.org/a.git"));
    // 245 bytes and `.worktrees` make 255, the longest file name.
    assert!(add(&"a".repeat(245)).is_ok());
    invalid(add(&"b".repeat(246)), "too long");
}

#[test]
fn r3_machines_are_listed_by_name_not_by_when_they_were_registered() {
    let w = world();
    projects::add_machine(w.n.b, &w.user, &mid(C), "c").unwrap();
    projects::add_machine(w.n.b, &w.user, &mid(B), "b").unwrap();
    let names: Vec<String> = rd::machines(&w.n, &w.user).unwrap().into_iter().map(|m| m.name).collect();
    assert_eq!(names, ["b", "c"]);
}


// --- a role's row, made with its project (data.md 6.1) ---

/// data.md 6.1: a start is one fact, read whole or not at all; a row has none only at
/// generation 0, and a manager's row always names its machine. A row that says otherwise is
/// a broken store, never read as a role half started.
#[test]
fn an_agents_start_reads_whole_or_not_at_all() {
    let n = Node::new(A);
    let p = projects::add_project(n.b, &n.here(), &n.user_caller(), &workriver::agents::RoleRows(n.b), &new_project("one")).unwrap();
    let m = n.b.read(|v| workriver::agents::role(n.b, v, &p, None)).unwrap().expect("the manager's row").id;
    let read = || n.b.read(|v| workriver::agents::agent(n.b, v, &m)).map(|a| a.expect("the row"));
    let set = |sql: &str| n.raw().execute(sql, [m.as_str()]).unwrap();
    set("UPDATE agent SET harness = 'claude' WHERE id = ?1");
    assert!(read().unwrap_err().to_string().contains("a start with some of its columns"));
    set("UPDATE agent SET dir = '/x', started_by = 'workriver' WHERE id = ?1");
    assert!(read().unwrap_err().to_string().contains("a start that does not match its generation"));
    set("UPDATE agent SET generation = 1 WHERE id = ?1");
    let start = read().unwrap().start.expect("a start, whole");
    assert_eq!((start.harness.as_str(), start.model, start.dir.as_str()), ("claude", None, "/x"));
    set("UPDATE agent SET machine_id = NULL WHERE id = ?1");
    assert!(read().unwrap_err().to_string().contains("a machine its role does not have"));
}

/// data.md 6.1: a role and what it serves are one fact: a manager its project alone, a
/// teamlead and a worker an intent. A row that pairs them otherwise is a broken store, never
/// read as a role its callers would pass over. Red: both rows read.
#[test]
fn an_agents_role_reads_with_its_scope_or_not_at_all() {
    let n = Node::new(A);
    let p = projects::add_project(n.b, &n.here(), &n.user_caller(), &workriver::agents::RoleRows(n.b), &new_project("one")).unwrap();
    let m = n.b.read(|v| workriver::agents::role(n.b, v, &p, None)).unwrap().expect("the manager's row").id;
    let read = |a: &workriver::ids::AgentId| n.b.read(|v| workriver::agents::agent(n.b, v, a)).map(|a| a.expect("the row"));
    let i = IntentId::new();
    n.raw().execute("UPDATE agent SET intent_id = ?1 WHERE id = ?2", [i.as_str(), m.as_str()]).unwrap();
    assert!(read(&m).unwrap_err().to_string().contains("a role with another's scope"), "a manager with an intent");
    n.raw().execute("UPDATE agent SET intent_id = NULL, role = 'teamlead', machine_id = NULL, generation = 0 WHERE id = ?1", [m.as_str()]).unwrap();
    assert!(read(&m).unwrap_err().to_string().contains("a role with another's scope"), "a teamlead without one");
    n.raw().execute("UPDATE agent SET intent_id = ?1 WHERE id = ?2", [i.as_str(), m.as_str()]).unwrap();
    assert_eq!(read(&m).unwrap().intent(), Some(&i), "a teamlead of its intent");
}

/// W1 makes the project's manager's row in its unit: `closed` at start 0, on the project's
/// machine, with no harness, directory or starter; a row that cannot be written fails the
/// project with it. A second manager's row of a project is refused by the store (its unique
/// index), and so is a second teamlead's of an intent.
#[test]
fn a_project_is_made_with_its_managers_row_and_one_only() {
    let n = Node::new(A);
    let here = n.here();
    let user = n.user_caller();
    let projects_now = || n.raw().query_row("SELECT COUNT(*) FROM project", [], |r| r.get::<_, i64>(0)).unwrap();
    n.raw().execute_batch("CREATE TRIGGER no_manager BEFORE INSERT ON agent WHEN NEW.role = 'manager' BEGIN SELECT RAISE(ABORT, 'no manager row here'); END;").unwrap();
    let e = projects::add_project(n.b, &here, &user, &workriver::agents::RoleRows(n.b), &new_project("one")).unwrap_err();
    assert!(e.to_string().contains("no manager row here"), "{e}");
    assert_eq!(projects_now(), 0, "no project without its manager's row");
    n.raw().execute_batch("DROP TRIGGER no_manager;").unwrap();
    let p = projects::add_project(n.b, &here, &user, &workriver::agents::RoleRows(n.b), &new_project("one")).unwrap();
    let m = n.b.read(|v| workriver::agents::role(n.b, v, &p, None)).unwrap().expect("the manager's row");
    assert_eq!(
        (m.role(), m.state, m.generation, m.machine.as_ref(), m.start.clone()),
        (Role::Manager, workriver::agents::AgentState::Closed, 0, Some(&n.me), None)
    );
    let second = workriver::agents::Agent { id: workriver::ids::AgentId::new(), ..m.clone() };
    assert!(n.b.write(|u| workriver::agents::dev::put_agent(n.b, u, &second)).is_err(), "a second manager of the project");
    let intent = IntentId::new();
    let lead = workriver::agents::Agent { id: workriver::ids::AgentId::new(), scope: workriver::agents::RoleScope::Teamlead(intent.clone()), machine: None, ..m };
    n.b.write(|u| workriver::agents::dev::put_agent(n.b, u, &lead)).unwrap();
    let again = workriver::agents::Agent { id: workriver::ids::AgentId::new(), ..lead };
    assert!(n.b.write(|u| workriver::agents::dev::put_agent(n.b, u, &again)).is_err(), "a second teamlead of the intent");
}
