//! The next model (docs/design/next): its modules at their final paths, built one slice at
//! a time. The product's entries (`main.rs`) and code.md 4.3's module `cli` are not built
//! yet; the development build's executable is `src/bin/workriver-next.rs`.
//!
//! Each module that owns tables has the shape of code.md 4.3: `mod.rs` (its outward
//! functions and rules, generic over the backend) and `store.rs` (its storage port, its
//! witness and its change notice). The port's SQLite implementation is in `store/`, the one
//! module that holds SQL (services.md U6).
//!
//! What the two lints hold: the compiler refuses a `#[must_use]` value that is forgotten (a
//! unit's `Done`: the sweeps to start after the commit), and a value bound to a name and
//! never used. Whom to give a delivery to is no value: the row's write raises it on the unit,
//! and the store hands it on after the commit (`agents::tell_on_commits`).
#![deny(unused_must_use, unused_variables)]

#[cfg(test)]
#[path = "../tests/alone/mod.rs"]
mod alone;

pub mod access;
pub mod agents;
pub mod delivery;
#[cfg(feature = "dev")]
pub mod dev;
pub mod files;
pub mod http;
pub mod ids;
pub mod inputs;
pub mod link;
pub mod machine;
pub mod merges;
pub mod metrics;
pub mod node;
pub mod projects;
pub mod settings;
pub mod store;
pub mod views;
pub mod work;
