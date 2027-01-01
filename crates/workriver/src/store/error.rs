//! Every refusal says which rule refused.

use std::fmt;

use rusqlite::ErrorCode;
use workriver_unit::{Fault, FaultKind};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("sqlite: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("the database's path or lock file: {0}")]
    Io(#[from] std::io::Error),
    /// One write connection per database.
    #[error("another write connection holds this database")]
    WriterHeld,
    #[error("the database is closed")]
    Closed,
    /// Every read connection stayed in use, or none could be opened, for as long as a read waits.
    #[error("no read connection: {0}")]
    NoReader(#[from] r2d2::Error),
    /// Readers and the writer need write-ahead logging to work side by side.
    #[error("the database could not be put in WAL mode (it is in {0:?})")]
    NotWal(String),
    /// A value the store keeps in `meta` is not one it could have written.
    #[error("meta.{0} holds a value the store does not write")]
    BadMeta(&'static str),
    /// The registry given to the store breaks a rule by itself (a program error).
    #[error("the registry: {0}")]
    Registry(String),
    #[error("the database is at schema {stored}; this program knows schemas up to {known}")]
    SchemaTooNew { stored: i64, known: i64 },
    /// The real table is not its registered shape, or breaks a rule of the check at open.
    #[error("table {table}: {fault}")]
    Schema { table: String, fault: SchemaFault },
    /// The caller's code returned after its transaction ended.
    #[error("the transaction ended while the caller's code ran")]
    TransactionLost,
}

/// What is wrong with a real table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaFault {
    Missing,
    Columns { registered: Vec<String>, real: Vec<String> },
    Key { registered: Vec<String>, real: Vec<String> },
    /// A `WITHOUT ROWID` table, whose changes SQLite's update hook does not see.
    WithoutRowid,
}

impl fmt::Display for SchemaFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SchemaFault::Missing => write!(f, "registered but not in the database by that exact name"),
            SchemaFault::Columns { registered, real } => write!(f, "columns {real:?}, registered {registered:?}"),
            SchemaFault::Key { registered, real } => write!(f, "key {real:?}, registered {registered:?}"),
            SchemaFault::WithoutRowid => write!(f, "a WITHOUT ROWID table"),
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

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
        // It did not happen; the same call may succeed later (e.g. after a restart).
        Error::Io(_) | Error::WriterHeld | Error::Closed | Error::NoReader(_) | Error::TransactionLost => Unavailable,
        // The database is not one this code can use as it is.
        Error::NotWal(_) | Error::BadMeta(_) | Error::Registry(_) | Error::SchemaTooNew { .. } | Error::Schema { .. } => Broken,
    }
}

fn sql_kind(e: &rusqlite::Error) -> FaultKind {
    use FaultKind::*;
    match e {
        rusqlite::Error::SqliteFailure(f, _) | rusqlite::Error::SqlInputError { error: f, .. } => match f.code {
            ErrorCode::ConstraintViolation => Refused,
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => Unavailable,
            ErrorCode::DiskFull | ErrorCode::SystemIoFailure | ErrorCode::CannotOpen | ErrorCode::OutOfMemory => Unavailable,
            ErrorCode::FileLockingProtocolFailed | ErrorCode::SchemaChanged | ErrorCode::OperationInterrupted => Unavailable,
            ErrorCode::PermissionDenied | ErrorCode::ReadOnly | ErrorCode::OperationAborted => Unavailable,
            // The adapter owns its SQL. A generic SQL error or an unexpected engine
            // failure needs investigation even when SQLite supplies no diagnostic.
            _ => Broken,
        },
        rusqlite::Error::InvalidPath(_) | rusqlite::Error::NulError(_) | rusqlite::Error::ToSqlConversionFailure(_) => Refused,
        // Includes binding a fixed statement incorrectly and failing to decode its rows.
        _ => Broken,
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::ffi;
    use rusqlite::types::Type;
    use workriver_unit::{Fault, FaultKind};

    use super::{Error, SchemaFault};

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
            (sqlite(ffi::SQLITE_PERM), Unavailable),
            (sqlite(ffi::SQLITE_READONLY), Unavailable),
            (sqlite(ffi::SQLITE_ABORT_ROLLBACK), Unavailable),
            (Error::Io(std::io::Error::other("x")), Unavailable),
            (Error::WriterHeld, Unavailable),
            (Error::Closed, Unavailable),
            (Error::TransactionLost, Unavailable),
            (sqlite(ffi::SQLITE_CORRUPT), Broken),
            (sqlite(ffi::SQLITE_NOTADB), Broken),
            (sqlite(ffi::SQLITE_ERROR), Broken),
            (sqlite(ffi::SQLITE_INTERNAL), Broken),
            (sqlite(ffi::SQLITE_NOTFOUND), Broken),
            (sqlite(ffi::SQLITE_TOOBIG), Broken),
            (sqlite(ffi::SQLITE_MISMATCH), Broken),
            (sqlite(ffi::SQLITE_MISUSE), Broken),
            (sqlite(ffi::SQLITE_NOLFS), Broken),
            (sqlite(ffi::SQLITE_RANGE), Broken),
            (Error::Sql(rusqlite::Error::InvalidColumnType(0, "text".into(), Type::Blob)), Broken),
            (Error::Sql(rusqlite::Error::QueryReturnedNoRows), Broken),
            (Error::Schema { table: "note".into(), fault: SchemaFault::Missing }, Broken),
            (Error::SchemaTooNew { stored: 3, known: 2 }, Broken),
            (Error::BadMeta("schema_version"), Broken),
            (sqlite(ffi::SQLITE_CONSTRAINT), Refused),
        ];
        for (e, kind) in cases {
            let text = e.to_string();
            let f = Fault::from(e);
            assert_eq!((f.kind, f.detail.as_str()), (kind, text.as_str()));
        }
    }
}
