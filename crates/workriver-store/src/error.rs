//! Every refusal says which rule refused.

use std::fmt;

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
    use super::label;

    #[test]
    fn the_escaped_label_including_its_ellipsis_fits_in_64_characters() {
        assert_eq!(label(&"a".repeat(64)), "a".repeat(64));
        let shown = label(&"\n".repeat(40));
        assert!(shown.ends_with('…') && shown.chars().count() <= 64, "{shown:?}");
    }
}
