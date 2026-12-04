//! `access` through its outward functions over the real SQLite backend: tokens and the
//! principal they give (runtime.md 4.1; README 9.1 item 32), chat's scope and routing
//! (chat.md sections 2 and 5), and what a blind worker sees (permissions.md R8).

mod node;

use std::sync::{Arc, Mutex};

use node::*;
use workriver::access::chat::{self, Channel, Hub, Place, PlaceFacts, Places, Recipient, Routing, Scope};
use workriver::access::{self, AccessChanged, AccessStore, AgentRow, BlindTask, Bound, Caller, Connection, End, Error, Principal, Role, Sight, Standing, Thing, Who};
use workriver::ids::{AgentId, Fresh, IntentId, ProjectId, TaskId};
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
    let first = access::standing(n.b, &n.me, Standing::User).unwrap();
    let again = access::standing(n.b, &n.me, Standing::User).unwrap();
    assert_eq!(first, again);
    assert_eq!(first.expose().len(), 64);
    // Never printed: its Debug shows nothing of it.
    assert!(!format!("{first:?}").contains(first.expose()));
    let peer = access::standing(n.b, &n.me, Standing::Peer).unwrap();
    assert_ne!(peer, first);
    let c = access::authenticate(n.b, first.expose()).unwrap();
    assert_eq!(c.bound(), &Bound::User);
    assert_eq!(n.bind(&Caller::new(c, Connection::default(), n.facts)), Ok(Who::User));
    // A credential serves one purpose: the peer's token, on a connection that is not a
    // peer's, binds to nobody.
    let c = access::authenticate(n.b, peer.expose()).unwrap();
    not_authenticated(n.bind(&Caller::new(c, Connection::default(), n.facts)), "peer");
}

#[test]
fn tokens_are_local_records_and_are_noticed() {
    let n = Node::new(A);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = Arc::clone(&seen);
    n.b.watch(Box::new(move |c: AccessChanged| s.lock().unwrap().push(c)));
    access::standing(n.b, &n.me, Standing::User).unwrap();
    n.agent_token(&agent(Role::Worker, &ProjectId::new(), Some(&IntentId::new()), &n.me));
    // Not synced: no packet in any stream.
    assert_eq!(n.packets(), (0, 0));
    assert_eq!(*seen.lock().unwrap(), vec![AccessChanged { tokens: true }; 2]);
}

#[test]
fn an_unknown_or_malformed_token_is_refused() {
    let n = Node::new(A);
    not_authenticated(access::authenticate(n.b, &"0".repeat(64)), "unknown");
    not_authenticated(access::authenticate(n.b, "short"), "not a token");
    not_authenticated(access::authenticate(n.b, &"G".repeat(64)), "not a token");
}

#[test]
fn an_agent_s_token_is_good_for_its_generation_while_it_is_not_closed() {
    let n = Node::new(A);
    let project = ProjectId::new();
    let row = agent(Role::Teamlead, &project, Some(&IntentId::new()), &n.me);
    let caller = n.agent_caller(&row, None);
    let got = n.with(&caller, |p| (p.who(), p.agent_id().cloned(), p.project().cloned(), p.intent().cloned()));
    assert_eq!(got, (Who::Teamlead, Some(row.id.clone()), Some(project.clone()), row.intent.clone()));

    // The agent moved to generation 2: the token of 1 is refused with the reason (item 32).
    n.facts.put(AgentRow { agent: access::AgentRef { generation: 2, ..row.clone() }, closed: false });
    not_authenticated(n.bind(&caller), "generation 1 of agent");
    // Closed, or not here.
    n.facts.put(AgentRow { agent: row.clone(), closed: true });
    not_authenticated(n.bind(&caller), "closed");
    n.facts.remove(&row.id);
    not_authenticated(n.bind(&caller), "not here");
    // The facts answer with another agent's row for this id: not this agent, so not here.
    let stranger = AgentRow { agent: access::AgentRef { id: AgentId::new(), ..row.clone() }, closed: false };
    n.facts.put_as(&row.id, stranger);
    not_authenticated(n.bind(&caller), "not here");
}

