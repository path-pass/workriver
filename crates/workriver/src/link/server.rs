//! The data service's listener (machines.md 3.1).
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;

use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::{Context, bail};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use tokio_tungstenite::{accept_hdr_async_with_config, tungstenite::{handshake::server::{ErrorResponse, Request}, protocol::frame::coding::CloseCode}};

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
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                Some(result) = connections.join_next(), if !connections.is_empty() => {
                    if let Err(e) = result {
                        tracing::error!(error = %e, "serving the machine connection failed");
                    }
                }
                accepted = self.socket.accept(), if connections.len() < crate::http::MOST_CONNECTIONS => {
                    let (stream, _) = accepted?;
                    let server = server.clone();
                    connections.spawn(async move {
                        if let Err(e) = server.connection(stream).await {
                            tracing::debug!(error = %e, "machine connection ended");
                        }
                    });
                }
            }
        }
    }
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
    bound: Mutex<HashMap<MachineId, Bound>>,
    refused: Mutex<HashMap<MachineId, Refusal>>,
}

impl Server {
    pub fn new(db: Arc<Sqlite>) -> Self {
        Self { db, bound: Mutex::default(), refused: Mutex::default() }
    }

    pub fn bound(&self, id: &MachineId) -> Option<Arc<Opening>> {
        self.bound.lock().unwrap().get(id).map(|b| b.opening.clone())
    }

    pub fn refused(&self, id: &MachineId) -> Option<Refusal> {
        self.refused.lock().unwrap().get(id).cloned()
    }

    async fn opening(&self, id: &MachineId, link: &mut Link) -> anyhow::Result<Opening> {
        let opening: Opening = link.read().await?.decode()?;
        opening.check(id)?;
        let db = self.db.clone();
        let machine = id.clone();
        tokio::task::spawn_blocking(move || {
            projects::open_machine(db.as_ref(), &machine, &opening.ledger)?;
            Ok(opening)
        }).await?
    }

    async fn connection(&self, stream: UnixStream) -> anyhow::Result<()> {
        let mut machine = None;
        let check = |request: &Request, response| {
            let mut ids = request.headers().get_all(wire::MACHINE).iter();
            machine = ids.next().and_then(|id| MachineId::parse(id.to_str().ok()?).ok());
            if request.uri().path() != wire::ENDPOINT || machine.is_none() || ids.next().is_some() {
                let mut error = ErrorResponse::new(Some("expected a machine request".into()));
                *error.status_mut() = axum::http::StatusCode::BAD_REQUEST;
                return Err(error);
            }
            Ok(response)
        };
        let handshake = accept_hdr_async_with_config(stream, check, Some(wire::config()));
        let mut link = Link::new(tokio::time::timeout(crate::http::HEAD_WITHIN, handshake).await??);
        let id = machine.context("missing machine id")?;
        let opening = match self.opening(&id, &mut link).await {
            Ok(m) => Arc::new(m),
            Err(e) => {
                tracing::warn!(machine = %id, error = %e, "machine opening refused");
                self.refused.lock().unwrap().insert(id, Refusal { at: SystemTime::now(), reason: e.to_string() });
                link.close(CloseCode::Policy, "machine opening refused").await;
                return Err(e);
            }
        };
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
