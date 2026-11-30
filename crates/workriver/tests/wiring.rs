//! `access`, `work` and `merges` wired to the chat crate, over the real SQLite backend with all
//! the owners' tables in one database (chat.md sections 2 to 7, code.md 4.5): every record
//! card and notice is in its channel or thread, showing its own record, addressed to its
//! recipient, written in its side's stream, with its author's turn when that is certain;
//! `work` reads back what chat holds; and the agents' runtime, stood in here, hands them over
//! in order to the right agent with the scope `access` builds from the agent's row and blind
//! review, read anew in each call's own view or unit.

mod node;

use std::sync::atomic::{AtomicU32, Ordering};

use node::world::*;
use workriver::access::chat::{self, Channel, Place, PlaceFacts, Scope};
use workriver::access::{Action, Caller, Error, Target, authorize};
use workriver::ids::{AgentId, IntentId, MachineId, MessageId, TaskId};
use workriver::merges::Way;
use workriver::work::{self, Delivery, Kind, Level, NewFinding, NewLine, NewTask, Others, Task, TaskDetail, TeamState};
use workriver_chat::{Accept, Author, AuthorTurn, Confirm, Inputs, Message, Outcome, Pending, Posts, Progress, Reason, Recipient, Taken, Target as To, Turn};
use workriver_store::{Sqlite, Stream, View};
use workriver_unit::{Backend, Side};

/// The user's chat scope, as `access` builds it in a view.
fn user_scope(w: &World) -> Scope {
    w.n.b.read(|v| chat::scope(w.n.b, v, &w.user.principal(v)?)).unwrap()
}

/// The scope and generation of an agent that is not the caller, as the runtime has them in
/// the view or unit of the call it makes: from the agent's row and the blind review it
/// holds, read there (chat.md 5).
fn target_in(w: &World, v: &View<'_>, agent: &AgentId) -> Result<(Scope, u32), Error> {
    let row = Others::agent(w.n.stand, v, agent)?.expect("the agent's row");
    let blind = work::blind_task(w.n.b, v, agent)?;
    Ok((chat::scope_of(w.n.b, v, &row.agent, blind.as_ref())?, row.agent.generation))
}

