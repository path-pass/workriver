//! `delivery` over the real SQLite backend and chat: arrival from what chat addressed to a
//! side, the hand of one delivery to a sidecar's `take`, the reports, a dead generation,
//! take-backs, and the one notice to a sender (delivery.md sections 2 to 10).

mod node;

use node::deliver::{Crew, Keeper, thing};
use workriver::access::Role;
use workriver::delivery::{Ask, Carries, Error, File, Kind, NewThing, NotWritten, Order, Origin, Reason, Report, Sender, Situation, State, TurnEnd, What};
use workriver::ids::{AgentId, ThingId};
use workriver_chat::{Posts, Recipient, Turn, Who};
use workriver_unit::{Backend, Side};

fn all() -> Carries {
    Carries { what: ["prompt", "stop", "answer", "close"].map(String::from).to_vec(), answers: ["option", "form"].map(String::from).to_vec() }
}

fn free() -> Situation {
    Situation { free: true, turn: None, open: Vec::new() }
}

fn busy(turn: u32) -> Situation {
    Situation { free: false, turn: Some(turn), open: Vec::new() }
}

fn take(k: &Keeper, agent: &AgentId, generation: u32, s: &Situation) -> Option<Ask> {
    k.on(&k.me(), |d, u| d.take(u, agent, generation, s, &all())).0
}

fn lead(c: &Crew) -> Who {
    Who::Agent { id: c.team.lead.id.clone(), role: Role::Teamlead }
}

fn worker(c: &Crew) -> Who {
    Who::Agent { id: c.y.id.clone(), role: Role::Worker }
}

fn prompt_of(a: &Ask) -> String {
    match &a.what {
        What::Prompt { text } => text.clone(),
        other => panic!("not a prompt: {other:?}"),
    }
}

fn report(k: &Keeper, agent: &AgentId, generation: u32, a: &Ask, r: Report) {
    k.on(&k.me(), |d, u| d.report(u, agent, generation, &a.action, r.clone()));
}

/// The approval card a request of the agent shows in its intent's channel.
fn card(k: &Keeper, c: &Crew) -> workriver::ids::MessageId {
    k.post(c, Who::System, Recipient::Human, "approve?")
}

fn order(k: &Keeper, c: &Crew, kind: Kind, generation: u32, turn: Option<u32>, request: Option<u64>) -> ThingId {
    let order = match kind {
        Kind::Answer => Order::Answer { request: request.unwrap(), card: card(k, c) },
        Kind::Stop => Order::Stop { turn: turn.unwrap() },
        _ => Order::Close,
    };
    let new = NewThing { order, by: Sender::User, origin: Origin::Row, generation, ..new_close(k, c) };
    k.on(&k.me(), |d, u| d.arrive(u, &new));
    new.thing
}

#[test]
fn a_message_arrives_once_with_its_order_number_and_an_arrival_number() {
    let k = Keeper::new();
    let c = k.crew();
    let by_worker = k.post(&c, worker(&c), Recipient::Agent(c.x.id.clone()), "from a worker");
    let by_user = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "from the user");
    let done = k.arrive(&k.me());
    assert!(done.more.contains(&c.x.id), "the agent is told that something waits");
    let (w, u) = (k.row(&k.me(), &thing(&by_worker)), k.row(&k.me(), &thing(&by_user)));
    assert_eq!((w.kind, w.state, w.order_no, w.agent.clone()), (Kind::Message, State::Waiting, 4000, Some(c.x.id.clone())));
    assert_eq!((u.order_no, u.by.clone()), (1000, Sender::User));
    assert_ne!(w.arrival_no, u.arrival_no);
    assert!(k.arrive(&k.me()).more.is_empty(), "nothing arrives twice");
}

#[test]
fn a_take_hands_the_first_by_order_number_then_arrival_and_one_message_at_a_time() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    k.post(&c, worker(&c), x.clone(), "fourth level");
    k.post(&c, lead(&c), x.clone(), "third level, first");
    k.post(&c, lead(&c), x.clone(), "third level, second");
    k.post(&c, Who::Human, x.clone(), "the user's");
    k.arrive(&k.me());
    let first = take(&k, &c.x.id, 1, &free()).unwrap();
    assert!(prompt_of(&first).ends_with("the user's"), "{}", prompt_of(&first));
    assert!(prompt_of(&first).contains("the user"), "the head says who wrote it");
    assert_eq!(take(&k, &c.x.id, 1, &free()), None, "one message is attempted at a time");
    report(&k, &c.x.id, 1, &first, Report::Prompted { turn: 1 });
    assert_eq!(take(&k, &c.x.id, 1, &free()), None, "a taken message holds the next");
    report(&k, &c.x.id, 1, &first, Report::Used { turn: 1 });
    let second = take(&k, &c.x.id, 1, &free()).unwrap();
    assert!(prompt_of(&second).ends_with("third level, first"));
    assert!(prompt_of(&second).contains("(teamlead)"), "{}", prompt_of(&second));
    assert_eq!(take(&k, &c.y.id, 1, &free()), None, "nothing waits for another agent");
}

#[test]
fn a_message_waits_while_a_turn_runs_and_a_stop_of_that_turn_is_handed() {
    let k = Keeper::new();
    let c = k.crew();
    k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "next");
    k.arrive(&k.me());
    let stop = order(&k, &c, Kind::Stop, 1, Some(7), None);
    let other = order(&k, &c, Kind::Stop, 1, Some(7), None);
    let handed = take(&k, &c.x.id, 1, &busy(7)).unwrap();
    assert_eq!((handed.what.clone(), handed.action.clone()), (What::Stop { turn: 7 }, format!("order:{stop}")));
    assert_eq!(take(&k, &c.x.id, 1, &busy(7)), None, "a second stop of the turn waits; the message's condition is not met");
    report(&k, &c.x.id, 1, &handed, Report::Interrupted);
    k.on(&k.me(), |d, u| d.turn_ended(u, &Turn { agent: c.x.id.clone(), generation: 1, n: 7 }, TurnEnd::Interrupted, Some(&handed.action), Posts::Unknown));
    assert_eq!(k.row(&k.me(), &stop).state, State::Effect);
    assert_eq!((k.row(&k.me(), &other).state, k.row(&k.me(), &other).reason), (State::Moot, Some(Reason::TurnEnded)));
    assert!(prompt_of(&take(&k, &c.x.id, 1, &free()).unwrap()).ends_with("next"));
}

#[test]
fn an_attempt_shown_not_made_waits_in_its_place_for_a_later_generation() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "again later");
    k.post(&c, lead(&c), Recipient::Agent(c.x.id.clone()), "behind it");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &a, Report::NotWritten(NotWritten::HarnessGone));
    let row = k.row(&k.me(), &thing(&m));
    assert_eq!((row.state, row.not_made, row.handed_to), (State::Waiting, 1, Some(1)));
    let behind = take(&k, &c.x.id, 1, &free()).unwrap();
    assert!(prompt_of(&behind).ends_with("behind it"), "never again to the generation that reported");
    report(&k, &c.x.id, 1, &behind, Report::Prompted { turn: 2 });
    report(&k, &c.x.id, 1, &behind, Report::Used { turn: 2 });
    assert_eq!(take(&k, &c.x.id, 1, &free()), None);
    assert!(prompt_of(&take(&k, &c.x.id, 2, &free()).unwrap()).ends_with("again later"), "the next generation takes it");
}

#[test]
fn a_close_ends_what_waits_and_a_role_message_goes_back_unclaimed() {
    let k = Keeper::new();
    let c = k.crew();
    let to_x = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "to x");
    let to_lead = k.post(&c, worker(&c), Recipient::Teamlead, "to the teamlead");
    k.arrive(&k.me());
    assert_eq!(k.row(&k.me(), &thing(&to_lead)).agent, Some(c.team.lead.id.clone()), "the role's holder is claimed at arrival");
    let answer = order(&k, &c, Kind::Answer, 1, None, Some(1));
    let close_x = order(&k, &c, Kind::Close, 1, None, None);
    assert_eq!(k.row(&k.me(), &close_x).state, State::Waiting);
    assert_eq!((k.row(&k.me(), &thing(&to_x)).state, k.row(&k.me(), &thing(&to_x)).reason), (State::Moot, Some(Reason::AgentClosed)));
    assert_eq!(k.row(&k.me(), &answer).reason, Some(Reason::AgentClosed));
    let late = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "too late");
    k.arrive(&k.me());
    assert_eq!(k.row(&k.me(), &thing(&late)).reason, Some(Reason::AgentClosed), "later arrivals for the agent are moot");

    let lead_close = NewThing { agent: c.team.lead.id.clone(), ..new_close(&k, &c) };
    k.w.n.b.write(&k.me(), |u| k.d().arrive(u, &lead_close)).unwrap();
    let back = k.row(&k.me(), &thing(&to_lead));
    assert_eq!((back.state, back.agent), (State::Unclaimed, None), "not fixed again");
    let a = take(&k, &c.x.id, 1, &busy(3)).unwrap();
    assert_eq!(a.what, What::Close, "a close is handed whatever the situation");
}

