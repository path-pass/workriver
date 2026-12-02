//! The agent's output file, `<data>/agents/<agent id>/output.sqlite` (sidecar.md 4.1):
//! **[one-way]**, one per agent across its generations, written by its sidecar alone and read
//! by anyone through [`Reader`], read-only.
//!
//! Two tables. `event`: what the harness did and what the sidecar decided, in `seq` order,
//! which is the order of what the sidecar reports (D9); beside each row's mapped `body`, the
//! harness's frame as it came (`raw`, decision 98). `action`: the action record, one row per
//! request in inputs.md 1.3's three states; `outcome` is the request's one outcome, set once
//! (a later promotion aside): with `accepted` it is "not written" and why, with
//! `possibly_issued` "in doubt", with `done` what the harness confirmed.
//!
//! Each [`Tx`] is one committed transaction, `synchronous = FULL`: durable before the next
//! step begins (4.2). Nothing is ever deleted.

use std::path::Path;
use std::time::Duration;

use rusqlite::types::{ToSqlOutput, ValueRef};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::Value;

use crate::protocol::{CloseOutcome, Done, How, ToDaemon, Unwritten};

/// The `format` this version writes and reads (`meta`).
pub const FORMAT: &str = "1";

/// A page of rows is at most this many rows (section 7)...
pub const PAGE_ROWS: usize = 500;
/// ...and at most this many bytes of bodies (and of frames, when they are asked for).
pub const PAGE_BYTES: usize = 4 * 1024 * 1024;

/// The kind of a row that only holds a frame the adapter made no event of (4.3).
pub const FRAME: &str = "frame";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS event(seq INTEGER PRIMARY KEY AUTOINCREMENT,
    generation INTEGER NOT NULL, turn INTEGER NOT NULL,
    kind TEXT NOT NULL, at TEXT NOT NULL, body TEXT NOT NULL,
    raw TEXT);
CREATE INDEX IF NOT EXISTS event_turn ON event(turn, seq);
CREATE INDEX IF NOT EXISTS event_kind ON event(kind, seq);
CREATE TABLE IF NOT EXISTS action(id TEXT PRIMARY KEY, generation INTEGER NOT NULL,
    kind TEXT NOT NULL, target TEXT NOT NULL, state TEXT NOT NULL,
    outcome TEXT, seq INTEGER, at TEXT NOT NULL);
";

/// One event row (4.3). `body` is JSON; `raw` is the harness's frame as it came, its bytes
/// as they were (4.1), or none.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub seq: u64,
    pub generation: u32,
    pub turn: u32,
    pub kind: String,
    pub at: String,
    pub body: Value,
    pub raw: Option<Vec<u8>>,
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

/// One row of the action record. For a close (kind `close`), `outcome` is a
/// [`CloseOutcome`]; for every other kind, a [`How`]. `target` is given when the row is
/// first written and is left as it is afterwards (`None`).
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub id: String,
    pub generation: u32,
    pub kind: String,
    /// The request as asked.
    pub target: Option<Value>,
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

/// What the file holds when a sidecar opens it, for its generation. Kept small whatever the
/// agent's history: the request a row was asked with is loaded only for this generation's
/// requests that have no outcome yet.
#[derive(Clone, Debug, Default)]
pub struct Loaded {
    /// The last `seq`, 0 for an empty file.
    pub head: u64,
    /// The `seq` of this generation's first row, if it has one.
    pub first: Option<u64>,
    /// Every action row, of every generation (a request it has a row for is never written
    /// again, 4.4); `target` only where it may still be needed.
    pub actions: Vec<Action>,
    /// This generation's rows, in `seq` order, without their frames.
    pub rows: Vec<Row>,
}

/// Why the file could not be opened for writing.
#[derive(Debug)]
pub enum OpenError {
    /// A `format` this version does not know: not opened for writing, and not written to.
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

/// The `format` of the file a connection is on; none if it has no `meta` table or no
/// `format` in it. Read from the schema, not from an error's wording.
fn format_of(conn: &Connection) -> rusqlite::Result<Option<String>> {
    let has_meta: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'meta')", [], |r| r.get(0))?;
    if !has_meta {
        return Ok(None);
    }
    conn.query_row("SELECT value FROM meta WHERE key = 'format'", [], |r| r.get(0)).optional()
}

