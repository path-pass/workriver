//! A sidecar's connection, from its upgrade to its end (sidecar.md 3.1, 3.6): its reader and
//! its writer, `publish` into its buffer, and the hang-ups.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{Notify, mpsc};
use workriver_sidecar::protocol::{self, FromDaemon, ToDaemon};

use super::{Authenticate, Sidecars, lock};
use crate::agents::runtime::{Conn, Event};

/// One connection's way out: its buffer, and its end.
pub(super) struct Line {
    out: mpsc::Sender<FromDaemon>,
    /// Cut at once (a buffer that overflowed).
    end: Arc<Notify>,
    /// Ended in order (a hang-up): the reader stops (3.1).
    order: Arc<Notify>,
    /// Ended in order: the writer's 2 s to write out start (3.1), whatever the reader does.
    write_out: Arc<Notify>,
}

impl Line {
    /// Ended in order, from now: the reader stops, the writer's bound starts.
    fn order(&self) {
        self.order.notify_one();
        self.write_out.notify_one();
    }
}

/// The number lives from the start of the HTTP check to the end of
/// the reader. Even a failed upgrade ends the reservation exactly once.
pub(crate) struct Reserved<'a> {
    rt: &'a Sidecars,
    pub conn: Conn,
}

impl Drop for Reserved<'_> {
    fn drop(&mut self) {
        self.rt.queue.put(Event::Disconnected { conn: self.conn });
    }
}

/// End the writer and remove the line before giving up the number.
struct Ended<'a> {
    rt: &'a Sidecars,
    conn: Conn,
    writer: tokio::task::AbortHandle,
}

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        lock(&self.rt.conns).remove(&self.conn);
        self.writer.abort();
    }
}

/// How a connection's reader stopped.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    /// Cut: the writer goes at once.
    Cut,
    /// Its writer ended by itself.
    Written,
    /// Ended in order, or by the peer, a bound or a refusal: the writer writes what is left,
    /// then the close, within [`WRITE_OUT`].
    WriteOut,
}

/// A connection's writer is given this long to write what was published before its end, and
/// the close, before it is cut (3.1).
pub const WRITE_OUT: Duration = Duration::from_secs(2);

impl Sidecars {
    pub(super) fn publish(&self, to: Conn, frame: FromDaemon) -> bool {
        let mut conns = lock(&self.conns);
        let Some(line) = conns.get(&to) else { return false };
        match line.out.try_send(frame) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => {
                // A sidecar that does not take what it is sent: its connection is dropped (3.1),
                // and gone from here at once, so no later frame is taken for it while its task
                // ends.
                tracing::warn!(?to, "a sidecar's buffer is full; its connection is ended");
                line.end.notify_one();
                conns.remove(&to);
                false
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        }
    }

    /// Ended in order: its line goes, so its writer writes what was published before (a
    /// refusal among it), then the close; its reader stops at once and gives the writer
    /// [`WRITE_OUT`] from now, then cuts it (3.1, 3.2).
    pub(super) fn hang_up(&self, conn: Conn) {
        if let Some(line) = lock(&self.conns).remove(&conn) {
            line.order();
        }
    }

    pub(super) fn hang_up_all(&self) {
        for (_, line) in lock(&self.conns).drain() {
            line.order();
        }
    }

