//! A test daemon endpoint (sidecar.md 14.1, N2.1): a WebSocket server of the tests at
//! `/api/sidecar` on 127.0.0.1 (a port the system picks), which authenticates the Bearer
//! token as the real entry does (401 and no upgrade otherwise), records every frame a sidecar
//! sends, and sends the frames a test gives it: typed, or the fixtures' text as it is.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use workriver_sidecar::protocol::{Decoded, FromDaemon, ToDaemon};

/// What the endpoint saw.
#[derive(Clone, Debug)]
pub enum Got {
    Connected(u64),
    Frame(u64, Box<ToDaemon>),
    /// A frame it could not read, as it came.
    Unknown(u64, String),
    Closed(u64),
    /// An upgrade refused with 401.
    Refused,
}

enum Cmd {
    Send(String),
    Close,
    /// The endpoint ends: its listener and its connections.
    Stop,
    /// The endpoint shut (its connection closed and every new one dropped before its
    /// handshake), or open again.
    Shut(bool),
}

pub struct Daemon {
    pub url: String,
    pub token: String,
    got: mpsc::Receiver<Got>,
    cmd: UnboundedSender<Cmd>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Everything seen so far, in order.
    pub log: Vec<Got>,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Daemon {
    pub fn start(token: &str) -> Daemon {
        let (got_tx, got) = mpsc::channel();
        let (cmd, mut cmd_rx) = unbounded_channel::<Cmd>();
        let (addr_tx, addr_rx) = mpsc::channel();
        let want = format!("Bearer {token}");
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async move {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                addr_tx.send(listener.local_addr().unwrap()).unwrap();
                let current: Arc<Mutex<Option<UnboundedSender<Message>>>> = Arc::default();
                let c = current.clone();
                let shut = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let s = shut.clone();
                let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();
                tokio::spawn(async move {
                    let mut stop = Some(stop_tx);
                    while let Some(cmd) = cmd_rx.recv().await {
                        let out = c.lock().unwrap().clone();
                        let m = match cmd {
                            Cmd::Send(t) => Message::text(t),
                            Cmd::Close => Message::Close(None),
                            Cmd::Shut(on) => {
                                s.store(on, std::sync::atomic::Ordering::SeqCst);
                                if !on {
                                    continue;
                                }
                                Message::Close(None)
                            }
                            Cmd::Stop => {
                                if let Some(out) = out {
                                    let _ = out.send(Message::Close(None));
                                }
                                if let Some(s) = stop.take() {
                                    let _ = s.send(());
                                }
                                return;
                            }
                        };
                        if let Some(out) = out {
                            let _ = out.send(m);
                        }
                    }
                });
                let mut n = 0u64;
                loop {
                    let accepted = tokio::select! {
                        a = listener.accept() => a,
                        _ = &mut stop_rx => return,
                    };
                    let Ok((stream, _)) = accepted else { return };
                    if shut.load(std::sync::atomic::Ordering::SeqCst) {
                        drop(stream);
                        continue;
                    }
                    n += 1;
                    let conn = n;
                    let want = want.clone();
                    let got = got_tx.clone();
                    let current = current.clone();
                    tokio::spawn(async move {
                        // The callback's type is tungstenite's; its error is the response it sends.
                        #[allow(clippy::result_large_err)]
                        let check = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
                            let ok = req.uri().path() == "/api/sidecar" && req.headers().get("authorization").and_then(|v| v.to_str().ok()) == Some(want.as_str());
                            if ok {
                                Ok(resp)
                            } else {
                                let mut e = ErrorResponse::new(None);
                                *e.status_mut() = StatusCode::UNAUTHORIZED;
                                Err(e)
                            }
                        };
                        let ws = match tokio_tungstenite::accept_hdr_async(stream, check).await {
                            Ok(ws) => ws,
                            Err(_) => {
                                let _ = got.send(Got::Refused);
                                return;
                            }
                        };
                        let (mut sink, mut source) = ws.split();
                        let (out, mut outgoing) = unbounded_channel::<Message>();
                        *current.lock().unwrap() = Some(out);
                        let _ = got.send(Got::Connected(conn));
                        let writer = tokio::spawn(async move {
                            while let Some(m) = outgoing.recv().await {
                                let close = matches!(m, Message::Close(_));
                                if sink.send(m).await.is_err() || close {
                                    let _ = sink.close().await;
                                    return;
                                }
                            }
                        });
                        while let Some(Ok(m)) = source.next().await {
                            match m {
                                Message::Text(t) => {
                                    let _ = got.send(match ToDaemon::decode(&t) {
                                        Decoded::Known(f) => Got::Frame(conn, Box::new(f)),
                                        Decoded::Unknown { .. } => Got::Unknown(conn, t.to_string()),
                                    });
                                }
                                Message::Close(_) => break,
                                _ => {}
                            }
                        }
                        writer.abort();
                        let _ = got.send(Got::Closed(conn));
                    });
                }
            });
        });
        let addr = addr_rx.recv().unwrap();
        Daemon { url: format!("ws://{addr}/api/sidecar"), token: token.into(), got, cmd, thread: Some(thread), log: Vec::new() }
    }

    /// Waits until something seen matches `pred`, at most `within`; returns it.
    pub fn wait(&mut self, within: Duration, pred: impl Fn(&Got) -> bool) -> Option<Got> {
        // What already came is looked at first, a wait of no time included.
        self.drain();
        if let Some(g) = self.log.iter().find(|g| pred(g)) {
            return Some(g.clone());
        }
        let until = Instant::now() + within;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match self.got.recv_timeout(left) {
                Ok(g) => {
                    self.log.push(g.clone());
                    if pred(&g) {
                        return Some(g);
                    }
                }
                Err(_) => return None,
            }
        }
        None
    }

    /// Takes in what came meanwhile, without waiting.
    pub fn drain(&mut self) {
        while let Ok(g) = self.got.try_recv() {
            self.log.push(g);
        }
    }

    /// Waits for a frame that matches `pred`.
    pub fn frame(&mut self, within: Duration, pred: impl Fn(&ToDaemon) -> bool) -> Option<ToDaemon> {
        match self.wait(within, |g| matches!(g, Got::Frame(_, f) if pred(f)))? {
            Got::Frame(_, f) => Some(*f),
            _ => None,
        }
    }

    pub fn frames(&self) -> Vec<ToDaemon> {
        self.log.iter().filter_map(|g| match g {
            Got::Frame(_, f) => Some((**f).clone()),
            _ => None,
        }).collect()
    }

    pub fn connections(&self) -> usize {
        self.log.iter().filter(|g| matches!(g, Got::Connected(_))).count()
    }

    pub fn send(&self, f: &FromDaemon) {
        self.send_text(&f.encode());
    }

    /// Sends a frame's text as it is (a fixture's).
    pub fn send_text(&self, text: &str) {
        let _ = self.cmd.send(Cmd::Send(text.to_owned()));
    }

    /// Closes the present connection.
    pub fn close(&self) {
        let _ = self.cmd.send(Cmd::Close);
    }

    /// Shuts the endpoint (`true`: the present connection closed, every new one dropped
    /// before its handshake) or opens it again.
    pub fn shut(&self, on: bool) {
        let _ = self.cmd.send(Cmd::Shut(on));
    }
}
