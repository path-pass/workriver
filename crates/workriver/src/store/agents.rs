//! The SQLite adapter of `agents`' port, in the store (code.md 4.1 rule 2): what of `agents`
//! names SQL, a table or a column. It creates and registers `agent`, `machine_harness` and `reminder`,
//! each about one machine (data.md 2 and 6.2). An agent's machine is its `machine_id`, a
//! harness row's its `machine_id` (services.md 11.3 step 1).

use std::time::SystemTime;

use rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params, params_from_iter, types::Value};
use crate::store::{NOW, Sqlite, Table, Unit, View, broken, fault, id, one};
use workriver_unit::{Fault, FaultKind};

use crate::agents::store::{Agent, AgentState, By, Harness, HarnessError, Own, Port, Position, Reminder, ReminderKind, RoleScope, Stage, Start};
use crate::access::Role;
use crate::ids::{AgentId, IntentId, MachineId, ProjectId, TaskId};

const AGENT: Table = Table {
    name: "agent",
    columns: &[
        "id", "created_at", "updated_at", "project_id", "intent_id", "role", "machine_id", "name", "harness", "model", "dir", "runs_model", "runs_version", "session",
        "generation", "turn", "state", "state_since", "unusable_reason", "unusable_since", "started_by", "closed_generation", "close_outcome", "start_error",
        "launch_try", "blind_task_id", "ended_turn", "harness_error", "up_since", "short_runs",
    ],
    key: &["id"],
};
const MANAGER_MOVE: Table = Table {
    name: "manager_move",
    columns: &["agent_id", "next_generation", "old_machine_id"],
    key: &["agent_id", "next_generation"],
};
const MACHINE_HARNESS: Table = Table {
    name: "machine_harness",
    columns: &[
        "machine_id", "harness", "created_at", "updated_at", "path", "version", "models", "seen_at", "passed_version", "check_result", "check_summary", "checked_at",
        "quota_seen_at",
    ],
    key: &["machine_id", "harness"],
};
const REMINDER: Table = Table { name: "reminder", columns: &["subject_id", "kind", "stage", "idle_since", "created_at"], key: &["subject_id", "kind", "stage", "idle_since"] };

/// The tables `agents` registers at schema version 1.
pub const V1: &[Table] = &[AGENT, MANAGER_MOVE, MACHINE_HARNESS, REMINDER];

/// Schema version 1 of `agents`' tables.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE manager_move(
            agent_id TEXT NOT NULL, next_generation INTEGER NOT NULL, old_machine_id TEXT NOT NULL,
            PRIMARY KEY(agent_id, next_generation));
         CREATE TABLE agent(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, intent_id TEXT, role TEXT NOT NULL, machine_id TEXT, name TEXT NOT NULL, harness TEXT, model TEXT,
            dir TEXT, runs_model TEXT, runs_version TEXT, session TEXT, generation INTEGER NOT NULL, turn INTEGER NOT NULL,
            state TEXT NOT NULL, state_since TEXT NOT NULL, unusable_reason TEXT, unusable_since TEXT, started_by TEXT,
            closed_generation INTEGER, close_outcome TEXT, start_error TEXT, launch_try INTEGER, blind_task_id TEXT, ended_turn INTEGER, harness_error TEXT,
            up_since TEXT, short_runs INTEGER NOT NULL DEFAULT 0,
            CHECK (CASE WHEN generation = 0 THEN harness IS NULL AND dir IS NULL AND started_by IS NULL AND model IS NULL
                        ELSE harness IS NOT NULL AND dir IS NOT NULL AND started_by IS NOT NULL END),
            CHECK (CASE role WHEN 'manager' THEN intent_id IS NULL AND machine_id IS NOT NULL
                             WHEN 'teamlead' THEN intent_id IS NOT NULL AND (machine_id IS NULL) = (generation = 0)
                             ELSE intent_id IS NOT NULL AND machine_id IS NOT NULL AND generation > 0 END));
         CREATE INDEX agent_intent ON agent(intent_id, created_at, id);
         CREATE INDEX agent_project ON agent(project_id, created_at, id);
         CREATE INDEX agent_state ON agent(machine_id, state);
         CREATE UNIQUE INDEX agent_manager ON agent(project_id) WHERE role = 'manager';
         CREATE UNIQUE INDEX agent_teamlead ON agent(intent_id) WHERE role = 'teamlead';
         CREATE TABLE machine_harness(
            machine_id TEXT NOT NULL, harness TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            path TEXT, version TEXT, models TEXT, seen_at TEXT NOT NULL, passed_version TEXT, check_result TEXT, check_summary TEXT,
            checked_at TEXT, quota_seen_at TEXT,
            PRIMARY KEY (machine_id, harness));
         CREATE TABLE reminder(
            subject_id TEXT NOT NULL, kind TEXT NOT NULL, stage INTEGER NOT NULL, idle_since TEXT NOT NULL,
            created_at TEXT NOT NULL, PRIMARY KEY (subject_id, kind, stage, idle_since));
         CREATE TABLE agent_position(agent_id TEXT NOT NULL PRIMARY KEY, generation INTEGER NOT NULL, file TEXT NOT NULL, seq INTEGER NOT NULL);",
    )
}

