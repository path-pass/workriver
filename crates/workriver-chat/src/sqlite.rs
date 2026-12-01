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
//! Two local, unsynced tables besides, derived from those four and registered with the store
//! as derived, so that every whole-content apply empties them: `chat_settled` and
//! `chat_settled_input` (NOTES, Deviations). Chat's whole share of the schema is [`part`],
//! the one thing an assembler takes of it; the lookup that relies on those tables refuses a
//! store that does not register them as derived. It says how far a recipient code's machine-stream messages in a
//! channel are settled, so that finding the next delivery starts after what was handed over
//! instead of walking it again.

use workriver_store::rusqlite::types::Value;
use workriver_store::rusqlite::{self, Connection, OptionalExtension, Row, params, params_from_iter};
use workriver_store::{Part, Sqlite, Stream, Streams, Table, Unit, Version, View, fault};
use workriver_unit::{Fault, FaultKind, Side};

use crate::model::{AgentId, Author, Channel, DeliveryKey, IntentId, Kind, MachineId, Message, MessageId, Ord, Outcome, Place, Pos, Progress, ProjectId, Reason, Receipt, Recipient, RecordRef, Turn};
use crate::store::{Addressed, Bound, ChannelKey, ChatChanged, Code, Cut, InTurn, MentionPlace, NewMessage, Own, Port, TailFrom, Waiting, WithOrders};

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

/// Chat's whole share of the store's schema, in one value so that none of it can be left out
/// ([`workriver_store::Schema::with_part`]): its synced tables at each version with the step
/// that makes them (version 1 creates every table and index), and its derived tables, which
/// the store empties whenever a whole content replaces a stream (NOTES, Deviations).
pub fn part() -> Part {
    Part { versions: vec![Version { tables: vec![MESSAGE, ORDER, DELIVERY, READ], step: create }], derived: DERIVED }
}

/// Chat's local tables derived from the synced ones.
const DERIVED: &[&str] = &["chat_settled", "chat_settled_input"];

/// The lookup keeps rows in [`DERIVED`] and relies on every whole-content apply emptying
/// them: a store that does not register them as derived would hand over from what a replaced
/// stream no longer holds. Refused before they are read or written.
fn derived_registered(b: &Sqlite) -> Result<(), Fault> {
    match DERIVED.iter().find(|t| !b.is_derived(t)) {
        None => Ok(()),
        Some(t) => Err(Fault::new(
            FaultKind::Broken,
            format!("{t} is not registered as derived in this store: build its schema with workriver_chat::sqlite::part() (Schema::with_part), which registers chat's tables, their steps and its derived tables together"),
        )),
    }
}

