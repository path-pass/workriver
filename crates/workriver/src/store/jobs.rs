//! The SQLite adapter of `jobs`' port, in the store (code.md 4.1 rule 2): what of `jobs` names
//! SQL, a table or a column. It creates and registers `job` and `job_run` (data.md 6.1), and
//! makes the copy of the main file that a backup keeps.

use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use rusqlite::{Connection, ErrorCode, OptionalExtension, Result as SqlResult, Row, params};
use workriver_unit::Fault;

use super::projects::micros;
use crate::ids::{JobId, JobRunId};
use crate::jobs::runner::Pulse;
use crate::jobs::store::{Backup, By, Disk, Failed, Job, JobState, Named, Own, Port, Run, RunState};
use crate::store::{NOW, Sqlite, Table, Unit, View, broken, fault, id, one};

const JOB: Table = Table { name: "job", columns: &["id", "created_at", "updated_at", "kind", "state", "daily_at", "zone", "next_at", "what"], key: &["id"] };
const JOB_RUN: Table = Table {
    name: "job_run",
    columns: &["id", "created_at", "updated_at", "job_id", "no", "due_at", "by", "what", "state", "begun_at", "ended_at", "said"],
    key: &["id"],
};

/// The tables of `jobs`, whose commits [`Port::watch`] tells of.
pub const TABLES: &[Table] = &[JOB, JOB_RUN];

/// The first tables of `jobs`. `kind` is `backup`. `what` is JSON, of the job what it does and of
/// a run what the job said when the run was made; `said` is JSON too, what a run that ended
/// tells. `no` is a run's place among its job's, given in the unit that writes the row (data.md
/// 3: no order is taken from ids or times).
pub fn first(conn: &Connection) -> SqlResult<()> {
    conn.execute_batch(
        "CREATE TABLE job(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            kind TEXT NOT NULL, state TEXT NOT NULL CHECK (state IN ('active', 'paused', 'deleted')),
            daily_at TEXT, zone TEXT, next_at TEXT, what TEXT NOT NULL,
            CHECK (kind <> 'backup' OR (daily_at IS NOT NULL AND zone IS NOT NULL)),
            CHECK ((next_at IS NOT NULL) = (state = 'active')));
         CREATE UNIQUE INDEX job_backup ON job(kind) WHERE kind = 'backup' AND state <> 'deleted';
         CREATE TABLE job_run(
            id TEXT NOT NULL PRIMARY KEY, created_at TEXT NOT NULL, updated_at TEXT NOT NULL,
            job_id TEXT NOT NULL, no INTEGER NOT NULL, due_at TEXT NOT NULL,
            \"by\" TEXT NOT NULL CHECK (\"by\" IN ('time', 'user')), what TEXT NOT NULL,
            state TEXT NOT NULL CHECK (state IN ('waiting', 'running', 'done', 'failed')),
            begun_at TEXT, ended_at TEXT, said TEXT,
            UNIQUE (job_id, no),
            CHECK ((ended_at IS NOT NULL) = (state IN ('done', 'failed')) AND (said IS NOT NULL) = (ended_at IS NOT NULL)),
            CHECK (CASE state WHEN 'waiting' THEN begun_at IS NULL WHEN 'failed' THEN 1 ELSE begun_at IS NOT NULL END));
         CREATE UNIQUE INDEX job_run_open ON job_run(job_id) WHERE state IN ('waiting', 'running');",
    )
}

const JOB_COLUMNS: &str = "id, state, daily_at, zone, next_at, what";

type JobRow = (String, String, Option<String>, Option<String>, Option<String>, String);

fn job_row(r: &Row<'_>) -> SqlResult<JobRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
}

fn time(table: &str, t: Option<String>) -> Result<Option<SystemTime>, Fault> {
    t.map(|t| humantime::parse_rfc3339(&t).map_err(|_| broken(table, "a time"))).transpose()
}

fn what(table: &str, json: &str) -> Result<Backup, Fault> {
    serde_json::from_str(json).map_err(|_| broken(table, "an order"))
}

fn written(json: &impl serde::Serialize) -> String {
    serde_json::to_string(json).expect("plain fields are JSON")
}

fn job((id_, state, at, zone, next_at, order): JobRow) -> Result<Job, Fault> {
    const T: &str = "job";
    let (Some(at), Some(zone)) = (at, zone) else { return Err(broken(T, "no time")) };
    let state = match state.as_str() {
        "active" => JobState::Active,
        "paused" => JobState::Paused,
        "deleted" => JobState::Deleted,
        _ => return Err(broken(T, "a state")),
    };
    Ok(Job { id: id(T, &id_, JobId::parse)?, state, at, zone, next_at: time(T, next_at)?, what: what(T, &order)? })
}

