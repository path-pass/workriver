//! The user's inputs (page.md 14.2 and 21.3's A2 row): a gate answered (W26), an approval
//! read (R10), its whole request read (R11) and answered (W27), a sweep (W30), and one input with its state (R24). Each write calls `inputs`' one function and answers the row as the caller reads it
//! after the commit ([`receipt`]).

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::{Value, json};
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking, receipt};
use super::projects::body;
use super::wire::{self, id};
use crate::delivery;
use crate::agents::Listed;
use crate::ids::{ApprovalId, InputId, MachineId, TaskId};
use crate::work::Verdict;
use crate::{inputs, views};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/tasks/{id}/answer", post(answer_gate))
        .route("/api/approvals/{id}", get(approval))
        .route("/api/approvals/{id}/request", get(request))
        .route("/api/approvals/{id}/answer", post(answer))
        .route("/api/machines/{id}/sweep", post(sweep))
        .route("/api/inputs/{id}", get(input))
}

/// W30's body: the entries the page listed, each whole.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SweepIn {
    processes: Vec<Value>,
}

/// `POST /api/machines/{id}/sweep` (W30): the sweep written `accepted`; its machine's service
/// carries it out.
async fn sweep(State(e): State<Arc<Entry>>, called: Called, Path(machine): Path<String>, b: Bytes) -> Answer {
    let machine = id(&machine, MachineId::parse, "machine id")?;
    let processes = body::<SweepIn>(&b)?
        .processes
        .into_iter()
        .map(Listed::of_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|why| Refusal::invalid("http.bad_entry", format!("an entry is not as the list gave it: {why}")))?;
    blocking(move || {
        let row = inputs::sweep(e.parts.b, &called.caller, &machine, processes)?;
        Ok(axum::Json(json!({"sweep": wire::sweep(&row)})))
    })
    .await
}

/// `GET /api/inputs/{id}` (R24).
async fn input(State(e): State<Arc<Entry>>, called: Called, Path(input): Path<String>) -> Answer {
    let input = id(&input, InputId::parse, "input id")?;
    blocking(move || {
        let b = e.parts.b;
        let v = b.read(|v| inputs::show_input(b, v, &called.caller, &input))?;
        Ok(axum::Json(json!({"input": wire::input(&v)})))
    })
    .await
}

/// W26's body: `pass`, or `fail` with why. `Pass` has braces so that a field beside it is
/// refused too: serde passes over the fields beside a unit variant's tag.
#[derive(Deserialize)]
#[serde(tag = "result", rename_all = "snake_case", deny_unknown_fields)]
enum GateIn {
    Pass {},
    Fail { text: String },
}

/// `POST /api/tasks/{id}/answer` (W26): the answer with its receipt, accepted or not (a
/// receipt is not a refusal: inputs.md 1.2), and the task as the caller reads it now.
async fn answer_gate(State(e): State<Arc<Entry>>, called: Called, Path(task): Path<String>, b: Bytes) -> Answer {
    let id = id(&task, TaskId::parse, "task id")?;
    let verdict = match body::<GateIn>(&b)? {
        GateIn::Pass {} => Verdict::Pass,
        GateIn::Fail { text } => Verdict::Fail(text),
    };
    blocking(move || {
        let b = e.parts.b;
        let row = inputs::answer_gate(b, e.parts.work, &called.caller, &id, verdict)?;
        let answer = wire::gate_answer(&row);
        let read = b.read(|v| views::task(b, v, e.parts.work.others, &called.caller, &id)).map_err(Refusal::from).map(|t| json!({"answer": answer, "task": wire::task_parts(&t)}));
        receipt(json!({"answer": wire::gate_answer(&row)}), read)
    })
    .await
}

fn approval_id(s: &str) -> Result<ApprovalId, Refusal> {
    id(s, ApprovalId::parse, "approval id")
}

/// `GET /api/approvals/{id}` (R10).
async fn approval(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = approval_id(&id)?;
    blocking(move || {
        let b = e.parts.b;
        let a = b.read(|v| views::approval(b, v, &called.caller, &id))?;
        Ok(axum::Json(json!({"approval": wire::approval(&a)})))
    })
    .await
}

/// `GET /api/approvals/{id}/request` (R11): the request whole, as the agent's file holds it,
/// read on the agent's machine; a file request's `item` too (R13), null while not recorded.
async fn request(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>) -> Answer {
    let id = approval_id(&id)?;
    blocking(move || {
        let p = views::approval_request(e.parts.b, &called.caller, e.parts.data, e.parts.me, &id)?;
        let row = |r: &workriver_sidecar::file::Row| json!({"seq": r.seq, "generation": r.generation, "turn": r.turn, "at": r.at, "body": r.body});
        let mut request = row(&p.request);
        request["approval"] = json!(p.approval.as_str());
        let mut out = json!({"request": request});
        if let Some(item) = &p.item {
            out["item"] = item.as_ref().map_or(Value::Null, row);
        }
        Ok(axum::Json(out))
    })
    .await
}

/// W27's body: the option picked, or the form's answer; exactly one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnswerIn {
    option: Option<String>,
    answer: Option<Value>,
}

/// `POST /api/approvals/{id}/answer` (W27): answers the request as the caller reads it now,
/// with the answer written and its delivery's state.
async fn answer(State(e): State<Arc<Entry>>, called: Called, Path(id): Path<String>, b: Bytes) -> Answer {
    let id = approval_id(&id)?;
    let given = match body::<AnswerIn>(&b)? {
        AnswerIn { option: Some(o), answer: None } => delivery::Answer::Option(o),
        AnswerIn { option: None, answer: Some(a) } => delivery::Answer::Form(a),
        _ => return Err(Refusal::invalid("http.bad_body", "give the option picked (`option`) or the form's answer (`answer`), one of them")),
    };
    blocking(move || {
        let b = e.parts.b;
        let thing = inputs::answer_approval(b, &called.caller, &id, given)?;
        let read = b.read(|v| views::approval(b, v, &called.caller, &id)).map_err(Refusal::from).map(|a| json!({"answer": thing.as_str(), "approval": wire::approval(&a)}));
        receipt(json!({"answer": thing.as_str()}), read)
    })
    .await
}
