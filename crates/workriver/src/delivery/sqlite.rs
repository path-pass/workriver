//! The SQLite adapter of `delivery`: the only code of `delivery` that names the store, SQL,
//! a table or a column. Its share of the schema is [`part`]: `delivery` and `counter`
//! (data.md 6.2), both made by schema version 1.
//!
//! One read joins chat's `message` (its `void_at`), in this same database: what the reaction
//! to take-backs has left to do is a fact of both (`withdrawn`).
//!
//! `counter` is the inputs' table (data.md 6.2: `ord` and `delivery`); its slice is not built,
//! so `delivery` registers it with its `delivery` rows until `inputs` owns it.

use workriver_chat::Recipient;
use workriver_store::rusqlite::{self, Connection, OptionalExtension, Row, params};
use workriver_store::{Part, Raised, Sqlite, Table, Unit, Version, View, fault};
use workriver_unit::{Fault, FaultKind};

use super::store::{Delivery, Obj, Origin, Own, Port};
use super::table::{Kind, Reason, Sender, State};
use crate::ids::{AgentId, IntentId, MessageId, ProjectId, ThingId};

const DELIVERY: Table = Table {
    name: "delivery",
    columns: &[
        "thing_id", "created_at", "updated_at", "kind", "origin", "by", "recipient", "project_id", "intent_id", "agent_id", "generation", "turn", "request", "at_message", "order_no", "no", "state",
        "reason", "closed_try",
    ],
    key: &["thing_id"],
};

const COUNTER: Table = Table { name: "counter", columns: &["name", "next"], key: &["name"] };

/// `delivery`'s registered tables: what its notice is of.
const TABLES: &[Table] = &[DELIVERY, COUNTER];

/// The kind a unit raises for an agent whose sidecar is told after the commit.
const TELL: &str = "delivery";

/// `delivery`'s whole share of the store's schema: its tables at version 1 with the step
/// that makes them.
pub fn part() -> Part {
    Part { versions: vec![Version { tables: TABLES.to_vec(), step: create }], at_open: None }
}

/// Creates the tables and indexes (the step of schema version 1).
fn create(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE delivery(
             thing_id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
             kind TEXT NOT NULL, origin TEXT NOT NULL, by TEXT NOT NULL, recipient TEXT,
             project_id TEXT NOT NULL, intent_id TEXT, agent_id TEXT,
             generation INTEGER, turn INTEGER, request INTEGER, at_message TEXT,
             order_no INTEGER NOT NULL, no INTEGER NOT NULL,
             state TEXT NOT NULL, reason TEXT, closed_try INTEGER);
         CREATE INDEX delivery_waiting ON delivery(agent_id, order_no, no) WHERE state = 'waiting';
         CREATE INDEX delivery_object ON delivery(agent_id, kind, generation, turn, request, state, no);
         CREATE INDEX delivery_handed ON delivery(agent_id, no) WHERE state = 'handed';
         CREATE INDEX delivery_unclaimed ON delivery(recipient, project_id, ifnull(intent_id, ''), no) WHERE state = 'unclaimed';
         CREATE INDEX delivery_movable ON delivery(no) WHERE kind = 'message' AND state IN ('waiting', 'unclaimed');
         CREATE INDEX delivery_open ON delivery(agent_id, ifnull(generation, -1)) WHERE state IN ('waiting', 'handed');
         CREATE INDEX delivery_user_close ON delivery(project_id, closed_try) WHERE kind = 'close' AND by = 'human' AND state IN ('waiting', 'handed', 'effect');
         CREATE TABLE counter(name TEXT NOT NULL PRIMARY KEY, next INTEGER NOT NULL);",
    )
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

const COLUMNS: &str = "thing_id, kind, origin, by, recipient, project_id, intent_id, agent_id, generation, turn, request, at_message, order_no, no, state, reason, closed_try";

/// The same columns of the row `d` (for a read that joins another table).
const D_COLUMNS: &str = "d.thing_id, d.kind, d.origin, d.by, d.recipient, d.project_id, d.intent_id, d.agent_id, d.generation, d.turn, d.request, d.at_message, d.order_no, d.no, d.state, d.reason, d.closed_try";

