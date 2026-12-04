//! Chat's port for the SQLite backend: the one file of the crate that names
//! `workriver-store`, `rusqlite`, SQL, a table or a column (code.md 4.5). It creates and
//! registers chat's three tables (data.md 6; chat.md 2, 3.1, 3.3) and maps a side to the
//! `owner` of the rows it writes: `hub` for the page machine's side, the machine's id for a
//! machine's.
//!
//! A message's stream is its unit's. An order row is written by the channel's ordering side
//! only and read only from it; the read position is in the project stream.
//! `chat_order` and `chat_read` store an absent intent or root as empty text, so that a place
//! is one comparable key; `message` stores them as `NULL`.
//!
//! Chat keeps no delivery state: what became of a message sent to an agent is `delivery`'s
//! (delivery.md). Chat gives it what has arrived on a side ([`Port::addressed`]), in the order
//! it came there: by `ord` for what was written in P, by the local rowid for the rest.

use workriver_store::rusqlite::types::Value;
use workriver_store::rusqlite::{self, Connection, OptionalExtension, Row, params, params_from_iter};
use workriver_store::{Changed, Part, Places, Sqlite, Stream, Streams, Table, Unit, Version, View, fault};
use workriver_unit::{Fault, FaultKind, Side, Within};

use crate::model::{Addressed, AgentId, Author, Channel, IntentId, Kind, MachineId, Message, MessageId, Ord, Place, Pos, ProjectId, Recipient, RecordRef, Seen, Source, TailKey, Turn};
use crate::store::{Arrival, Came, ChannelKey, ChatChanged, Cut, MentionFrom, MentionPlace, NewMessage, Own, Port, TailFrom, WithOrders};

const MESSAGE: Table = Table {
    name: "message",
    columns: &[
        "id", "owner", "created_at", "project_id", "intent_id", "thread_root", "author", "author_generation", "author_turn", "kind", "text", "record_kind", "record_id", "recipient", "recipient_side", "ord", "void_at", "resend_of",
        "order_no",
    ],
    key: &["id"],
    streams: Streams::Either,
    places: Places::Columns(&["project_id", "intent_id", "thread_root"]),
};

const ORDER: Table = Table {
    name: "chat_order",
    columns: &["message_id", "owner", "created_at", "project_id", "intent_id", "thread_root", "pos", "at_human"],
    key: &["message_id", "owner"],
    streams: Streams::Either,
    places: Places::Columns(&["project_id", "intent_id", "thread_root"]),
};

const READ: Table = Table {
    name: "chat_read",
    columns: &["project_id", "intent_id", "thread_root", "owner", "created_at", "updated_at", "upto"],
    key: &["project_id", "intent_id", "thread_root", "owner"],
    streams: Streams::Project,
    places: Places::Columns(&["project_id", "intent_id", "thread_root"]),
};

/// Chat's whole share of the store's schema, in one value so that none of it can be left out
/// ([`workriver_store::Schema::with_part`]): its synced tables at each version with the step
/// that makes them (version 1 creates every table and index), its derived tables (the record
/// of what came here unplaced or behind its place, and of the placed messages that are here,
/// [`noting`]) with what every open makes of them, and the step the store runs in every unit
/// that changes synced rows ([`noting`]).
pub fn part() -> Part {
    Part {
        versions: vec![Version { tables: vec![MESSAGE, ORDER, READ], step: create }],
        derived: &["chat_unplaced", "chat_late", "chat_placed", "chat_noted"],
        at_open: Some(local),
        derive: Some(noting),
    }
}

/// Creates chat's tables and indexes (the step of schema version 1).
fn create(c: &Connection) -> rusqlite::Result<()> {
    synced(c)?;
    local(c)
}

/// The derived tables and their indexes, made, checked and dropped together: one of them
/// missing (a store made before them, or one that lost part of its record) means all are made
/// again, empty, and the store's derive step ([`noting`]) builds the record from every message
/// in the same open (data.md 5.5: version 1 is changed in place until the first release, and
/// a store made earlier is brought up to it, not refused).
const DERIVED: [&str; 9] = ["chat_unplaced", "chat_unplaced_place", "chat_unplaced_arrival", "chat_late", "chat_late_arrival", "chat_placed", "chat_placed_mention", "chat_noted", "chat_noted_pk"];

/// At every open (and in the step of version 1): the arrival indexes on `message`, and the
/// derived tables, whole or made again together.
///
/// - `message_arrival` and `message_arrival_project`: a place's messages in the order they came
///   to this copy (an index ends with the rowid), for the newest arrival of a place (chat.md 4).
/// - `chat_unplaced` (derived): every message here with no order row, with its place, its key
///   in the tail's order and its arrival (the rowid of `message`): the tail is read on
///   `chat_unplaced_place`, what came unplaced after an arrival on `chat_unplaced_arrival`.
/// - `chat_late` (derived): every message whose body came after its order row (in a later
///   unit), with its place and arrival: what a reader passed before its body came, on
///   `chat_late_arrival`.
/// - `chat_placed` (derived): every order row whose message is here, keyed by its place, its
///   `orderer` (the order row's `owner`; a derived table has no `owner` column, which names a
///   synced row's stream) and its `pos` (no rowid: the key is the table), so that a page of placed messages
///   seeks what it can show and passes over no order row whose body has not come
///   ([`placed_sql`]); the user's on `chat_placed_mention` ([`unread_rows_sql`]).
/// - `chat_noted` (derived): how far chat looked, the rowid of `message` and of `chat_order`.
fn local(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE INDEX IF NOT EXISTS message_arrival ON message(intent_id, thread_root);
         CREATE INDEX IF NOT EXISTS message_arrival_project ON message(project_id, thread_root) WHERE intent_id IS NULL;",
    )?;
    let list = DERIVED.iter().map(|n| format!("'{n}'")).collect::<Vec<_>>().join(", ");
    let here: i64 = c.query_row(&format!("SELECT count(*) FROM main.sqlite_master WHERE name IN ({list})"), [], |r| r.get(0))?;
    if here == DERIVED.len() as i64 {
        return Ok(());
    }
    c.execute_batch(
        "DROP TABLE IF EXISTS chat_unplaced; DROP TABLE IF EXISTS chat_late; DROP TABLE IF EXISTS chat_placed; DROP TABLE IF EXISTS chat_noted;
         CREATE TABLE chat_unplaced(
             message_id TEXT NOT NULL PRIMARY KEY, project_id TEXT NOT NULL, intent_id TEXT NOT NULL,
             thread_root TEXT NOT NULL, ord INTEGER, created_at TEXT NOT NULL, arrival INTEGER NOT NULL);
         CREATE INDEX chat_unplaced_place ON chat_unplaced(project_id, intent_id, thread_root, ord, created_at, message_id);
         CREATE INDEX chat_unplaced_arrival ON chat_unplaced(project_id, intent_id, thread_root, arrival, message_id);
         CREATE TABLE chat_late(
             message_id TEXT NOT NULL PRIMARY KEY, project_id TEXT NOT NULL, intent_id TEXT NOT NULL,
             thread_root TEXT NOT NULL, arrival INTEGER NOT NULL);
         CREATE INDEX chat_late_arrival ON chat_late(project_id, intent_id, thread_root, arrival, message_id);
         CREATE TABLE chat_placed(
             project_id TEXT NOT NULL, intent_id TEXT NOT NULL, thread_root TEXT NOT NULL, orderer TEXT NOT NULL,
             pos INTEGER NOT NULL, message_id TEXT NOT NULL, at_human INTEGER NOT NULL,
             PRIMARY KEY (project_id, intent_id, thread_root, orderer, pos)) WITHOUT ROWID;
         CREATE INDEX chat_placed_mention ON chat_placed(project_id, intent_id, thread_root, orderer, pos, message_id) WHERE at_human = 1;
         CREATE TABLE chat_noted(source TEXT NOT NULL, mark INTEGER NOT NULL);
         CREATE UNIQUE INDEX chat_noted_pk ON chat_noted(source);",
    )
}

/// Brings the record up to what came here since `chat_noted`: a message that came with no
/// order row joins `chat_unplaced`; one whose order row came in an earlier unit joins
/// `chat_late` (its body came after its place); one whose order row came leaves
/// `chat_unplaced`; an order row joins `chat_placed` when the second of it and its message
/// comes (a message that came brings its order rows that are here, an order row that came
/// brings itself when its message is here); the marks move to the newest rowid of each table.
/// It visits only what came since, so the store runs it in every unit that changes synced rows ([`part`]): the record
/// is whole in every committed state, and after a whole content (which empties it, marks
/// included) it is built from every message in the same unit. An order row is written only by
/// the channel's ordering side (chat.md 3.1), and that side never changes (an intent delegated
/// to the wrong machine is superseded by another, data.md 6.1), so a message with one is
/// placed.
fn noting(c: &Connection) -> rusqlite::Result<()> {
    for sql in [NOTE_MESSAGES, NOTE_LATE, NOTE_ORDERS, NOTE_PLACED_BODIES, NOTE_PLACED_ORDERS, NOTE_MARKS] {
        c.prepare_cached(sql)?.execute([])?;
    }
    Ok(())
}

/// The messages that came since the mark with no order row join the record, with their arrival.
const NOTE_MESSAGES: &str = "INSERT OR IGNORE INTO chat_unplaced(message_id, project_id, intent_id, thread_root, ord, created_at, arrival)
     SELECT m.id, m.project_id, coalesce(m.intent_id, ''), coalesce(m.thread_root, ''), m.ord, m.created_at, m.rowid FROM message m
      WHERE m.rowid > coalesce((SELECT mark FROM chat_noted WHERE source = 'message'), 0)
        AND NOT EXISTS (SELECT 1 FROM chat_order o WHERE o.message_id = m.id)";
/// The messages that came since the mark to an order row that came before it (at or below the
/// order mark): bodies behind their place.
const NOTE_LATE: &str = "INSERT OR IGNORE INTO chat_late(message_id, project_id, intent_id, thread_root, arrival)
     SELECT m.id, m.project_id, coalesce(m.intent_id, ''), coalesce(m.thread_root, ''), m.rowid FROM message m
      WHERE m.rowid > coalesce((SELECT mark FROM chat_noted WHERE source = 'message'), 0)
        AND EXISTS (SELECT 1 FROM chat_order o WHERE o.message_id = m.id
                     AND o.rowid <= coalesce((SELECT mark FROM chat_noted WHERE source = 'order'), 0))";
/// The messages whose order row came since the mark leave the record of the unplaced.
const NOTE_ORDERS: &str = "DELETE FROM chat_unplaced WHERE message_id IN
       (SELECT o.message_id FROM chat_order o WHERE o.rowid > coalesce((SELECT mark FROM chat_noted WHERE source = 'order'), 0))";
