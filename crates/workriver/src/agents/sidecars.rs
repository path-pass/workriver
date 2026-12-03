//! The daemon's real agent runtime (sidecar.md 14.1.1): sidecars as child processes of this
//! daemon, each over its WebSocket. It starts a sidecar (2.2) and ends the child it holds
//! (12.1), looks at what the machine shows of a generation with no connection (2.6), reads a
//! dead generation's file through the sidecar crate's reader, and holds the connections the
//! entry attaches (3.1, 3.6). It never waits for another process in a call, and it sends no
//! signal but the `kill` of its own child (6.5 is N2.3's). Its sweep only reports that it
//! failed (N2.3 builds it).
//!
//! What comes back goes into the daemon's one queue through [`Handle`]: a child's exit, a
//! sweep's end, a look it owes after answering `NotKnown`, and every frame of a connection
//! as the entry authenticated it.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::ffi::CString;
use std::fs::{DirBuilder, File, OpenOptions};
use std::future::Future;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use workriver_sidecar::process;

use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{Notify, mpsc};
use workriver_sidecar::file::{Evidence, Notices, Reader};
use workriver_sidecar::host::lock;
use workriver_sidecar::launch::{self as wl, HarnessFile};
use workriver_sidecar::protocol::{Decoded, FromDaemon, PROTOCOL, ToDaemon};

use super::runtime::{ActionId, ChildId, Conn, Event, Fail, Killed, Launch, Observed, Runtime, SweepTarget, Swept};
use super::daemon::Handle;
use crate::access::Role;
use crate::ids::AgentId;
use crate::projects::Approvals;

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
    /// The login shell's PATH (2.1, [`login_path`]).
    pub path: String,
    /// The machine's tag for the marker (6.2).
    pub tag: String,
    /// The command line that starts a sidecar; the instance directory is its last argument.
    /// In the product: this executable, `host`, `--dir`.
    pub command: Vec<OsString>,
    pub bounds: Bounds,
}

/// `sidecar.log` is moved aside when it is over this (2.2).
const LOG_MOST: u64 = 10 * 1024 * 1024;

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

/// One connection's way out: its buffer, and its end.
struct Line {
    out: mpsc::Sender<FromDaemon>,
    /// Cut at once (a buffer that overflowed).
    end: Arc<Notify>,
    /// Ended in order (a hang-up): the reader stops (3.1).
    order: Arc<Notify>,
    /// Ended in order: the writer's 2 s to write out start (3.1), whatever the reader does.
    write_out: Arc<Notify>,
}

impl Line {
    /// Ended in order, from now: the reader stops, the writer's bound starts.
    fn order(&self) {
        self.order.notify_one();
        self.write_out.notify_one();
    }
}

/// A connection's one end, whatever ends it, a panic among it (3.1): when it goes, the line
/// goes, the writer is cut and `Disconnected` is told, once. An ordered write-out runs before.
struct Ended<'a> {
    rt: &'a Sidecars,
    conn: Conn,
    writer: tokio::task::AbortHandle,
}

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        lock(&self.rt.conns).remove(&self.conn);
        self.writer.abort();
        self.rt.queue.put(Event::Disconnected { conn: self.conn });
    }
}

/// How a connection's reader stopped.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    /// Cut: the writer goes at once.
    Cut,
    /// Its writer ended by itself.
    Written,
    /// Ended in order, or by the peer, a bound or a refusal: the writer writes what is left,
    /// then the close, within [`WRITE_OUT`].
    WriteOut,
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
}

/// The children held, by agent and generation.
type Children = HashMap<(AgentId, u32), Arc<Held>>;

/// A connection's writer is given this long to write what was published before its end, and
/// the close, before it is cut (3.1).
const WRITE_OUT: Duration = Duration::from_secs(2);

/// The login shell's PATH is read within this, the whole read (2.1).
const LOGIN_WITHIN: Duration = Duration::from_secs(5);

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

