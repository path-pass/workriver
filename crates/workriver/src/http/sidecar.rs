//! `GET /api/sidecar`, the sidecar's WebSocket, on the
//! local listener (sidecar.md 3.1, 14.1.1). Before the upgrade the bearer token goes through
//! `access`: an unknown or ended token, or one that is not a sidecar's, is refused (401) and
//! nothing is upgraded (permissions.md 7.1, the entry's half). A read that fails is not a
//! refusal: 503, which a sidecar takes for a connection that failed and tries again. After it the socket and the
//! caller go to the runtime's `attach`; every frame is authenticated by `Agents::frame`. The
//! handler holds nothing.

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use workriver_store::Sqlite;
use workriver_unit::Backend;

use super::Entry;
use crate::access::{self, Caller, Connection};
use crate::agents::sidecars::Authenticate;

/// The sidecar's route.
pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new().route("/api/sidecar", get(sidecar))
}

fn refused(why: &str) -> Response {
    tracing::info!(why, "a sidecar's connection is refused before the upgrade");
    (StatusCode::UNAUTHORIZED, why.to_string()).into_response()
}

/// The answer of a read that did not say who the caller is: 401 only for "not
/// authenticated"; a fault, or anything else, is not a refusal.
fn not_read(err: &access::Error) -> Response {
    match err {
        access::Error::NotAuthenticated(why) => refused(why),
        other => {
            tracing::warn!(error = %other, "a sidecar's connection cannot be authenticated now; it is not refused");
            (StatusCode::SERVICE_UNAVAILABLE, "the token cannot be read now").into_response()
        }
    }
}

async fn sidecar(State(e): State<Arc<Entry>>, headers: HeaderMap, upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>) -> Response {
    let Some(token) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")) else {
        return refused("no bearer token");
    };
    let credential = match access::authenticate(e.parts.b, token.trim()) {
        Ok(c) => c,
        Err(err) => return not_read(&err),
    };
    let caller: Caller<'static, Sqlite> = Caller::new(credential, Connection { on_hello: true, peer: None }, e.parts.facts);
    match e.parts.b.read(|view| caller.principal(view).map(|p| p.sidecar().is_some())) {
        Ok(true) => {}
        Ok(false) => return refused("not a sidecar's token"),
        Err(err) => return not_read(&err),
    }
    let upgrade = match upgrade {
        Ok(u) => u,
        Err(r) => return r.into_response(),
    };
    let bound = e.runtime.bounds().frame;
    upgrade.max_message_size(bound).max_frame_size(bound).on_upgrade(move |socket| async move {
        let agents = e.parts.agents;
        let authenticate: Authenticate = Box::new(move |conn, frame| agents.frame(&caller, conn, frame).map(|(_, event)| event).map_err(|err| err.to_string()));
        e.runtime.attach(socket, authenticate).await;
    })
}
