//! The agent's output file, `<data>/agents/<agent id>/output.sqlite` (sidecar.md 4.1):
//! **[one-way]**, one per agent across its generations, written by its sidecar alone and read
//! by anyone through [`Reader`], read-only.
//!
//! `meta`: the format and the file's identity.
//! `event`: what the harness did and what the sidecar decided, in `seq` order,
//! which is the order of what the sidecar reports (D9); beside each row's mapped `body`, the
//! harness's frame as it came (`raw`, decision 98), compressed in format 4. `entry`: one row
//! per delivery of the agent, across its starts, in the three states of 4.2 (written by
//! [`Tx::entries`]).
//!
//! A row is decoded in one place, [`crate::notice`]: what the sidecar sends of the event rows
//! comes through it.
//!
//! Each [`Tx`] is one committed transaction, `synchronous = FULL`: durable before the next
//! step begins (4.2). Nothing is ever deleted.

use std::path::Path;
use std::time::Duration;

use rusqlite::types::{ToSqlOutput, ValueRef};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::Deserialize;
use serde_json::Value;

use crate::host::LINE;

/// The `format` (`meta`) a new file is made in. What a row means is part of it (4.1).
pub const FORMAT: &str = "4";

/// The formats this version writes and reads. A file keeps its own to its end. One of any
/// other is not opened for writing, and a reader reads nothing of it: it is unreadable (4.1).
#[derive(Clone, Copy, PartialEq)]
enum Format {
    /// `raw` is the frame as it came.
    Three,
    /// `raw` is the frame compressed, a BLOB, or as it came, TEXT, when that is no larger;
    /// `raw_size` is its bytes as they came.
    Four,
}

impl Format {
    /// Of the file `conn` is on; none when there is nothing in it yet. Asked before anything of
    /// the file that only one format has.
    fn of(conn: &Connection) -> Result<Option<Format>, OpenError> {
        // Asked first: a new file gets its tables and its format in one transaction, so one that
        // has the first by now has the second too.
        if conn.query_row("SELECT NOT EXISTS(SELECT 1 FROM sqlite_master)", [], |r| r.get(0))? {
            return Ok(None);
        }
        match format_of(conn)? {
            None => Err(OpenError::NoFormat),
            Some(f) if f == "3" => Ok(Some(Format::Three)),
            Some(f) if f == FORMAT => Ok(Some(Format::Four)),
            Some(f) => Err(OpenError::Format(f)),
        }
    }

    /// The bytes of a row's frame as it came, in SQL: 0 for none, -1 when what is kept cannot
    /// be it. Neither a length nor a type reads any of the frame.
    fn sent(self) -> String {
        match self {
            Format::Three => "COALESCE(octet_length(raw), 0)".into(),
            Format::Four => format!("CASE WHEN typeof(raw) = 'null' AND typeof(raw_size) = 'null' THEN 0
                WHEN typeof(raw_size) = 'integer' AND raw_size <= {LINE}
                    AND (typeof(raw) = 'text' AND octet_length(raw) = raw_size
                        OR typeof(raw) = 'blob' AND octet_length(raw) BETWEEN 1 AND raw_size - 1) THEN raw_size
                ELSE -1 END"),
        }
    }

    /// The frame of `size` bytes ([`Format::sent`]) that is kept as `raw`: `Ok(None)` for
    /// none, `Err` for a compressed one that does not give these bytes and end there.
    fn frame(self, raw: ValueRef<'_>, size: usize) -> Result<Option<Vec<u8>>, ()> {
        match raw {
            ValueRef::Blob(b) if self == Format::Four => unpack(b, size).map(Some).ok_or(()),
            ValueRef::Text(b) | ValueRef::Blob(b) => Ok(Some(b.to_vec())),
            _ => Ok(None),
        }
    }
}

/// `raw` as one zstd frame with its checksum, when that is smaller. Anything that keeps it from
/// being made leaves the frame as it came.
fn pack(raw: &[u8]) -> Option<Vec<u8>> {
    let mut zstd = zstd::bulk::Compressor::new(3).ok()?;
    zstd.include_checksum(true).ok()?;
    zstd.compress(raw).ok().filter(|packed| packed.len() < raw.len())
}

/// The `size` bytes `packed` holds: never more are made. `decompress` takes several frames in a
/// row, so that there is one, and nothing behind it, is asked first.
fn unpack(packed: &[u8], size: usize) -> Option<Vec<u8>> {
    if zstd::zstd_safe::find_frame_compressed_size(packed) != Ok(packed.len()) {
        return None;
    }
    zstd::bulk::decompress(packed, size).ok().filter(|raw| raw.len() == size)
}

/// A page of rows is at most this many rows (section 7)...
pub const PAGE_ROWS: usize = 500;
/// ...and at most this many bytes of bodies (and of frames, when they are asked for).
pub const PAGE_BYTES: usize = 4 * 1024 * 1024;

/// The kind of a row that only holds a frame the adapter made no event of (4.3).
pub const FRAME: &str = "frame";

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS event(seq INTEGER PRIMARY KEY AUTOINCREMENT,
    generation INTEGER NOT NULL, turn INTEGER NOT NULL,
    kind TEXT NOT NULL, at TEXT NOT NULL, raw_size INTEGER, body TEXT NOT NULL,
    raw TEXT);
CREATE INDEX IF NOT EXISTS event_turn ON event(turn, seq);
CREATE INDEX IF NOT EXISTS event_kind ON event(kind, seq);
CREATE INDEX IF NOT EXISTS event_item ON event(iif(json_valid(body), json_extract(body, '$.item'), NULL), generation, seq) WHERE kind = 'tool';
CREATE TABLE IF NOT EXISTS entry(id TEXT PRIMARY KEY, kind TEXT NOT NULL, what TEXT,
    order_no INTEGER NOT NULL, no INTEGER NOT NULL, void INTEGER NOT NULL,
    state TEXT NOT NULL, result TEXT, reason TEXT, generation INTEGER, turn INTEGER,
    at TEXT NOT NULL);
";

/// One event row (4.3). `body` is JSON; `raw` is the harness's frame as it came, its bytes
/// as they were (4.1), or none.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Row {
    pub seq: u64,
    pub generation: u32,
    pub turn: u32,
    pub kind: String,
    pub at: String,
    pub body: Value,
    pub raw: Option<Vec<u8>>,
}

/// What a delivery asks of the harness: the kind of its entry (4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Prompt,
    Stop,
    Answer,
    Close,
}

