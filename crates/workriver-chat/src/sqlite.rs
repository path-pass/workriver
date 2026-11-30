//! Chat's port for the SQLite backend: the one file of the crate that names
//! `workriver-store`, `rusqlite`, SQL, a table or a column (code.md 4.5). It creates and
//! registers chat's four tables (data.md 6; chat.md 2, 3.1, 3.2, 3.3) and maps a side to the
//! `owner` of the rows it writes: `hub` for the page machine's side, the machine's id for a
//! machine's.
//!
//! A message's stream is its unit's. An order row is written by the channel's ordering
//! side only and read only from it; a receipt is written by the side the message names
//! (`recipient_side`) and read only from it; the read position is in the project stream.

use workriver_store::rusqlite::types::Value;
use workriver_store::rusqlite::{self, Connection, OptionalExtension, Row, params};
use workriver_store::{Sqlite, Stream, Streams, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind, MachineId, Side};

use crate::model::{AgentId, Author, Channel, DeliveryKey, Kind, Message, MessageId, Outcome, Place, Pos, ProjectId, Progress, Reason, Receipt, Recipient, RecordRef, Turn};
use crate::store::{ChannelKey, ChatChanged, ChatStore, Cut, InTurn, NewMessage, Waiting};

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
         CREATE INDEX message_channel ON message(project_id, intent_id, owner);
         CREATE INDEX message_recipient ON message(recipient, project_id, intent_id);
         CREATE INDEX message_turn ON message(author, author_generation, author_turn);
         CREATE TABLE chat_order(
             message_id TEXT NOT NULL, owner TEXT NOT NULL, created_at TEXT NOT NULL,
             project_id TEXT NOT NULL, intent_id TEXT, thread_root TEXT,
             pos INTEGER NOT NULL, at_human INTEGER NOT NULL,
             PRIMARY KEY (message_id, owner));
         CREATE INDEX chat_order_place ON chat_order(project_id, intent_id, thread_root, pos);
         CREATE INDEX chat_order_human ON chat_order(project_id, intent_id, pos) WHERE at_human = 1;
         CREATE INDEX chat_order_last ON chat_order(project_id, intent_id, owner, pos);
         CREATE TABLE chat_delivery(
             message_id TEXT NOT NULL, recipient TEXT NOT NULL, owner TEXT NOT NULL,
             created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
             agent_id TEXT NOT NULL, generation INTEGER NOT NULL, turn INTEGER,
             progress TEXT NOT NULL, reason TEXT, result TEXT,
             PRIMARY KEY (message_id, recipient, owner));
         CREATE INDEX chat_delivery_agent ON chat_delivery(agent_id, progress);
         CREATE INDEX chat_delivery_turn ON chat_delivery(agent_id, generation, turn);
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

fn side_of(owner: &str) -> Result<Side, Fault> {
    if owner == Stream::PROJECT.owner() {
        return Ok(Side::Project);
    }
    MachineId::parse(owner).map(Side::Machine).map_err(|e| broken(&format!("a recipient side that is not a side: {}", e.given())))
}

fn broken(what: &str) -> Fault {
    Fault::new(FaultKind::Broken, what)
}

fn intent(c: &ChannelKey) -> Option<&str> {
    match &c.channel {
        Channel::Project(_) => None,
        Channel::Intent(i) => Some(i),
    }
}

fn now(conn: &Connection) -> Result<String, Fault> {
    conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')", [], |r| r.get(0)).map_err(fault)
}

/// A new UUIDv7 and the time it carries, from SQLite's clock and randomness.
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
    Ok((MessageId(format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])), at))
}

fn author_code(a: &Author) -> String {
    match a {
        Author::Human => "human".into(),
        Author::System => "system".into(),
        Author::Agent(id) => id.0.clone(),
    }
}

fn author_of(code: String) -> Author {
    match code.as_str() {
        "human" => Author::Human,
        "system" => Author::System,
        _ => Author::Agent(AgentId(code)),
    }
}

