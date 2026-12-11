//! The page's API as the user, over HTTP on 127.0.0.1: the same routes the page calls (page.md
//! 14), signed in as the page is (a one-time code from `workriver-next open --print`, posted to
//! `/api/sign-in`). Every exchange is kept for the evidence (bounded: `evidence::keep`), its
//! bearer never.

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
    pub log: Arc<Mutex<Vec<Value>>>,
}

impl Api {
    /// Signs in to the daemon serving `data` on `port`, as the user: `open --print` gives the
    /// address with its code, the code is posted.
    pub fn sign_in(next: &Path, data: &Path, port: u16, env: &[(String, String)]) -> Api {
        let out = std::process::Command::new(next).args(["open", "--data"]).arg(data).arg("--print").env_clear().envs(env.iter().map(|(k, v)| (k, v))).output().unwrap_or_else(|e| crate::broken(format!("open: {e}")));
        if !out.status.success() {
            crate::broken(format!("open --print: {}", String::from_utf8_lossy(&out.stderr)));
        }
        let address = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let Some((_, code)) = address.split_once("#code=") else { crate::broken("open --print gave no code") };
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(30))).build().into();
        let origin = format!("http://127.0.0.1:{port}");
        let mut r = agent.post(format!("{origin}/api/sign-in")).send_json(json!({"code": code})).unwrap_or_else(|e| crate::broken(format!("sign-in: {e}")));
        let v: Value = r.body_mut().read_json().unwrap_or_else(|e| crate::broken(format!("sign-in's answer: {e}")));
        let Some(token) = v.get("token").and_then(Value::as_str) else { crate::broken(format!("sign-in answered {}", r.status())) };
        Api { origin, token: token.to_owned(), agent, log: Arc::default() }
    }

    /// The session's bearer: scrubbed from the evidence by value.
    pub fn secret(&self) -> &str {
        &self.token
    }

    fn keep(&self, method: &str, path: &str, sent: Option<&Value>, status: u16, got: &Value) {
        crate::evidence::keep(&mut self.log.lock().unwrap(), json!({"method": method, "path": path, "sent": sent, "status": status, "got": got}));
    }

    /// `GET path`: the answer's status and body (JSON, or the text as a string).
    pub fn get(&self, path: &str) -> (u16, Value) {
        let r = self.agent.get(format!("{}{path}", self.origin)).header("authorization", format!("Bearer {}", self.token)).call();
        let (status, v) = answer(r, path);
        self.keep("GET", path, None, status, &v);
        (status, v)
    }

    /// `GET path`, which must answer 200.
    pub fn read(&self, path: &str) -> Value {
        let (status, v) = self.get(path);
        if status != 200 {
            crate::broken(format!("GET {path}: {status} {v}"));
        }
        v
    }

    pub fn post(&self, path: &str, body: &Value) -> (u16, Value) {
        let r = self.agent.post(format!("{}{path}", self.origin)).header("authorization", format!("Bearer {}", self.token)).send_json(body);
        let (status, v) = answer(r, path);
        self.keep("POST", path, Some(body), status, &v);
        (status, v)
    }
}

fn answer(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>, path: &str) -> (u16, Value) {
    let mut r = r.unwrap_or_else(|e| crate::broken(format!("{path}: {e}")));
    let status = r.status().as_u16();
    let text = r.body_mut().read_to_string().unwrap_or_default();
    (status, serde_json::from_str(&text).unwrap_or(Value::String(text)))
}
