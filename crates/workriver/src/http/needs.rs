//! "Needs you" (page.md 7.2, 14.1): `GET /api/needs?limit=`, the user's alone (R1). Gates
//! waiting, approvals pending (R10, without their answers: the row draws none) and sign-ins
//! expired come whole,
//! oldest first; the unread messages to the user come
//! as the first page of the `unread` list over every place, by conversation and then `pos`
//! (21.2 rule 4), with `next` to go on by `GET /api/unread?after=`. A machine cut off joins
//! with its connection record in N5 (decided by the user 2026-12-09).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use serde_json::{Value, json};
use workriver_unit::Backend;
use workriver_chat as wc;

use super::Entry;
use super::answer::{Answer, Called, blocking};
use super::projects::{Params, limit};
use super::wire;
use crate::views;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/needs", get(needs))
}

async fn needs(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer {
    let limit = if q.contains_key("limit") { limit(&q, wc::MOST_PER_PAGE)? } else { 50 };
    blocking(move || {
        let b = e.parts.b;
        let got = b.read(|v| views::needs::needs(b, v, e.parts.work.others, e.parts.chat, &called.caller, limit))?;
        let gates: Vec<Value> = got
            .gates
            .iter()
            .map(|g| json!({"task": g.task.id.as_str(), "name": g.name, "title": g.task.title, "intent": g.task.intent.as_str(), "project": g.project.as_str(), "line": g.line.as_ref().map(wire::line), "since": g.since, "card": g.card.as_str()}))
            .collect();
        let approvals: Vec<Value> = got
            .approvals
            .iter()
            .map(|a| {
                let task = a.task.as_ref().map(|(id, name)| json!({"id": id.as_str(), "name": name}));
                json!({"approval": wire::request(&a.request), "agent": a.request.agent.as_str(), "agent_name": a.agent, "task": task, "intent": a.intent.as_ref().map(|i| i.as_str()), "project": a.project.as_str(), "since": a.since})
            })
            .collect();
        let sign_in: Vec<Value> = got.sign_in.iter().map(|r| json!({"machine": r.machine.as_str(), "harness": r.harness, "since_ms": wire::ms(&r.since), "agents": r.agents})).collect();
        let mut messages = wire::page(got.messages.items.iter().map(wire::message).collect(), got.next.map(|n| wire::position("unread", "all", json!(n.to_text()))));
        wire::names_into(&mut messages, &got.messages);
        Ok(axum::Json(json!({"gates": gates, "approvals": approvals, "messages": messages, "sign_in": sign_in})))
    })
    .await
}