/// A time as stored: RFC 3339, UTC, to the microsecond.
fn time(t: SystemTime) -> String {
    humantime::format_rfc3339_micros(t).to_string()
}

fn parse_time(table: &str, s: &str) -> Result<SystemTime, Fault> {
    humantime::parse_rfc3339(s).map_err(|_| broken(table, "a time that is not RFC 3339"))
}

fn state_text(s: AgentState) -> &'static str {
    match s {
        AgentState::Starting => "starting",
        AgentState::Idle => "idle",
        AgentState::Working => "working",
        AgentState::Blocked => "blocked",
        AgentState::Lost => "lost",
        AgentState::Stopped => "stopped",
        AgentState::Closed => "closed",
    }
}

/// The state `t` spells; none for a spelling no state has.
fn state_of(t: &str) -> Option<AgentState> {
    Some(match t {
        "starting" => AgentState::Starting,
        "idle" => AgentState::Idle,
        "working" => AgentState::Working,
        "blocked" => AgentState::Blocked,
        "lost" => AgentState::Lost,
        "stopped" => AgentState::Stopped,
        "closed" => AgentState::Closed,
        _ => return None,
    })
}

const ESCALATED: &str = "SELECT r.subject_id FROM json_each(?1) j CROSS JOIN reminder r
     WHERE r.subject_id = j.value AND r.kind = 'task' AND r.stage = 2";

/// No row is deleted (data.md 1): one that is over has its stage negative.
const END_REMINDERS: &str = "UPDATE reminder SET stage = -stage WHERE subject_id IN (SELECT value FROM json_each(?1)) AND stage > 0";

fn on_machines_sql() -> String {
    format!("SELECT {AGENT_COLUMNS} FROM agent WHERE machine_id IN (SELECT value FROM json_each(?1)) AND state IN (SELECT value FROM json_each(?2)) ORDER BY created_at, id")
}

/// A reminder's `kind` column.
fn kind_text(k: ReminderKind) -> &'static str {
    match k {
        ReminderKind::Task(_) => "task",
        ReminderKind::Lead(_) => "lead",
        ReminderKind::Free => "free",
    }
}

/// A reminder's `stage` column: 1 or 2; a free worker's one reminder is its first.
fn stage_no(k: ReminderKind) -> u32 {
    match k {
        ReminderKind::Task(Stage::First) | ReminderKind::Lead(Stage::First) | ReminderKind::Free => 1,
        ReminderKind::Task(Stage::Second) | ReminderKind::Lead(Stage::Second) => 2,
    }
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
        By::Agent { agent } => agent.to_string(),
    }
}

fn by(table: &str, s: &str) -> Result<By, Fault> {
    Ok(match s {
        "human" => By::Human,
        "workriver" => By::Workriver,
        a => By::Agent { agent: id(table, a, AgentId::parse)? },
    })
}

// --- agent ---

const NAME_TAKEN: &str = "SELECT EXISTS(SELECT 1 FROM agent WHERE intent_id = ?1 AND name = ?2)";

