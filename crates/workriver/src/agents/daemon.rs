//! The shell around the daemon's one consumer (runtime.md 12.1 item 4): one queue for the
//! whole daemon and one thread of its own that takes from it and calls
//! [`Consumer::handle`]. The shell holds nothing per agent but the timers the consumer asked
//! for and each connection's share of the queue.
//!
//! - **One queue.** A connection's frames go in in the order they arrived there, each counted
//!   against that connection's share ([`SHARE`]): its reader waits beyond it, so a sidecar
//!   that reports faster than the consumer handles slows its own connection only. A
//!   connection's end, a child's exit and a sweep's completion go in as they come.
//! - **"Rows changed" names no agent, and at most one waits**: the store's notice sets a mark
//!   and queues one; taking it clears the mark before the pass reads, so a commit during the
//!   pass queues the next one. The mark is one pending wake, queued or delayed: a pass that
//!   asks to run again after a pause joins a wake already pending instead of adding one.
//! - **Timers put events in the queue**: an agent's deadline, a pass again after a pause, the
//!   next idle reminder.
//! - **The queue is [`Queue`]**, a plain value that is given the time: the thread waits on it
//!   until its first timer, and the randomized test drives the same queue with a clock of its
//!   own.
//! - **A consumer that panics**, as it begins or while it handles an event, is a daemon
//!   restart without the process ending (runtime.md 12.7): the queue and the consumer's memory
//!   are dropped whole, every sidecar connection is hung up, and a new consumer begins as at
//!   the daemon's start, after a pause that grows while it keeps failing.

use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::*;

/// How many of one connection's frames may wait in the queue before its reader waits
/// (runtime.md 12.1 item 4; two-way: N2 sets it).
pub const SHARE: usize = 64;

/// The longest pause before a consumer that keeps failing to begin, or keeps panicking, is
/// begun again.
const MOST_PAUSE: Duration = Duration::from_secs(30);

/// The shell's timings: N2's to set; the tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct Timings {
    /// An agent's deadline: observe it again ([`OBSERVE_AGAIN`]).
    pub observe_again: Duration,
    /// A pass whose rows could not be read runs again after this ([`PASS_AGAIN`]).
    pub pass_again: Duration,
    /// The first pause before a consumer is begun again; it doubles while it keeps failing.
    pub begin_again: Duration,
    /// How many waiting inputs one pass examines at most ([`MOST_PER_PAGE`]).
    pub page: u32,
}

impl Default for Timings {
    fn default() -> Timings {
        Timings { observe_again: OBSERVE_AGAIN, pass_again: PASS_AGAIN, begin_again: Duration::from_millis(200), page: MOST_PER_PAGE }
    }
}

struct Queued {
    event: Event,
    /// The place it holds in its connection's share, given back when it is taken.
    _share: Option<OwnedSemaphorePermit>,
}

/// The one "rows changed" mark: none pending, one in the queue, or one due after a pause.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Wake {
    #[default]
    None,
    Queued,
    Delayed(Instant),
}

/// The daemon's one queue, without the thread that waits on it: the events in their order,
/// the one "rows changed" mark (queued or delayed), the timers the consumer asked for, and
/// each connection's share. Time is given to it ([`Queue::take`], [`Queue::after`]): the
/// daemon's thread gives the clock's, and the tests drive the same queue with a clock of
/// their own.
#[derive(Default)]
pub struct Queue {
    events: VecDeque<Queued>,
    /// The one "rows changed" pending, if any.
    wake: Wake,
    /// The walk's continuation is in the queue (at most one).
    walking: bool,
    /// Each connection's share of the queue.
    shares: HashMap<Conn, Arc<Semaphore>>,
    deadlines: HashMap<AgentId, Instant>,
    remind_at: Option<Instant>,
    /// The pause before the next pass asked to run again: [`Timings::pass_again`], doubling
    /// while passes keep failing, back to it after a pass that does not.
    again: Option<Duration>,
    stop: bool,
}

impl Queue {
    /// "Rows changed" in the queue, unless one is pending already (queued or delayed).
    fn wake(&mut self) {
        if self.wake == Wake::None {
            self.wake = Wake::Queued;
            self.events.push_back(Queued { event: Event::Changed, _share: None });
        }
    }

    fn push(&mut self, event: Event, share: Option<OwnedSemaphorePermit>) {
        if let Event::Disconnected { conn } = &event {
            self.shares.remove(conn);
        }
        self.events.push_back(Queued { event, _share: share });
    }

