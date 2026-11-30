//! Every refusal says which rule refused.

use std::fmt;

use crate::stream::Stream;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("sqlite: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("the writer's lock file: {0}")]
    Lock(#[from] std::io::Error),
    /// data.md 4.1: one write connection per database.
    #[error("another write connection holds this database")]
    WriterHeld,
    #[error("this database belongs to machine {stored}, not {given}")]
    WrongMachine { stored: String, given: String },
    #[error("{0:?} is not a machine id in its canonical spelling (a lower-case UUID)")]
    BadMachineId(String),
    /// The registry given to the store breaks a rule by itself (a program error).
    #[error("the registry: {0}")]
    Registry(String),
    #[error("the database is at schema {stored}; this program knows schemas up to {known}")]
    SchemaTooNew { stored: i64, known: i64 },
    /// data.md 4.8 and 5.2 item 1: the real table breaks its registered shape or a rule.
    #[error("table {table}: {fault}")]
    Schema { table: String, fault: SchemaFault },
    /// data.md 5.2 items 2-6: a change in a changeset breaks a rule.
    #[error("a change of {table}: {fault}")]
    Change { table: String, fault: ChangeFault },
    /// A machine writes its own machine stream and the project stream, no other.
    #[error("this machine does not write stream {0}")]
    NotOwnStream(Stream),
    /// A machine never takes its own machine stream from outside.
    #[error("a machine does not take its own stream {0} from outside")]
    OwnStream(Stream),
    /// data.md 5.3 item 1: sync requires equal schema versions.
    #[error("received schema {got}, schema {here} here")]
    SchemaMismatch { got: i64, here: i64 },
    /// data.md 5.5: this copy waits for a whole content that began at its writer.
    #[error("this copy of {0} is not based on the present schema")]
    NotBased(Stream),
    #[error("{stream}: seq {got} does not follow {have}")]
    Gap { stream: Stream, have: i64, got: i64 },
    /// The same seq with another id, or a packet that does not continue the chain here.
    #[error("{stream}: seq {seq} differs from the history here")]
    Diverged { stream: Stream, seq: i64 },
    /// data.md 5.3 item 4, 5.4: any conflict aborts; nothing is overwritten.
    #[error("{stream}: conflict at apply ({kind})")]
    Conflict { stream: Stream, kind: String },
    /// data.md 5.4: a whole content below the receiver's progress.
    #[error("{stream}: whole content at {got} is below the progress here, {have}")]
    Stale { stream: Stream, have: i64, got: i64 },
}

/// What is wrong with a real table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaFault {
    Missing,
    Columns { registered: Vec<String>, real: Vec<String> },
    Key { registered: Vec<String>, real: Vec<String> },
    NullableKey(String),
    /// A unique index over an expression.
    ExpressionKey(String),
    /// A unique index that is neither `id` alone nor contains the owner column.
    UnscopedUnique(String),
    /// The owner column of a unique index does not compare with BINARY.
    OwnerCollation(String),
    ForeignKey,
    Trigger(String),
}

impl fmt::Display for SchemaFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SchemaFault::Missing => write!(f, "registered but not in the database"),
            SchemaFault::Columns { registered, real } => write!(f, "columns {real:?}, registered {registered:?}"),
            SchemaFault::Key { registered, real } => write!(f, "key {real:?}, registered {registered:?}"),
            SchemaFault::NullableKey(c) => write!(f, "key column {c} may be NULL"),
            SchemaFault::ExpressionKey(i) => write!(f, "unique index {i} is over an expression"),
            SchemaFault::UnscopedUnique(i) => write!(f, "unique index {i} is neither the id alone nor contains the owner"),
            SchemaFault::OwnerCollation(i) => write!(f, "unique index {i} compares the owner with another collation than BINARY"),
            SchemaFault::ForeignKey => write!(f, "a foreign key from or to it"),
            SchemaFault::Trigger(t) => write!(f, "trigger {t}"),
        }
    }
}

/// What is wrong with a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeFault {
    /// The table is not registered as synced.
    NotSynced,
    /// Its column count or key places differ from the registered shape.
    Shape,
    /// An inserted row, or the row an update addresses, is not owned by the stream.
    NotOwned,
    OwnerChanged,
    KeyChanged,
    Delete,
    /// A whole content holds an update.
    NotInsert,
}

impl fmt::Display for ChangeFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ChangeFault::NotSynced => "the table is not synced",
            ChangeFault::Shape => "its shape differs from the registered one",
            ChangeFault::NotOwned => "the row is not owned by the stream",
            ChangeFault::OwnerChanged => "it changes the owner",
            ChangeFault::KeyChanged => "it changes the key",
            ChangeFault::Delete => "a delete",
            ChangeFault::NotInsert => "a whole content holds inserts only",
        })
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
