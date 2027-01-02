//! `node` (code.md 4.3): assembly only. The data service holds `serve.lock`,
//! listens on `api.sock` and gives the consumer the link server as its runtime.
//! The single-process controls put the two together in this order
//! (sidecar.md 14.1.1): `<data>/lock` (2.1: a second daemon on that directory says so and
//! stops), and the daemon's identity written into it (2.1, 6.0 A2); the store; the
//! attachments no row names removed; the listener bound once (port 0 too, and a
//! daemon that cannot have its port starts nothing that could act); the queue's handle; the
//! runtime, made by its caller's function from that handle and the port bound (`node` has no
//! default runtime); the store's change notice into the handle; the
//! consumer's thread and that of the jobs; then `http` serves (frames that come before the consumer
//! takes them wait in the queue). A stop closes the listener, joins both threads and closes the writers.
//! No child is signalled.
//!
//! The product starts the services from `main.rs`. The machine starts the
//! hidden `host --lock-fd N <dir>` of that same executable (sidecar.md 2.2).

use std::fs::File;
use std::io::Read;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow};
use workriver_chat::{Chat, TeamOf};
use crate::store::{self, Sqlite};
pub use crate::store::{Databases, Found};
use crate::store::output::Output;
use crate::link::server::{Listener, Server};

#[cfg(feature = "stand-in")]
use crate::agents::sidecars::Attach;
use crate::agents::{self, AccessFacts, AgentThings, Agents, Daemon, Handle, Runtime, Timings, WorkFacts};
use crate::delivery::{self, Deliveries};
use crate::ids::MachineId;
use crate::jobs;
use crate::projects::Here;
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
}

/// What `node` put together, for its caller and for the entry (`http`), whose handlers call
/// the modules' functions on it: one line a module.
#[derive(Clone, Copy)]
pub struct Parts {
    pub b: &'static Sqlite,
    pub output: &'static Output,
    pub me: &'static MachineId,
    pub data: &'static Path,
    pub socket: &'static Path,
    /// As this process started: the installer moves its link before the service starts again.
    pub package: Option<&'static crate::settings::Package>,
    pub here: &'static Here,
    pub chat: &'static Chat<Sqlite>,
    pub agents: Agents<'static, Sqlite>,
    pub deliveries: &'static Deliveries<'static, Sqlite>,
    pub facts: &'static AccessFacts<'static, Sqlite>,
    pub work: &'static Work<'static, Sqlite>,
    pub merges: &'static Merges<'static, Sqlite>,
    pub jobs: &'static jobs::Runner<Sqlite>,
}

enum Service {
    Data(Arc<Server>),
    #[cfg(feature = "stand-in")]
    Local(Arc<dyn Attach>),
}

/// A daemon put together and not started: its store is open and its change notice goes into
/// the queue, and nothing reads the queue yet.
pub struct Opened {
    /// Keep the configured spelling for api.sock, including its path length.
    socket_dir: PathBuf,
    /// Where the copies of the code are, for the data service.
    mirrors: Arc<crate::code::Disk>,
    writers: Writers,
    parts: Parts,
    handle: Handle,
    service: Service,
    /// Bound at the open, served at the start.
    listener: std::net::TcpListener,
    timings: Timings,
    lock: File,
}

/// A daemon put together and running.
pub struct Node {
    #[cfg(feature = "stand-in")]
    pub output_notice: Arc<std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>>,
    /// For the clock a test moves (`dev::serve`).
    #[cfg(feature = "dev")]
    pub(crate) changes: Arc<crate::http::Changes>,
    parts: Parts,
    handle: Handle,
    daemon: Daemon,
    server: Option<tokio::runtime::Runtime>,
    shutdown: Option<Box<dyn FnOnce() + Send + Sync>>,
    addr: SocketAddr,
    writers: Option<Writers>,
    _lock: File,
}

/// The callbacks and the consumer need static references to the modules.
/// Their write connections and file locks belong to the opening that made them.
pub struct Writers {
    main: &'static Sqlite,
    output: Option<&'static Output>,
}