#[test]
fn a_new_generation_or_a_close_ends_the_tokens_with_the_reason() {
    let n = Node::new(A);
    let row = agent(Role::Worker, &ProjectId::new(), Some(&IntentId::new()), &n.me);
    let g1 = n.agent_token(&row);
    let sidecar = n.b.write(&Side::Machine(n.me.clone()), |u| access::issue(n.b, u, &Bound::Sidecar { agent: row.id.clone(), generation: 1 })).unwrap();
    let row2 = access::AgentRef { generation: 2, ..row.clone() };
    let g2 = n.agent_token(&row2);
    let other = n.agent_token(&agent(Role::Worker, &ProjectId::new(), Some(&IntentId::new()), &n.me));

    let ended = n.b.write(&Side::Machine(n.me.clone()), |u| access::end(n.b, u, &row.id, End::NewGeneration(2))).unwrap();
    assert_eq!(ended, 2);
    not_authenticated(access::authenticate(n.b, &g1), "the agent started generation 2");
    not_authenticated(access::authenticate(n.b, sidecar.expose()), "the agent started generation 2");
    assert!(access::authenticate(n.b, &g2).is_ok());

    n.b.write(&Side::Machine(n.me.clone()), |u| access::end(n.b, u, &row.id, End::Closed)).unwrap();
    not_authenticated(access::authenticate(n.b, &g2), "the agent was closed");
    // An ended token keeps the reason it ended for first.
    not_authenticated(access::authenticate(n.b, &g1), "the agent started generation 2");
    // Another agent's token is untouched.
    assert!(access::authenticate(n.b, &other).is_ok());
}

#[test]
fn only_an_agent_s_or_a_sidecar_s_token_is_issued_per_generation() {
    let n = Node::new(A);
    for bound in [Bound::User, Bound::Peer] {
        let r = n.b.write(&Side::Machine(n.me.clone()), |u| access::issue(n.b, u, &bound));
        assert!(matches!(r, Err(Error::Invalid(_))), "{r:?}");
    }
}

#[test]
fn a_sidecar_is_its_agent_s_on_the_connection_that_sent_hello() {
    let n = Node::new(A);
    let row = agent(Role::Worker, &ProjectId::new(), Some(&IntentId::new()), &n.me);
    let caller = n.sidecar_caller(&row);
    assert_eq!(n.with(&caller, |p| (p.who(), p.sidecar().map(|(a, g)| (a.clone(), g)))), (Who::Sidecar, Some((row.id.clone(), 1))));
    let secret = n.b.write(&Side::Machine(n.me.clone()), |u| access::issue(n.b, u, &Bound::Sidecar { agent: row.id.clone(), generation: 1 })).unwrap();
    let other_connection = Caller::new(access::authenticate(n.b, secret.expose()).unwrap(), Connection::default(), n.facts);
    not_authenticated(n.bind(&other_connection), "hello");
    n.facts.close(&row.id);
    not_authenticated(n.bind(&caller), "closed");
}

#[test]
fn a_peer_is_a_registered_machine() {
    let n = Node::new(A);
    let secret = access::standing(n.b, &n.me, Standing::Peer).unwrap();
    let c = access::authenticate(n.b, secret.expose()).unwrap();
    not_authenticated(n.bind(&Caller::new(c, Connection { on_hello: false, peer: Some(mid(C)) }, n.facts)), "not a registered machine");
    let caller = n.peer_caller(B);
    assert_eq!(n.with(&caller, |p| (p.who(), p.peer_machine().cloned())), (Who::Peer, Some(mid(B))));
}

