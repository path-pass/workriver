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
//! - **Timers put events in the queue**: an agent's deadline (`Look`), a generation's launch
//!   timer (`LaunchDue`, sidecar.md 2.7), a pass again after a pause, the next idle reminder.
//! - **The queue's handle is made before the runtime and the thread** ([`Handle`]): the runtime
//!   sends into it (a child's exit, a sweep's end, a look it owes) and the thread calls the
//!   runtime, so `node` makes the handle, gives it to the runtime and to the entry, then starts
//!   the thread on it ([`Daemon::start_on`]).
//! - **The queue is [`Queue`]**, a plain value that is given the time: the thread waits on it
//!   until its first timer, and the randomized test drives the same queue with a clock of its
//!   own.
//! - **A consumer that panics**, as it begins or while it handles an event, is a daemon
//!   restart without the process ending (runtime.md 12.7): the queue and the consumer's memory
//!   are dropped whole, every sidecar connection is hung up, and a new consumer begins as at
//!   the daemon's start, after a pause that grows while it keeps failing. The pause is waited
//!   out whatever comes into the queue meanwhile, and follows the one retry rule
//!   ([`Backoff`]), judged at the panic: it starts again from the first only when the
//!   consumer that panicked had lived longer than the longest pause.
//! - **What fails again and again is noted here alone** ([`failing`]), a panic and a handling's
//!   failure alike, by the event they are of. It moves nothing of the above.

use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use tokio::sync::{OwnedSemaphorePermit, Semaphore, TryAcquireError};
use workriver_sidecar::backoff::Backoff;

use super::failing::Same;
use super::*;

/// How many of one connection's frames may wait in the queue before its reader waits
/// (runtime.md 12.1 item 4; two-way: N2 sets it).
pub const SHARE: usize = 64;

/// The longest pause before a consumer that keeps failing to begin, or keeps panicking, is
/// begun again.
pub const MOST_PAUSE: Duration = Duration::from_secs(30);

/// The shell's timings: N2's to set; the tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct Timings {
    /// An agent's deadline: observe it again ([`OBSERVE_AGAIN`]).
    pub observe_again: Duration,
    /// A pass whose rows could not be read runs again after this ([`PASS_AGAIN`]).
    pub pass_again: Duration,
    /// The first pause before a consumer is begun again; it doubles while it keeps failing.
    pub begin_again: Duration,
    /// The longest that pause grows to ([`MOST_PAUSE`]).
    pub begin_most: Duration,
}

impl Default for Timings {
    fn default() -> Timings {
        Timings { observe_again: OBSERVE_AGAIN, pass_again: PASS_AGAIN, begin_again: Duration::from_millis(200), begin_most: MOST_PAUSE }
    }
}

pub(crate) struct Queued {
    confirmed: Option<tokio::sync::oneshot::Sender<bool>>,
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
    /// Each connection's share of the queue.
    shares: HashMap<Conn, Arc<Semaphore>>,
    deadlines: HashMap<AgentId, Instant>,
    /// The looks the runtime owes after a `NotKnown` (sidecar.md 2.6), by agent, the earliest
    /// kept. The runtime's: a consumer's restart does not drop them.
    looks: HashMap<AgentId, Instant>,
    /// The launch timers asked for, one per generation.
    launches: HashMap<(AgentId, u32), Instant>,
    remind_at: Option<Instant>,
    /// The pause before the next pass asked to run again: [`Timings::pass_again`], doubling
    /// while passes keep failing, back to it after a pass that does not.
    again: Option<Duration>,
    #[cfg(feature = "stand-in")]
    report_pass: Option<std::sync::mpsc::Sender<Vec<String>>>,
    stop: bool,
    machine_panicked: bool,
}

impl Queue {
    /// "Rows changed" in the queue, unless one is pending already (queued or delayed).
    fn wake(&mut self) {
        if self.wake == Wake::None {
            self.wake = Wake::Queued;
            self.events.push_back(Queued { confirmed: None, event: Event::Changed, _share: None });
        }
    }

