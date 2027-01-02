//! The sidecar of one agent's generation (docs/design/next/sidecar.md): one process per
//! generation and never a second (D1), which holds the harness on its pipes, keeps the
//! agent's output file and action record, takes from the daemon one thing at a time and acts
//! on it at once, and reports to the daemon over one WebSocket. It holds nothing that waits
//! (section 15).
//!
//! - [`protocol`]: the frames of version 1 and what each side does with what it does not
//!   know (3.2 to 3.4).
//! - [`file`]: `output.sqlite`, its writer and its read-only reader (4.1, 4.2, section 7).
//! - [`notice`]: the one decoding of a row: the notice it gives, whole, or none (4.3).
//! - [`core`]: the core, a function of one input (4.4): the record, the `take` and its
//!   situation, turns as spans, the notices in `seq` order of this generation.
//! - [`adapter`]: the interface a harness's adapter implements (section 10).
//! - [`host`]: the loop around the core, the process `workriver host` runs (2.3 to 2.8).
//! - [`dir`]: a directory that is this account's alone, the one check of it (2.1 to 2.3).
//! - `testing` (feature `testing`): the fake harness's adapter and a rig over the real core,
//!   for this crate's tests and the daemon's.
//!
//! It depends on no crate of workriver's and knows nothing of the main database.

pub mod adapter;
pub mod backoff;
pub mod core;
pub mod dir;
pub mod file;
pub mod host;
pub mod launch;
pub mod notice;
pub mod protocol;
pub mod process;
#[cfg(feature = "testing")]
pub mod testing;
#[cfg(test)]
#[path = "../../workriver/tests/alone/mod.rs"]
mod alone;
