//! The SQLite adapter of `agents`: the only code of `agents` that names the store, SQL, a
//! table or a column. It creates and registers `agent`, `machine_harness` and `reminder`,
//! each a machine stream's (data.md 2 and 6.2). An agent's machine is its `machine_id`, a
//! harness row's its `machine_id` (services.md 11.3 step 1); `owner` is the stream that
//! wrote the row and says nothing of a machine.

use std::time::SystemTime;

use workriver_store::rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params, params_from_iter, types::Value};
use workriver_store::{Changed, Places, Sqlite, Streams, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind, Place, Side, Within};

use super::store::{Agent, AgentAt, AgentState, AgentsChanged, By, Harness, Own, Port, Position, Quota, Reminder, Stuck};
use crate::access::Role;
use crate::ids::{AgentId, IntentId, MachineId, ProjectId, TaskId};

const AGENT: Table = Table {
    name: "agent",
    columns: &[
        "id", "owner", "created_at", "updated_at", "project_id", "intent_id", "role", "machine_id", "name", "harness", "model", "dir", "runs_model", "runs_version", "session",
        "generation", "turn", "state", "state_since", "quota_until", "started_by", "closed_generation", "close_outcome", "start_error",
        "launch_try", "blind_task_id", "ended_turn",
    ],
    key: &["id"],
    streams: Streams::Machine,
    places: Places::Columns(&["project_id", "intent_id", "id"]),
};
const MACHINE_HARNESS: Table = Table {
    name: "machine_harness",
    columns: &[
        "machine_id", "harness", "owner", "created_at", "updated_at", "path", "version", "models", "seen_at", "passed_version", "check_result", "check_summary", "checked_at",
        "quota", "quota_until", "quota_seen_at",
    ],
    key: &["machine_id", "harness", "owner"],
    streams: Streams::Machine,
    places: Places::Anywhere,
};
const REMINDER: Table = Table { name: "reminder", columns: &["subject_id", "kind", "stage", "idle_since", "owner", "created_at"], key: &["subject_id", "kind", "stage", "idle_since", "owner"], streams: Streams::Machine, places: Places::Anywhere };

/// The synced tables `agents` registers at schema version 1.
pub const V1: &[Table] = &[AGENT, MACHINE_HARNESS, REMINDER];

/// Schema version 1 of `agents`' tables.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE agent(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, intent_id TEXT, role TEXT NOT NULL, machine_id TEXT NOT NULL, name TEXT NOT NULL, harness TEXT NOT NULL, model TEXT,
            dir TEXT NOT NULL, runs_model TEXT, runs_version TEXT, session TEXT, generation INTEGER NOT NULL, turn INTEGER NOT NULL,
            state TEXT NOT NULL, state_since TEXT NOT NULL, quota_until TEXT, started_by TEXT NOT NULL,
            closed_generation INTEGER, close_outcome TEXT, start_error TEXT, launch_try INTEGER, blind_task_id TEXT, ended_turn INTEGER);
         CREATE INDEX agent_intent ON agent(intent_id, created_at, id);
         CREATE INDEX agent_project ON agent(project_id, created_at, id);
         CREATE INDEX agent_state ON agent(machine_id, state);
         CREATE TABLE machine_harness(
            machine_id TEXT NOT NULL, harness TEXT NOT NULL, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            path TEXT, version TEXT, models TEXT, seen_at TEXT NOT NULL, passed_version TEXT, check_result TEXT, check_summary TEXT,
            checked_at TEXT, quota TEXT NOT NULL, quota_until TEXT, quota_seen_at TEXT,
            PRIMARY KEY (machine_id, harness, owner));
         CREATE TABLE reminder(
            subject_id TEXT NOT NULL, kind TEXT NOT NULL, stage INTEGER NOT NULL, idle_since TEXT NOT NULL, owner TEXT NOT NULL,
            created_at TEXT NOT NULL, PRIMARY KEY (subject_id, kind, stage, idle_since, owner));
         CREATE TABLE agent_position(agent_id TEXT NOT NULL, stream TEXT NOT NULL, generation INTEGER NOT NULL, file TEXT NOT NULL, seq INTEGER NOT NULL, PRIMARY KEY (agent_id, stream));
         CREATE TABLE agent_stuck(agent_id TEXT NOT NULL PRIMARY KEY, file TEXT NOT NULL, generation INTEGER NOT NULL, seq INTEGER NOT NULL, bindings INTEGER NOT NULL, error TEXT NOT NULL);
         CREATE TABLE agent_unread(agent_id TEXT NOT NULL PRIMARY KEY, generation INTEGER NOT NULL, read INTEGER NOT NULL DEFAULT 0);
         CREATE INDEX agent_unread_owed ON agent_unread(agent_id) WHERE read = 0;",
    )
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