/// Raw bytes bound as TEXT, as they came (4.1: not parsed and written again).
struct Text<'a>(&'a [u8]);

impl rusqlite::ToSql for Text<'_> {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::Borrowed(ValueRef::Text(self.0)))
    }
}

/// The sidecar's one connection to its file.
pub struct Writer {
    conn: Connection,
}

impl Writer {
    /// Opens (or makes) the file and reads what the sidecar of `generation` needs of it. An
    /// existing file's `format` is read first, on a read-only connection: one this version
    /// does not know is refused before anything is done to the file, its journal mode
    /// included (4.1).
    pub fn open(path: &Path, generation: u32) -> Result<(Writer, Loaded), OpenError> {
        if path.exists() {
            let ro = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
            if let Some(f) = format_of(&ro)?
                && f != FORMAT
            {
                return Err(OpenError::Format(f));
            }
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        match format_of(&conn)? {
            Some(f) if f != FORMAT => return Err(OpenError::Format(f)),
            Some(_) => {
                // A file of format 1 written before `raw` was added (decision 98) gets the
                // column; the format does not change.
                let has_raw: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('event') WHERE name = 'raw')", [], |r| r.get(0))?;
                if !has_raw {
                    conn.execute_batch("ALTER TABLE event ADD COLUMN raw TEXT")?;
                }
            }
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
            let mut ins = t.prepare_cached("INSERT INTO event(seq, generation, turn, kind, at, body, raw) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?;
            for r in &tx.rows {
                ins.execute(params![r.seq as i64, r.generation, r.turn, r.kind, r.at, r.body.to_string(), r.raw.as_deref().map(Text)])?;
            }
            let mut first = t.prepare_cached(
                "INSERT INTO action(id, generation, kind, target, state, outcome, seq, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET state = excluded.state, outcome = excluded.outcome, seq = excluded.seq, at = excluded.at",
            )?;
            let mut later = t.prepare_cached("UPDATE action SET state = ?2, outcome = ?3, seq = ?4, at = ?5 WHERE id = ?1")?;
            for a in &tx.actions {
                let outcome = a.outcome.as_ref().map(Value::to_string);
                match &a.target {
                    Some(target) => {
                        first.execute(params![a.id, a.generation, a.kind, target.to_string(), a.state.text(), outcome, a.seq.map(|s| s as i64), a.at])?;
                    }
                    None => {
                        if later.execute(params![a.id, a.state.text(), outcome, a.seq.map(|s| s as i64), a.at])? != 1 {
                            return Err(rusqlite::Error::QueryReturnedNoRows);
                        }
                    }
                }
            }
        }
        t.commit()
    }
}

fn load(conn: &Connection, generation: u32) -> rusqlite::Result<Loaded> {
    let head: i64 = conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM event", [], |r| r.get(0))?;
    let first: Option<i64> = conn.query_row("SELECT MIN(seq) FROM event WHERE generation = ?1", [generation], |r| r.get(0))?;
    // The request's own text only for what may still be written: this generation's, with
    // no outcome. A finished or earlier request keeps its id, state and outcome.
    let mut stmt = conn.prepare(
        "SELECT id, generation, kind, CASE WHEN generation = ?1 AND outcome IS NULL THEN target END, state, outcome, seq, at FROM action",
    )?;
    let actions = stmt.query_map([generation], action_of)?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut stmt = conn.prepare("SELECT seq, generation, turn, kind, at, body, NULL FROM event WHERE generation = ?1 ORDER BY seq")?;
    let rows = stmt.query_map([generation], row_of)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Loaded { head: head as u64, first: first.map(|f| f as u64), actions, rows })
}

fn row_of(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    let body: String = r.get(5)?;
    let raw: Option<Vec<u8>> = match r.get_ref(6)? {
        ValueRef::Null => None,
        ValueRef::Text(t) | ValueRef::Blob(t) => Some(t.to_vec()),
        _ => None,
    };
    Ok(Row {
        seq: r.get::<_, i64>(0)? as u64,
        generation: r.get(1)?,
        turn: r.get(2)?,
        kind: r.get(3)?,
        at: r.get(4)?,
        body: serde_json::from_str(&body).unwrap_or(Value::String(body)),
        raw,
    })
}