fn new_close(k: &Keeper, c: &Crew) -> NewThing {
    NewThing {
        order: Order::Close,
        thing: ThingId::new(),
        origin: Origin::Local,
        by: Sender::System,
        project: k.w.project.clone(),
        intent: Some(c.team.intent.clone()),
        agent: c.x.id.clone(),
        generation: 1,
    }
}

#[test]
fn whoever_sent_it_is_told_once_in_its_place_and_the_system_is_nobody() {
    let k = Keeper::new();
    let c = k.crew();
    let by_user = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "from the user");
    let by_lead = k.post(&c, lead(&c), Recipient::Agent(c.x.id.clone()), "from the teamlead");
    let by_system = k.post(&c, Who::System, Recipient::Agent(c.x.id.clone()), "from workriver");
    k.arrive(&k.me());
    let before = k.w.n.messages().len();
    k.w.n.b.write(&k.me(), |u| k.d().arrive(u, &new_close(&k, &c))).unwrap();
    let notices: Vec<_> = k.w.n.messages().into_iter().skip(before).collect();
    assert_eq!(notices.len(), 2, "{notices:?}");
    assert!(notices.iter().all(|m| m.author == "system" && m.record.is_some()), "{notices:?}");
    let to = |r: &str| notices.iter().filter(|m| m.recipient.as_deref() == Some(r)).count();
    assert_eq!((to("user"), to(c.team.lead.id.as_str())), (1, 1));
    assert!(notices.iter().all(|m| m.intent.as_ref() == Some(&c.team.intent) && m.root.is_none()), "in the message's own place");
    let records: Vec<_> = notices.iter().map(|m| m.record.clone().unwrap()).collect();
    assert!(records.contains(&by_user.to_string()) && records.contains(&by_lead.to_string()) && !records.contains(&by_system.to_string()));
    let kinds: Vec<_> = k.w.n.raw().prepare("SELECT record_kind FROM message WHERE record_kind IS NOT NULL").unwrap().query_map([], |r| r.get::<_, String>(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(kinds, ["delivery_failed", "delivery_failed"]);
}

#[test]
fn a_take_back_ends_what_waits_and_not_what_was_handed() {
    let k = Keeper::new();
    let c = k.crew();
    let handed = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "handed");
    let waiting = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "waiting");
    let unseen = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "taken back before the hand reads it");
    k.arrive(&k.me());
    take(&k, &c.x.id, 1, &free()).unwrap();
    let user = k.w.n.user_of();
    let scope = k.w.n.b.read(|v| workriver::access::chat::scope(k.w.n.b, v, &user.principal(v)?)).unwrap();
    for m in [&handed, &waiting, &unseen] {
        k.w.n.b.write(&Side::Project, |u| k.w.n.chat.request_void(u, &scope, m.clone()).map_err(workriver::access::Error::from)).unwrap();
    }
    assert_eq!(k.on(&k.me(), |d, u| d.take_back(u, &thing(&handed))).0, Some(State::Handed), "the answer is the real state");
    assert_eq!(k.on(&k.me(), |d, u| d.take_back(u, &thing(&waiting))).0, Some(State::TakenBack));
    let first = k.w.n.b.read(|v| k.d().owed(v, &k.me(), &c.x.id, 1)).unwrap().remove(0);
    report(&k, &c.x.id, 1, &first, Report::Prompted { turn: 1 });
    report(&k, &c.x.id, 1, &first, Report::Used { turn: 1 });
    assert_eq!(k.row(&k.me(), &thing(&handed)).state, State::Effect);
    let a = take(&k, &c.x.id, 1, &free());
    assert_eq!(a, None, "the hand reads the take-back first");
    assert_eq!(k.row(&k.me(), &thing(&unseen)).state, State::TakenBack);
}

#[test]
fn the_reaction_to_take_backs_ends_what_waits() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "never mind");
    k.arrive(&k.me());
    let user = k.w.n.user_of();
    let scope = k.w.n.b.read(|v| workriver::access::chat::scope(k.w.n.b, v, &user.principal(v)?)).unwrap();
    k.w.n.b.write(&Side::Project, |u| k.w.n.chat.request_void(u, &scope, m.clone()).map_err(workriver::access::Error::from)).unwrap();
    k.on(&k.me(), |d, u| d.take_backs(u, 50));
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::TakenBack);
}

#[test]
fn a_dead_generation_is_ended_by_its_file_and_its_close_by_the_daemon() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "written?");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    let answer = order(&k, &c, Kind::Answer, 1, None, Some(9));
    let handed_answer = take(&k, &c.x.id, 1, &Situation { free: false, turn: Some(1), open: vec![9] }).unwrap();
    assert_eq!(handed_answer.action, format!("order:{answer}"));
    let done = k.on(&k.me(), |d, u| d.dead(u, &c.x.id, 1, &|d| if d.kind == Kind::Message { File::Marked } else { File::NoMark }));
    assert!(done.sweep.is_empty());
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Unknown);
    assert_eq!(k.row(&k.me(), &answer).reason, Some(Reason::RequestEnded));
    let _ = a;

    let close = order(&k, &c, Kind::Close, 1, None, None);
    let done = k.on(&k.me(), |d, u| d.dead(u, &c.x.id, 1, &|_| File::Unreadable));
    assert!(done.sweep.is_empty(), "the reading of the file hands nothing");
    let done = k.on(&k.me(), |d, u| d.daemon_take(u, &c.x.id, 1));
    assert_eq!(done.sweep, [workriver::delivery::Sweep { agent: c.x.id.clone(), generation: 1, action: format!("close:{close}") }], "the daemon makes the close's attempt, swept under its action id");
    assert_eq!((k.row(&k.me(), &close).state, k.row(&k.me(), &close).handed_to), (State::Handed, Some(1)));
    k.on(&k.me(), |d, u| d.swept(u, &c.x.id, 1, &format!("close:{close}")));
    assert_eq!(k.row(&k.me(), &close).state, State::Effect);
}

#[test]
fn owed_gives_what_was_handed_to_the_generation_close_first() {
    let k = Keeper::new();
    let c = k.crew();
    k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "in progress");
    k.arrive(&k.me());
    let m = take(&k, &c.x.id, 1, &free()).unwrap();
    let close = order(&k, &c, Kind::Close, 1, None, None);
    let cl = take(&k, &c.x.id, 1, &free()).unwrap();
    assert_eq!(cl.action, format!("close:{close}"), "a close's action id names its delivery");
    let owed = k.w.n.b.read(|v| k.d().owed(v, &k.me(), &c.x.id, 1)).unwrap();
    assert_eq!(owed, vec![cl.clone(), m.clone()]);
    assert!(k.w.n.b.read(|v| k.d().owed(v, &k.me(), &c.x.id, 2)).unwrap().is_empty());
    k.on(&k.me(), |d, u| d.closed(u, &c.x.id, 1));
    assert_eq!(k.row(&k.me(), &close).state, State::Effect);
}

#[test]
fn a_post_without_a_place_goes_where_the_message_of_its_turn_is() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "please answer");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &a, Report::Prompted { turn: 5 });
    let turn = Turn { agent: c.x.id.clone(), generation: 1, n: 5 };
    let bound = k.w.n.b.read(|v| k.d().bound(v, &k.me(), &turn)).unwrap();
    assert_eq!(bound, Some(m.clone()));
    let scope = k.w.n.b.read(|v| workriver::access::chat::scope_of(k.w.n.b, v, &c.x, None)).unwrap();
    let place = k.w.n.b.read(|v| workriver::access::chat::post_place(k.w.n.chat, v, &scope, None, bound.as_ref())).unwrap();
    assert_eq!(place.root, None);
    let other = Turn { n: 6, ..turn };
    assert_eq!(k.w.n.b.read(|v| k.d().bound(v, &k.me(), &other)).unwrap(), None);
    k.on(&k.me(), |d, u| d.turn_ended(u, &Turn { agent: c.x.id.clone(), generation: 1, n: 5 }, TurnEnd::Finished, None, Posts::Complete));
    let row = k.row(&k.me(), &thing(&m));
    assert_eq!((row.state, row.reason), (State::NoEffect, Some(Reason::NoOutput)));
    assert_eq!(row.reply, Some(workriver_chat::Reply::NotAnswered));
}

