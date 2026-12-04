//! Agents (page.md 14.1 and 21.2's A1 row): `agents` and `agents/{id}`, R12's row and what
//! it gives. The additions of 21.2's table (the user's stops and closes, what waits, the
//! leftovers, the output file's size) have no module read yet and are left out.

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
use crate::agents;
use crate::ids::{AgentId, IntentId, ProjectId};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/agents", get(list)).route("/api/agents/{id}", get(one))
}

/// `GET /api/agents?project=&intent=` (R12): a page of a project's agents, or an intent's,
/// in the order they were made. `next` is given only when a row follows, read in the same
/// view (rule 4).
async fn list(State(e): State<Arc<Entry>>, called: Called, Query(q): Params) -> Answer {
    let project = id(q.get("project").ok_or_else(|| Refusal::invalid("http.no_project", "name the project: `project=`"))?, ProjectId::parse, "project id")?;
    let intent = q.get("intent").map(|i| id(i, IntentId::parse, "intent id")).transpose()?;
    let after = q.get("after").map(|a| wire::parts(a).and_then(|p| match p.as_slice() {
        [a] => id(wire::text(a)?, AgentId::parse, "agent id"),
        _ => Err(Refusal::invalid("http.bad_position", "not a position this service gave")),
    })).transpose()?;
    let limit = limit(&q, agents::MOST_PER_PAGE)?;
    blocking(move || {
        let b = e.parts.b;
        let (rows, more) = b.read(|v| {
            let rows = agents::list_agents(b, v, &called.caller, &project, intent.as_ref(), after.as_ref(), limit)?;
            let more = match rows.last() {
                Some(last) if rows.len() == limit as usize => !agents::list_agents(b, v, &called.caller, &project, intent.as_ref(), Some(&last.id), 1)?.is_empty(),
                _ => false,
            };
            Ok::<_, Refusal>((rows, more))
        })?;
        let next = if more { rows.last().map(|a| wire::position(json!([a.id.as_str()]))) } else { None };
        Ok(axum::Json(wire::page(rows.iter().map(wire::agent).collect(), next)))
    })
    .await
}

/// `GET /api/agents/{id}` (R12).
async fn one(State(e): State<Arc<Entry>>, called: Called, Path(agent): Path<String>) -> Answer {
    let agent = id(&agent, AgentId::parse, "agent id")?;
    blocking(move || {
        let b = e.parts.b;
        let a = b.read(|v| agents::show_agent(b, v, &called.caller, &agent))?;
        Ok(axum::Json(json!({"agent": wire::agent(&a)})))
    })
    .await
}