/// What a delivery asks, as its `what` is spelled (sidecar.md 3.4) **[one-way]**. It is
/// decoded where it comes in, at a delivery's arrival and at the file's load, and an entry
/// that is not ended holds it so.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// `asked_for`: the start in which the agent asked, without waiting, what this answers
    /// (delivery.md section 5). A data service from before it says nothing of it.
    Prompt { text: String, asked_for: Option<u32> },
    Stop { generation: u32, turn: u32 },
    Answer { generation: u32, request: u64, answer: Value },
    Close { generation: u32 },
}

impl What {
    /// `what` as an entry of `kind` reads it: none when it is not that kind's spelling.
    pub fn of(kind: EntryKind, what: &Value) -> Option<What> {
        let w = What::deserialize(what).ok()?;
        let of = match w {
            What::Prompt { .. } => EntryKind::Prompt,
            What::Stop { .. } => EntryKind::Stop,
            What::Answer { .. } => EntryKind::Answer,
            What::Close { .. } => EntryKind::Close,
        };
        (of == kind).then_some(w)
    }

    /// The start a stop, an answer or a close names; a message names none (delivery.md R7).
    pub fn start(&self) -> Option<u32> {
        match self {
            What::Prompt { .. } => None,
            What::Stop { generation, .. } | What::Answer { generation, .. } | What::Close { generation } => Some(*generation),
        }
    }
}

/// Why an entry ended `not_done` (delivery.md section 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotDone {
    Refused,
    NoOutput,
    TurnEnded,
    RequestEnded,
    CannotRead,
}

/// What an ended entry came to (delivery.md section 4): only `not_done` has a reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryResult {
    Effect,
    NotDone(NotDone),
    Unknown,
    TakenBack,
}

/// An entry's state (4.2): an ended one has its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryState {
    Todo,
    Begun,
    Ended(EntryResult),
}

/// One entry of the file (4.1): one delivery of the agent, whatever start wrote it.
/// `generation` and `turn` are set when it is begun, kept at its end, emptied when it is put
/// back to do; `what`, the content as given, is none once it is ended (decision 178).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The delivery's id.
    pub id: String,
    pub kind: EntryKind,
    /// What it asks, of its kind: held exactly while it is not ended. Only what reads is
    /// held: a delivery whose `what` does not read is ended when it comes (3.4), and a file
    /// whose entry not ended does not read is not loaded ([`Writer::open`]).
    pub what: Option<What>,
    /// The two numbers of the order (delivery.md R4).
    pub order_no: u32,
    pub no: i64,
    /// Taken back.
    pub void: bool,
    pub state: EntryState,
    pub generation: Option<u32>,
    pub turn: Option<u32>,
    pub at: String,
}

/// One write of an entry, in a [`Tx`]. Each changes exactly one row, or the transaction
/// fails: the core is the file's only writer, so an entry made twice, begun when it is not to
/// do, put back when it is not begun, ended twice or taken back twice is a bug of ours, and
/// it stops the sidecar where it happens.
#[derive(Clone, Debug, PartialEq)]
pub enum EntryWrite {
    /// A delivery with no entry: its entry, to do (4.2 step 1).
    Make { id: String, kind: EntryKind, what: Value, order_no: u32, no: i64, void: bool, at: String },
    /// To do → begun, in this start and span (step 2).
    Begin { id: String, generation: u32, turn: u32, at: String },
    /// Begun → to do again (8.2): `generation` and `turn` emptied.
    PutBack { id: String, at: String },
    /// To do or begun → ended with its result (step 4); `what` cleared.
    End { id: String, result: EntryResult, at: String },
    /// Taken back.
    Void { id: String, at: String },
}

/// One transaction: event rows (inserted with the `seq` the core gave them), then entry
/// writes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tx {
    pub rows: Vec<Row>,
    pub entries: Vec<EntryWrite>,
}

impl Entry {
    /// What an entry that is not ended asks.
    pub fn asks(&self) -> &What {
        self.what.as_ref().expect("an entry not ended holds what it asks: it is decoded where it comes in")
    }
}

impl Tx {
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.entries.is_empty()
    }
}

impl EntryKind {
    /// The kind as the file and a delivery spell it.
    pub fn text(self) -> &'static str {
        match self {
            EntryKind::Prompt => "prompt",
            EntryKind::Stop => "stop",
            EntryKind::Answer => "answer",
            EntryKind::Close => "close",
        }
    }

    pub fn parse(s: &str) -> Option<EntryKind> {
        Some(match s {
            "prompt" => EntryKind::Prompt,
            "stop" => EntryKind::Stop,
            "answer" => EntryKind::Answer,
            "close" => EntryKind::Close,
            _ => return None,
        })
    }
}

impl NotDone {
    /// The reason as the file and an `entry` spell it (sidecar.md 3.3).
    pub fn text(self) -> &'static str {
        match self {
            NotDone::Refused => "refused",
            NotDone::NoOutput => "no_output",
            NotDone::TurnEnded => "turn_ended",
            NotDone::RequestEnded => "request_ended",
            NotDone::CannotRead => "cannot_read",
        }
    }

    fn parse(s: &str) -> Option<NotDone> {
        Some(match s {
            "refused" => NotDone::Refused,
            "no_output" => NotDone::NoOutput,
            "turn_ended" => NotDone::TurnEnded,
            "request_ended" => NotDone::RequestEnded,
            "cannot_read" => NotDone::CannotRead,
            _ => return None,
        })
    }
}

impl EntryResult {
    /// The `result` and `reason` columns.
    fn columns(self) -> (&'static str, Option<&'static str>) {
        match self {
            EntryResult::Effect => ("effect", None),
            EntryResult::NotDone(r) => ("not_done", Some(r.text())),
            EntryResult::Unknown => ("unknown", None),
            EntryResult::TakenBack => ("taken_back", None),
        }
    }

    fn parse(result: &str, reason: Option<&str>) -> Option<EntryResult> {
        Some(match (result, reason) {
            ("effect", None) => EntryResult::Effect,
            ("not_done", Some(r)) => EntryResult::NotDone(NotDone::parse(r)?),
            ("unknown", None) => EntryResult::Unknown,
            ("taken_back", None) => EntryResult::TakenBack,
            _ => return None,
        })
    }
}

