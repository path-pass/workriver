//! The machine WebSocket (services.md 4.1, machines.md 3.4).
use std::fmt;
use std::time::Duration;

use anyhow::{Context, bail};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::net::UnixStream;
use tokio::time::{self, Instant, Interval, MissedTickBehavior};
use tokio_tungstenite::{WebSocketStream, tungstenite::{Error, Message, Utf8Bytes, protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode}}};
use workriver_sidecar::host::FRAME;

pub(super) const ENDPOINT: &str = "/api/v1/machine";
pub(super) const MACHINE: &str = "x-workriver-machine";

/// M1, always the first text frame. The two lists name agents and their
/// start numbers. A machine service has one start across all reconnects.
#[derive(Clone, Serialize, Deserialize)]
pub struct Opening {
    pub machine: String,
    pub start: String,
    pub ledger: String,
    pub remaining: Vec<(String, u32)>,
    pub acted: Vec<(String, u32)>,
}

impl Opening {
    pub(super) fn check(&self, machine: &crate::ids::MachineId) -> anyhow::Result<()> {
        use crate::ids::{AgentId, canonical_id};
        anyhow::ensure!(self.machine == machine.as_str(), "machine differs from the request");
        canonical_id("machine service start", &self.start)?;
        canonical_id("ledger", &self.ledger)?;
        let mut seen = std::collections::HashSet::new();
        for (agent, generation) in &self.acted {
            anyhow::ensure!(seen.insert(agent), "duplicate highest start");
            anyhow::ensure!(*generation != 0, "invalid highest start");
            AgentId::parse(agent)?;
        }
        for (agent, generation) in &self.remaining {
            anyhow::ensure!(*generation != 0, "invalid old start");
            AgentId::parse(agent)?;
        }
        Ok(())
    }
}

pub(super) const SILENCE: Duration = Duration::from_secs(30);
pub(super) type Socket = WebSocketStream<UnixStream>;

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

    pub fn decode<T: DeserializeOwned>(&self) -> anyhow::Result<T> {
        serde_json::from_str(&self.0).map_err(|_| anyhow::anyhow!("invalid machine frame"))
    }
}

/// M0 is the same in both directions, including while waiting for M1.
pub(super) struct Link<S = UnixStream> {
    pub(super) socket: WebSocketStream<S>,
    ping: Interval,
    heard: Instant,
}

impl<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin> Link<S> {
    pub fn new(socket: WebSocketStream<S>) -> Self {
        let heard = Instant::now();
        let every = Duration::from_secs(10);
        let mut ping = time::interval_at(heard + every, every);
        ping.set_missed_tick_behavior(MissedTickBehavior::Skip);
        Self { socket, ping, heard }
    }

    async fn write(&mut self, message: Message) -> anyhow::Result<()> {
        time::timeout_at(self.heard + SILENCE, self.socket.send(message)).await.context("machine link silent")??;
        Ok(())
    }

    pub async fn send(&mut self, frame: Frame) -> anyhow::Result<()> {
        self.write(Message::Text(frame.0)).await
    }

    pub async fn close(&mut self, code: CloseCode, reason: &'static str) {
        let _ = self.write(Message::Close(Some(CloseFrame { code, reason: reason.into() }))).await;
    }

    pub async fn read(&mut self) -> anyhow::Result<Frame> {
        let result = self.receive().await;
        if let Err(e) = &result && oversized(e) {
            self.close(CloseCode::Size, "a machine frame exceeds 64 MiB").await;
        }
        result
    }

    pub async fn receive(&mut self) -> anyhow::Result<Frame> {
        loop {
            let message = tokio::select! {
                biased;
                _ = time::sleep_until(self.heard + SILENCE) => bail!("machine link silent"),
                _ = self.ping.tick() => {
                    self.write(Message::Ping(Default::default())).await?;
                    continue;
                }
                m = self.socket.next() => m.context("machine link ended")?,
            };
            self.heard = Instant::now();
            match message {
                Ok(Message::Text(text)) => return Ok(Frame(text)),
                // tungstenite answers the ping on the next read.
                Ok(Message::Ping(_) | Message::Pong(_)) => {}
                Ok(Message::Close(_)) => bail!("machine link closed"),
                Err(e @ Error::Capacity(_)) => {
                    return Err(anyhow::Error::new(e).context("a machine frame exceeds 64 MiB"));
                }
                Err(e) => return Err(e.into()),
                _ => bail!("expected a text frame"),
            }
        }
    }
}

pub(super) fn oversized(e: &anyhow::Error) -> bool {
    matches!(e.downcast_ref::<Error>(), Some(Error::Capacity(_)))
}

// Only a launch on the test link carries these fields. Secret itself
// cannot be serialized by a derived implementation elsewhere.
#[cfg(feature = "stand-in")]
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