    /// An event as it arrives: "rows changed" is the store's notice ([`Queue::changed`]);
    /// the others go in in the order they come.
    pub fn put(&mut self, event: Event) {
        match event {
            Event::Changed => self.changed(),
            e => self.push(e, None),
        }
    }

    /// The store's change notice: "rows changed", which names no agent; at most one waits.
    pub fn changed(&mut self) {
        self.wake();
    }

    /// The next event at `now`, in the queue's order, the timers due by then going in first.
    pub fn take(&mut self, now: Instant) -> Option<Event> {
        let mut due: Vec<(Instant, AgentId)> = self.deadlines.iter().filter(|(_, at)| **at <= now).map(|(a, at)| (*at, a.clone())).collect();
        due.sort();
        for (_, agent) in due {
            self.deadlines.remove(&agent);
            self.events.push_back(Queued { event: Event::Deadline { agent }, _share: None });
        }
        if let Wake::Delayed(at) = self.wake
            && at <= now
        {
            self.wake = Wake::Queued;
            self.events.push_back(Queued { event: Event::Changed, _share: None });
        }
        if self.remind_at.is_some_and(|at| at <= now) {
            self.remind_at = None;
            self.wake();
        }
        let q = self.events.pop_front()?;
        if q.event == Event::Changed {
            // Cleared before the pass reads: a commit during it queues the next one.
            self.wake = Wake::None;
        }
        if q.event == Event::WalkOn {
            self.walking = false;
        }
        Some(q.event)
    }

    /// When the first timer is due, if one is set.
    pub fn due(&self) -> Option<Instant> {
        let delayed = match self.wake {
            Wake::Delayed(at) => Some(at),
            _ => None,
        };
        self.deadlines.values().chain(delayed.iter()).chain(self.remind_at.iter()).min().copied()
    }

    /// Whether an event waits in the queue (timers not due aside).
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Whether an event of connection `conn` waits in the queue.
    pub fn holds(&self, conn: Conn) -> bool {
        self.events.iter().any(|q| conn_of(&q.event) == Some(conn) || q.event == Event::Disconnected { conn })
    }

    /// Whether the consumer's deadline for `agent` is set, or due and in the queue.
    pub fn has_deadline(&self, agent: &AgentId) -> bool {
        self.deadlines.contains_key(agent) || self.events.iter().any(|q| matches!(&q.event, Event::Deadline { agent: a } if a == agent))
    }

    /// What a handling asked of the shell at `now`; `pass` says the handling was a pass.
    pub fn after(&mut self, h: &Handled, t: &Timings, pass: bool, now: Instant) {
        for agent in &h.deadlines {
            self.deadlines.insert(agent.clone(), now + t.observe_again);
        }
        if h.walk_on && !self.walking {
            // The walk goes on: not a change of rows, which the store's notice alone says.
            self.walking = true;
            self.events.push_back(Queued { event: Event::WalkOn, _share: None });
        }
        if h.pass_again {
            if self.wake == Wake::None {
                // Under the same mark: no commit queues another meanwhile. A wake already
                // pending runs the pass again itself.
                let pause = self.again.unwrap_or(t.pass_again);
                self.wake = Wake::Delayed(now + pause);
                self.again = Some((pause * 2).min(MOST_PAUSE));
            }
        } else if pass {
            self.again = None;
        }
        if let Some(at) = h.remind_at {
            self.remind_at = Some(now + at.duration_since(SystemTime::now()).unwrap_or_default());
        }
    }

    /// A consumer that panicked, or a daemon that ended: the queue and its timers go whole.
    pub fn drop_all(&mut self) {
        self.events.clear();
        self.wake = Wake::None;
        self.deadlines.clear();
        self.remind_at = None;
        self.again = None;
    }
}

struct Shared {
    state: Mutex<Queue>,
    ready: Condvar,
    passes: AtomicU64,
    begun: AtomicU64,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn push(&self, event: Event, share: Option<OwnedSemaphorePermit>) {
        self.lock().push(event, share);
        self.ready.notify_one();
    }

    fn share(&self, conn: Conn) -> Arc<Semaphore> {
        Arc::clone(self.lock().shares.entry(conn).or_insert_with(|| Arc::new(Semaphore::new(SHARE))))
    }

    /// The next event, in the queue's order, the due timers' first; `None` once stopping.
    fn next(&self) -> Option<Event> {
        let mut s = self.lock();
        loop {
            if s.stop {
                return None;
            }
            let now = Instant::now();
            if let Some(e) = s.take(now) {
                return Some(e);
            }
            s = match s.due() {
                Some(at) => self.ready.wait_timeout(s, at.saturating_duration_since(now)).unwrap_or_else(PoisonError::into_inner).0,
                None => self.ready.wait(s).unwrap_or_else(PoisonError::into_inner),
            };
        }
    }

