//! The jobs: R29, and the writes W45 and W46, each the user's alone. A write answers what R29
//! gives. What a run does is workriver's own and has no route.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use workriver_unit::Backend;

use super::Entry;
use super::answer::{Answer, Called, Receipt, Refusal, Written, blocking, receipt};
use super::projects::body;
use super::wire::{id, ms};
use crate::ids::{JobId, JobRunId};
use crate::jobs::{self, BackupEdit, By, Counts, Failed, JobState, NewBackup, Order, Place, RunState};

pub(super) fn routes() -> Router<Arc<Entry>> {
    Router::new()
        .route("/api/jobs", get(read))
        .route("/api/jobs/backup", post(set_up))
        .route("/api/jobs/folder", post(try_folder))
        .route("/api/jobs/{id}/edit", post(edit))
        .route("/api/jobs/{id}/run", post(run))
        .route("/api/jobs/{id}/pause", post(pause))
        .route("/api/jobs/{id}/resume", post(resume))
        .route("/api/jobs/{id}/delete", post(delete))
}

/// R29: what workriver does at a set time.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct Jobs {
    /// None: it is not set up.
    backup: Option<BackupJob>,
    /// The work of a run that was given up has not come back from the system: nothing else
    /// begins until it does, or workriver is started again.
    hung: bool,
}

/// The backup, as the user set it up, and its newest runs.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct BackupJob {
    id: JobId,
    state: JobState,
    folder: String,
    copies: u32,
    /// Each day at this time by the clock of `zone`.
    at: String,
    zone: String,
    #[ts(type = "number | null")]
    next_at_ms: Option<u64>,
    /// The newest first, a fixed number at the most.
    runs: Vec<JobRun>,
    /// Since when it has failed; null when its last finished run did not.
    #[ts(type = "number | null")]
    failing_since_ms: Option<u64>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub(super) enum JobRunState {
    Waiting,
    Running,
    Done,
    Failed,
}

/// One run of a job.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct JobRun {
    id: JobRunId,
    by: By,
    state: JobRunState,
    /// The folder it writes to, which the job may have changed since.
    folder: String,
    /// The time it stands for.
    #[ts(type = "number")]
    due_at_ms: u64,
    #[ts(type = "number | null")]
    begun_at_ms: Option<u64>,
    #[ts(type = "number | null")]
    ended_at_ms: Option<u64>,
    /// Of one that is done.
    done: Option<Counts>,
    /// Of one that failed.
    failed: Option<Failed>,
}

impl From<jobs::Run> for JobRun {
    fn from(r: jobs::Run) -> JobRun {
        let (state, done, failed) = match r.state {
            RunState::Waiting => (JobRunState::Waiting, None, None),
            RunState::Running => (JobRunState::Running, None, None),
            RunState::Done(counts) => (JobRunState::Done, Some(counts), None),
            RunState::Failed(why) => (JobRunState::Failed, None, Some(why)),
        };
        JobRun {
            id: r.id,
            by: r.by,
            state,
            folder: r.what.folder,
            due_at_ms: ms(&r.due_at),
            begun_at_ms: r.begun_at.as_ref().map(ms),
            ended_at_ms: r.ended_at.as_ref().map(ms),
            done,
            failed,
        }
    }
}

fn place(e: &Entry) -> Place<'static> {
    Place { data: e.parts.data, me: e.parts.me }
}

fn all(e: &Entry, called: &Called) -> Result<Jobs, Refusal> {
    let shown = e.parts.b.read(|v| jobs::read(e.parts.b, v, &called.caller))?;
    let backup = shown.map(|s| BackupJob {
        id: s.job.id,
        state: s.job.state,
        folder: s.job.what.folder,
        copies: s.job.what.copies,
        at: s.job.at,
        zone: s.job.zone,
        next_at_ms: s.job.next_at.as_ref().map(ms),
        runs: s.runs.into_iter().map(JobRun::from).collect(),
        failing_since_ms: s.failing.map(|f| ms(&f.since)),
    });
    Ok(Jobs { backup, hung: e.parts.jobs.hung() })
}

/// `GET /api/jobs` (R29).
async fn read(State(e): State<Arc<Entry>>, called: Called) -> Answer<Jobs> {
    blocking(move || all(&e, &called).map(axum::Json)).await
}