fn scope_of(w: &World, agent: &AgentId) -> Scope {
    w.n.b.read(|v| target_in(w, v, agent)).unwrap().0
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

fn detail(w: &World, id: &TaskId) -> TaskDetail {
    w.n.b.read(|v| work::show_task(w.n.b, v, w.n.stand, &w.user, id)).unwrap()
}

fn task(w: &World, id: &TaskId) -> Task {
    detail(w, id).task
}

/// What a card or notice says of itself: its record, author, recipient and side.
fn card(m: &Message) -> (&str, &str, Author, Option<Recipient>, Option<Side>) {
    let r = m.record.as_ref().expect("a system message shows its record");
    (r.kind.as_str(), r.id.as_str(), m.author.clone(), m.recipient.clone(), m.recipient_side.clone())
}

static TURNS: AtomicU32 = AtomicU32::new(1);

/// The agents' runtime, stood in. What waits first for `agent`, offered in a view of its own
/// with the agent's scope as it is there.
fn offer(w: &World, agent: &AgentId) -> Option<Pending> {
    w.n.b
        .read(|v| {
            let (scope, _) = target_in(w, v, agent)?;
            Ok::<_, Error>(w.n.chat.next_for(v, &scope, Inputs::Open)?)
        })
        .unwrap()
}

/// The runtime accepts `p` for `agent` on `side`: the agent's scope and generation are built
/// anew in the accepting unit, from its row and blind review read there, never kept from the
/// offer (an assignment between the two changes them).
fn accept(w: &World, agent: &AgentId, side: &Side, p: &Pending) -> Taken {
    w.n.b
        .write(side, |u| {
            let (scope, generation) = target_in(w, Sqlite::view(u), agent)?;
            Ok::<_, Error>(w.n.chat.accept(u, p.key.clone(), Some(To { scope: &scope, generation }), Accept::Accepted, Inputs::Open)?)
        })
        .unwrap()
}

/// A message handed over: the offer, what the acceptance took, and for one taken, its turn
/// and the form the agent is given.
type Started = (Pending, Taken, Option<(Turn, String)>);

/// The next message for `agent` handed over and its prompt confirmed, its turn still running:
/// the offer, the acceptance, the turn the runtime returned, and the form the agent is given.
/// None when nothing waits; an offer that is not accepted (no text: the agent may not read
/// its place now) comes back with no turn and no form.
fn start(w: &World, agent: &AgentId, side: &Side) -> Option<Started> {
    let p = offer(w, agent)?;
    if let Some(m) = &p.message {
        assert_eq!(m.recipient_side.as_ref(), Some(side), "a delivery's functions run on its message's side");
    }
    let taken = accept(w, agent, side, &p);
    if taken != Taken::Accepted {
        return Some((p, taken, None));
    }
    assert_eq!(offer(w, agent), None, "one delivery in progress per agent");
    // Accepted again: the receipt that was there, nothing written, never prompted on.
    assert!(matches!(accept(w, agent, side, &p), Taken::Already(_)));
    let generation = w.n.stand_agent(agent).generation;
    let turn = Turn { agent: agent.clone(), generation, n: TURNS.fetch_add(1, Ordering::Relaxed) };
    w.n.b.write(side, |u| w.n.chat.confirm(u, p.key.clone(), turn.clone(), Confirm::Handed)).unwrap();
    let m = p.message.clone().expect("an accepted offer has its text");
    // The role in the head is the author's, from workriver's records.
    let role = match &m.author {
        Author::Agent(a) => Some(w.n.stand_agent(a).role),
        _ => None,
    };
    Some((p, taken, Some((turn, m.form(role)))))
}

fn end_turn(w: &World, side: &Side, turn: &Turn, p: &Pending) {
    w.n.b.write(side, |u| w.n.chat.turn_ended(u, turn.clone(), Some(p.key.clone()), Posts::Unknown)).unwrap();
}

/// The next message for `agent`, handed over whole: accepted, confirmed, its turn ended.
fn hand_over(w: &World, agent: &AgentId, side: &Side) -> Option<(Pending, String)> {
    let (p, taken, started) = start(w, agent, side)?;
    let (turn, form) = started.unwrap_or_else(|| panic!("{:?} was not accepted: {taken:?}", p.key));
    end_turn(w, side, &turn, &p);
    Some((p, form))
}

/// What `agent` is handed, in order, until nothing waits for it.
fn handed(w: &World, agent: &AgentId, side: &Side) -> Vec<(Pending, String)> {
    std::iter::from_fn(|| hand_over(w, agent, side)).collect()
}

#[test]
fn every_card_and_notice_of_a_team_s_work_is_posted_routed_and_handed_over_as_chat_md_says() {
    let w = World::new();
    let me = w.n.me.clone();
    let on_me = Side::Machine(me.clone());

    // The user makes an intent of the project it made and delegates it here; X1 starts its
    // team (the agents' runtime stood in: its launch completes).
    let intent = w.work().add_intent(&w.user, &w.project, &new_intent("wired")).unwrap();
    w.work().delegate(&w.user, &intent, &me, None, None).unwrap();
    let lead = w.work().start_team(&Caller::workriver(), &intent).unwrap().expect("X1 starts the team");
    w.launched(&intent, Ok(()));
    w.n.set_life(&lead, "running", false, None);
    let tl = w.n.caller_of(&w.n.stand_agent(&lead));
    let team = Team { intent: intent.clone(), lead: w.n.stand_agent(&lead), tl: tl.clone() };

    // The teamlead adds a line and a task and assigns it; the worker delivers it.
    let line = w.work().add_line(&tl, &intent, &NewLine { title: "a line".into(), repository: Some(w.remote.clone()), branch: Some("feat/x".into()), ..NewLine::default() }).unwrap();
    let implement = w.work().add_task(&tl, &intent, &NewTask { line: Some(line.clone()), ..new_task(Kind::Implement, "build it") }).unwrap();
    let (worker, wc) = w.worker(&team, &model("claude", None));
    w.work().assign(&tl, &implement, &worker.id).unwrap();
    w.work().start_task(&wc, &implement).unwrap();
    w.work().deliver(&wc, &implement, &note("built")).unwrap();

    // A blind review of it, by another worker, with one finding.
    let review = w.work().add_task(&tl, &intent, &NewTask { line: Some(line.clone()), blind: true, reviews: Some(implement.clone()), ..new_task(Kind::Review, "review it") }).unwrap();
    let (reviewer, rc) = w.worker(&team, &model("codex", None));
    w.work().assign(&tl, &review, &reviewer.id).unwrap();
    // Handed over while it holds the blind review: its scope is its thread, and the message
    // to it is in that thread.
    let blind = scope_of(&w, &reviewer.id);
    assert!(matches!(&blind.read, chat::Places::Thread { root, .. } if *root == task(&w, &review).thread_root));
    let to_reviewer = handed(&w, &reviewer.id, &on_me);
    assert_eq!(to_reviewer.len(), 1);
    let m = to_reviewer[0].0.message.as_ref().unwrap();
    assert_eq!((card(m).0, card(m).1), ("task", review.as_str()));
    assert_eq!(m.place, thread(&intent, &task(&w, &review).thread_root));
    w.work().start_task(&rc, &review).unwrap();
    let findings = vec![NewFinding { level: Level::P2, text: "a finding".into() }];
    let finding = w.work().deliver(&rc, &review, &Delivery { note: "reviewed".into(), findings, reviewed_sha: Some("aaa111".into()) }).unwrap().remove(0);
    // After it delivers it is an ordinary worker again.
    assert_eq!(scope_of(&w, &reviewer.id).read, chat::Places::Intent(intent.clone()));

    // A gate after the review waits for the user (X17).
    let gate = w.work().add_task(&tl, &intent, &NewTask { after: vec![review.clone()], ..new_task(Kind::Gate, "try it") }).unwrap();
    assert!(w.work().make_gate_wait(&Caller::workriver(), &gate).unwrap());

    // The line closes with its handoff; its merge is requested, queued, given its turn by the
    // manager, and its result recorded.
    w.work().close_line(&tl, &line, "the line's handoff").unwrap();
    let request = w.merges().request(&tl, &line, "feat/x", "aaa111").unwrap();
    let merge = w.merges().queue(&w.mc, &request).unwrap();
    w.merges().turn(&w.mc, &request).unwrap();
    w.merges().done(&tl, &request, "bbb222", Way::MergeCommit).unwrap();

    let (t_impl, t_review, t_gate) = (task(&w, &implement), task(&w, &review), task(&w, &gate));
    let system = Author::System;
    let lead_author = Author::Agent(lead.clone());
    let manager_side = Some(Side::Project);

    // The intent's main line: the tasks' roots, the handoff, the request and the result, in
    // the order the team's machine placed them, each showing its own record; the manager's
    // turn, showing the `merge` row that holds it, was written on the page machine's side and
    // waits at the end, unplaced, until the team's machine places it.
    let main = all(&w, &intent_channel(&intent));
    let shown: Vec<_> = main.iter().map(card).collect();
    assert_eq!(shown, vec![
        ("task", implement.as_str(), system.clone(), None, None),
        ("task", review.as_str(), system.clone(), None, None),
        ("task", gate.as_str(), system.clone(), None, None),
        ("line", line.as_str(), lead_author.clone(), Some(Recipient::Manager), manager_side.clone()),
        ("merge_request", request.as_str(), lead_author.clone(), Some(Recipient::Manager), manager_side.clone()),
        ("merge_result", request.as_str(), lead_author.clone(), Some(Recipient::Manager), manager_side.clone()),
        ("merge", merge.as_str(), Author::Agent(w.manager.id.clone()), Some(Recipient::Teamlead), Some(on_me.clone())),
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
    // teamlead, which the task keeps as its delivery and reads back from chat.
    let implement_thread = replies(&w, &intent, &t_impl.thread_root);
    let shown: Vec<_> = implement_thread.iter().map(card).collect();
    assert_eq!(shown, vec![
        ("task", implement.as_str(), lead_author.clone(), Some(Recipient::Agent(worker.id.clone())), Some(on_me.clone())),
        ("task", implement.as_str(), Author::Agent(worker.id.clone()), Some(Recipient::Teamlead), Some(on_me.clone())),
    ]);
    assert_eq!(implement_thread[1].text, "built");
    assert_eq!(t_impl.delivery.as_ref(), Some(&implement_thread[1].id));
    assert_eq!(detail(&w, &implement).delivery_note.as_deref(), Some("built"));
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
    // No command here said its turn: no post carries one.
    assert!(main.iter().chain(&implement_thread).chain(&review_thread).chain(&gate_thread).all(|m| m.author_turn.is_none()));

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
fn a_recipient_s_scope_is_built_in_the_unit_that_accepts_not_kept_from_the_offer() {
    // Code review P2-2, robustness P2-1: the hand-over kept the scope it offered with.
    let w = World::new();
    let on_me = Side::Machine(w.n.me.clone());
    let t = w.team("blind");
    let (worker, wc) = w.worker(&t, &model("codex", None));

    // A blind review assigned between the offer of a message and its acceptance: the
    // accepting unit's scope is the review's thread, so the message outside it is not
    // visible, and its receipt says so.
    let implement = w.task(&t, Kind::Implement, None);
    w.work().assign(&t.tl, &implement, &worker.id).unwrap();
    let first = offer(&w, &worker.id).expect("its assignment waits");
    assert!(first.message.is_some(), "an ordinary worker reads the thread");
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: Some(implement.clone()), ..new_task(Kind::Review, "review") }).unwrap();
    w.work().assign(&t.tl, &review, &worker.id).unwrap();
    assert_eq!(accept(&w, &worker.id, &on_me, &first), Taken::NotAccepted(Reason::NotVisible));
    let stored = &replies(&w, &t.intent, &task(&w, &implement).thread_root)[0];
    let r = stored.receipt.as_ref().unwrap();
    assert_eq!((r.progress, r.reason, r.target.clone()), (Progress::NotAccepted, Some(Reason::NotVisible), Some((worker.id.clone(), 1))));

    // Next, the review's own assignment, in its thread: handed over.
    let (p, _) = hand_over(&w, &worker.id, &on_me).unwrap();
    assert_eq!(card(p.message.as_ref().unwrap()).1, review.as_str());

    // A follow-up assigned while it holds the review: offered with a key and no text, since
    // the blind worker may not read that thread now. It delivers the review before the
    // runtime accepts: the accepting unit's scope is the ordinary worker's, and it is taken.
    let follow = w.task(&t, Kind::Research, None);
    w.work().assign(&t.tl, &follow, &worker.id).unwrap();
    let offered = offer(&w, &worker.id).expect("the follow-up waits");
    assert_eq!((offered.message.as_ref(), offered.key.message.clone()), (None, replies(&w, &t.intent, &task(&w, &follow).thread_root)[0].id.clone()));
    w.work().start_task(&wc, &review).unwrap();
    w.work().deliver(&wc, &review, &Delivery { note: "reviewed".into(), findings: Vec::new(), reviewed_sha: Some("c".into()) }).unwrap();
    assert_eq!(accept(&w, &worker.id, &on_me, &offered), Taken::Accepted);

    // An offer with no text, accepted while the review is still held, is refused the same way
    // and nothing is prompted.
    let (other, _) = w.worker(&t, &model("codex", None));
    let second = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: Some(implement.clone()), ..new_task(Kind::Review, "again") }).unwrap();
    w.work().assign(&t.tl, &second, &other.id).unwrap();
    let elsewhere = w.task(&t, Kind::Research, None);
    w.work().assign(&t.tl, &elsewhere, &other.id).unwrap();
    hand_over(&w, &other.id, &on_me).expect("the review's assignment");
    let (p, taken, started) = start(&w, &other.id, &on_me).expect("the other assignment waits");
    assert_eq!((p.message, taken, started.is_none()), (None, Taken::NotAccepted(Reason::NotVisible), true));
}

