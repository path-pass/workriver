//! Set a disposable password over the data socket and sign in like the page.
//! Neither exchange goes into the log of subsequent page calls.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

#[derive(Clone)]
pub struct Api {
    origin: String,
    token: String,
    agent: ureq::Agent,
    /// Every call and its answer, in order, for the evidence.
    pub log: Arc<Mutex<crate::evidence::Log>>,
}

impl Api {
    pub fn setup(data: &Path, password: &str) {
        use std::io::{Read, Write};
        use std::os::unix::net::UnixStream;
        let body = json!({"name":"driver","password":password}).to_string();
        let mut socket = UnixStream::connect(data.join("api.sock")).unwrap();
        write!(socket, "POST /api/v1/account/password HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        let mut answer = String::new();
        socket.read_to_string(&mut answer).unwrap();
        if !answer.starts_with("HTTP/1.1 200 ") { crate::broken("account setup failed"); }
    }

    pub fn sign_in(port: u16, password: &str) -> Api {
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(30))).build().into();
        let origin = format!("http://127.0.0.1:{port}");
        let mut r = agent.post(format!("{origin}/api/sign-in")).send_json(json!({"name":"driver","password":password})).unwrap_or_else(|e| crate::broken(format!("sign-in: {e}")));
        let v: Value = r.body_mut().read_json().unwrap_or_else(|e| crate::broken(format!("sign-in's answer: {e}")));
        let Some(token) = v.get("token").and_then(Value::as_str) else { crate::broken(format!("sign-in answered {}", r.status())) };
        Api { origin, token: token.to_owned(), agent, log: Arc::default() }
    }

    /// The session's bearer: scrubbed from the evidence by value.
    pub fn secret(&self) -> &str {
        &self.token
    }

    fn keep(&self, method: &str, path: &str, sent: Option<&Value>, status: u16, got: &Value) {
        self.log.lock().unwrap().keep(json!({"method": method, "path": path, "sent": sent, "status": status, "got": got}));
    }

    /// `GET path`: the answer's status and body (JSON, or the text as a string).
    pub fn get(&self, path: &str) -> (u16, Value) {
        self.try_get(path).unwrap_or_else(|e| crate::broken(e))
    }

    pub fn try_get(&self, path: &str) -> Result<(u16, Value), String> {
        self.get_within(path, None)
    }

    fn get_within(&self, path: &str, limit: Option<Duration>) -> Result<(u16, Value), String> {
        let mut request = self.agent.get(format!("{}{path}", self.origin)).header("authorization", format!("Bearer {}", self.token));
        if limit.is_some() { request = request.config().timeout_global(limit).build(); }
        let (status, v) = answer(request.call(), path)?;
        self.keep("GET", path, None, status, &v);
        Ok((status, v))
    }

    /// `GET path`, which must answer 200.
    pub fn read(&self, path: &str) -> Value {
        let (status, v) = self.get(path);
        if status != 200 { crate::broken(format!("GET {path}: {status} {v}")); }
        v
    }

    pub fn try_read(&self, path: &str) -> Result<Value, String> {
        let (status, v) = self.try_get(path)?;
        checked(path, status, v)
    }

    pub fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        self.try_post(path, body).unwrap_or_else(|e| crate::broken(e))
    }

    pub fn try_post(&self, path: &str, body: &Value) -> Result<(u16, Value), String> {
        let r = self.agent.post(format!("{}{path}", self.origin)).header("authorization", format!("Bearer {}", self.token)).send_json(body);
        let (status, v) = answer(r, path)?;
        self.keep("POST", path, Some(body), status, &v);
        Ok((status, v))
    }
}

fn answer(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>, path: &str) -> Result<(u16, Value), String> {
    let mut r = r.map_err(|e| format!("{path}: {e}"))?;
    let status = r.status().as_u16();
    let text = r.body_mut().read_to_string().map_err(|e| format!("{path}: reading the answer: {e}"))?;
    Ok((status, serde_json::from_str(&text).unwrap_or(Value::String(text))))
}

impl Api {
    /// Every page is needed for a judgement. A partial read must never
    /// look like an empty conversation, or like a turn with no tool calls.
    pub fn pages(&self, path: &str, field: &str) -> Result<Vec<Value>, String> {
        self.pages_by(path, |page| match page.get_mut(field).map(Value::take) { Some(Value::Array(rows)) => Some(rows), _ => None })
    }

    /// The same, `rows` taking each page's own: what a page carries beside its rows is that page's.
    pub fn pages_by(&self, path: &str, rows: impl Fn(&mut Value) -> Option<Vec<Value>>) -> Result<Vec<Value>, String> {
        let mut next = path.to_owned();
        let mut pages = Vec::new();
        loop {
            let mut page = self.try_read(&next)?;
            if !page["stopped"].is_null() || page["file_changed"] == true {
                return Err("INVALID incomplete output".into());
            }
            let Some(records) = rows(&mut page) else { return Err("INVALID missing page".into()) };
            pages.push(records);
            match &page["older"] {
                Value::Null => break,
                Value::String(cursor) => next = format!("{path}&before={cursor}"),
                _ => return Err("INVALID page cursor".into()),
            }
        }
        Ok(pages.into_iter().rev().flatten().collect())
    }

