//! A harness's requests as `inputs` records them (inputs.md 2.3; permissions.md X16, X19,
//! X9), through the real sidecar core over a real file with the fake harness, its frames
//! through the daemon's consumer (`node::daemon`): a request stated opens one row with its
//! card, settled once; a request opened while the connection is down comes with the replay;
//! the requests of a start that is over are gone with it; a request of a start whose close is
//! accounted is not recorded. The user's other inputs through the consumer: a gate's
//! answer reaches the teamlead; a post is written to its agent's harness once per draft. And
//! what an agent asks without waiting (sidecar.md 5.5): no request, a card made of its output.

mod node;

use node::daemon::*;
use node::world::World;
use serde_json::json;
use workriver::agents::{AgentState, Event};
use workriver::delivery::State;
use workriver::ids::AgentId;
use workriver::inputs;
use workriver_unit::Backend;

/// An approval row as the test reads it: request, generation, state, how it settled, card.
type Row = (i64, u32, String, Option<String>, String);

fn rows(t: &T) -> Vec<Row> {
    let raw = t.k.w.n.raw();
    let mut st = raw.prepare("SELECT request, generation, state, settled_how, card FROM approval ORDER BY request, generation").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap().map(Result::unwrap).collect()
}

/// The cards chat holds: (id, the record it shows, its recipient).
fn cards(t: &T) -> Vec<(String, String, Option<String>)> {
    let raw = t.k.w.n.raw();
    let mut st = raw.prepare("SELECT id, record_id, recipient FROM message WHERE record_kind = 'approval' ORDER BY id").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect()
}

fn waits(t: &T, a: &AgentId) -> bool {
    t.k.w.n.b.read(|v| inputs::pending_of(t.k.w.n.b, v, a)).unwrap()
}

fn ask(t: &T, req: u64) -> u64 {
    t.line(&t.x(), json!({"t": "request", "req": req, "turn": "h1", "kind": "command", "summary": "run it", "options": ["accept", "decline"]}));
    t.request(&t.x())
}

#[test]
fn a_request_stated_opens_one_row_with_its_card_and_its_settling_ends_it() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let seq = ask(&t, 7);
    let r = rows(&t);
    assert_eq!(r.len(), 1, "{r:?}");
    assert_eq!((r[0].0 as u64, r[0].1, r[0].2.as_str(), r[0].3.as_deref()), (seq, 1, "pending", None));
    let c = cards(&t);
    assert_eq!(c.len(), 1, "one card");
    assert_eq!((&c[0].0, c[0].2.as_deref()), (&r[0].4, None));
    let id: String = t.k.w.n.raw().query_row("SELECT id FROM approval", [], |r| r.get(0)).unwrap();
    assert_eq!(c[0].1, id, "the card shows the request");
    let summary: String = t.k.w.n.raw().query_row("SELECT summary FROM approval WHERE id = ?1", [&id], |r| r.get(0)).unwrap();
    assert_eq!(summary, "run it");
    assert_eq!(t.k.w.n.posted("approval")[0].text, "An approval is waiting for you.");
    assert!(waits(&t, &x), "the agent waits on the user");
    // The harness withdraws it (it ended with nobody answering).
    t.line(&x, json!({"t": "resolved", "req": 7}));
    let r = rows(&t);
    assert_eq!((r[0].2.as_str(), r[0].3.as_deref()), ("settled", Some("withdrawn")));
    assert!(!waits(&t, &x));
    assert_eq!(cards(&t).len(), 1, "settling posts nothing");
    t.no_failures();
}

#[test]
fn a_request_opened_while_the_connection_is_down_gets_its_row_at_the_next_hello_and_the_others_nothing_more() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let _ = ask(&t, 1);
    t.cut(&x);
    t.cars.borrow_mut().get_mut(&x).unwrap().r.harness(json!({"t": "request", "req": 2, "turn": "h1", "kind": "command", "summary": "and this", "options": ["accept"]}));
    t.run();
    assert_eq!(rows(&t).len(), 1, "nothing reaches the daemon while the connection is down");
    t.connect(&x);
    t.run();
    let r = rows(&t);
    assert_eq!(r.len(), 2, "the replay adds the second only: {r:?}");
    assert!(r.iter().all(|r| r.2 == "pending"));
    assert_eq!(cards(&t).len(), 2, "one card each");
    t.no_failures();
}