#[test]
fn a_record_s_post_carries_its_author_s_certain_turn_and_answers_the_delivery_of_that_turn() {
    // Robustness P2-3: every record post was written with no turn.
    let w = World::new();
    let on_me = Side::Machine(w.n.me.clone());
    let t = w.team("turn");
    let (worker, wc) = w.worker(&t, &model("claude", None));
    let id = w.task(&t, Kind::Implement, None);
    w.work().assign(&t.tl, &id, &worker.id).unwrap();
    w.work().start_task(&wc, &id).unwrap();

    // Its assignment handed over; in that turn the worker delivers, the entry certain of the
    // turn: the note carries it, and when the turn ends the assignment was answered.
    let (p, _, started) = start(&w, &worker.id, &on_me).unwrap();
    let (turn, _) = started.unwrap();
    // A turn of another generation, or of another agent, is not the caller's.
    let stale = Turn { generation: turn.generation + 1, ..turn.clone() };
    assert!(matches!(w.work().deliver(&wc.clone().in_turn(stale), &id, &note("x")), Err(Error::NotAllowed(_))));
    let theirs = Turn { agent: t.lead.id.clone(), ..turn.clone() };
    assert!(matches!(w.work().deliver(&wc.clone().in_turn(theirs), &id, &note("x")), Err(Error::NotAllowed(_))));
    w.work().deliver(&wc.clone().in_turn(turn.clone()), &id, &note("done in the turn")).unwrap();
    end_turn(&w, &on_me, &turn, &p);
    let thread = replies(&w, &t.intent, &task(&w, &id).thread_root);
    assert_eq!((card(&thread[1]).0, card(&thread[1]).1, thread[1].author_turn), ("task", id.as_str(), Some((turn.generation, turn.n))));
    assert_eq!(thread[0].receipt.as_ref().and_then(|r| r.outcome), Some(Outcome::Answered));

    // A delivery whose command did not know its turn: the note carries none, and the
    // assignment's turn ends with nothing certain to show.
    let other = w.task(&t, Kind::Implement, None);
    w.work().assign(&t.tl, &other, &worker.id).unwrap();
    w.work().start_task(&wc, &other).unwrap();
    let (p, _, started) = start(&w, &worker.id, &on_me).unwrap();
    let (turn, _) = started.unwrap();
    w.work().deliver(&wc, &other, &note("done, turn unknown")).unwrap();
    end_turn(&w, &on_me, &turn, &p);
    let thread = replies(&w, &t.intent, &task(&w, &other).thread_root);
    assert_eq!((thread[1].author_turn, thread[0].receipt.as_ref().and_then(|r| r.outcome)), (None, Some(Outcome::Ended)));

    // So do `merges`' posts: the teamlead's request and the manager's turn, each in a turn of
    // its own agent the entry is certain of.
    let line = w.line(&t, Some(&w.remote));
    w.work().close_line(&t.tl, &line, "the handoff").unwrap();
    let lead_turn = Turn { agent: t.lead.id.clone(), generation: t.lead.generation, n: 41 };
    let request = w.merges().request(&t.tl.clone().in_turn(lead_turn), &line, "feat/x", "aaa111").unwrap();
    let merge = w.merges().queue(&w.mc, &request).unwrap();
    let manager_turn = Turn { agent: w.manager.id.clone(), generation: w.manager.generation, n: 42 };
    w.merges().turn(&w.mc.clone().in_turn(manager_turn), &request).unwrap();
    let main = all(&w, &intent_channel(&t.intent));
    let turns: Vec<_> = main.iter().filter(|m| m.record.as_ref().is_some_and(|r| r.kind.starts_with("merge"))).map(|m| (card(m).1.to_string(), m.author_turn)).collect();
    assert_eq!(turns, vec![(request.to_string(), Some((t.lead.generation, 41))), (merge.to_string(), Some((w.manager.generation, 42)))]);

    // workriver's own posts carry no turn: a gate made to wait.
    let gate = w.work().add_task(&t.tl, &t.intent, &NewTask { after: vec![id.clone()], ..new_task(Kind::Gate, "try") }).unwrap();
    assert!(w.work().make_gate_wait(&Caller::workriver(), &gate).unwrap());
    let waits = &replies(&w, &t.intent, &task(&w, &gate).thread_root)[0];
    assert_eq!((waits.author.clone(), waits.author_turn), (Author::System, None));
}

