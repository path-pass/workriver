//! The SQLite adapter of `delivery`: the only code of `delivery` that names the store, SQL,
//! a table or a column. Its share of the schema is [`part`]: `delivery`, `delivery_attempt`
//! and `counter`
//! (registered for either kind of stream: P's rows for the page machine's side, a machine's
//! for its own; data.md 6.2) and the local derived `delivery_seen` (data.md 6.3), all made by
//! schema version 1.
//!
//! One read joins chat's `message` (its `void_at`), in this same database: what the reaction
//! to take-backs has left to do is a fact of both (`withdrawn`).
//!
//! `counter` is the inputs' table (data.md 6.2: `ord` and `arrival`); its slice is not built,
//! so `delivery` registers it with its `arrival` rows until `inputs` owns it.

use workriver_chat::{Recipient, Reply, Source};
use workriver_store::rusqlite::{self, Connection, OptionalExtension, Row, params};
use workriver_store::{Inserts, Part, Places, Shown, Sqlite, Stream, Streams, Table, Unit, Version, View, fault};
use workriver_unit::{Fault, FaultKind, MachineId, Place, Side, Where};

use super::store::{Delivery, DeliveryChanged, Obj, Origin, Own, Port};
use super::table::{Kind, Reason, Sender, State};
use crate::ids::{AgentId, IntentId, MessageId, ProjectId, ThingId};

const DELIVERY: Table = Table {
    name: "delivery",
    columns: &[
        "thing_id", "owner", "created_at", "updated_at", "kind", "origin", "by", "recipient", "project_id", "intent_id", "agent_id", "generation", "turn", "request", "at_message", "order_no", "arrival_no", "state",
        "reason", "handed_to", "not_made", "reply", "taken_in", "closed_try",
    ],
    key: &["thing_id", "owner"],
    streams: Streams::Either,
    // A delivery is in its project and its intent. An agent's line spans the intents of its
    // project (its project's manager is addressed in each): a new delivery, or a change of
    // its state, agent or order, moves the place in the line, shown in another intent's
    // conversation and in the agent's own view, of the others; such a change names the project.
    places: Places::Shown(&Places::Columns(&["project_id", "intent_id"]), Shown { columns: &["state", "agent_id", "order_no", "arrival_no"], inserts: Inserts::All, keep: 1 }),
};

const ATTEMPT: Table = Table { name: "delivery_attempt", columns: &["thing_id", "owner", "created_at", "agent_id", "generation"], key: &["thing_id", "owner", "agent_id", "generation"], streams: Streams::Either, places: Places::Anywhere };

const COUNTER: Table = Table { name: "counter", columns: &["name", "owner", "next"], key: &["name", "owner"], streams: Streams::Either, places: Places::Anywhere };

/// `delivery`'s whole share of the store's schema: its synced tables at version 1 with the
/// step that makes them, and its derived table.
pub fn part() -> Part {
    Part { versions: vec![Version { tables: vec![DELIVERY, ATTEMPT, COUNTER], step: create }], derived: &["delivery_seen"], at_open: None, derive: None }
}