#[test]
fn x16_the_requests_of_a_start_that_died_are_gone_at_the_next_start() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let _ = ask(&t, 1);
    t.held.borrow_mut().clear();
    t.kill(&x);
    t.tell(Event::Changed);
    t.run();
    assert_eq!(rows(&t)[0].2, "pending", "nobody settles it at the death");
    t.ag().resume(&t.crew.team.tl, &x).expect("the agent resumes");
    t.tell(Event::Changed);
    t.run();
    assert_eq!(t.agent(&x).generation, 2);
    let r = rows(&t);
    assert_eq!((r[0].2.as_str(), r[0].3.as_deref()), ("settled", Some("gone")));
    assert!(!waits(&t, &x));
    t.no_failures();
}

#[test]
fn x16_a_close_accounted_leaves_no_request_pending_and_a_late_request_of_that_start_is_not_recorded() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let seq = ask(&t, 1);
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run();
    assert!(t.agent(&x).accounted(), "the close's outcome is recorded");
    let r = rows(&t);
    assert_eq!((r.len(), r[0].2.as_str(), r[0].3.as_deref()), (1, "settled", Some("gone")));
    // A request of that start arrives after its close is accounted: dropped, not a fault.
    let pending = workriver_sidecar::protocol::Pending {
        request: seq + 10,
        turn: 1,
        kind: "command".into(),
        summary: "late".into(),
        cwd: None,
        why: None,
        why_kind: None,
        source: None,
        offer: workriver_sidecar::protocol::Offer::Options(vec![workriver_sidecar::protocol::Choice { id: "accept".into(), label: None }]),
    };
    let frame = workriver_sidecar::protocol::ToDaemon::PendingAdded(workriver_sidecar::protocol::Added { seq: seq + 10, pending });
    let conn = t.consumer.borrow().bound(&x).expect("the sidecar is bound still after its close").0;
    let h = t.consumer.borrow_mut().handle(&t.ag(), Event::Frame { conn, frame }, t.clock.get());
    assert!(h.failures.is_empty(), "{:?}", h.failures);
    assert_eq!(rows(&t).len(), 1, "no row for a request of a start that is over");
    assert!(!waits(&t, &x));
    t.no_failures();
}

#[test]
fn x16_a_close_of_a_dead_start_accounted_by_its_sweep_leaves_no_request_pending() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let _ = ask(&t, 1);
    t.cars.borrow_mut().get_mut(&x).unwrap().reconnects = false;
    t.kill(&x);
    let _ = t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
    t.run();
    assert!(t.agent(&x).accounted(), "the sweep accounts for the close");
    let r = rows(&t);
    assert_eq!((r[0].2.as_str(), r[0].3.as_deref()), ("settled", Some("gone")), "no sidecar settled it: the close did");
    assert!(!waits(&t, &x));
    t.no_failures();
}

#[test]
fn x16_after_an_unconfirmed_exit_the_approval_waits_until_resume_or_an_accounted_close() {
    use workriver_sidecar::core::Input;
    use workriver_sidecar::protocol::ToDaemon;

    for action in ["resume", "close"] {
        let t = up();
        let x = t.x();
        started(&t, "h1");
        let seq = ask(&t, 1);
        let card = rows(&t)[0].4.clone();
        t.auto_end.set(false);
        {
            let mut cars = t.cars.borrow_mut();
            let r = &mut cars.get_mut(&x).unwrap().r;
            r.step(Input::InputBroken { reason: "EPIPE".into() });
            r.step(Input::Ended { reason: None, group: Default::default(), unlisted: false, left: std::time::Duration::ZERO, leader_gone: false });
            assert_eq!(r.exited, Some(0));
            assert!(!r.sent.iter().any(|f| matches!(f, ToDaemon::Stopped { .. } | ToDaemon::Closed { .. })));
        }
        t.run();
        t.auto_end.set(true);
        t.kill(&x);
        assert_eq!(rows(&t), vec![(seq as i64, 1, "pending".into(), None, card.clone())], "{action}");
        assert!(waits(&t, &x), "{action}");

        if action == "resume" {
            t.ag().resume(&t.crew.team.tl, &x).unwrap();
            t.tell(Event::Changed);
            t.run();
            assert_eq!(t.agent(&x).generation, 2);
        } else {
            t.ag().close(&t.crew.team.tl, &x, 1).unwrap();
            t.run();
            assert!(t.agent(&x).accounted());
        }
        assert_eq!(rows(&t), vec![(seq as i64, 1, "settled".into(), Some("gone".into()), card)], "{action}");
        assert!(!waits(&t, &x), "{action}");
        t.no_failures();
    }
}