#[test]
fn arrival_looks_from_the_start_once_when_its_bound_is_emptied() {
    let k = Keeper::new();
    let c = k.crew();
    for i in 0..3 {
        k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), &format!("m{i}"));
        k.post(&c, worker(&c), Recipient::Agent(c.x.id.clone()), &format!("w{i}"));
    }
    k.arrive(&k.me());
    let count = || k.w.n.raw().query_row("SELECT count(*) FROM delivery", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count(), 6);
    k.w.n.raw().execute("DELETE FROM delivery_seen", []).unwrap();
    k.arrive(&k.me());
    assert_eq!(count(), 6, "what had arrived is found, not made twice");
    assert!(k.w.n.b.is_derived("delivery_seen"));
}

#[test]
fn a_waiting_answer_or_stop_goes_with_the_harness_and_a_message_stays() {
    // One entry for "the harness of this generation is gone", whichever way it is known: the
    // sidecar's `stopped`, its `closed`, or the generation known dead. A message waits for the
    // agent, unless the agent is closed (`closed`).
    type Gone = fn(&Keeper, &AgentId);
    let ways: [(&str, Gone); 3] = [
        ("stopped", |k, a| drop(k.on(&k.me(), |d, u| d.harness_gone(u, a, 1)))),
        ("closed", |k, a| drop(k.on(&k.me(), |d, u| d.closed(u, a, 1)))),
        ("dead", |k, a| drop(k.on(&k.me(), |d, u| d.dead(u, a, 1, &|_| File::NoMark)))),
    ];
    for (how, gone) in ways {
        let k = Keeper::new();
        let c = k.crew();
        let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "stays");
        k.arrive(&k.me());
        let answer = order(&k, &c, Kind::Answer, 1, None, Some(1));
        let stop = order(&k, &c, Kind::Stop, 1, Some(2), None);
        gone(&k, &c.x.id);
        assert_eq!(k.row(&k.me(), &answer).reason, Some(Reason::RequestEnded), "{how}");
        assert_eq!(k.row(&k.me(), &stop).reason, Some(Reason::TurnEnded), "{how}");
        let message = k.row(&k.me(), &thing(&m));
        if how == "closed" {
            // The agent is closed, as for a close that arrived: what waits for it is `moot`.
            assert_eq!((message.state, message.reason), (State::Moot, Some(Reason::AgentClosed)), "{how}");
        } else {
            assert_eq!(message.state, State::Waiting, "{how}: a message waits for the agent, not a generation");
        }
    }
}

#[test]
fn a_stopped_harness_leaves_its_close_to_its_own_evidence() {
    // The harness stopped; the close is about its processes, which may outlive it: the
    // sidecar's `closed`, or the daemon's sweep of a dead generation, decides.
    let k = Keeper::new();
    let c = k.crew();
    let close = order(&k, &c, Kind::Close, 1, None, None);
    k.on(&k.me(), |d, u| d.harness_gone(u, &c.x.id, 1));
    assert_eq!(k.row(&k.me(), &close).state, State::Waiting);
    k.on(&k.me(), |d, u| d.closed(u, &c.x.id, 1));
    assert_eq!(k.row(&k.me(), &close).state, State::Effect);
}

// The histories of the architecture review, one case each.

#[test]
fn both_sides_kept_on_one_machine_each_come_to_know_what_names_them() {
    // One database keeps the page machine's side (the manager's) and its own (its team's);
    // both read what was written in P. Each side's bound is its own.
    for project_first in [true, false] {
        let k = Keeper::new();
        let c = k.crew();
        let to_x = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "to the worker");
        let to_manager = k.post(&c, Who::Human, Recipient::Manager, "to the manager");
        let to_x_again = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "to the worker again");
        let sides = if project_first { [Side::Project, k.me()] } else { [k.me(), Side::Project] };
        for side in &sides {
            k.arrive(side);
        }
        assert_eq!(k.row(&k.me(), &thing(&to_x)).state, State::Waiting);
        assert_eq!(k.row(&k.me(), &thing(&to_x_again)).state, State::Waiting);
        assert_eq!(k.row(&Side::Project, &thing(&to_manager)).agent, Some(k.w.manager.id.clone()));
    }
}

#[test]
fn a_role_message_that_came_back_is_handed_to_the_next_holder_at_any_generation() {
    let k = Keeper::new();
    let c = k.crew();
    let lead = c.team.lead.id.clone();
    k.objects.with(|m| m.present.insert(lead.clone(), 5));
    let m = k.post(&c, worker(&c), Recipient::Teamlead, "for whoever leads");
    k.arrive(&k.me());
    let a = take(&k, &lead, 5, &free()).unwrap();
    report(&k, &lead, 5, &a, Report::NotWritten(NotWritten::HarnessGone));
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Waiting);
    // The holder is closed: the message goes back, its object not fixed again.
    let close = NewThing { agent: lead.clone(), generation: 5, ..new_close(&k, &c) };
    k.w.n.b.write(&k.me(), |u| k.d().arrive(u, &close)).unwrap();
    let back = k.row(&k.me(), &thing(&m));
    assert_eq!((back.state, back.agent, back.not_made), (State::Unclaimed, None, 1), "its count stays");
    // Another agent holds the role, at its first generation.
    k.objects.with(|m| m.teamlead = Some(c.y.id.clone()));
    k.on(&k.me(), |d, u| d.claim(u, &Recipient::Teamlead, &k.w.project, Some(&c.team.intent)));
    let got = take(&k, &c.y.id, 1, &free()).expect("the next holder is handed it");
    assert!(prompt_of(&got).ends_with("for whoever leads"));
}

#[test]
fn a_handed_stop_is_not_ended_by_the_end_of_its_turn() {
    // The turn ended before the interrupt was written; its end names no stop.
    let k = Keeper::new();
    let c = k.crew();
    let stop = order(&k, &c, Kind::Stop, 1, Some(3), None);
    let a = take(&k, &c.x.id, 1, &busy(3)).unwrap();
    k.objects.with(|m| m.turns_ended.insert((c.x.id.clone(), 1, 3)));
    k.on(&k.me(), |d, u| d.turn_ended(u, &Turn { agent: c.x.id.clone(), generation: 1, n: 3 }, TurnEnd::Finished, None, Posts::Unknown));
    assert_eq!(k.row(&k.me(), &stop).state, State::Handed);
    report(&k, &c.x.id, 1, &a, Report::AlreadyEnded);
    let row = k.row(&k.me(), &stop);
    assert_eq!((row.state, row.reason), (State::Moot, Some(Reason::TurnEnded)));
}

#[test]
fn a_stop_in_two_steps_and_the_end_of_its_turn_decides_one_whose_interrupt_was_written() {
    let k = Keeper::new();
    let c = k.crew();
    let turn = |n| Turn { agent: c.x.id.clone(), generation: 1, n };
    // Written, then the harness went and the turn's end was not seen: not knowable.
    let first = order(&k, &c, Kind::Stop, 1, Some(3), None);
    let second = order(&k, &c, Kind::Stop, 1, Some(3), None);
    let a = take(&k, &c.x.id, 1, &busy(3)).unwrap();
    report(&k, &c.x.id, 1, &a, Report::Interrupted);
    assert_eq!(k.row(&k.me(), &first).state, State::Taken, "the first step: the interrupt was written");
    assert_eq!(take(&k, &c.x.id, 1, &busy(3)), None, "a taken stop holds the turn's next");
    k.on(&k.me(), |d, u| d.turn_ended(u, &turn(3), TurnEnd::Unknown, None, Posts::Unknown));
    assert_eq!(k.row(&k.me(), &first).state, State::Unknown);
    assert_eq!(k.row(&k.me(), &second).reason, Some(Reason::TurnEnded));
    // Written, and the turn finished another way: known not true.
    let late = order(&k, &c, Kind::Stop, 1, Some(4), None);
    let a = take(&k, &c.x.id, 1, &busy(4)).unwrap();
    report(&k, &c.x.id, 1, &a, Report::Interrupted);
    k.on(&k.me(), |d, u| d.turn_ended(u, &turn(4), TurnEnd::Finished, None, Posts::Unknown));
    let row = k.row(&k.me(), &late);
    assert_eq!((row.state, row.reason), (State::NoEffect, Some(Reason::EndedOtherwise)));
}

