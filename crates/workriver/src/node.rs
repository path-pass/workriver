//! `node` (code.md 4.3): assembly only, no decision and no recovery logic. In this order
//! (sidecar.md 14.1.1): `<data>/lock` (2.1: a second daemon on that directory says so and
//! stops); the store; the listener, bound (a daemon that cannot have its port starts nothing
//! that could act); the queue's handle; the runtime, made by its caller's function from that
//! handle (`node` has no default runtime); the store's change notice into the handle; the
//! consumer's thread; then `http` serves (frames that come before the consumer takes them
//! wait in the queue). A stop closes the listener and joins the thread; no child is
//! signalled. What `agents` needs of modules not built yet (`inputs`,
//! `sync`) is its caller's too, until they exist ([`Unbuilt`]).
//!
//! The process that runs it is not built in this slice: `main.rs` is still the present
//! system, and only tests start a node. At the cutover the sidecar's executable is a hidden
//! subcommand of the one binary, `workriver host --dir <dir>`, which calls
//! `workriver_sidecar::host::run` with the adapters' table (sidecar.md 14.1.1).

use std::fs::{DirBuilder, File, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, anyhow};
use workriver_chat::Chat;
use workriver_store::{Schema, Sqlite, Version};

use crate::access;
use crate::agents::sidecars::Attach;
use crate::agents::{self, AccessFacts, AgentObjects, Agents, Daemon, Handle, Others, Runtime, Timings};
use crate::delivery::{self, Deliveries};
use crate::ids::{IntentId, MachineId};
use crate::inputs::Counter;
use crate::projects::{self, Here};
use crate::work;

/// Where and how it runs.
pub struct Settings {
    /// The data directory: its lock, the store `workriver.sqlite`, the agents' directories.
    pub data: PathBuf,
    /// The local listener's port, on 127.0.0.1.
    pub port: u16,
    pub me: MachineId,
    pub timings: Timings,
}

/// What `agents` needs of modules not built yet, given by `node`'s caller until they exist.
pub struct Unbuilt {
    pub others: &'static dyn Others<Sqlite>,
    /// `inputs`' counter of `ord`, for the failure notices delivery posts.
    pub counter: &'static dyn Counter<Sqlite>,
    pub here: Here<Sqlite>,
}

/// The modules' schema, built so far: each module's tables, chat's part and delivery's. A
/// caller whose stand-ins keep tables of their own gives its own schema to [`Node::start`].
pub fn schema() -> Schema {
    fn v1(conn: &workriver_store::rusqlite::Connection) -> workriver_store::rusqlite::Result<()> {
        access::sqlite::v1(conn)?;
        projects::sqlite::v1(conn)?;
        work::sqlite::v1(conn)?;
        crate::merges::sqlite::v1(conn)?;
        agents::sqlite::v1(conn)
    }
    let tables = [access::sqlite::V1, projects::sqlite::V1, work::sqlite::V1, crate::merges::sqlite::V1, agents::sqlite::V1].concat();
    Schema::new(vec![Version { tables, step: v1 }])
        .and_then(|s| s.with_part(workriver_chat::sqlite::part()))
        .and_then(|s| s.with_part(delivery::sqlite::part()))
        .expect("the modules' schema is well formed")
}

/// What `node` put together, for its caller (the tests call `agents`' functions on it as a
/// route will).
#[derive(Clone, Copy)]
pub struct Parts {
    pub b: &'static Sqlite,
    pub chat: &'static Chat<Sqlite>,
    pub agents: Agents<'static, Sqlite>,
    pub deliveries: &'static Deliveries<'static, Sqlite>,
    pub facts: &'static AccessFacts<'static, Sqlite>,
}

/// A daemon put together and not started: its store is open and its change notice goes into
/// the queue, and nothing reads the queue yet.
pub struct Opened {
    parts: Parts,
    handle: Handle,
    runtime: &'static Arc<dyn Attach>,
    /// Bound at the open, served at the start.
    listener: std::net::TcpListener,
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
/// directory (not a link) of this account that no one else may enter.
fn private_data(data: &Path) -> anyhow::Result<()> {
    if let Some(parent) = data.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).with_context(|| format!("the data directory's parent {} cannot be made", parent.display()))?;
    }
    match DirBuilder::new().mode(0o700).create(data) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(anyhow!("the data directory {} cannot be made: {e}", data.display())),
    }
    let m = std::fs::symlink_metadata(data).with_context(|| format!("the data directory {} cannot be read", data.display()))?;
    // SAFETY: geteuid has no arguments or failure mode.
    let me = unsafe { libc::geteuid() };
    if !m.is_dir() || m.uid() != me || m.mode() & 0o077 != 0 {
        return Err(anyhow!(
            "the data directory {} must be a directory of this account that only it may enter (owner {}, mode {:o}): fix it with `chmod 700` if it is yours",
            data.display(),
            m.uid(),
            m.mode() & 0o7777
        ));
    }
    Ok(())
}