/// What the file holds when a sidecar opens it, for its generation.
#[derive(Clone, Debug, Default)]
pub struct Loaded {
    /// The last `seq`, 0 for an empty file.
    pub head: u64,
    /// The file's identity (`meta.file`), made with it: a `seq` is a position in this file,
    /// and a file made again in its place is another file (sidecar.md 3.5).
    pub file: String,
    /// The `seq` of this generation's first row, if it has one.
    pub first: Option<u64>,
    /// Every entry of the file, whatever start wrote it (4.1), in the order of delivery.md R4.
    pub entries: Vec<Entry>,
    /// This generation's rows, in `seq` order, without their frames.
    pub rows: Vec<Row>,
    /// The guide (its hash) the session this generation resumes holds, as the file recorded
    /// it: the last `prompt` row of a message whose entry ended `effect` in that start, or
    /// the `launch` row, of that session, that has one (14.1.3). None with no session to
    /// resume. A row that cannot be read is none of them (B3).
    pub guide: Option<String>,
    /// The session this generation was asked to resume was created by a generation of this
    /// file (its `launch` row records `resumed: false`) and no generation that ran it
    /// recorded taking input, so it is not resumed (5.1). False for a session
    /// this file did not create.
    pub fresh: bool,
}

/// Why the file could not be opened.
#[derive(Debug)]
pub enum OpenError {
    /// The writer has not yet committed the schema and format.
    NotReady,
    /// A `format` this version does not know: not opened for writing, and not written to.
    Format(String),
    /// Tables and no `format`: no new file, and nothing says how to read it. Not written to.
    NoFormat,
    Sqlite(rusqlite::Error),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::NotReady => f.write_str("the output file has no format yet"),
            OpenError::Format(v) => write!(f, "the output file has format {v}, which this version does not know"),
            OpenError::NoFormat => f.write_str("the output file has tables and no format"),
            OpenError::Sqlite(e) => write!(f, "the output file cannot be opened: {e}"),
        }
    }
}

impl std::error::Error for OpenError {}

impl From<rusqlite::Error> for OpenError {
    fn from(e: rusqlite::Error) -> Self {
        OpenError::Sqlite(e)
    }
}

/// Makes the file's identity unless it has one: 128 random bits, by SQLite's own source.
const IDENTITY: &str = "INSERT OR IGNORE INTO meta(key, value) VALUES ('file', lower(hex(randomblob(16))))";

/// The file's identity; empty for a file that has none (it was never opened for writing by a
/// sidecar that makes one).
fn identity(conn: &Connection) -> rusqlite::Result<String> {
    Ok(conn.query_row("SELECT value FROM meta WHERE key = 'file'", [], |r| r.get::<_, String>(0)).optional()?.unwrap_or_default())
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
    format: Format,
}

impl Writer {
    /// Opens (or makes) the file and reads what the sidecar of `generation` needs of it, for
    /// a generation that resumes no session ([`Writer::resuming`]).
    pub fn open(path: &Path, generation: u32) -> Result<(Writer, Loaded), OpenError> {
        Writer::resuming(path, generation, None)
    }

