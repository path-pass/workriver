//! `delivery` over the real SQLite backend and chat (delivery.md 3 to 9): a row from the
//! unit that writes it (R1), what a `give` carries (R2), a row not ended takes what its agent's
//! sidecar states and an ended one nothing (R6), the sweep of a dead start's close (R8), and the
//! one notice to the sender of what did not get through (section 9).

mod node;

use node::deliver::{Crew, Keeper, thing};
use workriver::access::Role;
use workriver::delivery::{Answer, Delivery, Kind, New, Order, Origin, Sender, State, Statement, What, close_id, order_id, prompt_id, reason};
use workriver::ids::{AgentId, MessageId, ThingId};
use workriver_chat::{Recipient, Who};
use workriver::store::Sqlite;
use workriver_unit::{Backend, Fault, FaultKind};

fn lead(c: &Crew) -> Who {
    Who::Agent { id: c.team.lead.id.clone(), role: Role::Teamlead }
}

fn worker(c: &Crew) -> Who {
    Who::Agent { id: c.y.id.clone(), role: Role::Worker }
}

/// The id a message to `to` is given under.
fn msg_id(m: &MessageId, to: &Recipient) -> String {
    prompt_id(&thing(m), &to.code())
}

/// The id an order is given under.
fn id_of(d: &Delivery) -> String {
    match d.kind {
        Kind::Answer | Kind::Stop => order_id(&d.thing),
        Kind::Close => close_id(&d.thing),
        Kind::Message => panic!("a message's id names its recipient: msg_id"),
    }
}

/// An order for `agent`'s start 1, written by `by`.
fn new(agent: &AgentId, order: Order, by: Sender) -> New {
    New { order, thing: ThingId::new(), origin: Origin::Local, by, agent: agent.clone(), generation: 1 }
}

fn order(k: &Keeper, n: &New) -> Delivery {
    k.on(|d, u| d.write(u, n))
}

/// `agent`'s sidecar states `state` of `id`.
fn state(k: &Keeper, agent: &AgentId, id: &str, state: State, reason: Option<&str>, turn: Option<u32>) -> Option<ThingId> {
    let s = Statement { id: id.to_string(), state, reason: reason.map(str::to_string), generation: Some(1), turn };
    k.on(|d, u| d.stated(u, agent, &s))
}

fn failed_notices(k: &Keeper) -> Vec<node::stand::Msg> {
    k.w.n.messages().into_iter().filter(|m| m.kind == "delivery_failed").collect()
}

/// A rollback of the test's own.
fn rollback() -> Fault {
    Fault::new(FaultKind::Refused, "rolled back by this test")
}

// R1: a row from the moment it is written.

#[test]
fn a_delivery_has_its_row_in_the_unit_that_writes_it() {
    let k = Keeper::new();
    let c = k.crew();
    let n = &k.w.n;
    let x = Recipient::Agent(c.x.id.clone());
    // A message, in the unit of its post; and each kind of order, in the unit that writes it.
    let scope = workriver_chat::Scope { who: Who::Human, read: workriver_chat::Places::All, post: workriver_chat::Places::All };
    let place = workriver_chat::Place { channel: workriver_chat::Channel::Intent(c.team.intent.clone()), root: None };
    let seen = std::cell::RefCell::new(Vec::new());
    // What the team's making wrote (W12's notice to the teamlead) is not this unit's.
    let before = n.raw().query_row("SELECT count(*) FROM delivery", [], |r| r.get::<_, i64>(0)).unwrap();
    let _ = k.told();
    let r = n.b.write(|u| {
        let m = node::post_to(n.chat, u, &scope, place.clone(), "in a unit that fails", x.clone()).map_err(|_| rollback())?;
        seen.borrow_mut().push(k.d().delivery(Sqlite::view(u), &thing(&m))?.map(|d| (d.kind, d.state)));
        for o in [Order::Close, Order::Stop { turn: 2 }, Order::Answer { request: 5 }] {
            let d = k.d().write(u, &new(&c.x.id, o, Sender::User)).map_err(|_| rollback())?;
            seen.borrow_mut().push(k.d().delivery(Sqlite::view(u), &d.thing)?.map(|d| (d.kind, d.state)));
        }
        Err::<(), _>(rollback())
    });
    assert!(r.is_err());
    assert_eq!(seen.into_inner(), [Kind::Message, Kind::Close, Kind::Stop, Kind::Answer].map(|kind| Some((kind, State::Waiting))).to_vec(), "each row is there in its own unit");
    assert!(k.told().is_empty(), "a unit rolled back raises nothing to give");
    assert_eq!(n.raw().query_row("SELECT count(*) FROM delivery", [], |r| r.get::<_, i64>(0)).unwrap(), before, "nor leaves a row");
}

#[test]
fn a_message_s_row_has_its_order_number_and_a_written_number_and_its_thing_is_raised() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let (by_worker, raised) = k.post_done(&c.team.intent, None, worker(&c), x.clone(), "from a worker");
    assert_eq!(raised, [thing(&by_worker)].into(), "its thing is raised to be given after the commit");
    let (by_user, _) = k.post_done(&c.team.intent, None, Who::Human, x, "from the user");
    let (w, u) = (k.row(&thing(&by_worker)), k.row(&thing(&by_user)));
    assert_eq!((w.kind, w.state, w.order_no, w.agent.clone(), w.by.clone()), (Kind::Message, State::Waiting, 4000, c.x.id.clone(), None));
    assert_eq!(u.order_no, 1000);
    assert!(w.no < u.no, "written numbers grow");
    let (_, raised) = k.post_done(&c.team.intent, None, worker(&c), Recipient::Human, "to the user");
    assert!(raised.is_empty(), "a message to the user has no row");
}

