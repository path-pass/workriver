//! The SQLite adapter of `projects`' port, in the store (code.md 4.1 rule 2): what of
//! `projects` names SQL, a table or a column. It creates and registers the project stream's tables `machine`,
//! `project`, `repository`, `todo` and `project_rules` (data.md 6.1).

use rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params};
use crate::store::{NOW, Sqlite, Table, Unit, View, broken, fault, id, one};
use workriver_unit::Fault;

use crate::projects::store::{AddedBy, Audience, Machine, MachineState, MergeYes, Model, Own, Port, Project, ProjectState, Repository, RepositoryState, Rules, RulesState, Size, Source, Suggested, Todo, TodoState};
use crate::ids::{AgentId, IntentId, MachineId, MessageId, ProjectId, RepositoryId, RulesId, TodoId};

const MACHINE: Table = Table {
    name: "machine",
    columns: &["id", "created_at", "updated_at", "name", "state", "command_table", "service_start", "local", "command_seq", "command_mark", "command_outcome", "heard_at", "version"],
    key: &["id"],
};
const PROJECT_V1: Table = Table {
    name: "project",
    columns: &["id", "created_at", "updated_at", "title", "state", "manager_harness", "manager_model", "lead_harness", "lead_model", "start_try"],
    key: &["id"],
};
/// `project` from schema version 3 on.
const PROJECT: Table = Table {
    name: "project",
    columns: &["id", "created_at", "updated_at", "title", "state", "manager_harness", "manager_model", "lead_harness", "lead_model", "start_try", "merge_yes"],
    key: &["id"],
};
const REPOSITORY: Table = Table {
    name: "repository",
    columns: &["id", "created_at", "updated_at", "project_id", "name", "source_kind", "source", "source_machine", "state"],
    key: &["id"],
};
const TODO: Table = Table {
    name: "todo",
    columns: &["id", "created_at", "updated_at", "project_id", "title", "text", "size", "rank", "added_by", "state", "intent_id"],
    key: &["id"],
};
const PROJECT_RULES: Table = Table {
    name: "project_rules",
    columns: &["id", "created_at", "updated_at", "project_id", "audience", "no", "text", "state", "agent_id", "message_id"],
    key: &["id"],
};

/// The version of the machine service that was last connected on the data service's own computer,
/// in a database of any version this program knows.
pub(super) fn last_version(conn: &rusqlite::Connection) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT version FROM machine WHERE local = 1", [], |r| r.get(0)).optional().map(Option::flatten)
}

/// The tables `projects` registers at schema version 1.
pub const V1: &[Table] = &[MACHINE, PROJECT_V1, REPOSITORY, TODO];

/// The tables at schema version 2.
pub const V2: &[Table] = &[MACHINE, PROJECT_V1, REPOSITORY, TODO, PROJECT_RULES];

/// The tables as they are now, at schema version 3: whose commits [`Port::watch`] tells of.
pub const TABLES: &[Table] = &[MACHINE, PROJECT, REPOSITORY, TODO, PROJECT_RULES];

/// Schema version 2 of `projects`' tables: a project's rules.
pub fn v2(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE project_rules(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, audience TEXT NOT NULL CHECK (audience IN ('everyone', 'leads', 'manager')),
            no INTEGER NOT NULL, text TEXT NOT NULL,
            state TEXT NOT NULL CHECK (state IN ('proposed', 'in_force', 'past', 'declined', 'outdated')),
            agent_id TEXT, message_id TEXT,
            UNIQUE (project_id, audience, no),
            CHECK ((agent_id IS NULL) = (message_id IS NULL)));
         CREATE UNIQUE INDEX project_rules_in_force ON project_rules(project_id, audience) WHERE state = 'in_force';
         CREATE UNIQUE INDEX project_rules_proposed ON project_rules(project_id, audience) WHERE state = 'proposed';",
    )
}

