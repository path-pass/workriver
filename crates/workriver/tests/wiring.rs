//! `access`, `work` and `merges` wired to the chat crate, over the real SQLite backend with all
//! the owners' tables in one database (chat.md sections 2 to 7, code.md 4.5): every record
//! card and notice is in its channel or thread with its record, addressed to its recipient,
//! written in its side's stream; the agents' runtime, stood in here, hands them over in
//! order to the right agent with the scope `access` builds from the agent's row.

mod node;

use std::sync::atomic::{AtomicU32, Ordering};

use node::world::*;
use workriver::access::chat::{self, Channel, Place, PlaceFacts, Scope};
use workriver::access::{Action, Caller, Error, Target, authorize};
use workriver::ids::{AgentId, IntentId, MachineId, MessageId, TaskId};
use workriver::merges::{self, Merges, Way};
use workriver::work::{self, Delivery, Kind, Level, NewFinding, NewLine, NewTask, Others, Task, Work};
use workriver_chat::{Accept, Author, AuthorTurn, Confirm, Inputs, Message, Outcome, Pending, Posts, Progress, Recipient, Taken, Target as To, Turn};
use workriver_store::{Sqlite, Stream};
use workriver_unit::{Backend, Side};

/// `work` and `merges` as `node` puts them together: posting through chat, with the inputs'
/// counter stood in.
struct Wired<'a> {
    w: &'a World,
    posts: work::ChatPosts<'a, Sqlite>,
    merge_posts: merges::ChatPosts<'a, Sqlite>,
}

impl<'a> Wired<'a> {
    fn new(w: &'a World) -> Wired<'a> {
        let n = &w.n;
        Wired { w, posts: work::ChatPosts { b: n.b, chat: n.chat, counter: n.stand }, merge_posts: merges::ChatPosts { b: n.b, chat: n.chat, counter: n.stand } }
    }

    fn work(&self) -> Work<'_, Sqlite> {
        Work { b: self.w.n.b, here: &self.w.here, others: self.w.n.stand, posts: &self.posts }
    }

    fn merges(&self) -> Merges<'_, Sqlite> {
        Merges { b: self.w.n.b, here: &self.w.here, posts: &self.merge_posts }
    }
}

/// The user's chat scope, as `access` builds it in a view.
fn user_scope(w: &World) -> Scope {
    w.n.b.read(|v| chat::scope(w.n.b, v, &w.user.principal(v)?)).unwrap()
}

/// The scope of an agent that is not the caller: from its row and the blind review it holds,
/// read in one view (chat.md 5).
fn scope_of(w: &World, agent: &AgentId) -> Scope {
    w.n.b
        .read(|v| {
            let row = Others::agent(w.n.stand, v, agent)?.expect("the agent's row");
            let blind = work::blind_task(w.n.b, v, agent)?;
            chat::scope_of(w.n.b, v, &row.agent, blind.as_ref())
        })
        .unwrap()
}

/// Every message of a place, oldest first, as the user reads it (a thread: its root, then
/// its replies).
fn all(w: &World, place: &Place) -> Vec<Message> {
    let scope = user_scope(w);
    let page = w.n.b.read(|v| w.n.chat.read(v, &scope, place.clone(), None, 200, scope.hub.clone())).unwrap();
    assert!(page.older.is_none(), "one page holds the place");
    page.messages
}

/// The stream a message was written in, by the owner of its row.
fn stream_of(w: &World, m: &MessageId) -> String {
    w.n.raw().query_row("SELECT owner FROM message WHERE id = ?1", [m.as_str()], |r| r.get(0)).unwrap()
}

fn project_stream() -> String {
    Stream::PROJECT.owner().to_string()
}

fn machine_stream(me: &MachineId) -> String {
    Stream::machine(me).owner().to_string()
}

fn intent_channel(intent: &IntentId) -> Place {
    Place::main(Channel::Intent(intent.clone()))
}

fn thread(intent: &IntentId, root: &MessageId) -> Place {
    Place::thread(Channel::Intent(intent.clone()), root.clone())
}

