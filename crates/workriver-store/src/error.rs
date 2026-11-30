//! Every refusal says which rule refused.

use std::fmt;

use rusqlite::ErrorCode;
use workriver_unit::{BadMachineId, Fault, FaultKind};

use crate::stream::Stream;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("sqlite: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("the database's path or lock file: {0}")]
    Io(#[from] std::io::Error),
    /// data.md 4.1: one write connection per database.
    #[error("another write connection holds this database")]
    WriterHeld,
    /// Readers and the writer need write-ahead logging to work side by side.
    #[error("the database could not be put in WAL mode (it is in {0:?})")]
    NotWal(String),
    #[error("this database belongs to machine {stored}, not {given}")]
    WrongMachine { stored: String, given: String },
    #[error("{0} is not a machine id in its canonical spelling (a lower-case UUID)")]
    BadMachineId(String),
    /// A value the store keeps in `meta` is not one it could have written.
    #[error("meta.{0} holds a value the store does not write")]
    BadMeta(&'static str),
    /// The registry given to the store breaks a rule by itself (a program error).
    #[error("the registry: {0}")]
    Registry(String),
    #[error("the database is at schema {stored}; this program knows schemas up to {known}")]
    SchemaTooNew { stored: i64, known: i64 },
    /// data.md 4.8 and 5.2 item 1: the real table breaks its registered shape or a rule.
    #[error("table {table}: {fault}")]
    Schema { table: String, fault: SchemaFault },
    /// A packet or whole content as a whole is not one the store takes.
    #[error("{0}")]
    Envelope(EnvelopeFault),
    /// data.md 5.2 items 2-6: a change in a changeset breaks a rule. An unknown table's name
    /// is shown bounded and escaped.
    #[error("a change of {table}: {fault}")]
    Change { table: String, fault: ChangeFault },
    /// The caller's code returned after its transaction ended.
    #[error("the transaction ended while the caller's code ran")]
    TransactionLost,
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
    #[error("{stream}: conflict at apply in {table} ({kind:?})")]
    Conflict { stream: Stream, table: String, kind: ConflictKind },
    /// SQLite reported success with a different row change count. `table` names the
    /// table or tables in the changeset.
    #[error("{stream}: unexpected number of row changes applying {table}")]
    NotApplied { stream: Stream, table: String },
    /// data.md 5.4: a whole content below the receiver's progress.
    #[error("{stream}: whole content at {got} is below the progress here, {have}")]
    Stale { stream: Stream, have: i64, got: i64 },
}

/// What is wrong with a real table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaFault {
    Missing,
    Columns { registered: Vec<String>, real: Vec<String> },
    /// A generated or hidden column, which the session extension does not carry.
    Hidden(String),
    Key { registered: Vec<String>, real: Vec<String> },
    /// A key column or the owner column may be NULL.
    Nullable(String),
    /// A unique index over an expression.
    ExpressionKey(String),
    /// A primary key or unique index that is neither `id` alone nor contains the owner column.
    UnscopedUnique(String),
    /// The owner, or the id of an index of the id alone, compares with another collation
    /// than BINARY.
    Collation(String),
    /// A conflict clause other than ABORT: SQLite would ignore or replace a row where the
    /// store must see a conflict.
    ConflictPolicy(String),
    ForeignKey,
    Trigger(String),
}

impl fmt::Display for SchemaFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SchemaFault::Missing => write!(f, "registered but not in the database by that exact name"),
            SchemaFault::Columns { registered, real } => write!(f, "columns {real:?}, registered {registered:?}"),
            SchemaFault::Hidden(c) => write!(f, "column {c} is generated or hidden"),
            SchemaFault::Key { registered, real } => write!(f, "key {real:?}, registered {registered:?}"),
            SchemaFault::Nullable(c) => write!(f, "column {c} may be NULL"),
            SchemaFault::ExpressionKey(i) => write!(f, "unique index {i} is over an expression"),
            SchemaFault::UnscopedUnique(i) => write!(f, "key {i} is neither the id alone nor contains the owner"),
            SchemaFault::Collation(i) => write!(f, "unique index {i} compares with another collation than BINARY"),
            SchemaFault::ConflictPolicy(p) => write!(f, "a conflict clause ON CONFLICT {p}"),
            SchemaFault::ForeignKey => write!(f, "a foreign key from or to it"),
            SchemaFault::Trigger(t) => write!(f, "trigger {t}"),
        }
    }
}