#[test]
fn a_blind_review_is_a_worker_s_and_makes_it_a_blind_worker() {
    let n = Node::new(A);
    let project = ProjectId::new();
    let intent = IntentId::new();
    let blind = || Some(BlindTask { task: TaskId::new(), intent: intent.clone(), thread_root: message_id() });
    let worker = agent(Role::Worker, &project, Some(&intent), &n.me);
    let caller = n.agent_caller(&worker, blind());
    assert_eq!(n.bind(&caller), Ok(Who::BlindWorker));
    // After it delivers, `work` says it holds no blind review: an ordinary worker again.
    n.facts.set_blind(&worker.id, None);
    assert_eq!(n.bind(&caller), Ok(Who::Worker));
    // A binding that is not a record the owners write is damage (review round 1, cause d).
    let lead = n.agent_caller(&agent(Role::Teamlead, &project, Some(&intent), &n.me), blind());
    let r = n.bind(&lead);
    assert!(matches!(&r, Err(Error::Fault(f)) if f.detail.contains("not a worker")), "{r:?}");
}

/// Chat's routing of a post by the caller, from its scope built in a view of its own.
fn route(n: &Node, c: &Calling, place: &Place, asked: Option<&Recipient>, facts: &PlaceFacts, agent: Option<&access::AgentRef>) -> Result<Routing, Error> {
    n.b.read(|v| chat::routing(&chat::scope(n.b, v, &c.principal(v)?)?, place, asked, facts, agent))
}

/// The caller's chat scope, built in a view of its own.
fn scope(n: &Node, c: &Calling) -> Result<Scope, Error> {
    n.b.read(|v| chat::scope(n.b, v, &c.principal(v)?))
}

/// What the caller, bound in a view of its own, sees of `thing`.
fn sight(n: &Node, c: &Calling, thing: Thing<'_>) -> Sight {
    n.with(c, |p| access::sight(p, thing))
}

/// One project, an intent of it delegated to machine B, and its agents, on a page machine.
struct Chat {
    n: Node,
    project: ProjectId,
    intent: IntentId,
    manager: access::AgentRef,
    teamlead: access::AgentRef,
    worker: access::AgentRef,
    stranger: access::AgentRef,
    blind: BlindTask,
    /// The page machine this node took the role of.
    hub: Hub,
}

fn chat_world() -> Chat {
    let n = Node::new(A);
    n.serving();
    let project = ProjectId::new();
    let intent = IntentId::new();
    let manager = agent(Role::Manager, &project, None, &n.me);
    let teamlead = agent(Role::Teamlead, &project, Some(&intent), &mid(B));
    let worker = agent(Role::Worker, &project, Some(&intent), &mid(B));
    let stranger = agent(Role::Worker, &project, Some(&IntentId::new()), &mid(B));
    let blind = BlindTask { task: TaskId::new(), intent: intent.clone(), thread_root: message_id() };
    let hub = Hub { n: 1, machine: n.me.clone() };
    Chat { n, project, intent, manager, teamlead, worker, stranger, blind, hub }
}

impl Chat {
    fn project_channel(&self) -> Place {
        Place::main(Channel::Project(self.project.clone()))
    }

    fn intent_channel(&self) -> Place {
        Place::main(Channel::Intent(self.intent.clone()))
    }

    fn thread(&self) -> Place {
        Place::thread(Channel::Intent(self.intent.clone()), self.blind.thread_root.clone())
    }

    fn delegated(&self) -> PlaceFacts {
        PlaceFacts { team: Some((self.project.clone(), mid(B))) }
    }
}

#[test]
fn chat_scope_follows_chat_md_section_5_with_the_page_machine_now() {
    let w = chat_world();
    let n = &w.n;
    let s = scope(n, &n.user_caller()).unwrap();
    assert_eq!((s.who, s.read, s.post, s.hub), (workriver_chat::Who::Human, Places::All, Places::All, w.hub.clone()));
    let s = scope(n, &n.agent_caller(&w.manager, None)).unwrap();
    let manager = workriver_chat::Who::Agent { id: w.manager.id.clone(), role: Role::Manager };
    assert_eq!((s.who, s.read, s.post), (manager, Places::Project(w.project.clone()), Places::Project(w.project.clone())));
    for a in [&w.teamlead, &w.worker] {
        let s = scope(n, &n.agent_caller(a, None)).unwrap();
        assert_eq!((s.who, s.read), (workriver_chat::Who::Agent { id: a.id.clone(), role: a.role }, Places::Intent(w.intent.clone())));
    }
    let blind = scope(n, &n.agent_caller(&w.worker, Some(w.blind.clone()))).unwrap();
    assert_eq!(blind.read, Places::Thread { intent: w.intent.clone(), root: w.blind.thread_root.clone() });
    let workriver = n.b.read(|v| chat::scope(n.b, v, &Principal::workriver())).unwrap();
    assert_eq!((workriver.who, workriver.read), (workriver_chat::Who::System, Places::All));
    assert!(matches!(scope(n, &n.peer_caller(B)), Err(Error::NotAllowed(_))));
    // A sidecar's credential is not for chat either.
    assert!(matches!(scope(n, &n.sidecar_caller(&w.worker)), Err(Error::NotAllowed(_))));
}

