//! What the tests read and write in the store behind the modules' backs, one function a
//! statement, named for what it does: a fault, a shape no command makes, or a count no read
//! gives. Each takes the raw connection a test opened on the store's file.
#![allow(dead_code)]

use workriver::store::rusqlite::{Connection, OptionalExtension, params};

/// The time the store writes, in SQL.
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

// --- delivery ---

/// The closes of `agent`'s generation `generation` deleted, which no command does (rows only
/// grow): a test's way to an agent of another life at the same start.
pub fn closes_forgotten(c: &Connection, agent: &str, generation: u32) {
    c.execute("DELETE FROM delivery WHERE agent_id = ?1 AND generation = ?2 AND kind = 'close'", params![agent, generation]).unwrap();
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
            "INSERT INTO merge_request(id, created_at, updated_at, line_id, intent_id, project_id, repository_id, branch, head_sha, state)
             VALUES (?1, {NOW}, {NOW}, ?2, ?3, (SELECT project_id FROM intent WHERE id = ?3), ?4, 'b', ?5, 'requested')"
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

// --- jobs ---

/// Every value that lets someone in, as the file has it: sessions, tokens, the password's hash.
pub fn ways_in(c: &Connection) -> Vec<String> {
    let mut st = c.prepare("SELECT id FROM session UNION ALL SELECT secret FROM token UNION ALL SELECT password_hash FROM account").unwrap();
    st.query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap()
}

/// An account with a password's hash, as `workriver account` makes one.
pub fn account(c: &Connection, hash: &str) {
    c.execute(&format!("INSERT INTO account(id, created_at, name, password_hash) VALUES ('user', {NOW}, 'user', ?1)"), [hash]).unwrap();
}

/// The backup is due at `at`, and by the clock of `zone`, whatever it is.
pub fn backup_due(c: &Connection, at: &str, zone: &str) {
    assert_eq!(c.execute("UPDATE job SET next_at = ?1, zone = ?2 WHERE state = 'active'", [at, zone]).unwrap(), 1);
}

/// Whether the tables of jobs take a job, and a run of job `j`, of these values (each in SQL).
pub fn job_taken(c: &Connection, kind: &str, state: &str, daily_at: &str, next_at: &str) -> bool {
    c.execute_batch(&format!(
        "INSERT INTO job(id, created_at, updated_at, kind, state, daily_at, zone, next_at, what)
         VALUES (lower(hex(randomblob(16))), 't', 't', {kind}, {state}, {daily_at}, 'UTC', {next_at}, '{{}}')"
    ))
    .is_ok()
}

pub fn job_run_taken(c: &Connection, no: u32, state: &str, begun_at: &str, ended_at: &str, said: &str) -> bool {
    c.execute_batch(&format!(
        "INSERT INTO job_run(id, created_at, updated_at, job_id, no, due_at, \"by\", what, state, begun_at, ended_at, said)
         VALUES (lower(hex(randomblob(16))), 't', 't', 'j', {no}, 't', 'time', '{{}}', {state}, {begun_at}, {ended_at}, {said})"
    ))
    .is_ok()
}

/// What a copy in a backup's folder is: whether SQLite finds it whole, how many rows each of the
/// tables that let someone in has, and its attachments, each with its size.
pub fn copy_of_backup(path: &std::path::Path) -> (String, i64, Vec<(String, u64)>) {
    let c = Connection::open_with_flags(path, workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let whole = c.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    let ways = c.query_row("SELECT (SELECT count(*) FROM session) + (SELECT count(*) FROM token) + (SELECT count(*) FROM account)", [], |r| r.get(0)).unwrap();
    let mut st = c.prepare("SELECT DISTINCT sha256, size FROM attachment ORDER BY sha256").unwrap();
    let named = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap();
    (whole, ways, named)
}

/// The names of the attachments of a copy, in the order of their rows.
pub fn names_in_copy(path: &std::path::Path) -> Vec<String> {
    let c = Connection::open_with_flags(path, workriver::store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut st = c.prepare("SELECT name FROM attachment ORDER BY rowid").unwrap();
    st.query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap()
}
