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
use std::fs::{File, OpenOptions};
use std::future::Future;
use std::io::Read;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{Notify, mpsc};
use workriver_sidecar::file::{Evidence, Notices, Reader};
use workriver_sidecar::host::lock;
use workriver_sidecar::launch::{self as wl, HarnessFile};
use workriver_sidecar::protocol::{Decoded, FromDaemon, PROTOCOL, ToDaemon};

use super::runtime::{ActionId, ChildId, Conn, Event, Fail, Launch, Observed, Runtime, SweepTarget, Swept};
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
    end: Arc<Notify>,
}

/// The real runtime.
pub struct Sidecars {
    s: Settings,
    queue: Handle,
    children: Mutex<HashMap<(AgentId, u32), Arc<Held>>>,
    next_child: AtomicU64,
    conns: Mutex<HashMap<Conn, Line>>,
    next_conn: AtomicU64,
    /// The generations a thread waits on the instance lock of (2.6: a sidecar not this
    /// daemon's child).
    waiting: Arc<Mutex<HashSet<(AgentId, u32)>>>,
    /// Per generation, the pause of its next repeated look, and whether a look of its own is
    /// pending.
    looks: Arc<Mutex<Looks>>,
}

/// Per generation: the pause of its next repeated look, and whether one is pending.
type Looks = HashMap<(AgentId, u32), (Duration, bool)>;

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

