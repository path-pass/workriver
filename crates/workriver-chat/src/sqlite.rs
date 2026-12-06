//! Chat's port for the SQLite backend: the one file of the crate that names
//! `workriver-store`, `rusqlite`, SQL, a table or a column (code.md 4.5). It creates and
//! registers chat's two tables (data.md 6; chat.md 2, 3.1, 3.3) and maps a side to the
//! `owner` of the rows it writes: `hub` for the page machine's side, the machine's id for a
//! machine's.
//!
//! A message gets its `pos` in the unit that writes it: one above the highest of its
//! channel (chat.md 3.1). The read position is in the project stream. `chat_read` stores an
//! absent intent or root as empty text, so that a place is one comparable key; `message`
//! stores them as `NULL`, and its queries compare them with `IS`, which the indexes take as
//! equality.
//!
//! Chat keeps no delivery state: what became of a message sent to an agent is `delivery`'s
//! (delivery.md). Chat gives it what has arrived on a side ([`Port::addressed`]), in the order
//! it came there: by `ord` for what was written in P, by the local rowid for the rest.

use workriver_store::rusqlite::types::Value;
use workriver_store::rusqlite::{self, Connection, OptionalExtension, Row, params, params_from_iter};
use workriver_store::{Changed, Part, Places, Sqlite, Stream, Streams, Table, Unit, Version, View, fault};
use workriver_unit::{Fault, FaultKind, Side, Within};

use crate::model::{Addressed, AgentId, Author, Channel, IntentId, Kind, MachineId, Message, MessageId, Ord, Place, Pos, ProjectId, Recipient, RecordRef, Seen, Source, Turn};
use crate::store::{ChannelKey, ChatChanged, Cut, MentionFrom, MentionPlace, NewMessage, Own, Port};