#[test]
fn the_page_machine_s_notices_carry_an_ord_and_reach_a_live_teamlead_in_that_order() {
    let w = World::new();
    let on_me = Side::Machine(w.n.me.clone());
    let t = w.team("live");
    // The manager gives a merge its turn and then sends it back: both written on the page
    // machine's side, to the teamlead, each with the next `ord`, each showing the `merge` row.
    let line = w.line(&t, Some(&w.remote));
    w.work().close_line(&t.tl, &line, "the handoff").unwrap();
    let request = w.merges().request(&t.tl, &line, "feat/x", "aaa111").unwrap();
    let merge = w.merges().queue(&w.mc, &request).unwrap();
    w.merges().turn(&w.mc, &request).unwrap();
    w.merges().send_back(&w.mc, &request, "take main in first").unwrap();

    let main = all(&w, &intent_channel(&t.intent));
    let p_side: Vec<_> = main.iter().filter(|m| m.ord.is_some()).collect();
    let manager = Author::Agent(w.manager.id.clone());
    assert_eq!(p_side.iter().map(|m| card(m)).collect::<Vec<_>>(), vec![
        ("merge", merge.as_str(), manager.clone(), Some(Recipient::Teamlead), Some(on_me.clone())),
        ("merge", merge.as_str(), manager.clone(), Some(Recipient::Teamlead), Some(on_me.clone())),
    ]);
    assert_eq!((p_side[0].text.as_str(), p_side[1].text.as_str()), ("Your turn to merge branch feat/x.", "take main in first"));
    assert!(p_side[0].ord < p_side[1].ord);
    assert!(p_side.iter().all(|m| stream_of(&w, &m.id) == project_stream() && m.pos.is_none()));
    // Every other message of the channel is the team machine's own, with no `ord`.
    assert!(main.iter().filter(|m| m.ord.is_none()).all(|m| stream_of(&w, &m.id) == machine_stream(&w.n.me)));
    // The teamlead is handed both, in `ord` order; held, neither.
    let lead_scope = scope_of(&w, &t.lead.id);
    assert!(w.n.b.read(|v| w.n.chat.next_for(v, &lead_scope, Inputs::Held)).unwrap().is_none());
    let to_lead: Vec<_> = handed(&w, &t.lead.id, &on_me).into_iter().map(|(p, _)| p.key.message).collect();
    assert_eq!(to_lead, vec![p_side[0].id.clone(), p_side[1].id.clone()]);
}

