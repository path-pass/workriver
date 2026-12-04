//! The daemon's real agent runtime (sidecar.md 14.1.1): sidecars as child processes of this
//! daemon, each over its WebSocket. It starts a sidecar (2.2) and ends the child it holds
//! (12.1), looks at what the machine shows of a generation with no connection (2.6), reads a
//! dead generation's file through the sidecar crate's reader, reads this machine's processes
//! for the list (6.3, `processes.rs`), and holds the connections the entry attaches (3.1,
//! 3.6). It never waits for another process in a call, and it sends no signal but the `kill`
//! of its own child (6.5 is N2.3's). Its sweep only reports that it failed (N2.3 builds it).
//!
//! What comes back goes into the daemon's one queue through [`Handle`]: a child's exit, a
//! sweep's end, a look it owes after answering `NotKnown`, and every frame of a connection
//! as the entry authenticated it.
//!
//! Here: the settings, the bounds, the type and `Runtime` for it. A connection from its
//! upgrade to its end, `publish` and the hang-ups are `connection.rs`'s; what is opened,
//! removed and renamed inside an instance directory, `launch.json` and `sidecar.log`,
//! `files.rs`'s; the list's one read of the table, `processes.rs`'s.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::future::Future;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use workriver_sidecar::process;

use axum::extract::ws::WebSocket;
use workriver_sidecar::dir::{self, Policy};
use workriver_sidecar::file::{Evidence, Notices, Reader};
use workriver_sidecar::host::lock;
use workriver_sidecar::launch::{self as wl, HarnessFile};
use workriver_sidecar::protocol::{Decoded, FromDaemon, ToDaemon};

use super::runtime::{ActionId, ChildId, Conn, Event, Fail, Killed, Launch, Observed, Runtime, Seen, SweepTarget, Swept};
use super::daemon::Handle;
use crate::ids::AgentId;

mod connection;
mod files;
mod processes;

pub use files::{read_tag, tag};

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
}