const AGENT_COLUMNS: &str = "id, machine_id, project_id, intent_id, role, name, harness, model, dir, runs_model, runs_version, session, generation, turn, state, state_since, unusable_reason, unusable_since, started_by, closed_generation, close_outcome, start_error, launch_try, blind_task_id, ended_turn, harness_error, up_since, short_runs";

struct AgentRow(Vec<Value>);

fn agent_row(r: &Row<'_>) -> SqlResult<AgentRow> {
    (0..28).map(|i| r.get::<_, Value>(i)).collect::<SqlResult<Vec<_>>>().map(AgentRow)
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
    let state = state_of(&state).ok_or_else(|| broken(T, "a state"))?;
    // A role and what it serves are one fact (data.md 6.1).
    let intent = opt_text(T, &v[3])?.map(|i| id(T, &i, IntentId::parse)).transpose()?;
    let scope = match (text(T, &v[4])?.as_str(), intent) {
        ("manager", None) => RoleScope::Manager,
        ("teamlead", Some(i)) => RoleScope::Teamlead(i),
        ("worker", Some(i)) => RoleScope::Worker(i),
        ("manager" | "teamlead" | "worker", _) => return Err(broken(T, "a role with another's scope")),
        _ => return Err(broken(T, "a role")),
    };
    let machine = opt_text(T, &v[1])?.map(|m| MachineId::parse(&m).map_err(|_| broken(T, "a machine that is not one"))).transpose()?;
    let generation = u32_of(T, int(T, &v[12])?)?;
    // The start is one fact: its columns are all there or none (data.md 6.1). That there is none
    // only at generation 0, and a role's machine as `Agent::machine` says, the table holds.
    let start = match (opt_text(T, &v[6])?, opt_text(T, &v[7])?, opt_text(T, &v[8])?, opt_text(T, &v[18])?) {
        (Some(harness), model, Some(dir), Some(started_by)) => Some(Start { harness, model, dir, started_by: by(T, &started_by)? }),
        (None, None, None, None) => None,
        _ => return Err(broken(T, "a start with some of its columns")),
    };
    Ok(Agent {
        id: id(T, &text(T, &v[0])?, AgentId::parse)?,
        machine,
        project: id(T, &text(T, &v[2])?, ProjectId::parse)?,
        scope,
        name: text(T, &v[5])?,
        start,
        runs_model: opt_text(T, &v[9])?,
        runs_version: opt_text(T, &v[10])?,
        session: opt_text(T, &v[11])?,
        generation,
        turn: u32_of(T, int(T, &v[13])?)?,
        state,
        state_since: parse_time(T, &text(T, &v[15])?)?,
        unusable_reason: opt_text(T, &v[16])?,
        unusable_since: opt_text(T, &v[17])?.map(|t| parse_time(T, &t)).transpose()?,
        closed_generation: opt_int(T, &v[19])?.map(|g| u32_of(T, g)).transpose()?,
        close_outcome: opt_text(T, &v[20])?,
        start_error: opt_text(T, &v[21])?,
        harness_error: match opt_text(T, &v[25])?.as_deref() {
            None => None,
            Some("not_added") => Some(HarnessError::NotAdded),
            Some("cannot_run") => Some(HarnessError::CannotRun),
            _ => return Err(broken(T, "unknown harness error")),
        },
        launch_try: opt_int(T, &v[22])?,
        blind: opt_text(T, &v[23])?.map(|t| id(T, &t, TaskId::parse)).transpose()?,
        ended_turn: opt_int(T, &v[24])?.map(|t| u32_of(T, t)).transpose()?,
        up_since: opt_text(T, &v[26])?.map(|t| parse_time(T, &t)).transpose()?,
        short_runs: u32_of(T, int(T, &v[27])?)?,
    })
}

