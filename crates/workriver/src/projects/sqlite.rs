//! The SQLite adapter of `projects`: the only code of `projects` that names the store, SQL,
//! a table or a column. It creates and registers the project stream's tables `hub`,
//! `machine`, `project`, `project_machine`, `repository` and `todo` (data.md 6.1), and the
//! local table `route` (data.md 6.3).

use workriver_store::rusqlite::{Connection, OptionalExtension, Result as SqlResult, Row, params};
use workriver_store::{Changed, Places, Sqlite, Streams, Table, Unit, View, fault};
use workriver_unit::{Fault, FaultKind, Place};

use super::store::{AddedBy, Approvals, How, Hub, Machine, MachineState, Model, Project, ProjectState, ProjectsChanged, ProjectsStore, Repository, RepositoryState, Route, Size, Source, Todo, TodoState};
use crate::ids::{AgentId, HubId, IntentId, MachineId, ProjectId, RepositoryId, TodoId};

const HUB: Table = Table { name: "hub", columns: &["id", "owner", "created_at", "n", "machine_id", "how"], key: &["id"], streams: Streams::Project, places: Places::Anywhere };
const MACHINE: Table = Table { name: "machine", columns: &["id", "owner", "created_at", "updated_at", "name", "state"], key: &["id"], streams: Streams::Project, places: Places::Anywhere };
const PROJECT: Table = Table {
    name: "project",
    columns: &[
        "id",
        "owner",
        "created_at",
        "updated_at",
        "title",
        "state",
        "manager_harness",
        "manager_model",
        "lead_harness",
        "lead_model",
        "approvals",
        "start_try",
        "machine_id",
    ],
    key: &["id"],
    streams: Streams::Project,
    places: Places::Columns(&["id"]),
};
const PROJECT_MACHINE: Table = Table {
    name: "project_machine",
    columns: &["project_id", "machine_id", "owner", "created_at", "updated_at", "approvals"],
    key: &["project_id", "machine_id", "owner"],
    streams: Streams::Project,
    places: Places::Columns(&["project_id"]),
};
const REPOSITORY: Table = Table {
    name: "repository",
    columns: &["id", "owner", "created_at", "updated_at", "project_id", "name", "source_kind", "source", "source_machine", "state"],
    key: &["id"],
    streams: Streams::Project,
    places: Places::Columns(&["project_id"]),
};
const TODO: Table = Table {
    name: "todo",
    columns: &["id", "owner", "created_at", "updated_at", "project_id", "title", "text", "size", "rank", "added_by", "state", "intent_id"],
    key: &["id"],
    streams: Streams::Project,
    places: Places::Columns(&["project_id"]),
};

/// The synced tables `projects` registers at schema version 1.
pub const V1: &[Table] = &[HUB, MACHINE, PROJECT, PROJECT_MACHINE, REPOSITORY, TODO];

/// Schema version 1 of `projects`' tables.
pub fn v1(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE hub(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL,
            n INTEGER NOT NULL, machine_id TEXT NOT NULL, how TEXT NOT NULL);
         CREATE INDEX hub_n ON hub(n);
         CREATE TABLE machine(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            name TEXT NOT NULL, state TEXT NOT NULL);
         CREATE TABLE project(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            title TEXT NOT NULL, state TEXT NOT NULL,
            manager_harness TEXT NOT NULL, manager_model TEXT, lead_harness TEXT NOT NULL, lead_model TEXT,
            approvals TEXT NOT NULL, start_try INTEGER NOT NULL, machine_id TEXT NOT NULL);
         CREATE TABLE project_machine(
            project_id TEXT NOT NULL, machine_id TEXT NOT NULL, owner TEXT NOT NULL,
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL, approvals TEXT,
            PRIMARY KEY (project_id, machine_id, owner));
         CREATE TABLE repository(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, name TEXT NOT NULL,
            source_kind TEXT NOT NULL, source TEXT NOT NULL, source_machine TEXT, state TEXT NOT NULL);
         CREATE UNIQUE INDEX repository_name ON repository(project_id, name, owner);
         CREATE TABLE todo(
            id TEXT NOT NULL PRIMARY KEY, owner TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            project_id TEXT NOT NULL, title TEXT NOT NULL, text TEXT NOT NULL, size TEXT,
            rank INTEGER NOT NULL, added_by TEXT NOT NULL, state TEXT NOT NULL, intent_id TEXT);
         CREATE INDEX todo_open ON todo(project_id, rank, id) WHERE state = 'open';
         CREATE INDEX todo_state ON todo(project_id, state, updated_at, id);
         CREATE TABLE route(machine_id TEXT NOT NULL PRIMARY KEY, ssh TEXT NOT NULL, updated_at TEXT NOT NULL);",
    )
}

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

