//! The SQLite adapter of `delivery`'s port, in the store (code.md 4.1 rule 2): what of
//! `delivery` names SQL, a table or a column. Its share of the schema is [`part`]: `delivery` and `counter`
//! (data.md 6.1), both made by schema version 1.
//!
//! A message's row copies its order number from chat's `message`, in this same database, in
//! the statement that writes it (data.md 6.1: the port's write does not take it).
//!
//! `counter` holds one row, `delivery`: the written numbers (code.md 4.3, `delivery`'s state).

use std::collections::BTreeSet;

use rusqlite::{self, Connection, Row, params};
use crate::store::{NOW, Sqlite, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind};

use crate::delivery::{Kind, Sender, State};
use crate::delivery::store::{Change, Delivery, Origin, Own, Port, Timed};
use crate::ids::{AgentId, ThingId};

const DELIVERY: Table = Table {
    name: "delivery",
    columns: &["thing_id", "created_at", "updated_at", "kind", "origin", "by", "agent_id", "generation", "turn", "request", "order_no", "no", "state", "reason", "begun_at"],
    key: &["thing_id"],
};

const COUNTER: Table = Table { name: "counter", columns: &["name", "next"], key: &["name"] };

/// The tables `delivery` registers at schema version 1: what its notice is of.
pub const V1: &[Table] = &[DELIVERY, COUNTER];

/// What a unit raises for a thing that is given after the commit, with the agent it is
/// delivered to: its type is the kind, and the listener gets both as they were raised.
struct Give(ThingId, AgentId);

/// Creates the tables and indexes (the step of schema version 1; data.md 6.1).
pub fn v1(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE delivery(
             thing_id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
             kind TEXT NOT NULL, origin TEXT NOT NULL, by TEXT, agent_id TEXT NOT NULL,
             generation INTEGER, turn INTEGER, request INTEGER,
             order_no INTEGER NOT NULL, no INTEGER NOT NULL,
             state TEXT NOT NULL, reason TEXT, begun_at TEXT);
         CREATE INDEX delivery_open ON delivery(agent_id) WHERE state IN ('waiting', 'begun');
         CREATE INDEX delivery_closes ON delivery(agent_id, generation) WHERE kind = 'close';
         CREATE INDEX delivery_user_orders ON delivery(agent_id, no) WHERE by = 'human' AND kind IN ('stop', 'close');
         CREATE TABLE counter(name TEXT NOT NULL PRIMARY KEY, next INTEGER NOT NULL);",
    )
}

/// A row's columns, in [`Raw`]'s order.
macro_rules! columns {
    () => {
        "thing_id, kind, origin, by, agent_id, generation, turn, request, order_no, no, state, reason, created_at, begun_at"
    };
}

const COLUMNS: &str = columns!();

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
    by: Option<String>,
    agent: String,
    generation: Option<u32>,
    turn: Option<u32>,
    request: Option<i64>,
    order_no: u32,
    no: i64,
    state: String,
    reason: Option<String>,
    created_at: String,
    begun_at: Option<String>,
}

fn raw(r: &Row<'_>) -> rusqlite::Result<Raw> {
    Ok(Raw {
        thing: r.get(0)?,
        kind: r.get(1)?,
        origin: r.get(2)?,
        by: r.get(3)?,
        agent: r.get(4)?,
        generation: r.get(5)?,
        turn: r.get(6)?,
        request: r.get(7)?,
        order_no: r.get(8)?,
        no: r.get(9)?,
        state: r.get(10)?,
        reason: r.get(11)?,
        created_at: r.get(12)?,
        begun_at: r.get(13)?,
    })
}