#[test]
fn a_scope_needs_a_page_machine_on_record() {
    // No machine took the page machine's role here: chat cannot be used yet, and nothing is
    // made up for the page machine.
    let n = Node::new(A);
    let r = scope(&n, &n.user_caller());
    assert!(matches!(&r, Err(Error::Invalid(why)) if why.contains("no page machine")), "{r:?}");
}

#[test]
fn the_scope_of_an_agent_that_is_not_the_caller_is_built_from_its_row_by_the_same_function() {
    let w = chat_world();
    let n = &w.n;
    for (a, blind) in [(&w.manager, None), (&w.teamlead, None), (&w.worker, None), (&w.worker, Some(w.blind.clone()))] {
        let of_row = n.b.read(|v| chat::scope_of(n.b, v, a, blind.as_ref())).unwrap();
        assert_eq!(of_row, scope(n, &n.agent_caller(a, blind.clone())).unwrap(), "{:?} {:?}", a.role, blind);
    }
    // A row that is not a record the owners write is damage, as at binding.
    let lead_blind = n.b.read(|v| chat::scope_of(n.b, v, &w.teamlead, Some(&w.blind)));
    assert!(matches!(&lead_blind, Err(Error::Fault(f)) if f.kind == workriver_unit::FaultKind::Broken), "{lead_blind:?}");
    let no_intent = access::AgentRef { intent: None, ..w.worker.clone() };
    assert!(matches!(n.b.read(|v| chat::scope_of(n.b, v, &no_intent, None)), Err(Error::Fault(_))));
}

#[test]
fn a_scope_is_a_rule_tested_against_a_place_and_its_project() {
    let w = chat_world();
    let other = ProjectId::new();
    let manager = Places::Project(w.project.clone());
    // A manager's rule holds its project's channel and every intent channel of the project.
    assert!(chat::holds(&manager, None, &w.project_channel(), None));
    assert!(chat::holds(&manager, Some(&w.project), &w.intent_channel(), None));
    assert!(!chat::holds(&manager, Some(&other), &w.intent_channel(), None));
    // An intent channel's project unknown (not delegated): not held.
    assert!(!chat::holds(&manager, None, &w.intent_channel(), None));
    assert!(!chat::holds(&manager, None, &Place::main(Channel::Project(other.clone())), None));
    // A project channel given with another project's word is not held.
    assert!(!chat::holds(&manager, Some(&other), &w.project_channel(), None));
    let intent = Places::Intent(w.intent.clone());
    assert!(chat::holds(&intent, Some(&w.project), &w.thread(), None));
    assert!(!chat::holds(&intent, Some(&w.project), &w.project_channel(), None));
    // A blind worker's: its thread and its root; not the channel, not another thread.
    let blind = Places::Thread { intent: w.intent.clone(), root: w.blind.thread_root.clone() };
    assert!(chat::holds(&blind, Some(&w.project), &w.thread(), None));
    assert!(chat::holds(&blind, Some(&w.project), &w.intent_channel(), Some(&w.blind.thread_root)));
    assert!(!chat::holds(&blind, Some(&w.project), &w.intent_channel(), None));
    assert!(!chat::holds(&blind, Some(&w.project), &Place::thread(Channel::Intent(w.intent.clone()), message_id()), None));
}