fn job_state(s: JobState) -> &'static str {
    match s {
        JobState::Active => "active",
        JobState::Paused => "paused",
        JobState::Deleted => "deleted",
    }
}

const RUN_COLUMNS: &str = "id, job_id, no, due_at, \"by\", what, state, begun_at, ended_at, said";

type RunRow = (String, String, u32, String, String, String, String, Option<String>, Option<String>, Option<String>);

fn run_row(r: &Row<'_>) -> SqlResult<RunRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?))
}

fn run((id_, job, no, due_at, by, order, state, begun_at, ended_at, said): RunRow) -> Result<Run, Fault> {
    const T: &str = "job_run";
    let said = || said.as_deref().ok_or_else(|| broken(T, "an end that says nothing"));
    let unread = |_| broken(T, "what it says");
    let state = match state.as_str() {
        "waiting" => RunState::Waiting,
        "running" => RunState::Running,
        "done" => RunState::Done(serde_json::from_str(said()?).map_err(unread)?),
        "failed" => RunState::Failed(serde_json::from_str(said()?).map_err(unread)?),
        _ => return Err(broken(T, "a state")),
    };
    Ok(Run {
        id: id(T, &id_, JobRunId::parse)?,
        job: id(T, &job, JobId::parse)?,
        no,
        due_at: time(T, Some(due_at))?.expect("a time was given"),
        by: match by.as_str() {
            "time" => By::Time,
            "user" => By::User,
            _ => return Err(broken(T, "a maker")),
        },
        what: what(T, &order)?,
        state,
        begun_at: time(T, begun_at)?,
        ended_at: time(T, ended_at)?,
    })
}

/// A run's state and what it says, as its columns have them.
fn run_state(s: &RunState) -> (&'static str, Option<String>) {
    match s {
        RunState::Waiting => ("waiting", None),
        RunState::Running => ("running", None),
        RunState::Done(counts) => ("done", Some(written(counts))),
        RunState::Failed(why) => ("failed", Some(written(why))),
    }
}

fn runs(view: &View<'_>, sql: &str, given: impl rusqlite::Params) -> Result<Vec<Run>, Fault> {
    let mut st = view.conn().prepare_cached(&format!("SELECT {RUN_COLUMNS} FROM job_run {sql}")).map_err(fault)?;
    let rows = st.query_map(given, run_row).map_err(fault)?.collect::<SqlResult<Vec<_>>>().map_err(fault)?;
    rows.into_iter().map(run).collect()
}

