//! Chat's port for the SQLite backend: the one file of the crate that names
//! `workriver-store`, `rusqlite`, SQL, a table or a column (code.md 4.5). It creates and
//! registers chat's four tables (data.md 6; chat.md 2, 3.1, 3.2, 3.3) and maps a side to the
//! `owner` of the rows it writes: `hub` for the page machine's side, the machine's id for a
//! machine's.
//!
//! A message's stream is its unit's. An order row is written by the channel's ordering side
//! only and read only from it; a receipt is written by the side the message names
//! (`recipient_side`) and read only from it; the read position is in the project stream.
//! `chat_order` and `chat_read` store an absent intent or root as empty text, so that a place
//! is one comparable key; `message` stores them as `NULL`.
//!
//! One local, unsynced table besides, `chat_settled` (NOTES, DEVIATIONS): how far a side's
//! receipts settle a recipient code's machine-stream messages in a channel, derived from the
//! synced rows in the unit that inserts a receipt, so that finding the next delivery starts
//! after what was handed over instead of walking it again.

use workriver_store::rusqlite::types::Value;
use workriver_store::rusqlite::{self, Connection, OptionalExtension, Row, params, params_from_iter};
use workriver_store::{Sqlite, Stream, Streams, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind, Side};

use crate::model::{AgentId, Author, Channel, DeliveryKey, IntentId, Kind, MachineId, Message, MessageId, Ord, Outcome, Place, Pos, Progress, ProjectId, Reason, Receipt, Recipient, RecordRef, Turn};
use crate::store::{Addressed, Bound, ChannelKey, ChatChanged, Cut, InTurn, MentionPlace, NewMessage, Own, Port, TailFrom, Waiting};

const MESSAGE: Table = Table {
    name: "message",
    columns: &[
        "id", "owner", "created_at", "project_id", "intent_id", "thread_root", "author", "author_generation", "author_turn", "kind", "text", "record_kind", "record_id", "recipient", "recipient_side", "ord", "void_at", "resend_of",
    ],
    key: &["id"],
    streams: Streams::Either,
};

const ORDER: Table = Table {
    name: "chat_order",
    columns: &["message_id", "owner", "created_at", "project_id", "intent_id", "thread_root", "pos", "at_human"],
    key: &["message_id", "owner"],
    streams: Streams::Either,
};

const DELIVERY: Table = Table {
    name: "chat_delivery",
    columns: &["message_id", "recipient", "owner", "created_at", "updated_at", "agent_id", "generation", "turn", "progress", "reason", "result"],
    key: &["message_id", "recipient", "owner"],
    streams: Streams::Either,
};

const READ: Table = Table {
    name: "chat_read",
    columns: &["project_id", "intent_id", "thread_root", "owner", "created_at", "updated_at", "upto"],
    key: &["project_id", "intent_id", "thread_root", "owner"],
    streams: Streams::Project,
};

/// Chat's tables at schema version 1, for the store's registry.
pub fn tables() -> Vec<Table> {
    vec![MESSAGE, ORDER, DELIVERY, READ]
}

