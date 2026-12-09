//! The SQLite adapter of `files`: the only code of `files` that names the store, SQL, a table
//! or a column. It creates and registers `attachment` (data.md 6.1).

use workriver_store::rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params};
use workriver_store::{Sqlite, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind};

use super::store::{Attachment, Own, Port};
use crate::ids::{AttachmentId, MessageId};

const ATTACHMENT: Table = Table { name: "attachment", columns: &["id", "created_at", "message_id", "no", "sha256", "name", "mime", "size"], key: &["id"] };

/// The tables `files` registers at schema version 1.
pub const V1: &[Table] = &[ATTACHMENT];

/// Schema version 1 of `files`' table. `no` is a file's place among its message's, from 0
/// (data.md 3: no order is taken from ids); `(message_id, no)` reads a message's files, and
/// `sha256` whether a file on disk is named at all.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE attachment(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, message_id TEXT NOT NULL, no INTEGER NOT NULL,
            sha256 TEXT NOT NULL, name TEXT NOT NULL, mime TEXT NOT NULL, size INTEGER NOT NULL);
         CREATE UNIQUE INDEX attachment_message ON attachment(message_id, no);
         CREATE INDEX attachment_sha256 ON attachment(sha256);",
    )
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";
const COLUMNS: &str = "id, message_id, no, sha256, name, mime, size";

fn broken(what: &str) -> Fault {
    Fault::new(FaultKind::Broken, format!("an attachment row with {what} that files does not write"))
}

/// A row's columns as read, before they are checked.
type AttachmentRow = (String, String, u32, String, String, String, i64);

fn row(r: &Row<'_>) -> SqlResult<AttachmentRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
}

fn attachment((id, message, no, sha256, name, mime, size): AttachmentRow) -> Result<Attachment, Fault> {
    Ok(Attachment {
        id: AttachmentId::parse(&id).map_err(|_| broken("an id not in its canonical spelling"))?,
        message: MessageId::parse(&message).map_err(|_| broken("a message id not in its canonical spelling"))?,
        no,
        sha256,
        name,
        mime,
        size: u64::try_from(size).map_err(|_| broken("a negative size"))?,
    })
}

impl Port for Sqlite {
    fn insert(&self, _: Own, unit: &mut Unit<'_>, a: &Attachment) -> Result<(), Fault> {
        let size = i64::try_from(a.size).map_err(|_| Fault::new(FaultKind::Broken, format!("attachment {} is larger than a row holds", a.id)))?;
        unit.conn()
            .execute(
                &format!("INSERT INTO attachment({COLUMNS}, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, {NOW})"),
                params![a.id.as_str(), a.message.as_str(), a.no, a.sha256, a.name, a.mime, size],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn attachment(&self, _: Own, view: &View<'_>, id: &AttachmentId) -> Result<Option<Attachment>, Fault> {
        view.conn()
            .query_row(&format!("SELECT {COLUMNS} FROM attachment WHERE id = ?1"), params![id.as_str()], row)
            .optional()
            .map_err(fault)?
            .map(attachment)
            .transpose()
    }

    fn of_message(&self, _: Own, view: &View<'_>, message: &MessageId) -> Result<Vec<Attachment>, Fault> {
        let mut st = view.conn().prepare_cached(&format!("SELECT {COLUMNS} FROM attachment WHERE message_id = ?1 ORDER BY no")).map_err(fault)?;
        let rows = st.query_map(params![message.as_str()], row).map_err(fault)?;
        rows.map(|r| r.map_err(fault).and_then(attachment)).collect()
    }

    fn named(&self, _: Own, view: &View<'_>, sha256: &str) -> Result<bool, Fault> {
        view.conn().query_row("SELECT EXISTS(SELECT 1 FROM attachment WHERE sha256 = ?1)", params![sha256], |r| r.get(0)).map_err(fault)
    }
}