#[test]
fn a_message_to_a_role_is_the_delivery_of_the_agent_that_holds_it() {
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Teamlead, "to the role");
    assert_eq!(k.row(&thing(&m)).agent, c.team.lead.id);
    let to_manager = k.post(&c, worker(&c), Recipient::Manager, "to the manager");
    assert_eq!(k.row(&thing(&to_manager)).agent, k.w.manager.id);
}

#[test]
fn a_message_its_recipient_may_not_read_is_written_not_visible_and_its_sender_told() {
    let k = Keeper::new();
    let c = k.crew();
    let (reviewer, _) = blind_reviewer(&k, &c);
    let m = k.post(&c, lead(&c), Recipient::Agent(reviewer.clone()), "out of its thread");
    let row = k.row(&thing(&m));
    assert_eq!((row.state, row.reason.as_deref()), (State::NotDone, Some(reason::NOT_VISIBLE)));
    let n = failed_notices(&k);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!(n[0].text, format!("Your message {} was not delivered: not visible.", thing(&m)));
    let given = k.w.n.b.read(|v| k.d().given(v, &reviewer)).unwrap();
    assert!(given.iter().all(|g| g.id != msg_id(&m, &Recipient::Agent(reviewer.clone()))), "an ended row is given to nobody: {given:?}");
    assert_eq!(given.len(), 1, "its assignment, in its thread: {given:?}");
    let What::Prompt { text, .. } = &given[0].what else { panic!("{given:?}") };
    let head = text.lines().next().unwrap();
    let root = head.split(" --thread ").nth(1).unwrap().split(' ').next().unwrap();
    let root = workriver::ids::MessageId::parse(root).unwrap();
    let to = Recipient::Agent(reviewer.clone());
    let m = k.post_at(&c.team.intent, Some(&root), Who::Human, to.clone(), "from the user");
    let given = k.w.n.b.read(|v| k.d().given(v, &reviewer)).unwrap();
    let g = given.iter().find(|g| g.id == msg_id(&m, &to)).expect("given");
    let What::Prompt { text, .. } = &g.what else { panic!("{g:?}") };
    assert!(text.lines().next().unwrap().ends_with(&format!(" --thread {root} --to teamlead")), "{text}");
}

// R2: what a `give` carries.

#[test]
fn a_give_carries_every_delivery_not_ended_by_order_number_then_written_number() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let from_worker = k.post(&c, worker(&c), x.clone(), "from a worker");
    let from_user = k.post(&c, Who::Human, x.clone(), "from the user");
    let done = k.post(&c, Who::Human, x.clone(), "carried out");
    state(&k, &c.x.id, &msg_id(&done, &x), State::Effect, None, Some(1));
    let answer = k.row(&k.w.n.answer(&c.x.id, 1, 9, "accept"));
    let stop = order(&k, &new(&c.x.id, Order::Stop { turn: 4 }, Sender::User));
    let close = order(&k, &new(&c.x.id, Order::Close, Sender::User));
    state(&k, &c.x.id, &msg_id(&from_worker, &x), State::Begun, None, None);
    let given = k.w.n.b.read(|v| k.d().given(v, &c.x.id)).unwrap();
    let ids: Vec<_> = given.iter().map(|g| g.id.clone()).collect();
    assert_eq!(ids, vec![id_of(&close), id_of(&stop), id_of(&answer), msg_id(&from_user, &x), msg_id(&from_worker, &x)]);
    assert_eq!(given[0].what, What::Close { generation: 1 });
    assert_eq!(given[1].what, What::Stop { generation: 1, turn: 4 });
    assert_eq!(given[2].what, What::Answer { generation: 1, request: 9, answer: Answer::Option("accept".into()) });
    assert!(matches!(&given[3].what, What::Prompt { text, .. } if text.ends_with("from the user")), "{:?}", given[3].what);
    assert_eq!(given.iter().map(|g| (g.order_no, g.begun, g.void)).collect::<Vec<_>>(), vec![(100, false, false), (200, false, false), (300, false, false), (1000, false, false), (4000, true, false)]);
    assert!(given.windows(2).all(|w| (w[0].order_no, w[0].no) < (w[1].order_no, w[1].no)));
    // One thing, as the give after its commit carries it; an ended one gives nothing.
    let one = k.w.n.b.read(|v| k.d().given_one(v, &stop.thing)).unwrap();
    assert_eq!(one.map(|g| g.id), Some(id_of(&stop)));
    assert!(k.w.n.b.read(|v| k.d().given_one(v, &thing(&done))).unwrap().is_none());
    assert!(k.w.n.b.read(|v| k.d().given_one(v, &ThingId::new())).unwrap().is_none());
}