/// The order rows of the messages that came since the mark join the record of the placed that
/// are here: each message's rows found by its key.
const NOTE_PLACED_BODIES: &str = "INSERT OR IGNORE INTO chat_placed(project_id, intent_id, thread_root, orderer, pos, message_id, at_human)
     SELECT o.project_id, o.intent_id, o.thread_root, o.owner, o.pos, o.message_id, o.at_human
       FROM message m JOIN chat_order o ON o.message_id = m.id
      WHERE m.rowid > coalesce((SELECT mark FROM chat_noted WHERE source = 'message'), 0)";
/// The order rows that came since the mark and whose message is here join the record of the
/// placed that are here.
const NOTE_PLACED_ORDERS: &str = "INSERT OR IGNORE INTO chat_placed(project_id, intent_id, thread_root, orderer, pos, message_id, at_human)
     SELECT o.project_id, o.intent_id, o.thread_root, o.owner, o.pos, o.message_id, o.at_human FROM chat_order o
      WHERE o.rowid > coalesce((SELECT mark FROM chat_noted WHERE source = 'order'), 0)
        AND EXISTS (SELECT 1 FROM message m WHERE m.id = o.message_id)";
/// The marks move to the newest rowid of each table; a mark that did not move is not written.
const NOTE_MARKS: &str = "INSERT INTO chat_noted(source, mark)
     VALUES ('message', (SELECT coalesce(max(rowid), 0) FROM message)), ('order', (SELECT coalesce(max(rowid), 0) FROM chat_order))
     ON CONFLICT(source) DO UPDATE SET mark = excluded.mark WHERE mark <> excluded.mark";

/// Chat's synced tables and their indexes.
fn synced(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE message(
             id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL,
             project_id TEXT NOT NULL, intent_id TEXT, thread_root TEXT,
             author TEXT NOT NULL, author_generation INTEGER, author_turn INTEGER,
             kind TEXT NOT NULL, text TEXT NOT NULL, record_kind TEXT, record_id TEXT,
             recipient TEXT, recipient_side TEXT, ord INTEGER, void_at TEXT, resend_of TEXT,
             order_no INTEGER);
         CREATE INDEX message_intent ON message(intent_id, ord, created_at, id);
         CREATE INDEX message_project ON message(project_id, ord, created_at, id) WHERE intent_id IS NULL;
         CREATE INDEX message_side ON message(recipient_side, ord);
         CREATE INDEX message_voided ON message(recipient_side, id) WHERE void_at IS NOT NULL;
         CREATE INDEX message_turn ON message(author, author_generation, author_turn);
         CREATE INDEX message_resend ON message(resend_of) WHERE resend_of IS NOT NULL;
         CREATE TABLE chat_order(
             message_id TEXT NOT NULL, owner TEXT NOT NULL, created_at TEXT NOT NULL,
             project_id TEXT NOT NULL, intent_id TEXT NOT NULL, thread_root TEXT NOT NULL,
             pos INTEGER NOT NULL, at_human INTEGER NOT NULL,
             PRIMARY KEY (message_id, owner));
         CREATE INDEX chat_order_last ON chat_order(project_id, intent_id, owner, pos);
         CREATE TABLE chat_read(
             project_id TEXT NOT NULL, intent_id TEXT NOT NULL, thread_root TEXT NOT NULL,
             owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
             upto INTEGER NOT NULL,
             PRIMARY KEY (project_id, intent_id, thread_root, owner));",
    )
}

/// The `owner` of the rows a side writes.
fn owner(side: &Side) -> String {
    match side {
        Side::Project => Stream::PROJECT.owner().to_string(),
        Side::Machine(id) => Stream::machine(id).owner().to_string(),
    }
}

fn hub() -> &'static str {
    Stream::PROJECT.owner()
}

fn side_of(owner: &str) -> Result<Side, Fault> {
    if owner == hub() {
        return Ok(Side::Project);
    }
    MachineId::parse(owner).map(Side::Machine).map_err(|e| broken(&format!("a side that is not one: {}", e.given())))
}

fn broken(what: &str) -> Fault {
    Fault::new(FaultKind::Broken, what)
}

fn refused(what: &str) -> Fault {
    Fault::new(FaultKind::Refused, what)
}

fn id<T>(parse: fn(&str) -> Result<T, workriver_unit::BadId>, s: &str) -> Result<T, Fault> {
    parse(s).map_err(|e| broken(&format!("a stored id that is not one: {e}: {}", e.given())))
}

fn intent_text(c: &ChannelKey) -> &str {
    c.intent.as_ref().map_or("", |i| i.as_str())
}

fn now(conn: &Connection) -> Result<String, Fault> {
    conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |r| r.get(0)).map_err(fault)
}

fn author_code(a: &Author) -> String {
    match a {
        Author::Human => "human".into(),
        Author::System => "system".into(),
        Author::Agent(id) => id.to_string(),
    }
}

fn author_of(code: &str) -> Result<Author, Fault> {
    Ok(match code {
        "human" => Author::Human,
        "system" => Author::System,
        _ => Author::Agent(id(AgentId::parse, code)?),
    })
}

fn kind_of(code: &str) -> Result<Kind, Fault> {
    match code {
        "text" => Ok(Kind::Text),
        "system" => Ok(Kind::System),
        _ => Err(broken("a message kind that is not one")),
    }
}

fn recipient_of(code: &str) -> Result<Recipient, Fault> {
    Recipient::from_code(code).ok_or_else(|| broken("a recipient that is not one"))
}

/// The columns of a message as [`message_row`] reads them: the text as bytes, cut to `?1`
/// bytes when it is longer than `?2` (bytes, so a NUL in it cuts nothing), `pos` as given.
fn columns(pos: &str) -> String {
    format!(
        "m.id, m.project_id, m.intent_id, m.thread_root, m.author, m.author_generation, m.author_turn, m.kind,
         CASE WHEN length(CAST(m.text AS BLOB)) > ?2 THEN substr(CAST(m.text AS BLOB), 1, ?1) ELSE CAST(m.text AS BLOB) END,
         length(CAST(m.text AS BLOB)) > ?2, m.record_kind, m.record_id, m.recipient, m.recipient_side, m.ord, m.void_at,
         m.resend_of, m.created_at, {pos}, m.order_no"
    )
}

/// The values of a message row before its codes are checked.
struct Raw {
    id: String,
    project: String,
    intent: Option<String>,
    root: Option<String>,
    author: String,
    turn: Option<(u32, u32)>,
    kind: String,
    text: Vec<u8>,
    long: bool,
    record: Option<RecordRef>,
    recipient: Option<String>,
    side: Option<String>,
    ord: Option<Ord>,
    void: bool,
    resend_of: Option<String>,
    created_at: String,
    pos: Option<Pos>,
    order_no: Option<u32>,
}

fn message_row(r: &Row<'_>) -> rusqlite::Result<Raw> {
    let generation: Option<u32> = r.get(5)?;
    let turn: Option<u32> = r.get(6)?;
    let record = match (r.get::<_, Option<String>>(10)?, r.get::<_, Option<String>>(11)?) {
        (Some(kind), Some(id)) => Some(RecordRef { kind, id }),
        _ => None,
    };
    Ok(Raw {
        id: r.get(0)?,
        project: r.get(1)?,
        intent: r.get(2)?,
        root: r.get(3)?,
        author: r.get(4)?,
        turn: generation.zip(turn),
        kind: r.get(7)?,
        text: r.get(8)?,
        long: r.get(9)?,
        record,
        recipient: r.get(12)?,
        side: r.get(13)?,
        ord: r.get(14)?,
        void: r.get::<_, Option<String>>(15)?.is_some(),
        resend_of: r.get(16)?,
        created_at: r.get(17)?,
        pos: r.get(18)?,
        order_no: r.get(19)?,
    })
}

/// Checks the codes of a raw row and completes the message. The text of a long one is its
/// valid beginning; a whole text that is not UTF-8 is broken storage.
fn complete(raw: Raw) -> Result<Message, Fault> {
    let text = if raw.long {
        let end = match std::str::from_utf8(&raw.text) {
            Ok(_) => raw.text.len(),
            Err(e) => e.valid_up_to(),
        };
        String::from_utf8(raw.text[..end].to_vec()).expect("a valid prefix")
    } else {
        String::from_utf8(raw.text).map_err(|_| broken("a text that is not UTF-8"))?
    };
    let project = id(ProjectId::parse, &raw.project)?;
    let channel = match &raw.intent {
        Some(i) => Channel::Intent(id(IntentId::parse, i)?),
        None => Channel::Project(project.clone()),
    };
    Ok(Message {
        id: id(MessageId::parse, &raw.id)?,
        project,
        place: Place { channel, root: raw.root.as_deref().map(|r| id(MessageId::parse, r)).transpose()? },
        author: author_of(&raw.author)?,
        author_turn: raw.turn,
        kind: kind_of(&raw.kind)?,
        text,
        long: raw.long,
        record: raw.record,
        recipient: raw.recipient.as_deref().map(recipient_of).transpose()?,
        recipient_side: raw.side.as_deref().map(side_of).transpose()?,
        order_no: raw.order_no,
        ord: raw.ord,
        void_requested: raw.void,
        resend_of: raw.resend_of.as_deref().map(|r| id(MessageId::parse, r)).transpose()?,
        created_at: raw.created_at,
        pos: raw.pos,
        replies: None,
    })
}

fn messages(conn: &Connection, sql: &str, args: &[Value]) -> Result<Vec<Message>, Fault> {
    let mut st = conn.prepare_cached(sql).map_err(fault)?;
    let raws = st.query_map(params_from_iter(args), message_row).map_err(fault)?.collect::<rusqlite::Result<Vec<Raw>>>().map_err(fault)?;
    raws.into_iter().map(complete).collect()
}

fn text(s: &str) -> Value {
    Value::Text(s.to_string())
}

fn opt(s: Option<&str>) -> Value {
    s.map_or(Value::Null, text)
}

fn int(i: i64) -> Value {
    Value::Integer(i)
}

/// The cut arguments `?1` (bytes kept) and `?2` (bytes past which a text is long).
fn cut_args(cut: Cut) -> [Value; 2] {
    [int(cut.prefix as i64), int(cut.whole_up_to as i64)]
}

/// The messages among a list of ids (`?3`, [`id_list`]) by their key, each with every order
/// row it has, as `owner pos` pairs joined by commas: neither an owner (a machine's id, or
/// the hub's code) nor a number has a space or a comma.
fn messages_in_sql() -> String {
    format!(
        "SELECT {}, (SELECT group_concat(o.owner || ' ' || o.pos, ',') FROM chat_order o WHERE o.message_id = m.id)
         FROM message m WHERE m.id IN (SELECT value FROM json_each(?3))",
        columns("NULL")
    )
}

/// Ids as one JSON array, for `json_each`: each is a canonical UUID, which needs no escaping.
fn id_list(ids: &[MessageId]) -> String {
    format!("[{}]", ids.iter().map(|i| format!("\"{i}\"")).collect::<Vec<_>>().join(","))
}