#[test]
fn the_user_without_an_at_goes_to_the_channel_s_owner() {
    let w = chat_world();
    let user = w.n.user_caller();
    assert_eq!(route(&w.n, &user, &w.project_channel(), None, &PlaceFacts::default(), None).unwrap(), Routing {
        recipient: Some(Recipient::Manager),
        side: Some(Side::Project),
        ord: None
    });
    assert_eq!(route(&w.n, &user, &w.intent_channel(), None, &w.delegated(), None).unwrap(), Routing {
        recipient: Some(Recipient::Teamlead),
        side: Some(Side::Machine(mid(B))),
        ord: None
    });
    assert_eq!(route(&w.n, &user, &w.thread(), None, &w.delegated(), None).unwrap().recipient, Some(Recipient::Teamlead));
    // An intent's channel is usable once the intent is delegated.
    assert!(matches!(route(&w.n, &user, &w.intent_channel(), None, &PlaceFacts::default(), None), Err(Error::Invalid(_))));
    // The user as recipient: no delivery, so no side.
    assert_eq!(route(&w.n, &w.n.agent_caller(&w.worker, None), &w.intent_channel(), Some(&Recipient::Human), &w.delegated(), None).unwrap(), Routing {
        recipient: Some(Recipient::Human),
        side: None,
        ord: None
    });
}

#[test]
fn the_user_naming_the_user_is_refused_by_access() {
    let w = chat_world();
    let user = w.n.user_caller();
    for (place, facts) in [(w.project_channel(), PlaceFacts::default()), (w.intent_channel(), w.delegated())] {
        let r = route(&w.n, &user, &place, Some(&Recipient::Human), &facts, None);
        assert!(matches!(&r, Err(Error::Invalid(why)) if why.contains("the user does not name the user")), "{r:?}");
    }
}

#[test]
fn an_agent_without_an_at_prompts_nobody() {
    let w = chat_world();
    let none = Routing::default();
    assert_eq!(route(&w.n, &w.n.agent_caller(&w.worker, None), &w.intent_channel(), None, &w.delegated(), None).unwrap(), none);
    assert_eq!(route(&w.n, &w.n.agent_caller(&w.manager, None), &w.project_channel(), None, &PlaceFacts::default(), None).unwrap(), none);
}

#[test]
fn a_named_agent_is_answered_for_by_the_side_it_lives_on() {
    let w = chat_world();
    let user = w.n.user_caller();
    let to = |a: &access::AgentRef| Recipient::Agent(a.id.clone());
    // @manager in an intent channel is the page machine's side.
    assert_eq!(route(&w.n, &w.n.agent_caller(&w.worker, None), &w.intent_channel(), Some(&Recipient::Manager), &w.delegated(), None).unwrap().side, Some(Side::Project));
    assert_eq!(route(&w.n, &user, &w.intent_channel(), Some(&to(&w.manager)), &w.delegated(), Some(&w.manager)).unwrap().side, Some(Side::Project));
    assert_eq!(route(&w.n, &user, &w.intent_channel(), Some(&to(&w.worker)), &w.delegated(), Some(&w.worker)).unwrap().side, Some(Side::Machine(mid(B))));
    // A recipient not in that channel refuses the post, with the reason.
    let r = route(&w.n, &user, &w.intent_channel(), Some(&to(&w.stranger)), &w.delegated(), Some(&w.stranger));
    assert!(matches!(&r, Err(Error::Invalid(why)) if why.contains("not in this channel")), "{r:?}");
    // An intent's agent named in its channel whose project `team_of` says is another's.
    let elsewhere = PlaceFacts { team: Some((ProjectId::new(), mid(B))) };
    assert!(matches!(route(&w.n, &user, &w.intent_channel(), Some(&to(&w.worker)), &elsewhere, Some(&w.worker)), Err(Error::Invalid(_))));
    let r = route(&w.n, &w.n.agent_caller(&w.manager, None), &w.project_channel(), Some(&Recipient::Teamlead), &PlaceFacts::default(), None);
    assert!(matches!(r, Err(Error::Invalid(_))), "{r:?}");
    // The row given must be the agent named.
    let r = route(&w.n, &user, &w.intent_channel(), Some(&to(&w.worker)), &w.delegated(), Some(&w.teamlead));
    assert!(matches!(r, Err(Error::Missing(_))), "{r:?}");
}