fn broken(table: &str, what: &str) -> Fault {
    Fault::new(FaultKind::Broken, format!("a {table} row with {what} that agents does not write"))
}

fn one(changed: usize, table: &str) -> Result<(), Fault> {
    match changed {
        1 => Ok(()),
        n => Err(Fault::new(FaultKind::Broken, format!("an update of one {table} row changed {n}"))),
    }
}

/// The record's machine must be the one the unit writes for.
fn own(unit: &Unit<'_>, table: &str, machine: &MachineId) -> Result<(), Fault> {
    if unit.owner() != machine.as_str() {
        return Err(Fault::new(FaultKind::Refused, format!("a {table} of machine {machine} written in a unit of another side")));
    }
    Ok(())
}

fn id<T, E>(table: &str, s: &str, parse: impl Fn(&str) -> Result<T, E>) -> Result<T, Fault> {
    parse(s).map_err(|_| broken(table, "an id not in its canonical spelling"))
}

/// A time as stored: RFC 3339, UTC, to the microsecond.
fn time(t: SystemTime) -> String {
    humantime::format_rfc3339_micros(t).to_string()
}

fn parse_time(table: &str, s: &str) -> Result<SystemTime, Fault> {
    humantime::parse_rfc3339(s).map_err(|_| broken(table, "a time that is not RFC 3339"))
}

const STATES: &[(AgentState, &str)] = &[
    (AgentState::Starting, "starting"),
    (AgentState::Idle, "idle"),
    (AgentState::Working, "working"),
    (AgentState::Blocked, "blocked"),
    (AgentState::WaitingQuota, "waiting_quota"),
    (AgentState::Lost, "lost"),
    (AgentState::Stopped, "stopped"),
    (AgentState::Closed, "closed"),
];

fn state_text(s: AgentState) -> &'static str {
    STATES.iter().find(|(k, _)| *k == s).map(|(_, t)| *t).unwrap_or("closed")
}

fn role_text(r: Role) -> &'static str {
    match r {
        Role::Manager => "manager",
        Role::Teamlead => "teamlead",
        Role::Worker => "worker",
    }
}

fn by_text(b: &By) -> String {
    match b {
        By::Human => "human".into(),
        By::Workriver => "workriver".into(),
        By::Agent(a) => a.to_string(),
    }
}

/// The name of a stream in `agent_position`: an agent writes its own machine's stream, and a
/// manager P's too.
fn stream_name(s: &Side) -> &'static str {
    match s {
        Side::Machine(_) => "machine",
        Side::Project => "project",
    }
}

fn by(table: &str, s: &str) -> Result<By, Fault> {
    Ok(match s {
        "human" => By::Human,
        "workriver" => By::Workriver,
        a => By::Agent(id(table, a, AgentId::parse)?),
    })
}

// --- agent ---

const AGENT_COLUMNS: &str = "id, machine_id, project_id, intent_id, role, name, harness, model, dir, runs_model, runs_version, session, generation, turn, state, state_since, quota_until, started_by, closed_generation, close_outcome, start_error, launch_try, blind_task_id, ended_turn";

struct AgentRow(Vec<Value>);

fn agent_row(r: &Row<'_>) -> SqlResult<AgentRow> {
    (0..24).map(|i| r.get::<_, Value>(i)).collect::<SqlResult<Vec<_>>>().map(AgentRow)
}

fn text(table: &str, v: &Value) -> Result<String, Fault> {
    match v {
        Value::Text(s) => Ok(s.clone()),
        _ => Err(broken(table, "a missing text")),
    }
}

fn opt_text(table: &str, v: &Value) -> Result<Option<String>, Fault> {
    match v {
        Value::Null => Ok(None),
        v => text(table, v).map(Some),
    }
}

fn int(table: &str, v: &Value) -> Result<i64, Fault> {
    match v {
        Value::Integer(n) => Ok(*n),
        _ => Err(broken(table, "a missing number")),
    }
}