#[test]
fn a_dead_generation_ends_what_waits_of_it_in_the_same_call() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "waits for the agent");
    k.arrive(&k.me());
    let answer = order(&k, &c, Kind::Answer, 1, None, Some(1));
    let stop = order(&k, &c, Kind::Stop, 1, Some(2), None);
    let close = order(&k, &c, Kind::Close, 1, None, None);
    let again = order(&k, &c, Kind::Close, 1, None, None);
    k.on(&k.me(), |d, u| d.dead(u, &c.x.id, 1, &|_| File::NoMark));
    let done = k.on(&k.me(), |d, u| d.daemon_take(u, &c.x.id, 1));
    assert_eq!((k.row(&k.me(), &answer).state, k.row(&k.me(), &answer).reason), (State::Moot, Some(Reason::AgentClosed)), "the first reason of 4.1: its close had arrived");
    assert_eq!(k.row(&k.me(), &stop).state, State::Moot);
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Moot, "the close's arrival ended it");
    assert_eq!(k.row(&k.me(), &close).state, State::Handed, "the daemon's attempt");
    assert_eq!(k.row(&k.me(), &again).state, State::Waiting, "one close of a generation at a time");
    assert_eq!(done.sweep, [workriver::delivery::Sweep { agent: c.x.id.clone(), generation: 1, action: format!("close:{close}") }]);
}

#[test]
fn what_waits_of_a_dead_generation_goes_with_it_without_a_close() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "waits for the agent");
    k.arrive(&k.me());
    let answer = order(&k, &c, Kind::Answer, 1, None, Some(1));
    let stop = order(&k, &c, Kind::Stop, 1, Some(2), None);
    let done = k.on(&k.me(), |d, u| d.dead(u, &c.x.id, 1, &|_| File::NoMark));
    assert_eq!((k.row(&k.me(), &answer).state, k.row(&k.me(), &answer).reason), (State::Moot, Some(Reason::RequestEnded)));
    assert_eq!((k.row(&k.me(), &stop).state, k.row(&k.me(), &stop).reason), (State::Moot, Some(Reason::TurnEnded)));
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Waiting, "a message waits for the agent, not a generation");
    assert!(done.sweep.is_empty());
}

#[test]
fn already_ended_after_a_close_was_read_first_is_the_close() {
    let k = Keeper::new();
    let c = k.crew();
    let stop = order(&k, &c, Kind::Stop, 1, Some(3), None);
    let a = take(&k, &c.x.id, 1, &busy(3)).unwrap();
    order(&k, &c, Kind::Close, 1, None, None);
    report(&k, &c.x.id, 1, &a, Report::AlreadyEnded);
    let row = k.row(&k.me(), &stop);
    assert_eq!((row.state, row.reason), (State::Moot, Some(Reason::AgentClosed)));
}

#[test]
fn a_report_a_kind_cannot_have_changes_nothing() {
    let k = Keeper::new();
    let c = k.crew();
    let close = order(&k, &c, Kind::Close, 1, None, None);
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &a, Report::NotWritten(NotWritten::HarnessGone));
    assert_eq!(k.row(&k.me(), &close).state, State::Handed, "a close has no 'harness gone': with the harness gone it reports closed");
    k.on(&k.me(), |d, u| d.closed(u, &c.x.id, 1));
    assert_eq!(k.row(&k.me(), &close).state, State::Effect);
}

#[test]
fn a_close_whose_take_back_was_asked_is_not_made_by_the_daemon() {
    let k = Keeper::new();
    let c = k.crew();
    let close = order(&k, &c, Kind::Close, 1, None, None);
    k.objects.with(|m| m.void.insert(close.clone()));
    k.on(&k.me(), |d, u| d.dead(u, &c.x.id, 1, &|_| File::NoMark));
    let done = k.on(&k.me(), |d, u| d.daemon_take(u, &c.x.id, 1));
    assert_eq!(k.row(&k.me(), &close).state, State::TakenBack, "every hand reads the take-back first");
    assert!(done.sweep.is_empty());
}

#[test]
fn a_return_into_waiting_finds_its_object_first() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, worker(&c), Recipient::Agent(c.x.id.clone()), "handed, then the agent closed");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    order(&k, &c, Kind::Close, 1, None, None);
    let before = k.w.n.messages().len();
    report(&k, &c.x.id, 1, &a, Report::NotWritten(NotWritten::CannotRead));
    let row = k.row(&k.me(), &thing(&m));
    assert_eq!((row.state, row.reason), (State::Moot, Some(Reason::AgentClosed)));
    assert_eq!(k.w.n.messages().len(), before + 1, "its sender is told");
}

#[test]
fn every_bounded_pass_of_the_take_back_reaction_makes_progress() {
    let k = Keeper::new();
    let c = k.crew();
    k.objects.with(|m| m.teamlead = None);
    let ms: Vec<_> = (0..2).map(|i| k.post(&c, Who::Human, Recipient::Teamlead, &format!("withdrawn {i}"))).collect();
    k.arrive(&k.me());
    let n = &k.w.n;
    let user = n.user_of();
    let scope = n.b.read(|v| workriver::access::chat::scope(n.b, v, &user.principal(v)?)).unwrap();
    for m in &ms {
        n.b.write(&Side::Project, |u| n.chat.request_void(u, &scope, m.clone()).map_err(workriver::access::Error::from)).unwrap();
    }
    for _ in 0..3 {
        k.on(&k.me(), |d, u| d.take_backs(u, 1));
    }
    for m in &ms {
        assert_eq!(k.row(&k.me(), &thing(m)).state, State::TakenBack);
    }
}

#[test]
fn a_reply_known_is_not_replaced_by_weaker_evidence() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "reply?");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &a, Report::Prompted { turn: 5 });
    let turn = Turn { agent: c.x.id.clone(), generation: 1, n: 5 };
    k.on(&k.me(), |d, u| d.turn_ended(u, &turn, TurnEnd::Finished, None, Posts::Complete));
    assert_eq!(k.row(&k.me(), &thing(&m)).reply, Some(workriver_chat::Reply::NotAnswered));
    k.on(&k.me(), |d, u| d.turn_ended(u, &turn, TurnEnd::Finished, None, Posts::Unknown));
    assert_eq!(k.row(&k.me(), &thing(&m)).reply, Some(workriver_chat::Reply::NotAnswered), "a replay knows less");
}

#[test]
fn a_report_that_is_not_the_evidence_of_a_row_from_that_state_changes_nothing() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "echoed");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &a, Report::Prompted { turn: 2 });
    report(&k, &c.x.id, 1, &a, Report::Refused);
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Taken, "a refusal is row 14's evidence from handed only");
    report(&k, &c.x.id, 1, &a, Report::Used { turn: 2 });
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Effect);
}

#[test]
fn a_turn_two_messages_were_taken_in_names_no_place() {
    let k = Keeper::new();
    let c = k.crew();
    k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "first");
    k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "joins the turn");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &a, Report::Prompted { turn: 5 });
    report(&k, &c.x.id, 1, &a, Report::Used { turn: 5 });
    let b = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &b, Report::Prompted { turn: 5 });
    let turn = Turn { agent: c.x.id.clone(), generation: 1, n: 5 };
    assert_eq!(k.w.n.b.read(|v| k.d().bound(v, &k.me(), &turn)).unwrap(), None, "only with certainty");
}

#[test]
fn an_end_whose_notice_has_no_place_in_this_copy_is_not_yet_and_writes_nothing() {
    // A copy of P that lacks the intent's row for a while (a whole-content replace): the
    // notice's place cannot be resolved here, so the event answers 'not yet', not a fault,
    // and writes nothing; when the row is back, the same event writes the end and its notice
    // in one unit.
    let k = Keeper::new();
    let c = k.crew();
    k.objects.with(|m| m.teamlead = None);
    let m = k.post(&c, Who::Human, Recipient::Teamlead, "for a team whose row goes for a while");
    k.arrive(&k.me());
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Unclaimed);
    let raw = k.w.n.raw();
    raw.execute("CREATE TABLE intent_kept AS SELECT * FROM intent WHERE id = ?1", [c.team.intent.as_str()]).unwrap();
    raw.execute("DELETE FROM intent WHERE id = ?1", [c.team.intent.as_str()]).unwrap();
    let of = workriver::delivery::Of::Role { role: Recipient::Teamlead, project: k.w.project.clone(), intent: Some(c.team.intent.clone()) };
    let failed = |k: &Keeper| k.w.n.messages().into_iter().filter(|n| n.kind == "delivery_failed").count();
    assert!(matches!(k.try_on(&k.me(), |d, u| d.gone(u, &of, Reason::IntentAbandoned)), Err(Error::NotYet(_))), "not yet, not a fault");
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Unclaimed, "the end is not written");
    assert_eq!(failed(&k), 0);
    raw.execute_batch("INSERT INTO intent SELECT * FROM intent_kept; DROP TABLE intent_kept;").unwrap();
    k.w.n.b.write(&k.me(), |u| k.d().gone(u, &of, Reason::IntentAbandoned)).unwrap();
    let row = k.row(&k.me(), &thing(&m));
    assert_eq!((row.state, row.reason), (State::Moot, Some(Reason::IntentAbandoned)));
    assert_eq!(failed(&k), 1);
}