/// The cut that reads a text whole.
const WHOLE: Cut = Cut { whole_up_to: i64::MAX as usize, prefix: 0 };

/// The messages of a channel, as `m`: an intent's on its index, a project's on the partial
/// index of the project channels.
fn of_channel(c: &ChannelKey) -> &'static str {
    match c.intent {
        Some(_) => "message m INDEXED BY message_intent",
        None => "message m INDEXED BY message_project",
    }
}

/// `?3` is the project, `?4` the intent (empty for none).
fn channel_where(c: &ChannelKey) -> &'static str {
    match c.intent {
        Some(_) => "m.intent_id = ?4 AND m.project_id = ?3",
        None => "m.intent_id IS NULL AND m.project_id = ?3",
    }
}

/// Places one message last in its channel's order, for the unit's owner.
fn place_one(conn: &Connection, owner: &str, id: &str) -> Result<(), Fault> {
    let at = now(conn)?;
    conn.prepare_cached(
        "INSERT INTO chat_order(message_id, owner, created_at, project_id, intent_id, thread_root, pos, at_human)
         SELECT m.id, ?2, ?3, m.project_id, coalesce(m.intent_id, ''), coalesce(m.thread_root, ''),
                (SELECT coalesce(max(o.pos), 0) + 1 FROM chat_order o
                  WHERE o.project_id = m.project_id AND o.intent_id = coalesce(m.intent_id, '') AND o.owner = ?2),
                m.recipient IS 'human'
           FROM message m WHERE m.id = ?1",
    )
    .and_then(|mut st| st.execute(params![id, owner, at]))
    .map_err(fault)?;
    Ok(())
}

/// The columns [`addressed`] reads, before the mark.
const ADDRESSED_COLUMNS: &str = "m.id, m.recipient, m.recipient_side, m.project_id, m.intent_id, m.thread_root, m.author, m.order_no, m.void_at IS NOT NULL";

/// A message to an agent or a role: one with a side that answers for its recipient.
const TO_AGENT: &str = "m.recipient IS NOT NULL AND m.recipient <> 'human'";

fn addressed(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Addressed>, Fault> {
    type Raw = (String, String, String, String, Option<String>, Option<String>, String, Option<u32>, bool, i64);
    let mut st = conn.prepare_cached(sql).map_err(fault)?;
    let raws = st
        .query_map(args, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?)))
        .map_err(fault)?
        .collect::<rusqlite::Result<Vec<Raw>>>()
        .map_err(fault)?;
    raws.into_iter()
        .map(|(m, recipient, side, project, intent, root, author, order_no, void, mark)| {
            let project = id(ProjectId::parse, &project)?;
            let channel = match &intent {
                Some(i) => Channel::Intent(id(IntentId::parse, i)?),
                None => Channel::Project(project.clone()),
            };
            Ok(Addressed {
                message: id(MessageId::parse, &m)?,
                recipient: recipient_of(&recipient)?,
                side: side_of(&side)?,
                project,
                place: Place { channel, root: root.as_deref().map(|r| id(MessageId::parse, r)).transpose()? },
                author: author_of(&author)?,
                order_no: order_no.ok_or_else(|| broken("a message to an agent with no order number"))?,
                void,
                mark: Seen(mark),
            })
        })
        .collect()
}