fn action_of(r: &rusqlite::Row) -> rusqlite::Result<Action> {
    let target: Option<String> = r.get(3)?;
    let state: String = r.get(4)?;
    let outcome: Option<String> = r.get(5)?;
    Ok(Action {
        id: r.get(0)?,
        generation: r.get(1)?,
        kind: r.get(2)?,
        target: target.map(|t| serde_json::from_str(&t).unwrap_or(Value::String(t))),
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
    /// The file was read, and its sidecar never received this id (for that generation).
    AbsentInReadableFile,
    /// The file or its directory cannot be read: it decides nothing.
    Unreadable,
}

/// What a generation's file shows of one action, for a generation known dead (sidecar.md
/// 4.2, delivery.md 5.2): the evidence, not the delivery's state, which the daemon writes
/// from it. One value per step of the record, from the least to the most.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Evidence {
    /// The file or its directory cannot be read, or is gone: no evidence.
    Unreadable,
    /// No mark: the sidecar never received it in that generation, or read it and wrote
    /// nothing; with why, when it said.
    NoMark(Option<Unwritten>),
    /// The mark ("about to act") and nothing after it: written, nothing confirmed.
    Marked,
    /// The echo, in this turn, and no output of the model after it.
    Echo { turn: u32 },
    /// The model's output after the echo, in this turn.
    Output { turn: u32 },
    /// Any other outcome it recorded.
    Done(How),
    /// A close carried out.
    Closed(CloseOutcome),
}

/// A generation's notices read from its file above a position (sidecar.md 4.2 step 1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notices {
    /// The notices of the rows read, in `seq` order: as the sidecar would have sent them.
    pub notices: Vec<ToDaemon>,
    /// The `seq` of the last row of that generation read, notice or not; none when none
    /// was. The next read starts after it.
    pub last: Option<u64>,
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

/// A read of rows (section 7): where it starts, how many at most, and what it selects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub from: Page,
    pub limit: usize,
    /// Only the rows of this turn.
    pub turn: Option<u32>,
    /// Only the rows of this kind.
    pub kind: Option<String>,
    /// Also the harness's frames: `raw` on each row and the `frame` rows, whose bytes then
    /// count toward [`PAGE_BYTES`] (decision 98). Without it neither is read.
    pub raw: bool,
}

impl Read {
    pub fn page(from: Page, limit: usize) -> Read {
        Read { from, limit, turn: None, kind: None, raw: false }
    }
}

/// One entry of a page: a row, or a row too large to be in a page whole.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Row(Row),
    /// A row whose body (and frame, when asked) is larger than [`PAGE_BYTES`] alone: its
    /// place and its size; [`Reader::part`] reads it in pieces.
    Large { seq: u64, generation: u32, turn: u32, kind: String, at: String, body: usize, raw: usize },
}

impl Item {
    pub fn seq(&self) -> u64 {
        match self {
            Item::Row(r) => r.seq,
            Item::Large { seq, .. } => *seq,
        }
    }

    /// The row, when it came whole.
    pub fn row(&self) -> Option<&Row> {
        match self {
            Item::Row(r) => Some(r),
            Item::Large { .. } => None,
        }
    }
}

/// Which part of a row [`Reader::part`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Body,
    Raw,
}

/// The largest `seq` SQLite can hold: a cursor beyond it is past every row.
const MAX_SEQ: u64 = i64::MAX as u64;

/// A read-only reader of an output file (section 7). It holds no transaction open between
/// calls: each read is one short read transaction, so the sidecar's commits and checkpoints
/// never wait for it.
pub struct Reader {
    conn: Connection,
    /// The file has `event.raw`: a format-1 file written before it was added (decision 98)
    /// has not, until a writer of this version opens it; read-only, its frames are none. Read
    /// again while it is not there, so a writer's migration is seen by a reader already open.
    raw: std::cell::Cell<bool>,
    /// For a test: run between a read's look at the schema and its rows.
    #[cfg(feature = "testing")]
    between: std::cell::RefCell<Option<Box<dyn Fn()>>>,
}

