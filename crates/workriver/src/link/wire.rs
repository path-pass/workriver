//! The machine WebSocket (services.md 4.1, machines.md 3.4).
use std::fmt;
use crate::agents::{MachineOrder, reads::{Ask, Answer}, Swept, Killed, ChildId, Fail, CloseOutcome};
use crate::ids::AgentId;
use std::time::Duration;

use anyhow::{Context, bail};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::net::UnixStream;
use tokio::time::{self, Instant, MissedTickBehavior};
use tokio_tungstenite::{WebSocketStream, tungstenite::{Error, Message, Utf8Bytes, protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode}}};
use workriver_sidecar::host::FRAME;

pub(super) const ENDPOINT: &str = "/api/v1/machine";
pub(super) const MACHINE: &str = "x-workriver-machine";
pub(super) const OPENED: &str = "opened";
pub(super) const CONFIRMED: &str = "ok";

pub(super) fn confirmed() -> axum::response::Response {
    use axum::response::IntoResponse;
    CONFIRMED.into_response()
}

/// M1, always the first text frame. The two lists name agents and their
/// start numbers. A machine service has one start across all reconnects.
#[derive(Clone, Serialize, Deserialize)]
pub struct Opening {
    #[serde(default)]
    pub version: Option<String>,
    /// For the paths in a teamlead's brief, and the command that upgrades that machine when
    /// install.sh would take it. Never opened by the data service.
    #[serde(default)]
    pub data: Option<std::path::PathBuf>,
    /// The name it gives ssh for the always-on machine, when it reaches it so. It goes into a
    /// command the user pastes.
    #[serde(default)]
    pub ssh: Option<String>,
    pub machine: String,
    pub start: String,
    pub command_table: String,
    pub remaining: Vec<(String, Option<u32>)>,
    pub acted: Vec<(String, u32)>,
    /// It takes the list of its lines to copy ([`Down::Lines`]). One that does not say so is
    /// sent none, and stays connected: an unknown frame would end its link.
    #[serde(default)]
    pub lines: bool,
}

impl Opening {
    pub(super) fn check(&self, machine: &crate::ids::MachineId) -> Result<(), crate::access::Why> {
        use crate::{access::Why, ids::{AgentId, canonical_id}};
        if self.version.as_ref().is_some_and(|v| v.len() > 64 || !v.bytes().all(|b| b.is_ascii_graphic())) {
            return Err(Why::new("link.invalid_frame", "invalid machine frame"));
        }
        if self.ssh.as_ref().is_some_and(|name| super::ssh::Name::parse(name).is_err()) {
            return Err(Why::new("link.invalid_frame", "invalid machine frame"));
        }
        if self.machine != machine.as_str() {
            return Err(Why::new("link.different_machine", "machine differs from the request"));
        }
        canonical_id("machine service start", &self.start).map_err(|e| Why::new("link.invalid_start", e.to_string()))?;
        canonical_id("command table", &self.command_table).map_err(|e| Why::new("link.invalid_table", e.to_string()))?;
        let agent_id = |id: &str| AgentId::parse(id)
            .map_err(|_| Why::new("link.invalid_agent", "invalid agent ID (expected a lower-case UUID)"));
        let mut seen = std::collections::HashSet::new();
        for (agent, generation) in &self.acted {
            if !seen.insert(agent) { return Err(Why::new("link.duplicate_start", "duplicate highest start")) }
            if *generation == 0 { return Err(Why::new("link.highest_start", "invalid highest start")) }
            agent_id(agent)?;
        }
        for (agent, generation) in &self.remaining {
            if *generation == Some(0) { return Err(Why::new("link.old_start", "invalid old start")) }
            agent_id(agent)?;
        }
        Ok(())
    }
}

pub(super) const SILENCE: Duration = Duration::from_secs(30);
pub(super) type Socket = WebSocketStream<Measured<UnixStream>>;

pub(super) fn config() -> WebSocketConfig {
    // Read the first excess byte before refusing so even a peer writing
    // the boundary case can read the close. The message limit also
    // applies across fragments.
    WebSocketConfig::default().max_frame_size(Some(FRAME + 1)).max_message_size(Some(FRAME))
}

