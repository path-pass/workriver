//! The machine service opens the WebSocket and repeats M1 on every connection.
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::time::{self, Instant};
use tokio_tungstenite::{client_async_with_config, tungstenite::client::IntoClientRequest};
use workriver_sidecar::backoff::Backoff;

use super::wire::{self, Frame, Link, Opening, SILENCE, Socket};
use crate::ids::{AgentId, MachineId};
use crate::store::machine::Record;

#[cfg(test)]
pub(super) async fn connect(path: &Path, id: &MachineId) -> anyhow::Result<Socket> {
    handshake(path, id).await.map(|(socket, _)| socket)
}

async fn handshake(path: &Path, id: &MachineId) -> anyhow::Result<(Socket, Option<String>)> {
    let mut request = format!("ws://localhost{}", wire::ENDPOINT).into_client_request()?;
    request.headers_mut().insert(wire::MACHINE, id.as_str().parse()?);
    let stream = UnixStream::connect(path).await?;
    let (socket, response) = client_async_with_config(request, wire::Measured::new(stream), Some(wire::config())).await?;
    let binding = response.headers().get("x-workriver-link").map(|h| h.to_str().map(str::to_owned)).transpose()?;
    Ok((socket, binding))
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
        let (command_table, acted) = tokio::task::spawn_blocking(move || {
            Ok::<_, String>((record.identity()?, record.acted()?))
        }).await?.map_err(anyhow::Error::msg)?;
        let opening = Opening {
            machine: self.machine.to_string(),
            start: self.start.clone(),
            command_table,
            remaining: remaining.iter().map(|(agent, n)| (agent.to_string(), *n)).collect(),
            acted,
        };
        Ok(opening)
    }

    async fn open(&self, path: &Path, remaining: &[(AgentId, u32)]) -> anyhow::Result<(Link, Option<String>, Frame)> {
        let frame = Frame::encode(&self.opening(remaining).await?)?;
        let (socket, binding) = time::timeout(SILENCE, handshake(path, &self.machine)).await??;
        let link = Link::new(socket);
        Ok((link, binding, frame))
    }

    async fn exchange(link: &mut Link, opening: Frame, binding: Option<String>, machine: &crate::machine::Machine) -> anyhow::Result<()> {
        use crate::agents::{Conn, Runtime};
        use wire::Down;
        let binding = binding.ok_or_else(|| anyhow::anyhow!("missing link identity"))?;
        crate::ids::canonical_id("link", &binding)?;
        let mut reports = machine.connected(binding);
        link.send(opening).await?;
        loop {
            tokio::select! {
                Some(up) = reports.recv() => link.send(Frame::encode(&up)?).await?,
                down = link.read() => match down?.decode()? {
                    Down::Send { conn, frame } => { machine.sidecars.publish(Conn(conn), frame); }
                    Down::HangUp { conn } => machine.sidecars.hang_up(Conn(conn)),
                }
            }
        }
    }

    pub async fn run(&self, path: &Path, remaining: impl Fn() -> Vec<(AgentId, u32)>, machine: Option<&crate::machine::Machine>) -> anyhow::Result<()> {
        super::check_path(path)?;
        let mut retry = Backoff::new(Duration::from_secs(1), SILENCE);
        loop {
            let lived = match self.open(path, &remaining()).await {
                Err(e) => {
                    tracing::warn!(error = %e, "cannot open the machine link");
                    Duration::ZERO
                }
                Ok((mut link, binding, opening)) => {
                    let up = Instant::now();
                    let result = if let Some(m) = machine {
                        let result = Self::exchange(&mut link, opening, binding, m).await;
                        m.disconnected();
                        result
                    } else {
                        async { link.send(opening).await?; link.read().await.map(drop) }.await
                    };
                    if let Err(e) = result {
                        tracing::info!(error = %e, "machine link ended");
                    }
                    up.elapsed()
                }
            };
            time::sleep(retry.after(lived)).await;
        }
    }
}

pub(super) async fn answer(stream: &mut UnixStream) -> anyhow::Result<StatusCode> {
    let mut reader = crate::http::response::Reader::default();
    let mut buf = [0; 4096];
    loop {
        let n = stream.read(&mut buf).await?;
        if let Some((status, body)) = reader.push(&buf[..n])? {
            anyhow::ensure!(stream.read(&mut buf).await? == 0, "unexpected bytes after the answer");
            return Ok(match (status, body.as_slice()) {
                (200, b"ok") => StatusCode::OK,
                (401, b"") => StatusCode::UNAUTHORIZED,
                _ => StatusCode::SERVICE_UNAVAILABLE,
            });
        }
    }
}

pub(crate) async fn check(path: &Path, machine: &MachineId, binding: &str, conn: u64, token: &crate::access::Secret) -> StatusCode {
    let request = format!(
        "POST /api/v1/sidecar HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n\
         x-workriver-machine: {machine}\r\nx-workriver-link: {binding}\r\nx-workriver-connection: {conn}\r\nAuthorization: Bearer {}\r\n\r\n",
        token.expose()
    );
    let call = async {
        let mut stream = UnixStream::connect(path).await?;
        stream.write_all(request.as_bytes()).await?;
        answer(&mut stream).await
    };
    time::timeout(crate::http::HEAD_WITHIN, call).await.ok().and_then(Result::ok).unwrap_or(StatusCode::SERVICE_UNAVAILABLE)
}
