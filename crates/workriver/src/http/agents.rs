//! Agents (page.md 14.1 and 21.2's A1 row): `agents` and `agents/{id}`, R12's row and what
//! it gives, with what the agent's last close found as R19's part (rule 1). The other
//! additions of 21.2's table (the user's stops and closes, what waits, the output file's size)
//! have no module read yet and are left out.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use serde_json::json;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Refusal, blocking};
use super::projects::{Params, limit};
use super::wire::{self, id};
use crate::agents::AgentAt;
use crate::ids::{AgentId, IntentId, ProjectId};
use crate::views;

/// How many live agents a page holds: all of them (page.md 14.1: 200 at most).
pub const LIVE_PER_PAGE: u32 = 200;
/// How many closed agents a page holds.
pub const CLOSED_PER_PAGE: u32 = 50;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/agents", get(list)).route("/api/agents/{id}", get(one))
}

/// `GET /api/agents?project=&intent=&state=live|closed&after=&limit=` (R12): a page of a
/// project's agents, or an intent's, the live ones or the closed ones (they page apart, page.md
/// 14.1: live 200 a page, closed 50), in the order they were made. A position is of its list
/// (`state`) and its place (the project, the intent), and holds the last row's whole key.
async fn list(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer {
    let project = id(q.get("project").ok_or_else(|| Refusal::invalid("http.no_project", "name the project: `project=`"))?, ProjectId::parse, "project id")?;
    let intent = q.get("intent").map(|i| id(i, IntentId::parse, "intent id")).transpose()?;
    let (closed, most) = match q.get("state").map(String::as_str) {
        Some("live") => (false, LIVE_PER_PAGE),
        Some("closed") => (true, CLOSED_PER_PAGE),
        _ => return Err(Refusal::invalid("http.bad_state", "name the list: `state=live` or `state=closed`")),
    };
    let list_name = if closed { "agents:closed" } else { "agents:live" };
    let place = match &intent {
        Some(i) => format!("{project}/{i}"),
        None => project.to_string(),
    };
    let after = q
        .get("after")
        .map(|a| {
            let [created_at, aid] = wire::parts(a, list_name, &place)?;
            Ok::<_, Refusal>(AgentAt { created_at: wire::text(&created_at)?.to_string(), id: wire::key_id(&aid, AgentId::parse)? })
        })
        .transpose()?;
    let limit = limit(&q, most)?;
    blocking(move || {
        let b = e.parts.b;
        let page = b.read(|v| views::agents(b, v, &called.caller, &project, intent.as_ref(), closed, after.as_ref(), limit))?;
        let next = page.next.map(|k| wire::position(list_name, &place, json!([k.created_at, k.id.as_str()])));
        Ok(axum::Json(wire::page(page.items.iter().map(wire::agent_parts).collect(), next)))
    })
    .await
}

/// `GET /api/agents/{id}` (R12; R19's part).
async fn one(State(e): State<Arc<Entry>>, called: Called, Path(agent): Path<String>) -> Answer {
    let agent = id(&agent, AgentId::parse, "agent id")?;
    blocking(move || {
        let b = e.parts.b;
        let a = b.read(|v| views::agent(b, v, &called.caller, &agent))?;
        Ok(axum::Json(json!({"agent": wire::agent_parts(&a)})))
    })
    .await
}
