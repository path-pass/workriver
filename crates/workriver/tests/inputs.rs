//! `inputs`' answer to a request (W27) and its read (R10), through the module's own
//! functions over a real store (inputs.md 2.3; permissions.md W27, R10): who may read and
//! answer a request, by role and by scope; an answer that is not an option offered or does
//! not fit the recorded form writes nothing; an answer is written with its delivery or not at
//! all; a card shows the request only to whom R10 allows. A gate's answer (W26; inputs.md
//! 2.2): the user's alone, its receipt `confirmed` or `not_accepted` by what the gate's rows
//! say in the writing unit, whole or not at all, and its answers shown only to the user (R24).

mod node;

use node::world::*;
use node::*;
use serde_json::{Value, json};
use workriver::access::{Error, Role};
use workriver::delivery::{Answer, State};
use workriver::ids::ApprovalId;
use workriver::inputs::{self, Choice, Offer};
use workriver::projects::{self, NewProject};
use workriver::ids::TaskId;
use workriver::work::{GateOption, GateRefusal, Kind, NewTask, TaskState, Verdict};
use workriver_unit::Backend;

#[test]
fn a_repeated_sweep_report_keeps_the_first_result() {
    let w = World::new();
    let s = sweep(&w, &w.n.me);
    let order = inputs::order(&s.id);
    let first = workriver::agents::CloseOutcome { incomplete: vec!["marker".into()], ..Default::default() };
    w.n.b.write(|u| inputs::swept(w.n.b, u, &w.n.me, &order, &first)).unwrap();
    w.n.b.write(|u| inputs::swept(w.n.b, u, &w.n.me, &order, &Default::default())).unwrap();
    let shown = w.n.b.read(|v| inputs::show_input(w.n.b, v, &w.user, &s.id)).unwrap();
    let inputs::InputView::Sweep(row, _) = shown else { panic!("expected a sweep") };
    assert_eq!(row.report, Some(first));
}

#[test]
fn another_machine_cannot_confirm_a_users_sweep() {
    let w = World::new();
    let s = sweep(&w, &w.n.me);
    let order = inputs::order(&s.id);
    let err = w.n.b.write(|u| inputs::swept(w.n.b, u, &mid(B), &order, &Default::default())).unwrap_err();
    assert_eq!(err.kind, workriver_unit::FaultKind::Broken);
    let owed = w.n.b.read(|v| inputs::owed(w.n.b, v, &w.n.me)).unwrap();
    assert_eq!(owed, vec![(order, vec![s.processes[0].entry.clone()])]);
}

fn read(w: &World, c: &Calling, id: &ApprovalId) -> Result<inputs::ApprovalView, Error> {
    w.n.b.read(|v| Ok::<_, Error>(inputs::show_approval(w.n.b, v, c, id))).unwrap()
}

fn answer(w: &World, c: &Calling, id: &ApprovalId, a: Answer) -> Result<workriver::ids::ThingId, Error> {
    inputs::answer_approval(w.n.b, c, id, a)
}

/// The rows an answer writes: its own and its delivery.
fn written(w: &World) -> (i64, i64) {
    let raw = w.n.raw();
    let n = |sql: &str| raw.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    (n("SELECT count(*) FROM approval_answer"), n("SELECT count(*) FROM delivery WHERE kind = 'answer'"))
}

fn refused(r: Result<impl std::fmt::Debug, Error>, row: &str, who: &str) {
    match r {
        Err(Error::NotAllowed(why)) => assert_eq!(why.params().iter().find(|(k, _)| *k == "row").map(|(_, v)| v.as_str()), Some(row), "{who}"),
        other => panic!("{who}: {other:?}"),
    }
}

fn invalid(r: Result<impl std::fmt::Debug, Error>, code: &str) {
    match r {
        Err(e @ Error::Invalid(_)) => assert_eq!(e.code(), code),
        other => panic!("{other:?}"),
    }
}

/// One project with two teams and a second project with its manager: who is who.
struct Cast {
    w: World,
    t: Team,
    x: workriver::access::AgentRef,
    xc: Calling,
    yc: Calling,
    blind: workriver::access::AgentRef,
    bc: Calling,
    other_tl: Calling,
    other_worker: Calling,
    elsewhere: Calling,
}

fn cast() -> Cast {
    let w = World::new();
    let t = w.team("first");
    let o = w.team("second");
    let (x, xc) = w.worker(&t, &model("codex", None));
    let (_, yc) = w.worker(&t, &model("codex", None));
    let implement = w.task(&t, Kind::Implement, None);
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: Some(implement), ..w.new_task(&t, Kind::Review, "blind review") }).unwrap();
    let (blind, bc) = w.blind_worker(&t, &review, &model("claude", None));
    let (_, other_worker) = w.worker(&o, &model("codex", None));
    let p2 = projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &NewProject { title: "another".into(), manager: model("claude", None), lead: model("codex", None) }).unwrap();
    let m2 = w.n.put_agent(Role::Manager, &p2, None, &w.n.me, &model("claude", None));
    let elsewhere = w.n.agent_caller(&m2, None);
    let other_tl = o.tl.clone();
    Cast { w, t, x, xc, yc, blind, bc, other_tl, other_worker, elsewhere }
}

#[test]
fn r10_and_w27_a_request_is_read_by_its_rows_and_answered_by_the_user_alone() {
    let c = cast();
    let w = &c.w;
    let id = w.n.ask_offer(&c.x.id, c.x.generation, 1, Offer::Options(vec![Choice { id: "accept".into(), label: None }]));
    // R10: the user; the manager of its project; the teamlead of its intent; the agent that
    // raised it. Nobody else: another worker of its intent, a blind reviewer of it, the
    // teamlead and a worker of another intent, the manager of another project.
    let whole = read(w, &w.user, &id).unwrap();
    for (who, caller) in [("the manager", &w.mc), ("the teamlead", &c.t.tl), ("the worker that raised it", &c.xc)] {
        let got = read(w, caller, &id).unwrap_or_else(|e| panic!("{who}: {e:?}"));
        assert_eq!((got.approval, got.answers.len()), (whole.approval.clone(), 0), "{who}");
    }
    for (who, caller) in [("another worker of the intent", &c.yc), ("a blind reviewer", &c.bc), ("another intent's teamlead", &c.other_tl), ("another intent's worker", &c.other_worker), ("another project's manager", &c.elsewhere)] {
        refused(read(w, caller, &id), "R10", who);
    }
    // W27: the user's alone; a refusal writes nothing.
    for (who, caller) in [("the manager", &w.mc), ("the teamlead", &c.t.tl), ("the worker that raised it", &c.xc), ("a blind reviewer", &c.bc), ("another project's manager", &c.elsewhere)] {
        refused(answer(w, caller, &id, Answer::Option("accept".into())), "W27", who);
    }
    assert_eq!(written(w), (0, 0));
    let thing = answer(w, &w.user, &id, Answer::Option("accept".into())).unwrap();
    assert_eq!(written(w), (1, 1));
    let got = read(w, &w.user, &id).unwrap();
    assert_eq!(got.answers.len(), 1);
    let (a, d) = &got.answers[0];
    assert_eq!((&a.id, &a.answer, &d.thing, d.state, d.request, d.generation), (&thing, &Answer::Option("accept".into()), &thing, State::Waiting, Some(1), Some(c.x.generation)));
    // The request is not settled by its answer: the sidecar's report settles it.
    assert_eq!(got.approval.state, inputs::ApprovalState::Pending);
}

