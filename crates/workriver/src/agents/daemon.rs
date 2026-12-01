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
//!   pass queues the next one.
//! - **Timers put events in the queue**: an agent's deadline, a pass again after a pause, the
//!   next idle reminder.
//! - **A consumer that panics** is a daemon restart without the process ending (runtime.md
//!   12.7): the queue and the consumer's memory are dropped whole, every sidecar connection is
//!   hung up, and a new consumer begins as at the daemon's start, after a pause that grows
//!   while it keeps failing.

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

#[derive(Default)]
struct State {
    events: VecDeque<Queued>,
    /// A "rows changed" waits, or is due after a pause.
    changed: bool,
    /// Each connection's share of the queue.
    shares: HashMap<Conn, Arc<Semaphore>>,
    deadlines: HashMap<AgentId, Instant>,
    pass_at: Option<Instant>,
    remind_at: Option<Instant>,
    stop: bool,
}

struct Shared {
    state: Mutex<State>,
    ready: Condvar,
    passes: AtomicU64,
    begun: AtomicU64,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn push(&self, event: Event, share: Option<OwnedSemaphorePermit>) {
        let mut s = self.lock();
        if let Event::Disconnected { conn } = &event {
            s.shares.remove(conn);
        }
        s.events.push_back(Queued { event, _share: share });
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
            let due: Vec<AgentId> = s.deadlines.iter().filter(|(_, at)| **at <= now).map(|(a, _)| a.clone()).collect();
            for agent in due {
                s.deadlines.remove(&agent);
                s.events.push_back(Queued { event: Event::Deadline { agent }, _share: None });
            }
            if s.pass_at.is_some_and(|at| at <= now) {
                s.pass_at = None;
                s.events.push_back(Queued { event: Event::Changed, _share: None });
            }
            if s.remind_at.is_some_and(|at| at <= now) {
                s.remind_at = None;
                if !s.changed {
                    s.changed = true;
                    s.events.push_back(Queued { event: Event::Changed, _share: None });
                }
            }
            if let Some(q) = s.events.pop_front() {
                if q.event == Event::Changed {
                    // Cleared before the pass reads: a commit during it queues the next one.
                    s.changed = false;
                }
                return Some(q.event);
            }
            let first = s.deadlines.values().chain(s.pass_at.iter()).chain(s.remind_at.iter()).min().copied();
            s = match first {
                Some(at) => self.ready.wait_timeout(s, at.saturating_duration_since(now)).unwrap_or_else(PoisonError::into_inner).0,
                None => self.ready.wait(s).unwrap_or_else(PoisonError::into_inner),
            };
        }
    }

    /// What a handling asked of the shell.
    fn after(&self, h: Handled, t: &Timings) {
        let mut s = self.lock();
        let now = Instant::now();
        for agent in h.deadlines {
            s.deadlines.insert(agent, now + t.observe_again);
        }
        if h.walk_on && !s.changed {
            s.changed = true;
            s.events.push_back(Queued { event: Event::Changed, _share: None });
        }
        if h.pass_again {
            // Under the same mark: no commit queues another meanwhile.
            s.changed = true;
            s.pass_at = Some(now + t.pass_again);
        }
        if let Some(at) = h.remind_at {
            s.remind_at = Some(now + at.duration_since(SystemTime::now()).unwrap_or_default());
        }
        self.ready.notify_one();
    }

    /// A consumer that panicked: its queue goes whole.
    fn drop_all(&self) {
        let mut s = self.lock();
        s.events.clear();
        s.changed = false;
        s.deadlines.clear();
        s.pass_at = None;
        s.remind_at = None;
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
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + 'static,
        Agents<'static, B>: Send,
    {
        Daemon::start_with(agents, Timings::default())
    }

    pub fn start_with<B>(agents: Agents<'static, B>, timings: Timings) -> Daemon
    where
        B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + 'static,
        Agents<'static, B>: Send,
    {
        let shared = Arc::new(Shared { state: Mutex::new(State::default()), ready: Condvar::new(), passes: AtomicU64::new(0), begun: AtomicU64::new(0) });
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
    pub fn try_tell(&self, event: Event) -> Result<(), Event> {
        match conn_of(&event) {
            Some(conn) => match self.shared.share(conn).try_acquire_owned() {
                Ok(share) => {
                    self.shared.push(event, Some(share));
                    Ok(())
                }
                Err(_) => Err(event),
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
        let mut s = self.shared.lock();
        if !s.changed {
            s.changed = true;
            s.events.push_back(Queued { event: Event::Changed, _share: None });
            self.shared.ready.notify_one();
        }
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
        Event::Connected { conn, .. } | Event::Notice { conn, .. } => Some(*conn),
        _ => None,
    }
}

/// The consumer's thread: begin, then take one event at a time and handle it; a panic is
/// caught here and the consumer begun again.
fn run<B>(shared: &Shared, agents: Agents<'static, B>, t: Timings)
where
    B: AgentsStore + AccessStore + WorkStore + ProjectsStore + ChatStore + 'static,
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
                    shared.after(h, &t);
                }
                Ok(Err(e)) => {
                    tracing::warn!(error = %e, "the agents' consumer could not begin; it tries again");
                    rest(shared, &mut pause);
                    continue;
                }
                Err(_) => {
                    tracing::error!("the agents' consumer panicked as it began; it tries again");
                    rest(shared, &mut pause);
                    continue;
                }
            }
        }
        let Some(event) = shared.next() else { return };
        let pass = event == Event::Changed;
        let c = consumer.as_mut().expect("a consumer has begun");
        match catch_unwind(AssertUnwindSafe(|| c.handle(&agents, event))) {
            Ok(h) => {
                if pass {
                    shared.passes.fetch_add(1, Ordering::SeqCst);
                }
                pause = t.begin_again;
                shared.after(h, &t);
            }
            Err(_) => {
                // runtime.md 12.7: a daemon restart without the process ending.
                tracing::error!("the agents' consumer panicked; its queue and memory are dropped and it begins again");
                consumer = None;
                shared.drop_all();
                agents.runtime.hang_up_all();
                rest(shared, &mut pause);
            }
        }
    }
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
        daemon.shared.after(Handled{pass_again:true,..Handled::default()},&t);
        assert_eq!(daemon.shared.next(),Some(Event::Changed));
        assert_eq!(daemon.shared.lock().events.len(),0,"another rows-changed is already queued");
    }
}
