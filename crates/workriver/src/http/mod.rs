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

use axum::Router;
use axum::middleware::from_fn_with_state;

use crate::agents::sidecars::Attach;
use crate::node::Parts;

/// What the routes need: the modules `node` put together, the runtime the sidecars attach
/// to, and what the entry holds itself: the one-time codes and the change stream's
/// subscribers.
pub struct Entry {
    pub parts: Parts,
    pub runtime: Arc<dyn Attach>,
    pub codes: session::Codes,
    pub changes: Arc<changes::Changes>,
}

impl Entry {
    /// The entry over what `node` put together, made once per daemon; the change stream is
    /// fed by the owners' `watch` from here on.
    pub fn new(parts: Parts, runtime: Arc<dyn Attach>) -> Entry {
        let changes = Arc::new(changes::Changes::default());
        changes.connect(&parts);
        Entry { parts, runtime, codes: session::Codes::default(), changes }
    }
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