#[test]
fn r10_a_managers_and_a_blind_reviewers_own_requests() {
    let c = cast();
    let w = &c.w;
    let m = w.n.ask_offer(&w.manager.id, w.manager.generation, 1, Offer::Options(vec![Choice { id: "accept".into(), label: None }]));
    read(w, &w.mc, &m).expect("the manager raised it");
    refused(read(w, &c.t.tl, &m), "R10", "a teamlead: a manager is no agent of its intent");
    refused(read(w, &c.xc, &m), "R10", "a worker");
    let b = w.n.ask_offer(&c.blind.id, c.blind.generation, 1, Offer::Options(vec![Choice { id: "accept".into(), label: None }]));
    read(w, &c.bc, &b).expect("the blind reviewer raised it");
    read(w, &c.t.tl, &b).expect("its intent's teamlead");
    refused(read(w, &c.xc, &b), "R10", "the worker it reviews");
}

/// X9 for a blind reviewer's request: its card is in its review's thread, the one place its
/// things live, whatever its task's state (here not started), and the reviewer reads it. The
/// reviewer's probe: the card went to the intent's main channel, and its own reader was
/// refused it (R14, chat.out_of_scope).
#[test]
fn x9_a_blind_reviewer_s_card_is_in_its_review_s_thread_before_its_task_starts() {
    let c = cast();
    let w = &c.w;
    let id = w.n.ask_offer(&c.blind.id, c.blind.generation, 1, Offer::Options(vec![Choice { id: "accept".into(), label: None }]));
    let card = read(w, &w.user, &id).unwrap().approval.card;
    let review = w.n.b.read(|v| workriver::agents::agent(w.n.b, v, &c.blind.id)).unwrap().unwrap().blind.unwrap();
    let task = w.n.b.read(|v| workriver::work::blind_task(w.n.b, v, &review)).unwrap();
    let m = w
        .n
        .b
        .read(|v| {
            let p = c.bc.principal(v)?;
            let scope = workriver::access::chat::scope(&p)?;
            w.n.chat.full(v, &scope, card.clone()).map_err(|e| Error::Fault(workriver_unit::Fault::new(workriver_unit::FaultKind::Refused, e.to_string())))
        })
        .expect("the blind reviewer reads its own card");
    assert_eq!(m.place, workriver_chat::Place::thread(workriver_chat::Channel::Intent(task.intent), task.thread_root), "in its review's thread");
}

/// The SQLite VM steps of `f` on the view's connection.
fn steps(v: &workriver::store::View<'_>, f: impl FnOnce()) -> u64 {
    use workriver::store::rusqlite::ffi;
    unsafe extern "C" fn tick(n: *mut std::ffi::c_void) -> std::ffi::c_int {
        unsafe { *(n as *mut u64) += 1 };
        0
    }
    let mut n: u64 = 0;
    unsafe { ffi::sqlite3_progress_handler(v.conn().handle(), 1, Some(tick), (&mut n as *mut u64).cast()) };
    f();
    unsafe { ffi::sqlite3_progress_handler(v.conn().handle(), 0, None, std::ptr::null_mut()) };
    n
}

/// The pending requests that need the user cost what is pending, not the agents' history:
/// the numbers on the left (which read them as "needs you" does, by `views::needs`' one
/// read) do the same work with a project of 3 agents and of 300 more that hold no request,
/// and "needs you" lists the same two. The reviewer's probe: the read of pending requests
/// started at the agents of each project and probed each for a request (62,104 vs 2,034 VM
/// steps on the year profile). "Needs you" as a whole is not measured here: its sign-in rows
/// read every agent of a machine that is not closed (`agents::unusable_on`, before A2).
#[test]
fn the_requests_that_need_the_user_cost_the_same_whatever_the_agents_history() {
    let c = cast();
    let w = &c.w;
    w.n.ask_offer(&c.x.id, c.x.generation, 1, Offer::Options(vec![Choice { id: "accept".into(), label: None }]));
    w.n.ask_offer(&w.manager.id, w.manager.generation, 1, Offer::Options(vec![Choice { id: "accept".into(), label: None }]));
    let measure = || {
        w.n.b
            .read(|v| {
                let open = workriver::views::needs::open(w.n.b, v, &w.user)?;
                let mut counts = None;
                let n = steps(v, || counts = Some(workriver::views::needs::counts(w.n.b, v, w.n.chat, &w.user, &open).map(|k| (k.of_project(&w.project), k.of_intent(&c.t.intent)))));
                let needs = workriver::views::needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?;
                let listed: Vec<String> = needs.approvals.iter().map(|p| p.request.id.to_string()).collect();
                assert!(needs.next.is_none(), "the fixture's unread list fits on one page");
                let messages = &needs.messages.items;
                let project = needs.gates.iter().filter(|g| g.project == w.project).count()
                    + needs.approvals.iter().filter(|a| a.project == w.project).count()
                    + messages.iter().filter(|m| m.message.project == w.project).count();
                let channel = workriver_chat::Channel::Intent(c.t.intent.clone());
                let intent = needs.gates.iter().filter(|g| g.task.intent == c.t.intent).count()
                    + needs.approvals.iter().filter(|a| a.intent.as_ref() == Some(&c.t.intent)).count()
                    + messages.iter().filter(|m| m.message.place.channel == channel).count();
                let counts = counts.unwrap()?;
                assert_eq!(counts, (project as u32, intent as u32));
                Ok::<_, Error>((n, counts, listed))
            })
            .unwrap()
    };
    measure(); // a connection's first reads load the schema
    let before = measure();
    assert_eq!(before.2.len(), 2, "both requests need the user");
    for _ in 0..300 {
        w.n.put_agent(Role::Worker, &w.project, Some(&c.t.intent), &w.n.me, &model("codex", None));
    }
    assert_eq!(measure(), before);
    w.work().abandon(&w.user, &c.t.intent, None).unwrap();
    assert_eq!(measure().2.len(), 1, "only the manager's request still counts");
}


/// "Needs you" reads its rows together, by their distinct ids, and no answer it does not draw
/// (page.md 7.2; the code review of P6): in one intent, it runs as many statements for three
/// gates, each on its line, and three workers, each doing a task, whose requests wait with an
/// answer written, as for one. The reviewer's case: a read of a request's answers and their deliveries per
/// request, of the task doing per agent, of the line per gate. The user has read the messages,
/// and the unread list's own walk over the places, one per thread, is measured alone and
/// left out.
#[test]
fn needs_you_reads_its_rows_together_however_many() {
    let w = World::new();
    let t = w.team("first");
    let add = || {
        let (x, xc) = w.worker(&t, &model("codex", None));
        let doing = w.task(&t, Kind::Implement, None);
        w.work().assign(&t.tl, &doing, &x.id).unwrap();
        w.work().start_task(&xc, &doing).unwrap();
        let line = w.line(&t, &w.remote);
        let _gate = w.task(&t, Kind::Gate, Some(&line));
        w.pass();
        // And one gone for long, holding a task.
        let (gone, _) = w.worker(&t, &model("codex", None));
        let held = w.task(&t, Kind::Implement, None);
        w.work().assign(&t.tl, &held, &gone.id).unwrap();
        w.n.raw().execute("UPDATE agent SET state = 'stopped', state_since = '2026-01-01T00:00:00.000000Z' WHERE id = ?1", [gone.id.as_str()]).unwrap();
        // And one out of quota, what it was assigned waiting for it.
        let (out, _) = w.worker(&t, &model("codex", None));
        let given = w.task(&t, Kind::Implement, None);
        w.work().assign(&t.tl, &given, &out.id).unwrap();
        w.n.raw().execute("UPDATE agent SET unusable_reason = 'quota', unusable_since = '2026-01-01T00:00:00.000000Z' WHERE id = ?1", [out.id.as_str()]).unwrap();
        let id = w.n.ask_offer(&x.id, x.generation, 1, Offer::Options(vec![Choice { id: "accept".into(), label: None }]));
        answer(&w, &w.user, &id, Answer::Option("accept".into())).unwrap();
        let place = workriver_chat::Place::main(workriver_chat::Channel::Intent(t.intent.clone()));
        let ask = Some(workriver::inputs::Question { title: "Which?".into(), options: vec![] });
        workriver::inputs::post(w.n.b, w.n.chat, &xc, &workriver::inputs::Post { place, to: None, text: String::new(), draft: None, files: vec![], ask }).unwrap();
        let unread = w.n.b.read(|v| workriver::views::needs::needs(w.n.b, v, w.n.chat, &w.user, 50)).unwrap().messages.items;
        for m in unread {
            w.n.b
                .write(|u| {
                    let scope = workriver::access::chat::scope(&w.user.principal(workriver::store::Sqlite::view(u))?)?;
                    w.n.chat.mark_read(u, &scope, m.message.place.clone(), m.message.pos).map_err(|e| Error::Fault(workriver_unit::Fault::new(workriver_unit::FaultKind::Refused, e.to_string())))
                })
                .unwrap();
        }
    };
    let measure = || {
        w.n.b
            .read(|v| {
                let mut got = None;
                let all = statements(v, || got = Some(workriver::views::needs::needs(w.n.b, v, w.n.chat, &w.user, 50)));
                let needs = got.unwrap()?;
                let scope = workriver::access::chat::scope(&w.user.principal(v)?)?;
                let open = workriver::views::needs::open(w.n.b, v, &w.user)?;
                let walk = statements(v, || {
                    w.n.chat.unread_messages(v, &scope, workriver_chat::Within::Projects(open), None, 50).unwrap();
                });
                let n = all - walk;
                assert!(needs.messages.items.is_empty(), "the messages are read");
                let rows = (needs.gates.len(), needs.approvals.len(), needs.questions.iter().filter(|q| q.task.is_some()).count(), needs.approvals.iter().filter(|a| a.task.is_some()).count(), needs.halted.stopped.len(), needs.quota.iter().map(|q| q.agents).sum::<u32>());
                Ok::<_, Error>((n, rows))
            })
            .unwrap()
    };
    add();
    let one = measure();
    assert_eq!(one.1, (1, 1, 1, 1, 1, 1), "one of each, the question and the request with its agent's task, the task its agent stopped on, the agent that waits for its quota");
    add();
    add();
    let three = measure();
    assert_eq!(three.1, (3, 3, 3, 3, 3, 3));
    assert_eq!(three.0, one.0, "as many statements for three rows of each kind as for one");
}

