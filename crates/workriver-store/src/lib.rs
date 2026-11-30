//! The store of the next model: one SQLite database per machine, whose synced rows travel
//! between machines as packets of streams (docs/design/next/data.md, on the design branch).
//!
//! What it owns: the database file and its one write connection; its own local tables
//! `meta` (the machine id and the schema version), `packet` and `stream_progress`; the
//! session that captures each write transaction; the check every change passes, at a local
//! write and at an apply; increments, whole contents and their apply; trimming of packets;
//! running the migrations and refusing a database whose real schema breaks the rules.
//!
//! What it does not own: any domain table. The domains create their tables in the steps of
//! a [`Schema`] and register their shapes with it; the store checks and syncs from that
//! registry and holds no business rule. Nor does it know peers, connections, the page
//! machine or its number, permissions, or who may write what record: the callers decide
//! those and tell the store the stream, the peers' progress, or that a replacement is
//! authorized.

mod apply;
mod check;
mod error;
mod guard;
mod local;
mod migrate;
mod registry;
mod shape;
mod store;
mod stream;
mod whole;
mod write;

pub use apply::Applied;
pub use error::{ChangeFault, Error, Result, SchemaFault};
pub use local::{Mark, Packet, Progress};
pub use registry::{ID, Schema, Table, Version};
pub use store::Store;
pub use stream::{HUB, Stream};
pub use whole::{Replace, Whole};
pub use write::WriteTx;
