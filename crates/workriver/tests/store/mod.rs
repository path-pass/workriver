//! What the tests read and write in the store behind the modules' backs, one function a
//! statement, named for what it does: a fault, a shape no command makes, or a count no read
//! gives. Each takes the raw connection a test opened on the store's file.
#![allow(dead_code)]

use workriver_store::rusqlite::{Connection, OptionalExtension, params};

/// The time the store writes, in SQL.
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

// --- delivery ---

/// A delivery row as the store holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct DeliveryRow {
    pub thing: String,
    pub kind: String,
    pub state: String,
    pub by: String,
    pub recipient: Option<String>,
    pub agent: Option<String>,
    pub generation: Option<u32>,
    pub turn: Option<u32>,
    pub request: Option<i64>,
    pub order_no: u32,
    pub no: i64,
}

/// Every delivery row.
pub fn deliveries(c: &Connection) -> Vec<DeliveryRow> {
    let mut st = c.prepare("SELECT thing_id, kind, state, by, recipient, agent_id, generation, turn, request, order_no, no FROM delivery").unwrap();
    st.query_map([], |r| {
        Ok(DeliveryRow {
            thing: r.get(0)?,
            kind: r.get(1)?,
            state: r.get(2)?,
            by: r.get(3)?,
            recipient: r.get(4)?,
            agent: r.get(5)?,
            generation: r.get(6)?,
            turn: r.get(7)?,
            request: r.get(8)?,
            order_no: r.get(9)?,
            no: r.get(10)?,
        })
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// What a copy of a delivery row has of its own.
pub struct Copy<'a> {
    pub thing: &'a str,
    pub kind: &'a str,
    pub state: &'a str,
    /// Its written number; the seed's when none.
    pub no: Option<i64>,
    pub agent: &'a str,
    pub generation: Option<u32>,
}

/// A row for `copy.agent` made from the delivery row of `seed`: its times, origin, sender,
/// project and order number, with the rest of `copy`; no recipient, intent, turn, request or
/// message.
pub fn copy_delivery(c: &Connection, seed: &str, copy: &Copy<'_>) {
    c.execute(
        "INSERT INTO delivery(thing_id, created_at, updated_at, kind, origin, by, project_id, order_no, no, state, agent_id, generation)
         SELECT ?1, created_at, updated_at, ?2, origin, by, project_id, order_no, ifnull(?3, no), ?4, ?5, ?6 FROM delivery WHERE thing_id = ?7",
        params![copy.thing, copy.kind, copy.no, copy.state, copy.agent, copy.generation, seed],
    )
    .unwrap();
}

/// The delivery row of `seed` again under `thing`, in the channel of `intent`.
pub fn copy_delivery_to_intent(c: &Connection, seed: &str, thing: &str, intent: &str) {
    let cols = "created_at, updated_at, kind, origin, by, recipient, project_id, agent_id, generation, turn, request, at_message, order_no, no, state, reason, closed_try";
    c.prepare_cached(&format!("INSERT INTO delivery(thing_id, intent_id, {cols}) SELECT ?1, ?2, {cols} FROM delivery WHERE thing_id = ?3"))
        .unwrap()
        .execute([thing, intent, seed])
        .unwrap();
}

/// The delivery row of `seed` again under `thing`, written `plus` after it.
pub fn copy_delivery_after(c: &Connection, seed: &str, thing: &str, plus: i64) {
    let cols = "created_at, updated_at, kind, origin, by, recipient, project_id, intent_id, agent_id, generation, turn, request, at_message, order_no, state, reason, closed_try";
    c.prepare_cached(&format!("INSERT INTO delivery(thing_id, no, {cols}) SELECT ?1, no + ?2, {cols} FROM delivery WHERE thing_id = ?3"))
        .unwrap()
        .execute(params![thing, plus, seed])
        .unwrap();
}

/// How many objects have more than one delivery handed (delivery.md B1's exclusion): a
/// message's agent; an answer's request, a stop's turn, a close's generation, each of its agent.
pub fn objects_handed_twice(c: &Connection) -> i64 {
    c.query_row(
        "SELECT count(*) FROM (SELECT count(*) AS n FROM delivery WHERE state = 'handed'
         GROUP BY agent_id, kind, CASE WHEN kind = 'message' THEN 0 ELSE generation END, CASE WHEN kind = 'stop' THEN turn ELSE 0 END, CASE WHEN kind = 'answer' THEN request ELSE 0 END) WHERE n > 1",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

/// The messages that wait for the agent of the message `thing` and come before it by their
/// two numbers.
pub fn waiting_before(c: &Connection, thing: &str) -> Vec<String> {
    c.prepare(
        "SELECT w.thing_id FROM delivery w JOIN delivery h ON h.agent_id = w.agent_id
         WHERE h.thing_id = ?1 AND h.kind = 'message' AND w.kind = 'message' AND w.state = 'waiting'
           AND (w.order_no < h.order_no OR (w.order_no = h.order_no AND w.no < h.no))",
    )
    .unwrap()
    .query_map([thing], |r| r.get(0))
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

// --- agents ---

/// An agent's row written as another machine writes it (`machine`), `idle` at generation 1.
#[allow(clippy::too_many_arguments)]
pub fn agent_elsewhere(c: &Connection, id: &str, machine: &str, project: &str, intent: Option<&str>, role: &str, harness: &str, model: Option<&str>) {
    c.execute(
        &format!(
            "INSERT INTO agent(id, created_at, updated_at, project_id, intent_id, role, name, harness, model, dir, generation, turn, state, state_since, started_by, machine_id)
             VALUES (?1, {NOW}, {NOW}, ?3, ?4, ?5, ?1, ?6, ?7, '/srv', 1, 0, 'idle', '2026-01-01T00:00:00.000000Z', 'workriver', ?2)"
        ),
        params![id, machine, project, intent, role, harness, model],
    )
    .unwrap();
}

/// The row of a role the product made, as another machine's start leaves it: idle at start
/// 1 on `machine`.
pub fn role_elsewhere(c: &Connection, id: &str, machine: &str, harness: &str, model: Option<&str>) {
    let n = c
        .execute(
            "UPDATE agent SET machine_id = ?2, name = ?1, harness = ?3, model = ?4, dir = '/srv', generation = 1, turn = 0, state = 'idle',
                state_since = '2026-01-01T00:00:00.000000Z', started_by = 'workriver' WHERE id = ?1",
            params![id, machine, harness, model],
        )
        .unwrap();
    assert_eq!(n, 1, "the role's row is there");
}

/// A `working` worker row for each waiting delivery whose agent id starts with `prefix`,
/// copied from the row of `from`. How many were made.
pub fn workers_for_waiting(c: &Connection, from: &str, prefix: &str) -> usize {
    c.execute(
        "INSERT INTO agent(id, created_at, updated_at, project_id, intent_id, role, name, harness, model, dir, generation, turn, state, state_since, started_by, machine_id)
         SELECT d.agent_id, a.created_at, a.updated_at, a.project_id, a.intent_id, 'worker', d.agent_id, a.harness, a.model, a.dir, 1, 1, 'working', a.state_since, a.started_by, a.machine_id
         FROM delivery d JOIN agent a ON a.id = ?1 WHERE d.state = 'waiting' AND d.agent_id LIKE ?2 || '%'",
        [from, prefix],
    )
    .unwrap()
}

/// The agent rows not closed, grouped: (on `machine`, role, state, generation, how many).
pub fn open_agents(c: &Connection, machine: &str) -> Vec<(bool, String, String, i64, i64)> {
    c.prepare("SELECT machine_id = ?1, role, state, generation, COUNT(*) FROM agent WHERE state <> 'closed' GROUP BY 1, 2, 3, 4 ORDER BY 1 DESC, 2, 3, 4")
        .unwrap()
        .query_map([machine], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

/// `agent`'s event position: its file and `seq`.
pub fn position(c: &Connection, agent: &str) -> Option<(String, i64)> {
    c.query_row("SELECT file, seq FROM agent_position WHERE agent_id = ?1", [agent], |r| Ok((r.get(0)?, r.get(1)?))).optional().unwrap()
}

/// `harness`'s row of machine `from` moved to machine `to`, as `to` would have written it.
pub fn move_harness(c: &Connection, harness: &str, from: &str, to: &str) {
    c.execute("UPDATE machine_harness SET machine_id = ?1 WHERE machine_id = ?2 AND harness = ?3", [to, from, harness]).unwrap();
}

// --- projects and merges ---

/// A machine row no command writes: a copy of the first machine's under `id`, in a state
/// that is not one.
pub fn broken_machine(c: &Connection, id: &str) {
    c.execute("INSERT INTO machine(id, created_at, updated_at, name, state) SELECT ?1, created_at, updated_at, 'broken', 'no such state' FROM machine LIMIT 1", [id]).unwrap();
}

/// A repository row written as is, whatever its name and source.
#[allow(clippy::too_many_arguments)]
pub fn repository(c: &Connection, id: &str, project: &str, name: &str, kind: &str, source: &str, machine: Option<&str>) {
    c.execute(
        "INSERT INTO repository(id, created_at, updated_at, project_id, name, source_kind, source, source_machine, state)
         VALUES (?1, '2026-12-01T00:00:00.000Z', '2026-12-01T00:00:00.000Z', ?2, ?3, ?4, ?5, ?6, 'active')",
        params![id, project, name, kind, source, machine],
    )
    .unwrap();
}

/// A merge request `requested` for `head` on branch `b`.
pub fn merge_request(c: &Connection, id: &str, line: &str, intent: &str, repository: &str, head: &str) {
    c.execute(
        &format!(
            "INSERT INTO merge_request(id, created_at, updated_at, line_id, intent_id, repository_id, branch, head_sha, state)
             VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, 'b', ?5, 'requested')"
        ),
        [id, line, intent, repository, head],
    )
    .unwrap();
}

// --- chat ---

/// `roots` roots of a long thread each, copies of the message `root`, at `at` + 1 to
/// `at` + `roots` of its channel; their ids end in their number.
pub fn thread_roots(c: &Connection, root: &str, roots: u32, at: i64) {
    c.execute(
        "WITH RECURSIVE k(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM k WHERE n < ?2)
         INSERT INTO message(id, created_at, project_id, intent_id, thread_root, author, kind, text, pos)
         SELECT printf('0193ffff-0000-7000-8000-%012d', n), m.created_at, m.project_id, m.intent_id, NULL, m.author, m.kind, 'a long thread', ?3 + n
           FROM message m, k WHERE m.id = ?1",
        params![root, roots, at],
    )
    .unwrap();
}

/// `each` replies to each of the `roots` roots [`thread_roots`] wrote, after `top` of their
/// channel, in the order they would have been written.
pub fn thread_replies(c: &Connection, root: &str, roots: u32, each: u32, top: i64) {
    c.execute(
        "WITH RECURSIVE k(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM k WHERE n < ?2), j(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM j WHERE n < ?3)
         INSERT INTO message(id, created_at, project_id, intent_id, thread_root, author, kind, text, pos)
         SELECT printf('0193ffff-0000-7000-9000-%06x%06x', k.n, j.n), m.created_at, m.project_id, m.intent_id,
                printf('0193ffff-0000-7000-8000-%012d', k.n), m.author, m.kind, 'a reply', ?4 + ?2 + (k.n - 1) * ?3 + j.n
           FROM message m, k, j WHERE m.id = ?1",
        params![root, roots, each, top],
    )
    .unwrap();
}

// --- the store ---

/// The names of the store's tables, in order.
pub fn tables(c: &Connection) -> Vec<String> {
    c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}
