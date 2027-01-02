//! Chat's port for the SQLite backend, in the store with every other port's (code.md 4.1
//! rule 2): what of chat names `rusqlite`, SQL, a table or a column (code.md 4.5). It creates and
//! registers chat's two tables (data.md 6; chat.md 2, 3.1, 3.3).
//!
//! A message gets its `pos` in the unit that writes it: one above the highest of its
//! channel (chat.md 3.1). `chat_read` stores an
//! absent intent or root as empty text, so that a place is one comparable key; `message`
//! stores them as `NULL`, and its queries compare them with `IS`, which the indexes take as
//! equality.
//!
//! Chat keeps no delivery state: what became of a message sent to an agent is `delivery`'s
//! (delivery.md), which writes its row in the unit of the post from what `post` returns.

use rusqlite::types::Value;
use rusqlite::{self, Connection, OptionalExtension, Row, params, params_from_iter};
use super::{Sqlite, Table, Unit, View, fault, json};
use workriver_unit::{Fault, FaultKind};

use workriver_chat::{Addressed, AgentId, Author, Channel, IntentId, Kind, Message, MessageId, Passed, Place, Pos, ProjectId, Recipient, RecordRef, Replies, Sought};
use workriver_chat::store::{ChannelKey, ChatChanged, Cut, MentionFrom, MentionPlace, NewMessage, Over, Own, Port};

const MESSAGE: Table = Table {
    name: "message",
    columns: &[
        "id", "created_at", "project_id", "intent_id", "thread_root", "author", "kind", "text", "record_kind", "record_id", "recipient", "void_at", "order_no", "pos", "draft", "said",
    ],
    key: &["id"],
};

const READ: Table = Table {
    name: "chat_read",
    columns: &["project_id", "intent_id", "thread_root", "created_at", "updated_at", "upto"],
    key: &["project_id", "intent_id", "thread_root"],
};

/// The tables chat registers at schema version 1: what its notice is of.
pub const V1: &[Table] = &[MESSAGE, READ];

/// Chat's tables and their indexes (the step of schema version 1).
///
/// - `message_place`: a place's messages by `pos`, for every page (chat.md 4: a seek and the
///   page's rows) and a thread's reply counts.
/// - `message_unread`: the same key, of the messages to the user only (chat.md 3.3).
/// - `message_shown`: the replies that are not between agents, for a root's count of them
///   (chat.md 3.4).
/// - `message_pos`: a channel's one message at a `pos` (chat.md 3.1), and its highest `pos`
///   for the next post. A project's channel has no intent, and a unique index takes NULLs as
///   distinct: the key is the intent as text, empty when absent.
/// - `message_draft`: one message per author and draft (page.md P5), and the read of it.
pub fn v1(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE message(
             id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL,
             project_id TEXT NOT NULL, intent_id TEXT, thread_root TEXT,
             author TEXT NOT NULL,
             kind TEXT NOT NULL, text TEXT NOT NULL, record_kind TEXT, record_id TEXT,
             recipient TEXT, void_at TEXT,
             order_no INTEGER, pos INTEGER NOT NULL, draft TEXT, said TEXT,
             CHECK (order_no IS NOT NULL OR recipient IS NULL OR recipient = 'human'));
         CREATE INDEX message_place ON message(project_id, intent_id, thread_root, pos);
         CREATE INDEX message_unread ON message(project_id, intent_id, thread_root, pos) WHERE recipient = 'human';
         CREATE INDEX message_shown ON message(project_id, intent_id, thread_root, author, recipient) WHERE thread_root IS NOT NULL AND (author = 'human' OR recipient IS NULL OR recipient = 'human');
         CREATE UNIQUE INDEX message_pos ON message(project_id, ifnull(intent_id, ''), pos);
         CREATE UNIQUE INDEX message_draft ON message(author, draft) WHERE draft IS NOT NULL;
         CREATE TABLE chat_read(
             project_id TEXT NOT NULL, intent_id TEXT NOT NULL, thread_root TEXT NOT NULL,
             created_at TEXT NOT NULL, updated_at TEXT NOT NULL, upto INTEGER NOT NULL,
             PRIMARY KEY (project_id, intent_id, thread_root));",
    )
}

