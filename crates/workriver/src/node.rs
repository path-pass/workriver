//! `node` (code.md 4.3): assembly only, no decision and no recovery logic. In this order
//! (sidecar.md 14.1.1): `<data>/lock` (2.1: a second daemon on that directory says so and
//! stops), and the daemon's identity written into it (2.1, 6.0 A2); the store; this start's
//! instance secret; what its caller does before the port is listened on
//! ([`Settings::before_listening`]: the user's token file, the end of an earlier start's
//! sessions);
//! the listener, bound once (port 0 too: nothing listens before the credential exists, and a
//! daemon that cannot have its port starts nothing that could act); the queue's handle; the
//! runtime, made by its caller's function from that handle and the port bound (`node` has no
//! default runtime); the store's change notice into the handle; the
//! consumer's thread; then `http` serves (frames that come before the consumer takes them
//! wait in the queue). A stop closes the listener and joins the thread; no child is
//! signalled. What `agents` and `work` need of modules not built yet (`inputs`) is its
//! caller's too, until they exist ([`Unbuilt`]).
//!
//! The process that runs it is not built in this slice: `main.rs` is still the present
//! system, and only tests start a node. At the cutover the sidecar's executable is a hidden
//! subcommand of the one binary, `workriver host --dir <dir>`, which calls
//! `workriver_sidecar::host::run` with the adapters' table (sidecar.md 14.1.1).

use std::fs::File;
use std::io::Read;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow};
use workriver_chat::{Chat, Reader, TeamOf};
use workriver_store::{Schema, Sqlite, Table, Version};

use crate::access;
use crate::agents::sidecars::Attach;
use crate::agents::{self, AccessFacts, AgentThings, Agents, Daemon, Handle, Others, Runtime, Timings};
use crate::delivery::{self, Deliveries};
use crate::ids::MachineId;
use crate::projects::{self, Here};
use crate::merges::Merges;
use crate::work::{self, Work};

/// Where and how it runs.
pub struct Settings {
    /// The data directory: its lock, the store `workriver.sqlite`, the agents' directories.
    pub data: PathBuf,
    /// The local listener's port, on 127.0.0.1; 0 for one the system gives at the bind.
    pub port: u16,
    pub me: MachineId,
    pub timings: Timings,
    /// Called with the store once it is open and before the port is listened on, with this
    /// start's instance secret: an error ends the open having listened on nothing (page.md
    /// 21.2 rule 2, point 3).
    pub before_listening: Option<BeforeListening>,
}

/// What [`Settings::before_listening`] holds.
pub type BeforeListening = Box<dyn FnOnce(&'static Sqlite, &Instance) -> anyhow::Result<()>>;

/// This start of the daemon (page.md 21.2 rule 2, who receives the user's credential): a
/// secret made under the data directory's lock at each start, 64 hex digits. The entry proves
/// it to the command line ([`crate::http::session::proof`]); it is never sent.
#[derive(Clone)]
pub struct Instance(String);

impl Instance {
    fn new() -> Instance {
        let mut b = [0u8; 32];
        crate::ids::random(&mut b);
        Instance(crate::ids::hex(&b))
    }

    /// The secret, for the private file the command line reads.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

/// What `agents` and `work` need of modules not built yet, given by `node`'s caller until
/// they exist.
pub struct Unbuilt {
    pub others: &'static dyn Others<Sqlite>,
    pub work: &'static dyn work::Others<Sqlite>,
    pub here: Here,
}

/// The modules' tables at schema version 1, one line a module: what each registers with the
/// store and its step. Chat's and delivery's are parts of their own ([`schema`]).
const MODULES: &[(&[Table], workriver_store::Step)] = &[
    (access::sqlite::V1, access::sqlite::v1),
    (projects::sqlite::V1, projects::sqlite::v1),
    (work::sqlite::V1, work::sqlite::v1),
    (crate::merges::sqlite::V1, crate::merges::sqlite::v1),
    (agents::sqlite::V1, agents::sqlite::v1),
    (crate::inputs::sqlite::V1, crate::inputs::sqlite::v1),
];

/// The tables the modules register at version 1.
pub fn tables() -> Vec<Table> {
    MODULES.iter().flat_map(|(t, _)| t.iter().copied()).collect()
}

/// Version 1's step of every module, in [`MODULES`]' order.
pub fn v1(conn: &workriver_store::rusqlite::Connection) -> workriver_store::rusqlite::Result<()> {
    MODULES.iter().try_for_each(|(_, step)| step(conn))
}

/// The modules' schema, built so far: each module's tables, chat's part and delivery's. A
/// caller whose stand-ins keep tables of their own gives its own schema to [`Node::start`].
pub fn schema() -> Schema {
    Schema::new(vec![Version { tables: tables(), step: v1 }])
        .and_then(|s| s.with_part(workriver_chat::sqlite::part()))
        .and_then(|s| s.with_part(delivery::sqlite::part()))
        .expect("the modules' schema is well formed")
}

/// What `node` put together, for its caller and for the entry (`http`), whose handlers call
/// the modules' functions on it: one line a module.
#[derive(Clone, Copy)]
pub struct Parts {
    pub b: &'static Sqlite,
    pub me: &'static MachineId,
    pub data: &'static Path,
    pub here: &'static Here,
    pub chat: &'static Chat<Sqlite>,
    pub agents: Agents<'static, Sqlite>,
    pub deliveries: &'static Deliveries<'static, Sqlite>,
    pub facts: &'static AccessFacts<'static, Sqlite>,
    pub work: &'static Work<'static, Sqlite>,
    pub merges: &'static Merges<'static, Sqlite>,
}

/// A daemon put together and not started: its store is open and its change notice goes into
/// the queue, and nothing reads the queue yet.
pub struct Opened {
    parts: Parts,
    handle: Handle,
    runtime: &'static Arc<dyn Attach>,
    /// Bound at the open, served at the start.
    listener: std::net::TcpListener,
    instance: Instance,
    timings: Timings,
    lock: File,
}

/// A daemon put together and running.
pub struct Node {
    parts: Parts,
    handle: Handle,
    daemon: Daemon,
    server: Option<tokio::runtime::Runtime>,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    addr: SocketAddr,
    _lock: File,
}

/// The data directory, the owner's alone (sidecar.md 2.1): made with mode 700 if it is not
/// there; one that is there is refused, before its lock or its store is opened, unless it is a
/// directory (not a link), owned by the effective user, with no group or other permission bit.
/// What is in it is not checked: the directory keeps everyone else out of it.
fn private_data(data: &Path) -> anyhow::Result<()> {
    if let Some(parent) = data.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).with_context(|| format!("the data directory's parent {} cannot be made", parent.display()))?;
    }
    use workriver_sidecar::dir::{self, Policy, Refused};
    dir::private(data, Policy::Check).map_err(|r| match r {
        // The system's error stays the source, under the words this place gives it.
        Refused::Unread(e) => anyhow::Error::new(e).context(format!("the data directory {} cannot be read", data.display())),
        Refused::Other(why) => anyhow!("the data directory {why}"),
    })?;
    Ok(())
}