impl Port for Sqlite {
    fn put_message(&self, _: Own, unit: &mut Unit<'_>, m: &NewMessage<'_>) -> Result<MessageId, Fault> {
        if (*unit.side() == Side::Project) != m.ord.is_some() {
            return Err(refused("a message written for the page machine's side has an ord, and no other message has one"));
        }
        let conn = unit.conn();
        if let Some(root) = m.root {
            let main: bool = conn
                .prepare_cached("SELECT EXISTS (SELECT 1 FROM message WHERE id = ?1 AND thread_root IS NULL AND project_id = ?2 AND intent_id IS ?3)")
                .and_then(|mut st| st.query_row(params![root.as_str(), m.channel.project.as_str(), m.channel.intent.as_ref().map(|i| i.as_str())], |r| r.get(0)))
                .map_err(fault)?;
            if !main {
                return Err(refused("a thread's root is a main-line message of the same channel"));
            }
        }
        let id = id(MessageId::parse, &workriver_unit::new_id())?;
        let at = now(conn)?;
        conn.prepare_cached(
            "INSERT INTO message(id, owner, created_at, project_id, intent_id, thread_root, author, author_generation, author_turn,
                                 kind, text, record_kind, record_id, recipient, recipient_side, ord, void_at, resend_of, order_no)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, NULL, ?17, ?18)",
        )
        .and_then(|mut st| {
            st.execute(params![
                id.as_str(),
                unit.owner(),
                at,
                m.channel.project.as_str(),
                m.channel.intent.as_ref().map(|i| i.as_str()),
                m.root.map(|r| r.as_str()),
                author_code(m.author),
                m.turn.map(|t| t.0),
                m.turn.map(|t| t.1),
                if m.kind == Kind::System { "system" } else { "text" },
                m.text,
                m.record.map(|r| r.kind.as_str()),
                m.record.map(|r| r.id.as_str()),
                m.recipient.map(Recipient::code),
                m.side.map(owner),
                m.ord,
                m.resend_of.map(|r| r.as_str()),
                m.order_no,
            ])
        })
        .map_err(fault)?;
        Ok(id)
    }

    fn place(&self, _: Own, unit: &mut Unit<'_>, id: &MessageId, orderer: &Side) -> Result<bool, Fault> {
        if unit.side() != orderer {
            return Ok(false);
        }
        place_one(unit.conn(), unit.owner(), id.as_str())?;
        Ok(true)
    }

    fn channel_after(&self, _: Own, view: &View<'_>, intents: bool, after: Option<&ChannelKey>) -> Result<Option<ChannelKey>, Fault> {
        let conn = view.conn();
        let found: Option<(String, Option<String>)> = if intents {
            conn.prepare_cached(CHANNEL_AFTER_INTENT).and_then(|mut st| st.query_row([after.map_or("", intent_text)], |r| Ok((r.get(0)?, r.get(1)?))).optional()).map_err(fault)?
        } else {
            conn.prepare_cached(CHANNEL_AFTER_PROJECT)
                .and_then(|mut st| st.query_row([after.map_or("", |c| c.project.as_str())], |r| Ok((r.get(0)?, None))).optional())
                .map_err(fault)?
        };
        found.map(|(p, i)| Ok(ChannelKey { project: id(ProjectId::parse, &p)?, intent: i.as_deref().map(|i| id(IntentId::parse, i)).transpose()? })).transpose()
    }

    fn place_arrived(&self, _: Own, unit: &mut Unit<'_>, channel: &ChannelKey, orderer: &Side, limit: u32) -> Result<u32, Fault> {
        if unit.side() != orderer {
            return Ok(0);
        }
        let (conn, me) = (unit.conn(), unit.owner().to_string());
        let args = [Value::Null, Value::Null, text(channel.project.as_str()), text(intent_text(channel)), text(&me), int(limit as i64)];
        let ids: Vec<String> = conn.prepare_cached(&arrived_sql(channel)).and_then(|mut st| st.query_map(params_from_iter(args), |r| r.get(0))?.collect()).map_err(fault)?;
        for id in &ids {
            place_one(conn, &me, id)?;
        }
        Ok(ids.len() as u32)
    }

    fn message(&self, _: Own, view: &View<'_>, id: &MessageId, orderer: Option<&Side>) -> Result<Option<Message>, Fault> {
        let sql = format!("SELECT {} FROM message m LEFT JOIN chat_order o ON o.message_id = m.id AND o.owner = ?4 WHERE m.id = ?3", columns("o.pos"));
        let [prefix, whole] = cut_args(WHOLE);
        let args = [prefix, whole, text(id.as_str()), opt(orderer.map(owner).as_deref())];
        Ok(messages(view.conn(), &sql, &args)?.pop())
    }

    fn messages_in(&self, _: Own, view: &View<'_>, ids: &[MessageId], cut: Cut) -> Result<Vec<WithOrders>, Fault> {
        let [prefix, whole] = cut_args(cut);
        let mut st = view.conn().prepare_cached(&messages_in_sql()).map_err(fault)?;
        let rows = st
            .query_map(params_from_iter([prefix, whole, text(&id_list(ids))]), |r| Ok((message_row(r)?, r.get::<_, Option<String>>(20)?)))
            .map_err(fault)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(fault)?;
        rows.into_iter()
            .map(|(raw, orders)| {
                let orders = orders
                    .as_deref()
                    .unwrap_or("")
                    .split(',')
                    .filter(|o| !o.is_empty())
                    .map(|o| {
                        let (by, pos) = o.split_once(' ').ok_or_else(|| broken("an order row that is not one"))?;
                        Ok((side_of(by)?, pos.parse::<Pos>().map_err(|_| broken("a position that is not a number"))?))
                    })
                    .collect::<Result<Vec<_>, Fault>>()?;
                Ok((complete(raw)?, orders))
            })
            .collect()
    }

    fn placed(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, upto: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        let [prefix, whole] = cut_args(cut);
        let mut args = vec![prefix, whole, text(channel.project.as_str()), text(intent_text(channel)), text(&owner(orderer)), int(upto), int(n as i64)];
        if let Some(r) = root {
            args.push(text(r.as_str()));
        }
        messages(view.conn(), &placed_sql(root.is_some(), false), &args)
    }

    fn placed_after(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, after: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        let [prefix, whole] = cut_args(cut);
        let mut args = vec![prefix, whole, text(channel.project.as_str()), text(intent_text(channel)), text(&owner(orderer)), int(after), int(n as i64)];
        if let Some(r) = root {
            args.push(text(r.as_str()));
        }
        messages(view.conn(), &placed_sql(root.is_some(), true), &args)
    }

    fn tail_after(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, from: Option<&TailKey>, n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        let [prefix, whole] = cut_args(cut);
        let base = vec![prefix, whole, text(channel.project.as_str()), text(intent_text(channel)), opt(root.map(|r| r.as_str())), int(n as i64)];
        let mut got = Vec::new();
        let rest = match from {
            None => Some((Phase::RestFirst, Vec::new())),
            Some(TailKey::Rest { created_at, id }) => Some((Phase::RestAfterUp, vec![text(created_at), text(id.as_str())])),
            Some(TailKey::Ord { .. }) => None,
        };
        if let Some((phase, cursor)) = rest {
            got = messages(view.conn(), &tail_sql(phase), &[base.clone(), cursor].concat())?;
        }
        if got.len() < n as usize {
            let mut args = base;
            args[5] = int((n as usize - got.len()) as i64);
            let (phase, cursor) = match from {
                Some(TailKey::Ord { ord, created_at, id }) => (Phase::OrdAfterUp, vec![int(*ord), text(created_at), text(id.as_str())]),
                _ => (Phase::OrdFirst, Vec::new()),
            };
            got.extend(messages(view.conn(), &tail_sql(phase), &[args, cursor].concat())?);
        }
        Ok(got)
    }

    fn arrivals(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, after: i64, n: u32) -> Result<Vec<(Arrival, Came)>, Fault> {
        let args = params![channel.project.as_str(), intent_text(channel), root.map(|r| r.as_str()), after, n];
        let mut st = view.conn().prepare_cached(ARRIVALS).map_err(fault)?;
        let rows = st.query_map(args, |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, bool>(2)?))).map_err(fault)?.collect::<rusqlite::Result<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(|(at, m, late)| Ok((Arrival { at, id: id(MessageId::parse, &m)? }, if late { Came::BehindItsPlace } else { Came::Unplaced }))).collect()
    }

    fn epoch(&self, _: Own, view: &View<'_>) -> Result<i64, Fault> {
        view.content_epoch()
    }

    fn last_arrival(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>) -> Result<Option<Arrival>, Fault> {
        let args = [text(channel.project.as_str()), text(intent_text(channel)), opt(root.map(|r| r.as_str()))];
        let found: Option<(i64, String)> =
            view.conn().prepare_cached(&last_arrival_sql(channel)).and_then(|mut st| st.query_row(params_from_iter(args), |r| Ok((r.get(0)?, r.get(1)?))).optional()).map_err(fault)?;
        found.map(|(at, m)| Ok(Arrival { at, id: id(MessageId::parse, &m)? })).transpose()
    }

    fn arrival_of(&self, _: Own, view: &View<'_>, id: &MessageId) -> Result<Option<i64>, Fault> {
        view.conn().prepare_cached("SELECT rowid FROM message WHERE id = ?1").and_then(|mut st| st.query_row([id.as_str()], |r| r.get(0)).optional()).map_err(fault)
    }

    fn replies(&self, _: Own, view: &View<'_>, channel: &ChannelKey, roots: &[MessageId], orderer: &Side) -> Result<Vec<(MessageId, u32)>, Fault> {
        let mut st = view.conn().prepare_cached(REPLIES).map_err(fault)?;
        let rows = st
            .query_map(params![channel.project.as_str(), intent_text(channel), id_list(roots), owner(orderer)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))
            .map_err(fault)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(fault)?;
        rows.into_iter().map(|(root, n)| Ok((id(MessageId::parse, &root)?, n))).collect()
    }

    fn unread_rows(&self, _: Own, view: &View<'_>, place: &MentionPlace, after: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        let [prefix, whole] = cut_args(cut);
        let args = [
            prefix,
            whole,
            text(place.channel.project.as_str()),
            text(intent_text(&place.channel)),
            text(place.root.as_ref().map_or("", |r| r.as_str())),
            text(&owner(&place.orderer)),
            int(after),
            text(hub()),
            int(n as i64),
        ];
        messages(view.conn(), &unread_rows_sql(), &args)
    }

    fn unread_at(&self, _: Own, view: &View<'_>, place: &MentionPlace, pos: Pos, id: &MessageId) -> Result<bool, Fault> {
        view.conn()
            .prepare_cached(UNREAD_AT)
            .and_then(|mut st| {
                st.query_row(
                    params![id.as_str(), owner(&place.orderer), place.channel.project.as_str(), intent_text(&place.channel), place.root.as_ref().map_or("", |r| r.as_str()), pos],
                    |r| r.get(0),
                )
            })
            .map_err(fault)
    }

    fn top(&self, _: Own, view: &View<'_>, channel: &ChannelKey, orderer: &Side) -> Result<Pos, Fault> {
        view.conn()
            .prepare_cached("SELECT coalesce(max(pos), 0) FROM chat_order INDEXED BY chat_order_last WHERE project_id = ?1 AND intent_id = ?2 AND owner = ?3")
            .and_then(|mut st| st.query_row(params![channel.project.as_str(), intent_text(channel), owner(orderer)], |r| r.get(0)))
            .map_err(fault)
    }

    fn tail(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, from: &TailFrom<'_>, n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        let [prefix, whole] = cut_args(cut);
        let base = vec![prefix, whole, text(channel.project.as_str()), text(intent_text(channel)), opt(root.map(|r| r.as_str())), int(n as i64)];
        let mut got = Vec::new();
        let ord_phase = match from {
            TailFrom::Newest => Some((Phase::OrdNewest, Vec::new())),
            TailFrom::Ord { ord, created_at, id } => Some((Phase::OrdAfter, vec![int(*ord), text(created_at), text(id.as_str())])),
            TailFrom::Rest { .. } => None,
        };
        if let Some((phase, cursor)) = ord_phase {
            got = messages(view.conn(), &tail_sql(phase), &[base.clone(), cursor].concat())?;
        }
        if got.len() < n as usize {
            let mut args = base;
            args[5] = int((n as usize - got.len()) as i64);
            let (phase, cursor) = match from {
                TailFrom::Rest { created_at, id } => (Phase::RestAfter, vec![text(created_at), text(id.as_str())]),
                _ => (Phase::RestNewest, Vec::new()),
            };
            got.extend(messages(view.conn(), &tail_sql(phase), &[args, cursor].concat())?);
        }
        Ok(got)
    }

    fn addressed(&self, _: Own, view: &View<'_>, side: &Side, source: Source, from: Option<Seen>, limit: u32) -> Result<Vec<Addressed>, Fault> {
        let sql = match source {
            Source::Project => format!("SELECT {ADDRESSED_COLUMNS}, m.ord FROM message m INDEXED BY message_side WHERE m.recipient_side = ?1 AND m.ord > ?2 AND {TO_AGENT} ORDER BY m.ord LIMIT ?3"),
            Source::Machine => format!("SELECT {ADDRESSED_COLUMNS}, m.rowid FROM message m INDEXED BY message_side WHERE m.recipient_side = ?1 AND m.ord IS NULL AND m.rowid > ?2 AND {TO_AGENT} ORDER BY m.rowid LIMIT ?3"),
        };
        let from = from.map_or(i64::MIN, |s| s.0);
        addressed(view.conn(), &sql, params![owner(side), from, limit])
    }

    fn addressed_one(&self, _: Own, view: &View<'_>, id: &MessageId) -> Result<Option<Addressed>, Fault> {
        let sql = format!("SELECT {ADDRESSED_COLUMNS}, coalesce(m.ord, m.rowid) FROM message m WHERE m.id = ?1 AND {TO_AGENT}");
        Ok(addressed(view.conn(), &sql, params![id.as_str()])?.pop())
    }

    fn voided(&self, _: Own, view: &View<'_>, side: &Side, after: Option<&MessageId>, limit: u32) -> Result<Vec<Addressed>, Fault> {
        let sql = format!(
            "SELECT {ADDRESSED_COLUMNS}, coalesce(m.ord, m.rowid) FROM message m INDEXED BY message_voided
              WHERE m.recipient_side = ?1 AND m.void_at IS NOT NULL AND m.id > ?2 AND {TO_AGENT} ORDER BY m.id LIMIT ?3"
        );
        addressed(view.conn(), &sql, params![owner(side), after.map_or("", |a| a.as_str()), limit])
    }

    fn posted_in(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, turn: &Turn) -> Result<bool, Fault> {
        view.conn()
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM message
                                 WHERE author = ?1 AND author_generation = ?2 AND author_turn = ?3
                                   AND project_id = ?4 AND intent_id IS ?5 AND thread_root IS ?6)",
            )
            .and_then(|mut st| {
                st.query_row(params![turn.agent.as_str(), turn.generation, turn.n, channel.project.as_str(), channel.intent.as_ref().map(|i| i.as_str()), root.map(|r| r.as_str())], |r| r.get(0))
            })
            .map_err(fault)
    }

    fn resent(&self, _: Own, view: &View<'_>, id: &MessageId) -> Result<bool, Fault> {
        view.conn().prepare_cached("SELECT EXISTS (SELECT 1 FROM message WHERE resend_of = ?1)").and_then(|mut st| st.query_row([id.as_str()], |r| r.get(0))).map_err(fault)
    }

    fn void(&self, _: Own, unit: &mut Unit<'_>, id: &MessageId) -> Result<(), Fault> {
        let conn = unit.conn();
        let at = now(conn)?;
        conn.prepare_cached("UPDATE message SET void_at = ?2 WHERE id = ?1 AND void_at IS NULL").and_then(|mut st| st.execute(params![id.as_str(), at])).map_err(fault)?;
        Ok(())
    }

    fn put_read(&self, _: Own, unit: &mut Unit<'_>, channel: &ChannelKey, root: Option<&MessageId>, upto: Pos) -> Result<(), Fault> {
        let conn = unit.conn();
        let at = now(conn)?;
        conn.prepare_cached(
            "INSERT INTO chat_read(project_id, intent_id, thread_root, owner, created_at, updated_at, upto)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)
             ON CONFLICT(project_id, intent_id, thread_root, owner) DO UPDATE SET upto = excluded.upto, updated_at = excluded.updated_at
              WHERE excluded.upto > chat_read.upto",
        )
        .and_then(|mut st| st.execute(params![channel.project.as_str(), intent_text(channel), root.map_or("", |r| r.as_str()), unit.owner(), at, upto]))
        .map_err(fault)?;
        Ok(())
    }

    fn mention_place_after(&self, _: Own, view: &View<'_>, from: MentionFrom<'_>) -> Result<Option<MentionPlace>, Fault> {
        // Strictly after this key; no owner is empty, so a project with empty rest starts at
        // its first place.
        let after: [String; 4] = match from {
            MentionFrom::After(p) => [p.channel.project.to_string(), intent_text(&p.channel).to_string(), p.root.as_ref().map_or(String::new(), |r| r.to_string()), owner(&p.orderer)],
            MentionFrom::Project(p) => [p.to_string(), String::new(), String::new(), String::new()],
            MentionFrom::Start => Default::default(),
        };
        let found: Option<(String, String, String, String)> = view
            .conn()
            .prepare_cached(MENTION_PLACE_AFTER)
            .and_then(|mut st| st.query_row(params_from_iter(after), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional())
            .map_err(fault)?;
        found
            .map(|(p, i, r, o)| {
                Ok(MentionPlace {
                    channel: ChannelKey { project: id(ProjectId::parse, &p)?, intent: (!i.is_empty()).then(|| id(IntentId::parse, &i)).transpose()? },
                    root: (!r.is_empty()).then(|| id(MessageId::parse, &r)).transpose()?,
                    orderer: side_of(&o)?,
                })
            })
            .transpose()
    }

    fn unread_in(&self, _: Own, view: &View<'_>, place: &MentionPlace) -> Result<u32, Fault> {
        view.conn()
            .prepare_cached(UNREAD_IN)
            .and_then(|mut st| {
                st.query_row(
                    params![place.channel.project.as_str(), intent_text(&place.channel), place.root.as_ref().map_or("", |r| r.as_str()), owner(&place.orderer), hub()],
                    |r| r.get(0),
                )
            })
            .map_err(fault)
    }

    fn watch(&self, _: Own, f: Box<dyn Fn(ChatChanged) + Send + Sync>) {
        self.on_commit(move |tables| {
            let changed = changed(tables);
            if changed.any() {
                f(changed);
            }
        });
    }
}