/// The user's answer to a question its recipient did not wait for (chat.md 7) is given as one the
/// agent asked for in the start it asked in, in the words its sidecar reads; every other message is given as before. Red:
/// the answer given like any message; another message given as asked for: of another agent, under
/// a draft of the page's, or under the id of a card another agent asked or of no question.
#[test]
fn an_answer_to_what_its_recipient_asked_without_waiting_is_given_as_asked_for() {
    use workriver::agents::question::{Row, cards};
    use workriver_chat::{Addressee, Channel, Place, Places, Scope};
    use workriver_sidecar::file::{EntryKind, What as Read};
    let k = Keeper::new();
    let c = k.crew();
    let (n, x) = (&k.w.n, &c.x.id);
    let asks = |of: &AgentId| {
        let body = r#"{"text":"Which colour?","questions":[{"title":"Which colour?","options":["red"]}]}"#;
        cards(n.b, n.chat, of, "0123456789abcdef0123456789abcdef", 3, std::iter::once(Row { seq: 1, at: "2026-12-28T14:02:00.000Z", body })).unwrap();
        n.messages().into_iter().rfind(|m| m.kind == "question").unwrap().id
    };
    let (card, of_another) = (asks(x), asks(&c.y.id));
    let said = k.post(&c, Who::Agent { id: x.clone(), role: Role::Worker }, Recipient::Human, "no question");
    let post = |who: Who, draft: &str, text: &str| {
        let scope = Scope { who, read: Places::All, post: Places::All };
        let place = Place { channel: Channel::Intent(c.team.intent.clone()), root: None };
        n.b.write(|u| Ok::<_, workriver::access::Error>(n.chat.post_to(u, &scope, place.clone(), text, Addressee::Agent(x.clone()), None, Some(draft))?)).unwrap()
    };
    post(Who::Human, card.as_str(), "the answer");
    post(Who::Human, &format!("{card}:2"), "opened again, the answer");
    post(worker(&c), card.as_str(), "of another agent");
    post(Who::Human, workriver::ids::DraftId::new().as_str(), "the page's");
    post(Who::Human, of_another.as_str(), "to who did not ask");
    post(Who::Human, said.as_str(), "to what asks nothing");
    let given = n.b.read(|v| k.d().given(v, x)).unwrap();
    assert_eq!(given.len(), 6);
    for g in &given {
        let sent = workriver::agents::seam::given(g).what;
        let Some(Read::Prompt { text, asked_for }) = Read::of(EntryKind::Prompt, &sent) else { panic!("{sent}") };
        assert_eq!(asked_for, text.ends_with("the answer").then_some(3), "{text}");
        assert!(asked_for.is_some() || sent == serde_json::json!({"prompt": {"text": text}}), "{sent}");
    }
}

#[test]
fn a_take_back_gives_the_message_again_void_and_its_end_tells_nobody() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let m = k.post(&c, Who::Human, x.clone(), "taken back");
    k.told();
    workriver::inputs::take_back(k.w.n.b, k.w.n.chat, &k.w.n.user_caller(), &m).unwrap();
    assert_eq!(k.told(), [thing(&m)].into(), "raised again");
    let given = k.w.n.b.read(|v| k.d().given(v, &c.x.id)).unwrap();
    assert_eq!(given.iter().map(|g| (g.id.clone(), g.void)).collect::<Vec<_>>(), vec![(msg_id(&m, &x), true)]);
    assert_eq!(k.row(&thing(&m)).state, State::Waiting, "a take-back is the sidecar's to end");
    state(&k, &c.x.id, &msg_id(&m, &x), State::TakenBack, None, None);
    assert_eq!(k.row(&thing(&m)).state, State::TakenBack);
    assert!(failed_notices(&k).is_empty(), "taken back tells nobody");
}

// R6: a row not ended takes what is stated; an ended row never changes.

#[test]
fn a_row_not_ended_takes_what_is_stated() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let m = k.post(&c, Who::Human, x.clone(), "stated");
    let id = msg_id(&m, &x);
    state(&k, &c.x.id, &id, State::Begun, None, None);
    let row = k.row(&thing(&m));
    assert_eq!((row.state, row.generation, row.turn), (State::Begun, Some(1), None));
    // Put back (a turn that failed while the harness cannot be used), then begun again.
    state(&k, &c.x.id, &id, State::Waiting, None, None);
    assert_eq!(k.row(&thing(&m)).state, State::Waiting);
    state(&k, &c.x.id, &id, State::Begun, None, None);
    state(&k, &c.x.id, &id, State::Effect, None, Some(3));
    let row = k.row(&thing(&m));
    assert_eq!((row.state, row.generation, row.turn, row.reason), (State::Effect, Some(1), Some(3), None));
    // An order keeps what it was written with: its start and its turn.
    let stop = order(&k, &new(&c.x.id, Order::Stop { turn: 4 }, Sender::User));
    let s = Statement { id: id_of(&stop), state: State::NotDone, reason: Some(reason::TURN_ENDED.into()), generation: Some(2), turn: Some(7) };
    k.on(|d, u| d.stated(u, &c.x.id, &s));
    let row = k.row(&stop.thing);
    assert_eq!((row.state, row.reason.as_deref(), row.generation, row.turn), (State::NotDone, Some(reason::TURN_ENDED), Some(1), Some(4)));
}