/// The whole JSON frame. Its text can contain a launch's two tokens.
pub struct Frame(Utf8Bytes);

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame").field("bytes", &self.0.len()).finish()
    }
}

impl Frame {
    pub fn encode(value: &impl Serialize) -> anyhow::Result<Self> {
        let text = serde_json::to_string(value)?;
        if text.len() > FRAME {
            bail!("a machine frame exceeds 64 MiB");
        }
        Ok(Self(text.into()))
    }

    pub fn len(&self) -> usize { self.0.len() }

    pub fn decode<T: DeserializeOwned>(&self) -> anyhow::Result<T> {
        serde_json::from_str(&self.0).map_err(|_| anyhow::anyhow!("invalid machine frame"))
    }

    /// What a machine sends. A `hello` of another protocol is known by its number alone, the
    /// rest of it may not decode here (sidecar.md 3.2); its connection and that number.
    pub(super) fn up(&self) -> anyhow::Result<Result<Up, (u64, u32)>> {
        use workriver_sidecar::protocol::{PROTOCOL, ToDaemon, hello_protocol};
        #[derive(Deserialize)]
        enum Other { Frame { conn: u64, frame: serde_json::Value } }
        match self.decode() {
            Ok(Up::Frame { conn, frame: ToDaemon::Hello(h) }) if h.protocol != PROTOCOL => Ok(Err((conn, h.protocol))),
            Ok(up) => Ok(Ok(up)),
            Err(e) => match serde_json::from_str(&self.0) {
                Ok(Other::Frame { conn, frame }) => match hello_protocol(&frame.to_string()) {
                    Some(p) if p != PROTOCOL => Ok(Err((conn, p))),
                    _ => Err(e),
                },
                Err(_) => Err(e),
            },
        }
    }
}

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context as Task, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{mpsc, oneshot};

/// Tungstenite returns only whole messages. Measure progress below it,
/// separately for the bytes arriving and the bytes of an outstanding send.
pub(super) struct Measured<S> {
    io: S,
    read: Arc<Mutex<Instant>>,
    written: Arc<Mutex<Instant>>,
}

impl<S> Measured<S> {
    pub fn new(io: S) -> Self {
        Self { io, read: Arc::new(Mutex::new(Instant::now())), written: Arc::new(Mutex::new(Instant::now())) }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Measured<S> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Task<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let result = Pin::new(&mut self.io).poll_read(cx, buf);
        if buf.filled().len() > before { *self.read.lock().unwrap() = Instant::now() }
        result
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Measured<S> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Task<'_>, bytes: &[u8]) -> Poll<std::io::Result<usize>> {
        let result = Pin::new(&mut self.io).poll_write(cx, bytes);
        if matches!(result, Poll::Ready(Ok(n)) if n > 0) { *self.written.lock().unwrap() = Instant::now() }
        result
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Task<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Task<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}

async fn silent(last: &Mutex<Instant>) {
    loop {
        let until = *last.lock().unwrap() + SILENCE;
        if until <= Instant::now() { return }
        time::sleep_until(until).await;
    }
}

type Write = (Message, oneshot::Sender<()>);

/// One reader keeps draining the socket even while a send is waiting for
/// room. The writer also owns the ping timer. Dropping the link ends both.
pub(super) struct Link {
    outgoing: mpsc::Sender<Write>,
    incoming: mpsc::Receiver<anyhow::Result<Frame>>,
    _tasks: tokio::task::JoinSet<()>,
}

impl Link {
    pub fn new<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(socket: WebSocketStream<Measured<S>>) -> Self {
        let heard = socket.get_ref().read.clone();
        let written = socket.get_ref().written.clone();
        let (mut sink, mut stream) = socket.split();
        let (outgoing, mut writes) = mpsc::channel::<Write>(1);
        let (tx, incoming) = mpsc::channel(1);
        let mut tasks = tokio::task::JoinSet::new();
        tasks.spawn(async move {
            loop {
                let result = tokio::select! {
                    biased;
                    _ = silent(&heard) => Err(anyhow::anyhow!("machine link silent")),
                    m = stream.next() => match m {
                        Some(Ok(Message::Text(text))) => Ok(Frame(text)),
                        Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                        None | Some(Ok(Message::Close(_))) => Err(anyhow::anyhow!("machine link closed")),
                        Some(Err(e @ Error::Capacity(_))) => Err(anyhow::Error::new(e).context("a machine frame exceeds 64 MiB")),
                        Some(Err(e)) => Err(e.into()),
                        _ => Err(anyhow::anyhow!("expected a text frame")),
                    },
                };
                let ended = result.is_err();
                if tx.send(result).await.is_err() || ended { break }
                // While the consumer held us here we could not read.
                *heard.lock().unwrap() = Instant::now();
            }
        });
        tasks.spawn(async move {
            let every = Duration::from_secs(10);
            let mut ping = time::interval_at(Instant::now() + every, every);
            ping.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                let (message, done) = tokio::select! {
                    w = writes.recv() => match w {
                        Some((message, done)) => (message, Some(done)),
                        None => break,
                    },
                    _ = ping.tick() => (Message::Ping(Default::default()), None),
                };
                *written.lock().unwrap() = Instant::now();
                tokio::select! {
                    _ = silent(&written) => break,
                    r = sink.send(message) => if r.is_err() { break },
                }
                if let Some(done) = done { let _ = done.send(()); }
            }
        });
        Self { incoming, outgoing, _tasks: tasks }
    }

