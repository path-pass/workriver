//! `access` through its outward functions over the real SQLite backend: tokens and the
//! principal they give (runtime.md 4.1; README 9.1 item 32), chat's scope and routing
//! (chat.md sections 2 and 5), and what a blind worker sees (permissions.md R8).

mod node;

use std::sync::{Arc, Mutex};

use node::*;
use workriver::access::chat::{self, Author, PlaceFacts, Places, Recipient, Routing};
use workriver::access::{self, AccessChanged, AccessStore, AgentRow, Binding, BlindTask, Bound, End, Error, Place, Principal, Role, Sight, Standing, Thing, Who};
use workriver::ids::{AgentId, IntentId, MessageId, ProjectId, TaskId};
use workriver_unit::{Backend, Side};

fn not_authenticated<T: std::fmt::Debug>(r: Result<T, Error>, says: &str) {
    match r {
        Err(Error::NotAuthenticated(why)) => assert!(why.contains(says), "{why:?} does not say {says:?}"),
        other => panic!("{other:?} is not refused as not authenticated"),
    }
}

#[test]
fn the_user_s_standing_token_is_made_once_and_gives_the_user() {
    let n = Node::new(A);
    let first = access::standing(&n.b, &n.me, Standing::User).unwrap();
    let again = access::standing(&n.b, &n.me, Standing::User).unwrap();
    assert_eq!(first, again);
    assert_eq!(first.expose().len(), 64);
    // Never printed: its Debug shows nothing of it.
    assert!(!format!("{first:?}").contains(first.expose()));
    let peer = access::standing(&n.b, &n.me, Standing::Peer).unwrap();
    assert_ne!(peer, first);
    let c = access::authenticate(&n.b, first.expose()).unwrap();
    assert_eq!(c.bound(), &Bound::User);
    assert_eq!(access::principal(&c, Binding::User).unwrap().who(), Who::User);
    // A credential serves one purpose: the peer's token is not the user's.
    let c = access::authenticate(&n.b, peer.expose()).unwrap();
    not_authenticated(access::principal(&c, Binding::User), "peer");
}

#[test]
fn tokens_are_local_records_and_are_noticed() {
    let n = Node::new(A);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = Arc::clone(&seen);
    n.b.watch(Box::new(move |c: AccessChanged| s.lock().unwrap().push(c)));
    access::standing(&n.b, &n.me, Standing::User).unwrap();
    n.agent_token(&agent(Role::Worker, &ProjectId::new(), Some(&IntentId::new()), &n.me));
    // Not synced: no packet in any stream.
    assert_eq!(n.packets(), (0, 0));
    assert_eq!(*seen.lock().unwrap(), vec![AccessChanged { tokens: true }; 2]);
}

#[test]
fn an_unknown_or_malformed_token_is_refused() {
    let n = Node::new(A);
    not_authenticated(access::authenticate(&n.b, &"0".repeat(64)), "unknown");
    not_authenticated(access::authenticate(&n.b, "short"), "not a token");
    not_authenticated(access::authenticate(&n.b, &"G".repeat(64)), "not a token");
}

#[test]
fn an_agent_s_token_is_good_for_its_generation_while_it_is_not_closed() {
    let n = Node::new(A);
    let project = ProjectId::new();
    let row = agent(Role::Teamlead, &project, Some(&IntentId::new()), &n.me);
    let token = n.agent_token(&row);
    let c = access::authenticate(&n.b, &token).unwrap();
    let live = AgentRow { agent: row.clone(), closed: false };
    let p = access::principal(&c, Binding::Agent { row: Some(&live), blind: None }).unwrap();
    assert_eq!((p.who(), p.agent_id(), p.project(), p.intent()), (Who::Teamlead, Some(&row.id), Some(&project), row.intent.as_ref()));

    // The agent moved to generation 2: the token of 1 is refused with the reason (item 32).
    let moved = AgentRow { agent: access::AgentRef { generation: 2, ..row.clone() }, closed: false };
    not_authenticated(access::principal(&c, Binding::Agent { row: Some(&moved), blind: None }), "generation 1 of agent");
    // Closed, or not here, or another agent's row.
    not_authenticated(access::principal(&c, Binding::Agent { row: Some(&AgentRow { closed: true, ..live.clone() }), blind: None }), "closed");
    not_authenticated(access::principal(&c, Binding::Agent { row: None, blind: None }), "not here");
    let stranger = AgentRow { agent: access::AgentRef { id: AgentId::new(), ..row.clone() }, closed: false };
    not_authenticated(access::principal(&c, Binding::Agent { row: Some(&stranger), blind: None }), "not here");
    // An agent's credential is never the user.
    not_authenticated(access::principal(&c, Binding::User), "agent");
}

