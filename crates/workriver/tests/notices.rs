//! A7, notices that say where (docs/design/next/page.md 21.2 item 2, 21.7; code.md 4.5,
//! "Notices that say where"): each owner's notice names the places its changed records are
//! in, a project, an intent of it, a thread or an agent in it, or everywhere, over the real
//! SQLite backend, the records made through the owners' own functions. What the store
//! gathers (a moved row, a removed one, an applied packet, the bound) is tested in
//! workriver-store's `places` tests; the joining of notices on the stream in `http::changes`.

mod node;

use std::sync::{Arc, Mutex};

use node::deliver::Keeper;
use node::world::*;
use node::*;
use workriver::access::Role;
use workriver::ids::{IntentId, ProjectId};
use workriver::merges::Way;
use workriver::projects;
use workriver::work::{Kind, WorkChanged};
use workriver_chat::{Recipient, Who};
use workriver_store::Replace;
use workriver_unit::{Place, Where, Within};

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

/// The places of `notices`, joined.
fn joined<N>(notices: &[N], places: impl Fn(&N) -> &Where) -> Where {
    let mut w = Where::default();
    notices.iter().for_each(|n| w.join(places(n).clone()));
    w
}

fn at(places: &[Place]) -> Where {
    Where::At(places.iter().cloned().collect())
}

fn in_intent(project: &ProjectId, intent: &IntentId) -> Place {
    Place::intent(project.clone(), Some(intent.clone()))
}

fn work_of(w: &World) -> Arc<Mutex<Vec<WorkChanged>>> {
    heard(|f| workriver::work::watch(w.n.b, f))
}

#[test]
fn a_new_intent_names_its_project() {
    let w = World::new();
    let notices = work_of(&w);
    w.intent("first");
    let got = take(&notices);
    assert!(!got.is_empty() && got.iter().all(|n| n.intents), "{got:?}");
    // The intent's place is its project: a project with no intent reads when its first is made.
    assert_eq!(joined(&got, |n| &n.places), at(&[Place::project(w.project.clone())]));
}

#[test]
fn a_task_change_names_its_intent() {
    let w = World::new();
    let (one, two) = (w.team("one"), w.team("two"));
    let (x, xc) = w.worker(&one, &model("codex", None));
    let notices = work_of(&w);
    let task = w.task(&one, Kind::Implement, None);
    w.work().assign(&one.tl, &task, &x.id).unwrap();
    w.work().start_task(&xc, &task).unwrap();
    let got = take(&notices);
    assert!(got.len() >= 3 && got.iter().all(|n| n.tasks), "{got:?}");
    for n in &got {
        assert_eq!(n.places, at(&[in_intent(&w.project, &one.intent)]), "{n:?}");
    }
    // A task's change in another intent names that intent, not the first.
    w.task(&two, Kind::Research, None);
    assert_eq!(joined(&take(&notices), |n| &n.places), at(&[in_intent(&w.project, &two.intent)]));
}

#[test]
fn a_message_names_its_conversation() {
    let k = Keeper::new();
    let crew = k.crew();
    let (project, intent) = (k.w.project.clone(), crew.team.intent.clone());
    let notices = heard(|f| workriver_chat::watch(k.w.n.b, f));
    let lead = Who::Agent { id: crew.team.lead.id.clone(), role: Role::Teamlead };
    let root = k.post(&crew, lead.clone(), Recipient::Agent(crew.x.id.clone()), "in the channel");
    let got = take(&notices);
    assert!(got.iter().any(|n| n.messages), "{got:?}");
    assert_eq!(joined(&got, |n| &n.places), at(&[in_intent(&project, &intent)]));
    // A reply is in its thread, inside the intent: the channel's view, which shows the root's
    // replies, contains it.
    k.post_at(&intent, Some(&root), None, lead, Recipient::Agent(crew.x.id.clone()), "in the thread");
    let got = take(&notices);
    assert_eq!(joined(&got, |n| &n.places), at(&[in_intent(&project, &intent).with(Within::Conversation(root))]));
}