fn opt_int(table: &str, v: &Value) -> Result<Option<i64>, Fault> {
    match v {
        Value::Null => Ok(None),
        v => int(table, v).map(Some),
    }
}

fn u32_of(table: &str, n: i64) -> Result<u32, Fault> {
    u32::try_from(n).map_err(|_| broken(table, "a generation or turn out of range"))
}

fn agent(r: AgentRow) -> Result<Agent, Fault> {
    const T: &str = "agent";
    let v = &r.0;
    let state = text(T, &v[14])?;
    let state = STATES.iter().find(|(_, t)| *t == state).map(|(s, _)| *s).ok_or_else(|| broken(T, "a state"))?;
    let role = match text(T, &v[4])?.as_str() {
        "manager" => Role::Manager,
        "teamlead" => Role::Teamlead,
        "worker" => Role::Worker,
        _ => return Err(broken(T, "a role")),
    };
    Ok(Agent {
        id: id(T, &text(T, &v[0])?, AgentId::parse)?,
        machine: MachineId::parse(&text(T, &v[1])?).map_err(|_| broken(T, "a machine that is not one"))?,
        project: id(T, &text(T, &v[2])?, ProjectId::parse)?,
        intent: opt_text(T, &v[3])?.map(|i| id(T, &i, IntentId::parse)).transpose()?,
        role,
        name: text(T, &v[5])?,
        harness: text(T, &v[6])?,
        model: opt_text(T, &v[7])?,
        dir: text(T, &v[8])?,
        runs_model: opt_text(T, &v[9])?,
        runs_version: opt_text(T, &v[10])?,
        session: opt_text(T, &v[11])?,
        generation: u32_of(T, int(T, &v[12])?)?,
        turn: u32_of(T, int(T, &v[13])?)?,
        state,
        state_since: parse_time(T, &text(T, &v[15])?)?,
        quota_until: opt_text(T, &v[16])?,
        started_by: by(T, &text(T, &v[17])?)?,
        closed_generation: opt_int(T, &v[18])?.map(|g| u32_of(T, g)).transpose()?,
        close_outcome: opt_text(T, &v[19])?,
        start_error: opt_text(T, &v[20])?,
        launch_try: opt_int(T, &v[21])?,
        blind: opt_text(T, &v[22])?.map(|t| id(T, &t, TaskId::parse)).transpose()?,
        ended_turn: opt_int(T, &v[23])?.map(|t| u32_of(T, t)).transpose()?,
    })
}

fn agents(view: &View<'_>, sql: &str, args: impl workriver_store::rusqlite::Params) -> Result<Vec<Agent>, Fault> {
    let mut st = view.conn().prepare_cached(sql).map_err(fault)?;
    let rows = st.query_map(args, agent_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
    rows.into_iter().map(agent).collect()
}

fn first_agent(view: &View<'_>, sql: &str, args: impl workriver_store::rusqlite::Params) -> Result<Option<Agent>, Fault> {
    view.conn().query_row(sql, args, agent_row).optional().map_err(fault)?.map(agent).transpose()
}

// --- machine_harness ---

const HARNESS_COLUMNS: &str = "machine_id, harness, path, version, models, seen_at, passed_version, check_result, check_summary, checked_at, quota, quota_until, quota_seen_at";

fn harness_row(r: &Row<'_>) -> SqlResult<Vec<Value>> {
    (0..13).map(|i| r.get::<_, Value>(i)).collect()
}

fn harness(v: Vec<Value>) -> Result<Harness, Fault> {
    const T: &str = "machine_harness";
    let quota = match text(T, &v[10])?.as_str() {
        "ok" => Quota::Ok,
        "exhausted" => Quota::Exhausted,
        _ => return Err(broken(T, "a quota")),
    };
    Ok(Harness {
        machine: MachineId::parse(&text(T, &v[0])?).map_err(|_| broken(T, "a machine that is not one"))?,
        harness: text(T, &v[1])?,
        path: opt_text(T, &v[2])?,
        version: opt_text(T, &v[3])?,
        models: opt_text(T, &v[4])?,
        seen_at: parse_time(T, &text(T, &v[5])?)?,
        passed_version: opt_text(T, &v[6])?,
        check_result: opt_text(T, &v[7])?,
        check_summary: opt_text(T, &v[8])?,
        checked_at: opt_text(T, &v[9])?.map(|t| parse_time(T, &t)).transpose()?,
        quota,
        quota_until: opt_text(T, &v[11])?,
        quota_seen_at: opt_text(T, &v[12])?.map(|t| parse_time(T, &t)).transpose()?,
    })
}

fn quota_text(q: Quota) -> &'static str {
    match q {
        Quota::Ok => "ok",
        Quota::Exhausted => "exhausted",
    }
}