#[test]
fn a_new_generation_or_a_close_ends_the_tokens_with_the_reason() {
    let n = Node::new(A);
    let row = agent(Role::Worker, &ProjectId::new(), Some(&IntentId::new()), &n.me);
    let g1 = n.agent_token(&row);
    let sidecar = n.b.write(&Side::Machine(n.me.clone()), |u| access::issue(&n.b, u, &Bound::Sidecar { agent: row.id.clone(), generation: 1 })).unwrap();
    let row2 = access::AgentRef { generation: 2, ..row.clone() };
    let g2 = n.agent_token(&row2);
    let other = n.agent_token(&agent(Role::Worker, &ProjectId::new(), Some(&IntentId::new()), &n.me));

    let ended = n.b.write(&Side::Machine(n.me.clone()), |u| access::end(&n.b, u, &row.id, End::NewGeneration(2))).unwrap();
    assert_eq!(ended, 2);
    not_authenticated(access::authenticate(&n.b, &g1), "the agent started generation 2");
    not_authenticated(access::authenticate(&n.b, sidecar.expose()), "the agent started generation 2");
    assert!(access::authenticate(&n.b, &g2).is_ok());

    n.b.write(&Side::Machine(n.me.clone()), |u| access::end(&n.b, u, &row.id, End::Closed)).unwrap();
    not_authenticated(access::authenticate(&n.b, &g2), "the agent was closed");
    // An ended token keeps the reason it ended for first.
    not_authenticated(access::authenticate(&n.b, &g1), "the agent started generation 2");
    // Another agent's token is untouched.
    assert!(access::authenticate(&n.b, &other).is_ok());
}

#[test]
fn only_an_agent_s_or_a_sidecar_s_token_is_issued_per_generation() {
    let n = Node::new(A);
    for bound in [Bound::User, Bound::Peer] {
        let r = n.b.write(&Side::Machine(n.me.clone()), |u| access::issue(&n.b, u, &bound));
        assert!(matches!(r, Err(Error::Invalid(_))), "{r:?}");
    }
}

#[test]
fn a_sidecar_is_its_agent_s_on_the_connection_that_sent_hello() {
    let n = Node::new(A);
    let row = agent(Role::Worker, &ProjectId::new(), Some(&IntentId::new()), &n.me);
    let secret = n.b.write(&Side::Machine(n.me.clone()), |u| access::issue(&n.b, u, &Bound::Sidecar { agent: row.id.clone(), generation: 1 })).unwrap();
    let c = access::authenticate(&n.b, secret.expose()).unwrap();
    let live = AgentRow { agent: row.clone(), closed: false };
    not_authenticated(access::principal(&c, Binding::Sidecar { row: Some(&live), on_hello_connection: false }), "hello");
    not_authenticated(access::principal(&c, Binding::Sidecar { row: Some(&AgentRow { closed: true, ..live.clone() }), on_hello_connection: true }), "closed");
    // A sidecar's credential is not an agent's.
    not_authenticated(access::principal(&c, Binding::Agent { row: Some(&live), blind: None }), "sidecar");
    let p = access::principal(&c, Binding::Sidecar { row: Some(&live), on_hello_connection: true }).unwrap();
    assert_eq!((p.who(), p.sidecar()), (Who::Sidecar, Some((&row.id, 1))));
}

#[test]
fn a_peer_is_a_registered_machine() {
    let n = Node::new(A);
    let secret = access::standing(&n.b, &n.me, Standing::Peer).unwrap();
    let c = access::authenticate(&n.b, secret.expose()).unwrap();
    not_authenticated(access::principal(&c, Binding::Peer { machine: mid(B), confirmed: false }), "not a registered machine");
    let p = access::principal(&c, Binding::Peer { machine: mid(B), confirmed: true }).unwrap();
    assert_eq!((p.who(), p.peer_machine()), (Who::Peer, Some(&mid(B))));
}