// The security review's histories, and decision 127.

fn failed_notices(k: &Keeper) -> Vec<node::stand::Msg> {
    k.w.n.messages().into_iter().filter(|m| m.kind == "delivery_failed").collect()
}

#[test]
fn a_message_s_notice_is_in_its_own_thread() {
    let k = Keeper::new();
    let c = k.crew();
    let root = k.post(&c, Who::Human, Recipient::Teamlead, "a thread");
    let m = k.post_at(&c.team.intent, Some(&root), None, Who::Human, Recipient::Agent(c.x.id.clone()), "in it");
    k.arrive(&k.me());
    k.w.n.b.write(&k.me(), |u| k.d().arrive(u, &new_close(&k, &c))).unwrap();
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Moot);
    let n = failed_notices(&k);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!((n[0].intent.as_ref(), n[0].root.as_ref(), n[0].record.as_deref()), (Some(&c.team.intent), Some(&root), Some(m.as_str())));
}

#[test]
fn an_answer_s_notice_is_in_the_thread_of_the_card_it_answers() {
    let k = Keeper::new();
    let c = k.crew();
    let root = k.post(&c, Who::Human, Recipient::Teamlead, "a thread");
    let card = k.post_at(&c.team.intent, Some(&root), None, Who::System, Recipient::Human, "approve?");
    let answer = NewThing { order: Order::Answer { request: 3, card: card.clone() }, by: Sender::User, origin: Origin::Row, ..new_close(&k, &c) };
    k.w.n.b.write(&k.me(), |u| k.d().arrive(u, &answer)).unwrap();
    k.on(&k.me(), |d, u| d.gone(u, &workriver::delivery::Of::Request { agent: c.x.id.clone(), generation: 1, request: 3 }, Reason::RequestEnded));
    assert_eq!(k.row(&k.me(), &answer.thing).state, State::Moot);
    let n = failed_notices(&k);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!((n[0].intent.as_ref(), n[0].root.as_ref()), (Some(&c.team.intent), Some(&root)), "where the card is, not the intent's channel");
}

#[test]
fn a_stop_s_notice_is_in_the_channel_where_its_agent_is() {
    let k = Keeper::new();
    let c = k.crew();
    let stop = order(&k, &c, Kind::Stop, 1, Some(4), None);
    k.on(&k.me(), |d, u| d.gone(u, &workriver::delivery::Of::Turn { agent: c.x.id.clone(), generation: 1, turn: 4 }, Reason::TurnEnded));
    assert_eq!(k.row(&k.me(), &stop).state, State::Moot);
    let n = failed_notices(&k);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!((n[0].intent.as_ref(), n[0].root.as_ref()), (Some(&c.team.intent), None), "the agent's intent's channel, in no thread");
}

#[test]
fn a_close_of_a_manager_has_its_notice_in_the_project_s_channel() {
    let k = Keeper::new();
    let c = k.crew();
    // A close of a generation the manager no longer runs: moot at arrival.
    let close = NewThing { by: Sender::User, intent: None, agent: k.w.manager.id.clone(), generation: 2, ..new_close(&k, &c) };
    k.w.n.b.write(&Side::Project, |u| k.d().arrive(u, &close)).unwrap();
    assert_eq!((k.row(&Side::Project, &close.thing).state, k.row(&Side::Project, &close.thing).reason), (State::Moot, Some(Reason::AgentRestarted)));
    let n = failed_notices(&k);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!((n[0].intent.as_ref(), n[0].root.as_ref()), (None, None), "the project's channel, in no thread");
}

#[test]
fn every_entry_writes_in_the_caller_s_unit() {
    // The consumer checks its binding in the unit; when that check fails after the entry,
    // nothing the entry wrote stays.
    let k = Keeper::new();
    let c = k.crew();
    let refused = || workriver_unit::Fault::new(workriver_unit::FaultKind::Refused, "the binding changed");
    // A close's arrival writes its row in the unit, and its row is all there is of it: it goes
    // with a roll back, and what waits for its agent with it.
    let closes = |k: &Keeper| k.w.n.raw().query_row("SELECT count(*) FROM delivery WHERE kind = 'close'", [], |r| r.get::<_, i64>(0)).unwrap();
    let first = new_close(&k, &c);
    let r = k.w.n.b.write(&k.me(), |u| {
        k.d().arrive(u, &first)?;
        Err::<(), Error>(refused().into())
    });
    assert!(r.is_err());
    assert!(k.w.n.b.read(|v| k.d().delivery(v, &k.me(), &first.thing)).unwrap().is_none(), "the close's row is gone");
    assert_eq!(closes(&k), 0, "and nothing of the close stays");
    let close = order(&k, &c, Kind::Close, 1, None, None);
    assert_eq!(closes(&k), 1, "committed, the close is there");
    let r = k.w.n.b.write(&k.me(), |u| {
        let (ask, _) = k.d().take(u, &c.x.id, 1, &free(), &all())?;
        assert!(ask.is_some());
        Err::<(), Error>(refused().into())
    });
    assert!(r.is_err());
    assert_eq!(k.row(&k.me(), &close).state, State::Waiting, "the hand was not committed");
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    let r = k.w.n.b.write(&k.me(), |u| {
        k.d().closed(u, &c.x.id, 1)?;
        Err::<(), Error>(refused().into())
    });
    assert!(r.is_err());
    assert_eq!(k.row(&k.me(), &close).state, State::Handed);
    let _ = a;
    k.on(&k.me(), |d, u| d.closed(u, &c.x.id, 1));
    assert_eq!(k.row(&k.me(), &close).state, State::Effect);
}

#[test]
fn a_close_s_report_is_of_its_own_delivery_and_closed_settles_every_close_of_the_generation() {
    let k = Keeper::new();
    let c = k.crew();
    let first = order(&k, &c, Kind::Close, 1, None, None);
    let second = order(&k, &c, Kind::Close, 1, None, None);
    let third = order(&k, &c, Kind::Close, 1, None, None);
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    assert_eq!(a.action, format!("close:{first}"));
    report(&k, &c.x.id, 1, &a, Report::NotWritten(NotWritten::CannotRead));
    assert_eq!(k.row(&k.me(), &first).state, State::Waiting);
    let b = take(&k, &c.x.id, 1, &free()).unwrap();
    assert_eq!(b.action, format!("close:{second}"), "the generation that could not read the first is not given it again");
    // The first's outcome given again from the sidecar's record: evidence about the first only.
    report(&k, &c.x.id, 1, &a, Report::NotWritten(NotWritten::CannotRead));
    assert_eq!(k.row(&k.me(), &second).state, State::Handed, "another close's attempt is not touched");
    k.on(&k.me(), |d, u| d.closed(u, &c.x.id, 1));
    for t in [&first, &second, &third] {
        assert_eq!(k.row(&k.me(), t).state, State::Effect);
    }
}

#[test]
fn a_post_after_the_end_of_its_turn_makes_the_reply_answered() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "answer me");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &a, Report::Prompted { turn: 5 });
    let turn = Turn { agent: c.x.id.clone(), generation: 1, n: 5 };
    k.on(&k.me(), |d, u| d.turn_ended(u, &turn, TurnEnd::Finished, None, Posts::Unknown));
    assert_eq!(k.row(&k.me(), &thing(&m)).reply, Some(workriver_chat::Reply::Ended));
    k.post_at(&c.team.intent, None, Some(&turn), worker_x(&c), Recipient::Human, "the answer, seen late");
    k.on(&k.me(), |d, u| d.posted(u, &turn));
    assert_eq!(k.row(&k.me(), &thing(&m)).reply, Some(workriver_chat::Reply::Answered));
}

