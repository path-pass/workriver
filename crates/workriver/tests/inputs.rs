//! `inputs`' answer to a request (W27) and its read (R10), through the module's own
//! functions over a real store (inputs.md 2.3; permissions.md W27, R10): who may read and
//! answer a request, by role and by scope; an answer that is not an option offered or does
//! not fit the recorded form writes nothing; an answer is written with its delivery or not at
//! all; a card shows the request only to whom R10 allows.

mod node;

use node::world::*;
use node::*;
use serde_json::{Value, json};
use workriver::access::{Error, Role};
use workriver::delivery::{Answer, State};
use workriver::ids::ApprovalId;
use workriver::inputs::{self, Choice, Offer};
use workriver::projects::{self, NewProject};
use workriver::work::{Kind, NewTask};
use workriver_unit::Backend;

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
    let review = w.work().add_task(&t.tl, &t.intent, &NewTask { blind: true, reviews: Some(implement), ..new_task(Kind::Review, "blind review") }).unwrap();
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

/// A question's recorded form (sidecar.md 5.5): one question with choices only, one where
/// another answer may be typed.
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
    let fits = json!({"q1": ["A", "B"], "q2": ["typed here"]});
    let thing = answer(w, &w.user, &form, Answer::Form(fits.clone())).unwrap();
    assert_eq!(written(w), (1, 1));
    let got = read(w, &w.user, &form).unwrap();
    assert_eq!((&got.answers[0].0.id, &got.answers[0].0.answer), (&thing, &Answer::Form(fits)));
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
                workriver::views::messages(w.n.b, v, w.n.stand, caller, vec![m])
            })
            .unwrap()
            .remove(0)
    };
    for (who, caller) in [("the user", &w.user), ("the worker that raised it", &c.xc), ("the teamlead", &c.t.tl)] {
        let got = parts(caller);
        assert_eq!(got.approval.map(|a| a.approval.id), Some(id.clone()), "{who}");
    }
    let other = parts(&c.yc);
    assert_eq!(other.message.record.as_ref().map(|r| (r.kind.as_str(), r.id.as_str())), Some(("approval", id.as_str())), "the card's kind and id");
    assert!(other.approval.is_none(), "another worker of the intent reads the card, not the request");
}