/// `?` placeholders for `n` values after the first `from - 1`.
fn marks(from: usize, n: usize) -> String {
    (from..from + n).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ")
}

impl Port for Sqlite {
    fn insert_agent(&self, _: Own, unit: &mut Unit<'_>, a: &Agent) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO agent(id, owner, created_at, updated_at, project_id, intent_id, role, name, harness, model, dir, runs_model, runs_version, session,
                        generation, turn, state, state_since, quota_until, started_by, closed_generation, close_outcome, start_error, launch_try, blind_task_id, ended_turn,
                        machine_id)
                     VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)"
                ),
                params![
                    a.id.as_str(),
                    unit.owner(),
                    a.project.as_str(),
                    a.intent.as_ref().map(|i| i.as_str()),
                    role_text(a.role),
                    a.name,
                    a.harness,
                    a.model,
                    a.dir,
                    a.runs_model,
                    a.runs_version,
                    a.session,
                    a.generation,
                    a.turn,
                    state_text(a.state),
                    time(a.state_since),
                    a.quota_until,
                    by_text(&a.started_by),
                    a.closed_generation,
                    a.close_outcome,
                    a.start_error,
                    a.launch_try,
                    a.blind.as_ref().map(|t| t.as_str()),
                    a.ended_turn,
                    a.machine.as_str(),
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_agent(&self, _: Own, unit: &mut Unit<'_>, a: &Agent) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!(
                    "UPDATE agent SET updated_at = {NOW}, name = ?2, harness = ?3, model = ?4, dir = ?5, runs_model = ?6, runs_version = ?7, session = ?8,
                        generation = ?9, turn = ?10, state = ?11, state_since = ?12, quota_until = ?13, started_by = ?14,
                        closed_generation = ?15, close_outcome = ?16, start_error = ?17, launch_try = ?19, ended_turn = ?20, machine_id = ?21
                     WHERE id = ?1 AND owner = ?18"
                ),
                params![
                    a.id.as_str(),
                    a.name,
                    a.harness,
                    a.model,
                    a.dir,
                    a.runs_model,
                    a.runs_version,
                    a.session,
                    a.generation,
                    a.turn,
                    state_text(a.state),
                    time(a.state_since),
                    a.quota_until,
                    by_text(&a.started_by),
                    a.closed_generation,
                    a.close_outcome,
                    a.start_error,
                    unit.owner(),
                    a.launch_try,
                    a.ended_turn,
                    a.machine.as_str(),
                ],
            )
            .map_err(fault)?;
        one(n, "agent")
    }

    fn agent(&self, _: Own, view: &View<'_>, id: &AgentId) -> Result<Option<Agent>, Fault> {
        first_agent(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE id = ?1"), [id.as_str()])
    }

    fn agents_of(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Vec<Agent>, Fault> {
        agents(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE intent_id = ?1 ORDER BY created_at, id"), [intent.as_str()])
    }

    fn named(&self, _: Own, view: &View<'_>, project: &ProjectId, intent: Option<&IntentId>, name: &str) -> Result<Option<Agent>, Fault> {
        match intent {
            Some(i) => first_agent(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE intent_id = ?1 AND name = ?2 ORDER BY created_at, id LIMIT 1"), params![i.as_str(), name]),
            None => first_agent(
                view,
                &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE project_id = ?1 AND intent_id IS NULL AND name = ?2 ORDER BY created_at, id LIMIT 1"),
                params![project.as_str(), name],
            ),
        }
    }

    fn in_states(&self, _: Own, view: &View<'_>, machine: &MachineId, states: &[AgentState]) -> Result<Vec<Agent>, Fault> {
        if states.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!("SELECT {AGENT_COLUMNS} FROM agent WHERE machine_id = ?1 AND state IN ({}) ORDER BY created_at, id", marks(2, states.len()));
        let args = std::iter::once(machine.to_string()).chain(states.iter().map(|s| state_text(*s).to_string()));
        agents(view, &sql, params_from_iter(args))
    }

    fn open(&self, _: Own, view: &View<'_>, machine: &MachineId) -> Result<Vec<AgentId>, Fault> {
        let mut st = view
            .conn()
            .prepare_cached("SELECT id FROM agent WHERE machine_id = ?1 AND NOT (closed_generation IS generation AND close_outcome IS NOT NULL) ORDER BY created_at, id")
            .map_err(fault)?;
        let ids = st.query_map([machine.as_str()], |r| r.get::<_, String>(0)).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        ids.iter().map(|a| id("agent", a, AgentId::parse)).collect()
    }

    fn managers(&self, _: Own, view: &View<'_>, machine: &MachineId) -> Result<Vec<Agent>, Fault> {
        agents(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE machine_id = ?1 AND role = 'manager' ORDER BY created_at, id"), [machine.as_str()])
    }

    fn manager(&self, _: Own, view: &View<'_>, project: &ProjectId, machine: &MachineId) -> Result<Option<Agent>, Fault> {
        first_agent(
            view,
            &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE project_id = ?1 AND role = 'manager' AND machine_id = ?2 ORDER BY created_at, id LIMIT 1"),
            params![project.as_str(), machine.as_str()],
        )
    }

    fn page(&self, _: Own, view: &View<'_>, project: &ProjectId, intent: Option<&IntentId>, closed: bool, after: Option<&AgentAt>, limit: u32) -> Result<Vec<(AgentAt, Agent)>, Fault> {
        let (at, aid) = after.map_or((String::new(), String::new()), |a| (a.created_at.clone(), a.id.as_str().to_string()));
        let (column, of) = match intent {
            Some(i) => ("intent_id", i.as_str()),
            None => ("project_id", project.as_str()),
        };
        let life = if closed { "state = 'closed'" } else { "state <> 'closed'" };
        let sql = format!("SELECT {AGENT_COLUMNS}, created_at FROM agent WHERE {column} = ?1 AND {life} AND (created_at, id) > (?2, ?3) ORDER BY created_at, id LIMIT ?4");
        let mut st = view.conn().prepare_cached(&sql).map_err(fault)?;
        let rows = st.query_map(params![of, at, aid, limit], |r| Ok((agent_row(r)?, r.get::<_, String>(24)?))).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(|(row, created_at)| agent(row).map(|a| (AgentAt { created_at, id: a.id.clone() }, a))).collect()
    }

    fn put_harness(&self, _: Own, unit: &mut Unit<'_>, h: &Harness) -> Result<(), Fault> {
        let values = params![
            h.machine.as_str(),
            h.harness,
            unit.owner(),
            h.path,
            h.version,
            h.models,
            time(h.seen_at),
            h.passed_version,
            h.check_result,
            h.check_summary,
            h.checked_at.map(time),
            quota_text(h.quota),
            h.quota_until,
            h.quota_seen_at.map(time),
        ];
        let n = unit
            .conn()
            .execute(
                &format!(
                    "UPDATE machine_harness SET updated_at = {NOW}, path = ?4, version = ?5, models = ?6, seen_at = ?7, passed_version = ?8, check_result = ?9,
                        check_summary = ?10, checked_at = ?11, quota = ?12, quota_until = ?13, quota_seen_at = ?14
                     WHERE machine_id = ?1 AND harness = ?2 AND owner = ?3"
                ),
                values,
            )
            .map_err(fault)?;
        if n == 0 {
            unit.conn()
                .execute(
                    &format!(
                        "INSERT INTO machine_harness(machine_id, harness, owner, created_at, updated_at, path, version, models, seen_at, passed_version, check_result,
                            check_summary, checked_at, quota, quota_until, quota_seen_at)
                         VALUES (?1, ?2, ?3, {NOW}, {NOW}, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
                    ),
                    values,
                )
                .map_err(fault)?;
        }
        Ok(())
    }

    fn harnesses(&self, _: Own, view: &View<'_>, machine: &MachineId) -> Result<Vec<Harness>, Fault> {
        let mut st = view.conn().prepare_cached(&format!("SELECT {HARNESS_COLUMNS} FROM machine_harness WHERE machine_id = ?1 ORDER BY harness")).map_err(fault)?;
        let rows = st.query_map([machine.as_str()], harness_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(harness).collect()
    }

    fn reminded(&self, _: Own, view: &View<'_>, r: &Reminder) -> Result<bool, Fault> {
        let found = view
            .conn()
            .query_row(
                "SELECT 1 FROM reminder WHERE subject_id = ?1 AND kind = ?2 AND stage = ?3 AND idle_since = ?4 AND owner = ?5",
                params![r.subject, r.kind, r.stage, time(r.idle_since), r.machine.as_str()],
                |_| Ok(()),
            )
            .optional()
            .map_err(fault)?;
        Ok(found.is_some())
    }

    fn put_reminder(&self, _: Own, unit: &mut Unit<'_>, r: &Reminder) -> Result<(), Fault> {
        own(unit, "reminder", &r.machine)?;
        unit.conn()
            .execute(
                &format!("INSERT INTO reminder(subject_id, kind, stage, idle_since, owner, created_at) VALUES (?1, ?2, ?3, ?4, ?5, {NOW})"),
                params![r.subject, r.kind, r.stage, time(r.idle_since), unit.owner()],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn position(&self, _: Own, view: &View<'_>, agent: &AgentId, stream: &Side) -> Result<Option<Position>, Fault> {
        view.conn()
            .prepare_cached("SELECT generation, file, seq FROM agent_position WHERE agent_id = ?1 AND stream = ?2")
            .and_then(|mut st| st.query_row(params![agent.as_str(), stream_name(stream)], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))).optional())
            .map_err(fault)?
            .map(|(g, file, s)| {
                let bad = |what| broken("agent_position", what);
                Ok(Position { generation: u32::try_from(g).map_err(|_| bad("a generation"))?, file, seq: u64::try_from(s).map_err(|_| bad("a seq"))? })
            })
            .transpose()
    }

    fn put_position(&self, _: Own, unit: &mut Unit<'_>, agent: &AgentId, stream: &Side, p: &Position) -> Result<(), Fault> {
        let seq = i64::try_from(p.seq).map_err(|_| Fault::new(FaultKind::Refused, format!("an event position {} past what is stored", p.seq)))?;
        unit.conn()
            .prepare_cached(
                "INSERT INTO agent_position(agent_id, stream, generation, file, seq) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(agent_id, stream) DO UPDATE SET generation = excluded.generation, file = excluded.file, seq = excluded.seq",
            )
            .and_then(|mut st| st.execute(params![agent.as_str(), stream_name(stream), p.generation, p.file, seq]))
            .map_err(fault)?;
        Ok(())
    }

    fn stuck(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<Option<Stuck>, Fault> {
        view.conn()
            .prepare_cached("SELECT file, generation, seq, bindings, error FROM agent_stuck WHERE agent_id = ?1")
            .and_then(|mut st| st.query_row(params![agent.as_str()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, String>(4)?))).optional())
            .map_err(fault)?
            .map(|(file, g, s, b, error)| {
                let bad = |what| broken("agent_stuck", what);
                Ok(Stuck { file, generation: u32::try_from(g).map_err(|_| bad("a generation"))?, seq: u64::try_from(s).map_err(|_| bad("a seq"))?, bindings: u32::try_from(b).map_err(|_| bad("a count"))?, error })
            })
            .transpose()
    }

    fn put_stuck(&self, _: Own, unit: &mut Unit<'_>, agent: &AgentId, s: &Stuck) -> Result<(), Fault> {
        let seq = i64::try_from(s.seq).map_err(|_| Fault::new(FaultKind::Refused, format!("an event position {} past what is stored", s.seq)))?;
        unit.conn()
            .prepare_cached(
                "INSERT INTO agent_stuck(agent_id, file, generation, seq, bindings, error) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(agent_id) DO UPDATE SET file = excluded.file, generation = excluded.generation, seq = excluded.seq, bindings = excluded.bindings, error = excluded.error",
            )
            .and_then(|mut st| st.execute(params![agent.as_str(), s.file, s.generation, seq, s.bindings, s.error]))
            .map_err(fault)?;
        Ok(())
    }

    fn drop_stuck(&self, _: Own, unit: &mut Unit<'_>, agent: &AgentId) -> Result<(), Fault> {
        unit.conn().prepare_cached("DELETE FROM agent_stuck WHERE agent_id = ?1").and_then(|mut st| st.execute(params![agent.as_str()])).map_err(fault)?;
        Ok(())
    }

    fn unread(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<Option<u32>, Fault> {
        view.conn()
            .prepare_cached("SELECT generation FROM agent_unread WHERE agent_id = ?1 AND read = 0")
            .and_then(|mut st| st.query_row(params![agent.as_str()], |r| r.get::<_, i64>(0)).optional())
            .map_err(fault)?
            .map(|g| u32::try_from(g).map_err(|_| broken("agent_unread", "a generation")))
            .transpose()
    }

    fn unread_page(&self, _: Own, view: &View<'_>, after: Option<&AgentId>, limit: u32) -> Result<Vec<(AgentId, u32)>, Fault> {
        let mut st = view.conn().prepare_cached("SELECT agent_id, generation FROM agent_unread INDEXED BY agent_unread_owed WHERE read = 0 AND agent_id > ?1 ORDER BY agent_id LIMIT ?2").map_err(fault)?;
        let rows = st
            .query_map(params![after.map_or("", |a| a.as_str()), limit], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(fault)?
            .collect::<SqlResult<Vec<_>>>()
            .map_err(fault)?;
        rows.into_iter()
            .map(|(a, g): (String, i64)| Ok((AgentId::parse(&a).map_err(|_| broken("agent_unread", "an agent id"))?, u32::try_from(g).map_err(|_| broken("agent_unread", "a generation"))?)))
            .collect()
    }

    fn put_unread(&self, _: Own, unit: &mut Unit<'_>, agent: &AgentId, generation: u32) -> Result<(), Fault> {
        unit.conn()
            .prepare_cached(
                "INSERT INTO agent_unread(agent_id, generation, read) VALUES (?1, ?2, 0)
                 ON CONFLICT(agent_id) DO UPDATE SET generation = excluded.generation, read = 0 WHERE agent_unread.generation <> excluded.generation",
            )
            .and_then(|mut st| st.execute(params![agent.as_str(), generation]))
            .map_err(fault)?;
        Ok(())
    }

    fn read_to_end(&self, _: Own, unit: &mut Unit<'_>, agent: &AgentId, generation: u32) -> Result<(), Fault> {
        unit.conn()
            .prepare_cached("UPDATE agent_unread SET read = 1 WHERE agent_id = ?1 AND generation = ?2")
            .and_then(|mut st| st.execute(params![agent.as_str(), generation]))
            .map_err(fault)?;
        Ok(())
    }

    fn watch(&self, _: Own, f: Box<dyn Fn(AgentsChanged) + Send + Sync>) {
        self.on_commit(move |tables| {
            if let Some(notice) = notice(tables) {
                f(notice);
            }
        });
    }
}

/// The one mapping from changed tables, and where their rows are, to `agents`' notice.
fn notice(tables: &[Changed<'_>]) -> Option<AgentsChanged> {
    let mut n = AgentsChanged::default();
    let mut any = false;
    for t in tables {
        match t.table.to_ascii_lowercase().as_str() {
            "agent" => n.agents = true,
            "machine_harness" => n.harnesses = true,
            "reminder" => n.reminders = true,
            _ => continue,
        }
        any = true;
        // An agent is in its project and its intent (none for a manager), as itself. A harness
        // of a machine and a reminder say everywhere.
        n.places.join(t.rows.places(|v| {
            let intent = match &v[1] {
                Some(i) => Some(IntentId::parse(i).ok()?),
                None => None,
            };
            Some(Place::intent(ProjectId::parse(v[0].as_deref()?).ok()?, intent).with(Within::Agent(AgentId::parse(v[2].as_deref()?).ok()?)))
        }));
    }
    any.then_some(n)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_time_comes_back_as_it_was_stored() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_micros(1_764_000_000_123_456);
        assert_eq!(parse_time("agent", &time(t)).unwrap(), t);
    }

    const A: &str = "0193a000-0000-7000-8000-00000000000a";
    const B: &str = "0193a000-0000-7000-8000-00000000000b";

    fn mid(s: &str) -> MachineId {
        MachineId::parse(s).unwrap()
    }

    /// A store of `agents`' tables alone, for machine A: every unit it opens writes owner A.
    fn store(dir: &std::path::Path) -> Sqlite {
        use workriver_store::{Schema, Version};
        let schema = Schema::new(vec![Version { tables: V1.to_vec(), step: v1 }]).unwrap();
        Sqlite::open(&dir.join("db.sqlite"), &mid(A), &schema).unwrap()
    }

    const O: Own = Own(());

    /// services.md 11.3 step 1: an agent's machine is its `machine_id`, not the `owner` of the
    /// unit that wrote it. A row of machine B written in a unit of machine A is B's for every
    /// read that names a machine.
    #[test]
    fn an_agents_machine_is_its_column_not_its_owner() {
        use crate::ids::Fresh;
        use workriver_unit::Backend;
        let dir = tempfile::TempDir::new().unwrap();
        let b = store(dir.path());
        let project = ProjectId::new();
        let m = crate::projects::Model { harness: "claude".into(), model: None };
        let a = super::super::new_agent(AgentId::new(), &mid(B), &project, None, Role::Manager, "manager", &m, "d".into(), By::Workriver);
        b.write(&Side::Machine(mid(A)), |u| b.insert_agent(O, u, &a)).unwrap();
        b.write(&Side::Machine(mid(A)), |u| b.update_agent(O, u, &Agent { state: AgentState::Idle, ..a.clone() })).unwrap();
        b.read(|v| {
            assert_eq!(b.agent(O, v, &a.id)?.unwrap().machine, mid(B));
            assert_eq!(b.in_states(O, v, &mid(B), &[AgentState::Idle])?.len(), 1);
            assert!(b.in_states(O, v, &mid(A), &[AgentState::Idle])?.is_empty());
            assert_eq!(b.open(O, v, &mid(B))?, vec![a.id.clone()]);
            assert!(b.open(O, v, &mid(A))?.is_empty());
            assert_eq!(b.managers(O, v, &mid(B))?.len(), 1);
            assert!(b.managers(O, v, &mid(A))?.is_empty());
            assert!(b.manager(O, v, &project, &mid(B))?.is_some());
            assert!(b.manager(O, v, &project, &mid(A))?.is_none());
            Ok::<_, Fault>(())
        })
        .unwrap();
    }

    /// The same for a harness row: its machine is its `machine_id`, whatever unit wrote it.
    #[test]
    fn a_harness_rows_machine_is_its_column_not_its_owner() {
        use workriver_unit::Backend;
        let dir = tempfile::TempDir::new().unwrap();
        let b = store(dir.path());
        let h = Harness {
            machine: mid(B),
            harness: "claude".into(),
            path: Some("/bin/claude".into()),
            version: None,
            models: None,
            seen_at: SystemTime::UNIX_EPOCH,
            passed_version: None,
            check_result: None,
            check_summary: None,
            checked_at: None,
            quota: Quota::Ok,
            quota_until: None,
            quota_seen_at: None,
        };
        b.write(&Side::Machine(mid(A)), |u| b.put_harness(O, u, &h)).unwrap();
        b.read(|v| {
            assert_eq!(b.harnesses(O, v, &mid(B))?, vec![h.clone()]);
            assert!(b.harnesses(O, v, &mid(A))?.is_empty());
            Ok::<_, Fault>(())
        })
        .unwrap();
    }

    #[test]
    fn the_hot_reads_use_an_index() {
        let conn = Connection::open_in_memory().unwrap();
        v1(&conn).unwrap();
        for sql in [
            format!("SELECT {AGENT_COLUMNS} FROM agent WHERE intent_id = ?1 ORDER BY created_at, id"),
            format!("SELECT {AGENT_COLUMNS} FROM agent WHERE machine_id = ?1 AND state IN (?2, ?3) ORDER BY created_at, id"),
            "SELECT id FROM agent WHERE machine_id = ?1 AND NOT (closed_generation IS generation AND close_outcome IS NOT NULL) ORDER BY created_at, id".to_string(),
            format!("SELECT {AGENT_COLUMNS} FROM agent WHERE machine_id = ?1 AND role = 'manager' ORDER BY created_at, id"),
        ] {
            let mut st = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let unbound = std::iter::repeat_n(Value::Null, st.parameter_count());
            let plan: Vec<String> = st.query_map(params_from_iter(unbound), |r| r.get(3)).unwrap().collect::<SqlResult<_>>().unwrap();
            assert!(!plan.iter().any(|p| p.starts_with("SCAN agent")), "{sql}: {plan:?}");
        }
    }
}