/// A row that is not a record `projects` writes.
fn broken(table: &str, what: &str) -> Fault {
    Fault::new(FaultKind::Broken, format!("a {table} row with {what} that projects does not write"))
}

/// One update of one row that must be here.
fn one(changed: usize, table: &str) -> Result<(), Fault> {
    match changed {
        1 => Ok(()),
        n => Err(Fault::new(FaultKind::Broken, format!("an update of one {table} row changed {n}"))),
    }
}

fn id<T, E>(table: &str, s: String, parse: impl Fn(&str) -> Result<T, E>) -> Result<T, Fault> {
    parse(&s).map_err(|_| broken(table, "an id not in its canonical spelling"))
}

fn machine_id(table: &str, s: String) -> Result<MachineId, Fault> {
    MachineId::parse(&s).map_err(|_| broken(table, "a machine id not in its canonical spelling"))
}

fn approvals_text(a: Approvals) -> &'static str {
    match a {
        Approvals::Ask => "ask",
        Approvals::Auto => "auto",
    }
}

fn approvals(table: &str, s: &str) -> Result<Approvals, Fault> {
    match s {
        "ask" => Ok(Approvals::Ask),
        "auto" => Ok(Approvals::Auto),
        _ => Err(broken(table, "an approval mode")),
    }
}

// --- project ---

const PROJECT_COLUMNS: &str = "id, title, state, manager_harness, manager_model, lead_harness, lead_model, approvals, start_try, machine_id";

type ProjectRow = (String, String, String, String, Option<String>, String, Option<String>, String, i64, String);

fn project_row(r: &Row<'_>) -> SqlResult<ProjectRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?))
}

fn project(row: ProjectRow) -> Result<Project, Fault> {
    let (id_, title, state, manager_harness, manager_model, lead_harness, lead_model, approvals_, start_try, machine) = row;
    let state = match state.as_str() {
        "open" => ProjectState::Open,
        "archived" => ProjectState::Archived,
        _ => return Err(broken("project", "a state")),
    };
    Ok(Project {
        id: id("project", id_, ProjectId::parse)?,
        title,
        state,
        manager: Model { harness: manager_harness, model: manager_model },
        lead: Model { harness: lead_harness, model: lead_model },
        approvals: approvals("project", &approvals_)?,
        start_try,
        machine: machine_id("project", machine)?,
    })
}