/// The card of a question asked before schema version 5, with the message the user answered it by.
pub struct Card {
    pub id: String,
    pub at: String,
    pub agent: String,
    pub project: String,
    pub intent: Option<String>,
    pub answer: Option<String>,
}

/// Chat's part of schema version 5: every question's card, for the owner of questions. From then on
/// no card of one, nor of suggested rules, is a message to the user: what waits has its own rows.
pub fn v5(c: &Connection) -> rusqlite::Result<Vec<Card>> {
    let cards = c.prepare(
        "SELECT q.id, q.created_at, q.author, q.project_id, q.intent_id, a.id FROM message q
         LEFT JOIN message a ON a.author = 'human' AND a.draft = q.id WHERE q.record_kind = 'question' ORDER BY q.rowid",
    )?.query_map([], |r| Ok(Card { id: r.get(0)?, at: r.get(1)?, agent: r.get(2)?, project: r.get(3)?, intent: r.get(4)?, answer: r.get(5)? }))?.collect();
    c.execute("UPDATE message SET recipient = NULL WHERE recipient = 'human' AND record_kind IN ('question', 'rules')", [])?;
    cards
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
const COLUMNS: &str = "m.id, m.project_id, m.intent_id, m.thread_root, m.author, m.kind,
     CASE WHEN length(CAST(m.text AS BLOB)) > ?2 THEN substr(CAST(m.text AS BLOB), 1, ?1) ELSE CAST(m.text AS BLOB) END,
     length(CAST(m.text AS BLOB)) > ?2, m.record_kind, m.record_id, m.recipient, m.void_at,
     m.created_at, m.pos, m.order_no, m.draft, m.said";

/// The values of a message row before its codes are checked.
struct Raw {
    id: String,
    project: String,
    intent: Option<String>,
    root: Option<String>,
    author: String,
    kind: String,
    text: Vec<u8>,
    long: bool,
    record: Option<RecordRef>,
    recipient: Option<String>,
    void: bool,
    created_at: String,
    pos: Pos,
    order_no: Option<u32>,
    draft: Option<String>,
}

fn message_row(r: &Row<'_>) -> rusqlite::Result<Raw> {
    let record = match (r.get::<_, Option<String>>(8)?, r.get::<_, Option<String>>(9)?) {
        (Some(kind), Some(id)) => Some(RecordRef { kind, id, said: r.get(16)? }),
        _ => None,
    };
    Ok(Raw {
        id: r.get(0)?,
        project: r.get(1)?,
        intent: r.get(2)?,
        root: r.get(3)?,
        author: r.get(4)?,
        kind: r.get(5)?,
        text: r.get(6)?,
        long: r.get(7)?,
        record,
        recipient: r.get(10)?,
        void: r.get::<_, Option<String>>(11)?.is_some(),
        created_at: r.get(12)?,
        pos: r.get(13)?,
        order_no: r.get(14)?,
        draft: r.get(15)?,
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
        kind: kind_of(&raw.kind)?,
        text,
        long: raw.long,
        record: raw.record,
        recipient: raw.recipient.as_deref().map(recipient_of).transpose()?,
        order_no: raw.order_no,
        void_requested: raw.void,
        created_at: raw.created_at,
        pos: raw.pos,
        draft: raw.draft,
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

/// The messages among a list of ids (`?3`, [`json`]) by their key.
fn messages_in_sql() -> String {
    format!("SELECT {COLUMNS} FROM message m WHERE m.id IN (SELECT value FROM json_each(?3))")
}

/// Ids as one JSON array, for `json_each`: each is a canonical UUID, which needs no escaping.
/// The cut that reads a text whole.
const WHOLE: Cut = Cut { whole_up_to: i64::MAX as usize, prefix: 0 };

/// The columns [`addressed`] reads.
const ADDRESSED_COLUMNS: &str = "m.id, m.recipient, m.project_id, m.intent_id, m.thread_root, m.author, m.order_no, m.void_at IS NOT NULL";

/// A message to an agent or a role.
const TO_AGENT: &str = "m.recipient IS NOT NULL AND m.recipient <> 'human'";

fn addressed(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Addressed>, Fault> {
    type Raw = (String, String, String, Option<String>, Option<String>, String, Option<u32>, bool);
    let mut st = conn.prepare_cached(sql).map_err(fault)?;
    let raws = st
        .query_map(args, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))
        .map_err(fault)?
        .collect::<rusqlite::Result<Vec<Raw>>>()
        .map_err(fault)?;
    raws.into_iter()
        .map(|(m, recipient, project, intent, root, author, order_no, void)| {
            let project = id(ProjectId::parse, &project)?;
            let channel = match &intent {
                Some(i) => Channel::Intent(id(IntentId::parse, i)?),
                None => Channel::Project(project.clone()),
            };
            Ok(Addressed {
                message: id(MessageId::parse, &m)?,
                recipient: recipient_of(&recipient)?,
                project,
                place: Place { channel, root: root.as_deref().map(|r| id(MessageId::parse, r)).transpose()? },
                author: author_of(&author)?,
                order_no: order_no.ok_or_else(|| broken("a message to an agent with no order number"))?,
                void,
            })
        })
        .collect()
}

impl Port for Sqlite {
    fn put_message(&self, _: Own, unit: &mut Unit<'_>, m: &NewMessage<'_>) -> Result<MessageId, Fault> {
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
            "INSERT INTO message(id, created_at, project_id, intent_id, thread_root, author,
                                 kind, text, record_kind, record_id, recipient, void_at, order_no, pos, draft, said)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, NULL, ?12,
                     (SELECT coalesce(max(pos), 0) + 1 FROM message INDEXED BY message_pos WHERE project_id = ?3 AND ifnull(intent_id, '') = ifnull(?4, '')), ?13, ?14)",
        )
        .and_then(|mut st| {
            st.execute(params![
                id.as_str(),
                at,
                m.channel.project.as_str(),
                m.channel.intent.as_ref().map(|i| i.as_str()),
                m.root.map(|r| r.as_str()),
                author_code(m.author),
                if m.kind == Kind::System { "system" } else { "text" },
                m.text,
                m.record.map(|r| r.kind.as_str()),
                m.record.map(|r| r.id.as_str()),
                m.recipient.map(Recipient::code),
                m.order_no,
                m.draft,
                m.record.and_then(|r| r.said.as_deref()),
            ])
        })
        .map_err(fault)?;
        #[cfg(feature = "dev")]
        unit.raise(id.clone());
        Ok(id)
    }

    fn drafted(&self, _: Own, view: &View<'_>, author: &Author, draft: &str) -> Result<Option<MessageId>, Fault> {
        let got: Option<String> = view
            .conn()
            .prepare_cached("SELECT id FROM message INDEXED BY message_draft WHERE author = ?1 AND draft = ?2")
            .and_then(|mut st| st.query_row(params![author_code(author), draft], |r| r.get(0)).optional())
            .map_err(fault)?;
        got.map(|s| id(MessageId::parse, &s)).transpose()
    }

    fn user_wrote(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: &MessageId, after: &MessageId) -> Result<bool, Fault> {
        view.conn().prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM message WHERE project_id = ?1 AND intent_id IS ?2 AND thread_root = ?3 AND author = 'human' AND pos > (SELECT pos FROM message WHERE id = ?4))",
        ).map_err(fault)?.query_row(params![channel.project.as_str(), channel.intent.as_ref().map(|i| i.as_str()), root.as_str(), after.as_str()], |r| r.get(0)).map_err(fault)
    }

    fn message(&self, _: Own, view: &View<'_>, id: &MessageId) -> Result<Option<Message>, Fault> {
        let [prefix, whole] = cut_args(WHOLE);
        Ok(messages(view.conn(), &format!("SELECT {COLUMNS} FROM message m WHERE m.id = ?3"), &[prefix, whole, text(id.as_str())])?.pop())
    }

    fn messages_in(&self, _: Own, view: &View<'_>, ids: &[MessageId], cut: Cut) -> Result<Vec<Message>, Fault> {
        let [prefix, whole] = cut_args(cut);
        messages(view.conn(), &messages_in_sql(), &[prefix, whole, text(&json(ids))])
    }

    fn back(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, upto: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        messages(view.conn(), &page_sql(root.is_some(), false), &page_args(channel, root, upto, n, cut))
    }

    fn forward(&self, _: Own, view: &View<'_>, channel: &ChannelKey, root: Option<&MessageId>, after: Pos, n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        messages(view.conn(), &page_sql(root.is_some(), true), &page_args(channel, root, after, n, cut))
    }

    fn threads(&self, _: Own, view: &View<'_>, key: &ChannelKey, roots: &[MessageId], n: u32, cut: Cut) -> Result<Vec<Message>, Fault> {
        let [prefix, whole] = cut_args(cut);
        messages(view.conn(), &threads_sql(),
            &[prefix, whole, text(key.project.as_str()), opt(key.intent.as_ref().map(|i| i.as_str())), text(&json(roots)), int(n.into())])
    }

    fn replies(&self, _: Own, view: &View<'_>, channel: &ChannelKey, roots: &[MessageId]) -> Result<Vec<(MessageId, Replies)>, Fault> {
        let mut st = view.conn().prepare_cached(REPLIES).map_err(fault)?;
        let rows = st
            .query_map(params![channel.project.as_str(), channel.intent.as_ref().map(|i| i.as_str()), json(roots)], |r| Ok((r.get::<_, String>(0)?, Replies { all: r.get(1)?, shown: r.get(2)?, unread: r.get(3)? })))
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
            int(n as i64),
        ];
        messages(view.conn(), &unread_rows_sql(), &args)
    }

    fn addressed_one(&self, _: Own, view: &View<'_>, id: &MessageId) -> Result<Option<Addressed>, Fault> {
        let sql = format!("SELECT {ADDRESSED_COLUMNS} FROM message m WHERE m.id = ?1 AND {TO_AGENT}");
        Ok(addressed(view.conn(), &sql, params![id.as_str()])?.pop())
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
            "INSERT INTO chat_read(project_id, intent_id, thread_root, created_at, updated_at, upto)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5)
             ON CONFLICT(project_id, intent_id, thread_root) DO UPDATE SET upto = excluded.upto, updated_at = excluded.updated_at
              WHERE excluded.upto > chat_read.upto",
        )
        .and_then(|mut st| st.execute(params![channel.project.as_str(), intent_text(channel), root.map_or("", |r| r.as_str()), at, upto]))
        .map_err(fault)?;
        Ok(())
    }

    fn mention_place_after(&self, _: Own, view: &View<'_>, from: MentionFrom<'_>) -> Result<Option<MentionPlace>, Fault> {
        let (sql, args): (String, Vec<Value>) = match from {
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
                    params![place.channel.project.as_str(), place.channel.intent.as_ref().map(|i| i.as_str()), place.root.as_ref().map(|r| r.as_str())],
                    |r| r.get(0),
                )
            })
            .map_err(fault)
    }

    fn pass(&self, _: Own, view: &View<'_>, over: Over<'_>, sought: &Sought, f: &mut dyn FnMut(Passed) -> Result<bool, Fault>) -> Result<(), Fault> {
        let (project, intent) = match over {
            Over::Project(p) => (p, None),
            Over::Channel(c) => (&c.project, Some(intent_text(c))),
        };
        let mut st = view.conn().prepare_cached(&pass_sql(intent.is_some(), sought)).map_err(fault)?;
        let mut rows = st
            .query(params![
                project.as_str(),
                intent,
                // Past every id.
                sought.before.as_ref().map_or("z", |m| m.as_str()),
                sought.by.as_ref().map(author_code),
                serde_json::to_string(&sought.told).expect("names as JSON"),
                sought.since,
                sought.until,
                sought.of,
            ])
            .map_err(fault)?;
        while let Some(r) = rows.next().map_err(fault)? {
            let (message, intent): (String, Option<String>) = r.try_into().map_err(fault)?;
            let passed = Passed {
                id: id(MessageId::parse, &message)?,
                intent: intent.as_deref().map(|i| id(IntentId::parse, i)).transpose()?,
                created_at: r.get(2).map_err(fault)?,
                text: r.get(3).map_err(fault)?,
                asks: r.get(4).map_err(fault)?,
                of: r.get(5).map_err(fault)?,
            };
            if !f(passed)? {
                break;
            }
        }
        Ok(())
    }

    fn watch(&self, _: Own, f: Box<dyn Fn(ChatChanged) + Send + Sync>) {
        self.on_commit(move |tables, _| {
            if Table::any_changed(V1, tables) {
                f(ChatChanged { messages: tables.iter().any(|t| t.eq_ignore_ascii_case(MESSAGE.name)) });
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
             ORDER BY pos {order} LIMIT ?6"
        )
    } else {
        format!(
            "SELECT {COLUMNS} FROM message m INDEXED BY message_place
              WHERE m.project_id = ?3 AND m.intent_id IS ?4 AND m.thread_root IS NULL AND m.pos {bound}
              ORDER BY m.pos {order} LIMIT ?6"
        )
    }
}

/// The messages of a project (`?1`), or of one channel of it (`?2` its intent, or empty), below the
/// id `?3`, the largest id first: each with its text, and what goes with it, only when sought.
///
/// One order for both, the id's. The project's rows are read on the key itself (the unary + keeps
/// its index away), so the first come at once however many there are. A channel's ids are read first
/// and kept in their order, in which the texts are then read: no text is sorted.
fn pass_sql(channel: bool, sought: &Sought) -> String {
    let chat = "(m.kind = 'text' OR m.record_kind = 'question')";
    let told = "(m.author = 'system' AND m.record_kind IN (SELECT value FROM json_each(?5)))";
    let wanted = match (&sought.by, sought.all) {
        (None, true) => "1".to_string(),
        (None, false) => format!("({chat} OR {told})"),
        (Some(Author::Human), _) => format!("(m.author = ?4 OR {told})"),
        (Some(_), true) => "m.author = ?4".to_string(),
        (Some(_), false) => format!("(m.author = ?4 AND {chat})"),
    };
    let then = "(?6 IS NULL OR m.created_at >= ?6) AND (?7 IS NULL OR substr(m.created_at, 1, length(?7)) <= ?7)";
    let rows = if channel {
        "m.id IN (SELECT id FROM message INDEXED BY message_pos WHERE project_id = ?1 AND ifnull(intent_id, '') = ?2 AND id < ?3)"
    } else {
        "m.id < ?3 AND +m.project_id = ?1"
    };
    format!(
        "SELECT m.id, m.intent_id, m.created_at, CASE WHEN {wanted} AND {then} THEN m.text END,
                CASE WHEN m.record_kind = 'question' AND {wanted} AND {then} THEN m.said END,
                CASE WHEN m.record_kind = ?8 AND {then} THEN m.record_id END
           FROM message m WHERE {rows} ORDER BY m.id DESC"
    )
}

/// The newest messages across the worker's task threads, roots included.
fn threads_sql() -> String {
    // Unary + keeps the root filters out of index selection. Otherwise SQLite can walk
    // every root in the channel instead of seeking the named ids.
    format!(
        "SELECT * FROM (SELECT {COLUMNS} FROM message m INDEXED BY message_place
                         WHERE m.project_id = ?3 AND m.intent_id IS ?4 AND m.thread_root IN (SELECT value FROM json_each(?5))
                        UNION ALL
                        SELECT {COLUMNS} FROM message m
                         WHERE m.id IN (SELECT value FROM json_each(?5)) AND +m.thread_root IS NULL AND +m.project_id = ?3 AND +m.intent_id IS ?4)
         ORDER BY pos DESC LIMIT ?6"
    )
}