/// Schema version 1 of `projects`' tables.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE machine(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            name TEXT NOT NULL, state TEXT NOT NULL, command_table TEXT, service_start TEXT, local INTEGER NOT NULL DEFAULT 0,
            command_seq INTEGER NOT NULL DEFAULT 0, command_mark TEXT, command_outcome TEXT, heard_at TEXT, version TEXT);
         CREATE UNIQUE INDEX local_machine ON machine(local) WHERE local = 1;
         CREATE TABLE project(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            title TEXT NOT NULL, state TEXT NOT NULL,
            manager_harness TEXT NOT NULL, manager_model TEXT, lead_harness TEXT NOT NULL, lead_model TEXT,
            start_try INTEGER NOT NULL);
         CREATE TABLE repository(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, name TEXT NOT NULL,
            source_kind TEXT NOT NULL, source TEXT NOT NULL, source_machine TEXT, state TEXT NOT NULL);
         CREATE UNIQUE INDEX repository_name ON repository(project_id, name);
         CREATE TABLE todo(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, title TEXT NOT NULL, text TEXT NOT NULL, size TEXT,
            rank INTEGER NOT NULL, added_by TEXT NOT NULL, state TEXT NOT NULL, intent_id TEXT,
            CHECK ((state = 'started') = (intent_id IS NOT NULL)));
         CREATE INDEX todo_open ON todo(project_id, rank, id) WHERE state = 'open';
         CREATE INDEX todo_state ON todo(project_id, state, updated_at, id);",
    )
}

/// Schema version 3 of `projects`' tables: whose yes a merge in a project needs. It is the user's
/// in every project there is.
pub fn v3(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch("ALTER TABLE project ADD COLUMN merge_yes TEXT NOT NULL DEFAULT 'user' CHECK (merge_yes IN ('user', 'none'))")
}

/// A row that is not a record `projects` writes.
/// One update of one row that must be here.
fn machine_id(table: &str, s: String) -> Result<MachineId, Fault> {
    MachineId::parse(&s).map_err(|_| broken(table, "a machine id not in its canonical spelling"))
}

// --- project ---

const PROJECT_COLUMNS: &str = "id, title, state, manager_harness, manager_model, lead_harness, lead_model, start_try, merge_yes";

type ProjectRow = (String, String, String, String, Option<String>, String, Option<String>, i64, String);

fn project_row(r: &Row<'_>) -> SqlResult<ProjectRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?))
}

fn project(row: ProjectRow) -> Result<Project, Fault> {
    let (id_, title, state, manager_harness, manager_model, lead_harness, lead_model, start_try, merge_yes) = row;
    let state = match state.as_str() {
        "open" => ProjectState::Open,
        "archived" => ProjectState::Archived,
        _ => return Err(broken("project", "a state")),
    };
    let merge_yes = match merge_yes.as_str() {
        "user" => MergeYes::User,
        "none" => MergeYes::None,
        _ => return Err(broken("project", "whose yes a merge needs")),
    };
    Ok(Project {
        id: id("project", &id_, ProjectId::parse)?,
        title,
        state,
        manager: Model { harness: manager_harness, model: manager_model },
        lead: Model { harness: lead_harness, model: lead_model },
        start_try,
        merge_yes,
    })
}

fn whose_yes(y: MergeYes) -> &'static str {
    match y {
        MergeYes::User => "user",
        MergeYes::None => "none",
    }
}

fn project_state(s: ProjectState) -> &'static str {
    match s {
        ProjectState::Open => "open",
        ProjectState::Archived => "archived",
    }
}

// --- project_rules ---

const RULES_COLUMNS: &str = "id, project_id, audience, no, text, state, agent_id, message_id, updated_at";

/// The texts that stand, in force and suggested. One read for each state: `state IN (…)` takes
/// neither state's index and goes through the project's whole history.
fn standing_sql() -> String {
    let of = |state| format!("SELECT {RULES_COLUMNS} FROM project_rules WHERE project_id = ?1 AND state = '{state}'");
    format!("{} UNION ALL {}", of("in_force"), of("proposed"))
}