#[test]
fn an_ended_row_takes_nothing() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let m = k.post(&c, Who::Human, x.clone(), "ended once");
    let id = msg_id(&m, &x);
    state(&k, &c.x.id, &id, State::Effect, None, Some(2));
    for (s, r) in [(State::NotDone, Some(reason::NO_OUTPUT)), (State::Unknown, None), (State::Begun, None), (State::Waiting, None), (State::TakenBack, None)] {
        assert_eq!(state(&k, &c.x.id, &id, s, r, Some(5)), None);
    }
    let row = k.row(&thing(&m));
    assert_eq!((row.state, row.turn, row.reason), (State::Effect, Some(2), None));
    assert!(failed_notices(&k).is_empty(), "nothing changed, nobody told");
}

#[test]
fn a_statement_of_an_id_the_agent_has_no_row_for_changes_nothing() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let m = k.post(&c, Who::Human, x.clone(), "x's");
    // Another agent's sidecar states x's id; a thing with no row.
    assert_eq!(state(&k, &c.y.id, &msg_id(&m, &x), State::Unknown, None, None), None);
    let missing = ThingId::new();
    assert_eq!(state(&k, &c.x.id, &prompt_id(&missing, &x.code()), State::Unknown, None, None), Some(missing));
    assert_eq!(k.row(&thing(&m)).state, State::Waiting);
    assert!(failed_notices(&k).is_empty());
}

/// Every id a sidecar states came from a `give` of this data service: one that names no
/// thing at all is a fault of ours (broken), never recorded as nothing. Red: Ok.
#[test]
fn a_statement_of_an_id_that_names_no_delivery_is_a_fault() {
    let k = Keeper::new();
    let c = k.crew();
    let s = Statement { id: "prompt:nothing".into(), state: State::Unknown, reason: None, generation: Some(1), turn: None };
    let r = k.try_on(|d, u| d.stated(u, &c.x.id, &s));
    assert!(matches!(&r, Err(f) if f.kind == FaultKind::Broken), "{r:?}");
}

// Section 9: the one notice.

#[test]
fn the_sender_of_what_ended_not_done_or_unknown_is_told_once_in_that_unit() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let m = k.post(&c, Who::Human, x.clone(), "in doubt");
    let id = msg_id(&m, &x);
    let s = Statement { id: id.clone(), state: State::Unknown, reason: None, generation: Some(1), turn: None };
    // The unit that records the end fails: no end, no notice.
    let r = k.w.n.b.write(|u| {
        k.d().stated(u, &c.x.id, &s).map_err(|_| rollback())?;
        Err::<(), _>(rollback())
    });
    assert!(r.is_err());
    assert_eq!((k.row(&thing(&m)).state, failed_notices(&k).len()), (State::Waiting, 0), "the notice is of the unit of the end");
    state(&k, &c.x.id, &id, State::Unknown, None, None);
    state(&k, &c.x.id, &id, State::Unknown, None, None);
    let n = failed_notices(&k);
    assert_eq!(n.len(), 1, "once: {n:?}");
    assert_eq!(n[0].text, format!("Your message {} cannot be confirmed.", thing(&m)));
    // A stop that did not take effect: its sender, an agent, is told with the reason.
    let stop = order(&k, &new(&c.x.id, Order::Stop { turn: 4 }, Sender::Agent(c.team.lead.id.clone())));
    state(&k, &c.x.id, &id_of(&stop), State::NotDone, Some(reason::REFUSED), None);
    let n = failed_notices(&k);
    assert_eq!(n.len(), 2, "{n:?}");
    assert_eq!((n[1].text.clone(), n[1].recipient.clone()), (format!("Your stop {} did not take effect: refused.", stop.thing), Some(c.team.lead.id.to_string())));
}

#[test]
fn what_ended_effect_or_taken_back_tells_nobody() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let m = k.post(&c, Who::Human, x.clone(), "done");
    state(&k, &c.x.id, &msg_id(&m, &x), State::Effect, None, Some(1));
    let close = order(&k, &new(&c.x.id, Order::Close, Sender::User));
    state(&k, &c.x.id, &id_of(&close), State::TakenBack, None, None);
    assert!(failed_notices(&k).is_empty());
}

#[test]
fn what_the_system_sent_tells_nobody() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let m = k.post(&c, Who::System, x.clone(), "from workriver");
    state(&k, &c.x.id, &msg_id(&m, &x), State::NotDone, Some(reason::NO_OUTPUT), None);
    let close = order(&k, &new(&c.x.id, Order::Close, Sender::System));
    state(&k, &c.x.id, &id_of(&close), State::Unknown, None, None);
    assert_eq!((k.row(&thing(&m)).state, k.row(&close.thing).state), (State::NotDone, State::Unknown));
    assert!(failed_notices(&k).is_empty());
}

#[test]
fn a_message_s_notice_is_in_its_own_thread() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let root = k.post(&c, Who::Human, Recipient::Teamlead, "a thread");
    let m = k.post_at(&c.team.intent, Some(&root), Who::Human, x.clone(), "in it");
    state(&k, &c.x.id, &msg_id(&m, &x), State::Unknown, None, None);
    let n = failed_notices(&k);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!((n[0].intent.as_ref(), n[0].root.as_ref(), n[0].record.as_deref(), n[0].recipient.clone()), (Some(&c.team.intent), Some(&root), Some(m.as_str()), Some("user".to_string())));
}

