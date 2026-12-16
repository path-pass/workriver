//! The data service's copy of the agents' output (data.md 6.2).
//! Its writer and readers are independent of the main database.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use rusqlite::{Connection, OptionalExtension, params};

use super::database::Store;
use super::{ReadHandle, Result, Schema, Table, Version};
use crate::ids::AgentId;

fn schema() -> Result<Schema> {
    Schema::new(vec![Version {
        tables: vec![
            Table {
                name: "output_file",
                columns: &["agent_id", "file", "no", "seq"],
                key: &["agent_id", "file"],
            },
            Table {
                name: "output",
                columns: &["agent_id", "file", "seq", "part", "generation", "turn", "kind", "at", "body", "item", "unreadable"],
                key: &["agent_id", "file", "seq", "part"],
            },
        ],
        step: |c| c.execute_batch("
            CREATE TABLE output_file(
                agent_id TEXT NOT NULL, file TEXT NOT NULL, no INTEGER NOT NULL, seq INTEGER NOT NULL,
                PRIMARY KEY(agent_id, file), UNIQUE(agent_id, no));
            CREATE TABLE output(
                agent_id TEXT NOT NULL, file TEXT NOT NULL, seq INTEGER NOT NULL, part INTEGER NOT NULL,
                generation INTEGER, turn INTEGER, kind TEXT, at TEXT, body TEXT, item TEXT,
                unreadable INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(agent_id, file, seq, part));
        "),
    }])
}

pub struct Output {
    writer: Mutex<Store>,
    read: ReadHandle,
}

/// One whole event (part zero), a piece of its body, or just the number of an unreadable row.
pub enum Row {
    Event { seq: u64, part: u32, generation: u32, turn: u32, kind: String, at: String, body: String, item: Option<String> },
    Unreadable { seq: u64 },
}

fn position(c: &Connection, agent: &str, file: &str) -> Result<u64> {
    let seq = c.query_row("SELECT seq FROM output_file WHERE agent_id=?1 AND file=?2", [agent, file], |r| r.get(0)).optional()?;
    Ok(seq.unwrap_or(0))
}

impl Output {
    pub(crate) fn open(data: &Path) -> Result<Self> {
        Self::at(data, true)
    }

    #[cfg(feature = "stand-in")]
    pub(crate) fn fixture(data: &Path) -> Result<Self> {
        Self::at(data, false)
    }

    fn at(data: &Path, durable: bool) -> Result<Self> {
        let store = Store::open(&data.join("output.sqlite"), &schema()?, durable)?;
        Ok(Self { read: store.read_handle(), writer: Mutex::new(store) })
    }

    pub fn position(&self, agent: &AgentId, file: &str) -> Result<u64> {
        position(&self.read.reader()?, agent.as_str(), file)
    }

    /// Return the committed position even on a replay or a gap. The source may
    /// have passed rows that are never sent, including a whole page of frames.
    pub fn append(&self, agent: &AgentId, file: &str, after: u64, through: u64, rows: &[Row]) -> Result<u64> {
        let agent = agent.as_str();
        let writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let (stored, _) = writer.write(|c| -> Result<_> {
            let current = position(c, agent, file)?;
            if after != current || through < current {
                return Ok(current);
            }
            c.execute("INSERT INTO output_file(agent_id, file, no, seq)
                VALUES (?1, ?2, (SELECT coalesce(max(no), 0)+1 FROM output_file WHERE agent_id=?1), ?3)
                ON CONFLICT(agent_id, file) DO UPDATE SET seq=excluded.seq", params![agent, file, through])?;
            let mut insert = c.prepare("INSERT INTO output(agent_id, file, seq, part, generation, turn, kind, at, body, item)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)")?;
            for row in rows {
                match row {
                    Row::Event { seq, part, generation, turn, kind, at, body, item } => {
                        insert.execute(params![agent, file, seq, part, generation, turn, kind, at, body, item])?;
                    }
                    Row::Unreadable { seq } => {
                        c.execute("INSERT INTO output(agent_id, file, seq, part, unreadable) VALUES (?1, ?2, ?3, 0, 1)",
                            params![agent, file, seq])?;
                    }
                }
            }
            Ok(through)
        })?;
        Ok(stored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Fresh;
    use crate::store::Error;
    use crate::store::database::assert_flush_settings;

    fn delta(seq: u64) -> Row {
        Row::Event { seq, part: 0, generation: 2, turn: 3, kind: "delta".into(), at: "now".into(), body: r#"{"text":"字"}"#.into(), item: None }
    }

    fn count(out: &Output) -> u64 {
        out.read.reader().unwrap().query_row("SELECT count(*) FROM output", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn reopening_keeps_keys_settings_rows_and_file_order() {
        if crate::alone::in_parent() { return }
        let dir = tempfile::tempdir().unwrap();
        let a = AgentId::new();
        let out = Output::fixture(dir.path()).unwrap();
        out.writer.lock().unwrap().write(|c| {
            assert_flush_settings(c, false);
            Ok::<_, Error>(())
        }).unwrap();
        assert_eq!(out.position(&a, "f").unwrap(), 0);
        let tool = Row::Event { seq: 1, part: 1, generation: 5, turn: 6, kind: "tool".into(),
            at: "then".into(), body: r#"{"item":"x"}"#.into(), item: Some("x".into()) };
        out.append(&a, "f", 0, 1, &[tool]).unwrap();
        out.append(&a, "g", 0, 1, &[delta(1)]).unwrap();
        out.append(&a, "f", 1, 3, &[delta(2)]).unwrap();
        drop(out);

        let out = Output::open(dir.path()).unwrap();
        out.writer.lock().unwrap().write(|c| {
            assert_flush_settings(c, cfg!(target_os = "macos"));
            assert_eq!(c.pragma_query_value(None, "journal_mode", |r| r.get::<_, String>(0))?, "wal");
            Ok::<_, Error>(())
        }).unwrap();
        let c = out.read.reader().unwrap();
        let key = |table| c.query_row("SELECT group_concat(name, ',' ORDER BY pk) FROM pragma_table_info(?1) WHERE pk > 0",
            [table], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(key("output"), "agent_id,file,seq,part");
        assert_eq!(key("output_file"), "agent_id,file");
        assert_eq!(count(&out), 3);
        assert_eq!(out.position(&a, "f").unwrap(), 3);
        assert_eq!(out.position(&a, "g").unwrap(), 1);
        assert_eq!(c.query_row("SELECT group_concat(file, ',' ORDER BY no) FROM output_file", [], |r| r.get::<_, String>(0)).unwrap(), "f,g");
        assert!(c.query_row("SELECT generation=5 AND turn=6 AND kind='tool' AND at='then' AND body=?1 AND item='x' AND unreadable=0
            FROM output WHERE file='f' AND seq=1 AND part=1", [r#"{"item":"x"}"#], |r| r.get::<_, bool>(0)).unwrap());
    }

    #[test]
    fn failure_mid_page_rolls_back_rows_and_position() {
        if crate::alone::in_parent() { return }
        let dir = tempfile::tempdir().unwrap();
        let a = AgentId::new();
        let out = Output::fixture(dir.path()).unwrap();
        out.append(&a, "f", 0, 1, &[delta(1)]).unwrap();
        // Only this writer sees the trigger. Fail after the first insert of the new page.
        out.writer.lock().unwrap().write(|c| {
            c.execute_batch("CREATE TEMP TRIGGER stop BEFORE INSERT ON output
                WHEN NEW.seq=3 AND EXISTS(SELECT 1 FROM output WHERE seq=2)
                BEGIN SELECT RAISE(ABORT, 'page interrupted'); END")?;
            Ok::<_, Error>(())
        }).unwrap();
        let err = out.append(&a, "f", 1, 3, &[delta(2), delta(3)]).unwrap_err();
        assert!(err.to_string().contains("page interrupted"), "{err}");
        drop(out);
        let out = Output::fixture(dir.path()).unwrap();
        assert_eq!(out.position(&a, "f").unwrap(), 1);
        assert_eq!(count(&out), 1);
    }

    #[test]
    fn a_failed_position_read_is_not_zero() {
        use rusqlite::hooks::{AuthContext, Authorization};
        let dir = tempfile::tempdir().unwrap();
        let out = Output::fixture(dir.path()).unwrap();
        let mut c = out.read.reader().unwrap();
        let a = AgentId::new();
        out.append(&a, "f", 0, 1, &[delta(1)]).unwrap();
        assert_eq!(position(&c, a.as_str(), "f").unwrap(), 1);
        c.authorizer(Some(|_: AuthContext<'_>| Authorization::Deny)).unwrap();
        assert!(matches!(position(&c, a.as_str(), "f"), Err(Error::Sql(_))));
    }

    #[test]
    fn replay_and_gap_answer_with_the_stored_position() {
        let dir = tempfile::tempdir().unwrap();
        let out = Output::fixture(dir.path()).unwrap();
        let a = AgentId::new();
        assert_eq!(out.append(&a, "f", 0, 1, &[delta(1)]).unwrap(), 1);
        assert_eq!(out.append(&a, "f", 0, 1, &[delta(1)]).unwrap(), 1);
        assert_eq!(out.append(&a, "f", 2, 3, &[delta(3)]).unwrap(), 1);
        assert_eq!(out.position(&a, "f").unwrap(), 1);
        assert_eq!(count(&out), 1);
        assert_eq!(out.append(&a, "f", 1, 2, &[delta(2)]).unwrap(), 2);
        assert_eq!(out.append(&a, "f", 0, 1, &[delta(1)]).unwrap(), 2);
        assert_eq!(count(&out), 2);
    }

    #[test]
    fn frames_and_unreadable_rows_advance_the_position() {
        let dir = tempfile::tempdir().unwrap();
        let out = Output::fixture(dir.path()).unwrap();
        let a = AgentId::new();
        assert_eq!(out.append(&a, "f", 0, 10, &[]).unwrap(), 10);
        assert_eq!(count(&out), 0);
        assert_eq!(out.append(&a, "f", 10, 12, &[Row::Unreadable { seq: 11 }, delta(12)]).unwrap(), 12);
        assert_eq!(out.append(&a, "f", 12, 13, &[delta(13)]).unwrap(), 13);
        assert_eq!(out.position(&a, "f").unwrap(), 13);
        assert_eq!(count(&out), 3);
        let c = out.read.reader().unwrap();
        assert!(c.query_row("SELECT unreadable=1 AND body IS NULL AND kind IS NULL FROM output WHERE seq=11 AND part=0",
            [], |r| r.get::<_, bool>(0)).unwrap());
    }
}