type RulesRow = (String, String, String, i64, String, String, Option<String>, Option<String>, String);

fn rules_row(r: &Row<'_>) -> SqlResult<RulesRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?))
}

fn rules(row: RulesRow) -> Result<Rules, Fault> {
    let (id_, project, of, no, text, state, agent, message, updated_at) = row;
    let of = match of.as_str() {
        "everyone" => Audience::Everyone,
        "leads" => Audience::Leads,
        "manager" => Audience::Manager,
        _ => return Err(broken("project_rules", "an audience")),
    };
    let state = match state.as_str() {
        "proposed" => RulesState::Proposed,
        "in_force" => RulesState::InForce,
        "past" => RulesState::Past,
        "declined" => RulesState::Declined,
        "outdated" => RulesState::Outdated,
        _ => return Err(broken("project_rules", "a state")),
    };
    let suggested = agent
        .zip(message)
        .map(|(a, m)| Ok::<_, Fault>(Suggested { agent: id("project_rules", &a, AgentId::parse)?, message: id("project_rules", &m, MessageId::parse)? }))
        .transpose()?;
    Ok(Rules { id: id("project_rules", &id_, RulesId::parse)?, project: id("project_rules", &project, ProjectId::parse)?, audience: of, no, text, state, suggested, updated_at })
}

fn audience(a: Audience) -> &'static str {
    match a {
        Audience::Everyone => "everyone",
        Audience::Leads => "leads",
        Audience::Manager => "manager",
    }
}

fn rules_state(s: RulesState) -> &'static str {
    match s {
        RulesState::Proposed => "proposed",
        RulesState::InForce => "in_force",
        RulesState::Past => "past",
        RulesState::Declined => "declined",
        RulesState::Outdated => "outdated",
    }
}

// --- repository ---

const REPOSITORY_COLUMNS: &str = "id, project_id, name, source_kind, source, source_machine, state";

type RepositoryRow = (String, String, String, String, String, Option<String>, String);

fn repository_row(r: &Row<'_>) -> SqlResult<RepositoryRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
}

fn repository(row: RepositoryRow) -> Result<Repository, Fault> {
    let (id_, project, name, kind, source, source_machine, state) = row;
    let source = match (kind.as_str(), source_machine) {
        ("remote", None) => Source::Remote { url: source },
        ("local", Some(m)) => Source::Local { path: source, machine: machine_id("repository", m)? },
        _ => return Err(broken("repository", "a source")),
    };
    let state = match state.as_str() {
        "active" => RepositoryState::Active,
        "removed" => RepositoryState::Removed,
        _ => return Err(broken("repository", "a state")),
    };
    // A stored name or source that W3 would refuse is damage: it would become a path.
    if crate::projects::bad_name(&name).is_some() {
        return Err(broken("repository", "a name"));
    }
    if crate::projects::bad_source(&source).is_some() {
        return Err(broken("repository", "a source"));
    }
    Ok(Repository { id: id("repository", &id_, RepositoryId::parse)?, project: id("repository", &project, ProjectId::parse)?, name, source, state })
}

fn source(s: &Source) -> (&'static str, &str, Option<&str>) {
    match s {
        Source::Remote { url } => ("remote", url, None),
        Source::Local { path, machine } => ("local", path, Some(machine.as_str())),
    }
}

fn repository_state(s: RepositoryState) -> &'static str {
    match s {
        RepositoryState::Active => "active",
        RepositoryState::Removed => "removed",
    }
}

// --- machine ---

fn machine(row: (String, String, String, Option<String>, Option<String>, bool, Option<String>, Option<String>)) -> Result<Machine, Fault> {
    let (id_, name, state, command_table, service_start, local, heard_at, version) = row;
    let heard_at = heard_at.map(|t| humantime::parse_rfc3339(&t).map_err(|_| broken("machine", "a time"))).transpose()?;
    let state = match state.as_str() {
        "active" => MachineState::Active,
        "removed" => MachineState::Removed,
        _ => return Err(broken("machine", "a state")),
    };
    Ok(Machine { id: machine_id("machine", id_)?, name, state, command_table, service_start, local, heard_at, version })
}

