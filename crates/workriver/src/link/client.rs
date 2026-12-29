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
use crate::http::{answer::{BODY_MOST, POST_BUDGET}, response::SMALL};
use crate::ids::{AgentId, MachineId};
use crate::store::machine::Record;

mod output;
#[cfg(feature = "dev")]
pub(crate) use output::seed;
pub use output::{Comparison, OutputError, OutputSender};

pub(crate) fn backoff() -> Backoff {
    Backoff::new(super::RETRY_FIRST, SILENCE)
}

pub(super) async fn opening_confirmation(link: &mut Link,
    #[cfg(feature = "stand-in")] tap: Option<crate::agents::sidecars::OutputTap>) -> anyhow::Result<()> {
    let reason = match time::timeout(SILENCE, link.read()).await {
        Ok(frame) => {
            if frame?.decode::<String>().is_ok_and(|text| text == wire::OPENED) {
                #[cfg(feature = "stand-in")]
                if let Some(at) = tap { at("confirmed") }
                return Ok(())
            }
            "expected the opening confirmation"
        }
        Err(_) => "no opening confirmation within 30 seconds",
    };
    tracing::warn!(reason, "machine link opening failed");
    anyhow::bail!(reason)
}

pub(super) async fn connect(path: &Path, id: &MachineId) -> anyhow::Result<Socket> {
    let mut request = format!("ws://localhost{}", wire::ENDPOINT).into_client_request()?;
    request.headers_mut().insert(wire::MACHINE, id.as_str().parse()?);
    let stream = UnixStream::connect(path).await?;
    let (socket, _) = client_async_with_config(request, wire::Measured::new(stream), Some(wire::config())).await?;
    Ok(socket)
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

    pub(super) async fn opening(&self, remaining: &[(AgentId, Option<u32>)]) -> anyhow::Result<Opening> {
        let record = self.record.clone();
        let (command_table, acted) = tokio::task::spawn_blocking(move || {
            Ok::<_, String>((record.identity()?, record.acted()?))
        }).await?.map_err(anyhow::Error::msg)?;
        let opening = Opening {
            data: None,
            ssh: None,
            machine: self.machine.to_string(),
            version: Some(env!("CARGO_PKG_VERSION").into()),
            start: self.start.clone(),
            command_table,
            remaining: remaining.iter().map(|(agent, n)| (agent.to_string(), *n)).collect(),
            acted,
            lines: true,
        };
        Ok(opening)
    }

    async fn open(&self, path: &Path, machine: Option<&crate::machine::Machine>, remaining: &[(AgentId, Option<u32>)]) -> anyhow::Result<(Link, Frame, String)> {
        let mut opening = self.opening(remaining).await?;
        opening.data = machine.map(|m| m.data.clone());
        opening.ssh = machine.and_then(|m| m.ssh.as_ref()).map(|ssh| ssh.name());
        let frame = Frame::encode(&opening)?;
        let socket = time::timeout(SILENCE, connect(path, &self.machine)).await??;
        let link = Link::new(socket);
        Ok((link, frame, opening.command_table))
    }

    async fn exchange(link: &mut Link, opening: Frame, table: String, machine: &crate::machine::Machine) -> anyhow::Result<()> {
        use crate::agents::{Conn, Runtime};
        use wire::Down;
        link.send(opening).await?;
        #[cfg(feature = "stand-in")]
        if let Some(at) = machine.sidecars.gates().output { at("opening-sent"); }
        opening_confirmation(link, #[cfg(feature = "stand-in")] machine.sidecars.gates().output).await?;
        #[cfg(feature = "stand-in")]
        if let Some(at) = machine.sidecars.gates().connected { at(); }
        let reports = machine.connected();
        link.exchange(reports, Frame::encode, async |down| {
            let size = down.len();
            match down.decode()? {
                Down::Order(order) => machine.submit(order).await?,
                Down::Selected { request, order } => machine.selected(request, order).await?,
                Down::Harnesses { request, programs } => {
                    let path = machine.socket.clone();
                    let search = machine.sidecars.search_path();
                    let id = machine.id.clone();
                    let table = table.clone();
                    let mut link = machine.link.subscribe();
                    tokio::spawn(async move {
                        let inspect = async {
                            let mut found = Vec::new();
                            for p in programs { found.push(p.inspect(search).await); }
                            let answer = super::harnesses::Inspection { machine: id.to_string(), request, programs: found };
                            let body = serde_json::to_vec(&answer).expect("a harness answer encodes");
                            let head = json_post("harnesses", &id, &table, body.len());
                            until_confirmed(&path, &head, &body).await;
                        };
                        tokio::select! {
                            _ = link.changed() => {}
                            _ = time::timeout(SILENCE, inspect) => {}
                        }
                    });
                }
                Down::Processes { request, ask } => {
                    let data = machine.data.clone();
                    let load = machine.load.clone();
                    let sidecars = machine.sidecars;
                    let path = machine.socket.clone();
                    let id = machine.id.clone();
                    let table = table.clone();
                    let mut link = machine.link.subscribe();
                    tokio::spawn(async move {
                        let id_of_read = request.clone();
                        let body = tokio::task::spawn_blocking(move || {
                            let result = match ask.run(sidecars, &data, Some(&load)) {
                                Ok(answer) => Ok(answer),
                                Err(crate::access::Error::Missing(_)) => Ok(crate::agents::reads::Answer::Missing { unavailable: true }),
                                Err(e) => {
                                    tracing::warn!(error = %e, "machine read failed");
                                    Err("read failed".into())
                                }
                            };
                            wire::Processes { request: id_of_read, result }.encode()
                        }).await.unwrap_or_else(|_| wire::Processes::failure(&request, "read failed"));
                        tokio::select! {
                            _ = link.changed() => {}
                            _ = async {
                                let head = json_post("processes", &id, &table, body.len());
                                if let Some(why) = read_reply(&path, &head, &body).await {
                                    let failure = wire::Processes::failure(&request, why);
                                    let head = json_post("processes", &id, &table, failure.len());
                                    read_reply(&path, &head, &failure).await;
                                }
                            } => {
                                #[cfg(feature = "stand-in")]
                                if let Some(at) = sidecars.gates().sweep_at {
                                    at("processes:confirmed", &crate::agents::ActionId(request));
                                }
                            }
                        }
                    });
                }
                Down::Send { conn, frame } => { machine.sidecars.publish(Conn(conn), frame); }
                Down::HangUp { conn } => machine.sidecars.hang_up(Conn(conn)),
                Down::Lines(list) => machine.code.list(list, size),
            }
            Ok(())
        }).await
    }

    pub async fn run(&self, path: &Path, remaining: &[(AgentId, Option<u32>)], machine: Option<&crate::machine::Machine>) -> anyhow::Result<()> {
        super::check_path(path)?;
        let ssh = machine.and_then(|m| m.ssh.as_ref());
        Self::run_with(|| async move {
            if let Some(ssh) = ssh { ssh.up().await? }
            let opened = self.open(path, machine, remaining).await;
            // Removed, it is the last try. No answer at all may be ssh's own fault: the next try has another.
            if let (Some(ssh), Err(e)) = (ssh, &opened) && (removed(e) || e.is::<time::error::Elapsed>()) { ssh.end().await }
            opened
        }, machine).await
    }

    pub(super) async fn run_with<F: Future<Output = anyhow::Result<(Link, Frame, String)>>>(open: impl Fn() -> F,
        machine: Option<&crate::machine::Machine>) -> anyhow::Result<()> {
        let mut retry = backoff();
        // A reason is written again when it changed, or after a connection.
        let mut told = String::new();
        loop {
            #[cfg(feature = "stand-in")]
            if let Some(m) = machine
                && let Some(at) = m.sidecars.gates().output
            {
                at("opening");
            }
            let lived = match open().await {
                Err(e) if removed(&e) => {
                    if let Some(m) = machine { m.was_removed(); }
                    // What was kept here can still be read: the service stays up.
                    return std::future::pending().await
                }
                Err(e) => {
                    let why = e.to_string();
                    if told != why { tracing::warn!(error = %why, "cannot open the machine link"); }
                    told = why;
                    Duration::ZERO
                }
                Ok((mut link, opening, table)) => {
                    told.clear();
                    let up = Instant::now();
                    let result = if let Some(m) = machine {
                        let result = Self::exchange(&mut link, opening, table, m).await;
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

/// Only the data service's own answer says so. A cut, or a refusal after the upgrade, does not.
fn removed(e: &anyhow::Error) -> bool {
    use tokio_tungstenite::tungstenite::Error;
    matches!(e.downcast_ref(), Some(Error::Http(r)) if r.status() == StatusCode::GONE)
}

async fn response(stream: &mut (impl tokio::io::AsyncRead + Unpin), most: usize, idle: Option<Duration>) -> anyhow::Result<(u16, Vec<u8>)> {
    let mut reader = crate::http::response::Reader::default();
    let mut buf = [0; 4096];
    let mut answer = None;
    loop {
        let read = stream.read(&mut buf);
        let n = match idle {
            Some(within) => time::timeout(within, read).await??,
            None => read.await?,
        };
        if let Some(done) = answer {
            anyhow::ensure!(n == 0, "unexpected bytes after the answer");
            return Ok(done);
        }
        answer = reader.push(&buf[..n], most)?;
    }
}

fn confirmation((status, body): (u16, Vec<u8>)) -> StatusCode {
    match (status, body.as_slice()) {
        (200, bytes) if bytes == wire::CONFIRMED.as_bytes() => StatusCode::OK,
        (401, b"") => StatusCode::UNAUTHORIZED,
        (410, _) => StatusCode::GONE,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

#[cfg(test)]
pub(super) async fn answer(stream: &mut (impl tokio::io::AsyncRead + Unpin)) -> anyhow::Result<StatusCode> {
    response(stream, SMALL, None).await.map(confirmation)
}

pub(crate) async fn check(path: &Path, machine: &MachineId, conn: u64, token: &crate::access::Secret) -> StatusCode {
    let request = format!(
        "POST /api/v1/sidecar HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: 0\r\n\
         x-workriver-machine: {machine}\r\nx-workriver-connection: {conn}\r\nAuthorization: Bearer {}\r\n\r\n",
        token.expose()
    );
    post(path, &request, &[]).await
}

pub(crate) async fn password_socket(path: &Path, uid: libc::uid_t) -> anyhow::Result<UnixStream> {
    use std::io::ErrorKind;
    let stream = match UnixStream::connect(path).await {
        Ok(stream) => stream,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
            anyhow::bail!("no data service is running at {}", path.parent().unwrap_or(path).display());
        }
        Err(e) => return Err(e.into()),
    };
    anyhow::ensure!(stream.peer_cred()?.uid() == uid, "the socket at {} is not this account's service", path.display());
    Ok(stream)
}

/// A1, once, to the local data directory. No machine or agent credentials.
pub(crate) async fn password(path: &Path, name: &str, password: &str) -> anyhow::Result<crate::access::password::PasswordSet> {
    let body = serde_json::to_vec(&serde_json::json!({"name": name, "password": password}))?;
    let request = format!("POST /api/v1/account/password HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", body.len());
    let answer = time::timeout(crate::http::HEAD_WITHIN, async {
        // SAFETY: geteuid takes no arguments and cannot fail.
        let mut stream = password_socket(path, unsafe { libc::geteuid() }).await?;
        stream.write_all(request.as_bytes()).await?;
        stream.write_all(&body).await?;
        // A refusal can contain the entire name from an earlier setup request.
        response(&mut stream, BODY_MOST + SMALL, None).await
    }).await??;
    if answer.0 == 422 {
        let refusal: serde_json::Value = serde_json::from_slice(&answer.1)?;
        if let Some(message) = refusal["refused"]["message"].as_str() {
            anyhow::bail!("{message}");
        }
    }
    anyhow::ensure!(answer.0 == 200, "the data service did not confirm the password change");
    Ok(serde_json::from_slice(&answer.1)?)
}

/// M9. Retry a lost confirmation, never a refused body. Bound idle
/// time on the write, not the size that can travel in one interval.
async fn read_reply(path: &Path, head: &str, body: &[u8]) -> Option<&'static str> {
    let within = crate::http::HEAD_WITHIN;
    let send = async || -> anyhow::Result<_> {
        let mut stream = time::timeout(within, UnixStream::connect(path)).await??;
        time::timeout(within, stream.write_all(head.as_bytes())).await??;
        let mut rest = body;
        while !rest.is_empty() {
            let n = time::timeout(within, stream.write(rest)).await??;
            anyhow::ensure!(n > 0, "the machine socket closed");
            rest = &rest[n..];
        }
        response(&mut stream, SMALL, Some(within)).await
    };
    let mut retry = backoff();
    loop {
        if let Ok(reply) = send().await {
            match reply.0 {
                413 => return Some(wire::TOO_LARGE),
                400 | 415 | 422 => return Some("read failed"),
                _ if confirmation(reply) == StatusCode::OK => return None,
                _ => {}
            }
        }
        time::sleep(retry.after(Duration::ZERO)).await;
    }
}

async fn post(path: &Path, request: &str, body: &[u8]) -> StatusCode {
    exchange_post(path, request, body, #[cfg(feature = "stand-in")] None).await.map(confirmation).unwrap_or(StatusCode::SERVICE_UNAVAILABLE)
}

#[cfg(feature = "stand-in")]
#[inline(never)]
fn hold_output_half(tap: &crate::agents::sidecars::OutputTap) { tap("half"); }

async fn exchange_post(path: &Path, request: &str, body: &[u8],
    #[cfg(feature = "stand-in")] tap: Option<&crate::agents::sidecars::OutputTap>) -> anyhow::Result<(u16, Vec<u8>)> {
    let call = async {
        let mut stream = UnixStream::connect(path).await?;
        stream.write_all(request.as_bytes()).await?;
        #[cfg(feature = "stand-in")]
        let body = if let Some(tap) = tap {
            let (first, rest) = body.split_at(body.len()/2);
            stream.write_all(first).await?;
            hold_output_half(tap);
            rest
        } else { body };
        stream.write_all(body).await?;
        response(&mut stream, SMALL, None).await
    };
    time::timeout(crate::http::HEAD_WITHIN, call).await?
}

fn json_post(resource: &str, machine: &MachineId, table: &str, bytes: usize) -> String {
    format!("POST /api/v1/{resource} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {bytes}\r\n\
             x-workriver-machine: {machine}\r\nx-workriver-command-table: {table}\r\n\r\n")
}

/// A lost confirmation does not change the order's id or its result. OK, or GONE: a removed
/// machine gets no confirmation.
pub(crate) async fn report(path: &Path, machine: &MachineId, table: &str, outcome: wire::Outcome) -> StatusCode {
    let body = serde_json::to_vec(&outcome).expect("an order result encodes");
    let request = json_post("outcome", machine, table, body.len());
    until_confirmed(path, &request, &body).await
}

async fn until_confirmed(path: &Path, request: &str, body: &[u8]) -> StatusCode {
    until_confirmed_with(|| post(path, request, body)).await
}

pub(super) async fn until_confirmed_with<F: Future<Output = StatusCode>>(post: impl Fn() -> F) -> StatusCode {
    let mut retry = backoff();
    loop {
        let status = post().await;
        if matches!(status, StatusCode::OK | StatusCode::GONE) { return status }
        time::sleep(retry.after(Duration::ZERO)).await;
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub(crate) struct OrderError(String);

#[derive(Debug, thiserror::Error)]
#[error("this machine was removed")]
pub(crate) struct Removed;

/// A saved command answer can include a list of finding ids (machines.md 3.4).
pub(crate) const COMMAND_ANSWER_MOST: usize = 4 * BODY_MOST;

pub(super) async fn command_answer(stream: &mut (impl tokio::io::AsyncRead + Unpin),
    seq: i64, mark: &str) -> anyhow::Result<serde_json::Value> {
    let (status, body) = response(stream, COMMAND_ANSWER_MOST, Some(POST_BUDGET.1)).await?;
    if status == 409 { return Err(OrderError(String::from_utf8_lossy(&body).into_owned()).into()) }
    if status == 410 { return Err(Removed.into()) }
    anyhow::ensure!(status == 200, "command returned {status}");
    let value: serde_json::Value = serde_json::from_slice(&body)?;
    anyhow::ensure!(value["seq"] == seq && value["mark"] == mark, "answer to another command");
    anyhow::ensure!(value.get("recorded").is_some() != value["refused"].is_string(), "missing or ambiguous decision");
    Ok(value)
}

pub(crate) async fn command(path: &Path, machine: &MachineId, table: &str,
    (seq, mark, cmd): &(i64, String, crate::store::machine::Command), kept: bool) -> anyhow::Result<serde_json::Value> {
    let identity = serde_json::json!({"machine":machine.as_str(),"table":table,"seq":seq,"mark":mark,
        "agent":cmd.agent,"generation":cmd.generation,"kept":kept,"method":cmd.method,"path":cmd.path});
    let media = cmd.content_type.as_ref().map(|s| format!("Content-Type: {s}\r\n")).unwrap_or_default();
    let head = format!("POST /api/v1/command HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Length: {}\r\n\
                        {media}x-workriver-command: {identity}\r\n\r\n", cmd.body.len());
    let mut stream = time::timeout(SILENCE, UnixStream::connect(path)).await??;
    write_command(&mut stream, &head, &cmd.path, &cmd.body).await?;
    command_answer(&mut stream, *seq, mark).await
}

pub(super) async fn write_command(stream: &mut (impl tokio::io::AsyncWrite + Unpin),
    head: &str, route: &str, body: &[u8]) -> anyhow::Result<()> {
    time::timeout(crate::http::HEAD_WITHIN, stream.write_all(head.as_bytes())).await??;
    time::timeout(crate::http::answer::command_budget(route).1, stream.write_all(body)).await??;
    Ok(())
}

pub(crate) async fn query(path: &Path, uri: &axum::http::Uri, token: &crate::access::Secret)
    -> anyhow::Result<axum::response::Response> {
    let request = format!("GET /api/v1/read{uri} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nAuthorization: Bearer {}\r\n\r\n",token.expose());
    let mut stream = time::timeout(SILENCE,UnixStream::connect(path)).await??;
    time::timeout(crate::http::HEAD_WITHIN,stream.write_all(request.as_bytes())).await??;
    time::timeout(POST_BUDGET.1,crate::http::response::stream(stream)).await?
}
