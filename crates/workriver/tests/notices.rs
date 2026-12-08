//! An owner's notice (docs/design/next/services.md 4.3, U21; code.md 4.5): it comes after a
//! commit that changed one of the tables the owner registered, and only then, over the real
//! SQLite backend, the records made through the owners' own functions. The tables a commit
//! changed are taken from the store's own hook, the owner's from its registration. The
//! joining of notices on the stream is tested in `http::changes`; a commit reaching the hook
//! in workriver-store's `backend` tests.

mod node;

use std::sync::{Arc, Mutex};

use node::Notices;
use node::deliver::Keeper;
use node::deliver::thing;
use node::world::*;
use workriver::access::Role;
use workriver::merges::Way;
use workriver::projects::{self, ProjectsStore, Source};
use workriver::work::Kind;
use workriver_chat::{Recipient, Who};
use workriver_store::{Sqlite, Table};
use workriver_unit::Backend;

/// Counts the notices `watch` gives from now on.
fn heard(watch: impl FnOnce(Box<dyn Fn() + Send + Sync>)) -> Notices {
    let n = Notices::default();
    let s = n.clone();
    watch(Box::new(move || s.heard()));
    n
}

/// The tables of every commit from now on, as the store's hook names them.
struct Commits(Arc<Mutex<Vec<Vec<String>>>>);

impl Commits {
    fn new(b: &Sqlite) -> Commits {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s = Arc::clone(&seen);
        b.on_commit(move |tables, _| s.lock().unwrap().push(tables.iter().map(|t| t.to_string()).collect()));
        Commits(seen)
    }

    /// How many commits since the last look changed one of `registered`, and how many there were.
    fn of(&self, registered: &[Table]) -> (usize, usize) {
        let all = std::mem::take(&mut *self.0.lock().unwrap());
        let ours = all.iter().filter(|t| Table::any_changed(registered, &t.iter().map(String::as_str).collect::<Vec<_>>())).count();
        (ours, all.len())
    }
}

/// `own` writes one of the owner's tables and brings a notice for each such commit; `other`
/// writes only another owner's tables and brings none.
fn holds(notices: &Notices, commits: &Commits, registered: &[Table], own: impl FnOnce(), other: impl FnOnce()) {
    notices.take();
    commits.of(registered);
    own();
    let (ours, _) = commits.of(registered);
    assert!(ours > 0, "the owner's own write changed none of its tables");
    assert_eq!(notices.take(), ours);
    other();
    let (ours, all) = commits.of(registered);
    assert!(all > 0, "another owner's write committed nothing");
    assert_eq!((ours, notices.take()), (0, 0));
}

#[test]
fn work_is_told_of_its_tables_and_not_of_others() {
    let w = World::new();
    let t = w.team("one");
    let (x, xc) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    let commits = Commits::new(w.n.b);
    let notices = heard(|f| workriver::work::watch(w.n.b, f));
    holds(
        &notices,
        &commits,
        workriver::work::sqlite::V1,
        || {
            let _ = w.work().assign(&t.tl, &task, &x.id).unwrap();
            let _ = w.work().start_task(&xc, &task).unwrap();
            w.work().add_evidence(&xc, &task, "cargo test", "12 passed").unwrap();
        },
        || {
            projects::add_repository(w.n.b, &w.user, &w.project, "docs", &Source::Remote { url: "https://example.org/docs.git".into() }).unwrap();
        },
    );
}

#[test]
fn chat_is_told_of_a_message_and_not_of_others() {
    let k = Keeper::new();
    let crew = k.crew();
    let commits = Commits::new(k.w.n.b);
    let messages = Arc::new(Mutex::new(Vec::new()));
    let m = Arc::clone(&messages);
    let notices = heard(|f| {
        workriver_chat::watch(
            k.w.n.b,
            Box::new(move |c| {
                m.lock().unwrap().push(c.messages);
                f()
            }),
        )
    });
    let lead = Who::Agent { id: crew.team.lead.id.clone(), role: Role::Teamlead };
    holds(
        &notices,
        &commits,
        &workriver_chat::sqlite::part().versions[0].tables,
        || {
            k.post(&crew, lead.clone(), Recipient::Agent(crew.x.id.clone()), "in the channel");
        },
        || {
            projects::add_repository(k.w.n.b, &k.w.user, &k.w.project, "docs", &Source::Remote { url: "https://example.org/docs.git".into() }).unwrap();
        },
    );
    assert_eq!(*messages.lock().unwrap(), vec![true]);
}

#[test]
fn merges_are_told_of_a_request_and_a_result_and_not_of_others() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    let _ = w.work().close_line(&t.tl, &line, "the line's handoff").unwrap();
    let commits = Commits::new(w.n.b);
    let notices = heard(|f| workriver::merges::watch(w.n.b, f));
    holds(
        &notices,
        &commits,
        workriver::merges::sqlite::V1,
        || {
            let id = w.merges().request(&t.tl, &line, "feat/x", "aaa111").unwrap();
            let _ = w.merges().done(&t.tl, &id, "bbb222", Way::MergeCommit).unwrap();
        },
        || {
            projects::add_repository(w.n.b, &w.user, &w.project, "docs", &Source::Remote { url: "https://example.org/docs.git".into() }).unwrap();
        },
    );
}