/// The replies of each root among `?3` in a channel, one seek of the place index per root;
/// of each with some, those not between agents (`Message::between_agents`, in the words of
/// the `message_shown` index), one seek of that index; and whether the user has one unread
/// ([`UNREAD_IN`]'s rule), one seek of the unread index.
const REPLIES: &str = "SELECT m.thread_root, count(*),
        (SELECT count(*) FROM message s INDEXED BY message_shown
          WHERE s.project_id = ?1 AND s.intent_id IS ?2 AND s.thread_root = m.thread_root
            AND s.thread_root IS NOT NULL AND (s.author = 'human' OR s.recipient IS NULL OR s.recipient = 'human')),
        EXISTS (SELECT 1 FROM message u INDEXED BY message_unread
          WHERE u.recipient = 'human' AND u.project_id = ?1 AND u.intent_id IS ?2 AND u.thread_root = m.thread_root
            AND u.pos > coalesce((SELECT r.upto FROM chat_read r
                                   WHERE r.project_id = ?1 AND r.intent_id = coalesce(?2, '') AND r.thread_root = m.thread_root), 0))
       FROM message m INDEXED BY message_place
      WHERE m.project_id = ?1 AND m.intent_id IS ?2 AND m.thread_root IN (SELECT value FROM json_each(?3))
      GROUP BY m.thread_root";

