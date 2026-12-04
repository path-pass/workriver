//! The store of the next model: one SQLite database per machine, whose synced rows travel
//! between machines as packets of streams (docs/design/next/data.md), and the SQLite backend
//! of the owners' storage ports over it (docs/design/next/code.md section 4.5).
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
//!
//! [`Sqlite`] is the backend: it implements workriver-unit's `Backend` with its [`Unit`]
//! (a [`WriteTx`] and the side it was opened for) and its [`View`] (a connection inside a
//! write's, a reader's or an apply's transaction); it maps a side to a stream and an
//! [`Error`] to a port's `Fault`. The owners' adapters implement their ports for it; `sync`
//! reaches the stream API through it, so every commit, a local write's or an apply's, reaches
//! its [`Sqlite::on_commit`] hook with the tables it changed and where their changed rows are
//! (the columns each table registers as its rows' place, [`Places`]). Nothing above the
//! adapters sees a [`Commit`].
//!
//! The adapters use SQLite through [`rusqlite`], re-exported here, so that all use the same
//! one.

mod apply;
mod check;
mod error;
mod guard;
mod local;
mod places;
mod read;
mod registry;
mod shape;
mod sqlite;
mod store;
mod stream;
mod whole;
mod write;

pub use rusqlite;

pub use apply::Applied;
pub use error::{ChangeFault, ConflictKind, EnvelopeFault, Error, Result, SchemaFault, fault};
pub use local::{Commit, Mark, Packet, Progress};
pub use places::{Changed, Inserts, Lookup, MOST_ROWS, Places, Rows, Shown};
pub use read::ReadHandle;
pub use registry::{Part, Schema, Step, Streams, Table, Version};
pub use sqlite::{Sqlite, Unit, View};
pub use store::Store;
pub use stream::{MachineId, Stream};
pub use whole::{Replace, Whole};
pub use write::WriteTx;