fn approval_id(t: &T) -> workriver::ids::ApprovalId {
    let id: String = t.k.w.n.raw().query_row("SELECT id FROM approval ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    workriver::ids::ApprovalId::parse(&id).unwrap()
}

/// What the harness was written of answers: each answer's payload.
fn answers_written(t: &T) -> Vec<serde_json::Value> {
    t.rig(&t.x(), |r| r.written.iter().filter(|(v, _)| v["t"] == json!("answer")).map(|(v, _)| v["payload"].clone()).collect())
}

fn finishing() -> T {
    let t = T::new();
    let lead = &t.crew.team.lead.id;
    for worker in [&t.crew.x.id, &t.crew.y.id] {
        t.k.w.n.set_life(worker, "closed", true);
    }
    t.sidecar(lead, t.agent(lead).generation);
    t.run();
    t.cars.borrow_mut().get_mut(lead).unwrap().r.runs("h1");
    t
}

fn ask_finish(t: &T, req: u64) -> u64 {
    let lead = &t.crew.team.lead.id;
    t.line(lead, json!({"t": "request", "req": req, "turn": "h1", "kind": "command", "summary": "team finish", "options": ["accept", "decline"]}));
    t.request(lead)
}

fn needs(t: &T) -> workriver::views::needs::Needs {
    let w = &t.k.w;
    w.n.b.read(|v| workriver::views::needs::needs(w.n.b, v, w.n.chat, &w.user, 50)).unwrap()
}

/// Read the project's and intent's numbers and the two lists without marking anything read.
fn counts_once(request: serde_json::Value) {
    use workriver::views::needs;
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let w = &t.k.w;
    let rows = || w.n.b.read(|v| {
        let open = needs::open(w.n.b, v, &w.user)?;
        let counts = needs::counts(w.n.b, v, w.n.chat, &w.user, &open)?;
        let list = needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?;
        Ok::<_, workriver::access::Error>((counts.of_project(&w.project), counts.of_intent(&t.crew.team.intent), list.approvals.len(), list.messages.items.len()))
    }).unwrap();
    assert_eq!(rows(), (0, 0, 0, 0));
    t.line(&x, request);
    let pending = rows();
    t.line(&x, json!({"t": "resolved", "req": 7}));
    t.no_failures();
    assert_eq!((pending, rows()), ((1, 1, 1, 0), (0, 0, 0, 0)));
}

#[test]
fn an_options_request_counts_once_until_settled() {
    counts_once(json!({"t": "request", "req": 7, "turn": "h1", "kind": "command", "summary": "run it", "options": ["accept", "decline"]}));
}

#[test]
fn a_form_counts_once_until_settled() {
    let form = json!({"questions": [{"id": "q1", "text": "which?", "options": [{"label": "A"}, {"label": "B"}], "other": false}]});
    counts_once(json!({"t": "request", "req": 7, "turn": "h1", "kind": "question", "summary": "asks", "form": form}));
}

#[test]
fn a_denied_request_counts_once_until_settled() {
    counts_once(json!({"t": "request", "req": 7, "turn": "h1", "kind": "denied", "summary": "retry it", "options": ["approve_retry"], "holds": false, "expires_ms": 60000}));
}

fn refused_pending(t: &T) {
    let team = &t.crew.team;
    let result = t.work.finish_team(&team.tl, &team.intent, "done");
    assert!(matches!(&result, Err(workriver::access::Error::Invalid(why)) if why.contains("pending")), "{result:?}");
}

#[test]
fn t1_the_approved_finish_can_run_before_the_consumer_records_settlement() {
    for at in [State::Waiting, State::Begun, State::Effect] {
        finish_before_settlement(at);
    }
}

fn finish_before_settlement(at: State) {
    use workriver_sidecar::protocol::{Settled, ToDaemon};

    let t = finishing();
    let w = &t.k.w;
    let team = &t.crew.team;
    let lead = &team.lead.id;
    let request = ask_finish(&t, 7);
    refused_pending(&t);
    let answer = w.n.answer(lead, t.agent(lead).generation, request, "accept");
    // Hold the consumer at the first return frame. The harness has its allowance,
    // but even the entry's progress need not have reached the data service.
    let frame = || t.run_to(|e| matches!(e, Event::Frame { .. }));
    let mut held = frame();
    t.rig(lead, |r| {
        assert!(r.written.iter().any(|(v, _)| v["t"] == "answer" && v["req"] == 7 && v["payload"] == "accept"));
        assert!(r.sent.iter().any(|f| matches!(f, ToDaemon::PendingSettled { request: n, how: Settled::Answered, .. } if *n == request)));
    });
    assert_eq!(t.state(&answer).0, State::Waiting);
    while t.state(&answer).0 != at {
        t.handle(held);
        held = frame();
    }
    assert_eq!(rows(&t)[0].2, "pending");
    let handoff = t.work.finish_team(&team.tl, &team.intent, "done").unwrap_or_else(|e| panic!("{at:?}: {e:?}"));
    assert_eq!(w.n.posted("team_finished")[0].id, handoff);

    t.handle(held);
    t.run();
    assert_eq!(rows(&t)[0].3.as_deref(), Some("answered"));
    assert_eq!(t.state(&answer).0, State::Effect);
    assert!(needs(&t).approvals.is_empty());
    assert_ne!(t.agent(lead).state, AgentState::Blocked);
    t.no_failures();
}

#[test]
fn t1_the_second_request_still_needs_the_user_after_the_first_answer_arrives() {
    let t = finishing();
    let team = &t.crew.team;
    let lead = &team.lead.id;
    let first = ask_finish(&t, 7);
    let second = ask_finish(&t, 8);
    let answer = |request| t.k.w.n.answer(lead, t.agent(lead).generation, request, "accept");
    let a = answer(first);
    t.run();
    assert_eq!(t.state(&a).0, State::Effect);
    assert_eq!(rows(&t)[0].3.as_deref(), Some("answered"));
    refused_pending(&t);
    assert_eq!(t.agent(lead).state, AgentState::Blocked);
    let cards = needs(&t).approvals;
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].request.request, second);

    answer(second);
    t.run();
    t.work.finish_team(&team.tl, &team.intent, "done").unwrap();
    assert!(needs(&t).approvals.is_empty());
    assert_ne!(t.agent(lead).state, AgentState::Blocked);
    t.no_failures();
}

