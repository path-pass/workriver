//! The data service's listener (machines.md 3.1).
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::{Context, bail};
use axum::{Extension, Router, extract::{Request, State}, http::{HeaderMap, StatusCode}, response::{IntoResponse, Response}, routing::{get, post}};
use hyper_util::rt::TokioIo;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};
use tokio_tungstenite::{WebSocketStream, tungstenite::{handshake::server::create_response, protocol::{Role, frame::coding::CloseCode}}};
use workriver_sidecar::protocol::FromDaemon;
use workriver_unit::Backend;

use super::wire::{self, Down, Frame, Link, Opening, Up};
use crate::access::{self, Caller, Connection, Facts, Secret};
use crate::agents::{ChildId, Conn, Event, Handle, Report};
use crate::http::Accepted;
use crate::ids::MachineId;
use crate::node::Parts;
use crate::{projects, store::Sqlite};

pub struct Listener {
    socket: UnixListener,
    _lock: File,
}

impl Listener {
    pub async fn bind(data: &Path) -> anyhow::Result<Self> {
        let path = data.join("api.sock");
        super::check_path(&path)?;
        let lock = crate::node::serve_lock(data)?;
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
            .route("/api/v1/sidecar", post(sidecar))
            .with_state(server);
        let (_stop, stop) = oneshot::channel();
        crate::http::serve_within(self.socket, app, stop, crate::http::MOST_CONNECTIONS).await;
        Ok(())
    }
}