/// The directory at `path`, made with mode 700 if it is not there, opened without following
/// a link, and only if it is a directory of this account; its mode made 700 through that
/// handle (2.2). Nothing is changed in a path that is not such a directory.
fn private_dir(path: &Path) -> Result<File, String> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("{} cannot be made: {e}", path.display())),
    }
    let d = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
        .map_err(|e| format!("{} is not a directory that can be opened as itself (a link is not followed): {e}", path.display()))?;
    let m = d.metadata().map_err(|e| format!("{} cannot be read: {e}", path.display()))?;
    // SAFETY: geteuid has no arguments or failure mode.
    if !m.is_dir() || m.uid() != unsafe { libc::geteuid() } {
        return Err(format!("{} is not a directory of this account", path.display()));
    }
    if m.mode() & 0o777 != 0o700 {
        d.set_permissions(std::fs::Permissions::from_mode(0o700)).map_err(|e| format!("{} cannot be made private: {e}", path.display()))?;
    }
    Ok(d)
}

fn c_name(name: &str) -> std::io::Result<CString> {
    CString::new(name).map_err(|_| std::io::Error::other("a name with a NUL"))
}

/// `name` in the directory `dir`, opened with `flags`, never through a link and never with a
/// wait (2.2): only a regular file is given back, blocking as files do.
fn open_in(dir: &File, name: &str, flags: libc::c_int) -> std::io::Result<File> {
    let n = c_name(name)?;
    // SAFETY: a valid directory descriptor and a NUL-terminated name; the descriptor returned
    // is owned by the File made of it.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), n.as_ptr(), flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK, 0o600 as libc::c_uint) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `fd` was just opened and is owned by no one else.
    let f = unsafe { File::from_raw_fd(fd) };
    if !f.metadata()?.is_file() {
        return Err(std::io::Error::other(format!("{name} is not a regular file")));
    }
    // SAFETY: fcntl on the descriptor just opened: the flags it has, without O_NONBLOCK.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(f)
}

/// Removes `name` from `dir` (a link itself, never what it names); not there is no error.
fn unlink_in(dir: &File, name: &str) -> std::io::Result<()> {
    let n = c_name(name)?;
    // SAFETY: a valid directory descriptor and a NUL-terminated name.
    if unsafe { libc::unlinkat(dir.as_raw_fd(), n.as_ptr(), 0) } == 0 {
        return Ok(());
    }
    let e = std::io::Error::last_os_error();
    if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }
}