impl Writers {
    #[cfg(feature = "stand-in")]
    pub fn main_only(main: &'static Sqlite) -> Self {
        Self { main, output: None }
    }
}

impl Drop for Writers {
    fn drop(&mut self) {
        self.main.close_writer();
        if let Some(output) = self.output { output.close_writer(); }
    }
}

/// A data directory checked before init writes or a service takes its lock or opens its store.
pub struct DataDir(PathBuf);

impl DataDir {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

/// What a start of this program would find of the store's two files in `data`.
pub(crate) fn databases(data: &DataDir) -> anyhow::Result<Databases> {
    Ok(store::databases(data.path())?)
}

/// The directory for a service or development command.
pub fn data_dir(given: &Path) -> anyhow::Result<DataDir> {
    checked_data_dir(given, false)
}

/// Resolve the parent once. Keep the last name so the check refuses a link there.
/// Only init can create that name in a product build.
pub(crate) fn checked_data_dir(given: &Path, init: bool) -> anyhow::Result<DataDir> {
    let given = given.components().as_path();
    let (Some(parent), Some(name)) = (given.parent(), given.file_name()) else {
        anyhow::bail!("the data directory {} must end in a name", given.display());
    };
    #[cfg(feature = "dev")]
    if !init {
        std::fs::create_dir_all(parent).with_context(|| format!("the data directory's parent {} cannot be made", parent.display()))?;
    }
    let real = match parent.canonicalize() {
        Ok(p) => p.join(name),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if init { anyhow::bail!("the parent {} of the data directory must exist", parent.display()) }
            return Err(missing_data(given));
        }
        Err(e) => return Err(e).with_context(|| format!("the data directory's parent {} cannot be named", parent.display())),
    };
    if init {
        // Init prints both paths, each on one line. A link can hide a control character.
        for path in [given, &real] {
            anyhow::ensure!(!path.to_string_lossy().chars().any(char::is_control),
                "the data directory must not contain a control character");
        }
    }
    private_data(&real, init || cfg!(feature = "dev"))?;
    Ok(DataDir(real))
}

fn missing_data(data: &Path) -> anyhow::Error {
    anyhow!("the data directory {} does not exist; {}", data.display(), crate::settings::INIT_HINT)
}

/// Both builds refuse the directory
/// before its lock or its store is opened unless it is a
/// directory (not a link), owned by the effective user, with no group or other permission bit.
/// What is in it is not checked: the directory keeps everyone else out of it.
fn private_data(data: &Path, create: bool) -> anyhow::Result<()> {
    use workriver_sidecar::dir::{self, Policy, Refused};
    dir::private(data, Policy::Check { create }).map_err(|r| match r {
        Refused::Unread(e) if !create && e.kind() == std::io::ErrorKind::NotFound => missing_data(data),
        // The system's error stays the source, under the words this place gives it.
        Refused::Unread(e) => anyhow::Error::new(e).context(format!("the data directory {} cannot be read", data.display())),
        Refused::Other(why) => anyhow!("the data directory {why}"),
    })?;
    Ok(())
}

/// The one way the machine service and the development build's `claim` take a data
/// directory (2.1). Both try `<data>/lock` once. As for every lock, `host::lock::open_file`
/// requires a regular file, never follows a link and never waits.
pub fn take_lock(data: &DataDir) -> anyhow::Result<File> {
    named_lock(data, "lock")
}

/// Name the machine service before anything can act, including the
/// login shell. Process sets read this identity to exclude it (2.1, 6.0).
pub(crate) fn machine_lock(data: &DataDir) -> anyhow::Result<File> {
    let lock = take_lock(data)?;
    workriver_sidecar::host::lock::Holder::me(None)
        .and_then(|h| h.write(&lock, &data.path().join("lock")))
        .context("the daemon's identity cannot be written into its lock")?;
    Ok(lock)
}

/// Take the data service's lock in the directory checked by [`data_dir`].
pub fn serve_lock(data: &DataDir) -> anyhow::Result<File> {
    named_lock(data, "serve.lock")
}

