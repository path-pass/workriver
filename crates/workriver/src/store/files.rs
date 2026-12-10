//! The SQLite adapter of `files`' port, in the store (code.md 4.1 rule 2): what of `files`
//! names SQL, a table or a column. It creates and registers `attachment` (data.md 6.1).

use crate::store::rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params};
use crate::store::{Sqlite, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind};

use crate::files::store::{Attachment, Own, Port};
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

/// The rows of a list of messages (`?1`, a JSON array), by message and the order posted.
fn of_messages_sql() -> String {
    format!("SELECT {COLUMNS} FROM attachment WHERE message_id IN (SELECT value FROM json_each(?1)) ORDER BY message_id, no")
}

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

    fn of_messages(&self, _: Own, view: &View<'_>, messages: &[MessageId]) -> Result<Vec<Attachment>, Fault> {
        // Ids as one JSON array, for `json_each`, as chat's and delivery's reads by ids.
        let list = serde_json::Value::from(messages.iter().map(MessageId::to_string).collect::<Vec<_>>()).to_string();
        let mut st = view.conn().prepare_cached(&of_messages_sql()).map_err(fault)?;
        let rows = st.query_map(params![list], row).map_err(fault)?;
        rows.map(|r| r.map_err(fault).and_then(attachment)).collect()
    }

    fn named(&self, _: Own, view: &View<'_>, sha256: &str) -> Result<bool, Fault> {
        view.conn().query_row("SELECT EXISTS(SELECT 1 FROM attachment WHERE sha256 = ?1)", params![sha256], |r| r.get(0)).map_err(fault)
    }
}

/// A store of `files`' table alone, in a directory of its own, for the tests of `files`.
#[cfg(test)]
pub(crate) fn with_files() -> (tempfile::TempDir, Sqlite) {
    let d = tempfile::tempdir().unwrap();
    let s = Sqlite::open(&d.path().join("s.sqlite"), &crate::store::Schema::new(vec![crate::store::Version { tables: V1.to_vec(), step: v1 }]).unwrap()).unwrap();
    (d, s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{Posted, attach, of_messages, store};
    use with_files as store_with_files;
    use workriver_unit::Backend;

    fn message() -> MessageId {
        MessageId::parse(&workriver_unit::new_id()).unwrap()
    }

    /// A page's rows are read on the index `(message_id, no)`, in its order: no scan of the
    /// table and no sort.
    #[test]
    fn a_pages_rows_are_searched_on_their_index_and_never_sorted() {
        let c = Connection::open_in_memory().unwrap();
        v1(&c).unwrap();
        let plan: Vec<String> = c
            .prepare(&format!("EXPLAIN QUERY PLAN {}", of_messages_sql()))
            .unwrap()
            .query_map(params!["[]"], |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(plan.iter().any(|l| l.contains("SEARCH attachment USING INDEX attachment_message")), "{plan:?}");
        assert!(!plan.iter().any(|l| l.starts_with("SCAN attachment") || l.contains("TEMP B-TREE")), "{plan:?}");
    }

    /// A page's rows are one statement, whatever its messages (page.md 14.1, like chat's and
    /// delivery's reads by ids): counted by SQLite's statement trace on the read's own
    /// connection.
    #[test]
    fn a_pages_rows_are_one_read_by_its_ids() {
        use std::os::raw::{c_int, c_uint, c_void};
        use crate::store::rusqlite::ffi;
        unsafe extern "C" fn counted(_: c_uint, n: *mut c_void, _: *mut c_void, _: *mut c_void) -> c_int {
            unsafe { *(n as *mut u64) += 1 };
            0
        }
        let (d, s) = store_with_files();
        let dir = d.path().join("attachments");
        let messages: Vec<MessageId> = (0..5).map(|_| message()).collect();
        for (k, m) in messages.iter().enumerate().take(4) {
            let f = store(&dir, format!("file {k}").as_bytes()).unwrap();
            s.write(|u| attach(&s, u, m, &[Posted { name: "a.txt".into(), stored: f.clone() }, Posted { name: "b.txt".into(), stored: f.clone() }])).unwrap();
        }
        let (rows, statements) = s
            .read(|v| {
                let mut n: u64 = 0;
                let db = unsafe { v.conn().handle() };
                unsafe { ffi::sqlite3_trace_v2(db, ffi::SQLITE_TRACE_STMT as c_uint, Some(counted), &mut n as *mut u64 as *mut c_void) };
                let rows = of_messages(&s, v, &messages);
                unsafe { ffi::sqlite3_trace_v2(db, 0, None, std::ptr::null_mut()) };
                Ok::<_, Fault>((rows?, n))
            })
            .unwrap();
        assert_eq!(statements, 1, "one statement for {} messages", messages.len());
        assert_eq!(rows.len(), 4, "the message with none has no entry");
        for m in &messages[..4] {
            assert_eq!(rows[m].iter().map(|a| (a.no, a.name.as_str())).collect::<Vec<_>>(), [(0, "a.txt"), (1, "b.txt")]);
        }
    }
}