fn worker_x(c: &Crew) -> Who {
    Who::Agent { id: c.x.id.clone(), role: Role::Worker }
}

#[test]
fn a_stop_given_while_another_is_in_progress_waits_again() {
    let k = Keeper::new();
    let c = k.crew();
    let stop = order(&k, &c, Kind::Stop, 1, Some(3), None);
    let a = take(&k, &c.x.id, 1, &busy(3)).unwrap();
    report(&k, &c.x.id, 1, &a, Report::NotWritten(NotWritten::InProgress));
    let row = k.row(&k.me(), &stop);
    assert_eq!((row.state, row.not_made, row.handed_to), (State::Waiting, 1, Some(1)), "row 14a: no attempt was made");
}

#[test]
fn a_stop_read_after_a_close_is_moot_by_the_close() {
    let k = Keeper::new();
    let c = k.crew();
    let stop = order(&k, &c, Kind::Stop, 1, Some(3), None);
    let a = take(&k, &c.x.id, 1, &busy(3)).unwrap();
    report(&k, &c.x.id, 1, &a, Report::NotWritten(NotWritten::Closed));
    let row = k.row(&k.me(), &stop);
    assert_eq!((row.state, row.reason), (State::Moot, Some(Reason::AgentClosed)));
}

#[test]
fn the_end_of_a_turn_is_evidence_about_that_turn_only() {
    // A read seeks by what its evidence is about: a stop of another turn is not touched.
    let k = Keeper::new();
    let c = k.crew();
    let this = order(&k, &c, Kind::Stop, 1, Some(3), None);
    let other = order(&k, &c, Kind::Stop, 1, Some(9), None);
    k.on(&k.me(), |d, u| d.turn_ended(u, &Turn { agent: c.x.id.clone(), generation: 1, n: 3 }, TurnEnd::Finished, None, Posts::Unknown));
    assert_eq!(k.row(&k.me(), &this).state, State::Moot);
    assert_eq!(k.row(&k.me(), &other).state, State::Waiting);
}

// Fix round 2: whole or not at all; an attempt's record of its own; the generation closed;
// the turn an echo names; a certain reply.

/// Takes a message's row away behind the store's back (a copy of P during a whole-content
/// replace), or puts it back.
fn set_present(k: &Keeper, m: &workriver::ids::MessageId, present: bool) {
    let raw = k.w.n.raw();
    raw.execute("CREATE TABLE IF NOT EXISTS message_away AS SELECT * FROM message WHERE 0", []).unwrap();
    let (from, to) = if present { ("message_away", "message") } else { ("message", "message_away") };
    raw.execute(&format!("INSERT INTO {to} SELECT * FROM {from} WHERE id = ?1"), [m.as_str()]).unwrap();
    raw.execute(&format!("DELETE FROM {from} WHERE id = ?1"), [m.as_str()]).unwrap();
}

#[test]
fn an_event_that_ends_another_delivery_whose_notice_cannot_be_placed_is_not_applied_at_all() {
    // Two answers to one request; the first is answered while the card of the request is not
    // in this copy: the second, settled by it, has no place for its notice. The report is not
    // applied at all (the first stays handed); given again once the card is back, both end.
    let k = Keeper::new();
    let c = k.crew();
    let card = card(&k, &c);
    let first = NewThing { order: Order::Answer { request: 4, card: card.clone() }, by: Sender::User, origin: Origin::Row, ..new_close(&k, &c) };
    let second = NewThing { thing: ThingId::new(), ..first.clone() };
    k.on(&k.me(), |d, u| d.arrive(u, &first));
    k.on(&k.me(), |d, u| d.arrive(u, &second));
    let a = take(&k, &c.x.id, 1, &Situation { free: false, turn: None, open: vec![4] }).unwrap();
    set_present(&k, &card, false);
    let r = k.try_on(&k.me(), |d, u| d.report(u, &c.x.id, 1, &a.action, Report::Answered));
    assert!(matches!(r, Err(Error::NotYet(_))), "{r:?}");
    assert_eq!((k.row(&k.me(), &first.thing).state, k.row(&k.me(), &second.thing).state), (State::Handed, State::Waiting), "nothing of it was written");
    set_present(&k, &card, true);
    report(&k, &c.x.id, 1, &a, Report::Answered);
    assert_eq!(k.row(&k.me(), &first.thing).state, State::Effect);
    assert_eq!((k.row(&k.me(), &second.thing).state, k.row(&k.me(), &second.thing).reason), (State::Moot, Some(Reason::AlreadyAnswered)));
    assert_eq!(failed_notices(&k).len(), 1);
}

#[test]
fn a_notice_whose_thread_root_is_not_here_yet_is_not_yet_and_a_fault_is_none() {
    // The message is here, the root of its thread not: its notice's whole place is resolved
    // before anything is written.
    let k = Keeper::new();
    let c = k.crew();
    let root = k.post(&c, Who::Human, Recipient::Teamlead, "a thread");
    let m = k.post_at(&c.team.intent, Some(&root), None, Who::Human, Recipient::Agent(c.x.id.clone()), "in it");
    k.arrive(&k.me());
    set_present(&k, &root, false);
    let r = k.try_on(&k.me(), |d, u| d.arrive(u, &new_close(&k, &c)));
    assert!(matches!(r, Err(Error::NotYet(_))), "{r:?}");
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Waiting);
    set_present(&k, &root, true);
    k.on(&k.me(), |d, u| d.arrive(u, &new_close(&k, &c)));
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Moot);
    assert_eq!(failed_notices(&k)[0].root.as_ref(), Some(&root));
}

#[test]
fn a_notice_to_an_agent_whose_row_is_not_here_yet_is_not_yet() {
    // The teamlead's stop of a worker is ended by a close; the notice goes to the teamlead,
    // whose row this copy does not hold for a while: its routing cannot be resolved here.
    let k = Keeper::new();
    let c = k.crew();
    let lead = c.team.lead.id.clone();
    let stop = NewThing { order: Order::Stop { turn: 3 }, by: Sender::Agent(lead.clone()), ..new_close(&k, &c) };
    k.on(&k.me(), |d, u| d.arrive(u, &stop));
    let raw = k.w.n.raw();
    raw.execute("CREATE TABLE agent_away AS SELECT * FROM agent WHERE id = ?1", [lead.as_str()]).unwrap();
    raw.execute("DELETE FROM agent WHERE id = ?1", [lead.as_str()]).unwrap();
    let close = new_close(&k, &c);
    assert!(matches!(k.try_on(&k.me(), |d, u| d.arrive(u, &close)), Err(Error::NotYet(_))));
    assert_eq!(k.row(&k.me(), &stop.thing).state, State::Waiting, "nothing of the close was written");
    raw.execute_batch("INSERT INTO agent SELECT * FROM agent_away; DROP TABLE agent_away;").unwrap();
    k.on(&k.me(), |d, u| d.arrive(u, &close));
    assert_eq!(k.row(&k.me(), &stop.thing).state, State::Moot);
    assert_eq!(failed_notices(&k).len(), 1);
}

#[test]
fn owed_is_every_request_whole_or_not_yet() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "handed, then its row goes for a while");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    set_present(&k, &m, false);
    let r = k.w.n.b.read(|v| k.d().owed(v, &k.me(), &c.x.id, 1));
    assert!(matches!(r, Err(Error::NotYet(_))), "never a shorter list: {r:?}");
    set_present(&k, &m, true);
    assert_eq!(k.w.n.b.read(|v| k.d().owed(v, &k.me(), &c.x.id, 1)).unwrap(), vec![a]);
}

#[test]
fn an_attempt_not_made_stays_known_for_its_agent_when_the_holder_changes() {
    // The teamlead's generation 5 could not read a role's message; a close of that
    // generation arrives (the message goes back unclaimed) and is taken back before it is
    // handed; the same holder claims it again. Its generation 5 is not given it again; its
    // next generation, or another holder at once, is.
    let k = Keeper::new();
    let c = k.crew();
    let lead = c.team.lead.id.clone();
    k.objects.with(|m| m.present.insert(lead.clone(), 5));
    let m = k.post(&c, worker(&c), Recipient::Teamlead, "for whoever leads");
    k.arrive(&k.me());
    let a = take(&k, &lead, 5, &free()).unwrap();
    report(&k, &lead, 5, &a, Report::NotWritten(NotWritten::CannotRead));
    let close = NewThing { agent: lead.clone(), generation: 5, by: Sender::User, origin: Origin::Row, ..new_close(&k, &c) };
    k.on(&k.me(), |d, u| d.arrive(u, &close));
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Unclaimed);
    k.objects.with(|o| o.void.insert(close.thing.clone()));
    k.on(&k.me(), |d, u| d.take_back(u, &close.thing));
    k.on(&k.me(), |d, u| d.claim(u, &Recipient::Teamlead, &k.w.project, Some(&c.team.intent)));
    assert_eq!(k.row(&k.me(), &thing(&m)).agent, Some(lead.clone()));
    assert_eq!(take(&k, &lead, 5, &free()), None, "never again to the generation that reported");
    k.objects.with(|o| o.present.insert(lead.clone(), 6));
    assert!(take(&k, &lead, 6, &free()).is_some(), "its next generation takes it");
}