/// The replies of a task's thread, oldest first, after its root.
fn replies(w: &World, intent: &IntentId, root: &MessageId) -> Vec<Message> {
    let mut all = all(w, &thread(intent, root));
    assert_eq!(&all.remove(0).id, root, "a thread's root comes first");
    all
}

fn task(w: &World, id: &TaskId) -> Task {
    w.n.b.read(|v| work::show_task(w.n.b, v, w.n.stand, &w.user, id)).unwrap().task
}

/// What a card or notice says of itself: its record, author, recipient and side.
fn card(m: &Message) -> (&str, &str, Author, Option<Recipient>, Option<Side>) {
    let r = m.record.as_ref().expect("a system message shows its record");
    (r.kind.as_str(), r.id.as_str(), m.author.clone(), m.recipient.clone(), m.recipient_side.clone())
}

static TURNS: AtomicU32 = AtomicU32::new(1);

/// The agents' runtime, stood in: hands the next message to `agent` on `side` as the text
/// says (accept, the prompt's confirmation, its turn's end), and returns it with the form the
/// agent is given. While the delivery is in progress nothing else is offered for it.
fn hand_over(w: &World, agent: &AgentId, side: &Side) -> Option<(Pending, String)> {
    let chat = w.n.chat;
    let scope = scope_of(w, agent);
    let p = w.n.b.read(|v| chat.next_for(v, &scope, Inputs::Open)).unwrap()?;
    let m = p.message.clone().expect("the agent may read the message it is offered");
    assert_eq!(m.recipient_side.as_ref(), Some(side), "a delivery's functions run on its message's side");
    let generation = w.n.stand_agent(agent).generation;
    let target = To { scope: &scope, generation };
    let taken = w.n.b.write(side, |u| chat.accept(u, p.key.clone(), Some(target), Accept::Accepted, Inputs::Open)).unwrap();
    assert_eq!(taken, Taken::Accepted);
    assert_eq!(w.n.b.read(|v| chat.next_for(v, &scope, Inputs::Open)).unwrap(), None, "one delivery in progress per agent");
    // Accepted again: the receipt that was there, nothing written, never prompted on.
    assert!(matches!(w.n.b.write(side, |u| chat.accept(u, p.key.clone(), Some(target), Accept::Accepted, Inputs::Open)).unwrap(), Taken::Already(_)));
    let turn = Turn { agent: agent.clone(), generation, n: TURNS.fetch_add(1, Ordering::Relaxed) };
    w.n.b.write(side, |u| chat.confirm(u, p.key.clone(), turn.clone(), Confirm::Handed)).unwrap();
    w.n.b.write(side, |u| chat.turn_ended(u, turn.clone(), Some(p.key.clone()), Posts::Unknown)).unwrap();
    // The role in the head is the author's, from workriver's records.
    let role = match &m.author {
        Author::Agent(a) => Some(w.n.stand_agent(a).role),
        _ => None,
    };
    Some((p, m.form(role)))
}

/// What `agent` is handed, in order, until nothing waits for it.
fn handed(w: &World, agent: &AgentId, side: &Side) -> Vec<(Pending, String)> {
    std::iter::from_fn(|| hand_over(w, agent, side)).collect()
}