    pub(crate) fn reserve(&self) -> Reserved<'_> {
        Reserved { rt: self, conn: Conn(self.next_conn.fetch_add(1, Ordering::Relaxed)) }
    }

    /// One connection, from the upgrade to its end (3.1, 3.6): its number from one counter of
    /// the process; a reader that puts each authenticated frame in the queue against the
    /// connection's share, `hello` first within its bound; a writer of what `publish` gave,
    /// through the buffer, with its pings; the silence bound. Its end is `Disconnected`.
    pub(crate) async fn connection(&self, reserved: Reserved<'_>, socket: WebSocket, authenticate: Authenticate) {
        let conn = reserved.conn;
        let b = self.s.bounds;
        let (out, mut rx) = mpsc::channel::<FromDaemon>(b.buffer.max(1));
        let (end, order, write_out) = (Arc::new(Notify::new()), Arc::new(Notify::new()), Arc::new(Notify::new()));
        lock(&self.conns).insert(conn, Line { out, end: Arc::clone(&end), order: Arc::clone(&order), write_out: Arc::clone(&write_out) });
        let (mut sink, mut stream) = socket.split();
        // The writer: what `publish` gave, in order, with its pings. When the line goes (the
        // connection is ended in order) it writes what is left, then the close, and ends;
        // from the moment the end is ordered it has [`WRITE_OUT`] for that, then it stops,
        // whatever the reader is doing.
        let bound = Arc::clone(&write_out);
        #[cfg(feature = "stand-in")]
        let tap = self.gates().output;
        let mut writer = tokio::spawn(async move {
            let write = async move {
                let mut ping = tokio::time::interval(b.ping);
                ping.tick().await;
                loop {
                    tokio::select! {
                        f = rx.recv() => match f {
                            Some(f) => {
                                if sink.send(Message::Text(f.encode().into())).await.is_err() { return }
                                #[cfg(feature = "stand-in")]
                                if let (Some(at), FromDaemon::Give { deliveries }) = (&tap, f) {
                                    for d in deliveries.iter().filter(|d| d.kind == "close") {
                                        at(&format!("close {} {} {:?}", d.id, conn.0, Instant::now()));
                                    }
                                }
                            }
                            None => break,
                        },
                        _ = ping.tick() => if sink.send(Message::Ping(Default::default())).await.is_err() { return },
                    }
                }
                let _ = sink.close().await;
            };
            tokio::pin!(write);
            tokio::select! {
                () = &mut write => {}
                () = bound.notified() => {
                    if tokio::time::timeout(WRITE_OUT, &mut write).await.is_err() {
                        tracing::info!(?conn, "a sidecar's connection could not be written out within its bound: cut");
                    }
                }
            }
        });
        let authenticate = Arc::new(authenticate);
        let ended = Ended { rt: self, conn, writer: writer.abort_handle() };
        let first_by = Instant::now() + b.first;
        let mut hello = false;
        let how = loop {
            let bound = if hello { b.silence } else { first_by.saturating_duration_since(Instant::now()) };
            // An end comes before a frame that is there at the same moment: nothing of a
            // connection that is ended is read after it.
            let next = tokio::select! {
                biased;
                () = end.notified() => break How::Cut,
                () = order.notified() => break How::WriteOut,
                _ = &mut writer => break How::Written,
                m = tokio::time::timeout(bound, stream.next()) => m,
            };
            let msg = match next {
                Err(_) => {
                    tracing::info!(?conn, hello, "a sidecar's connection is closed: nothing came within its bound");
                    break How::WriteOut;
                }
                Ok(None) => break How::WriteOut,
                Ok(Some(Err(e))) => {
                    tracing::info!(?conn, error = %e, "a sidecar's connection failed");
                    break How::WriteOut;
                }
                Ok(Some(Ok(m))) => m,
            };
            let text = match msg {
                Message::Text(t) => t,
                Message::Close(_) => break How::WriteOut,
                Message::Binary(_) => {
                    tracing::info!(?conn, "a binary frame from a sidecar: its connection is closed");
                    break How::WriteOut;
                }
                // A ping or a pong: something was received.
                _ => continue,
            };
            // The first hello's protocol, read before anything else of it (3.2): another one
            // is refused, readably, whatever the rest of it is; nothing reaches the consumer.
            if !hello && let Some(p) = protocol::hello_protocol(text.as_str()).filter(|p| *p != protocol::PROTOCOL) {
                tracing::info!(?conn, protocol = p, "a hello of a protocol this daemon does not speak is refused");
                self.publish(conn, FromDaemon::Refused { reason: "protocol".into() });
                break How::WriteOut;
            }
            let frame = match ToDaemon::decode(text.as_str()) {
                Ok(f) => f,
                Err(e) => {
                    // A program error (sidecar.md 3.2): logged where, not what (the error's
                    // text may quote the frame); nothing of it is applied.
                    tracing::warn!(?conn, class = ?e.classify(), column = e.column(), "a sidecar's frame does not decode: its connection is closed");
                    break How::WriteOut;
                }
            };
            if !hello && !matches!(frame, ToDaemon::Hello(_)) {
                tracing::info!(?conn, "a sidecar's first frame is not hello: its connection is closed");
                break How::WriteOut;
            }
            // Judged off this task (it reads the store), so that an end is not held up by it;
            // what it gives after the end is dropped. A panic in it is this task's.
            let judge = Arc::clone(&authenticate);
            let judged = tokio::task::spawn_blocking(move || judge(conn, frame));
            let judged = tokio::select! {
                biased;
                () = end.notified() => break How::Cut,
                () = order.notified() => break How::WriteOut,
                j = judged => j,
            };
            let judged = match judged {
                Ok(r) => r,
                Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
                Err(e) => {
                    tracing::warn!(?conn, error = %e, "a sidecar's frame could not be judged: its connection is ended");
                    break How::WriteOut;
                }
            };
            match judged {
                Ok(event) => {
                    if let Event::Connected { agent, generation, .. } = &event {
                        // Bound: its next repeated look starts again at the first pause (2.6).
                        lock(&self.pauses).remove(&(agent.clone(), *generation));
                    }
                    #[cfg(feature = "stand-in")]
                    let head = match &event {
                        Event::Frame { frame: ToDaemon::Head { head, .. }, .. } => Some(*head),
                        _ => None,
                    };
                    hello = true;
                    // Waiting for room in the queue does not hold the connection's end up.
                    tokio::select! {
                        biased;
                        () = end.notified() => break How::Cut,
                        () = order.notified() => break How::WriteOut,
                        _ = &mut writer => break How::Written,
                        () = self.queue.tell(event) => {
                            #[cfg(feature = "stand-in")]
                            if let (Some(at), Some(n)) = (self.gates().output, head) { at(&format!("queued {n}")); }
                        }
                    }
                }
                Err(why) => {
                    tracing::info!(?conn, why, "a sidecar's frame is refused: its connection is ended");
                    break How::WriteOut;
                }
            }
        };
        if how == How::WriteOut {
            // Its line goes (a hang-up took it already, and started the writer's bound then):
            // the writer writes what is left, then the close, within its bound, and stops.
            if let Some(line) = lock(&self.conns).remove(&conn) {
                line.order();
            }
            let _ = (&mut writer).await;
        }
        drop(ended);
    }
}
