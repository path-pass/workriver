//! The daemon's real agent runtime (sidecar.md 14.1.1): sidecars as child processes of this
//! daemon, each over its WebSocket. It starts a sidecar (2.2) and ends the child it holds
//! (12.1), looks at what the machine shows of a generation with no connection (2.6), reads a
//! dead generation's file through the sidecar crate's reader, reads this machine's processes
//! for the list (6.3, `processes.rs`), and holds the connections the entry attaches (3.1,
//! 3.6). It never waits for another process in a call, and it sends no signal but the `kill`
//! of its own child (6.5 is N2.3's), but what a sweep sends (6.4, `sweep.rs`), every one
//! through the sidecar crate's one send.
//!
//! What comes back goes into the daemon's one queue through [`Handle`]: a child's exit, a
//! sweep's end, a look it owes after answering `NotKnown`, and every frame of a connection
//! as the entry authenticated it.
//!
//! Here: the settings, the bounds, the type and `Runtime` for it. A connection from its
//! upgrade to its end, `publish` and the hang-ups are `connection.rs`'s; what is opened,
//! removed and renamed inside an instance directory, `launch.json` and `sidecar.log`,
//! `files.rs`'s; the list's one read of the table, `processes.rs`'s; the agent's lock, its
//! one waiter and the executions in their turn, `hand.rs`'s (rule B); a sweep, `sweep.rs`'s;
//! the record of the executions, `<data>/agents/machine.sqlite`, the store's `machine`.

use std::collections::HashMap;
use crate::access::Secret;
use std::ffi::OsString;
use std::future::Future;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use workriver_sidecar::process;
use workriver_sidecar::process::set::{Kept, Set, Tie};

use axum::extract::ws::WebSocket;
use workriver_sidecar::dir::{self, Policy};
use workriver_sidecar::host::lock;
use workriver_sidecar::launch::{self as wl, HarnessFile};
use workriver_sidecar::protocol::{FromDaemon, ToDaemon};

use super::runtime::{ActionId, ChildId, Conn, Event, Fail, Killed, Launch, Observed, Local, Runtime, Seen, SweepTarget, Unknown};
use super::daemon::Handle;
use crate::ids::AgentId;

mod connection;
mod files;
mod hand;
pub(crate) mod output;
mod processes;
#[cfg(all(test, feature = "stand-in"))]
mod sweep_tests;
mod sweep;

#[cfg(feature = "stand-in")]
pub use connection::WRITE_OUT;
#[cfg(feature = "stand-in")]
pub use sweep::{AFTER_KILL, AFTER_TERM, LOCK_GRACE, clock};
pub use files::{read_tag, tag};
#[cfg(feature = "dev")]
pub(crate) use files::project_places;

use connection::Line;

/// The bounds of 3.1 and 2.6 (two-way), as the runtime is made with them; the tests shorten
/// them.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    /// The first frame after the upgrade must be `hello` within this.
    pub first: Duration,
    /// Ping, every this.
    pub ping: Duration,
    /// Nothing received for this long: the connection is closed.
    pub silence: Duration,
    /// The frames that may wait to be written to one sidecar.
    pub buffer: usize,
    /// One frame, at most.
    pub frame: usize,
    /// The forced end of a close (6.1): a `harness.json` with no process younger than this
    /// is `NotKnown` (2.6).
    pub young: Duration,
    /// A recorded harness that still runs with its sidecar gone is looked at again after
    /// this, doubling up to [`Bounds::look_most`] (2.6).
    pub look_first: Duration,
    pub look_most: Duration,
    /// `T_launch` (2.7): a launch's deadline is this long after its sweep before the spawn is
    /// first asked, kept with the launch.
    pub launch: Duration,
    /// 6.5: the harness a gone sidecar recorded, still running, is sent TERM at the first look
    /// this long after it was first seen so...
    pub harness_term: Duration,
    /// ...and KILL at the first look this long after the TERM.
    pub harness_kill: Duration,
}

impl Default for Bounds {
    fn default() -> Bounds {
        Bounds {
            first: Duration::from_secs(10),
            ping: Duration::from_secs(15),
            silence: crate::agents::looks::SILENCE,
            buffer: 256,
            frame: 64 * 1024 * 1024,
            young: Duration::from_secs(5),
            look_first: Duration::from_millis(250),
            look_most: Duration::from_secs(5),
            launch: Duration::from_secs(120),
            harness_term: Duration::from_secs(1),
            harness_kill: Duration::from_secs(5),
        }
    }
}

/// What the real runtime is made with (sidecar.md 14.1.1).
#[derive(Clone, Debug)]
pub struct Settings {
    /// The data directory: the instance directories are `<data>/agents/<agent id>/`.
    pub data: PathBuf,
    /// The local API's port, for `launch.json` (2.2: not changed while an agent runs).
    pub port: u16,
    /// The login shell's PATH (2.1, [`crate::node::login_path`]).
    pub path: String,
    /// The data directory's tag for the marker (6.2): [`tag`], made once and kept in it.
    pub tag: String,
    /// The command line that starts a sidecar; `--lock-fd <n>` (the lock it is born holding,
    /// 2.2) and the instance directory follow it, the directory last. In the product: this
    /// executable and `host`.
    pub command: Vec<OsString>,
    pub bounds: Bounds,
}

/// How a frame of a connection becomes an event of the queue: the entry's authentication
/// (`Agents::frame`, permissions.md 7.1), with why when it refuses.
pub type Authenticate = Box<dyn Fn(Conn, ToDaemon) -> Result<Event, String> + Send + Sync>;

/// A runtime the entry can hand a sidecar's socket to: the real one, or one of a test that
/// stands on it.
pub trait Attach: Runtime {
    /// Holds `socket` as a new connection until it ends (3.1, 3.6).
    fn attach(&self, socket: WebSocket, authenticate: Authenticate) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
    /// The bounds the entry sets on the upgrade (the frame's size).
    fn bounds(&self) -> Bounds;
}

/// A sidecar child this runtime holds, and whether its exit was seen. The exit is seen
/// before the child is reaped (`WNOWAIT`), so a `kill` under the same lock never signals a
/// pid that was reused.
struct Held {
    pid: i32,
    child: ChildId,
    agent: Secret,
    sidecar: Secret,
    state: Mutex<ChildState>,
}

#[derive(PartialEq, Eq)]
enum ChildState {
    Running,
    Ended,
    Signalled,
    Exited,
}

/// A generation's repeated look: what it saw, and the pause the next one asks for.
struct Pause {
    look: Look,
    next: Duration,
}

/// What a repeated look saw: its pause doubles only while it sees the same.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    /// The recorded harness runs.
    Running,
    /// Something could not be read or identifies nothing.
    Uncertain,
}

/// 6.5's state of one recorded harness whose sidecar is gone: when it was first seen, when it
/// was sent TERM, and whether nothing more is tried. Kept in memory alone: after a restart the
/// grace starts again.
struct Grace {
    first: Instant,
    term: Option<Instant>,
    done: bool,
}

/// What `harness.json` shows to a look that holds the agent's lock (2.6 case 2; 6.5).
#[derive(Debug, PartialEq, Eq)]
enum Says {
    Dead,
    NotKnown(String),
    /// Made before the harness's start, and nothing since (2.4): the sidecar died while it
    /// started it.
    Unrecorded,
    /// The process it names, whole, of this boot and running: 6.5's.
    Runs(process::Identity),
}

/// What `h` shows, read with the generation `launch.json` names (`fence`, B5), the boot now
/// (A3) and whether the process it names runs. A record that does not prove proves nothing:
/// one of a generation other than the fence's is of no start the directory is of (`Dead`); one
/// not whole, or whose boot cannot be read, compares nothing (`NotKnown`); another boot's names
/// a process that is gone.
fn says(h: &HarnessFile, fence: Result<u32, String>, boot: Result<String, String>, running: impl FnOnce(&process::Identity) -> Result<bool, String>) -> Says {
    match fence {
        Ok(f) if f == h.generation => {}
        Ok(_) => return Says::Dead,
        Err(why) => return Says::NotKnown(why),
    }
    if h.before_start() {
        return Says::Unrecorded;
    }
    let Some(id) = h.identity() else {
        return Says::NotKnown(format!("{} names a process it does not identify whole", wl::HARNESS_FILE));
    };
    match boot {
        Ok(b) if b == id.boot => {}
        Ok(_) => return Says::Dead,
        Err(why) => return Says::NotKnown(format!("the boot cannot be read: {why}")),
    }
    match running(&id) {
        Ok(true) => Says::Runs(id),
        Ok(false) => Says::Dead,
        Err(why) => Says::NotKnown(why),
    }
}