/// A message to the user, as the unread index holds them.
const UNREAD: &str = "recipient = 'human'";

/// A place of the unread index, in its order.
const PLACE: &str = "project_id, intent_id, thread_root";

/// The user's messages of a place (`?3` to `?5`) after their read position there and after
/// `?6`, by `pos`, on the unread index: the larger of the two bounds the search.
fn unread_rows_sql() -> String {
    format!(
        "SELECT {COLUMNS} FROM message m INDEXED BY message_unread
          WHERE m.{UNREAD} AND m.project_id = ?3 AND m.intent_id IS ?4 AND m.thread_root IS ?5
            AND m.pos > max(?6, coalesce((SELECT r.upto FROM chat_read r
                                           WHERE r.project_id = ?3 AND r.intent_id = coalesce(?4, '') AND r.thread_root = coalesce(?5, '')), 0))
          ORDER BY m.pos LIMIT ?7"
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
                               WHERE r.project_id = ?1 AND r.intent_id = coalesce(?2, '') AND r.thread_root = coalesce(?3, '')), 0)";

#[cfg(test)]
mod tests {
    //! Bounds on the 60,000-message channel, counted in SQLite's VM steps (what a query
    //! visits, whatever the machine's speed), and the query plans of perf.md 3.

    use rusqlite::StatementStatus;

    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        v1(&c).unwrap();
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
    const WORKER: &str = "agent:0193a000-0000-7000-8000-0000000000f1";