fn progress_code(p: Progress) -> &'static str {
    match p {
        Progress::NotAccepted => "not_accepted",
        Progress::Accepted => "accepted",
        Progress::Confirmed => "confirmed",
        Progress::Unconfirmed => "unconfirmed",
    }
}

fn progress_of(code: &str) -> Result<Progress, Fault> {
    Ok(match code {
        "not_accepted" => Progress::NotAccepted,
        "accepted" => Progress::Accepted,
        "confirmed" => Progress::Confirmed,
        "unconfirmed" => Progress::Unconfirmed,
        _ => return Err(broken("a receipt's progress that is not one")),
    })
}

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

/// The columns of a message as [`message_row`] reads them, the text cut by `?1`/`?2` when
/// a list asks for its beginning; `o` is the order row joined, `d` the receipt joined.
const MESSAGE_COLUMNS: &str = "m.id, m.project_id, m.intent_id, m.thread_root, m.author, m.author_generation, m.author_turn,
     m.kind, CASE WHEN length(CAST(m.text AS BLOB)) > ?1 THEN substr(m.text, 1, ?2) ELSE m.text END,
     length(CAST(m.text AS BLOB)) > ?1, m.record_kind, m.record_id, m.recipient, m.recipient_side, m.ord, m.void_at,
     m.resend_of, m.created_at, o.pos,
     d.agent_id, d.generation, d.turn, d.progress, d.reason, d.result";

/// The receipt joined to a message: the one of the side the message names.
const RECEIPT_JOIN: &str = "LEFT JOIN chat_delivery d ON d.message_id = m.id AND d.recipient = m.recipient AND d.owner = m.recipient_side";

/// What a raw row holds before its codes are checked.
type Raw = (Message, Option<RawReceipt>, String);
type RawReceipt = (String, u32, Option<u32>, String, Option<String>, Option<String>);

fn message_row(r: &Row<'_>) -> rusqlite::Result<Raw> {
    let intent: Option<String> = r.get(2)?;
    let project: String = r.get(1)?;
    let channel = match intent {
        Some(i) => Channel::Intent(i),
        None => Channel::Project(project.clone()),
    };
    let generation: Option<u32> = r.get(5)?;
    let turn: Option<u32> = r.get(6)?;
    let record = match (r.get::<_, Option<String>>(10)?, r.get::<_, Option<String>>(11)?) {
        (Some(kind), Some(id)) => Some(RecordRef { kind, id }),
        _ => None,
    };
    let kind: String = r.get(7)?;
    let receipt = match r.get::<_, Option<String>>(19)? {
        Some(agent) => Some((agent, r.get(20)?, r.get(21)?, r.get(22)?, r.get(23)?, r.get(24)?)),
        None => None,
    };
    let recipient: Option<String> = r.get(12)?;
    let side: Option<String> = r.get(13)?;
    let message = Message {
        id: MessageId(r.get(0)?),
        project,
        place: Place { channel, root: r.get::<_, Option<String>>(3)?.map(MessageId) },
        author: author_of(r.get(4)?),
        author_turn: generation.zip(turn),
        kind: if kind == "system" { Kind::System } else { Kind::Text },
        text: r.get(8)?,
        long: r.get(9)?,
        record,
        recipient: None,
        recipient_side: None,
        ord: r.get(14)?,
        void_requested: r.get::<_, Option<String>>(15)?.is_some(),
        resend_of: r.get::<_, Option<String>>(16)?.map(MessageId),
        created_at: r.get(17)?,
        pos: r.get(18)?,
        receipt: None,
    };
    Ok((message, receipt, format!("{}\u{0}{}", recipient.unwrap_or_default(), side.unwrap_or_default())))
}

/// Checks the codes of a raw row and completes the message.
fn complete((mut m, receipt, routed): Raw) -> Result<Message, Fault> {
    let (recipient, side) = routed.split_once('\u{0}').expect("joined with a separator");
    if !recipient.is_empty() {
        m.recipient = Some(Recipient::from_code(recipient).ok_or_else(|| broken("a recipient that is not one"))?);
    }
    if !side.is_empty() {
        m.recipient_side = Some(side_of(side)?);
    }
    if let Some(r) = receipt {
        let agent = AgentId(r.0.clone());
        m.receipt = Some(receipt_of(agent, r)?);
    }
    Ok(m)
}