/// The managers that are not started again are found in one read, whatever the open projects.
#[test]
fn needs_you_reads_the_managers_of_all_open_projects_together() {
    let w = World::new();
    let reads = || w.n.b.read(|v| Ok::<_, Error>(node::statements_holding(v, "role = 'manager'", || drop(workriver::views::needs::needs(w.n.b, v, w.n.chat, &w.user, 50).unwrap())))).unwrap();
    let one = reads();
    for n in 0..3 {
        projects::add_project(w.n.b, &w.here, &w.user, &workriver::agents::RoleRows(w.n.b), &NewProject { title: format!("another {n}"), manager: model("claude", None), lead: model("codex", None) }).unwrap();
    }
    assert_eq!((one, reads()), (1, 1));
}

/// A question's recorded form (sidecar.md 5.5): one question with choices only, one where
/// another answer may be typed; each takes one choice (no `multi`, as Codex records it).
fn question() -> Value {
    json!({"questions": [
        {"id": "q1", "text": "which one?", "options": [{"label": "A"}, {"label": "B"}], "other": false},
        {"id": "q2", "text": "and why?", "options": [{"label": "because"}], "other": true},
    ]})
}

#[test]
fn an_answer_that_is_not_offered_or_does_not_fit_the_form_writes_nothing() {
    let c = cast();
    let w = &c.w;
    let options = w.n.ask_offer(&c.x.id, c.x.generation, 1, Offer::Options(vec![Choice { id: "accept".into(), label: None }, Choice { id: "decline".into(), label: None }]));
    invalid(answer(w, &w.user, &options, Answer::Option("maybe".into())), "inputs.option_not_offered");
    invalid(answer(w, &w.user, &options, Answer::Form(json!({"q1": ["A"]}))), "inputs.answer_does_not_fit");
    let form = w.n.ask_offer(&c.x.id, c.x.generation, 2, Offer::Form(question()));
    for wrong in [
        json!({"q1": ["A"]}),
        json!({"q1": ["A"], "q2": ["x"], "q3": ["y"]}),
        json!({"q1": ["C"], "q2": ["x"]}),
        json!({"q1": "A", "q2": ["x"]}),
        json!({"q1": [], "q2": ["x"]}),
        json!({"q1": ["A", 1], "q2": ["x"]}),
        // A question of one choice is answered by exactly one (W27).
        json!({"q1": ["A", "B"], "q2": ["x"]}),
        json!({"q1": ["A"], "q2": ["x", "y"]}),
        json!(["A"]),
    ] {
        match answer(w, &w.user, &form, Answer::Form(wrong.clone())) {
            Err(e @ Error::Invalid(_)) => assert_eq!(e.code(), "inputs.answer_does_not_fit", "{wrong}"),
            other => panic!("{wrong}: {other:?}"),
        }
    }
    invalid(answer(w, &w.user, &form, Answer::Option("A".into())), "inputs.answer_does_not_fit");
    assert_eq!(written(w), (0, 0), "no row and no delivery for any of them");
    // Each question answered, one by a choice, the other by a text typed.
    let fits = json!({"q1": ["A"], "q2": ["typed here"]});
    let thing = answer(w, &w.user, &form, Answer::Form(fits.clone())).unwrap();
    assert_eq!(written(w), (1, 1));
    let got = read(w, &w.user, &form).unwrap();
    assert_eq!((&got.answers[0].0.id, &got.answers[0].0.answer), (&thing, &Answer::Form(fits)));
    // A question of several choices (`multi`) takes more than one.
    let several = w.n.ask_offer(&c.x.id, c.x.generation, 3, Offer::Form(json!({"questions": [
        {"id": "q1", "text": "which ones?", "options": [{"label": "A"}, {"label": "B"}], "other": false, "multi": true},
    ]})));
    answer(w, &w.user, &several, Answer::Form(json!({"q1": ["A", "B"]}))).unwrap();
    assert_eq!(written(w), (2, 2));
}

