//! `jobs` (data.md 6.1, runtime.md 6.2): what workriver itself does at a set time,
//! without an agent and in no project. It owns `job`, a standing order of the user's, and
//! `job_run`, one carrying out of it. There is one job: the backup to a folder.
//!
//! Here are the records, what the user does to them (permissions.md W45, W46, R29) and when a run
//! is made, begins and ends. [`runner`] has the threads, [`backup`] the order of a backup, and
//! [`folder`] every look at and change of the user's folder.

mod backup;
mod folder;
pub(crate) mod runner;
pub(crate) mod store;

pub use folder::{Tried, try_folder};
pub use runner::Runner;
pub use store::{Backup, By, Counts, Disk, Failed, Job, JobState, Run, RunState};

use std::path::Path;
use std::time::SystemTime;

use store::{Own, Port};
use workriver_unit::Fault;

use crate::access::{Action, Caller, Error, Target, Why, authorize};
use crate::ids::{self, JobId, JobRunId, MachineId};
use crate::projects::{ScheduleRule, first_due};

/// `jobs`' storage port, as a bound: every backend that implements the port has it. Its methods
/// are not reachable through it (code.md 4.5 item 2): each takes a witness whose constructor is
/// visible only inside `jobs`.
///
/// ```compile_fail,E0277
/// // A generic caller holding the bound cannot make the witness a port method takes.
/// fn around<B: workriver::jobs::JobsStore>(b: &B) {
///     b.watch(Default::default(), Box::new(|| {}));
/// }
/// ```
pub trait JobsStore: Port {}

impl<B: Port> JobsStore for B {}

/// The witness every port call carries.
const O: Own = Own(());

/// How many of its newest runs a job is read with.
pub const RUNS_SHOWN: u32 = 30;

/// Where a backup is made from: this service's data directory, and whose it is.
#[derive(Clone, Copy)]
pub struct Place<'a> {
    pub data: &'a Path,
    pub me: &'a MachineId,
}

/// A backup as the user sets it up.
#[derive(Clone, Debug)]
pub struct NewBackup {
    pub folder: String,
    pub at: String,
    pub zone: String,
    pub copies: u32,
}

/// What of it is new; the rest stays as it is.
#[derive(Clone, Debug, Default)]
pub struct BackupEdit {
    /// The folder chosen now, be it the one it has: it is looked at, and made ready, again.
    pub folder: Option<String>,
    /// The time and its zone.
    pub daily: Option<(String, String)>,
    pub copies: Option<u32>,
}

/// What else the user does to a job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    Pause,
    Resume,
    /// A run at once. `last`: the newest run the user knows of, or none.
    RunNow { last: Option<JobRunId> },
    Delete,
}

fn refused(code: &'static str, what: impl Into<String>) -> Error {
    Error::Invalid(Why::new(code, what))
}

impl Job {
    fn rule(&self) -> ScheduleRule {
        ScheduleRule::Daily { at: self.at.clone(), zone: self.zone.clone() }
    }

    /// The first time after `t` at which it is due, or why that cannot be told.
    fn next(&self, t: SystemTime) -> Result<SystemTime, String> {
        // A daily rule counts from nothing.
        self.rule().next(t, t)
    }
}

/// A time of the day and its zone as they are stored, by the rule of a schedule.
fn daily(at: &str, zone: &str) -> Result<(String, String), Error> {
    match (ScheduleRule::Daily { at: at.into(), zone: zone.into() }).checked()? {
        ScheduleRule::Daily { at, zone } => Ok((at, zone)),
        ScheduleRule::Every { .. } => unreachable!("a daily rule stays one"),
    }
}

fn copies(n: u32) -> Result<u32, Error> {
    if n == 0 { Err(refused("jobs.copies", "a backup keeps at least one copy")) } else { Ok(n) }
}

// --- W45 ---