/// Creates the tables and indexes (the step of schema version 1).
fn create(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE delivery(
             thing_id TEXT NOT NULL, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
             kind TEXT NOT NULL, origin TEXT NOT NULL, by TEXT NOT NULL, recipient TEXT,
             project_id TEXT NOT NULL, intent_id TEXT, agent_id TEXT,
             generation INTEGER, turn INTEGER, request INTEGER, at_message TEXT,
             order_no INTEGER NOT NULL, arrival_no INTEGER NOT NULL,
             state TEXT NOT NULL, reason TEXT, handed_to INTEGER, not_made INTEGER NOT NULL DEFAULT 0, reply TEXT, taken_in INTEGER, closed_try INTEGER,
             PRIMARY KEY (thing_id, owner));
         CREATE INDEX delivery_waiting ON delivery(owner, agent_id, order_no, arrival_no) WHERE state = 'waiting';
         CREATE INDEX delivery_object ON delivery(owner, agent_id, kind, generation, turn, request, state, arrival_no);
         CREATE INDEX delivery_handed ON delivery(owner, agent_id, handed_to, state, arrival_no) WHERE handed_to IS NOT NULL;
         CREATE INDEX delivery_unclaimed ON delivery(owner, recipient, project_id, ifnull(intent_id, ''), arrival_no) WHERE state = 'unclaimed';
         CREATE INDEX delivery_turn ON delivery(owner, agent_id, handed_to, taken_in, arrival_no) WHERE taken_in IS NOT NULL;
         CREATE INDEX delivery_movable ON delivery(owner, arrival_no) WHERE kind = 'message' AND state IN ('waiting', 'unclaimed');
         CREATE INDEX delivery_in_progress ON delivery(owner, agent_id, handed_to) WHERE state IN ('handed', 'taken') AND kind <> 'close';
         CREATE INDEX delivery_open_close ON delivery(owner, agent_id, generation) WHERE kind = 'close' AND state IN ('waiting', 'handed');
         CREATE INDEX delivery_waiting_key ON delivery(owner, agent_id, ifnull(generation, -1)) WHERE state = 'waiting';
         CREATE INDEX delivery_user_close ON delivery(owner, project_id, closed_try) WHERE kind = 'close' AND by = 'human' AND state IN ('waiting', 'handed', 'effect');
         CREATE TABLE delivery_attempt(
             thing_id TEXT NOT NULL, owner TEXT NOT NULL, created_at TEXT NOT NULL, agent_id TEXT NOT NULL, generation INTEGER NOT NULL,
             PRIMARY KEY (thing_id, owner, agent_id, generation));
         CREATE TABLE counter(name TEXT NOT NULL, owner TEXT NOT NULL, next INTEGER NOT NULL, PRIMARY KEY (name, owner));
         CREATE TABLE delivery_seen(owner TEXT NOT NULL, source TEXT NOT NULL, mark INTEGER NOT NULL, PRIMARY KEY (owner, source));",
    )
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

const COLUMNS: &str = "thing_id, owner, kind, origin, by, recipient, project_id, intent_id, agent_id, generation, turn, request, at_message, order_no, arrival_no, state, reason, handed_to, not_made, reply, taken_in, closed_try";

/// The same columns of the row `d` (for a read that joins another table).
const D_COLUMNS: &str = "d.thing_id, d.owner, d.kind, d.origin, d.by, d.recipient, d.project_id, d.intent_id, d.agent_id, d.generation, d.turn, d.request, d.at_message, d.order_no, d.arrival_no, d.state, d.reason, d.handed_to, d.not_made, d.reply, d.taken_in, d.closed_try";

/// A list of states as SQL, from their codes (constants of this module, never input).
fn states_sql(states: &[State]) -> String {
    states.iter().map(|s| format!("'{}'", s.code())).collect::<Vec<_>>().join(", ")
}

/// One arm of what is owed (`owing`): the same agent's next key above a key, and the first
/// key of the next agent, each a seek in the arm's partial index ordered by (agent, key).
struct Arm {
    same: &'static str,
    later: &'static str,
}

/// The arms of `owing`: what is in progress handed to a generation (a close's is the close
/// arm's, and the in-progress index holds no close, so a seek of this arm never passes over
/// closes), a close open for a generation, and what waits (an answer's or a stop's
/// generation, a message's none, as -1).
const OWING: [Arm; 3] = [
    Arm {
        same: "SELECT agent_id, handed_to FROM delivery INDEXED BY delivery_in_progress
                WHERE owner = ?1 AND state IN ('handed', 'taken') AND agent_id = ?2 AND handed_to > ?3 AND kind <> 'close'
                ORDER BY handed_to LIMIT 1",
        later: "SELECT agent_id, handed_to FROM delivery INDEXED BY delivery_in_progress
                 WHERE owner = ?1 AND state IN ('handed', 'taken') AND agent_id > ?2 AND handed_to IS NOT NULL AND kind <> 'close'
                 ORDER BY agent_id, handed_to LIMIT 1",
    },
    Arm {
        same: "SELECT agent_id, generation FROM delivery INDEXED BY delivery_open_close
                WHERE owner = ?1 AND kind = 'close' AND state IN ('waiting', 'handed') AND agent_id = ?2 AND generation > ?3
                ORDER BY generation LIMIT 1",
        later: "SELECT agent_id, generation FROM delivery INDEXED BY delivery_open_close
                 WHERE owner = ?1 AND kind = 'close' AND state IN ('waiting', 'handed') AND agent_id > ?2 AND generation IS NOT NULL
                 ORDER BY agent_id, generation LIMIT 1",
    },
    Arm {
        same: "SELECT agent_id, ifnull(generation, -1) FROM delivery INDEXED BY delivery_waiting_key
                WHERE owner = ?1 AND state = 'waiting' AND agent_id = ?2 AND ifnull(generation, -1) > ?3
                ORDER BY ifnull(generation, -1) LIMIT 1",
        later: "SELECT agent_id, ifnull(generation, -1) FROM delivery INDEXED BY delivery_waiting_key
                 WHERE owner = ?1 AND state = 'waiting' AND agent_id > ?2
                 ORDER BY agent_id, ifnull(generation, -1) LIMIT 1",
    },
];