#[test]
fn a_blind_worker_names_its_teamlead_or_nobody() {
    let w = chat_world();
    let blind = w.n.agent_caller(&w.worker, Some(w.blind.clone()));
    assert_eq!(route(&w.n, &blind, &w.thread(), Some(&Recipient::Teamlead), &w.delegated(), None).unwrap().side, Some(Side::Machine(mid(B))));
    assert!(route(&w.n, &blind, &w.thread(), Some(&Recipient::Agent(w.teamlead.id.clone())), &w.delegated(), Some(&w.teamlead)).is_ok());
    assert_eq!(route(&w.n, &blind, &w.thread(), None, &w.delegated(), None).unwrap().recipient, None);
    for r in [Recipient::Human, Recipient::Manager] {
        assert!(matches!(route(&w.n, &blind, &w.thread(), Some(&r), &w.delegated(), None), Err(Error::Invalid(_))));
    }
    assert!(matches!(route(&w.n, &blind, &w.thread(), Some(&Recipient::Agent(w.manager.id.clone())), &w.delegated(), Some(&w.manager)), Err(Error::Invalid(_))));
}

#[test]
fn a_post_that_names_its_place_keeps_it_and_one_with_no_place_and_no_message_of_its_turn_is_refused() {
    let w = chat_world();
    let n = &w.n;
    let worker = scope(n, &n.agent_caller(&w.worker, None)).unwrap();
    let named = n.b.read(|v| chat::post_place(n.chat, v, &worker, Some(w.thread()), None)).unwrap();
    assert_eq!(named, w.thread());
    // No message `delivery` knows the turn was taken in: the place is not known for certain.
    let r = n.b.read(|v| chat::post_place(n.chat, v, &worker, None, None));
    assert!(matches!(&r, Err(Error::Invalid(why)) if why.contains("name the place")), "{r:?}");
    // Chat's "not here yet" is the one access calls missing, never invalid input.
    let e = Error::from(workriver_chat::Error::Refused(workriver_chat::Refusal::NotHere));
    assert!(matches!(&e, Error::Missing(_)), "{e:?}");
    // A message that is not here is not here yet, never "not one it may read".
    let r = n.b.read(|v| chat::post_place(n.chat, v, &worker, None, Some(&node::message_id())));
    assert!(matches!(&r, Err(Error::Missing(why)) if why.contains("not here yet")), "{r:?}");
}

#[test]
fn a_blind_worker_sees_its_task_its_writing_and_its_thread_whole_and_ids_of_the_rest() {
    let w = chat_world();
    let blind = w.n.agent_caller(&w.worker, Some(w.blind.clone()));
    let other = TaskId::new();
    let msg = message_id();
    assert_eq!(sight(&w.n, &blind, Thing::Task(&w.blind.task)), Sight::Whole);
    assert_eq!(sight(&w.n, &blind, Thing::Task(&other)), Sight::IdOnly);
    assert_eq!(sight(&w.n, &blind, Thing::Written { by: &w.worker.id, task: &w.blind.task }), Sight::Whole);
    assert_eq!(sight(&w.n, &blind, Thing::Written { by: &w.teamlead.id, task: &w.blind.task }), Sight::IdOnly);
    // What it wrote itself for an earlier task: the id only.
    assert_eq!(sight(&w.n, &blind, Thing::Written { by: &w.worker.id, task: &other }), Sight::IdOnly);
    assert_eq!(sight(&w.n, &blind, Thing::Message(&w.thread(), &msg)), Sight::Whole);
    assert_eq!(sight(&w.n, &blind, Thing::Message(&w.intent_channel(), &w.blind.thread_root)), Sight::Whole);
    assert_eq!(sight(&w.n, &blind, Thing::Message(&w.intent_channel(), &msg)), Sight::IdOnly);
    assert_eq!(sight(&w.n, &blind, Thing::Other), Sight::IdOnly);
    // After it delivers it is an ordinary worker, and sees whole what it may read.
    assert_eq!(sight(&w.n, &w.n.agent_caller(&w.worker, None), Thing::Task(&other)), Sight::Whole);
}