    pub fn output(&self, agent: &str) -> Result<Vec<Value>, String> {
        let path = format!("/api/agents/{agent}/output");
        // This round runs both services on one machine. As in the other
        // acceptance cases, read the sidecar's journal, including review
        // frames. The page's replicated copy can trail the live state.
        let mut rows = self.pages(&format!("{path}?limit=200&raw=1"), "items")?;
        for row in &mut rows {
            if !row["large"].is_null() {
                let seq = row["seq"].as_u64().ok_or("INVALID missing row sequence")?;
                *row = self.try_read(&format!("{path}?row={seq}"))?.get_mut("item").ok_or("INVALID missing output item")?.take();
            }
            if (!row["body"].is_object() && row["kind"] != "frame") || !row["kind"].is_string() || !row["seq"].is_u64() {
                return Err("INVALID unreadable output row".into());
            }
        }
        Ok(rows)
    }
}

impl Api {
    /// Subscribe before the first read. Notices only wake the reader;
    /// it always checks the requested fact in the current records.
    pub fn wait<T>(&self, seconds: u64, what: &str, inspect: impl FnMut() -> Result<Option<T>, String>) -> Result<T, String> {
        self.observe(Some(Duration::from_secs(seconds)), what, inspect)
    }

    pub fn observe<T>(&self, limit: Option<Duration>, what: &str, inspect: impl FnMut() -> Result<Option<T>, String>) -> Result<T, String> {
        events(self.subscribe(limit, what)?, what, inspect)
    }

    fn subscribe(&self, limit: Option<Duration>, what: &str) -> Result<impl std::io::BufRead, String> {
        use std::io::BufReader;
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(limit).build().into();
        let stream = agent.get(format!("{}/api/changes", self.origin))
            .header("authorization", format!("Bearer {}", self.token)).call()
            .map_err(|e| format!("INVALID subscribing for {what}: {e}"))?;
        Ok(BufReader::new(stream.into_body().into_reader()))
    }

    pub fn after_connection<T>(&self, machine: &str, add: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let start = std::time::Instant::now();
        let stream = self.subscribe(Some(CONNECT_WITHIN), "machine connection");
        when_connected(machine, stream, || start.elapsed(), |left| {
            let path = "/api/machines";
            let (status, rows) = self.get_within(path, Some(left))?;
            checked(path, status, rows)
        }, add)
    }
}

// workriver depends on this crate. Use its link test's allowance here:
// link/mod.rs RETRY_FIRST + link/wire.rs SILENCE + one second for the page.
pub const CONNECT_WITHIN: Duration = Duration::from_secs(32);

pub fn when_connected<T>(
    machine: &str,
    stream: Result<impl std::io::BufRead, String>,
    elapsed: impl Fn() -> Duration,
    mut read: impl FnMut(Duration) -> Result<Value, String>,
    add: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let stopped = "the machine did not show as connected";
    let result = stream.and_then(|stream| events(stream, "machine connection", || {
        let left = CONNECT_WITHIN.saturating_sub(elapsed());
        if left.is_zero() { return Err(stopped.into()); }
        let page = read(left)?;
        let connected = page["items"].as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == machine))
            .and_then(|row| row["connected"].as_bool())
            .ok_or("missing machine connection state")?;
        Ok(connected.then_some(()))
    }));
    // The stream can have buffered notices. Even a successful read can arrive too late.
    if elapsed() >= CONNECT_WITHIN { return Err(stopped.into()); }
    result?;
    add()
}

pub fn events<T>(mut reader: impl std::io::BufRead, what: &str,
                 mut inspect: impl FnMut() -> Result<Option<T>, String>) -> Result<T, String> {
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Err(e) => return Err(format!("INVALID waiting for {what}: {e}")),
            Ok(0) => return Err(format!("INVALID subscription ended before {what}")),
            Ok(_) => {}
        }
        if line.starts_with("data:") && let Some(result) = inspect()? {
            return Ok(result);
        }
    }
}

pub fn checked(path: &str, status: u16, v: Value) -> Result<Value, String> {
    if status != 200 {
        return Err(format!("GET {path}: {status} {v}"));
    }
    if !v.is_object() {
        return Err(format!("GET {path}: expected a JSON object"));
    }
    Ok(v)
}

pub fn with_threads(mut messages: Vec<Value>, mut thread: impl FnMut(&str) -> Result<Vec<Value>,String>) -> Result<Vec<Value>,String> {
    for i in 0..messages.len() {
        let root = &messages[i];
        if root["replies"].as_u64().is_some_and(|n| n > 0) {
            let id = root["id"].as_str().ok_or("INVALID missing thread id")?;
            // The thread includes the same root already listed in its channel.
            let mut replies = thread(id)?;
            replies.retain(|m| m["id"] != id);
            messages.extend(replies);
        }
    }
    Ok(messages)
}
