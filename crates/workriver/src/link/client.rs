//! The machine service opens the WebSocket and repeats M1 on every connection.
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::UnixStream;
use tokio::time::{self, Instant};
use tokio_tungstenite::{client_async_with_config, tungstenite::client::IntoClientRequest};
use workriver_sidecar::backoff::Backoff;

use super::wire::{self, Frame, Link, Opening, SILENCE, Socket};
use crate::ids::{AgentId, MachineId};
use crate::store::machine::Record;

pub(super) async fn connect(path: &Path, id: &MachineId) -> anyhow::Result<Socket> {
    let mut request = format!("ws://localhost{}", wire::ENDPOINT).into_client_request()?;
    request.headers_mut().insert(wire::MACHINE, id.as_str().parse()?);
    let stream = UnixStream::connect(path).await?;
    Ok(client_async_with_config(request, wire::Measured::new(stream), Some(wire::config())).await?.0)
}

pub struct Client {
    machine: MachineId,
    start: String,
    record: Arc<Record>,
}

impl Client {
    pub(crate) fn new(machine: MachineId, record: Arc<Record>) -> Self {
        Self { machine, start: workriver_unit::new_id(), record }
    }

    pub(super) async fn opening(&self, remaining: &[(AgentId, u32)]) -> anyhow::Result<Opening> {
        let record = self.record.clone();
        let (ledger, acted) = tokio::task::spawn_blocking(move || {
            Ok::<_, String>((record.identity()?, record.acted()?))
        }).await?.map_err(anyhow::Error::msg)?;
        let opening = Opening {
            machine: self.machine.to_string(),
            start: self.start.clone(),
            ledger,
            remaining: remaining.iter().map(|(agent, n)| (agent.to_string(), *n)).collect(),
            acted,
        };
        Ok(opening)
    }

    async fn open(&self, path: &Path, remaining: &[(AgentId, u32)]) -> anyhow::Result<Link> {
        let frame = Frame::encode(&self.opening(remaining).await?)?;
        let link = Link::new(time::timeout(SILENCE, connect(path, &self.machine)).await??);
        link.send(frame).await?;
        Ok(link)
    }

    pub async fn run(&self, path: &Path, remaining: impl Fn() -> Vec<(AgentId, u32)>) -> anyhow::Result<()> {
        super::check_path(path)?;
        let mut retry = Backoff::new(Duration::from_secs(1), SILENCE);
        loop {
            let lived = match self.open(path, &remaining()).await {
                Err(e) => {
                    tracing::warn!(error = %e, "cannot open the machine link");
                    Duration::ZERO
                }
                Ok(mut link) => {
                    let up = Instant::now();
                    // M0 is the only traffic from the data service until orders are carried here.
                    if let Err(e) = link.read().await {
                        tracing::info!(error = %e, "machine link ended");
                    }
                    up.elapsed()
                }
            };
            time::sleep(retry.after(lived)).await;
        }
    }
}
