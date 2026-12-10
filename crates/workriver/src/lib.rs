//! The next model (docs/design/next): its modules at their final paths, built one slice at
//! a time. The binary in `main.rs` is the present system; it neither uses nor is used by
//! this library, and is replaced by it in the last slice.
//!
//! Each module that owns tables has the shape of code.md 4.3: `mod.rs` (its outward
//! functions and rules, generic over the backend) and `store.rs` (its storage port, its
//! witness and its change notice). The port's SQLite implementation is in `store/`, the one
//! module that holds SQL (services.md U6).
//!
//! code.md 4.3's module `cli` cannot take its path while the old binary's `src/cli/` is
//! there: the slice that builds it removes the old folder first, or builds it elsewhere
//! until the last slice.
//!
//! What the two lints hold: the compiler refuses a `#[must_use]` value that is forgotten (a
//! unit's `Done`: the sweeps to start after the commit), and a value bound to a name and
//! never used. Whom to give a delivery to is no value: the row's write raises it on the unit,
//! and the store hands it on after the commit (`agents::tell_on_commits`).
#![deny(unused_must_use, unused_variables)]

pub mod access;
pub mod agents;
pub mod delivery;
#[cfg(feature = "dev")]
pub mod dev;
pub mod files;
pub mod http;
pub mod ids;
pub mod inputs;
pub mod merges;
pub mod metrics;
pub mod node;
pub mod projects;
pub mod store;
pub mod views;
pub mod work;