/// `arm`'s first key above `after`: the same agent's, else the next agent's.
fn next_key(conn: &Connection, arm: &Arm, owner: &str, after: &(String, i64)) -> Result<Option<(String, i64)>, Fault> {
    let one = |sql: &str, g: Option<i64>| -> Result<Option<(String, i64)>, Fault> {
        let mut st = conn.prepare_cached(sql).map_err(fault)?;
        let r = match g {
            Some(g) => st.query_row(params![owner, after.0, g], |r| Ok((r.get(0)?, r.get(1)?))),
            None => st.query_row(params![owner, after.0], |r| Ok((r.get(0)?, r.get(1)?))),
        };
        r.optional().map_err(fault)
    };
    match one(arm.same, Some(after.1))? {
        Some(k) => Ok(Some(k)),
        None => one(arm.later, None),
    }
}

fn owner(side: &Side) -> String {
    match side {
        Side::Project => Stream::PROJECT.owner().to_string(),
        Side::Machine(id) => Stream::machine(id).owner().to_string(),
    }
}

fn broken(what: &str) -> Fault {
    Fault::new(FaultKind::Broken, format!("a delivery row with {what} that delivery does not write"))
}

fn side_of(owner: &str) -> Result<Side, Fault> {
    if owner == Stream::PROJECT.owner() {
        return Ok(Side::Project);
    }
    MachineId::parse(owner).map(Side::Machine).map_err(|_| broken("an owner that is no side"))
}

fn parsed<T, E>(s: &str, parse: impl Fn(&str) -> Result<T, E>, what: &str) -> Result<T, Fault> {
    parse(s).map_err(|_| broken(what))
}

const REPLIES: [(Reply, &str); 3] = [(Reply::Answered, "answered"), (Reply::NotAnswered, "not_answered"), (Reply::Ended, "ended")];

fn reply_code(r: Reply) -> &'static str {
    REPLIES.iter().find(|(x, _)| *x == r).map(|(_, c)| *c).unwrap_or("")
}

/// A row's values before their codes are checked, in [`COLUMNS`]' order.
struct Raw {
    thing: String,
    owner: String,
    kind: String,
    origin: String,
    by: String,
    recipient: Option<String>,
    project: String,
    intent: Option<String>,
    agent: Option<String>,
    generation: Option<u32>,
    turn: Option<u32>,
    request: Option<i64>,
    at: Option<String>,
    order_no: u32,
    arrival_no: i64,
    state: String,
    reason: Option<String>,
    handed_to: Option<u32>,
    not_made: u32,
    reply: Option<String>,
    taken_in: Option<u32>,
    closed_try: Option<i64>,
}

fn raw(r: &Row<'_>) -> rusqlite::Result<Raw> {
    Ok(Raw {
        thing: r.get(0)?,
        owner: r.get(1)?,
        kind: r.get(2)?,
        origin: r.get(3)?,
        by: r.get(4)?,
        recipient: r.get(5)?,
        project: r.get(6)?,
        intent: r.get(7)?,
        agent: r.get(8)?,
        generation: r.get(9)?,
        turn: r.get(10)?,
        request: r.get(11)?,
        at: r.get(12)?,
        order_no: r.get(13)?,
        arrival_no: r.get(14)?,
        state: r.get(15)?,
        reason: r.get(16)?,
        handed_to: r.get(17)?,
        not_made: r.get(18)?,
        reply: r.get(19)?,
        taken_in: r.get(20)?,
        closed_try: r.get(21)?,
    })
}