fn timed(r: Raw) -> Result<Timed, Fault> {
    let row = Delivery {
        kind: Kind::from_code(&r.kind).ok_or_else(|| broken("a kind"))?,
        thing: parsed(&r.thing, ThingId::parse, "a thing id")?,
        origin: match r.origin.as_str() {
            "row" => Origin::Row,
            "local" => Origin::Local,
            _ => return Err(broken("an origin")),
        },
        by: r.by.as_deref().map(|b| Sender::from_code(b).ok_or_else(|| broken("a sender"))).transpose()?,
        agent: parsed(&r.agent, AgentId::parse, "an agent id")?,
        generation: r.generation,
        turn: r.turn,
        // SQLite's integer holds the sidecar's u64 bit for bit.
        request: r.request.map(|q| q as u64),
        order_no: r.order_no,
        no: r.no,
        state: State::from_code(&r.state).ok_or_else(|| broken("a state"))?,
        reason: r.reason,
    };
    Ok(Timed { row, created_at: r.created_at, begun_at: r.begun_at })
}

fn rows(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Timed>, Fault> {
    let mut st = conn.prepare_cached(sql).map_err(fault)?;
    let raws = st.query_map(args, raw).map_err(fault)?.collect::<rusqlite::Result<Vec<_>>>().map_err(fault)?;
    raws.into_iter().map(timed).collect()
}

/// The rows of a set of things, by key, given as one JSON array (`json_each`).
const OF_THINGS: &str = concat!("SELECT ", columns!(), " FROM delivery WHERE thing_id IN (SELECT value FROM json_each(?1))");

/// An agent's rows not ended, in R4's numbers' order.
const NOT_ENDED: &str = concat!("SELECT ", columns!(), " FROM delivery INDEXED BY delivery_open WHERE agent_id = ?1 AND state IN ('waiting', 'begun') ORDER BY order_no, no");

/// The agents of a set with a message not ended.
const MESSAGE_WAITS: &str = "SELECT DISTINCT agent_id FROM delivery INDEXED BY delivery_open
    WHERE agent_id IN (SELECT value FROM json_each(?1)) AND state IN ('waiting', 'begun') AND kind = 'message'";

/// An agent's last written message of a turn up to this one: sought from the newest row back, past
/// what was written to the others since, so it costs the same whatever the history before it.
const LAST_UP_TO_TURN: &str = concat!("SELECT ", columns!(), " FROM delivery WHERE agent_id = ?1 AND kind = 'message' AND (generation, turn) <= (?2, ?3) ORDER BY rowid DESC LIMIT 1");

/// The user's stops and closes of an agent not ended (R24's part of an agent): among its rows
/// not ended, which are few whatever its history.
const USER_ORDERS_OPEN: &str = concat!("SELECT ", columns!(), " FROM delivery INDEXED BY delivery_open WHERE agent_id = ?1 AND state IN ('waiting', 'begun') AND by = 'human' AND kind IN ('stop', 'close')");

/// The last of them that ended: sought from the newest written number down, past the open
/// ones alone.
const USER_ORDER_LAST_ENDED: &str = concat!("SELECT ", columns!(), " FROM delivery INDEXED BY delivery_user_orders WHERE agent_id = ?1 AND by = 'human' AND kind IN ('stop', 'close') AND state NOT IN ('waiting', 'begun') ORDER BY no DESC LIMIT 1");

/// A close's rows of a start, the user's first.
const CLOSES_OF: &str = concat!("SELECT ", columns!(), " FROM delivery INDEXED BY delivery_closes WHERE agent_id = ?1 AND generation = ?2 AND kind = 'close' ORDER BY by = 'human' DESC, no");

/// Drive the same indexed search from the list of (agent, generation) pairs.
const CLOSES_IN: &str = concat!("SELECT ", columns!(), " FROM json_each(?1) CROSS JOIN delivery INDEXED BY delivery_closes
    WHERE agent_id = json_extract(value, '$[0]') AND generation = json_extract(value, '$[1]') AND kind = 'close'
    ORDER BY by = 'human' DESC, no");

/// The user's stops and closes of `agent` not ended, then the last that ended, by written
/// number.
fn user_orders(conn: &Connection, agent: &AgentId) -> Result<Vec<Delivery>, Fault> {
    let mut out: Vec<Delivery> = rows(conn, USER_ORDERS_OPEN, params![agent.as_str()])?.into_iter().chain(rows(conn, USER_ORDER_LAST_ENDED, params![agent.as_str()])?).map(|t| t.row).collect();
    out.sort_by_key(|d| d.no);
    Ok(out)
}

impl Port for Sqlite {
    fn put(&self, _: Own, unit: &mut Unit<'_>, d: &Delivery) -> Result<Delivery, Fault> {
        #[cfg(feature = "dev")]
        if d.kind == Kind::Close { unit.raise(d.thing.clone()); }
        let conn = unit.conn();
        let no: i64 = conn
            .prepare_cached("INSERT INTO counter(name, next) VALUES ('delivery', 2) ON CONFLICT(name) DO UPDATE SET next = next + 1 RETURNING next - 1")
            .and_then(|mut st| st.query_row([], |r| r.get(0)))
            .map_err(fault)?;
        conn.prepare_cached(&format!(
            "INSERT INTO delivery(thing_id, created_at, updated_at, kind, origin, by, agent_id, generation, turn, request, order_no, no, state, reason)
             VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
        ))
        .and_then(|mut st| {
            st.execute(params![
                d.thing.as_str(),
                d.kind.code(),
                if d.origin == Origin::Local { "local" } else { "row" },
                d.by.as_ref().map(Sender::code),
                d.agent.as_str(),
                d.generation,
                d.turn,
                d.request.map(|q| q as i64),
                d.order_no,
                no,
                d.state.code(),
                d.reason,
            ])
        })
        .map_err(fault)?;
        rows(conn, &format!("SELECT {COLUMNS} FROM delivery WHERE thing_id = ?1"), params![d.thing.as_str()])?
            .pop()
            .map(|t| t.row)
            .ok_or_else(|| Fault::new(FaultKind::Broken, format!("the delivery of {} it wrote is not there", d.thing)))
    }

    fn get(&self, _: Own, view: &View<'_>, thing: &ThingId) -> Result<Option<Delivery>, Fault> {
        Ok(rows(view.conn(), &format!("SELECT {COLUMNS} FROM delivery WHERE thing_id = ?1"), params![thing.as_str()])?.pop().map(|t| t.row))
    }

    fn change(&self, _: Own, unit: &mut Unit<'_>, agent: &AgentId, thing: &ThingId, c: &Change<'_>) -> Result<bool, Fault> {
        let n = unit
            .conn()
            .prepare_cached(&format!(
                "UPDATE delivery SET state = ?3, reason = ?4,
                        generation = CASE WHEN kind = 'message' THEN ?5 ELSE generation END,
                        turn = CASE WHEN kind = 'message' THEN ?6 ELSE turn END,
                        begun_at = CASE WHEN ?3 = 'begun' THEN CASE WHEN state = 'begun' THEN begun_at ELSE {NOW} END
                                        WHEN ?3 = 'waiting' THEN NULL ELSE begun_at END,
                        updated_at = CASE WHEN state = ?3 THEN updated_at ELSE {NOW} END
                  WHERE thing_id = ?1 AND agent_id = ?2 AND state IN ('waiting', 'begun')"
            ))
            .and_then(|mut st| st.execute(params![thing.as_str(), agent.as_str(), c.state.code(), c.reason, c.generation, c.turn]))
            .map_err(fault)?;
        Ok(n == 1)
    }

    fn of_things(&self, _: Own, view: &View<'_>, things: &[ThingId]) -> Result<Vec<Timed>, Fault> {
        let list = serde_json::Value::from(things.iter().map(ThingId::to_string).collect::<Vec<_>>()).to_string();
        rows(view.conn(), OF_THINGS, params![list])
    }

    fn not_ended(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<Vec<Timed>, Fault> {
        rows(view.conn(), NOT_ENDED, params![agent.as_str()])
    }

    fn message_waits(&self, _: Own, view: &View<'_>, agents: &[AgentId]) -> Result<BTreeSet<AgentId>, Fault> {
        let list = serde_json::json!(agents).to_string();
        let mut st = view.conn().prepare_cached(MESSAGE_WAITS).map_err(fault)?;
        let ids = st.query_map([list], |r| r.get::<_, String>(0)).map_err(fault)?.collect::<rusqlite::Result<Vec<_>>>().map_err(fault)?;
        ids.iter().map(|a| parsed(a, AgentId::parse, "an agent id")).collect()
    }

    fn last_up_to_turn(&self, _: Own, view: &View<'_>, agent: &AgentId, generation: u32, turn: u32) -> Result<Option<Timed>, Fault> {
        Ok(rows(view.conn(), LAST_UP_TO_TURN, params![agent.as_str(), generation, turn])?.pop())
    }

    fn closes_of(&self, _: Own, view: &View<'_>, agent: &AgentId, generation: u32) -> Result<Vec<Delivery>, Fault> {
        Ok(rows(view.conn(), CLOSES_OF, params![agent.as_str(), generation])?.into_iter().map(|t| t.row).collect())
    }

    fn closes_in(&self, _: Own, view: &View<'_>, starts: &[(AgentId, u32)]) -> Result<Vec<Delivery>, Fault> {
        let list = serde_json::json!(starts).to_string();
        Ok(rows(view.conn(), CLOSES_IN, params![list])?.into_iter().map(|t| t.row).collect())
    }

    fn user_orders(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<Vec<Delivery>, Fault> {
        user_orders(view.conn(), agent)
    }

    fn watch(&self, _: Own, f: Box<dyn Fn() + Send + Sync>) {
        self.on_commit(move |tables, _| {
            if Table::any_changed(V1, tables) {
                f();
            }
        });
    }

    fn raise(&self, _: Own, unit: &mut Unit<'_>, thing: &ThingId, agent: &AgentId) -> Result<(), Fault> {
        unit.raise(Give(thing.clone(), agent.clone()));
        Ok(())
    }

    fn raised(&self, _: Own, f: crate::delivery::OnGiven) {
        self.on_commit(move |_, raised| {
            let things: std::collections::BTreeSet<(ThingId, AgentId)> = raised.of::<Give>().map(|g| (g.0.clone(), g.1.clone())).collect();
            if !things.is_empty() {
                f(things.into_iter().collect());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::Fresh;

    fn plan(sql: &str) -> String {
        let c = Connection::open_in_memory().unwrap();
        v1(&c).unwrap();
        let mut st = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let unbound = vec![rusqlite::types::Value::Null; st.parameter_count()];
        let rows: Vec<String> = st.query_map(rusqlite::params_from_iter(unbound), |r| r.get::<_, String>(3)).unwrap().map(Result::unwrap).collect();
        rows.join("\n")
    }

    /// The SQLite VM steps of `f` on `c`.
    fn steps(c: &Connection, f: impl FnOnce()) -> u64 {
        unsafe extern "C" fn tick(n: *mut std::ffi::c_void) -> std::ffi::c_int {
            unsafe { *(n as *mut u64) += 1 };
            0
        }
        let mut n: u64 = 0;
        unsafe { rusqlite::ffi::sqlite3_progress_handler(c.handle(), 1, Some(tick), (&mut n as *mut u64).cast()) };
        f();
        unsafe { rusqlite::ffi::sqlite3_progress_handler(c.handle(), 0, None, std::ptr::null_mut()) };
        n
    }

    /// R24's part of an agent costs what it returns, not the agent's history of orders: the
    /// same work with 10 or 1,000 of the user's stops and closes ended before the open ones
    /// and the last ended. The reviewer's probe: 205 vs 190,010 VM steps for one row.
    #[test]
    fn the_user_s_orders_of_an_agent_cost_the_same_whatever_its_history() {
        let measure = |ended: usize| {
            let c = Connection::open_in_memory().unwrap();
            v1(&c).unwrap();
            let agent = AgentId::new();
            let put = |no: usize, kind: &str, state: &str| {
                c.execute(
                    "INSERT INTO delivery(thing_id, created_at, updated_at, kind, origin, by, agent_id, generation, turn, order_no, no, state)
                     VALUES (?1, 'now', 'now', ?2, 'local', 'human', ?3, 1, 1, 100, ?4, ?5)",
                    params![ThingId::new().as_str(), kind, agent.as_str(), no as i64, state],
                )
                .unwrap();
            };
            for no in 1..=ended {
                put(no, if no % 2 == 0 { "close" } else { "stop" }, "effect");
            }
            put(ended + 1, "stop", "waiting");
            put(ended + 2, "close", "begun");
            let mut got = Vec::new();
            let n = steps(&c, || got = user_orders(&c, &agent).unwrap());
            let shape: Vec<(i64, &'static str)> = got.iter().map(|d| (d.no - ended as i64, d.state.code())).collect();
            assert_eq!(shape, vec![(0, "effect"), (1, "waiting"), (2, "begun")], "the open ones and the last ended, by written number");
            n
        };
        assert_eq!(measure(10), measure(1_000));
    }

    /// What began an agent's turn is found from the newest row back: 20 rows or 20,000 before the
    /// agent's own cost the same, and the one table read has no sort.
    #[test]
    fn the_last_message_of_a_turn_costs_the_same_whatever_came_before_it() {
        let measure = |before: i64| {
            let c = Connection::open_in_memory().unwrap();
            v1(&c).unwrap();
            let (agent, other) = (AgentId::new(), AgentId::new());
            let put = |no: i64, to: &AgentId, turn: Option<u32>| {
                c.execute(
                    "INSERT INTO delivery(thing_id, created_at, updated_at, kind, origin, agent_id, generation, turn, order_no, no, state)
                     VALUES (?1, 'now', 'now', 'message', 'row', ?2, ?3, ?4, 1000, ?5, ?6)",
                    params![ThingId::new().as_str(), to.as_str(), turn.map(|_| 1), turn, no, if turn.is_some() { "effect" } else { "waiting" }],
                )
                .unwrap();
            };
            (0..before).for_each(|no| put(no, &other, Some(1)));
            put(before, &agent, Some(1));
            put(before + 1, &agent, Some(2));
            put(before + 2, &agent, Some(3));
            put(before + 3, &agent, None);
            (0..50).for_each(|no| put(before + 4 + no, &other, Some(2)));
            let mut got = None;
            let n = steps(&c, || got = rows(&c, LAST_UP_TO_TURN, params![agent.as_str(), 1, 2]).unwrap().pop());
            assert_eq!(got.map(|t| (t.row.no - before, t.row.turn)), Some((1, Some(2))));
            n
        };
        assert_eq!(measure(20), measure(20_000));
        assert!(!plan(LAST_UP_TO_TURN).contains("TEMP B-TREE"));
    }

    #[test]
    fn the_reads_search_their_indexes() {
        for query in [NOT_ENDED, MESSAGE_WAITS] {
            let p = plan(query);
            assert!(p.contains("SEARCH delivery USING INDEX delivery_open (agent_id=?)"), "{p}");
        }
        let p = plan(OF_THINGS);
        assert!(p.contains("SEARCH delivery USING INDEX sqlite_autoindex_delivery_1 (thing_id=?)"), "{p}");
        let p = plan(USER_ORDERS_OPEN);
        assert!(p.contains("SEARCH delivery USING INDEX delivery_open (agent_id=?)"), "{p}");
        let p = plan(USER_ORDER_LAST_ENDED);
        assert!(p.contains("SEARCH delivery USING INDEX delivery_user_orders (agent_id=?)") && !p.contains("TEMP B-TREE"), "{p}");
        for query in [CLOSES_OF, CLOSES_IN] {
            let p = plan(query);
            assert!(p.contains("SEARCH delivery USING INDEX delivery_closes (agent_id=? AND generation=?)"), "{p}");
        }
    }
}