#[test]
fn t1_another_unanswered_request_and_answers_that_cannot_be_delivered_still_hold_the_finish() {
    use workriver::delivery::reason;
    let t = finishing();
    let w = &t.k.w;
    let lead = &t.crew.team.lead.id;
    // Two requests with the same harness id: neither reply can name just one.
    let first = ask_finish(&t, 7);
    let second = ask_finish(&t, 7);
    let answer = |request| w.n.answer(lead, t.agent(lead).generation, request, "accept");
    let a = answer(first);
    refused_pending(&t);
    let b = answer(second);
    t.run();
    for id in [a, b] {
        assert_eq!(t.state(&id), (State::NotDone, Some(reason::CANNOT_READ.into())));
    }
    refused_pending(&t);
    let needs = needs(&t);
    assert_eq!(needs.approvals.len(), 2);
    for card in needs.approvals {
        let shown = w.n.b.read(|v| inputs::show_approval(w.n.b, v, &w.user, &card.request.id)).unwrap();
        assert_eq!(shown.approval.state, inputs::ApprovalState::Pending);
        assert_eq!(shown.answers[0].1.reason.as_deref(), Some(reason::CANNOT_READ));
    }
    t.no_failures();
}

#[test]
fn w27_a_form_s_answer_reaches_the_harness_whole_and_the_request_settles_by_the_sidecar_s_report_alone() {
    let t = up();
    let x = t.x();
    started(&t, "h1");
    let form = json!({"questions": [{"id": "q1", "text": "which?", "options": [{"label": "A"}, {"label": "B"}], "other": false}, {"id": "q2", "text": "why?", "options": [{"label": "so"}], "other": true}]});
    t.line(&x, json!({"t": "request", "req": 5, "turn": "h1", "kind": "question", "summary": "asks", "form": form}));
    let id = approval_id(&t);
    // Held: the answer is written and not given yet. It does not settle the request.
    t.hold.set(true);
    let given = json!({"q1": ["B"], "q2": ["typed"]});
    let thing = inputs::answer_approval(t.k.w.n.b, &t.k.w.n.user_caller(), &id, workriver::delivery::Answer::Form(given.clone())).unwrap();
    t.run();
    assert_eq!(rows(&t)[0].2, "pending", "an answer written settles nothing");
    t.hold.set(false);
    t.deliver();
    assert_eq!(answers_written(&t), vec![given], "the form's answer, whole, as the harness got it");
    assert_eq!(t.state(&thing).0, workriver::delivery::State::Effect);
    let r = rows(&t);
    assert_eq!((r[0].2.as_str(), r[0].3.as_deref()), ("settled", Some("answered")), "settled by the sidecar's report");
    t.no_failures();
}