impl Reader {
    /// Opens `path` read-only; it is never made here. Fails for a missing file, one this
    /// version cannot read, or a `format` it does not know.
    pub fn open(path: &Path) -> rusqlite::Result<Reader> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        match format_of(&conn)? {
            Some(f) if f == FORMAT => {
                let r = Reader {
                    conn,
                    raw: std::cell::Cell::new(false),
                    #[cfg(feature = "testing")]
                    between: std::cell::RefCell::new(None),
                };
                r.has_raw()?;
                Ok(r)
            }
            other => Err(rusqlite::Error::InvalidColumnType(0, format!("format {other:?}"), rusqlite::types::Type::Text)),
        }
    }

    /// For a test: `f` runs in every read between its look at the schema and its rows.
    #[cfg(feature = "testing")]
    pub fn between(&self, f: impl Fn() + 'static) {
        *self.between.borrow_mut() = Some(Box::new(f));
    }

    /// Whether the file has `event.raw` now; once it has, it always will.
    fn has_raw(&self) -> rusqlite::Result<bool> {
        if !self.raw.get() {
            self.raw.set(self.conn.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('event') WHERE name = 'raw')", [], |r| r.get(0))?);
        }
        Ok(self.raw.get())
    }

    /// The record of `action` in the file at `path` (4.2), whatever its generation.
    pub fn recorded_at(path: &Path, action: &str) -> RecordRead {
        match Reader::open(path) {
            Ok(r) => r.recorded(action),
            Err(_) => RecordRead::Unreadable,
        }
    }

    /// The record of `action` (4.2): an outcome set → `Done` (or, for a close carried out,
    /// `Closed`); else `Accepted` or `PossiblyIssued`; no row → `AbsentInReadableFile`.
    pub fn recorded(&self, action: &str) -> RecordRead {
        self.read_record(action, None)
    }

    /// The record of `action` in `generation` (`Runtime::recorded`): a row of another
    /// generation is not this one's, so it is absent.
    pub fn recorded_for(&self, generation: u32, action: &str) -> RecordRead {
        self.read_record(action, Some(generation))
    }

    fn read_record(&self, action: &str, generation: Option<u32>) -> RecordRead {
        let found = self
            .conn
            .query_row("SELECT id, generation, kind, NULL, state, outcome, seq, at FROM action WHERE id = ?1", [action], action_of)
            .optional();
        let a = match found {
            Err(_) => return RecordRead::Unreadable,
            Ok(None) => return RecordRead::AbsentInReadableFile,
            Ok(Some(a)) if generation.is_some_and(|g| g != a.generation) => return RecordRead::AbsentInReadableFile,
            Ok(Some(a)) => a,
        };
        let Some(o) = &a.outcome else {
            return RecordRead::Found(match a.state {
                Step::Accepted => Recorded::Accepted,
                Step::PossiblyIssued | Step::Done => Recorded::PossiblyIssued,
            });
        };
        // The outcome is a `How` first; only a close's row that is `done` holds what the
        // close ended (an unsupported request is never of kind `close`).
        if let Ok(how) = serde_json::from_value::<How>(o.clone()) {
            return RecordRead::Found(Recorded::Done(how));
        }
        if a.kind == "close" && a.state == Step::Done
            && let Some(outcome) = CloseOutcome::from_record(o)
        {
            return RecordRead::Found(Recorded::Closed(outcome));
        }
        RecordRead::Unreadable
    }

    /// What the file at `path` shows of `action` in `generation` (4.2). A file or directory
    /// that cannot be read is [`Evidence::Unreadable`]: a value, never an error dropped.
    pub fn evidence_at(path: &Path, generation: u32, action: &str) -> Evidence {
        match Reader::open(path) {
            Ok(r) => r.evidence(generation, action),
            Err(_) => Evidence::Unreadable,
        }
    }

    /// What this file shows of `action` in `generation` (4.2): from its action row, and the
    /// `used` row that says the model's output followed its echo.
    pub fn evidence(&self, generation: u32, action: &str) -> Evidence {
        let found = self
            .conn
            .query_row("SELECT id, generation, kind, NULL, state, outcome, seq, at FROM action WHERE id = ?1", [action], action_of)
            .optional();
        let a = match found {
            Err(_) => return Evidence::Unreadable,
            Ok(Some(a)) if a.generation == generation => a,
            Ok(_) => return Evidence::NoMark(None),
        };
        if a.kind == "close" && a.state == Step::Done {
            return match a.outcome.as_ref().and_then(CloseOutcome::from_record) {
                Some(outcome) => Evidence::Closed(outcome),
                None => Evidence::Unreadable,
            };
        }
        match self.used(generation, action) {
            Err(_) => return Evidence::Unreadable,
            Ok(Some(turn)) => return Evidence::Output { turn },
            Ok(None) => {}
        }
        let how = match &a.outcome {
            None if a.state == Step::Accepted => return Evidence::NoMark(None),
            None => return Evidence::Marked,
            Some(o) => match serde_json::from_value::<How>(o.clone()) {
                Ok(how) => how,
                Err(_) => return Evidence::Unreadable,
            },
        };
        match how {
            How::NotWritten(why) => Evidence::NoMark(Some(why)),
            How::Done(Done::Prompted { turn }) => Evidence::Echo { turn },
            How::InDoubt(_) => Evidence::Marked,
            how => Evidence::Done(how),
        }
    }

    /// The turn of `action`'s `used` row in `generation`, if it has one.
    fn used(&self, generation: u32, action: &str) -> rusqlite::Result<Option<u32>> {
        let mut stmt = self.conn.prepare_cached("SELECT turn, body FROM event WHERE kind = 'used' AND generation = ?1 ORDER BY seq")?;
        let mut rows = stmt.query([generation])?;
        while let Some(r) = rows.next()? {
            let body: String = r.get(1)?;
            let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            if body.get("action").and_then(Value::as_str) == Some(action) {
                return Ok(Some(body.get("turn").and_then(Value::as_u64).map(|t| t as u32).unwrap_or(r.get(0)?)));
            }
        }
        Ok(None)
    }

    /// The notices of `generation`'s rows above `after`, at most `limit` rows (and
    /// [`PAGE_ROWS`]) looked at, as the sidecar would have sent them (3.3, 4.3): for a
    /// generation known dead, whose sidecar can send nothing more (4.2 step 1). Rows of
    /// other generations are left out; a row whose body cannot be read gives no notice, as
    /// it gave none live.
    pub fn notices(&self, generation: u32, after: u64, limit: usize) -> rusqlite::Result<Notices> {
        let _snapshot = self.conn.unchecked_transaction()?;
        if after >= MAX_SEQ {
            return Ok(Notices::default());
        }
        let mut stmt = self.conn.prepare_cached("SELECT seq, turn, kind, at, body FROM event WHERE seq > ?1 AND generation = ?2 AND kind <> ?3 ORDER BY seq LIMIT ?4")?;
        let mut rows = stmt.query(params![after as i64, generation, FRAME, limit.clamp(1, PAGE_ROWS) as i64])?;
        let mut out = Notices::default();
        while let Some(r) = rows.next()? {
            let body: String = r.get(4)?;
            let row = Row { seq: r.get::<_, i64>(0)? as u64, generation, turn: r.get(1)?, kind: r.get(2)?, at: r.get(3)?, body: serde_json::from_str(&body).unwrap_or(Value::String(body)), raw: None };
            out.last = Some(row.seq);
            if let Some(n) = crate::core::notice::notice_of(&row) {
                out.notices.push(n);
            }
        }
        Ok(out)
    }

    /// A bounded page of the mapped rows: at most `limit` (and [`PAGE_ROWS`]) rows and
    /// [`PAGE_BYTES`] of bodies; neither frames nor `frame` rows.
    pub fn page(&self, from: Page, limit: usize) -> rusqlite::Result<Vec<Item>> {
        self.read(&Read::page(from, limit))
    }

    /// A bounded read (section 7). A row larger than the bound alone comes as
    /// [`Item::Large`], so the page stays within it and the reader can go on.
    pub fn read(&self, q: &Read) -> rusqlite::Result<Vec<Item>> {
        // One snapshot for the schema and the rows: a writer that adds `raw` and a frame
        // meanwhile is seen in neither or in both. Ended when the read returns.
        let _snapshot = self.conn.unchecked_transaction()?;
        let limit = q.limit.clamp(1, PAGE_ROWS) as i64;
        // Positions beyond the largest `seq` SQLite holds: after one, nothing; before one,
        // every row.
        let (cmp, order, at) = match q.from {
            Page::After(s) if s >= MAX_SEQ => return Ok(Vec::new()),
            Page::After(s) => (">", "ASC", s as i64),
            Page::Before(s) if s > MAX_SEQ => ("<=", "DESC", i64::MAX),
            Page::Before(s) => ("<", "DESC", s as i64),
            Page::End => ("<=", "DESC", i64::MAX),
        };
        let has_raw = q.raw && self.has_raw()?;
        #[cfg(feature = "testing")]
        if let Some(f) = self.between.borrow().as_ref() {
            f();
        }
        let (raw_len, raw_col) = if has_raw { ("COALESCE(length(CAST(raw AS BLOB)), 0)", "raw") } else { ("0", "NULL") };
        let sql = format!(
            "SELECT seq, generation, turn, kind, at, length(CAST(body AS BLOB)), {raw_len},
                    CASE WHEN length(CAST(body AS BLOB)) + {raw_len} <= ?3 THEN body END,
                    CASE WHEN ?4 AND length(CAST(body AS BLOB)) + {raw_len} <= ?3 THEN {raw_col} END
             FROM event
             WHERE seq {cmp} ?1 AND (?5 IS NULL OR turn = ?5) AND (?6 IS NULL OR kind = ?6) AND (?4 OR kind <> '{FRAME}')
             ORDER BY seq {order} LIMIT ?2"
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let mut rows = stmt.query(params![at, limit, PAGE_BYTES as i64, q.raw, q.turn, q.kind])?;
        let mut out = Vec::new();
        let mut bytes = 0usize;
        while let Some(r) = rows.next()? {
            let seq = r.get::<_, i64>(0)? as u64;
            let (generation, turn, kind, at): (u32, u32, String, String) = (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
            let body_len = r.get::<_, i64>(5)? as usize;
            let raw_len = r.get::<_, i64>(6)? as usize;
            let size = body_len + raw_len;
            if size > PAGE_BYTES {
                bytes += 64;
                out.push(Item::Large { seq, generation, turn, kind, at, body: body_len, raw: raw_len });
                continue;
            }
            if bytes + size > PAGE_BYTES {
                break;
            }
            bytes += size;
            let body: String = r.get(7)?;
            let raw = match r.get_ref(8)? {
                ValueRef::Text(t) | ValueRef::Blob(t) => Some(t.to_vec()),
                _ => None,
            };
            out.push(Item::Row(Row { seq, generation, turn, kind, at, body: serde_json::from_str(&body).unwrap_or(Value::String(body)), raw }));
        }
        if !matches!(q.from, Page::After(_)) {
            out.reverse();
        }
        Ok(out)
    }

    /// A piece of a row's body or frame: at most `len` bytes from `offset`, as stored.
    /// A position beyond any row's, an offset beyond SQLite's range or a frame the file has
    /// no column for gives nothing.
    pub fn part(&self, seq: u64, part: Part, offset: usize, len: usize) -> rusqlite::Result<Vec<u8>> {
        // One snapshot for the schema and the row, as in [`Reader::read`].
        let _snapshot = self.conn.unchecked_transaction()?;
        let col = match part {
            Part::Body => "body",
            Part::Raw if self.has_raw()? => "raw",
            Part::Raw => return Ok(Vec::new()),
        };
        let (Ok(seq), Some(from)) = (i64::try_from(seq), i64::try_from(offset).ok().and_then(|o| o.checked_add(1))) else { return Ok(Vec::new()) };
        let len = len.min(PAGE_BYTES) as i64;
        self.conn
            .query_row(&format!("SELECT substr(CAST({col} AS BLOB), ?2, ?3) FROM event WHERE seq = ?1"), params![seq, from, len], |r| {
                Ok(match r.get_ref(0)? {
                    ValueRef::Blob(b) | ValueRef::Text(b) => b.to_vec(),
                    _ => Vec::new(),
                })
            })
            .optional()
            .map(Option::unwrap_or_default)
    }

    /// The file's last `seq`.
    pub fn head(&self) -> rusqlite::Result<u64> {
        self.conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM event", [], |r| r.get::<_, i64>(0)).map(|h| h as u64)
    }
}