#[test]
fn every_card_and_notice_of_a_team_s_work_is_posted_routed_and_handed_over_as_chat_md_says() {
    let w = World::new();
    let wired = Wired::new(&w);
    let me = w.n.me.clone();
    let on_me = Side::Machine(me.clone());

    // The user makes an intent of the project it made and delegates it here; X1 starts its
    // team (the agents' runtime stood in: its launch completes).
    let intent = wired.work().add_intent(&w.user, &w.project, &new_intent("wired")).unwrap();
    wired.work().delegate(&w.user, &intent, &me, None, None).unwrap();
    let lead = wired.work().start_team(&Caller::workriver(), &intent).unwrap().expect("X1 starts the team");
    w.launched(&intent, Ok(()));
    w.n.set_life(&lead, "running", false, None);
    let tl = w.n.caller_of(&w.n.stand_agent(&lead));

    // The teamlead adds a line and a task and assigns it; the worker delivers it.
    let line = wired.work().add_line(&tl, &intent, &NewLine { title: "a line".into(), repository: Some(w.remote.clone()), branch: Some("feat/x".into()), ..NewLine::default() }).unwrap();
    let implement = wired.work().add_task(&tl, &intent, &NewTask { line: Some(line.clone()), ..new_task(Kind::Implement, "build it") }).unwrap();
    let (worker, wc) = w.worker(&Team { intent: intent.clone(), lead: w.n.stand_agent(&lead), tl: tl.clone() }, &model("claude", None));
    wired.work().assign(&tl, &implement, &worker.id).unwrap();
    wired.work().start_task(&wc, &implement).unwrap();
    wired.work().deliver(&wc, &implement, &note("built")).unwrap();

    // A blind review of it, by another worker, with one finding.
    let review = wired.work().add_task(&tl, &intent, &NewTask { line: Some(line.clone()), blind: true, reviews: Some(implement.clone()), ..new_task(Kind::Review, "review it") }).unwrap();
    let (reviewer, rc) = w.worker(&Team { intent: intent.clone(), lead: w.n.stand_agent(&lead), tl: tl.clone() }, &model("codex", None));
    wired.work().assign(&tl, &review, &reviewer.id).unwrap();
    // Handed over while it holds the blind review: its scope is its thread, and the message
    // to it is in that thread.
    let blind = scope_of(&w, &reviewer.id);
    assert!(matches!(&blind.read, chat::Places::Thread { root, .. } if *root == task(&w, &review).thread_root));
    let to_reviewer = handed(&w, &reviewer.id, &on_me);
    assert_eq!(to_reviewer.len(), 1);
    let m = to_reviewer[0].0.message.as_ref().unwrap();
    assert_eq!((card(m).0, card(m).1), ("task", review.as_str()));
    assert_eq!(m.place, thread(&intent, &task(&w, &review).thread_root));
    wired.work().start_task(&rc, &review).unwrap();
    let findings = vec![NewFinding { level: Level::P2, text: "a finding".into() }];
    let finding = wired.work().deliver(&rc, &review, &Delivery { note: "reviewed".into(), findings, reviewed_sha: Some("aaa111".into()) }).unwrap().remove(0);
    // After it delivers it is an ordinary worker again.
    assert_eq!(scope_of(&w, &reviewer.id).read, chat::Places::Intent(intent.clone()));

    // A gate after the review waits for the user (X17).
    let gate = wired.work().add_task(&tl, &intent, &NewTask { after: vec![review.clone()], ..new_task(Kind::Gate, "try it") }).unwrap();
    assert!(wired.work().make_gate_wait(&Caller::workriver(), &gate).unwrap());

    // The line closes with its handoff; its merge is requested, queued, given its turn by the
    // manager, and its result recorded.
    wired.work().close_line(&tl, &line, "the line's handoff").unwrap();
    let request = wired.merges().request(&tl, &line, "feat/x", "aaa111").unwrap();
    wired.merges().queue(&w.mc, &request).unwrap();
    wired.merges().turn(&w.mc, &request).unwrap();
    wired.merges().done(&tl, &request, "bbb222", Way::MergeCommit).unwrap();

    let (t_impl, t_review, t_gate) = (task(&w, &implement), task(&w, &review), task(&w, &gate));
    let system = Author::System;
    let lead_author = Author::Agent(lead.clone());
    let manager_side = Some(Side::Project);

    // The intent's main line: the tasks' roots, the handoff, the request and the result, in
    // the order the team's machine placed them; the manager's turn was written on the page
    // machine's side and waits at the end, unplaced, until the team's machine places it.
    let main = all(&w, &intent_channel(&intent));
    let shown: Vec<_> = main.iter().map(card).collect();
    assert_eq!(shown, vec![
        ("task", implement.as_str(), system.clone(), None, None),
        ("task", review.as_str(), system.clone(), None, None),
        ("task", gate.as_str(), system.clone(), None, None),
        ("line", line.as_str(), lead_author.clone(), Some(Recipient::Manager), manager_side.clone()),
        ("merge_request", request.as_str(), lead_author.clone(), Some(Recipient::Manager), manager_side.clone()),
        ("merge_result", request.as_str(), lead_author.clone(), Some(Recipient::Manager), manager_side.clone()),
        ("merge_request", request.as_str(), Author::Agent(w.manager.id.clone()), Some(Recipient::Teamlead), Some(on_me.clone())),
    ]);
    assert!(main[..6].iter().all(|m| m.pos.is_some() && m.ord.is_none() && stream_of(&w, &m.id) == machine_stream(&me)));
    let turn = &main[6];
    assert_eq!((turn.pos, turn.ord.is_some(), stream_of(&w, &turn.id)), (None, true, project_stream()));
    // The tasks' threads are under their roots.
    assert_eq!([&t_impl.thread_root, &t_review.thread_root, &t_gate.thread_root], [&main[0].id, &main[1].id, &main[2].id]);
    // The team's machine places what arrived from the page machine's side.
    assert_eq!(w.n.b.write(&on_me, |u| w.n.chat.order_arrived(u, &on_me, 10)).unwrap(), 1);
    let placed = all(&w, &intent_channel(&intent));
    assert!(placed[6].id == turn.id && placed[6].pos > placed[5].pos);

    // The implementation's thread: "assigned to you" to the worker, the delivery note to the
    // teamlead, which the task keeps as its delivery.
    let implement_thread = replies(&w, &intent, &t_impl.thread_root);
    let shown: Vec<_> = implement_thread.iter().map(card).collect();
    assert_eq!(shown, vec![
        ("task", implement.as_str(), lead_author.clone(), Some(Recipient::Agent(worker.id.clone())), Some(on_me.clone())),
        ("task", implement.as_str(), Author::Agent(worker.id.clone()), Some(Recipient::Teamlead), Some(on_me.clone())),
    ]);
    assert_eq!(implement_thread[1].text, "built");
    assert_eq!(t_impl.delivery.as_ref(), Some(&implement_thread[1].id));
    // The review's thread: its delivery is one notice and one card per finding.
    let review_thread = replies(&w, &intent, &t_review.thread_root);
    let shown: Vec<_> = review_thread.iter().map(card).collect();
    let reviewer_author = Author::Agent(reviewer.id.clone());
    assert_eq!(shown, vec![
        ("task", review.as_str(), lead_author.clone(), Some(Recipient::Agent(reviewer.id.clone())), Some(on_me.clone())),
        ("task", review.as_str(), reviewer_author.clone(), Some(Recipient::Teamlead), Some(on_me.clone())),
        ("finding", finding.as_str(), reviewer_author.clone(), None, None),
    ]);
    // The gate's thread: it waits for the user, who is not prompted but has it unread.
    let gate_thread = replies(&w, &intent, &t_gate.thread_root);
    assert_eq!(gate_thread.iter().map(card).collect::<Vec<_>>(), vec![("task", gate.as_str(), system.clone(), Some(Recipient::Human), None)]);
    let user = user_scope(&w);
    let unread = w.n.b.read(|v| w.n.chat.unread(v, &user)).unwrap();
    assert_eq!(unread.iter().map(|u| (u.place.clone(), u.count)).collect::<Vec<_>>(), vec![(thread(&intent, &t_gate.thread_root), 1)]);
    // Nothing in the project's channel.
    assert!(all(&w, &Place::main(Channel::Project(w.project.clone()))).is_empty());

    // Hand-over. The teamlead: with the page machine's inputs held its own team's messages go
    // on; open, the manager's turn (an input, by `ord`) first, then its channel's by `pos`.
    let lead_scope = scope_of(&w, &lead);
    let first_held = w.n.b.read(|v| w.n.chat.next_for(v, &lead_scope, Inputs::Held)).unwrap().unwrap();
    assert_eq!((first_held.input, first_held.key.message.clone()), (false, implement_thread[1].id.clone()));
    let to_lead = handed(&w, &lead, &on_me);
    let got: Vec<_> = to_lead.iter().map(|(p, _)| (p.key.message.clone(), p.input)).collect();
    assert_eq!(got, vec![(turn.id.clone(), true), (implement_thread[1].id.clone(), false), (review_thread[1].id.clone(), false)]);
    assert!(to_lead[1].1.starts_with(&format!("[workriver: message {} from agent {}, the worker in the intent channel {intent}, the thread of message {}; a notice of task {implement}]\nbuilt", implement_thread[1].id, worker.id, t_impl.thread_root)), "{}", to_lead[1].1);
    assert!(to_lead[0].1.contains(&format!("from agent {}, the manager", w.manager.id)), "{}", to_lead[0].1);
    // The worker: its assignment, from the teamlead.
    let to_worker = handed(&w, &worker.id, &on_me);
    assert_eq!(to_worker.iter().map(|(p, _)| p.key.message.clone()).collect::<Vec<_>>(), vec![implement_thread[0].id.clone()]);
    assert!(to_worker[0].1.contains(&format!("from agent {lead}, the teamlead")));
    // The manager, on the page machine's side: the handoff, the request, the result.
    let to_manager = handed(&w, &w.manager.id, &Side::Project);
    assert_eq!(to_manager.iter().map(|(p, _)| p.key.message.clone()).collect::<Vec<_>>(), vec![main[3].id.clone(), main[4].id.clone(), main[5].id.clone()]);
    // Nothing more waits for anyone; the user's is not a delivery.
    for (a, side) in [(&lead, &on_me), (&worker.id, &on_me), (&reviewer.id, &on_me), (&w.manager.id, &Side::Project)] {
        assert!(hand_over(&w, a, side).is_none());
    }
    // Every receipt is on its message's side and confirmed.
    let read = all(&w, &intent_channel(&intent));
    for m in read.iter().filter(|m| matches!(m.recipient, Some(Recipient::Manager | Recipient::Teamlead))) {
        let r = m.receipt.as_ref().unwrap_or_else(|| panic!("{:?} has its receipt", m.record));
        assert_eq!((r.progress, r.outcome), (Progress::Confirmed, Some(Outcome::Ended)));
    }
}

