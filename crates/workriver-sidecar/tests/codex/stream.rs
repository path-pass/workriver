//! The scripted Responses stream: a local HTTP server on 127.0.0.1, port 0, that plays a
//! case's script and keeps every request it was sent. Its receiving end is what a case reads
//! to know what the model was given. No model, no network, no account.

use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::Response;
use serde_json::{Value, json};

use super::Rec;

/// A point a reply waits at until the case releases it (or the gate's own limit passes, or
/// the binary drops the connection).
#[derive(Default)]
pub struct Gate {
    open: AtomicBool,
    notify: tokio::sync::Notify,
    /// Set when a reply reached the gate: the binary's request is in flight and held.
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
            // A gate never holds longer than this; a case that forgets one ends anyway.
            if tokio::time::timeout(Duration::from_secs(150), n).await.is_err() {
                return;
            }
        }
    }
}

/// One step of a reply's body.
pub enum Step {
    /// One server-sent event, `data: <json>`.
    Event(Value),
    Wait(Arc<Gate>),
    Sleep(Duration),
}

/// What the stream answers one request with.
pub enum Reply {
    Sse(Vec<Step>),
    /// A status with a JSON body (the 429).
    Status(u16, Value),
}

/// One request the binary sent to the model.
pub struct Call {
    /// Its place among this stream's requests, from 0.
    pub n: usize,
    pub body: Value,
}

impl Call {
    /// The automatic reviewer's request: it asks for a JSON output schema.
    pub fn reviewer(&self) -> bool {
        self.body.pointer("/text/format/type").and_then(Value::as_str) == Some("json_schema")
    }

    /// The outputs of tool calls this request gives the model, by call id.
    pub fn output_of(&self, call_id: &str) -> Option<&Value> {
        self.inputs().iter().find(|i| {
            i.get("call_id").and_then(Value::as_str) == Some(call_id) && i.get("type").and_then(Value::as_str).is_some_and(|t| t.ends_with("_output"))
        })
    }

    pub fn inputs(&self) -> &[Value] {
        self.body.get("input").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The names of the tools offered, `namespace/name`, from the request's `tools` and
    /// from its `additional_tools` input items.
    pub fn tools(&self) -> Vec<String> {
        let mut out = Vec::new();
        let lists = self.body.get("tools").into_iter().chain(self.inputs().iter().filter(|i| i.get("type").and_then(Value::as_str) == Some("additional_tools")).filter_map(|i| i.get("tools")));
        for list in lists {
            for t in list.as_array().into_iter().flatten() {
                // A tool without a name is offered as "", which names no tool a case asks about.
                let name = t.get("name").and_then(Value::as_str).unwrap_or("");
                match t.get("tools").and_then(Value::as_array) {
                    Some(sub) => out.extend(sub.iter().filter_map(|s| s.get("name").and_then(Value::as_str)).map(|s| format!("{name}/{s}"))),
                    None => out.push(name.to_string()),
                }
            }
        }
        out
    }

    /// The texts of the input messages of `role`.
    pub fn texts(&self, role: &str) -> Vec<String> {
        self.inputs()
            .iter()
            .filter(|i| i.get("role").and_then(Value::as_str) == Some(role))
            .flat_map(|i| i.get("content").and_then(Value::as_array).cloned().unwrap_or_default())
            .filter_map(|c| c.get("text").and_then(Value::as_str).map(str::to_string))
            .collect()
    }
}

pub type Script = Box<dyn FnMut(&Call) -> Reply + Send>;

struct State {
    script: Script,
    calls: Vec<Value>,
    /// The tools the request before offered, and its input items' digests.
    before: (Option<Vec<String>>, Vec<String>),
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
        let state = Arc::new((Mutex::new(State { script, calls: Vec::new(), before: (None, Vec::new()) }), Condvar::new()));
        let (port_tx, port_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let st = state.clone();
        let thread = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async move {
                let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.unwrap();
                port_tx.send(listener.local_addr().unwrap().port()).unwrap();
                let app = axum::Router::new().fallback(move |method: axum::http::Method, uri: Uri, headers: HeaderMap, body: Bytes| {
                    let st = st.clone();
                    let rec = rec.clone();
                    async move { answer(st, rec, method, uri, headers, body) }
                });
                axum::serve(listener, app).with_graceful_shutdown(async move {
                    let _ = stop_rx.await;
                })
                .await
                .unwrap();
            });
        });
        let port = port_rx.recv().unwrap();
        Stream { port, state, stop: Some(stop_tx), thread: Some(thread) }
    }

    /// Every request the stream received, in order.
    /// Every request the binary made of the model, whole. A body the judges could not read
    /// (not JSON, no `input` list, a message whose content is not a list) fails the case:
    /// read as no input it would be "the model was not told".
    pub fn calls(&self) -> Vec<Value> {
        let calls = self.state.0.lock().unwrap().calls.clone();
        for (n, c) in calls.iter().enumerate() {
            let Some(input) = c.get("input").and_then(Value::as_array) else {
                super::point::broken(format!("model request {n}: no input list"));
            };
            if input.iter().any(|i| i.get("type").and_then(Value::as_str) == Some("message") && !i.get("content").is_some_and(Value::is_array)) {
                super::point::broken(format!("model request {n}: a message whose content is not a list"));
            }
        }
        calls
    }

    /// Waits until the stream has received `n` requests.
    pub fn wait_calls(&self, n: usize, limit: Duration) -> bool {
        let g = self.state.0.lock().unwrap();
        let (g, _) = self.state.1.wait_timeout_while(g, limit, |s| s.calls.len() < n).unwrap();
        g.calls.len() >= n
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        // A held reply keeps its connection until its gate's limit: do not wait for it.
        drop(self.thread.take());
    }
}