/// The next intent channel after `?1` (empty: the first), one index probe each.
const CHANNEL_AFTER_INTENT: &str = "SELECT project_id, intent_id FROM message INDEXED BY message_intent WHERE intent_id > ?1 ORDER BY intent_id LIMIT 1";
/// The next project channel after `?1`, on the partial index of the project channels.
const CHANNEL_AFTER_PROJECT: &str = "SELECT project_id FROM message INDEXED BY message_project WHERE intent_id IS NULL AND project_id > ?1 ORDER BY project_id LIMIT 1";

/// At most `?6` messages of a channel that another stream wrote and `?5` has not placed, in
/// the order it places them.
fn arrived_sql(channel: &ChannelKey) -> String {
    format!(
        "SELECT m.id FROM {} WHERE {} AND m.owner <> ?5
           AND NOT EXISTS (SELECT 1 FROM chat_order o WHERE o.message_id = m.id AND o.owner = ?5)
         ORDER BY m.ord, m.created_at, m.id LIMIT ?6",
        of_channel(channel),
        channel_where(channel)
    )
}

/// A page of placed messages of `?5`'s order at or below `?6` (perf.md 3 item 1), newest
/// first: the main line, or a thread (`?8` its root, when it is a main-line message, and its
/// replies). With `forward`, after `?6` instead, oldest first. The page seeks what it can show:
/// the record of the placed that are here (`chat_placed`, by place, owner and `pos`), so an
/// order row whose message has not come is not a row it passes, and a page costs a seek and
/// its rows however many such rows lie in its way. A thread's replies are taken in `pos`
/// order from the record and limited before they meet the root, so a page costs the page,
/// not the thread's rest.
fn placed_sql(thread: bool, forward: bool) -> String {
    let (bound, order) = if forward { ("> ?6", "ASC") } else { ("<= ?6", "DESC") };
    if thread {
        format!(
            "SELECT * FROM (SELECT {} FROM chat_placed x CROSS JOIN message m ON m.id = x.message_id
                              WHERE x.project_id = ?3 AND x.intent_id = ?4 AND x.thread_root = ?8 AND x.orderer = ?5 AND x.pos {bound}
                              ORDER BY x.pos {order} LIMIT ?7)
             UNION ALL
             SELECT {} FROM chat_order o JOIN message m ON m.id = o.message_id
              WHERE o.message_id = ?8 AND o.owner = ?5 AND o.pos {bound} AND o.project_id = ?3 AND o.intent_id = ?4
                AND o.thread_root = '' AND m.thread_root IS NULL
             ORDER BY 19 {order} LIMIT ?7",
            columns("x.pos"),
            columns("o.pos")
        )
    } else {
        format!(
            "SELECT {} FROM chat_placed o CROSS JOIN message m ON m.id = o.message_id
              WHERE o.project_id = ?3 AND o.intent_id = ?4 AND o.thread_root = '' AND o.orderer = ?5 AND o.pos {bound}
              ORDER BY o.pos {order} LIMIT ?7",
            columns("o.pos")
        )
    }
}

/// The messages of a place (`?6` a thread's root, or none for the main line) as `m`, in the
/// order they came here, on the channel's arrival index.
fn of_arrival(c: &ChannelKey) -> &'static str {
    match c.intent {
        Some(_) => "message m INDEXED BY message_arrival",
        None => "message m INDEXED BY message_arrival_project",
    }
}

/// Up to `?5` arrivals of a place (`?1`, `?2`; `?3` a thread's root or none) after rowid `?4`,
/// in the order they came, of the two kinds a reader can have passed: a message that came with
/// no place and has none yet (`chat_unplaced`), and a body that came after its place
/// (`chat_late`, marked 1). Each is a seek on its record's arrival index limited to `?5`, and a
/// thread's root (a main-line message) by its id; nothing else of the place is visited.
const ARRIVALS: &str = "SELECT a, id, late FROM (
      SELECT * FROM (SELECT u.arrival AS a, u.message_id AS id, 0 AS late FROM chat_unplaced u INDEXED BY chat_unplaced_arrival
                      WHERE u.project_id = ?1 AND u.intent_id = ?2 AND u.thread_root = coalesce(?3, '') AND u.arrival > ?4
                      ORDER BY u.arrival LIMIT ?5)
      UNION ALL SELECT u.arrival, u.message_id, 0 FROM chat_unplaced u WHERE u.message_id = ?3 AND u.thread_root = '' AND u.arrival > ?4
      UNION ALL
      SELECT * FROM (SELECT l.arrival, l.message_id, 1 FROM chat_late l INDEXED BY chat_late_arrival
                      WHERE l.project_id = ?1 AND l.intent_id = ?2 AND l.thread_root = coalesce(?3, '') AND l.arrival > ?4
                      ORDER BY l.arrival LIMIT ?5)
      UNION ALL SELECT l.arrival, l.message_id, 1 FROM chat_late l WHERE l.message_id = ?3 AND l.thread_root = '' AND l.arrival > ?4)
    ORDER BY a LIMIT ?5";

/// The message of a place (`?1`, `?2`; `?3` a thread's root or none) that came here last, with
/// its rowid: one seek on the arrival index, and for a thread its root by id.
fn last_arrival_sql(channel: &ChannelKey) -> String {
    let w = channel_where(channel).replace("?4", "?2").replace("?3", "?1");
    format!(
        "SELECT r, id FROM (
             SELECT * FROM (SELECT m.rowid AS r, m.id AS id FROM {} WHERE {w} AND m.thread_root IS ?3 ORDER BY m.rowid DESC LIMIT 1)
             UNION ALL
             SELECT m.rowid, m.id FROM message m WHERE m.id = ?3 AND m.thread_root IS NULL)
         ORDER BY r DESC LIMIT 1",
        of_arrival(channel)
    )
}

/// The placed replies of each root among `?3` in a channel, by the side `?4`, on the record of
/// the placed that are here (one seek per root, its rows only): an order row whose message is
/// not here is not counted.
const REPLIES: &str = "SELECT x.thread_root, count(*) FROM chat_placed x
      WHERE x.project_id = ?1 AND x.intent_id = ?2 AND x.thread_root IN (SELECT value FROM json_each(?3)) AND x.orderer = ?4
      GROUP BY x.thread_root";

/// The user's messages of a place (`?3` to `?6`) after their read position there (read by
/// `?8`, the hub) and after `?7`, by `pos`, on the record of the placed that are here (its
/// mention index): the larger of the two bounds the search, and an order row whose message has
/// not come is not a row it passes.
fn unread_rows_sql() -> String {
    format!(
        "SELECT {} FROM chat_placed o INDEXED BY chat_placed_mention CROSS JOIN message m ON m.id = o.message_id
          WHERE o.at_human = 1 AND o.project_id = ?3 AND o.intent_id = ?4 AND o.thread_root = ?5 AND o.orderer = ?6
            AND o.pos > max(?7, coalesce((SELECT r.upto FROM chat_read r
                                           WHERE r.project_id = ?3 AND r.intent_id = ?4 AND r.thread_root = ?5 AND r.owner = ?8), 0))
          ORDER BY o.pos LIMIT ?9",
        columns("o.pos")
    )
}

/// Which part of the tail a query reads: the messages with an `ord` or those without, from
/// the newest or after a cursor.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    OrdNewest,
    OrdAfter,
    RestNewest,
    RestAfter,
    /// Forward, oldest first: from the first, or after a cursor.
    RestFirst,
    RestAfterUp,
    OrdFirst,
    OrdAfterUp,
}

/// The unplaced tail of a place (`?3`, `?4`; `?5` a thread's root, or none for the main line),
/// at most `?6`, newest first, or oldest first in the forward phases. After a cursor (`?7`,
/// `?8`, `?9` = ord, time, id; or `?7`, `?8` = time, id) the whole cursor bounds the index
/// search.
///
/// Read from the record of what is not placed (`chat_unplaced`, whole in every committed
/// state), on `chat_unplaced_place` in the tail's order past the cursor and limited there, and
/// a thread's root by its id: a seek and the page, never the place's history (perf.md 3 item
/// 1). The tail of every reading is what is not placed now: a message placed since a reading
/// began is placed past that reading's `top`, so its forward position gives it at its place.
fn tail_sql(phase: Phase) -> String {
    let (part, order) = match phase {
        Phase::OrdNewest => ("u.ord IS NOT NULL", "ord DESC, created_at DESC, id DESC"),
        Phase::OrdAfter => ("u.ord IS NOT NULL AND (u.ord, u.created_at, u.message_id) < (?7, ?8, ?9)", "ord DESC, created_at DESC, id DESC"),
        Phase::RestNewest => ("u.ord IS NULL", "created_at DESC, id DESC"),
        Phase::RestAfter => ("u.ord IS NULL AND (u.created_at, u.message_id) < (?7, ?8)", "created_at DESC, id DESC"),
        Phase::RestFirst => ("u.ord IS NULL", "created_at, id"),
        Phase::RestAfterUp => ("u.ord IS NULL AND (u.created_at, u.message_id) > (?7, ?8)", "created_at, id"),
        Phase::OrdFirst => ("u.ord IS NOT NULL", "ord, created_at, id"),
        Phase::OrdAfterUp => ("u.ord IS NOT NULL AND (u.ord, u.created_at, u.message_id) > (?7, ?8, ?9)", "ord, created_at, id"),
    };
    let on_record = order.replace("ord", "u.ord").replace("created_at", "u.created_at").replace("id", "u.message_id");
    let on_message = order.replace("ord", "m.ord").replace("created_at", "m.created_at").replace("id", "m.id");
    format!(
        "WITH c(id) AS (
             SELECT * FROM (SELECT u.message_id FROM chat_unplaced u INDEXED BY chat_unplaced_place
                             WHERE u.project_id = ?3 AND u.intent_id = ?4 AND u.thread_root = coalesce(?5, '') AND {part}
                             ORDER BY {on_record} LIMIT ?6)
             UNION ALL SELECT u.message_id FROM chat_unplaced u WHERE u.message_id = ?5 AND u.thread_root = '' AND {part})
         SELECT {} FROM c CROSS JOIN message m ON m.id = c.id
          ORDER BY {on_message} LIMIT ?6",
        columns("NULL"),
    )
}