/// A list of states as SQL, from their codes (constants of this module, never input).
fn states_sql(states: &[State]) -> String {
    states.iter().map(|s| format!("'{}'", s.code())).collect::<Vec<_>>().join(", ")
}

/// What is owed (`owing`): the same agent's next key above a key, and the first key of the
/// next agent, each a seek in `delivery_open` ordered by (agent, key): a delivery that waits
/// or is handed, by its generation (a message's none, as -1).
struct Arm {
    same: &'static str,
    later: &'static str,
}

const OWING: Arm = Arm {
    same: "SELECT agent_id, ifnull(generation, -1) FROM delivery INDEXED BY delivery_open
            WHERE state IN ('waiting', 'handed') AND agent_id = ?1 AND ifnull(generation, -1) > ?2
            ORDER BY ifnull(generation, -1) LIMIT 1",
    later: "SELECT agent_id, ifnull(generation, -1) FROM delivery INDEXED BY delivery_open
             WHERE state IN ('waiting', 'handed') AND agent_id > ?1
             ORDER BY agent_id, ifnull(generation, -1) LIMIT 1",
};

/// `arm`'s first key above `after`: the same agent's, else the next agent's.
fn next_key(conn: &Connection, arm: &Arm, after: &(String, i64)) -> Result<Option<(String, i64)>, Fault> {
    let one = |sql: &str, g: Option<i64>| -> Result<Option<(String, i64)>, Fault> {
        let mut st = conn.prepare_cached(sql).map_err(fault)?;
        let r = match g {
            Some(g) => st.query_row(params![after.0, g], |r| Ok((r.get(0)?, r.get(1)?))),
            None => st.query_row(params![after.0], |r| Ok((r.get(0)?, r.get(1)?))),
        };
        r.optional().map_err(fault)
    };
    match one(arm.same, Some(after.1))? {
        Some(k) => Ok(Some(k)),
        None => one(arm.later, None),
    }
}

fn broken(what: &str) -> Fault {
    Fault::new(FaultKind::Broken, format!("a delivery row with {what} that delivery does not write"))
}

fn parsed<T, E>(s: &str, parse: impl Fn(&str) -> Result<T, E>, what: &str) -> Result<T, Fault> {
    parse(s).map_err(|_| broken(what))
}

/// A row's values before their codes are checked, in [`COLUMNS`]' order.
struct Raw {
    thing: String,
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
    no: i64,
    state: String,
    reason: Option<String>,
    closed_try: Option<i64>,
}

fn raw(r: &Row<'_>) -> rusqlite::Result<Raw> {
    Ok(Raw {
        thing: r.get(0)?,
        kind: r.get(1)?,
        origin: r.get(2)?,
        by: r.get(3)?,
        recipient: r.get(4)?,
        project: r.get(5)?,
        intent: r.get(6)?,
        agent: r.get(7)?,
        generation: r.get(8)?,
        turn: r.get(9)?,
        request: r.get(10)?,
        at: r.get(11)?,
        order_no: r.get(12)?,
        no: r.get(13)?,
        state: r.get(14)?,
        reason: r.get(15)?,
        closed_try: r.get(16)?,
    })
}

fn delivery(r: Raw) -> Result<Delivery, Fault> {
    Ok(Delivery {
        kind: Kind::from_code(&r.kind).ok_or_else(|| broken("a kind"))?,
        thing: parsed(&r.thing, ThingId::parse, "a thing id")?,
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
        no: r.no,
        state: State::from_code(&r.state).ok_or_else(|| broken("a state"))?,
        reason: r.reason.as_deref().map(|c| Reason::from_code(c).ok_or_else(|| broken("a reason"))).transpose()?,
        closed_try: r.closed_try,
    })
}