/// W45: the user sets the backup up, in force from now. The folder is looked at and made ready
/// before the unit that writes the job, and by nobody else's word.
pub fn set_up<B: JobsStore>(b: &B, caller: &Caller<'_, B>, place: Place<'_>, new: &NewBackup) -> Result<JobId, Error> {
    let none_yet = |view: &B::View<'_>| {
        authorize(&caller.principal(view)?, Action::JobWrite, &Target::none())?;
        match b.backup(O, view)? {
            Some(_) => Err(refused("jobs.set_up", "the backup is set up already")),
            None => Ok(()),
        }
    };
    b.read(none_yet)?;
    let ((at, zone), copies) = (daily(&new.at, &new.zone)?, copies(new.copies)?);
    let what = folder::prepare(place, &new.folder).map(|(folder, set)| Backup { folder, set, copies })?;
    b.write(|unit| {
        none_yet(B::view(unit))?;
        let mut job = Job { id: JobId::new(), state: JobState::Active, at: at.clone(), zone: zone.clone(), next_at: None, what: what.clone() };
        job.next_at = Some(first_due(&job.rule(), ids::now())?);
        b.insert_job(O, unit, &job)?;
        Ok(job.id)
    })
}

/// W45: the job the user is to change, which is not deleted.
fn to_write<B: JobsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>, id: &JobId) -> Result<Job, Error> {
    // Before the row is looked for: nobody else learns whether there is one.
    authorize(&caller.principal(view)?, Action::JobWrite, &Target::none())?;
    let job = b.job(O, view, id)?.ok_or_else(|| Error::Missing(Why::new("not_found", format!("job {id}")).with("what", "job").with("id", id)))?;
    if job.state == JobState::Deleted {
        return Err(refused("jobs.deleted", format!("job {id} was deleted")));
    }
    Ok(job)
}

/// W45: another folder, time or number of copies.
pub fn change<B: JobsStore>(b: &B, caller: &Caller<'_, B>, place: Place<'_>, id: &JobId, edit: &BackupEdit) -> Result<(), Error> {
    b.read(|view| to_write(b, view, caller, id))?;
    let daily = edit.daily.as_ref().map(|(at, zone)| daily(at, zone)).transpose()?;
    let copies = edit.copies.map(copies).transpose()?;
    // Only a folder the user chose now: one whose disk is away would be made anew on the disk
    // its mount point is on.
    let folder = edit.folder.as_ref().map(|f| folder::prepare(place, f)).transpose()?;
    b.write(|unit| {
        let was = to_write(b, B::view(unit), caller, id)?;
        let mut job = was.clone();
        if let Some((folder, set)) = &folder {
            (job.what.folder, job.what.set) = (folder.clone(), set.clone());
        }
        job.what.copies = copies.unwrap_or(was.what.copies);
        if let Some((at, zone)) = &daily {
            (job.at, job.zone) = (at.clone(), zone.clone());
        }
        // What is not its time alone keeps the time.
        if job.rule() != was.rule() {
            let next = first_due(&job.rule(), ids::now())?;
            job.next_at = (job.state == JobState::Active).then_some(next);
        }
        if job == was {
            return Ok(());
        }
        withdraw(b, unit, id)?;
        Ok(b.update_job(O, unit, &job)?)
    })
}

/// W45: pause, resume, run now or delete.
pub fn order<B: JobsStore>(b: &B, caller: &Caller<'_, B>, id: &JobId, order: &Order) -> Result<(), Error> {
    b.write(|unit| {
        let mut job = to_write(b, B::view(unit), caller, id)?;
        let active = job.state == JobState::Active;
        let now = ids::now();
        match order {
            Order::Pause | Order::Delete => {
                withdraw(b, unit, id)?;
                (job.state, job.next_at) = (if *order == Order::Pause { JobState::Paused } else { JobState::Deleted }, None);
            }
            Order::Resume if active => return Ok(()),
            Order::Resume => (job.state, job.next_at) = (JobState::Active, Some(first_due(&job.rule(), now)?)),
            Order::RunNow { .. } if !active => return Err(refused("jobs.paused", format!("job {id} is paused"))),
            Order::RunNow { last } => {
                let newest = b.runs(O, B::view(unit), id, 1)?.pop();
                if newest.as_ref().map(|r| &r.id) != last.as_ref() {
                    return Err(refused("jobs.ran", format!("job {id} has a newer run")));
                }
                if newest.is_some_and(|r| !r.state.ended()) {
                    return Err(refused("jobs.running", format!("job {id} has a run that has not ended")));
                }
                return Ok(make(b, unit, &job, now, By::User)?);
            }
        }
        Ok(b.update_job(O, unit, &job)?)
    })
}