/// The next place after `?1` to `?4` (project, intent, thread root, owner) that has a placed
/// message for the user that is here, on the mention index of the record of the placed: one
/// seek for each level of the key, however long the history of a place.
const MENTION_PLACE_AFTER: &str = "SELECT p, i, r, o FROM (
      SELECT * FROM (SELECT project_id p, intent_id i, thread_root r, orderer o FROM chat_placed INDEXED BY chat_placed_mention
                      WHERE at_human = 1 AND project_id = ?1 AND intent_id = ?2 AND thread_root = ?3 AND orderer > ?4 ORDER BY orderer LIMIT 1)
      UNION ALL
      SELECT * FROM (SELECT project_id, intent_id, thread_root, orderer FROM chat_placed INDEXED BY chat_placed_mention
                      WHERE at_human = 1 AND project_id = ?1 AND intent_id = ?2 AND thread_root > ?3 ORDER BY thread_root, orderer LIMIT 1)
      UNION ALL
      SELECT * FROM (SELECT project_id, intent_id, thread_root, orderer FROM chat_placed INDEXED BY chat_placed_mention
                      WHERE at_human = 1 AND project_id = ?1 AND intent_id > ?2 ORDER BY intent_id, thread_root, orderer LIMIT 1)
      UNION ALL
      SELECT * FROM (SELECT project_id, intent_id, thread_root, orderer FROM chat_placed INDEXED BY chat_placed_mention
                      WHERE at_human = 1 AND project_id > ?1 ORDER BY project_id, intent_id, thread_root, orderer LIMIT 1))
    ORDER BY p, i, r, o LIMIT 1";

/// Whether the user's message `?1` is at `?6` in the place (`?3` to `?5`) by `?2`, and here: by
/// the order row's key and the message's.
const UNREAD_AT: &str = "SELECT EXISTS (SELECT 1 FROM chat_order o JOIN message m ON m.id = o.message_id
                                 WHERE o.message_id = ?1 AND o.owner = ?2 AND o.project_id = ?3 AND o.intent_id = ?4
                                   AND o.thread_root = ?5 AND o.pos = ?6 AND o.at_human = 1)";

/// The user's unread messages of one place, on the mention index of the record of the placed
/// that are here: the read position is the lower bound of the search, so only the rows after it
/// are visited (an order row whose message is not here is not in the record, so not counted).
const UNREAD_IN: &str = "SELECT count(*) FROM chat_placed o INDEXED BY chat_placed_mention
      WHERE o.at_human = 1 AND o.project_id = ?1 AND o.intent_id = ?2 AND o.thread_root = ?3 AND o.orderer = ?4
        AND o.pos > coalesce((SELECT r.upto FROM chat_read r
                               WHERE r.project_id = ?1 AND r.intent_id = ?2 AND r.thread_root = ?3 AND r.owner = ?5), 0)";