    /// `n` messages of one intent channel's main line, `pos` 1 to `n`. With `mentions`, each
    /// is the team's, for the user; else each is an input written in P for a worker.
    fn channel(c: &Connection, n: i64, mentions: bool) {
        c.execute(
            "WITH RECURSIVE s(k) AS (SELECT 1 UNION ALL SELECT k + 1 FROM s WHERE k < ?1)
             INSERT INTO message(id, created_at, project_id, intent_id, author, kind, text, recipient, order_no, pos)
             SELECT printf('0193a000-0000-7000-8000-%012x', k), '2026-12-01T00:00:00.000Z', ?2, ?4,
                    'human', 'text', 'hi', CASE WHEN ?3 THEN 'human' ELSE ?5 END, CASE WHEN ?3 THEN NULL ELSE 1000 END, k FROM s",
            params![n, P, mentions, I, WORKER],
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
            let args = [int(0), int(i64::MAX), text(&json(&ids))];
            let got: Vec<i64> = c.prepare(&messages_in_sql()).unwrap().query_map(params_from_iter(args.clone()), |r| r.get("pos")).unwrap().map(Result::unwrap).collect();
            assert_eq!(got.len(), 3, "each id asked, by its key, with its pos");
            seen.push(steps(&c, &messages_in_sql(), &args));
        }
        assert!(seen[1] - seen[0] < 20, "steps at 60 and 60,000 messages: {seen:?}");
    }

