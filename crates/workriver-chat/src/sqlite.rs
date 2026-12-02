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
use workriver_store::{Part, Sqlite, Stream, Streams, Table, Unit, Version, View, fault};
use workriver_unit::{Fault, FaultKind, Side};

use crate::model::{Addressed, AgentId, Author, Channel, IntentId, Kind, MachineId, Message, MessageId, Ord, Place, Pos, ProjectId, Recipient, RecordRef, Seen, Source, Turn};
use crate::store::{ChannelKey, ChatChanged, Cut, MentionPlace, NewMessage, Own, Port, TailFrom, WithOrders};

const MESSAGE: Table = Table {
    name: "message",
    columns: &[
        "id", "owner", "created_at", "project_id", "intent_id", "thread_root", "author", "author_generation", "author_turn", "kind", "text", "record_kind", "record_id", "recipient", "recipient_side", "ord", "void_at", "resend_of",
        "order_no",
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

/// Next's first `message`, before the order number.
const MESSAGE_V1: Table = Table {
    name: "message",
    columns: &[
        "id", "owner", "created_at", "project_id", "intent_id", "thread_root", "author", "author_generation", "author_turn", "kind", "text", "record_kind", "record_id", "recipient", "recipient_side", "ord", "void_at", "resend_of",
    ],
    key: &["id"],
    streams: Streams::Either,
};

/// Next's receipts, which version 2 removes.
const DELIVERY_V1: Table = Table {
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
/// that makes them. Version 1 is next's first (with the receipts and the derived tables of the
/// lookup they served); version 2 gives what was delivery's to `delivery` (delivery.md): the
/// receipts and those tables go, a message to an agent carries its order number.
pub fn part() -> Part {
    Part {
        versions: vec![Version { tables: vec![MESSAGE_V1, ORDER, DELIVERY_V1, READ], step: create_v1 }, Version { tables: vec![MESSAGE, ORDER, READ], step: to_v2 }],
        derived: &[],
    }
}

/// Creates chat's tables and indexes as next's first version had them (the step of schema
/// version 1); kept as it was, for every database is made by the steps in order.
fn create_v1(c: &Connection) -> rusqlite::Result<()> {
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

/// The step of schema version 2. The receipts (`chat_delivery`) and the derived tables of the
/// lookup they served go: what became of a message sent to an agent is `delivery`'s. A message
/// to an agent gets the order number `post` writes (`order_no` in lib.rs) from who wrote it:
/// the user and the system 1000. For an agent the number is its role's, which next's records
/// never held; it gets 4000, the order of the last, so a message whose writer's role is not
/// known never goes before one whose is.
fn to_v2(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "DROP TABLE chat_delivery;
         DROP TABLE chat_settled;
         DROP TABLE chat_settled_input;
         DROP INDEX message_recipient;
         DROP INDEX message_spoken;
         DROP INDEX message_timed;
         ALTER TABLE message ADD COLUMN order_no INTEGER;
         UPDATE message SET order_no = CASE WHEN author IN ('human', 'system') THEN 1000 ELSE 4000 END
          WHERE recipient IS NOT NULL AND recipient <> 'human';
         CREATE INDEX message_voided ON message(recipient_side, id) WHERE void_at IS NOT NULL;",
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
               JOIN message m ON m.id = o.message_id
              WHERE o.pos <= ?6 AND o.project_id = ?3 AND o.intent_id = ?4
              ORDER BY o.pos DESC LIMIT ?7",
            columns("o.pos")
        )
    } else {
        format!(
            "SELECT {} FROM chat_order o INDEXED BY chat_order_place JOIN message m ON m.id = o.message_id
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
        "SELECT {} FROM {}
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
    ChatChanged { messages: has("message") || has("chat_order"), read_positions: has("chat_read") }
}

#[cfg(test)]
mod tests {
    //! Bounds on the 60,000-message channel, counted in SQLite's VM steps (what a query
    //! visits, whatever the machine's speed), and the query plans of perf.md 3.

    use workriver_store::rusqlite::StatementStatus;

    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        create_v1(&c).unwrap();
        to_v2(&c).unwrap();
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
        assert_eq!(changed(&["chat_read", "task"]), ChatChanged { read_positions: true, ..Default::default() });
        assert_eq!(changed(&["task"]), ChatChanged::default());
    }
}
