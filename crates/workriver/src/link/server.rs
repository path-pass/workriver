//! The data service's listener (machines.md 3.1).
pub(crate) mod command;
mod lines;
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use anyhow::{Context, bail};
use axum::{Extension, Router, extract::{Request, State}, http::{HeaderMap, StatusCode}, response::{IntoResponse, Response}, routing::{get, post}};
use hyper_util::rt::TokioIo;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};
use tokio_tungstenite::{WebSocketStream, tungstenite::{handshake::server::create_response, protocol::{Role, frame::coding::CloseCode}}};
use workriver_sidecar::protocol::FromDaemon;
use workriver_unit::Backend;

use super::harnesses::{HarnessRequest, Candidate, Inspection, Program};
use super::wire::{self, Down, Frame, Link, Opening, Outcome, Up};
use crate::access::{self, Caller, Connection, Secret};
use crate::agents::{ChildId, Conn, Event, Handle, MachineOrder, Report, Runtime, Seen, reads::{self, Machines, Ask, Answer}};
use crate::http::Accepted;
use crate::ids::{AgentId, MachineId};
use crate::node::Parts;
use crate::{projects, store::Sqlite};

pub struct Listener {
    socket: UnixListener,
    _lock: File,
}

impl Listener {
    pub async fn bind(given: &Path) -> anyhow::Result<Self> {
        let data = crate::node::data_dir(given)?;
        Self::under(given, crate::node::serve_lock(&data)?).await
    }