fn receipt_of(agent: AgentId, (_, generation, turn, progress, reason, result): RawReceipt) -> Result<Receipt, Fault> {
    Ok(Receipt {
        agent,
        generation,
        turn,
        progress: progress_of(&progress)?,
        reason: reason.map(|c| value_of(&REASONS, &c, "a reason that is not one")).transpose()?,
        outcome: result.map(|c| value_of(&OUTCOMES, &c, "a result that is not one")).transpose()?,
    })
}

fn messages(conn: &Connection, sql: &str, args: &[Value]) -> Result<Vec<Message>, Fault> {
    let mut st = conn.prepare_cached(sql).map_err(fault)?;
    let raws = st.query_map(rusqlite::params_from_iter(args), message_row).map_err(fault)?.collect::<rusqlite::Result<Vec<Raw>>>().map_err(fault)?;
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

/// The cut that reads a text whole.
const WHOLE: Cut = Cut { whole_up_to: i64::MAX as usize, beginning: 0 };

fn cut_args(cut: Cut) -> [Value; 2] {
    [int(cut.whole_up_to.min(i64::MAX as usize) as i64), int(cut.beginning as i64)]
}

/// Places one message last in its channel's order, for the unit's owner.
fn place_one(conn: &Connection, owner: &str, id: &str) -> Result<(), Fault> {
    let at = now(conn)?;
    conn.prepare_cached(
        "INSERT INTO chat_order(message_id, owner, created_at, project_id, intent_id, thread_root, pos, at_human)
         SELECT m.id, ?2, ?3, m.project_id, m.intent_id, m.thread_root,
                (SELECT coalesce(max(o.pos), 0) + 1 FROM chat_order o
                  WHERE o.project_id = m.project_id AND o.intent_id IS m.intent_id AND o.owner = ?2),
                m.recipient IS 'human'
           FROM message m WHERE m.id = ?1",
    )
    .and_then(|mut st| st.execute(params![id, owner, at]))
    .map_err(fault)?;
    Ok(())
}

impl ChatStore for Sqlite {
    fn put_message(&self, unit: &mut Unit<'_>, m: &NewMessage<'_>) -> Result<MessageId, Fault> {
        let conn = unit.conn();
        let (id, at) = new_id(conn)?;
        let (kind, rid) = (m.record.map(|r| r.kind.as_str()), m.record.map(|r| r.id.as_str()));
        conn.prepare_cached(
            "INSERT INTO message(id, owner, created_at, project_id, intent_id, thread_root, author, author_generation, author_turn,
                                 kind, text, record_kind, record_id, recipient, recipient_side, ord, void_at, resend_of)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, NULL, NULL)",
        )
        .and_then(|mut st| {
            st.execute(params![
                id.0,
                unit.owner(),
                at,
                m.channel.project,
                intent(m.channel),
                m.root.map(|r| r.as_str()),
                author_code(m.author),
                m.turn.map(|t| t.0),
                m.turn.map(|t| t.1),
                if m.kind == Kind::System { "system" } else { "text" },
                m.text,
                kind,
                rid,
                m.recipient.map(Recipient::code),
                m.side.map(owner),
                m.ord,
            ])
        })
        .map_err(fault)?;
        Ok(id)
    }

    fn place(&self, unit: &mut Unit<'_>, id: &MessageId, orderer: &Side) -> Result<bool, Fault> {
        if unit.side() != orderer {
            return Ok(false);
        }
        place_one(unit.conn(), unit.owner(), id.as_str())?;
        Ok(true)
    }

    fn place_arrived(&self, unit: &mut Unit<'_>, channel: &ChannelKey, orderer: &Side) -> Result<u32, Fault> {
        if unit.side() != orderer {
            return Ok(0);
        }
        let (conn, me) = (unit.conn(), unit.owner().to_string());
        let ids: Vec<String> = conn
            .prepare_cached(
                "SELECT m.id FROM message m
                  WHERE m.project_id = ?1 AND m.intent_id IS ?2 AND m.owner <> ?3
                    AND NOT EXISTS (SELECT 1 FROM chat_order o WHERE o.message_id = m.id AND o.owner = ?3)
                  ORDER BY m.ord IS NULL, m.ord, m.created_at, m.id",
            )
            .and_then(|mut st| st.query_map(params![channel.project, intent(channel), me], |r| r.get(0))?.collect())
            .map_err(fault)?;
        for id in &ids {
            place_one(conn, &me, id)?;
        }
        Ok(ids.len() as u32)
    }

    fn message(&self, view: &View<'_>, id: &MessageId, orderer: Option<&Side>) -> Result<Option<Message>, Fault> {
        let sql = format!("SELECT {MESSAGE_COLUMNS} FROM message m LEFT JOIN chat_order o ON o.message_id = m.id AND o.owner = ?4 {RECEIPT_JOIN} WHERE m.id = ?3");
        let [whole, beginning] = cut_args(WHOLE);
        let args = [whole, beginning, text(id.as_str()), opt(orderer.map(owner).as_deref())];
        Ok(messages(view.conn(), &sql, &args)?.pop())
    }

    fn page(&self, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, before: Option<Pos>, limit: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        let [whole, beginning] = cut_args(cut);
        let common = [whole, beginning, text(&channel.project), opt(intent(channel)), text(&owner(orderer)), int(before.unwrap_or(i64::MAX)), int(limit as i64)];
        match root {
            None => messages(view.conn(), &page_sql(false), &common),
            Some(r) => {
                let mut args = common.to_vec();
                args.push(text(r.as_str()));
                messages(view.conn(), &page_sql(true), &args)
            }
        }
    }

    fn unplaced(&self, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, orderer: &Side, cut: Cut) -> Result<Vec<Message>, Fault> {
        let [whole, beginning] = cut_args(cut);
        let sql = format!(
            "SELECT {MESSAGE_COLUMNS} FROM message m LEFT JOIN chat_order o ON o.message_id = m.id AND o.owner = ?5 {RECEIPT_JOIN}
              WHERE m.project_id = ?3 AND m.intent_id IS ?4 AND m.owner <> ?5 AND o.message_id IS NULL
                AND (CASE WHEN ?6 IS NULL THEN m.thread_root IS NULL ELSE (m.thread_root = ?6 OR m.id = ?6) END)
              ORDER BY m.ord IS NULL, m.ord, m.created_at, m.id"
        );
        let args = [whole, beginning, text(&channel.project), opt(intent(channel)), text(&owner(orderer)), opt(root.map(|r| r.as_str()))];
        messages(view.conn(), &sql, &args)
    }

    fn receipt(&self, view: &View<'_>, key: &DeliveryKey) -> Result<Option<Receipt>, Fault> {
        let raw: Option<RawReceipt> = view
            .conn()
            .prepare_cached(
                "SELECT d.agent_id, d.generation, d.turn, d.progress, d.reason, d.result
                   FROM chat_delivery d JOIN message m ON m.id = d.message_id
                  WHERE d.message_id = ?1 AND d.recipient = ?2 AND d.owner = m.recipient_side",
            )
            .and_then(|mut st| st.query_row(params![key.message.as_str(), key.recipient.code()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).optional())
            .map_err(fault)?;
        raw.map(|r| receipt_of(AgentId(r.0.clone()), r)).transpose()
    }

    fn put_receipt(&self, unit: &mut Unit<'_>, key: &DeliveryKey, r: &Receipt) -> Result<(), Fault> {
        let conn = unit.conn();
        let side: Option<Option<String>> =
            conn.prepare_cached("SELECT recipient_side FROM message WHERE id = ?1").and_then(|mut st| st.query_row([key.message.as_str()], |r| r.get(0)).optional()).map_err(fault)?;
        if side.flatten().as_deref() != Some(unit.owner()) {
            return Err(Fault::new(FaultKind::Refused, "a receipt is written by the side the message names"));
        }
        let at = now(conn)?;
        conn.prepare_cached(
            "INSERT INTO chat_delivery(message_id, recipient, owner, created_at, updated_at, agent_id, generation, turn, progress, reason, result)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(message_id, recipient, owner) DO UPDATE SET
               updated_at = excluded.updated_at, agent_id = excluded.agent_id, generation = excluded.generation, turn = excluded.turn,
               progress = excluded.progress, reason = excluded.reason, result = excluded.result",
        )
        .and_then(|mut st| {
            st.execute(params![
                key.message.as_str(),
                key.recipient.code(),
                unit.owner(),
                at,
                r.agent.0,
                r.generation,
                r.turn,
                progress_code(r.progress),
                r.reason.map(|c| code(&REASONS, c)),
                r.outcome.map(|c| code(&OUTCOMES, c)),
            ])
        })
        .map_err(fault)?;
        Ok(())
    }

    fn has_unissued(&self, view: &View<'_>, agent: &AgentId) -> Result<bool, Fault> {
        view.conn()
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM chat_delivery d JOIN message m ON m.id = d.message_id
                                 WHERE d.agent_id = ?1 AND d.progress = 'accepted' AND d.owner = m.recipient_side)",
            )
            .and_then(|mut st| st.query_row([&agent.0], |r| r.get(0)))
            .map_err(fault)
    }

    fn waiting(&self, view: &View<'_>, agent: &AgentId, managed: &[ProjectId], led: &[ChannelKey]) -> Result<Vec<Waiting>, Fault> {
        const SELECT: &str = "SELECT m.id, m.recipient, m.project_id, m.intent_id, m.ord, o.pos, m.created_at
              FROM message m LEFT JOIN chat_order o ON o.message_id = m.id AND o.owner = m.owner
             WHERE NOT EXISTS (SELECT 1 FROM chat_delivery d WHERE d.message_id = m.id AND d.recipient = m.recipient AND d.owner = m.recipient_side)";
        let conn = view.conn();
        type Row = (String, String, String, Option<String>, Option<i64>, Option<i64>, String);
        let mut rows: Vec<Row> = Vec::new();
        let mut run = |sql: &str, args: &[Value]| -> Result<(), Fault> {
            let mut st = conn.prepare_cached(sql).map_err(fault)?;
            let got = st
                .query_map(rusqlite::params_from_iter(args), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)))
                .map_err(fault)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(fault)?;
            rows.extend(got);
            Ok(())
        };
        run(&format!("{SELECT} AND m.recipient = ?1"), &[text(&Recipient::Agent(agent.clone()).code())])?;
        for p in managed {
            run(&format!("{SELECT} AND m.recipient = 'manager' AND m.project_id = ?1"), &[text(p)])?;
        }
        for c in led {
            run(&format!("{SELECT} AND m.recipient = 'teamlead' AND m.project_id = ?1 AND m.intent_id IS ?2"), &[text(&c.project), opt(intent(c))])?;
        }
        rows.into_iter()
            .map(|(id, recipient, project, intent, ord, pos, created_at)| {
                let channel = match intent {
                    Some(i) => Channel::Intent(i),
                    None => Channel::Project(project.clone()),
                };
                Ok(Waiting {
                    id: MessageId(id),
                    recipient: Recipient::from_code(&recipient).ok_or_else(|| broken("a recipient that is not one"))?,
                    channel: ChannelKey { project, channel },
                    ord,
                    pos,
                    created_at,
                })
            })
            .collect()
    }

    fn bound_to(&self, view: &View<'_>, turn: &Turn) -> Result<Option<InTurn>, Fault> {
        type Found = (String, String, RawReceipt, String, Option<String>, Option<String>);
        let found: Option<Found> = view
            .conn()
            .prepare_cached(
                "SELECT d.message_id, d.recipient, d.agent_id, d.generation, d.turn, d.progress, d.reason, d.result,
                        m.project_id, m.intent_id, m.thread_root
                   FROM chat_delivery d JOIN message m ON m.id = d.message_id
                  WHERE d.agent_id = ?1 AND d.generation = ?2 AND d.turn = ?3 AND d.owner = m.recipient_side
                  ORDER BY d.message_id LIMIT 1",
            )
            .and_then(|mut st| {
                st.query_row(params![turn.agent.0, turn.generation, turn.n], |r| {
                    Ok((r.get(0)?, r.get(1)?, (r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?), r.get(8)?, r.get(9)?, r.get(10)?))
                })
                .optional()
            })
            .map_err(fault)?;
        let Some((message, recipient, raw, project, intent, root)) = found else { return Ok(None) };
        let channel = match intent {
            Some(i) => Channel::Intent(i),
            None => Channel::Project(project),
        };
        Ok(Some(InTurn {
            key: DeliveryKey { message: MessageId(message), recipient: Recipient::from_code(&recipient).ok_or_else(|| broken("a recipient that is not one"))? },
            receipt: receipt_of(AgentId(raw.0.clone()), raw)?,
            place: Place { channel, root: root.map(MessageId) },
        }))
    }

    fn posted_in(&self, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, turn: &Turn) -> Result<bool, Fault> {
        view.conn()
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM message
                                 WHERE author = ?1 AND author_generation = ?2 AND author_turn = ?3
                                   AND project_id = ?4 AND intent_id IS ?5 AND thread_root IS ?6)",
            )
            .and_then(|mut st| st.query_row(params![turn.agent.0, turn.generation, turn.n, channel.project, intent(channel), root.map(|r| r.as_str())], |r| r.get(0)))
            .map_err(fault)
    }

    fn void(&self, unit: &mut Unit<'_>, id: &MessageId) -> Result<(), Fault> {
        let conn = unit.conn();
        let at = now(conn)?;
        conn.prepare_cached("UPDATE message SET void_at = ?2 WHERE id = ?1 AND void_at IS NULL").and_then(|mut st| st.execute(params![id.as_str(), at])).map_err(fault)?;
        Ok(())
    }

    fn put_read(&self, unit: &mut Unit<'_>, channel: &ChannelKey, root: Option<&MessageId>, upto: Pos) -> Result<(), Fault> {
        let conn = unit.conn();
        let at = now(conn)?;
        conn.prepare_cached(
            "INSERT INTO chat_read(project_id, intent_id, thread_root, owner, created_at, updated_at, upto)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)
             ON CONFLICT(project_id, intent_id, thread_root, owner) DO UPDATE SET upto = excluded.upto, updated_at = excluded.updated_at
              WHERE excluded.upto > chat_read.upto",
        )
        .and_then(|mut st| st.execute(params![channel.project, intent(channel).unwrap_or(""), root.map_or("", |r| r.as_str()), unit.owner(), at, upto]))
        .map_err(fault)?;
        Ok(())
    }

    fn unread(&self, view: &View<'_>, channel: &ChannelKey, orderer: &Side) -> Result<Vec<(Option<MessageId>, u32)>, Fault> {
        view.conn()
            .prepare_cached(UNREAD)
            .and_then(|mut st| {
                st.query_map(params![channel.project, intent(channel), owner(orderer), Stream::PROJECT.owner()], |r| {
                    Ok((r.get::<_, Option<String>>(0)?.map(MessageId), r.get(1)?))
                })?
                .collect()
            })
            .map_err(fault)
    }

    fn watch(&self, f: Box<dyn Fn(ChatChanged) + Send + Sync>) {
        self.on_commit(move |tables| {
            let changed = changed(tables);
            if changed != ChatChanged::default() {
                f(changed);
            }
        });
    }
}