fn answer(st: Arc<(Mutex<State>, Condvar)>, rec: Rec, method: axum::http::Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    let parsed: Value = serde_json::from_slice(&body).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()));
    let kept = {
        let mut g = st.0.lock().unwrap();
        compact(&parsed, &mut g.before)
    };
    rec.value("model", json!({"method": method.as_str(), "path": uri.path(), "encoding": headers.get("content-encoding").and_then(|v| v.to_str().ok()), "size": body.len(), "sha256": sha256(&body), "body": kept}));
    if method != axum::http::Method::POST || !uri.path().ends_with("/responses") {
        return Response::builder().status(StatusCode::NOT_FOUND).body(Body::empty()).unwrap();
    }
    let reply = {
        let mut s = st.0.lock().unwrap();
        let n = s.calls.len();
        s.calls.push(parsed.clone());
        st.1.notify_all();
        (s.script)(&Call { n, body: parsed })
    };
    match reply {
        Reply::Status(code, body) => Response::builder()
            .status(code)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        Reply::Sse(steps) => {
            let (tx, rx) = tokio::sync::mpsc::channel::<Bytes>(64);
            tokio::spawn(async move {
                for step in steps {
                    match step {
                        Step::Event(v) => {
                            if tx.send(Bytes::from(format!("data: {v}\n\n"))).await.is_err() {
                                return;
                            }
                        }
                        Step::Wait(g) => g.pass().await,
                        Step::Sleep(d) => tokio::time::sleep(d).await,
                    }
                }
            });
            let body = futures_util::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|b| (Ok::<_, Infallible>(b), rx)) });
            Response::builder().status(200).header("content-type", "text/event-stream").body(Body::from_stream(body)).unwrap()
        }
    }
}