impl Default for Bounds {
    fn default() -> Bounds {
        Bounds {
            first: Duration::from_secs(10),
            ping: Duration::from_secs(15),
            silence: Duration::from_secs(45),
            buffer: 256,
            frame: 64 * 1024 * 1024,
            young: Duration::from_secs(5),
            look_first: Duration::from_millis(250),
            look_most: Duration::from_secs(5),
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
    /// executable, `host`, `--dir`.
    pub command: Vec<OsString>,
    pub bounds: Bounds,
    /// The adapters' table of second markers (6.2): (harness, session) to (variable, value).
    pub second: Second,
}

/// The adapters' table of second markers the runtime is made with (sidecar.md 6.2, 14.1.2
/// commit 6): in the product the adapters' (empty until N2.4), in the tests the fake's.
#[derive(Clone)]
pub struct Second(pub Arc<dyn Fn(&str, &str) -> Option<(String, String)> + Send + Sync>);

impl Second {
    /// No harness names a second marker.
    pub fn none() -> Second {
        Second(Arc::new(|_, _| None))
    }
}

impl std::fmt::Debug for Second {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Second")
    }
}

/// How a frame of a connection becomes an event of the queue: the entry's authentication
/// (`Agents::frame`, permissions.md 7.1), with why when it refuses.
pub type Authenticate = Box<dyn Fn(Conn, Decoded<ToDaemon>) -> Result<Event, String> + Send + Sync>;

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
    exited: Mutex<bool>,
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

/// The real runtime.
pub struct Sidecars {
    s: Settings,
    queue: Handle,
    /// The children it holds, until each one's exit is recorded.
    children: Arc<Mutex<Children>>,
    next_child: AtomicU64,
    conns: Mutex<HashMap<Conn, Line>>,
    next_conn: AtomicU64,
    /// The generations a thread waits on the instance lock of (2.6: a sidecar not this
    /// daemon's child).
    waiting: Arc<Mutex<HashSet<(AgentId, u32)>>>,
    /// Per generation, the pause of its next repeated look (2.6: 250 ms doubling to 5 s).
    pauses: Mutex<HashMap<(AgentId, u32), Pause>>,
    /// The points a test holds a spawn at (N1).
    #[cfg(feature = "stand-in")]
    gates: Mutex<Gates>,
}

/// Where a test holds a spawn (sidecar.md 14.1.2, N1): with the lock held, after
/// `launch.json` is written and before the fork; and in the child, after its fork and before
/// its exec.
#[cfg(feature = "stand-in")]
#[derive(Clone, Default)]
pub struct Gates {
    /// Called in the daemon after `launch.json` is written, before the fork.
    pub written: Option<Arc<dyn Fn() + Send + Sync>>,
    /// In the child between its fork and its exec: the file `.0` is made, then the child
    /// waits while `.1` is missing (at most 60 s).
    pub forked: Option<(PathBuf, PathBuf)>,
    /// Called by the list's read after its first read of the fences, before the table (G2).
    pub listing: Option<Arc<dyn Fn() + Send + Sync>>,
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
    let reaped = match process::wait_exit(held.pid as u32, || lock(&held.exited)) {
        Ok(process::Waited::Reaped(how, mut exited)) => {
            *exited = true;
            Some(how)
        }
        Ok(process::Waited::Held(_)) | Err(_) => None,
    };
    *lock(&held.exited) = true;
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
fn held_at(at: &std::ffi::CString, go: &std::ffi::CString) {
    // SAFETY: system calls on NUL-terminated names made before the fork.
    unsafe {
        let f = libc::open(at.as_ptr(), libc::O_CREAT | libc::O_WRONLY | libc::O_CLOEXEC, 0o600 as libc::c_uint);
        if f >= 0 {
            libc::close(f);
        }
        let pause = libc::timespec { tv_sec: 0, tv_nsec: 10_000_000 };
        for _ in 0..6000 {
            if libc::access(go.as_ptr(), libc::F_OK) == 0 {
                break;
            }
            libc::nanosleep(&pause, std::ptr::null_mut());
        }
    }
}

fn executable(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

impl Sidecars {
    /// The runtime, sending into the queue `queue`.
    pub fn new(s: Settings, queue: Handle) -> Sidecars {
        Sidecars {
            s,
            queue,
            children: Arc::default(),
            next_child: AtomicU64::new(1),
            conns: Mutex::default(),
            next_conn: AtomicU64::new(1),
            waiting: Arc::default(),
            pauses: Mutex::default(),
            #[cfg(feature = "stand-in")]
            gates: Mutex::default(),
        }
    }

    /// The points the next spawns are held at (a test's).
    #[cfg(feature = "stand-in")]
    pub fn gate(&self, g: Gates) {
        *lock(&self.gates) = g;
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
        match process::running(h.pid, h.start) {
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
            Ok(Holds::Yes) if process::running(h.pid, h.start) == Ok(true) => Holding::Sidecar(h.identity()),
            Ok(Holds::Yes | Holds::Gone) => Holding::Nothing(format!("the process the lock's file names ({}) is gone", h.pid)),
            Ok(Holds::No) => Holding::Nothing(format!("the process the lock's file names ({}) holds no descriptor of it", h.pid)),
            Err(e) => Holding::Nothing(format!("the descriptors of {} cannot be read: {e}", h.pid)),
        }
    }
}

impl Sidecars {

    /// The instance directory of `agent`.
    pub fn dir(&self, agent: &AgentId) -> PathBuf {
        self.s.data.join("agents").join(agent.as_str())
    }

    /// The pid of the sidecar child it holds for that generation, while it has not exited.
    pub fn child_pid(&self, agent: &AgentId, generation: u32) -> Option<u32> {
        let h = lock(&self.children).get(&(agent.clone(), generation)).cloned()?;
        (!*lock(&h.exited)).then_some(h.pid as u32)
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

    /// One thread per generation blocked on the instance lock of a sidecar that is not this
    /// daemon's child: when it is gone the lock comes free, the thread lets it go at once, and
    /// the look follows (2.6). A thread that cannot start leaves no mark, and the repeated
    /// look takes its place.
    fn wait_lock(&self, agent: &AgentId, generation: u32, dir: PathBuf) {
        let key = (agent.clone(), generation);
        if !lock(&self.waiting).insert(key.clone()) {
            return;
        }
        let (queue, waiting, who) = (self.queue.clone(), Arc::clone(&self.waiting), agent.clone());
        let k = key.clone();
        let started = helper("sidecar-lock", move || {
            match lock::wait(&dir) {
                Ok(l) => drop(l),
                Err(e) => tracing::warn!(dir = %dir.display(), error = ?e, "the wait for an instance lock failed"),
            }
            lock(&waiting).remove(&k);
            queue.put(Event::Look { agent: who });
        });
        if let Err(e) = started {
            tracing::error!(error = %e, "the thread that waits for an instance lock cannot start; looked at again");
            lock(&self.waiting).remove(&key);
            self.look_again(agent, generation, Look::Uncertain);
        }
    }
}

impl Runtime for Sidecars {
    /// 2.2, in order, without waiting for the child. The lock is held from before
    /// `launch.json` is written (6.0, B1): the child is born holding it.
    fn spawn(&self, l: &Launch) -> Result<ChildId, Fail> {
        reaps_its_children().map_err(Fail::Failed)?;
        let harness_path = l.harness_path.as_deref().map(PathBuf::from).filter(|p| executable(p)).ok_or(Fail::HarnessMissing)?;
        let path = self.dir(&l.agent);
        let repair = |p: &Path| dir::private(p, Policy::Repair).map_err(|r| r.to_string()).and_then(|d| d.ok_or_else(|| format!("{} was not opened", p.display())));
        let dir = repair(&self.s.data.join("agents")).and_then(|_| repair(&path)).map_err(|e| Fail::Failed(format!("the instance directory: {e}")))?;
        // Opened to close at an exec from its opening; one try.
        let held = match lock::try_once(&path) {
            Ok(h) => h,
            Err(lock::Refused::Held) => return Err(Fail::Failed("the instance lock is held".into())),
            Err(lock::Refused::Directory(e) | lock::Refused::NotTheLock(e)) => return Err(Fail::Failed(format!("the instance lock: {e}"))),
        };
        self.launch_file(l, harness_path, &dir).map_err(Fail::Failed)?;
        #[cfg(feature = "stand-in")]
        let gates = lock(&self.gates).clone();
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
            .env(wl::SIDECAR_TOKEN, &l.sidecar_token)
            .env(wl::AGENT_TOKEN, &l.agent_token)
            .env(wl::MARKER, self.marker(l))
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(errors);
        let mut streams = process::StandardStreams::new().map_err(|e| Fail::Failed(format!("the descriptors a sidecar must not inherit cannot be listed: {e}")))?;
        #[cfg(feature = "stand-in")]
        let forked = gates.forked.as_ref().map(|(at, go)| {
            use std::os::unix::ffi::OsStrExt;
            let c = |p: &PathBuf| std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap();
            (c(at), c(go))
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
                if let Some((at, go)) = &forked {
                    held_at(at, go);
                }
                Ok(())
            });
        }
        let spawned = c.spawn();
        // The daemon's copy, closed without an unlock: the child holds the lock from its fork.
        drop(held);
        let child = spawned.map_err(|e| Fail::Failed(format!("the sidecar cannot be started: {e}")))?;
        let id = ChildId(self.next_child.fetch_add(1, Ordering::SeqCst));
        let held = Arc::new(Held { pid: child.id() as i32, child: id, exited: Mutex::new(false) });
        lock(&self.children).insert((l.agent.clone(), l.generation), Arc::clone(&held));
        lock(&self.pauses).remove(&(l.agent.clone(), l.generation));
        // The watcher waits on its channel: it is there to take the child.
        if watcher.send((child, held)).is_err() {
            tracing::error!(agent = %l.agent, "the watcher of a sidecar child is gone before it was given the child");
        }
        Ok(id)
    }

    fn kill(&self, agent: &AgentId, generation: u32) -> Killed {
        let Some(h) = lock(&self.children).get(&(agent.clone(), generation)).cloned() else { return Killed::NoChild };
        let exited = lock(&h.exited);
        if *exited {
            return Killed::NoChild;
        }
        // Its identity, shown just before the signal: still this process's child (not reaped
        // while `exited` is false and this lock is held, and no system reaping, checked at its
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
        Killed::Signalled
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
            Observed::NotKnown
        };
        let dead = || {
            lock(&self.pauses).remove(&key);
            Observed::Dead
        };
        let dir = self.dir(agent);
        match std::fs::symlink_metadata(&dir) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return dead(),
            Err(e) => return not_known(&format!("{}: {e}", dir.display())),
        }
        // The look, whatever this runtime holds or did: the lock is held from before
        // `launch.json` (6.0, B1), so a sidecar it started is found by it.
        let _held = match lock::try_once(&dir) {
            Ok(l) => l,
            Err(lock::Refused::Held) => {
                fresh();
                match holding(&dir) {
                    Holding::Sidecar(id) => tracing::debug!(agent = %agent, generation, pid = id.pid, "the instance lock is held by its sidecar"),
                    Holding::Nothing(why) => tracing::info!(agent = %agent, generation, why, "the instance lock is held, by nothing identified"),
                }
                // A child of this daemon that has not exited: its exit is the event (2.2).
                // Anything else: the lock's one waiter.
                if !lock(&self.children).get(&key).is_some_and(|h| !*lock(&h.exited)) {
                    self.wait_lock(agent, generation, dir);
                }
                return Observed::NotKnown;
            }
            Err(lock::Refused::Directory(e) | lock::Refused::NotTheLock(e)) => return not_known(&e),
        };
        let h = match HarnessFile::read_checked(&dir) {
            Ok(Some(h)) if h.generation == generation => h,
            Ok(_) => return dead(),
            Err(why) => return not_known(&why),
        };
        if h.before_start() {
            // The record made before the harness's start, and none since: the sidecar died
            // while it started it. Dead once it is older than a close's forced end.
            let age = match std::fs::symlink_metadata(dir.join(wl::HARNESS_FILE)).and_then(|m| m.modified()) {
                Ok(t) => SystemTime::now().duration_since(t).unwrap_or_default(),
                Err(e) => return not_known(&format!("{}: {e}", wl::HARNESS_FILE)),
            };
            fresh();
            return if age < self.s.bounds.young {
                self.look_after(agent, self.s.bounds.young - age);
                Observed::NotKnown
            } else {
                dead()
            };
        }
        // An identity only when it is whole: anything less shows nothing of a process.
        let Some(id) = h.identity() else {
            return not_known(&format!("{} names a process it does not identify whole", wl::HARNESS_FILE));
        };
        // An identity read from a file is compared only under its boot (6.0, A3): another
        // boot names a process that is gone; a boot that cannot be read compares nothing.
        match process::boot() {
            Ok(b) if b == id.boot => {}
            Ok(_) => return dead(),
            Err(e) => return not_known(&format!("the boot cannot be read: {e}")),
        }
        match process::running(id.pid, id.start) {
            Ok(true) => {
                self.look_again(agent, generation, Look::Running);
                Observed::NotKnown
            }
            Ok(false) => dead(),
            Err(why) => not_known(&why),
        }
    }