/// `<data>/lock` opened and taken with one try (2.1): **the one way a data directory is
/// taken**, by the daemon and by whatever takes it before the daemon starts (the development
/// build's `claim`). Opened as every lock's file is (`host::lock::open_file`: never through a
/// link, never with a wait, a regular file, nothing made where a link points); another holder
/// is "another daemon runs".
pub fn take_lock(data: &Path) -> anyhow::Result<File> {
    let lock = workriver_sidecar::host::lock::open_file(&data.join("lock")).context("the data directory's lock cannot be opened")?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(std::fs::TryLockError::WouldBlock) => Err(anyhow!("another daemon runs on {} (or a seed writes it)", data.display())),
        Err(std::fs::TryLockError::Error(e)) => Err(anyhow::Error::new(e).context("the data directory's lock cannot be taken")),
    }
}

fn leak<T>(t: T) -> &'static T {
    // The assembly lives as long as the process that runs it (one per process in the product).
    Box::leak(Box::new(t))
}

impl Node {
    /// Puts the daemon together and starts it: [`Node::open`], then [`Opened::start`].
    pub fn start(s: Settings, schema: Schema, unbuilt: impl FnOnce(&'static Sqlite, &'static Reader<Sqlite>) -> Unbuilt, runtime: impl FnOnce(&Handle, u16) -> Arc<dyn Attach>) -> anyhow::Result<Node> {
        Node::open(s, schema, unbuilt, runtime)?.start()
    }