    fn push(&mut self, event: Event, share: Option<OwnedSemaphorePermit>) {
        if let Event::Disconnected { conn } | Event::LinkLost { conn } = &event {
            self.shares.remove(conn);
        }
        self.events.push_back(Queued { confirmed: None, event, _share: share });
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
        self.take_queued(now).map(|q| q.event)
    }

    fn take_queued(&mut self, now: Instant) -> Option<Queued> {
        let mut due: Vec<(Instant, AgentId)> = self.deadlines.iter().filter(|(_, at)| **at <= now).map(|(a, at)| (*at, a.clone())).collect();
        due.sort();
        for (_, agent) in due {
            self.deadlines.remove(&agent);
            self.events.push_back(Queued { confirmed: None, event: Event::Look { agent }, _share: None });
        }
        let mut due: Vec<(Instant, AgentId)> = self.looks.iter().filter(|(_, at)| **at <= now).map(|(a, at)| (*at, a.clone())).collect();
        due.sort();
        for (_, agent) in due {
            self.looks.remove(&agent);
            self.events.push_back(Queued { confirmed: None, event: Event::Look { agent }, _share: None });
        }
        let mut due: Vec<(Instant, (AgentId, u32))> = self.launches.iter().filter(|(_, at)| **at <= now).map(|(k, at)| (*at, k.clone())).collect();
        due.sort();
        for (_, (agent, generation)) in due {
            self.launches.remove(&(agent.clone(), generation));
            self.events.push_back(Queued { confirmed: None, event: Event::LaunchDue { agent, generation }, _share: None });
        }
        if let Wake::Delayed(at) = self.wake
            && at <= now
        {
            self.wake = Wake::Queued;
            self.events.push_back(Queued { confirmed: None, event: Event::Changed, _share: None });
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
        Some(q)
    }

    /// When the first timer is due, if one is set.
    pub fn due(&self) -> Option<Instant> {
        let delayed = match self.wake {
            Wake::Delayed(at) => Some(at),
            _ => None,
        };
        self.deadlines.values().chain(self.looks.values()).chain(self.launches.values()).chain(delayed.iter()).chain(self.remind_at.iter()).min().copied()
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
        self.deadlines.contains_key(agent) || self.looks.contains_key(agent) || self.events.iter().any(|q| matches!(&q.event, Event::Look { agent: a } if a == agent))
    }

    /// What a handling asked of the shell at `now`; `pass` says the handling was a pass.
    pub fn after(&mut self, h: &Handled, t: &Timings, pass: bool, now: Instant) {
        #[cfg(feature = "stand-in")]
        if let Some(report) = self.report_pass.take() {
            let _ = report.send(h.failures.clone());
        }
        for report in &h.reports { self.put(report.clone()); }
        for agent in &h.deadlines {
            self.deadlines.insert(agent.clone(), now + t.observe_again);
        }
        for (agent, generation, left) in &h.launches {
            // The time kept with the launch (sidecar.md 2.7): the timer only brings the
            // consumer to it.
            let at = self.launches.entry((agent.clone(), *generation)).or_insert(now + *left);
            *at = (*at).min(now + *left);
        }
        for key in &h.launches_again {
            self.launches.insert(key.clone(), now + t.observe_again);
        }
        for (agent, wait) in &h.looks {
            let e = self.looks.entry(agent.clone()).or_insert(now + *wait);
            *e = (*e).min(now + *wait);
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
        self.machine_panicked = false;
        self.events.clear();
        self.wake = Wake::None;
        self.deadlines.clear();
        self.launches.clear();
        self.remind_at = None;
        self.again = None;
    }
}

struct Shared {
    state: Mutex<Queue>,
    ready: Condvar,
    passes: AtomicU64,
    begun: AtomicU64,
    /// Every pause rested before a consumer was begun again, in order.
    pauses: Mutex<Vec<Duration>>,
    /// Told the kind of each notice a handling raised ([`Handled::agents`], [`failing`]).
    notice: Mutex<Option<Box<dyn Fn(&'static str) + Send + Sync>>>,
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

    /// The next event, or none when stopping or restarting after a machine panic.
    #[cfg(any(test, feature = "stand-in"))]
    fn next(&self) -> Option<Event> {
        self.next_with(|q, _| q.event)
    }

    fn next_with<T>(&self, take: impl FnOnce(Queued, bool) -> T) -> Option<T> {
        let mut s = self.lock();
        loop {
            if s.stop || s.machine_panicked {
                return None;
            }
            let now = Instant::now();
            if let Some(e) = s.take_queued(now) {
                return Some(take(e, s.is_empty()));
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
        if h.agents {
            self.notice("agents");
        }
    }

    fn notice(&self, kind: &'static str) {
        if let Some(f) = &*self.notice.lock().unwrap_or_else(PoisonError::into_inner) {
            f(kind);
        }
    }

    /// A consumer that panicked: its queue goes whole.
    fn drop_all(&self) {
        self.lock().drop_all();
    }
}

/// The daemon's one queue, without its consumer: what the runtime and the entry put events
/// in through. Made before the runtime and the consumer's thread (sidecar.md 12.1).
#[derive(Clone)]
pub struct Handle {
    shared: Arc<Shared>,
}

impl Default for Handle {
    fn default() -> Handle {
        Handle::new()
    }
}

impl Handle {
    pub fn new() -> Handle {
        Handle { shared: Arc::new(Shared { state: Mutex::new(Queue::default()), ready: Condvar::new(), passes: AtomicU64::new(0), begun: AtomicU64::new(0), pauses: Mutex::default(), notice: Mutex::new(None) }) }
    }

    /// Calls `f` with the kind of each notice a handling raises (a look moved an agent's line, or
    /// something keeps failing or no longer does): `node` connects the change stream once.
    pub fn on_notice(&self, f: Box<dyn Fn(&'static str) + Send + Sync>) {
        *self.shared.notice.lock().unwrap_or_else(PoisonError::into_inner) = Some(f);
    }

    pub(crate) fn notice(&self, kind: &'static str) {
        self.shared.notice(kind);
    }

    /// Called by the consumer between writes of one pass. Resume when
    /// the daemon asks it to stop, and report what failed in that pass.
    #[cfg(feature = "stand-in")]
    pub fn hold_until_stop(&self, report: std::sync::mpsc::Sender<Vec<String>>) {
        let mut q = self.shared.ready.wait_while(self.shared.lock(), |q| !q.stop).unwrap();
        q.report_pass = Some(report);
    }

    /// Return after the consumer handled this head and published its notices.
    #[cfg(feature = "stand-in")]
    pub async fn head_handled(&self, conn: Conn, head: u64) -> bool {
        self.settling(Event::Frame { conn, frame: workriver_sidecar::protocol::ToDaemon::Head { head, background: None } }).await == Ok(true)
    }

    /// The runtime owes a look at `agent` after `after` (sidecar.md 2.6): a timer of the
    /// queue's, so no thread of the runtime's is needed for it; an earlier one already asked
    /// for stays.
    pub fn look_after(&self, agent: &AgentId, after: Duration) {
        let at = Instant::now() + after;
        let mut q = self.shared.lock();
        let e = q.looks.entry(agent.clone()).or_insert(at);
        *e = (*e).min(at);
        drop(q);
        self.shared.ready.notify_one();
    }

    /// Whether a look at `agent` is arranged: due later, or in the queue.
    pub fn look_pending(&self, agent: &AgentId) -> bool {
        self.shared.lock().has_deadline(agent)
    }

    /// Whether a launch timer of `agent`'s `generation` is armed: due later, or in the queue.
    pub fn launch_pending(&self, agent: &AgentId, generation: u32) -> bool {
        let q = self.shared.lock();
        q.launches.contains_key(&(agent.clone(), generation)) || q.events.iter().any(|e| matches!(&e.event, Event::LaunchDue { agent: a, generation: g } if a == agent && *g == generation))
    }

    /// Move an existing timer and its machine clock together. Never supply a missing timer.
    #[cfg(feature = "stand-in")]
    pub fn advance_launch(&self, agent: &AgentId, generation: u32, advance: impl FnOnce() -> Duration) -> Option<()> {
        let mut q = self.shared.lock();
        let at = q.launches.get_mut(&(agent.clone(), generation))?;
        *at -= advance();
        drop(q);
        self.shared.ready.notify_one();
        Some(())
    }

    /// The batch's hellos in one snapshot, before the consumer takes them.
    #[cfg(feature = "stand-in")]
    pub fn waiting_hellos(&self, batch: &[AgentId], generation: u32) -> Vec<(AgentId, Conn)> {
        let q = self.shared.lock();
        q.events.iter().filter_map(|item| {
            let Event::Connected { agent, generation: g, conn, .. } = &item.event else { return None };
            if *g != generation || !batch.contains(agent) || q.events.iter().any(|e| e.event == Event::Disconnected { conn: *conn }) {
                return None;
            }
            Some((agent.clone(), *conn))
        }).collect()
    }

    /// Slots occupied by this connection's queued events, excluding its end.
    #[cfg(feature = "stand-in")]
    pub fn queued_share(&self, conn: Conn) -> usize {
        self.shared.lock().events.iter().filter(|e| e._share.is_some() && conn_of(&e.event) == Some(conn)).count()
    }

    /// How many times "connection `conn` ended" waits in the queue now (one at most, when the
    /// connection ended and the consumer has not taken it yet).
    pub fn ends_waiting(&self, conn: Conn) -> usize {
        self.shared.lock().events.iter().filter(|q| q.event == Event::Disconnected { conn }).count()
    }

    /// Whether the `Swept` of `action` waits in the queue (a runtime's test, with no
    /// consumer to take it).
    pub fn swept_waiting(&self, action: &ActionId) -> bool {
        self.shared.lock().events.iter().any(|q| matches!(&q.event, Event::Swept(s) if &s.action == action))
    }

    /// Only this handling can answer this HTTP call. A restart drops
    /// the sender, so an uncommitted result will be reported again.
    /// Enqueue under the binding check. Never hold the binding while waiting.
    pub(crate) fn settling(&self, event: Event) -> tokio::sync::oneshot::Receiver<bool> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.shared.lock().events.push_back(Queued { event, confirmed: Some(tx), _share: None });
        self.shared.ready.notify_one();
        rx
    }

    /// Choose the link under the queue lock. A snapshot already taken can
    /// only go to that link. Drop those still queued before opening another.
    pub(crate) fn next_machine<T>(&self, take: impl FnOnce(Event, bool) -> T) -> T {
        self.shared.next_with(|q, empty| take(q.event, empty)).expect("the machine queue runs for the life of the process")
    }

    pub(crate) fn machine_empty(&self) -> bool { self.shared.lock().is_empty() }

    pub(crate) fn observed(&self, event: Event, current: impl FnOnce() -> bool) {
        let mut q = self.shared.lock();
        if current() {
            q.put(event);
            self.shared.ready.notify_one();
        }
    }

    pub(crate) fn open_link(&self, open: impl FnOnce()) {
        let mut q = self.shared.lock();
        q.events.retain(|e| !matches!(e.event, Event::Frame { .. } | Event::Disconnected { .. } | Event::ChildExited { .. }
            | Event::Report { report: super::Report::Observed { .. } | super::Report::Accepted { .. }
                | super::Report::Deadline { .. } | super::Report::KillDeferred { .. }, .. }));
        open();
    }

    /// The process test runs the local runtime in its own process, without a consumer.
    #[cfg(feature = "stand-in")]
    pub fn next_report(&self) -> Event {
        self.shared.next().expect("the test machine does not stop its queue")
    }

    /// Take the next event in queue order without waiting for one to arrive.
    #[cfg(feature = "stand-in")]
    pub fn try_report(&self) -> Option<Event> {
        self.shared.lock().take(Instant::now())
    }

    /// Every `Swept` of `action` that waits in the queue (a runtime's test).
    #[cfg(test)]
    pub fn swept(&self, action: &ActionId) -> Vec<crate::agents::runtime::Swept> {
        self.shared.lock().events.iter().filter_map(|q| match &q.event {
            Event::Swept(s) if &s.action == action => Some(s.clone()),
            _ => None,
        }).collect()
    }

    /// [`Daemon::passes`], for what holds the handle and not the daemon (a runtime of a test).
    pub fn passes(&self) -> u64 {
        self.shared.passes.load(Ordering::SeqCst)
    }

    /// [`Daemon::begun`], likewise.
    pub fn begun(&self) -> u64 {
        self.shared.begun.load(Ordering::SeqCst)
    }

    /// A frame a connection's reader authenticated (`Connected`, `Frame`): it waits while
    /// that connection has [`SHARE`] events in the queue. Other events go in at once.
    pub async fn tell(&self, event: Event) {
        self.enqueue(self.admit(event).await);
    }

    /// A machine link may end while a sidecar waits for its share. Take
    /// the share and enqueue under that link's binding, wait outside it.
    pub(crate) fn admit(&self, event: Event) -> impl Future<Output = Queued> + use<> {
        let share = conn_of(&event).map(|c| self.shared.share(c));
        async move {
            let permit = match share {
                Some(s) => Some(s.acquire_owned().await.expect("a connection's share is never closed")),
                None => None,
            };
            Queued { confirmed: None, event, _share: permit }
        }
    }

    pub(crate) fn enqueue(&self, q: Queued) {
        if q.event == Event::Changed { self.changed() }
        else { self.shared.push(q.event, q._share) }
    }

    /// As [`Handle::tell`], without waiting: the event back when its connection's share is
    /// full.
    pub fn try_tell(&self, event: Event) -> Result<(), Box<Event>> {
        match conn_of(&event) {
            Some(conn) => match self.shared.share(conn).try_acquire_owned() {
                Ok(share) => {
                    self.shared.push(event, Some(share));
                    Ok(())
                }
                Err(TryAcquireError::NoPermits) => Err(Box::new(event)),
                Err(TryAcquireError::Closed) => unreachable!("a connection's share is never closed"),
            },
            None => {
                self.put(event);
                Ok(())
            }
        }
    }

    /// A connection's end, a child's exit, a sweep's completion or a look: in the queue at once.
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
}

/// The daemon's one queue and its one consumer.
pub struct Daemon {
    handle: Handle,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Daemon {
    /// Starts the consumer's thread: it begins as at the daemon's start (it reads the rows,
    /// observes, runs a pass) and then takes events.
    pub fn start<B>(agents: Agents<'static, B>) -> Daemon
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore + 'static,
        Agents<'static, B>: Send,
    {
        Daemon::start_with(agents, Timings::default())
    }

    pub fn start_with<B>(agents: Agents<'static, B>, timings: Timings) -> Daemon
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore + 'static,
        Agents<'static, B>: Send,
    {
        Daemon::start_on(Handle::new(), agents, timings)
    }

    /// Starts the consumer's thread on the queue `handle`, which the runtime was made with.
    pub fn start_on<B>(handle: Handle, agents: Agents<'static, B>, timings: Timings) -> Daemon
    where
        B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore + 'static,
        Agents<'static, B>: Send,
    {
        let shared = Arc::clone(&handle.shared);
        let inner = Arc::clone(&shared);
        let thread = std::thread::Builder::new().name("agents-consumer".into()).spawn(move || run(&inner, agents, timings)).expect("the consumer's thread starts");
        Daemon { handle, shared, thread: Some(thread) }
    }

    /// The queue's handle.
    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    /// Whether the consumer's thread has ended (outside what catches a consumer's panic:
    /// sidecar.md 12.2).
    pub fn ended(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Waits for the consumer's thread to end and says how: `Err` with the panic's text when
    /// it ended outside what catches a consumer's panic (sidecar.md 12.2); `Ok` when it was
    /// stopped.
    pub fn join(&mut self) -> Result<(), String> {
        let Some(t) = self.thread.take() else { return Ok(()) };
        t.join().map_err(|p| {
            let text = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "a panic".into());
            format!("the agents' consumer's thread ended: {text}")
        })
    }

    /// Stops the consumer's thread and waits for it.
    pub fn stop(&mut self) -> Result<(), String> {
        self.shared.lock().stop = true;
        self.shared.ready.notify_all();
        self.join()
    }

    /// [`Handle::tell`].
    pub async fn tell(&self, event: Event) {
        self.handle.tell(event).await
    }

    /// [`Handle::try_tell`].
    pub fn try_tell(&self, event: Event) -> Result<(), Box<Event>> {
        self.handle.try_tell(event)
    }

    /// [`Handle::put`].
    pub fn put(&self, event: Event) {
        self.handle.put(event)
    }

    /// [`Handle::changed`].
    pub fn changed(&self) {
        self.handle.changed()
    }

    /// How many passes the consumers ran: for tests and the machine page.
    pub fn passes(&self) -> u64 {
        self.shared.passes.load(Ordering::SeqCst)
    }

    /// How many times a consumer began: once, plus once after each panic.
    pub fn begun(&self) -> u64 {
        self.shared.begun.load(Ordering::SeqCst)
    }

    /// Every pause chosen before a consumer was begun again, in order.
    pub fn pauses(&self) -> Vec<Duration> {
        self.shared.pauses.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn conn_of(e: &Event) -> Option<Conn> {
    match e {
        Event::Connected { conn, .. } | Event::OtherProtocol { conn, .. } | Event::Frame { conn, .. } => Some(*conn),
        Event::Disconnected { .. }
        | Event::LinkLost { .. } | Event::LinkOpened { .. }
        | Event::ChildExited { .. }
        | Event::Changed
        | Event::Look { .. }
        | Event::LaunchDue { .. }
        | Event::Report { .. }
        | Event::Swept(_)
        | Event::Give { .. } => None,
    }
}

/// The consumer's thread: begin, then take one event at a time and handle it; a panic, as it
/// begins or as it handles, is caught here and the consumer begun again the one way.
fn run<B>(shared: &Arc<Shared>, agents: Agents<'static, B>, t: Timings)
where
    B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore + 'static,
{
    // One ordered stream of machine orders. An observation and the time
    // left at opening travel together. Neither read occupies the consumer.
    let (machine, orders) = std::sync::mpsc::channel();
    let queue = Handle { shared: Arc::clone(shared) };
    let runtime = agents.runtime;
    let worker = std::thread::Builder::new().name("machine-orders".into()).spawn(move || {
        for (target, order) in orders {
            let mut events = Vec::new();
            if catch_unwind(AssertUnwindSafe(|| match runtime.machines() {
                Some(links) => links.order_on(&target, order),
                None => runtime.order(order, &mut events),
            })).is_err() {
                queue.shared.lock().machine_panicked = true;
                queue.shared.ready.notify_one();
                continue;
            }
            for event in events { queue.put(event); }
        }
    }).expect("the machine's thread starts");
    consume(shared, agents, t, machine);
    worker.join().expect("the machine's thread ended");
}

fn consume<B>(shared: &Shared, agents: Agents<'static, B>, t: Timings, machine: std::sync::mpsc::Sender<(MachineId, MachineOrder)>)
where
    B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore + 'static,
{
    let mut consumer: Option<Consumer> = None;
    let mut pause = Backoff::new(t.begin_again, t.begin_most);
    // When the present consumer began.
    let mut began = Instant::now();
    // The one place that notes what failed and what did not, and tells the page when that moves
    // the line of "needs you" (runtime.md 12.7).
    let tried = |what: Same, ok: bool| {
        if agents.failing.tried(what, ok, crate::ids::machine_now()) {
            shared.notice("agents");
        }
    };
    loop {
        if consumer.is_none() {
            if shared.lock().stop {
                return;
            }
            match catch_unwind(AssertUnwindSafe(|| Consumer::begin_on(&agents, Instant::now(), Some(machine.clone())))) {
                Ok(Ok((c, h))) => {
                    consumer = Some(c);
                    began = Instant::now();
                    shared.begun.fetch_add(1, Ordering::SeqCst);
                    shared.passes.fetch_add(1, Ordering::SeqCst);
                    // A beginning ends with a pass.
                    tried(Same::begin(), true);
                    tried(Same::of(&Event::Changed, |_| None), h.failures.is_empty());
                    shared.after(h, &t, true);
                }
                Ok(Err(e)) => {
                    tracing::warn!(error = %e, "the agents' consumer could not begin; it tries again");
                    tried(Same::begin(), false);
                    rest(shared, pause.after(Duration::ZERO));
                    continue;
                }
                Err(_) => {
                    tracing::error!("the agents' consumer panicked as it began; its queue is dropped and it begins again");
                    tried(Same::begin(), false);
                    restart(shared, &agents, pause.after(Duration::ZERO));
                    continue;
                }
            }
        }
        if let Some(Queued { event, confirmed, .. }) = shared.next_with(|q, _| q) {
            let pass = matches!(event, Event::Changed);
            let c = consumer.as_mut().expect("a consumer has begun");
            let what = Same::of(&event, |conn| c.agent_on(conn));
            if let Ok(h) = catch_unwind(AssertUnwindSafe(|| c.handle(&agents, event, Instant::now()))) {
                if pass {
                    shared.passes.fetch_add(1, Ordering::SeqCst);
                }
                let applied = h.failures.is_empty();
                // While paused, a machine's report is put back on purpose.
                if access::older(agents.b).is_none() {
                    tried(what, applied);
                }
                shared.after(h, &t, pass);
                if let Some(tx) = confirmed { let _ = tx.send(applied); }
                continue;
            }
            tracing::error!("the agents' consumer panicked");
            tried(what, false);
        } else if shared.lock().stop {
            return;
        } else {
            tracing::error!("a machine order panicked");
            tried(Same::order(), false);
        }
        consumer = None;
        restart(shared, &agents, pause.after(began.elapsed()));
    }
}

/// runtime.md 12.7: a daemon restart without the process ending, after a consumer's panic as
/// it began or as it handled an event. The queue and its timers go whole and every
/// connection is hung up, bound or not (each sidecar says `hello` again to the next
/// consumer, which gives it every delivery not ended); what runs in the background is known
/// of none of them until then, and the page is told, whatever the handling that panicked had
/// emptied already; then the pause.
fn restart<B>(shared: &Shared, agents: &Agents<'static, B>, pause: Duration)
where
    B: AgentsStore + InputsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + DeliveryStore + 'static,
{
    shared.drop_all();
    agents.runtime.hang_up_all();
    agents.looks.no_background();
    shared.notice("agents");
    rest(shared, pause);
}

/// The pause before the consumer is begun again. It is waited out whatever is put in the
/// queue meanwhile (each put wakes this thread); it ends early only when the daemon stops.
fn rest(shared: &Shared, pause: Duration) {
    shared.pauses.lock().unwrap_or_else(PoisonError::into_inner).push(pause);
    let until = Instant::now() + pause;
    let mut s = shared.lock();
    while !s.stop {
        let now = Instant::now();
        if now >= until {
            break;
        }
        s = shared.ready.wait_timeout(s, until - now).unwrap_or_else(PoisonError::into_inner).0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_failed_pass_and_a_commit_during_it_leave_one_rows_changed() {
        let shared=Shared{state:Mutex::default(), ready:Condvar::new(),passes:AtomicU64::new(0),begun:AtomicU64::new(0),pauses:Mutex::default(),notice:Mutex::new(None)};
        let shared=Arc::new(shared); let daemon=Daemon{handle:Handle{shared:Arc::clone(&shared)}, shared, thread:None};
        daemon.changed(); assert_eq!(daemon.shared.next(),Some(Event::Changed));
        daemon.changed();
        let t=Timings{pass_again:Duration::ZERO,..Timings::default()};
        daemon.shared.after(Handled{pass_again:true,..Handled::default()},&t,true);
        assert_eq!(daemon.shared.next(),Some(Event::Changed));
        assert_eq!(daemon.shared.lock().events.len(),0,"another rows-changed is already queued");
    }

    #[test]
    fn a_pass_that_keeps_failing_runs_again_after_a_pause_that_doubles_until_one_does_not() {
        let shared = Shared { state: Mutex::default(), ready: Condvar::new(), passes: AtomicU64::new(0), begun: AtomicU64::new(0), pauses: Mutex::default(), notice: Mutex::new(None) };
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
    fn a_fresh_look_with_less_time_left_wins_over_a_delayed_launch_report() {
        let mut q = Queue::default();
        let t = Timings::default();
        let agent = AgentId::new();
        let now = Instant::now();
        for secs in [90, 1, 120] {
            q.after(&Handled { launches: vec![(agent.clone(), 1, Duration::from_secs(secs))], ..Handled::default() }, &t, false, now);
        }
        assert_eq!(q.take(now + Duration::from_secs(1)), Some(Event::LaunchDue { agent, generation: 1 }));
    }

    #[test]
    fn a_launch_deadline_asked_again_comes_after_the_pause_even_when_its_timer_was_used() {
        let mut q = Queue::default();
        let t = Timings { observe_again: Duration::from_millis(50), ..Timings::default() };
        let a = AgentId::new();
        let now = Instant::now();
        let left = Duration::from_secs(3600);
        q.after(&Handled { launches: vec![(a.clone(), 1, left)], ..Handled::default() }, &t, false, now);
        assert_eq!(q.take(now + left), Some(Event::LaunchDue { agent: a.clone(), generation: 1 }));
        // Its read failed: asked again, not as a first meeting (which a used timer ignores).
        q.after(&Handled { launches_again: vec![(a.clone(), 1)], ..Handled::default() }, &t, false, now);
        assert_eq!(q.take(now), None, "not before the pause");
        assert_eq!(q.take(now + t.observe_again), Some(Event::LaunchDue { agent: a, generation: 1 }));
    }

    /// A look a handling asked comes at its wait, the earliest of those asked; a look that
    /// moved a line is told by its kind.
    #[test]
    fn a_look_asked_comes_at_its_wait_and_the_notices_are_told_by_kind() {
        let mut q = Queue::default();
        let t = Timings::default();
        let a = AgentId::new();
        let now = Instant::now();
        q.after(&Handled { looks: vec![(a.clone(), Duration::from_secs(45))], ..Handled::default() }, &t, false, now);
        q.after(&Handled { looks: vec![(a.clone(), Duration::from_secs(15))], ..Handled::default() }, &t, false, now);
        assert_eq!(q.take(now + Duration::from_secs(14)), None);
        assert_eq!(q.take(now + Duration::from_secs(15)), Some(Event::Look { agent: a }));
        let shared = Shared { state: Mutex::default(), ready: Condvar::new(), passes: AtomicU64::new(0), begun: AtomicU64::new(0), pauses: Mutex::default(), notice: Mutex::new(None) };
        let told = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&told);
        *shared.notice.lock().unwrap() = Some(Box::new(move |kind| kept.lock().unwrap().push(kind)));
        shared.after(Handled { agents: true, ..Handled::default() }, &t, false);
        shared.after(Handled::default(), &t, false);
        assert_eq!(*told.lock().unwrap(), vec!["agents"]);
    }
}