fn rename_in(dir: &File, from: &str, to: &str) -> std::io::Result<()> {
    let (f, t) = (c_name(from)?, c_name(to)?);
    // SAFETY: valid directory descriptors and NUL-terminated names.
    if unsafe { libc::renameat(dir.as_raw_fd(), f.as_ptr(), dir.as_raw_fd(), t.as_ptr()) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn role(r: Role) -> &'static str {
    match r {
        Role::Manager => "manager",
        Role::Teamlead => "teamlead",
        Role::Worker => "worker",
    }
}

fn approvals(a: Approvals) -> &'static str {
    match a {
        Approvals::Ask => "ask",
        Approvals::Auto => "auto",
    }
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
/// not by a successful exit.
fn watch(mut child: std::process::Child, held: &Held) -> Option<String> {
    let mut reaped = None;
    loop {
        // SAFETY: waits for one child of this process without reaping it.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::waitid(libc::P_PID, held.pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT) };
        if r == 0 {
            if !matches!(info.si_code, libc::CLD_STOPPED | libc::CLD_CONTINUED | libc::CLD_TRAPPED) {
                break;
            }
            // macOS reports a stop or a continue here too, though only `WEXITED` was asked: a
            // stopped child has not exited, and is still the one to kill. The report is taken
            // by a wait that asks for no exit, or it comes back at once; under the lock `kill`
            // takes, in case that wait reaps after all.
            let mut exited = lock(&held.exited);
            let mut taken: libc::siginfo_t = unsafe { std::mem::zeroed() };
            // SAFETY: as above; it asks for no exit and does not block.
            unsafe { libc::waitid(libc::P_PID, held.pid as libc::id_t, &mut taken, libc::WSTOPPED | libc::WCONTINUED | libc::WNOHANG) };
            if matches!(taken.si_code, libc::CLD_EXITED | libc::CLD_KILLED | libc::CLD_DUMPED) {
                *exited = true;
                // SAFETY: `taken` was filled by `waitid` for a child's exit.
                reaped = Some((taken.si_code, unsafe { taken.si_status() }));
                break;
            }
            continue;
        }
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            break;
        }
    }
    *lock(&held.exited) = true;
    match reaped {
        Some((libc::CLD_EXITED, 0)) => None,
        Some((code, status)) => Some(format!("the sidecar exited: code {code}, status {status}")),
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
        }
    }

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

    fn launch_file(&self, l: &Launch, harness_path: PathBuf, dir: &File) -> Result<(), String> {
        let file = wl::Launch {
            protocol: PROTOCOL,
            agent: l.agent.to_string(),
            generation: l.generation,
            role: role(l.role).into(),
            name: l.name.clone(),
            harness: l.harness.clone(),
            harness_path,
            model: l.model.clone(),
            dir: PathBuf::from(&l.dir),
            approvals: approvals(l.approvals).into(),
            resume: l.resume.clone(),
            daemon: format!("ws://127.0.0.1:{}/api/sidecar", self.s.port),
            home: self.s.data.clone(),
            port: self.s.port,
            path: self.s.path.clone(),
            marker: self.marker(l),
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
        // A temporary file of its own, made new (whatever was left under that name, a link
        // among them, is removed, not followed), then renamed over the file.
        let tmp = format!("{}.tmp", wl::LAUNCH_FILE);
        let written = unlink_in(dir, &tmp)
            .and_then(|()| open_in(dir, &tmp, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL))
            .and_then(|mut f| f.write_all(&bytes))
            .and_then(|()| rename_in(dir, &tmp, wl::LAUNCH_FILE));
        written.map_err(|e| format!("{} cannot be written: {e}", wl::LAUNCH_FILE))
    }

    fn marker(&self, l: &Launch) -> String {
        format!("{}/{}/{}", l.agent, l.generation, self.s.tag)
    }

    /// `sidecar.log`, appended to; moved to `sidecar.log.1` first when it is over 10 MiB.
    /// Never opened through a link: one left there is removed and the log made new.
    fn log(dir: &File) -> std::io::Result<File> {
        const LOG: &str = "sidecar.log";
        let append = libc::O_WRONLY | libc::O_APPEND | libc::O_CREAT;
        let f = match open_in(dir, LOG, append) {
            Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
                unlink_in(dir, LOG)?;
                open_in(dir, LOG, append | libc::O_EXCL)?
            }
            r => r?,
        };
        if f.metadata()?.len() > LOG_MOST {
            rename_in(dir, LOG, "sidecar.log.1")?;
            return open_in(dir, LOG, append | libc::O_EXCL);
        }
        Ok(f)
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
    /// 2.2, in order, without waiting for the child.
    fn spawn(&self, l: &Launch) -> Result<ChildId, Fail> {
        reaps_its_children().map_err(Fail::Failed)?;
        let harness_path = l.harness_path.as_deref().map(PathBuf::from).filter(|p| executable(p)).ok_or(Fail::HarnessMissing)?;
        let path = self.dir(&l.agent);
        let dir = private_dir(&self.s.data.join("agents")).and_then(|_| private_dir(&path)).map_err(|e| Fail::Failed(format!("the instance directory: {e}")))?;
        self.launch_file(l, harness_path, &dir).map_err(Fail::Failed)?;
        let log = Sidecars::log(&dir).map_err(|e| Fail::Failed(format!("sidecar.log cannot be opened: {e}")))?;
        let errors = log.try_clone().map_err(|e| Fail::Failed(format!("sidecar.log cannot be opened: {e}")))?;
        let (program, args) = self.s.command.split_first().ok_or_else(|| Fail::Failed("no command line starts a sidecar".into()))?;
        let watcher = self.watcher(l.agent.clone(), l.generation).map_err(Fail::Failed)?;
        let mut c = Command::new(program);
        c.args(args)
            .arg(&path)
            .env(wl::SIDECAR_TOKEN, &l.sidecar_token)
            .env(wl::AGENT_TOKEN, &l.agent_token)
            .env(wl::MARKER, self.marker(l))
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(errors);
        let mut streams = process::StandardStreams::new().map_err(|e| Fail::Failed(format!("the descriptors a sidecar must not inherit cannot be listed: {e}")))?;
        // SAFETY: `setsid`, `proc_pidinfo` and `fcntl` are system calls and nothing is
        // allocated between fork and exec (the list's room was made above); the child leads a
        // session of its own (2.2) and inherits only its standard streams.
        unsafe {
            c.pre_exec(move || {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                streams.apply()
            });
        }
        let child = c.spawn().map_err(|e| Fail::Failed(format!("the sidecar cannot be started: {e}")))?;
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
        let mut conns = lock(&self.conns);
        let Some(line) = conns.get(&to) else { return false };
        match line.out.try_send(frame) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => {
                // A sidecar that does not take what it is sent: its connection is dropped (3.1),
                // and gone from here at once, so no later frame is taken for it while its task
                // ends.
                tracing::warn!(?to, "a sidecar's buffer is full; its connection is ended");
                line.end.notify_one();
                conns.remove(&to);
                false
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        }
    }

    /// Ended in order: its line goes, so its writer writes what was published before (a
    /// refusal among it), then the close; its reader stops at once and gives the writer
    /// [`WRITE_OUT`] from now, then cuts it (3.1, 3.2).
    fn hang_up(&self, conn: Conn) {
        if let Some(line) = lock(&self.conns).remove(&conn) {
            line.order();
        }
    }

    fn hang_up_all(&self) {
        for (_, line) in lock(&self.conns).drain() {
            line.order();
        }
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
        if lock(&self.children).get(&key).is_some_and(|h| !*lock(&h.exited)) {
            // Its child runs: the exit is the event.
            fresh();
            return Observed::NotKnown;
        }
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
        let _held = match lock::try_once(&dir) {
            Ok(l) => l,
            Err(lock::Refused::Held) => {
                fresh();
                self.wait_lock(agent, generation, dir);
                return Observed::NotKnown;
            }
            Err(lock::Refused::Directory(e)) => return not_known(&e),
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
        let Some((pid, start)) = h.identity() else {
            return not_known(&format!("{} names a process it does not identify whole", wl::HARNESS_FILE));
        };
        match process::running(pid, start) {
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

    /// The sweep is N2.3's: this one ends at once, `failed` (sidecar.md 12.2).
    fn sweep(&self, action: &ActionId, target: &SweepTarget) {
        let of = match target {
            SweepTarget::Marker { agent, generation } => Some((agent.clone(), *generation)),
            SweepTarget::Processes(_) => None,
        };
        self.queue.put(Event::Swept(Swept { of, action: action.clone(), outcome: Vec::new(), failed: Some("the sweep is not built in this version".into()) }));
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

impl Sidecars {
    /// One connection, from the upgrade to its end (3.1, 3.6): its number from one counter of
    /// the process; a reader that puts each authenticated frame in the queue against the
    /// connection's share, `hello` first within its bound; a writer of what `publish` gave,
    /// through the buffer, with its pings; the silence bound. Its end is `Disconnected`.
    async fn connection(&self, socket: WebSocket, authenticate: Authenticate) {
        let b = self.s.bounds;
        let conn = Conn(self.next_conn.fetch_add(1, Ordering::SeqCst));
        let (out, mut rx) = mpsc::channel::<FromDaemon>(b.buffer.max(1));
        let (end, order, write_out) = (Arc::new(Notify::new()), Arc::new(Notify::new()), Arc::new(Notify::new()));
        lock(&self.conns).insert(conn, Line { out, end: Arc::clone(&end), order: Arc::clone(&order), write_out: Arc::clone(&write_out) });
        let (mut sink, mut stream) = socket.split();
        // The writer: what `publish` gave, in order, with its pings. When the line goes (the
        // connection is ended in order) it writes what is left, then the close, and ends;
        // from the moment the end is ordered it has [`WRITE_OUT`] for that, then it stops,
        // whatever the reader is doing.
        let bound = Arc::clone(&write_out);
        let mut writer = tokio::spawn(async move {
            let write = async move {
                let mut ping = tokio::time::interval(b.ping);
                ping.tick().await;
                loop {
                    tokio::select! {
                        f = rx.recv() => match f {
                            Some(f) => if sink.send(Message::Text(f.encode().into())).await.is_err() { return },
                            None => break,
                        },
                        _ = ping.tick() => if sink.send(Message::Ping(Default::default())).await.is_err() { return },
                    }
                }
                let _ = sink.close().await;
            };
            tokio::pin!(write);
            tokio::select! {
                () = &mut write => {}
                () = bound.notified() => {
                    if tokio::time::timeout(WRITE_OUT, &mut write).await.is_err() {
                        tracing::info!(?conn, "a sidecar's connection could not be written out within its bound: cut");
                    }
                }
            }
        });
        let authenticate = Arc::new(authenticate);
        let ended = Ended { rt: self, conn, writer: writer.abort_handle() };
        let first_by = Instant::now() + b.first;
        let mut hello = false;
        let how = loop {
            let bound = if hello { b.silence } else { first_by.saturating_duration_since(Instant::now()) };
            // An end comes before a frame that is there at the same moment: nothing of a
            // connection that is ended is read after it.
            let next = tokio::select! {
                biased;
                () = end.notified() => break How::Cut,
                () = order.notified() => break How::WriteOut,
                _ = &mut writer => break How::Written,
                m = tokio::time::timeout(bound, stream.next()) => m,
            };
            let msg = match next {
                Err(_) => {
                    tracing::info!(?conn, hello, "a sidecar's connection is closed: nothing came within its bound");
                    break How::WriteOut;
                }
                Ok(None) => break How::WriteOut,
                Ok(Some(Err(e))) => {
                    tracing::info!(?conn, error = %e, "a sidecar's connection failed");
                    break How::WriteOut;
                }
                Ok(Some(Ok(m))) => m,
            };
            let text = match msg {
                Message::Text(t) => t,
                Message::Close(_) => break How::WriteOut,
                Message::Binary(_) => {
                    tracing::info!(?conn, "a binary frame from a sidecar: its connection is closed");
                    break How::WriteOut;
                }
                // A ping or a pong: something was received.
                _ => continue,
            };
            let frame = ToDaemon::decode(text.as_str());
            if !hello && !matches!(frame, Decoded::Known(ToDaemon::Hello(_))) {
                tracing::info!(?conn, "a sidecar's first frame is not hello: its connection is closed");
                break How::WriteOut;
            }
            // Judged off this task (it reads the store), so that an end is not held up by it;
            // what it gives after the end is dropped. A panic in it is this task's.
            let judge = Arc::clone(&authenticate);
            let judged = tokio::task::spawn_blocking(move || judge(conn, frame));
            let judged = tokio::select! {
                biased;
                () = end.notified() => break How::Cut,
                () = order.notified() => break How::WriteOut,
                j = judged => j,
            };
            let judged = match judged {
                Ok(r) => r,
                Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
                Err(e) => {
                    tracing::warn!(?conn, error = %e, "a sidecar's frame could not be judged: its connection is ended");
                    break How::WriteOut;
                }
            };
            match judged {
                Ok(event) => {
                    if let Event::Connected { agent, generation, .. } = &event {
                        // Bound: its next repeated look starts again at the first pause (2.6).
                        lock(&self.pauses).remove(&(agent.clone(), *generation));
                    }
                    hello = true;
                    // Waiting for room in the queue does not hold the connection's end up.
                    tokio::select! {
                        biased;
                        () = end.notified() => break How::Cut,
                        () = order.notified() => break How::WriteOut,
                        _ = &mut writer => break How::Written,
                        () = self.queue.tell(event) => {}
                    }
                }
                Err(why) => {
                    tracing::info!(?conn, why, "a sidecar's frame is refused: its connection is ended");
                    break How::WriteOut;
                }
            }
        };
        if how == How::WriteOut {
            // Its line goes (a hang-up took it already, and started the writer's bound then):
            // the writer writes what is left, then the close, within its bound, and stops.
            if let Some(line) = lock(&self.conns).remove(&conn) {
                line.order();
            }
            let _ = (&mut writer).await;
        }
        drop(ended);
    }
}

/// The user's login shell's PATH, read once (sidecar.md 2.1): `$SHELL -l -c` printing it
/// between two marker lines, at most 64 KiB, within 5 s. On any failure, this process's own,
/// with a log line.
pub fn login_path() -> String {
    let own = std::env::var("PATH").unwrap_or_default();
    let read = || -> Result<String, String> {
        let shell = std::env::var_os("SHELL").ok_or_else(|| "SHELL is not set".to_string())?;
        login_path_of(Path::new(&shell))
    };
    match read() {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(error = e, "the login shell's PATH is not read; the daemon's own is used");
            own
        }
    }
}

/// The PATH login shell `shell` prints, as [`login_path`] reads it: between both markers, at
/// most 64 KiB, the shell's exit a success, all within 5 s; why not, on any failure (2.1).
pub fn login_path_of(shell: &Path) -> Result<String, String> {
    const MARK: &str = "\n__workriver_path__\n";
    const MOST: usize = 64 * 1024;
    let until = Instant::now() + LOGIN_WITHIN;
    let mut child = Command::new(shell)
        .args(["-l", "-c", "printf '\n__workriver_path__\n%s\n__workriver_path__\n' \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let ended = |child: &mut std::process::Child, why: String| {
        let _ = child.kill();
        let _ = child.wait();
        Err(why)
    };
    let Some(mut out) = child.stdout.take() else { return ended(&mut child, "no output".into()) };
    // The reader stops at the second marker: a process the shell left behind may hold the
    // output open for longer, and is not waited for.
    let (tx, rx) = std::sync::mpsc::channel();
    let reading = std::thread::Builder::new().name("login-path".into()).spawn(move || {
        let (mut buf, mut chunk) = (Vec::new(), [0u8; 4096]);
        while buf.len() < MOST {
            match out.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
            if String::from_utf8_lossy(&buf).matches(MARK).count() >= 2 {
                break;
            }
        }
        buf.truncate(MOST);
        let _ = tx.send(buf);
    });
    if let Err(e) = reading {
        return ended(&mut child, format!("the reader cannot start: {e}"));
    }
    let text = match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(_) => return ended(&mut child, "the login shell did not answer within 5 s".into()),
    };
    let parts: Vec<&str> = text.split(MARK).collect();
    let Some(path) = parts.get(1).filter(|p| parts.len() >= 3 && !p.is_empty()) else {
        return ended(&mut child, "the login shell printed no PATH between two markers".into());
    };
    let path = (*path).to_owned();
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(path),
            Ok(Some(s)) => return Err(format!("the login shell failed: {s}")),
            Ok(None) if Instant::now() >= until => return ended(&mut child, "the login shell did not exit within 5 s".into()),
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return ended(&mut child, e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{Fresh, ProjectId};

    fn runtime(data: &Path, command: Vec<OsString>) -> (Sidecars, Handle) {
        let h = Handle::new();
        let s = Settings { data: data.to_owned(), port: 0, path: String::new(), tag: "test".into(), command, bounds: Bounds::default() };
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