/// A run of `id` that has not begun is not to begin any more.
fn withdraw<B: JobsStore>(b: &B, unit: &mut B::Unit<'_>, id: &JobId) -> Result<(), Fault> {
    let newest = b.runs(O, B::view(unit), id, 1)?.pop();
    match newest.filter(|r| r.state == RunState::Waiting) {
        Some(run) => b.update_run(O, unit, &Run { state: RunState::Failed(Failed::Withdrawn), ended_at: Some(ids::now()), ..run }),
        None => Ok(()),
    }
}

// --- R29 ---

/// The backup as the page shows it.
pub struct Shown {
    pub job: Job,
    /// Its newest runs, the newest first.
    pub runs: Vec<Run>,
    /// Since when it has failed, if its last finished run did.
    pub failing: Option<Failing>,
}

/// R29: the backup, if one is set up.
pub fn read<B: JobsStore>(b: &B, view: &B::View<'_>, caller: &Caller<'_, B>) -> Result<Option<Shown>, Error> {
    authorize(&caller.principal(view)?, Action::ReadJobs, &Target::none())?;
    let Some(job) = b.backup(O, view)? else { return Ok(None) };
    Ok(Some(Shown { runs: b.runs(O, view, &job.id, RUNS_SHOWN)?, failing: failing_of(b, view, &job)?, job }))
}

/// A job whose last finished run failed: how, and since when it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failing {
    pub job: JobId,
    pub why: Failed,
    pub since: SystemTime,
}

fn failing_of<B: JobsStore>(b: &B, view: &B::View<'_>, job: &Job) -> Result<Option<Failing>, Fault> {
    if job.state != JobState::Active {
        return Ok(None);
    }
    let failed: Vec<(Failed, SystemTime)> = b
        .failed_runs(O, view, &job.id)?
        .into_iter()
        .filter_map(|r| match r.state {
            RunState::Failed(why) if why != Failed::Withdrawn => Some((why, r.ended_at?)),
            _ => None,
        })
        .collect();
    let Some((_, since)) = failed.first() else { return Ok(None) };
    Ok(failed.last().map(|(why, _)| Failing { job: job.id.clone(), why: why.clone(), since: *since }))
}

/// What of `jobs` waits for the user, for `views`, which has authorized the read (R1): the
/// backup that fails, until a later run is done or the user pauses or deletes it.
pub(crate) fn failing<B: JobsStore>(b: &B, view: &B::View<'_>) -> Result<Option<Failing>, Fault> {
    match b.backup(O, view)? {
        Some(job) => failing_of(b, view, &job),
        None => Ok(None),
    }
}

// --- a run's life (runtime.md 6.2): workriver's own, by the runner ---

fn make<B: JobsStore>(b: &B, unit: &mut B::Unit<'_>, job: &Job, due_at: SystemTime, by: By) -> Result<(), Fault> {
    let no = b.runs(O, B::view(unit), &job.id, 1)?.pop().map_or(1, |r| r.no + 1);
    b.insert_run(O, unit, &Run { id: JobRunId::new(), job: job.id.clone(), no, due_at, by, what: job.what.clone(), state: RunState::Waiting, begun_at: None, ended_at: None })
}