fn named_lock(data: &DataDir, name: &str) -> anyhow::Result<File> {
    let data = data.path();
    let lock = workriver_sidecar::host::lock::open_file(&data.join(name)).context("the data directory's lock cannot be opened")?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        #[cfg(feature = "dev")]
        Err(std::fs::TryLockError::WouldBlock) => Err(anyhow!("another daemon runs on {} (or a seed writes it)", data.display())),
        #[cfg(not(feature = "dev"))]
        Err(std::fs::TryLockError::WouldBlock) => {
            let service = if name == "serve.lock" { "data" } else { "machine" };
            Err(anyhow!("the {service} service already runs on {}", data.display()))
        }
        Err(std::fs::TryLockError::Error(e)) => Err(anyhow::Error::new(e).context("the data directory's lock cannot be taken")),
    }
}

fn leak<T>(t: T) -> &'static T {
    // The assembly lives as long as the process that runs it (one per process in the product).
    Box::leak(Box::new(t))
}

impl Node {
    /// Puts the daemon together and starts it: [`Node::open`], then [`Opened::start`].
    #[cfg(feature = "stand-in")]
    pub fn start(s: Settings, runtime: impl FnOnce(&Handle, u16) -> Arc<dyn Attach>) -> anyhow::Result<Node> {
        Node::open(s, runtime)?.start()
    }

    /// Puts the daemon together, up to the store's change notice: the data directory's lock,
    /// the store, the queue's handle, the runtime made by `runtime` from it and the port the
    /// listener was bound to, the modules.
    #[cfg(feature = "stand-in")]
    pub fn open(s: Settings, runtime: impl FnOnce(&Handle, u16) -> Arc<dyn Attach>) -> anyhow::Result<Opened> {
        // The directory keeps others out of everything in it, whatever each file's own mode:
        // no process-wide mask is set, which the harness would inherit in the user's project.
        let data = data_dir(&s.data)?;
        let lock = machine_lock(&data)?;
        let db = Self::store(&data)?;
        let output = Output::fixture(data.path())?;
        let socket_dir = s.data;
        Self::assemble(Settings { data: data.path().to_owned(), ..s }, socket_dir, lock, db, output, |h, port, _| Service::Local(runtime(h, port)))
    }

    /// The data service. The caller has taken serve.lock before reading
    /// anything of the directory or publishing its status.
    pub fn data(data: &DataDir, socket_dir: &Path, lock: File, port: Option<u16>) -> anyhow::Result<Opened> {
        let file = crate::settings::for_serve(data.path(), socket_dir)?;
        let db = Self::store(data)?;
        let data = data.path();
        let output = Output::open(data).context("the output store cannot be opened")?;
        crate::projects::local_machine(db.as_ref(), &file.machine_id, &file.machine_name)
            .with_context(|| data.join(crate::settings::FILE).display().to_string())?;
        let s = Settings {
            data: data.to_owned(), port: port.unwrap_or(file.page_port), me: file.machine_id,
            timings: Timings::default(),
        };
        let mut open = Self::assemble(s, socket_dir.to_owned(), lock, db, output, |_, _, db| Service::Data(Arc::new(Server::new(db))))?;
        if let Some(named) = file.mirrors { open.mirrors = Arc::new(crate::code::Disk::named(named)) }
        Ok(open)
    }

    fn store(data: &DataDir) -> anyhow::Result<Arc<Sqlite>> {
        Ok(Arc::new(Sqlite::open_main(data.path()).context("the store cannot be opened")?))
    }