#[test]
fn an_answer_s_notice_is_where_its_request_was_asked() {
    // The request's card is posted where its agent is: the intent's channel.
    let k = Keeper::new();
    let c = k.crew();
    let answer = k.row(&k.w.n.answer(&c.x.id, 1, 3, "accept"));
    state(&k, &c.x.id, &id_of(&answer), State::NotDone, Some(reason::REQUEST_ENDED), None);
    let n = failed_notices(&k);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!((n[0].intent.as_ref(), n[0].root.as_ref()), (Some(&c.team.intent), None));
    assert_eq!(n[0].text, format!("Your answer {} was not delivered: request ended.", answer.thing));
}

#[test]
fn a_stop_whose_turn_already_ended_keeps_its_result_without_telling_anyone() {
    let k = Keeper::new();
    let c = k.crew();
    for by in [Sender::User, Sender::Agent(c.team.lead.id.clone())] {
        let stop = order(&k, &new(&c.x.id, Order::Stop { turn: 4 }, by));
        state(&k, &c.x.id, &id_of(&stop), State::NotDone, Some(reason::TURN_ENDED), None);
        let row = k.row(&stop.thing);
        assert_eq!((row.state, row.reason.as_deref(), row.turn), (State::NotDone, Some(reason::TURN_ENDED), Some(4)));
    }
    let notices = failed_notices(&k);
    assert!(notices.is_empty(), "{notices:?}");
}

#[test]
fn a_stop_s_notice_is_in_the_channel_where_its_agent_is() {
    let k = Keeper::new();
    let c = k.crew();
    let stop = order(&k, &new(&c.x.id, Order::Stop { turn: 4 }, Sender::User));
    state(&k, &c.x.id, &id_of(&stop), State::Unknown, None, None);
    let n = failed_notices(&k);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!((n[0].intent.as_ref(), n[0].root.as_ref()), (Some(&c.team.intent), None), "the agent's intent's channel, in no thread");
}

#[test]
fn a_close_of_a_manager_has_its_notice_in_the_project_s_channel() {
    let k = Keeper::new();
    let manager = k.w.manager.id.clone();
    let close = order(&k, &new(&manager, Order::Close, Sender::User));
    state(&k, &manager, &id_of(&close), State::Unknown, None, None);
    let n = failed_notices(&k);
    assert_eq!(n.len(), 1, "{n:?}");
    assert_eq!((n[0].intent.as_ref(), n[0].root.as_ref()), (None, None), "the project's channel, in no thread");
}

/// A statement whose notice needs a row of ours that is not there is a fault of `kind`, and
/// writes nothing: the end is not recorded and no notice is posted (one store: nothing waits
/// for a row to arrive). A broken store's fault names the row that is not there.
fn a_missing_row_is_a_fault(k: &Keeper, agent: &AgentId, id: &str, row: &ThingId, table: &str, gone: &str, kind: FaultKind) {
    let s = Statement { id: id.to_string(), state: State::Unknown, reason: None, generation: Some(1), turn: None };
    remove_row(k, table, gone);
    let notices = failed_notices(k).len();
    let f = k.try_on(|d, u| d.stated(u, agent, &s)).unwrap_err();
    assert_eq!(f.kind, kind, "{f}");
    assert!(kind != FaultKind::Broken || f.to_string().contains(gone), "{f} names {gone}");
    assert_eq!(k.row(row).state, State::Waiting, "nothing of the end was written");
    assert_eq!(failed_notices(k).len(), notices, "no notice");
}

#[test]
fn a_notice_whose_thread_root_is_not_there_is_a_fault_and_writes_nothing() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let root = k.post(&c, Who::Human, Recipient::Teamlead, "a thread");
    let m = k.post_at(&c.team.intent, Some(&root), Who::Human, x.clone(), "in it");
    a_missing_row_is_a_fault(&k, &c.x.id, &msg_id(&m, &x), &thing(&m), "message", root.as_str(), FaultKind::Broken);
}

#[test]
fn a_notice_to_an_agent_whose_row_is_not_there_is_a_fault_and_writes_nothing() {
    let k = Keeper::new();
    let c = k.crew();
    let lead = c.team.lead.id.clone();
    let stop = order(&k, &new(&c.x.id, Order::Stop { turn: 3 }, Sender::Agent(lead.clone())));
    a_missing_row_is_a_fault(&k, &c.x.id, &id_of(&stop), &stop.thing, "agent", lead.as_str(), FaultKind::Broken);
}

#[test]
fn a_notice_placed_where_its_agent_is_whose_intent_is_not_there_is_a_fault_and_writes_nothing() {
    let k = Keeper::new();
    let c = k.crew();
    let stop = order(&k, &new(&c.x.id, Order::Stop { turn: 3 }, Sender::Agent(c.team.lead.id.clone())));
    // An id that names no intent has no team (chat.md 4): routing refuses its channel.
    a_missing_row_is_a_fault(&k, &c.x.id, &id_of(&stop), &stop.thing, "intent", c.team.intent.as_str(), FaultKind::Refused);
}

