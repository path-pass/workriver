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
//! What the two lints hold: the compiler refuses a `#[must_use]` value that is forgotten (a
//! post's delivery row to write, a unit's `More` or `Done`: whom to tell `more` after the
//! commit, by the frozen delivery rules, tests/node/__fixtures__/delivery.md section 1), and a
//! value bound to a name and never used, which is how a returned `(T, More)` would lose its
//! `More` unseen by the first. `More` and `Done` cannot be read without being taken whole, so
//! a look into one is no use of it. What they do not hold: a value thrown away on purpose
//! (`let _ =`, a `_` or `_name` in a pattern, `.ok()`) compiles. Such a discard stays visible
//! in the source; the code writes one only for the sweeps of an arrival, which has none
//! (`Done::into_parts`), and the seed and the tests for what they do not tell.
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