#[test]
fn the_page_machine_s_notices_carry_an_ord_and_reach_the_teamlead_on_its_machine() {
    let w = World::new();
    let wired = Wired::new(&w);
    let me = w.n.me.clone();
    let on_me = Side::Machine(me.clone());
    let t = w.team("first");
    // A merge sent back by the manager, and the intent superseded by the user: both written
    // on the page machine's side, to the teamlead, each with the next `ord`.
    let line = w.line(&t, Some(&w.remote));
    wired.work().close_line(&t.tl, &line, "the handoff").unwrap();
    let request = wired.merges().request(&t.tl, &line, "feat/x", "aaa111").unwrap();
    wired.merges().queue(&w.mc, &request).unwrap();
    wired.merges().send_back(&w.mc, &request, "take main in first").unwrap();
    let next = wired.work().supersede(&w.user, &t.intent, &new_intent("second"), None).unwrap();

    let main = all(&w, &intent_channel(&t.intent));
    let p_side: Vec<_> = main.iter().filter(|m| m.ord.is_some()).collect();
    assert_eq!(p_side.iter().map(|m| card(m)).collect::<Vec<_>>(), vec![
        ("merge_request", request.as_str(), Author::Agent(w.manager.id.clone()), Some(Recipient::Teamlead), Some(on_me.clone())),
        ("intent", t.intent.as_str(), Author::Human, Some(Recipient::Teamlead), Some(on_me.clone())),
    ]);
    assert_eq!((p_side[0].text.as_str(), p_side[1].text.clone()), ("take main in first", format!("The intent is superseded by intent {next}.")));
    assert!(p_side[0].ord < p_side[1].ord);
    assert!(p_side.iter().all(|m| stream_of(&w, &m.id) == project_stream() && m.pos.is_none()));
    // Every other message of the channel is the team machine's own, with no `ord`.
    assert!(main.iter().filter(|m| m.ord.is_none()).all(|m| stream_of(&w, &m.id) == machine_stream(&me)));
    // The teamlead is handed both, in `ord` order, before its team's own; held, neither.
    let lead_scope = scope_of(&w, &t.lead.id);
    assert!(w.n.b.read(|v| w.n.chat.next_for(v, &lead_scope, Inputs::Held)).unwrap().is_none());
    let to_lead: Vec<_> = handed(&w, &t.lead.id, &on_me).into_iter().map(|(p, _)| p.key.message).collect();
    assert_eq!(to_lead, vec![p_side[0].id.clone(), p_side[1].id.clone()]);
}