/// What is wrong with a packet or a whole content as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvelopeFault {
    /// A patchset: its updates carry no old values, so a stale one would overwrite.
    Patchset,
    /// An increment that changes nothing (empty, or a table header with no change).
    NoChange,
    /// A seq below 1, or an empty id or time.
    BadMark,
    /// Rows with no watermark.
    RowsWithoutMark,
    /// The next seq would not fit.
    SeqOutOfRange,
}

impl fmt::Display for EnvelopeFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            EnvelopeFault::Patchset => "a patchset; only full changesets are taken",
            EnvelopeFault::NoChange => "an increment that changes nothing",
            EnvelopeFault::BadMark => "a watermark needs a seq of at least 1, an id and a time",
            EnvelopeFault::RowsWithoutMark => "rows with no watermark",
            EnvelopeFault::SeqOutOfRange => "the seq is out of range",
        })
    }
}

/// What is wrong with a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeFault {
    /// The table is not registered as synced.
    NotSynced,
    /// The table may not be in this kind of stream.
    WrongStream,
    /// Its column count or key places differ from the registered shape.
    Shape,
    /// An insert without a value for every column, or an update of a column without its
    /// old value.
    MissingValue,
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
            ChangeFault::WrongStream => "the table is not in this kind of stream",
            ChangeFault::Shape => "its shape differs from the registered one",
            ChangeFault::MissingValue => "a value or an old value is missing",
            ChangeFault::NotOwned => "the row is not owned by the stream",
            ChangeFault::OwnerChanged => "it changes the owner",
            ChangeFault::KeyChanged => "it changes the key",
            ChangeFault::Delete => "a delete",
            ChangeFault::NotInsert => "a whole content holds inserts only",
        })
    }
}

/// The kind of conflict that aborted an apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictKind {
    /// An update's or delete's old values differ from the row here.
    Data,
    /// The row an update or delete addresses is not here.
    NotFound,
    /// An insert's key is taken.
    Conflict,
    /// Another constraint (a unique index, NOT NULL, CHECK).
    Constraint,
    ForeignKey,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl From<BadMachineId> for Error {
    fn from(e: BadMachineId) -> Error {
        Error::BadMachineId(label(e.given()))
    }
}

/// What a port reports of a store error (code.md 4.5 item 4): the kind, and the error's text.
impl From<Error> for Fault {
    fn from(e: Error) -> Fault {
        Fault::new(kind(&e), e.to_string())
    }
}

/// Maps an adapter's SQLite error to the same port fault as a store operation.
pub fn fault(error: rusqlite::Error) -> Fault {
    Fault::from(Error::from(error))
}

fn kind(e: &Error) -> FaultKind {
    use FaultKind::*;
    match e {
        Error::Sql(e) => sql_kind(e),
        Error::Io(e) if matches!(e.kind(), std::io::ErrorKind::InvalidFilename | std::io::ErrorKind::InvalidInput) => Refused,
        // It did not happen; the same call may succeed later (another writer gone, the copy
        // re-based by a whole content).
        Error::Io(_) | Error::WriterHeld | Error::NotBased(_) => Unavailable,
        // The database is not one this code can use as it is.
        Error::NotWal(_) | Error::WrongMachine { .. } | Error::BadMeta(_) | Error::Registry(_) | Error::SchemaTooNew { .. } | Error::Schema { .. } => Broken,
        // The store refused what it was asked to do.
        Error::NotOwnStream(_) | Error::Change { .. } | Error::TransactionLost | Error::BadMachineId(_) | Error::Envelope(_) | Error::OwnStream(_) => Refused,
        Error::SchemaMismatch { .. } | Error::Gap { .. } | Error::Diverged { .. } | Error::Conflict { .. } | Error::NotApplied { .. } | Error::Stale { .. } => Refused,
    }
}

