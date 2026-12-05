//! The agent's output file, `<data>/agents/<agent id>/output.sqlite` (sidecar.md 4.1):
//! **[one-way]**, one per agent across its generations, written by its sidecar alone and read
//! by anyone through [`Reader`], read-only.
//!
//! Two tables. `event`: what the harness did and what the sidecar decided, in `seq` order,
//! which is the order of what the sidecar reports (D9); beside each row's mapped `body`, the
//! harness's frame as it came (`raw`, decision 98). `action`: the action record, one row per
//! request and generation in inputs.md 1.3's three states, keyed by both: an attempt and its
//! record are of one generation (delivery.md B4), and a request an earlier generation read
//! and did not write is a later one's to write, under its own row. `outcome` is the request's
//! one outcome in that generation, set once (a later promotion aside): with `accepted` it is
//! "not written" and why, with `possibly_issued` "in doubt", with `done` what the harness
//! confirmed.
//!
//! A row is decoded in one place, [`crate::notice`]: what [`Reader::notices`] and
//! [`Reader::evidence`] read of the event rows comes through it.
//!
//! Each [`Tx`] is one committed transaction, `synchronous = FULL`: durable before the next
//! step begins (4.2). Nothing is ever deleted.

use std::path::Path;
use std::time::Duration;

use rusqlite::types::{ToSqlOutput, ValueRef};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::Value;

use crate::notice::{KINDS, notice_of};
use crate::protocol::{CloseOutcome, Done, How, ToDaemon, Unwritten};

/// The `format` this version writes and reads (`meta`). What a row means is part of it: 2
/// keys an action row by its request and its generation (B4). A file of any other format is
/// not opened for writing, and a reader reads nothing of it: it is unreadable (4.1).
pub const FORMAT: &str = "2";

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
";

/// The action record's table (4.2), by its schema text: a file's, and the daemon's own record
/// of its executions (`machine.sqlite`, sidecar.md 6.4) beside it.
pub const ACTION_TABLE: &str = "
CREATE TABLE IF NOT EXISTS action(id TEXT NOT NULL, generation INTEGER NOT NULL,
    kind TEXT NOT NULL, target TEXT NOT NULL, state TEXT NOT NULL,
    outcome TEXT, seq INTEGER, at TEXT NOT NULL, PRIMARY KEY(id, generation));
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
    /// The file's identity (`meta.file`), made with it: a `seq` is a position in this file,
    /// and a file made again in its place is another file (sidecar.md 3.5).
    pub file: String,
    /// The `seq` of this generation's first row, if it has one.
    pub first: Option<u64>,
    /// This generation's action rows: a request it has a row for is never written again
    /// (4.4); an earlier generation's rows are that generation's. `target` only where it may
    /// still be needed.
    pub actions: Vec<Action>,
    /// This generation's rows, in `seq` order, without their frames.
    pub rows: Vec<Row>,
    /// `(session, guide hash)` of every `launch` row, and every confirmed `prompt` row, that
    /// has a guide, in the order they came to be held: the last of a session is the guide it
    /// holds (14.1.3). A row that cannot be read is none of them (B3).
    pub guides: Vec<(String, String)>,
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
/// Makes the file's identity unless it has one: 128 random bits, by SQLite's own source.
const IDENTITY: &str = "INSERT OR IGNORE INTO meta(key, value) VALUES ('file', lower(hex(randomblob(16))))";

