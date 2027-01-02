//! The port of `jobs` (code.md 4.5): its records, their reads and writes, the copy of the
//! database, and its change notice. Outside `jobs` the port is the bound [`super::JobsStore`] and
//! nothing more, and every method takes [`Own`], which only `jobs` can make.

use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use workriver_unit::{Backend, Fault};

use super::runner::Pulse;
use crate::ids::{JobId, JobRunId};

/// The witness of a call from inside `jobs`.
#[derive(Clone, Copy)]
pub struct Own(pub(in crate::jobs) ());

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub enum JobState {
    Active,
    Paused,
    Deleted,
}

/// What a backup does: what the user ordered, and nothing secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    /// The user's folder, resolved; `workriver-backup/` is in it.
    pub folder: String,
    /// The id the folder's `about.json` has too: without it the folder is not there.
    pub set: String,
    /// How many copies of the database stay in the folder.
    pub copies: u32,
}

/// The backup, as the user set it: each day at `at` by the clock of `zone`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: JobId,
    pub state: JobState,
    pub at: String,
    pub zone: String,
    /// When it is due; of an active one alone.
    pub next_at: Option<SystemTime>,
    pub what: Backup,
}

/// What made a run: its time, or the user's press.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts", rename = "RunBy")]
pub enum By {
    Time,
    User,
}

/// What a finished backup tells.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export_to = "wire.ts", rename = "BackupCounts")]
pub struct Counts {
    /// The name of the copy of the database, which is the time it was made.
    pub copy: String,
    /// The copies in the folder now.
    pub copies: u32,
    /// The attachments of this copy, and how many of them were written now.
    pub attachments: u32,
    pub written: u32,
    /// The bytes of all that is workriver's in the folder.
    #[ts(type = "number")]
    pub bytes: u64,
}

/// Which disk was full.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts", rename = "FullDisk")]
pub enum Disk {
    /// The data directory's, where the copy is made first.
    Data,
    Folder,
}

/// Why a run failed: a fixed name with its values, and no text of a program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "why", rename_all = "snake_case")]
#[ts(export_to = "wire.ts", rename = "JobFailed")]
pub enum Failed {
    /// Workriver ended in the middle of it.
    Stopped,
    /// Nothing was read or written for so long that it was given up.
    NoProgress,
    /// The user changed, paused or deleted the job before it began: no failure to show.
    Withdrawn,
    /// The folder is not there, or is not the one that was set up: its disk is not connected.
    FolderMissing,
    /// Others can write to `workriver-backup/` or read it, or it is a link.
    FolderNotPrivate,
    /// What has the name of one of workriver's files there is a link, a directory or the like.
    NotOurs { name: String },
    DiskFull { disk: Disk },
    /// The bytes of an attachment are not in the store, or not as they were posted: the name it
    /// was posted under.
    Attachment { name: String },
    /// A file read again after it was written has other bytes.
    Damaged { name: String },
    /// The system refused to read or write in the folder: the error's kind, as Rust names it.
    Folder { error: String },
    /// The copy could not be made in the data directory.
    Copy { error: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunState {
    /// Made, and not begun.
    Waiting,
    Running,
    Done(Counts),
    Failed(Failed),
}

impl RunState {
    pub fn ended(&self) -> bool {
        matches!(self, RunState::Done(_) | RunState::Failed(_))
    }
}

/// One carrying out of the job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: JobRunId,
    pub job: JobId,
    /// Its place among the job's runs, from 1.
    pub no: u32,
    /// The time it stands for; of one by hand, the time of the press.
    pub due_at: SystemTime,
    pub by: By,
    /// The job's, when the run was made: what the user ordered, whatever is changed later.
    pub what: Backup,
    pub state: RunState,
    pub begun_at: Option<SystemTime>,
    pub ended_at: Option<SystemTime>,
}

/// An attachment a copy of the database names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub sha256: String,
    pub size: u64,
    /// A name it was posted under.
    pub name: String,
}

/// The port: what `jobs` asks of its storage.
pub trait Port: Backend {
    fn insert_job(&self, own: Own, unit: &mut Self::Unit<'_>, job: &Job) -> Result<(), Fault>;
    /// Writes every field of a job that is here.
    fn update_job(&self, own: Own, unit: &mut Self::Unit<'_>, job: &Job) -> Result<(), Fault>;
    fn job(&self, own: Own, view: &Self::View<'_>, id: &JobId) -> Result<Option<Job>, Fault>;
    /// The backup that is not deleted: the table holds one at the most.
    fn backup(&self, own: Own, view: &Self::View<'_>) -> Result<Option<Job>, Fault>;

    fn insert_run(&self, own: Own, unit: &mut Self::Unit<'_>, run: &Run) -> Result<(), Fault>;
    /// Writes a run's state and its times.
    fn update_run(&self, own: Own, unit: &mut Self::Unit<'_>, run: &Run) -> Result<(), Fault>;
    fn run(&self, own: Own, view: &Self::View<'_>, id: &JobRunId) -> Result<Option<Run>, Fault>;
    /// A job's newest runs, at most `most`, the newest first.
    fn runs(&self, own: Own, view: &Self::View<'_>, job: &JobId, most: u32) -> Result<Vec<Run>, Fault>;
    /// The failed runs of a job since its last one that was done, the oldest first.
    fn failed_runs(&self, own: Own, view: &Self::View<'_>, job: &JobId) -> Result<Vec<Run>, Fault>;
    /// Every run that waits or runs, of a deleted job too.
    fn open_runs(&self, own: Own, view: &Self::View<'_>) -> Result<Vec<Run>, Fault>;

    /// Writes a copy of the whole database, of one moment, into `to`, a new file beside it:
    /// without the sessions, the tokens and the account, of which no byte is left, and checked.
    /// The writes go on meanwhile. Returns the attachments the copy names, each once.
    fn copy(&self, own: Own, to: &Path, pulse: &Arc<Pulse>) -> Result<Vec<Named>, Failed>;

    fn watch(&self, own: Own, f: Box<dyn Fn() + Send + Sync>);
}
