//! The data service's listener (machines.md 3.1).
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::bail;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::oneshot;
use axum::{Extension, Router, extract::{Request, State}, http::StatusCode, response::{IntoResponse, Response}, routing::get};
use hyper_util::rt::TokioIo;
use crate::http::Accepted;
use tokio_tungstenite::{WebSocketStream, tungstenite::{handshake::server::create_response, protocol::{Role, frame::coding::CloseCode}}};

use super::wire::{self, Link, Opening};
use crate::ids::MachineId;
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
        let app = Router::new().route(wire::ENDPOINT, get(upgrade)).with_state(server);
        let (_stop, stop) = oneshot::channel();
        crate::http::serve_within(self.socket, app, stop, crate::http::MOST_CONNECTIONS).await;
        Ok(())
    }
}

type Stream = TokioIo<hyper::upgrade::Upgraded>;

async fn upgrade(State(server): State<Arc<Server>>, Extension(mut accepted): Extension<Accepted>, mut req: Request) -> Response {
    let mut ids = req.headers().get_all(wire::MACHINE).iter();
    let Some(id) = ids.next().and_then(|id| MachineId::parse(id.to_str().ok()?).ok()) else { return StatusCode::BAD_REQUEST.into_response() };
    if ids.next().is_some() { return StatusCode::BAD_REQUEST.into_response() }
    let Ok(place) = server.opening.clone().try_acquire_owned() else { return StatusCode::SERVICE_UNAVAILABLE.into_response() };
    let on = hyper::upgrade::on(&mut req);
    let Ok(response) = create_response(&req.map(|_| ())) else { return StatusCode::BAD_REQUEST.into_response() };
    tokio::spawn(async move {
        let serve = async {
            let socket = WebSocketStream::from_raw_socket(TokioIo::new(on.await?), Role::Server, Some(wire::config())).await;
            server.connection(id, Link::new(socket), accepted.at + wire::SILENCE, place).await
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

struct Bound {
    opening: Arc<Opening>,
    // Replacing the binding drops the sender and wakes the old connection.
    _end: oneshot::Sender<()>,
}

pub struct Server {
    db: Arc<Sqlite>,
    // Four unfinished inventories can hold at most four 64 MiB frames.
    // They never take the places reserved for HTTP or established links.
    opening: Arc<tokio::sync::Semaphore>,
    bound: Mutex<HashMap<MachineId, Bound>>,
    refused: Mutex<HashMap<MachineId, Refusal>>,
}

impl Server {
    pub fn new(db: Arc<Sqlite>) -> Self {
        Self { db, opening: Arc::new(tokio::sync::Semaphore::new(4)), bound: Mutex::default(), refused: Mutex::default() }
    }

    pub fn bound(&self, id: &MachineId) -> Option<Arc<Opening>> {
        self.bound.lock().unwrap().get(id).map(|b| b.opening.clone())
    }

    pub fn refused(&self, id: &MachineId) -> Option<Refusal> {
        self.refused.lock().unwrap().get(id).cloned()
    }

    async fn connection(&self, id: MachineId, mut link: Link<Stream>, until: tokio::time::Instant, place: tokio::sync::OwnedSemaphorePermit) -> anyhow::Result<()> {
        use workriver_unit::Backend;
        // Only a complete M1 (or a frame rejected for size) is an
        // opening. EOF, silence and a failed upgrade are transport ends.
        let frame = tokio::select! {
            biased;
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
        let checked = tokio::task::spawn_blocking(move || {
            let check = || -> anyhow::Result<Opening> {
                let opening = opening?;
                opening.check(&machine)?;
                projects::open_machine(db.as_ref(), &machine, &opening.ledger)?;
                Ok(opening)
            };
            match check() {
                Ok(m) => Ok(m),
                Err(e) => {
                    let known = db.read(|v| projects::machine(db.as_ref(), v, &machine)).is_ok_and(|m| m.is_some());
                    Err((e, known))
                }
            }
        }).await?;
        let opening = match checked {
            Ok(m) => Arc::new(m),
            Err((e, known)) => {
                tracing::warn!(machine = %id, error = %e, "machine opening refused");
                if known && !matches!(e.downcast_ref::<crate::access::Error>(), Some(crate::access::Error::Fault(_))) {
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
        let (end, replaced) = oneshot::channel();
        self.bound.lock().unwrap().insert(id.clone(), Bound { opening: opening.clone(), _end: end });
        let _binding = Binding { server: self, id, opening };
        tokio::select! {
            _ = replaced => link.close(CloseCode::Normal, "connection replaced").await,
            message = link.read() => {
                message?;
                bail!("unexpected machine frame after opening");
            }
        }
        Ok(())
    }
}

// Also runs if the task is aborted. A late disconnect has no claim on a
// new connection, even with the very same M1.
struct Binding<'a> {
    server: &'a Server,
    id: MachineId,
    opening: Arc<Opening>,
}

impl Drop for Binding<'_> {
    fn drop(&mut self) {
        let mut bound = self.server.bound.lock().unwrap();
        if bound.get(&self.id).is_some_and(|b| Arc::ptr_eq(&b.opening, &self.opening)) {
            bound.remove(&self.id);
        }
    }
}