#[test]
fn a_notice_to_a_sender_of_another_intent_than_its_channel_is_a_fault() {
    // Both rows are there and do not fit: the stop's sender is the lead of another team, its
    // notice goes in this team's channel; routing refuses it, which is wrong.
    let k = Keeper::new();
    let c = k.crew();
    let other = k.crew();
    let stop = order(&k, &new(&c.x.id, Order::Stop { turn: 3 }, Sender::Agent(other.team.lead.id.clone())));
    let s = Statement { id: id_of(&stop), state: State::Unknown, reason: None, generation: Some(1), turn: None };
    let r = k.try_on(|d, u| d.stated(u, &c.x.id, &s));
    assert!(r.is_err(), "{r:?}");
    assert_eq!(k.row(&stop.thing).state, State::Waiting, "nothing of it was written");
}

// The page's reads (page.md section 9, 5.3): a set of things' rows with their times, and an
// agent's line.

#[test]
fn a_set_of_things_reads_the_rows_they_have_with_their_times() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let (a, b) = (k.post(&c, Who::Human, x.clone(), "a"), k.post(&c, Who::Human, x.clone(), "b"));
    let to_user = k.post(&c, worker(&c), Recipient::Human, "no row");
    state(&k, &c.x.id, &msg_id(&a, &x), State::Begun, None, None);
    let got = k.w.n.b.read(|v| workriver::delivery::of_things(k.w.n.b, v, &[thing(&a), thing(&b), thing(&to_user)])).unwrap();
    let mut got: Vec<_> = got.into_iter().map(|t| (t.row.thing.clone(), t.row.state, t.created_at.is_empty(), t.begun_at.is_some())).collect();
    got.sort();
    let mut want = vec![(thing(&a), State::Begun, false, true), (thing(&b), State::Waiting, false, false)];
    want.sort();
    assert_eq!(got, want, "the message to the user has no row; only the begun one has its time");
    // Back to do ("cannot be used now", delivery.md 5): its begun time goes with it.
    state(&k, &c.x.id, &msg_id(&a, &x), State::Waiting, None, None);
    let back = k.w.n.b.read(|v| workriver::delivery::of_things(k.w.n.b, v, &[thing(&a)])).unwrap();
    assert_eq!((back[0].row.state, back[0].begun_at.clone()), (State::Waiting, None));
    assert!(k.w.n.b.read(|v| workriver::delivery::of_things(k.w.n.b, v, &[])).unwrap().is_empty());
}

#[test]
fn a_line_places_the_waiting_messages_by_order_number_then_written_number() {
    let k = Keeper::new();
    let c = k.crew();
    let x = Recipient::Agent(c.x.id.clone());
    let first = k.post(&c, Who::Human, x.clone(), "the user's first");
    let by_worker = k.post(&c, worker(&c), x.clone(), "a worker's, level 4000");
    let by_user = k.post(&c, Who::Human, x.clone(), "the user's second, level 1000: before the worker's");
    let stop = order(&k, &new(&c.x.id, Order::Stop { turn: 1 }, Sender::User));
    let line = |k: &Keeper| k.w.n.b.read(|v| workriver::delivery::line(k.w.n.b, v, &c.x.id)).unwrap();
    let l = line(&k);
    let places: Vec<_> = [&first, &by_user, &by_worker].iter().map(|m| l.place(&thing(m))).collect();
    assert_eq!(places, [Some(1), Some(2), Some(3)]);
    assert_eq!(l.place(&stop.thing), None, "a stop is not among the messages");
    // The first is begun: it has no place, and the others move up.
    state(&k, &c.x.id, &msg_id(&first, &x), State::Begun, None, None);
    let l = line(&k);
    assert_eq!([l.place(&thing(&first)), l.place(&thing(&by_user)), l.place(&thing(&by_worker))], [None, Some(1), Some(2)]);
    // An ended row has none either.
    state(&k, &c.x.id, &msg_id(&first, &x), State::Effect, None, Some(1));
    let l = line(&k);
    assert_eq!([l.place(&thing(&first)), l.place(&thing(&by_user)), l.place(&thing(&by_worker))], [None, Some(1), Some(2)]);
    let other = k.w.n.b.read(|v| workriver::delivery::line(k.w.n.b, v, &c.y.id)).unwrap();
    assert_eq!(other.place(&thing(&by_user)), None, "another agent's line is its own");
}

// R8 and the closes of a start.

/// A sweep's close is read, not written: the unit that accounts for its start ends it with
/// every other close of that start (`start_over`), and then the sweep finds it ended.
#[test]
fn a_sweep_finds_its_close_open_until_its_start_is_accounted_for() {
    let k = Keeper::new();
    let c = k.crew();
    let close = order(&k, &new(&c.x.id, Order::Close, Sender::System));
    let swept = |agent: &AgentId, thing: &ThingId| k.w.n.b.read(|v| k.d().swept(v, agent, 1, thing)).unwrap();
    assert!(swept(&c.x.id, &close.thing));
    let later = order(&k, &New { generation: 2, ..new(&c.x.id, Order::Close, Sender::System) });
    assert!(!swept(&c.x.id, &later.thing), "a close of another start");
    let stop = order(&k, &new(&c.x.id, Order::Stop { turn: 4 }, Sender::User));
    assert!(!swept(&c.x.id, &stop.thing), "an order other than a close");
    assert_eq!(k.row(&close.thing).state, State::Waiting, "a read");
    k.on(|d, u| d.start_over(u, &c.x.id, 1));
    assert_eq!(k.row(&close.thing).state, State::Effect);
    assert!(!swept(&c.x.id, &close.thing), "ended");
    let other = order(&k, &new(&c.x.id, Order::Close, Sender::System));
    assert!(!swept(&c.y.id, &other.thing), "nor a row of another agent");
    assert!(failed_notices(&k).is_empty());
}