fn sql_kind(e: &rusqlite::Error) -> FaultKind {
    use FaultKind::*;
    match e {
        // SQLite has no result code specific to a missing table or column. Its diagnostic
        // carries the cause, whether or not rusqlite also has a token offset.
        rusqlite::Error::SqliteFailure(code, Some(msg)) | rusqlite::Error::SqlInputError { error: code, msg, .. }
            if code.code == ErrorCode::Unknown && missing_schema_object(msg) => Broken,
        rusqlite::Error::SqliteFailure(f, _) => match f.code {
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => Unavailable,
            // Nothing was written and the same call may succeed later.
            ErrorCode::DiskFull | ErrorCode::SystemIoFailure | ErrorCode::CannotOpen | ErrorCode::OutOfMemory => Unavailable,
            ErrorCode::FileLockingProtocolFailed | ErrorCode::SchemaChanged | ErrorCode::OperationInterrupted => Unavailable,
            ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase => Broken,
            _ => Refused,
        },
        // The result lacks a column, value or row the adapter requires.
        rusqlite::Error::FromSqlConversionFailure(..)
        | rusqlite::Error::IntegralValueOutOfRange(..)
        | rusqlite::Error::Utf8Error(..)
        | rusqlite::Error::InvalidColumnName(..)
        | rusqlite::Error::InvalidColumnIndex(..)
        | rusqlite::Error::InvalidColumnType(..)
        | rusqlite::Error::QueryReturnedNoRows
        | rusqlite::Error::QueryReturnedMoreThanOneRow => Broken,
        _ => Refused,
    }
}

fn missing_schema_object(message: &str) -> bool {
    message.starts_with("no such table: ")
        || message.starts_with("no such column: ")
        || (message.starts_with("table ") && message.contains(" has no column named "))
        || (message.starts_with("cannot join using column ") && message.ends_with(" - column not present in both tables"))
}

/// Text received from elsewhere, as an error may show it: escaped and at most 64 characters.
pub(crate) fn label(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    let mut width = 0;
    while let Some(c) = chars.next() {
        let escaped = c.escape_debug();
        width += escaped.len();
        if width + usize::from(chars.peek().is_some()) > 64 {
            out.push('…');
            break;
        }
        out.extend(escaped);
    }
    out
}

#[cfg(test)]
mod tests {
    use rusqlite::ffi;
    use rusqlite::types::Type;
    use workriver_unit::{Fault, FaultKind};

    use super::{ChangeFault, Error, SchemaFault, label};
    use crate::stream::Stream;

    fn sqlite(code: i32) -> Error {
        Error::Sql(rusqlite::Error::SqliteFailure(ffi::Error::new(code), None))
    }

    #[test]
    fn each_store_error_is_a_fault_of_its_kind() {
        use FaultKind::*;
        let cases = [
            (sqlite(ffi::SQLITE_BUSY), Unavailable),
            (sqlite(ffi::SQLITE_LOCKED), Unavailable),
            (sqlite(ffi::SQLITE_FULL), Unavailable),
            (sqlite(ffi::SQLITE_IOERR), Unavailable),
            (Error::Io(std::io::Error::other("x")), Unavailable),
            (Error::WriterHeld, Unavailable),
            (Error::NotBased(Stream::PROJECT), Unavailable),
            (sqlite(ffi::SQLITE_CORRUPT), Broken),
            (sqlite(ffi::SQLITE_NOTADB), Broken),
            (Error::Sql(rusqlite::Error::InvalidColumnType(0, "text".into(), Type::Blob)), Broken),
            (Error::Sql(rusqlite::Error::QueryReturnedNoRows), Broken),
            (Error::Schema { table: "note".into(), fault: SchemaFault::Missing }, Broken),
            (Error::SchemaTooNew { stored: 3, known: 2 }, Broken),
            (Error::BadMeta("schema_version"), Broken),
            (Error::NotOwnStream(Stream::PROJECT), Refused),
            (Error::Change { table: "note".into(), fault: ChangeFault::NotOwned }, Refused),
            (Error::TransactionLost, Refused),
            (sqlite(ffi::SQLITE_CONSTRAINT), Refused),
        ];
        for (e, kind) in cases {
            let text = e.to_string();
            let f = Fault::from(e);
            assert_eq!((f.kind, f.detail.as_str()), (kind, text.as_str()));
        }
    }

    #[test]
    fn the_escaped_label_including_its_ellipsis_fits_in_64_characters() {
        assert_eq!(label(&"a".repeat(64)), "a".repeat(64));
        let shown = label(&"\n".repeat(40));
        assert!(shown.ends_with('…') && shown.chars().count() <= 64, "{shown:?}");
    }
}
