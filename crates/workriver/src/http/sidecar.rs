//! The machine serves agent requests alongside `GET /api/sidecar`. The data service
//! checks the caller over HTTP, then authenticates each forwarded frame.
//! The combined development daemon still uses the same route on the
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
use crate::store::Sqlite;
use workriver_unit::Backend;

use super::Entry;
use crate::access::{self, Caller, Connection};
use crate::agents::{Event, sidecars::{Attach, Authenticate}};
use crate::machine::Machine;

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

pub(crate) fn bearer(headers: &HeaderMap) -> Option<access::Secret> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let token = values.next()?.to_str().ok()?.strip_prefix("Bearer ")?;
    if values.next().is_some() { return None }
    access::Secret::read(token.trim().to_owned())
}

async fn sidecar(State(e): State<Arc<Entry>>, axum::Extension(runtime): axum::Extension<Arc<dyn Attach>>, headers: HeaderMap, upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>) -> Response {
    let Some(token) = bearer(&headers) else {
        return refused("no bearer token");
    };
    let credential = match access::authenticate(e.parts.b, token.expose()) {
        Ok(c) => c,
        Err(err) => return not_read(&err),
    };
    let caller: Caller<'static, Sqlite> = Caller::new(credential, Connection { on_hello: true }, e.parts.facts);
    match e.parts.b.read(|view| caller.principal(view).map(|p| p.sidecar().is_some())) {
        Ok(true) => {}
        Ok(false) => return refused("not a sidecar's token"),
        Err(err) => return not_read(&err),
    }
    let upgrade = match upgrade {
        Ok(u) => u,
        Err(r) => return r.into_response(),
    };
    let bound = runtime.bounds().frame;
    upgrade.max_message_size(bound).max_frame_size(bound).on_upgrade(move |socket| async move {
        let agents = e.parts.agents;
        let authenticate: Authenticate = Box::new(move |conn, frame| agents.frame(&caller, conn, frame).map(|(_, event)| event).map_err(|err| err.to_string()));
        runtime.attach(socket, authenticate).await;
    })
}

pub(crate) fn machine(m: Arc<Machine>) -> Router {
    Router::new().route("/api/sidecar", get(forward)).with_state(m.clone()).merge(super::agent::agent(m))
}

async fn forward(State(m): State<Arc<Machine>>, headers: HeaderMap, upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>) -> Response {
    let mut link = m.link.subscribe();
    if link.borrow_and_update().is_none() { return StatusCode::SERVICE_UNAVAILABLE.into_response() }
    let Some(token) = bearer(&headers) else { return refused("no bearer token") };
    let upgrade = match upgrade {
        Ok(u) => u,
        Err(r) => return r.into_response(),
    };
    let reserved = m.sidecars.reserve();
    let conn = reserved.conn;
    #[cfg(feature = "stand-in")]
    if let Some(tap) = m.checking.get().cloned() {
        tokio::task::spawn_blocking(move || tap(None)).await.unwrap();
    }
    let status = crate::link::client::check(&m.socket, &m.id, conn.0, &token).await;
    #[cfg(feature = "stand-in")]
    if let Some(tap) = m.checking.get() { tap(Some(status.as_u16())); }
    if link.has_changed().unwrap_or(true) { return StatusCode::SERVICE_UNAVAILABLE.into_response() }
    if status != StatusCode::OK { return status.into_response() }
    let bound = m.sidecars.bounds().frame;
    upgrade.max_message_size(bound).max_frame_size(bound).on_upgrade(move |socket| async move {
        let sidecars = m.sidecars;
        let forward: Authenticate = Box::new(move |conn, frame| {
            sidecars.ending(&token, &frame);
            Ok(Event::Frame { conn, frame })
        });
        tokio::select! {
            biased;
            _ = link.changed() => {}
            _ = m.sidecars.connection(reserved, socket, forward) => {}
        }
    })
}