fn machine_state(s: MachineState) -> &'static str {
    match s {
        MachineState::Active => "active",
        MachineState::Removed => "removed",
    }
}

// --- todo ---

const TODO_COLUMNS: &str = "id, project_id, title, text, size, rank, added_by, state, intent_id, created_at, updated_at";

type TodoRow = (String, String, String, String, Option<String>, i64, String, String, Option<String>, String, String);

fn todo_row(r: &Row<'_>) -> SqlResult<TodoRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?))
}

fn todo(row: TodoRow) -> Result<Todo, Fault> {
    const T: &str = "todo";
    let (id_, project, title, text, size, rank, added_by, state, intent, created_at, updated_at) = row;
    let state = match state.as_str() {
        "open" => TodoState::Open,
        "started" => TodoState::Started,
        "archived" => TodoState::Archived,
        _ => return Err(broken(T, "a state")),
    };
    let size = size.map(|s| Size::parse(&s).ok_or_else(|| broken(T, "a size"))).transpose()?;
    let added_by = match added_by.as_str() {
        "human" => AddedBy::Human,
        a => AddedBy::Agent(AgentId::parse(a).map_err(|_| broken(T, "an author that is neither the user nor an agent"))?),
    };
    let intent = intent.map(|i| id(T, &i, IntentId::parse)).transpose()?;
    Ok(Todo { id: id(T, &id_, TodoId::parse)?, project: id(T, &project, ProjectId::parse)?, title, text, size, rank, added_by, state, intent, created_at, updated_at })
}

fn todo_state(s: TodoState) -> &'static str {
    match s {
        TodoState::Open => "open",
        TodoState::Started => "started",
        TodoState::Archived => "archived",
    }
}

fn added_by(a: &AddedBy) -> &str {
    match a {
        AddedBy::Human => "human",
        AddedBy::Agent(id) => id.as_str(),
    }
}