#[test]
fn w27_an_answer_to_a_request_that_ended_is_request_ended_and_its_notice_is_where_the_card_is() {
    let t = up();
    let x = t.x();
    // The request is asked while `x` does a task: its card is in that task's thread. The task
    // is delivered before the answer, so where `x` is now is the intent's channel.
    let w = &t.k.w;
    let xc = w.n.agent_caller(&t.crew.x, None);
    let task = w.task(&t.crew.team, workriver::work::Kind::Implement, None);
    w.work().assign(&t.crew.team.tl, &task, &x).unwrap();
    w.work().start_task(&xc, &task).unwrap();
    t.run();
    started(&t, "h1");
    let _ = ask(&t, 7);
    t.line(&x, json!({"t": "resolved", "req": 7}));
    let _ = w.work().deliver(&xc, &task, &workriver::work::Delivery { outputs: vec!["done".into()], findings: Vec::new(), reviewed_sha: None }).unwrap();
    t.run();
    let id = approval_id(&t);
    let thing = inputs::answer_approval(t.k.w.n.b, &t.k.w.n.user_caller(), &id, workriver::delivery::Answer::Option("accept".into())).unwrap();
    t.run();
    assert_eq!(t.state(&thing), (workriver::delivery::State::NotDone, Some(workriver::delivery::reason::REQUEST_ENDED.to_string())));
    assert!(answers_written(&t).is_empty(), "nothing written to the harness");
    let raw = t.k.w.n.raw();
    let place = |sql: &str, id: &str| raw.query_row(sql, [id], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?))).unwrap();
    let card: String = raw.query_row("SELECT card FROM approval WHERE id = ?1", [id.as_str()], |r| r.get(0)).unwrap();
    let card_at = place("SELECT project_id, intent_id, thread_root FROM message WHERE id = ?1", &card);
    let notice_at = place("SELECT project_id, intent_id, thread_root FROM message WHERE record_kind = 'delivery_failed' AND record_id = ?1", thing.as_str());
    assert!(card_at.2.is_some(), "the card is in the task's thread");
    assert_eq!(notice_at, card_at, "the notice is posted where the card is, not where the agent is now");
    let unread = needs(&t).messages.items;
    assert_eq!(unread.len(), 1, "only the failure notice is a message to the user");
    assert_eq!(unread[0].message.record.as_ref().unwrap().kind, "delivery_failed");
    t.no_failures();
}

/// W26 through the consumer: the message of a gate's answer reaches the teamlead's harness.
#[test]
fn w26_the_message_of_a_gate_s_answer_is_written_to_the_teamlead_s_harness() {
    let t = up();
    let lead = t.crew.team.lead.id.clone();
    t.sidecar(&lead, t.agent(&lead).generation);
    t.run();
    // Its first turn: W12's notice, which waited for its first start.
    let first: Vec<String> = t.rig(&lead, |r| r.written.iter().filter(|(v, _)| v["t"] == json!("prompt")).map(|(v, _)| v["text"].to_string()).collect());
    assert!(first.len() == 1 && first[0].ends_with("This intent is delegated to you.\""), "{first:?}");
    t.turn_done(&lead, "h0");
    let w = &t.k.w;
    let gate = w.task(&t.crew.team, workriver::work::Kind::Gate, None);
    // X17, in the pass the gate's commit starts.
    t.run();
    inputs::answer_gate(w.n.b, &w.work(), &w.user, &gate, workriver::work::Verdict::Problem("the button does nothing".into()), Ok(&[])).unwrap();
    t.tell(Event::Changed);
    t.run();
    let thing: String = t.k.w.n.raw().query_row("SELECT id FROM message WHERE record_id = ?1 AND text LIKE 'The user answered%'", [gate.as_str()], |r| r.get(0)).unwrap();
    let id = workriver::delivery::prompt_id(&workriver::ids::ThingId::parse(&thing).unwrap(), &workriver_chat::Recipient::Teamlead.code());
    let prompts: Vec<String> = t.rig(&lead, |r| r.written.iter().filter(|(v, _)| v["t"] == json!("prompt") && v["id"] == json!(id)).map(|(v, _)| v["text"].as_str().unwrap().to_string()).collect());
    assert_eq!(prompts.len(), 1, "written once to the teamlead's harness");
    assert_eq!(prompts[0].split_once("\n\n").unwrap().1, "The user answered the gate: problem.\n\nthe button does nothing");
    t.no_failures();
}