fn agents(view: &View<'_>, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Agent>, Fault> {
    let mut st = view.conn().prepare_cached(sql).map_err(fault)?;
    let rows = st.query_map(args, agent_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
    rows.into_iter().map(agent).collect()
}

fn first_agent(view: &View<'_>, sql: &str, args: impl rusqlite::Params) -> Result<Option<Agent>, Fault> {
    view.conn().query_row(sql, args, agent_row).optional().map_err(fault)?.map(agent).transpose()
}

// --- machine_harness ---

const HARNESS_COLUMNS: &str = "machine_id, harness, path, version, models, seen_at, passed_version, check_result, check_summary, checked_at, quota_seen_at";

fn harness_row(r: &Row<'_>) -> SqlResult<Vec<Value>> {
    (0..11).map(|i| r.get::<_, Value>(i)).collect()
}

fn harness(v: Vec<Value>) -> Result<Harness, Fault> {
    const T: &str = "machine_harness";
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
        quota_seen_at: opt_text(T, &v[10])?.map(|t| parse_time(T, &t)).transpose()?,
    })
}

/// `?` placeholders for `n` values after the first `from - 1`.
fn marks(from: usize, n: usize) -> String {
    (from..from + n).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ")
}

fn harness_error(e: HarnessError) -> &'static str {
    match e {
        HarnessError::NotAdded => "not_added",
        HarnessError::CannotRun => "cannot_run",
    }
}