#[test]
fn evidence_and_a_merge_result_name_their_intent_or_everywhere() {
    let w = World::new();
    let t = w.team("one");
    let (x, xc) = w.worker(&t, &model("codex", None));
    let task = w.task(&t, Kind::Implement, None);
    w.work().assign(&t.tl, &task, &x.id).unwrap();
    w.work().start_task(&xc, &task).unwrap();
    // Evidence names its task: `work`'s lookup reads the task's intent and its project.
    let work = work_of(&w);
    w.work().add_evidence(&xc, &task, "cargo test", "12 passed").unwrap();
    let got = take(&work);
    assert!(got.iter().all(|n| n.tasks) && !got.is_empty(), "{got:?}");
    assert_eq!(joined(&got, |n| &n.places), at(&[in_intent(&w.project, &t.intent)]));
    // A merge result names its request, whose intent's project only `work` holds: everywhere.
    // The queue's row is in its project.
    let line = w.line(&t, Some(&w.remote));
    w.work().close_line(&t.tl, &line, "the line's handoff").unwrap();
    let merges = heard(|f| workriver::merges::watch(w.n.b, f));
    let id = w.merges().request(&t.tl, &line, "feat/x", "aaa111").unwrap();
    let requested = take(&merges);
    assert!(requested.iter().all(|n| n.requests && n.places == Where::Everywhere) && !requested.is_empty(), "{requested:?}");
    w.merges().queue(&w.mc, &id).unwrap();
    let queued = take(&merges);
    assert!(queued.iter().all(|n| n.merges && !n.requests) && !queued.is_empty(), "{queued:?}");
    assert_eq!(joined(&queued, |n| &n.places), at(&[Place::project(w.project.clone())]));
    w.merges().turn(&w.mc, &id).unwrap();
    take(&merges);
    w.merges().done(&t.tl, &id, "bbb222", Way::MergeCommit).unwrap();
    let done = take(&merges);
    assert!(done.iter().any(|n| n.results), "{done:?}");
    assert_eq!(joined(&done, |n| &n.places), Where::Everywhere);
}

#[test]
fn an_agent_names_itself_in_its_intent() {
    let w = World::new();
    let t = w.team("one");
    let notices = heard(|f| workriver::agents::watch(w.n.b, f));
    let (x, _) = w.worker(&t, &model("codex", None));
    let got = take(&notices);
    assert!(got.iter().any(|n| n.agents), "{got:?}");
    assert_eq!(joined(&got, |n| &n.places), at(&[in_intent(&w.project, &t.intent).with(Within::Agent(x.id))]));
}

#[test]
fn a_whole_content_says_everywhere() {
    let w = World::new();
    let t = w.team("one");
    w.task(&t, Kind::Implement, None);
    let other = Node::new(B);
    let work = heard(|f| workriver::work::watch(other.b, f));
    let chat = heard(|f| workriver_chat::watch(other.b, f));
    let whole = w.n.b.read_handle().build_whole(w.n.b.machine()).unwrap();
    other.b.apply_whole(&whole, Replace::Ordinary).unwrap();
    let got = take(&work);
    assert!(!got.is_empty() && got.iter().all(|n| n.places == Where::Everywhere), "{got:?}");
    let got = take(&chat);
    assert!(!got.is_empty() && got.iter().all(|n| n.places == Where::Everywhere), "{got:?}");
}

/// An applied packet gives the owner the notice its write did; but a record that arrives may
/// already be shown here by its id, as one that is not here: everywhere.
#[test]
fn applied_packets_give_the_owners_the_notices_the_writes_did() {
    let w = World::new();
    let other = Node::new(B);
    let mine = work_of(&w);
    let t = w.team("one");
    let task = w.task(&t, Kind::Implement, None);
    let theirs = heard(|f| workriver::work::watch(other.b, f));
    let carry = || {
        let r = w.n.b.read_handle();
        for stream in [workriver_store::Stream::PROJECT, w.n.b.machine().clone()] {
            let after = other.b.read_handle().progress(&stream).unwrap().map_or(0, |p| p.mark.seq);
            for p in r.packets_after(&stream, after).unwrap().unwrap() {
                other.b.apply(&p).unwrap();
            }
        }
    };
    carry();
    assert_eq!(joined(&take(&theirs), |n| &n.places), Where::Everywhere);
    take(&mine);
    w.work().edit_task(&t.tl, &task, &workriver::work::TaskEdit { title: None, text: Some("more".into()) }).unwrap();
    let written = joined(&take(&mine), |n| &n.places);
    carry();
    assert_eq!(joined(&take(&theirs), |n| &n.places), written);
    assert_eq!(written, at(&[in_intent(&w.project, &t.intent)]));
}