/// The real runtime.
pub struct Sidecars {
    s: Settings,
    queue: Handle,
    /// The children it holds, until each one's exit is recorded.
    children: Arc<Mutex<Children>>,
    next_child: AtomicU64,
    conns: Mutex<HashMap<Conn, Line>>,
    next_conn: AtomicU64,
    /// Per generation, the pause of its next repeated look (2.6: 250 ms doubling to 5 s).
    pauses: Mutex<HashMap<(AgentId, u32), Pause>>,
    /// 6.5's, by (agent, generation, pid, start).
    graces: Mutex<HashMap<(AgentId, u32, u32, u64), Grace>>,
    /// What a sweep's worker acts with, the hands and the record among it (rule B).
    exec: Arc<sweep::Exec>,
}

#[cfg(feature = "stand-in")]
pub type OutputTap = Arc<dyn Fn(&str) + Send + Sync>;

/// Where a test holds a spawn (sidecar.md 14.1.2, N1): with the lock held, after
/// `launch.json` is written and before the fork; and in the child, after its fork and before
/// its exec.
#[cfg(feature = "stand-in")]
#[derive(Clone, Default)]
pub struct Gates {
    /// Inspect the launch sync's target and optionally substitute a pipe.
    #[cfg(test)]
    pub launch_sync: Option<Arc<dyn Fn(&std::fs::File) -> Option<std::fs::File> + Send + Sync>>,
    pub command_socket: Option<PathBuf>,
    pub output: Option<OutputTap>,
    pub connected: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Called in the daemon after `launch.json` is written, before the fork.
    pub written: Option<Arc<dyn Fn() + Send + Sync>>,
    /// After fork, make `.0` and wait for `.1`. Cancel if the case loses its lock on `.2`.
    pub forked: Option<(PathBuf, PathBuf, Arc<std::fs::File>)>,
    /// Called by the list's read after its first read of the fences, before the table (G2).
    pub listing: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The table a sweep reads and signals by, in place of the machine's (14.1.2: one that
    /// refuses a send, cannot be listed, or gives another boot).
    pub table: Option<Arc<dyn process::Table + Send + Sync>>,
    /// Called by a sweep's worker at a named point (`lock`: before it takes the agent's turn
    /// and lock; `issued`: after its record is `possibly_issued`, before its first signal;
    /// `termed`: after the first TERM; `ended`: after the last wait, before `done`; `keep`:
    /// the sweep before a spawn, done, before its lock is kept;
    /// `launch_written` and `marked`: a spawn's, after its
    /// `launch.json` and after its record's mark; `swept:done` and `swept:failed`: as its
    /// `Swept` goes), with its action: a test holds or panics it there.
    pub sweep_at: Option<Arc<dyn Fn(&str, &ActionId) + Send + Sync>>,
    /// A sweep's worker cannot be started.
    pub no_thread: bool,
    /// Advance only this launch's boot clock, leaving its record intact.
    pub advance: Option<(AgentId, u32, Duration)>,
}

#[cfg(feature = "stand-in")]
impl Gates {
    pub fn offset(&self, agent: &AgentId, generation: u32) -> Duration {
        self.advance.as_ref().filter(|(a, g, _)| a == agent && *g == generation).map_or(Duration::ZERO, |t| t.2)
    }
}

/// Whether the lock's file names a live sidecar of the generation `launch.json` names (2.6;
/// 6.4): its identity, whole, under this boot, alive and holding a descriptor of the lock's
/// file. Anything less is "held, by nothing identified", with why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holding {
    Sidecar(process::Identity),
    Nothing(String),
}

/// The children held, by agent and generation.
type Children = HashMap<(AgentId, u32), Arc<Held>>;