#[test]
fn closed_settles_every_close_of_the_generation_that_waits_too() {
    // The sidecar closed its harness on its own path: no close was handed.
    let k = Keeper::new();
    let c = k.crew();
    let first = order(&k, &c, Kind::Close, 1, None, None);
    let second = order(&k, &c, Kind::Close, 1, None, None);
    k.on(&k.me(), |d, u| d.closed(u, &c.x.id, 1));
    for t in [&first, &second] {
        assert_eq!(k.row(&k.me(), t).state, State::Effect);
    }
}

#[test]
fn a_late_echo_after_in_doubt_binds_its_turn_and_used_must_name_that_turn() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "in doubt");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &a, Report::InDoubt);
    report(&k, &c.x.id, 1, &a, Report::Prompted { turn: 7 });
    let row = k.row(&k.me(), &thing(&m));
    assert_eq!((row.state, row.taken_in), (State::Unknown, Some(7)), "the echo's turn is known while the end stays unknown");
    let turn = Turn { agent: c.x.id.clone(), generation: 1, n: 7 };
    assert_eq!(k.w.n.b.read(|v| k.d().bound(v, &k.me(), &turn)).unwrap(), Some(m.clone()));
    report(&k, &c.x.id, 1, &a, Report::Used { turn: 8 });
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Unknown, "a used of another turn is not about it");
    report(&k, &c.x.id, 1, &a, Report::Used { turn: 7 });
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Effect);
}

#[test]
fn a_certain_reply_is_recorded_for_every_message_of_its_turn_in_its_place() {
    // Two prompts from two threads share a turn; a late post in the first's thread answers
    // the first only.
    let k = Keeper::new();
    let c = k.crew();
    let (ra, rb) = (k.post(&c, Who::Human, Recipient::Teamlead, "thread a"), k.post(&c, Who::Human, Recipient::Teamlead, "thread b"));
    let ma = k.post_at(&c.team.intent, Some(&ra), None, Who::Human, Recipient::Agent(c.x.id.clone()), "in a");
    let mb = k.post_at(&c.team.intent, Some(&rb), None, Who::Human, Recipient::Agent(c.x.id.clone()), "in b");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &a, Report::Prompted { turn: 5 });
    report(&k, &c.x.id, 1, &a, Report::Used { turn: 5 });
    let b = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &b, Report::Prompted { turn: 5 });
    let turn = Turn { agent: c.x.id.clone(), generation: 1, n: 5 };
    k.on(&k.me(), |d, u| d.turn_ended(u, &turn, TurnEnd::Finished, None, Posts::Unknown));
    k.post_at(&c.team.intent, Some(&ra), Some(&turn), worker_x(&c), Recipient::Human, "the answer to a");
    k.on(&k.me(), |d, u| d.posted(u, &turn));
    assert_eq!(k.row(&k.me(), &thing(&ma)).reply, Some(workriver_chat::Reply::Answered));
    assert_eq!(k.row(&k.me(), &thing(&mb)).reply, Some(workriver_chat::Reply::Ended));
}

// Fix round 3: a read of a record another stream writes has three answers; one vocabulary of
// evidence for a dead file; one entry for "the harness of this generation is gone".

/// Takes a row of `table` away behind the store's back (a copy during a whole-content
/// replace), or puts it back.
fn set_row(k: &Keeper, table: &str, id: &str, present: bool) {
    let raw = k.w.n.raw();
    raw.execute(&format!("CREATE TABLE IF NOT EXISTS {table}_away AS SELECT * FROM {table} WHERE 0"), []).unwrap();
    let away = format!("{table}_away");
    let (from, to) = if present { (away.as_str(), table) } else { (table, away.as_str()) };
    raw.execute(&format!("INSERT INTO {to} SELECT * FROM {from} WHERE id = ?1"), [id]).unwrap();
    raw.execute(&format!("DELETE FROM {from} WHERE id = ?1"), [id]).unwrap();
}

#[test]
fn a_message_to_a_worker_whose_intent_is_not_here_yet_waits_and_is_never_not_visible() {
    // Visibility at arrival: the place's intent is not here, so whether the worker may read
    // it is not known yet; 'not here' is never 'no'.
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::System, Recipient::Agent(c.x.id.clone()), "from workriver");
    set_row(&k, "intent", c.team.intent.as_str(), false);
    let r = k.try_on(&k.me(), |d, u| d.arrive_messages(u, true, 500));
    assert!(matches!(r, Err(Error::NotYet(_))), "{r:?}");
    assert!(k.w.n.b.read(|v| k.d().delivery(v, &k.me(), &thing(&m))).unwrap().is_none(), "nothing of it was written");
    set_row(&k, "intent", c.team.intent.as_str(), true);
    k.arrive(&k.me());
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Waiting);
}

/// A blind review of the crew's team, its task made by the teamlead, and a worker made for
/// it, present at generation 1.
fn blind_reviewer(k: &Keeper, c: &Crew) -> (AgentId, workriver::ids::TaskId) {
    use workriver::work::{Kind as TaskKind, NewTask};
    let w = &k.w;
    let xc = w.n.caller_of(&c.x);
    let implement = w.delivered(&c.team, TaskKind::Implement, None, &c.x.id, &xc, None);
    let new = NewTask { blind: true, reviews: Some(implement), ..node::world::new_task(TaskKind::Review, "review it") };
    let review = w.work().add_task(&c.team.tl, &c.team.intent, &new).unwrap();
    let (reviewer, _) = w.blind_worker(&c.team, &review, &node::world::model("codex", None));
    k.objects.with(|m| m.present.insert(reviewer.id.clone(), 1));
    (reviewer.id, review)
}

#[test]
fn a_blind_worker_whose_task_is_not_here_yet_is_not_yet_never_an_ordinary_worker() {
    use workriver::access::Facts;
    let k = Keeper::new();
    let c = k.crew();
    let (reviewer, review) = blind_reviewer(&k, &c);
    let blind = |k: &Keeper| k.w.n.b.read(|v| Facts::blind(k.w.n.stand, v, &reviewer)).unwrap();
    assert!(matches!(blind(&k), workriver_unit::Read::Here(Some(t)) if t.task == review));
    set_row(&k, "task", review.as_str(), false);
    assert!(matches!(blind(&k), workriver_unit::Read::NotHere(_)), "the binding is not yet, never an ordinary worker's scope");
    // A message to it in the channel, out of its thread, arrives: whether it may read it is
    // not known while its task is not here.
    let m = k.post(&c, Who::System, Recipient::Agent(reviewer.clone()), "out of its thread");
    let r = k.try_on(&k.me(), |d, u| d.arrive_messages(u, true, 500));
    assert!(matches!(r, Err(Error::NotYet(_))), "{r:?}");
    set_row(&k, "task", review.as_str(), true);
    k.arrive(&k.me());
    let row = k.row(&k.me(), &thing(&m));
    assert_eq!((row.state, row.reason), (State::Moot, Some(Reason::NotVisible)), "here, and not in its thread: no");
}

#[test]
fn a_blind_task_an_agent_s_row_names_that_is_here_and_not_blind_is_a_fault() {
    use workriver::access::Facts;
    let k = Keeper::new();
    let c = k.crew();
    let (reviewer, review) = blind_reviewer(&k, &c);
    k.w.n.raw().execute("UPDATE task SET blind = 0 WHERE id = ?1", [review.as_str()]).unwrap();
    let r = k.w.n.b.read(|v| Facts::blind(k.w.n.stand, v, &reviewer));
    assert!(r.is_err(), "here and wrong: a fault, never 'not yet': {r:?}");
    let m = k.post(&c, Who::System, Recipient::Agent(reviewer.clone()), "to it");
    let r = k.try_on(&k.me(), |d, u| d.arrive_messages(u, true, 500));
    assert!(matches!(r, Err(Error::Fault(_))), "{r:?}");
    let _ = m;
}