/// Workriver starts at `now`: what ran when it ended is `stopped`. It is begun again at once if
/// the job still orders the same, unless the run before ended the same way: then at its time.
fn settle_stopped<B: JobsStore>(b: &B, now: SystemTime) -> Result<(), Fault> {
    b.write(|unit| {
        for run in b.open_runs(O, B::view(unit))?.into_iter().filter(|r| r.state == RunState::Running) {
            let twice = b.runs(O, B::view(unit), &run.job, 2)?.iter().any(|r| r.state == RunState::Failed(Failed::Stopped));
            let (due_at, by, what) = (run.due_at, run.by, run.what.clone());
            let job = b.job(O, B::view(unit), &run.job)?;
            b.update_run(O, unit, &Run { state: RunState::Failed(Failed::Stopped), ended_at: Some(now), ..run })?;
            if let Some(job) = job.filter(|j| !twice && j.state == JobState::Active && j.what == what) {
                make(b, unit, &job, due_at, by)?;
            }
        }
        Ok(())
    })
}

/// Makes the run that is due at `now`, one for all the times that passed, and returns when the
/// job is due next. A time that cannot be told any more pauses the job.
fn due<B: JobsStore>(b: &B, now: SystemTime) -> Result<Option<SystemTime>, Fault> {
    let next_at = |view: &B::View<'_>| Ok::<_, Fault>(b.backup(O, view)?.and_then(|job| job.next_at));
    // A look writes nothing.
    match b.read(next_at)? {
        Some(at) if at <= now => {}
        at => return Ok(at),
    }
    b.write(|unit| {
        let Some((mut job, due_at)) = b.backup(O, B::view(unit))?.and_then(|job| job.next_at.filter(|at| *at <= now).map(|at| (job, at))) else { return next_at(B::view(unit)) };
        // An unfinished one holds the job, and its begin covers the times that passed.
        if b.runs(O, B::view(unit), &job.id, 1)?.iter().any(|r| !r.state.ended()) {
            return Ok(None);
        }
        if advance(&mut job, now) {
            make(b, unit, &job, due_at, By::Time)?;
        }
        b.update_job(O, unit, &job)?;
        Ok(job.next_at)
    })
}

/// Sets the next time of an active job after `now`. False: it cannot be told, so it is paused.
fn advance(job: &mut Job, now: SystemTime) -> bool {
    match job.next(now) {
        Ok(next) => job.next_at = Some(next),
        Err(why) => {
            tracing::warn!(job = %job.id, %why, "the next run of a job cannot be told; the job is paused");
            (job.state, job.next_at) = (JobState::Paused, None);
        }
    }
    job.next_at.is_some()
}

/// Begins the run that waits, if one does: it covers the times that passed while it waited.
fn begin<B: JobsStore>(b: &B, now: SystemTime) -> Result<Option<Run>, Fault> {
    if !b.read(|view| Ok::<_, Fault>(b.open_runs(O, view)?.iter().any(|r| r.state == RunState::Waiting)))? {
        return Ok(None);
    }
    b.write(|unit| {
        let Some(run) = b.open_runs(O, B::view(unit))?.into_iter().find(|r| r.state == RunState::Waiting) else { return Ok(None) };
        if let Some(mut job) = b.job(O, B::view(unit), &run.job)?.filter(|j| j.next_at.is_some_and(|at| at <= now)) {
            advance(&mut job, now);
            b.update_job(O, unit, &job)?;
        }
        let run = Run { state: RunState::Running, begun_at: Some(now), ..run };
        b.update_run(O, unit, &run)?;
        Ok(Some(run))
    })
}

/// Whether the run is still its worker's: nothing has ended it.
fn still<B: JobsStore>(b: &B, id: &JobRunId) -> Result<bool, Fault> {
    b.read(|view| Ok(b.run(O, view, id)?.is_some_and(|r| r.state == RunState::Running)))
}

/// Ends a run that has not ended. What comes later than an end changes nothing.
fn end<B: JobsStore>(b: &B, id: &JobRunId, state: &RunState, now: SystemTime) -> Result<(), Fault> {
    b.write(|unit| match b.run(O, B::view(unit), id)? {
        Some(run) if !run.state.ended() => b.update_run(O, unit, &Run { state: state.clone(), ended_at: Some(now), ..run }),
        _ => Ok(()),
    })
}

pub fn watch<B: JobsStore>(b: &B, f: Box<dyn Fn() + Send + Sync>) {
    b.watch(O, f)
}

#[cfg(test)]
mod tests;