/// A backup as the user sets it up.
#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct BackupIn {
    /// On the computer of the data service, an absolute path.
    folder: String,
    at: String,
    zone: String,
    /// How many copies of the database stay: 1 or more.
    copies: u32,
}

/// W45: the user sets the backup up, in force from now.
async fn set_up(State(e): State<Arc<Entry>>, called: Called, b: Bytes) -> Answer<Receipt<Jobs>> {
    let n: BackupIn = body(&b)?;
    blocking(move || {
        let made = jobs::set_up(e.parts.b, &called.caller, place(&e), &NewBackup { folder: n.folder, at: n.at, zone: n.zone, copies: n.copies })?;
        receipt(Written::of("job", &made), all(&e, &called))
    })
    .await
}

/// A time of the day and its zone.
#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct DailyIn {
    at: String,
    zone: String,
}

/// What an edit changes: a field that is not sent stays as it is.
#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(super) struct BackupEditIn {
    /// Only when the user chose one now, be it the same: it is looked at and made ready again.
    folder: Option<String>,
    daily: Option<DailyIn>,
    copies: Option<u32>,
}

/// W45: another folder, time or number of copies.
async fn edit(State(e): State<Arc<Entry>>, called: Called, Path(job): Path<String>, b: Bytes) -> Answer<Receipt<Jobs>> {
    let (job, n) = (id(&job, JobId::parse, "job id")?, body::<BackupEditIn>(&b)?);
    blocking(move || {
        let edit = BackupEdit { folder: n.folder, daily: n.daily.map(|d| (d.at, d.zone)), copies: n.copies };
        jobs::change(e.parts.b, &called.caller, place(&e), &job, &edit)?;
        receipt(Written::of("job", &job), all(&e, &called))
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct BackupNowIn {
    /// The newest run that the page shows; null when it shows none.
    last: Option<String>,
}

/// W45: a run at once, unless there is a newer one than the page shows or one that has not ended.
async fn run(state: State<Arc<Entry>>, called: Called, job: Path<String>, b: Bytes) -> Answer<Receipt<Jobs>> {
    let r: BackupNowIn = body(&b)?;
    let last = r.last.map(|r| id(&r, JobRunId::parse, "job run id")).transpose()?;
    order(state, called, job, Order::RunNow { last }).await
}

async fn pause(state: State<Arc<Entry>>, called: Called, job: Path<String>) -> Answer<Receipt<Jobs>> {
    order(state, called, job, Order::Pause).await
}

async fn resume(state: State<Arc<Entry>>, called: Called, job: Path<String>) -> Answer<Receipt<Jobs>> {
    order(state, called, job, Order::Resume).await
}

async fn delete(state: State<Arc<Entry>>, called: Called, job: Path<String>) -> Answer<Receipt<Jobs>> {
    order(state, called, job, Order::Delete).await
}

async fn order(State(e): State<Arc<Entry>>, called: Called, Path(job): Path<String>, order: Order) -> Answer<Receipt<Jobs>> {
    let job = id(&job, JobId::parse, "job id")?;
    blocking(move || {
        jobs::order(e.parts.b, &called.caller, &job, &order)?;
        receipt(Written::of("job", &job), all(&e, &called))
    })
    .await
}

#[derive(Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts")]
pub(super) struct FolderIn {
    folder: String,
}

/// What a folder is that the user tries for a backup.
#[derive(Serialize, TS)]
#[ts(export_to = "wire.ts")]
pub(super) struct FolderTried {
    /// Its path, resolved.
    folder: String,
    /// How many of this workriver's copies are there already: a backup set up there goes on with
    /// them.
    copies: usize,
    /// The newest of them, by the time it was made.
    newest: Option<String>,
}

/// W46: `POST`, for a path belongs in no address. Nothing is changed.
async fn try_folder(State(e): State<Arc<Entry>>, called: Called, b: Bytes) -> Answer<FolderTried> {
    let f: FolderIn = body(&b)?;
    blocking(move || {
        let tried = jobs::try_folder(e.parts.b, &called.caller, place(&e), &f.folder)?;
        Ok(axum::Json(FolderTried { folder: tried.folder, copies: tried.copies.len(), newest: tried.copies.last().cloned() }))
    })
    .await
}