fn rows(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Delivery>, Fault> {
    let mut st = conn.prepare_cached(sql).map_err(fault)?;
    let raws = st.query_map(args, raw).map_err(fault)?.collect::<rusqlite::Result<Vec<_>>>().map_err(fault)?;
    raws.into_iter().map(delivery).collect()
}

impl Port for Sqlite {
    fn put(&self, _: Own, unit: &mut Unit<'_>, d: &Delivery) -> Result<(), Fault> {
        unit.conn()
            .prepare_cached(&format!(
                "INSERT INTO delivery(thing_id, created_at, updated_at, kind, origin, by, recipient, project_id, intent_id, agent_id,
                                      generation, turn, request, at_message, order_no, no, state, reason, closed_try)
                 VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)"
            ))
            .and_then(|mut st| {
                st.execute(params![
                    d.thing.as_str(),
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
                    d.no,
                    d.state.code(),
                    d.reason.map(Reason::code),
                    d.closed_try,
                ])
            })
            .map_err(fault)?;
        Ok(())
    }

    fn update(&self, _: Own, unit: &mut Unit<'_>, d: &Delivery) -> Result<(), Fault> {
        let n = unit
            .conn()
            .prepare_cached(&format!(
                "UPDATE delivery SET state = ?2, reason = ?3, agent_id = ?4, turn = ?5,
                                     updated_at = CASE WHEN state = ?2 THEN updated_at ELSE {NOW} END
                  WHERE thing_id = ?1"
            ))
            .and_then(|mut st| {
                st.execute(params![
                    d.thing.as_str(),
                    d.state.code(),
                    d.reason.map(Reason::code),
                    d.agent.as_ref().map(|a| a.as_str()),
                    d.turn,
                ])
            })
            .map_err(fault)?;
        if n != 1 {
            return Err(Fault::new(FaultKind::Broken, format!("an update of the delivery of {} changed {n} rows", d.thing)));
        }
        Ok(())
    }

    fn get(&self, _: Own, view: &View<'_>, thing: &ThingId) -> Result<Option<Delivery>, Fault> {
        Ok(rows(view.conn(), &format!("SELECT {COLUMNS} FROM delivery WHERE thing_id = ?1"), params![thing.as_str()])?.pop())
    }

    fn next_no(&self, _: Own, unit: &mut Unit<'_>) -> Result<i64, Fault> {
        unit.conn()
            .prepare_cached("INSERT INTO counter(name, next) VALUES ('delivery', 2) ON CONFLICT(name) DO UPDATE SET next = next + 1 RETURNING next - 1")
            .and_then(|mut st| st.query_row([], |r| r.get(0)))
            .map_err(fault)
    }

    fn waiting(&self, _: Own, view: &View<'_>, agent: &AgentId, after: Option<(u32, i64)>, limit: u32) -> Result<Vec<Delivery>, Fault> {
        let (o, a) = after.map_or((-1, i64::MIN), |(o, a)| (i64::from(o), a));
        rows(
            view.conn(),
            &format!(
                "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_waiting
                  WHERE agent_id = ?1 AND state = 'waiting' AND (order_no, no) > (?2, ?3)
                  ORDER BY order_no, no LIMIT ?4"
            ),
            params![agent.as_str(), o, a, limit],
        )
    }

    fn of_object(&self, _: Own, view: &View<'_>, o: &Obj, states: &[State], after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault> {
        rows(
            view.conn(),
            &format!(
                "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_object
                  WHERE agent_id = ?1 AND kind = ?2 AND generation IS ?3 AND turn IS ?4 AND request IS ?5
                    AND state IN ({}) AND no > ?6
                  ORDER BY no LIMIT ?7",
                states_sql(states)
            ),
            params![o.agent.as_str(), o.kind.code(), o.generation, o.turn, o.request.map(|q| q as i64), after.unwrap_or(i64::MIN), limit],
        )
    }

    fn handed(&self, _: Own, view: &View<'_>, agent: &AgentId, after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault> {
        rows(
            view.conn(),
            &format!(
                "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_handed
                  WHERE agent_id = ?1 AND state = 'handed' AND no > ?2
                  ORDER BY no LIMIT ?3"
            ),
            params![agent.as_str(), after.unwrap_or(i64::MIN), limit],
        )
    }

    fn unclaimed(&self, _: Own, view: &View<'_>, role: &Recipient, project: &ProjectId, intent: Option<&IntentId>, after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault> {
        rows(
            view.conn(),
            &format!(
                "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_unclaimed
                  WHERE recipient = ?1 AND project_id = ?2 AND ifnull(intent_id, '') = ?3 AND state = 'unclaimed' AND no > ?4
                  ORDER BY no LIMIT ?5"
            ),
            params![role.code(), project.as_str(), intent.map_or("", |i| i.as_str()), after.unwrap_or(i64::MIN), limit],
        )
    }

    fn owing(&self, _: Own, view: &View<'_>, after: Option<(&AgentId, Option<u32>)>, limit: u32) -> Result<Vec<(AgentId, Option<u32>)>, Fault> {
        let start: (String, i64) = after.map_or((String::new(), -2), |(a, g)| (a.to_string(), g.map_or(-1, i64::from)));
        // Each next key after the cursor, by seeks in the index: the cost of a page is its
        // keys', not the rows'.
        let mut pairs = Vec::new();
        let mut key = start;
        while pairs.len() < limit as usize {
            let Some(next) = next_key(view.conn(), &OWING, &key)? else { break };
            pairs.push(next.clone());
            key = next;
        }
        pairs
            .into_iter()
            .map(|(a, g)| Ok((parsed(&a, AgentId::parse, "an agent id")?, if g == -1 { None } else { Some(u32::try_from(g).map_err(|_| broken("a generation"))?) })))
            .collect()
    }

    fn waits(&self, _: Own, view: &View<'_>, agent: &AgentId, generation: Option<u32>) -> Result<bool, Fault> {
        let sql = match generation {
            Some(_) => "SELECT EXISTS(SELECT 1 FROM delivery INDEXED BY delivery_waiting WHERE agent_id = ?1 AND state = 'waiting' AND kind IN ('answer', 'stop') AND generation = ?2)",
            None => "SELECT EXISTS(SELECT 1 FROM delivery INDEXED BY delivery_waiting WHERE agent_id = ?1 AND state = 'waiting' AND ?2 IS NULL)",
        };
        view.conn().prepare_cached(sql).and_then(|mut st| st.query_row(params![agent.as_str(), generation], |r| r.get(0))).map_err(fault)
    }

    fn governing_close(&self, _: Own, view: &View<'_>, agent: &AgentId, generation: u32) -> Result<Option<Delivery>, Fault> {
        Ok(rows(
            view.conn(),
            &format!(
                "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_object
                  WHERE agent_id = ?1 AND kind = 'close' AND generation = ?2 AND state IN ('waiting', 'handed', 'effect')
                  ORDER BY by <> 'human', no LIMIT 1"
            ),
            params![agent.as_str(), generation],
        )?
        .pop())
    }

    fn user_closed(&self, _: Own, view: &View<'_>, project: &ProjectId, start_try: i64) -> Result<bool, Fault> {
        view.conn()
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM delivery INDEXED BY delivery_user_close
                  WHERE project_id = ?1 AND closed_try >= ?2 AND kind = 'close' AND by = 'human' AND state IN ('waiting', 'handed', 'effect'))",
            )
            .and_then(|mut st| st.query_row(params![project.as_str(), start_try], |r| r.get(0)))
            .map_err(fault)
    }

    fn roles_unclaimed(&self, _: Own, view: &View<'_>, after: Option<&(Recipient, ProjectId, Option<IntentId>)>, limit: u32) -> Result<Vec<(Recipient, ProjectId, Option<IntentId>)>, Fault> {
        // Two seeks on the index's own columns (code.md 4.6): the rest of the channel's
        // (role, project), by the intent as `ifnull(intent_id, '')`; then the (role, project)
        // pairs after it. SQLite's row-value range on the index reaches no expression column,
        // so one seek over all three would scan the project's keys before the cursor.
        let read = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> Result<Vec<(Option<String>, String, String)>, Fault> {
            let mut st = view.conn().prepare_cached(sql).map_err(fault)?;
            st.query_map(p, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(fault)?.collect::<rusqlite::Result<Vec<_>>>().map_err(fault)
        };
        let mut rows = Vec::new();
        let (r, p) = match after {
            Some((r, p, i)) => {
                let (r, p, i) = (r.code().to_string(), p.to_string(), i.as_ref().map_or(String::new(), |i| i.to_string()));
                rows = read(
                    "SELECT DISTINCT recipient, project_id, ifnull(intent_id, '') FROM delivery INDEXED BY delivery_unclaimed
                      WHERE state = 'unclaimed' AND recipient = ?1 AND project_id = ?2 AND ifnull(intent_id, '') > ?3
                      ORDER BY ifnull(intent_id, '') LIMIT ?4",
                    params![r, p, i, limit],
                )?;
                (r, p)
            }
            None => (String::new(), String::new()),
        };
        let left = limit.saturating_sub(rows.len() as u32);
        if left > 0 {
            rows.extend(read(
                "SELECT DISTINCT recipient, project_id, ifnull(intent_id, '') FROM delivery INDEXED BY delivery_unclaimed
                  WHERE state = 'unclaimed' AND (recipient, project_id) > (?1, ?2)
                  ORDER BY recipient, project_id, ifnull(intent_id, '') LIMIT ?3",
                params![r, p, left],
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

    fn withdrawn(&self, _: Own, view: &View<'_>, after: Option<i64>, limit: u32) -> Result<Vec<Delivery>, Fault> {
        rows(
            view.conn(),
            &format!(
                "SELECT {D_COLUMNS} FROM delivery d INDEXED BY delivery_movable JOIN message m ON m.id = d.thing_id
                  WHERE d.kind = 'message' AND d.state IN ('waiting', 'unclaimed') AND m.void_at IS NOT NULL AND d.no > ?1
                  ORDER BY d.no LIMIT ?2"
            ),
            params![after.unwrap_or(i64::MIN), limit],
        )
    }

    fn watch(&self, _: Own, f: Box<dyn Fn() + Send + Sync>) {
        self.on_commit(move |tables, _| {
            if Table::any_changed(TABLES, tables) {
                f();
            }
        });
    }

    fn tell(&self, _: Own, unit: &mut Unit<'_>, agent: &AgentId) -> Result<(), Fault> {
        unit.raise(Raised { kind: TELL, key: agent.to_string() });
        Ok(())
    }

    fn told(&self, _: Own, f: Box<dyn Fn(Vec<AgentId>) + Send + Sync>) {
        self.on_commit(move |_, raised| {
            let agents: std::collections::BTreeSet<AgentId> = raised.iter().filter(|r| r.kind == TELL).filter_map(|r| AgentId::parse(&r.key).ok()).collect();
            if !agents.is_empty() {
                f(agents.into_iter().collect());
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
        let next = format!("SELECT {COLUMNS} FROM delivery INDEXED BY delivery_waiting WHERE agent_id = ?1 AND state = 'waiting' AND (order_no, no) > (?2, ?3) ORDER BY order_no, no LIMIT ?4");
        let p = plan(&next);
        assert!(p.contains("SEARCH delivery USING INDEX delivery_waiting"), "{p}");
        assert!(!p.contains("TEMP B-TREE"), "{p}");
        let o = format!(
            "SELECT {COLUMNS} FROM delivery INDEXED BY delivery_object WHERE agent_id = ?1 AND kind = ?2 AND generation IS ?3 AND turn IS ?4 AND request IS ?5 AND state IN ('waiting', 'handed') AND no > ?6 ORDER BY no LIMIT ?7"
        );
        let p = plan(&o);
        assert!(p.contains("SEARCH delivery USING INDEX delivery_object (agent_id=? AND kind=? AND generation=? AND turn=? AND request=? AND state=?"), "{p}");
        let h = format!("SELECT {COLUMNS} FROM delivery INDEXED BY delivery_handed WHERE agent_id = ?1 AND state = 'handed' AND no > ?2 ORDER BY no LIMIT ?3");
        let p = plan(&h);
        assert!(p.contains("SEARCH delivery USING INDEX delivery_handed (agent_id=? AND no>?)"), "{p}");
        assert!(!p.contains("TEMP B-TREE"), "{p}");
    }
}