/// The store's files that are there (the database, its WAL and SHM): each a file of this
/// account that no one else may read or write, checked before the lock or the store is opened
/// (2.1). An ACL is the user's own configuration and is not read.
fn private_store(data: &Path) -> anyhow::Result<()> {
    for name in ["workriver.sqlite", "workriver.sqlite-wal", "workriver.sqlite-shm"] {
        let path = data.join(name);
        let m = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(anyhow!("{} cannot be read: {e}", path.display())),
        };
        // SAFETY: geteuid has no arguments or failure mode.
        if !m.is_file() || m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
            return Err(anyhow!(
                "{} must be a file of this account that only it may read (owner {}, mode {:o}): fix it with `chmod 600` if it is yours",
                path.display(),
                m.uid(),
                m.mode() & 0o7777
            ));
        }
    }
    Ok(())
}

fn leak<T>(t: T) -> &'static T {
    // The assembly lives as long as the process that runs it (one per process in the product).
    Box::leak(Box::new(t))
}

impl Node {
    /// Puts the daemon together and starts it: [`Node::open`], then [`Opened::start`].
    pub fn start(s: Settings, schema: Schema, unbuilt: impl FnOnce(&'static Sqlite, &'static Chat<Sqlite>) -> Unbuilt, runtime: impl FnOnce(&Handle) -> Arc<dyn Attach>) -> anyhow::Result<Node> {
        Node::open(s, schema, unbuilt, runtime)?.start()
    }

    /// Puts the daemon together, up to the store's change notice: the data directory's lock,
    /// the store, the queue's handle, the runtime made by `runtime` from it, the modules.
    /// `unbuilt` is given the store and chat.
    pub fn open(s: Settings, schema: Schema, unbuilt: impl FnOnce(&'static Sqlite, &'static Chat<Sqlite>) -> Unbuilt, runtime: impl FnOnce(&Handle) -> Arc<dyn Attach>) -> anyhow::Result<Opened> {
        // Whatever this daemon makes under its data directory is the owner's alone (2.1).
        // SAFETY: umask sets this process's mask; it has no failure mode.
        unsafe { libc::umask(0o077) };
        private_data(&s.data)?;
        private_store(&s.data)?;
        let lock = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(s.data.join("lock")).context("the data directory's lock cannot be opened")?;
        if let Err(e) = lock.try_lock() {
            return Err(anyhow!("another daemon runs on {} ({e})", s.data.display()));
        }
        let shared = Arc::new(Sqlite::open(&s.data.join("workriver.sqlite"), &s.me, &schema).context("the store cannot be opened")?);
        // Before anything that could act: a daemon that cannot have its port stops here.
        let listener = std::net::TcpListener::bind(("127.0.0.1", s.port)).with_context(|| format!("127.0.0.1:{} cannot be listened on", s.port))?;
        listener.set_nonblocking(true).context("the listener cannot be made non-blocking")?;
        let b: &'static Sqlite = leak::<Arc<Sqlite>>(Arc::clone(&shared));
        let chat: &'static Chat<Sqlite> = leak(Chat::new(shared, |b: &Sqlite, v: &workriver_store::View<'_>, i: &IntentId| work::team_of(b, v, i)));
        let handle = Handle::new();
        let rt: &'static Arc<dyn Attach> = leak(runtime(&handle));
        let un = unbuilt(b, chat);
        let me: &'static MachineId = leak(s.me.clone());
        let data: &'static Path = leak(s.data.clone());
        let here: &'static Here<Sqlite> = leak(un.here);
        let facts: &'static AccessFacts<'static, Sqlite> = leak(AccessFacts { b });
        let objects: &'static AgentObjects<'static, Sqlite> = leak(AgentObjects { b, me, others: un.others });
        let notices: &'static delivery::ChatNotices<'static, Sqlite> = leak(delivery::ChatNotices { b, chat, counter: un.counter, facts });
        let deliveries: &'static Deliveries<'static, Sqlite> = leak(Deliveries { b, chat, objects, notices, facts });
        let runtime: &'static dyn Runtime = &**rt;
        let agents = Agents { b, here, data, runtime, chat, others: un.others, delivery: deliveries };
        let wake = handle.clone();
        agents::wake_on_commits(b, deliveries, Arc::new(move || wake.changed()));
        Ok(Opened { parts: Parts { b, chat, agents, deliveries, facts }, handle, runtime: rt, listener, timings: s.timings, lock })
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
        let Opened { parts, handle, runtime: rt, listener, timings, lock } = self;
        let server = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().thread_name("workriver-http").build().context("the listener's runtime cannot start")?;
        let listener = {
            let _in = server.enter();
            tokio::net::TcpListener::from_std(listener).context("the listener cannot be served")?
        };
        let addr = listener.local_addr()?;
        let daemon = Daemon::start_on(handle.clone(), parts.agents, timings);
        let entry = Arc::new(crate::http::Entry { b: parts.b, agents: parts.agents, facts: parts.facts, runtime: Arc::clone(rt) });
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        server.spawn(async move {
            let serve = axum::serve(listener, crate::http::router(entry)).with_graceful_shutdown(async move {
                let _ = rx.await;
            });
            if let Err(e) = serve.await {
                tracing::error!(error = %e, "the local listener ended");
            }
        });
        Ok(Node { parts, handle, daemon, server: Some(server), shutdown: Some(tx), addr, _lock: lock })
    }
}

impl Node {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The queue's handle: the tests put `More` in it after a stop or a close, as a route will.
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