/// A page of a place on the index perf.md 3 item 1 fixes, newest first: the main line, or
/// a thread (`?8` its root: the root and the replies). Without statistics the planner may
/// take another index of `chat_order`, so the place index is named.
fn page_sql(thread: bool) -> String {
    if thread {
        format!(
            "SELECT {MESSAGE_COLUMNS}
               FROM (SELECT ?8 AS id UNION ALL
                     SELECT x.message_id FROM chat_order x INDEXED BY chat_order_place
                      WHERE x.project_id = ?3 AND x.intent_id IS ?4 AND x.thread_root = ?8 AND x.owner = ?5 AND x.pos < ?6) t
              CROSS JOIN chat_order o ON o.message_id = t.id AND o.owner = ?5
               JOIN message m ON m.id = o.message_id {RECEIPT_JOIN}
              WHERE o.pos < ?6 AND o.project_id = ?3 AND o.intent_id IS ?4
              ORDER BY o.pos DESC LIMIT ?7"
        )
    } else {
        format!(
            "SELECT {MESSAGE_COLUMNS} FROM chat_order o INDEXED BY chat_order_place JOIN message m ON m.id = o.message_id {RECEIPT_JOIN}
              WHERE o.project_id = ?3 AND o.intent_id IS ?4 AND o.thread_root IS NULL AND o.owner = ?5 AND o.pos < ?6
              ORDER BY o.pos DESC LIMIT ?7"
        )
    }
}