const MESSAGE: Table = Table {
    name: "message",
    columns: &[
        "id", "owner", "created_at", "project_id", "intent_id", "thread_root", "author", "author_generation", "author_turn", "kind", "text", "record_kind", "record_id", "recipient", "recipient_side", "ord", "void_at", "resend_of",
        "order_no", "pos",
    ],
    key: &["id"],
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
/// ([`workriver_store::Schema::with_part`]): its tables at each version with the step that
/// makes them (version 1 creates every table and index). Nothing is derived from them.
pub fn part() -> Part {
    Part { versions: vec![Version { tables: vec![MESSAGE, READ], step: create }], derived: &[], at_open: None }
}

/// Chat's tables and their indexes (the step of schema version 1).
///
/// - `message_place`: a place's messages by `pos`, for every page (chat.md 4: a seek and the
///   page's rows) and a thread's reply counts.
/// - `message_unread`: the same key, of the messages to the user only (chat.md 3.3).
/// - `message_channel`: a channel's highest `pos`, for the next post.
fn create(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE message(
             id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL,
             project_id TEXT NOT NULL, intent_id TEXT, thread_root TEXT,
             author TEXT NOT NULL, author_generation INTEGER, author_turn INTEGER,
             kind TEXT NOT NULL, text TEXT NOT NULL, record_kind TEXT, record_id TEXT,
             recipient TEXT, recipient_side TEXT, ord INTEGER, void_at TEXT, resend_of TEXT,
             order_no INTEGER, pos INTEGER NOT NULL);
         CREATE INDEX message_place ON message(project_id, intent_id, thread_root, pos);
         CREATE INDEX message_unread ON message(project_id, intent_id, thread_root, pos) WHERE recipient = 'human';
         CREATE INDEX message_channel ON message(project_id, intent_id, pos);
         CREATE INDEX message_side ON message(recipient_side, ord);
         CREATE INDEX message_voided ON message(recipient_side, id) WHERE void_at IS NOT NULL;
         CREATE INDEX message_turn ON message(author, author_generation, author_turn);
         CREATE INDEX message_resend ON message(resend_of) WHERE resend_of IS NOT NULL;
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
/// bytes when it is longer than `?2` (bytes, so a NUL in it cuts nothing).
const COLUMNS: &str = "m.id, m.project_id, m.intent_id, m.thread_root, m.author, m.author_generation, m.author_turn, m.kind,
     CASE WHEN length(CAST(m.text AS BLOB)) > ?2 THEN substr(CAST(m.text AS BLOB), 1, ?1) ELSE CAST(m.text AS BLOB) END,
     length(CAST(m.text AS BLOB)) > ?2, m.record_kind, m.record_id, m.recipient, m.recipient_side, m.ord, m.void_at,
     m.resend_of, m.created_at, m.pos, m.order_no";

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
    pos: Pos,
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

/// The messages among a list of ids (`?3`, [`id_list`]) by their key.
fn messages_in_sql() -> String {
    format!("SELECT {COLUMNS} FROM message m WHERE m.id IN (SELECT value FROM json_each(?3))")
}

/// Ids as one JSON array, for `json_each`: each is a canonical UUID, which needs no escaping.
fn id_list(ids: &[MessageId]) -> String {
    format!("[{}]", ids.iter().map(|i| format!("\"{i}\"")).collect::<Vec<_>>().join(","))
}

/// The cut that reads a text whole.
const WHOLE: Cut = Cut { whole_up_to: i64::MAX as usize, prefix: 0 };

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
                                 kind, text, record_kind, record_id, recipient, recipient_side, ord, void_at, resend_of, order_no, pos)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, NULL, ?17, ?18,
                     (SELECT coalesce(max(pos), 0) + 1 FROM message INDEXED BY message_channel WHERE project_id = ?4 AND intent_id IS ?5))",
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


    fn message(&self, _: Own, view: &View<'_>, id: &MessageId) -> Result<Option<Message>, Fault> {
        let [prefix, whole] = cut_args(WHOLE);
        Ok(messages(view.conn(), &format!("SELECT {COLUMNS} FROM message m WHERE m.id = ?3"), &[prefix, whole, text(id.as_str())])?.pop())
    }

    fn messages_in(&self, _: Own, view: &View<'_>, ids: &[MessageId], cut: Cut) -> Result<Vec<Message>, Fault> {
        let [prefix, whole] = cut_args(cut);
        messages(view.conn(), &messages_in_sql(), &[prefix, whole, text(&id_list(ids))])
    }

    fn back(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, upto: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        messages(view.conn(), &page_sql(root.is_some(), false), &page_args(channel, root, upto, n, cut))
    }

    fn forward(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, after: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        messages(view.conn(), &page_sql(root.is_some(), true), &page_args(channel, root, after, n, cut))
    }

    fn replies(&self, _: Own, view: &View<'_>, channel: &ChannelKey, roots: &[MessageId]) -> Result<Vec<(MessageId, u32)>, Fault> {
        let mut st = view.conn().prepare_cached(REPLIES).map_err(fault)?;
        let rows = st
            .query_map(params![channel.project.as_str(), channel.intent.as_ref().map(|i| i.as_str()), id_list(roots)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))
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
            opt(place.channel.intent.as_ref().map(|i| i.as_str())),
            opt(place.root.as_ref().map(|r| r.as_str())),
            int(after),
            text(hub()),
            int(n as i64),
        ];
        messages(view.conn(), &unread_rows_sql(), &args)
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
        let (sql, args): (String, Vec<Value>) = match from {
            MentionFrom::Start => (format!("SELECT {PLACE} FROM message INDEXED BY message_unread WHERE {UNREAD} ORDER BY {PLACE} LIMIT 1"), vec![]),
            MentionFrom::Project(p) => (format!("SELECT {PLACE} FROM message INDEXED BY message_unread WHERE {UNREAD} AND project_id = ?1 ORDER BY {PLACE} LIMIT 1"), vec![text(p.as_str())]),
            MentionFrom::After(at) => (mention_after_sql(at.channel.intent.is_some(), at.root.is_some()), mention_after_args(at)),
        };
        let found: Option<(String, Option<String>, Option<String>)> =
            view.conn().prepare_cached(&sql).and_then(|mut st| st.query_row(params_from_iter(args), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()).map_err(fault)?;
        found
            .map(|(p, i, r)| {
                Ok(MentionPlace {
                    channel: ChannelKey { project: id(ProjectId::parse, &p)?, intent: i.as_deref().map(|i| id(IntentId::parse, i)).transpose()? },
                    root: r.as_deref().map(|r| id(MessageId::parse, r)).transpose()?,
                })
            })
            .transpose()
    }

    fn unread_in(&self, _: Own, view: &View<'_>, place: &MentionPlace) -> Result<u32, Fault> {
        view.conn()
            .prepare_cached(UNREAD_IN)
            .and_then(|mut st| {
                st.query_row(
                    params![place.channel.project.as_str(), place.channel.intent.as_ref().map(|i| i.as_str()), place.root.as_ref().map(|r| r.as_str()), hub()],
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

/// The arguments of [`page_sql`]: the cut, the place (`?3` project, `?4` intent or none, `?7`
/// a thread's root), the bound `?5` and the limit `?6`.
fn page_args(channel: &ChannelKey, root: Option<&MessageId>, bound: Pos, n: u32, cut: Cut) -> Vec<Value> {
    let [prefix, whole] = cut_args(cut);
    let mut args = vec![prefix, whole, text(channel.project.as_str()), opt(channel.intent.as_ref().map(|i| i.as_str())), int(bound), int(n as i64)];
    if let Some(r) = root {
        args.push(text(r.as_str()));
    }
    args
}

/// A page of a place at or below `?5`, newest first (perf.md 3 item 1): the main line, or a
/// thread (`?7` its root, when it is a main-line message, and its replies). With `forward`,
/// after `?5` instead, oldest first. A seek on the place index and the page's rows; a
/// thread's replies are limited before they meet the root, so a page costs the page, not the
/// thread's rest.
fn page_sql(thread: bool, forward: bool) -> String {
    let (bound, order) = if forward { ("> ?5", "ASC") } else { ("<= ?5", "DESC") };
    if thread {
        format!(
            "SELECT * FROM (SELECT {COLUMNS} FROM message m INDEXED BY message_place
                              WHERE m.project_id = ?3 AND m.intent_id IS ?4 AND m.thread_root = ?7 AND m.pos {bound}
                              ORDER BY m.pos {order} LIMIT ?6)
             UNION ALL
             SELECT {COLUMNS} FROM message m
              WHERE m.id = ?7 AND m.thread_root IS NULL AND m.project_id = ?3 AND m.intent_id IS ?4 AND m.pos {bound}
             ORDER BY 19 {order} LIMIT ?6"
        )
    } else {
        format!(
            "SELECT {COLUMNS} FROM message m INDEXED BY message_place
              WHERE m.project_id = ?3 AND m.intent_id IS ?4 AND m.thread_root IS NULL AND m.pos {bound}
              ORDER BY m.pos {order} LIMIT ?6"
        )
    }
}

/// The replies of each root among `?3` in a channel, one seek of the place index per root.
const REPLIES: &str = "SELECT m.thread_root, count(*) FROM message m INDEXED BY message_place
      WHERE m.project_id = ?1 AND m.intent_id IS ?2 AND m.thread_root IN (SELECT value FROM json_each(?3))
      GROUP BY m.thread_root";

/// A message to the user, as the unread index holds them.
const UNREAD: &str = "recipient = 'human'";

/// A place of the unread index, in its order.
const PLACE: &str = "project_id, intent_id, thread_root";

/// The user's messages of a place (`?3` to `?5`) after their read position there (read by
/// `?7`, the hub) and after `?6`, by `pos`, on the unread index: the larger of the two bounds
/// the search.
fn unread_rows_sql() -> String {
    format!(
        "SELECT {COLUMNS} FROM message m INDEXED BY message_unread
          WHERE m.{UNREAD} AND m.project_id = ?3 AND m.intent_id IS ?4 AND m.thread_root IS ?5
            AND m.pos > max(?6, coalesce((SELECT r.upto FROM chat_read r
                                           WHERE r.project_id = ?3 AND r.intent_id = coalesce(?4, '') AND r.thread_root = coalesce(?5, '') AND r.owner = ?7), 0))
          ORDER BY m.pos LIMIT ?8"
    )
}

/// The next place of the unread index after `?1` to `?3` (project, intent, thread root; an
/// absent one is `NULL`, which the index puts first): one seek for each level of the key,
/// however long the history of a place. `intent` and `root` say which of the two is there:
/// past an absent one is every present one.
fn mention_after_sql(intent: bool, root: bool) -> String {
    let past = |there: bool, column: &str, arg: &str| if there { format!("{column} > {arg}") } else { format!("{column} IS NOT NULL") };
    format!(
        "SELECT p, i, r FROM (
             SELECT * FROM (SELECT project_id p, intent_id i, thread_root r FROM message INDEXED BY message_unread
                             WHERE {UNREAD} AND project_id = ?1 AND intent_id IS ?2 AND {} ORDER BY thread_root LIMIT 1)
             UNION ALL
             SELECT * FROM (SELECT project_id, intent_id, thread_root FROM message INDEXED BY message_unread
                             WHERE {UNREAD} AND project_id = ?1 AND {} ORDER BY intent_id, thread_root LIMIT 1)
             UNION ALL
             SELECT * FROM (SELECT project_id, intent_id, thread_root FROM message INDEXED BY message_unread
                             WHERE {UNREAD} AND project_id > ?1 ORDER BY {PLACE} LIMIT 1))
         ORDER BY p, i, r LIMIT 1",
        past(root, "thread_root", "?3"),
        past(intent, "intent_id", "?2"),
    )
}

/// The arguments of [`mention_after_sql`]: `?3` only when there is a root.
fn mention_after_args(at: &MentionPlace) -> Vec<Value> {
    let mut args = vec![text(at.channel.project.as_str()), opt(at.channel.intent.as_ref().map(|i| i.as_str()))];
    if let Some(r) = &at.root {
        args.push(text(r.as_str()));
    }
    args
}

/// The user's unread messages of one place, on the unread index: the read position is the
/// lower bound of the search, so only the rows after it are visited.
const UNREAD_IN: &str = "SELECT count(*) FROM message m INDEXED BY message_unread
      WHERE m.recipient = 'human' AND m.project_id = ?1 AND m.intent_id IS ?2 AND m.thread_root IS ?3
        AND m.pos > coalesce((SELECT r.upto FROM chat_read r
                               WHERE r.project_id = ?1 AND r.intent_id = coalesce(?2, '') AND r.thread_root = coalesce(?3, '') AND r.owner = ?4), 0)";

/// Chat's notice for the tables a commit changed.
/// The one mapping from changed tables, and where their rows are, to chat's notice: a
/// message, its place in the order and a read position are in their channel's project and
/// intent (none for the project's channel), and in their thread when they are in one.
fn changed(tables: &[Changed<'_>]) -> ChatChanged {
    let mut n = ChatChanged::default();
    for t in tables {
        match t.table.to_ascii_lowercase().as_str() {
            "message" => n.messages = true,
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

    /// `n` messages of one intent channel's main line, `pos` 1 to `n`. With `mentions`, each
    /// is the team's, for the user; else each is an input written in P for a worker on X.
    fn channel(c: &Connection, n: i64, mentions: bool) {
        c.execute(
            "WITH RECURSIVE s(k) AS (SELECT 1 UNION ALL SELECT k + 1 FROM s WHERE k < ?1)
             INSERT INTO message(id, owner, created_at, project_id, intent_id, author, kind, text, recipient, recipient_side, ord, pos)
             SELECT printf('0193a000-0000-7000-8000-%012x', k), CASE WHEN ?4 THEN ?3 ELSE 'hub' END, '2026-12-01T00:00:00.000Z', ?2, ?5,
                    'human', 'text', 'hi', CASE WHEN ?4 THEN 'human' ELSE ?6 END,
                    CASE WHEN ?4 THEN NULL ELSE ?3 END, CASE WHEN ?4 THEN NULL ELSE k END, k FROM s",
            params![n, P, X, mentions, I, WORKER],
        )
        .unwrap();
    }

    #[test]
    fn messages_read_by_id_cost_the_same_in_a_long_channel() {
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            let ids: Vec<MessageId> = [3, 30, 50].iter().map(|k| MessageId::parse(&format!("0193a000-0000-7000-8000-{k:012x}")).unwrap()).collect();
            let args = [int(0), int(i64::MAX), text(&id_list(&ids))];
            let got: Vec<i64> = c.prepare(&messages_in_sql()).unwrap().query_map(params_from_iter(args.clone()), |r| r.get(18)).unwrap().map(Result::unwrap).collect();
            assert_eq!(got.len(), 3, "each id asked, by its key, with its pos");
            seen.push(steps(&c, &messages_in_sql(), &args));
        }
        assert!(seen[1] - seen[0] < 20, "steps at 60 and 60,000 messages: {seen:?}");
    }

    /// The next post's `pos` is one seek of the channel index, however long the channel.
    #[test]
    fn the_next_pos_is_one_seek() {
        let sql = "SELECT coalesce(max(pos), 0) + 1 FROM message INDEXED BY message_channel WHERE project_id = ?1 AND intent_id IS ?2";
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            let next: i64 = c.query_row(sql, params![P, I], |r| r.get(0)).unwrap();
            assert_eq!(next, n + 1);
            seen.push(steps(&c, sql, &[text(P), text(I)]));
        }
        assert!(seen[1] - seen[0] < 10, "steps at 60 and 60,000 messages: {seen:?}");
        let p = plan(&db(), sql);
        assert!(p.contains("SEARCH message USING COVERING INDEX message_channel (project_id=? AND intent_id=?)"), "{p}");
    }

    #[test]
    fn a_fully_read_place_counts_its_unread_without_visiting_its_history() {
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            c.execute("INSERT INTO chat_read VALUES (?1, ?2, '', 'hub', 'then', 'now', ?3)", params![P, I, n]).unwrap();
            let args = [text(P), text(I), Value::Null, text("hub")];
            let count: u32 = c.query_row(UNREAD_IN, params_from_iter(args.clone()), |r| r.get(0)).unwrap();
            assert_eq!(count, 0);
            let first = steps(&c, &format!("SELECT {PLACE} FROM message INDEXED BY message_unread WHERE {UNREAD} ORDER BY {PLACE} LIMIT 1"), &[]);
            let next = steps(&c, &mention_after_sql(true, false), &[text(P), text(I)]);
            seen.push([steps(&c, UNREAD_IN, &args), first, next]);
        }
        for q in 0..3 {
            assert!(seen[1][q] - seen[0][q] < 20, "steps at 60 and 60,000 mentions (count, first place, next place): {seen:?}");
        }
        let p = plan(&db(), UNREAD_IN);
        assert!(p.contains("SEARCH m USING COVERING INDEX message_unread (project_id=? AND intent_id=? AND thread_root=? AND pos>?)"), "{p}");
        for (intent, root) in [(false, false), (true, false), (true, true)] {
            let p = plan(&db(), &mention_after_sql(intent, root));
            // Each level is a seek; what is scanned and sorted is the three rows they give.
            assert!(!p.contains("SCAN message") && p.matches("SEARCH message USING COVERING INDEX message_unread").count() == 3, "{p}");
        }
    }

    /// The next place of the unread index after a place: its threads, then the next intent's
    /// places, then the next project's; an absent intent or root comes first.
    #[test]
    fn the_next_unread_place_is_in_the_index_order() {
        let c = db();
        let other = "0193a000-0000-7000-8000-0000000000d2";
        let root = "0193a000-0000-7000-8000-000000000099";
        for (k, (project, intent, thread)) in [(P, None, None), (P, None, Some(root)), (P, Some(I), None), (P, Some(I), Some(root)), (other, None, None)].into_iter().enumerate() {
            c.execute(
                "INSERT INTO message(id, owner, created_at, project_id, intent_id, thread_root, author, kind, text, recipient, pos)
                 VALUES (printf('0193a000-0000-7000-8000-%012x', ?1), 'hub', 'now', ?2, ?3, ?4, 'system', 'text', 'hi', 'human', ?1)",
                params![k as i64 + 1, project, intent, thread],
            )
            .unwrap();
        }
        let next = |intent: Option<&str>, root: Option<&str>, project: &str| -> Option<(String, Option<String>, Option<String>)> {
            let at = MentionPlace {
                channel: ChannelKey { project: ProjectId::parse(project).unwrap(), intent: intent.map(|i| IntentId::parse(i).unwrap()) },
                root: root.map(|r| MessageId::parse(r).unwrap()),
            };
            let sql = mention_after_sql(intent.is_some(), root.is_some());
            c.query_row(&sql, params_from_iter(mention_after_args(&at)), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().unwrap()
        };
        let s = |x: &str| Some(x.to_string());
        assert_eq!(next(None, None, P), Some((P.into(), None, s(root))));
        assert_eq!(next(None, Some(root), P), Some((P.into(), s(I), None)));
        assert_eq!(next(Some(I), None, P), Some((P.into(), s(I), s(root))));
        assert_eq!(next(Some(I), Some(root), P), Some((other.into(), None, None)));
        assert_eq!(next(None, None, other), None);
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

    /// A page of a place seeks the place index by `pos`, back and forward, and costs the same
    /// from the newest, from the oldest and from the middle of a long channel.
    #[test]
    fn a_page_is_read_on_the_place_index() {
        for forward in [false, true] {
            let p = plan(&db(), &page_sql(false, forward));
            let bound = if forward { "pos>?" } else { "pos<?" };
            assert!(p.contains(&format!("SEARCH m USING INDEX message_place (project_id=? AND intent_id=? AND thread_root=? AND {bound})")), "{p}");
            assert!(!p.contains("TEMP B-TREE") && !p.contains("SCAN"), "{p}");
            let p = plan(&db(), &page_sql(true, forward));
            assert!(p.contains(&format!("SEARCH m USING INDEX message_place (project_id=? AND intent_id=? AND thread_root=? AND {bound})")), "{p}");
            assert!(!p.contains("SCAN m"), "{p}");
        }
        let mut seen = Vec::new();
        for n in [600, 60_000] {
            let c = db();
            channel(&c, n, true);
            let at = |forward: bool, bound: i64| {
                let args = page_args(&ChannelKey { project: ProjectId::parse(P).unwrap(), intent: Some(IntentId::parse(I).unwrap()) }, None, bound, 50, WHOLE);
                let got: Vec<i64> = c.prepare(&page_sql(false, forward)).unwrap().query_map(params_from_iter(args.clone()), |r| r.get(18)).unwrap().map(Result::unwrap).collect();
                assert_eq!(got.len(), 50);
                steps(&c, &page_sql(false, forward), &args)
            };
            seen.push([at(false, i64::MAX), at(true, 0), at(false, n / 2), at(true, n / 2)]);
        }
        for q in 0..4 {
            assert!(seen[1][q] - seen[0][q] < 20, "steps at 600 and 60,000 (newest, oldest, middle back, middle forward): {seen:?}");
        }
    }

    /// A thread's page takes its replies from the place index in `pos` order and limits them
    /// before it meets the root (the only sort is of the page): the first two replies of a
    /// thread of 600 and of 60,000 cost the same.
    #[test]
    fn a_thread_page_is_limited_on_the_index_before_any_sort() {
        let mut seen = Vec::new();
        let root = "0193a000-0000-7000-8000-000000000001";
        for n in [600, 60_000] {
            let c = db();
            channel(&c, n, true);
            c.execute("UPDATE message SET thread_root = ?1 WHERE id <> ?1", [root]).unwrap();
            let key = ChannelKey { project: ProjectId::parse(P).unwrap(), intent: Some(IntentId::parse(I).unwrap()) };
            let root_id = MessageId::parse(root).unwrap();
            let args = page_args(&key, Some(&root_id), 1, 2, WHOLE);
            let got: Vec<i64> = c.prepare(&page_sql(true, true)).unwrap().query_map(params_from_iter(args.clone()), |r| r.get(18)).unwrap().map(Result::unwrap).collect();
            assert_eq!(got, [2, 3]);
            let back = page_args(&key, Some(&root_id), n, 2, WHOLE);
            seen.push([steps(&c, &page_sql(true, true), &args), steps(&c, &page_sql(true, false), &back)]);
        }
        for q in 0..2 {
            assert!(seen[1][q] - seen[0][q] < 20, "steps for two replies forward and back in threads of 600 and 60,000: {seen:?}");
        }
    }

    /// The unread rows of a place start at the larger of the read position and the cursor:
    /// a place read to its end costs the same at 60 and 60,000 mentions.
    #[test]
    fn unread_rows_seek_past_the_read_position_on_the_unread_index() {
        let p = plan(&db(), &unread_rows_sql());
        assert!(p.contains("SEARCH m USING INDEX message_unread (project_id=? AND intent_id=? AND thread_root=? AND pos>?)"), "{p}");
        assert!(!p.contains("TEMP B-TREE"), "{p}");
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            c.execute("INSERT INTO chat_read VALUES (?1, ?2, '', 'hub', 'then', 'now', ?3)", params![P, I, n - 5]).unwrap();
            let [prefix, whole] = cut_args(WHOLE);
            let args = [prefix, whole, text(P), text(I), Value::Null, int(0), text("hub"), int(50)];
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
        assert!(p.contains("SEARCH m USING COVERING INDEX message_place (project_id=? AND intent_id=? AND thread_root=?)") && !p.contains("SCAN m"), "{p}");
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            let roots: Vec<MessageId> = (1..=50).map(|k| MessageId::parse(&format!("0193a000-0000-7000-8000-{k:012x}")).unwrap()).collect();
            seen.push(steps(&c, REPLIES, &[text(P), text(I), text(&id_list(&roots))]));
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
        let queries = [
            ("read back: main line", page_sql(false, false)),
            ("read back: thread", page_sql(true, false)),
            ("read_after: main line", page_sql(false, true)),
            ("read_after: thread", page_sql(true, true)),
            ("read_around: the message", messages_in_sql()),
            ("replies of a page's roots", REPLIES.to_string()),
            ("unread_messages: the next place", mention_after_sql(true, true)),
            ("unread_messages: a place's rows", unread_rows_sql()),
            ("unread: a place's count", UNREAD_IN.to_string()),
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
        assert_eq!(changed(&on(&["message"])), ChatChanged { messages: true, places: everywhere.clone(), ..Default::default() });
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
