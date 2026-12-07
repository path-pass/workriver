//! Notices say the kind only (docs/design/next/services.md 4.3, U21; code.md 4.5): each
//! owner's notice names the kinds of its records a commit changed, and nothing of where, over
//! the real SQLite backend, the records made through the owners' own functions. The joining
//! of notices on the stream is tested in `http::changes`; a commit reaching the hook, an
//! apply's included, in workriver-store's `backend` tests.

mod node;

use std::sync::{Arc, Mutex};

use node::deliver::Keeper;
use node::world::*;
use node::deliver::thing;
use workriver::access::Role;
use workriver::merges::Way;
use workriver::projects::{self, ProjectsStore, Source};
use workriver::work::{Kind, WorkChanged};
use workriver_chat::{Recipient, Who};
use workriver_unit::Side;

/// Every notice `watch` gives from now on, as it comes.
fn heard<N: Send + 'static>(watch: impl FnOnce(Box<dyn Fn(N) + Send + Sync>)) -> Arc<Mutex<Vec<N>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = Arc::clone(&seen);
    watch(Box::new(move |n| s.lock().unwrap().push(n)));
    seen
}

fn take<N>(seen: &Arc<Mutex<Vec<N>>>) -> Vec<N> {
    std::mem::take(&mut *seen.lock().unwrap())
}

fn work_of(w: &World) -> Arc<Mutex<Vec<WorkChanged>>> {
    heard(|f| workriver::work::watch(w.n.b, f))
}

#[test]
fn work_names_the_kinds_it_wrote() {
    let w = World::new();
    let notices = work_of(&w);
    w.intent("first");
    let got = take(&notices);
    assert!(!got.is_empty() && got.iter().all(|n| n.intents), "{got:?}");
    let t = w.team("one");
    let (x, xc) = w.worker(&t, &model("codex", None));
    take(&notices);
    let task = w.task(&t, Kind::Implement, None);
    w.work().assign(&t.tl, &task, &x.id).unwrap();
    w.work().start_task(&xc, &task).unwrap();
    w.work().add_evidence(&xc, &task, "cargo test", "12 passed").unwrap();
    let got = take(&notices);
    assert!(got.len() >= 4 && got.iter().all(|n| n.tasks && !n.intents), "{got:?}");
}

#[test]
fn chat_names_a_message() {
    let k = Keeper::new();
    let crew = k.crew();
    let notices = heard(|f| workriver_chat::watch(k.w.n.b, f));
    let lead = Who::Agent { id: crew.team.lead.id.clone(), role: Role::Teamlead };
    k.post(&crew, lead, Recipient::Agent(crew.x.id.clone()), "in the channel");
    let got = take(&notices);
    assert!(got.iter().any(|n| n.messages), "{got:?}");
}

#[test]
fn merges_name_a_request_and_a_result() {
    let w = World::new();
    let t = w.team("one");
    let line = w.line(&t, Some(&w.remote));
    w.work().close_line(&t.tl, &line, "the line's handoff").unwrap();
    let merges = heard(|f| workriver::merges::watch(w.n.b, f));
    let id = w.merges().request(&t.tl, &line, "feat/x", "aaa111").unwrap();
    let requested = take(&merges);
    assert!(!requested.is_empty() && requested.iter().all(|n| n.requests), "{requested:?}");
    w.merges().done(&t.tl, &id, "bbb222", Way::MergeCommit).unwrap();
    let done = take(&merges);
    assert!(done.iter().any(|n| n.results), "{done:?}");
}

#[test]
fn agents_name_an_agent() {
    let w = World::new();
    let t = w.team("one");
    let notices = heard(|f| workriver::agents::watch(w.n.b, f));
    w.worker(&t, &model("codex", None));
    let got = take(&notices);
    assert!(got.iter().any(|n| n.agents), "{got:?}");
}

#[test]
fn projects_name_a_repository_and_a_machine() {
    let w = World::new();
    let notices = heard(|f| ProjectsStore::watch(w.n.b, f));
    projects::add_repository(w.n.b, &w.user, &w.project, "docs", &Source::Remote { url: "https://example.org/docs.git".into() }).unwrap();
    let got = take(&notices);
    assert!(!got.is_empty() && got.iter().all(|n| n.repositories && !n.machines), "{got:?}");
    projects::add_machine(w.n.b, &w.user, &node::mid("0193a000-0000-7000-8000-00000000000c"), "c").unwrap();
    let got = take(&notices);
    assert!(!got.is_empty() && got.iter().all(|n| n.machines && !n.repositories), "{got:?}");
}

/// The real delivery watcher: taking back a message in its queue is a notice of the
/// deliveries.
#[test]
fn deliveries_name_a_message_taken_back() {
    let k = Keeper::new();
    let t = k.w.team("one");
    let sent = k.post_at(&t.intent, None, Who::Human, Recipient::Agent(k.w.manager.id.clone()), "first");
    k.arrive(&Side::Project);
    let notices = heard(|f| k.d().watch(f));
    k.on(&Side::Project, |d, u| d.take_back(u, &thing(&sent)));
    let got = take(&notices);
    assert!(!got.is_empty() && got.iter().all(|n| n.deliveries), "{got:?}");
}