    fn assemble(s: Settings, socket_dir: PathBuf, lock: File, shared: Arc<Sqlite>, output: Output, make: impl FnOnce(&Handle, u16, Arc<Sqlite>) -> Service) -> anyhow::Result<Opened> {
        let b: &'static Sqlite = leak::<Arc<Sqlite>>(Arc::clone(&shared));
        let output = leak(output);
        let writers = Writers { main: b, output: Some(output) };
        // Before anything could post: the bytes of a post refused or lost (page.md 21.2).
        crate::files::remove_unnamed(b, &crate::files::dir(&s.data)).context("the attachments no row names cannot be removed")?;
        // Before anything that could act: a daemon that cannot have its port stops here. Bound
        // once: the port the runtime is told is the one bound here.
        let listener = std::net::TcpListener::bind(("127.0.0.1", s.port)).with_context(|| format!("127.0.0.1:{} cannot be listened on", s.port))?;
        listener.set_nonblocking(true).context("the listener cannot be made non-blocking")?;
        let port = listener.local_addr().context("the listener's address cannot be read")?.port();
        let team_of: TeamOf<Sqlite> = |b, v, i| work::team_of(b, v, i).map(|t| t.map(|(project, _)| project));
        let handle = Handle::new();
        let service = make(&handle, port, shared.clone());
        let runtime: &'static dyn Runtime = match &service {
            Service::Data(server) => &**leak(server.clone()),
            #[cfg(feature = "stand-in")]
            Service::Local(rt) => &**leak(rt.clone()),
        };
        let me: &'static MachineId = leak(s.me.clone());
        let data: &'static Path = leak(s.data);
        let here: &'static Here = leak(Here { me: s.me.clone() });
        let facts: &'static AccessFacts<'static, Sqlite> = leak(AccessFacts { b });
        let things: &'static AgentThings<'static, Sqlite> = leak(AgentThings { b });
        let chat: &'static Chat<Sqlite> = leak(Chat::<Sqlite>::new(shared.clone(), team_of, delivery::deliverer(b, things, facts)));
        let notices: &'static delivery::ChatNotices<'static, Sqlite> = leak(delivery::ChatNotices { b, chat, facts, things });
        let deliveries: &'static Deliveries<'static, Sqlite> = leak(Deliveries { b, chat, things, notices, facts });
        let looks: &'static agents::looks::Looks = leak(agents::looks::Looks::default());
        let failing: &'static agents::failing::Failing = leak(agents::failing::Failing::default());
        let others: &'static WorkFacts<'static, Sqlite> = leak(WorkFacts { runtime: Some(runtime), b, chat, data });
        let work: &'static Work<'static, Sqlite> = leak(Work { b, here, others, posts: leak(work::ChatPosts { b, chat }) });
        let agents = Agents { b, here, data, runtime, chat, delivery: deliveries, looks, failing, work };
        let merges: &'static Merges<'static, Sqlite> = leak(Merges { b, here, posts: leak(crate::merges::ChatPosts { b, chat }) });
        let wake = handle.clone();
        agents::wake_on_commits(b, deliveries, Arc::new(move || wake.changed()));
        let put = handle.clone();
        agents::tell_on_commits(deliveries, Arc::new(move |e| put.put(e)));
        let socket = leak(socket_dir.join("api.sock"));
        let package = std::env::current_exe().ok().and_then(|p| crate::settings::package(&p)).map(|p| &*leak(p));
        let parts = Parts { b, output, me, data, socket, package, here, chat, agents, deliveries, facts, work, merges, jobs: leak(jobs::Runner::new(b, jobs::Place { data, me })) };
        match &service {
            Service::Data(server) => server.connect(parts, handle.clone()),
            #[cfg(feature = "stand-in")]
            Service::Local(_) => {}
        }
        // Not looked at here (machines.md 5.8).
        let mirrors = Arc::new(crate::code::Disk::own(data.join("mirror")));
        Ok(Opened { mirrors, socket_dir, writers, parts, handle, service, listener, timings: s.timings, lock })
    }

}

impl Opened {
    #[cfg(feature = "stand-in")]
    pub fn link(&self) -> &Arc<Server> {
        let Service::Data(server) = &self.service else { panic!("the local control has no link") };
        server
    }

    /// Start only the machine listener when the test needs to inspect
    /// the opening's commit and queue before any consumer pass.
    pub fn listen(&self, rt: &tokio::runtime::Runtime) -> anyhow::Result<tokio::task::JoinHandle<anyhow::Result<()>>> {
        let server = match &self.service {
            Service::Data(server) => server.clone(),
            #[cfg(feature = "stand-in")]
            Service::Local(_) => anyhow::bail!("the local control has no link"),
        };
        let socket = rt.block_on(Listener::under(&self.socket_dir, self.lock.try_clone()?))?;
        Ok(rt.spawn(socket.serve(server)))
    }