#[test]
fn a_blind_review_is_a_worker_s_and_makes_it_a_blind_worker() {
    let n = Node::new(A);
    let project = ProjectId::new();
    let intent = IntentId::new();
    let blind = || Some(BlindTask { task: TaskId::new(), intent: intent.clone(), thread_root: MessageId::new() });
    let worker = agent(Role::Worker, &project, Some(&intent), &n.me);
    assert_eq!(n.agent(&worker, blind()).who(), Who::BlindWorker);
    // After it delivers, the caller passes no blind task: an ordinary worker again.
    assert_eq!(n.agent(&worker, None).who(), Who::Worker);
    let lead = agent(Role::Teamlead, &project, Some(&intent), &n.me);
    let c = access::authenticate(&n.b, &n.agent_token(&lead)).unwrap();
    // A binding that is not a record the owners write is damage (review round 1, cause d).
    let r = access::principal(&c, Binding::Agent { row: Some(&AgentRow { agent: lead, closed: false }), blind: blind() });
    assert!(matches!(&r, Err(Error::Fault(f)) if f.detail.contains("not a worker")), "{r:?}");
}

/// One project, an intent of it delegated to machine B, and its agents.
struct Chat {
    n: Node,
    project: ProjectId,
    intent: IntentId,
    manager: access::AgentRef,
    teamlead: access::AgentRef,
    worker: access::AgentRef,
    stranger: access::AgentRef,
    blind: BlindTask,
}

fn chat_world() -> Chat {
    let n = Node::new(A);
    let project = ProjectId::new();
    let intent = IntentId::new();
    let manager = agent(Role::Manager, &project, None, &n.me);
    let teamlead = agent(Role::Teamlead, &project, Some(&intent), &mid(B));
    let worker = agent(Role::Worker, &project, Some(&intent), &mid(B));
    let stranger = agent(Role::Worker, &project, Some(&IntentId::new()), &mid(B));
    let blind = BlindTask { task: TaskId::new(), intent: intent.clone(), thread_root: MessageId::new() };
    Chat { n, project, intent, manager, teamlead, worker, stranger, blind }
}

impl Chat {
    fn project_channel(&self) -> Place {
        Place { project: self.project.clone(), intent: None, root: None }
    }

    fn intent_channel(&self) -> Place {
        Place { project: self.project.clone(), intent: Some(self.intent.clone()), root: None }
    }

    fn delegated(&self) -> PlaceFacts {
        PlaceFacts { intent_machine: Some(mid(B)) }
    }
}

#[test]
fn chat_scope_follows_chat_md_section_5() {
    let w = chat_world();
    let n = &w.n;
    let s = chat::scope(&n.user()).unwrap();
    assert_eq!((s.who, s.read), (Author::Human, Places::All));
    let s = chat::scope(&n.agent(&w.manager, None)).unwrap();
    assert_eq!((s.who, s.read, s.post), (Author::Agent(w.manager.id.clone()), Places::Project(w.project.clone()), Places::Project(w.project.clone())));
    for a in [&w.teamlead, &w.worker] {
        assert_eq!(chat::scope(&n.agent(a, None)).unwrap().read, Places::Intent(w.intent.clone()));
    }
    let blind = chat::scope(&n.agent(&w.worker, Some(w.blind.clone()))).unwrap();
    assert_eq!(blind.read, Places::Thread { intent: w.intent.clone(), root: w.blind.thread_root.clone() });
    // Its thread and its root; not the channel, not another thread.
    let thread = Place { root: Some(w.blind.thread_root.clone()), ..w.intent_channel() };
    assert!(blind.read.holds(&thread, None));
    assert!(blind.read.holds(&w.intent_channel(), Some(&w.blind.thread_root)));
    assert!(!blind.read.holds(&w.intent_channel(), None));
    assert!(!blind.read.holds(&Place { root: Some(MessageId::new()), ..w.intent_channel() }, None));
    assert_eq!(chat::scope(&Principal::workriver()).unwrap().who, Author::System);
    assert!(matches!(chat::scope(&n.peer(B)), Err(Error::NotAllowed(_))));
}