fn project_state(s: ProjectState) -> &'static str {
    match s {
        ProjectState::Open => "open",
        ProjectState::Archived => "archived",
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
    if super::bad_name(&name).is_some() {
        return Err(broken("repository", "a name"));
    }
    if super::bad_source(&source).is_some() {
        return Err(broken("repository", "a source"));
    }
    Ok(Repository { id: id("repository", id_, RepositoryId::parse)?, project: id("repository", project, ProjectId::parse)?, name, source, state })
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

fn machine(row: (String, String, String)) -> Result<Machine, Fault> {
    let (id_, name, state) = row;
    let state = match state.as_str() {
        "active" => MachineState::Active,
        "removed" => MachineState::Removed,
        _ => return Err(broken("machine", "a state")),
    };
    Ok(Machine { id: machine_id("machine", id_)?, name, state })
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
    let intent = intent.map(|i| id(T, i, IntentId::parse)).transpose()?;
    // A started to-do names its intent, and only a started one does.
    if (state == TodoState::Started) != intent.is_some() {
        return Err(broken(T, "a state that does not fit its intent"));
    }
    Ok(Todo { id: id(T, id_, TodoId::parse)?, project: id(T, project, ProjectId::parse)?, title, text, size, rank, added_by, state, intent, created_at, updated_at })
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

// --- hub ---

fn how_text(h: How) -> &'static str {
    match h {
        How::First => "first",
        How::Switch => "switch",
        How::Emergency => "emergency",
        How::Keep => "keep",
    }
}

fn hub(row: (String, i64, String, String)) -> Result<Hub, Fault> {
    let (id_, n, machine, how) = row;
    let how = match how.as_str() {
        "first" => How::First,
        "switch" => How::Switch,
        "emergency" => How::Emergency,
        "keep" => How::Keep,
        _ => return Err(broken("hub", "a way of taking the role")),
    };
    Ok(Hub { id: id("hub", id_, HubId::parse)?, n, machine: machine_id("hub", machine)?, how })
}

impl ProjectsStore for Sqlite {
    fn insert_project(&self, unit: &mut Unit<'_>, p: &Project) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO project(id, owner, created_at, updated_at, title, state, manager_harness, manager_model,
                                         lead_harness, lead_model, approvals, start_try, machine_id)
                     VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)"
                ),
                params![
                    p.id.as_str(),
                    unit.owner(),
                    p.title,
                    project_state(p.state),
                    p.manager.harness,
                    p.manager.model,
                    p.lead.harness,
                    p.lead.model,
                    approvals_text(p.approvals),
                    p.start_try,
                    p.machine.as_str()
                ],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_project(&self, unit: &mut Unit<'_>, p: &Project) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!(
                    "UPDATE project SET updated_at = {NOW}, title = ?2, state = ?3, manager_harness = ?4, manager_model = ?5,
                            lead_harness = ?6, lead_model = ?7, approvals = ?8, start_try = ?9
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
                    approvals_text(p.approvals),
                    p.start_try
                ],
            )
            .map_err(fault)?;
        one(n, "project")
    }

    fn project(&self, view: &View<'_>, id: &ProjectId) -> Result<Option<Project>, Fault> {
        let row = view.conn().query_row(&format!("SELECT {PROJECT_COLUMNS} FROM project WHERE id = ?1"), [id.as_str()], project_row).optional().map_err(fault)?;
        row.map(project).transpose()
    }

    fn open_projects(&self, view: &View<'_>) -> Result<Vec<Project>, Fault> {
        let mut st = view.conn().prepare_cached(&format!("SELECT {PROJECT_COLUMNS} FROM project WHERE state = 'open' ORDER BY created_at, id")).map_err(fault)?;
        let rows = st.query_map([], project_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(project).collect()
    }

    fn insert_repository(&self, unit: &mut Unit<'_>, r: &Repository) -> Result<(), Fault> {
        let (kind, source, source_machine) = source(&r.source);
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO repository(id, owner, created_at, updated_at, project_id, name, source_kind, source, source_machine, state)
                     VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8)"
                ),
                params![r.id.as_str(), unit.owner(), r.project.as_str(), r.name, kind, source, source_machine, repository_state(r.state)],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_repository(&self, unit: &mut Unit<'_>, r: &Repository) -> Result<(), Fault> {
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

    fn repository(&self, view: &View<'_>, id: &RepositoryId) -> Result<Option<Repository>, Fault> {
        let row = view.conn().query_row(&format!("SELECT {REPOSITORY_COLUMNS} FROM repository WHERE id = ?1"), [id.as_str()], repository_row).optional().map_err(fault)?;
        row.map(repository).transpose()
    }

    fn repositories(&self, view: &View<'_>, project: &ProjectId) -> Result<Vec<Repository>, Fault> {
        let mut st = view.conn().prepare_cached(&format!("SELECT {REPOSITORY_COLUMNS} FROM repository WHERE project_id = ?1 ORDER BY created_at, id")).map_err(fault)?;
        let rows = st.query_map([project.as_str()], repository_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(repository).collect()
    }

    fn insert_machine(&self, unit: &mut Unit<'_>, m: &Machine) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!("INSERT INTO machine(id, owner, created_at, updated_at, name, state) VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4)"),
                params![m.id.as_str(), unit.owner(), m.name, machine_state(m.state)],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_machine(&self, unit: &mut Unit<'_>, m: &Machine) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(&format!("UPDATE machine SET updated_at = {NOW}, name = ?2, state = ?3 WHERE id = ?1"), params![m.id.as_str(), m.name, machine_state(m.state)])
            .map_err(fault)?;
        one(n, "machine")
    }

    fn machine(&self, view: &View<'_>, id: &MachineId) -> Result<Option<Machine>, Fault> {
        let row = view.conn().query_row("SELECT id, name, state FROM machine WHERE id = ?1", [id.as_str()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(fault)?;
        row.map(machine).transpose()
    }

    fn machines(&self, view: &View<'_>) -> Result<Vec<Machine>, Fault> {
        let mut st = view.conn().prepare_cached("SELECT id, name, state FROM machine ORDER BY name, id").map_err(fault)?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
        rows.into_iter().map(machine).collect()
    }

    fn put_machine_approvals(&self, unit: &mut Unit<'_>, project: &ProjectId, machine: &MachineId, a: Option<Approvals>) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO project_machine(project_id, machine_id, owner, created_at, updated_at, approvals)
                     VALUES (?1, ?2, ?3, {NOW}, {NOW}, ?4)
                     ON CONFLICT(project_id, machine_id, owner) DO UPDATE SET updated_at = excluded.updated_at, approvals = excluded.approvals"
                ),
                params![project.as_str(), machine.as_str(), unit.owner(), a.map(approvals_text)],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn machine_approvals(&self, view: &View<'_>, project: &ProjectId, machine: &MachineId) -> Result<Option<Approvals>, Fault> {
        let a: Option<Option<String>> = view
            .conn()
            .query_row("SELECT approvals FROM project_machine WHERE project_id = ?1 AND machine_id = ?2", params![project.as_str(), machine.as_str()], |r| r.get(0))
            .optional()
            .map_err(fault)?;
        a.flatten().map(|a| approvals("project_machine", &a)).transpose()
    }

    fn insert_todo(&self, unit: &mut Unit<'_>, t: &Todo) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO todo(id, owner, created_at, updated_at, project_id, title, text, size, rank, added_by, state, intent_id)
                     VALUES (?1, ?2, {NOW}, {NOW}, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
                ),
                params![
                    t.id.as_str(),
                    unit.owner(),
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

    fn update_todo(&self, unit: &mut Unit<'_>, t: &Todo) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE todo SET updated_at = {NOW}, title = ?2, text = ?3, size = ?4, rank = ?5, state = ?6, intent_id = ?7 WHERE id = ?1"),
                params![t.id.as_str(), t.title, t.text, t.size.map(Size::letter), t.rank, todo_state(t.state), t.intent.as_ref().map(|i| i.as_str())],
            )
            .map_err(fault)?;
        one(n, "todo")
    }

    fn todo(&self, view: &View<'_>, id: &TodoId) -> Result<Option<Todo>, Fault> {
        let row = view.conn().query_row(&format!("SELECT {TODO_COLUMNS} FROM todo WHERE id = ?1"), [id.as_str()], todo_row).optional().map_err(fault)?;
        row.map(todo).transpose()
    }

    fn last_open_rank(&self, view: &View<'_>, project: &ProjectId) -> Result<Option<i64>, Fault> {
        view.conn().query_row("SELECT max(rank) FROM todo WHERE project_id = ?1 AND state = 'open'", [project.as_str()], |r| r.get(0)).map_err(fault)
    }

    fn open_todos(&self, view: &View<'_>, project: &ProjectId) -> Result<Vec<Todo>, Fault> {
        todos_in(view, &format!("SELECT {TODO_COLUMNS} FROM todo WHERE project_id = ?1 AND state = 'open' ORDER BY rank, id"), project)
    }

    fn archived_todos(&self, view: &View<'_>, project: &ProjectId) -> Result<Vec<Todo>, Fault> {
        todos_in(view, &format!("SELECT {TODO_COLUMNS} FROM todo WHERE project_id = ?1 AND state = 'archived' ORDER BY updated_at DESC, id DESC"), project)
    }

    fn archived_count(&self, view: &View<'_>, project: &ProjectId) -> Result<i64, Fault> {
        view.conn().query_row("SELECT count(*) FROM todo WHERE project_id = ?1 AND state = 'archived'", [project.as_str()], |r| r.get(0)).map_err(fault)
    }

    fn insert_hub(&self, unit: &mut Unit<'_>, h: &Hub) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!("INSERT INTO hub(id, owner, created_at, n, machine_id, how) VALUES (?1, ?2, {NOW}, ?3, ?4, ?5)"),
                params![h.id.as_str(), unit.owner(), h.n, h.machine.as_str(), how_text(h.how)],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn newest_hub(&self, view: &View<'_>) -> Result<Option<Hub>, Fault> {
        let row = view
            .conn()
            .query_row("SELECT id, n, machine_id, how FROM hub ORDER BY n DESC, id LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()
            .map_err(fault)?;
        row.map(hub).transpose()
    }

    fn put_route(&self, unit: &mut Unit<'_>, r: &Route) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!("INSERT INTO route(machine_id, ssh, updated_at) VALUES (?1, ?2, {NOW}) ON CONFLICT(machine_id) DO UPDATE SET ssh = excluded.ssh, updated_at = excluded.updated_at"),
                params![r.machine.as_str(), r.ssh],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn route(&self, view: &View<'_>, machine: &MachineId) -> Result<Option<Route>, Fault> {
        let row: Option<(String, String)> =
            view.conn().query_row("SELECT machine_id, ssh FROM route WHERE machine_id = ?1", [machine.as_str()], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(fault)?;
        row.map(|(m, ssh)| Ok(Route { machine: machine_id("route", m)?, ssh })).transpose()
    }

    fn watch(&self, f: Box<dyn Fn(ProjectsChanged) + Send + Sync>) {
        self.on_commit(move |tables| {
            if let Some(notice) = notice(tables) {
                f(notice);
            }
        });
    }
}

/// The one mapping from changed tables, and where their rows are, to `projects`' notice.
fn notice(tables: &[Changed<'_>]) -> Option<ProjectsChanged> {
    let mut n = ProjectsChanged::default();
    let mut any = false;
    for t in tables {
        match t.table.to_ascii_lowercase().as_str() {
            "project" | "project_machine" => n.projects = true,
            "repository" => n.repositories = true,
            "machine" => n.machines = true,
            "todo" => n.todos = true,
            "hub" => n.hub = true,
            "route" => n.routes = true,
            _ => continue,
        }
        any = true;
        // A project, its settings, its repositories and its to-dos are in the project. The page
        // machine, a machine and a route (a local table) say everywhere.
        n.places.join(t.rows.places(|v| Some(Place::project(ProjectId::parse(v[0].as_deref()?).ok()?))));
    }
    any.then_some(n)
}

#[cfg(test)]
mod tests {
    use workriver_store::{Schema, Sqlite, Version};
    use workriver_unit::{Backend, MachineId, Side};

    use super::*;
    use crate::ids::Fresh;

    fn store(dir: &std::path::Path) -> Sqlite {
        let schema = Schema::new(vec![Version { tables: V1.to_vec(), step: v1 }]).unwrap();
        let me = MachineId::parse("0193a000-0000-7000-8000-00000000000a").unwrap();
        Sqlite::open(&dir.join("db.sqlite"), &me, &schema).unwrap()
    }

    /// services.md 11.3 step 1: a project's machine is its `machine_id`, written as given; a
    /// store of machine A keeps a project of machine B as B's.
    #[test]
    fn a_projects_machine_is_its_column() {
        let dir = tempfile::TempDir::new().unwrap();
        let b = store(dir.path());
        let other = MachineId::parse("0193a000-0000-7000-8000-00000000000b").unwrap();
        let p = Project {
            id: ProjectId::new(),
            title: "p".into(),
            state: ProjectState::Open,
            manager: Model { harness: "claude".into(), model: None },
            lead: Model { harness: "claude".into(), model: None },
            approvals: Approvals::Auto,
            start_try: 0,
            machine: other.clone(),
        };
        b.write(&Side::Project, |u| b.insert_project(u, &p)).unwrap();
        b.write(&Side::Project, |u| b.update_project(u, &Project { title: "q".into(), ..p.clone() })).unwrap();
        let read = b.read(|v| b.project(v, &p.id)).unwrap().unwrap();
        assert_eq!((read.machine, read.title.as_str()), (other, "q"));
    }
}