#[test]
fn a_post_that_names_no_place_answers_where_its_turn_s_delivery_was() {
    let w = World::new();
    let wired = Wired::new(&w);
    let me = w.n.me.clone();
    let on_me = Side::Machine(me.clone());
    let t = w.team("answer");
    let id = wired.work().add_task(&t.tl, &t.intent, &new_task(Kind::Implement, "do it")).unwrap();
    let (worker, wc) = w.worker(&t, &model("claude", None));
    wired.work().assign(&t.tl, &id, &worker.id).unwrap();
    let place = thread(&t.intent, &task(&w, &id).thread_root);

    // The runtime hands the assignment over and the prompt starts turn 1.
    let scope = scope_of(&w, &worker.id);
    let chat = w.n.chat;
    let p = w.n.b.read(|v| chat.next_for(v, &scope, Inputs::Open)).unwrap().unwrap();
    let target = To { scope: &scope, generation: 1 };
    w.n.b.write(&on_me, |u| chat.accept(u, p.key.clone(), Some(target), Accept::Accepted, Inputs::Open)).unwrap();
    let turn = Turn { agent: worker.id.clone(), generation: 1, n: 1 };
    w.n.b.write(&on_me, |u| chat.confirm(u, p.key.clone(), turn.clone(), Confirm::Handed)).unwrap();

    // The worker answers without naming a place, in its turn: the entry asks chat for the
    // place, then authorizes, routes and posts there, all in one unit.
    let posted = w.n.b
        .write(&on_me, |u| {
            let view = Sqlite::view(u);
            let pr = wc.principal(view)?;
            let by = chat::scope(w.n.b, view, &pr)?;
            let at = chat::post_place(chat, view, &by, None, &AuthorTurn(Some(turn.clone())))?;
            let team = work::team_of(w.n.b, view, &t.intent)?;
            authorize(&pr, Action::ChatPost, &Target::place(&w.project, at.clone()))?;
            let routing = chat::routing(&by, &at, Some(&Recipient::Teamlead), &PlaceFacts { team }, None)?;
            Ok::<_, Error>((at.clone(), chat.post(u, &by, at, "a question", routing, AuthorTurn(Some(turn.clone())), None)?))
        })
        .unwrap();
    assert_eq!(posted.0, place);
    // Its turn ends having posted there: the delivery was answered.
    w.n.b.write(&on_me, |u| chat.turn_ended(u, turn.clone(), Some(p.key.clone()), Posts::Complete)).unwrap();
    let in_thread = replies(&w, &t.intent, &task(&w, &id).thread_root);
    assert_eq!(in_thread.iter().map(|m| m.id.clone()).collect::<Vec<_>>(), vec![p.key.message.clone(), posted.1.clone()]);
    assert_eq!(in_thread[0].receipt.as_ref().and_then(|r| r.outcome), Some(Outcome::Answered));
    assert_eq!((in_thread[1].recipient.clone(), in_thread[1].author.clone()), (Some(Recipient::Teamlead), Author::Agent(worker.id.clone())));

    // Another agent's turn is not the caller's to name, and a worker of another intent may
    // not post in this thread.
    let other_turn = AuthorTurn(Some(Turn { agent: t.lead.id.clone(), generation: 1, n: 1 }));
    assert!(w.n.b.read(|v| chat::post_place(chat, v, &scope, None, &other_turn)).is_err());
    let other = w.team("other");
    let (stranger, sc) = w.worker(&other, &model("claude", None));
    let refused = w.n.b.read(|v| authorize(&sc.principal(v)?, Action::ChatPost, &Target::place(&w.project, place.clone())).map(|_| ()));
    assert!(matches!(refused, Err(Error::NotAllowed(_))), "{refused:?} for {}", stranger.id);
}