/// Creates chat's tables and indexes (the step of schema version 1).
fn create(c: &Connection) -> rusqlite::Result<()> {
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
         CREATE INDEX message_timed ON message(recipient, ord, project_id, intent_id, created_at, id);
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
         CREATE INDEX chat_delivery_busy ON chat_delivery(agent_id) WHERE progress = 'accepted' OR (progress = 'unconfirmed' AND reason IS NULL);
         CREATE INDEX chat_delivery_turn ON chat_delivery(agent_id, generation, turn);
         CREATE INDEX chat_delivery_open ON chat_delivery(owner, progress, reason);
         CREATE TABLE chat_read(
             project_id TEXT NOT NULL, intent_id TEXT NOT NULL, thread_root TEXT NOT NULL,
             owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
             upto INTEGER NOT NULL,
             PRIMARY KEY (project_id, intent_id, thread_root, owner));
         CREATE TABLE chat_settled(
             recipient TEXT NOT NULL, project_id TEXT NOT NULL, intent_id TEXT NOT NULL, side TEXT NOT NULL,
             arrived INTEGER NOT NULL, at TEXT NOT NULL, at_id TEXT NOT NULL,
             orderer TEXT NOT NULL, placed INTEGER NOT NULL, passed INTEGER NOT NULL,
             PRIMARY KEY (recipient, project_id, intent_id));
         CREATE TABLE chat_settled_input(
             recipient TEXT NOT NULL, project_id TEXT NOT NULL, intent_id TEXT NOT NULL, side TEXT NOT NULL, ord INTEGER NOT NULL,
             PRIMARY KEY (recipient, project_id, intent_id));",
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

/// The messages among a list of ids (`?3`, [`id_list`]) by their key, each with every order
/// row it has, as `owner pos` pairs joined by commas: neither an owner (a machine's id, or
/// the hub's code) nor a number has a space or a comma.
fn messages_in_sql() -> String {
    format!(
        "SELECT {}, (SELECT group_concat(o.owner || ' ' || o.pos, ',') FROM chat_order o WHERE o.message_id = m.id)
         FROM message m {RECEIPT_JOIN} WHERE m.id IN (SELECT value FROM json_each(?3))",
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

    fn messages_in(&self, _: Own, view: &View<'_>, ids: &[MessageId], cut: Cut) -> Result<Vec<WithOrders>, Fault> {
        let [prefix, whole] = cut_args(cut);
        let mut st = view.conn().prepare_cached(&messages_in_sql()).map_err(fault)?;
        let rows = st
            .query_map(params_from_iter([prefix, whole, text(&id_list(ids))]), |r| Ok((message_row(r)?, r.get::<_, Option<String>>(26)?)))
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
        view.conn().prepare_cached(&busy_sql()).and_then(|mut st| st.query_row([agent.as_str()], |r| r.get(0))).map_err(fault)
    }

    fn first_input(&self, _: Own, view: &View<'_>, who: &Addressed) -> Result<Option<Waiting>, Fault> {
        derived_registered(self)?;
        let [code, project, intent] = addressed_args(who);
        let args = [code, project, intent, text(&who.side.as_ref().map(owner).unwrap_or_default())];
        let raw: Option<RawWaiting> = view.conn().prepare_cached(&first_input_sql()).and_then(|mut st| st.query_row(params_from_iter(args), waiting_row).optional()).map_err(fault)?;
        raw.map(waiting_of).transpose()
    }

    fn spoken_channels(&self, _: Own, view: &View<'_>, who: &Addressed) -> Result<Vec<ChannelKey>, Fault> {
        spoken_channels(view.conn(), who)
    }

    fn head(&self, _: Own, view: &View<'_>, channel: &ChannelKey, orderer: Option<&Side>, codes: &[Code]) -> Result<Option<Waiting>, Fault> {
        derived_registered(self)?;
        let codes = coded(codes);
        head(view.conn(), channel, orderer.map(owner).as_deref(), &codes)?.map(waiting_of).transpose()
    }

    fn settle(&self, _: Own, unit: &mut Unit<'_>, channel: &ChannelKey, orderer: Option<&Side>, codes: &[Code]) -> Result<(), Fault> {
        derived_registered(self)?;
        let codes = coded(codes);
        settle_all(unit.conn(), channel, orderer.map(owner).as_deref(), &codes)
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

/// How many of a code's messages a lookup looks at one by one, when no more than this came
/// here since its arrival bound, instead of walking.
const FEW: i64 = 32;

/// The waiting columns and the message's rowid.
const ARRIVED_COLUMNS: &str = "m.id, m.recipient, m.project_id, m.intent_id, m.ord, m.created_at, m.rowid";

/// The code `?1`'s machine-stream messages of the channel `(?2, ?3)` after the rowid `?4`, on
/// the index that orders them by arrival here (its rowid).
const AFTER: &str = "message m INDEXED BY message_spoken WHERE m.recipient = ?1 AND m.ord IS NULL AND m.project_id = ?2 AND m.intent_id IS ?3 AND m.rowid > ?4";

/// "Settled": the message has the receipt of the side it names, whichever side that is now.
const SETTLED: &str = "EXISTS (SELECT 1 FROM chat_delivery d WHERE d.message_id = m.id AND d.recipient = m.recipient AND d.owner = m.recipient_side)";

/// Whether `m` waits for a code whose answering side is the parameter `p` (empty: any): it has
/// no receipt of the side it names, and names that side.
fn waits(p: &str) -> String {
    format!("(NOT {SETTLED} AND ({p} = '' OR m.recipient_side IS {p}))")
}

/// Whether a bound passes `m` for such a code: it is settled, or names another side.
fn passes(p: &str) -> String {
    format!("({SETTLED} OR ({p} <> '' AND m.recipient_side IS NOT {p}))")
}

/// A code as the adapter keeps it: its stored spelling and its answering side's owner (empty:
/// none fixed).
fn coded(codes: &[Code]) -> Vec<(String, String)> {
    codes.iter().map(|(r, side)| (r.code(), side.as_ref().map(owner).unwrap_or_default())).collect()
}

/// How many messages of the code came after `?4`, counted up to `?5`.
fn few_sql() -> String {
    format!("SELECT count(*) FROM (SELECT 1 FROM {AFTER} LIMIT ?5)")
}

/// Each waiting message of the code that came after `?4`, with its position by `?5`.
fn after_sql() -> String {
    format!(
        "SELECT {ARRIVED_COLUMNS}, o.pos FROM message m INDEXED BY message_spoken LEFT JOIN chat_order o ON o.message_id = m.id AND o.owner = ?5
          WHERE m.recipient = ?1 AND m.ord IS NULL AND m.project_id = ?2 AND m.intent_id IS ?3 AND m.rowid > ?4 AND {}",
        waits("?6")
    )
}

/// The first waiting message of the code `?1` placed by `?4` after the position `?5`, by
/// position: within a channel the order is `pos` and nothing else.
fn placed_sql_after() -> String {
    format!(
        "SELECT {WAITING_COLUMNS}, o.pos FROM chat_order o INDEXED BY chat_order_last CROSS JOIN message m ON m.id = o.message_id
          WHERE o.project_id = ?2 AND o.intent_id = ?3 AND o.owner = ?4 AND o.pos > ?5
            AND m.ord IS NULL AND m.recipient = ?1 AND {}
          ORDER BY o.pos LIMIT 1",
        waits("?6")
    )
}

/// The first waiting message of the code `?1` after `(?4, ?5)` by time and id that `?6` has
/// not placed (none: the channel has no orderer now).
fn unplaced_sql_after() -> String {
    format!(
        "SELECT {WAITING_COLUMNS} FROM message m INDEXED BY message_timed
          WHERE m.recipient = ?1 AND m.ord IS NULL AND m.project_id = ?2 AND m.intent_id IS ?3 AND (m.created_at, m.id) > (?4, ?5)
            AND {} AND (?6 IS NULL OR NOT EXISTS (SELECT 1 FROM chat_order o WHERE o.message_id = m.id AND o.owner = ?6))
          ORDER BY m.created_at, m.id LIMIT 1",
        waits("?7")
    )
}

/// A raw waiting row and its position.
type Ranked = (Pos, RawWaiting);

/// The bounds of a code in a channel, as stored (none: nothing derived yet).
#[derive(Default)]
struct Bounds {
    side: String,
    arrived: i64,
    at: (String, String),
    orderer: String,
    placed: Pos,
    passed: i64,
}

/// The code's bounds in the channel, for the answering side `side`: derived for another side
/// (the team moved), they say nothing for this one.
fn bounds(conn: &Connection, code: &str, side: &str, project: &str, intent_key: &str) -> Result<Bounds, Fault> {
    let b = conn
        .prepare_cached("SELECT side, arrived, at, at_id, orderer, placed, passed FROM chat_settled WHERE recipient = ?1 AND project_id = ?2 AND intent_id = ?3")
        .and_then(|mut st| {
            st.query_row(params![code, project, intent_key], |r| {
                Ok(Bounds { side: r.get(0)?, arrived: r.get(1)?, at: (r.get(2)?, r.get(3)?), orderer: r.get(4)?, placed: r.get(5)?, passed: r.get(6)? })
            })
            .optional()
        })
        .map_err(fault)?
        .filter(|b| b.side == side);
    Ok(b.unwrap_or(Bounds { side: side.to_string(), ..Bounds::default() }))
}

/// The waiting messages after a rowid, each with its position by the orderer, if placed.
fn waiting_after(conn: &Connection, (code, side): (&str, &str), project: &str, intent: Option<&str>, after: i64, orderer: Option<&str>) -> Result<Vec<(RawWaiting, Option<Pos>)>, Fault> {
    conn.prepare_cached(&after_sql())
        .and_then(|mut st| st.query_map(params![code, project, intent, after, orderer, side], |r| Ok((waiting_row(r)?, r.get(7)?)))?.collect())
        .map_err(fault)
}

/// The first by time and id.
fn earliest(of: impl IntoIterator<Item = RawWaiting>) -> Option<RawWaiting> {
    of.into_iter().min_by(|a, b| (&a.5, &a.0).cmp(&(&b.5, &b.0)))
}

/// The head of one code in a channel: its first placed waiting message with its position, else
/// its first unplaced one (by time and id). Every waiting message of the code came after its
/// arrival bound; when few did, they are looked at one by one. Otherwise those that came after
/// what was passed are looked at (a placed one late here, or one older than the time bound),
/// the orderer's rows are walked from the position bound, and the unplaced from the time
/// bound.
fn head_of(conn: &Connection, channel: &ChannelKey, orderer: Option<&str>, (code, side): (&str, &str)) -> Result<(Option<Ranked>, Option<RawWaiting>), Fault> {
    let (project, intent_key, intent) = (channel.project.as_str(), intent_text(channel), channel.intent.as_ref().map(|i| i.as_str()));
    let b = bounds(conn, code, side, project, intent_key)?;
    let few: i64 = conn.prepare_cached(&few_sql()).and_then(|mut st| st.query_row(params![code, project, intent, b.arrived, FEW + 1], |r| r.get(0))).map_err(fault)?;
    let split = |rows: Vec<(RawWaiting, Option<Pos>)>| -> (Option<Ranked>, Option<RawWaiting>) {
        let placed = rows.iter().filter_map(|(w, pos)| pos.map(|p| (p, w.clone()))).min_by_key(|(p, _)| *p);
        let unplaced = earliest(rows.into_iter().filter(|(_, pos)| pos.is_none()).map(|(w, _)| w));
        (placed, unplaced)
    };
    if few <= FEW {
        let (placed, unplaced) = split(waiting_after(conn, (code, side), project, intent, b.arrived, orderer)?);
        return Ok(if placed.is_some() { (placed, None) } else { (None, unplaced) });
    }
    // The bounds by position and by what was passed are about one orderer (none: '').
    let (placed_bound, passed) = if b.orderer == orderer.unwrap_or("") { (b.placed, b.passed) } else { (0, 0) };
    // A late message sorts at or below a bound: with neither bound yet, there is none.
    let late = if placed_bound > 0 || !b.at.1.is_empty() { waiting_after(conn, (code, side), project, intent, passed, orderer)? } else { Vec::new() };
    let (late_placed, late_unplaced) = split(late);
    if let Some(o) = orderer {
        let walked: Option<Ranked> = conn
            .prepare_cached(&placed_sql_after())
            .and_then(|mut st| st.query_row(params![code, project, intent_key, o, placed_bound, side], |r| Ok((r.get(6)?, waiting_row(r)?))).optional())
            .map_err(fault)?;
        let placed = [walked, late_placed].into_iter().flatten().min_by_key(|(p, _)| *p);
        if placed.is_some() {
            return Ok((placed, None));
        }
    }
    let timed: Option<RawWaiting> = conn
        .prepare_cached(&unplaced_sql_after())
        .and_then(|mut st| st.query_row(params![code, project, intent, b.at.0, b.at.1, orderer, side], waiting_row).optional())
        .map_err(fault)?;
    Ok((None, earliest(timed.into_iter().chain(late_unplaced))))
}

/// The channel's head for `codes`: the first placed waiting message by position, else the
/// first unplaced one by time and id.
fn head(conn: &Connection, channel: &ChannelKey, orderer: Option<&str>, codes: &[(String, String)]) -> Result<Option<RawWaiting>, Fault> {
    let mut placed: Option<Ranked> = None;
    let mut unplaced: Vec<RawWaiting> = Vec::new();
    for (code, side) in codes {
        let (p, u) = head_of(conn, channel, orderer, (code, side))?;
        if let Some(p) = p
            && placed.as_ref().is_none_or(|(pos, _)| p.0 < *pos)
        {
            placed = Some(p);
        }
        unplaced.extend(u);
    }
    Ok(placed.map(|(_, w)| w).or_else(|| earliest(unplaced)))
}

/// [`settle`] for each code.
fn settle_all(conn: &Connection, channel: &ChannelKey, orderer: Option<&str>, codes: &[(String, String)]) -> Result<(), Fault> {
    for (code, side) in codes {
        settle(conn, channel, orderer, (code, side))?;
        settle_inputs(conn, channel, (code, side))?;
    }
    Ok(())
}

/// After a receipt was inserted in the channel: moves the code's bounds there
/// (`chat_settled`), in the same unit. "Settled" is the message's own: it has the receipt of
/// the side it names, whichever side wrote it and whichever unit asks. Each bound goes on from
/// where it is; what it passes, it passes once:
/// - `arrived` (rowid): over settled messages of the code, in the order they came;
/// - `at` (time and id): over settled messages of the code, by time and id;
/// - `placed` (the orderer's `pos`), when the channel has an orderer: over rows whose message
///   is not here, or is here and is not the code's waiting machine-stream message;
/// - `passed` (rowid): over messages of the code that are settled, or that wait and are later
///   than `at` and not placed at or below `placed`: those the two walks above still find.
///
/// `placed` and `passed` are about the orderer they were derived with (none: ''); another
/// starts them again.
fn settle(conn: &Connection, channel: &ChannelKey, orderer: Option<&str>, (code, side): (&str, &str)) -> Result<(), Fault> {
    let (project, intent_key, intent) = (channel.project.as_str(), intent_text(channel), channel.intent.as_ref().map(|i| i.as_str()));
    let mut b = bounds(conn, code, side, project, intent_key)?;
    let o = orderer.unwrap_or("");
    if b.orderer != o {
        (b.orderer, b.placed, b.passed) = (o.to_string(), 0, 0);
    }
    let walk = |sql: &str, args: &[&dyn workriver_store::rusqlite::ToSql], on: &mut dyn FnMut(&Row<'_>) -> rusqlite::Result<bool>| -> Result<(), Fault> {
        let mut st = conn.prepare_cached(sql).map_err(fault)?;
        let mut rows = st.query(args).map_err(fault)?;
        while let Some(r) = rows.next().map_err(fault)? {
            if !on(r).map_err(fault)? {
                break;
            }
        }
        Ok(())
    };
    let from = b.arrived;
    walk(&format!("SELECT m.rowid, {} FROM {AFTER} ORDER BY m.rowid", passes("?5")), params![code, project, intent, from, side], &mut |r| {
        let settled: bool = r.get(1)?;
        if settled {
            b.arrived = r.get(0)?;
        }
        Ok(settled)
    })?;
    let at = b.at.clone();
    walk(
        &format!(
            "SELECT m.created_at, m.id, {} FROM message m INDEXED BY message_timed
              WHERE m.recipient = ?1 AND m.ord IS NULL AND m.project_id = ?2 AND m.intent_id IS ?3 AND (m.created_at, m.id) > (?4, ?5)
              ORDER BY m.created_at, m.id",
            passes("?6")
        ),
        params![code, project, intent, at.0, at.1, side],
        &mut |r| {
            let settled: bool = r.get(2)?;
            if settled {
                b.at = (r.get(0)?, r.get(1)?);
            }
            Ok(settled)
        },
    )?;
    if let Some(o) = orderer {
        let from = b.placed;
        walk(
            &format!(
                "SELECT o.pos, m.id IS NULL OR m.ord IS NOT NULL OR m.recipient IS NOT ?1 OR {}
                   FROM chat_order o INDEXED BY chat_order_last LEFT JOIN message m ON m.id = o.message_id
                  WHERE o.project_id = ?2 AND o.intent_id = ?3 AND o.owner = ?4 AND o.pos > ?5
                  ORDER BY o.pos",
                passes("?6")
            ),
            params![code, project, intent_key, o, from, side],
            &mut |r| {
                let passes: bool = r.get(1)?;
                if passes {
                    b.placed = r.get(0)?;
                }
                Ok(passes)
            },
        )?;
    }
    let (from, at, by, placed) = (b.passed, b.at.clone(), b.orderer.clone(), b.placed);
    walk(
        &format!(
            "SELECT m.rowid, {} OR ((m.created_at, m.id) > (?5, ?6)
                     AND NOT EXISTS (SELECT 1 FROM chat_order o WHERE o.message_id = m.id AND o.owner = ?7 AND o.pos <= ?8))
               FROM {AFTER} ORDER BY m.rowid",
            passes("?9")
        ),
        params![code, project, intent, from, at.0, at.1, by, placed, side],
        &mut |r| {
            let passes: bool = r.get(1)?;
            if passes {
                b.passed = r.get(0)?;
            }
            Ok(passes)
        },
    )?;
    conn.prepare_cached(
        "INSERT INTO chat_settled(recipient, project_id, intent_id, side, arrived, at, at_id, orderer, placed, passed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(recipient, project_id, intent_id) DO UPDATE SET side = excluded.side, arrived = excluded.arrived, at = excluded.at, at_id = excluded.at_id,
           orderer = excluded.orderer, placed = excluded.placed, passed = excluded.passed",
    )
    .and_then(|mut st| st.execute(params![code, project, intent_key, b.side, b.arrived, b.at.0, b.at.1, b.orderer, b.placed, b.passed]))
    .map_err(fault)?;
    Ok(())
}

/// The scope of a code's inputs bound: an agent's inputs anywhere, the manager's of one
/// project, a teamlead's of one intent (the scope its lookup reads them in).
fn input_key<'c>(code: &str, channel: &'c ChannelKey) -> (&'c str, &'c str) {
    match code {
        "manager" => (channel.project.as_str(), ""),
        "teamlead" => (channel.project.as_str(), intent_text(channel)),
        _ => ("", ""),
    }
}

/// After a receipt was inserted: moves the code's inputs bound (`chat_settled_input`, `ord`)
/// over its inputs in the bound's scope that are settled or name another side than `side`,
/// up to the first that waits. An input's `ord` is P's counter, moved in its own transaction,
/// so between two whole contents an input that comes has an `ord` above every one here.
fn settle_inputs(conn: &Connection, channel: &ChannelKey, (code, side): (&str, &str)) -> Result<(), Fault> {
    let (project, intent) = input_key(code, channel);
    let was: Option<(String, Ord)> = conn
        .prepare_cached("SELECT side, ord FROM chat_settled_input WHERE recipient = ?1 AND project_id = ?2 AND intent_id = ?3")
        .and_then(|mut st| st.query_row(params![code, project, intent], |r| Ok((r.get(0)?, r.get(1)?))).optional())
        .map_err(fault)?;
    let mut ord = was.filter(|(s, _)| s == side).map_or(Ord::MIN, |(_, o)| o);
    {
        let mut st = conn
            .prepare_cached(&format!(
                "SELECT m.ord, {} OR (?2 <> '' AND m.project_id IS NOT ?2) OR (?3 <> '' AND m.intent_id IS NOT ?3)
                   FROM message m INDEXED BY message_recipient WHERE m.recipient = ?1 AND m.ord > ?4 ORDER BY m.ord",
                passes("?5")
            ))
            .map_err(fault)?;
        let mut rows = st.query(params![code, project, intent, ord, side]).map_err(fault)?;
        while let Some(r) = rows.next().map_err(fault)? {
            if !r.get::<_, bool>(1).map_err(fault)? {
                break;
            }
            ord = r.get(0).map_err(fault)?;
        }
    }
    conn.prepare_cached(
        "INSERT INTO chat_settled_input(recipient, project_id, intent_id, side, ord) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(recipient, project_id, intent_id) DO UPDATE SET side = excluded.side, ord = excluded.ord",
    )
    .and_then(|mut st| st.execute(params![code, project, intent, side, ord]))
    .map_err(fault)?;
    Ok(())
}

/// Whether a delivery to the agent `?1` is in progress, on the partial index of the receipts
/// in progress: those of the side its message names, and those whose message left P.
fn busy_sql() -> String {
    format!(
        "SELECT EXISTS (SELECT 1 FROM chat_delivery d INDEXED BY chat_delivery_busy LEFT JOIN message m ON m.id = d.message_id
                         WHERE d.agent_id = ?1 AND {IN_PROGRESS} AND (m.id IS NULL OR d.owner = m.recipient_side))"
    )
}

/// The waiting input of a recipient with the lowest `ord`.
fn first_input_sql() -> String {
    format!(
        "SELECT {WAITING_COLUMNS} FROM message m INDEXED BY message_recipient
          WHERE {ADDRESSED} AND m.ord > coalesce((SELECT b.ord FROM chat_settled_input b
                                                   WHERE b.recipient = ?1 AND b.project_id = coalesce(?2, '') AND b.intent_id = coalesce(?3, '') AND b.side = ?4), -9223372036854775808)
            AND m.ord IS NOT NULL AND {} ORDER BY m.ord LIMIT 1",
        waits("?4")
    )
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
    fn messages_read_by_id_cost_the_same_in_a_long_channel() {
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            let ids: Vec<MessageId> = [3, 30, 50].iter().map(|k| MessageId::parse(&format!("0193a000-0000-7000-8000-{k:012x}")).unwrap()).collect();
            let args = [int(0), int(i64::MAX), text(&id_list(&ids))];
            let got: Vec<Option<String>> = c.prepare(&messages_in_sql()).unwrap().query_map(params_from_iter(args.clone()), |r| r.get(26)).unwrap().map(Result::unwrap).collect();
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
            seen.push(steps(&c, &first_input_sql(), &[text(WORKER), Value::Null, Value::Null, text("")]));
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

    const LEAD: &str = "agent:0193a000-0000-7000-8000-0000000000f2";
    const G: &str = "0193a000-0000-7000-8000-0000000000cc";

    fn here() -> ChannelKey {
        ChannelKey { project: ProjectId::parse(P).unwrap(), intent: Some(IntentId::parse(I).unwrap()) }
    }

    /// `n` messages of the team in one intent channel, placed by X in order (pos = rowid), each
    /// naming X's side: the last for `last`, the others for `first`.
    fn queue(c: &Connection, n: i64, first: &str, last: &str) {
        channel(c, n, true);
        c.execute("UPDATE chat_order SET at_human = 0", []).unwrap();
        c.execute("UPDATE message SET recipient_side = ?1, recipient = CASE WHEN rowid = ?2 THEN ?3 ELSE ?4 END", params![X, n, last, first]).unwrap();
    }

    /// What `f` costs in VM steps on `c`, every statement counted.
    fn counted<T>(c: &mut Connection, f: impl FnOnce(&Connection) -> T) -> (T, u64) {
        let count = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let seen = std::sync::Arc::clone(&count);
        c.progress_handler(
            1,
            Some(move || {
                seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                false
            }),
        )
        .unwrap();
        let out = f(c);
        c.progress_handler(0, None::<fn() -> bool>).unwrap();
        (out, count.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Each code with the side that answers for it: the manager's, the team's (X) for the
    /// teamlead, none for an agent.
    fn sided(codes: &[&str]) -> Vec<(String, String)> {
        codes.iter().map(|c| (c.to_string(), match *c { "manager" => "hub".to_string(), "teamlead" => X.to_string(), _ => String::new() })).collect()
    }

    fn look(c: &Connection, codes: &[&str], orderer: Option<&str>) -> Option<String> {
        head(c, &here(), orderer, &sided(codes)).unwrap().map(|w| w.0)
    }

    fn at(c: &Connection, pos: i64) -> Option<String> {
        c.query_row("SELECT message_id FROM chat_order WHERE project_id = ?1 AND intent_id = ?2 AND owner = ?3 AND pos = ?4", params![P, I, X, pos], |r| r.get(0)).optional().unwrap()
    }

    /// X's side gives the message a final receipt, as `accept` does: the receipt, then the
    /// bounds of the codes, in the same unit.
    fn give(c: &Connection, id: &str, codes: &[&str], orderer: Option<&str>) {
        c.execute(
            "INSERT INTO chat_delivery SELECT id, recipient, recipient_side, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), 'then', 'agent', 1, NULL, 'not_accepted', 'agent_closed', NULL
               FROM message WHERE id = ?1",
            [id],
        )
        .unwrap();
        settle_all(c, &here(), orderer, &sided(codes)).unwrap();
    }

    /// Receipts written around chat (as a copy of the stream would bring them) for the
    /// positions in `from..to`, by SQL.
    fn received(c: &Connection, from: i64, to: i64) {
        c.execute(
            "INSERT INTO chat_delivery SELECT m.id, m.recipient, m.recipient_side, 'then', 'then', 'agent', 1, NULL, 'not_accepted', 'agent_closed', NULL
               FROM chat_order o JOIN message m ON m.id = o.message_id WHERE o.pos >= ?1 AND o.pos < ?2",
            params![from, to],
        )
        .unwrap();
    }

    /// One scenario of the hand-over: its queue, its codes, its orderer, its first position.
    struct Scenario {
        name: &'static str,
        first: &'static str,
        last: &'static str,
        codes: &'static [&'static str],
        orderer: Option<&'static str>,
        /// A placed message removed (its order row stays): the first position then waits for
        /// a message that is not here.
        gone: bool,
    }

    const SCENARIOS: [Scenario; 4] = [
        Scenario { name: "one address", first: WORKER, last: WORKER, codes: &[WORKER], orderer: Some(X), gone: false },
        // Code review P2-3 of the fourth round: positions 1..N-1 to the lead by id, N to its role.
        Scenario { name: "id and role", first: LEAD, last: "teamlead", codes: &[LEAD, "teamlead"], orderer: Some(X), gone: false },
        // P2-4: a placed message whose message is not here.
        Scenario { name: "a placed message missing", first: WORKER, last: WORKER, codes: &[WORKER], orderer: Some(X), gone: true },
        // P2-5: a channel whose orderer was lost.
        Scenario { name: "lost orderer", first: WORKER, last: WORKER, codes: &[WORKER], orderer: None, gone: false },
    ];

    impl Scenario {
        fn build(&self, n: i64) -> Connection {
            let c = db();
            queue(&c, n, self.first, self.last);
            if self.gone {
                c.execute("DELETE FROM message WHERE rowid = 1", []).unwrap();
            }
            c
        }

        fn start(&self) -> i64 {
            if self.gone { 2 } else { 1 }
        }

        /// The lookup's cost with the first waiting message at each depth, and on the empty
        /// queue; each head checked.
        fn depths(&self, n: i64) -> Vec<(i64, u64)> {
            let mut c = self.build(n);
            let mut seen = Vec::new();
            let mut done = self.start();
            let mut depths: Vec<i64> = [self.start(), 60, n / 2, n, n + 1].into_iter().filter(|k| *k >= self.start() && *k <= n + 1).collect();
            depths.sort();
            depths.dedup();
            for k in depths {
                if k > done {
                    received(&c, done, k - 1);
                    give(&c, &at(&c, k - 1).unwrap(), self.codes, self.orderer);
                    done = k;
                }
                let (got, cost) = counted(&mut c, |c| look(c, self.codes, self.orderer));
                assert_eq!(got, at(&c, k), "{}: the head at {k} of {n}", self.name);
                seen.push((k, cost));
            }
            seen
        }

        /// The cost of handing over the whole queue one message at a time: each lookup, its
        /// receipt and the bounds it moves; each head checked.
        fn drain(&self, n: i64) -> u64 {
            let mut c = self.build(n);
            let (_, cost) = counted(&mut c, |c| {
                for k in self.start()..=n {
                    let got = look(c, self.codes, self.orderer).unwrap();
                    assert_eq!(Some(&got), at(c, k).as_ref(), "{}: drained out of order at {k}", self.name);
                    give(c, &got, self.codes, self.orderer);
                }
                assert_eq!(look(c, self.codes, self.orderer), None);
            });
            cost
        }
    }

    #[test]
    fn the_next_delivery_costs_the_same_at_any_depth_of_a_long_channel() {
        // The five positions of the third round's review, and the three quadratic scenarios of
        // the fourth round's, at 60 and 60,000 messages.
        for s in &SCENARIOS {
            let (small, large) = (s.depths(60), s.depths(60_000));
            let most = |v: &[(i64, u64)]| v.iter().map(|(_, c)| *c).max().unwrap();
            assert!(most(&large) <= most(&small) + 200 && most(&large) < 2_000, "{}: VM steps at the depths of 60 and of 60,000: {small:?} {large:?}", s.name);
        }
    }

    #[test]
    fn draining_a_channel_costs_the_same_for_each_message() {
        for s in &SCENARIOS {
            let (a, b) = (s.drain(1_000), s.drain(2_000));
            assert!(b * 10 < a * 22, "{}: VM steps to drain 1,000 and 2,000 messages: {a} {b}", s.name);
        }
    }

    #[test]
    fn a_placed_message_that_comes_after_its_place_was_passed_is_found_at_its_place() {
        let c = db();
        queue(&c, 10, WORKER, WORKER);
        let first = at(&c, 1).unwrap();
        c.execute("DELETE FROM message WHERE id = ?1", [&first]).unwrap();
        for k in 2..=5 {
            give(&c, &at(&c, k).unwrap(), &[WORKER], Some(X));
        }
        assert_eq!(look(&c, &[WORKER], Some(X)), at(&c, 6));
        // It comes here now, with a rowid above all others, and waits at its place.
        c.execute(
            "INSERT INTO message(id, owner, created_at, project_id, intent_id, author, kind, text, recipient, recipient_side) VALUES (?1, ?2, 't', ?3, ?4, 'human', 'text', 'late', ?5, ?2)",
            params![first, X, P, I, WORKER],
        )
        .unwrap();
        assert_eq!(look(&c, &[WORKER], Some(X)), Some(first.clone()));
        give(&c, &first, &[WORKER], Some(X));
        assert_eq!(look(&c, &[WORKER], Some(X)), at(&c, 6));
    }

    /// Review P2-1 of the fifth round: the first message of the role names the team's former
    /// side G, which has its receipt; the team is on X now. It must not hold X's bounds.
    #[test]
    fn a_message_settled_for_a_former_side_does_not_hold_the_bounds() {
        let drain = |n: i64| -> u64 {
            let mut c = db();
            queue(&c, n, "teamlead", "teamlead");
            let first = at(&c, 1).unwrap();
            c.execute("UPDATE message SET recipient_side = ?1 WHERE id = ?2", params![G, &first]).unwrap();
            c.execute("INSERT INTO chat_delivery VALUES (?1, 'teamlead', ?2, 't', 't', 'agent', 1, NULL, 'not_accepted', 'agent_closed', NULL)", params![&first, G]).unwrap();
            counted(&mut c, |c| {
                for k in 2..=n {
                    let got = look(c, &["teamlead"], Some(X)).unwrap();
                    assert_eq!(Some(&got), at(c, k).as_ref());
                    give(c, &got, &["teamlead"], Some(X));
                }
            })
            .1
        };
        let (a, b) = (drain(1_000), drain(2_000));
        assert!(b * 10 < a * 22, "VM steps to drain 1,000 and 2,000 behind a former side's message: {a} {b}");
    }

    /// Review P2-3: placed messages that are not here (another stream's, not arrived yet) cost
    /// a hand-over nothing once passed, however many there are.
    #[test]
    fn placed_messages_not_here_do_not_slow_a_hand_over() {
        let drain = |absent: i64| -> u64 {
            let n = absent + 500;
            let mut c = db();
            queue(&c, n, WORKER, WORKER);
            c.execute("DELETE FROM message WHERE rowid <= ?1", [absent]).unwrap();
            // The first hand-over passes them, once.
            let first = look(&c, &[WORKER], Some(X)).unwrap();
            give(&c, &first, &[WORKER], Some(X));
            counted(&mut c, |c| {
                for k in absent + 2..=n {
                    let got = look(c, &[WORKER], Some(X)).unwrap();
                    assert_eq!(Some(&got), at(c, k).as_ref());
                    give(c, &got, &[WORKER], Some(X));
                }
            })
            .1
        };
        let (few, many) = (drain(60), drain(6_000));
        assert!(many * 100 < few * 105, "VM steps of 499 hand-overs behind 60 and 6,000 placed messages not here: {few} {many}");
    }

    /// Review P2-4: a late message found at its place when more than 32 of the code's messages
    /// wait after the arrival bound, so the lookup walks.
    #[test]
    fn a_late_placed_message_behind_many_waiting_is_found_at_its_place() {
        let c = db();
        queue(&c, 100, WORKER, WORKER);
        let first = at(&c, 1).unwrap();
        c.execute("DELETE FROM message WHERE id = ?1", [&first]).unwrap();
        for k in 2..=50 {
            assert_eq!(look(&c, &[WORKER], Some(X)), at(&c, k));
            give(&c, &at(&c, k).unwrap(), &[WORKER], Some(X));
        }
        c.execute(
            "INSERT INTO message(id, owner, created_at, project_id, intent_id, author, kind, text, recipient, recipient_side) VALUES (?1, ?2, 't', ?3, ?4, 'human', 'text', 'late', ?5, ?2)",
            params![first, X, P, I, WORKER],
        )
        .unwrap();
        assert_eq!(look(&c, &[WORKER], Some(X)), Some(first.clone()), "the late one, at position 1, before the 50 still waiting");
        give(&c, &first, &[WORKER], Some(X));
        assert_eq!(look(&c, &[WORKER], Some(X)), at(&c, 51));
    }

    /// The final check's P2-1: whether an agent is busy, behind its finished receipts.
    #[test]
    fn whether_an_agent_is_busy_does_not_read_its_finished_receipts() {
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            queue(&c, n, WORKER, WORKER);
            c.execute("INSERT INTO chat_delivery SELECT id, recipient, recipient_side, 't', 't', ?1, 1, 1, 'confirmed', NULL, 'answered' FROM message", ["0193a000-0000-7000-8000-0000000000f1"]).unwrap();
            let busy: bool = c.query_row(&busy_sql(), ["0193a000-0000-7000-8000-0000000000f1"], |r| r.get(0)).unwrap();
            assert!(!busy);
            seen.push(steps(&c, &busy_sql(), &[text("0193a000-0000-7000-8000-0000000000f1")]));
        }
        assert!(seen[1] - seen[0] < 20, "VM steps of busy behind 60 and 60,000 finished receipts: {seen:?}");
        let p = plan(&db(), &busy_sql());
        assert!(p.contains("chat_delivery_busy (agent_id=?)"), "{p}");
    }

    /// The final check's P2-3: the first waiting input behind the agent's receipted inputs, and
    /// a drain of them.
    #[test]
    fn the_first_input_does_not_read_the_inputs_handed_over() {
        let inputs = |n: i64| -> Connection {
            let c = db();
            channel(&c, n, false);
            c
        };
        let give_input = |c: &Connection, ord: i64| {
            let id: String = c.query_row("SELECT id FROM message WHERE recipient = ?1 AND ord = ?2", params![WORKER, ord], |r| r.get(0)).unwrap();
            c.execute("INSERT INTO chat_delivery SELECT id, recipient, recipient_side, 't', 't', 'a', 1, NULL, 'not_accepted', 'agent_closed', NULL FROM message WHERE id = ?1", [&id]).unwrap();
            settle_all(c, &here(), Some(X), &sided(&[WORKER])).unwrap();
        };
        let first = |c: &Connection| -> Option<i64> { c.query_row(&first_input_sql(), params![WORKER, None::<String>, None::<String>, ""], |r| r.get(4)).optional().unwrap() };
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = inputs(n);
            c.execute("INSERT INTO chat_delivery SELECT id, recipient, recipient_side, 't', 't', 'a', 1, NULL, 'not_accepted', 'agent_closed', NULL FROM message WHERE ord < ?1", [n]).unwrap();
            give_input(&c, n);
            assert_eq!(first(&c), None);
            seen.push(steps(&c, &first_input_sql(), &[text(WORKER), Value::Null, Value::Null, text("")]));
        }
        assert!(seen[1] - seen[0] < 20, "VM steps of the first input behind 60 and 60,000 receipted: {seen:?}");
        let drain = |n: i64| -> u64 {
            let mut c = inputs(n);
            counted(&mut c, |c| {
                for k in 1..=n {
                    assert_eq!(first(c), Some(k));
                    give_input(c, k);
                }
            })
            .1
        };
        let (a, b) = (drain(1_000), drain(2_000));
        assert!(b * 10 < a * 22, "VM steps to drain 1,000 and 2,000 inputs: {a} {b}");
    }

    #[test]
    fn the_lookups_search_their_indexes() {
        let c = db();
        let p = plan(&c, &placed_sql_after());
        assert!(p.contains("SEARCH o USING INDEX chat_order_last (project_id=? AND intent_id=? AND owner=? AND pos>?)"), "{p}");
        assert!(!p.contains("TEMP B-TREE") && !p.contains("SCAN"), "{p}");
        for sql in [after_sql(), few_sql()] {
            let p = plan(&c, &sql);
            assert!(p.contains("INDEX message_spoken (recipient=? AND ord=? AND project_id=? AND intent_id=? AND rowid>?)"), "{p}");
            // The count scans only its own subquery, which stops at `?5` rows.
            assert!(!p.contains("SCAN m") && !p.contains("SCAN o") && !p.contains("TEMP B-TREE"), "{p}");
        }
        let p = plan(&c, &unplaced_sql_after());
        assert!(p.contains("INDEX message_timed (recipient=? AND ord=? AND project_id=? AND intent_id=? AND (created_at,id)>(?,?))"), "{p}");
        assert!(!p.contains("SCAN") && !p.contains("TEMP B-TREE"), "{p}");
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
