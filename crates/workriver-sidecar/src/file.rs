//! The agent's output file, `<data>/agents/<agent id>/output.sqlite` (sidecar.md 4.1):
//! **[one-way]**, one per agent across its generations, written by its sidecar alone and read
//! by anyone through [`Reader`], read-only.
//!
//! Two tables. `event`: what the harness did and what the sidecar decided, in `seq` order,
//! which is the order of what the sidecar reports (D9). `action`: the action record, one row
//! per request in inputs.md 1.3's three states; `outcome` is the request's one outcome, set
//! once (a later promotion aside): with `accepted` it is "not written" and why, with
//! `possibly_issued` "in doubt", with `done` what the harness confirmed.
//!
//! Each [`Tx`] is one committed transaction, `synchronous = FULL`: durable before the next
//! step begins (4.2). Nothing is ever deleted.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::Value;

use crate::protocol::{CloseOutcome, How};

/// The `format` this version writes and reads (`meta`).
pub const FORMAT: &str = "1";

/// A page of rows is at most this many rows (section 7)...
pub const PAGE_ROWS: usize = 500;
/// ...and at most this many bytes of bodies.
pub const PAGE_BYTES: usize = 4 * 1024 * 1024;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS event(seq INTEGER PRIMARY KEY AUTOINCREMENT,
    generation INTEGER NOT NULL, turn INTEGER NOT NULL,
    kind TEXT NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS event_turn ON event(turn, seq);
CREATE INDEX IF NOT EXISTS event_kind ON event(kind, seq);
CREATE TABLE IF NOT EXISTS action(id TEXT PRIMARY KEY, generation INTEGER NOT NULL,
    kind TEXT NOT NULL, target TEXT NOT NULL, state TEXT NOT NULL,
    outcome TEXT, seq INTEGER, at TEXT NOT NULL);
";

/// One event row (4.3). `body` is JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub seq: u64,
    pub generation: u32,
    pub turn: u32,
    pub kind: String,
    pub at: String,
    pub body: Value,
}

/// How far a request's write went (inputs.md 1.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Accepted,
    PossiblyIssued,
    Done,
}

impl Step {
    fn text(self) -> &'static str {
        match self {
            Step::Accepted => "accepted",
            Step::PossiblyIssued => "possibly_issued",
            Step::Done => "done",
        }
    }

    fn parse(s: &str) -> Option<Step> {
        Some(match s {
            "accepted" => Step::Accepted,
            "possibly_issued" => Step::PossiblyIssued,
            "done" => Step::Done,
            _ => return None,
        })
    }
}

/// One row of the action record. For a close, `outcome` is a [`CloseOutcome`]; for every
/// other kind, a [`How`].
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub id: String,
    pub generation: u32,
    pub kind: String,
    /// The request as asked.
    pub target: Value,
    pub state: Step,
    pub outcome: Option<Value>,
    /// The `seq` of the outcome's event.
    pub seq: Option<u64>,
    pub at: String,
}

/// One transaction: event rows (inserted with the `seq` the core gave them) and action rows
/// (inserted or brought to their new state).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tx {
    pub rows: Vec<Row>,
    pub actions: Vec<Action>,
}

impl Tx {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.actions.is_empty()
    }
}

/// What the file holds when a sidecar opens it, for its generation.
#[derive(Clone, Debug, Default)]
pub struct Loaded {
    /// The last `seq`, 0 for an empty file.
    pub head: u64,
    /// The `seq` of this generation's first row, if it has one.
    pub first: Option<u64>,
    /// Every action row, of every generation: a request it has a row for is never written
    /// again (4.4).
    pub actions: Vec<Action>,
    /// This generation's rows, in `seq` order.
    pub rows: Vec<Row>,
}

/// Why the file could not be opened for writing.
#[derive(Debug)]
pub enum OpenError {
    /// A `format` this version does not know: not opened for writing (4.1).
    Format(String),
    Sqlite(rusqlite::Error),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Format(v) => write!(f, "the output file has format {v}, which this version does not know"),
            OpenError::Sqlite(e) => write!(f, "the output file cannot be opened: {e}"),
        }
    }
}

impl From<rusqlite::Error> for OpenError {
    fn from(e: rusqlite::Error) -> Self {
        OpenError::Sqlite(e)
    }
}

/// The sidecar's one connection to its file.
pub struct Writer {
    conn: Connection,
}