#[test]
fn the_user_without_an_at_goes_to_the_channel_s_owner() {
    let w = chat_world();
    let user = w.n.user();
    assert_eq!(chat::routing(&user, &w.project_channel(), None, &PlaceFacts::default(), None).unwrap(), Routing {
        recipient: Some(Recipient::Manager),
        side: Some(Side::Project)
    });
    assert_eq!(chat::routing(&user, &w.intent_channel(), None, &w.delegated(), None).unwrap(), Routing {
        recipient: Some(Recipient::Teamlead),
        side: Some(Side::Machine(mid(B)))
    });
    // An intent's channel is usable once the intent is delegated.
    assert!(matches!(chat::routing(&user, &w.intent_channel(), None, &PlaceFacts::default(), None), Err(Error::Invalid(_))));
    // The user as recipient: no delivery, so no side.
    assert_eq!(chat::routing(&w.n.agent(&w.worker, None), &w.intent_channel(), Some(&Recipient::Human), &w.delegated(), None).unwrap(), Routing {
        recipient: Some(Recipient::Human),
        side: None
    });
}

#[test]
fn an_agent_without_an_at_prompts_nobody() {
    let w = chat_world();
    let none = Routing { recipient: None, side: None };
    assert_eq!(chat::routing(&w.n.agent(&w.worker, None), &w.intent_channel(), None, &w.delegated(), None).unwrap(), none);
    assert_eq!(chat::routing(&w.n.agent(&w.manager, None), &w.project_channel(), None, &PlaceFacts::default(), None).unwrap(), none);
}

#[test]
fn a_named_agent_is_answered_for_by_the_side_it_lives_on() {
    let w = chat_world();
    let user = w.n.user();
    let to = |a: &access::AgentRef| Recipient::Agent(a.id.clone());
    // @manager in an intent channel is the page machine's side.
    assert_eq!(chat::routing(&w.n.agent(&w.worker, None), &w.intent_channel(), Some(&Recipient::Manager), &w.delegated(), None).unwrap().side, Some(Side::Project));
    assert_eq!(chat::routing(&user, &w.intent_channel(), Some(&to(&w.manager)), &w.delegated(), Some(&w.manager)).unwrap().side, Some(Side::Project));
    assert_eq!(chat::routing(&user, &w.intent_channel(), Some(&to(&w.worker)), &w.delegated(), Some(&w.worker)).unwrap().side, Some(Side::Machine(mid(B))));
    // A recipient not in that channel refuses the post, with the reason.
    let r = chat::routing(&user, &w.intent_channel(), Some(&to(&w.stranger)), &w.delegated(), Some(&w.stranger));
    assert!(matches!(&r, Err(Error::Invalid(why)) if why.contains("not in this channel")), "{r:?}");
    let r = chat::routing(&w.n.agent(&w.manager, None), &w.project_channel(), Some(&Recipient::Teamlead), &PlaceFacts::default(), None);
    assert!(matches!(r, Err(Error::Invalid(_))), "{r:?}");
    // The row given must be the agent named.
    let r = chat::routing(&user, &w.intent_channel(), Some(&to(&w.worker)), &w.delegated(), Some(&w.teamlead));
    assert!(matches!(r, Err(Error::Missing(_))), "{r:?}");
}

#[test]
fn a_blind_worker_names_its_teamlead_or_nobody() {
    let w = chat_world();
    let blind = w.n.agent(&w.worker, Some(w.blind.clone()));
    let thread = Place { root: Some(w.blind.thread_root.clone()), ..w.intent_channel() };
    assert_eq!(chat::routing(&blind, &thread, Some(&Recipient::Teamlead), &w.delegated(), None).unwrap().side, Some(Side::Machine(mid(B))));
    assert!(chat::routing(&blind, &thread, Some(&Recipient::Agent(w.teamlead.id.clone())), &w.delegated(), Some(&w.teamlead)).is_ok());
    assert_eq!(chat::routing(&blind, &thread, None, &w.delegated(), None).unwrap().recipient, None);
    for r in [Recipient::Human, Recipient::Manager] {
        assert!(matches!(chat::routing(&blind, &thread, Some(&r), &w.delegated(), None), Err(Error::Invalid(_))));
    }
    assert!(matches!(chat::routing(&blind, &thread, Some(&Recipient::Agent(w.manager.id.clone())), &w.delegated(), Some(&w.manager)), Err(Error::Invalid(_))));
}