fn executable(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

impl Sidecars {
    /// The runtime, sending into the queue `queue`.
    pub fn new(s: Settings, queue: Handle) -> Sidecars {
        Sidecars {
            s,
            queue,
            children: Mutex::default(),
            next_child: AtomicU64::new(1),
            conns: Mutex::default(),
            next_conn: AtomicU64::new(1),
            waiting: Arc::default(),
            looks: Arc::default(),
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

    /// The connections it holds now, bound or not.
    pub fn connections(&self) -> usize {
        lock(&self.conns).len()
    }

    fn launch_file(&self, l: &Launch, harness_path: PathBuf, dir: &Path) -> Result<(), String> {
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
        let tmp = dir.join(format!("{}.tmp", wl::LAUNCH_FILE));
        std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, dir.join(wl::LAUNCH_FILE))).map_err(|e| format!("{} cannot be written: {e}", wl::LAUNCH_FILE))
    }

    fn marker(&self, l: &Launch) -> String {
        format!("{}/{}/{}", l.agent, l.generation, self.s.tag)
    }

    /// `sidecar.log`, appended to; moved to `sidecar.log.1` first when it is over 10 MiB.
    fn log(dir: &Path) -> std::io::Result<File> {
        let path = dir.join("sidecar.log");
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_MOST) {
            std::fs::rename(&path, dir.join("sidecar.log.1"))?;
        }
        OpenOptions::new().create(true).append(true).mode(0o600).open(path)
    }

    /// A thread that sees the child's exit, marks it under the lock `kill` takes, reaps it and
    /// sends `ChildExited`.
    fn wait_for(&self, mut child: std::process::Child, held: Arc<Held>, agent: AgentId, generation: u32) {
        let queue = self.queue.clone();
        let spawned = std::thread::Builder::new().name("sidecar-child".into()).spawn(move || {
            let mut reaped = None;
            loop {
                // SAFETY: waits for one child of this process without reaping it.
                let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
                let r = unsafe { libc::waitid(libc::P_PID, held.pid as libc::id_t, &mut info, libc::WEXITED | libc::WNOWAIT) };
                if r == 0 {
                    if !matches!(info.si_code, libc::CLD_STOPPED | libc::CLD_CONTINUED | libc::CLD_TRAPPED) {
                        break;
                    }
                    // macOS reports a stop or a continue here too, though only `WEXITED` was
                    // asked: a stopped child has not exited, and is still the one to kill. The
                    // report is taken by a wait that asks for no exit, or it comes back at
                    // once; under the lock `kill` takes, in case that wait reaps after all.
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
            let error = match reaped {
                Some((libc::CLD_EXITED, 0)) => None,
                Some((code, status)) => Some(format!("the sidecar exited: code {code}, status {status}")),
                None => match child.wait() {
                    Ok(s) if s.success() => None,
                    Ok(s) => Some(format!("the sidecar exited: {s}")),
                    Err(e) => Some(format!("the sidecar's exit cannot be read: {e}")),
                },
            };
            queue.put(Event::ChildExited { agent, child: held.child, generation, error });
        });
        if let Err(e) = spawned {
            tracing::error!(error = %e, "the thread that waits for a sidecar child cannot start");
        }
    }

    /// Look at this agent again after `after`: one look of its own pending per generation.
    fn look_after(&self, agent: &AgentId, generation: u32, after: Duration) {
        let key = (agent.clone(), generation);
        {
            let mut looks = lock(&self.looks);
            let e = looks.entry(key.clone()).or_insert((self.s.bounds.look_first, false));
            if e.1 {
                return;
            }
            e.1 = true;
        }
        let (queue, looks, agent) = (self.queue.clone(), Arc::clone(&self.looks), agent.clone());
        let spawned = std::thread::Builder::new().name("sidecar-look".into()).spawn(move || {
            std::thread::sleep(after);
            if let Some(e) = lock(&looks).get_mut(&key) {
                e.1 = false;
            }
            queue.put(Event::Look { agent });
        });
        if let Err(e) = spawned {
            tracing::error!(error = %e, "the thread of a look cannot start");
        }
    }

    /// The repeat of 2.6 while a recorded harness runs: 250 ms doubling to 5 s.
    fn look_again(&self, agent: &AgentId, generation: u32) {
        let after = {
            let mut looks = lock(&self.looks);
            let e = looks.entry((agent.clone(), generation)).or_insert((self.s.bounds.look_first, false));
            if e.1 {
                return;
            }
            let now = e.0;
            e.0 = (e.0 * 2).min(self.s.bounds.look_most);
            now
        };
        self.look_after(agent, generation, after);
    }

    /// One thread per generation blocked on the instance lock of a sidecar that is not this
    /// daemon's child: when it is gone the lock comes free, the thread lets it go at once, and
    /// the look follows (2.6).
    fn wait_lock(&self, agent: &AgentId, generation: u32, dir: PathBuf) {
        let key = (agent.clone(), generation);
        if !lock(&self.waiting).insert(key.clone()) {
            return;
        }
        let (queue, waiting, agent) = (self.queue.clone(), Arc::clone(&self.waiting), agent.clone());
        let spawned = std::thread::Builder::new().name("sidecar-lock".into()).spawn(move || {
            match lock::wait(&dir) {
                Ok(l) => drop(l),
                Err(e) => tracing::warn!(dir = %dir.display(), error = ?e, "the wait for an instance lock failed"),
            }
            lock(&waiting).remove(&key);
            queue.put(Event::Look { agent });
        });
        if let Err(e) = spawned {
            tracing::error!(error = %e, "the thread that waits for an instance lock cannot start");
        }
    }
}

impl Runtime for Sidecars {
    /// 2.2, in order, without waiting for the child.
    fn spawn(&self, l: &Launch) -> Result<ChildId, Fail> {
        let harness_path = l.harness_path.as_deref().map(PathBuf::from).filter(|p| executable(p)).ok_or(Fail::HarnessMissing)?;
        let dir = self.dir(&l.agent);
        std::fs::create_dir_all(&dir).and_then(|()| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))).map_err(|e| Fail::Failed(format!("the instance directory cannot be made: {e}")))?;
        self.launch_file(l, harness_path, &dir).map_err(Fail::Failed)?;
        let log = Sidecars::log(&dir).map_err(|e| Fail::Failed(format!("sidecar.log cannot be opened: {e}")))?;
        let errors = log.try_clone().map_err(|e| Fail::Failed(format!("sidecar.log cannot be opened: {e}")))?;
        let (program, args) = self.s.command.split_first().ok_or_else(|| Fail::Failed("no command line starts a sidecar".into()))?;
        let mut c = Command::new(program);
        c.args(args)
            .arg(&dir)
            .env(wl::SIDECAR_TOKEN, &l.sidecar_token)
            .env(wl::AGENT_TOKEN, &l.agent_token)
            .env(wl::MARKER, self.marker(l))
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(errors);
        // SAFETY: `setsid` is async-signal-safe; the child leads a session of its own (2.2).
        unsafe {
            c.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
        let child = c.spawn().map_err(|e| Fail::Failed(format!("the sidecar cannot be started: {e}")))?;
        let id = ChildId(self.next_child.fetch_add(1, Ordering::SeqCst));
        let held = Arc::new(Held { pid: child.id() as i32, child: id, exited: Mutex::new(false) });
        lock(&self.children).insert((l.agent.clone(), l.generation), Arc::clone(&held));
        lock(&self.looks).remove(&(l.agent.clone(), l.generation));
        self.wait_for(child, held, l.agent.clone(), l.generation);
        Ok(id)
    }

    fn kill(&self, agent: &AgentId, generation: u32) {
        let Some(h) = lock(&self.children).get(&(agent.clone(), generation)).cloned() else { return };
        let exited = lock(&h.exited);
        if !*exited {
            // SAFETY: the child is not reaped while `exited` is false and this lock is held.
            unsafe { libc::kill(h.pid, libc::SIGKILL) };
        }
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

    fn hang_up(&self, conn: Conn) {
        if let Some(line) = lock(&self.conns).get(&conn) {
            line.end.notify_one();
        }
    }

    fn hang_up_all(&self) {
        for line in lock(&self.conns).values() {
            line.end.notify_one();
        }
    }

    /// 2.6's table, and the look it owes with each `NotKnown`.
    fn observe(&self, agent: &AgentId, generation: u32) -> Observed {
        let key = (agent.clone(), generation);
        if lock(&self.children).get(&key).is_some_and(|h| !*lock(&h.exited)) {
            // Its child runs: the exit is the event.
            return Observed::NotKnown;
        }
        let dir = self.dir(agent);
        if !dir.exists() {
            return Observed::Dead;
        }
        match lock::try_once(&dir) {
            Ok(l) => drop(l),
            Err(lock::Refused::Held) => {
                self.wait_lock(agent, generation, dir);
                return Observed::NotKnown;
            }
            Err(lock::Refused::Directory(e)) => {
                tracing::warn!(agent = %agent, error = e, "the instance lock cannot be tried; looked at again");
                self.look_again(agent, generation);
                return Observed::NotKnown;
            }
        }
        let dead = || {
            lock(&self.looks).remove(&(agent.clone(), generation));
            Observed::Dead
        };
        match HarnessFile::read(&dir) {
            Some(h) if h.generation == generation => match (h.pid, h.start) {
                (Some(pid), Some(start)) => {
                    if workriver_sidecar::process::start(pid) == Some(start) {
                        self.look_again(agent, generation);
                        Observed::NotKnown
                    } else {
                        dead()
                    }
                }
                _ => {
                    let age = std::fs::metadata(dir.join(wl::HARNESS_FILE)).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).unwrap_or_default();
                    if age < self.s.bounds.young {
                        self.look_after(agent, generation, self.s.bounds.young - age);
                        Observed::NotKnown
                    } else {
                        dead()
                    }
                }
            },
            _ => dead(),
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
        let end = Arc::new(Notify::new());
        lock(&self.conns).insert(conn, Line { out, end: Arc::clone(&end) });
        let (mut sink, mut stream) = socket.split();
        let writer = tokio::spawn(async move {
            let mut ping = tokio::time::interval(b.ping);
            ping.tick().await;
            loop {
                tokio::select! {
                    f = rx.recv() => match f {
                        Some(f) => if sink.send(Message::Text(f.encode().into())).await.is_err() { break },
                        None => break,
                    },
                    _ = ping.tick() => if sink.send(Message::Ping(Default::default())).await.is_err() { break },
                }
            }
            let _ = sink.close().await;
        });
        let first_by = Instant::now() + b.first;
        let mut hello = false;
        loop {
            let bound = if hello { b.silence } else { first_by.saturating_duration_since(Instant::now()) };
            let next = tokio::select! {
                m = tokio::time::timeout(bound, stream.next()) => m,
                () = end.notified() => break,
            };
            let msg = match next {
                Err(_) => {
                    tracing::info!(?conn, hello, "a sidecar's connection is closed: nothing came within its bound");
                    break;
                }
                Ok(None) => break,
                Ok(Some(Err(e))) => {
                    tracing::info!(?conn, error = %e, "a sidecar's connection failed");
                    break;
                }
                Ok(Some(Ok(m))) => m,
            };
            let text = match msg {
                Message::Text(t) => t,
                Message::Close(_) => break,
                Message::Binary(_) => {
                    tracing::info!(?conn, "a binary frame from a sidecar: its connection is closed");
                    break;
                }
                // A ping or a pong: something was received.
                _ => continue,
            };
            let frame = ToDaemon::decode(text.as_str());
            if !hello && !matches!(frame, Decoded::Known(ToDaemon::Hello(_))) {
                tracing::info!(?conn, "a sidecar's first frame is not hello: its connection is closed");
                break;
            }
            match authenticate(conn, frame) {
                Ok(event) => {
                    hello = true;
                    self.queue.tell(event).await;
                }
                Err(why) => {
                    tracing::info!(?conn, why, "a sidecar's frame is refused: its connection is ended");
                    break;
                }
            }
        }
        lock(&self.conns).remove(&conn);
        writer.abort();
        self.queue.put(Event::Disconnected { conn });
    }
}

/// The user's login shell's PATH, read once (sidecar.md 2.1): `$SHELL -l -c` printing it
/// between two marker lines, at most 64 KiB, within 5 s. On any failure, this process's own,
/// with a log line.
pub fn login_path() -> String {
    let own = std::env::var("PATH").unwrap_or_default();
    let read = || -> Result<String, String> {
        let shell = std::env::var("SHELL").map_err(|_| "SHELL is not set".to_string())?;
        let mut child = Command::new(shell)
            .args(["-l", "-c", "printf '\n__workriver_path__\n%s\n__workriver_path__\n' \"$PATH\""])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut out = child.stdout.take().ok_or("no output")?;
        let reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = (&mut out).take(64 * 1024).read_to_end(&mut buf);
            buf
        });
        let until = Instant::now() + Duration::from_secs(5);
        while child.try_wait().map_err(|e| e.to_string())?.is_none() {
            if Instant::now() >= until {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the login shell did not answer within 5 s".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let text = String::from_utf8_lossy(&reader.join().map_err(|_| "the reader panicked")?).into_owned();
        let mut parts = text.split("\n__workriver_path__\n");
        parts.next();
        parts.next().map(str::to_owned).filter(|p| !p.is_empty()).ok_or_else(|| "the login shell printed no PATH".into())
    };
    match read() {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(error = e, "the login shell's PATH is not read; the daemon's own is used");
            own
        }
    }
}