    /// Both services drain each direction independently, including
    /// while a sidecar waits for its share of the consumer's queue.
    pub async fn exchange<T, F>(
        &mut self,
        mut frames: mpsc::Receiver<T>,
        encode: impl Fn(&T) -> anyhow::Result<Frame>,
        receive: impl Fn(Frame) -> F,
    ) -> anyhow::Result<()>
    where F: Future<Output = anyhow::Result<()>> {
        let outgoing = self.outgoing.clone();
        let write = async {
            while let Some(frame) = frames.recv().await {
                Self::write(&outgoing, Message::Text(encode(&frame)?.0)).await?;
            }
            bail!("machine reports ended")
        };
        let read = async {
            loop { receive(self.read().await?).await? }
        };
        tokio::select! {
            r = write => r,
            r = read => r,
        }
    }

    async fn write(outgoing: &mpsc::Sender<Write>, message: Message) -> anyhow::Result<()> {
        let (tx, rx) = oneshot::channel();
        outgoing.send((message, tx)).await.map_err(|_| anyhow::anyhow!("machine writer ended"))?;
        rx.await.context("machine write failed or stalled")
    }

    pub async fn send(&self, frame: Frame) -> anyhow::Result<()> {
        Self::write(&self.outgoing, Message::Text(frame.0)).await
    }

    pub async fn close(&self, code: CloseCode, reason: &'static str) {
        let _ = Self::write(&self.outgoing, Message::Close(Some(CloseFrame { code, reason: reason.into() }))).await;
    }

    pub async fn read(&mut self) -> anyhow::Result<Frame> {
        let result = self.receive().await;
        if let Err(e) = &result && oversized(e) {
            self.close(CloseCode::Size, "a machine frame exceeds 64 MiB").await;
        }
        result
    }

    pub async fn receive(&mut self) -> anyhow::Result<Frame> {
        tokio::select! {
            biased;
            frame = self.incoming.recv() => frame.context("machine reader ended")?,
            _ = self.outgoing.closed() => bail!("machine writer ended"),
        }
    }
}

pub(super) fn oversized(e: &anyhow::Error) -> bool {
    matches!(e.downcast_ref::<Error>(), Some(Error::Capacity(_)))
}

