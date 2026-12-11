//! The scripted Anthropic Messages endpoint the real CLI is pointed at (`ANTHROPIC_BASE_URL`):
//! a local HTTP server on 127.0.0.1, port 0 (the system gives a free one), that answers `POST
//! /v1/messages` with a case's script as server-sent events and every other path with 404. No
//! model, no network, no account.
//!
//! Of each request it keeps the body and, **of its headers, only their names and two
//! booleans: "the key is the made-up one" and "it has `Authorization`"**. A header's value is
//! never stored, so no token of this machine can sit in a case's memory or reach a dump.

use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::Response;
use serde_json::{Value, json};

use super::Rec;
use super::home::KEY;

/// A point a reply waits at until the case releases it (or its own limit passes).
#[derive(Default)]
pub struct Gate {
    open: AtomicBool,
    notify: tokio::sync::Notify,
    held: Mutex<bool>,
    held_cv: Condvar,
}

impl Gate {
    pub fn new() -> Arc<Gate> {
        Arc::new(Gate::default())
    }

    pub fn release(&self) {
        self.open.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    /// Waits until a reply is held at this gate.
    pub fn wait_held(&self, limit: Duration) -> bool {
        let g = self.held.lock().unwrap();
        let (g, _) = self.held_cv.wait_timeout_while(g, limit, |h| !*h).unwrap();
        *g
    }

    async fn pass(&self) {
        *self.held.lock().unwrap() = true;
        self.held_cv.notify_all();
        loop {
            let n = self.notify.notified();
            if self.open.load(Ordering::SeqCst) {
                return;
            }
            if tokio::time::timeout(Duration::from_secs(150), n)
                .await
                .is_err()
            {
                return;
            }
        }
    }
}

/// One content block of a scripted model message.
#[derive(Clone, Debug)]
pub enum Block {
    Text(String),
    Thinking(String),
    Tool {
        id: String,
        name: String,
        input: Value,
    },
}

pub fn text(t: &str) -> Block {
    Block::Text(t.into())
}

pub fn tool(id: &str, name: &str, input: Value) -> Block {
    Block::Tool {
        id: id.into(),
        name: name.into(),
        input,
    }
}

pub fn bash(id: &str, command: &str) -> Block {
    tool(
        id,
        "Bash",
        json!({"command": command, "description": "scripted"}),
    )
}

/// One step of a reply's body.
pub enum Step {
    /// One server-sent event: `event: <type>` and `data: <json>`.
    Event(Value),
    Wait(Arc<Gate>),
    Sleep(Duration),
}

/// What the stream answers one request with.
pub enum Reply {
    /// A message of these blocks, streamed; held at the gate, if any, after `message_start`.
    Message(Vec<Block>, Option<Arc<Gate>>),
    /// Steps as they are (an `error` event after a 200).
    Steps(Vec<Step>),
    /// A status with the API's error body `{type: error, error: {type, message}}`, and a
    /// `retry-after` of 1 s for a status the API retries.
    Error(u16, &'static str),
    /// The whole reply held at the gate before anything is sent.
    Held(Arc<Gate>, Box<Reply>),
}

pub fn message(blocks: Vec<Block>) -> Reply {
    Reply::Message(blocks, None)
}

pub fn says(t: &str) -> Reply {
    message(vec![text(t)])
}

/// One request the binary sent.
#[derive(Clone, Debug)]
pub struct Call {
    /// Its place among this stream's requests, from 0.
    pub n: usize,
    pub method: String,
    pub path: String,
    /// The header names, in lower case, sorted. No value.
    pub header_names: Vec<String>,
    /// `x-api-key`: none, the made-up key (true) or another (false).
    pub key_is_made_up: Option<bool>,
    pub has_authorization: bool,
    pub body: Value,
}

impl Call {
    /// A request of the main loop: a streamed Messages request that offers `Bash`.
    /// A request of the main loop, streamed or not (the CLI falls back to one not streamed
    /// after a stream that failed: S6).
    pub fn of_the_loop(&self) -> bool {
        self.messages() && self.tools().iter().any(|t| t == "Bash")
    }