fn delivery(r: Raw) -> Result<Delivery, Fault> {
    Ok(Delivery {
        kind: Kind::from_code(&r.kind).ok_or_else(|| broken("a kind"))?,
        thing: parsed(&r.thing, ThingId::parse, "a thing id")?,
        side: side_of(&r.owner)?,
        origin: match r.origin.as_str() {
            "row" => Origin::Row,
            "local" => Origin::Local,
            _ => return Err(broken("an origin")),
        },
        by: Sender::from_code(&r.by).ok_or_else(|| broken("a sender"))?,
        recipient: r.recipient.as_deref().map(|c| Recipient::from_code(c).ok_or_else(|| broken("a recipient"))).transpose()?,
        project: parsed(&r.project, ProjectId::parse, "a project id")?,
        intent: r.intent.as_deref().map(|i| parsed(i, IntentId::parse, "an intent id")).transpose()?,
        agent: r.agent.as_deref().map(|a| parsed(a, AgentId::parse, "an agent id")).transpose()?,
        generation: r.generation,
        turn: r.turn,
        // SQLite's integer holds the sidecar's u64 bit for bit.
        request: r.request.map(|q| q as u64),
        at: r.at.as_deref().map(|m| parsed(m, MessageId::parse, "a message id")).transpose()?,
        order_no: r.order_no,
        arrival_no: r.arrival_no,
        state: State::from_code(&r.state).ok_or_else(|| broken("a state"))?,
        reason: r.reason.as_deref().map(|c| Reason::from_code(c).ok_or_else(|| broken("a reason"))).transpose()?,
        handed_to: r.handed_to,
        not_made: r.not_made,
        reply: r.reply.as_deref().map(|c| REPLIES.iter().find(|(_, x)| *x == c).map(|(r, _)| *r).ok_or_else(|| broken("a reply"))).transpose()?,
        taken_in: r.taken_in,
        closed_try: r.closed_try,
    })
}

fn rows(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Delivery>, Fault> {
    let mut st = conn.prepare_cached(sql).map_err(fault)?;
    let raws = st.query_map(args, raw).map_err(fault)?.collect::<rusqlite::Result<Vec<_>>>().map_err(fault)?;
    raws.into_iter().map(delivery).collect()
}

fn source_code(s: Source) -> &'static str {
    match s {
        Source::Project => "message:project",
        Source::Machine => "message:machine",
    }
}