impl Writer {
    /// Opens (or makes) the file and reads what the sidecar of `generation` needs of it.
    pub fn open(path: &Path, generation: u32) -> Result<(Writer, Loaded), OpenError> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        let format: Option<String> = match conn.query_row("SELECT value FROM meta WHERE key = 'format'", [], |r| r.get(0)) {
            Ok(v) => Some(v),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(rusqlite::Error::SqliteFailure(_, Some(m))) if m.starts_with("no such table") => None,
            Err(e) => return Err(e.into()),
        };
        match format {
            Some(f) if f != FORMAT => return Err(OpenError::Format(f)),
            Some(_) => {}
            None => {
                let tx = conn.unchecked_transaction()?;
                tx.execute_batch(SCHEMA)?;
                tx.execute("INSERT OR IGNORE INTO meta(key, value) VALUES ('format', ?1)", [FORMAT])?;
                tx.commit()?;
            }
        }
        let loaded = load(&conn, generation)?;
        Ok((Writer { conn }, loaded))
    }

    /// Commits one transaction: durable when this returns `Ok`.
    pub fn commit(&mut self, tx: &Tx) -> rusqlite::Result<()> {
        let t = self.conn.transaction()?;
        {
            let mut ins = t.prepare_cached("INSERT INTO event(seq, generation, turn, kind, at, body) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
            for r in &tx.rows {
                ins.execute(params![r.seq as i64, r.generation, r.turn, r.kind, r.at, r.body.to_string()])?;
            }
            let mut act = t.prepare_cached(
                "INSERT INTO action(id, generation, kind, target, state, outcome, seq, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET state = excluded.state, outcome = excluded.outcome, seq = excluded.seq, at = excluded.at",
            )?;
            for a in &tx.actions {
                act.execute(params![a.id, a.generation, a.kind, a.target.to_string(), a.state.text(), a.outcome.as_ref().map(Value::to_string), a.seq.map(|s| s as i64), a.at])?;
            }
        }
        t.commit()
    }
}

fn load(conn: &Connection, generation: u32) -> rusqlite::Result<Loaded> {
    let head: i64 = conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM event", [], |r| r.get(0))?;
    let first: Option<i64> = conn.query_row("SELECT MIN(seq) FROM event WHERE generation = ?1", [generation], |r| r.get(0))?;
    let mut stmt = conn.prepare("SELECT id, generation, kind, target, state, outcome, seq, at FROM action")?;
    let actions = stmt.query_map([], action_of)?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut stmt = conn.prepare("SELECT seq, generation, turn, kind, at, body FROM event WHERE generation = ?1 ORDER BY seq")?;
    let rows = stmt.query_map([generation], row_of)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Loaded { head: head as u64, first: first.map(|f| f as u64), actions, rows })
}

fn row_of(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    let body: String = r.get(5)?;
    Ok(Row {
        seq: r.get::<_, i64>(0)? as u64,
        generation: r.get(1)?,
        turn: r.get(2)?,
        kind: r.get(3)?,
        at: r.get(4)?,
        body: serde_json::from_str(&body).unwrap_or(Value::String(body)),
    })
}

fn action_of(r: &rusqlite::Row) -> rusqlite::Result<Action> {
    let target: String = r.get(3)?;
    let state: String = r.get(4)?;
    let outcome: Option<String> = r.get(5)?;
    Ok(Action {
        id: r.get(0)?,
        generation: r.get(1)?,
        kind: r.get(2)?,
        target: serde_json::from_str(&target).unwrap_or(Value::String(target)),
        state: Step::parse(&state).ok_or_else(|| rusqlite::Error::InvalidColumnType(4, "state".into(), rusqlite::types::Type::Text))?,
        outcome: outcome.map(|o| serde_json::from_str(&o).unwrap_or(Value::String(o))),
        seq: r.get::<_, Option<i64>>(6)?.map(|s| s as u64),
        at: r.get(7)?,
    })
}

/// One action of a file as `Runtime::recorded` reads it (4.2, runtime.md 12.8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recorded {
    Accepted,
    PossiblyIssued,
    /// Its one outcome is set, whatever the step.
    Done(How),
    /// A close carried out, with what it ended and what it left.
    Closed(CloseOutcome),
}