/// The user's post, through the one post function, is written to the agent's harness; the
/// same draft posted again (the first answer lost) is the same message, given once.
#[test]
fn w22_the_user_s_post_reaches_the_agent_s_harness_once_per_draft() {
    let t = up();
    let x = t.x();
    let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(t.crew.team.intent.clone()));
    let p = inputs::Post { place, to: Some(workriver_chat::Recipient::Agent(x.clone())), text: "look at the login page".into(), draft: Some(workriver::ids::DraftId::new()), files: Vec::new(), ask: None };
    let w = &t.k.w;
    let m = inputs::post(w.n.b, w.n.chat, &w.user, &p).unwrap();
    t.tell(Event::Changed);
    t.run();
    assert_eq!(inputs::post(w.n.b, w.n.chat, &w.user, &p).unwrap(), m);
    t.tell(Event::Changed);
    t.run();
    let thing = workriver::ids::ThingId::parse(m.as_str()).unwrap();
    assert_eq!(t.state(&thing).0, workriver::delivery::State::Begun, "given and begun on the idle agent");
    assert_eq!(t.rig(&x, |r| r.prompt_writes(&prompt_id(&t, &thing))), 1, "written once");
    t.no_failures();
}

// --- a question the agent does not wait for (sidecar.md 5.5) ---

const OUTPUT: &str = "0123456789abcdef0123456789abcdef";
/// As Codex 0.179.0 says it: a question with no choices has `null` there (codex_real.rs, Q0).
const TWO: &str = r#"{"item":"q1","text":"Which colour?\n- red\n- blue","phase":"final_answer","questions":[{"title":"Which colour?","options":["red","blue"]},{"title":"Why?","options":null}]}"#;

fn asked(w: &World, a: &AgentId, generation: u32, rows: &[(u64, &str)]) {
    let rows = rows.iter().map(|(seq, body)| workriver::agents::question::Row { seq: *seq, at: "2026-12-28T14:02:00.000Z", body });
    workriver::agents::question::cards(w.n.b, w.n.chat, a, OUTPUT, generation, rows).unwrap();
}

/// The cards of questions, in order: (id, author, intent, thread root, recipient, text, said).
type Question = (String, String, Option<String>, Option<String>, Option<String>, String, String);

fn questions(w: &World) -> Vec<Question> {
    let raw = w.n.raw();
    let mut st = raw.prepare("SELECT id, author, intent_id, thread_root, recipient, text, said FROM message WHERE record_kind = 'question' ORDER BY rowid").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))).unwrap().map(Result::unwrap).collect()
}

/// Its card is the agent's own message, to nobody (its row is what waits), where the agent is: the thread of the task
/// it does, else its intent's channel; a manager's in the project's; a blind worker's in its
/// review's thread. It keeps what was asked and when. Red: a card out of its place, or one that
/// a blind worker cannot make.
#[test]
fn a_question_not_waited_for_is_a_card_where_its_agent_is() {
    let w = World::new();
    let team = w.team("first");
    let (doing, dc) = w.worker(&team, &node::world::model("codex", None));
    let (free, _) = w.worker(&team, &node::world::model("codex", None));
    let task = w.task(&team, workriver::work::Kind::Implement, None);
    w.work().assign(&team.tl, &task, &doing.id).unwrap();
    w.work().start_task(&dc, &task).unwrap();
    let review = w.work().add_task(&team.tl, &team.intent, &workriver::work::NewTask { blind: true, reviews: Some(task.clone()), ..w.new_task(&team, workriver::work::Kind::Review, "review") }).unwrap();
    let (blind, _) = w.blind_worker(&team, &review, &node::world::model("codex", None));
    let root = |t: &workriver::ids::TaskId| w.n.raw().query_row("SELECT thread_root FROM task WHERE id = ?1", [t.as_str()], |r| r.get::<_, String>(0)).unwrap();
    let intent = Some(team.intent.to_string());
    let places = [(&doing.id, intent.clone(), Some(root(&task))), (&free.id, intent.clone(), None), (&w.manager.id, None, None), (&blind.id, intent, Some(root(&review)))];
    for (a, _, _) in &places {
        asked(&w, a, 1, &[(4, TWO)]);
    }
    let cards = questions(&w);
    assert_eq!(cards.len(), 4, "{cards:?}");
    for ((a, intent, root), card) in places.iter().zip(&cards) {
        assert_eq!((&card.1, &card.2, &card.3, card.4.as_deref()), (&a.to_string(), intent, root, None));
        assert_eq!(card.5, "Which colour?\n- red\n- blue");
        let said: serde_json::Value = serde_json::from_str(&card.6).unwrap();
        assert_eq!(said, json!({"questions": [{"title": "Which colour?", "options": ["red", "blue"]}, {"title": "Why?"}], "at": "2026-12-28T14:02:00.000Z"}));
    }
}