impl Port for Sqlite {
    fn put(&self, _: Own, unit: &mut Unit<'_>, d: &Delivery) -> Result<(), Fault> {
        if *unit.side() != d.side {
            return Err(Fault::new(FaultKind::Refused, "a delivery row is written by the side that keeps it"));
        }
        let me = unit.owner().to_string();
        unit.conn()
            .prepare_cached(&format!(
                "INSERT INTO delivery(thing_id, owner, created_at, updated_at, kind, origin, by, recipient, project_id, intent_id, agent_id,
                                      generation, turn, request, at_message, order_no, arrival_no, state, reason, handed_to, not_made, reply, taken_in, closed_try)
                 VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22)"
            ))
            .and_then(|mut st| {
                st.execute(params![
                    d.thing.as_str(),
                    me,
                    d.kind.code(),
                    if d.origin == Origin::Row { "row" } else { "local" },
                    d.by.code(),
                    d.recipient.as_ref().map(Recipient::code),
                    d.project.as_str(),
                    d.intent.as_ref().map(|i| i.as_str()),
                    d.agent.as_ref().map(|a| a.as_str()),
                    d.generation,
                    d.turn,
                    d.request.map(|q| q as i64),
                    d.at.as_ref().map(|m| m.as_str()),
                    d.order_no,
                    d.arrival_no,
                    d.state.code(),
                    d.reason.map(Reason::code),
                    d.handed_to,
                    d.not_made,
                    d.reply.map(reply_code),
                    d.taken_in,
                    d.closed_try,
                ])
            })
            .map_err(fault)?;
        Ok(())
    }

    fn update(&self, _: Own, unit: &mut Unit<'_>, d: &Delivery) -> Result<(), Fault> {
        if *unit.side() != d.side {
            return Err(Fault::new(FaultKind::Refused, "a delivery row is changed by the side that keeps it"));
        }
        let me = unit.owner().to_string();
        let n = unit
            .conn()
            .prepare_cached(&format!(
                "UPDATE delivery SET state = ?3, reason = ?4, agent_id = ?5, taken_in = ?6, handed_to = ?7, not_made = ?8, reply = ?9,
                                     updated_at = CASE WHEN state = ?3 THEN updated_at ELSE {NOW} END
                  WHERE thing_id = ?1 AND owner = ?2"
            ))
            .and_then(|mut st| {
                st.execute(params![
                    d.thing.as_str(),
                    me,
                    d.state.code(),
                    d.reason.map(Reason::code),
                    d.agent.as_ref().map(|a| a.as_str()),
                    d.taken_in,
                    d.handed_to,
                    d.not_made,
                    d.reply.map(reply_code),
                ])
            })
            .map_err(fault)?;
        if n != 1 {
            return Err(Fault::new(FaultKind::Broken, format!("an update of the delivery of {} changed {n} rows", d.thing)));
        }
        Ok(())
    }

    fn get(&self, _: Own, view: &View<'_>, side: &Side, thing: &ThingId) -> Result<Option<Delivery>, Fault> {
        Ok(rows(view.conn(), &format!("SELECT {COLUMNS} FROM delivery WHERE thing_id = ?1 AND owner = ?2"), params![thing.as_str(), owner(side)])?.pop())
    }

    fn attempt(&self, _: Own, unit: &mut Unit<'_>, thing: &ThingId, agent: &AgentId, generation: u32) -> Result<(), Fault> {
        let me = unit.owner().to_string();
        unit.conn()
            .prepare_cached(&format!("INSERT OR IGNORE INTO delivery_attempt(thing_id, owner, created_at, agent_id, generation) VALUES (?1, ?2, {NOW}, ?3, ?4)"))
            .and_then(|mut st| st.execute(params![thing.as_str(), me, agent.as_str(), generation]))
            .map_err(fault)?;
        Ok(())
    }

    fn attempted(&self, _: Own, view: &View<'_>, side: &Side, thing: &ThingId, agent: &AgentId, generation: u32) -> Result<bool, Fault> {
        view.conn()
            .prepare_cached("SELECT 1 FROM delivery_attempt WHERE thing_id = ?1 AND owner = ?2 AND agent_id = ?3 AND generation >= ?4 LIMIT 1")
            .and_then(|mut st| st.exists(params![thing.as_str(), owner(side), agent.as_str(), generation]))
            .map_err(fault)
    }

    fn next_arrival(&self, _: Own, unit: &mut Unit<'_>) -> Result<i64, Fault> {
        let me = unit.owner().to_string();
        unit.conn()
            .prepare_cached("INSERT INTO counter(name, owner, next) VALUES ('arrival', ?1, 2) ON CONFLICT(name, owner) DO UPDATE SET next = next + 1 RETURNING next - 1")
            .and_then(|mut st| st.query_row([me], |r| r.get(0)))
            .map_err(fault)
    }

    fn waiting(&self, _: Own, view: &View<'_>, side: &Side, agent: &AgentId, after: Option<(u32, i64)>, limit: u32) -> Result<Vec<Delivery>, Fault> {
        let (o, a) = after.map_or((-1, i64::MIN), |(o, a)| (i64::from(o), a));
        rows(
            view.conn(),
            &format!(
                "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_waiting
                  WHERE owner = ?1 AND agent_id = ?2 AND state = 'waiting' AND (order_no, arrival_no) > (?3, ?4)
                  ORDER BY order_no, arrival_no LIMIT ?5"
            ),
            params![owner(side), agent.as_str(), o, a, limit],
        )
    }

    fn of_object(&self, _: Own, view: &View<'_>, side: &Side, o: &Obj, states: &[State], after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault> {
        rows(
            view.conn(),
            &format!(
                "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_object
                  WHERE owner = ?1 AND agent_id = ?2 AND kind = ?3 AND generation IS ?4 AND turn IS ?5 AND request IS ?6
                    AND state IN ({}) AND arrival_no > ?7
                  ORDER BY arrival_no LIMIT ?8",
                states_sql(states)
            ),
            params![owner(side), o.agent.as_str(), o.kind.code(), o.generation, o.turn, o.request.map(|q| q as i64), after.unwrap_or(i64::MIN), limit],
        )
    }

    fn handed_to(&self, _: Own, view: &View<'_>, side: &Side, agent: &AgentId, generation: u32, states: &[State], after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault> {
        rows(
            view.conn(),
            &format!(
                "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_handed
                  WHERE owner = ?1 AND agent_id = ?2 AND handed_to = ?3 AND state IN ({}) AND arrival_no > ?4
                  ORDER BY arrival_no LIMIT ?5",
                states_sql(states)
            ),
            params![owner(side), agent.as_str(), generation, after.unwrap_or(i64::MIN), limit],
        )
    }

    fn unclaimed(&self, _: Own, view: &View<'_>, side: &Side, role: &Recipient, project: &ProjectId, intent: Option<&IntentId>, after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault> {
        rows(
            view.conn(),
            &format!(
                "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_unclaimed
                  WHERE owner = ?1 AND recipient = ?2 AND project_id = ?3 AND ifnull(intent_id, '') = ?4 AND state = 'unclaimed' AND arrival_no > ?5
                  ORDER BY arrival_no LIMIT ?6"
            ),
            params![owner(side), role.code(), project.as_str(), intent.map_or("", |i| i.as_str()), after.unwrap_or(i64::MIN), limit],
        )
    }

    fn turn_messages(&self, _: Own, view: &View<'_>, side: &Side, agent: &AgentId, generation: u32, turn: u32, after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault> {
        rows(
            view.conn(),
            &format!(
                "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_turn
                  WHERE owner = ?1 AND agent_id = ?2 AND handed_to = ?3 AND taken_in = ?4 AND taken_in IS NOT NULL AND arrival_no > ?5
                  ORDER BY arrival_no LIMIT ?6"
            ),
            params![owner(side), agent.as_str(), generation, turn, after.unwrap_or(i64::MIN), limit],
        )
    }

    fn owing(&self, _: Own, view: &View<'_>, side: &Side, after: Option<(&AgentId, Option<u32>)>, limit: u32) -> Result<Vec<(AgentId, Option<u32>)>, Fault> {
        let owner = owner(side);
        let start: (String, i64) = after.map_or((String::new(), -2), |(a, g)| (a.to_string(), g.map_or(-1, i64::from)));
        // Each arm's next key after the cursor, by seeks in its own index; only the arm whose
        // key was taken is read again. The cost of a page is its keys', not the rows'.
        let mut next: Vec<Option<(String, i64)>> = OWING.iter().map(|arm| next_key(view.conn(), arm, &owner, &start)).collect::<Result<_, _>>()?;
        let mut pairs = Vec::new();
        while pairs.len() < limit as usize {
            let Some(key) = next.iter().flatten().min().cloned() else { break };
            for (arm, n) in OWING.iter().zip(next.iter_mut()) {
                if n.as_ref() == Some(&key) {
                    *n = next_key(view.conn(), arm, &owner, &key)?;
                }
            }
            pairs.push(key);
        }
        pairs
            .into_iter()
            .map(|(a, g)| Ok((parsed(&a, AgentId::parse, "an agent id")?, if g == -1 { None } else { Some(u32::try_from(g).map_err(|_| broken("a generation"))?) })))
            .collect()
    }

    fn waits(&self, _: Own, view: &View<'_>, side: &Side, agent: &AgentId, generation: Option<u32>) -> Result<bool, Fault> {
        let sql = match generation {
            Some(_) => "SELECT EXISTS(SELECT 1 FROM delivery INDEXED BY delivery_waiting WHERE owner = ?1 AND agent_id = ?2 AND state = 'waiting' AND kind IN ('answer', 'stop') AND generation = ?3)",
            None => "SELECT EXISTS(SELECT 1 FROM delivery INDEXED BY delivery_waiting WHERE owner = ?1 AND agent_id = ?2 AND state = 'waiting' AND ?3 IS NULL)",
        };
        view.conn().prepare_cached(sql).and_then(|mut st| st.query_row(params![owner(side), agent.as_str(), generation], |r| r.get(0))).map_err(fault)
    }

    fn governing_close(&self, _: Own, view: &View<'_>, side: &Side, agent: &AgentId, generation: u32) -> Result<Option<Delivery>, Fault> {
        Ok(rows(
            view.conn(),
            &format!(
                "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_object
                  WHERE owner = ?1 AND agent_id = ?2 AND kind = 'close' AND generation = ?3 AND state IN ('waiting', 'handed', 'effect')
                  ORDER BY by <> 'human', arrival_no LIMIT 1"
            ),
            params![owner(side), agent.as_str(), generation],
        )?
        .pop())
    }

    fn user_closed(&self, _: Own, view: &View<'_>, side: &Side, project: &ProjectId, start_try: i64) -> Result<bool, Fault> {
        view.conn()
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM delivery INDEXED BY delivery_user_close
                  WHERE owner = ?1 AND project_id = ?2 AND closed_try >= ?3 AND kind = 'close' AND by = 'human' AND state IN ('waiting', 'handed', 'effect'))",
            )
            .and_then(|mut st| st.query_row(params![owner(side), project.as_str(), start_try], |r| r.get(0)))
            .map_err(fault)
    }

    fn roles_unclaimed(&self, _: Own, view: &View<'_>, side: &Side, after: Option<&(Recipient, ProjectId, Option<IntentId>)>, limit: u32) -> Result<Vec<(Recipient, ProjectId, Option<IntentId>)>, Fault> {
        // Two seeks on the index's own columns (code.md 4.6): the rest of the channel's
        // (role, project), by the intent as `ifnull(intent_id, '')`; then the (role, project)
        // pairs after it. SQLite's row-value range on the index reaches no expression column,
        // so one seek over all three would scan the project's keys before the cursor.
        let read = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> Result<Vec<(Option<String>, String, String)>, Fault> {
            let mut st = view.conn().prepare_cached(sql).map_err(fault)?;
            st.query_map(p, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(fault)?.collect::<rusqlite::Result<Vec<_>>>().map_err(fault)
        };
        let me = owner(side);
        let mut rows = Vec::new();
        let (r, p) = match after {
            Some((r, p, i)) => {
                let (r, p, i) = (r.code().to_string(), p.to_string(), i.as_ref().map_or(String::new(), |i| i.to_string()));
                rows = read(
                    "SELECT DISTINCT recipient, project_id, ifnull(intent_id, '') FROM delivery INDEXED BY delivery_unclaimed
                      WHERE owner = ?1 AND state = 'unclaimed' AND recipient = ?2 AND project_id = ?3 AND ifnull(intent_id, '') > ?4
                      ORDER BY ifnull(intent_id, '') LIMIT ?5",
                    params![me, r, p, i, limit],
                )?;
                (r, p)
            }
            None => (String::new(), String::new()),
        };
        let left = limit.saturating_sub(rows.len() as u32);
        if left > 0 {
            rows.extend(read(
                "SELECT DISTINCT recipient, project_id, ifnull(intent_id, '') FROM delivery INDEXED BY delivery_unclaimed
                  WHERE owner = ?1 AND state = 'unclaimed' AND (recipient, project_id) > (?2, ?3)
                  ORDER BY recipient, project_id, ifnull(intent_id, '') LIMIT ?4",
                params![me, r, p, left],
            )?);
        }
        rows.into_iter()
            .map(|(r, p, i)| {
                Ok((
                    r.as_deref().and_then(Recipient::from_code).ok_or_else(|| broken("a recipient"))?,
                    parsed(&p, ProjectId::parse, "a project id")?,
                    if i.is_empty() { None } else { Some(parsed(&i, IntentId::parse, "an intent id")?) },
                ))
            })
            .collect()
    }

    fn withdrawn(&self, _: Own, view: &View<'_>, side: &Side, after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault> {
        rows(
            view.conn(),
            &format!(
                "SELECT {D_COLUMNS} FROM delivery d INDEXED BY delivery_movable JOIN message m ON m.id = d.thing_id
                  WHERE d.owner = ?1 AND d.kind = 'message' AND d.state IN ('waiting', 'unclaimed') AND m.void_at IS NOT NULL AND d.arrival_no > ?2
                  ORDER BY d.arrival_no LIMIT ?3"
            ),
            params![owner(side), after.unwrap_or(i64::MIN), limit],
        )
    }

    fn seen(&self, _: Own, view: &View<'_>, side: &Side, source: Source) -> Result<Option<i64>, Fault> {
        view.conn()
            .prepare_cached("SELECT mark FROM delivery_seen WHERE owner = ?1 AND source = ?2")
            .and_then(|mut st| st.query_row(params![owner(side), source_code(source)], |r| r.get(0)).optional())
            .map_err(fault)
    }

    fn put_seen(&self, _: Own, unit: &mut Unit<'_>, source: Source, mark: i64) -> Result<(), Fault> {
        let me = unit.owner().to_string();
        unit.conn()
            .prepare_cached("INSERT INTO delivery_seen(owner, source, mark) VALUES (?1, ?2, ?3) ON CONFLICT(owner, source) DO UPDATE SET mark = max(mark, excluded.mark)")
            .and_then(|mut st| st.execute(params![me, source_code(source), mark]))
            .map_err(fault)?;
        Ok(())
    }

    fn unit_side(&self, _: Own, unit: &Unit<'_>) -> Side {
        unit.side().clone()
    }

    fn watch(&self, _: Own, f: Box<dyn Fn(DeliveryChanged) + Send + Sync>) {
        self.on_commit(move |tables| {
            // A delivery is in its project and its intent (none for one in the project's
            // channel, or for a change shown in the whole project's line); its attempts and
            // the counters are no part of the notice.
            let mut places = Where::default();
            let mut any = false;
            for t in tables.iter().filter(|t| t.table.eq_ignore_ascii_case("delivery")) {
                any = true;
                places.join(t.rows.places(|v| {
                    let intent = match v.get(1) {
                        Some(i) => Some(IntentId::parse(i.as_deref()?).ok()?),
                        None => None,
                    };
                    Some(Place::intent(ProjectId::parse(v[0].as_deref()?).ok()?, intent))
                }));
            }
            if any {
                f(DeliveryChanged { deliveries: true, places });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(sql: &str) -> String {
        let c = Connection::open_in_memory().unwrap();
        create(&c).unwrap();
        let mut st = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let unbound = vec![rusqlite::types::Value::Null; st.parameter_count()];
        let rows: Vec<String> = st.query_map(rusqlite::params_from_iter(unbound), |r| r.get::<_, String>(3)).unwrap().map(Result::unwrap).collect();
        rows.join("\n")
    }

    #[test]
    fn the_reads_search_their_indexes_in_order() {
        let next = format!("SELECT {COLUMNS} FROM delivery INDEXED BY delivery_waiting WHERE owner = ?1 AND agent_id = ?2 AND state = 'waiting' AND (order_no, arrival_no) > (?3, ?4) ORDER BY order_no, arrival_no LIMIT ?5");
        let p = plan(&next);
        assert!(p.contains("SEARCH delivery USING INDEX delivery_waiting"), "{p}");
        assert!(!p.contains("TEMP B-TREE"), "{p}");
        let o = format!(
            "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_object WHERE owner = ?1 AND agent_id = ?2 AND kind = ?3 AND generation IS ?4 AND turn IS ?5 AND request IS ?6 AND state IN ('handed', 'taken') AND arrival_no > ?7 ORDER BY arrival_no LIMIT ?8"
        );
        let p = plan(&o);
        assert!(p.contains("SEARCH delivery USING INDEX delivery_object (owner=? AND agent_id=? AND kind=? AND generation=? AND turn=? AND request=? AND state=?"), "{p}");
        let h = format!("SELECT {COLUMNS} FROM delivery INDEXED BY delivery_handed WHERE owner = ?1 AND agent_id = ?2 AND handed_to = ?3 AND state IN ('handed', 'taken') AND arrival_no > ?4 ORDER BY arrival_no LIMIT ?5");
        let p = plan(&h);
        assert!(p.contains("SEARCH delivery USING INDEX delivery_handed (owner=? AND agent_id=? AND handed_to=? AND state=?"), "{p}");
        let p = plan("SELECT 1 FROM delivery_attempt WHERE thing_id = ?1 AND owner = ?2 AND agent_id = ?3 AND generation >= ?4 LIMIT 1");
        assert!(p.contains("SEARCH delivery_attempt USING COVERING INDEX sqlite_autoindex_delivery_attempt_1 (thing_id=? AND owner=? AND agent_id=? AND generation>?)"), "{p}");
    }
}