pub fn sha256(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// What a case's frames keep of a model request (its whole body is in [`Stream::calls`]): what the cases assert on, and of the rest
/// its size and digest. The request is what the binary sends the model, not its word to a
/// client. Whole: the outputs of the model's calls (what a tool gave back), and a message of
/// the user or the developer that carries a case's marker `MEASURED` or a consent of the
/// retry action. The model's own calls by their type, name and call id. Every other item by
/// its type, role, size and digest. The items that open the request as they opened the
/// stream's request before (the history it repeats) are counted, not listed again. The
/// tools offered, when they differ from that request's.
fn compact(body: &Value, before: &mut (Option<Vec<String>>, Vec<String>)) -> Value {
    let call = Call { n: 0, body: body.clone() };
    let digests: Vec<String> = call.inputs().iter().map(|i| sha256(i.to_string().as_bytes())).collect();
    let same = digests.iter().zip(before.1.iter()).take_while(|(a, b)| a == b).count();
    before.1 = digests;
    let tools_before = &mut before.0;
    let inputs: Vec<Value> = call
        .inputs()
        .iter()
        .skip(same)
        .map(|i| {
            let ty = i.get("type").and_then(Value::as_str).unwrap_or("");
            let role = i.get("role").and_then(Value::as_str).unwrap_or("");
            let text = i.to_string();
            if ty.ends_with("_output") || ((role == "user" || role == "developer") && (text.contains("MEASURED") || text.contains("Approved action"))) {
                i.clone()
            } else if ty.ends_with("_call") {
                json!({"type": ty, "name": i.get("name"), "call_id": i.get("call_id")})
            } else {
                json!({"type": ty, "role": role, "size": text.len(), "sha256": sha256(text.as_bytes())})
            }
        })
        .collect();
    let tools = call.tools();
    let tools = if tools_before.as_ref() == Some(&tools) {
        json!("as before")
    } else {
        *tools_before = Some(tools.clone());
        // By name the question tools a case asks about; the list by its count and digest (the
        // whole list is in the case's calls).
        json!({"count": tools.len(), "sha256": sha256(tools.join("\n").as_bytes()), "questions": tools.iter().filter(|t| t.contains("user_input")).collect::<Vec<_>>()})
    };
    json!({"model": body.get("model"), "tools": tools, "format": body.pointer("/text/format/type"), "input_as_before": same, "input": inputs})
}

// ---- replies a script is made of --------------------------------------------------------

pub fn created(id: &str) -> Step {
    Step::Event(json!({"type": "response.created", "response": {"id": id, "status": "in_progress"}}))
}

pub fn completed(id: &str) -> Step {
    completed_with_input(id, 1)
}

fn completed_with_input(id: &str, input: u64) -> Step {
    Step::Event(json!({"type": "response.completed", "response": {"id": id, "status": "completed", "usage": {"input_tokens": input, "output_tokens": 1, "total_tokens": input + 1}}}))
}

pub fn item_steps(i: usize, item: &Value) -> Vec<Step> {
    vec![
        Step::Event(json!({"type": "response.output_item.added", "output_index": i, "item": item})),
        Step::Event(json!({"type": "response.output_item.done", "output_index": i, "item": item})),
    ]
}

/// A whole response of these output items.
pub fn items(id: &str, items: Vec<Value>) -> Reply {
    items_with_input(id, items, 1)
}

pub fn items_with_input(id: &str, items: Vec<Value>, input: u64) -> Reply {
    let mut steps = vec![created(id)];
    for (i, it) in items.iter().enumerate() {
        steps.extend(item_steps(i, it));
    }
    steps.push(completed_with_input(id, input));
    Reply::Sse(steps)
}

/// The same, held at `gate` after `response.created`.
pub fn held(id: &str, gate: Arc<Gate>, its: Vec<Value>) -> Reply {
    let mut steps = vec![created(id), Step::Wait(gate)];
    for (i, it) in its.iter().enumerate() {
        steps.extend(item_steps(i, it));
    }
    steps.push(completed(id));
    Reply::Sse(steps)
}

pub fn message(id: &str, text: &str) -> Value {
    json!({"type": "message", "role": "assistant", "id": id, "status": "completed", "content": [{"type": "output_text", "text": text}]})
}

/// A call of a function tool, its arguments JSON-encoded as the model sends them.
pub fn function(call_id: &str, name: &str, args: Value) -> Value {
    json!({"type": "function_call", "id": format!("fc_{call_id}"), "call_id": call_id, "name": name, "arguments": args.to_string()})
}

/// A call of a free-form tool (`apply_patch`).
pub fn custom(call_id: &str, name: &str, input: &str) -> Value {
    json!({"type": "custom_tool_call", "id": format!("ctc_{call_id}"), "call_id": call_id, "name": name, "input": input})
}

/// A command run by the tool shell, escalated out of the sandbox so that `ask` asks for it.
pub fn escalated(call_id: &str, cmd: &str) -> Value {
    function(call_id, "exec_command", json!({"cmd": cmd, "login": false, "sandbox_permissions": "require_escalated", "justification": "Allow this test command?"}))
}

/// A command run in the sandbox, no approval asked.
pub fn command(call_id: &str, cmd: &str) -> Value {
    function(call_id, "exec_command", json!({"cmd": cmd, "login": false, "yield_time_ms": 10000}))
}

pub fn add_file(call_id: &str, name: &str) -> Value {
    custom(call_id, "apply_patch", &format!("*** Begin Patch\n*** Add File: {name}\n+measured\n*** End Patch"))
}

/// The automatic reviewer's denial.
pub fn deny(n: usize) -> Reply {
    items(&format!("resp_review_{n}"), vec![message("msg_review", &json!({"risk_level": "low", "user_authorization": "low", "outcome": "deny", "rationale": "Scripted refusal."}).to_string())])
}

/// The usual script: the first request of the model gets `first`; every later one a plain
/// message, so each turn ends. The reviewer's requests get `review` (a JSON verdict).
pub fn once(first: Vec<Value>) -> Script {
    let mut first = Some(first);
    Box::new(move |c: &Call| {
        if c.reviewer() {
            return deny(c.n);
        }
        match first.take() {
            Some(its) => items(&format!("resp_{}", c.n), its),
            None => items(&format!("resp_{}", c.n), vec![message(&format!("msg_{}", c.n), "done")]),
        }
    })
}

/// Replies a case pushes in order: each request of the model takes the next one; with none
/// left it gets a plain message. The reviewer's requests take from their own queue, else a
/// denial.
#[derive(Clone, Default)]
pub struct Queue {
    model: Arc<Mutex<std::collections::VecDeque<Reply>>>,
    review: Arc<Mutex<std::collections::VecDeque<Reply>>>,
}

impl Queue {
    pub fn new() -> Queue {
        Queue::default()
    }

    pub fn push(&self, r: Reply) {
        self.model.lock().unwrap().push_back(r);
    }

    /// One call, then (for the request that gives back its output) a message.
    pub fn call(&self, item: Value) {
        self.push(items("resp_call", vec![item]));
        self.push(items("resp_done", vec![message("msg_done", "done")]));
    }

    /// Empties what is left of the script (the acceptance rig, before each case).
    pub fn clear(&self) {
        self.model.lock().unwrap().clear();
        self.review.lock().unwrap().clear();
    }

    pub fn push_review(&self, r: Reply) {
        self.review.lock().unwrap().push_back(r);
    }

    pub fn script(&self) -> Script {
        let q = self.clone();
        Box::new(move |c: &Call| {
            if c.reviewer() {
                return q.review.lock().unwrap().pop_front().unwrap_or_else(|| deny(c.n));
            }
            q.model.lock().unwrap().pop_front().unwrap_or_else(|| items(&format!("resp_{}", c.n), vec![message(&format!("msg_{}", c.n), "done")]))
        })
    }
}