    fn evidence(&self, agent: &AgentId, generation: u32, action: &str) -> Evidence {
        Reader::evidence_at(&self.dir(agent).join(wl::OUTPUT_FILE), generation, action)
    }

    fn notices(&self, agent: &AgentId, generation: u32, after: u64, limit: usize) -> Result<Notices, String> {
        Reader::open(&self.dir(agent).join(wl::OUTPUT_FILE)).and_then(|r| r.notices(generation, after, limit)).map_err(|e| e.to_string())
    }

    fn second_marker(&self, harness: &str, session: &str) -> Option<(String, String)> {
        (self.s.second.0)(harness, session)
    }

    fn processes(&self, second: &[(String, String)]) -> Result<Seen, String> {
        self.read_processes(second)
    }

    /// The sweep is N2.3's: this one ends at once, `failed` (sidecar.md 12.2).
    fn sweep(&self, action: &ActionId, target: &SweepTarget) {
        let of = match target {
            SweepTarget::Marker { agent, generation } => Some((agent.clone(), *generation)),
            SweepTarget::Processes(_) => None,
        };
        self.queue.put(Event::Swept(Swept { of, action: action.clone(), outcome: Vec::new(), incomplete: Vec::new(), failed: Some("the sweep is not built in this version".into()) }));
    }
}

impl Attach for Sidecars {
    fn attach(&self, socket: WebSocket, authenticate: Authenticate) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(self.connection(socket, authenticate))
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
    use crate::projects::Approvals;