#[test]
fn a_manager_reaches_every_intent_channel_of_its_project_and_no_other() {
    let w = World::new();
    let t = w.team("mine");
    let place = intent_channel(&t.intent);
    let allowed = w.n.b.read(|v| authorize(&w.mc.principal(v)?, Action::ChatPost, &Target::place(&w.project, place.clone())).map(|_| ()));
    assert!(allowed.is_ok(), "{allowed:?}");
    // The same channel said to be of another project (as `team_of` would answer for one).
    let elsewhere = workriver::ids::ProjectId::parse("0193a000-0000-7000-8000-0000000000ff").unwrap();
    let refused = w.n.b.read(|v| authorize(&w.mc.principal(v)?, Action::ReadChat, &Target::place(&elsewhere, place.clone())).map(|_| ()));
    assert!(matches!(refused, Err(Error::NotAllowed(_))), "{refused:?}");
    // Chat applies the same rule with `team_of`: the manager's scope reads the channel.
    let scope = w.n.b.read(|v| chat::scope(w.n.b, v, &w.mc.principal(v)?)).unwrap();
    assert!(w.n.b.read(|v| w.n.chat.read(v, &scope, place.clone(), None, 10, scope.hub.clone())).is_ok());
}

#[test]
fn a_team_s_handoff_is_a_notice_to_the_manager_handed_over_on_the_page_machine_s_side() {
    let w = World::new();
    let wired = Wired::new(&w);
    let t = w.team("finished");
    let handoff = wired.work().finish_team(&t.tl, &t.intent, "what the team did").unwrap();
    let main = all(&w, &intent_channel(&t.intent));
    let m = main.iter().find(|m| m.id == handoff).expect("the handoff is in the intent's channel");
    assert_eq!(card(m).2, Author::Agent(t.lead.id.clone()));
    assert_eq!((card(m).0, card(m).3, card(m).4, m.text.as_str()), ("team", Some(Recipient::Manager), Some(Side::Project), "what the team did"));
    assert_eq!((m.ord, stream_of(&w, &m.id)), (None, machine_stream(&w.n.me)));
    let to_manager: Vec<_> = handed(&w, &w.manager.id, &Side::Project).into_iter().map(|(p, _)| p.key.message).collect();
    assert_eq!(to_manager, vec![handoff]);
}

#[test]
fn a_teamlead_taking_an_unassigned_task_gets_the_assignment_reply_through_chat() {
    let w = World::new();
    let wired = Wired::new(&w);
    let on_me = Side::Machine(w.n.me.clone());
    let t = w.team("taken");
    let id = wired.work().add_task(&t.tl, &t.intent, &new_task(Kind::Implement, "mine")).unwrap();
    wired.work().start_task(&t.tl, &id).unwrap();
    let in_thread = replies(&w, &t.intent, &task(&w, &id).thread_root);
    let lead = Author::Agent(t.lead.id.clone());
    assert_eq!(in_thread.iter().map(card).collect::<Vec<_>>(), vec![("task", id.as_str(), lead, Some(Recipient::Agent(t.lead.id.clone())), Some(on_me.clone()))]);
    let to_lead: Vec<_> = handed(&w, &t.lead.id, &on_me).into_iter().map(|(p, _)| p.key.message).collect();
    assert_eq!(to_lead, vec![in_thread[0].id.clone()]);
}
