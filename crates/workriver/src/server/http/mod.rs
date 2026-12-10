// The service's HTTP side: the two route tables (this machine's listener, and the allow-list
// of a followed machine's), the guard every request passes, the session routes, errors and
// the page's files. Transport only: who may do what is each handler's own check.
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{Method, StatusCode, Uri, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::json;
use workriver_core as core;
use workriver_core::ports::DataError;

use crate::server::access::auth;
use crate::server::views::{events, intent_history, messages_get, metrics, metrics_history, stall_get, state, status, unit_code, workspace};
use crate::server::access::*;
use crate::server::app::*;

mod assets;
mod drain;
mod error;
mod guard;
mod page_load;
mod session;

use assets::*;
use drain::*;
pub(super) use error::*;
pub(super) use guard::*;
use session::*;
use crate::server::machines::*;
use crate::server::files::*;
use crate::server::planning::*;
use crate::server::work::*;
use crate::server::commands::*;
use crate::server::conversations::*;
use crate::server::hosted;

/// Every route, on this machine's listener. Nothing answers a caller that is nobody: what
/// acts as the user or changes where workriver reaches asks for the user in its handler
/// (`App::user`); recording and reading ask who the caller is (`App::who`, `App::view`: the
/// user, or the agent at the place the calling process runs at, which on a blind task sees
/// only its own). Only `status` and the session routes answer anyone local; `here` answers
/// any local process.
pub(super) fn router(app: Shared, via: Via) -> Router {
    Router::new()
        .route("/api/session", get(session).post(session_start))
        .route("/api/session/code", post(session_code))
        .route("/api/machines", get(machines).post(machine_set))
        .route("/api/metrics", get(metrics))
        .route("/api/metrics/history", get(metrics_history))
        .route("/api/metrics/thresholds", post(metrics_thresholds))
        .route("/api/settings/stall", get(stall_get).post(stall_set))
        .route("/api/settings/start", get(start_get).post(start_set))
        .route("/api/settings/attachments", get(rule_get).post(rule_set))
        .route("/api/settings/attachments/run", post(rule_run))
        .route("/api/workspace", get(workspace))
        .route("/api/messages", get(messages_get))
        .route("/api/unit/{id}/code", get(unit_code))
        .route("/api/intent/{id}/history", get(intent_history))
        .route("/api/state", get(state))
        .route("/api/task", get(task_show))
        .route("/api/status", get(status))
        .route("/api/events", get(events))
        .route("/api/append", post(append))
        .route("/api/decide", post(decide))
        .route("/api/task/drop", post(drop_task))
        .route("/api/template", get(template_show).post(template_save))
        .route("/api/template/remove", post(template_remove))
        .route("/api/gate", post(gate))
        .route("/api/chore-done", post(chore_done))
        .route("/api/backlog/merge", post(merge))
        .route("/api/focus", post(focus))
        .route("/api/agent/screen", get(crate::server::terminals::agent_screen))
        .route("/api/agent/keys", post(crate::server::terminals::agent_keys))
        .route("/api/agent/view", get(crate::server::terminals::agent_view))
        .route("/api/intent/start", post(start_intent))
        .route("/api/workspaces", post(workspace_set))
        .route("/api/run/prepare", post(run_prepare))
        .route("/api/run", post(run_command))
        .route("/api/run/{id}", get(run_read))
        .route("/api/run/{id}/focus", post(run_focus))
        .route("/api/run/{id}/review", post(run_review))
        .route("/api/here", post(here))
        .route("/api/hosted", get(hosted::list))
        .route("/api/hosted/start", post(hosted::start))
        .route("/api/hosted/processes", get(hosted::processes))
        .route("/api/hosted/processes/close", post(hosted::processes_close))
        .route("/api/hosted/{id}", get(hosted::show))
        .route("/api/hosted/{id}/prompt", post(hosted::prompt))
        .route("/api/hosted/{id}/read", get(hosted::read))
        .route("/api/hosted/{id}/status", get(hosted::status))
        .route("/api/hosted/{id}/cancel", post(hosted::cancel))
        .route("/api/hosted/{id}/answer", post(hosted::answer))
        .route("/api/hosted/{id}/close", post(hosted::close))
        .route("/api/settings/hosted", get(hosted::switch_get).post(hosted::switch_set))
        .route("/api/ask", post(ask_why))
        .route("/api/message", post(message))
        .route("/api/messages/rate", post(message_rate))
        .route("/api/message/{id}", get(message_show))
        .route("/api/messages/read", post(messages_read))
        .route("/api/discuss", post(discuss))
        .route("/api/discuss/read", post(discussion_read))
        .route("/api/attachments", post(attach).layer(DefaultBodyLimit::max(crate::common::wire::MAX_ATTACHMENT)))
        .route("/api/attachments/inbox", post(inbox))
        .route("/api/attachments/{id}", get(attachment))
        .route_layer(middleware::from_fn(timing))
        // The page timing is itself the log line for this report.
        .route("/api/perf/page-load", post(page_load::record).layer(DefaultBodyLimit::max(8192)))
        .fallback(ui)
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .layer(Extension(via))
        .layer(middleware::from_fn(drain))
        .with_state(app)
}

/// One line of the timing log per request: its route (the template, never the path or the
/// query), status, time, size and what kind of caller; nothing that names anyone.
async fn timing(req: Request, next: Next) -> Response {
    let started = std::time::Instant::now();
    let route = req.extensions().get::<axum::extract::MatchedPath>().map(|p| p.as_str().to_string()).unwrap_or_default();
    let method = req.method().to_string();
    let who = req.extensions().get::<Caller>().map_or("none", |c| match (&c.machine, &c.chain, c.session) {
        (Some(_), ..) => "machine",
        (None, _, true) => "page",
        (None, Some(_), _) => "cli",
        _ => "none",
    });
    let res = next.run(req).await;
    let ms = started.elapsed().as_millis() as u64;
    let bytes = axum::body::HttpBody::size_hint(res.body()).exact().unwrap_or(0);
    tracing::info!(target: "perf", kind = "http", method, route, status = res.status().as_u16(), ms, bytes, who, slow = ms >= crate::common::config::defaults::SLOW_MS);
    res
}

/// The routes of a followed machine's listener: only what an agent's CLI over there needs.
/// An allow-list: who it is, recording as that agent, asking, attachments, reading the
/// board, an intent's history and one message whole (a manager may run there), and a command's review from the agent started for it there. Nothing here is ever done as the user (no session, no token), and what the user
/// alone does (decisions, gates, machines, projects, focus) is not routed at all.
pub(super) fn machine_router(app: Shared, via: Via) -> Router {
    Router::new()
        .route("/api/here", post(here))
        .route("/api/append", post(append))
        .route("/api/ask", post(ask_why))
        .route("/api/attachments", post(attach).layer(DefaultBodyLimit::max(crate::common::wire::MAX_ATTACHMENT)))
        .route("/api/attachments/inbox", post(inbox))
        .route("/api/attachments/{id}", get(attachment))
        .route("/api/workspace", get(workspace))
        .route("/api/state", get(state))
        .route("/api/task", get(task_show))
        .route("/api/intent/{id}/history", get(intent_history))
        .route("/api/message/{id}", get(message_show))
        .route("/api/status", get(status))
        // Its own load only (the handlers keep a machine's caller to that machine).
        .route("/api/metrics", get(metrics))
        .route("/api/metrics/history", get(metrics_history))
        .route("/api/run/{id}/review", post(run_review))
        .route_layer(middleware::from_fn(timing))
        .fallback(|| async { (StatusCode::FORBIDDEN, "not available to another machine: its agents record their own work, ask, attach and read the board; everything else is done on the machine workriver runs on") })
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .layer(Extension(via))
        .layer(middleware::from_fn(drain))
        .with_state(app)
}