/// Whether this process keeps its children waitable until it reaps them: a child the system
/// reaps by itself (SIGCHLD ignored, or `SA_NOCLDWAIT`) has a pid that may be another's by the
/// time it is signalled, so none is held (2.2).
fn reaps_its_children() -> Result<(), String> {
    // SAFETY: reads this process's action for SIGCHLD into a zeroed struct.
    let mut a: libc::sigaction = unsafe { std::mem::zeroed() };
    if unsafe { libc::sigaction(libc::SIGCHLD, std::ptr::null(), &mut a) } != 0 {
        return Err(format!("the action for SIGCHLD cannot be read: {}", std::io::Error::last_os_error()));
    }
    if a.sa_sigaction == libc::SIG_IGN || a.sa_flags & libc::SA_NOCLDWAIT != 0 {
        return Err("this process lets the system reap its children (SIGCHLD ignored or SA_NOCLDWAIT): a sidecar could not be held, so none is started".into());
    }
    Ok(())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
thread_local! {
    /// A unit test's way to make every helper thread fail to start, in its own thread.
    static NO_THREADS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A unit test's way to make a child's parent unreadable, in its own thread.
    static NO_PARENT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Starts a helper thread of the runtime.
fn helper(name: &str, f: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    #[cfg(test)]
    if NO_THREADS.with(std::cell::Cell::get) {
        return Err(std::io::Error::other("no thread: the test says so"));
    }
    std::thread::Builder::new().name(name.into()).spawn(f).map(drop)
}

/// Waits for `held`'s exit, marks it under the lock `kill` takes, reaps it; why it ended, if
/// not by a successful exit. The wait is the sidecar crate's one wait for a held child, under
/// that lock where it may reap (a stop's report on macOS).
fn watch(mut child: std::process::Child, held: &Held) -> Option<String> {
    let reaped = match process::wait_exit(held.pid as u32, || lock(&held.state)) {
        Ok(process::Waited::Reaped(how, mut state)) => {
            *state = ChildState::Exited;
            Some(how)
        }
        Ok(process::Waited::Held(_)) | Err(_) => None,
    };
    *lock(&held.state) = ChildState::Exited;
    match reaped {
        Some(how) if how == "exited with status 0" => None,
        Some(how) => Some(format!("the sidecar {how}")),
        None => match child.wait() {
            Ok(s) if s.success() => None,
            Ok(s) => Some(format!("the sidecar exited: {s}")),
            Err(e) => Some(format!("the sidecar's exit cannot be read: {e}")),
        },
    }
}

/// The parent of `pid`, as the system says it (a unit test can make it unreadable).
fn parent_of(pid: u32) -> Option<u32> {
    #[cfg(test)]
    if NO_PARENT.with(std::cell::Cell::get) {
        return None;
    }
    process::parent(pid)
}

/// A test's gate in a child between fork and exec: system calls only, no allocation.
#[cfg(feature = "stand-in")]
fn held_at(at: &std::ffi::CString, go: &std::ffi::CString, case: std::os::fd::RawFd) {
    // SAFETY: system calls on names and a descriptor prepared before the fork.
    unsafe {
        let f = libc::open(at.as_ptr(), libc::O_CREAT | libc::O_WRONLY | libc::O_CLOEXEC, 0o600 as libc::c_uint);
        if f >= 0 {
            libc::close(f);
        }
        let pause = libc::timespec { tv_sec: 0, tv_nsec: 10_000_000 };
        let mut lock: libc::flock = std::mem::zeroed();
        loop {
            // Only the case's write lock can prevent a read lock on this file.
            lock.l_type = libc::F_RDLCK as _;
            if libc::fcntl(case, libc::F_GETLK, &mut lock) < 0 || lock.l_type == libc::F_UNLCK as libc::c_short || libc::access(at.as_ptr(), libc::F_OK) != 0 {
                libc::_exit(1);
            }
            if libc::access(go.as_ptr(), libc::F_OK) == 0 {
                break;
            }
            libc::nanosleep(&pause, std::ptr::null_mut());
        }
    }
}

pub(crate) fn executable(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

impl Sidecars {
    pub(crate) fn search_path(&self) -> &str { &self.s.path }

    /// The runtime, sending into the queue `queue`. Its record is opened at its first use,
    /// once the daemon holds its data directory (2.1).
    pub fn new(s: Settings, queue: Handle) -> Sidecars {
        let exec = Arc::new(sweep::Exec {
            s: s.clone(),
            queue: queue.clone(),
            hands: hand::Hands::new(queue.clone()),
            record: Mutex::default(),
            running: Arc::default(),
            #[cfg(feature = "stand-in")]
            gates: Arc::default(),
        });
        Sidecars {
            s, queue, children: Arc::default(), next_child: AtomicU64::new(1), conns: Mutex::default(), next_conn: AtomicU64::new(1), pauses: Mutex::default(), graces: Mutex::default(), exec }
    }

    /// The points the next spawns and sweeps are held at, and the table a sweep reads (a
    /// test's).
    #[cfg(feature = "stand-in")]
    pub fn gate(&self, g: Gates) {
        *lock(&self.exec.gates) = g;
    }

    /// The points and table set now (a test's, to change one of them).
    #[cfg(feature = "stand-in")]
    pub fn gates(&self) -> Gates {
        lock(&self.exec.gates).clone()
    }
}

/// Who the lock's file of the instance directory `dir` names, checked (2.6): read without a
/// wait, never the lock taken.
pub fn holding(dir: &Path) -> Holding {
    use process::{FileId, Holds, System, Table};
    {
        let file = dir.join("lock");
        let h = match lock::Holder::read(&file) {
            Ok(h) => h,
            Err(why) => return Holding::Nothing(why),
        };
        let generation = match wl::Launch::read(dir) {
            Ok(l) => l.generation,
            Err(why) => return Holding::Nothing(why),
        };
        if h.generation != Some(generation) {
            return Holding::Nothing(format!("the lock's file names generation {:?}; {} names {generation}", h.generation, wl::LAUNCH_FILE));
        }
        match process::boot() {
            Ok(b) if b == h.boot => {}
            Ok(_) => return Holding::Nothing("the lock's file names a process of another boot".into()),
            Err(e) => return Holding::Nothing(format!("the boot cannot be read: {e}")),
        }
        match process::runs(&System, h.pid, h.start) {
            Ok(true) => {}
            Ok(false) => return Holding::Nothing(format!("the process the lock's file names ({}) is gone", h.pid)),
            Err(why) => return Holding::Nothing(why),
        }
        let id = match FileId::at(&file) {
            Ok(id) => id,
            Err(e) => return Holding::Nothing(format!("the lock's file cannot be looked at: {e}")),
        };
        match System.holds(h.pid, id) {
            // Read again: the same process still, after the descriptors were read.
            Ok(Holds::Yes) if process::runs(&System, h.pid, h.start) == Ok(true) => Holding::Sidecar(h.identity()),
            Ok(Holds::Yes | Holds::Gone) => Holding::Nothing(format!("the process the lock's file names ({}) is gone", h.pid)),
            Ok(Holds::No) => Holding::Nothing(format!("the process the lock's file names ({}) holds no descriptor of it", h.pid)),
            Err(e) => Holding::Nothing(format!("the descriptors of {} cannot be read: {e}", h.pid)),
        }
    }
}

impl Sidecars {

    #[cfg(test)]
    pub(crate) fn children_unlocked(&self) -> bool {
        self.children.try_lock().is_ok()
    }

    // Find the start under the map, then wait only for that child's state.
    // Keep the check and the local insert on the same side of an exit,
    // a close or a change of generation. Losing the link changes none of them.
    pub(crate) fn sender<T>(&self, token: &Secret, f: impl FnOnce(&AgentId,u32) -> T) -> Option<T> {
        let ((id,g),h) = lock(&self.children).iter().find(|(_,h)| &h.agent == token)
            .map(|(key,h)| (key.clone(), Arc::clone(h)))?;
        #[cfg(test)]
        self.exec.at("state_lock", &ActionId::launch(&id,g));
        let state = lock(&h.state);
        (*state == ChildState::Running).then(|| f(&id,g))
    }

    // The authenticated sidecar, never a name in its frames, ends its own start.
    pub(crate) fn ending(&self, token: &Secret, frame: &ToDaemon) {
        if !matches!(frame, ToDaemon::Closed { .. } | ToDaemon::Stopped { .. }) { return }
        let Some((_key,h)) = lock(&self.children).iter().find(|(_,h)| &h.sidecar == token)
            .map(|(key,h)| (key.clone(), Arc::clone(h))) else { return };
        #[cfg(test)]
        self.exec.at("state_lock", &ActionId::launch(&_key.0,_key.1));
        let mut state = lock(&h.state);
        if *state == ChildState::Running { *state = ChildState::Ended; }
    }

    /// The port selected by the machine listener, before any launch.
    pub(crate) fn set_port(&mut self, port: u16) {
        self.s.port = port;
    }

    pub(crate) fn record(&self) -> Result<Arc<crate::store::machine::Record>, String> {
        self.exec.record()
    }

    /// Only an owner within the process releases the record. The standing
    /// machine service keeps it until its process exits. A sweep already
    /// using the record keeps its own Arc until it finishes.
    pub fn release_record(&self) {
        *lock(&self.exec.record) = sweep::RecordState::Closed;
    }

    /// The instance directory of `agent`.
    pub fn dir(&self, agent: &AgentId) -> PathBuf {
        self.s.data.join("agents").join(agent.as_str())
    }

    /// The pid of the sidecar child it holds for that generation, while it has not exited.
    pub fn child_pid(&self, agent: &AgentId, generation: u32) -> Option<u32> {
        let h = lock(&self.children).get(&(agent.clone(), generation)).cloned()?;
        (*lock(&h.state) != ChildState::Exited).then_some(h.pid as u32)
    }

    /// The sidecar children it holds an entry for (an exited one's entry goes once its exit
    /// is recorded).
    pub fn held(&self) -> usize {
        lock(&self.children).len()
    }

    /// The connections it holds now, bound or not.
    pub fn connections(&self) -> usize {
        lock(&self.conns).len()
    }

    /// The thread that will see a child's exit, started BEFORE the child: no child is given
    /// out unless its exit can be seen. It is given the child (or nothing, if the spawn
    /// failed); it marks the exit under the lock `kill` takes, reaps it, lets go of its
    /// entry, and sends `ChildExited`.
    fn watcher(&self, agent: AgentId, generation: u32) -> Result<std::sync::mpsc::Sender<(std::process::Child, Arc<Held>)>, String> {
        let (tx, rx) = std::sync::mpsc::channel::<(std::process::Child, Arc<Held>)>();
        let (queue, children) = (self.queue.clone(), Arc::clone(&self.children));
        helper("sidecar-child", move || {
            let Ok((child, held)) = rx.recv() else { return };
            let error = watch(child, &held);
            {
                // Its exit is recorded: the entry goes, if it is still this child's.
                let mut c = lock(&children);
                let key = (agent.clone(), generation);
                if c.get(&key).is_some_and(|h| Arc::ptr_eq(h, &held)) {
                    c.remove(&key);
                }
            }
            queue.put(Event::ChildExited { agent, child: held.child, generation, error });
        })
        .map_err(|e| format!("the thread that would see the sidecar's exit cannot start: {e}"))?;
        Ok(tx)
    }

    /// Look at this agent again after `after`: a timer of the queue's.
    fn look_after(&self, agent: &AgentId, after: Duration) {
        self.queue.look_after(agent, after);
    }

    /// The repeat of 2.6 while a recorded harness runs: 250 ms doubling to 5 s.
    fn look_again(&self, agent: &AgentId, generation: u32, look: Look) {
        let after = {
            let mut pauses = lock(&self.pauses);
            let first = Pause { look, next: self.s.bounds.look_first };
            let e = pauses.entry((agent.clone(), generation)).or_insert(first);
            if e.look != look {
                // A look that leaves the observation its pause grew under starts at the first.
                *e = Pause { look, next: self.s.bounds.look_first };
            }
            let now = e.next;
            e.next = (e.next * 2).min(self.s.bounds.look_most);
            now
        };
        self.look_after(agent, after);
    }

    /// 6.5, the one process the daemon ends by itself: the harness its sidecar recorded, that
    /// sidecar certainly gone (the caller holds the lock it would hold). TERM at the first look
    /// [`Bounds::harness_term`] after it was first seen, KILL at the first look
    /// [`Bounds::harness_kill`] after the TERM, each through the one send with its record as
    /// its tie (6.0, A1): that one process and no other. Nothing more is tried after the KILL,
    /// or once a send could not be made. Each signal is logged; nothing is recorded.
    fn grace(&self, agent: &AgentId, generation: u32, id: &process::Identity, table: &dyn process::Table, clock: impl Fn() -> Instant) {
        let now = clock();
        let mut graces = lock(&self.graces);
        let g = graces.entry((agent.clone(), generation, id.pid, id.start)).or_insert(Grace { first: now, term: None, done: false });
        let sig = match g.term {
            _ if g.done => return,
            None if now.duration_since(g.first) >= self.s.bounds.harness_term => libc::SIGTERM,
            Some(t) if now.duration_since(t) >= self.s.bounds.harness_kill => libc::SIGKILL,
            _ => return,
        };
        let mut set = Set::recorded(table, sweep::look(&self.s, Vec::new()), vec![Kept::open(id.clone(), Tie::Record, String::new())]);
        set.signal(table, sig);
        let sent = set.entries().iter().any(|e| e.sends() > 0);
        if sig == libc::SIGTERM && sent {
            g.term = Some(clock());
        } else {
            g.done = true;
        }
        let outcome = set.outcome(table);
        tracing::warn!(agent = %agent, generation, pid = id.pid, sig, sent, ?outcome, "the harness of a sidecar that is gone (6.5)");
    }

    /// A start that left no record of its harness (2.4; 14.1.2 H3): the record made before the
    /// harness's start, and none since. Within a close's forced end it may still be written;
    /// past it, a process that shows this generation's exact marker is the harness that start
    /// left: while one does, the answer is `NotKnown(Runs)`; while none does and the processes
    /// cannot all be read, `NotKnown(Unsure)`.
    fn unrecorded(&self, agent: &AgentId, generation: u32, dir: &Path, table: &dyn process::Table) -> Observed {
        let key = (agent.clone(), generation);
        let age = match std::fs::symlink_metadata(dir.join(wl::HARNESS_FILE)).and_then(|m| m.modified()) {
            Ok(t) => SystemTime::now().duration_since(t).unwrap_or_default(),
            Err(e) => {
                tracing::warn!(agent = %agent, generation, error = %e, "what the machine shows cannot be read; looked at again");
                self.look_again(agent, generation, Look::Uncertain);
                return Observed::NotKnown(Unknown::Unsure);
            }
        };
        if age < self.s.bounds.young {
            lock(&self.pauses).remove(&key);
            self.look_after(agent, self.s.bounds.young - age);
            return Observed::NotKnown(Unknown::Unsure);
        }
        let marker = format!("{agent}/{generation}/{}", self.s.tag);
        match Set::read(table, sweep::look(&self.s, vec![marker])) {
            Ok(set) if set.entries().is_empty() && set.incomplete.is_empty() => {
                lock(&self.pauses).remove(&key);
                Observed::Dead
            }
            // Nothing shows its marker, and something could not be read: not known to run.
            Ok(set) if set.entries().is_empty() => {
                tracing::warn!(agent = %agent, generation, incomplete = ?set.incomplete, "a start that recorded no harness: nothing shows its marker, and the processes were not all read; looked at again");
                self.look_again(agent, generation, Look::Uncertain);
                Observed::NotKnown(Unknown::Unsure)
            }
            Ok(set) => {
                let pids: Vec<u32> = set.entries().iter().map(|e| e.id().pid).collect();
                tracing::warn!(agent = %agent, generation, ?pids, incomplete = ?set.incomplete, "a start that recorded no harness: what shows its marker");
                self.look_again(agent, generation, Look::Running);
                Observed::NotKnown(Unknown::Runs)
            }
            Err(why) => {
                tracing::warn!(agent = %agent, generation, why, "what the machine shows cannot be read; looked at again");
                self.look_again(agent, generation, Look::Uncertain);
                Observed::NotKnown(Unknown::Unsure)
            }
        }
    }
}

impl Sidecars {
    /// [`Local::spawn`] with the lock it was given (none: the sweep before it did not keep
    /// one).
    fn spawn_held(&self, l: &Launch, held: Option<lock::Lock>) -> Result<ChildId, Fail> {
        reaps_its_children().map_err(Fail::Failed)?;
        let harness_path = l.harness_path.as_deref().map(PathBuf::from).filter(|p| executable(p)).ok_or(Fail::HarnessMissing)?;
        let path = self.dir(&l.agent);
        let repair = |p: &Path| dir::private(p, Policy::Repair).map_err(|r| r.to_string())
            .and_then(|d| d.ok_or_else(|| format!("{} was not opened", p.display())))
            .map_err(|e| Fail::Failed(format!("the instance directory: {e}")));
        let agents = repair(&self.s.data.join("agents"))?;
        let dir = repair(&path)?;
        // Kept since the sweep before this spawn, opened to close at an exec from its opening.
        let held = held.ok_or_else(|| Fail::Failed("no lock is kept for this launch: its sweep before the spawn has not ended".into()))?;
        self.launch_file(l, harness_path, &dir, &agents).map_err(Fail::Failed)?;
        let action = ActionId::launch(&l.agent, l.generation);
        self.exec.at("launch_written", &action);
        // Then the mark, before the child: a mark always has a `launch.json` beside it (2.2).
        self.exec.mark(&l.agent, l.generation).map_err(Fail::Failed)?;
        self.exec.at("marked", &action);
        #[cfg(feature = "stand-in")]
        let gates = self.gates();
        #[cfg(feature = "stand-in")]
        if let Some(written) = &gates.written {
            written();
        }
        let log = Sidecars::log(&dir).map_err(|e| Fail::Failed(format!("sidecar.log cannot be opened: {e}")))?;
        let errors = log.try_clone().map_err(|e| Fail::Failed(format!("sidecar.log cannot be opened: {e}")))?;
        let (program, args) = self.s.command.split_first().ok_or_else(|| Fail::Failed("no command line starts a sidecar".into()))?;
        let watcher = self.watcher(l.agent.clone(), l.generation).map_err(Fail::Failed)?;
        let fd = std::os::fd::AsRawFd::as_raw_fd(held.file());
        let mut c = Command::new(program);
        c.args(args)
            .arg("--lock-fd")
            .arg(fd.to_string())
            .arg(&path)
            .env(wl::SIDECAR_TOKEN, l.sidecar_token.expose())
            .env(wl::AGENT_TOKEN, l.agent_token.expose())
            .env(wl::MARKER, self.marker(l))
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(errors);
        let mut streams = process::StandardStreams::new().map_err(|e| Fail::Failed(format!("the descriptors a sidecar must not inherit cannot be listed: {e}")))?;
        #[cfg(feature = "stand-in")]
        let forked = gates.forked.as_ref().map(|(at, go, case)| {
            use std::os::fd::AsRawFd;
            use std::os::unix::ffi::OsStrExt;
            let c = |p: &PathBuf| std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap();
            (c(at), c(go), case.as_raw_fd())
        });
        // SAFETY: `setsid`, `proc_pidinfo` and `fcntl` are system calls and nothing is
        // allocated between fork and exec (the list's room was made above); the child leads a
        // session of its own (2.2) and inherits only its standard streams and, cleared after
        // every other descriptor was marked, the lock's.
        unsafe {
            c.pre_exec(move || {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                streams.apply()?;
                let flags = libc::fcntl(fd, libc::F_GETFD);
                if flags < 0 || libc::fcntl(fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                #[cfg(feature = "stand-in")]
                if let Some((at, go, case)) = &forked {
                    held_at(at, go, *case);
                }
                Ok(())
            });
        }
        // Read where the effect is made, at the last step before the child (2.7): nothing that
        // delayed the consumer or this spawn starts it late.
        // A deadline cannot find no child between the last clock read
        // and the registration of the child that passed it.
        let mut children = lock(&self.children);
        match self.exec.launch_left(&l.agent, l.generation) {
            Ok(Some(left)) if left.is_zero() => return Err(Fail::Failed("the launch is past its deadline".into())),
            Ok(Some(_)) => {}
            Ok(None) => return Err(Fail::Failed("the launch's deadline: no time is kept for it".into())),
            Err(why) => return Err(Fail::Failed(format!("the launch's deadline: {why}"))),
        }
        #[cfg(test)]
        self.exec.at("clock", &action);
        let spawned = c.spawn();
        // The daemon's copy, closed without an unlock: the child holds the lock from its fork.
        drop(held);
        let child = spawned.map_err(|e| Fail::Failed(format!("the sidecar cannot be started: {e}")))?;
        let id = ChildId(self.next_child.fetch_add(1, Ordering::SeqCst));
        let held = Arc::new(Held {
            pid: child.id() as i32, child: id, agent: l.agent_token.clone(),
            sidecar: l.sidecar_token.clone(), state: Mutex::new(ChildState::Running),
        });
        // Only here can the map wait for a child's state, through an earlier
        // start's insert for this agent. A failed spawn must not revoke it.
        // Revoke before publishing the new child, without letting a deadline
        // kill miss the child between the last clock read and registration.
        for ((id,g), old) in children.iter() {
            if id == &l.agent && *g < l.generation {
                let mut state = lock(&old.state);
                if *state == ChildState::Running { *state = ChildState::Ended; }
            }
        }
        children.insert((l.agent.clone(), l.generation), Arc::clone(&held));
        drop(children);
        lock(&self.pauses).remove(&(l.agent.clone(), l.generation));
        // The watcher waits on its channel: it is there to take the child.
        if watcher.send((child, held)).is_err() {
            tracing::error!(agent = %l.agent, "the watcher of a sidecar child is gone before it was given the child");
        }
        Ok(id)
    }
}

impl Sidecars {
    /// Keep the launch on the machine throughout Before. Tests can watch
    /// the spawn through the runtime they placed in front of this one.
    pub fn start_with(&self, launch: Launch, runtime: &'static dyn Local) {
        let action = ActionId::launch(&launch.agent, launch.generation);
        let target = SweepTarget::Before { agent: launch.agent.clone(), generation: launch.generation };
        self.exec.run_order(&action, &target, Some((launch, runtime)));
    }
}

impl Runtime for Sidecars {
    fn order(&'static self, order: super::MachineOrder, pending: &mut Vec<Event>) {
        self.run_order(order, pending);
    }

    fn publish(&self, to: Conn, frame: FromDaemon) -> bool {
        Sidecars::publish(self, to, frame)
    }

    fn hang_up(&self, conn: Conn) {
        Sidecars::hang_up(self, conn);
    }

    fn hang_up_all(&self) {
        Sidecars::hang_up_all(self);
    }

    fn processes(&self) -> Result<Seen, String> {
        self.read_processes()
    }
}

impl Local for Sidecars {
    fn start(&'static self, launch: Launch, _: &mut Vec<Event>) {
        self.start_with(launch, self);
    }

    /// 2.2, in order, without waiting for the child. The lock is the one kept since the sweep
    /// before this spawn (6.0, B3), held from before `launch.json` is written (B1): the child
    /// is born holding it. A spawn the runtime keeps no lock for is refused, and so is one past
    /// its launch's deadline (2.7), read at the last step before the child. `launch.json`, then
    /// the launch's mark, then the deadline, then the child.
    fn spawn(&self, l: &Launch) -> Result<ChildId, Fail> {
        let held = self.exec.hands.kept(&l.agent, l.generation);
        let took = held.is_some();
        let r = self.spawn_held(l, held);
        self.exec.hands.spawned(&l.agent, l.generation, took);
        r
    }

    fn kill(&self, agent: &AgentId, generation: u32) -> Killed {
        // The launch is told off (2.7): the lock kept for it goes, it is not started any more,
        // and a sweep before it still to come ends with nothing sent.
        self.exec.hands.told_off(agent, generation);
        #[cfg(test)]
        self.exec.at("ending", &ActionId::launch(agent, generation));
        let Some(h) = lock(&self.children).get(&(agent.clone(), generation)).cloned() else { return Killed::NoChild };
        let mut state = lock(&h.state);
        match *state {
            ChildState::Exited => return Killed::NoChild,
            ChildState::Signalled => return Killed::Signalled,
            ChildState::Running | ChildState::Ended => {}
        }
        // Its identity, shown just before the signal: still this process's child (not reaped
        // while this lock is held, and no system reaping, checked at its
        // spawn). Nothing is sent when that cannot be shown, and the kill is owed again.
        let parent = parent_of(h.pid as u32);
        if parent != Some(std::process::id()) {
            let why = format!("its parent reads {parent:?}, not this process");
            tracing::warn!(agent = %agent, generation, pid = h.pid, why, "a held sidecar is not shown to be this process's child; it is not signalled now");
            return Killed::NotNow(why);
        }
        // SAFETY: this process's unreaped child, just checked.
        if unsafe { libc::kill(h.pid, libc::SIGKILL) } != 0 {
            return Killed::NotNow(format!("the signal failed: {}", std::io::Error::last_os_error()));
        }
        *state = ChildState::Signalled;
        self.exec.at("signalled", &ActionId::launch(agent, generation));
        Killed::Signalled
    }

    /// 2.6's table, and the look it owes with each `NotKnown`. `Dead` only on evidence: what
    /// cannot be read or makes no sense is `NotKnown`, with its reason logged and the next
    /// look arranged. The lock, when it is taken, is held across the look.
    fn observe(&self, agent: &AgentId, generation: u32) -> Observed {
        let key = (agent.clone(), generation);
        // An answer that is not a repeated look: the repeat starts again at its first pause.
        let fresh = || {
            lock(&self.pauses).remove(&key);
        };
        let not_known = |why: &str| {
            tracing::warn!(agent = %agent, generation, why, "what the machine shows cannot be read; looked at again");
            self.look_again(agent, generation, Look::Uncertain);
            Observed::NotKnown(Unknown::Unsure)
        };
        let dead = || {
            lock(&self.pauses).remove(&key);
            lock(&self.graces).retain(|k, _| (&k.0, k.1) != (agent, generation));
            Observed::Dead
        };
        // The sweep before its spawn was asked, and neither the spawn was made nor the launch
        // failed: nothing of it runs, and it is not dead (2.2), without a look.
        if self.exec.hands.not_started(agent, generation) {
            fresh();
            return Observed::NotStarted;
        }
        let dir = self.dir(agent);
        match std::fs::symlink_metadata(&dir) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return dead(),
            Err(e) => return not_known(&format!("{}: {e}", dir.display())),
        }
        // An execution of this runtime has the agent's turn: the look comes again at its end.
        let Some(mut turn) = self.exec.hands.look_turn(agent) else {
            fresh();
            return Observed::NotKnown(Unknown::Unsure);
        };
        // The look, in the agent's turn, whatever this runtime did: the lock is held from
        // before `launch.json` (6.0, B1), so a sidecar it started is found by it. The turn
        // holds the lock across the look.
        match turn.try_lock(&dir) {
            hand::Tried::Taken => {}
            hand::Tried::Held { .. } => {
                fresh();
                match holding(&dir) {
                    Holding::Sidecar(id) => tracing::debug!(agent = %agent, generation, pid = id.pid, "the instance lock is held by its sidecar"),
                    Holding::Nothing(why) => tracing::info!(agent = %agent, generation, why, "the instance lock is held, by nothing identified"),
                }
                drop(turn);
                // A child of this daemon that has not exited: its exit is the event (2.2).
                // Anything else: the lock's one waiter.
                if self.child_pid(agent, generation).is_none() && !self.exec.hands.wait(agent, dir) {
                    // No waiter could start: the repeated look takes its place.
                    self.look_again(agent, generation, Look::Uncertain);
                }
                return Observed::NotKnown(Unknown::Held);
            }
            hand::Tried::Failed(e) => return not_known(&e),
        }
        let h = match HarnessFile::read_checked(&dir) {
            Ok(Some(h)) if h.generation == generation => h,
            Ok(_) => return dead(),
            Err(why) => return not_known(&why),
        };
        let table = self.exec.table();
        let boot = table.boot().map_err(|e| e.to_string());
        let id = match says(&h, self.exec.fence(agent), boot, |id| process::runs(&*table, id.pid, id.start)) {
            Says::Dead => return dead(),
            Says::NotKnown(why) => return not_known(&why),
            Says::Unrecorded => return self.unrecorded(agent, generation, &dir, &*table),
            Says::Runs(id) => id,
        };
        // Its sidecar is certainly gone (the lock is ours) and the process it recorded runs:
        // 6.5, under this lock.
        self.grace(agent, generation, &id, &*table, Instant::now);
        self.look_again(agent, generation, Look::Running);
        Observed::NotKnown(Unknown::Runs)
    }

    /// 6.4: one execution per action id, in a worker of its own; its one `Swept` comes
    /// through the queue (sweep.rs).
    fn sweep(&self, action: &ActionId, target: &SweepTarget) {
        self.exec.ask(action, target);
    }

    fn deadline(&self, agent: &AgentId, generation: u32) -> Result<Option<Duration>, String> {
        self.exec.launch_left(agent, generation)
    }
}

impl Attach for Sidecars {
    fn attach(&self, socket: WebSocket, authenticate: Authenticate) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(self.connection(self.reserve(), socket, authenticate))
    }

    fn bounds(&self) -> Bounds {
        self.s.bounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::Role;
    use crate::ids::{Fresh, ProjectId};

    fn runtime(data: &Path, command: Vec<OsString>) -> (Sidecars, Handle) {
        let h = Handle::new();
        let s = Settings { data: data.to_owned(), port: 0, path: String::new(), tag: "test".into(), command, bounds: Bounds::default() };
        (Sidecars::new(s, h.clone()), h)
    }

    /// The sweep before the spawn of `agent`'s first generation, ended: its lock kept.
    fn before(rt: &Sidecars, agent: &AgentId) {
        rt.sweep(&ActionId::launch(agent, 1), &SweepTarget::Before { agent: agent.clone(), generation: 1 });
        let until = std::time::Instant::now() + Duration::from_secs(10);
        while !rt.exec.hands.keeps(agent, 1) {
            assert!(std::time::Instant::now() < until, "the sweep before the spawn kept no lock");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// H2, its pure half (6.5, 2.6): a record that does not prove proves nothing. The daemon
    /// itself is the one send's to refuse (rule A, item 2: H2's daemon half).
    #[test]
    fn a_record_that_does_not_prove_proves_nothing() {
        let id = process::Identity { pid: 4242, start: 77, boot: "b1".into() };
        let whole = |generation| HarnessFile { generation, pid: Some(4242), start: Some(77), pgid: Some(4242), sid: Some(4242), boot: Some("b1".into()) };
        let runs = |i: &process::Identity| Ok(i.pid == 4242 && i.start == 77);
        let boot = || Ok("b1".to_string());
        assert_eq!(says(&whole(1), Ok(1), boot(), runs), Says::Runs(id), "whole, of this boot, running");
        assert_eq!(says(&HarnessFile { start: Some(78), ..whole(1) }, Ok(1), boot(), runs), Says::Dead, "a live pid with another start");
        assert_eq!(says(&HarnessFile { boot: Some("b0".into()), ..whole(1) }, Ok(1), boot(), runs), Says::Dead, "the same numbers under another boot");
        assert!(matches!(says(&HarnessFile { boot: None, ..whole(1) }, Ok(1), boot(), runs), Says::NotKnown(_)), "no boot");
        assert_eq!(says(&whole(1), Ok(2), boot(), runs), Says::Dead, "a generation other than launch.json's");
        assert_eq!(says(&whole(1), Ok(0), boot(), runs), Says::Dead, "no launch.json");
        assert!(matches!(says(&whole(1), Err("unread".into()), boot(), runs), Says::NotKnown(_)), "a fence that cannot be read");
        assert!(matches!(says(&whole(1), Ok(1), Err("unread".into()), runs), Says::NotKnown(_)), "the boot's read failing");
        assert!(matches!(says(&whole(1), Ok(1), boot(), |_| Err("unread".into())), Says::NotKnown(_)), "whether it runs cannot be read");
        assert_eq!(says(&HarnessFile { generation: 1, ..HarnessFile::default() }, Ok(1), boot(), runs), Says::Unrecorded, "made before the harness's start");
    }

    pub(super) fn launch(agent: &AgentId) -> Launch {
        Launch {
            agent: agent.clone(),
            generation: 1,
            role: Role::Worker,
            project: ProjectId::new(),
            intent: None,
            name: "w".into(),
            harness: "codex".into(),
            harness_path: Some("/bin/echo".into()),
            model: None,
            dir: "/".into(),
            resume: None,
            agent_token: crate::access::Secret::sample(),
            sidecar_token: crate::access::Secret::sample(),
        }
    }

    #[test]
    fn the_machine_makes_both_places_and_uses_its_own_root() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path();
        let (rt, _) = runtime(data, vec![]);
        let dir = std::fs::File::open(data).unwrap();
        let mut l = launch(&AgentId::new());
        let manager = crate::projects::manager_dir(data, &l.project);
        let repo = crate::projects::project_dir(data, &l.project);
        let write = |l: &Launch| {
            rt.launch_file(l, "/bin/echo".into(), &dir, &dir).unwrap();
            wl::Launch::read(data).unwrap().dir
        };
        l.role = Role::Manager;
        assert_eq!(write(&l), manager);
        assert!(manager.is_dir() && repo.is_dir());
        std::fs::set_permissions(&repo, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(repo.join("keep"), "content").unwrap();
        l.role = Role::Teamlead;
        assert_eq!(write(&l), repo);
        assert_eq!(std::fs::metadata(&repo).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(std::fs::read(repo.join("keep")).unwrap(), b"content");
        l.role = Role::Worker;
        assert_eq!(write(&l), Path::new(&l.dir));
    }

    #[test]
    fn a_file_or_link_in_either_place_stops_the_launch_at_that_path() {
        for link in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let data = tmp.path();
            let (rt, _) = runtime(data, vec![]);
            let dir = std::fs::File::open(data).unwrap();
            let l = launch(&AgentId::new());
            let bad = if link {
                let parent = data.join("repos");
                std::os::unix::fs::symlink(data, &parent).unwrap();
                parent
            } else {
                let path = crate::projects::manager_dir(data, &l.project);
                std::fs::create_dir(path.parent().unwrap()).unwrap();
                std::fs::write(&path, "").unwrap();
                path
            };
            let error = rt.launch_file(&l, "/bin/echo".into(), &dir, &dir).unwrap_err();
            assert!(error.contains(bad.to_str().unwrap()), "{error}");
            assert!(!data.join("launch.json").exists());
            assert!(!data.join(l.project.as_str()).exists());
        }
    }

    #[test]
    fn the_launch_writer_observes_the_readers_limit() {
        let data = tempfile::tempdir().unwrap();
        let (rt, _) = runtime(data.path(), vec![]);
        let dir = std::fs::File::open(data.path()).unwrap();
        let mut l = launch(&AgentId::new());
        let write = |l: &Launch| rt.launch_file(l, "/bin/echo".into(), &dir, &dir);
        write(&l).unwrap();
        let len = || std::fs::metadata(data.path().join(wl::LAUNCH_FILE)).unwrap().len() as usize;
        l.name.push_str(&"a".repeat(1024 * 1024 - len()));
        write(&l).unwrap();
        assert_eq!(len(), 1024 * 1024);
        l.name.push('a');
        assert!(write(&l).unwrap_err().contains("1048577"));
        assert_eq!(len(), 1024 * 1024);
    }

    // Run Before and spawn separately so a stop leaves no launch result,
    // just the files and the machine record a new service would find.
    fn check_launch(stop: &'static str, expected: &[&str]) {
        use std::os::unix::fs::MetadataExt;
        use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

        // The kernel refuses to sync a pipe. Keep the write and rename real.
        let pipe = || std::fs::File::from(std::os::fd::OwnedFd::from(std::io::pipe().unwrap().0));
        let data = tempfile::tempdir().unwrap();
        let open = || runtime(data.path(), vec!["/bin/echo".into()]);
        let (rt, h) = open();
        let agent = AgentId::new();
        let l = launch(&agent);
        let action = ActionId::launch(&agent, 1);
        rt.sweep(&action, &SweepTarget::Before { agent: agent.clone(), generation: 1 });
        let Event::Swept(s) = h.next_report() else { panic!("expected Before") };
        assert!(s.failed.is_none() && !s.superseded, "{s:?}");

        let dir = rt.dir(&agent);
        let path = dir.clone();
        let steps = Arc::new(Mutex::new(Vec::new()));
        let syncs = steps.clone();
        let points = steps.clone();
        let record = rt.record().unwrap();
        let id = agent.clone();
        rt.gate(Gates {
            launch_sync: Some(Arc::new(move |file| {
                let meta = file.metadata().unwrap();
                let point = if meta.ino() == path.parent().unwrap().metadata().unwrap().ino() {
                    "agents"
                } else if meta.is_dir() {
                    assert_eq!(meta.ino(), path.metadata().unwrap().ino());
                    assert_eq!(wl::Launch::read(&path).unwrap().generation, 1);
                    "directory"
                } else {
                    let tmp = path.join("launch.json.tmp");
                    assert_eq!(meta.ino(), tmp.metadata().unwrap().ino());
                    assert!(!path.join("launch.json").exists());
                    let json: wl::Launch = serde_json::from_slice(&std::fs::read(tmp).unwrap()).unwrap();
                    assert_eq!(json.generation, 1);
                    "file"
                };
                lock(&syncs).push(point.to_owned());
                (point == stop).then(pipe)
            })),
            sweep_at: Some(Arc::new(move |point, _| {
                if matches!(point, "launch_written" | "marked" | "clock") {
                    assert_eq!(record.marked(&id, 1).unwrap(), Some(point != "launch_written"));
                    lock(&points).push(point.to_owned());
                    if point == stop { resume_unwind(Box::new(stop)); }
                }
            })),
            ..Default::default()
        });
        let result = catch_unwind(AssertUnwindSafe(|| rt.spawn(&l)));
        if let Ok(Ok(child)) = &result {
            loop {
                match h.next_report() {
                    Event::ChildExited { child: exited, .. } => { assert_eq!(*child, exited); break; }
                    Event::Look { .. } => {}
                    e => panic!("unexpected report: {e:?}"),
                }
            }
        }
        match stop {
            "file" | "directory" | "agents" => {
                let Ok(Err(Fail::Failed(why))) = &result else { panic!("{stop} sync failure did not stop the launch: {result:?}") };
                let error = pipe().sync_all().unwrap_err();
                assert!(why.contains("launch.json") && why.contains(&error.to_string()), "{why}");
                assert!(!dir.join("sidecar.log").exists());
            }
            "launch_written" | "marked" => assert_eq!(result.unwrap_err().downcast_ref(), Some(&stop)),
            "child" => { result.unwrap().unwrap(); }
            _ => unreachable!(),
        }
        assert_eq!(*lock(&steps), expected);
        assert_eq!(rt.next_child.load(Ordering::SeqCst), if stop == "child" { 2 } else { 1 });
        if stop == "file" {
            assert!(!dir.join("launch.json").exists());
        } else {
            let text = std::fs::read_to_string(dir.join("launch.json")).unwrap();
            assert!(!text.contains(l.agent_token.expose()) && !text.contains(l.sidecar_token.expose()));
        }
        drop(rt);
        let (again, reports) = open();
        let again = Box::leak(Box::new(again));
        assert_eq!(again.record().unwrap().marked(&agent, 1).unwrap(), Some(matches!(stop, "marked" | "child")));
        again.start(l, &mut Vec::new());
        let report = reports.next_report();
        assert!(matches!(&report, Event::Swept(s) if s.superseded && s.failed.is_none()), "{report:?}");
        assert_eq!(again.next_child.load(Ordering::SeqCst), 1);
        again.release_record();
    }

    #[test]
    fn launch_durable_before_mark() {
        check_launch("child", &["file", "directory", "agents", "launch_written", "marked", "clock"]);
    }

    #[test]
    fn launch_durable_before_mark_file_error() {
        check_launch("file", &["file"]);
    }

    #[test]
    fn launch_durable_before_mark_directory_error() {
        check_launch("directory", &["file", "directory"]);
    }

    #[test]
    fn launch_durable_before_mark_agents_error() {
        check_launch("agents", &["file", "directory", "agents"]);
    }

    #[test]
    fn launch_durable_before_mark_cut_after_write() {
        check_launch("launch_written", &["file", "directory", "agents", "launch_written"]);
    }

    #[test]
    fn launch_durable_before_mark_cut_after_mark() {
        check_launch("marked", &["file", "directory", "agents", "launch_written", "marked"]);
    }

    /// No child is given out unless the thread that sees its exit exists (P2-7).
    #[test]
    fn a_spawn_without_its_exit_watcher_starts_no_child() {
        let data = tempfile::tempdir().unwrap();
        let ran = data.path().join("ran");
        let (rt, _h) = runtime(data.path(), vec!["/usr/bin/touch".into(), ran.clone().into_os_string()]);
        let agent = AgentId::new();
        before(&rt, &agent);
        NO_THREADS.with(|n| n.set(true));
        let r = rt.spawn(&launch(&agent));
        NO_THREADS.with(|n| n.set(false));
        assert!(matches!(r, Err(Fail::Failed(_))), "{r:?}");
        assert_eq!(rt.held(), 0);
        std::thread::sleep(Duration::from_millis(300));
        assert!(!ran.exists(), "the sidecar's command ran");
    }

    /// A kill whose child's identity cannot be shown now sends nothing and says so (Y4).
    #[test]
    fn a_kill_that_cannot_show_its_child_says_not_now() {
        let data = tempfile::tempdir().unwrap();
        let (rt, _h) = runtime(data.path(), vec!["/bin/sh".into(), "-c".into(), "exec /bin/sleep 30".into(), "sh".into()]);
        let agent = AgentId::new();
        before(&rt, &agent);
        rt.spawn(&launch(&agent)).unwrap();
        NO_PARENT.with(|n| n.set(true));
        let k = rt.kill(&agent, 1);
        NO_PARENT.with(|n| n.set(false));
        assert!(matches!(k, Killed::NotNow(_)), "{k:?}");
        assert_eq!(rt.held(), 1, "not signalled: still held");
        assert_eq!(rt.kill(&agent, 1), Killed::Signalled);
    }

    #[test]
    fn a_kill_before_the_deadline_leaves_the_launch_alone() {
        use crate::agents::{MachineOrder, Report};
        let data = tempfile::tempdir().unwrap();
        let (rt, _) = runtime(data.path(), vec![]);
        let rt = Box::leak(Box::new(rt));
        let agent = AgentId::new();
        before(rt, &agent);
        let mut pending = Vec::new();
        rt.order(MachineOrder::Kill(agent.clone(), 1), &mut pending);
        assert!(matches!(&pending[..], [Event::Report { report: Report::KillDeferred { left: Ok(Some(t)) }, .. }] if !t.is_zero()));
        assert!(rt.exec.hands.keeps(&agent, 1));
        assert!(!rt.exec.hands.is_told_off(&agent, 1));
        drop(rt.exec.hands.kept(&agent, 1));
        rt.release_record();
        assert!(rt.record().is_err(), "a late sweep must not reopen the machine's record");
    }

    #[test]
    fn a_kill_at_the_last_clock_read_finds_the_child() {
        use std::sync::mpsc::channel;
        let data = tempfile::tempdir().unwrap();
        let fifo = data.path().join("input");
        assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        let (rt, h) = runtime(data.path(), vec!["/bin/sh".into(), "-c".into(), "exec /bin/cat < \"$1\"".into(), "sh".into(), fifo.into_os_string()]);
        let agent = AgentId::new();
        before(&rt, &agent);
        let (clock, at_clock) = channel();
        let (ending, at_end) = channel();
        let at_end = Mutex::new(at_end);
        rt.gate(Gates {
            sweep_at: Some(Arc::new(move |point, _| match point {
                "clock" => {
                    clock.send(()).unwrap();
                    lock(&at_end).recv().unwrap();
                }
                "ending" => { let _ = ending.send(()); }
                _ => {}
            })),
            ..Default::default()
        });
        let (locked, result) = std::thread::scope(|scope| {
            let spawn = scope.spawn(|| rt.spawn(&launch(&agent)));
            at_clock.recv().unwrap();
            let locked = rt.children.try_lock().is_err();
            let killed = rt.kill(&agent, 1);
            spawn.join().unwrap().unwrap();
            (locked, killed)
        });
        if result == Killed::NoChild {
            rt.kill(&agent, 1);
        }
        while !matches!(h.next_report(), Event::ChildExited { .. }) {}
        assert!(locked, "the child table must already cover the last clock read");
        assert_eq!(result, Killed::Signalled);
    }

    #[test]
    fn a_repeated_start_after_the_child_exits_does_not_spawn_again() {
        let data = tempfile::tempdir().unwrap();
        let (rt, h) = runtime(data.path(), vec!["/bin/sh".into(), "-c".into(), "exit 0".into()]);
        let rt = Box::leak(Box::new(rt));
        let agent = AgentId::new();
        let action = ActionId::launch(&agent, 1);
        rt.start(launch(&agent), &mut Vec::new());
        let (mut spawned, mut exited) = (None, None);
        while spawned.is_none() || exited.is_none() {
            match h.next_report() {
                Event::Report { report: crate::agents::Report::Spawned(result, _), .. } => spawned = Some(result.unwrap()),
                Event::ChildExited { child, .. } => exited = Some(child),
                Event::Look { .. } => {}
                e => panic!("unexpected report: {e:?}"),
            }
        }
        assert_eq!(spawned, exited);
        let record = rt.record().unwrap();
        assert!(record.launch_outcome(&action.0).unwrap().is_some(), "the whole launch must be recorded before its report");
        rt.start(launch(&agent), &mut Vec::new());
        loop {
            match h.next_report() {
                Event::Report { report: crate::agents::Report::Spawned(Ok(child), _), .. } => {
                    assert_eq!(Some(child), spawned);
                    break;
                }
                Event::Look { .. } => {}
                e => panic!("unexpected report: {e:?}"),
            }
        }
        assert_eq!(rt.next_child.load(Ordering::SeqCst), 2, "one child");
        rt.release_record();
    }

    #[test]
    fn a_repeated_end_before_the_exit_returns_the_first_result() {
        let data = tempfile::tempdir().unwrap();
        let (rt, _) = runtime(data.path(), vec![]);
        let agent = AgentId::new();
        // Keep our unreaped child in the table until both orders have come.
        let mut child = std::process::Command::new("/bin/cat").stdin(std::process::Stdio::piped()).spawn().unwrap();
        let held = Arc::new(Held {
            pid: child.id() as i32, child: ChildId(1), agent: Secret::sample(),
            sidecar: Secret::sample(), state: Mutex::new(ChildState::Ended),
        });
        lock(&rt.children).insert((agent.clone(), 1), held);
        let first = rt.kill(&agent, 1);
        NO_PARENT.with(|n| n.set(true));
        let second = rt.kill(&agent, 1);
        NO_PARENT.with(|n| n.set(false));
        child.wait().unwrap();
        assert_eq!(first, Killed::Signalled);
        assert_eq!(second, first);
    }

    /// A generation's pause of repeated looks goes when a look answers anything but "the
    /// recorded harness runs": its next repeat starts again at the first pause (2.6).
    #[test]
    fn a_pause_goes_when_the_harness_is_not_seen_running() {
        let data = tempfile::tempdir().unwrap();
        let (rt, _h) = runtime(data.path(), vec!["/bin/sh".into(), "-c".into(), "exit 0".into()]);
        let agent = AgentId::new();
        for _ in 0..3 {
            rt.look_again(&agent, 1, Look::Running);
        }
        assert!(lock(&rt.pauses).contains_key(&(agent.clone(), 1)));
        let dir = rt.dir(&agent);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        // `launch.json` of that generation (the fence, 6.5), and its record before the start.
        let l = wl::Launch { protocol: 1, agent: agent.as_str().into(), generation: 1, role: "worker".into(), name: "w".into(), harness: "codex".into(), harness_path: "/bin/echo".into(), model: None, dir: "/".into(), resume: None, daemon: "ws://127.0.0.1:0/api/sidecar".into(), home: "/".into(), port: 0, path: String::new(), marker: String::new(), guide: None };
        std::fs::write(dir.join(wl::LAUNCH_FILE), serde_json::to_vec(&l).unwrap()).unwrap();
        std::fs::write(dir.join(wl::HARNESS_FILE), r#"{"generation":1}"#).unwrap();
        assert_eq!(rt.observe(&agent, 1), Observed::NotKnown(Unknown::Unsure), "a young record before the start");
        assert!(!lock(&rt.pauses).contains_key(&(agent.clone(), 1)), "its pause went");
    }

    /// Looks that could not identify the harness each arrange their retry, and do not lengthen
    /// the pause of the next look that sees the recorded harness run: it starts at the first.
    #[test]
    fn uncertain_looks_leave_the_running_pause_at_its_first() {
        // The pauses alone: a look through `observe` takes the instance lock, which a fork in
        // another test of this binary may hold until its exec (macOS), and answers otherwise.
        let data = tempfile::tempdir().unwrap();
        let (rt, _h) = runtime(data.path(), vec!["/bin/sh".into(), "-c".into(), "exit 0".into()]);
        let agent = AgentId::new();
        let next = || lock(&rt.pauses).get(&(agent.clone(), 1)).map(|p| p.next);
        let first = rt.s.bounds.look_first;
        for _ in 0..3 {
            rt.look_again(&agent, 1, Look::Uncertain);
        }
        assert_eq!(next(), Some(first * 8), "uncertain looks double their own pause");
        rt.look_again(&agent, 1, Look::Running);
        assert_eq!(next(), Some(first * 2), "the running look asked for the first pause");
        rt.look_again(&agent, 1, Look::Uncertain);
        assert_eq!(next(), Some(first * 2), "and the next uncertain one too");
    }

    /// A lock's thread that cannot start leaves no pending mark behind, and the look it owes
    /// is still arranged (P2-7).
    #[test]
    fn a_lock_wait_that_cannot_start_still_arranges_the_next_look() {
        let data = tempfile::tempdir().unwrap();
        let (rt, h) = runtime(data.path(), vec!["/bin/sh".into(), "-c".into(), "exit 0".into()]);
        let agent = AgentId::new();
        let dir = rt.dir(&agent);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let held = lock::try_once(&dir).unwrap();
        NO_THREADS.with(|n| n.set(true));
        let seen = rt.observe(&agent, 1);
        NO_THREADS.with(|n| n.set(false));
        assert_eq!(seen, Observed::NotKnown(Unknown::Held));
        assert!(!rt.exec.hands.waiting(&agent), "no thread waits on the lock: no mark says one does");
        assert!(h.look_pending(&agent), "the next look is arranged");
        drop(held);
    }
}
