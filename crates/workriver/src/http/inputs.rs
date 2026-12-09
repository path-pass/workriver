//! The user's inputs (page.md 14.2 and 21.3's A2 row): an approval read (R10) and answered
//! (W27). Each write calls `inputs`' one function and answers the row as the caller reads it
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
use crate::ids::ApprovalId;
use crate::{inputs, views};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/approvals/{id}", get(approval)).route("/api/approvals/{id}/answer", post(answer))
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