    fn runtime(data: &Path, command: Vec<OsString>) -> (Sidecars, Handle) {
        let h = Handle::new();
        let s = Settings { data: data.to_owned(), port: 0, path: String::new(), tag: "test".into(), command, bounds: Bounds::default(), second: Second::none() };
        (Sidecars::new(s, h.clone()), h)
    }

    fn launch(agent: &AgentId) -> Launch {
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
            approvals: Approvals::Ask,
            resume: None,
            agent_token: "a".into(),
            sidecar_token: "s".into(),
        }
    }

    /// No child is given out unless the thread that sees its exit exists (P2-7).
    #[test]
    fn a_spawn_without_its_exit_watcher_starts_no_child() {
        let data = tempfile::tempdir().unwrap();
        let ran = data.path().join("ran");
        let (rt, _h) = runtime(data.path(), vec!["/usr/bin/touch".into(), ran.clone().into_os_string()]);
        let agent = AgentId::new();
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
        rt.spawn(&launch(&agent)).unwrap();
        NO_PARENT.with(|n| n.set(true));
        let k = rt.kill(&agent, 1);
        NO_PARENT.with(|n| n.set(false));
        assert!(matches!(k, Killed::NotNow(_)), "{k:?}");
        assert_eq!(rt.held(), 1, "not signalled: still held");
        assert_eq!(rt.kill(&agent, 1), Killed::Signalled);
    }