#[test]
fn agents_are_told_of_an_agent_and_not_of_others() {
    let w = World::new();
    let t = w.team("one");
    let commits = Commits::new(w.n.b);
    let notices = heard(|f| workriver::agents::watch(w.n.b, f));
    holds(
        &notices,
        &commits,
        workriver::agents::sqlite::V1,
        || {
            w.worker(&t, &model("codex", None));
        },
        || {
            projects::add_repository(w.n.b, &w.user, &w.project, "docs", &Source::Remote { url: "https://example.org/docs.git".into() }).unwrap();
        },
    );
}

#[test]
fn projects_are_told_of_a_repository_and_a_machine_and_not_of_others() {
    let w = World::new();
    let t = w.team("one");
    let task = w.task(&t, Kind::Implement, None);
    let (x, _) = w.worker(&t, &model("codex", None));
    let commits = Commits::new(w.n.b);
    let notices = heard(|f| ProjectsStore::watch(w.n.b, f));
    holds(
        &notices,
        &commits,
        workriver::projects::sqlite::V1,
        || {
            projects::add_repository(w.n.b, &w.user, &w.project, "docs", &Source::Remote { url: "https://example.org/docs.git".into() }).unwrap();
            projects::add_machine(w.n.b, &w.user, &node::mid("0193a000-0000-7000-8000-00000000000c"), "c").unwrap();
        },
        || {
            let _ = w.work().assign(&t.tl, &task, &x.id).unwrap();
        },
    );
}

/// The real delivery watcher: a statement that ends a message's row is a notice of the
/// deliveries.
#[test]
fn deliveries_are_told_of_a_message_s_end_and_not_of_others() {
    let k = Keeper::new();
    let t = k.w.team("one");
    let manager = k.w.manager.id.clone();
    let sent = k.post_at(&t.intent, None, Who::Human, Recipient::Agent(manager.clone()), "first");
    let id = workriver::delivery::id_text(workriver::delivery::Kind::Message, &thing(&sent), Some(&Recipient::Agent(manager.clone()).code()));
    let end = workriver::delivery::Statement { id, state: workriver::delivery::State::Effect, reason: None, generation: Some(1), turn: Some(1) };
    let commits = Commits::new(k.w.n.b);
    let notices = heard(|f| k.d().watch(f));
    holds(
        &notices,
        &commits,
        &workriver::delivery::sqlite::part().versions[0].tables,
        || {
            k.on(|d, u| d.stated(u, &manager, &end));
        },
        || {
            projects::add_repository(k.w.n.b, &k.w.user, &k.w.project, "docs", &Source::Remote { url: "https://example.org/docs.git".into() }).unwrap();
        },
    );
}

/// What a commit changed is what SQLite reports changed: a unit whose statements match no
/// row of the owner's tables brings no notice.
#[test]
fn a_unit_that_matches_no_row_brings_no_notice() {
    let w = World::new();
    let notices = heard(|f| ProjectsStore::watch(w.n.b, f));
    w.n.b
        .write(|u| {
            u.conn().execute("UPDATE repository SET name = name WHERE id = 'none'", []).map_err(workriver_store::fault)?;
            u.conn().execute("DELETE FROM machine WHERE id = 'none'", []).map_err(workriver_store::fault)
        })
        .unwrap();
    assert_eq!(notices.take(), 0);
}

/// A command refused after it wrote is rolled back whole, and brings no notice.
#[test]
fn a_refused_command_brings_no_notice() {
    let w = World::new();
    let t = w.team("one");
    let notices = heard(|f| workriver::work::watch(w.n.b, f));
    let refused: Result<(), workriver_unit::Fault> = w.n.b.write(|u| {
        u.conn().execute("UPDATE intent SET title = 'changed' WHERE id = ?1", [t.intent.as_str()]).map_err(workriver_store::fault)?;
        Err(workriver_unit::Fault::new(workriver_unit::FaultKind::Refused, "refused after it wrote"))
    });
    assert!(refused.is_err());
    assert_eq!(notices.take(), 0);
}

/// The owners' statements are cached: the same statement run by a second command is reported
/// as the first was.
#[test]
fn the_same_command_twice_brings_two_notices() {
    let w = World::new();
    let notices = heard(|f| ProjectsStore::watch(w.n.b, f));
    for name in ["docs", "site"] {
        projects::add_repository(w.n.b, &w.user, &w.project, name, &Source::Remote { url: format!("https://example.org/{name}.git") }).unwrap();
    }
    assert_eq!(notices.take(), 2);
}