    /// A channel holds one message at a `pos` (chat.md 3.1): a project's channel, whose
    /// messages have no intent, as well as an intent's; the same `pos` in another channel is
    /// another key.
    #[test]
    fn a_channel_holds_one_message_at_a_pos() {
        let c = db();
        let other = "0193a000-0000-7000-8000-0000000000e2";
        let put = |k: i64, intent: Option<&str>, root: Option<&str>, pos: i64| {
            c.execute(
                "INSERT INTO message(id, created_at, project_id, intent_id, thread_root, author, kind, text, pos)
                 VALUES (printf('0193a000-0000-7000-8000-%012x', ?1), 'now', ?2, ?3, ?4, 'human', 'text', 'hi', ?5)",
                params![k, P, intent, root, pos],
            )
        };
        let root = "0193a000-0000-7000-8000-000000000001";
        for (k, intent) in [(1, None), (2, Some(I)), (3, Some(other))] {
            put(k, intent, None, 1).unwrap();
        }
        for (k, intent) in [(4, None), (5, Some(I))] {
            // A thread's reply counts in its channel: its root's `pos` is taken.
            for r in [None, Some(root)] {
                let e = put(k, intent, r, 1).unwrap_err().to_string();
                assert!(e.contains("UNIQUE constraint failed: index 'message_pos'"), "{intent:?} {r:?}: {e}");
            }
        }
    }