impl Port for Sqlite {
    fn move_role(&self, _: Own, unit: &mut Unit<'_>, id: &AgentId, next: u32, old: &MachineId, target: &MachineId) -> Result<(), Fault> {
        unit.conn().execute(
            "INSERT INTO manager_move(agent_id,next_generation,old_machine_id) VALUES(?1,?2,?3)
             ON CONFLICT(agent_id,next_generation) DO NOTHING", params![id.as_str(), next, old.as_str()]).map_err(fault)?;
        let n = unit.conn().execute(
            &format!("UPDATE agent SET machine_id=?2, session=NULL, updated_at={NOW} WHERE id=?1"),
            params![id.as_str(), target.as_str()]).map_err(fault)?;
        one(n, "agent")
    }

    fn before_move(&self, _: Own, view: &View<'_>, id: &AgentId, generation: u32) -> Result<Option<MachineId>, Fault> {
        let old: Option<String> = view.conn().query_row(
            "SELECT old_machine_id FROM manager_move WHERE agent_id=?1 AND next_generation>?2 ORDER BY next_generation LIMIT 1",
            params![id.as_str(), generation], |r| r.get(0)).optional().map_err(fault)?;
        old.map(|m| MachineId::parse(&m).map_err(|_| broken("manager_move", "invalid machine"))).transpose()
    }

    fn insert_agent(&self, _: Own, unit: &mut Unit<'_>, a: &Agent) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO agent(id, created_at, updated_at, project_id, intent_id, role, name, harness, model, dir, runs_model, runs_version, session,
                        generation, turn, state, state_since, unusable_reason, unusable_since, started_by, closed_generation, close_outcome, start_error, launch_try,
                        blind_task_id, ended_turn, machine_id, harness_error, up_since, short_runs)
                     VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28)"
                ),
                params![
                    a.id.as_str(),
                    a.project.as_str(),
                    a.intent().map(|i| i.as_str()),
                    role_text(a.role()),
                    a.name,
                    a.start.as_ref().map(|s| s.harness.as_str()),
                    a.start.as_ref().and_then(|s| s.model.as_deref()),
                    a.start.as_ref().map(|s| s.dir.as_str()),
                    a.runs_model,
                    a.runs_version,
                    a.session,
                    a.generation,
                    a.turn,
                    state_text(a.state),
                    time(a.state_since),
                    a.unusable_reason,
                    a.unusable_since.map(time),
                    a.start.as_ref().map(|s| by_text(&s.started_by)),
                    a.closed_generation,
                    a.close_outcome,
                    a.start_error,
                    a.launch_try,
                    a.blind.as_ref().map(|t| t.as_str()),
                    a.ended_turn,
                    a.machine.as_ref().map(|m| m.as_str()),
                    a.harness_error.map(harness_error),
                    a.up_since.map(time),
                    a.short_runs,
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
                        generation = ?9, turn = ?10, state = ?11, state_since = ?12, unusable_reason = ?13, unusable_since = ?14, started_by = ?15,
                        closed_generation = ?16, close_outcome = ?17, start_error = ?18, launch_try = ?19, ended_turn = ?20,
                        machine_id = coalesce(machine_id, ?21), harness_error = ?22, up_since = ?23, short_runs = ?24
                     WHERE id = ?1"
                ),
                params![
                    a.id.as_str(),
                    a.name,
                    a.start.as_ref().map(|s| s.harness.as_str()),
                    a.start.as_ref().and_then(|s| s.model.as_deref()),
                    a.start.as_ref().map(|s| s.dir.as_str()),
                    a.runs_model,
                    a.runs_version,
                    a.session,
                    a.generation,
                    a.turn,
                    state_text(a.state),
                    time(a.state_since),
                    a.unusable_reason,
                    a.unusable_since.map(time),
                    a.start.as_ref().map(|s| by_text(&s.started_by)),
                    a.closed_generation,
                    a.close_outcome,
                    a.start_error,
                    a.launch_try,
                    a.ended_turn,
                    a.machine.as_ref().map(|m| m.as_str()),
                    a.harness_error.map(harness_error),
                    a.up_since.map(time),
                    a.short_runs,
                ],
            )
            .map_err(fault)?;
        one(n, "agent")
    }

    fn agent(&self, _: Own, view: &View<'_>, id: &AgentId) -> Result<Option<Agent>, Fault> {
        first_agent(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE id = ?1"), [id.as_str()])
    }

    fn agents_in(&self, _: Own, view: &View<'_>, ids: &[AgentId]) -> Result<Vec<Agent>, Fault> {
        let list = serde_json::Value::from(ids.iter().map(AgentId::to_string).collect::<Vec<_>>()).to_string();
        agents(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE id IN (SELECT value FROM json_each(?1))"), [list])
    }

    fn managers_of(&self, _: Own, view: &View<'_>, projects: &[ProjectId]) -> Result<Vec<Agent>, Fault> {
        agents(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE role = 'manager' AND project_id IN (SELECT value FROM json_each(?1))"), [super::json(projects)])
    }

    fn teamleads_of(&self, _: Own, view: &View<'_>, intents: &[IntentId]) -> Result<Vec<Agent>, Fault> {
        agents(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE role = 'teamlead' AND intent_id IN (SELECT value FROM json_each(?1))"), [super::json(intents)])
    }

    fn agents_of(&self, _: Own, view: &View<'_>, intent: &IntentId) -> Result<Vec<Agent>, Fault> {
        agents(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE intent_id = ?1 ORDER BY created_at, id"), [intent.as_str()])
    }

    fn name_taken(&self, _: Own, view: &View<'_>, intent: &IntentId, name: &str) -> Result<bool, Fault> {
        view.conn().query_row(NAME_TAKEN, params![intent.as_str(), name], |r| r.get(0)).map_err(fault)
    }

    fn in_states(&self, _: Own, view: &View<'_>, machine: &MachineId, states: &[AgentState]) -> Result<Vec<Agent>, Fault> {
        if states.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!("SELECT {AGENT_COLUMNS} FROM agent WHERE machine_id = ?1 AND state IN ({}) ORDER BY created_at, id", marks(2, states.len()));
        let args = std::iter::once(machine.to_string()).chain(states.iter().map(|s| state_text(*s).to_string()));
        agents(view, &sql, params_from_iter(args))
    }

    fn unusable_for(&self, _: Own, view: &View<'_>, reason: &str) -> Result<Vec<Agent>, Fault> {
        agents(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE unusable_reason = ?1 AND state <> 'closed' ORDER BY created_at, id"), params![reason])
    }

    fn open(&self, _: Own, view: &View<'_>, machine: &MachineId) -> Result<Vec<AgentId>, Fault> {
        let mut st = view
            .conn()
            .prepare_cached("SELECT id FROM agent WHERE machine_id = ?1 AND closed_generation IS NOT generation ORDER BY created_at, id")
            .map_err(fault)?;
        let ids = st.query_map([machine.as_str()], |r| r.get::<_, String>(0)).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        ids.iter().map(|a| id("agent", a, AgentId::parse)).collect()
    }

    fn managers(&self, _: Own, view: &View<'_>, machine: &MachineId) -> Result<Vec<Agent>, Fault> {
        agents(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE machine_id = ?1 AND role = 'manager' ORDER BY created_at, id"), [machine.as_str()])
    }

    fn role(&self, _: Own, view: &View<'_>, project: &ProjectId, intent: Option<&IntentId>) -> Result<Option<Agent>, Fault> {
        match intent {
            None => first_agent(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE project_id = ?1 AND role = 'manager'"), [project.as_str()]),
            Some(i) => first_agent(view, &format!("SELECT {AGENT_COLUMNS} FROM agent WHERE intent_id = ?1 AND role = 'teamlead'"), [i.as_str()]),
        }
    }

    fn agents(&self, _: Own, view: &View<'_>, project: &ProjectId, intent: Option<&IntentId>, closed: bool) -> Result<Vec<Agent>, Fault> {
        let (column, of) = match intent {
            Some(i) => ("intent_id", i.as_str()),
            None => ("project_id", project.as_str()),
        };
        let life = if closed { "state = 'closed'" } else { "state <> 'closed'" };
        let sql = format!("SELECT {AGENT_COLUMNS} FROM agent WHERE {column} = ?1 AND {life} ORDER BY created_at, id");
        let mut st = view.conn().prepare_cached(&sql).map_err(fault)?;
        let rows = st.query_map([of], agent_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(agent).collect()
    }

    fn put_harness(&self, _: Own, unit: &mut Unit<'_>, h: &Harness) -> Result<(), Fault> {
        let values = params![
            h.machine.as_str(),
            h.harness,
            h.path,
            h.version,
            h.models,
            time(h.seen_at),
            h.passed_version,
            h.check_result,
            h.check_summary,
            h.checked_at.map(time),
            h.quota_seen_at.map(time),
        ];
        let n = unit
            .conn()
            .execute(
                &format!(
                    "UPDATE machine_harness SET updated_at = {NOW}, path = ?3, version = ?4, models = ?5, seen_at = ?6, passed_version = ?7, check_result = ?8,
                        check_summary = ?9, checked_at = ?10, quota_seen_at = ?11
                     WHERE machine_id = ?1 AND harness = ?2"
                ),
                values,
            )
            .map_err(fault)?;
        if n == 0 {
            unit.conn()
                .execute(
                    &format!(
                        "INSERT INTO machine_harness(machine_id, harness, created_at, updated_at, path, version, models, seen_at, passed_version, check_result,
                            check_summary, checked_at, quota_seen_at)
                         VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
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

    fn reminded(&self, _: Own, view: &View<'_>, subject: &str, kind: ReminderKind) -> Result<bool, Fault> {
        let found = view
            .conn()
            .query_row(
                "SELECT 1 FROM reminder WHERE subject_id = ?1 AND kind = ?2 AND stage = ?3 LIMIT 1",
                params![subject, kind_text(kind), stage_no(kind)],
                |_| Ok(()),
            )
            .optional()
            .map_err(fault)?;
        Ok(found.is_some())
    }

    fn escalated(&self, _: Own, view: &View<'_>, tasks: &[TaskId]) -> Result<Vec<TaskId>, Fault> {
        let mut st = view.conn().prepare_cached(ESCALATED).map_err(fault)?;
        let ids = st.query_map([super::json(tasks)], |r| r.get::<_, String>(0)).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        ids.iter().map(|t| id("reminder", t, TaskId::parse)).collect()
    }

    fn on_machines(&self, _: Own, view: &View<'_>, machines: &[MachineId], states: &[AgentState]) -> Result<Vec<Agent>, Fault> {
        agents(view, &on_machines_sql(), [super::json(machines), super::json(&states.iter().map(|s| state_text(*s)).collect::<Vec<_>>())])
    }

    fn end_reminders(&self, _: Own, unit: &mut Unit<'_>, subjects: &[String]) -> Result<(), Fault> {
        unit.conn().execute(END_REMINDERS, [super::json(subjects)]).map(drop).map_err(fault)
    }

    fn put_reminder(&self, _: Own, unit: &mut Unit<'_>, r: &Reminder) -> Result<(), Fault> {
        // One that is over and of the same idle period stands again: were there two, ending the
        // second would meet the first's key and fail the write of somebody's message.
        let again = unit
            .conn()
            .execute(
                "UPDATE reminder SET stage = -stage WHERE subject_id = ?1 AND kind = ?2 AND stage = -?3 AND idle_since = ?4",
                params![r.subject, kind_text(r.kind), stage_no(r.kind), time(r.idle_since)],
            )
            .map_err(fault)?;
        if again > 0 {
            return Ok(());
        }
        unit.conn()
            .execute(
                &format!("INSERT INTO reminder(subject_id, kind, stage, idle_since, created_at) VALUES (?1, ?2, ?3, ?4, {NOW})"),
                params![r.subject, kind_text(r.kind), stage_no(r.kind), time(r.idle_since)],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn position(&self, _: Own, view: &View<'_>, agent: &AgentId) -> Result<Option<Position>, Fault> {
        view.conn()
            .prepare_cached("SELECT generation, file, seq FROM agent_position WHERE agent_id = ?1")
            .and_then(|mut st| st.query_row(params![agent.as_str()], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))).optional())
            .map_err(fault)?
            .map(|(g, file, s)| {
                let bad = |what| broken("agent_position", what);
                Ok(Position { generation: u32::try_from(g).map_err(|_| bad("a generation"))?, file, seq: u64::try_from(s).map_err(|_| bad("a seq"))? })
            })
            .transpose()
    }

    fn put_position(&self, _: Own, unit: &mut Unit<'_>, agent: &AgentId, p: &Position) -> Result<(), Fault> {
        let seq = i64::try_from(p.seq).map_err(|_| Fault::new(FaultKind::Refused, format!("an event position {} past what is stored", p.seq)))?;
        unit.conn()
            .prepare_cached(
                "INSERT INTO agent_position(agent_id, generation, file, seq) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(agent_id) DO UPDATE SET generation = excluded.generation, file = excluded.file, seq = excluded.seq",
            )
            .and_then(|mut st| st.execute(params![agent.as_str(), p.generation, p.file, seq]))
            .map_err(fault)?;
        Ok(())
    }

    fn watch(&self, _: Own, f: Box<dyn Fn() + Send + Sync>) {
        self.on_commit(move |tables, _| {
            if Table::any_changed(V1, tables) {
                f();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn every_state_reads_back_as_it_is_spelled() {
        for s in AgentState::ALL {
            assert_eq!(state_of(state_text(s)), Some(s));
        }
        assert_eq!(state_of("dreaming"), None, "a spelling no state has is a read error");
    }

    #[test]
    fn a_time_comes_back_as_it_was_stored() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_micros(1_764_000_000_123_456);
        assert_eq!(parse_time("agent", &time(t)).unwrap(), t);
    }

    #[test]
    fn the_hot_reads_use_an_index() {
        let conn = Connection::open_in_memory().unwrap();
        v1(&conn).unwrap();
        for sql in [
            NAME_TAKEN.to_string(),
            ESCALATED.to_string(),
            on_machines_sql(),
            format!("SELECT {AGENT_COLUMNS} FROM agent WHERE intent_id = ?1 ORDER BY created_at, id"),
            format!("SELECT {AGENT_COLUMNS} FROM agent WHERE machine_id = ?1 AND state IN (?2, ?3) ORDER BY created_at, id"),
            "SELECT id FROM agent WHERE machine_id = ?1 AND closed_generation IS NOT generation ORDER BY created_at, id".to_string(),
            format!("SELECT {AGENT_COLUMNS} FROM agent WHERE machine_id = ?1 AND role = 'manager' ORDER BY created_at, id"),
        ] {
            let mut st = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
            let unbound = std::iter::repeat_n(Value::Null, st.parameter_count());
            let plan: Vec<String> = st.query_map(params_from_iter(unbound), |r| r.get(3)).unwrap().collect::<SqlResult<_>>().unwrap();
            assert!(!plan.iter().any(|p| p.starts_with("SCAN agent") || p.starts_with("SCAN r")), "{sql}: {plan:?}");
        }
    }
}