#[test]
fn a_superseded_intent_s_teamlead_is_handed_nothing_once_its_team_is_settled() {
    // Robustness P2-2: the old teamlead was handed a merge's return and the supersession.
    let w = World::new();
    let on_me = Side::Machine(w.n.me.clone());
    let t = w.team("first");
    let line = w.line(&t, Some(&w.remote));
    w.work().close_line(&t.tl, &line, "the handoff").unwrap();
    let request = w.merges().request(&t.tl, &line, "feat/x", "aaa111").unwrap();
    w.merges().queue(&w.mc, &request).unwrap();
    w.merges().send_back(&w.mc, &request, "take main in first").unwrap();
    let next = w.work().supersede(&w.user, &t.intent, &new_intent("second"), None).unwrap();
    let main = all(&w, &intent_channel(&t.intent));
    let p_side: Vec<_> = main.iter().filter(|m| m.ord.is_some()).collect();
    assert_eq!(p_side.iter().map(|m| (card(m).0, card(m).2, card(m).3)).collect::<Vec<_>>(), vec![
        ("merge", Author::Agent(w.manager.id.clone()), Some(Recipient::Teamlead)),
        ("intent", Author::Human, Some(Recipient::Teamlead)),
    ]);
    assert_eq!((card(p_side[1]).1, p_side[1].text.clone()), (t.intent.as_str(), format!("The intent is superseded by intent {next}.")));

    // Project-level state is settled first (inputs.md 1.6): X2 stops the old team.
    assert!(w.work().teams_to_stop().unwrap().contains(&t.intent));
    w.work().stop_team(&Caller::workriver(), &t.intent).unwrap();
    assert_eq!(w.n.b.read(|v| work::show_team(w.n.b, v, &w.user, &t.intent)).unwrap().map(|team| team.state), Some(TeamState::Stopped));
    // Then the inputs in `ord` order: each names the owner of a stopped team, so the side finds
    // nobody to accept for and records `intent_abandoned`, with no agent and no generation.
    let waiting = w.n.b.read(|v| w.n.chat.waiting(v, &on_me, Inputs::Open, None, 10)).unwrap();
    assert_eq!(waiting.iter().map(|p| p.key.message.clone()).collect::<Vec<_>>(), vec![p_side[0].id.clone(), p_side[1].id.clone()]);
    for p in &waiting {
        let taken = w.n.b.write(&on_me, |u| w.n.chat.accept(u, p.key.clone(), None, Accept::NotAccepted(Reason::IntentAbandoned), Inputs::Open)).unwrap();
        assert_eq!(taken, Taken::NotAccepted(Reason::IntentAbandoned));
    }
    for m in all(&w, &intent_channel(&t.intent)).iter().filter(|m| m.ord.is_some()) {
        let r = m.receipt.as_ref().unwrap();
        assert_eq!((r.progress, r.reason, r.target.clone(), r.turn), (Progress::NotAccepted, Some(Reason::IntentAbandoned), None, None));
    }
    // The old teamlead is handed none of it.
    assert_eq!(offer(&w, &t.lead.id), None);
}