    /// Puts the daemon together, up to the store's change notice: the data directory's lock,
    /// the store, the queue's handle, the runtime made by `runtime` from it and the port the
    /// listener was bound to, the modules. `unbuilt` is given the store and chat.
    pub fn open(s: Settings, schema: Schema, unbuilt: impl FnOnce(&'static Sqlite, &'static Reader<Sqlite>) -> Unbuilt, runtime: impl FnOnce(&Handle, u16) -> Arc<dyn Attach>) -> anyhow::Result<Opened> {
        // The directory keeps others out of everything in it, whatever each file's own mode:
        // no process-wide mask is set, which the harness would inherit in the user's project.
        private_data(&s.data)?;
        // Never through a link: the file locked is the one the daemon names itself in.
        let lock_path = s.data.join("lock");
        let lock = take_lock(&s.data)?;
        // The daemon is a named identity (2.1; 6.0, A2): whatever builds a set of processes to
        // end reads it here and drops it. Before the listener and anything that could act.
        workriver_sidecar::host::lock::Holder::me(None)
            .and_then(|h| h.write(&lock, &lock_path))
            .context("the daemon's identity cannot be written into its lock")?;
        let shared = Arc::new(Sqlite::open(&s.data.join("workriver.sqlite"), &schema).context("the store cannot be opened")?);
        let b: &'static Sqlite = leak::<Arc<Sqlite>>(Arc::clone(&shared));
        let instance = Instance::new();
        if let Some(before) = s.before_listening {
            before(b, &instance)?;
        }
        // Before anything that could act: a daemon that cannot have its port stops here. Bound
        // once: the port the runtime is told is the one bound here.
        let listener = std::net::TcpListener::bind(("127.0.0.1", s.port)).with_context(|| format!("127.0.0.1:{} cannot be listened on", s.port))?;
        listener.set_nonblocking(true).context("the listener cannot be made non-blocking")?;
        let port = listener.local_addr().context("the listener's address cannot be read")?.port();
        let team_of: TeamOf<Sqlite> = |b, v, i| work::team_of(b, v, i).map(|r| r.map(|t| t.map(|(project, _)| project)));
        let handle = Handle::new();
        let rt: &'static Arc<dyn Attach> = leak(runtime(&handle, port));
        // The modules not built yet read chat; the chat that posts writes deliveries through
        // their objects.
        let un = unbuilt(b, leak(Reader::<Sqlite>::reader(Arc::clone(&shared), team_of)));
        let me: &'static MachineId = leak(s.me.clone());
        let data: &'static Path = leak(s.data.clone());
        let here: &'static Here = leak(un.here);
        let facts: &'static AccessFacts<'static, Sqlite> = leak(AccessFacts { b });
        let things: &'static AgentThings<'static, Sqlite> = leak(AgentThings { b, others: un.others });
        let chat: &'static Chat<Sqlite> = leak(Chat::<Sqlite>::new(shared, team_of, delivery::deliverer(b, things, facts)));
        let notices: &'static delivery::ChatNotices<'static, Sqlite> = leak(delivery::ChatNotices { b, chat, facts, things });
        let deliveries: &'static Deliveries<'static, Sqlite> = leak(Deliveries { b, chat, things, notices, facts });
        let runtime: &'static dyn Runtime = &**rt;
        let agents = Agents { b, here, data, runtime, chat, others: un.others, delivery: deliveries };
        let work: &'static Work<'static, Sqlite> = leak(Work { b, here, others: un.work, posts: leak(work::ChatPosts { b, chat }) });
        let merges: &'static Merges<'static, Sqlite> = leak(Merges { b, here, posts: leak(crate::merges::ChatPosts { b, chat }) });
        let wake = handle.clone();
        agents::wake_on_commits(b, deliveries, Arc::new(move || wake.changed()));
        let put = handle.clone();
        agents::tell_on_commits(deliveries, Arc::new(move |e| put.put(e)));
        Ok(Opened { parts: Parts { b, me, data, here, chat, agents, deliveries, facts, work, merges }, handle, runtime: rt, listener, instance, timings: s.timings, lock })
    }

}

impl Opened {
    /// What was put together: a caller may read and record through it before the start.
    pub fn parts(&self) -> Parts {
        self.parts
    }

    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    /// The listener's runtime, the consumer's thread, then `http` on the bound listener.
    pub fn start(self) -> anyhow::Result<Node> {
        let Opened { parts, handle, runtime: rt, listener, instance, timings, lock } = self;
        let server = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().thread_name("workriver-http").build().context("the listener's runtime cannot start")?;
        let listener = {
            let _in = server.enter();
            tokio::net::TcpListener::from_std(listener).context("the listener cannot be served")?
        };
        let addr = listener.local_addr()?;
        let daemon = Daemon::start_on(handle.clone(), parts.agents, timings);
        let entry = Arc::new(crate::http::Entry::new(parts, Arc::clone(rt), instance.0, addr.port()));
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        server.spawn(crate::http::serve(listener, entry, rx));
        Ok(Node { parts, handle, daemon, server: Some(server), shutdown: Some(tx), addr, _lock: lock })
    }
}

impl Node {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The queue's handle.
    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    pub fn parts(&self) -> Parts {
        self.parts
    }

    /// How many passes the consumer ran.
    pub fn passes(&self) -> u64 {
        self.daemon.passes()
    }

    /// Returns when the consumer's thread ended (sidecar.md 12.2), with the error that ended it.
    pub fn run(&mut self) -> Result<(), String> {
        self.daemon.join()
    }

    /// The listener closes, then the consumer's thread is stopped and joined. No child is
    /// signalled.
    pub fn stop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(rt) = self.server.take() {
            rt.shutdown_timeout(std::time::Duration::from_secs(2));
        }
        let _ = self.daemon.stop();
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The login shell's PATH is read within this, the whole read (2.1).
const LOGIN_WITHIN: Duration = Duration::from_secs(5);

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