/// Creates chat's tables and indexes (the step of schema version 1).
pub fn create(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE message(
             id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL,
             project_id TEXT NOT NULL, intent_id TEXT, thread_root TEXT,
             author TEXT NOT NULL, author_generation INTEGER, author_turn INTEGER,
             kind TEXT NOT NULL, text TEXT NOT NULL, record_kind TEXT, record_id TEXT,
             recipient TEXT, recipient_side TEXT, ord INTEGER, void_at TEXT, resend_of TEXT);
         CREATE INDEX message_intent ON message(intent_id, ord, created_at, id);
         CREATE INDEX message_project ON message(project_id, ord, created_at, id) WHERE intent_id IS NULL;
         CREATE INDEX message_recipient ON message(recipient, ord, created_at, id);
         CREATE INDEX message_spoken ON message(recipient, ord, project_id, intent_id);
         CREATE INDEX message_side ON message(recipient_side, ord);
         CREATE INDEX message_turn ON message(author, author_generation, author_turn);
         CREATE INDEX message_resend ON message(resend_of) WHERE resend_of IS NOT NULL;
         CREATE TABLE chat_order(
             message_id TEXT NOT NULL, owner TEXT NOT NULL, created_at TEXT NOT NULL,
             project_id TEXT NOT NULL, intent_id TEXT NOT NULL, thread_root TEXT NOT NULL,
             pos INTEGER NOT NULL, at_human INTEGER NOT NULL,
             PRIMARY KEY (message_id, owner));
         CREATE INDEX chat_order_place ON chat_order(project_id, intent_id, thread_root, pos);
         CREATE INDEX chat_order_last ON chat_order(project_id, intent_id, owner, pos);
         CREATE INDEX chat_order_mention ON chat_order(project_id, intent_id, thread_root, owner, pos) WHERE at_human = 1;
         CREATE TABLE chat_delivery(
             message_id TEXT NOT NULL, recipient TEXT NOT NULL, owner TEXT NOT NULL,
             created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
             agent_id TEXT, generation INTEGER, turn INTEGER,
             progress TEXT NOT NULL, reason TEXT, result TEXT,
             PRIMARY KEY (message_id, recipient, owner));
         CREATE INDEX chat_delivery_agent ON chat_delivery(agent_id, progress, reason);
         CREATE INDEX chat_delivery_turn ON chat_delivery(agent_id, generation, turn);
         CREATE INDEX chat_delivery_open ON chat_delivery(owner, progress, reason);
         CREATE TABLE chat_read(
             project_id TEXT NOT NULL, intent_id TEXT NOT NULL, thread_root TEXT NOT NULL,
             owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
             upto INTEGER NOT NULL,
             PRIMARY KEY (project_id, intent_id, thread_root, owner));
         CREATE TABLE chat_settled(
             recipient TEXT NOT NULL, project_id TEXT NOT NULL, intent_id TEXT NOT NULL, side TEXT NOT NULL,
             receipt_id TEXT NOT NULL, receipt_at TEXT NOT NULL,
             arrived INTEGER NOT NULL, arrived_id TEXT NOT NULL,
             orderer TEXT NOT NULL, placed INTEGER NOT NULL, placed_id TEXT NOT NULL, placed_at TEXT NOT NULL,
             PRIMARY KEY (recipient, project_id, intent_id, side));",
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

/// A new UUIDv7 and the time it carries, from SQLite's clock and randomness. The `uuid` crate
/// was not taken: it would be the crate's one outside dependency for these ten lines, and its
/// `v7` feature brings `getrandom` with it.
fn new_id(conn: &Connection) -> Result<(MessageId, String), Fault> {
    let (ms, at, mut b): (i64, String, Vec<u8>) = conn
        .query_row("SELECT CAST(unixepoch('subsec') * 1000 AS INTEGER), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), randomblob(16)", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .map_err(fault)?;
    b[..6].copy_from_slice(&ms.to_be_bytes()[2..]);
    b[6] = (b[6] & 0x0f) | 0x70;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let text = format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32]);
    Ok((id(MessageId::parse, &text)?, at))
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

const PROGRESS: [(Progress, &str); 4] = [(Progress::NotAccepted, "not_accepted"), (Progress::Accepted, "accepted"), (Progress::Confirmed, "confirmed"), (Progress::Unconfirmed, "unconfirmed")];

const REASONS: [(Reason, &str); 10] = [
    (Reason::NoTarget, "no_target"),
    (Reason::AgentClosed, "agent_closed"),
    (Reason::AgentRestarted, "agent_restarted"),
    (Reason::IntentAbandoned, "intent_abandoned"),
    (Reason::Voided, "voided"),
    (Reason::NotVisible, "not_visible"),
    (Reason::NotIssued, "not_issued"),
    (Reason::NoEcho, "no_echo"),
    (Reason::AgentGone, "agent_gone"),
    (Reason::InputLost, "input_lost"),
];

const OUTCOMES: [(Outcome, &str); 4] = [(Outcome::Handed, "handed"), (Outcome::Answered, "answered"), (Outcome::NotAnswered, "not_answered"), (Outcome::Ended, "ended")];

fn code<T: PartialEq + Copy>(table: &[(T, &'static str)], v: T) -> &'static str {
    table.iter().find(|(t, _)| *t == v).map(|(_, c)| *c).expect("every value has its code")
}

fn value_of<T: Copy>(table: &[(T, &'static str)], c: &str, what: &str) -> Result<T, Fault> {
    table.iter().find(|(_, s)| *s == c).map(|(t, _)| *t).ok_or_else(|| broken(what))
}

/// A receipt's columns as stored: agent, generation, turn, progress, reason, result.
type RawReceipt = (Option<String>, Option<u32>, Option<u32>, String, Option<String>, Option<String>);

fn receipt_of((agent, generation, turn, progress, reason, result): RawReceipt) -> Result<Receipt, Fault> {
    let target = match (agent, generation) {
        (Some(a), Some(g)) => Some((id(AgentId::parse, &a)?, g)),
        (None, None) => None,
        _ => return Err(broken("a receipt with an agent and no generation, or the reverse")),
    };
    Ok(Receipt {
        target,
        turn,
        progress: value_of(&PROGRESS, &progress, "a receipt's progress that is not one")?,
        reason: reason.map(|c| value_of(&REASONS, &c, "a reason that is not one")).transpose()?,
        outcome: result.map(|c| value_of(&OUTCOMES, &c, "a result that is not one")).transpose()?,
    })
}

/// The columns of a message as [`message_row`] reads them: the text as bytes, cut to `?1`
/// bytes when it is longer than `?2` (bytes, so a NUL in it cuts nothing), `pos` as given,
/// and the receipt `d`.
fn columns(pos: &str) -> String {
    format!(
        "m.id, m.project_id, m.intent_id, m.thread_root, m.author, m.author_generation, m.author_turn, m.kind,
         CASE WHEN length(CAST(m.text AS BLOB)) > ?2 THEN substr(CAST(m.text AS BLOB), 1, ?1) ELSE CAST(m.text AS BLOB) END,
         length(CAST(m.text AS BLOB)) > ?2, m.record_kind, m.record_id, m.recipient, m.recipient_side, m.ord, m.void_at,
         m.resend_of, m.created_at, {pos},
         d.message_id, d.agent_id, d.generation, d.turn, d.progress, d.reason, d.result"
    )
}

/// The receipt joined to a message: the one of the side the message names.
const RECEIPT_JOIN: &str = "LEFT JOIN chat_delivery d ON d.message_id = m.id AND d.recipient = m.recipient AND d.owner = m.recipient_side";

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
    receipt: Option<RawReceipt>,
}

fn message_row(r: &Row<'_>) -> rusqlite::Result<Raw> {
    let generation: Option<u32> = r.get(5)?;
    let turn: Option<u32> = r.get(6)?;
    let record = match (r.get::<_, Option<String>>(10)?, r.get::<_, Option<String>>(11)?) {
        (Some(kind), Some(id)) => Some(RecordRef { kind, id }),
        _ => None,
    };
    let receipt = match r.get::<_, Option<String>>(19)? {
        Some(_) => Some((r.get(20)?, r.get(21)?, r.get(22)?, r.get(23)?, r.get(24)?, r.get(25)?)),
        None => None,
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
        receipt,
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
        ord: raw.ord,
        void_requested: raw.void,
        resend_of: raw.resend_of.as_deref().map(|r| id(MessageId::parse, r)).transpose()?,
        created_at: raw.created_at,
        pos: raw.pos,
        receipt: raw.receipt.map(receipt_of).transpose()?,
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

/// The waiting rows' columns, and the filter "no receipt of the side the message names".
const WAITING_COLUMNS: &str = "m.id, m.recipient, m.project_id, m.intent_id, m.ord, m.created_at";
const NO_RECEIPT: &str = "NOT EXISTS (SELECT 1 FROM chat_delivery d WHERE d.message_id = m.id AND d.recipient = m.recipient AND d.owner = m.recipient_side)";

type RawWaiting = (String, String, String, Option<String>, Option<Ord>, String);

fn waiting_row(r: &Row<'_>) -> rusqlite::Result<RawWaiting> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
}

fn waiting_of((m, recipient, project, intent, ord, created_at): RawWaiting) -> Result<Waiting, Fault> {
    Ok(Waiting {
        id: id(MessageId::parse, &m)?,
        recipient: recipient_of(&recipient)?,
        channel: ChannelKey { project: id(ProjectId::parse, &project)?, intent: intent.as_deref().map(|i| id(IntentId::parse, i)).transpose()? },
        ord,
        created_at,
    })
}

fn addressed_args(who: &Addressed) -> [Value; 3] {
    [text(&who.recipient.code()), opt(who.project.as_ref().map(|p| p.as_str())), opt(who.intent.as_ref().map(|i| i.as_str()))]
}

const ADDRESSED: &str = "m.recipient = ?1 AND (?2 IS NULL OR m.project_id = ?2) AND (?3 IS NULL OR m.intent_id = ?3)";

/// A delivery in progress: `accepted`, or `unconfirmed` with no reason.
const IN_PROGRESS: &str = "(d.progress = 'accepted' OR (d.progress = 'unconfirmed' AND d.reason IS NULL))";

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
        let (id, at) = new_id(conn)?;
        conn.prepare_cached(
            "INSERT INTO message(id, owner, created_at, project_id, intent_id, thread_root, author, author_generation, author_turn,
                                 kind, text, record_kind, record_id, recipient, recipient_side, ord, void_at, resend_of)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, NULL, ?17)",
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
        let sql = format!("SELECT {} FROM message m LEFT JOIN chat_order o ON o.message_id = m.id AND o.owner = ?4 {RECEIPT_JOIN} WHERE m.id = ?3", columns("o.pos"));
        let [prefix, whole] = cut_args(WHOLE);
        let args = [prefix, whole, text(id.as_str()), opt(orderer.map(owner).as_deref())];
        Ok(messages(view.conn(), &sql, &args)?.pop())
    }

    fn placed(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, upto: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        let [prefix, whole] = cut_args(cut);
        let mut args = vec![prefix, whole, text(channel.project.as_str()), text(intent_text(channel)), text(&owner(orderer)), int(upto), int(n as i64)];
        if let Some(r) = root {
            args.push(text(r.as_str()));
        }
        messages(view.conn(), &placed_sql(root.is_some()), &args)
    }

    fn top(&self, _: Own, view: &View<'_>, channel: &ChannelKey, orderer: &Side) -> Result<Pos, Fault> {
        view.conn()
            .prepare_cached("SELECT coalesce(max(pos), 0) FROM chat_order INDEXED BY chat_order_last WHERE project_id = ?1 AND intent_id = ?2 AND owner = ?3")
            .and_then(|mut st| st.query_row(params![channel.project.as_str(), intent_text(channel), owner(orderer)], |r| r.get(0)))
            .map_err(fault)
    }

    fn tail(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, boundary: Pos, from: &TailFrom<'_>, n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        let [prefix, whole] = cut_args(cut);
        let base = vec![prefix, whole, text(channel.project.as_str()), text(intent_text(channel)), text(&owner(orderer)), opt(root.map(|r| r.as_str())), int(n as i64), int(boundary)];
        let mut got = Vec::new();
        let ord_phase = match from {
            TailFrom::Newest => Some((Phase::OrdNewest, Vec::new())),
            TailFrom::Ord { ord, created_at, id } => Some((Phase::OrdAfter, vec![int(*ord), text(created_at), text(id.as_str())])),
            TailFrom::Rest { .. } => None,
        };
        if let Some((phase, cursor)) = ord_phase {
            got = messages(view.conn(), &tail_sql(channel, phase), &[base.clone(), cursor].concat())?;
        }
        if got.len() < n as usize {
            let mut args = base;
            args[6] = int((n as usize - got.len()) as i64);
            let (phase, cursor) = match from {
                TailFrom::Rest { created_at, id } => (Phase::RestAfter, vec![text(created_at), text(id.as_str())]),
                _ => (Phase::RestNewest, Vec::new()),
            };
            got.extend(messages(view.conn(), &tail_sql(channel, phase), &[args, cursor].concat())?);
        }
        Ok(got)
    }

    fn receipt(&self, _: Own, view: &View<'_>, key: &DeliveryKey) -> Result<Option<Receipt>, Fault> {
        let raw: Option<RawReceipt> = view
            .conn()
            .prepare_cached(
                "SELECT d.agent_id, d.generation, d.turn, d.progress, d.reason, d.result
                   FROM chat_delivery d JOIN message m ON m.id = d.message_id
                  WHERE d.message_id = ?1 AND d.recipient = ?2 AND d.owner = m.recipient_side",
            )
            .and_then(|mut st| st.query_row(params![key.message.as_str(), key.recipient.code()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).optional())
            .map_err(fault)?;
        raw.map(receipt_of).transpose()
    }

    fn held(&self, _: Own, unit: &Unit<'_>, key: &DeliveryKey) -> Result<Option<(Receipt, bool)>, Fault> {
        type Found = (RawReceipt, bool, Option<String>);
        let found: Option<Found> = unit
            .conn()
            .prepare_cached(
                "SELECT d.agent_id, d.generation, d.turn, d.progress, d.reason, d.result, m.id IS NOT NULL, m.recipient_side
                   FROM chat_delivery d LEFT JOIN message m ON m.id = d.message_id
                  WHERE d.message_id = ?1 AND d.recipient = ?2 AND d.owner = ?3",
            )
            .and_then(|mut st| {
                st.query_row(params![key.message.as_str(), key.recipient.code(), unit.owner()], |r| {
                    Ok(((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?), r.get(6)?, r.get(7)?))
                })
                .optional()
            })
            .map_err(fault)?;
        match found {
            Some((_, true, side)) if side.as_deref() != Some(unit.owner()) => Ok(None),
            Some((raw, here, _)) => Ok(Some((receipt_of(raw)?, here))),
            None => Ok(None),
        }
    }

    fn put_receipt(&self, _: Own, unit: &mut Unit<'_>, key: &DeliveryKey, r: &Receipt) -> Result<(), Fault> {
        let conn = unit.conn();
        let side: Option<Option<String>> =
            conn.prepare_cached("SELECT recipient_side FROM message WHERE id = ?1").and_then(|mut st| st.query_row([key.message.as_str()], |r| r.get(0)).optional()).map_err(fault)?;
        let at = now(conn)?;
        let values = params![
            key.message.as_str(),
            key.recipient.code(),
            unit.owner(),
            at,
            r.target.as_ref().map(|t| t.0.as_str()),
            r.target.as_ref().map(|t| t.1),
            r.turn,
            code(&PROGRESS, r.progress),
            r.reason.map(|c| code(&REASONS, c)),
            r.outcome.map(|c| code(&OUTCOMES, c)),
        ];
        match side {
            Some(s) if s.as_deref() != Some(unit.owner()) => Err(refused("a receipt is written by the side the message names")),
            Some(_) => {
                conn.prepare_cached(
                    "INSERT INTO chat_delivery(message_id, recipient, owner, created_at, updated_at, agent_id, generation, turn, progress, reason, result)
                     VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT(message_id, recipient, owner) DO UPDATE SET
                       updated_at = excluded.updated_at, agent_id = excluded.agent_id, generation = excluded.generation, turn = excluded.turn,
                       progress = excluded.progress, reason = excluded.reason, result = excluded.result",
                )
                .and_then(|mut st| st.execute(values))
                .map_err(fault)?;
                Ok(())
            }
            // The message left P: only this side's existing row changes.
            None => {
                let changed = conn
                    .prepare_cached(
                        "UPDATE chat_delivery SET updated_at = ?4, agent_id = ?5, generation = ?6, turn = ?7, progress = ?8, reason = ?9, result = ?10
                          WHERE message_id = ?1 AND recipient = ?2 AND owner = ?3",
                    )
                    .and_then(|mut st| st.execute(values))
                    .map_err(fault)?;
                if changed == 0 {
                    return Err(refused("no receipt is made for a message that is not here"));
                }
                Ok(())
            }
        }
    }

    fn busy(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<bool, Fault> {
        view.conn()
            .prepare_cached(&format!(
                "SELECT EXISTS (SELECT 1 FROM chat_delivery d INDEXED BY chat_delivery_agent LEFT JOIN message m ON m.id = d.message_id
                                 WHERE d.agent_id = ?1 AND {IN_PROGRESS} AND (m.id IS NULL OR d.owner = m.recipient_side))"
            ))
            .and_then(|mut st| st.query_row([agent.as_str()], |r| r.get(0)))
            .map_err(fault)
    }

    fn first_input(&self, _: Own, view: &View<'_>, who: &Addressed) -> Result<Option<Waiting>, Fault> {
        let raw: Option<RawWaiting> =
            view.conn().prepare_cached(&first_input_sql()).and_then(|mut st| st.query_row(params_from_iter(addressed_args(who)), waiting_row).optional()).map_err(fault)?;
        raw.map(waiting_of).transpose()
    }

    fn spoken_channels(&self, _: Own, view: &View<'_>, who: &Addressed) -> Result<Vec<ChannelKey>, Fault> {
        spoken_channels(view.conn(), who)
    }

    fn first_placed(&self, _: Own, view: &View<'_>, channel: &ChannelKey, orderer: &Side, codes: &[Recipient]) -> Result<Option<Waiting>, Fault> {
        let mut first: Option<(Pos, RawWaiting)> = None;
        for code in codes {
            let args = params![code.code(), channel.project.as_str(), intent_text(channel), owner(orderer)];
            let found: Option<(Pos, RawWaiting)> = view
                .conn()
                .prepare_cached(&first_placed_sql())
                .and_then(|mut st| st.query_row(args, |r| Ok((r.get(6)?, waiting_row(r)?))).optional())
                .map_err(fault)?;
            if let Some(f) = found
                && first.as_ref().is_none_or(|(pos, _)| f.0 < *pos)
            {
                first = Some(f);
            }
        }
        first.map(|(_, raw)| waiting_of(raw)).transpose()
    }

    fn first_unplaced(&self, _: Own, view: &View<'_>, channel: &ChannelKey, orderer: Option<&Side>, codes: &[Recipient]) -> Result<Option<Waiting>, Fault> {
        let mut first: Option<RawWaiting> = None;
        for code in codes {
            let args = params![code.code(), channel.project.as_str(), channel.intent.as_ref().map(|i| i.as_str()), orderer.map(owner)];
            let found: Option<RawWaiting> = view.conn().prepare_cached(&first_unplaced_sql()).and_then(|mut st| st.query_row(args, waiting_row).optional()).map_err(fault)?;
            if let Some(f) = found
                && first.as_ref().is_none_or(|w| (&f.5, &f.0) < (&w.5, &w.0))
            {
                first = Some(f);
            }
        }
        first.map(waiting_of).transpose()
    }

    fn settle(&self, _: Own, unit: &mut Unit<'_>, key: &DeliveryKey, orderer: Option<&Side>) -> Result<(), Fault> {
        settle(unit.conn(), unit.owner(), key.message.as_str(), &key.recipient.code(), orderer.map(owner).as_deref())
    }

    fn inputs_for(&self, _: Own, view: &View<'_>, side: &Side, after: Option<Ord>, limit: u32) -> Result<Vec<Waiting>, Fault> {
        let sql = format!("SELECT {WAITING_COLUMNS} FROM message m INDEXED BY message_side WHERE m.recipient_side = ?1 AND m.ord > ?2 AND {NO_RECEIPT} ORDER BY m.ord LIMIT ?3");
        let raws: Vec<RawWaiting> = view
            .conn()
            .prepare_cached(&sql)
            .and_then(|mut st| st.query_map(params![owner(side), after.unwrap_or(i64::MIN), limit], waiting_row)?.collect())
            .map_err(fault)?;
        raws.into_iter().map(waiting_of).collect()
    }

    fn in_progress(&self, _: Own, view: &View<'_>, side: &Side) -> Result<Vec<(DeliveryKey, Receipt, bool)>, Fault> {
        type Found = (String, String, RawReceipt, bool, Option<String>);
        let me = owner(side);
        let rows: Vec<Found> = view
            .conn()
            .prepare_cached(&format!(
                "SELECT d.message_id, d.recipient, d.agent_id, d.generation, d.turn, d.progress, d.reason, d.result, m.id IS NOT NULL, m.recipient_side
                   FROM chat_delivery d INDEXED BY chat_delivery_open LEFT JOIN message m ON m.id = d.message_id
                  WHERE d.owner = ?1 AND {IN_PROGRESS} ORDER BY d.message_id"
            ))
            .and_then(|mut st| {
                st.query_map([&me], |r| Ok((r.get(0)?, r.get(1)?, (r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?), r.get(8)?, r.get(9)?)))?.collect()
            })
            .map_err(fault)?;
        rows.into_iter()
            .filter(|(.., here, s)| !*here || s.as_deref() == Some(me.as_str()))
            .map(|(m, recipient, raw, here, _)| Ok((DeliveryKey { message: id(MessageId::parse, &m)?, recipient: recipient_of(&recipient)? }, receipt_of(raw)?, here)))
            .collect()
    }

    fn bound_to(&self, _: Own, view: &View<'_>, turn: &Turn) -> Result<Bound, Fault> {
        type Found = (String, String, RawReceipt, Option<String>, Option<String>, Option<String>);
        let found: Vec<Found> = view
            .conn()
            .prepare_cached(
                "SELECT d.message_id, d.recipient, d.agent_id, d.generation, d.turn, d.progress, d.reason, d.result,
                        m.project_id, m.intent_id, m.thread_root
                   FROM chat_delivery d INDEXED BY chat_delivery_turn LEFT JOIN message m ON m.id = d.message_id
                  WHERE d.agent_id = ?1 AND d.generation = ?2 AND d.turn = ?3 AND (m.id IS NULL OR d.owner = m.recipient_side)
                  ORDER BY d.message_id LIMIT 2",
            )
            .and_then(|mut st| {
                st.query_map(params![turn.agent.as_str(), turn.generation, turn.n], |r| {
                    Ok((r.get(0)?, r.get(1)?, (r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?), r.get(8)?, r.get(9)?, r.get(10)?))
                })?
                .collect()
            })
            .map_err(fault)?;
        let (message, recipient, raw, project, intent, root) = match found.len() {
            0 => return Ok(Bound::Nothing),
            1 => found.into_iter().next().expect("one row"),
            _ => return Ok(Bound::Several),
        };
        let place = match project {
            Some(p) => Some((
                ChannelKey { project: id(ProjectId::parse, &p)?, intent: intent.as_deref().map(|i| id(IntentId::parse, i)).transpose()? },
                root.as_deref().map(|r| id(MessageId::parse, r)).transpose()?,
            )),
            None => None,
        };
        Ok(Bound::One(InTurn { key: DeliveryKey { message: id(MessageId::parse, &message)?, recipient: recipient_of(&recipient)? }, receipt: receipt_of(raw)?, place }))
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

    fn mention_place_after(&self, _: Own, view: &View<'_>, after: Option<&MentionPlace>) -> Result<Option<MentionPlace>, Fault> {
        let after: [String; 4] = match after {
            Some(p) => [p.channel.project.to_string(), intent_text(&p.channel).to_string(), p.root.as_ref().map_or(String::new(), |r| r.to_string()), owner(&p.orderer)],
            None => Default::default(),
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

/// A page of placed messages at or below `?6` on the place index (perf.md 3 item 1), newest
/// first: the main line, or a thread (`?8` its root, when it is a main-line message, and its replies).
/// Without statistics the planner may take another index of `chat_order`, so it is named.
fn placed_sql(thread: bool) -> String {
    if thread {
        format!(
            "SELECT {}
               FROM (SELECT ?8 AS id WHERE EXISTS (SELECT 1 FROM message r WHERE r.id = ?8 AND r.thread_root IS NULL) UNION ALL
                     SELECT x.message_id FROM chat_order x INDEXED BY chat_order_place
                      WHERE x.project_id = ?3 AND x.intent_id = ?4 AND x.thread_root = ?8 AND x.owner = ?5 AND x.pos <= ?6) t
              CROSS JOIN chat_order o ON o.message_id = t.id AND o.owner = ?5
               JOIN message m ON m.id = o.message_id {RECEIPT_JOIN}
              WHERE o.pos <= ?6 AND o.project_id = ?3 AND o.intent_id = ?4
              ORDER BY o.pos DESC LIMIT ?7",
            columns("o.pos")
        )
    } else {
        format!(
            "SELECT {} FROM chat_order o INDEXED BY chat_order_place JOIN message m ON m.id = o.message_id {RECEIPT_JOIN}
              WHERE o.project_id = ?3 AND o.intent_id = ?4 AND o.thread_root = '' AND o.owner = ?5 AND o.pos <= ?6
              ORDER BY o.pos DESC LIMIT ?7",
            columns("o.pos")
        )
    }
}

/// Which part of the tail a query reads: the messages with an `ord` or those without, from
/// the newest or after a cursor.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    OrdNewest,
    OrdAfter,
    RestNewest,
    RestAfter,
}

/// The tail of a place, newest first: messages another stream wrote that `?5` had not placed
/// at or below `?8` (their `pos` if placed since). `?6` is the thread's root, or none for the
/// main line. After a cursor (`?9`, `?10`, `?11` = ord, time, id; or `?9`, `?10` = time, id)
/// the whole cursor bounds the index search, so a deep cursor seeks to its place instead of
/// reading the newer tail again, also within one millisecond.
fn tail_sql(channel: &ChannelKey, phase: Phase) -> String {
    let (part, order) = match phase {
        Phase::OrdNewest => ("m.ord IS NOT NULL", "m.ord DESC, m.created_at DESC, m.id DESC"),
        Phase::OrdAfter => ("m.ord IS NOT NULL AND (m.ord, m.created_at, m.id) < (?9, ?10, ?11)", "m.ord DESC, m.created_at DESC, m.id DESC"),
        Phase::RestNewest => ("m.ord IS NULL", "m.created_at DESC, m.id DESC"),
        Phase::RestAfter => ("m.ord IS NULL AND (m.created_at, m.id) < (?9, ?10)", "m.created_at DESC, m.id DESC"),
    };
    format!(
        "SELECT {} FROM {} {RECEIPT_JOIN}
          WHERE {} AND m.owner <> ?5 AND {part}
            AND (CASE WHEN ?6 IS NULL THEN m.thread_root IS NULL
                      ELSE m.thread_root = ?6 OR (m.id = ?6 AND m.thread_root IS NULL) END)
            AND NOT EXISTS (SELECT 1 FROM chat_order o WHERE o.message_id = m.id AND o.owner = ?5 AND o.pos <= ?8)
          ORDER BY {order} LIMIT ?7",
        columns("(SELECT o.pos FROM chat_order o WHERE o.message_id = m.id AND o.owner = ?5)"),
        of_channel(channel),
        channel_where(channel)
    )
}

/// The channels where the recipient `w` has messages written in a machine stream, one index
/// seek each however long its history there: within `w`'s project if it has one, and only
/// `w`'s intent if it has one.
fn spoken_channels(conn: &Connection, w: &Addressed) -> Result<Vec<ChannelKey>, Fault> {
    let code = w.recipient.code();
    let one = |sql: &str, args: &[Value]| -> Result<Option<String>, Fault> {
        conn.prepare_cached(sql).and_then(|mut st| st.query_row(params_from_iter(args), |r| r.get(0)).optional()).map_err(fault)
    };
    let projects = match &w.project {
        Some(p) => vec![p.to_string()],
        None => {
            let mut all = Vec::new();
            while let Some(p) = one(SPOKEN_PROJECT_AFTER, &[text(&code), text(all.last().map_or("", String::as_str))])? {
                all.push(p);
            }
            all
        }
    };
    let mut channels = Vec::new();
    for p in projects {
        let project = id(ProjectId::parse, &p)?;
        let has = |intent: Option<&str>| -> Result<bool, Fault> {
            conn.prepare_cached(SPOKEN_IN).and_then(|mut st| st.query_row(params![code, p, intent], |r| r.get(0))).map_err(fault)
        };
        match &w.intent {
            Some(i) => {
                if has(Some(i.as_str()))? {
                    channels.push(ChannelKey { project, intent: Some(i.clone()) });
                }
            }
            None => {
                if has(None)? {
                    channels.push(ChannelKey { project: project.clone(), intent: None });
                }
                let mut after = String::new();
                while let Some(i) = one(SPOKEN_INTENT_AFTER, &[text(&code), text(&p), text(&after)])? {
                    channels.push(ChannelKey { project: project.clone(), intent: Some(id(IntentId::parse, &i)?) });
                    after = i;
                }
            }
        }
    }
    Ok(channels)
}

/// The next project after `?2` where the recipient `?1` has machine-stream messages.
const SPOKEN_PROJECT_AFTER: &str = "SELECT project_id FROM message INDEXED BY message_spoken WHERE recipient = ?1 AND ord IS NULL AND project_id > ?2 ORDER BY project_id LIMIT 1";
/// Whether the recipient `?1` has machine-stream messages in the channel `(?2, ?3)`.
const SPOKEN_IN: &str = "SELECT EXISTS (SELECT 1 FROM message INDEXED BY message_spoken WHERE recipient = ?1 AND ord IS NULL AND project_id = ?2 AND intent_id IS ?3)";
/// The next intent of project `?2` after `?3` where the recipient `?1` has machine-stream messages.
const SPOKEN_INTENT_AFTER: &str = "SELECT intent_id FROM message INDEXED BY message_spoken WHERE recipient = ?1 AND ord IS NULL AND project_id = ?2 AND intent_id > ?3 ORDER BY intent_id LIMIT 1";

/// Whether the settled row `s` still stands: the receipt inserted by the unit that wrote it is
/// here as it was inserted. Every receipt it relies on was there before that one, in the same
/// stream, and a receipt is never deleted but with its whole stream; so a copy of that stream
/// that has this receipt has them all (a replaced P that lacks it voids the row).
const STANDS: &str = "EXISTS (SELECT 1 FROM chat_delivery d WHERE d.message_id = s.receipt_id AND d.recipient = s.recipient AND d.owner = s.side AND d.created_at = s.receipt_at)";

/// Whether its arrival bound stands: the message it ends at is still at that rowid, so every
/// message that came since has a higher one (SQLite gives a new row one more than the largest).
const ARRIVED_STANDS: &str = "(s.arrived = 0 OR EXISTS (SELECT 1 FROM message a WHERE a.rowid = s.arrived AND a.id = s.arrived_id))";

/// Whether its position stands: the orderer's row it ends at is still there as it was, so the
/// rows below it are the ones it was derived from (an orderer gives positions in its own
/// order of writing; a replaced copy that lacks this row voids the row).
const PLACED_STANDS: &str =
    "(s.placed = 0 OR EXISTS (SELECT 1 FROM chat_order p WHERE p.message_id = s.placed_id AND p.owner = s.orderer AND p.pos = s.placed AND p.created_at = s.placed_at))";

/// A channel's first waiting machine-stream message for the code `?1` by the `pos` its orderer
/// `?4` gave it, with that `pos`: the channel's placed messages are walked in that order, so
/// the order within the channel is `pos` and nothing else, from the highest position that
/// still stands as settled for the code (`chat_settled`) up to the first one waiting. What it
/// visits is what lies between, not what was handed over before. It visits nothing when no
/// message of the code came after its arrival bound: then none waits.
fn first_placed_sql() -> String {
    format!(
        "SELECT {WAITING_COLUMNS}, o.pos FROM chat_order o INDEXED BY chat_order_last CROSS JOIN message m ON m.id = o.message_id
          WHERE EXISTS (SELECT 1 FROM message n INDEXED BY message_spoken
                         WHERE n.recipient = ?1 AND n.ord IS NULL AND n.project_id = ?2 AND n.intent_id IS nullif(?3, '') AND n.rowid > {})
            AND o.project_id = ?2 AND o.intent_id = ?3 AND o.owner = ?4
            AND o.pos > coalesce((SELECT max(s.placed) FROM chat_settled s
                                   WHERE s.recipient = ?1 AND s.project_id = ?2 AND s.intent_id = ?3 AND s.orderer = ?4 AND {STANDS} AND {PLACED_STANDS}), 0)
            AND m.ord IS NULL AND m.recipient = ?1 AND {NO_RECEIPT}
          ORDER BY o.pos LIMIT 1",
        arrived_bound("?3")
    )
}

/// The highest arrival bound that stands for the code `?1` in the channel `(?2, intent)`.
fn arrived_bound(intent: &str) -> String {
    format!(
        "coalesce((SELECT max(s.arrived) FROM chat_settled s
                    WHERE s.recipient = ?1 AND s.project_id = ?2 AND s.intent_id = {intent} AND {STANDS} AND {ARRIVED_STANDS}), 0)"
    )
}

/// A channel's first waiting machine-stream message for the code `?1` that its orderer `?4`
/// has not placed (none: the channel has no orderer now, so none is placed), by time and id.
/// Only the messages that came after the arrival bound that stands for the code are looked at.
fn first_unplaced_sql() -> String {
    format!(
        "SELECT {WAITING_COLUMNS} FROM message m INDEXED BY message_spoken
          WHERE m.recipient = ?1 AND m.ord IS NULL AND m.project_id = ?2 AND m.intent_id IS ?3
            AND m.rowid > {}
            AND {NO_RECEIPT}
            AND (?4 IS NULL OR NOT EXISTS (SELECT 1 FROM chat_order o WHERE o.message_id = m.id AND o.owner = ?4))
          ORDER BY m.created_at, m.id LIMIT 1",
        arrived_bound("coalesce(?3, '')")
    )
}

/// After the side `side` inserted the receipt of `(message, code)`: moves how far its receipts
/// settle the code's machine-stream messages in the message's channel (`chat_settled`), in the
/// same unit. Two bounds, each from where the row that stands left it (from nothing when none
/// stands) and up to the first message that is not settled for this side:
/// - by arrival here (rowid): a message of the code that names this side and has its receipt;
/// - by the orderer's `pos`, when the channel has one: an order row whose message is here and
///   is not the code's machine-stream message, or is one that names this side and has its
///   receipt. A placed message not here yet stops it: it may be the code's.
///
/// What it passes, it passes once; a row that no longer stands is derived again from the
/// synced rows. The row's own receipt is the one just inserted.
fn settle(conn: &Connection, side: &str, message: &str, code: &str, orderer: Option<&str>) -> Result<(), Fault> {
    let place: Option<(String, Option<String>)> =
        conn.prepare_cached("SELECT project_id, intent_id FROM message WHERE id = ?1").and_then(|mut st| st.query_row([message], |r| Ok((r.get(0)?, r.get(1)?))).optional()).map_err(fault)?;
    let Some((project, intent)) = place else { return Ok(()) };
    let intent_key = intent.clone().unwrap_or_default();
    let at: Option<String> = conn
        .prepare_cached("SELECT created_at FROM chat_delivery WHERE message_id = ?1 AND recipient = ?2 AND owner = ?3")
        .and_then(|mut st| st.query_row([message, code, side], |r| r.get(0)).optional())
        .map_err(fault)?;
    let Some(at) = at else { return Ok(()) };
    type Was = ((i64, String), (String, i64, String, String), bool, bool);
    let was: Option<Was> = conn
        .prepare_cached(&format!(
            "SELECT s.arrived, s.arrived_id, s.orderer, s.placed, s.placed_id, s.placed_at, {STANDS} AND {ARRIVED_STANDS}, {STANDS} AND {PLACED_STANDS}
               FROM chat_settled s WHERE s.recipient = ?1 AND s.project_id = ?2 AND s.intent_id = ?3 AND s.side = ?4"
        ))
        .and_then(|mut st| st.query_row([code, &project, &intent_key, side], |r| Ok(((r.get(0)?, r.get(1)?), (r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?), r.get(6)?, r.get(7)?))).optional())
        .map_err(fault)?;
    let (mut arrived, mut by_pos) = ((0, String::new()), (String::new(), 0, String::new(), String::new()));
    if let Some((a, p, arrived_stands, placed_stands)) = was {
        if arrived_stands {
            arrived = a;
        }
        if placed_stands {
            by_pos = p;
        }
    }
    {
        let mut st = conn.prepare_cached(SETTLED_BY_ARRIVAL).map_err(fault)?;
        let mut rows = st.query(params![code, project, intent, arrived.0, side]).map_err(fault)?;
        while let Some(r) = rows.next().map_err(fault)? {
            if !r.get::<_, bool>(2).map_err(fault)? {
                break;
            }
            arrived = (r.get(0).map_err(fault)?, r.get(1).map_err(fault)?);
        }
    }
    if let Some(o) = orderer {
        if by_pos.0 != o {
            by_pos = (o.to_string(), 0, String::new(), String::new());
        }
        let mut st = conn.prepare_cached(SETTLED_BY_POS).map_err(fault)?;
        let mut rows = st.query(params![code, project, intent_key, o, side, by_pos.1]).map_err(fault)?;
        while let Some(r) = rows.next().map_err(fault)? {
            if !r.get::<_, bool>(3).map_err(fault)? {
                break;
            }
            (by_pos.1, by_pos.2, by_pos.3) = (r.get(0).map_err(fault)?, r.get(1).map_err(fault)?, r.get(2).map_err(fault)?);
        }
    }
    let (orderer, placed, placed_id, placed_at) = by_pos;
    conn.prepare_cached(
        "INSERT INTO chat_settled(recipient, project_id, intent_id, side, receipt_id, receipt_at, arrived, arrived_id, orderer, placed, placed_id, placed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT(recipient, project_id, intent_id, side) DO UPDATE SET
           receipt_id = excluded.receipt_id, receipt_at = excluded.receipt_at, arrived = excluded.arrived, arrived_id = excluded.arrived_id,
           orderer = excluded.orderer, placed = excluded.placed, placed_id = excluded.placed_id, placed_at = excluded.placed_at",
    )
    .and_then(|mut st| st.execute(params![code, project, intent_key, side, message, at, arrived.0, arrived.1, orderer, placed, placed_id, placed_at]))
    .map_err(fault)?;
    Ok(())
}

/// The code `?1`'s machine-stream messages of the channel `(?2, ?3)` that came after the rowid
/// `?4`, in the order they came, each with whether it names the side `?5` and has its receipt.
const SETTLED_BY_ARRIVAL: &str = "SELECT m.rowid, m.id,
           m.recipient_side IS ?5 AND EXISTS (SELECT 1 FROM chat_delivery d WHERE d.message_id = m.id AND d.recipient = m.recipient AND d.owner = ?5)
      FROM message m INDEXED BY message_spoken
     WHERE m.recipient = ?1 AND m.ord IS NULL AND m.project_id = ?2 AND m.intent_id IS ?3 AND m.rowid > ?4
     ORDER BY m.rowid";

/// The orderer `?4`'s rows of the channel `(?2, ?3)` after `?6`, by `pos`, each with whether
/// it is settled for the code `?1` on the side `?5`: its message is here, and is not the
/// code's machine-stream message or names that side and has its receipt.
const SETTLED_BY_POS: &str = "SELECT o.pos, o.message_id, o.created_at,
           m.id IS NOT NULL AND (m.ord IS NOT NULL OR m.recipient IS NOT ?1
             OR (m.recipient_side IS ?5 AND EXISTS (SELECT 1 FROM chat_delivery d WHERE d.message_id = m.id AND d.recipient = m.recipient AND d.owner = ?5)))
      FROM chat_order o INDEXED BY chat_order_last LEFT JOIN message m ON m.id = o.message_id
     WHERE o.project_id = ?2 AND o.intent_id = ?3 AND o.owner = ?4 AND o.pos > ?6
     ORDER BY o.pos";

/// The waiting input of a recipient with the lowest `ord`.
fn first_input_sql() -> String {
    format!("SELECT {WAITING_COLUMNS} FROM message m INDEXED BY message_recipient WHERE {ADDRESSED} AND m.ord IS NOT NULL AND {NO_RECEIPT} ORDER BY m.ord LIMIT 1")
}

/// The next place with placed messages for the user after `(?1, ?2, ?3, ?4)`: a few seeks
/// of the partial index of those rows, however many messages each place has. (A row-value
/// range over the four columns visits the rest of the place's rows instead.)
const MENTION_PLACE_AFTER: &str = "SELECT p, i, r, o FROM (
      SELECT * FROM (SELECT project_id p, intent_id i, thread_root r, owner o FROM chat_order INDEXED BY chat_order_mention
                      WHERE at_human = 1 AND project_id = ?1 AND intent_id = ?2 AND thread_root = ?3 AND owner > ?4 ORDER BY owner LIMIT 1)
      UNION ALL
      SELECT * FROM (SELECT project_id, intent_id, thread_root, owner FROM chat_order INDEXED BY chat_order_mention
                      WHERE at_human = 1 AND project_id = ?1 AND intent_id = ?2 AND thread_root > ?3 ORDER BY thread_root, owner LIMIT 1)
      UNION ALL
      SELECT * FROM (SELECT project_id, intent_id, thread_root, owner FROM chat_order INDEXED BY chat_order_mention
                      WHERE at_human = 1 AND project_id = ?1 AND intent_id > ?2 ORDER BY intent_id, thread_root, owner LIMIT 1)
      UNION ALL
      SELECT * FROM (SELECT project_id, intent_id, thread_root, owner FROM chat_order INDEXED BY chat_order_mention
                      WHERE at_human = 1 AND project_id > ?1 ORDER BY project_id, intent_id, thread_root, owner LIMIT 1))
    ORDER BY p, i, r, o LIMIT 1";

/// The user's unread messages of one place: the read position is the lower bound of the
/// index search, so only the rows after it are visited, each joined to its message by key
/// (an order row whose message is not here is not counted).
const UNREAD_IN: &str = "SELECT count(*) FROM chat_order o INDEXED BY chat_order_mention JOIN message m ON m.id = o.message_id
      WHERE o.at_human = 1 AND o.project_id = ?1 AND o.intent_id = ?2 AND o.thread_root = ?3 AND o.owner = ?4
        AND o.pos > coalesce((SELECT r.upto FROM chat_read r
                               WHERE r.project_id = ?1 AND r.intent_id = ?2 AND r.thread_root = ?3 AND r.owner = ?5), 0)";

/// Chat's notice for the tables a commit changed.
fn changed(tables: &[&str]) -> ChatChanged {
    let has = |t: &str| tables.iter().any(|x| x.eq_ignore_ascii_case(t));
    ChatChanged { messages: has("message") || has("chat_order"), deliveries: has("chat_delivery"), read_positions: has("chat_read") }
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
    fn a_fully_read_place_counts_its_unread_without_visiting_its_history() {
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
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
        assert!(p.contains("chat_order_mention (project_id=? AND intent_id=? AND thread_root=? AND owner=? AND pos>?)"), "{p}");
    }

    #[test]
    fn the_first_waiting_input_is_found_without_reading_the_queue() {
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, false);
            seen.push(steps(&c, &first_input_sql(), &[text(WORKER), Value::Null, Value::Null]));
            let side = steps(&c, &format!("SELECT {WAITING_COLUMNS} FROM message m INDEXED BY message_side WHERE m.recipient_side = ?1 AND m.ord > ?2 AND {NO_RECEIPT} ORDER BY m.ord LIMIT ?3"), &[text(X), int(i64::MIN), int(50)]);
            assert!(side < 2_000, "50 inputs of the side read in {side} steps");
        }
        assert!(seen[1] - seen[0] < 10, "steps with 60 and 60,000 queued: {seen:?}");
    }

    #[test]
    fn a_tail_page_and_a_placing_unit_of_a_long_backlog_read_their_own_rows() {
        let key = ChannelKey { project: ProjectId::parse(P).unwrap(), intent: Some(IntentId::parse(I).unwrap()) };
        let (mut newest, mut deep, mut deep_rest, mut arrived) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for n in [600, 60_000] {
            let c = db();
            channel(&c, n, false);
            let [prefix, whole] = cut_args(WHOLE);
            let base = vec![prefix, whole, text(P), text(I), text(X), Value::Null, int(51), int(0)];
            newest.push(steps(&c, &tail_sql(&key, Phase::OrdNewest), &base));
            // 51 before the 55th: near the oldest end of the tail, every message in one
            // millisecond (the hardest place for a cursor).
            let id55 = text("0193a000-0000-7000-8000-000000000037");
            let at = text("2026-12-01T00:00:00.000Z");
            deep.push(steps(&c, &tail_sql(&key, Phase::OrdAfter), &[base.clone(), vec![int(55), at.clone(), id55.clone()]].concat()));
            arrived.push(steps(&c, &arrived_sql(&key), &[Value::Null, Value::Null, text(P), text(I), text(X), int(500)]));
            c.execute("UPDATE message SET ord = NULL, owner = ?1", ["0193a000-0000-7000-8000-0000000000cc"]).unwrap();
            deep_rest.push(steps(&c, &tail_sql(&key, Phase::RestAfter), &[base, vec![at, id55]].concat()));
            for sql in [tail_sql(&key, Phase::OrdNewest), tail_sql(&key, Phase::OrdAfter), tail_sql(&key, Phase::RestAfter), arrived_sql(&key)] {
                assert!(!plan(&c, &sql).contains("TEMP B-TREE"), "{}", plan(&c, &sql));
            }
        }
        for (what, seen) in [("newest", &newest), ("deep, with ord", &deep), ("deep, without ord", &deep_rest), ("placing 500", &arrived)] {
            assert!(seen[1] - seen[0] < 100, "steps for {what} in a backlog of 600 and of 60,000: {seen:?}");
        }
    }

    #[test]
    fn a_channels_head_is_found_by_pos_without_reading_the_local_queue() {
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            for reversed in [false, true] {
                let c = db();
                for_the_worker(&c, n);
                // All in one millisecond; reversed, the ids run against the positions (the
                // hardest order for anything but pos).
                if reversed {
                    c.execute("UPDATE chat_order SET pos = ?1 + 1 - pos", [n]).unwrap();
                }
                let first: String = c.query_row("SELECT message_id FROM chat_order WHERE pos = 1", [], |r| r.get(0)).unwrap();
                assert_eq!(head(&c).0.as_deref(), Some(first.as_str()), "the head is pos 1");
                seen.push((n, reversed, head(&c).1, steps(&c, SPOKEN_IN, &[text(WORKER), text(P), text(I)]), steps(&c, SPOKEN_INTENT_AFTER, &[text(WORKER), text(P), text("")])));
            }
        }
        for q in [|s: &(i64, bool, i32, i32, i32)| s.2, |s: &(i64, bool, i32, i32, i32)| s.3, |s: &(i64, bool, i32, i32, i32)| s.4] {
            let (lo, hi) = (seen.iter().map(q).min().unwrap(), seen.iter().map(q).max().unwrap());
            assert!(hi - lo < 50 && hi < 300, "steps (queue, reversed, head, has, next channel): {seen:?}");
        }
        let p = plan(&db(), &first_placed_sql());
        assert!(p.contains("SEARCH o USING INDEX chat_order_last (project_id=? AND intent_id=? AND owner=? AND pos>?)"), "{p}");
        assert!(!p.contains("TEMP B-TREE") && !p.contains("SCAN"), "{p}");
        let p = plan(&db(), &first_unplaced_sql());
        assert!(p.contains("SEARCH m USING INDEX message_spoken (recipient=? AND ord=? AND project_id=? AND intent_id=? AND rowid>?)"), "{p}");
        assert!(!p.contains("SCAN"), "{p}");
    }

    /// `n` messages of the team for the worker in one intent channel, placed by X in order.
    fn for_the_worker(c: &Connection, n: i64) {
        channel(c, n, true);
        c.execute("UPDATE message SET recipient = ?1, recipient_side = ?2", params![WORKER, X]).unwrap();
        c.execute("UPDATE chat_order SET at_human = 0", []).unwrap();
    }

    /// What `next_for` asks of one channel for the worker, as it asks it: the head by `pos`, or
    /// else the first unplaced one; with the VM steps both took.
    fn head(c: &Connection) -> (Option<String>, i32) {
        let args = [text(WORKER), text(P), text(I), text(X)];
        let placed: Option<String> = c.query_row(&first_placed_sql(), params_from_iter(&args), |r| r.get(0)).optional().unwrap();
        let mut cost = steps(c, &first_placed_sql(), &args);
        if placed.is_some() {
            return (placed, cost);
        }
        let unplaced: Option<String> = c.query_row(&first_unplaced_sql(), params_from_iter(&args), |r| r.get(0)).optional().unwrap();
        cost += steps(c, &first_unplaced_sql(), &args);
        (unplaced, cost)
    }

    /// The worker's side gives the message at `pos` a final receipt, as `accept` does: the
    /// receipt, then what it settles, in the same unit.
    fn receipt_at(c: &Connection, pos: i64) {
        let id: String = c.query_row("SELECT message_id FROM chat_order WHERE project_id = ?1 AND intent_id = ?2 AND owner = ?3 AND pos = ?4", params![P, I, X, pos], |r| r.get(0)).unwrap();
        c.execute(
            "INSERT INTO chat_delivery VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'then', ?4, 1, NULL, 'not_accepted', 'agent_closed', NULL)",
            params![id, WORKER, X, WORKER],
        )
        .unwrap();
        settle(c, X, &id, WORKER, Some(X)).unwrap();
    }

    #[test]
    fn the_next_delivery_seeks_past_what_was_handed_over() {
        // Code review P2-2 of the third round: the head of a 60,000-message channel at depth.
        let n = 60_000;
        let c = db();
        for_the_worker(&c, n);
        let mut seen = Vec::new();
        let mut done = 0;
        for k in [1, 60, 30_000, 60_000, n + 1] {
            if k > 1 {
                // Receipts written around chat up to k - 2 (as a copy of the stream would bring
                // them), the last one by the side: what it settles is derived from them all.
                c.execute(
                    "INSERT INTO chat_delivery SELECT o.message_id, ?1, ?2, 'then', 'then', ?3, 1, NULL, 'not_accepted', 'agent_closed', NULL
                       FROM chat_order o WHERE o.pos > ?4 AND o.pos < ?5",
                    params![WORKER, X, WORKER, done, k - 1],
                )
                .unwrap();
                receipt_at(&c, k - 1);
                done = k - 1;
            }
            let (got, cost) = head(&c);
            let want: Option<String> = c.query_row("SELECT message_id FROM chat_order WHERE pos = ?1", [k], |r| r.get(0)).optional().unwrap();
            assert_eq!(got, want, "the head at {k}");
            seen.push((k, cost));
        }
        assert!(seen.iter().all(|(_, cost)| *cost < 300), "VM steps of the head with the first waiting at 1, 60, 30,000, 60,000 and none: {seen:?}");
    }

    #[test]
    fn an_agent_with_nothing_waiting_does_not_walk_what_others_were_given_since() {
        let n = 60_000;
        let c = db();
        for_the_worker(&c, n);
        c.execute("UPDATE message SET recipient = 'agent:0193a000-0000-7000-8000-0000000000f9' WHERE id <> (SELECT message_id FROM chat_order WHERE pos = 1)", []).unwrap();
        receipt_at(&c, 1);
        let (got, cost) = head(&c);
        assert_eq!(got, None);
        assert!(cost < 300, "VM steps of the worker's head behind 59,999 messages for another: {cost}");
    }

    #[test]
    fn draining_a_channel_costs_the_same_for_each_message() {
        let mut total = Vec::new();
        for n in [1_000, 2_000] {
            let mut c = db();
            for_the_worker(&c, n);
            let count = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            let counted = std::sync::Arc::clone(&count);
            c.progress_handler(
                1,
                Some(move || {
                    counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    false
                }),
            )
            .unwrap();
            for k in 1..=n {
                let args = [text(WORKER), text(P), text(I), text(X)];
                let id: String = c.query_row(&first_placed_sql(), params_from_iter(&args), |r| r.get(0)).unwrap();
                let pos: i64 = c.query_row("SELECT pos FROM chat_order WHERE message_id = ?1", [&id], |r| r.get(0)).unwrap();
                assert_eq!(pos, k);
                receipt_at(&c, k);
            }
            assert_eq!(head(&c).0, None);
            total.push(count.load(std::sync::atomic::Ordering::Relaxed));
        }
        assert!(total[1] * 10 < total[0] * 22, "VM steps to drain 1,000 and 2,000 messages: {total:?}");
    }

    #[test]
    fn a_page_is_read_on_the_place_index() {
        let c = db();
        let p = plan(&c, &placed_sql(false));
        assert!(p.contains("SEARCH o USING INDEX chat_order_place (project_id=? AND intent_id=? AND thread_root=? AND pos<?)"), "{p}");
        assert!(!p.contains("TEMP B-TREE") && !p.contains("SCAN"), "{p}");
        let p = plan(&c, &placed_sql(true));
        assert!(p.contains("SEARCH x USING INDEX chat_order_place (project_id=? AND intent_id=? AND thread_root=? AND pos<?)"), "{p}");
        assert!(p.contains("SEARCH o USING INDEX sqlite_autoindex_chat_order_1 (message_id=? AND owner=?)"), "{p}");
        assert!(!p.contains("SCAN o") && !p.contains("SCAN x") && !p.contains("SCAN m"), "{p}");
    }

    #[test]
    fn the_notice_names_what_changed() {
        assert_eq!(changed(&["chat_order"]), ChatChanged { messages: true, ..Default::default() });
        assert_eq!(changed(&["chat_delivery", "task"]), ChatChanged { deliveries: true, ..Default::default() });
        assert_eq!(changed(&["task"]), ChatChanged::default());
    }
}