/// What reading a file found of one action (runtime.md 12.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordRead {
    Found(Recorded),
    /// The file was read, and its sidecar never received this id.
    AbsentInReadableFile,
    /// The file or its directory cannot be read: it decides nothing.
    Unreadable,
}

/// Where a page of rows starts (section 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// The rows after this `seq`, in order.
    After(u64),
    /// The rows before this `seq`, the nearest last; returned in `seq` order.
    Before(u64),
    /// The last rows, returned in `seq` order.
    End,
}

/// A read-only reader of an output file (section 7). It holds no transaction open between
/// calls: each read is one statement, so the sidecar's commits and checkpoints never wait
/// for it.
pub struct Reader {
    conn: Connection,
}

impl Reader {
    /// Opens `path` read-only; it is never made here. Fails for a missing file, one this
    /// version cannot read, or a `format` it does not know.
    pub fn open(path: &Path) -> rusqlite::Result<Reader> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        let format: String = conn.query_row("SELECT value FROM meta WHERE key = 'format'", [], |r| r.get(0))?;
        if format != FORMAT {
            return Err(rusqlite::Error::InvalidColumnType(0, format!("format {format}"), rusqlite::types::Type::Text));
        }
        Ok(Reader { conn })
    }

    /// The record of `action` in the file at `path` (4.2): an outcome set → `Done` (or
    /// `Closed`); else `Accepted` or `PossiblyIssued`; no row in a file that opened →
    /// `AbsentInReadableFile`; a file or directory that cannot be opened → `Unreadable`.
    pub fn recorded_at(path: &Path, action: &str) -> RecordRead {
        match Reader::open(path) {
            Ok(r) => r.recorded(action),
            Err(_) => RecordRead::Unreadable,
        }
    }

    pub fn recorded(&self, action: &str) -> RecordRead {
        let found = self
            .conn
            .query_row("SELECT id, generation, kind, target, state, outcome, seq, at FROM action WHERE id = ?1", [action], action_of)
            .optional();
        match found {
            Err(_) => RecordRead::Unreadable,
            Ok(None) => RecordRead::AbsentInReadableFile,
            Ok(Some(a)) => match (&a.outcome, a.kind.as_str()) {
                (Some(o), "close") => match serde_json::from_value(o.clone()) {
                    Ok(outcome) => RecordRead::Found(Recorded::Closed(outcome)),
                    Err(_) => RecordRead::Unreadable,
                },
                (Some(o), _) => match serde_json::from_value(o.clone()) {
                    Ok(how) => RecordRead::Found(Recorded::Done(how)),
                    Err(_) => RecordRead::Unreadable,
                },
                (None, _) => RecordRead::Found(match a.state {
                    Step::Accepted => Recorded::Accepted,
                    Step::PossiblyIssued | Step::Done => Recorded::PossiblyIssued,
                }),
            },
        }
    }

    /// A bounded page of rows: at most `limit` (and [`PAGE_ROWS`]) rows and about
    /// [`PAGE_BYTES`] of bodies, the first row always included.
    pub fn page(&self, from: Page, limit: usize) -> rusqlite::Result<Vec<Row>> {
        let limit = limit.clamp(1, PAGE_ROWS) as i64;
        let (sql, at): (&str, i64) = match from {
            Page::After(s) => ("SELECT seq, generation, turn, kind, at, body FROM event WHERE seq > ?1 ORDER BY seq LIMIT ?2", s as i64),
            Page::Before(s) => ("SELECT seq, generation, turn, kind, at, body FROM event WHERE seq < ?1 ORDER BY seq DESC LIMIT ?2", s as i64),
            Page::End => ("SELECT seq, generation, turn, kind, at, body FROM event WHERE seq <= ?1 ORDER BY seq DESC LIMIT ?2", i64::MAX),
        };
        let mut stmt = self.conn.prepare_cached(sql)?;
        let mut out = Vec::new();
        let mut bytes = 0;
        for r in stmt.query_map(params![at, limit], row_of)? {
            let r = r?;
            bytes += r.body.to_string().len();
            if !out.is_empty() && bytes > PAGE_BYTES {
                break;
            }
            out.push(r);
        }
        if !matches!(from, Page::After(_)) {
            out.reverse();
        }
        Ok(out)
    }

    /// The file's last `seq`.
    pub fn head(&self) -> rusqlite::Result<u64> {
        self.conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM event", [], |r| r.get::<_, i64>(0)).map(|h| h as u64)
    }
}