    pub(crate) async fn under(data: &Path, lock: File) -> anyhow::Result<Self> {
        let path = data.join("api.sock");
        super::check_path(&path)?;
        match fs::symlink_metadata(&path) {
            Ok(m) => {
                // SAFETY: geteuid takes no arguments and cannot fail.
                if !m.file_type().is_socket() || m.uid() != unsafe { libc::geteuid() } {
                    bail!("api.sock is not a socket of this account");
                }
                match UnixStream::connect(&path).await {
                    Err(e) if e.kind() == ErrorKind::ConnectionRefused => fs::remove_file(&path)?,
                    Err(e) => return Err(e.into()),
                    Ok(_) => bail!("api.sock already has a listener"),
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(Self { socket: UnixListener::bind(path)?, _lock: lock })
    }

    pub async fn serve(self, server: Arc<Server>) -> anyhow::Result<()> {
        let app = Router::new().route(wire::ENDPOINT, get(upgrade))
            .route("/api/v1/command", post(command::receive))
            .route("/api/v1/account/password", post(password))
            .nest("/api/v1/read", Router::new().fallback(query).layer(Extension(server.clone())))
            .route("/api/v1/sidecar", post(sidecar))
            .route("/api/v1/output", post(output))
            .route("/api/v1/outcome", post(outcome))
            .route("/api/v1/processes", post(processes))
            .route("/api/v1/harnesses", post(harnesses))
            .layer(axum::extract::DefaultBodyLimit::max(workriver_sidecar::host::FRAME))
            .with_state(server);
        let (_stop, stop) = oneshot::channel();
        crate::http::serve_within(self.socket, app, stop, crate::http::MOST_CONNECTIONS).await;
        Ok(())
    }
}

/// A1 is available only through this socket. Read neither a credential nor
/// an actor from the connection. Never include input in a parse error.
async fn password(State(server): State<Arc<Server>>, req: Request) -> Result<axum::Json<access::password::PasswordSet>, crate::http::answer::Refusal> {
    use crate::http::answer::{BODY_MOST, BODY_WITHIN, Refusal};
    crate::http::answer::require_json(req.headers())?;
    let invalid = || Refusal::invalid("account.invalid", "expected an account name and password");
    let bytes = tokio::time::timeout(BODY_WITHIN, axum::body::to_bytes(req.into_body(), BODY_MOST))
        .await.map_err(|_| invalid())?.map_err(|_| invalid())?;
    let set: crate::http::session::PasswordLogin = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    Ok(axum::Json(access::password::replace(&server.db, &set.name, set.password).await?))
}

async fn query(State(server): State<Arc<Server>>, req: Request) -> Response {
    use hyper::service::Service;
    if req.method() != axum::http::Method::GET { return StatusCode::METHOD_NOT_ALLOWED.into_response() }
    let Some(router) = server.reads.get() else { return StatusCode::SERVICE_UNAVAILABLE.into_response() };
    hyper_util::service::TowerToHyperService::new(router.clone()).call(req).await.unwrap()
}

async fn upgrade(State(server): State<Arc<Server>>, Extension(mut accepted): Extension<Accepted>, mut req: Request) -> Response {
    let mut ids = req.headers().get_all(wire::MACHINE).iter();
    let Some(id) = ids.next().and_then(|id| MachineId::parse(id.to_str().ok()?).ok()) else { return StatusCode::BAD_REQUEST.into_response() };
    if ids.next().is_some() { return StatusCode::BAD_REQUEST.into_response() }
    let on = hyper::upgrade::on(&mut req);
    let Ok(response) = create_response(&req.map(|_| ())) else { return StatusCode::BAD_REQUEST.into_response() };
    let db = server.db.clone();
    let machine = id.clone();
    let refuse = |status: StatusCode| {
        #[cfg(feature = "dev")]
        if let Some(report) = server.opening_result.get() { report(&id, Err(status.as_str())) }
        status.into_response()
    };
    match tokio::task::spawn_blocking(move || db.read(|v| projects::machine(db.as_ref(), v, &machine))).await {
        Ok(Ok(Some(m))) if m.state == projects::MachineState::Removed => return gone(),
        Ok(Ok(Some(_))) => {}
        Ok(Ok(None)) => return refuse(StatusCode::UNAUTHORIZED),
        _ => return refuse(StatusCode::SERVICE_UNAVAILABLE),
    }
    #[cfg(feature = "stand-in")]
    let mut cut = server.gates.cut.subscribe();
    #[cfg(feature = "stand-in")]
    if *cut.borrow() { return StatusCode::SERVICE_UNAVAILABLE.into_response() }
    let place = server.place().await;
    tokio::spawn(async move {
        let closed = accepted.closed.changed();
        #[cfg(feature = "stand-in")]
        let closed = async { tokio::select! { _ = closed => {}, _ = cut.changed() => {} } };
        tokio::pin!(closed);
        let Ok(upgraded) = (tokio::select! { _ = &mut closed => return, result = on => result }) else { return };
        let socket = WebSocketStream::from_raw_socket(wire::Measured::new(TokioIo::new(upgraded)), Role::Server, Some(wire::config())).await;
        if let Err(e) = server.connection(id, Link::new(socket), accepted.at, place, closed).await {
            tracing::debug!(error = %e, "machine connection ended");
        }
    });
    response.map(|_| axum::body::Body::empty())
}

/// The one answer that tells a machine it was removed, on whichever entry: a cut never does.
/// It stops keeping new work and waiting for what it reported (machines.md 3.2).
fn gone() -> Response { (StatusCode::GONE, projects::REMOVED).into_response() }

#[derive(Clone)]
pub struct Refusal {
    pub at: SystemTime,
    pub reason: access::Why,
}

pub(crate) fn ahead(db: &Sqlite, unit: &mut crate::store::Unit<'_>, machine: &MachineId, id: &crate::ids::AgentId, generation: u32) -> Result<Option<access::Why>, access::Error> {
    let view = Sqlite::view(unit);
    let m = projects::registered(db, view, machine)?;
    if let Some(a) = crate::agents::agent(db, view, id)? {
        if crate::agents::start_machine(db, view, &a, generation)?.as_ref() == Some(machine) { return Ok(None) }
        if generation <= a.generation || a.machine.as_ref() != Some(machine) {
            return Err(access::Error::Invalid("not this machine's start".into()))
        }
    }
    Ok(Some(access::ahead(db, unit, &m, "older.start", format!("{} started an agent this data does not have", m.name))))
}

async fn sidecar(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    let Some(id) = header(&headers, wire::MACHINE).and_then(|s| MachineId::parse(s).ok()) else { return StatusCode::BAD_REQUEST.into_response() };
    match server.check(id, &headers).await {
        StatusCode::OK => wire::confirmed(),
        status => status.into_response(),
    }
}

struct Sidecar {
    conn: Conn,
    caller: Caller<'static, Sqlite>,
    room: Arc<Semaphore>,
    closing: bool,
}

/// Only the latest request on this binding can be confirmed. The page
/// sends back its number, never a claim about what the machine measured.
struct Check {
    request: String,
    programs: Vec<Program>,
    // None as an answer means overtaken on this binding. Losing the
    // sender without an answer means the binding itself was lost.
    answer: Option<std::sync::mpsc::Sender<Option<Inspection>>>,
    shown: Option<Vec<Candidate>>,
}

// Each unanswered read holds a blocking thread until a reply or a cut.
const MOST_READS: usize = 16;

struct Bound {
    check: Option<Check>,
    opening: Arc<Opening>,
    sidecars: HashMap<u64, Sidecar>,
    selections: HashMap<String,String>,
    reads: HashMap<String, std::sync::mpsc::Sender<Result<Answer, String>>>,
    given: lines::Given,
    down: mpsc::Sender<(Down, Option<OwnedSemaphorePermit>)>,
    // Replacing the binding drops the sender and wakes the old connection.
    end: Option<oneshot::Sender<()>>,
}

/// The two-process tests observe the real server and can cut its
/// WebSocket without stopping the data service or simulating a lost event.
#[cfg(feature = "stand-in")]
#[derive(Default)]
pub struct Gates {
    #[cfg(test)]
    pub(crate) after_command_save: OnceLock<Box<dyn Fn(&crate::store::Unit<'_>) + Send + Sync>>,
    pub command_test: OnceLock<Box<dyn Fn(i64, &str, u16) + Send + Sync>>,
    pub output_requested: OnceLock<()>,
    pub answering_output: OnceLock<Box<dyn Fn() -> Option<u16> + Send + Sync>>,
    pub checked: OnceLock<Arc<dyn Fn(Conn) + Send + Sync>>,
    pub notice: OnceLock<Arc<dyn Fn(&Event) + Send + Sync>>,
    pub before_order: OnceLock<Box<dyn Fn(&MachineOrder) + Send + Sync>>,
    pub before_frame: OnceLock<Box<dyn Fn(Conn, &FromDaemon) + Send + Sync>>,
    pub cut: watch::Sender<bool>,
}

pub struct Server {
    pub(crate) commands: OnceLock<Router>,
    pub(crate) reads: OnceLock<Router>,
    db: Arc<Sqlite>,
    bind: tokio::sync::Mutex<()>,
    // At most four incomplete 64 MiB inventories, independent of ordinary HTTP.
    opening: tokio::sync::Mutex<VecDeque<watch::Sender<()>>>,
    // The consumer uses this server as its runtime. Its parts can be
    // installed only once that runtime exists, before listening.
    data: OnceLock<(Parts, Handle)>,
    #[cfg(feature = "dev")]
    pub(crate) opening_result: OnceLock<fn(&MachineId, Result<(), &str>)>,
    next: AtomicU64,
    #[cfg(feature = "stand-in")]
    pub gates: Gates,
    lines: lines::Lines,
    bound: Mutex<HashMap<MachineId, Bound>>,
    refused: Mutex<HashMap<MachineId, Refusal>>,
    command_refused: Mutex<HashMap<MachineId, Refusal>>,
    /// Each machine's own name for this one and its data directory, as its last opening gave them.
    said: Mutex<HashMap<MachineId, (Option<String>, Option<PathBuf>)>>,
}

impl Server {
    pub fn new(db: Arc<Sqlite>) -> Self {
        Self { db, reads: OnceLock::new(), commands: OnceLock::new(), bind: Default::default(), opening: Default::default(), data: Default::default(),
            #[cfg(feature = "dev")]
            opening_result: Default::default(),
            next: AtomicU64::new(1),
            #[cfg(feature = "stand-in")]
            gates: Gates::default(),
            lines: Default::default(), bound: Mutex::default(), refused: Mutex::default(), command_refused: Mutex::default(), said: Mutex::default() }
    }

    pub(crate) fn connect(&self, parts: Parts, handle: Handle) {
        assert!(self.data.set((parts, handle)).is_ok());
    }

    pub fn bound(&self, id: &MachineId) -> Option<Arc<Opening>> {
        self.bound.lock().unwrap().get(id).filter(|b| b.end.is_some()).map(|b| b.opening.clone())
    }

    /// One snapshot per answer.
    pub(crate) fn connected(&self) -> std::collections::HashSet<MachineId> {
        self.bound.lock().unwrap().iter().filter(|(_, b)| b.end.is_some()).map(|(id, _)| id.clone()).collect()
    }

    pub fn refused(&self, id: &MachineId) -> Option<Refusal> {
        self.refused.lock().unwrap().get(id).cloned()
    }

    pub fn command_refused(&self, id: &MachineId) -> Option<Refusal> {
        self.command_refused.lock().unwrap().get(id).cloned()
    }

    pub(crate) fn said(&self, id: &MachineId) -> (Option<String>, Option<PathBuf>) {
        self.said.lock().unwrap().get(id).cloned().unwrap_or_default()
    }

    fn note(&self, slot: &Mutex<HashMap<MachineId, Refusal>>, id: MachineId, reason: access::Why) {
        slot.lock().unwrap().insert(id, Refusal { at: crate::ids::now(), reason });
        self.changed();
    }

    fn changed(&self) {
        if let Some((_, queue)) = self.data.get() { queue.notice("projects") }
    }

    /// Only unfinished openings compete for these four places.
    pub(super) async fn place(&self) -> watch::Receiver<()> {
        let mut waiting = self.opening.lock().await;
        waiting.retain(|tx| !tx.is_closed());
        if waiting.len() == 4 {
            let end = waiting.pop_front().unwrap();
            end.send_replace(());
            end.closed().await;
        }
        let (end, place) = watch::channel(());
        waiting.push_back(end);
        place
    }

    pub(super) async fn connection(&self, id: MachineId, mut link: Link, accepted: tokio::time::Instant, mut place: watch::Receiver<()>, closed: impl Future) -> anyhow::Result<()> {
        let until = accepted + wire::SILENCE;
        // Only a complete M1 or an oversized frame is an opening. EOF, silence and a failed upgrade are transport ends.
        // A transport end can cancel a read, never the opening or closing
        // transaction between that read and publication of its result.
        tokio::pin!(closed);
        let frame = tokio::select! {
            biased;
            _ = &mut closed => return Ok(()),
            _ = place.changed() => return Ok(()),
            _ = tokio::time::sleep_until(until) => bail!("no complete opening within 30 seconds"),
            frame = link.receive() => frame,
        };
        use access::{Error, Why};
        let oversized = frame.as_ref().is_err_and(wire::oversized);
        let opening = match frame {
            Ok(frame) => frame.decode::<Opening>().map_err(|_| Why::new("link.invalid_frame", "invalid machine frame")),
            Err(_) if oversized => Err(Why::new("link.too_large", "a machine frame exceeds 64 MiB")),
            Err(e) => return Err(e),
        };
        let db = self.db.clone();
        let machine = id.clone();
        // Compare and bind in the same order as the commits, without
        // holding the table of live connections while waiting for a write.
        let turn = self.bind.lock().await;
        let bound = self.bound(&id);
        let agents = self.data.get().map(|(p, _)| p.agents);
        let checked = tokio::task::spawn_blocking(move || -> Result<Opening, Error> {
            let opening = opening.and_then(|opening| {
                opening.check(&machine)?;
                if bound.is_some_and(|b| b.start != opening.start) {
                    return Err(Why::new("link.another_start", "this machine is connected from another start"));
                }
                Ok(opening)
            }).or_else(|reason| {
                // Even a malformed opening has no refusal to record after removal.
                db.read(|v| projects::registered(db.as_ref(), v, &machine))?;
                Err::<_, Error>(Error::Invalid(reason))
            })?;
            access::reaching(db.as_ref(), |unit| {
                let mut defer = access::older(db.as_ref()).is_some();
                for (id, g) in &opening.acted {
                    let id = crate::ids::AgentId::parse(id).expect("opening checked");
                    if ahead(&db, unit, &machine, &id, *g)?.is_some() { defer = true; break }
                }
                if projects::open_machine(db.as_ref(), unit, &machine, &opening.command_table, &opening.start, opening.version.as_deref(), defer)? {
                    let mut pending = defer.then(|| access::Restart {
                        start: opening.start.clone(), remaining: Vec::new(),
                    });
                    if let Some(agents) = agents {
                        agents.machine_opened(unit, &machine, &opening.remaining, pending.as_mut())?;
                    }
                    access::restart(db.as_ref(), unit, &machine, pending);
                }
                Ok::<_, access::Error>(())
            })?;
            Ok(opening)
        }).await?;
        let opening = match checked {
            Ok(m) => Arc::new(m),
            Err(e) => {
                if let Error::Invalid(why) = &e && why.code() != "projects.machine_not_registered" {
                    self.note(&self.refused, id.clone(), why.clone());
                }
                drop(turn);
                tracing::warn!(machine = %id, error = %e, "machine opening refused");
                #[cfg(feature = "dev")]
                if let Some(report) = self.opening_result.get() {
                    let code = if oversized { "1009" } else if e.code().starts_with("link.") { "1008" } else { e.code() };
                    report(&id, Err(code));
                }
                if oversized {
                    link.close(CloseCode::Size, "a machine frame exceeds 64 MiB").await;
                } else {
                    link.close(CloseCode::Policy, "machine opening refused").await;
                }
                return Err(e.into());
            }
        };
        drop(place);
        let (end, mut replaced) = oneshot::channel();
        // Each sidecar has its own buffer and room for an ordered end.
        let capacity = crate::agents::sidecars::Bounds::default().buffer + 1;
        let (down, frames) = mpsc::channel(crate::http::MOST_CONNECTIONS * capacity);
        // Held to the end of this link: `replaced` alone ends it, and closes it with its reason. The
        // binding drops its sender first, and `frames` ending would drop the socket with none.
        let _open = down.clone();
        let new = Bound { given: Default::default(), check: None, opening: opening.clone(), sidecars: HashMap::new(), selections: HashMap::new(), reads: HashMap::new(), down, end: Some(end) };
        {
            let mut bound = self.bound.lock().unwrap();
            if let Some(old) = bound.insert(id.clone(), new) { self.lost(old) }
        }
        self.said.lock().unwrap().insert(id.clone(), (opening.ssh.clone(), opening.data.clone()));
        let mut guard = Binding { server: self, id, opening, armed: true };
        // The commit's notice can precede publication of the new binding.
        self.changed();
        self.wake_lists();
        if let Some((_, queue)) = self.data.get() {
            queue.put(Event::LinkOpened { machine: guard.id.clone() });
            #[cfg(feature = "dev")]
            if let Some(report) = self.opening_result.get() { report(&guard.id, Ok(())) }
        }
        drop(turn);
        let exchange = async {
            let guard = &guard;
            link.send(Frame::encode(&wire::OPENED)?).await?;
            link.exchange(frames, |(frame, _permit)| Frame::encode(frame),
                |message| async move { guard.receive(message.up()?).await }).await
        };
        let result = tokio::select! {
            biased;
            _ = closed => Ok(()),
            _ = &mut replaced => {
                link.close(CloseCode::Normal, "connection replaced").await;
                Ok(())
            }
            r = exchange => r,
        };
        let _turn = self.bind.lock().await;
        if guard.unbind() {
            let db = self.db.clone();
            let id = guard.id.clone();
            if let Err(e) = tokio::task::spawn_blocking(move || projects::disconnected(db.as_ref(), &id)).await? {
                tracing::error!(error = %e, "cannot record machine disconnect");
                self.changed();
                return Err(e.into());
            }
        }
        result
    }

    /// W33. A confirmation repeats the original search, including PATH
    /// lookup for unedited names. Only a matching M5 reaches the writer.
    pub(crate) fn harnesses(&self, caller: &Caller<'_, Sqlite>, id: &MachineId, ask: HarnessRequest) -> Result<Option<Inspection>, access::Error> {
        use access::{Error, Why};
        let db = self.db.as_ref();
        db.read(|v| projects::check_harnesses(db, v, caller, id))?;
        let stale = || Error::Invalid(Why::new("projects.check_again", "Check the programs again."));
        let offline = || Error::Fault(workriver_unit::Fault::unavailable(Why::new("projects.no_answer", "The machine did not answer.")));
        let request = workriver_unit::new_id();
        let (tx, rx) = std::sync::mpsc::channel();
        let previous = {
            let mut all = self.bound.lock().unwrap();
            let b = all.get_mut(id).ok_or_else(offline)?;
            let (programs, previous) = match ask {
                HarnessRequest::Programs(items) => {
                    if items.is_empty() || items.iter().enumerate().any(|(i, p)|
                        !p.valid() || items[..i].iter().any(|earlier| earlier.harness == p.harness)) {
                        return Err(Error::Invalid(Why::new("projects.bad_program", "Choose a program once and give an absolute path.")))
                    }
                    (items, None)
                }
                HarnessRequest::Confirm(number) => {
                    let c = b.check.as_ref().filter(|c| c.request == number).ok_or_else(stale)?;
                    (c.programs.clone(), Some(c.shown.clone().ok_or_else(stale)?))
                }
            };
            b.down.try_send((Down::Harnesses { request: request.clone(), programs: programs.clone() }, None)).map_err(|_| offline())?;
            if let Some(old) = b.check.take().and_then(|c| c.answer) { drop(old.send(None)); }
            b.check = Some(Check { request: request.clone(), programs, answer: Some(tx), shown: None });
            previous
        };
        let answer = rx.recv_timeout(wire::SILENCE);
        // Removed meanwhile, its answer is not given, nor the lack of one.
        db.read(|v| projects::check_harnesses(db, v, caller, id))?;
        let result = answer.map_err(|_| offline())?.ok_or_else(stale)?;
        if previous.as_ref() != Some(&result.programs) {
            let mut all = self.bound.lock().unwrap();
            let c = all.get_mut(id).ok_or_else(offline)?.check.as_mut().filter(|c| c.request == request).ok_or_else(stale)?;
            if result.programs.len() != c.programs.len() || result.programs.iter().zip(&c.programs).any(|(v, p)|
                v.harness != p.harness || p.path.is_some() && p.path != v.path ||
                v.path.as_ref().is_some_and(|path| !Path::new(path).is_absolute()) ||
                v.version.is_some() == v.reason.is_some()) { return Err(stale()) }
            if result.programs.iter().all(|v| v.version.is_some() && v.path.is_some()) {
                c.shown = Some(result.programs.clone());
            }
            return Ok(Some(result))
        }
        db.write(|unit| {
            projects::check_harnesses(db, Sqlite::view(unit), caller, id)?;
            let all = self.bound.lock().unwrap();
            let b = all.get(id).ok_or_else(offline)?;
            b.check.as_ref().filter(|c| c.request == request).ok_or_else(stale)?;
            drop(all);
            let rows: Vec<_> = result.programs.iter().map(|p| crate::agents::Detected {
                harness: p.harness.clone(), path: p.path.clone().unwrap(), version: p.version.clone(), models: None,
            }).collect();
            crate::agents::record_harnesses_in(db, unit, id, &rows)?;
            Ok(None)
        })
    }

    fn lost(&self, old: Bound) {
        if let Some((_, queue)) = self.data.get() {
            for s in old.sidecars.into_values() { queue.put(Event::LinkLost { conn: s.conn }) }
        }
    }

    /// W7 committed: end its link and every read still waiting on it. An opening that read
    /// the machine before the commit publishes its binding in the same turn, so wait for it.
    pub(crate) fn removed(&self, id: &MachineId) {
        let _turn = self.bind.blocking_lock();
        let old = self.bound.lock().unwrap().remove(id);
        if let Some(old) = old { self.lost(old) }
        self.changed();
    }

    async fn check(&self, id: MachineId, headers: &HeaderMap) -> StatusCode {
        use StatusCode as S;
        let Some((parts, _)) = self.data.get() else { return S::SERVICE_UNAVAILABLE };
        let Some(local) = header(headers, "x-workriver-connection").and_then(|s| s.parse::<u64>().ok()) else { return S::BAD_REQUEST };
        let Some(token) = crate::http::sidecar::bearer(headers) else { return S::UNAUTHORIZED };
        let Some(opening) = self.bound(&id) else { return S::SERVICE_UNAVAILABLE };
        let parts = *parts;
        let conn = Conn(self.next.fetch_add(1, Ordering::Relaxed));
        #[cfg(feature = "stand-in")]
        let checked = self.gates.checked.get().cloned();
        let original = opening.clone();
        let check = tokio::task::spawn_blocking(move || {
            let c = caller(parts, &original, &token)?;
            #[cfg(feature = "stand-in")]
            if let Some(tap) = checked { tap(conn) }
            Ok(c)
        }).await;
        let caller = match check {
            Ok(Ok(t)) => t,
            Ok(Err(access::Error::NotAuthenticated(_))) => return S::UNAUTHORIZED,
            _ => return S::SERVICE_UNAVAILABLE,
        };
        let mut all = self.bound.lock().unwrap();
        let Some(bound) = all.get_mut(&id).filter(|b| b.end.is_some() && Arc::ptr_eq(&b.opening, &opening)) else { return S::SERVICE_UNAVAILABLE };
        if bound.sidecars.contains_key(&local) || bound.sidecars.len() >= crate::http::MOST_CONNECTIONS {
            return S::SERVICE_UNAVAILABLE;
        }
        let room = Arc::new(Semaphore::new(crate::agents::sidecars::Bounds::default().buffer));
        bound.sidecars.insert(local, Sidecar { conn, caller, room, closing: false });
        S::OK
    }

    /// The local adapter's entry. The consumer supplies its own recorded target.
    pub fn order(&self, order: MachineOrder) {
        if let Some((parts, _)) = self.data.get() { self.order_on(parts.me, order); }
    }

    /// A full queue ends just this link. The next opening reads what is owed.
    fn route(&self, id: &MachineId, order: MachineOrder) {
        let Some((parts, _)) = self.data.get() else { return };
        let (tx, request) = {
            let mut all = self.bound.lock().unwrap();
            let Some(b) = all.get_mut(id).filter(|b| b.end.is_some()) else { return };
            let request = match &order {
                MachineOrder::Sweep(action, crate::agents::SweepTarget::Processes(_), _) =>
                    Some(b.selections.entry(action.0.clone()).or_insert_with(workriver_unit::new_id).clone()),
                _ => None,
            };
            (b.down.clone(), request)
        };
        // Select the binding before the read. A restart cannot inherit the send.
        let target = match &order {
            MachineOrder::Start(l) => Some((&l.agent, l.generation)),
            MachineOrder::Kill(a, g) => Some((a, *g)),
            MachineOrder::Observe { agent, generation, .. } | MachineOrder::Deadline { agent, generation }
            | MachineOrder::Sweep(_, crate::agents::SweepTarget::Marker { agent, generation }
                | crate::agents::SweepTarget::Before { agent, generation }, _) => Some((agent, *generation)),
            MachineOrder::Sweep(_, crate::agents::SweepTarget::Processes(_), _) => None,
        };
        // W7 commits before unbinding. Even orders without a launch target
        // (deadlines and sweeps) must check the machine of this binding.
        match parts.b.read(|v| {
            if !projects::active(parts.b, v, id)? { return Ok::<_, workriver_unit::Fault>(false) }
            let Some((agent, generation)) = target else { return Ok(true) };
            let Some(a) = crate::agents::agent(parts.b, v, agent)? else { return Ok(false) };
            Ok(a.machine.as_ref() == Some(id) && a.generation == generation
                && crate::agents::start_machine(parts.b, v, &a, generation)?.as_ref() == Some(id)
                && (!matches!(order, MachineOrder::Start(_) | MachineOrder::Kill(..)) || a.state == crate::agents::AgentState::Starting))
        }) {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => {
                tracing::warn!(error = %e, "cannot check the order for this connection");
                self.end_if_current(id, &tx);
                return;
            }
        }
        if access::older(parts.b).is_none() {
            let down = match request {
                Some(request) => Down::Selected { request, order },
                None => Down::Order(order),
            };
            if tx.try_send((down, None)).is_err() { self.end_if_current(id, &tx) }
        }
    }

    fn end_if_current(&self, id: &MachineId, tx: &mpsc::Sender<(Down, Option<OwnedSemaphorePermit>)>) {
        let mut all = self.bound.lock().unwrap();
        // Stop offering this link immediately. Leave its guard to
        // record the disconnect in opening order, outside this read.
        if let Some(b) = all.get_mut(id).filter(|b| b.down.same_channel(tx))
            && b.end.take().is_some() {
            drop(all);
            self.changed();
        }
    }

    fn send(&self, to: Conn, frame: Option<FromDaemon>) -> bool {
        let mut all = self.bound.lock().unwrap();
        for b in all.values_mut() {
            let Some((&conn, sidecar)) = b.sidecars.iter_mut().find(|(_, s)| s.conn == to) else { continue };
            if sidecar.closing || b.end.is_none() { return false }
            let (down, place) = match frame.map(|f| (f, sidecar.room.clone().try_acquire_owned())) {
                Some((frame, Ok(place))) => (Down::Send { conn, frame }, Some(place)),
                // Asked for, or the sidecar's own share is full.
                _ => {
                    sidecar.closing = true;
                    (Down::HangUp { conn }, None)
                }
            };
            let sent = place.is_some();
            if b.down.try_send((down, place)).is_ok() { return sent }
            // Nothing is left out of the channel in silence: the link ends, as for an order.
            if b.end.take().is_some() {
                drop(all);
                self.changed();
            }
            return false;
        }
        false
    }
}

impl Machines for Server {
    fn order_on(&self, machine: &MachineId, order: MachineOrder) {
        #[cfg(feature = "stand-in")]
        if let Some(tap) = self.gates.before_order.get() { tap(&order) }
        self.route(machine, order)
    }

    fn data(&self, machine: &MachineId) -> Option<std::path::PathBuf> {
        self.bound(machine)?.data.clone()
    }

    fn connected(&self) -> Vec<MachineId> { self.connected().into_iter().collect() }

    // Only the binding that sent this fresh request owns the sender.
    // A cut drops it, including when the same service opens again.
    fn ask(&self, machine: &MachineId, ask: Ask) -> Result<Answer, access::Error> {
        let request = workriver_unit::new_id();
        let (tx, rx) = std::sync::mpsc::channel();
        {
            let mut all = self.bound.lock().unwrap();
            let b = all.get_mut(machine).ok_or_else(|| reads::away(machine))?;
            if b.reads.len() >= MOST_READS { return Err(reads::failed()) }
            b.down.try_send((Down::Processes { request: request.clone(), ask }, None)).map_err(|_| reads::failed())?;
            b.reads.insert(request.clone(), tx);
        }
        match rx.recv().map_err(|_| reads::away(machine))? {
            Ok(Answer::Missing { unavailable: true }) => Err(crate::agents::output::unavailable()),
            Ok(answer) => Ok(answer),
            Err(reason) if reason == wire::TOO_LARGE => Err(access::Error::Invalid(access::Why::new(
                "machine.read_too_large", "The machine could not complete the read. The reply is too large to send."))),
            Err(_) => Err(reads::failed()),
        }
    }
}

impl Runtime for Server {
    fn order(&'static self, order: MachineOrder, _: &mut Vec<Event>) {
        self.order(order);
    }

    fn machines(&self) -> Option<&dyn Machines> { Some(self) }

    fn processes(&self) -> Result<Seen, String> {
        let (parts, _) = self.data.get().ok_or("the machine is cut off")?;
        match self.ask(parts.me, Ask::Processes).map_err(|e| e.to_string())? {
            Answer::Processes(seen) => Ok(seen),
            _ => Err("invalid process answer".into()),
        }
    }

    fn publish(&self, to: Conn, frame: FromDaemon) -> bool {
        #[cfg(feature = "stand-in")]
        if let Some(tap) = self.gates.before_frame.get() { tap(to, &frame) }
        self.send(to, Some(frame))
    }

    fn hang_up(&self, to: Conn) {
        self.send(to, None);
    }

    fn hang_up_all(&self) {
        for b in self.bound.lock().unwrap().values_mut() { b.end.take(); }
    }
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

fn caller(parts: Parts, opening: &Opening, token: &Secret) -> Result<Caller<'static, Sqlite>, access::Error> {
    let credential = access::authenticate(parts.b, token.expose())?;
    let caller = Caller::new(credential, Connection { on_hello: true }, parts.facts);
    parts.b.read(|view| {
        let wrong = || access::Error::NotAuthenticated("not a sidecar on this machine".into());
        let p = caller.principal(view)?;
        let (id, generation) = p.sidecar().ok_or_else(wrong)?;
        let a = crate::agents::agent(parts.b, view, id)?.ok_or_else(wrong)?;
        let machine = crate::agents::start_machine(parts.b, view, &a, generation)?
            .filter(|m| m.as_str() == opening.machine && Some(m) == a.machine.as_ref() && a.generation == generation).ok_or_else(wrong)?;
        let m = projects::machine(parts.b, view, &machine)?.ok_or_else(wrong)?;
        if m.state != projects::MachineState::Active || m.command_table.as_ref() != Some(&opening.command_table) {
            return Err(wrong());
        }
        Ok(())
    })?;
    Ok(caller)
}

struct Binding<'a> {
    server: &'a Server,
    id: MachineId,
    opening: Arc<Opening>,
    armed: bool,
}

impl Drop for Binding<'_> {
    fn drop(&mut self) {
        // Cancellation or unwinding cannot await the ordered disconnect write.
        if self.armed && self.unbind() { self.server.changed() }
    }
}

impl Binding<'_> {
    fn unbind(&mut self) -> bool {
        self.armed = false;
        let old = {
            let mut all = self.server.bound.lock().unwrap();
            if !all.get(&self.id).is_some_and(|b| Arc::ptr_eq(&b.opening, &self.opening)) { return false }
            all.remove(&self.id).unwrap()
        };
        self.server.lost(old);
        true
    }

    // Lookup and enqueue are both fenced by this M1. A check may have
    // finished after its link was replaced, even by the same machine start.
    fn current<T>(&self, f: impl FnOnce(&mut Bound) -> T) -> Option<T> {
        self.server.bound.lock().unwrap().get_mut(&self.id)
            .filter(|b| Arc::ptr_eq(&b.opening, &self.opening)).map(f)
    }

    /// The entry's judgement of what came on `conn`. One that is not of the token there ends
    /// that connection alone.
    async fn judge(&self, conn: u64, entry: impl FnOnce(&Caller<'static, Sqlite>, Conn) -> Result<(AgentId, Event), access::Error> + Send + 'static) -> anyhow::Result<Option<Event>> {
        let Some((conn, c)) = self.current(|b| b.sidecars.get(&conn).filter(|s| !s.closing).map(|s| (s.conn, s.caller.clone()))).flatten() else { return Ok(None) };
        let Ok((_, event)) = tokio::task::spawn_blocking(move || entry(&c, conn)).await? else {
            self.server.publish(conn, FromDaemon::Refused { reason: "sidecar identity".into() });
            self.server.hang_up(conn);
            return Ok(None);
        };
        Ok(Some(event))
    }

    async fn receive(&self, up: Result<Up, (u64, u32)>) -> anyhow::Result<()> {
        let (parts, queue) = self.server.data.get().context("unexpected machine frame after opening")?;
        let parts = *parts;
        let event = match up {
            Ok(Up::Code(answer)) => return self.said(answer).await,
            Err((conn, protocol)) => {
                let Some(event) = self.judge(conn, move |c, conn| parts.agents.other_protocol(c, conn, protocol)).await? else { return Ok(()) };
                event
            }
            Ok(Up::Observation { report: Report::Spawned(..) | Report::Killed(..), .. }) =>
                bail!("an order result requires HTTP"),
            Ok(Up::End { conn }) => {
                self.current(|b| {
                    if let Some(s) = b.sidecars.remove(&conn) { queue.put(Event::Disconnected { conn: s.conn }) }
                });
                return Ok(());
            }
            Ok(Up::Frame { conn, frame }) => {
                let Some(event) = self.judge(conn, move |c, conn| parts.agents.frame(c, conn, frame)).await? else { return Ok(()) };
                event
            }
            Ok(report) => {
                let id = self.id.clone();
                let Some(event) = tokio::task::spawn_blocking(move || {
                    let (agent, generation) = match &report {
                        Up::Observation { agent, generation, .. } | Up::Exited { agent, generation, .. } => (agent.clone(), *generation),
                        _ => unreachable!(),
                    };
                    let valid = parts.b.read(|v| {
                        if !projects::active(parts.b, v, &id)? { return Ok::<_, workriver_unit::Fault>(false) }
                        let Some(a) = crate::agents::agent(parts.b, v, &agent)? else { return Ok(false) };
                        Ok(a.machine.as_ref() == Some(&id) && a.generation == generation
                            && crate::agents::start_machine(parts.b, v, &a, generation)?.as_ref() == Some(&id))
                    })?;
                    Ok::<_, anyhow::Error>(valid.then(|| match report {
                        Up::Observation { report, .. } => Event::Report { agent, generation, report },
                        Up::Exited { child, error, .. } => Event::ChildExited { agent, generation, child: ChildId(child), error },
                        _ => unreachable!(),
                    }))
                }).await?? else { return Ok(()) };
                event
            }
        };
        #[cfg(feature = "stand-in")]
        if let Some(tap) = self.server.gates.notice.get() { tap(&event) }
        if let Some(admit) = self.current(|_| queue.admit(event)) {
            let queued = admit.await;
            self.current(|_| queue.enqueue(queued));
        }
        Ok(())
    }
}

/// M7 is history, including output from a start that has already ended.
async fn output(State(server): State<Arc<Server>>, headers: HeaderMap, request: Result<axum::Json<wire::Output>, axum::extract::rejection::JsonRejection>) -> Response {
    #[cfg(feature = "stand-in")]
    {
        let _ = server.gates.output_requested.set(());
        if let Some(status) = server.gates.answering_output.get().and_then(|answer| answer()) {
            return StatusCode::from_u16(status).unwrap().into_response()
        }
    }
    use StatusCode as S;
    let Some(&(parts, _)) = server.data.get() else { return (S::SERVICE_UNAVAILABLE, "service not ready").into_response() };
    let Some(source) = header(&headers, wire::MACHINE).and_then(|id| MachineId::parse(id).ok()) else {
        return (S::UNAUTHORIZED, "wrong machine").into_response()
    };
    let Some(table) = header(&headers, "x-workriver-command-table").map(str::to_owned) else {
        return (S::BAD_REQUEST, "missing command table").into_response()
    };
    let wire::Output { compare, agent, file, generation, page, stopped } = match request {
        Ok(axum::Json(r)) => r,
        Err(e) => return (S::BAD_REQUEST,e.body_text()).into_response(),
    };
    let valid = |file: &str| file.len() == 32 && file.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
    let result = tokio::task::spawn_blocking(move || -> anyhow::Result<Response> {
        let checked = parts.b.read(|v| -> Result<_, workriver_unit::Fault> {
            let Some(m) = projects::machine(parts.b,v,&source)? else {
                return Ok(Err((S::UNAUTHORIZED, "wrong machine").into_response()))
            };
            if m.state == projects::MachineState::Removed { return Ok(Err(gone())) }
            if let Some(items) = &compare
                && (agent.is_some() || generation.is_some() || page.is_some() || file.is_some() || stopped.is_some()
                    || items.len() > wire::COMPARE || items.iter().any(|(_,f,g,_)| !valid(f) || *g == 0))
            {
                return Ok(Err((S::BAD_REQUEST,"invalid output comparison").into_response()))
            }
            // The owner and the last start come from the same read as the machine.
            let mut owned = Vec::new();
            for (a, g) in agent.iter().map(|a| (a,generation)).chain(compare.iter().flatten().map(|(a,_,g,_)| (a,Some(*g)))) {
                owned.push(match crate::agents::agent(parts.b, v, a)? {
                    Some(a) => match g {
                        Some(g @ 1..) => crate::agents::start_machine(parts.b, v, &a, g)?.as_ref() == Some(&source),
                        _ => a.machine.as_ref() == Some(&source), // malformed request, checked below
                    },
                    None => false,
                });
            }
            Ok(Ok((m, owned)))
        })?;
        let (m, owned) = match checked { Ok(pair) => pair, Err(response) => return Ok(response) };
        if agent.is_some() && !owned[0] {
            return Ok((S::UNAUTHORIZED, "not this machine's agent, or a start it never had").into_response())
        }
        let Some(known) = m.command_table else {
            return Ok((S::SERVICE_UNAVAILABLE, "machine not registered yet").into_response())
        };
        if known != table { return Ok((S::UNAUTHORIZED, "wrong command table").into_response()) }
        if let Some(items) = compare {
            use wire::Difference::*;
            let mut differences = Vec::new();
            let files = items.iter().zip(owned).map(|((a,file,g,_),ours)| ours.then_some((a,file.as_str(),*g)));
            let positions = parts.output.positions(files)?;
            for (i, ((agent,file,generation,head),p)) in items.into_iter().zip(positions).enumerate() {
                let Some(p) = p else { differences.push(Refused(i,401)); continue };
                if p.seq < head || p.parts != 0 {
                    differences.push(Behind(i,p.seq,p.bytes,p.parts));
                } else {
                    parts.output.level(&agent, &file, generation);
                }
            }
            return Ok(axum::Json(differences).into_response())
        }
        let (Some(agent), Some(generation @ 1..)) = (agent,generation) else {
            return Ok((S::BAD_REQUEST, "expected an agent and its start number").into_response())
        };
        if file.as_deref().is_some_and(|f| !valid(f)) {
            let reason = "invalid output file identity";
            parts.output.stop(&agent, None, generation, reason.into());
            return Ok((S::BAD_REQUEST, reason).into_response())
        }
        let file = match (file, stopped) {
            (file, Some(wire::Stop::Source)) if page.is_none() => {
                parts.output.stop(&agent, file.as_deref(), generation, "source".into());
                return Ok(wire::confirmed())
            }
            (Some(file), None) => file,
            _ => return Ok((S::BAD_REQUEST, "expected a file or a source error").into_response()),
        };
        let stored = match page.map(|p| p.checked(generation)).transpose() {
            // The cards first: a page whose card was not written is sent again.
            Ok(Some(page)) => {
                crate::agents::question::cards(parts.b, parts.chat, &agent, &file, generation, page.messages())?;
                parts.output.append(&agent, &file, generation, &page)?
            }
            Ok(None) => parts.output.position(&agent, &file, generation)?,
            Err(reason) => {
                parts.output.stop(&agent, Some(&file), generation, reason.clone());
                return Ok((S::BAD_REQUEST, reason).into_response())
            }
        };
        Ok(axum::Json(stored).into_response())
    }).await;
    match result {
        Ok(Ok(answer)) => answer,
        Ok(Err(e)) => (S::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
        Err(e) => (S::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// HTTP confirmation belongs to the order, across changes of the link.
/// Never hold the socket's worker or the machine bindings across the commit.
async fn outcome(State(server): State<Arc<Server>>, headers: HeaderMap, axum::Json(answer): axum::Json<Outcome>) -> Response {
    use StatusCode as S;
    let Some((parts, queue)) = server.data.get() else { return S::SERVICE_UNAVAILABLE.into_response() };
    let Some(table) = header(&headers, "x-workriver-command-table").map(str::to_owned) else { return S::BAD_REQUEST.into_response() };
    let Some(machine) = header(&headers, wire::MACHINE).and_then(|s| MachineId::parse(s).ok()) else { return S::UNAUTHORIZED.into_response() };
    let parts = *parts;
    let id = machine.clone();
    let checked = tokio::task::spawn_blocking(move || {
        let result = access::reaching(parts.b, |unit| {
            let view = Sqlite::view(unit);
            let Some(m) = projects::machine(parts.b, view, &id)? else { return Ok(Err(S::UNAUTHORIZED)) };
            if m.state == projects::MachineState::Removed { return Ok(Err(S::GONE)) }
            if m.command_table.as_ref() != Some(&table) { return Ok(Err(S::UNAUTHORIZED)) }

            // A sweep must name the same target as its action. A failure can
            // precede the machine reading the target, so check the action too.
            let mut selected = None;
            let owner = match &answer {
                Outcome::Selected { request, swept } if swept.of.is_none() && swept.action.0.starts_with("order:") => {
                    selected = Some((swept.action.0.clone(), request.clone()));
                    None
                }
                Outcome::Selected { .. } => return Ok(Err(S::UNAUTHORIZED)),
                Outcome::Start { generation: 0, .. } => return Ok(Err(S::BAD_REQUEST)),
                Outcome::Start { agent, generation, .. } | Outcome::End { agent, generation, .. } => Some((agent.clone(), *generation)),
                Outcome::Sweep(s) => {
                    if let Some(launch) = s.action.launch_of() {
                        if s.of.as_ref().is_some_and(|target| target != &launch) { return Ok(Err(S::UNAUTHORIZED)) }
                        Some(launch)
                    } else if let Some(thing) = crate::delivery::thing_of(&s.action.0)
                        && s.action.0 == crate::delivery::close_id(&thing) {
                        let Some(d) = parts.deliveries.delivery(view, &thing)? else { return Ok(Err(S::UNAUTHORIZED)) };
                        if d.kind != crate::delivery::Kind::Close
                            || s.of.as_ref().is_some_and(|(a,g)| a != &d.agent || Some(*g) != d.generation) {
                            return Ok(Err(S::UNAUTHORIZED))
                        }
                        Some((d.agent, d.generation.ok_or_else(|| access::Error::Invalid("missing close generation".into()))?))
                    } else {
                        return Ok(Err(S::UNAUTHORIZED))
                    }
                }
            };
            let mut proof = None;
            if let Some((agent,g)) = &owner {
                match crate::agents::agent(parts.b, view, agent)? {
                    Some(a) if *g <= a.generation => {
                        if crate::agents::start_machine(parts.b, view, &a, *g)?.as_ref() != Some(&id) { return Ok(Err(S::UNAUTHORIZED)) }
                        // Acknowledge the original machine's late report without
                        // handing a previous start to the current consumer.
                        if a.generation != *g || a.machine.as_ref() != Some(&id) { return Ok(Err(S::OK)) }
                    }
                    _ if matches!(answer, Outcome::Start { .. }) => proof = ahead(parts.b, unit, &id, agent, *g)?,
                    _ => return Ok(Err(S::UNAUTHORIZED)),
                }
            }
            Ok::<_, access::Error>(Ok((selected, access::older(parts.b).or(proof))))
        });
        (answer, result)
    }).await;
    let (answer, selected) = match checked {
        Ok((answer, Ok(Ok((selected, None))))) => (answer, selected),
        Ok((_, Ok(Ok((_, Some(why)))))) => return (S::SERVICE_UNAVAILABLE, why.to_string()).into_response(),
        Ok((_, Err(access::Error::Invalid(_)))) => return S::UNAUTHORIZED.into_response(),
        Ok((_, Ok(Err(S::OK)))) => return wire::confirmed(),
        Ok((_, Ok(Err(S::GONE)))) => return gone(),
        Ok((_, Ok(Err(status)))) => return status.into_response(),
        _ => return S::SERVICE_UNAVAILABLE.into_response(),
    };
    let event = match answer {
        Outcome::Start { agent, generation, result, before, left } => {
            queue.put(Event::Report { agent: agent.clone(), generation, report: Report::Accepted { left } });
            Event::Report { agent, generation, report: Report::Spawned(result, before) }
        }
        Outcome::End { agent, generation, result, not_started } =>
            Event::Report { agent, generation, report: Report::Killed(result, not_started) },
        Outcome::Sweep(s) | Outcome::Selected { swept:s, .. } => Event::Swept(s),
    };
    let settled = if let Some((action, request)) = &selected {
        // A repeated POST can be for an action already settled or for
        // a lost binding. Stop its retries without taking its result.
        let all = server.bound.lock().unwrap();
        if all.get(&machine).and_then(|b| b.selections.get(action)) != Some(request) {
            return wire::confirmed()
        }
        queue.settling(event)
    } else {
        queue.settling(event)
    };
    if settled.await != Ok(true) { return S::SERVICE_UNAVAILABLE.into_response() }
    if let Some((action, request)) = selected && let Some(b) = server.bound.lock().unwrap().get_mut(&machine) {
        if b.selections.get(&action) == Some(&request) { b.selections.remove(&action); }
    }
    wire::confirmed()
}

async fn harnesses(State(server): State<Arc<Server>>, headers: HeaderMap, axum::Json(answer): axum::Json<Inspection>) -> Response {
    if header(&headers, wire::MACHINE) != Some(&answer.machine) { return StatusCode::UNAUTHORIZED.into_response() }
    with_reader(&server, &headers, |b| {
        if let Some(tx) = b.check.as_mut().filter(|c| c.request == answer.request).and_then(|c| c.answer.take()) {
            drop(tx.send(Some(answer)));
        }
    })
}

/// A read belongs to one binding. Its request id is fresh even across restarts.
async fn processes(State(server): State<Arc<Server>>, headers: HeaderMap, axum::Json(answer): axum::Json<wire::Processes>) -> Response {
    with_reader(&server, &headers, |b| {
        if let Some(read) = b.reads.remove(&answer.request) { drop(read.send(answer.result)); }
    })
}

fn with_reader(server: &Server, headers: &HeaderMap, f: impl FnOnce(&mut Bound)) -> Response {
    let Some(id) = header(headers, wire::MACHINE).and_then(|s| MachineId::parse(s).ok()) else { return StatusCode::BAD_REQUEST.into_response() };
    let Some(table) = header(headers, "x-workriver-command-table") else { return StatusCode::BAD_REQUEST.into_response() };
    let mut all = server.bound.lock().unwrap();
    let Some(b) = all.get_mut(&id).filter(|b| b.opening.command_table == table) else { return StatusCode::UNAUTHORIZED.into_response() };
    // A confirmation can be lost after the reader got its answer.
    f(b);
    wire::confirmed()
}

// A newer request before M5 answers the old caller at once. Exercise the other order
// too: M5 already reached the caller, but the writer has yet to check it.
#[test]
fn x13_rechecks_the_request_and_registration_even_after_m5() {
    use workriver_unit::new_id;
    let root = tempfile::tempdir().unwrap();
    let server = Server::new(Arc::new(Sqlite::open_main(root.path()).unwrap()));
    let facts = crate::agents::AccessFacts { b: server.db.as_ref() };
    let who = super::tests::user(&facts);
    let id = MachineId::parse(&new_id()).unwrap();
    projects::add_machine(facts.b, &who, &id, "desk").unwrap();
    let opening = Arc::new(Opening { data: None, ssh: None, version: None, machine: id.to_string(), start: new_id(), command_table: new_id(), remaining: vec![], acted: vec![], lines: false });
    let (down, mut rx) = mpsc::channel(1);
    server.bound.lock().unwrap().insert(id.clone(), Bound {
        given: Default::default(),
        check: None, opening, sidecars: HashMap::new(), selections: HashMap::new(), reads: HashMap::new(), down, end: Some(oneshot::channel().0),
    });
    for remove in [false, true] {
        let path = Some("/bin/claude".to_owned());
        let programs = vec![Candidate { harness: "claude".into(), path: path.clone(), version: Some("2.1.340".into()), reason: None }];
        let request = new_id();
        server.bound.lock().unwrap().get_mut(&id).unwrap().check = Some(Check {
            request: request.clone(), programs: vec![Program { harness: "claude".into(), path }], answer: None, shown: Some(programs.clone()),
        });
        std::thread::scope(|scope| {
            let confirm = scope.spawn(|| server.harnesses(&who, &id, HarnessRequest::Confirm(request)));
            while rx.is_empty() {
                assert!(!confirm.is_finished(), "confirmation returned before O5");
                std::thread::yield_now();
            }
            let (Down::Harnesses { request, .. }, _) = rx.try_recv().unwrap() else { panic!("expected O5") };
            if remove { crate::agents::remove_machine(facts.b, &who, &MachineId::parse(&new_id()).unwrap(), &id).unwrap() }
            let mut all = server.bound.lock().unwrap();
            let check = all.get_mut(&id).unwrap().check.as_mut().unwrap();
            assert!(check.answer.take().unwrap().send(Some(Inspection { machine: id.to_string(), request, programs })).is_ok());
            if !remove { check.request = new_id() }
            drop(all);
            let e = confirm.join().unwrap().err().expect("a stale result was written");
            assert_eq!(e.code(), if remove { "projects.machine_removed" } else { "projects.check_again" });
        });
    }
}

/// The channel to a machine is one for all it is sent. What does not go into it is not left out
/// in silence: the link ends, and its next opening says everything again. Red: a `recorded` was
/// dropped, the link stayed, and the start waited for it for ever.
#[test]
fn a_frame_or_a_hang_up_that_a_full_channel_does_not_take_ends_the_link() {
    use workriver_unit::new_id;
    let root = tempfile::tempdir().unwrap();
    let server = Server::new(Arc::new(Sqlite::open_main(root.path()).unwrap()));
    let db: &'static Arc<Sqlite> = Box::leak(Box::new(server.db.clone()));
    let facts: &'static _ = Box::leak(Box::new(crate::agents::AccessFacts { b: db.as_ref() }));
    let id = MachineId::parse(&new_id()).unwrap();
    for hang_up in [false, true] {
        let opening = Arc::new(Opening { data: None, ssh: None, version: None, machine: id.to_string(), start: new_id(), command_table: new_id(), remaining: vec![], acted: vec![], lines: false });
        let ((down, mut rx), (end, mut ended)) = (mpsc::channel(1), oneshot::channel());
        // The sidecar's own share has room.
        let sidecar = Sidecar { conn: Conn(7), caller: super::tests::user(facts), room: Arc::new(Semaphore::new(8)), closing: false };
        server.bound.lock().unwrap().insert(id.clone(), Bound {
            given: Default::default(),
            check: None, opening, sidecars: HashMap::from([(1, sidecar)]), selections: HashMap::new(), reads: HashMap::new(), down, end: Some(end),
        });
        assert!(server.publish(Conn(7), FromDaemon::Recorded { seq: 1 }));
        assert!(server.bound(&id).is_some() && ended.try_recv() == Err(oneshot::error::TryRecvError::Empty));
        if hang_up { server.hang_up(Conn(7)) } else { assert!(!server.publish(Conn(7), FromDaemon::Recorded { seq: 2 })) }
        assert!(server.bound(&id).is_none(), "hang up: {hang_up}");
        assert_eq!(ended.try_recv(), Err(oneshot::error::TryRecvError::Closed), "the connection is woken to end");
        assert!(matches!(rx.try_recv(), Ok((Down::Send { conn: 1, frame: FromDaemon::Recorded { seq: 1 } }, _))));
    }
}