#[test]
fn the_closes_of_a_start_are_the_user_s_first_then_by_written_number() {
    let k = Keeper::new();
    let c = k.crew();
    let system = order(&k, &new(&c.x.id, Order::Close, Sender::System));
    let user = order(&k, &new(&c.x.id, Order::Close, Sender::User));
    let later = New { generation: 2, ..new(&c.x.id, Order::Close, Sender::User) };
    let _ = order(&k, &later);
    let closes = k.w.n.b.read(|v| workriver::delivery::closes_of(k.w.n.b, v, &c.x.id, 1)).unwrap();
    assert_eq!(closes.iter().map(|d| d.thing.clone()).collect::<Vec<_>>(), vec![user.thing.clone(), system.thing.clone()]);
    state(&k, &c.x.id, &id_of(&user), State::Effect, None, None);
    let open = k.w.n.b.read(|v| workriver::delivery::closes_open(k.w.n.b, v, &c.x.id)).unwrap();
    assert_eq!(open.iter().map(|d| d.thing.clone()).collect::<Vec<_>>(), vec![system.thing, later.thing]);
}

// What a post writes is one unit; blind reviewers.

/// Takes a row of `table` away behind the store's back: a broken store, since no code of
/// ours deletes one.
fn remove_row(k: &Keeper, table: &str, id: &str) {
    assert_eq!(k.w.n.raw().execute(&format!("DELETE FROM {table} WHERE id = ?1"), [id]).unwrap(), 1);
}

/// How many rows of the message and of the delivery tables there are.
fn written(k: &Keeper) -> (i64, i64) {
    let raw = k.w.n.raw();
    let count = |t: &str| raw.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0)).unwrap();
    (count("message"), count("delivery"))
}

/// The one change of behaviour of step 4 (d): a post and its delivery row are one unit. A
/// worker's delivery note posts to its teamlead; the message is written, then its delivery
/// row's insert fails (a trigger of this test's own, with an error no other code raises).
/// The command fails with that error, and neither the message nor any row is left: had the
/// row been written in a unit of its own, the message would stay.
#[test]
fn a_post_whose_delivery_row_fails_after_the_message_is_written_fails_whole() {
    use workriver::work::Kind as TaskKind;
    let k = Keeper::new();
    let c = k.crew();
    let w = &k.w;
    let x = w.n.caller_of(&c.x);
    let task = w.task(&c.team, TaskKind::Implement, None);
    let _ = w.work().assign(&c.team.tl, &task, &c.x.id).unwrap();
    let _ = w.work().start_task(&x, &task).unwrap();
    let state = |k: &Keeper| k.w.n.raw().query_row("SELECT state FROM task WHERE id = ?1", [task.as_str()], |r| r.get::<_, String>(0)).unwrap();
    let before = written(&k);
    w.n.raw().execute_batch("CREATE TRIGGER no_row BEFORE INSERT ON delivery BEGIN SELECT RAISE(ABORT, 'no delivery row, by this test'); END;").unwrap();
    let r = w.work().deliver(&x, &task, &node::world::note("done"));
    assert!(r.as_ref().is_err_and(|e| e.to_string().contains("no delivery row, by this test")), "{r:?}");
    assert_eq!(written(&k), before, "no message and no delivery row");
    assert_eq!(state(&k), "doing", "nor the task's delivery");
    w.n.raw().execute_batch("DROP TRIGGER no_row;").unwrap();
    let _ = w.work().deliver(&x, &task, &node::world::note("done")).unwrap();
    assert_eq!(written(&k), (before.0 + 1, before.1 + 1), "the message and its row");
    assert_eq!(state(&k), "delivered");
}

/// A blind review of the crew's team, its task made by the teamlead, and a worker made for
/// it, present at generation 1.
fn blind_reviewer(k: &Keeper, c: &Crew) -> (AgentId, workriver::ids::TaskId) {
    use workriver::work::{Kind as TaskKind, NewTask};
    let w = &k.w;
    let xc = w.n.caller_of(&c.x);
    let implement = w.delivered(&c.team, TaskKind::Implement, None, &c.x.id, &xc, None);
    let new = NewTask { blind: true, reviews: Some(implement), ..w.new_task(&c.team, TaskKind::Review, "review it") };
    let review = w.work().add_task(&c.team.tl, &c.team.intent, &new).unwrap();
    let (reviewer, _) = w.blind_worker(&c.team, &review, &node::world::model("codex", None));
    (reviewer.id, review)
}

/// The blind review `agent`'s row names, as a binding reads it: the row, then its task.
fn blind_of(k: &Keeper, agent: &AgentId) -> Result<Option<workriver::access::BlindTask>, Fault> {
    use workriver::access::Facts;
    k.w.n.b.read(|v| {
        let row = Facts::agent(k.w.n.access, v, agent)?.expect("the agent's row");
        row.blind.as_ref().map(|t| Facts::blind(k.w.n.access, v, t)).transpose()
    })
}

