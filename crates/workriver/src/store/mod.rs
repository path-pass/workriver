//! The store of the next model, the store package of services.md U6 (a module tree of the
//! binary, not a crate of its own): the one SQLite database of the daemon
//! (docs/design/next/data.md), and the SQLite backend of the owners' storage ports over it
//! (docs/design/next/code.md section 4.5).
//!
//! What it owns: the database file and its one write connection; its own table `meta`
//! (the schema version); running the migrations and refusing a database whose real tables
//! are not the registered ones; the note of the tables each write changed.
//!
//! What it holds of the owners: their SQL, and nothing of their rules. Each owner's adapter
//! here, named for it ([`chat`], [`access`], ...), creates the owner's tables in the steps of
//! a [`Schema`] and registers their shapes; [`schema()`] assembles the daemon's schema from
//! them, and the store checks those shapes when it opens. [`machine`] is the machine
//! service's own file, `machine.sqlite`. It knows no permissions, nor who may write what
//! record: the owners' rules decide that, and their witnesses hold their ports to them.
//!
//! [`Sqlite`] is the backend: it implements workriver-unit's `Backend` with its [`Unit`] (a
//! connection inside the write transaction) and its [`View`] (a connection inside a write's
//! or a reader's transaction); it maps an [`Error`] to a port's `Fault`. Every commit
//! reaches its [`Sqlite::on_commit`] hook with the names of the tables it changed and what its
//! unit raised ([`Unit::raise`]).
//!
//! The connection is the store's: [`Unit`], [`View`] and [`ReadHandle`] hand it out only
//! here, so no statement outside the store compiles (services.md U6). The tests reach behind
//! the store through the same door as the tests' runtime, the feature `stand-in`: the
//! connection, and [`rusqlite`], re-exported for them so that they use the store's one.
//!
//! Each owner's port for this backend is a module of its own here, named for its owner
//! ([`chat`], [`access`], ...): code.md 4.1 rule 2, every port's SQLite implementation,
//! chat's included, is in the store.

pub mod access;
pub mod agents;
pub mod chat;
#[cfg(feature = "dev")]
pub mod clock;
pub mod delivery;
pub mod files;
pub mod inputs;
pub mod machine;
pub mod merges;
pub mod projects;
#[cfg(feature = "dev")]
pub mod seed;
pub mod work;

mod database;
mod error;
mod guard;
mod local;
mod read;
mod registry;
mod schema;
mod shape;
mod sqlite;

#[cfg(feature = "stand-in")]
pub use rusqlite;

/// The time a row is written at, as every adapter writes it in SQL: the one clock on SQLite's
/// side, which [`clock`] answers in the development build.
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

pub use error::{Error, Result, SchemaFault, fault};
pub use read::ReadHandle;
pub use registry::{Part, Schema, Step, Table, Version};
pub use schema::schema;
pub use sqlite::{Raised, Sqlite, Unit, View};