/// The file's identity; empty for a file that has none (it was never opened for writing by a
/// sidecar that makes one).
fn identity(conn: &Connection) -> rusqlite::Result<String> {
    Ok(conn.query_row("SELECT value FROM meta WHERE key = 'file'", [], |r| r.get::<_, String>(0)).optional()?.unwrap_or_default())
}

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
            Some(_) => {}
            None => {
                let tx = conn.unchecked_transaction()?;
                tx.execute_batch(SCHEMA)?;
                tx.execute_batch(ACTION_TABLE)?;
                tx.execute("INSERT OR IGNORE INTO meta(key, value) VALUES ('format', ?1)", [FORMAT])?;
                tx.commit()?;
            }
        }
        // Its identity, made once with the file (or for a file made before there was one).
        conn.execute(IDENTITY, [])?;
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
                 ON CONFLICT(id, generation) DO UPDATE SET state = excluded.state, outcome = excluded.outcome, seq = excluded.seq, at = excluded.at",
            )?;
            let mut later = t.prepare_cached("UPDATE action SET state = ?3, outcome = ?4, seq = ?5, at = ?6 WHERE id = ?1 AND generation = ?2")?;
            for a in &tx.actions {
                let outcome = a.outcome.as_ref().map(Value::to_string);
                match &a.target {
                    Some(target) => {
                        first.execute(params![a.id, a.generation, a.kind, target.to_string(), a.state.text(), outcome, a.seq.map(|s| s as i64), a.at])?;
                    }
                    None => {
                        if later.execute(params![a.id, a.generation, a.state.text(), outcome, a.seq.map(|s| s as i64), a.at])? != 1 {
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
    let file = identity(conn)?;
    let head: i64 = conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM event", [], |r| r.get(0))?;
    let first: Option<i64> = conn.query_row("SELECT MIN(seq) FROM event WHERE generation = ?1", [generation], |r| r.get(0))?;
    // This generation's rows alone; the request's own text only for what may still be
    // written, a request with no outcome.
    let mut stmt = conn.prepare(
        "SELECT id, generation, kind, CASE WHEN outcome IS NULL THEN target END, state, outcome, seq, at FROM action WHERE generation = ?1",
    )?;
    let actions = stmt.query_map([generation], action_of)?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut stmt = conn.prepare("SELECT seq, generation, turn, kind, at, body, NULL FROM event WHERE generation = ?1 ORDER BY seq")?;
    // A row that cannot be read is no row to replay (B3).
    let rows = stmt.query_map([generation], row_of)?.filter_map(Result::transpose).collect::<rusqlite::Result<Vec<_>>>()?;
    let guides = guides(conn)?;
    Ok(Loaded { head: head as u64, file, first: first.map(|f| f as u64), actions, rows, guides })
}

/// The guide each session holds, of every generation (14.1.3): a `launch` row's, and a
/// `prompt` row's once its `outcome` row confirms it, under the session its generation's
/// `launch` row names; in the order they came to be held. Every row is read by the file's
/// one reader ([`row_of`], [`notice_of`]): one that cannot be read says nothing of the
/// guide, and fails nothing (B3).
fn guides(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let text = |row: &Row, k: &str| row.body.get(k).and_then(Value::as_str).map(str::to_owned);
    let mut stmt = conn.prepare("SELECT seq, generation, turn, kind, at, body, NULL FROM event WHERE kind IN ('launch', 'prompt', 'outcome') ORDER BY seq")?;
    let mut sessions: std::collections::HashMap<u32, String> = Default::default();
    let mut guided: std::collections::HashMap<(u32, String), String> = Default::default();
    let mut out = Vec::new();
    for row in stmt.query_map([], row_of)? {
        let Some(row) = row? else { continue };
        match row.kind.as_str() {
            "launch" => {
                let Some(session) = text(&row, "session") else { continue };
                if let Some(g) = text(&row, "guide") {
                    out.push((session.clone(), g));
                }
                sessions.insert(row.generation, session);
            }
            "prompt" => {
                if let (Some(action), Some(g)) = (text(&row, "action"), text(&row, "guide")) {
                    guided.insert((row.generation, action), g);
                }
            }
            _ => {
                if let Some(ToDaemon::Outcome { action, how: How::Done(Done::Prompted { .. }), .. }) = notice_of(&row)
                    && let Some(session) = sessions.get(&row.generation)
                    && let Some(g) = guided.remove(&(row.generation, action))
                {
                    out.push((session.clone(), g));
                }
            }
        }
    }
    Ok(out)
}

/// An event row read whole (`seq, generation, turn, kind, at, body, raw`), or none when a
/// value of it is not of its column's type or range: an unreadable record, which gives
/// nothing (B3). An `Err` is the read itself failing.
fn row_of(r: &rusqlite::Row) -> rusqlite::Result<Option<Row>> {
    let raw: Option<Vec<u8>> = match r.get_ref(6)? {
        ValueRef::Text(t) | ValueRef::Blob(t) => Some(t.to_vec()),
        _ => None,
    };
    let Some((generation, turn, kind, at)) = header(r) else { return Ok(None) };
    let Ok(body) = r.get::<_, String>(5) else { return Ok(None) };
    Ok(Some(Row { seq: r.get::<_, i64>(0)? as u64, generation, turn, kind, at, body: serde_json::from_str(&body).unwrap_or(Value::String(body)), raw }))
}

/// A row's `generation, turn, kind, at` (columns 1 to 4), if each is of its type and range.
/// A value read from a row already stepped fails only so, never for the read itself.
fn header(r: &rusqlite::Row) -> Option<(u32, u32, String, String)> {
    Some((r.get(1).ok()?, r.get(2).ok()?, r.get(3).ok()?, r.get(4).ok()?))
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
    /// The identity of the file read: the `seq`s are positions in it.
    pub file: String,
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
    /// Only the rows of this generation.
    pub generation: Option<u32>,
    /// Also the harness's frames: `raw` on each row and the `frame` rows, whose bytes then
    /// count toward [`PAGE_BYTES`] (decision 98). Without it neither is read.
    pub raw: bool,
}

impl Read {
    pub fn page(from: Page, limit: usize) -> Read {
        Read { from, limit, turn: None, kind: None, generation: None, raw: false }
    }
}

/// One entry of a page: a row, or a row too large to be in a page whole.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Row(Row),
    /// A row whose body (and frame, when asked) is larger than [`PAGE_BYTES`] alone: its
    /// place and its size; [`Reader::part`] reads it in pieces.
    Large { seq: u64, generation: u32, turn: u32, kind: String, at: String, body: usize, raw: usize },
    /// A row whose header or body is not of its column's type or range: its place alone. It
    /// gives nothing, and a position goes past it (B3).
    Unreadable { seq: u64 },
}

impl Item {
    pub fn seq(&self) -> u64 {
        match self {
            Item::Row(r) => r.seq,
            Item::Large { seq, .. } | Item::Unreadable { seq } => *seq,
        }
    }

    /// The row, when it came whole.
    pub fn row(&self) -> Option<&Row> {
        match self {
            Item::Row(r) => Some(r),
            Item::Large { .. } | Item::Unreadable { .. } => None,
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
}

impl Reader {
    /// Opens `path` read-only; it is never made here. Fails for a missing file, one this
    /// version cannot read, or a `format` it does not know: no writer changes a file's
    /// format, so a reader that opened a file reads it in that format to its end.
    pub fn open(path: &Path) -> rusqlite::Result<Reader> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        match format_of(&conn)? {
            Some(f) if f == FORMAT => Ok(Reader { conn }),
            other => Err(rusqlite::Error::InvalidColumnType(0, format!("format {other:?}"), rusqlite::types::Type::Text)),
        }
    }

    /// What the file at `path` shows of `action` in `generation` (4.2). A file or directory
    /// that cannot be read is [`Evidence::Unreadable`]: a value, never an error dropped.
    pub fn evidence_at(path: &Path, generation: u32, action: &str) -> Evidence {
        match Reader::open(path) {
            Ok(r) => r.evidence(generation, action),
            Err(_) => Evidence::Unreadable,
        }
    }

    /// What this file shows of `action` in `generation` (4.2): from that generation's action
    /// row, and the `used` row that says the model's output followed its echo. The one
    /// reader of an action row.
    pub fn evidence(&self, generation: u32, action: &str) -> Evidence {
        let found = self
            .conn
            .query_row("SELECT id, generation, kind, NULL, state, outcome, seq, at FROM action WHERE id = ?1 AND generation = ?2", params![action, generation], action_of)
            .optional();
        let a = match found {
            Err(_) => return Evidence::Unreadable,
            Ok(Some(a)) => a,
            Ok(None) => return Evidence::NoMark(None),
        };
        if a.kind == "close" && a.state == Step::Done {
            return match a.outcome.as_ref().and_then(CloseOutcome::from_record) {
                Some(outcome) => Evidence::Closed(outcome),
                None => Evidence::Unreadable,
            };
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
            // Output counts only in the turn of the echo (decision 107): the join of a `used`
            // row to its echo is this row's. One that names another turn is evidence of nothing.
            How::Done(Done::Prompted { turn }) => match self.used(generation, action, turn) {
                Err(_) => Evidence::Unreadable,
                Ok(true) => Evidence::Output { turn },
                Ok(false) => Evidence::Echo { turn },
            },
            How::InDoubt(_) => Evidence::Marked,
            how => Evidence::Done(how),
        }
    }

    /// Whether `generation` has a `used` row of `action` in `turn`, read whole: the rows
    /// that match the whole identity. A row that reads whole and matches another one, or
    /// that does not read whole, is evidence of nothing and does not end the search.
    fn used(&self, generation: u32, action: &str, turn: u32) -> rusqlite::Result<bool> {
        let mut stmt = self.conn.prepare_cached("SELECT seq, generation, turn, kind, at, body, NULL FROM event WHERE kind = 'used' AND generation = ?1 ORDER BY seq")?;
        for row in stmt.query_map([generation], row_of)? {
            if let Some(ToDaemon::Used { action: a, turn: t, .. }) = row?.as_ref().and_then(notice_of)
                && a == action
                && t == turn
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The file's identity (`meta.file`); empty for a file that has none.
    pub fn file(&self) -> rusqlite::Result<String> {
        identity(&self.conn)
    }

    /// The notices of `generation`'s rows above `after`, as the sidecar would have sent them
    /// (3.3, 4.3), for a generation known dead, whose sidecar can send nothing more (4.2 step
    /// 1). Read through the bounded page of section 7, rows and bytes: at most `limit` rows
    /// (and [`PAGE_ROWS`]) are looked at. A row larger than a page whole gives its notice
    /// alone, read whole, first in its page; one of a kind that has no notice is passed
    /// unread. A row that cannot be read whole, its header or its body, gives no notice, and
    /// `last` goes past it. An `Err` is the read itself failing.
    pub fn notices(&self, generation: u32, after: u64, limit: usize) -> rusqlite::Result<Notices> {
        let page = self.read(&Read { generation: Some(generation), ..Read::page(Page::After(after), limit) })?;
        let mut out = Notices { file: self.file()?, ..Notices::default() };
        for (i, item) in page.into_iter().enumerate() {
            let row = match item {
                Item::Row(row) => row,
                Item::Unreadable { seq } => {
                    out.last = Some(seq);
                    continue;
                }
                Item::Large { seq, kind, .. } if !KINDS.contains(&kind.as_str()) => {
                    out.last = Some(seq);
                    continue;
                }
                Item::Large { .. } if i > 0 => break,
                Item::Large { seq, .. } => {
                    let row = self.conn.query_row("SELECT seq, generation, turn, kind, at, body, NULL FROM event WHERE seq = ?1", [seq as i64], row_of)?;
                    out.last = Some(seq);
                    out.notices.extend(row.as_ref().and_then(notice_of));
                    break;
                }
            };
            out.last = Some(row.seq);
            out.notices.extend(notice_of(&row));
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
        // One snapshot for the page. Ended when the read returns.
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
        let (raw_len, raw_col) = if q.raw { ("COALESCE(length(CAST(raw AS BLOB)), 0)", "raw") } else { ("0", "NULL") };
        let sql = format!(
            "SELECT seq, generation, turn, kind, at, length(CAST(body AS BLOB)), {raw_len},
                    CASE WHEN length(CAST(body AS BLOB)) + {raw_len} <= ?3 THEN body END,
                    CASE WHEN ?4 AND length(CAST(body AS BLOB)) + {raw_len} <= ?3 THEN {raw_col} END
             FROM event
             WHERE seq {cmp} ?1 AND (?5 IS NULL OR turn = ?5) AND (?6 IS NULL OR kind = ?6) AND (?7 IS NULL OR generation = ?7) AND (?4 OR kind <> '{FRAME}')
             ORDER BY seq {order} LIMIT ?2"
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let mut rows = stmt.query(params![at, limit, PAGE_BYTES as i64, q.raw, q.turn, q.kind, q.generation])?;
        let mut out = Vec::new();
        let mut bytes = 0usize;
        while let Some(r) = rows.next()? {
            let seq = r.get::<_, i64>(0)? as u64;
            let Some((generation, turn, kind, at)) = header(r) else {
                out.push(Item::Unreadable { seq });
                continue;
            };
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
            let Ok(body) = r.get::<_, String>(7) else {
                out.push(Item::Unreadable { seq });
                continue;
            };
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
    /// A position beyond any row's or an offset beyond SQLite's range gives nothing.
    pub fn part(&self, seq: u64, part: Part, offset: usize, len: usize) -> rusqlite::Result<Vec<u8>> {
        let col = match part {
            Part::Body => "body",
            Part::Raw => "raw",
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

    /// What `generation`'s `launch` row says that a sweep needs (4.3, 6.4): the harness, its
    /// version, the session and the boot its rows were recorded under; none when it has no
    /// such row.
    pub fn launched(&self, generation: u32) -> rusqlite::Result<Option<Launched>> {
        let body: Option<String> = self.conn.query_row("SELECT body FROM event WHERE generation = ?1 AND kind = 'launch' ORDER BY seq LIMIT 1", params![generation], |r| r.get(0)).optional()?;
        let Some(body) = body else { return Ok(None) };
        let v: Value = serde_json::from_str(&body).map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))?;
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        Ok(Some(Launched { harness: text("harness").unwrap_or_default(), version: text("version"), session: text("session").unwrap_or_default(), boot: text("boot") }))
    }

    /// Whether `generation` has a `stopped` row (6.4: with no `launch` row, it ended before it
    /// came up, ran no command, and its marker is all it left).
    pub fn stopped(&self, generation: u32) -> rusqlite::Result<bool> {
        self.conn.query_row("SELECT EXISTS(SELECT 1 FROM event WHERE generation = ?1 AND kind = 'stopped')", params![generation], |r| r.get(0))
    }

    /// `generation`'s recorded command processes (4.3): of each `tool` row that has all four
    /// of `pid`, `start`, `sid` and `leader`, those four, once per process. A row with fewer
    /// (one written before they were recorded) ties nothing and is not given. **A row that
    /// cannot be read, or whose numbers make no sense, is named in `incomplete`** (6.0, A4):
    /// what it recorded could not be looked for, and that is said, never skipped.
    pub fn commands(&self, generation: u32) -> rusqlite::Result<Commands> {
        let mut st = self.conn.prepare("SELECT seq, body FROM event WHERE generation = ?1 AND kind = 'tool' ORDER BY seq")?;
        let bodies = st.query_map(params![generation], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Commands::default();
        for b in bodies {
            let (seq, body) = b?;
            let damaged = |why: &str| format!("the tool row {seq} of generation {generation} {why}");
            let v = match serde_json::from_str::<Value>(&body) {
                Ok(v) if v.is_object() => v,
                _ => {
                    out.incomplete.push(damaged("cannot be read"));
                    continue;
                }
            };
            // Absent: an older row. There and not a number of its kind: a damaged one.
            let n = |k: &str| v.get(k).map(Value::as_u64);
            let (pid, start, sid, leader) = (n("pid"), n("start"), n("sid"), n("leader"));
            if [pid, start, sid, leader].iter().any(|x| matches!(x, Some(None))) {
                out.incomplete.push(damaged("has a number that is not one"));
                continue;
            }
            let (Some(Some(pid)), Some(Some(start)), Some(Some(sid)), Some(Some(leader))) = (pid, start, sid, leader) else { continue };
            let (Ok(pid), Ok(sid)) = (u32::try_from(pid), u32::try_from(sid)) else {
                out.incomplete.push(damaged("names a pid or a session out of range"));
                continue;
            };
            let ran = Ran { pid, start, sid, leader };
            if !out.ran.contains(&ran) {
                out.ran.push(ran);
            }
        }
        Ok(out)
    }
}

/// A `launch` row, as a sweep reads it (4.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launched {
    pub harness: String,
    /// The version the harness reported (14.1.3): a second marker is a finding of one
    /// version. None when it reported none.
    pub version: Option<String>,
    pub session: String,
    /// None in a row written before the boot was recorded, or when it could not be read:
    /// then nothing that generation recorded ties anything.
    pub boot: Option<String>,
}

/// A generation's recorded command processes, and what of its rows could not be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Commands {
    pub ran: Vec<Ran>,
    pub incomplete: Vec<String>,
}

/// A recorded command's process (4.3): its pid and start, its session and that session's
/// leader's start, read when the process was under the harness.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    pub pid: u32,
    pub start: u64,
    pub sid: u32,
    pub leader: u64,
}