/// The user's unread messages of one channel, per thread: on the partial index of the rows
/// for the user, joined to the message by its key (perf.md 3 item 3); named, as in
/// [`page_sql`].
const UNREAD: &str = "SELECT o.thread_root, count(*)
       FROM chat_order o INDEXED BY chat_order_human
       JOIN message m ON m.id = o.message_id
       LEFT JOIN chat_read r ON r.project_id = o.project_id AND r.intent_id = coalesce(o.intent_id, '')
                            AND r.thread_root = coalesce(o.thread_root, '') AND r.owner = ?4
      WHERE o.project_id = ?1 AND o.intent_id IS ?2 AND o.at_human = 1 AND o.owner = ?3 AND o.pos > coalesce(r.upto, 0)
      GROUP BY o.thread_root ORDER BY o.thread_root";

/// Chat's notice for the tables a commit changed.
fn changed(tables: &[&str]) -> ChatChanged {
    let has = |t: &str| tables.iter().any(|x| x.eq_ignore_ascii_case(t));
    ChatChanged { messages: has("message") || has("chat_order"), deliveries: has("chat_delivery"), read_positions: has("chat_read") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(sql: &str) -> String {
        let c = Connection::open_in_memory().unwrap();
        create(&c).unwrap();
        let mut st = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let unbound = vec![Value::Null; st.parameter_count()];
        let rows: Vec<String> = st.query_map(rusqlite::params_from_iter(unbound), |r| r.get::<_, String>(3)).unwrap().map(Result::unwrap).collect();
        rows.join("\n")
    }

    #[test]
    fn unread_counts_on_the_partial_index_and_joins_the_message_by_its_key() {
        let p = plan(UNREAD);
        assert!(p.contains("chat_order_human"), "{p}");
        assert!(p.contains("sqlite_autoindex_message_1 (id=?)"), "{p}");
        assert!(!p.contains("SCAN m"), "{p}");
    }

    #[test]
    fn a_page_is_read_on_the_place_index() {
        let p = plan(&page_sql(false));
        assert!(p.contains("SEARCH o USING INDEX chat_order_place (project_id=? AND intent_id=? AND thread_root=? AND pos<?)"), "{p}");
        assert!(!p.contains("TEMP B-TREE") && !p.contains("SCAN"), "{p}");
        let p = plan(&page_sql(true));
        assert!(p.contains("SEARCH x USING INDEX chat_order_place (project_id=? AND intent_id=? AND thread_root=? AND pos<?)"), "{p}");
        assert!(p.contains("SEARCH o USING INDEX sqlite_autoindex_chat_order_1 (message_id=? AND owner=?)"), "{p}");
        assert!(!p.contains("SCAN o") && !p.contains("SCAN x") && !p.contains("SCAN m") && !p.contains("chat_order_last"), "{p}");
    }

    #[test]
    fn the_notice_names_what_changed() {
        assert_eq!(changed(&["chat_order"]), ChatChanged { messages: true, ..Default::default() });
        assert_eq!(changed(&["chat_delivery", "task"]), ChatChanged { deliveries: true, ..Default::default() });
        assert_eq!(changed(&["task"]), ChatChanged::default());
    }
}
