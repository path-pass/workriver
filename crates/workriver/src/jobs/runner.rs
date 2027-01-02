//! What carries the jobs out (runtime.md 6.2): one thread for their times, and, while a run goes
//! on, one for its work. There is never more than one at work: one that hangs in a call of the
//! system keeps the next from beginning until it is back.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use workriver_unit::Fault;

use super::folder::Step;
use super::{Failed, JobsStore, Place, Run, RunState, backup, begin, due, end, settle_stopped, still, watch};
use crate::agents::MOST_SLEEP;
use crate::ids::{self, JobRunId};

/// A run that has read and written nothing for so long has failed.
const HANGS: Duration = Duration::from_secs(600);

/// How often the one at work has read or written something.
#[derive(Default)]
pub struct Pulse(AtomicU64);

impl Pulse {
    pub(crate) fn beat(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

/// The run at work.
struct Work {
    run: JobRunId,
    /// What it came to. It is there before the bell rings for it: a look that came between the
    /// bell and the end of the thread would else find it at work still, and sleep.
    done: Receiver<RunState>,
    pulse: Arc<Pulse>,
    /// Its beats at the last look, and since when they are so many.
    seen: u64,
    since: Instant,
}

/// What the thread of the times remembers from one look to the next.
#[derive(Default)]
struct Looks {
    settled: bool,
    work: Option<Work>,
    /// An end the store has not taken yet.
    ended: Option<(JobRunId, RunState)>,
}

#[derive(Default)]
struct Wake {
    woken: bool,
    stop: bool,
}

/// The jobs' threads, and whether one hangs.
pub struct Runner<B: 'static> {
    b: &'static B,
    place: Place<'static>,
    wake: Mutex<Wake>,
    bell: Condvar,
    hung: AtomicBool,
    /// Told when [`Runner::hung`] changes, which is in no record.
    pub(crate) changed: OnceLock<Box<dyn Fn() + Send + Sync>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    /// Called at each step of a run, before it: where a test stops one.
    #[cfg(test)]
    pub(super) at: OnceLock<Box<dyn Fn(Step<'_>) + Send + Sync>>,
}

impl<B: JobsStore + Send + Sync> Runner<B> {
    pub(crate) fn new(b: &'static B, place: Place<'static>) -> Runner<B> {
        Runner {
            b,
            place,
            wake: Mutex::default(),
            bell: Condvar::new(),
            hung: AtomicBool::new(false),
            changed: OnceLock::new(),
            thread: Mutex::new(None),
            #[cfg(test)]
            at: OnceLock::new(),
        }
    }

    /// The work of a run that was given up has not come back: no other begins.
    pub fn hung(&self) -> bool {
        self.hung.load(Ordering::SeqCst)
    }

    fn set_hung(&self, hung: bool) {
        if self.hung.swap(hung, Ordering::SeqCst) != hung
            && let Some(changed) = self.changed.get()
        {
            changed();
        }
    }

    pub(crate) fn start(&'static self) -> std::io::Result<()> {
        watch(self.b, Box::new(|| self.ring(false)));
        let thread = std::thread::Builder::new().name("workriver-jobs".into()).spawn(|| {
            let mut looks = Looks::default();
            loop {
                let wait = self.look(&mut looks).unwrap_or_else(|fault| {
                    // Work is stopped (machines.md 7.3), which the page says: no fault to log.
                    if fault.reason().is_none() {
                        tracing::warn!(%fault, "the jobs cannot be looked at");
                    }
                    MOST_SLEEP
                });
                let asleep = self.wake.lock().unwrap_or_else(PoisonError::into_inner);
                let (mut wake, _) = self.bell.wait_timeout_while(asleep, wait, |w| !w.woken && !w.stop).unwrap_or_else(PoisonError::into_inner);
                wake.woken = false;
                if wake.stop {
                    break;
                }
            }
        })?;
        *self.thread.lock().unwrap_or_else(PoisonError::into_inner) = Some(thread);
        Ok(())
    }

    /// No run begins any more. The one at work is left, as by a kill: it ends with the process, and
    /// the next start settles its record.
    pub(crate) fn stop(&self) {
        self.ring(true);
        if let Some(thread) = self.thread.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = thread.join();
        }
    }

    fn ring(&self, stop: bool) {
        let mut wake = self.wake.lock().unwrap_or_else(PoisonError::into_inner);
        wake.woken = true;
        wake.stop |= stop;
        self.bell.notify_all();
    }

    /// One look: what ended is written, what is due is made, and the next begins if none is at
    /// work. Returns how long there is nothing to do, if nothing rings.
    fn look(&'static self, looks: &mut Looks) -> Result<Duration, Fault> {
        let now = ids::now();
        if !looks.settled {
            // No work is under way in this process yet, and no other has this directory.
            backup::clear(self.place.data).map_err(|e| Fault::new(workriver_unit::FaultKind::Unavailable, format!("the copy a stopped backup left cannot be removed: {e}")))?;
            settle_stopped(self.b, now)?;
            looks.settled = true;
        }
        if let Some(state) = looks.work.as_ref().and_then(|w| w.done.try_recv().ok()) {
            looks.ended = looks.work.take().map(|work| (work.run, state));
            self.set_hung(false);
        }
        if let Some(work) = &mut looks.work {
            let beats = work.pulse.0.load(Ordering::Relaxed);
            if beats != work.seen {
                (work.seen, work.since) = (beats, Instant::now());
            } else if !self.hung() && work.since.elapsed() >= HANGS {
                looks.ended = Some((work.run.clone(), RunState::Failed(Failed::NoProgress)));
                self.set_hung(true);
            }
        }
        if let Some((run, state)) = &looks.ended {
            end(self.b, run, state, now)?;
            looks.ended = None;
        }
        let next = due(self.b, now)?;
        if looks.work.is_none()
            && let Some(run) = begin(self.b, now)?
        {
            looks.work = Some(self.work(run)?);
        }
        Ok(next.map_or(MOST_SLEEP, |at| at.duration_since(now).unwrap_or_default().min(MOST_SLEEP)))
    }

    /// Carries a run that has begun out, on a thread of its own.
    fn work(&'static self, run: Run) -> Result<Work, Fault> {
        let pulse = Arc::new(Pulse::default());
        let (id, beats) = (run.id.clone(), Arc::clone(&pulse));
        let (say, done) = mpsc::channel();
        let thread = std::thread::Builder::new().name("workriver-backup".into()).spawn(move || {
            let go = |step: Step<'_>| self.go(&run.id, &beats, step);
            let begun = run.begun_at.unwrap_or_else(ids::now);
            let came = catch_unwind(AssertUnwindSafe(|| backup::run(self.b, self.place, &run.what, begun, &beats, &go)));
            // Its panic was caught, so it always has something to say.
            let _ = say.send(match came {
                Ok(Ok(counts)) => RunState::Done(counts),
                Ok(Err(why)) => RunState::Failed(why),
                Err(_) => RunState::Failed(Failed::Copy { error: "Panic".into() }),
            });
            self.ring(false);
        });
        match thread {
            Ok(_) => Ok(Work { run: id, done, pulse, seen: u64::MAX, since: Instant::now() }),
            Err(e) => {
                end(self.b, &id, &RunState::Failed(Failed::Copy { error: format!("{:?}", e.kind()) }), ids::now())?;
                Err(Fault::new(workriver_unit::FaultKind::Unavailable, format!("the backup's thread cannot start: {e}")))
            }
        }
    }

    /// Before a step of run `id`: whether it may be done. It may not when the run has ended in
    /// the records meanwhile, or when that cannot be read.
    fn go(&self, id: &JobRunId, pulse: &Pulse, _step: Step<'_>) -> Result<(), Failed> {
        #[cfg(test)]
        if let Some(at) = self.at.get() {
            at(_step);
        }
        pulse.beat();
        match still(self.b, id) {
            Ok(true) => Ok(()),
            Ok(false) => Err(Failed::NoProgress),
            Err(fault) => {
                tracing::warn!(%fault, "whether a run is still to be done cannot be read");
                Err(Failed::Copy { error: "Unavailable".into() })
            }
        }
    }
}

#[cfg(test)]
mod tests;