#[test]
fn a_blind_worker_sees_its_task_its_writing_and_its_thread_whole_and_ids_of_the_rest() {
    let w = chat_world();
    let blind = w.n.agent(&w.worker, Some(w.blind.clone()));
    let thread = Place { root: Some(w.blind.thread_root.clone()), ..w.intent_channel() };
    let other = TaskId::new();
    let msg = MessageId::new();
    assert_eq!(access::sight(&blind, Thing::Task(&w.blind.task)), Sight::Whole);
    assert_eq!(access::sight(&blind, Thing::Task(&other)), Sight::IdOnly);
    assert_eq!(access::sight(&blind, Thing::Written { by: &w.worker.id, task: &w.blind.task }), Sight::Whole);
    assert_eq!(access::sight(&blind, Thing::Written { by: &w.teamlead.id, task: &w.blind.task }), Sight::IdOnly);
    // What it wrote itself for an earlier task: the id only.
    assert_eq!(access::sight(&blind, Thing::Written { by: &w.worker.id, task: &other }), Sight::IdOnly);
    assert_eq!(access::sight(&blind, Thing::Message(&thread, &msg)), Sight::Whole);
    assert_eq!(access::sight(&blind, Thing::Message(&w.intent_channel(), &w.blind.thread_root)), Sight::Whole);
    assert_eq!(access::sight(&blind, Thing::Message(&w.intent_channel(), &msg)), Sight::IdOnly);
    assert_eq!(access::sight(&blind, Thing::Other), Sight::IdOnly);
    // After it delivers it is an ordinary worker, and sees whole what it may read.
    assert_eq!(access::sight(&w.n.agent(&w.worker, None), Thing::Task(&other)), Sight::Whole);
}

// --- review round 1 ---

#[test]
fn an_incomplete_or_inconsistent_binding_is_refused_at_binding() {
    let n = Node::new(A);
    let project = ProjectId::new();
    let bind = |row: &access::AgentRef, blind: Option<BlindTask>| {
        let c = access::authenticate(&n.b, &n.agent_token(row)).unwrap();
        access::principal(&c, Binding::Agent { row: Some(&AgentRow { agent: row.clone(), closed: false }), blind })
    };
    let broken = |r: Result<Principal, Error>| assert!(matches!(&r, Err(Error::Fault(f)) if f.kind == workriver_unit::FaultKind::Broken), "{r:?}");
    // A teamlead or a worker without its intent; a manager with one.
    broken(bind(&agent(Role::Teamlead, &project, None, &n.me), None));
    broken(bind(&agent(Role::Worker, &project, None, &n.me), None));
    broken(bind(&agent(Role::Manager, &project, Some(&IntentId::new()), &n.me), None));
    // A blind review of another intent than the worker's.
    let worker = agent(Role::Worker, &project, Some(&IntentId::new()), &n.me);
    broken(bind(&worker, Some(BlindTask { task: TaskId::new(), intent: IntentId::new(), thread_root: MessageId::new() })));
}

#[test]
fn a_malformed_stored_agent_id_is_broken_storage_not_an_absent_one() {
    let n = Node::new(A);
    n.raw()
        .execute("INSERT INTO token(secret, kind, agent_id, generation, created_at) VALUES (?1, 'user', 'not an id', NULL, '2026-12-01T00:00:00.000Z')", [&"a".repeat(64)])
        .unwrap();
    let r = access::authenticate(&n.b, &"a".repeat(64));
    assert!(matches!(&r, Err(Error::Fault(f)) if f.kind == workriver_unit::FaultKind::Broken), "{r:?}");
}

#[test]
fn ids_made_one_after_another_sort_in_that_order() {
    let ids: Vec<String> = (0..2000).map(|_| ProjectId::new().to_string()).collect();
    let mut sorted = ids.clone();
    sorted.sort();
    assert_eq!(ids, sorted);
}