#[test]
fn a_local_table_says_everywhere() {
    let w = World::new();
    let notices = heard(|f| projects::ProjectsStore::watch(w.n.b, f));
    projects::set_route(w.n.b, &w.here, &w.user, &mid(B), "me@b").unwrap();
    let got = take(&notices);
    assert!(got.iter().any(|n| n.routes), "{got:?}");
    assert_eq!(joined(&got, |n| &n.places), Where::Everywhere);
    // Beside it, a project's own record is in the project.
    projects::add_repository(w.n.b, &w.here, &w.user, &w.project, "more", &projects::Source::Remote { url: "https://example.org/more.git".into() }).unwrap();
    assert_eq!(joined(&take(&notices), |n| &n.places), at(&[Place::project(w.project.clone())]));
}

/// The page's rule (page.md 21.2 item 2): a view at `view` reads again when one of the
/// notice's places contains it or lies inside it.
fn tells(w: &Where, view: &Place) -> bool {
    let inside = |outer: &Place, inner: &Place| {
        outer.project == inner.project && (outer.intent.is_none() || (outer.intent == inner.intent && (outer.within.is_none() || outer.within == inner.within)))
    };
    match w {
        Where::Everywhere => true,
        Where::At(places) => places.iter().any(|p| inside(p, view) || inside(view, p)),
    }
}

/// A manager's queue spans the intents of its project: taking back a message in one intent
/// changes the place in the line of one in another, so the deliveries' notice names the
/// project, and a page showing the other intent's conversation reads again.
#[test]
fn a_queue_that_spans_intents_names_its_project() {
    use node::deliver::thing;
    use workriver_unit::Side;
    let k = Keeper::new();
    let (a, b) = (k.w.team("one"), k.w.team("two"));
    let send = |i: &IntentId, text| k.post_at(i, None, None, Who::Human, Recipient::Agent(k.w.manager.id.clone()), text);
    let first = send(&a.intent, "first");
    let second = send(&b.intent, "second");
    k.arrive(&Side::Project);
    let ahead = |d: &workriver::delivery::Delivery| d.order_no;
    assert!(ahead(&k.row(&Side::Project, &thing(&first))) <= ahead(&k.row(&Side::Project, &thing(&second))));
    let notices = heard(|f| k.d().watch(f));
    k.on(&Side::Project, |d, u| d.take_back(u, &thing(&first)));
    let got = joined(&take(&notices), |n| &n.places);
    assert_eq!(got, at(&[Place::project(k.w.project.clone())]));
    let elsewhere = in_intent(&k.w.project, &b.intent).with(Within::Conversation(second));
    assert!(tells(&got, &elsewhere), "{got:?}");
}

/// A task's title is shown as a name wherever its id is written, in any conversation of any
/// project (page.md 3.4): its change says everywhere. A change of its state, shown in its
/// intent only, still names the intent.
#[test]
fn a_title_shown_elsewhere_says_everywhere() {
    let k = Keeper::new();
    let (a, b) = (k.w.team("author"), k.w.team("reader"));
    let task = k.w.task(&a, Kind::Implement, None);
    let msg = k.post_at(&b.intent, None, None, Who::Human, Recipient::Teamlead, task.as_str());
    let notices = work_of(&k.w);
    k.w.work().edit_task(&a.tl, &task, &workriver::work::TaskEdit { title: Some("new title".into()), text: None }).unwrap();
    let got = joined(&take(&notices), |n| &n.places);
    assert_eq!(got, Where::Everywhere);
    assert!(tells(&got, &in_intent(&k.w.project, &b.intent).with(Within::Conversation(msg))));
    k.w.work().edit_task(&a.tl, &task, &workriver::work::TaskEdit { title: None, text: Some("more".into()) }).unwrap();
    assert_eq!(joined(&take(&notices), |n| &n.places), at(&[in_intent(&k.w.project, &a.intent)]));
}
