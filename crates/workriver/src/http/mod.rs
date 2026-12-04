//! `http` (code.md 4.3): the local listener's routes. A handler takes the parameters, calls
//! one module function and turns the result into an answer (page.md 21.2); what it calls
//! the modules on is what `node` put together ([`Entry`]).
//!
//! The table of routes is [`router`]: one line a file of routes, so that two slices add a
//! line each and never write the same function (page.md 21.3, the commit before the slices).
//! Every request passes [`answer::guard`] first.

pub mod answer;
mod agents;
mod changes;
mod chat;
mod intents;
mod projects;
pub mod session;
mod shell;
mod sidecar;
pub mod wire;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::middleware::from_fn_with_state;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use tokio::sync::{Semaphore, oneshot, watch};

use crate::agents::sidecars::Attach;
use crate::node::Parts;

/// What the routes need: the modules `node` put together, the runtime the sidecars attach
/// to, and what the entry holds itself: the one-time codes, the change stream's subscribers,
/// and this start's instance secret with the port it serves on (rule 2's proof).
pub struct Entry {
    pub parts: Parts,
    pub runtime: Arc<dyn Attach>,
    pub codes: session::Codes,
    pub changes: Arc<changes::Changes>,
    pub instance: String,
    pub port: u16,
}

impl Entry {
    /// The entry over what `node` put together, made once per daemon; the change stream is
    /// fed by the owners' `watch` from here on.
    pub fn new(parts: Parts, runtime: Arc<dyn Attach>, instance: String, port: u16) -> Entry {
        let changes = Arc::new(changes::Changes::default());
        changes.connect(&parts);
        Entry { parts, runtime, codes: session::Codes::default(), changes, instance, port }
    }
}

/// How long a request's head may take to arrive, and how long a connection waits idle for
/// its next request.
pub const HEAD_WITHIN: Duration = Duration::from_secs(10);
/// How many connections are served at once (the page's, the command lines', the sidecars'):
/// past it a connection waits in the system's backlog until one ends.
pub const MOST_CONNECTIONS: usize = 512;

/// Serves `listener` until `stop`: each connection under the budgets of the listener (its
/// heads within [`HEAD_WITHIN`], at most [`MOST_CONNECTIONS`] at once; [`answer::guard`] bounds
/// the bodies), then the connections are asked to end after the request they serve.
pub async fn serve(listener: tokio::net::TcpListener, entry: Arc<Entry>, stop: oneshot::Receiver<()>) {
    let app = router(entry);
    let admit = Arc::new(Semaphore::new(MOST_CONNECTIONS));
    let (closing, closed) = watch::channel(());
    tokio::pin!(stop);
    loop {
        let permit = tokio::select! {
            p = Arc::clone(&admit).acquire_owned() => p.expect("the admission is never closed"),
            _ = &mut stop => break,
        };
        let io = tokio::select! {
            a = listener.accept() => match a {
                Ok((io, _)) => io,
                Err(e) => {
                    tracing::warn!(error = %e, "a connection could not be accepted");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            },
            _ = &mut stop => break,
        };
        let service = TowerToHyperService::new(app.clone());
        let mut closed = closed.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let mut b = hyper::server::conn::http1::Builder::new();
            b.timer(TokioTimer::new()).header_read_timeout(HEAD_WITHIN);
            let conn = b.serve_connection(TokioIo::new(io), service).with_upgrades();
            tokio::pin!(conn);
            tokio::select! {
                _ = conn.as_mut() => {}
                _ = closed.changed() => {
                    conn.as_mut().graceful_shutdown();
                    let _ = conn.await;
                }
            }
        });
    }
    drop(closing);
}

/// The local listener's routes, one line a file of them.
pub fn router(entry: Arc<Entry>) -> Router {
    Router::new()
        .merge(sidecar::routes())
        .merge(session::routes())
        .merge(projects::routes())
        .merge(intents::routes())
        .merge(agents::routes())
        .merge(chat::routes())
        .merge(changes::routes())
        .merge(shell::routes())
        .layer(from_fn_with_state(Arc::clone(&entry), answer::guard))
        .with_state(entry)
}