    /// A generation's pause of repeated looks goes when a look answers anything but "the
    /// recorded harness runs": its next repeat starts again at the first pause (2.6).
    #[test]
    fn a_pause_goes_when_the_harness_is_not_seen_running() {
        let data = tempfile::tempdir().unwrap();
        let (rt, _h) = runtime(data.path(), vec!["/usr/bin/true".into()]);
        let agent = AgentId::new();
        for _ in 0..3 {
            rt.look_again(&agent, 1, Look::Running);
        }
        assert!(lock(&rt.pauses).contains_key(&(agent.clone(), 1)));
        let dir = rt.dir(&agent);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(dir.join(wl::HARNESS_FILE), r#"{"generation":1}"#).unwrap();
        assert_eq!(rt.observe(&agent, 1), Observed::NotKnown, "a young record before the start");
        assert!(!lock(&rt.pauses).contains_key(&(agent.clone(), 1)), "its pause went");
    }

    /// Looks that could not identify the harness each arrange their retry, and do not lengthen
    /// the pause of the next look that sees the recorded harness run: it starts at the first.
    #[test]
    fn uncertain_looks_leave_the_running_pause_at_its_first() {
        // The pauses alone: a look through `observe` takes the instance lock, which a fork in
        // another test of this binary may hold until its exec (macOS), and answers otherwise.
        let data = tempfile::tempdir().unwrap();
        let (rt, _h) = runtime(data.path(), vec!["/usr/bin/true".into()]);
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
        let (rt, h) = runtime(data.path(), vec!["/usr/bin/true".into()]);
        let agent = AgentId::new();
        let dir = rt.dir(&agent);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let held = lock::try_once(&dir).unwrap();
        NO_THREADS.with(|n| n.set(true));
        let seen = rt.observe(&agent, 1);
        NO_THREADS.with(|n| n.set(false));
        assert_eq!(seen, Observed::NotKnown);
        assert!(lock(&rt.waiting).is_empty(), "no thread waits on the lock: no mark says one does");
        assert!(h.look_pending(&agent), "the next look is arranged");
        drop(held);
    }
}