#[test]
fn an_answer_whose_delivery_cannot_be_written_leaves_no_row() {
    let c = cast();
    let w = &c.w;
    let id = w.n.ask_offer(&c.x.id, c.x.generation, 1, Offer::Options(vec![Choice { id: "accept".into(), label: None }]));
    w.n.raw().execute_batch("CREATE TRIGGER fail_answer BEFORE INSERT ON delivery WHEN NEW.kind = 'answer' BEGIN SELECT RAISE(ABORT, 'the test fails the delivery'); END;").unwrap();
    match answer(w, &w.user, &id, Answer::Option("accept".into())) {
        Err(Error::Fault(_)) => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(written(w), (0, 0), "read fresh: the answer's row went with its delivery");
    w.n.raw().execute_batch("DROP TRIGGER fail_answer;").unwrap();
    answer(w, &w.user, &id, Answer::Option("accept".into())).unwrap();
    assert_eq!(written(w), (1, 1));
}

#[test]
fn a_card_shows_its_request_to_whom_r10_allows_and_to_another_worker_its_kind_and_id_alone() {
    let c = cast();
    let w = &c.w;
    let id = w.n.ask_offer(&c.x.id, c.x.generation, 1, Offer::Options(vec![Choice { id: "accept".into(), label: None }]));
    let card = read(w, &w.user, &id).unwrap().approval.card;
    let parts = |caller: &Calling| {
        w.n.b
            .read(|v| {
                let p = caller.principal(v)?;
                let scope = workriver::access::chat::scope(&p)?;
                let m = w.n.chat.full(v, &scope, card.clone()).map_err(|e| Error::Fault(workriver_unit::Fault::new(workriver_unit::FaultKind::Refused, e.to_string())))?;
                workriver::views::messages(w.n.b, v, w.n.chat, caller, vec![m])
            })
            .unwrap()
    };
    for (who, caller) in [("the user", &w.user), ("the worker that raised it", &c.xc), ("the teamlead", &c.t.tl)] {
        let mut got = parts(caller);
        let got = got.records.approvals.remove(id.as_str()).flatten();
        assert_eq!(got.map(|a| a.request.approval.id), Some(id.clone()), "{who}");
    }
    let other = parts(&c.yc);
    assert_eq!(other.items[0].message.record.as_ref().map(|r| (r.kind.as_str(), r.id.as_str())), Some(("approval", id.as_str())), "the card's kind and id");
    assert!(matches!(other.records.approvals.get(id.as_str()), Some(None)), "another worker of the intent reads the card, not the request");
}

// ---- W26: a gate's answer ----------------------------------------------------------------

fn answer_gate(w: &World, c: &Calling, gate: &TaskId, v: Verdict) -> Result<inputs::GateAnswer, Error> {
    inputs::answer_gate(w.n.b, &w.work(), c, gate, v, Ok(&[]))
}

/// A gate of `t` made to wait by a pass (X17), with nothing before it.
fn waiting_gate(w: &World, t: &Team) -> TaskId {
    let gate = w.task(t, Kind::Gate, None);
    w.pass();
    assert_eq!(task_now(w, &gate).state, TaskState::Waiting);
    gate
}

#[test]
fn a_waiting_gate_counts_once_and_its_answer_clears_both_numbers() {
    use workriver::views::needs;
    let w = World::new();
    let t = w.team("first");
    let gate = waiting_gate(&w, &t);
    let rows = || w.n.b.read(|v| {
        let open = needs::open(w.n.b, v, &w.user)?;
        let counts = needs::counts(w.n.b, v, w.n.chat, &w.user, &open)?;
        let list = needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?;
        let gates = list.gates.into_iter().map(|g| g.task.id).collect::<Vec<_>>();
        Ok::<_, Error>((counts.of_project(&w.project), counts.of_intent(&t.intent), gates, list.messages.items.len()))
    }).unwrap();
    let waiting = rows();
    answer_gate(&w, &w.user, &gate, Verdict::Done(None)).unwrap();
    assert_eq!((waiting, rows()), ((1, 1, vec![gate], 0), (0, 0, vec![], 0)));
}

/// page.md 7.2: a review with open findings needs the user when they are the user's to decide:
/// said so for the intent, or its teamlead does not run. One row and one of each number however
/// many findings, at the highest; it leaves with the last decision.
#[test]
fn a_review_whose_findings_are_the_users_to_decide_is_one_row_and_counted_once() {
    use workriver::views::needs;
    use workriver::work::{Decider, Delivery, FindingState, IntentEdit, Level, Suggested, Suggestion};
    let w = World::new();
    let t = w.team("first");
    let (x, xc) = w.worker(&t, &model("codex", None));
    let review = |levels: &[(Level, bool)]| {
        let id = w.task(&t, Kind::Review, None);
        w.work().assign(&t.tl, &id, &x.id).unwrap();
        w.work().start_task(&xc, &id).unwrap();
        let findings = levels.iter().map(|(l, s)| workriver::work::NewFinding { suggestion: s.then(|| Suggestion { decision: Suggested::Accept, reason: "real".into() }), ..node::world::finding(*l, "x") }).collect();
        let ids = w.work().deliver(&xc, &id, &Delivery { outputs: vec!["n".into()], findings, reviewed_sha: Some("a".repeat(40)) }).unwrap();
        (id, ids)
    };
    let rows = || w.n.b.read(|v| {
        let open = needs::open(w.n.b, v, &w.user)?;
        let counts = needs::counts(w.n.b, v, w.n.chat, &w.user, &open)?;
        let list = needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?.findings;
        assert_eq!(counts.of_project(&w.project), counts.of_intent(&t.intent));
        Ok::<_, Error>((counts.of_intent(&t.intent), list.into_iter().map(|r| (r.task.id, r.open, r.suggested, r.finding)).collect::<Vec<_>>()))
    }).unwrap();
    let (r1, f) = review(&[(Level::P3, false), (Level::P1, true), (Level::P2, false), (Level::P1, false)]);
    let (r2, g) = review(&[(Level::P2, true)]);
    assert_eq!(rows(), (0, vec![]), "the teamlead's");
    let set = |findings| w.work().edit_intent(&w.user, &t.intent, &IntentEdit { findings: Some(findings), ..IntentEdit::default() }).unwrap();
    set(Decider::User);
    assert_eq!(rows(), (2, vec![(r1.clone(), [2, 1, 1], 1, f[1].clone()), (r2.clone(), [0, 1, 0], 1, g[0].clone())]));
    // One put off waits no longer: it is in the to-dos.
    w.work().decide(&w.user, &f[1], FindingState::Deferred, None).unwrap();
    assert_eq!(rows().1[0], (r1.clone(), [1, 1, 1], 0, f[3].clone()));
    w.work().decide(&w.user, &g[0], FindingState::Rejected, None).unwrap();
    assert_eq!((rows().0, rows().1.len()), (1, 1));
    // The teamlead's again: only while none runs, beside the row that says so.
    set(Decider::Teamlead);
    let lead = |state: &str, ago: u64| {
        let since = humantime::format_rfc3339_micros(std::time::SystemTime::now() - std::time::Duration::from_secs(ago)).to_string();
        assert_eq!(w.n.raw().execute("UPDATE agent SET state = ?2, state_since = ?3 WHERE id = ?1", [t.lead.id.as_str(), state, since.as_str()]).unwrap(), 1);
    };
    lead("working", 0);
    assert_eq!(rows(), (0, vec![]));
    lead("stopped", 59);
    assert_eq!(rows(), (0, vec![]), "it may come back");
    lead("stopped", 61);
    assert_eq!((rows().0, rows().1.len()), (2, 1));
    // Its team finished and it is closed or gone: no row of its own, nothing being left to
    // start, and still nobody but the user decides them; whoever they are said to be.
    lead("working", 0);
    w.n.set_life(&x.id, "closed", false);
    let _ = w.work().close_line(&t.tl, &w.own_line(&t), "h").unwrap();
    let _ = w.work().finish_team(&t.tl, &t.intent, "handed off").unwrap();
    assert_eq!(rows(), (0, vec![]), "it still runs");
    lead("stopped", 59);
    assert_eq!(rows(), (0, vec![]), "it may come back");
    for state in ["stopped", "closed"] {
        lead(state, 61);
        for whose in [Decider::User, Decider::Teamlead] {
            set(whose);
            assert_eq!((rows().0, rows().1.len()), (1, 1), "{state} {whose:?}");
        }
    }
    let halted = || w.n.b.read(|v| needs::needs(w.n.b, v, w.n.chat, &w.user, 50)).unwrap().halted;
    assert_eq!(halted().leadless.len(), 0, "nothing to start again");
    // Its machine cut off, and back: a teamlead recorded as closed stays so, and they stay the
    // user's; of one that only cannot be seen, the machine's own row speaks.
    let machine = |bound: bool| assert_eq!(w.n.raw().execute("UPDATE machine SET command_table = iif(?1, NULL, 'x'), heard_at = '2026-12-10T12:00:00.000000Z' WHERE id = (SELECT machine_id FROM intent WHERE id = ?2)", (bound, t.intent.as_str())).unwrap(), 1);
    machine(false);
    assert_eq!((rows().0, rows().1.len(), halted().leadless.len()), (1, 1, 0), "cut off");
    lead("lost", 61);
    assert_eq!(rows(), (0, vec![]), "not known to be gone");
    lead("closed", 61);
    machine(true);
    assert_eq!((rows().0, rows().1.len()), (1, 1), "back");
    machine(false);
    // An intent that ended needs nobody, nor does an archived project.
    w.work().done(&w.user, &t.intent, None).unwrap();
    assert_eq!(rows(), (0, vec![]));
}

/// page.md 7.2, task-panel.md 2.11: who is left to decide an intent's open findings. A teamlead
/// whose close is recorded is gone, whatever its team's state and whether its machine is here; one
/// stopped or lost is, a minute on, while its machine can say so. The row that asks to start one
/// again is another matter: only for a team that works, on a machine that is here.
#[test]
fn a_teamlead_recorded_as_closed_leaves_its_findings_to_the_user_wherever_it_ran() {
    use workriver::views::needs;
    use workriver::work::{Delivery, Level};
    // The lead's state; then the review's row, and the leadless one: here, cut off, back.
    type Row = (&'static str, [bool; 3], [bool; 3]);
    let (no, yes, seen) = ([false; 3], [true; 3], [true, false, true]);
    let working: [Row; 4] = [("working", no, no), ("stopped", seen, seen), ("lost", seen, seen), ("closed", yes, seen)];
    let finished: [Row; 4] = [("working", no, no), ("stopped", seen, no), ("lost", seen, no), ("closed", yes, no)];
    for (team, table) in [("working", working), ("finished", finished)] {
        let w = World::new();
        let t = w.team("first");
        let (x, xc) = w.worker(&t, &model("codex", None));
        let review = w.task(&t, Kind::Review, None);
        w.work().assign(&t.tl, &review, &x.id).unwrap();
        w.work().start_task(&xc, &review).unwrap();
        w.work().deliver(&xc, &review, &Delivery { outputs: vec!["n".into()], findings: vec![node::world::finding(Level::P2, "x")], reviewed_sha: Some("a".repeat(40)) }).unwrap();
        w.n.set_life(&x.id, "closed", false);
        if team == "finished" {
            let _ = w.work().close_line(&t.tl, &w.own_line(&t), "h").unwrap();
            let _ = w.work().finish_team(&t.tl, &t.intent, "handed off").unwrap();
        }
        let machine = |here: bool| assert_eq!(w.n.raw().execute("UPDATE machine SET command_table = iif(?1, NULL, 'x'), heard_at = '2026-12-10T12:00:00.000000Z' WHERE id = (SELECT machine_id FROM intent WHERE id = ?2)", (here, t.intent.as_str())).unwrap(), 1);
        for (state, asked, leadless) in table {
            let since = humantime::format_rfc3339_micros(std::time::SystemTime::now() - std::time::Duration::from_secs(61)).to_string();
            assert_eq!(w.n.raw().execute("UPDATE agent SET state = ?2, state_since = ?3 WHERE id = ?1", [t.lead.id.as_str(), state, since.as_str()]).unwrap(), 1);
            for (n, (here, link)) in [(true, "here"), (false, "cut off"), (true, "back")].into_iter().enumerate() {
                machine(here);
                let (count, rows, halted) = w.n.b.read(|v| {
                    let open = needs::open(w.n.b, v, &w.user)?;
                    let counts = needs::counts(w.n.b, v, w.n.chat, &w.user, &open)?;
                    assert_eq!(counts.of_project(&w.project), counts.of_intent(&t.intent));
                    let list = needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?;
                    Ok::<_, Error>((counts.of_intent(&t.intent), list.findings.len(), list.halted.leadless.len()))
                }).unwrap();
                let (asked, leadless) = (usize::from(asked[n]), usize::from(leadless[n]));
                assert_eq!((rows, halted, count as usize), (asked, leadless, asked + leadless), "team {team}, lead {state}, machine {link}");
            }
        }
    }
}

/// page.md 7.2: a worker whose process ended while it holds a task, and an intent whose teamlead
/// does not run, need the user once a minute has passed in which either may come back; the
/// numbers count what the list has, and the intent keeps the word that says why.
#[test]
fn what_stands_still_with_nobody_at_it_needs_the_user() {
    use workriver::views::{intent::Shown, needs, sidebar};
    let w = World::new();
    let t = w.team("first");
    let (x, xc) = w.worker(&t, &model("codex", None));
    let doing = w.task(&t, Kind::Implement, None);
    w.work().assign(&t.tl, &doing, &x.id).unwrap();
    w.work().start_task(&xc, &doing).unwrap();
    let set = |a: &str, state: &str, ago: u64| {
        let since = humantime::format_rfc3339_micros(std::time::SystemTime::now() - std::time::Duration::from_secs(ago)).to_string();
        assert_eq!(w.n.raw().execute("UPDATE agent SET state = ?2, state_since = ?3 WHERE id = ?1", [a, state, since.as_str()]).unwrap(), 1);
    };
    // The stopped rows, the leaderless intents, the project's and the intent's number, its word.
    let rows = || w.n.b.read(|v| {
        let open = needs::open(w.n.b, v, &w.user)?;
        let counts = needs::counts(w.n.b, v, w.n.chat, &w.user, &open)?;
        let h = needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?.halted;
        let line = sidebar(w.n.b, v, w.n.chat, w.n.others, &w.user, &w.project)?.intents.into_iter().find(|l| l.intent.id == t.intent).unwrap();
        assert_eq!(line.needs, counts.of_intent(&t.intent), "one number");
        Ok::<_, Error>((h.stopped.iter().map(|s| (s.task.id.clone(), s.gone)).collect::<Vec<_>>(), h.leadless.iter().map(|l| l.intent.id.clone()).collect::<Vec<_>>(), counts.of_project(&w.project), line.needs, line.shown))
    }).unwrap();
    set(t.lead.id.as_str(), "working", 0);
    set(x.id.as_str(), "stopped", 59);
    assert_eq!(rows(), (vec![], vec![], 0, 0, Shown::UnderWay), "it may come back");
    assert_eq!(w.n.b.read(|v| needs::fall_due(w.n.b, v)).unwrap().len(), 1, "the change stream has the moment it will not have");
    for state in ["stopped", "lost"] {
        set(x.id.as_str(), state, 61);
        assert_eq!(rows(), (vec![(doing.clone(), true)], vec![], 1, 1, Shown::NeedsYou));
    }
    set(t.lead.id.as_str(), "stopped", 59);
    assert_eq!(rows().1, vec![]);
    set(t.lead.id.as_str(), "stopped", 61);
    set(x.id.as_str(), "working", 0);
    let stuck = Shown::Stuck { lead: workriver::agents::AgentState::Stopped, reason: None };
    assert_eq!(rows(), (vec![], vec![t.intent.clone()], 1, 1, stuck));
    // Both: two things to do, and the intent's word is the general one.
    set(x.id.as_str(), "stopped", 61);
    assert_eq!(rows(), (vec![(doing.clone(), true)], vec![t.intent.clone()], 2, 2, Shown::NeedsYou));
    // An intent that ended needs nobody.
    w.work().abandon(&w.user, &t.intent, None).unwrap();
    let ended = w.n.b.read(|v| Ok::<_, Error>(needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?.halted)).unwrap();
    assert_eq!((ended.stopped.len(), ended.leadless.len()), (0, 0));
}

/// page.md 7.2: a worker that cannot be seen any more keeps what it waited for: the request, or
/// the sign-in, is its row, and it is no second one as stopped, however long it is gone.
#[test]
fn a_lost_worker_that_waits_for_the_user_is_not_also_stopped() {
    use workriver::views::needs;
    let w = World::new();
    let t = w.team("first");
    let held = |name: &str| {
        let (x, xc) = w.worker(&t, &model(name, None));
        let doing = w.task(&t, Kind::Implement, None);
        w.work().assign(&t.tl, &doing, &x.id).unwrap();
        w.work().start_task(&xc, &doing).unwrap();
        (x, doing)
    };
    let ((asks, _), (signed_out, _), (gone, its)) = (held("codex"), held("codex"), held("codex"));
    w.n.ask_offer(&asks.id, asks.generation, 1, Offer::Options(vec![Choice { id: "accept".into(), label: None }]));
    let since = |ago: u64| humantime::format_rfc3339_micros(std::time::SystemTime::now() - std::time::Duration::from_secs(ago)).to_string();
    w.n.raw().execute("UPDATE agent SET unusable_reason = 'sign_in', unusable_since = ?2 WHERE id = ?1", [signed_out.id.as_str(), since(90).as_str()]).unwrap();
    for x in [&asks, &signed_out, &gone] {
        w.n.raw().execute("UPDATE agent SET state = 'lost', state_since = ?2 WHERE id = ?1", [x.id.as_str(), since(61).as_str()]).unwrap();
    }
    w.n.raw().execute("UPDATE agent SET state = 'working' WHERE id = ?1", [t.lead.id.as_str()]).unwrap();
    let (list, counts) = w.n.b.read(|v| {
        let open = needs::open(w.n.b, v, &w.user)?;
        Ok::<_, Error>((needs::needs(w.n.b, v, w.n.chat, &w.user, 50)?, needs::counts(w.n.b, v, w.n.chat, &w.user, &open)?))
    }).unwrap();
    assert_eq!(list.halted.stopped.iter().map(|s| (s.task.id.clone(), s.gone)).collect::<Vec<_>>(), [(its, true)]);
    assert_eq!(list.approvals.len(), 1);
    assert_eq!(counts.of_intent(&t.intent), 2, "the request and the one that is gone");
}

/// What the writes of gate answers left: the rows, and the messages about `gate` in its thread
/// with their deliveries to the teamlead.
fn gate_written(w: &World, gate: &TaskId) -> (i64, i64, i64) {
    let raw = w.n.raw();
    let n = |sql: &str| raw.query_row(sql, [gate.as_str()], |r| r.get::<_, i64>(0)).unwrap();
    (
        n("SELECT count(*) FROM gate_answer WHERE task_id = ?1"),
        n("SELECT count(*) FROM message WHERE record_kind = 'gate_answered' AND record_id = ?1 AND thread_root IS NOT NULL AND text LIKE 'The user answered%'"),
        n("SELECT count(*) FROM delivery d JOIN message m ON m.id = d.thing_id WHERE m.record_kind = 'gate_answered' AND m.record_id = ?1 AND m.text LIKE 'The user answered%'"),
    )
}

fn task_now(w: &World, id: &TaskId) -> workriver::work::Task {
    w.n.b.read(|v| Ok::<_, Error>(workriver::work::show_task(w.n.b, v, w.n.others, &w.user, id))).unwrap().unwrap().task
}

#[test]
fn w26_only_the_user_answers_a_gate_and_its_answer_completes_it_with_its_message_to_the_teamlead() {
    let c = cast();
    let w = &c.w;
    let gate = waiting_gate(w, &c.t);
    for (who, by) in [("the manager", &w.mc), ("the teamlead", &c.t.tl), ("a worker of the intent", &c.xc), ("a blind worker", &c.bc)] {
        match answer_gate(w, by, &gate, Verdict::Done(None)) {
            Err(Error::NotAllowed(why)) => assert_eq!(why.params().iter().find(|(k, _)| *k == "row").map(|(_, v)| v.as_str()), Some("W26"), "{who}"),
            other => panic!("{who}: {other:?}"),
        }
    }
    assert_eq!(gate_written(w, &gate), (0, 0, 0), "a refusal writes nothing");
    let row = answer_gate(w, &w.user, &gate, Verdict::Problem("the login page is blank".into())).unwrap();
    assert_eq!((row.receipt.as_ref().map(|_| ()), row.verdict.clone()), (Ok(()), Verdict::Problem("the login page is blank".into())));
    let t = task_now(w, &gate);
    assert_eq!((t.state, t.result, t.answer), (TaskState::Answered, Some(workriver::work::GateResult::Problem), Some(row.id.clone())));
    assert_eq!(gate_written(w, &gate), (1, 1, 1), "the row, and one message in the gate's thread with its delivery");
    let (to, recipient, by, text): (String, String, String, String) = w
        .n
        .raw()
        .query_row("SELECT d.agent_id, m.recipient, m.author, m.text FROM delivery d JOIN message m ON m.id = d.thing_id WHERE m.record_id = ?1 AND m.text LIKE 'The user answered%'", [gate.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap();
    assert_eq!((to.as_str(), recipient.as_str(), by.as_str()), (c.t.lead.id.as_str(), "teamlead", "system"), "to the teamlead, from workriver");
    assert_eq!(text, "The user answered the gate: problem.\n\nthe login page is blank");
}

#[test]
fn w26_a_failure_says_why_or_nothing_is_written() {
    let c = cast();
    let w = &c.w;
    let gate = waiting_gate(w, &c.t);
    // The last ones are nothing once chat has removed what hides text.
    for why in ["", "  \n", "\u{2060}", " \u{2063}\u{200b}\n\u{202e}"] {
        invalid(answer_gate(w, &w.user, &gate, Verdict::Problem(why.into())), "inputs.problem_without_text");
    }
    assert_eq!(gate_written(w, &gate), (0, 0, 0));
    assert_eq!(task_now(w, &gate).state, TaskState::Waiting);
    // The record has the note as the teamlead's message has it.
    let row = answer_gate(w, &w.user, &gate, Verdict::Problem("the \u{2060}login\u{2063} page is blank".into())).unwrap();
    assert_eq!(row.verdict, Verdict::Problem("the login page is blank".into()));
    let text: String = w.n.raw().query_row("SELECT text FROM message WHERE record_id = ?1 AND text LIKE 'The user answered%'", [gate.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(text, "The user answered the gate: problem.\n\nthe login page is blank");
    // "Done" with a note of nothing is "done" without one.
    let second = waiting_gate(w, &c.t);
    assert_eq!(answer_gate(w, &w.user, &second, Verdict::Done(Some("\u{2060}".into()))).unwrap().verdict, Verdict::Done(None));
}

#[test]
fn w26_each_refusal_is_a_row_not_accepted_with_its_reason_and_nothing_else_changes() {
    let c = cast();
    let w = &c.w;
    let refused = |gate: &TaskId, why: GateRefusal| {
        let before = w.n.raw().query_row("SELECT count(*) FROM message", [], |r| r.get::<_, i64>(0)).unwrap();
        let row = answer_gate(w, &w.user, gate, Verdict::Done(None)).unwrap();
        assert_eq!(row.receipt, Err(why), "{why:?}");
        assert_eq!(w.n.raw().query_row("SELECT count(*) FROM message", [], |r| r.get::<_, i64>(0)).unwrap(), before, "{why:?}: no message");
        let stored: (String, Option<String>) = w.n.raw().query_row("SELECT progress, reason FROM gate_answer WHERE id = ?1", [row.id.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(stored, ("not_accepted".to_string(), Some(why.code().to_string())));
    };
    // No such gate: no task, or a task that is not a gate.
    refused(&TaskId::new(), GateRefusal::NoTarget);
    refused(&w.task(&c.t, Kind::Implement, None), GateRefusal::NoTarget);
    // Not waiting: one still `todo` behind a task not delivered, and one dropped.
    let before = w.task(&c.t, Kind::Implement, None);
    let todo = w.work().add_task(&c.t.tl, &c.t.intent, &NewTask { after: vec![before], ..w.new_task(&c.t, Kind::Gate, "later") }).unwrap();
    w.pass();
    assert_eq!(task_now(w, &todo).state, TaskState::Todo);
    refused(&todo, GateRefusal::NotWaiting);
    let dropped = waiting_gate(w, &c.t);
    w.work().drop_task(&c.t.tl, &dropped, "not needed").unwrap();
    refused(&dropped, GateRefusal::NotWaiting);
    // Answered: the second answer of two; the first stays the gate's.
    let gate = waiting_gate(w, &c.t);
    let first = answer_gate(w, &w.user, &gate, Verdict::Done(None)).unwrap();
    refused(&gate, GateRefusal::AlreadyAnswered);
    assert_eq!(task_now(w, &gate).answer, Some(first.id));
    assert_eq!(gate_written(w, &gate), (2, 1, 1), "two rows, one message");
}

/// P1-4: a waiting gate of an abandoned intent is not completed and its teamlead is not told,
/// whether its team is still working (before X2) or stopped.
#[test]
fn w26_a_waiting_gate_of_an_abandoned_intent_is_intent_abandoned_before_and_after_its_team_stops() {
    let c = cast();
    let w = &c.w;
    let gate = waiting_gate(w, &c.t);
    w.work().abandon(&w.mc, &c.t.intent, None).unwrap();
    let row = answer_gate(w, &w.user, &gate, Verdict::Done(None)).unwrap();
    assert_eq!(row.receipt, Err(GateRefusal::IntentAbandoned), "the team still working");
    w.pass();
    let team: String = w.n.raw().query_row("SELECT state FROM team WHERE intent_id = ?1", [c.t.intent.as_str()], |r| r.get(0)).unwrap();
    assert_eq!(team, "stopped");
    let row = answer_gate(w, &w.user, &gate, Verdict::Problem("too late".into())).unwrap();
    assert_eq!(row.receipt, Err(GateRefusal::IntentAbandoned), "the team stopped");
    assert_eq!(task_now(w, &gate).state, TaskState::Waiting);
    assert_eq!(gate_written(w, &gate), (2, 0, 0), "two refusals; the teamlead is told nothing");
}

/// The answer, the gate and the message are one unit: the message's delivery made to fail
/// leaves no row and the gate waiting.
#[test]
fn w26_a_gate_s_answer_is_written_whole_or_not_at_all() {
    let c = cast();
    let w = &c.w;
    let gate = waiting_gate(w, &c.t);
    w.n.raw().execute_batch("CREATE TRIGGER fail_message BEFORE INSERT ON delivery WHEN NEW.kind = 'message' BEGIN SELECT RAISE(ABORT, 'the test fails the delivery'); END;").unwrap();
    assert!(matches!(answer_gate(w, &w.user, &gate, Verdict::Done(None)), Err(Error::Fault(_))));
    w.n.raw().execute_batch("DROP TRIGGER fail_message;").unwrap();
    assert_eq!(gate_written(w, &gate), (0, 0, 0));
    let t = task_now(w, &gate);
    assert_eq!((t.state, t.answer), (TaskState::Waiting, None));
}

/// R24: a gate's answers, on the task, are the user's alone (its card carries them for nobody).
#[test]
fn r24_a_gate_s_answers_are_shown_to_the_user_alone() {
    let c = cast();
    let w = &c.w;
    let gate = waiting_gate(w, &c.t);
    let first = answer_gate(w, &w.user, &gate, Verdict::Done(None)).unwrap();
    let second = answer_gate(w, &w.user, &gate, Verdict::Problem("again".into())).unwrap();
    let parts = |by: &Calling| w.n.b.read(|v| Ok::<_, Error>(workriver::views::task(w.n.b, v, w.n.others, by, &gate))).unwrap().unwrap();
    assert_eq!(parts(&w.user).answers, Some(vec![first.clone(), second]), "in the order written");
    for (who, by) in [("the manager", &w.mc), ("the teamlead", &c.t.tl), ("a worker of the intent", &c.xc)] {
        let p = parts(by);
        assert_eq!((p.detail.task.id.clone(), p.answers), (gate.clone(), None), "{who}: the task, without its answers");
    }
}

// ---- the post (W22, W23, T18, T19) and the take-back (W25) --------------------------------

fn place_of(w: &World, intent: &workriver::ids::IntentId, kind: &str) -> workriver_chat::Place {
    let root: String = w.n.raw().query_row("SELECT thread_root FROM task WHERE intent_id = ?1 AND kind = ?2 ORDER BY no LIMIT 1", [intent.as_str(), kind], |r| r.get(0)).unwrap();
    workriver_chat::Place::thread(workriver_chat::Channel::Intent(intent.clone()), workriver::ids::MessageId::parse(&root).unwrap())
}

fn channel(intent: &workriver::ids::IntentId) -> workriver_chat::Place {
    workriver_chat::Place::main(workriver_chat::Channel::Intent(intent.clone()))
}

fn post(w: &World, c: &Calling, place: workriver_chat::Place, to: Option<workriver_chat::Recipient>, text: &str, draft: Option<&workriver::ids::DraftId>) -> Result<workriver::ids::MessageId, Error> {
    inputs::post(w.n.b, w.n.chat, c, &inputs::Post { place, to, text: text.into(), draft: draft.cloned(), files: Vec::new(), ask: None })
}

/// (messages, deliveries) of `text`.
fn posted(w: &World, text: &str) -> (i64, i64) {
    let raw = w.n.raw();
    let n = |sql: &str| raw.query_row(sql, [text], |r| r.get::<_, i64>(0)).unwrap();
    (n("SELECT count(*) FROM message WHERE text = ?1"), n("SELECT count(*) FROM delivery d JOIN message m ON m.id = d.thing_id WHERE m.text = ?1"))
}

#[test]
fn a_draft_is_posted_once_whatever_routes_it() {
    let c = cast();
    let w = &c.w;
    // Addressed: the user's post without an @ goes to the teamlead, with its delivery.
    let draft = workriver::ids::DraftId::new();
    let first = post(w, &w.user, channel(&c.t.intent), None, "to the owner", Some(&draft)).unwrap();
    let again = post(w, &w.user, channel(&c.t.intent), None, "to the owner", Some(&draft)).unwrap();
    assert_eq!((again, posted(w, "to the owner")), (first.clone(), (1, 1)), "the first answer lost, the same message");
    // Quiet: the manager's post to the user has no delivery.
    let quiet = workriver::ids::DraftId::new();
    let q1 = post(w, &w.mc, channel(&c.t.intent), Some(workriver_chat::Recipient::Human), "to the user", Some(&quiet)).unwrap();
    let q2 = post(w, &w.mc, channel(&c.t.intent), Some(workriver_chat::Recipient::Human), "to the user", Some(&quiet)).unwrap();
    assert_eq!((q2, posted(w, "to the user")), (q1, (1, 0)));
    // A draft is its author's: another author's post under it is a post of its own.
    let theirs = post(w, &w.mc, channel(&c.t.intent), Some(workriver_chat::Recipient::Teamlead), "to the owner", Some(&draft)).unwrap();
    assert_ne!(theirs, first);
    // No draft: two posts.
    let _ = post(w, &w.user, channel(&c.t.intent), None, "twice", None).unwrap();
    let _ = post(w, &w.user, channel(&c.t.intent), None, "twice", None).unwrap();
    assert_eq!(posted(w, "twice"), (2, 2));
}

#[test]
fn a_post_is_authorized_at_its_place_before_it_is_routed() {
    let c = cast();
    let w = &c.w;
    // Each under its row.
    post(w, &w.mc, channel(&c.t.intent), Some(workriver_chat::Recipient::Teamlead), "the manager's", None).unwrap();
    post(w, &c.xc, channel(&c.t.intent), Some(workriver_chat::Recipient::Teamlead), "a worker's", None).unwrap();
    assert_eq!((posted(w, "the manager's").1, posted(w, "a worker's").1), (1, 1));
    // Outside their scope: refused by their row, nothing written.
    refused(post(w, &c.other_worker, channel(&c.t.intent), Some(workriver_chat::Recipient::Teamlead), "not mine", None), "T18", "another intent's worker");
    refused(post(w, &c.elsewhere, channel(&c.t.intent), Some(workriver_chat::Recipient::Teamlead), "not mine", None), "W23", "another project's manager");
    // One blind token: its review's thread is written; another thread of its intent is not.
    let review = place_of(w, &c.t.intent, "review");
    post(w, &c.bc, review, Some(workriver_chat::Recipient::Teamlead), "in my thread", None).unwrap();
    refused(post(w, &c.bc, place_of(w, &c.t.intent, "implement"), Some(workriver_chat::Recipient::Teamlead), "not mine", None), "T19", "a blind worker elsewhere");
    refused(post(w, &c.bc, channel(&c.t.intent), Some(workriver_chat::Recipient::Teamlead), "not mine", None), "T19", "a blind worker in the channel");
    assert_eq!((posted(w, "in my thread").1, posted(w, "not mine")), (1, (0, 0)));
}

#[test]
fn w25_the_user_takes_back_their_own_message_alone() {
    let c = cast();
    let w = &c.w;
    let mine = post(w, &w.user, channel(&c.t.intent), None, "mine", None).unwrap();
    let theirs = post(w, &w.mc, channel(&c.t.intent), Some(workriver_chat::Recipient::Teamlead), "theirs", None).unwrap();
    refused(inputs::take_back(w.n.b, w.n.chat, &w.mc, &mine), "W25", "the manager");
    assert!(inputs::take_back(w.n.b, w.n.chat, &w.user, &theirs).is_err(), "another author's message");
    let void = |m: &workriver::ids::MessageId| w.n.raw().query_row("SELECT void_at IS NOT NULL FROM message WHERE id = ?1", [m.as_str()], |r| r.get::<_, bool>(0)).unwrap();
    assert_eq!((void(&mine), void(&theirs)), (false, false));
    inputs::take_back(w.n.b, w.n.chat, &w.user, &mine).unwrap();
    let state: String = w.n.raw().query_row("SELECT state FROM delivery WHERE thing_id = ?1", [mine.as_str()], |r| r.get(0)).unwrap();
    // What becomes of it is the sidecar's to state (delivery.md 7, a take-back; its lives are
    // sidecar_delivery.rs's, through this function): here only asked.
    assert_eq!((void(&mine), state.as_str()), (true, "waiting"));
}

/// Which answers a gate takes, by whether it offers options: the present version's
/// `an_answer_is_one_stored_value_with_its_note`. What it does not take writes nothing, and the
/// check before any file is stored (`answers`) says the same.
#[test]
fn w26_a_gate_takes_a_pick_when_it_offers_options_and_else_done() {
    let c = cast();
    let w = &c.w;
    let options = vec![
        GateOption { id: "merge".into(), label: "先再审一轮".into(), needs_note: false },
        GateOption { id: "hold".into(), label: "Not yet".into(), needs_note: true },
    ];
    let ask = |offers: bool| {
        let new = NewTask { subkind: Some("decide".into()), options: if offers { options.clone() } else { vec![] }, ..w.new_task(&c.t, Kind::Gate, "which?") };
        let gate = w.work().add_task(&c.t.tl, &c.t.intent, &new).unwrap();
        w.pass();
        gate
    };
    let pick = |option: &str, note: Option<&str>| Verdict::Answered { option: option.into(), note: note.map(Into::into) };
    let (plain, choice) = (ask(false), ask(true));
    let hidden = Some(" \u{2060}\u{200b}\u{200d}\u{200c}\u{1b}");
    let refused = [
        (&choice, Verdict::Done(None), "inputs.asks_to_choose"),
        (&choice, Verdict::Problem(" ".into()), "inputs.problem_without_text"),
        (&choice, pick("", None), "inputs.not_an_option"),
        (&choice, pick("先再审一轮", None), "inputs.not_an_option"),
        (&choice, pick("Merge", None), "inputs.not_an_option"),
        (&choice, pick("hold", None), "inputs.option_needs_note"),
        (&choice, pick("hold", hidden), "inputs.option_needs_note"),
        (&choice, pick("other", None), "inputs.option_needs_note"),
        (&choice, pick("other", hidden), "inputs.option_needs_note"),
        (&plain, pick("merge", None), "inputs.no_options"),
        (&plain, pick("other", Some("this")), "inputs.no_options"),
    ];
    for (gate, verdict, code) in refused {
        invalid(answer_gate(w, &w.user, gate, verdict), code);
        assert_eq!((gate_written(w, gate), task_now(w, gate).state), ((0, 0, 0), TaskState::Waiting), "a refusal writes nothing");
    }
    // Only the user picks, as only the user answers.
    for by in [&w.mc, &c.t.tl, &c.xc, &c.bc] {
        assert!(matches!(answer_gate(w, by, &choice, pick("merge", None)), Err(Error::NotAllowed(_))));
    }
    for (verdict, kept) in [
        (pick("merge", None), pick("merge", None)),
        (pick("merge", hidden), pick("merge", None)),
        (pick("merge", Some("go\u{2060} on")), pick("merge", Some("go on"))),
        (pick("hold", Some("👩\u{200d}🚀")), pick("hold", Some("👩\u{200d}🚀"))),
        (pick("hold", Some("after the release")), pick("hold", Some("after the release"))),
        (pick("other", Some("ask first")), pick("other", Some("ask first"))),
        (Verdict::Problem("the question is wrong".into()), Verdict::Problem("the question is wrong".into())),
    ] {
        let gate = ask(true);
        let row = answer_gate(w, &w.user, &gate, verdict).unwrap();
        let t = task_now(w, &gate);
        assert_eq!((&row.verdict, t.result, t.picked.as_deref()), (&kept, Some(kept.result()), kept.picked()));
        // A second answer is told that the gate has one, whatever it says.
        assert_eq!(answer_gate(w, &w.user, &gate, pick("merge", None)).unwrap().receipt.unwrap_err(), GateRefusal::AlreadyAnswered);
    }
    // Whatever state the gate is in, one that does not answer it writes nothing, asked before its
    // files too; one that does gets its receipt.
    let long = "x".repeat(100_000);
    let state = |of: &str, offers: bool| {
        let gate = ask(offers);
        let right = if offers { pick("merge", None) } else { Verdict::Done(None) };
        match of {
            "answered" => _ = answer_gate(w, &w.user, &gate, right.clone()).unwrap(),
            "dropped" => _ = w.work().drop_task(&c.t.tl, &gate, "no").unwrap(),
            // Not waiting yet.
            _ => assert_eq!(w.n.raw().execute("UPDATE task SET state = 'todo' WHERE id = ?1", [gate.as_str()]).unwrap(), 1),
        }
        (gate, right)
    };
    let check = |gate: &TaskId, offers: bool, right: Verdict, says: GateRefusal| {
        let wrong = if offers {
            vec![Verdict::Done(None), pick("ghost", None), pick(&long, None), pick("other", None), pick("hold", hidden), Verdict::Problem(" ".into())]
        } else {
            vec![pick("merge", None), pick("other", Some("this")), Verdict::Problem("\u{200d}".into())]
        };
        let before = gate_written(w, gate);
        for v in wrong {
            assert!(matches!(w.n.b.read(|view| inputs::gate_takes(view, &w.work(), gate, &v)), Err(Error::Invalid(_))), "{says:?} {v:?}: before its files");
            assert!(matches!(inputs::answer_gate(w.n.b, &w.work(), &w.user, gate, v.clone(), Err(says)), Err(Error::Invalid(_))), "{says:?} {v:?}: with its files refused");
            assert!(matches!(answer_gate(w, &w.user, gate, v.clone()), Err(Error::Invalid(_))), "{says:?} {v:?}");
            assert_eq!(gate_written(w, gate), before, "{says:?} {v:?}");
        }
        for v in [right, Verdict::Problem("it is wrong".into())] {
            assert_eq!(answer_gate(w, &w.user, gate, v).unwrap().receipt.unwrap_err(), says);
        }
    };
    for offers in [true, false] {
        for (of, says) in [("answered", GateRefusal::AlreadyAnswered), ("dropped", GateRefusal::NotWaiting), ("todo", GateRefusal::NotWaiting)] {
            let (gate, right) = state(of, offers);
            check(&gate, offers, right, says);
        }
    }
    let gates = [true, false].map(|offers| (ask(offers), offers));
    w.work().abandon(&w.user, &c.t.intent, None).unwrap();
    for (gate, offers) in gates {
        check(&gate, offers, if offers { pick("merge", None) } else { Verdict::Done(None) }, GateRefusal::IntentAbandoned);
    }
}