#[test]
fn a_notice_to_a_sender_of_another_intent_than_its_channel_is_a_fault_not_not_yet() {
    // Both rows are here and do not fit: the stop's sender is the lead of another team, its
    // notice goes in this team's channel; routing refuses it, which is wrong, not 'not yet'.
    let k = Keeper::new();
    let c = k.crew();
    let other = k.crew();
    let lead = other.team.lead.id.clone();
    let stop = NewThing { order: Order::Stop { turn: 3 }, by: Sender::Agent(lead), ..new_close(&k, &c) };
    k.on(&k.me(), |d, u| d.arrive(u, &stop));
    let r = k.try_on(&k.me(), |d, u| d.arrive(u, &new_close(&k, &c)));
    assert!(matches!(r, Err(Error::Fault(_))), "{r:?}");
    assert_eq!(k.row(&k.me(), &stop.thing).state, State::Waiting, "nothing of it was written");
}

#[test]
fn a_dead_generation_s_file_is_read_in_the_reports_own_terms() {
    // What the action row proves goes through the table as the sidecar's reports would have.
    let k = Keeper::new();
    let c = k.crew();
    let used = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "taken and used");
    k.arrive(&k.me());
    take(&k, &c.x.id, 1, &free()).unwrap();
    let answer = order(&k, &c, Kind::Answer, 1, None, Some(9));
    take(&k, &c.x.id, 1, &Situation { free: false, turn: Some(1), open: vec![9] }).unwrap();
    let file = |d: &workriver::delivery::Delivery| match d.kind {
        Kind::Message => File::Proves(vec![Report::Prompted { turn: 2 }, Report::Used { turn: 2 }]),
        _ => File::Proves(vec![Report::Refused]),
    };
    k.on(&k.me(), |d, u| d.dead(u, &c.x.id, 1, &file));
    assert_eq!(k.row(&k.me(), &thing(&used)).state, State::Effect, "the output the row joins to its echo");
    let row = k.row(&k.me(), &answer);
    assert_eq!((row.state, row.reason), (State::NoEffect, Some(Reason::Refused)));
}

#[test]
fn a_used_with_no_echo_known_teaches_nothing_and_an_echo_teaches_only_a_message() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "in doubt");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &a, Report::InDoubt);
    report(&k, &c.x.id, 1, &a, Report::Used { turn: 5 });
    let row = k.row(&k.me(), &thing(&m));
    assert_eq!((row.state, row.taken_in), (State::Unknown, None), "a used is matched against an echo, never learned");
    // An echo reported of a stop is no evidence about it: it binds no turn.
    let stop = order(&k, &c, Kind::Stop, 1, Some(3), None);
    let s = take(&k, &c.x.id, 1, &busy(3)).unwrap();
    report(&k, &c.x.id, 1, &s, Report::Prompted { turn: 3 });
    assert_eq!(k.row(&k.me(), &stop).taken_in, None);
}

#[test]
fn a_notice_placed_where_its_agent_is_whose_intent_is_not_here_yet_is_not_yet() {
    // A stop made at no message: its notice goes where its sender is, the intent's channel,
    // whose team this copy cannot read while the intent's row is away: not yet, never "no team".
    let k = Keeper::new();
    let c = k.crew();
    let stop = NewThing { order: Order::Stop { turn: 3 }, by: Sender::Agent(c.team.lead.id.clone()), ..new_close(&k, &c) };
    k.on(&k.me(), |d, u| d.arrive(u, &stop));
    set_row(&k, "intent", c.team.intent.as_str(), false);
    let close = new_close(&k, &c);
    let r = k.try_on(&k.me(), |d, u| d.arrive(u, &close));
    assert!(matches!(r, Err(Error::NotYet(_))), "{r:?}");
    assert_eq!(k.row(&k.me(), &stop.thing).state, State::Waiting, "nothing of the close was written");
    set_row(&k, "intent", c.team.intent.as_str(), true);
    k.on(&k.me(), |d, u| d.arrive(u, &close));
    assert_eq!(k.row(&k.me(), &stop.thing).state, State::Moot);
    assert_eq!(failed_notices(&k).len(), 1);
}

// Fix round 4: a report proved by a dead generation's file goes the live report's one path;
// rows that are here and contradict each other are a fault.

#[test]
fn a_proved_echo_binds_the_message_to_its_turn_as_a_live_one_does() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "taken and used, proved by the file");
    k.arrive(&k.me());
    take(&k, &c.x.id, 1, &free()).unwrap();
    k.on(&k.me(), |d, u| d.dead(u, &c.x.id, 1, &|_| File::Proves(vec![Report::Prompted { turn: 2 }, Report::Used { turn: 2 }])));
    let row = k.row(&k.me(), &thing(&m));
    assert_eq!((row.state, row.taken_in), (State::Effect, Some(2)));
    let turn = Turn { agent: c.x.id.clone(), generation: 1, n: 2 };
    assert_eq!(k.w.n.b.read(|v| k.d().bound(v, &k.me(), &turn)).unwrap(), Some(m.clone()), "its post without a place finds it");
}

#[test]
fn a_proved_report_of_another_turn_than_the_one_known_proves_nothing() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "taken live in turn 6");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    report(&k, &c.x.id, 1, &a, Report::Prompted { turn: 6 });
    k.on(&k.me(), |d, u| d.dead(u, &c.x.id, 1, &|_| File::Proves(vec![Report::Prompted { turn: 7 }, Report::Used { turn: 7 }])));
    let row = k.row(&k.me(), &thing(&m));
    assert_eq!((row.state, row.taken_in), (State::Unknown, Some(6)), "the record's extent decides");
}

#[test]
fn a_proved_answer_settles_the_other_answers_of_its_request_as_a_live_one_does() {
    let k = Keeper::new();
    let c = k.crew();
    let card = card(&k, &c);
    let first = NewThing { order: Order::Answer { request: 4, card: card.clone() }, by: Sender::User, origin: Origin::Row, ..new_close(&k, &c) };
    let second = NewThing { thing: ThingId::new(), ..first.clone() };
    k.on(&k.me(), |d, u| d.arrive(u, &first));
    k.on(&k.me(), |d, u| d.arrive(u, &second));
    take(&k, &c.x.id, 1, &Situation { free: false, turn: None, open: vec![4] }).unwrap();
    k.on(&k.me(), |d, u| d.dead(u, &c.x.id, 1, &|_| File::Proves(vec![Report::Answered])));
    assert_eq!(k.row(&k.me(), &first.thing).state, State::Effect);
    let row = k.row(&k.me(), &second.thing);
    assert_eq!((row.state, row.reason), (State::Moot, Some(Reason::AlreadyAnswered)), "settled before the harness is gone");
}

#[test]
fn a_message_whose_project_is_not_its_intent_s_is_a_fault_at_arrival() {
    use workriver::projects::{self, Approvals, NewProject};
    let k = Keeper::new();
    let c = k.crew();
    let w = &k.w;
    let new = NewProject { title: "two".into(), manager: node::world::model("claude", None), lead: node::world::model("codex", None), approvals: Approvals::Ask };
    let other = projects::add_project(w.n.b, &w.here, &w.user, &new).unwrap();
    let m = k.post(&c, Who::System, Recipient::Agent(c.x.id.clone()), "a row that contradicts its intent's");
    w.n.raw().execute("UPDATE message SET project_id = ?1 WHERE id = ?2", [other.as_str(), m.as_str()]).unwrap();
    let r = k.try_on(&k.me(), |d, u| d.arrive_messages(u, true, 500));
    assert!(matches!(r, Err(Error::Fault(_))), "here and wrong, never not_visible: {r:?}");
    assert!(w.n.b.read(|v| k.d().delivery(v, &k.me(), &thing(&m))).unwrap().is_none(), "nothing of it was committed");
}

#[test]
fn a_task_marked_blind_that_is_not_a_review_is_a_fault() {
    use workriver::access::Facts;
    let k = Keeper::new();
    let c = k.crew();
    let (reviewer, review) = blind_reviewer(&k, &c);
    k.w.n.raw().execute("UPDATE task SET kind = 'implement' WHERE id = ?1", [review.as_str()]).unwrap();
    let r = k.w.n.b.read(|v| Facts::blind(k.w.n.stand, v, &reviewer));
    assert!(r.is_err(), "a blind task is a review that is blind: {r:?}");
}