    #[cfg(feature = "dev")]
    pub fn on_opening(&self, report: fn(&MachineId, Result<(), &str>)) {
        self.link().opening_result.set(report).unwrap();
    }

    /// What was put together: a caller may read and record through it before the start.
    pub fn parts(&self) -> Parts {
        self.parts
    }

    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    /// The listener's runtime, the consumer's thread, then `http` on
    /// the bound listener.
    pub fn start(self) -> anyhow::Result<Node> {
        let server = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().thread_name("workriver-http").build().context("the listener's runtime cannot start")?;
        if matches!(&self.service, Service::Data(_)) { self.listen(&server)?; }
        // writers last: bindings drop in reverse, so on an error return below the writers
        // close before the lock goes.
        let Opened { mirrors, parts, handle, service, listener, timings, lock, writers, .. } = self;
        let listener = {
            let _in = server.enter();
            tokio::net::TcpListener::from_std(listener).context("the listener cannot be served")?
        };
        let addr = listener.local_addr()?;
        let daemon = Daemon::start_on(handle.clone(), parts.agents, timings);
        parts.jobs.start().context("the jobs' thread cannot start")?;
        let load = Arc::new(crate::metrics::Load::default());
        #[cfg(feature = "stand-in")]
        if matches!(&service, Service::Local(_)) {
            server.spawn(crate::metrics::sample(Arc::clone(&load)));
        }
        let entry = Arc::new(crate::http::Entry::new(parts, load, mirrors.clone()));
        entry.changes.on_consumer(&handle);
        server.spawn(Arc::clone(&entry.changes).tell_falls_due(parts.b, parts.agents.failing));
        #[cfg(feature = "stand-in")]
        let output_notice = entry.changes.output_notice.clone();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let changes = Arc::clone(&entry.changes);
        let closing = Arc::clone(&changes);
        let shutdown = move || {
            closing.shutdown();
            let _ = tx.send(());
        };
        match service {
            #[cfg(feature = "stand-in")]
            Service::Local(rt) => { server.spawn(crate::http::serve(listener, entry, rt, rx)); }
            Service::Data(link) => {
                std::thread::spawn(|| crate::code::Git::say_if_missing("the code of the lines is not copied here and not shown"));
                server.spawn(link.clone().keep_lists(mirrors));
                link.commands.set(crate::http::commands(entry.clone())).unwrap();
                link.reads.set(crate::http::agent_reads(entry.clone())).unwrap();
                let app = crate::http::data_router(entry, link);
                server.spawn(crate::http::serve_within(listener, app, rx, crate::http::MOST_CONNECTIONS));
            }
        }
        Ok(Node {
            #[cfg(feature = "stand-in")]
            output_notice,
            #[cfg(feature = "dev")]
            changes,
            parts, handle, daemon, server: Some(server), shutdown: Some(Box::new(shutdown)), addr, writers: Some(writers), _lock: lock })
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

    /// Close the listener, stop and join the consumer and the jobs, then close both writers.
    /// No child is signalled.
    pub fn stop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            shutdown();
        }
        if let Some(rt) = self.server.take() {
            rt.shutdown_timeout(std::time::Duration::from_secs(2));
        }
        let _ = self.daemon.stop();
        self.parts.jobs.stop();
        self.writers.take();
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Neither service passes its caller's workriver variables to a child.
///
/// # Safety
/// Call at the entry before starting any threads.
pub unsafe fn clear_environment() {
    let ours: Vec<std::ffi::OsString> = std::env::vars_os().map(|(k, _)| k).filter(|k| k.as_encoded_bytes().starts_with(b"WORKRIVER_")).collect();
    for k in ours {
        // SAFETY: the caller's: one thread.
        unsafe { std::env::remove_var(k) };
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