    pub fn main(&self) -> bool {
        self.messages()
            && self.body.get("stream") == Some(&Value::Bool(true))
            && self.tools().iter().any(|t| t == "Bash")
    }

    pub fn messages(&self) -> bool {
        self.method == "POST" && self.path == "/v1/messages"
    }

    pub fn tools(&self) -> Vec<String> {
        self.body
            .get("tools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| t.get("name").and_then(Value::as_str).map(str::to_string))
            .collect()
    }

    /// The system prompt as one text.
    pub fn system(&self) -> String {
        match self.body.get("system") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        }
    }

    pub fn messages_list(&self) -> &[Value] {
        self.body
            .get("messages")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Each message as (role, its text: text blocks, tool results' text, other blocks as
    /// `<type>`).
    pub fn texts(&self) -> Vec<(String, String)> {
        self.messages_list()
            .iter()
            .map(|m| {
                (
                    m.get("role")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    content_text(m.get("content")),
                )
            })
            .collect()
    }
}

/// A message's content as one text.
pub fn content_text(c: Option<&Value>) -> String {
    match c {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|b| match b.get("type").and_then(Value::as_str) {
                Some("text") => b
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                Some("tool_result") => format!("<tool_result {}>", content_text(b.get("content"))),
                Some(t) => format!("<{t}>"),
                None => String::new(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// What answers a main-loop request: the script. Every other Messages request (a title, a
/// summary that offers no tools) gets the `other` script's reply, else a plain text.
pub type Script = Box<dyn FnMut(&Call) -> Reply + Send>;

struct State {
    script: Script,
    calls: Vec<Call>,
}

/// The running stream.
pub struct Stream {
    pub port: u16,
    state: Arc<(Mutex<State>, Condvar)>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Stream {
    pub fn start(rec: Rec, script: Script) -> Stream {
        Stream::start_on(rec, script, 0)
    }

    /// As [`Stream::start`], on `port` of 127.0.0.1 (0: one the system picks). The acceptance
    /// rig names one of the ports its machine's rule lets its user reach.
    pub fn start_on(rec: Rec, script: Script, port: u16) -> Stream {
        let state = Arc::new((
            Mutex::new(State {
                script,
                calls: Vec::new(),
            }),
            Condvar::new(),
        ));
        let (port_tx, port_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let st = state.clone();
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async move {
                let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.unwrap();
                port_tx.send(listener.local_addr().unwrap().port()).unwrap();
                let app = axum::Router::new().fallback(
                    move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
                        let st = st.clone();
                        let rec = rec.clone();
                        async move { answer(st, rec, method, uri, headers, body).await }
                    },
                );
                axum::serve(listener, app)
                    .with_graceful_shutdown(async move {
                        let _ = stop_rx.await;
                    })
                    .await
                    .unwrap();
            });
        });
        let port = port_rx.recv().unwrap();
        // The daemon's own port is never this stand-in's.
        assert_ne!(port, 47820, "the system gave the daemon's port");
        Stream {
            port,
            state,
            stop: Some(stop_tx),
            thread: Some(thread),
        }
    }

    /// Every request the stream received, in order.
    pub fn calls(&self) -> Vec<Call> {
        self.state.0.lock().unwrap().calls.clone()
    }

    /// The main loop's requests, in order.
    pub fn main_calls(&self) -> Vec<Call> {
        self.calls().into_iter().filter(Call::main).collect()
    }

    /// Waits until the stream has received `n` requests of the main loop.
    pub fn wait_main(&self, n: usize, limit: Duration) -> bool {
        let g = self.state.0.lock().unwrap();
        let (g, _) = self
            .state
            .1
            .wait_timeout_while(g, limit, |s| {
                s.calls.iter().filter(|c| c.main()).count() < n
            })
            .unwrap();
        g.calls.iter().filter(|c| c.main()).count() >= n
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        drop(self.thread.take());
    }
}

/// What a request's headers are kept as: names, and the two booleans. The one place headers are
/// read.
pub fn headers_kept(headers: &HeaderMap) -> (Vec<String>, Option<bool>, bool) {
    let mut names: Vec<String> = headers
        .keys()
        .map(|k| k.as_str().to_ascii_lowercase())
        .collect();
    names.sort();
    names.dedup();
    let key = headers
        .get("x-api-key")
        .map(|v| v.as_bytes() == KEY.as_bytes());
    let auth = headers.contains_key("authorization");
    (names, key, auth)
}

async fn answer(
    st: Arc<(Mutex<State>, Condvar)>,
    rec: Rec,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (header_names, key_is_made_up, has_authorization) = headers_kept(&headers);
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let (call, reply) = {
        let mut s = st.0.lock().unwrap();
        let n = s.calls.len();
        let call = Call {
            n,
            method: method.as_str().into(),
            path: uri.path().into(),
            header_names,
            key_is_made_up,
            has_authorization,
            body: parsed,
        };
        let reply = if call.messages() {
            Some((s.script)(&call))
        } else {
            None
        };
        s.calls.push(call.clone());
        st.1.notify_all();
        (call, reply)
    };
    rec.value(
        "model",
        json!({"n": call.n, "method": call.method, "path": call.path, "headers": call.header_names, "key_is_made_up": call.key_is_made_up, "has_authorization": call.has_authorization, "main": call.main(), "model": call.body.get("model"), "messages": call.messages_list().len(), "size": body.len(), "sha256": sha256(&body)}),
    );
    let Some(mut reply) = reply else {
        return error_response(404, "not_found_error");
    };
    while let Reply::Held(gate, inner) = reply {
        gate.pass().await;
        reply = *inner;
    }
    let model = call
        .body
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("scripted")
        .to_string();
    let streamed = call.body.get("stream") == Some(&Value::Bool(true));
    respond(reply, &model, call.n, streamed)
}

fn error_response(code: u16, ty: &str) -> Response {
    let mut b = Response::builder()
        .status(StatusCode::from_u16(code).unwrap())
        .header("content-type", "application/json")
        .header("request-id", "req_scripted");
    if matches!(code, 429 | 500 | 529) {
        b = b.header("retry-after", "1");
    }
    b.body(Body::from(
        json!({"type": "error", "error": {"type": ty, "message": format!("scripted {ty}")}})
            .to_string(),
    ))
    .unwrap()
}

fn respond(reply: Reply, model: &str, n: usize, streamed: bool) -> Response {
    let steps = match reply {
        Reply::Error(code, ty) => return error_response(code, ty),
        Reply::Held(..) => unreachable!("passed in answer"),
        Reply::Steps(s) => s,
        Reply::Message(blocks, gate) if streamed => events(&blocks, model, n, gate),
        Reply::Message(blocks, _) => {
            return Response::builder()
                .status(200)
                .header("content-type", "application/json")
                .body(Body::from(whole(&blocks, model, n).to_string()))
                .unwrap();
        }
    };
    let (tx, rx) = tokio::sync::mpsc::channel::<Bytes>(64);
    tokio::spawn(async move {
        for step in steps {
            match step {
                Step::Event(v) => {
                    let ty = v
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if tx
                        .send(Bytes::from(format!("event: {ty}\ndata: {v}\n\n")))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                Step::Wait(g) => g.pass().await,
                Step::Sleep(d) => tokio::time::sleep(d).await,
            }
        }
    });
    let body = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|b| (Ok::<_, Infallible>(b), rx))
    });
    Response::builder()
        .status(200)
        .header("content-type", "text/event-stream")
        .header("request-id", "req_scripted")
        .body(Body::from_stream(body))
        .unwrap()
}

/// The message id of the `n`th request's reply.
pub fn message_id(n: usize) -> String {
    format!("msg_scripted_{n:04}")
}

/// The usage every scripted message reports: 11 in, 7 out.
pub const USAGE: (u64, u64) = (11, 7);

/// The server-sent events of one message of `blocks`, as the API streams them: a text in two
/// deltas, a thinking block's text and its signature, a tool use's input as one JSON delta.
pub fn events(blocks: &[Block], model: &str, n: usize, gate: Option<Arc<Gate>>) -> Vec<Step> {
    let mut ev = vec![Step::Event(
        json!({"type": "message_start", "message": {"id": message_id(n), "type": "message", "role": "assistant", "model": model, "content": [], "stop_reason": null, "stop_sequence": null, "usage": {"input_tokens": USAGE.0, "output_tokens": 1}}}),
    )];
    if let Some(g) = gate {
        ev.push(Step::Wait(g));
    }
    let mut stop = "end_turn";
    for (i, b) in blocks.iter().enumerate() {
        match b {
            Block::Text(t) => {
                ev.push(Step::Event(json!({"type": "content_block_start", "index": i, "content_block": {"type": "text", "text": ""}})));
                let half = t
                    .char_indices()
                    .nth(t.chars().count() / 2)
                    .map(|(k, _)| k)
                    .unwrap_or(0)
                    .max(1)
                    .min(t.len());
                for piece in [&t[..half], &t[half..]] {
                    if !piece.is_empty() {
                        ev.push(Step::Event(json!({"type": "content_block_delta", "index": i, "delta": {"type": "text_delta", "text": piece}})));
                    }
                }
            }
            Block::Thinking(t) => {
                ev.push(Step::Event(json!({"type": "content_block_start", "index": i, "content_block": {"type": "thinking", "thinking": "", "signature": ""}})));
                ev.push(Step::Event(json!({"type": "content_block_delta", "index": i, "delta": {"type": "thinking_delta", "thinking": t}})));
                ev.push(Step::Event(json!({"type": "content_block_delta", "index": i, "delta": {"type": "signature_delta", "signature": "c2NyaXB0ZWQ="}})));
            }
            Block::Tool { id, name, input } => {
                stop = "tool_use";
                ev.push(Step::Event(json!({"type": "content_block_start", "index": i, "content_block": {"type": "tool_use", "id": id, "name": name, "input": {}}})));
                ev.push(Step::Event(json!({"type": "content_block_delta", "index": i, "delta": {"type": "input_json_delta", "partial_json": input.to_string()}})));
            }
        }
        ev.push(Step::Event(
            json!({"type": "content_block_stop", "index": i}),
        ));
    }
    ev.push(Step::Event(json!({"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": null}, "usage": {"output_tokens": USAGE.1}})));
    ev.push(Step::Event(json!({"type": "message_stop"})));
    ev
}

/// The same message, not streamed.
fn whole(blocks: &[Block], model: &str, n: usize) -> Value {
    let content: Vec<Value> = blocks
        .iter()
        .map(|b| match b {
            Block::Text(t) => json!({"type": "text", "text": t}),
            Block::Thinking(t) => {
                json!({"type": "thinking", "thinking": t, "signature": "c2NyaXB0ZWQ="})
            }
            Block::Tool { id, name, input } => {
                json!({"type": "tool_use", "id": id, "name": name, "input": input})
            }
        })
        .collect();
    let stop = if blocks.iter().any(|b| matches!(b, Block::Tool { .. })) {
        "tool_use"
    } else {
        "end_turn"
    };
    json!({"id": message_id(n), "type": "message", "role": "assistant", "model": model, "content": content, "stop_reason": stop, "stop_sequence": null, "usage": {"input_tokens": USAGE.0, "output_tokens": USAGE.1}})
}

pub fn sha256(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

/// Replies a case pushes in order: each main-loop request takes the next one; with none left
/// it gets a plain text. Every other Messages request gets a plain text.
#[derive(Clone, Default)]
pub struct Queue {
    model: Arc<Mutex<std::collections::VecDeque<Reply>>>,
}

impl Queue {
    pub fn new() -> Queue {
        Queue::default()
    }

    pub fn push(&self, r: Reply) -> &Queue {
        self.model.lock().unwrap().push_back(r);
        self
    }

    /// Empties what is left of the script (the acceptance rig, before each case).
    pub fn clear(&self) {
        self.model.lock().unwrap().clear();
    }

    /// A tool call, then (for the request that gives back its result) a text.
    pub fn call(&self, block: Block, after: &str) -> &Queue {
        self.push(message(vec![block]));
        self.push(says(after))
    }

    pub fn script(&self) -> Script {
        let q = self.clone();
        Box::new(move |c: &Call| {
            if !c.main() {
                return says("SCRIPTED OTHER");
            }
            q.model
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| says("SCRIPTED DONE"))
        })
    }
}