    /// What a handling asked of the shell; `pass` says the handling was a pass.
    fn after(&self, h: Handled, t: &Timings, pass: bool) {
        self.lock().after(&h, t, pass, Instant::now());
        self.ready.notify_one();
    }

    /// A consumer that panicked: its queue goes whole.
    fn drop_all(&self) {
        self.lock().drop_all();
    }
}

/// The daemon's one queue and its one consumer.
pub struct Daemon {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Daemon {
    /// Starts the consumer's thread: it begins as at the daemon's start (it reads the rows,
    /// observes, runs a pass) and then takes events.
    pub fn start<B>(agents: Agents<'static, B>) -> Daemon
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore + 'static,
        Agents<'static, B>: Send,
    {
        Daemon::start_with(agents, Timings::default())
    }

    pub fn start_with<B>(agents: Agents<'static, B>, timings: Timings) -> Daemon
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore + 'static,
        Agents<'static, B>: Send,
    {
        let shared = Arc::new(Shared { state: Mutex::new(Queue::default()), ready: Condvar::new(), passes: AtomicU64::new(0), begun: AtomicU64::new(0) });
        let inner = Arc::clone(&shared);
        let thread = std::thread::Builder::new().name("agents-consumer".into()).spawn(move || run(&inner, agents, timings)).expect("the consumer's thread starts");
        Daemon { shared, thread: Some(thread) }
    }

    /// A frame a connection's reader authenticated (`Connected`, `Notice`): it waits while
    /// that connection has [`SHARE`] events in the queue. Other events go in at once.
    pub async fn tell(&self, event: Event) {
        match conn_of(&event) {
            Some(conn) => {
                let share = self.shared.share(conn).acquire_owned().await.ok();
                self.shared.push(event, share);
            }
            None => self.put(event),
        }
    }

    /// As [`Daemon::tell`], without waiting: the event back when its connection's share is
    /// full.
    pub fn try_tell(&self, event: Event) -> Result<(), Box<Event>> {
        match conn_of(&event) {
            Some(conn) => match self.shared.share(conn).try_acquire_owned() {
                Ok(share) => {
                    self.shared.push(event, Some(share));
                    Ok(())
                }
                Err(_) => Err(Box::new(event)),
            },
            None => {
                self.put(event);
                Ok(())
            }
        }
    }

    /// A connection's end, a child's exit or a sweep's completion: in the queue at once.
    pub fn put(&self, event: Event) {
        if event == Event::Changed {
            return self.changed();
        }
        self.shared.push(event, None);
    }

    /// The store's change notice: "rows changed", which names no agent; at most one waits.
    pub fn changed(&self) {
        self.shared.lock().changed();
        self.shared.ready.notify_one();
    }

    /// How many passes the consumers ran: for tests and the machine page.
    pub fn passes(&self) -> u64 {
        self.shared.passes.load(Ordering::SeqCst)
    }

    /// How many times a consumer began: once, plus once after each panic.
    pub fn begun(&self) -> u64 {
        self.shared.begun.load(Ordering::SeqCst)
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.ready.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn conn_of(e: &Event) -> Option<Conn> {
    match e {
        Event::Connected { conn, .. } | Event::Frame { conn, .. } => Some(*conn),
        _ => None,
    }
}

/// The consumer's thread: begin, then take one event at a time and handle it; a panic, as it
/// begins or as it handles, is caught here and the consumer begun again the one way.
fn run<B>(shared: &Shared, agents: Agents<'static, B>, t: Timings)
where
    B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore + 'static,
{
    let mut consumer: Option<Consumer> = None;
    let mut pause = t.begin_again;
    loop {
        if consumer.is_none() {
            if shared.lock().stop {
                return;
            }
            match catch_unwind(AssertUnwindSafe(|| Consumer::begin_paged(&agents, t.page))) {
                Ok(Ok((c, h))) => {
                    consumer = Some(c);
                    shared.begun.fetch_add(1, Ordering::SeqCst);
                    shared.passes.fetch_add(1, Ordering::SeqCst);
                    shared.after(h, &t, true);
                }
                Ok(Err(e)) => {
                    tracing::warn!(error = %e, "the agents' consumer could not begin; it tries again");
                    rest(shared, &mut pause);
                    continue;
                }
                Err(_) => {
                    tracing::error!("the agents' consumer panicked as it began; its queue is dropped and it begins again");
                    restart(shared, &agents, &mut pause);
                    continue;
                }
            }
        }
        let Some(event) = shared.next() else { return };
        let pass = matches!(event, Event::Changed | Event::WalkOn);
        let c = consumer.as_mut().expect("a consumer has begun");
        match catch_unwind(AssertUnwindSafe(|| c.handle(&agents, event))) {
            Ok(h) => {
                if pass {
                    shared.passes.fetch_add(1, Ordering::SeqCst);
                }
                pause = t.begin_again;
                shared.after(h, &t, pass);
            }
            Err(_) => {
                tracing::error!("the agents' consumer panicked; its queue and memory are dropped and it begins again");
                // sidecar.md 3.5: a report whose unit panicked is counted like one that failed.
                if catch_unwind(AssertUnwindSafe(|| c.panicked(&agents))).is_err() {
                    tracing::error!("the count of the report the consumer panicked on is not written");
                }
                consumer = None;
                restart(shared, &agents, &mut pause);
            }
        }
    }
}

/// runtime.md 12.7: a daemon restart without the process ending, after a consumer's panic as
/// it began or as it handled an event. The queue and its timers go whole and every
/// connection is hung up, bound or not (each sidecar says `hello` again to the next
/// consumer, which publishes what is owed from the rows); then a pause.
fn restart<B>(shared: &Shared, agents: &Agents<'static, B>, pause: &mut Duration)
where
    B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore + 'static,
{
    shared.drop_all();
    agents.runtime.hang_up_all();
    rest(shared, pause);
}

/// A pause before the consumer is begun again, longer each time while it keeps failing; it
/// ends early when the daemon stops.
fn rest(shared: &Shared, pause: &mut Duration) {
    let s = shared.lock();
    if !s.stop {
        drop(shared.ready.wait_timeout(s, *pause).unwrap_or_else(PoisonError::into_inner));
    }
    *pause = (*pause * 2).min(MOST_PAUSE);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_failed_pass_and_a_commit_during_it_leave_one_rows_changed() {
        let shared=Shared{state:Mutex::default(), ready:Condvar::new(),passes:AtomicU64::new(0),begun:AtomicU64::new(0)};
        let daemon=Daemon{shared:Arc::new(shared), thread:None};
        daemon.changed(); assert_eq!(daemon.shared.next(),Some(Event::Changed));
        daemon.changed();
        let t=Timings{pass_again:Duration::ZERO,..Timings::default()};
        daemon.shared.after(Handled{pass_again:true,..Handled::default()},&t,true);
        assert_eq!(daemon.shared.next(),Some(Event::Changed));
        assert_eq!(daemon.shared.lock().events.len(),0,"another rows-changed is already queued");
    }

    #[test]
    fn a_pass_that_keeps_failing_runs_again_after_a_pause_that_doubles_until_one_does_not() {
        let shared = Shared { state: Mutex::default(), ready: Condvar::new(), passes: AtomicU64::new(0), begun: AtomicU64::new(0) };
        let t = Timings { pass_again: Duration::from_secs(1), ..Timings::default() };
        let failed = || Handled { pass_again: true, ..Handled::default() };
        let delay = |shared: &Shared| match std::mem::take(&mut shared.lock().wake) {
            Wake::Delayed(at) => at.saturating_duration_since(Instant::now()),
            w => panic!("no pass after a pause: {w:?}"),
        };
        shared.after(failed(), &t, true);
        assert!(delay(&shared) <= Duration::from_secs(1));
        shared.after(failed(), &t, true);
        assert!(delay(&shared) > Duration::from_millis(1500));
        shared.after(Handled::default(), &t, true);
        shared.after(failed(), &t, true);
        assert!(delay(&shared) <= Duration::from_secs(1));
    }

    #[test]
    fn a_walk_goes_on_by_its_own_continuation_which_is_no_change_of_rows() {
        let shared = Shared { state: Mutex::default(), ready: Condvar::new(), passes: AtomicU64::new(0), begun: AtomicU64::new(0) };
        let t = Timings::default();
        let walking = || Handled { walk_on: true, ..Handled::default() };
        shared.after(walking(), &t, true);
        shared.after(walking(), &t, true);
        assert_eq!(shared.next(), Some(Event::WalkOn));
        assert_eq!(shared.lock().events.len(), 0, "one continuation at most");
        assert_eq!(shared.lock().wake, Wake::None, "no rows-changed pending");
        // A commit meanwhile is a change of its own.
        shared.after(walking(), &t, true);
        shared.lock().changed();
        assert_eq!(shared.next(), Some(Event::WalkOn));
        assert_eq!(shared.next(), Some(Event::Changed));
    }
}