    /// The next post's `pos` is one seek of the channel index, however long the channel.
    #[test]
    fn the_next_pos_is_one_seek() {
        let sql = "SELECT coalesce(max(pos), 0) + 1 FROM message INDEXED BY message_pos WHERE project_id = ?1 AND ifnull(intent_id, '') = ifnull(?2, '')";
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            let next: i64 = c.query_row(sql, params![P, I], |r| r.get(0)).unwrap();
            assert_eq!(next, n + 1);
            let project: i64 = c.query_row(sql, params![P, None::<&str>], |r| r.get(0)).unwrap();
            assert_eq!(project, 1, "the project's own channel is another");
            seen.push(steps(&c, sql, &[text(P), text(I)]));
        }
        assert!(seen[1] - seen[0] < 10, "steps at 60 and 60,000 messages: {seen:?}");
        let p = plan(&db(), sql);
        assert!(p.contains("SEARCH message USING COVERING INDEX message_pos (project_id=? AND <expr>=?)"), "{p}");
    }

    #[test]
    fn a_fully_read_place_counts_its_unread_without_visiting_its_history() {
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            c.execute("INSERT INTO chat_read VALUES (?1, ?2, '', 'then', 'now', ?3)", params![P, I, n]).unwrap();
            let args = [text(P), text(I), Value::Null];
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
                "INSERT INTO message(id, created_at, project_id, intent_id, thread_root, author, kind, text, recipient, pos)
                 VALUES (printf('0193a000-0000-7000-8000-%012x', ?1), 'now', ?2, ?3, ?4, 'system', 'text', 'hi', 'human', ?1)",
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
    fn task_threads_seek_replies_by_place_and_roots_by_id() {
        let c = db();
        let empty = plan(&c, &threads_sql());
        channel(&c, 6_000, false);
        // A root followed by nine replies in each thread.
        c.execute_batch(
            "UPDATE message SET thread_root = printf('0193a000-0000-7000-8000-%012x', pos - (pos - 1) % 10)
              WHERE (pos - 1) % 10 != 0;
             ANALYZE;",
        ).unwrap();
        let analyzed = plan(&c, &threads_sql());
        println!("SQLite {}\nempty:\n{empty}\nafter ANALYZE:\n{analyzed}", rusqlite::version());
        for p in [empty, analyzed] {
            assert!(p.contains("SEARCH m USING INDEX message_place (project_id=? AND intent_id=? AND thread_root=?)"), "{p}");
            assert!(p.contains("SEARCH m USING INDEX sqlite_autoindex_message_1 (id=?)"), "{p}");
            assert!(!p.contains("SCAN m"), "{p}");
        }
    }

    /// A search reads a project on the key, from its end, and a channel by the list of its ids: no
    /// text is sorted for either.
    #[test]
    fn a_search_reads_by_the_key_and_sorts_no_text() {
        let all = Sought { all: true, ..Sought::default() };
        let p = plan(&db(), &pass_sql(false, &all));
        assert_eq!(p, "SEARCH m USING INDEX sqlite_autoindex_message_1 (id<?)");
        let p = plan(&db(), &pass_sql(true, &all));
        assert_eq!(p.lines().collect::<Vec<_>>(), [
            "SEARCH m USING INDEX sqlite_autoindex_message_1 (id=?)",
            "LIST SUBQUERY 1",
            "SEARCH message USING INDEX message_pos (project_id=? AND <expr>=?)",
        ]);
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
                let got: Vec<i64> = c.prepare(&page_sql(false, forward)).unwrap().query_map(params_from_iter(args.clone()), |r| r.get("pos")).unwrap().map(Result::unwrap).collect();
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
            let got: Vec<i64> = c.prepare(&page_sql(true, true)).unwrap().query_map(params_from_iter(args.clone()), |r| r.get("pos")).unwrap().map(Result::unwrap).collect();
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
            c.execute("INSERT INTO chat_read VALUES (?1, ?2, '', 'then', 'now', ?3)", params![P, I, n - 5]).unwrap();
            let [prefix, whole] = cut_args(WHOLE);
            let args = [prefix, whole, text(P), text(I), Value::Null, int(0), int(50)];
            let rows: Vec<i64> = c.prepare(&unread_rows_sql()).unwrap().query_map(params_from_iter(args.clone()), |r| r.get("pos")).unwrap().map(Result::unwrap).collect();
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
        assert!(p.contains("SEARCH s USING COVERING INDEX message_shown (project_id=? AND intent_id=? AND thread_root=?)"), "{p}");
        assert!(p.contains("SEARCH u USING COVERING INDEX message_unread (project_id=? AND intent_id=? AND thread_root=? AND pos>?)"), "{p}");
        let mut seen = Vec::new();
        for n in [60, 60_000] {
            let c = db();
            channel(&c, n, true);
            let roots: Vec<MessageId> = (1..=50).map(|k| MessageId::parse(&format!("0193a000-0000-7000-8000-{k:012x}")).unwrap()).collect();
            seen.push(steps(&c, REPLIES, &[text(P), text(I), text(&json(&roots))]));
        }
        assert!(seen[1] - seen[0] < 20, "steps for 50 roots at 60 and 60,000 messages: {seen:?}");
    }

    /// The query plans of the reads on a seeded store, for a measurement's report (perf.md 3
    /// item 5): `A3A_DB=<data>/workriver.sqlite cargo test -p workriver --lib --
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

}