// --- review round 1 ---

#[test]
fn an_incomplete_or_inconsistent_binding_is_refused_at_binding() {
    let n = Node::new(A);
    let project = ProjectId::new();
    let broken = |r: Result<Who, Error>| assert!(matches!(&r, Err(Error::Fault(f)) if f.kind == workriver_unit::FaultKind::Broken), "{r:?}");
    // A teamlead or a worker without its intent; a manager with one.
    broken(n.bind(&n.agent_caller(&agent(Role::Teamlead, &project, None, &n.me), None)));
    broken(n.bind(&n.agent_caller(&agent(Role::Worker, &project, None, &n.me), None)));
    broken(n.bind(&n.agent_caller(&agent(Role::Manager, &project, Some(&IntentId::new()), &n.me), None)));
    // A blind review of another intent than the worker's.
    let worker = agent(Role::Worker, &project, Some(&IntentId::new()), &n.me);
    broken(n.bind(&n.agent_caller(&worker, Some(BlindTask { task: TaskId::new(), intent: IntentId::new(), thread_root: message_id() }))));
}

#[test]
fn a_malformed_stored_agent_id_is_broken_storage_not_an_absent_one() {
    let n = Node::new(A);
    n.raw()
        .execute("INSERT INTO token(secret, kind, agent_id, generation, created_at) VALUES (?1, 'user', 'not an id', NULL, '2026-12-01T00:00:00.000Z')", [&"a".repeat(64)])
        .unwrap();
    let r = access::authenticate(n.b, &"a".repeat(64));
    assert!(matches!(&r, Err(Error::Fault(f)) if f.kind == workriver_unit::FaultKind::Broken), "{r:?}");
}

#[test]
fn ids_made_one_after_another_sort_in_that_order() {
    let ids: Vec<String> = (0..2000).map(|_| ProjectId::new().to_string()).collect();
    let mut sorted = ids.clone();
    sorted.sort();
    assert_eq!(ids, sorted);
}

/// page.md 21.2 rule 2 point 4: the page's session is a row of the `token` table bound to the
/// user, ended by signing out; it is never the standing token, and a signed-out one is
/// nobody.
#[test]
fn a_session_is_the_user_until_it_is_signed_out() {
    let n = Node::new(A);
    let standing = access::standing(n.b, &n.me, Standing::User).unwrap();
    let session = access::sign_in(n.b, &n.me).unwrap();
    assert_ne!(session, standing);
    assert_ne!(access::sign_in(n.b, &n.me).unwrap(), session, "each sign-in is its own session");
    let c = access::authenticate(n.b, session.expose()).unwrap();
    assert_eq!(c.bound(), &Bound::Session);
    assert_eq!(n.bind(&Caller::new(c, Connection::default(), n.facts)), Ok(Who::User));
    // The standing token stays the oldest standing one, whatever sessions there are.
    assert_eq!(access::standing(n.b, &n.me, Standing::User).unwrap(), standing);
    // Signing out ends that session and no other token.
    assert!(access::sign_out(n.b, &n.me, session.expose()).unwrap());
    not_authenticated(access::authenticate(n.b, session.expose()), "signed out");
    assert!(access::authenticate(n.b, standing.expose()).is_ok());
    // The standing token is not a session: it is not signed out.
    assert!(matches!(access::sign_out(n.b, &n.me, standing.expose()), Err(Error::Invalid(_))));
    assert!(access::authenticate(n.b, standing.expose()).is_ok());
    // A session already ended, or none, ends nothing.
    assert!(!access::sign_out(n.b, &n.me, session.expose()).unwrap());
}