/// A question with no choices is answered in words, whether its row leaves them out, says `null`
/// or gives an empty list. Red: no card, for one of the questions of a row, of any of them.
#[test]
fn a_question_with_no_choices_is_asked_beside_one_that_has_some() {
    let w = World::new();
    let team = w.team("first");
    let (a, _) = w.worker(&team, &node::world::model("codex", None));
    for (seq, none) in [(4, r#"{"title":"Why?"}"#), (5, r#"{"title":"Why?","options":null}"#), (6, r#"{"title":"Why?","options":[]}"#)] {
        asked(&w, &a.id, 1, &[(seq, &format!(r#"{{"text":"Which?","questions":[{{"title":"Which?","options":["red"]}},{none}]}}"#))]);
        let cards = questions(&w);
        assert_eq!(cards.len() as u64, seq - 3, "{none}");
        let said: serde_json::Value = serde_json::from_str(&cards.last().unwrap().6).unwrap();
        assert_eq!(said["questions"], json!([{"title": "Which?", "options": ["red"]}, {"title": "Why?"}]));
    }
}

/// A row given again is the card it made; the same number of another start is another row. Red:
/// two cards for one question after a lost answer or a restart between the card and its row.
#[test]
fn a_question_not_waited_for_has_one_card_however_often_its_row_comes() {
    let w = World::new();
    let team = w.team("first");
    let (a, _) = w.worker(&team, &node::world::model("codex", None));
    asked(&w, &a.id, 1, &[(4, TWO)]);
    asked(&w, &a.id, 1, &[(4, TWO), (6, TWO)]);
    assert_eq!(questions(&w).len(), 2);
    asked(&w, &a.id, 2, &[(4, TWO)]);
    assert_eq!(questions(&w).len(), 3);
}

/// A row of a sidecar from before the questions, one that asks nothing and one whose form this
/// build does not read are the output they are; one in which nothing shows is left out, and one whose
/// text alone shows nothing has the first title that does, in the list too. None of them holds up what comes after.
/// Red: a fault, which would stop the copy at that row for good.
#[test]
fn a_row_that_can_be_no_card_is_passed_over() {
    let w = World::new();
    let team = w.team("first");
    let (a, _) = w.worker(&team, &node::world::model("codex", None));
    asked(&w, &a.id, 1, &[
        (1, r#"{"item":"m","text":"plain","phase":"final_answer"}"#),
        (2, r#"{"item":"m","text":"none","questions":[]}"#),
        (3, r#"{"item":"m","text":"later","questions":{"a":1}}"#),
        (4, "not json"),
        (5, "{\"item\":\"m\",\"text\":\"\u{200b}\",\"questions\":[{\"title\":\"\u{2060}\"}]}"),
        (6, "{\"item\":\"m\",\"text\":\" \u{200b}\",\"questions\":[{\"title\":\"\u{200b}\"},{\"title\":\"How many?\"}]}"),
        (7, TWO),
    ]);
    let cards = questions(&w);
    assert_eq!(cards.iter().map(|c| c.5.as_str()).collect::<Vec<_>>(), ["How many?", "Which colour?\n- red\n- blue"]);
    let list = w.n.b.read(|v| workriver::views::needs::needs(w.n.b, v, w.n.chat, &w.user, 50)).unwrap().questions;
    assert_eq!(list.iter().map(|q| (q.title.as_str(), q.more)).collect::<Vec<_>>(), [("How many?", 1), ("Which colour?", 1)], "the list names it as its card does");
}