#[test]
fn a_blind_worker_whose_task_is_not_there_is_a_fault_never_an_ordinary_worker() {
    let k = Keeper::new();
    let c = k.crew();
    let (reviewer, review) = blind_reviewer(&k, &c);
    let blind = |k: &Keeper| blind_of(k, &reviewer);
    assert!(matches!(blind(&k), Ok(Some(t)) if t.task == review));
    remove_row(&k, "task", review.as_str());
    assert!(matches!(blind(&k), Err(f) if f.kind == workriver_unit::FaultKind::Broken), "a fault, never an ordinary worker's scope");
    // A message to it in the channel, out of its thread: whether it may read it cannot be
    // told, so the post fails whole and writes nothing.
    let before = written(&k);
    let r = k.try_post(&c.team.intent, None, Who::System, Recipient::Agent(reviewer.clone()), "out of its thread");
    assert!(r.is_err(), "{r:?}");
    assert_eq!(written(&k), before, "no message and no delivery row");
}

#[test]
fn a_blind_task_an_agent_s_row_names_that_is_here_and_not_blind_is_a_fault() {
    let k = Keeper::new();
    let c = k.crew();
    let (reviewer, review) = blind_reviewer(&k, &c);
    k.w.n.raw().execute("UPDATE task SET blind = 0 WHERE id = ?1", [review.as_str()]).unwrap();
    let r = blind_of(&k, &reviewer);
    assert!(r.is_err(), "here and wrong: a fault: {r:?}");
    let r = k.try_post(&c.team.intent, None, Who::System, Recipient::Agent(reviewer.clone()), "to it");
    assert!(matches!(r, Err(workriver::access::Error::Fault(_))), "{r:?}");
}

#[test]
fn a_task_marked_blind_of_a_kind_never_done_blind_is_a_fault() {
    let k = Keeper::new();
    let c = k.crew();
    let (reviewer, review) = blind_reviewer(&k, &c);
    k.w.n.raw().execute("UPDATE task SET kind = 'implement' WHERE id = ?1", [review.as_str()]).unwrap();
    let r = blind_of(&k, &reviewer);
    assert!(r.is_err(), "an implement task is never blind: {r:?}");
}

/// The card of what the user sent and did not get through (page.md 8.1) is drawn by its
/// record: the thing's kind and how it ended in section 9's words, by the one function a
/// message's delivery has, and for an answer the card of the request it answered. It is R24's
/// part, the user's alone: absent for anyone else who reads the notice.
#[test]
fn a_notice_of_what_did_not_get_through_says_what_it_was_and_how_it_ended_to_the_user_alone() {
    use workriver::views::said::Word;
    let k = Keeper::new();
    let c = k.crew();
    let m = k.post(&c, Who::Human, Recipient::Agent(c.x.id.clone()), "a message");
    state(&k, &c.x.id, &msg_id(&m, &Recipient::Agent(c.x.id.clone())), State::NotDone, Some(reason::REFUSED), None);
    let stop = order(&k, &new(&c.x.id, Order::Stop { turn: 4 }, Sender::User));
    state(&k, &c.x.id, &id_of(&stop), State::NotDone, Some(reason::CANNOT_READ), None);
    let answer = k.w.n.answer(&c.x.id, 1, 9, "accept");
    state(&k, &c.x.id, &order_id(&answer), State::NotDone, Some(reason::REQUEST_ENDED), None);
    let card = k.w.n.b.read(|v| Ok::<_, Fault>(workriver::inputs::card_of(k.w.n.b, v, &answer)?)).unwrap();
    let notices = failed_notices(&k);
    assert_eq!(notices.len(), 3, "{notices:?}");
    let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(c.team.intent.clone()));
    let read = |caller: &node::Calling| {
        k.w.n.b
            .read(|v| {
                let scope = workriver::access::chat::scope(&caller.principal(v)?)?;
                let page = k.w.n.chat.read(v, &scope, place.clone(), None, 50).unwrap();
                workriver::views::messages(k.w.n.b, v, k.w.n.chat, caller, page.messages)
            })
            .unwrap()
            .items
    };
    let mine = read(&k.w.user);
    let failed = |thing: &ThingId| mine.iter().find(|p| p.message.record.as_ref().is_some_and(|r| r.kind == "delivery_failed" && r.id == thing.as_str())).unwrap_or_else(|| panic!("the notice of {thing}")).failed.clone().expect("the user's part");
    let of = |thing: &ThingId| {
        let f = failed(thing);
        (f.said.kind, f.said.word, f.said.reason, f.said.agent, f.card)
    };
    assert_eq!(of(&thing(&m)), (Kind::Message, Word::DidNotTakeEffect, Some(reason::REFUSED.into()), c.x.id.clone(), None));
    assert_eq!(of(&stop.thing), (Kind::Stop, Word::NotDeliveredEnded, Some(reason::CANNOT_READ.into()), c.x.id.clone(), None));
    assert_eq!(of(&answer), (Kind::Answer, Word::NotDeliveredEnded, Some(reason::REQUEST_ENDED.into()), c.x.id.clone(), Some(card)));
    // Nobody else reads it: the teamlead reads the channel and none of these parts.
    let theirs = read(&k.w.n.caller_of(&c.team.lead));
    assert!(theirs.iter().filter(|p| p.message.record.as_ref().is_some_and(|r| r.kind == "delivery_failed")).all(|p| p.failed.is_none()), "R24 is the user's");
}