impl Port for Sqlite {
    fn insert_job(&self, _: Own, unit: &mut Unit<'_>, j: &Job) -> Result<(), Fault> {
        unit.conn()
            .execute(
                &format!("INSERT INTO job(id, created_at, updated_at, kind, state, daily_at, zone, next_at, what) VALUES (?1, {NOW}, {NOW}, 'backup', ?2, ?3, ?4, ?5, ?6)"),
                params![j.id.as_str(), job_state(j.state), j.at, j.zone, micros(j.next_at), written(&j.what)],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_job(&self, _: Own, unit: &mut Unit<'_>, j: &Job) -> Result<(), Fault> {
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE job SET updated_at = {NOW}, state = ?2, daily_at = ?3, zone = ?4, next_at = ?5, what = ?6 WHERE id = ?1"),
                params![j.id.as_str(), job_state(j.state), j.at, j.zone, micros(j.next_at), written(&j.what)],
            )
            .map_err(fault)?;
        one(n, "job")
    }

    fn job(&self, _: Own, view: &View<'_>, id: &JobId) -> Result<Option<Job>, Fault> {
        view.conn().query_row(&format!("SELECT {JOB_COLUMNS} FROM job WHERE id = ?1"), [id.as_str()], job_row).optional().map_err(fault)?.map(job).transpose()
    }

    fn backup(&self, _: Own, view: &View<'_>) -> Result<Option<Job>, Fault> {
        view.conn().query_row(&format!("SELECT {JOB_COLUMNS} FROM job WHERE kind = 'backup' AND state <> 'deleted'"), [], job_row).optional().map_err(fault)?.map(job).transpose()
    }

    fn insert_run(&self, _: Own, unit: &mut Unit<'_>, r: &Run) -> Result<(), Fault> {
        let (state, said) = run_state(&r.state);
        let by = match r.by {
            By::Time => "time",
            By::User => "user",
        };
        unit.conn()
            .execute(
                &format!(
                    "INSERT INTO job_run(id, created_at, updated_at, job_id, no, due_at, \"by\", what, state, begun_at, ended_at, said)
                     VALUES (?1, {NOW}, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)"
                ),
                params![r.id.as_str(), r.job.as_str(), r.no, micros(Some(r.due_at)), by, written(&r.what), state, micros(r.begun_at), micros(r.ended_at), said],
            )
            .map_err(fault)?;
        Ok(())
    }

    fn update_run(&self, _: Own, unit: &mut Unit<'_>, r: &Run) -> Result<(), Fault> {
        let (state, said) = run_state(&r.state);
        let n = unit
            .conn()
            .execute(
                &format!("UPDATE job_run SET updated_at = {NOW}, state = ?2, begun_at = ?3, ended_at = ?4, said = ?5 WHERE id = ?1"),
                params![r.id.as_str(), state, micros(r.begun_at), micros(r.ended_at), said],
            )
            .map_err(fault)?;
        one(n, "job_run")
    }

    fn run(&self, _: Own, view: &View<'_>, id: &JobRunId) -> Result<Option<Run>, Fault> {
        Ok(runs(view, "WHERE id = ?1", [id.as_str()])?.pop())
    }

    fn runs(&self, _: Own, view: &View<'_>, job: &JobId, most: u32) -> Result<Vec<Run>, Fault> {
        runs(view, "WHERE job_id = ?1 ORDER BY no DESC LIMIT ?2", params![job.as_str(), most])
    }

    fn failed_runs(&self, _: Own, view: &View<'_>, job: &JobId) -> Result<Vec<Run>, Fault> {
        runs(
            view,
            "WHERE job_id = ?1 AND state = 'failed' AND no > (SELECT coalesce(max(no), 0) FROM job_run WHERE job_id = ?1 AND state = 'done') ORDER BY no",
            [job.as_str()],
        )
    }

    fn open_runs(&self, _: Own, view: &View<'_>) -> Result<Vec<Run>, Fault> {
        runs(view, "WHERE state IN ('waiting', 'running')", [])
    }

    fn copy(&self, _: Own, to: &Path, pulse: &Arc<Pulse>) -> Result<Vec<Named>, Failed> {
        copy(self, to, pulse).map_err(|e| {
            tracing::warn!(error = %e, "the backup's copy of the database");
            match &e {
                super::Error::Sql(rusqlite::Error::SqliteFailure(f, _)) => match f.code {
                    ErrorCode::DiskFull => Failed::DiskFull { disk: Disk::Data },
                    code => Failed::Copy { error: format!("{code:?}") },
                },
                _ => Failed::Copy { error: "Database".into() },
            }
        })
    }

    fn watch(&self, _: Own, f: Box<dyn Fn() + Send + Sync>) {
        self.on_commit(move |tables, _| {
            if Table::any_changed(TABLES, tables) {
                f();
            }
        });
    }
}

/// How many of SQLite's own steps are between two beats: some thousands in a millisecond.
const STEPS: std::ffi::c_int = 100_000;

fn beating(conn: &mut Connection, pulse: &Arc<Pulse>) -> SqlResult<()> {
    let pulse = Arc::clone(pulse);
    conn.progress_handler(STEPS, Some(move || {
        pulse.beat();
        false
    }))
}

/// A connection to a backup's copy of the main file, made here and by its own path: never one to
/// the main file, whose connections are the store's.
pub(super) struct Copied(Connection);

impl Copied {
    fn open(path: &Path, pulse: &Arc<Pulse>) -> super::Result<Copied> {
        let mut conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        beating(&mut conn, pulse)?;
        Ok(Copied(conn))
    }

    pub(super) fn conn(&self) -> &Connection {
        &self.0
    }
}

/// The copy of a backup ([`Port::copy`]). `VACUUM INTO` reads one moment of the file, as any
/// reader does, so the writes go on. What lets someone in is then taken out of the copy by its
/// owner, and the copy written anew by a second `VACUUM`: deleted rows are zeroed first
/// (`secure_delete`), and no page of the first copy is left.
fn copy(main: &Sqlite, to: &Path, pulse: &Arc<Pulse>) -> super::Result<Vec<Named>> {
    let path = main.read_handle().reader()?.path().map(std::path::PathBuf::from).ok_or_else(|| rusqlite::Error::InvalidPath(to.into()))?;
    // A connection of its own: the reads keep theirs.
    let mut from = super::read::read_only(&path)?;
    beating(&mut from, pulse)?;
    let name = to.to_str().ok_or_else(|| rusqlite::Error::InvalidPath(to.into()))?;
    from.execute("VACUUM INTO ?1", [name])?;
    drop(from);

    let copied = Copied::open(to, pulse)?;
    let copy = copied.conn();
    // No journal: a copy that is stopped here is thrown away, and nothing lies beside it.
    copy.query_row("PRAGMA journal_mode = OFF", [], |_| Ok(()))?;
    // It answers with what it is now.
    copy.query_row("PRAGMA secure_delete = ON", [], |_| Ok(()))?;
    super::access::take_out(&copied)?;
    copy.execute_batch("VACUUM")?;
    let checked: String = copy.query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))?;
    if checked != "ok" {
        return Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT), Some(checked)).into());
    }
    Ok(super::files::all(copy)?)
}
