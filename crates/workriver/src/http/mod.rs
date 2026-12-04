//! `http` (code.md 4.3): the local listener's routes. A handler takes the parameters, calls
//! one module function and turns the result into an answer (page.md 21.2); what it calls
//! the modules on is what `node` put together ([`Entry`]).
//!
//! The table of routes is [`router`]: one line a file of routes, so that two slices add a
//! line each and never write the same function (page.md 21.3, the commit before the slices).

mod sidecar;

use std::sync::Arc;

use axum::Router;

use crate::agents::sidecars::Attach;
use crate::node::Parts;

/// What the routes need: the modules `node` put together, the runtime the sidecars attach
/// to, and what the entry holds itself.
pub struct Entry {
    pub parts: Parts,
    pub runtime: Arc<dyn Attach>,
}

impl Entry {
    /// The entry over what `node` put together, made once per daemon.
    pub fn new(parts: Parts, runtime: Arc<dyn Attach>) -> Entry {
        Entry { parts, runtime }
    }
}

/// The local listener's routes, one line a file of them.
pub fn router(entry: Arc<Entry>) -> Router {
    Router::new()
        .merge(sidecar::routes())
        .with_state(entry)
}