/// Chat's notice for the tables a commit changed.
/// The one mapping from changed tables, and where their rows are, to chat's notice: a
/// message, its place in the order and a read position are in their channel's project and
/// intent (none for the project's channel), and in their thread when they are in one.
fn changed(tables: &[Changed<'_>]) -> ChatChanged {
    let mut n = ChatChanged::default();
    for t in tables {
        match t.table.to_ascii_lowercase().as_str() {
            "message" | "chat_order" => n.messages = true,
            "chat_read" => n.read_positions = true,
            _ => continue,
        }
        n.places.join(t.rows.places(conversation));
    }
    n
}

/// The place of a row of chat's: `(project_id, intent_id, thread_root)`, where the order and
/// the read positions write an empty text for none.
fn conversation(v: &[Option<String>]) -> Option<workriver_unit::Place> {
    let some = |i: usize| v[i].as_deref().filter(|s| !s.is_empty());
    let intent = match some(1) {
        Some(i) => Some(IntentId::parse(i).ok()?),
        None => None,
    };
    let place = workriver_unit::Place::intent(ProjectId::parse(some(0)?).ok()?, intent);
    Some(match some(2) {
        Some(root) => place.with(Within::Conversation(MessageId::parse(root).ok()?)),
        None => place,
    })
}

#[cfg(test)]
mod tests {
    //! Bounds on the 60,000-message channel, counted in SQLite's VM steps (what a query
    //! visits, whatever the machine's speed), and the query plans of perf.md 3.

    use workriver_store::rusqlite::StatementStatus;

    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        create(&c).unwrap();
        c
    }

    fn plan(c: &Connection, sql: &str) -> String {
        let mut st = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let unbound = vec![Value::Null; st.parameter_count()];
        let rows: Vec<String> = st.query_map(params_from_iter(unbound), |r| r.get::<_, String>(3)).unwrap().map(Result::unwrap).collect();
        rows.join("\n")
    }

    fn steps(c: &Connection, sql: &str, args: &[Value]) -> i32 {
        let mut st = c.prepare(sql).unwrap();
        let mut rows = st.query(params_from_iter(args)).unwrap();
        while rows.next().unwrap().is_some() {}
        drop(rows);
        st.get_status(StatementStatus::VmStep)
    }

    const P: &str = "0193a000-0000-7000-8000-0000000000d1";
    const I: &str = "0193a000-0000-7000-8000-0000000000e1";
    const X: &str = "0193a000-0000-7000-8000-0000000000bb";
    const WORKER: &str = "agent:0193a000-0000-7000-8000-0000000000f1";

    /// `n` messages of one intent channel. With `mentions`, each is the team's, for the user,
    /// placed by X in order; else each is an input written in P for a worker on X, unplaced.
    fn channel(c: &Connection, n: i64, mentions: bool) {
        c.execute(
            "WITH RECURSIVE s(k) AS (SELECT 1 UNION ALL SELECT k + 1 FROM s WHERE k < ?1)
             INSERT INTO message(id, owner, created_at, project_id, intent_id, author, kind, text, recipient, recipient_side, ord)
             SELECT printf('0193a000-0000-7000-8000-%012x', k), CASE WHEN ?4 THEN ?3 ELSE 'hub' END, '2026-12-01T00:00:00.000Z', ?2, ?5,
                    'human', 'text', 'hi', CASE WHEN ?4 THEN 'human' ELSE ?6 END,
                    CASE WHEN ?4 THEN NULL ELSE ?3 END, CASE WHEN ?4 THEN NULL ELSE k END FROM s",
            params![n, P, X, mentions, I, WORKER],
        )
        .unwrap();
        if mentions {
            c.execute("INSERT INTO chat_order SELECT id, owner, created_at, project_id, intent_id, '', rowid, 1 FROM message", []).unwrap();
        }
    }

    #[test]
    fn messages_read_by_id_cost_the_same_in_a_long_channel() {
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            let ids: Vec<MessageId> = [3, 30, 50].iter().map(|k| MessageId::parse(&format!("0193a000-0000-7000-8000-{k:012x}")).unwrap()).collect();
            let args = [int(0), int(i64::MAX), text(&id_list(&ids))];
            let got: Vec<Option<String>> = c.prepare(&messages_in_sql()).unwrap().query_map(params_from_iter(args.clone()), |r| r.get(20)).unwrap().map(Result::unwrap).collect();
            assert_eq!(got.len(), 3, "each id asked, by its key");
            assert!(got.iter().all(|o| o.as_deref().is_some_and(|o| o.starts_with(&format!("{X} ")))), "{got:?}");
            seen.push(steps(&c, &messages_in_sql(), &args));
        }
        assert!(seen[1] - seen[0] < 20, "steps at 60 and 60,000 messages: {seen:?}");
    }

    #[test]
    fn a_fully_read_place_counts_its_unread_without_visiting_its_history() {
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            noted(&c);
            c.execute("INSERT INTO chat_read VALUES (?1, ?2, '', 'hub', 'then', 'now', ?3)", params![P, I, n]).unwrap();
            let args = [text(P), text(I), text(""), text(X), text("hub")];
            let count: u32 = c.query_row(UNREAD_IN, params_from_iter(args.clone()), |r| r.get(0)).unwrap();
            assert_eq!(count, 0);
            let first = steps(&c, MENTION_PLACE_AFTER, &[text(""), text(""), text(""), text("")]);
            let next = steps(&c, MENTION_PLACE_AFTER, &[text(P), text(I), text(""), text(X)]);
            seen.push([steps(&c, UNREAD_IN, &args), first, next]);
        }
        for q in 0..3 {
            assert!(seen[1][q] - seen[0][q] < 20, "steps at 60 and 60,000 mentions (count, first place, next place): {seen:?}");
        }
        let p = plan(&db(), UNREAD_IN);
        assert!(p.contains("SEARCH o USING COVERING INDEX chat_placed_mention (project_id=? AND intent_id=? AND thread_root=? AND orderer=? AND pos>?)"), "{p}");
    }

    #[test]
    fn what_arrived_on_a_side_is_read_from_its_mark_on_the_side_index() {
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, false);
            let sql = format!("SELECT {ADDRESSED_COLUMNS}, m.ord FROM message m INDEXED BY message_side WHERE m.recipient_side = ?1 AND m.ord > ?2 AND {TO_AGENT} ORDER BY m.ord LIMIT ?3");
            assert!(!plan(&c, &sql).contains("TEMP B-TREE"), "{}", plan(&c, &sql));
            seen.push(steps(&c, &sql, &[text(X), int(n - 50), int(50)]));
            let all = steps(&c, &sql, &[text(X), int(i64::MIN), int(50)]);
            assert!(all < 2_000, "50 messages of the side read in {all} steps");
        }
        assert!(seen[1] - seen[0] < 10, "steps from a mark with 60 and 60,000 before it: {seen:?}");
    }

    /// A noted backlog: the record of what is not placed holds every message of it.
    fn noted(c: &Connection) {
        noting(c).unwrap();
    }

    #[test]
    fn a_tail_page_and_a_placing_unit_of_a_long_backlog_read_their_own_rows() {
        let key = ChannelKey { project: ProjectId::parse(P).unwrap(), intent: Some(IntentId::parse(I).unwrap()) };
        let (mut newest, mut deep, mut deep_rest, mut arrived) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for n in [600, 60_000] {
            let c = db();
            channel(&c, n, false);
            noted(&c);
            let [prefix, whole] = cut_args(WHOLE);
            let base = vec![prefix, whole, text(P), text(I), Value::Null, int(51)];
            newest.push(steps(&c, &tail_sql(Phase::OrdNewest), &base));
            // 51 before the 55th: near the oldest end of the tail, every message in one
            // millisecond (the hardest place for a cursor).
            let id55 = text("0193a000-0000-7000-8000-000000000037");
            let at = text("2026-12-01T00:00:00.000Z");
            deep.push(steps(&c, &tail_sql(Phase::OrdAfter), &[base.clone(), vec![int(55), at.clone(), id55.clone()]].concat()));
            arrived.push(steps(&c, &arrived_sql(&key), &[Value::Null, Value::Null, text(P), text(I), text(X), int(500)]));
            // The same backlog with no `ord`, from another machine's stream.
            c.execute("UPDATE message SET ord = NULL, owner = ?1", ["0193a000-0000-7000-8000-0000000000cc"]).unwrap();
            c.execute("UPDATE chat_unplaced SET ord = NULL", []).unwrap();
            deep_rest.push(steps(&c, &tail_sql(Phase::RestAfter), &[base, vec![at, id55]].concat()));
            for sql in [tail_sql(Phase::OrdNewest), tail_sql(Phase::OrdAfter), tail_sql(Phase::RestAfter)] {
                let p = plan(&c, &sql);
                assert!(p.contains("SEARCH u USING COVERING INDEX chat_unplaced_place") && !p.contains("SCAN u") && !p.contains("SCAN m"), "{p}");
            }
            assert!(!plan(&c, &arrived_sql(&key)).contains("TEMP B-TREE"), "{}", plan(&c, &arrived_sql(&key)));
        }
        for (what, seen) in [("newest", &newest), ("deep, with ord", &deep), ("deep, without ord", &deep_rest), ("placing 500", &arrived)] {
            assert!(seen[1] - seen[0] < 100, "steps for {what} in a backlog of 600 and of 60,000: {seen:?}");
        }
    }

    /// perf.md 3 item 1: an empty tail costs the same in a long channel as in a short one, read
    /// back from the newest and forward from its start, with an `ord` and without; and so do
    /// the arrivals after the newest (an idle catching up) and the newest arrival itself.
    /// Every message is the team's, placed as it was written: nothing anywhere has an `ord`.
    #[test]
    fn an_empty_tail_and_an_idle_catching_up_cost_the_same_however_long_the_channel() {
        let key = ChannelKey { project: ProjectId::parse(P).unwrap(), intent: Some(IntentId::parse(I).unwrap()) };
        let mut seen = Vec::new();
        for n in [600, 60_000] {
            let c = db();
            channel(&c, n, true);
            noted(&c);
            let [prefix, whole] = cut_args(WHOLE);
            let tail = |phase| steps(&c, &tail_sql(phase), &[prefix.clone(), whole.clone(), text(P), text(I), Value::Null, int(51)]);
            let row = [
                tail(Phase::RestNewest),
                tail(Phase::OrdNewest),
                tail(Phase::RestFirst),
                tail(Phase::OrdFirst),
                steps(&c, ARRIVALS, &[text(P), text(I), Value::Null, int(n), int(51)]),
                steps(&c, &last_arrival_sql(&key), &[text(P), text(I), Value::Null]),
            ];
            seen.push(row);
        }
        for q in 0..6 {
            assert!(seen[1][q] - seen[0][q] < 20, "steps at 600 and 60,000 (tail newest without and with ord, forward without and with, arrivals after the newest, the newest arrival): {seen:?}");
        }
        let c = db();
        let p = plan(&c, ARRIVALS);
        assert!(p.contains("SEARCH u USING COVERING INDEX chat_unplaced_arrival (project_id=? AND intent_id=? AND thread_root=? AND arrival>?)"), "{p}");
        assert!(p.contains("SEARCH l USING COVERING INDEX chat_late_arrival (project_id=? AND intent_id=? AND thread_root=? AND arrival>?)"), "{p}");
        assert!(!p.contains("SCAN u") && !p.contains("SCAN l") && !p.contains("SCAN m"), "{p}");
        let p = plan(&c, &last_arrival_sql(&key));
        assert!(p.contains("SEARCH m USING INDEX message_arrival (intent_id=? AND thread_root=?)") && !p.contains("SCAN m"), "{p}");
    }

    /// The review's four worst cases (chat.md 4: no read of a page visits a place's history),
    /// each a seek and the page, at 600 and 60,000 placed messages with no `ord`:
    /// 1. the newest empty tail right after a whole content (it empties the record, and its
    ///    own unit derives it anew: nothing is left for a read to catch up);
    /// 2. a page back from a tail cursor whose reading began when only 1 was placed: the tail
    ///    (what is not placed now) and the placed at or below 1;
    /// 3. the arrivals after rowid 1 when every later message came already placed above it:
    ///    none of them is a message a reader can have passed, so none is visited;
    /// 4. the arrivals at the end, with nothing new.
    ///
    /// And bodies behind their place: 60,000 of them after the reader's arrival cost a page,
    /// as the arrivals are looked at no further than the page.
    #[test]
    fn the_four_worst_reads_cost_a_page_however_long_the_channel() {
        let mut seen = Vec::new();
        for n in [600, 60_000] {
            let c = db();
            channel(&c, n, true);
            noted(&c);
            // A whole content: the record emptied and derived anew in its unit.
            c.execute_batch("DELETE FROM chat_unplaced; DELETE FROM chat_late; DELETE FROM chat_noted;").unwrap();
            noted(&c);
            let [prefix, whole] = cut_args(WHOLE);
            let tail = |phase, cursor: Vec<Value>| steps(&c, &tail_sql(phase), &[vec![prefix.clone(), whole.clone(), text(P), text(I), Value::Null, int(2)], cursor].concat());
            let newest = tail(Phase::RestNewest, vec![]) + tail(Phase::OrdNewest, vec![]);
            let at = text("2026-12-01T00:00:00.000Z");
            let old_top = tail(Phase::RestAfter, vec![at, text("0193a000-0000-7000-8000-000000000002")])
                + steps(&c, &placed_sql(false, false), &[prefix.clone(), whole.clone(), text(P), text(I), text(X), int(1), int(2)]);
            let behind_none = steps(&c, ARRIVALS, &[text(P), text(I), Value::Null, int(1), int(2)]);
            let idle = steps(&c, ARRIVALS, &[text(P), text(I), Value::Null, int(n), int(2)]);
            // Every body came after its place.
            c.execute("INSERT INTO chat_late SELECT id, project_id, coalesce(intent_id, ''), coalesce(thread_root, ''), rowid FROM message", []).unwrap();
            let late: Vec<i64> = c.prepare(ARRIVALS).unwrap().query_map(params![P, I, Value::Null, 1, 2], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
            assert_eq!(late, [2, 3], "the arrivals looked at are the page's");
            let behind_all = steps(&c, ARRIVALS, &[text(P), text(I), Value::Null, int(1), int(2)]);
            seen.push([newest, old_top, behind_none, idle, behind_all]);
        }
        for q in 0..5 {
            assert!(seen[1][q] - seen[0][q] < 20, "steps at 600 and 60,000 (newest tail after a whole content, back from a tail of an old top, arrivals after 1 all placed, idle arrivals, arrivals after 1 all behind their place): {seen:?}");
        }
    }

    /// The review's two schedules: the ordering machine's stream came whole before the other
    /// stream's bodies, so the place has `n` order rows and one body here, at `pos` 1. The
    /// newest page and the page forward from `pos` 0 seek what is visible (placed, and its
    /// body here), not the order rows past it: each costs the same at 600 and at 60,000. Both
    /// ways the record can come to hold the one row: noted at once (a whole content derives
    /// it), and the orders noted first with the body coming in a later unit.
    #[test]
    fn a_placed_page_seeks_the_visible_rows_when_the_bodies_are_behind_their_orders() {
        let mut seen = Vec::new();
        for n in [600, 60_000] {
            let mut row = Vec::new();
            for later in [false, true] {
                let c = db();
                channel(&c, n, true);
                c.execute("CREATE TEMP TABLE first AS SELECT * FROM message WHERE rowid = 1", []).unwrap();
                c.execute("DELETE FROM message WHERE rowid > ?1", [if later { 0 } else { 1 }]).unwrap();
                noted(&c);
                if later {
                    c.execute("INSERT INTO message SELECT * FROM temp.first", []).unwrap();
                    noted(&c);
                }
                let [prefix, whole] = cut_args(WHOLE);
                let page = |forward: bool, bound: i64| {
                    let args = [prefix.clone(), whole.clone(), text(P), text(I), text(X), int(bound), int(2)];
                    let got: Vec<i64> = c.prepare(&placed_sql(false, forward)).unwrap().query_map(params_from_iter(args.clone()), |r| r.get(18)).unwrap().map(Result::unwrap).collect();
                    assert_eq!(got, [1], "the one visible row");
                    steps(&c, &placed_sql(false, forward), &args)
                };
                row.push(page(false, n));
                row.push(page(true, 0));
            }
            seen.push(row);
        }
        eprintln!("steps at 600 and 60,000 (newest and forward, noted at once; newest and forward, body later): {seen:?}");
        for q in 0..4 {
            assert!(seen[1][q] - seen[0][q] < 20, "steps at 600 and 60,000 (newest and forward, noted at once; newest and forward, body later): {seen:?}");
        }
    }

    /// Noting costs what came since its mark, not the history: five messages that came after
    /// 600 noted and after 60,000 noted cost the same to note, so do their five order rows that
    /// came after them (each joins the record of the placed that are here), and noting again
    /// with nothing new costs the same.
    #[test]
    fn noting_looks_past_its_marks_only() {
        let mut seen = Vec::new();
        for n in [600, 60_000] {
            let c = db();
            channel(&c, n, true);
            noted(&c);
            c.execute(
                "WITH RECURSIVE s(k) AS (SELECT 1 UNION ALL SELECT k + 1 FROM s WHERE k < 5)
                 INSERT INTO message(id, owner, created_at, project_id, intent_id, author, kind, text, ord)
                 SELECT printf('0193a000-0000-7000-9000-%012x', k), 'hub', '2026-12-02T00:00:00.000Z', ?1, ?2, 'human', 'text', 'late', k FROM s",
                params![P, I],
            )
            .unwrap();
            let all = [NOTE_MESSAGES, NOTE_LATE, NOTE_ORDERS, NOTE_PLACED_BODIES, NOTE_PLACED_ORDERS, NOTE_MARKS];
            let five: i32 = all.iter().map(|sql| steps(&c, sql, &[])).sum();
            let unplaced: i64 = c.query_row("SELECT count(*) FROM chat_unplaced", [], |r| r.get(0)).unwrap();
            assert_eq!(unplaced, 5);
            let placed = |c: &Connection| c.query_row("SELECT count(*) FROM chat_placed", [], |r| r.get::<_, i64>(0)).unwrap();
            assert_eq!(placed(&c), n);
            c.execute(
                "INSERT INTO chat_order SELECT id, ?1, created_at, project_id, intent_id, '', ?2 + ord, 0 FROM message WHERE text = 'late'",
                params![X, n],
            )
            .unwrap();
            let orders: i32 = all.iter().map(|sql| steps(&c, sql, &[])).sum();
            assert_eq!(placed(&c), n + 5);
            let again: i32 = all.iter().map(|sql| steps(&c, sql, &[])).sum();
            seen.push([five, orders, again]);
        }
        for q in 0..3 {
            assert!(seen[1][q] - seen[0][q] < 40, "steps at 600 and 60,000 (noting five, their five orders, noting nothing): {seen:?}");
        }
    }

    /// A page of placed messages seeks the record of the placed that are here, by place, owner
    /// and `pos`.
    #[test]
    fn a_page_is_read_on_the_place_index() {
        let c = db();
        let p = plan(&c, &placed_sql(false, false));
        assert!(p.contains("SEARCH o USING PRIMARY KEY (project_id=? AND intent_id=? AND thread_root=? AND orderer=? AND pos<?)"), "{p}");
        assert!(!p.contains("TEMP B-TREE") && !p.contains("SCAN"), "{p}");
        let p = plan(&c, &placed_sql(true, false));
        assert!(p.contains("SEARCH x USING PRIMARY KEY (project_id=? AND intent_id=? AND thread_root=? AND orderer=? AND pos<?)"), "{p}");
        assert!(p.contains("SEARCH o USING INDEX sqlite_autoindex_chat_order_1 (message_id=? AND owner=?)"), "{p}");
        assert!(!p.contains("SCAN o") && !p.contains("SCAN x") && !p.contains("SCAN m"), "{p}");
    }

    #[test]
    fn a_forward_page_is_read_on_the_place_index() {
        let c = db();
        let p = plan(&c, &placed_sql(false, true));
        assert!(p.contains("SEARCH o USING PRIMARY KEY (project_id=? AND intent_id=? AND thread_root=? AND orderer=? AND pos>?)"), "{p}");
        assert!(!p.contains("TEMP B-TREE") && !p.contains("SCAN"), "{p}");
        let p = plan(&c, &placed_sql(true, true));
        assert!(p.contains("SEARCH x USING PRIMARY KEY (project_id=? AND intent_id=? AND thread_root=? AND orderer=? AND pos>?)"), "{p}");
        assert!(!p.contains("SCAN o") && !p.contains("SCAN x") && !p.contains("SCAN m"), "{p}");
    }

    /// A thread's page forward takes its replies from the place index in `pos` order and
    /// limits them before it meets the root (the only sort is of the page): the first two
    /// replies of a thread of 600 and of 60,000 cost the same.
    #[test]
    fn a_thread_page_is_limited_on_the_index_before_any_sort() {
        let mut seen = Vec::new();
        let root = "0193a000-0000-7000-8000-000000000001";
        for n in [600, 60_000] {
            let c = db();
            channel(&c, n, true);
            c.execute("UPDATE message SET thread_root = ?1 WHERE id <> ?1", [root]).unwrap();
            c.execute("UPDATE chat_order SET thread_root = ?1 WHERE message_id <> ?1", [root]).unwrap();
            noted(&c);
            let [prefix, whole] = cut_args(WHOLE);
            let args = [prefix, whole, text(P), text(I), text(X), int(1), int(2), text(root)];
            let got: Vec<i64> = c.prepare(&placed_sql(true, true)).unwrap().query_map(params_from_iter(args.clone()), |r| r.get(18)).unwrap().map(Result::unwrap).collect();
            assert_eq!(got, [2, 3]);
            let [prefix, whole] = cut_args(WHOLE);
            let back = [prefix, whole, text(P), text(I), text(X), int(n), int(2), text(root)];
            seen.push([steps(&c, &placed_sql(true, true), &args), steps(&c, &placed_sql(true, false), &back)]);
        }
        for q in 0..2 {
            assert!(seen[1][q] - seen[0][q] < 20, "steps for two replies forward and back in threads of 600 and 60,000: {seen:?}");
        }
    }

    /// The tail forward reads its record past the cursor: from an `ord` near the end, it
    /// costs the same in a long backlog as in a short one.
    #[test]
    fn the_tail_forward_seeks_on_the_record_of_what_is_not_placed() {
        let mut seen = Vec::new();
        for n in [600, 60_000] {
            let c = db();
            channel(&c, n, false);
            noted(&c);
            for phase in [Phase::RestFirst, Phase::RestAfterUp, Phase::OrdFirst, Phase::OrdAfterUp] {
                let p = plan(&c, &tail_sql(phase));
                assert!(p.contains("SEARCH u USING COVERING INDEX chat_unplaced_place") && !p.contains("SCAN u") && !p.contains("SCAN m"), "{p}");
            }
            let [prefix, whole] = cut_args(WHOLE);
            let at = text("2026-12-01T00:00:00.000Z");
            let base = vec![prefix, whole, text(P), text(I), Value::Null, int(51)];
            let near_end = vec![int(n - 10), at, text(&format!("0193a000-0000-7000-8000-{:012x}", n - 10))];
            seen.push(steps(&c, &tail_sql(Phase::OrdAfterUp), &[base, near_end].concat()));
        }
        assert!(seen[1] - seen[0] < 100, "steps (tail after an ord) at 600 and 60,000: {seen:?}");
    }

    /// An unread position's row is checked by its key.
    #[test]
    fn an_unread_position_is_checked_by_its_key() {
        let p = plan(&db(), UNREAD_AT);
        assert!(p.contains("SEARCH o USING INDEX sqlite_autoindex_chat_order_1 (message_id=? AND owner=?)") && !p.contains("SCAN o") && !p.contains("SCAN m"), "{p}");
    }

    /// The unread rows of a place start at the larger of the read position and the cursor:
    /// a place read to its end costs the same at 60 and 60,000 mentions.
    #[test]
    fn unread_rows_seek_past_the_read_position_on_the_mention_index() {
        let p = plan(&db(), &unread_rows_sql());
        assert!(p.contains("SEARCH o USING COVERING INDEX chat_placed_mention (project_id=? AND intent_id=? AND thread_root=? AND orderer=? AND pos>?)"), "{p}");
        assert!(!p.contains("TEMP B-TREE"), "{p}");
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            noted(&c);
            c.execute("INSERT INTO chat_read VALUES (?1, ?2, '', 'hub', 'then', 'now', ?3)", params![P, I, n - 5]).unwrap();
            let [prefix, whole] = cut_args(WHOLE);
            let args = [prefix, whole, text(P), text(I), text(""), text(X), int(0), text("hub"), int(50)];
            let rows: Vec<i64> = c.prepare(&unread_rows_sql()).unwrap().query_map(params_from_iter(args.clone()), |r| r.get(18)).unwrap().map(Result::unwrap).collect();
            assert_eq!(rows, ((n - 4)..=n).collect::<Vec<_>>());
            seen.push(steps(&c, &unread_rows_sql(), &args));
        }
        assert!(seen[1] - seen[0] < 20, "steps at 60 and 60,000 mentions: {seen:?}");
    }

    /// A root's count reads its own thread's rows on the place index, one seek per root: a
    /// root with no replies costs the same however long the channel.
    #[test]
    fn reply_counts_seek_each_root_on_the_place_index() {
        let p = plan(&db(), REPLIES);
        assert!(p.contains("SEARCH x USING PRIMARY KEY (project_id=? AND intent_id=? AND thread_root=? AND orderer=?)") && !p.contains("SCAN x"), "{p}");
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            noted(&c);
            let roots: Vec<MessageId> = (1..=50).map(|k| MessageId::parse(&format!("0193a000-0000-7000-8000-{k:012x}")).unwrap()).collect();
            seen.push(steps(&c, REPLIES, &[text(P), text(I), text(&id_list(&roots)), text(X)]));
        }
        assert!(seen[1] - seen[0] < 20, "steps for 50 roots at 60 and 60,000 messages: {seen:?}");
    }

    /// The query plans of the reads on a seeded store, for a measurement's report (perf.md 3
    /// item 5): `A3A_DB=<data>/workriver.sqlite cargo test -p workriver-chat --lib --
    /// --ignored --nocapture plans_on_a_seeded_store`.
    #[test]
    #[ignore = "reads the store A3A_DB names"]
    fn plans_on_a_seeded_store() {
        let c = Connection::open_with_flags(std::env::var("A3A_DB").unwrap(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let intent = ChannelKey { project: ProjectId::parse(P).unwrap(), intent: Some(IntentId::parse(I).unwrap()) };
        let queries = [
            ("read back: placed, main line", placed_sql(false, false)),
            ("read back: placed, thread", placed_sql(true, false)),
            ("read back: tail with an ord, newest", tail_sql(Phase::OrdNewest)),
            ("read back: tail without an ord, newest", tail_sql(Phase::RestNewest)),
            ("read back: tail without an ord, after a cursor", tail_sql(Phase::RestAfter)),
            ("read_after: placed, main line", placed_sql(false, true)),
            ("read_after: placed, thread", placed_sql(true, true)),
            ("read_after: tail without an ord, from its first", tail_sql(Phase::RestFirst)),
            ("read_after: tail without an ord, after a cursor", tail_sql(Phase::RestAfterUp)),
            ("read_after: tail with an ord, from its first", tail_sql(Phase::OrdFirst)),
            ("read_after: tail with an ord, after a cursor", tail_sql(Phase::OrdAfterUp)),
            ("read_after: what came after the arrival read that a reader can have passed", ARRIVALS.to_string()),
            ("the newest arrival of a place", last_arrival_sql(&intent)),
            ("noting: messages that came", NOTE_MESSAGES.to_string()),
            ("noting: bodies that came after their place", NOTE_LATE.to_string()),
            ("noting: order rows that came", NOTE_ORDERS.to_string()),
            ("noting: the order rows of the messages that came", NOTE_PLACED_BODIES.to_string()),
            ("noting: order rows that came to a message here", NOTE_PLACED_ORDERS.to_string()),
            ("unread_messages: the position's row", UNREAD_AT.to_string()),
            ("read_around: the message and its order rows", messages_in_sql()),
            ("replies of a page's roots", REPLIES.to_string()),
            ("unread_messages: the next place", MENTION_PLACE_AFTER.to_string()),
            ("unread_messages: a place's rows", unread_rows_sql()),
        ];
        for (what, sql) in queries {
            println!("-- {what}\n{}\n", plan(&c, &sql));
        }
    }

    #[test]
    fn the_notice_names_what_changed() {
        let anywhere = workriver_store::Rows::Anywhere;
        let on = |names: &[&'static str]| names.iter().map(|table| Changed { table, rows: &anywhere }).collect::<Vec<_>>();
        let everywhere = workriver_unit::Where::Everywhere;
        assert_eq!(changed(&on(&["chat_order"])), ChatChanged { messages: true, places: everywhere.clone(), ..Default::default() });
        assert_eq!(changed(&on(&["chat_read", "task"])), ChatChanged { read_positions: true, places: everywhere, ..Default::default() });
        assert_eq!(changed(&on(&["task"])), ChatChanged::default());
    }

    #[test]
    fn a_row_with_no_intent_or_thread_is_in_its_channel() {
        let (p, i, r) = ("0193a000-0000-7000-8000-000000000001", "0193a000-0000-7000-8000-000000000002", "0193a000-0000-7000-8000-000000000003");
        let s = |x: &str| Some(x.to_string());
        let project = workriver_unit::Place::project(ProjectId::parse(p).unwrap());
        let intent = workriver_unit::Place::intent(ProjectId::parse(p).unwrap(), Some(IntentId::parse(i).unwrap()));
        assert_eq!(conversation(&[s(p), None, None]), Some(project.clone()));
        assert_eq!(conversation(&[s(p), s(""), s("")]), Some(project));
        assert_eq!(conversation(&[s(p), s(i), s(r)]), Some(intent.with(Within::Conversation(MessageId::parse(r).unwrap()))));
        assert_eq!(conversation(&[s(p), s("not an id"), None]), None, "a value that names no place: everywhere");
    }
}
