//! The store of the next model, the store package of services.md U6 (a module tree of the
//! binary, not a crate of its own): the main database and the agents' [output] beside it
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
pub mod output;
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
mod versions;

#[cfg(feature = "stand-in")]
pub use rusqlite;

#[cfg(feature = "stand-in")]
#[derive(serde::Serialize)]
pub struct FlushSettings {
    journal_mode: String,
    synchronous: i64,
    fullfsync: i64,
    checkpoint_fullfsync: i64,
}

#[cfg(feature = "stand-in")]
pub static OBSERVE_FLUSH: std::sync::OnceLock<fn(&std::path::Path, &FlushSettings)> = std::sync::OnceLock::new();

/// The time a row is written at, as every adapter writes it in SQL: the one clock on SQLite's
/// side, which [`clock`] answers in the development build.
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

/// A row of `table` with `what`, which its owner's adapter never writes: a fault, never a
/// value.
fn broken(table: &str, what: &str) -> Fault {
    Fault::new(FaultKind::Broken, format!("a {table} row with {what} that its owner does not write"))
}

/// A write of one row of `table`: it changed that one.
fn one(changed: usize, table: &str) -> std::result::Result<(), Fault> {
    match changed {
        1 => Ok(()),
        n => Err(Fault::new(FaultKind::Broken, format!("a write of one {table} row changed {n}"))),
    }
}

/// An id of a `table` row, read back: one not in its canonical spelling is a broken row.
fn id<T, E>(table: &str, s: &str, parse: impl Fn(&str) -> std::result::Result<T, E>) -> std::result::Result<T, Fault> {
    parse(s).map_err(|_| broken(table, "an id not in its canonical spelling"))
}

/// A list as SQLite's `json_each` reads it: a JSON array of the items' text.
fn json<T: std::fmt::Display>(items: &[T]) -> String {
    serde_json::Value::from(items.iter().map(|i| i.to_string()).collect::<Vec<_>>()).to_string()
}

pub use error::{Error, Result, SchemaFault, fault};
pub use read::{READERS, ReadHandle};
pub use registry::{Schema, Step, Table};
/// A version's step is given the write connection, so a [`Schema`] with steps of its own is
/// the store's (its [`schema()`]), and the tests' under `stand-in`: elsewhere `Version` cannot
/// be named, and no step outside the store reaches a connection.
#[cfg(feature = "stand-in")]
pub use registry::Version;
#[cfg(not(feature = "stand-in"))]
use registry::Version;
pub use schema::schema;
pub use sqlite::{Raised, Sqlite, Unit, View};
pub use versions::{Found, versions};
#[cfg(test)]
pub(crate) use versions::{execute, versions_by};

use workriver_unit::{Fault, FaultKind};