    /// Opens (or makes) the file and reads what the sidecar of `generation` needs of it,
    /// `resume` the session it resumes, if any. An existing file's `format` is read first, on
    /// a read-only connection: one this version does not know, or none in a file with tables, is
    /// refused before anything is done to the file, its journal mode included (4.1).
    pub fn resuming(path: &Path, generation: u32, resume: Option<&str>) -> Result<(Writer, Loaded), OpenError> {
        if path.exists() {
            let ro = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
            Format::of(&ro)?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        #[cfg(target_os = "macos")]
        conn.pragma_update(None, "checkpoint_fullfsync", true)?;
        let format = match Format::of(&conn)? {
            Some(f) => f,
            None => {
                let tx = conn.unchecked_transaction()?;
                tx.execute_batch(SCHEMA)?;
                tx.execute("INSERT OR IGNORE INTO meta(key, value) VALUES ('format', ?1)", [FORMAT])?;
                tx.commit()?;
                Format::Four
            }
        };
        // Its identity, made once with the file (or for a file made before there was one).
        conn.execute(IDENTITY, [])?;
        let loaded = load(&conn, generation, resume)?;
        Ok((Writer { conn, format }, loaded))
    }

    /// Commits one transaction: durable when this returns `Ok`.
    pub fn commit(&mut self, tx: &Tx) -> rusqlite::Result<()> {
        let t = self.conn.transaction()?;
        {
            let four = self.format == Format::Four;
            let mut ins = t.prepare_cached(if four {
                "INSERT INTO event(seq, generation, turn, kind, at, body, raw, raw_size) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"
            } else {
                "INSERT INTO event(seq, generation, turn, kind, at, body, raw) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
            })?;
            for r in &tx.rows {
                let raw = r.raw.as_deref();
                let packed = raw.filter(|_| four).and_then(pack);
                let kept: &dyn rusqlite::ToSql = match &packed {
                    Some(p) => p,
                    None => &raw.map(Text),
                };
                let values = params![r.seq as i64, r.generation, r.turn, r.kind, r.at, r.body.to_string(), kept, raw.map(<[u8]>::len)];
                ins.execute(&values[..if four { 8 } else { 7 }])?;
            }
            for e in &tx.entries {
                write_entry(&t, e)?;
            }
        }
        t.commit()
    }
}

/// One entry write, which changes exactly one row (see [`EntryWrite`]).
fn write_entry(t: &rusqlite::Transaction<'_>, e: &EntryWrite) -> rusqlite::Result<()> {
    let changed = match e {
        EntryWrite::Make { id, kind, what, order_no, no, void, at } => t
            .prepare_cached("INSERT INTO entry(id, kind, what, order_no, no, void, state, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'todo', ?7)")?
            .execute(params![id, kind.text(), what.to_string(), order_no, no, void, at])?,
        EntryWrite::Begin { id, generation, turn, at } => t
            .prepare_cached("UPDATE entry SET state = 'begun', generation = ?2, turn = ?3, at = ?4 WHERE id = ?1 AND state = 'todo'")?
            .execute(params![id, generation, turn, at])?,
        EntryWrite::PutBack { id, at } => t
            .prepare_cached("UPDATE entry SET state = 'todo', generation = NULL, turn = NULL, at = ?2 WHERE id = ?1 AND state = 'begun'")?
            .execute(params![id, at])?,
        EntryWrite::End { id, result, at } => {
            let (result, reason) = result.columns();
            t.prepare_cached("UPDATE entry SET state = 'ended', result = ?2, reason = ?3, what = NULL, at = ?4 WHERE id = ?1 AND state IN ('todo', 'begun')")?
                .execute(params![id, result, reason, at])?
        }
        EntryWrite::Void { id, at } => t.prepare_cached("UPDATE entry SET void = 1, at = ?2 WHERE id = ?1 AND void = 0")?.execute(params![id, at])?,
    };
    match changed {
        1 => Ok(()),
        n => Err(rusqlite::Error::StatementChangedRows(n)),
    }
}

/// An entry row (`id, kind, what, order_no, no, void, state, result, reason, generation, turn,
/// at`). The core is its only writer: a value no write of [`EntryWrite`] makes is a fault.
fn entry_of(r: &rusqlite::Row) -> rusqlite::Result<Entry> {
    let bad = |i: usize, what: &str| rusqlite::Error::InvalidColumnType(i, what.into(), rusqlite::types::Type::Text);
    let kind: String = r.get(1)?;
    let what: Option<String> = r.get(2)?;
    let state: String = r.get(6)?;
    let result: Option<String> = r.get(7)?;
    let reason: Option<String> = r.get(8)?;
    let state = match (state.as_str(), result.as_deref()) {
        ("todo", None) => EntryState::Todo,
        ("begun", None) => EntryState::Begun,
        ("ended", Some(result)) => EntryState::Ended(EntryResult::parse(result, reason.as_deref()).ok_or_else(|| bad(7, "result"))?),
        _ => return Err(bad(6, "state")),
    };
    let kind = EntryKind::parse(&kind).ok_or_else(|| bad(1, "kind"))?;
    // Held exactly while not ended, and of its kind: the core made it only of a `what` that
    // read, and an end clears it.
    let what = match (state, what) {
        (EntryState::Ended(_), None) => None,
        (EntryState::Todo | EntryState::Begun, Some(w)) => Some(serde_json::from_str(&w).ok().and_then(|v| What::of(kind, &v)).ok_or_else(|| bad(2, "what"))?),
        _ => return Err(bad(2, "what")),
    };
    Ok(Entry {
        id: r.get(0)?,
        kind,
        what,
        order_no: r.get(3)?,
        no: r.get(4)?,
        void: r.get(5)?,
        state,
        generation: r.get(9)?,
        turn: r.get(10)?,
        at: r.get(11)?,
    })
}

fn load(conn: &Connection, generation: u32, resume: Option<&str>) -> rusqlite::Result<Loaded> {
    let file = identity(conn)?;
    // Starts append in generation order. A new start has nothing to replay. An
    // unreadable generation proves nothing, so use the ordinary read then (B3).
    let (head, replay) = conn.query_row("SELECT seq, generation FROM event ORDER BY seq DESC LIMIT 1", [], |r| {
        Ok((r.get::<_, i64>(0)?, !matches!(r.get::<_, u32>(1), Ok(last) if last < generation)))
    }).optional()?.unwrap_or((0, false));
    // Every entry, whatever start wrote it: an entry is the agent's (4.1).
    let mut stmt = conn.prepare("SELECT id, kind, what, order_no, no, void, state, result, reason, generation, turn, at FROM entry ORDER BY order_no, no, id")?;
    let entries = stmt.query_map([], entry_of)?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut first = None;
    let mut rows = Vec::new();
    if replay {
        let mut stmt = conn.prepare("SELECT seq, generation, turn, kind, at, body, NULL FROM event WHERE generation = ?1 ORDER BY seq")?;
        let mut events = stmt.query([generation])?;
        while let Some(r) = events.next()? {
            // Even an unreadable row occupies a position, but it is not replayed (B3).
            if first.is_none() {
                first = Some(r.get::<_, i64>(0)? as u64);
            }
            if let Some(row) = row_of(r)? {
                rows.push(row);
            }
        }
    }
    let fresh = match resume {
        Some(session) => fresh(conn, session, &entries)?,
        None => false,
    };
    let guide = match resume {
        Some(session) if !fresh => guide(conn, session)?,
        _ => None,
    };
    Ok(Loaded { head: head as u64, file, first, entries, rows, guide, fresh })
}

/// Neither a prompt row nor its echo proves the session can be resumed (5.1).
/// Only model output or the end of the matching turn proves input was taken.
fn fresh(conn: &Connection, session: &str, entries: &[Entry]) -> rusqlite::Result<bool> {
    let mut launches = conn.prepare("SELECT seq, generation, turn, kind, at, body, NULL FROM event WHERE kind = 'launch' ORDER BY seq DESC")?;
    let mut created = false;
    let mut generations = std::collections::HashSet::new();
    for row in launches.query_map([], row_of)? {
        let Some(row) = row? else { continue };
        if row.body.get("session").and_then(Value::as_str) != Some(session) {
            continue;
        }
        generations.insert(row.generation);
        created |= row.body.get("resumed") == Some(&Value::Bool(false));
    }
    Ok(created && !entries.iter().any(|e| {
        e.kind == EntryKind::Prompt
            && matches!(e.state, EntryState::Ended(EntryResult::Effect | EntryResult::NotDone(NotDone::NoOutput)))
            && e.generation.is_some_and(|g| generations.contains(&g))
    }))
}

/// [`Reader::item`]'s read: its expression is `event_item`'s, so that the index answers it.
const ITEM_ROW: &str = "SELECT seq FROM event WHERE kind = 'tool' \
    AND iif(json_valid(body), json_extract(body, '$.item'), NULL) = ?1 AND generation = ?2 ORDER BY seq DESC LIMIT 1";

/// The rows [`guide`] reads, newest first: one arm a kind, each searched on `event_kind` and
/// merged, never a sort of every row of these kinds.
const GUIDE_ROWS: &str = "SELECT seq, generation, turn, kind, at, body, NULL FROM event WHERE kind = 'launch' \
    UNION ALL SELECT seq, generation, turn, kind, at, body, NULL FROM event WHERE kind = 'prompt' \
    ORDER BY seq DESC";

/// The guide `session` holds (14.1.3): of the generations that ran it, the newest that
/// recorded one, its last guided `prompt` row of a message whose entry ended `effect` in that
/// generation, else its `launch` row's. Read newest first, and no further back than that
/// answer: the rows of the two kinds alone, each kind in the order of its index, merged in
/// `seq` order (no sort, so the first rows come without the rest being read); a generation's
/// prompts before its `launch` row, which names its session. A guided prompt's entry is read
/// by its id, one row by its key. Every row is read by the file's one reader ([`row_of`]):
/// one that cannot be read says nothing of the guide, and fails nothing (B3).
fn guide(conn: &Connection, session: &str) -> rusqlite::Result<Option<String>> {
    let text = |row: &Row, k: &str| row.body.get(k).and_then(Value::as_str).map(str::to_owned);
    let mut stmt = conn.prepare(GUIDE_ROWS)?;
    let mut took = conn.prepare("SELECT EXISTS(SELECT 1 FROM entry WHERE id = ?1 AND result = 'effect' AND generation = ?2)")?;
    // Of each generation, the guide of its latest prompt that took effect, seen so far.
    let mut held: std::collections::HashMap<u32, String> = Default::default();
    for row in stmt.query_map([], row_of)? {
        let Some(row) = row? else { continue };
        match row.kind.as_str() {
            "launch" => {
                let prompted = held.remove(&row.generation);
                held.clear();
                if text(&row, "session").as_deref() == Some(session)
                    && let Some(g) = prompted.or_else(|| text(&row, "guide"))
                {
                    return Ok(Some(g));
                }
            }
            _ => {
                if !held.contains_key(&row.generation)
                    && let (Some(id), Some(g)) = (text(&row, "id"), text(&row, "guide"))
                    && took.query_row(params![id, row.generation], |r| r.get::<_, bool>(0))?
                {
                    held.insert(row.generation, g);
                }
            }
        }
    }
    Ok(None)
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
    Some((start_number(r)?, r.get(2).ok()?, r.get(3).ok()?, r.get(4).ok()?))
}

/// Zero means the agent has never started.
fn start_number(r: &rusqlite::Row) -> Option<u32> {
    r.get(1).ok().filter(|g| *g > 0)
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

/// A page as read (section 7): its entries, in `seq` order; **the `seq` the read looked up
/// to**, and the head in the same snapshot (the selected generation's, otherwise the file's).
///
/// `through` is the row the read passed last, shown or not: going on from it never skips a
/// row and never reads one twice. After a position: the last row passed, or the head when
/// the read reached the end, so a stretch of rows a page leaves out (the `frame` rows) is
/// passed once and gives a page with no rows and a position that moved. Before a position or
/// from the end: the first row passed, or 0 when the read reached the file's first row.
#[derive(Clone, Debug, PartialEq)]
pub struct Got {
    pub items: Vec<Item>,
    pub through: u64,
    pub head: u64,
}

/// One entry of a page: a row, or a row too large to be in a page whole.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Item {
    Row(Row),
    /// A row whose body (and frame, when asked) is larger than [`PAGE_BYTES`] alone: its
    /// place and its size; [`Reader::part`] reads it in pieces.
    Large { seq: u64, generation: u32, turn: u32, kind: String, at: String, body: usize, raw: usize },
    /// A row whose header or body is not of its column's type or range, or whose frame, when
    /// asked for, is not what the row says of it: its place alone. It gives nothing, and a
    /// position goes past it (B3).
    Unreadable { seq: u64, generation: Option<u32> },
}

impl Item {
    pub fn seq(&self) -> u64 {
        match self {
            Item::Row(r) => r.seq,
            Item::Large { seq, .. } | Item::Unreadable { seq, .. } => *seq,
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
    format: Format,
}

impl Reader {
    /// Opens `path` read-only, never through a link; it is never made here. Fails for a
    /// missing file, a link, one this version cannot read, or a `format` it does not know: no
    /// writer changes a file's format, so a reader that opened a file reads it in that format
    /// to its end.
    pub fn open(path: &Path) -> Result<Reader, OpenError> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        let format = Format::of(&conn)?.ok_or(OpenError::NotReady)?;
        Ok(Reader { conn, format })
    }

    /// The file's identity (`meta.file`); empty for a file that has none.
    pub fn file(&self) -> rusqlite::Result<String> {
        identity(&self.conn)
    }

    /// A bounded page of the mapped rows: at most `limit` (and [`PAGE_ROWS`]) rows and
    /// [`PAGE_BYTES`] of bodies; neither frames nor `frame` rows.
    pub fn page(&self, from: Page, limit: usize) -> rusqlite::Result<Got> {
        self.read(&Read::page(from, limit))
    }

    /// A bounded read (section 7). A row larger than the bound alone comes as
    /// [`Item::Large`], so the page stays within it and the reader can go on.
    pub fn read(&self, q: &Read) -> rusqlite::Result<Got> {
        // One snapshot for the page. Ended when the read returns.
        let _snapshot = self.conn.unchecked_transaction()?;
        let head = match q.generation {
            Some(g) => self.generation_head(g)?,
            None => self.head()?,
        };
        let limit = q.limit.clamp(1, PAGE_ROWS) as i64;
        // Positions beyond the largest `seq` SQLite holds: after one, nothing; before one,
        // every row.
        let (cmp, order, at) = match q.from {
            Page::After(s) if s >= MAX_SEQ => return Ok(Got { items: Vec::new(), through: s, head }),
            Page::After(s) => (">", "ASC", s as i64),
            Page::Before(s) if s > MAX_SEQ => ("<=", "DESC", i64::MAX),
            Page::Before(s) => ("<", "DESC", s as i64),
            Page::End => ("<=", "DESC", i64::MAX),
        };
        let (raw_len, raw_col) = if q.raw { (self.format.sent(), "raw") } else { ("0".into(), "NULL") };
        let sql = format!(
            "SELECT seq, generation, turn, kind, at, octet_length(body), {raw_len},
                    CASE WHEN octet_length(body) + {raw_len} <= ?3 THEN body END,
                    CASE WHEN ?4 AND {raw_len} BETWEEN 0 AND ?3 - octet_length(body) THEN {raw_col} END
             FROM event
             WHERE seq {cmp} ?1 AND (?5 IS NULL OR turn = ?5) AND (?6 IS NULL OR kind = ?6) AND (?7 IS NULL OR generation = ?7) AND (?4 OR kind <> '{FRAME}')
             ORDER BY seq {order} LIMIT ?2"
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        // One row past the limit, in the same snapshot: whether any remains that way.
        let mut rows = stmt.query(params![at, limit + 1, PAGE_BYTES as i64, q.raw, q.turn, q.kind, q.generation])?;
        let mut out = Vec::new();
        let mut bytes = 0usize;
        // Whether the read stopped before the end: a row the read selects remains past its
        // limit of rows, or of bytes.
        let mut stopped = false;
        let mut passed = 0i64;
        while let Some(r) = rows.next()? {
            passed += 1;
            if passed > limit {
                stopped = true;
                break;
            }
            let seq = r.get::<_, i64>(0)? as u64;
            let Some((generation, turn, kind, at)) = header(r) else {
                out.push(Item::Unreadable { seq, generation: start_number(r) });
                continue;
            };
            let unreadable = Item::Unreadable { seq, generation: Some(generation) };
            let body_len = r.get::<_, i64>(5)? as usize;
            let Ok(raw_len) = usize::try_from(r.get::<_, i64>(6)?) else {
                out.push(unreadable);
                continue;
            };
            let size = body_len + raw_len;
            if size > PAGE_BYTES {
                bytes += 64;
                out.push(Item::Large { seq, generation, turn, kind, at, body: body_len, raw: raw_len });
                continue;
            }
            if bytes + size > PAGE_BYTES {
                stopped = true;
                break;
            }
            bytes += size;
            let (Ok(body), Ok(raw)) = (r.get::<_, String>(7), self.format.frame(r.get_ref(8)?, raw_len)) else {
                out.push(unreadable);
                continue;
            };
            out.push(Item::Row(Row { seq, generation, turn, kind, at, body: serde_json::from_str(&body).unwrap_or(Value::String(body)), raw }));
        }
        let last = out.last().map(Item::seq);
        let through = match (q.from, stopped) {
            (_, true) => last.expect("a read stops only after a row it took"),
            (Page::After(s), false) => head.max(s),
            (Page::Before(_) | Page::End, false) => 0,
        };
        if !matches!(q.from, Page::After(_)) {
            out.reverse();
        }
        Ok(Got { items: out, through, head })
    }

    /// A piece of a row's body or frame: at most `len` bytes from `offset`, of the body as
    /// stored, of the frame as it came. A position beyond any row's or an offset beyond
    /// SQLite's range gives nothing.
    pub fn part(&self, seq: u64, part: Part, offset: usize, len: usize) -> rusqlite::Result<Vec<u8>> {
        let (Ok(seq), Some(from)) = (i64::try_from(seq), i64::try_from(offset).ok().and_then(|o| o.checked_add(1))) else { return Ok(Vec::new()) };
        let len = len.min(PAGE_BYTES);
        if part == Part::Raw {
            let whole = self.frame(seq)?.unwrap_or_default();
            return Ok(whole.get(offset..).map(|rest| rest[..len.min(rest.len())].to_vec()).unwrap_or_default());
        }
        self.conn
            .query_row("SELECT substr(CAST(body AS BLOB), ?2, ?3) FROM event WHERE seq = ?1", params![seq, from, len], |r| {
                Ok(match r.get_ref(0)? {
                    ValueRef::Blob(b) | ValueRef::Text(b) => b.to_vec(),
                    _ => Vec::new(),
                })
            })
            .optional()
            .map(Option::unwrap_or_default)
    }

    /// A row's frame, whole; none for no frame and for no row.
    fn frame(&self, seq: i64) -> rusqlite::Result<Option<Vec<u8>>> {
        let sent = self.format.sent();
        let mut q = self.conn.prepare_cached(&format!("SELECT {sent}, CASE WHEN {sent} >= 0 THEN raw END FROM event WHERE seq = ?1"))?;
        q.query_row([seq], |r| {
            let (size, raw) = (usize::try_from(r.get::<_, i64>(0)?), r.get_ref(1)?);
            size.map_err(drop).and_then(|size| self.format.frame(raw, size)).map_err(|()| {
                rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Blob, format!("the frame of row {seq} is damaged").into())
            })
        })
        .optional()
        .map(Option::flatten)
    }

    /// Last row of this start, including frames, or zero if it left none.
    pub fn generation_head(&self, generation: u32) -> rusqlite::Result<u64> {
        self.conn.query_row("SELECT COALESCE(MAX(seq), 0) FROM event WHERE generation=?1",
            [generation], |r| r.get::<_, i64>(0)).map(|h| h as u64)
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

    /// The item can fall after the first piece of a tool body. Select it by
    /// row number without bringing the whole body or an oversized item into the sender.
    pub fn tool_item(&self, seq: u64, max_bytes: usize) -> rusqlite::Result<Option<String>> {
        self.conn.query_row("SELECT CASE WHEN json_valid(body) THEN
            CASE WHEN json_type(body, '$.item')='text'
                AND length(CAST(json_extract(body, '$.item') AS BLOB)) <= ?2
                THEN json_extract(body, '$.item') END END
            FROM event WHERE seq=?1 AND kind='tool'", (seq as i64, max_bytes), |r| r.get(0))
    }

    /// The `seq` of the latest `tool` row of `item` in `generation`: one row by `event_item`
    /// (a file request names its item, whose row holds the change, 5.5; page.md 8.3). None
    /// when it has none. A body that is not JSON names no item (it is still stored: the index
    /// asks `json_valid` first).
    pub fn item(&self, generation: u32, item: &str) -> rusqlite::Result<Option<u64>> {
        self.conn.query_row(ITEM_ROW, params![item, generation], |r| r.get::<_, i64>(0)).optional().map(|s| s.map(|s| s as u64))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizing_large_bodies_and_frames_skips_overflow_pages() {
        use rusqlite::ffi;
        let dir = crate::testing::output_dir();
        let path = dir.path().join("output.sqlite");
        let (writer, _) = Writer::open(&path, 1).unwrap();
        // Keep overflow pages in the WAL. A direct read from the main file can bypass the cache.
        writer.conn.execute_batch("PRAGMA wal_autocheckpoint=0").unwrap();
        let text = "字".repeat(PAGE_BYTES / 3 + 1);
        writer.conn.execute("INSERT INTO event(generation, turn, kind, at, raw_size, body, raw)
            VALUES (1, 1, 'message', 't', ?1, ?2, ?2), (1, 1, 'message', 't', 7, '{}', ?2)", params![text.len(), &text]).unwrap();
        let reader = Reader::open(&path).unwrap();
        reader.conn.execute_batch("PRAGMA mmap_size=0; PRAGMA cache_size=32").unwrap();
        // The second row's frame is not of its size: told without reading it. Not asked for, as
        // by the sender, a frame is not read at all.
        let page = reader.read(&Read { raw: true, ..Read::page(Page::End, 2) }).unwrap();
        assert!(matches!(page.items.as_slice(), [Item::Large { body, raw, .. }, Item::Unreadable { seq: 2, .. }] if (*body, *raw) == (text.len(), text.len())));
        assert!(reader.part(2, Part::Raw, 0, 5).is_err());
        assert!(matches!(reader.page(Page::After(1), 1).unwrap().items.as_slice(), [Item::Row(Row { raw: None, .. })]));
        // Either value alone spans more than 32 pages even at 64 KiB per page.
        let misses = || {
            let mut n = 0;
            // SAFETY: this thread owns the connection and both counter outputs.
            let rc = unsafe { ffi::sqlite3_db_status(reader.conn.handle(), ffi::SQLITE_DBSTATUS_CACHE_MISS, &mut n, &mut 0, 1) };
            assert_eq!(rc, ffi::SQLITE_OK);
            n
        };
        let listing = misses();
        reader.conn.query_row("SELECT raw FROM event WHERE seq = 1", [], |r| r.get::<_, String>(0)).unwrap();
        let full = misses();
        assert!(listing < 32 && full > 32, "page misses: listing {listing}, frame {full}");
    }

    /// The largest frame is the line reader's largest line: one byte more is an error, however
    /// few bytes it is kept in.
    #[test]
    fn a_frame_above_the_bound_of_a_line_is_not_unpacked() {
        let dir = crate::testing::output_dir();
        let path = dir.path().join("output.sqlite");
        let (mut writer, _) = Writer::open(&path, 1).unwrap();
        for (seq, n) in [(1, LINE), (2, LINE + 1)] {
            let row = Row { seq, generation: 1, turn: 1, kind: "message".into(), at: "t".into(), body: Value::Null, raw: Some(vec![b'x'; n]) };
            writer.commit(&Tx { rows: vec![row], entries: vec![] }).unwrap();
        }
        let reader = Reader::open(&path).unwrap();
        let got = reader.read(&Read { raw: true, ..Read::page(Page::End, 2) }).unwrap().items;
        assert!(matches!(got[..], [Item::Large { raw: LINE, .. }, Item::Unreadable { seq: 2, .. }]), "{got:?}");
        assert_eq!(reader.part(1, Part::Raw, LINE - 2, 5).unwrap(), b"xx");
        assert!(reader.part(2, Part::Raw, 0, 5).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn writer_flushes_at_checkpoints_only() {
        let dir = tempfile::tempdir().unwrap();
        let (writer, _) = Writer::open(&dir.path().join("output.sqlite"), 1).unwrap();
        let get = |key| writer.conn.pragma_query_value(None, key, |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(get("checkpoint_fullfsync"), 1);
        assert_eq!(get("fullfsync"), 0);
        assert_eq!(get("synchronous"), 2);
    }

    #[test]
    fn every_reason_reads_back_as_it_is_spelled() {
        for n in [NotDone::Refused, NotDone::NoOutput, NotDone::TurnEnded, NotDone::RequestEnded, NotDone::CannotRead] {
            assert_eq!(NotDone::parse(n.text()), Some(n));
        }
    }

    /// Count SQLite instructions, independent of the machine and its load.
    fn steps_of<T>(path: &Path, read: impl FnOnce(&Connection) -> T) -> (T, u64) {
        unsafe extern "C" fn tick(n: *mut std::ffi::c_void) -> std::ffi::c_int {
            // SAFETY: the pointer is the counter below, alive while the handler is set.
            unsafe { *n.cast::<u64>() += 1 };
            0
        }
        let conn = Connection::open(path).unwrap();
        let mut steps = 0u64;
        // SAFETY: the handler is removed before the counter goes out of scope; the connection
        // is used on this thread only.
        unsafe { rusqlite::ffi::sqlite3_progress_handler(conn.handle(), 1, Some(tick), (&raw mut steps).cast()) };
        let got = read(&conn);
        unsafe { rusqlite::ffi::sqlite3_progress_handler(conn.handle(), 0, None, std::ptr::null_mut()) };
        (got, steps)
    }

    #[test]
    fn a_new_generation_does_not_scan_earlier_output() {
        let steps = |n: u32| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("output.sqlite");
            let (writer, _) = Writer::open(&path, 1).unwrap();
            writer.conn.execute("WITH RECURSIVE rows(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM rows WHERE i < ?1)
                INSERT INTO event(generation, turn, kind, at, body) SELECT 1, 1, 'message', 't', '{}' FROM rows", [n]).unwrap();
            let (loaded, steps) = steps_of(&path, |c| load(c, 2, None).unwrap());
            assert_eq!((loaded.head, loaded.first), (u64::from(n), None));
            assert!(loaded.rows.is_empty());
            steps
        };
        assert_eq!(steps(10), steps(2000));
    }

    #[test]
    fn an_unreadable_last_generation_does_not_skip_replay() {
        let dir = tempfile::tempdir().unwrap();
        let (writer, _) = Writer::open(&dir.path().join("output.sqlite"), 2).unwrap();
        let insert = "INSERT INTO event (generation, turn, kind, at, body) VALUES
            (1, 1, 'message', 't', '{}'),
            (2, 1, 'message', 't', '{}'),
            (2, 2, 'message', 't', '{}'),
            ('x', 3, 'message', 't', '{}')";
        writer.conn.execute_batch(insert).unwrap();
        let loaded = load(&writer.conn, 2, None).unwrap();
        assert_eq!((loaded.head, loaded.first), (4, Some(2)));
        assert_eq!(loaded.rows.iter().map(|row| row.seq).collect::<Vec<_>>(), [2, 3]);
    }

    /// A guided `prompt` row gives the session its guide only when its message's entry ended
    /// `effect` in the generation of the row: one begun and put back, one that ended
    /// otherwise, and one that took effect in another start, do not; the newest that did is
    /// the answer, before the `launch` row's.
    #[test]
    fn a_guided_prompt_counts_only_when_its_entry_took_effect_in_its_start() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let insert = |generation: u32, kind: &str, body: Value| {
            conn.execute("INSERT INTO event (generation, turn, kind, at, body) VALUES (?1, 0, ?2, 't', ?3)", params![generation, kind, body.to_string()]).unwrap();
        };
        let entry = |id: &str, result: Option<&str>, generation: Option<u32>| {
            let state = if result.is_some() { "ended" } else { "todo" };
            let reason = (result == Some("not_done")).then_some("no_output");
            conn.execute("INSERT INTO entry (id, kind, what, order_no, no, void, state, result, reason, generation, turn, at) VALUES (?1, 'prompt', NULL, 1000, 1, 0, ?2, ?3, ?4, ?5, 1, 't')", params![id, state, result, reason, generation]).unwrap();
        };
        insert(1, "launch", serde_json::json!({"session": "s", "guide": "g0"}));
        insert(1, "prompt", serde_json::json!({"id": "a", "text": "x", "guide": "g1"}));
        insert(1, "prompt", serde_json::json!({"id": "b", "text": "x", "guide": "g2"}));
        insert(1, "prompt", serde_json::json!({"id": "c", "text": "x", "guide": "g3"}));
        insert(1, "prompt", serde_json::json!({"id": "d", "text": "x", "guide": "g4"}));
        entry("a", Some("effect"), Some(1));
        entry("b", Some("not_done"), Some(1));
        entry("c", None, None);
        entry("d", Some("effect"), Some(2));
        assert_eq!(guide(&conn, "s").unwrap().as_deref(), Some("g1"));
        conn.execute("UPDATE entry SET result = 'unknown' WHERE id = 'a'", []).unwrap();
        assert_eq!(guide(&conn, "s").unwrap().as_deref(), Some("g0"));
        assert_eq!(guide(&conn, "other").unwrap(), None);
    }

    /// A prompt result in any generation of the session can prove it took input (5.1).
    #[test]
    fn a_session_created_here_is_fresh_until_a_prompt_result_proves_input() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("output.sqlite");
        drop(Writer::open(&path, 1).unwrap());
        let conn = Connection::open(&path).unwrap();
        let insert = |generation: u32, kind: &str, body: Value| {
            conn.execute("INSERT INTO event (generation, turn, kind, at, body) VALUES (?1, 0, ?2, 't', ?3)", params![generation, kind, body.to_string()]).unwrap();
        };
        let prompt = |generation, session: &str, result: &str, reason: Option<&str>| {
            insert(generation, "launch", serde_json::json!({"session": session, "resumed": false, "guide": "g1"}));
            insert(generation, "prompt", serde_json::json!({"id": session, "text": "x"}));
            conn.execute("INSERT INTO entry (id, kind, order_no, no, void, state, result, reason, generation, turn, at)
                          VALUES (?1, 'prompt', 1000, 1, 0, 'ended', ?2, ?3, ?4, 1, 't')", params![session, result, reason, generation]).unwrap();
        };
        prompt(1, "s1", "effect", None);
        insert(2, "launch", serde_json::json!({"session": "s1", "resumed": true}));
        insert(3, "launch", serde_json::json!({"session": "s3", "guide": "g3", "resumed": false}));
        insert(4, "launch", serde_json::json!({"session": "s3", "resumed": true}));
        // A `launch` row whose body is no object names nothing.
        conn.execute("INSERT INTO event (generation, turn, kind, at, body) VALUES (5, 0, 'launch', 't', 'not json')", []).unwrap();
        // A session that came from elsewhere: resumed here, no proof it took input here. Also one
        // whose row does not say how it began.
        insert(6, "launch", serde_json::json!({"session": "moved", "resumed": true}));
        insert(7, "launch", serde_json::json!({"session": "unsaid"}));
        prompt(8, "quiet", "not_done", Some("no_output"));
        prompt(9, "refused", "not_done", Some("refused"));
        prompt(10, "lost", "unknown", None);
        let loaded = |resume: Option<&str>| Writer::resuming(&path, 11, resume).unwrap().1;
        let s3 = loaded(Some("s3"));
        assert!(s3.fresh);
        assert_eq!(s3.guide, None, "a fresh session's guide is not read");
        let s1 = loaded(Some("s1"));
        assert!(!s1.fresh, "a prompt in an older generation of the session");
        assert_eq!(s1.guide.as_deref(), Some("g1"));
        assert!(!loaded(Some("quiet")).fresh);
        assert!(loaded(Some("refused")).fresh);
        assert!(loaded(Some("lost")).fresh);
        assert!(!loaded(Some("elsewhere")).fresh, "a session no launch row of this file names");
        assert!(!loaded(Some("moved")).fresh, "a session this file only resumed was not created here");
        assert!(!loaded(Some("unsaid")).fresh, "a row that does not say resumed: false creates nothing");
        assert!(!loaded(None).fresh);
    }

    /// The guide is read for the question the core asks, the session it resumes, newest
    /// first, and the read stops once that session is answered: an earlier generation's
    /// prompts, however many and however long, are not read when the answer is nearer, nor
    /// is the output after it. The same steps with 100 and with 2,000 earlier prompts of
    /// 2 KiB each, and with 10 and with 2,000 later output rows. The plan sorts nothing.
    #[test]
    fn the_guide_of_a_session_is_read_no_further_back_than_its_answer() {
        let steps = |earlier: usize, later: usize| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("output.sqlite");
            drop(Writer::open(&path, 1).unwrap());
            let mut c = Connection::open(&path).unwrap();
            let t = c.transaction().unwrap();
            let mut seq = 0;
            let mut insert = |generation: u32, kind: &str, body: String| {
                seq += 1;
                t.execute("INSERT INTO event (seq, generation, turn, kind, at, body) VALUES (?1, ?2, 0, ?3, 't', ?4)", params![seq, generation, kind, body]).unwrap();
            };
            let text = "x".repeat(2048);
            insert(1, "launch", r#"{"harness": "fake", "session": "s1", "guide": "g1"}"#.into());
            for i in 0..earlier {
                insert(1, "prompt", format!(r#"{{"id": "prompt:m{i}/human", "text": "{text}", "guide": "g1"}}"#));
            }
            insert(2, "launch", r#"{"harness": "fake", "session": "s2"}"#.into());
            insert(2, "prompt", format!(r#"{{"id": "prompt:n1/human", "text": "{text}", "guide": "g2"}}"#));
            insert(2, "prompt", format!(r#"{{"id": "prompt:n2/human", "text": "{text}"}}"#));
            for _ in 0..later {
                insert(2, "message", format!(r#"{{"text": "{text}"}}"#));
            }
            for (id, generation) in std::iter::once(("prompt:n1/human".to_string(), 2)).chain((0..earlier).map(|i| (format!("prompt:m{i}/human"), 1))) {
                t.execute("INSERT INTO entry (id, kind, what, order_no, no, void, state, result, generation, turn, at) VALUES (?1, 'prompt', NULL, 1000, 1, 0, 'ended', 'effect', ?2, 1, 't')", params![id, generation]).unwrap();
            }
            t.commit().unwrap();
            let (got, steps) = steps_of(&path, |c| guide(c, "s2").unwrap());
            assert_eq!(got.as_deref(), Some("g2"));
            steps
        };
        assert_eq!(steps(100, 10), steps(2000, 10), "steps of the read grow with the earlier generation's prompts");
        assert_eq!(steps(100, 10), steps(100, 2000), "steps of the read grow with the later output");
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let plan: Vec<String> = conn.prepare(&format!("EXPLAIN QUERY PLAN {GUIDE_ROWS}")).unwrap().query_map([], |r| r.get(3)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert!(plan.iter().any(|p| p.contains("USING INDEX event_kind")) && plan.iter().all(|p| !p.contains("TEMP B-TREE") && !p.starts_with("SCAN")), "{plan:?}");
    }

    /// An item's `tool` row is one search of `event_item`: no scan, no sort. Red: an
    /// expression in the read that is not the index's, or an index the schema lacks.
    #[test]
    fn an_item_s_row_is_one_search_of_its_index() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let plan: Vec<String> = conn.prepare(&format!("EXPLAIN QUERY PLAN {ITEM_ROW}")).unwrap().query_map(params!["c1", 1], |r| r.get(3)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert!(plan.iter().any(|p| p.contains("SEARCH event USING INDEX event_item")) && plan.iter().all(|p| !p.contains("TEMP B-TREE") && !p.starts_with("SCAN")), "{plan:?}");
    }
}