// Only a launch on the machine link carries these fields. Secret itself
// cannot be serialized by a derived implementation elsewhere.
pub(crate) mod token {
    use crate::access::Secret;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(token: &Secret, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(token.expose())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Secret, D::Error> {
        Secret::read(String::deserialize(d)?).ok_or_else(|| serde::de::Error::custom("invalid launch token"))
    }
}

/// The sidecar protocol travels inside the frame, including all of
/// hello. Only the data service binds an agent to a connection.
#[derive(Serialize, Deserialize)]
pub(crate) enum Up {
    Frame { conn: u64, frame: workriver_sidecar::protocol::ToDaemon },
    End { conn: u64 },
    Observation { agent: AgentId, generation: u32, report: crate::agents::Report },
    Exited { agent: AgentId, generation: u32, child: u64, error: Option<String> },
    /// Only after a list: a data service that sends none does not know it.
    Code(crate::code::Answer),
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Down {
    Order(MachineOrder),
    Selected { request: String, order: MachineOrder },
    Processes { request: String, ask: Ask },
    Harnesses { request: String, programs: Vec<super::harnesses::Program> },
    Send { conn: u64, frame: workriver_sidecar::protocol::FromDaemon },
    HangUp { conn: u64 },
    /// Only to a machine whose opening says that it takes it.
    Lines(crate::code::List),
}

/// An order's result (M8). The start number belongs to the action, even
/// when a later start has already taken its place.
#[derive(Serialize, Deserialize)]
pub(crate) enum Outcome {
    Start { agent: AgentId, generation: u32, result: Result<ChildId, Fail>, before: CloseOutcome, left: Result<Option<Duration>, String> },
    End { agent: AgentId, generation: u32, result: Killed, not_started: bool },
    Sweep(Swept),
    Selected { request: String, swept: Swept },
}

#[derive(Serialize, Deserialize)]
pub(super) struct Processes {
    pub request: String,
    pub result: Result<Answer, String>,
}

pub(super) const TOO_LARGE: &str = "too large to send";

impl Processes {
    pub(super) fn failure(request: &str, reason: &str) -> Vec<u8> {
        serde_json::to_vec(&Self { request: request.into(), result: Err(reason.into()) }).expect("a failure encodes")
    }

    pub(super) fn encode(&self) -> Vec<u8> {
        match serde_json::to_vec(self) {
            Ok(body) if body.len() <= FRAME => body,
            Ok(_) => Self::failure(&self.request, TOO_LARGE),
            Err(_) => Self::failure(&self.request, "read failed"),
        }
    }
}

/// M7. A file without a page asks where to start. A machine that cannot
/// read the file may not even know its identity.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Output {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compare: Option<Vec<(AgentId,String,u32,u64)>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    // Required on every single request. A comparison carries one per item instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Batch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<Stop>,
}

pub(crate) const COMPARE: usize = 500;

#[derive(Serialize, Deserialize, Debug)]
#[serde(untagged)]
pub(super) enum Difference {
    Behind(usize,u64,usize,u32),
    Refused(usize,u16),
}

#[derive(Serialize, Deserialize)]
pub(super) enum Stop {
    #[serde(rename = "source")]
    Source,
}

use crate::store::output::{Page, Row};

pub(super) const FIELD_BYTES: usize = 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Batch {
    Rows { after: u64, through: u64, #[serde(default)] offset: usize, rows: Vec<Row> },
    Piece { after: u64, offset: usize, row: Row },
}

impl Batch {
    pub fn checked(self, start: u32) -> Result<Page, String> {
        use workriver_sidecar::file::{FRAME, PAGE_BYTES, PAGE_ROWS};
        let rows = match &self {
            Self::Rows { rows, .. } => rows.as_slice(),
            Self::Piece { row, .. } => std::slice::from_ref(row),
        };
        if rows.len() > PAGE_ROWS { return Err(format!("more than {PAGE_ROWS} rows")) }
        let mut bytes = 0;
        for row in rows {
            if let Row::Event { seq, generation, kind, at, item, body, .. } = row {
                if *generation != start { return Err(format!("output row {seq} belongs to another start")) }
                if kind == FRAME { return Err("a frame stays on its machine".into()) }
                for (name, value) in [("kind", kind.as_str()), ("at", at.as_str()), ("item", item.as_deref().unwrap_or(""))] {
                    if value.len() > FIELD_BYTES {
                        return Err(format!("output row {seq} {name} exceeds {FIELD_BYTES} bytes"))
                    }
                }
                bytes += body.len();
            }
        }
        if bytes > PAGE_BYTES { return Err("output bodies exceed 4 MiB".into()) }
        match self {
            Self::Rows { after, through, offset, rows } => Page::rows(after, through, offset, rows),
            Self::Piece { after, offset, row } => Page::piece(after, offset, row),
        }
    }
}
