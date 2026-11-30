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
//! authorized. It reports what each commit changed ([`Commit`]); sending that to anyone is
//! not its business.
//!
//! The layers above use SQLite through [`rusqlite`], re-exported here, so that all use the
//! same one.

mod apply;
mod check;
mod error;
mod guard;
mod local;
mod read;
mod registry;
mod shape;
mod store;
mod stream;
mod whole;
mod write;

pub use rusqlite;

pub use apply::Applied;
pub use error::{ChangeFault, ConflictKind, EnvelopeFault, Error, Result, SchemaFault};
pub use local::{Commit, Mark, Packet, Progress};
pub use read::ReadHandle;
pub use registry::{Schema, Streams, Table, Version};
pub use store::Store;
pub use stream::{MachineId, Stream};
pub use whole::{Replace, Whole};
pub use write::WriteTx;