async fn upgrade(State(server): State<Arc<Server>>, Extension(mut accepted): Extension<Accepted>, mut req: Request) -> Response {
    let mut ids = req.headers().get_all(wire::MACHINE).iter();
    let Some(id) = ids.next().and_then(|id| MachineId::parse(id.to_str().ok()?).ok()) else { return StatusCode::BAD_REQUEST.into_response() };
    if ids.next().is_some() { return StatusCode::BAD_REQUEST.into_response() }
    let on = hyper::upgrade::on(&mut req);
    let Ok(mut response) = create_response(&req.map(|_| ())) else { return StatusCode::BAD_REQUEST.into_response() };
    let db = server.db.clone();
    let machine = id.clone();
    match tokio::task::spawn_blocking(move || db.read(|v| projects::machine(db.as_ref(), v, &machine))).await {
        Ok(Ok(Some(_))) => {}
        Ok(Ok(None)) => return StatusCode::UNAUTHORIZED.into_response(),
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
    let place = server.place(&id).await;
    // A check for an earlier upgrade must never reserve a number on its
    // replacement, even when both belong to the same machine process.
    let binding = workriver_unit::new_id();
    response.headers_mut().insert("x-workriver-link", binding.parse().unwrap());
    tokio::spawn(async move {
        let serve = async {
            let socket = WebSocketStream::from_raw_socket(wire::Measured::new(TokioIo::new(on.await?)), Role::Server, Some(wire::config())).await;
            server.connection(id, binding, Link::new(socket), accepted.at + wire::SILENCE, place).await
        };
        tokio::select! {
            _ = accepted.closed.changed() => {}
            result = serve => if let Err(e) = result {
                tracing::debug!(error = %e, "machine connection ended");
            }
        }
    });
    response.map(|_| axum::body::Body::empty())
}

#[derive(Clone)]
pub struct Refusal {
    pub at: SystemTime,
    pub reason: String,
}

async fn sidecar(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    let Some(id) = header(&headers, wire::MACHINE).and_then(|s| MachineId::parse(s).ok()) else { return StatusCode::BAD_REQUEST.into_response() };
    match server.check(id, &headers).await {
        StatusCode::OK => "ok".into_response(),
        status => status.into_response(),
    }
}

struct Sidecar {
    conn: Conn,
    caller: Caller<'static, Sqlite>,
    room: Arc<Semaphore>,
    closing: bool,
}

struct Bound {
    opening: Arc<Opening>,
    binding: String,
    sidecars: HashMap<u64, Sidecar>,
    down: mpsc::Sender<(Down, Option<OwnedSemaphorePermit>)>,
    // Replacing the binding drops the sender and wakes the old connection.
    _end: oneshot::Sender<()>,
}

pub struct Server {
    db: Arc<Sqlite>,
    // At most four incomplete 64 MiB inventories, independent of ordinary HTTP.
    opening: tokio::sync::Mutex<VecDeque<(MachineId, watch::Sender<()>)>>,
    data: Option<(Parts, Handle)>,
    next: AtomicU64,
    #[cfg(feature = "stand-in")]
    pub notice: Option<Arc<dyn Fn(&Event) + Send + Sync>>,
    bound: Mutex<HashMap<MachineId, Bound>>,
    refused: Mutex<HashMap<MachineId, Refusal>>,
}

impl Server {
    pub fn new(db: Arc<Sqlite>) -> Self {
        Self { db, opening: Default::default(), data: None, next: AtomicU64::new(1),
            #[cfg(feature = "stand-in")]
            notice: None,
            bound: Mutex::default(), refused: Mutex::default() }
    }

    pub(crate) fn on(db: Arc<Sqlite>, parts: Parts, handle: Handle) -> Self {
        Self { data: Some((parts, handle)), ..Self::new(db) }
    }

    pub fn bound(&self, id: &MachineId) -> Option<Arc<Opening>> {
        self.bound.lock().unwrap().get(id).map(|b| b.opening.clone())
    }

    pub fn refused(&self, id: &MachineId) -> Option<Refusal> {
        self.refused.lock().unwrap().get(id).cloned()
    }

    /// Only unfinished openings compete for these four places. Give
    /// preference to replacing this machine's own oldest attempt.
    async fn place(&self, id: &MachineId) -> watch::Receiver<()> {
        let mut waiting = self.opening.lock().await;
        waiting.retain(|(_, tx)| !tx.is_closed());
        if waiting.len() == 4 {
            let oldest = waiting.iter().position(|(m, _)| m == id).unwrap_or(0);
            let (_, end) = waiting.remove(oldest).unwrap();
            end.send_replace(());
            end.closed().await;
        }
        let (end, place) = watch::channel(());
        waiting.push_back((id.clone(), end));
        place
    }

    async fn connection(&self, id: MachineId, binding: String, mut link: Link, until: tokio::time::Instant, mut place: watch::Receiver<()>) -> anyhow::Result<()> {
        // Only a complete M1 (or a frame rejected for size) is an
        // opening. EOF, silence and a failed upgrade are transport ends.
        let frame = tokio::select! {
            biased;
            _ = place.changed() => return Ok(()),
            _ = tokio::time::sleep_until(until) => bail!("no complete opening within 30 seconds"),
            frame = link.receive() => frame,
        };
        let opening = match frame {
            Ok(frame) => frame.decode::<Opening>(),
            Err(e) if wire::oversized(&e) => Err(e),
            Err(e) => return Err(e),
        };
        let db = self.db.clone();
        let machine = id.clone();
        let checked = tokio::task::spawn_blocking(move || -> anyhow::Result<Opening> {
            let opening = opening?;
            opening.check(&machine)?;
            projects::open_machine(db.as_ref(), &machine, &opening.command_table)?;
            Ok(opening)
        }).await?;
        let opening = match checked {
            Ok(m) => Arc::new(m),
            Err(e) => {
                tracing::warn!(machine = %id, error = %e, "machine opening refused");
                if !matches!(e.downcast_ref::<crate::access::Error>(), Some(crate::access::Error::Fault(_))) {
                    self.refused.lock().unwrap().insert(id, Refusal { at: SystemTime::now(), reason: e.to_string() });
                }
                if wire::oversized(&e) {
                    link.close(CloseCode::Size, "a machine frame exceeds 64 MiB").await;
                } else {
                    link.close(CloseCode::Policy, "machine opening refused").await;
                }
                return Err(e);
            }
        };
        drop(place);
        let (end, mut replaced) = oneshot::channel();
        // Each sidecar has its own buffer and room for an ordered end.
        let capacity = crate::agents::sidecars::Bounds::default().buffer + 1;
        let (down, frames) = mpsc::channel(crate::http::MOST_CONNECTIONS * capacity);
        let new = Bound { opening: opening.clone(), binding, sidecars: HashMap::new(), down, _end: end };
        {
            let mut bound = self.bound.lock().unwrap();
            if let Some(old) = bound.insert(id.clone(), new) { self.lost(old) }
        }
        let guard = Binding { server: self, id, opening };
        if let Some((_, queue)) = &self.data {
            queue.put(Event::LinkOpened { machine: guard.id.clone() });
        }
        let guard = &guard;
        tokio::select! {
            biased;
            _ = &mut replaced => {
                link.close(CloseCode::Normal, "connection replaced").await;
                Ok(())
            }
            r = link.exchange(frames, |(frame, _permit)| Frame::encode(frame),
                |message| async move { guard.receive(message.decode()?).await }) => r,
        }
    }

    fn lost(&self, old: Bound) {
        if let Some((_, queue)) = &self.data {
            for s in old.sidecars.into_values() { queue.put(Event::LinkLost { conn: s.conn }) }
        }
    }

    async fn check(&self, id: MachineId, headers: &HeaderMap) -> StatusCode {
        use StatusCode as S;
        let Some((parts, _)) = &self.data else { return S::SERVICE_UNAVAILABLE };
        let Some(binding) = header(headers, "x-workriver-link") else { return S::BAD_REQUEST };
        let Some(local) = header(headers, "x-workriver-connection").and_then(|s| s.parse::<u64>().ok()) else { return S::BAD_REQUEST };
        let Some(token) = crate::http::sidecar::bearer(headers) else { return S::UNAUTHORIZED };
        let opening = self.bound.lock().unwrap().get(&id).filter(|b| b.binding == binding).map(|b| b.opening.clone());
        let Some(opening) = opening else { return S::SERVICE_UNAVAILABLE };
        let parts = *parts;
        let check = tokio::task::spawn_blocking(move || caller(parts, &opening, &token)).await;
        let caller = match check {
            Ok(Ok(t)) => t,
            Ok(Err(access::Error::NotAuthenticated(_))) => return S::UNAUTHORIZED,
            _ => return S::SERVICE_UNAVAILABLE,
        };
        let mut all = self.bound.lock().unwrap();
        let Some(bound) = all.get_mut(&id).filter(|b| b.binding == binding) else { return S::SERVICE_UNAVAILABLE };
        if bound.sidecars.contains_key(&local) || bound.sidecars.len() >= crate::http::MOST_CONNECTIONS {
            return S::SERVICE_UNAVAILABLE;
        }
        let conn = Conn(self.next.fetch_add(1, Ordering::Relaxed));
        let room = Arc::new(Semaphore::new(crate::agents::sidecars::Bounds::default().buffer));
        bound.sidecars.insert(local, Sidecar { conn, caller, room, closing: false });
        S::OK
    }

    pub fn publish(&self, to: Conn, frame: FromDaemon) -> bool {
        self.send(to, Some(frame))
    }

    pub fn hang_up(&self, to: Conn) {
        self.send(to, None);
    }

    fn send(&self, to: Conn, frame: Option<FromDaemon>) -> bool {
        let mut all = self.bound.lock().unwrap();
        for b in all.values_mut() {
            let Some((&conn, sidecar)) = b.sidecars.iter_mut().find(|(_, s)| s.conn == to) else { continue };
            if sidecar.closing { return false }
            if let Some(frame) = frame && let Ok(place) = sidecar.room.clone().try_acquire_owned() {
                return b.down.try_send((Down::Send { conn, frame }, Some(place))).is_ok();
            }
            sidecar.closing = true;
            let _ = b.down.try_send((Down::HangUp { conn }, None));
            return false;
        }
        false
    }

    pub fn hang_up_all(&self) {
        for (_, b) in self.bound.lock().unwrap().drain() { self.lost(b) }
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
        let (id, _) = p.sidecar().ok_or_else(wrong)?;
        let row = parts.facts.agent(view, id)?.ok_or_else(wrong)?;
        let machine = row.agent.machine.filter(|m| m.as_str() == opening.machine).ok_or_else(wrong)?;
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
}

impl Binding<'_> {
    // Lookup and enqueue are both fenced by this M1. A check may have
    // finished after its link was replaced, even by the same machine start.
    fn current<T>(&self, f: impl FnOnce(&mut Bound) -> T) -> Option<T> {
        self.server.bound.lock().unwrap().get_mut(&self.id)
            .filter(|b| Arc::ptr_eq(&b.opening, &self.opening)).map(f)
    }

    async fn receive(&self, up: Up) -> anyhow::Result<()> {
        let (parts, queue) = self.server.data.as_ref().context("unexpected machine frame after opening")?;
        let parts = *parts;
        let event = match up {
            Up::End { conn } => {
                self.current(|b| {
                    if let Some(s) = b.sidecars.remove(&conn) { queue.put(Event::Disconnected { conn: s.conn }) }
                });
                return Ok(());
            }
            Up::Frame { conn, frame } => {
                let Some((conn, c)) = self.current(|b| b.sidecars.get(&conn).filter(|s| !s.closing).map(|s| (s.conn, s.caller.clone()))).flatten() else { return Ok(()) };
                let judged = tokio::task::spawn_blocking(move || {
                    let (agent, event) = parts.agents.frame(&c, conn, frame)?;
                    if let Event::Connected { generation, hello, .. } = &event
                        && (hello.agent != agent.as_str() || hello.generation != *generation)
                    {
                        return Err(access::Error::NotAuthenticated("hello differs from the token".into()));
                    }
                    Ok(event)
                }).await?;
                let Ok(event) = judged else {
                    self.server.publish(conn, FromDaemon::Refused { reason: "sidecar identity".into() });
                    self.server.hang_up(conn);
                    return Ok(());
                };
                event
            }
            report => {
                let id = self.id.clone();
                let Some(event) = tokio::task::spawn_blocking(move || {
                    let (agent, generation) = match &report {
                        Up::Look { agent, generation, .. } | Up::Exited { agent, generation, .. } => (crate::ids::AgentId::parse(agent)?, *generation),
                        _ => unreachable!(),
                    };
                    let valid = parts.b.read(|v| Ok::<_, workriver_unit::Fault>(parts.facts.agent(v, &agent)?.is_some_and(|r| {
                        r.agent.machine.as_ref() == Some(&id) && r.agent.generation == generation
                    })))?;
                    Ok::<_, anyhow::Error>(valid.then(|| match report {
                        Up::Look { shows, left, .. } => Event::Report { agent, generation, report: Report::Observed { shows, left } },
                        Up::Exited { child, error, .. } => Event::ChildExited { agent, generation, child: ChildId(child), error },
                        _ => unreachable!(),
                    }))
                }).await?? else { return Ok(()) };
                event
            }
        };
        #[cfg(feature = "stand-in")]
        if let Some(tap) = &self.server.notice { tap(&event) }
        if let Some(admit) = self.current(|_| queue.admit(event)) {
            let queued = admit.await;
            self.current(|_| queue.enqueue(queued));
        }
        Ok(())
    }
}

impl Drop for Binding<'_> {
    fn drop(&mut self) {
        let mut bound = self.server.bound.lock().unwrap();
        if bound.get(&self.id).is_some_and(|b| Arc::ptr_eq(&b.opening, &self.opening)) {
            self.server.lost(bound.remove(&self.id).unwrap());
        }
    }
}
