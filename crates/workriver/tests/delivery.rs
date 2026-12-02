//! `delivery` over the real SQLite backend and chat: arrival from what chat addressed to a
//! side, the hand of one delivery to a sidecar's `take`, the reports, a dead generation,
//! take-backs, and the one notice to a sender (delivery.md sections 2 to 10).

mod node;

use node::deliver::{Crew, Keeper, thing};
use workriver::access::Role;
use workriver::delivery::{Ask, Carries, FileShows, Kind, NewThing, NotWritten, Origin, Reason, Report, Sender, Situation, State, TurnEnd, What};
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
    k.d().take(&k.me(), agent, generation, s, &all()).unwrap()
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
    k.d().report(&k.me(), agent, generation, &a.action, r).unwrap();
}

fn order(k: &Keeper, c: &Crew, kind: Kind, generation: u32, turn: Option<u32>, request: Option<&str>) -> ThingId {
    let new = NewThing {
        kind,
        thing: ThingId::new(),
        origin: Origin::Row,
        by: Sender::User,
        project: k.w.project.clone(),
        intent: Some(c.team.intent.clone()),
        agent: c.x.id.clone(),
        generation,
        turn,
        request: request.map(str::to_string),
    };
    k.w.n.b.write(&k.me(), |u| k.d().arrive(u, &new)).unwrap();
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
    report(&k, &c.x.id, 1, &first, Report::Used);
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
    k.d().turn_ended(&k.me(), &Turn { agent: c.x.id.clone(), generation: 1, n: 7 }, TurnEnd::Interrupted, None, Some(&handed.action), Posts::Unknown).unwrap();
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
    report(&k, &c.x.id, 1, &behind, Report::Used);
    assert_eq!(take(&k, &c.x.id, 1, &free()), None);
    assert!(prompt_of(&take(&k, &c.x.id, 2, &free()).unwrap()).ends_with("again later"), "the next generation takes it");
}

#[test]
fn a_close_fences_ends_what_waits_and_a_role_message_goes_back_unclaimed() {
    let k = Keeper::new();
    let c = k.crew();
    let to_x = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "to x");
    let to_lead = k.post(&c, worker(&c), Recipient::Teamlead, "to the teamlead");
    k.arrive(&k.me());
    assert_eq!(k.row(&k.me(), &thing(&to_lead)).agent, Some(c.team.lead.id.clone()), "the role's holder is claimed at arrival");
    let answer = order(&k, &c, Kind::Answer, 1, None, Some("r1"));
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
        kind: Kind::Close,
        thing: ThingId::new(),
        origin: Origin::Local,
        by: Sender::System,
        project: k.w.project.clone(),
        intent: Some(c.team.intent.clone()),
        agent: c.x.id.clone(),
        generation: 1,
        turn: None,
        request: None,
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
    assert_eq!(k.d().take_back(&k.me(), &thing(&handed)).unwrap(), Some(State::Handed), "the answer is the real state");
    assert_eq!(k.d().take_back(&k.me(), &thing(&waiting)).unwrap(), Some(State::TakenBack));
    let first = k.w.n.b.read(|v| k.d().owed(v, &k.me(), &c.x.id, 1)).unwrap().remove(0);
    report(&k, &c.x.id, 1, &first, Report::Prompted { turn: 1 });
    report(&k, &c.x.id, 1, &first, Report::Used);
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
    k.d().take_backs(&k.me(), 50).unwrap();
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::TakenBack);
}

#[test]
fn a_dead_generation_is_ended_by_its_file_and_its_close_by_the_daemon() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "written?");
    k.arrive(&k.me());
    let a = take(&k, &c.x.id, 1, &free()).unwrap();
    let answer = order(&k, &c, Kind::Answer, 1, None, Some("r9"));
    let handed_answer = take(&k, &c.x.id, 1, &Situation { free: false, turn: Some(1), open: vec!["r9".into()] }).unwrap();
    assert_eq!(handed_answer.action, format!("order:{answer}"));
    let done = k.d().dead(&k.me(), &c.x.id, 1, &|d| if d.kind == Kind::Message { FileShows::Mark } else { FileShows::NoMark }).unwrap();
    assert!(done.sweep.is_empty());
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Unknown);
    assert_eq!(k.row(&k.me(), &answer).reason, Some(Reason::RequestEnded));
    let _ = a;

    let close = order(&k, &c, Kind::Close, 1, None, None);
    let done = k.d().dead(&k.me(), &c.x.id, 1, &|_| FileShows::Unreadable).unwrap();
    assert_eq!(done.sweep, [(c.x.id.clone(), 1)], "the daemon makes the close's attempt");
    assert_eq!((k.row(&k.me(), &close).state, k.row(&k.me(), &close).handed_to), (State::Handed, Some(1)));
    k.d().swept(&k.me(), &c.x.id, 1).unwrap();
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
    assert_eq!(cl.action, format!("close:{}/1", c.x.id));
    let owed = k.w.n.b.read(|v| k.d().owed(v, &k.me(), &c.x.id, 1)).unwrap();
    assert_eq!(owed, vec![cl.clone(), m.clone()]);
    assert!(k.w.n.b.read(|v| k.d().owed(v, &k.me(), &c.x.id, 2)).unwrap().is_empty());
    report(&k, &c.x.id, 1, &cl, Report::Closed);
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
    k.d().turn_ended(&k.me(), &Turn { agent: c.x.id.clone(), generation: 1, n: 5 }, TurnEnd::Finished, Some(&a.action), None, Posts::Complete).unwrap();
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
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "stays");
    k.arrive(&k.me());
    let answer = order(&k, &c, Kind::Answer, 1, None, Some("r1"));
    let stop = order(&k, &c, Kind::Stop, 1, Some(2), None);
    k.w.n.b.write(&k.me(), |u| k.d().died(u, &c.x.id, 1)).unwrap();
    assert_eq!(k.row(&k.me(), &answer).reason, Some(Reason::RequestEnded));
    assert_eq!(k.row(&k.me(), &stop).reason, Some(Reason::TurnEnded));
    assert_eq!(k.row(&k.me(), &thing(&m)).state, State::Waiting);
}
