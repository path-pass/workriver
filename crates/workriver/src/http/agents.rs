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
use super::projects::Params;
use super::wire::{self, id};
use crate::ids::{AgentId, IntentId, ProjectId};
use crate::views;

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/agents", get(list)).route("/api/agents/{id}", get(one))
}

/// `GET /api/agents?project=&intent=&state=live|closed` (R12): a project's agents, or an
/// intent's, the live ones or the closed ones (read apart, page.md 14.1), whole, in the order
/// they were made.
async fn list(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer {
    let project = id(q.get("project").ok_or_else(|| Refusal::invalid("http.no_project", "name the project: `project=`"))?, ProjectId::parse, "project id")?;
    let intent = q.get("intent").map(|i| id(i, IntentId::parse, "intent id")).transpose()?;
    let closed = match q.get("state").map(String::as_str) {
        Some("live") => false,
        Some("closed") => true,
        _ => return Err(Refusal::invalid("http.bad_state", "name the list: `state=live` or `state=closed`")),
    };
    blocking(move || {
        let b = e.parts.b;
        let all = b.read(|v| views::agents(b, v, &called.caller, &project, intent.as_ref(), closed))?;
        Ok(axum::Json(json!({"items": all.iter().map(wire::agent_parts).collect::<Vec<_>>()})))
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