/// A project's to-dos of one state: by rank, then id (`todo_open`), or newest first (by when
/// each was last written, then id, both descending: `todo_state`, backwards).
fn todos_in(view: &View<'_>, sql: &str, project: &ProjectId) -> Result<Vec<Todo>, Fault> {
    let mut st = view.conn().prepare_cached(sql).map_err(fault)?;
    let rows = st.query_map([project.as_str()], todo_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
    rows.into_iter().map(todo).collect()
}

impl Port for Sqlite {
    fn insert_project(&self, _: Own, unit: &mut Unit<'_>, p: &Project) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO project(id, created_at, updated_at, title, state, manager_harness, manager_model,
                                         lead_harness, lead_model, start_try, merge_yes)
                     VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
                ),
                params![
                    p.id.as_str(),
                    p.title,
                    project_state(p.state),
                    p.manager.harness,
                    p.manager.model,
                    p.lead.harness,
                    p.lead.model,
                    p.start_try,
                    whose_yes(p.merge_yes)
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_project(&self, _: Own, unit: &mut Unit<'_>, p: &Project) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!(
                    "UPDATE project SET updated_at = {NOW}, title = ?2, state = ?3, manager_harness = ?4, manager_model = ?5,
                            lead_harness = ?6, lead_model = ?7, start_try = ?8, merge_yes = ?9
                     WHERE id = ?1"
                ),
                params![
                    p.id.as_str(),
                    p.title,
                    project_state(p.state),
                    p.manager.harness,
                    p.manager.model,
                    p.lead.harness,
                    p.lead.model,
                    p.start_try,
                    whose_yes(p.merge_yes)
                ],
            )
            .map_err(fault)?;
        one(n, "project")
    }

    fn project(&self, _: Own, view: &View<'_>, id: &ProjectId) -> Result<Option<Project>, Fault> {
        let row = view.conn().query_row(&format!("SELECT {PROJECT_COLUMNS} FROM project WHERE id = ?1"), [id.as_str()], project_row).optional().map_err(fault)?;
        row.map(project).transpose()
    }

    fn open_projects(&self, _: Own, view: &View<'_>) -> Result<Vec<Project>, Fault> {
        let mut st = view.conn().prepare_cached(&format!("SELECT {PROJECT_COLUMNS} FROM project WHERE state = 'open' ORDER BY created_at, id")).map_err(fault)?;
        let rows = st.query_map([], project_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(project).collect()
    }

    fn insert_repository(&self, _: Own, unit: &mut Unit<'_>, r: &Repository) -> Result<(), Fault> {
        let (kind, source, source_machine) = source(&r.source);
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO repository(id, created_at, updated_at, project_id, name, source_kind, source, source_machine, state)
                     VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7)"
                ),
                params![r.id.as_str(), r.project.as_str(), r.name, kind, source, source_machine, repository_state(r.state)],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_repository(&self, _: Own, unit: &mut Unit<'_>, r: &Repository) -> Result<(), Fault> {
        let (kind, source, source_machine) = source(&r.source);
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE repository SET updated_at = {NOW}, source_kind = ?2, source = ?3, source_machine = ?4, state = ?5 WHERE id = ?1"),
                params![r.id.as_str(), kind, source, source_machine, repository_state(r.state)],
            )
            .map_err(fault)?;
        one(n, "repository")
    }

    fn repository(&self, _: Own, view: &View<'_>, id: &RepositoryId) -> Result<Option<Repository>, Fault> {
        let row = view.conn().query_row(&format!("SELECT {REPOSITORY_COLUMNS} FROM repository WHERE id = ?1"), [id.as_str()], repository_row).optional().map_err(fault)?;
        row.map(repository).transpose()
    }

    fn repositories(&self, _: Own, view: &View<'_>, project: &ProjectId) -> Result<Vec<Repository>, Fault> {
        let mut st = view.conn().prepare_cached(&format!("SELECT {REPOSITORY_COLUMNS} FROM repository WHERE project_id = ?1 ORDER BY created_at, id")).map_err(fault)?;
        let rows = st.query_map([project.as_str()], repository_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(repository).collect()
    }

    fn insert_machine(&self, _: Own, unit: &mut Unit<'_>, m: &Machine) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!("INSERT INTO machine(id, created_at, updated_at, name, state, command_table, service_start, local, heard_at) VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7)"),
                params![m.id.as_str(), m.name, machine_state(m.state), m.command_table, m.service_start, m.local, m.heard_at.map(|t| humantime::format_rfc3339_micros(t).to_string())],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_machine(&self, _: Own, unit: &mut Unit<'_>, m: &Machine) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(&format!("UPDATE machine SET updated_at = {NOW}, name = ?2, state = ?3, command_table = ?4, service_start = ?5, heard_at = ?6, version = ?7 WHERE id = ?1"), params![m.id.as_str(), m.name, machine_state(m.state), m.command_table, m.service_start, m.heard_at.map(|t| humantime::format_rfc3339_micros(t).to_string()), m.version])
            .map_err(fault)?;
        one(n, "machine")
    }

    fn last_command(&self, _: Own, view: &View<'_>, id: &MachineId) -> Result<(i64, Option<String>, Option<String>), Fault> {
        view.conn().query_row("SELECT command_seq, command_mark, command_outcome FROM machine WHERE id=?1", [id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(fault)
    }

    fn record_command(&self, _: Own, unit: &mut Unit<'_>, id: &MachineId, seq: i64, mark: &str, outcome: &str) -> Result<(), Fault> {
        let n = unit.conn().execute(&format!("UPDATE machine SET updated_at={NOW}, command_seq=?2, command_mark=?3, command_outcome=?4 WHERE id=?1"),
            params![id.as_str(), seq, mark, outcome]).map_err(fault)?;
        one(n, "machine")
    }

    fn machine(&self, _: Own, view: &View<'_>, id: &MachineId) -> Result<Option<Machine>, Fault> {
        let row = view.conn().query_row("SELECT id, name, state, command_table, service_start, local, heard_at, version FROM machine WHERE id = ?1", [id.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))).optional().map_err(fault)?;
        row.map(machine).transpose()
    }

    fn machines(&self, _: Own, view: &View<'_>) -> Result<Vec<Machine>, Fault> {
        let mut st = view.conn().prepare_cached("SELECT id, name, state, command_table, service_start, local, heard_at, version FROM machine ORDER BY name, id").map_err(fault)?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(machine).collect()
    }

    fn insert_todo(&self, _: Own, unit: &mut Unit<'_>, t: &Todo) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO todo(id, created_at, updated_at, project_id, title, text, size, rank, added_by, state, intent_id)
                     VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
                ),
                params![
                    t.id.as_str(),
                    t.project.as_str(),
                    t.title,
                    t.text,
                    t.size.map(Size::letter),
                    t.rank,
                    added_by(&t.added_by),
                    todo_state(t.state),
                    t.intent.as_ref().map(|i| i.as_str())
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_todo(&self, _: Own, unit: &mut Unit<'_>, t: &Todo) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE todo SET updated_at = {NOW}, title = ?2, text = ?3, size = ?4, rank = ?5, state = ?6, intent_id = ?7 WHERE id = ?1"),
                params![t.id.as_str(), t.title, t.text, t.size.map(Size::letter), t.rank, todo_state(t.state), t.intent.as_ref().map(|i| i.as_str())],
            )
            .map_err(fault)?;
        one(n, "todo")
    }

    fn todo(&self, _: Own, view: &View<'_>, id: &TodoId) -> Result<Option<Todo>, Fault> {
        let row = view.conn().query_row(&format!("SELECT {TODO_COLUMNS} FROM todo WHERE id = ?1"), [id.as_str()], todo_row).optional().map_err(fault)?;
        row.map(todo).transpose()
    }

    fn last_open_rank(&self, _: Own, view: &View<'_>, project: &ProjectId) -> Result<Option<i64>, Fault> {
        view.conn().query_row("SELECT max(rank) FROM todo WHERE project_id = ?1 AND state = 'open'", [project.as_str()], |r| r.get(0)).map_err(fault)
    }

    fn open_todos(&self, _: Own, view: &View<'_>, project: &ProjectId) -> Result<Vec<Todo>, Fault> {
        todos_in(view, &format!("SELECT {TODO_COLUMNS} FROM todo WHERE project_id = ?1 AND state = 'open' ORDER BY rank, id"), project)
    }

    fn archived_todos(&self, _: Own, view: &View<'_>, project: &ProjectId) -> Result<Vec<Todo>, Fault> {
        todos_in(view, &format!("SELECT {TODO_COLUMNS} FROM todo WHERE project_id = ?1 AND state = 'archived' ORDER BY updated_at DESC, id DESC"), project)
    }

    fn archived_count(&self, _: Own, view: &View<'_>, project: &ProjectId) -> Result<i64, Fault> {
        view.conn().query_row("SELECT count(*) FROM todo WHERE project_id = ?1 AND state = 'archived'", [project.as_str()], |r| r.get(0)).map_err(fault)
    }

    fn insert_rules(&self, _: Own, unit: &mut Unit<'_>, r: &Rules) -> Result<(), Fault> {
        let (agent, message) = r.suggested.as_ref().map(|s| (s.agent.as_str(), s.message.as_str())).unzip();
        unit.conn()
            .execute(
                &format!("INSERT INTO project_rules(id, created_at, updated_at, project_id, audience, no, text, state, agent_id, message_id) VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"),
                params![r.id.as_str(), r.project.as_str(), audience(r.audience), r.no, r.text, rules_state(r.state), agent, message],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn set_rules_state(&self, _: Own, unit: &mut Unit<'_>, id: &RulesId, state: RulesState) -> Result<(), Fault> {
        let n = unit.conn().execute(&format!("UPDATE project_rules SET updated_at = {NOW}, state = ?2 WHERE id = ?1"), params![id.as_str(), rules_state(state)]).map_err(fault)?;
        one(n, "project_rules")
    }

    fn rules(&self, _: Own, view: &View<'_>, id: &RulesId) -> Result<Option<Rules>, Fault> {
        let row = view.conn().query_row(&format!("SELECT {RULES_COLUMNS} FROM project_rules WHERE id = ?1"), [id.as_str()], rules_row).optional().map_err(fault)?;
        row.map(rules).transpose()
    }

    fn suggestions(&self, _: Own, view: &View<'_>) -> Result<Vec<Rules>, Fault> {
        let mut st = view.conn().prepare_cached(&format!("SELECT {RULES_COLUMNS} FROM project_rules WHERE state = 'proposed' ORDER BY updated_at, rowid")).map_err(fault)?;
        st.query_map([], rules_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?.into_iter().map(rules).collect()
    }

    fn standing_rules(&self, _: Own, view: &View<'_>, project: &ProjectId) -> Result<Vec<Rules>, Fault> {
        let mut st = view.conn().prepare_cached(&standing_sql()).map_err(fault)?;
        let rows = st.query_map([project.as_str()], rules_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(rules).collect()
    }

    fn last_rules(&self, _: Own, view: &View<'_>, project: &ProjectId, of: Audience) -> Result<i64, Fault> {
        view.conn().query_row("SELECT coalesce(max(no), 0) FROM project_rules WHERE project_id = ?1 AND audience = ?2", [project.as_str(), audience(of)], |r| r.get(0)).map_err(fault)
    }

    fn watch(&self, _: Own, f: Box<dyn Fn() + Send + Sync>) {
        self.on_commit(move |tables, raised| {
            if Table::any_changed(TABLES, tables) || raised.of::<crate::access::store::Change>().next().is_some() {
                f();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every project in a file of an earlier version, archived or not, asks the user before a
    /// merge once the file is upgraded, and is otherwise as it was.
    #[test]
    fn every_project_of_an_earlier_file_asks_the_user_before_a_merge() {
        use crate::store::{Error, schema::schema_at};
        use workriver_unit::Backend;

        for version in [1, 2] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("workriver.sqlite");
            drop(Sqlite::open(&path, &schema_at(version)).unwrap());
            let conn = Connection::open(&path).unwrap();
            let projects = [(workriver_unit::new_id(), "open", ProjectState::Open), (workriver_unit::new_id(), "archived", ProjectState::Archived)];
            for (id, state, _) in &projects {
                conn.execute("INSERT INTO project VALUES (?1, 't1', 't2', 'one', ?2, 'claude', NULL, 'codex', 'm', 3)", [id.as_str(), state]).unwrap();
            }
            drop(conn);

            let db = Sqlite::open_main(dir.path()).unwrap();
            for (id, _, state) in projects {
                let id = ProjectId::parse(&id).unwrap();
                let found = db.read(|v| crate::projects::project(&db, v, &id)).unwrap().unwrap();
                let model = |harness: &str, model: Option<&str>| Model { harness: harness.into(), model: model.map(Into::into) };
                let wanted = Project { id, title: "one".into(), state, manager: model("claude", None), lead: model("codex", Some("m")), start_try: 3, merge_yes: MergeYes::User };
                assert_eq!(found, wanted, "from version {version}");
            }
            drop(db);
            // The table holds the two words, and the program before does not open the file.
            assert!(Connection::open(&path).unwrap().execute("UPDATE project SET merge_yes = 'x'", []).is_err());
            assert!(matches!(Sqlite::open(&path, &schema_at(version)), Err(Error::SchemaTooNew { stored: 4, .. })));
        }
    }

    #[test]
    fn command_position_and_answer_commit_together() {
        if crate::alone::in_parent() { return }
        use crate::projects::{last_command, local_machine, record_command};
        use workriver_unit::{Backend, FaultKind};

        let dir = tempfile::tempdir().unwrap();
        let open = || Sqlite::open_main(dir.path()).unwrap();
        let db = open();
        let id = MachineId::parse(&workriver_unit::new_id()).unwrap();
        let read = |db: &Sqlite| db.read(|v| last_command(db, v, &id));
        assert!(read(&db).is_err(), "a missing machine has no initial position");
        local_machine(&db, &id, "local").unwrap();
        assert_eq!(read(&db).unwrap(), (0, None, None));
        db.write(|u| {
            crate::store::database::assert_flush_settings(u.conn(), cfg!(target_os = "macos"));
            u.conn().execute_batch("CREATE VIRTUAL TABLE deferred_write USING fts5(words, content='', columnsize=0)").unwrap();
            record_command(&db, u, &id, 1, "first", "recorded")
        }).unwrap();
        let full = db.write::<(), Fault>(|u| Err(fault(crate::store::database::limit_pages(u.conn())))).unwrap_err();
        assert_eq!(full.kind, FaultKind::Unavailable);

        // A contentless FTS index flushes its pending terms at COMMIT. Both
        // writes below must succeed before that last allocation runs out of pages.
        let words = (0..4096).map(|i| format!("word{i} ")).collect::<String>();
        let advance = |db: &Sqlite| db.write(|u| {
            record_command(db, u, &id, 2, "second", "refused").unwrap();
            u.conn().execute("INSERT INTO deferred_write(rowid,words) VALUES(1,?1)", [&words]).unwrap();
            assert_eq!(last_command(db, Sqlite::view(u), &id).unwrap(), (2, Some("second".into()), Some("refused".into())));
            Ok::<_, Fault>(())
        });
        assert_eq!(advance(&db).unwrap_err(), full);
        drop(db);
        let db = open();
        assert_eq!(read(&db).unwrap(), (1, Some("first".into()), Some("recorded".into())));
        advance(&db).unwrap();
        db.close_writer();
        assert_eq!(advance(&db).unwrap_err().kind, FaultKind::Unavailable);
        assert_eq!(read(&open()).unwrap(), (2, Some("second".into()), Some("refused".into())));
    }

    /// The texts of the rules that stand are searched on the index of each state, so their
    /// history, which is kept whole, costs such a read nothing.
    #[test]
    fn the_standing_rules_are_searched_on_their_indexes() {
        let c = Connection::open_in_memory().unwrap();
        v2(&c).unwrap();
        let plan: Vec<String> = c.prepare(&format!("EXPLAIN QUERY PLAN {}", standing_sql())).unwrap().query_map(["p"], |r| r.get(3)).unwrap().collect::<SqlResult<_>>().unwrap();
        let reads: Vec<&String> = plan.iter().filter(|l| l.contains("project_rules")).collect();
        assert_eq!(reads, ["SEARCH project_rules USING INDEX project_rules_in_force (project_id=?)", "SEARCH project_rules USING INDEX project_rules_proposed (project_id=?)"], "{plan:?}");
    }

    /// Decision 185 (data.md 2): a project is on no machine; the machine is its manager's.
    /// Its row names none, as written and as registered.
    #[test]
    fn a_project_is_on_no_machine() {
        let conn = Connection::open_in_memory().unwrap();
        v1(&conn).unwrap();
        let columns: Vec<String> = conn.prepare("SELECT name FROM pragma_table_info('project')").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<SqlResult<_>>().unwrap();
        assert!(columns.iter().all(|c| !c.contains("machine")), "{columns:?}");
        assert!(PROJECT.columns.iter().all(|c| !c.contains("machine")), "{:?}", PROJECT.columns);
    }
}