#[test]
fn a_post_that_names_no_place_answers_where_its_turn_s_delivery_was() {
    let w = World::new();
    let me = w.n.me.clone();
    let on_me = Side::Machine(me.clone());
    let t = w.team("answer");
    let id = w.work().add_task(&t.tl, &t.intent, &new_task(Kind::Implement, "do it")).unwrap();
    let (worker, wc) = w.worker(&t, &model("claude", None));
    w.work().assign(&t.tl, &id, &worker.id).unwrap();
    let place = thread(&t.intent, &task(&w, &id).thread_root);

    // The runtime hands the assignment over and the prompt starts a turn.
    let (p, _, started) = start(&w, &worker.id, &on_me).unwrap();
    let (turn, _) = started.unwrap();
    let chat = w.n.chat;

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
    let scope = scope_of(&w, &worker.id);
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
fn a_team_s_handoff_is_a_notice_to_the_manager_showing_its_team_and_work_reads_back_what_chat_holds() {
    let w = World::new();
    let t = w.team("finished");
    // A long delivery note: a list of tasks carries its beginning, as a page of chat does.
    let (worker, wc) = w.worker(&t, &model("claude", None));
    let long: String = (1..=400).map(|i| format!("line {i} of a long delivery note\n")).collect();
    let id = w.task(&t, Kind::Implement, None);
    w.work().assign(&t.tl, &id, &worker.id).unwrap();
    w.work().start_task(&wc, &id).unwrap();
    w.work().deliver(&wc, &id, &note(&long)).unwrap();
    let beginning = (1..=12).map(|i| format!("line {i} of a long delivery note")).collect::<Vec<_>>().join("\n");
    let listed = w.n.b.read(|v| work::tasks(w.n.b, v, w.n.stand, &t.tl, &t.intent, None, 50)).unwrap().items;
    assert_eq!(listed.iter().map(|d| d.delivery_note.clone()).collect::<Vec<_>>(), vec![Some(beginning.clone())]);

    w.n.set_life(&worker.id, "closed", false, None);
    let handoff = w.work().finish_team(&t.tl, &t.intent, "what the team did").unwrap();
    let team = w.n.b.read(|v| work::show_team(w.n.b, v, &w.user, &t.intent)).unwrap().unwrap();
    let main = all(&w, &intent_channel(&t.intent));
    let m = main.iter().find(|m| m.id == handoff).expect("the handoff is in the intent's channel");
    assert_eq!(card(m), ("team", team.id.as_str(), Author::Agent(t.lead.id.clone()), Some(Recipient::Manager), Some(Side::Project)));
    assert_eq!((m.text.as_str(), m.ord, stream_of(&w, &m.id)), ("what the team did", None, machine_stream(&w.n.me)));
    let to_manager: Vec<_> = handed(&w, &w.manager.id, &Side::Project).into_iter().map(|(p, _)| p.key.message).collect();
    assert_eq!(to_manager, vec![handoff]);

    // W17 finds the handoff in the intent's channel with its order row, in chat itself.
    w.n.set_life(&t.lead.id, "closed", false, None);
    w.work().done(&w.mc, &t.intent, Some("shipped")).unwrap();
}

#[test]
fn a_teamlead_taking_an_unassigned_task_gets_the_assignment_reply_through_chat() {
    let w = World::new();
    let on_me = Side::Machine(w.n.me.clone());
    let t = w.team("taken");
    let id = w.work().add_task(&t.tl, &t.intent, &new_task(Kind::Implement, "mine")).unwrap();
    w.work().start_task(&t.tl, &id).unwrap();
    let in_thread = replies(&w, &t.intent, &task(&w, &id).thread_root);
    let lead = Author::Agent(t.lead.id.clone());
    assert_eq!(in_thread.iter().map(card).collect::<Vec<_>>(), vec![("task", id.as_str(), lead, Some(Recipient::Agent(t.lead.id.clone())), Some(on_me.clone()))]);
    let to_lead: Vec<_> = handed(&w, &t.lead.id, &on_me).into_iter().map(|(p, _)| p.key.message).collect();
    assert_eq!(to_lead, vec![in_thread[0].id.clone()]);
}
