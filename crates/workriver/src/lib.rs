//! The next model (docs/design/next): its modules at their final paths, built one slice at
//! a time. The binary in `main.rs` is the present system; it neither uses nor is used by
//! this library, and is replaced by it in the last slice.
//!
//! Each module that owns tables has the shape of code.md 4.3: `mod.rs` (its outward
//! functions and rules, generic over the backend), `store.rs` (its storage port and change
//! notice) and `sqlite.rs` (the port for the SQLite backend, the only file of the module
//! that names the store).
//!
//! code.md 4.3's module `cli` cannot take its path while the old binary's `src/cli/` is
//! there: the slice that builds it removes the old folder first, or builds it elsewhere
//! until the last slice.
//!
//! A value marked `#[must_use]` is never dropped unseen here: a post's delivery row to write,
//! a unit's `more` to tell (delivery.md 1). Nor bound to a name and left there: that is how a
//! returned `(T, More)` would lose its `more` without the first lint seeing it.
#![deny(unused_must_use, unused_variables)]

pub mod access;
pub mod agents;
pub mod delivery;
#[cfg(feature = "dev")]
pub mod dev;
pub mod files;
pub mod http;
pub mod ids;
pub mod merges;
pub mod metrics;
pub mod node;
pub mod projects;
pub mod views;
pub mod work;
