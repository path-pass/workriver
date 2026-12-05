//! A JSON-RPC client of the tests over the real binary's pipes: `codex app-server --listen
//! stdio://`, newline-delimited JSON. Every line of both directions, and of its stderr, goes
//! into the case's frames as it went.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::home::Home;
use super::{Rec, STEP};

pub struct Codex {
    child: Child,
    stdin: Option<ChildStdin>,
    frames: Arc<(Mutex<Vec<Value>>, Condvar)>,
    next: u64,
    rec: Rec,
    pub pid: u32,
    readers: Vec<std::thread::JoinHandle<()>>,
}

/// The environment the app-server is started with: the temporary directories, a plain
/// `PATH`, and every proxy variable pointed at a closed port of this machine, so that
/// whatever the binary might ask of the network fails at once; the scripted stream on
/// 127.0.0.1 is exempt.
pub fn environment(h: &Home) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = vec![
        ("HOME".into(), h.home.to_str().unwrap().into()),
        ("CODEX_HOME".into(), h.codex.to_str().unwrap().into()),
        ("TMPDIR".into(), format!("{}/", h.tmp.to_str().unwrap())),
        ("PATH".into(), "/usr/bin:/bin:/usr/sbin:/sbin".into()),
        ("SHELL".into(), "/bin/zsh".into()),
        ("LANG".into(), "en_US.UTF-8".into()),
        // A dump names no place: the model's context gives the time zone.
        ("TZ".into(), "UTC".into()),
    ];
    for p in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"] {
        env.push((p.into(), "http://127.0.0.1:9".into()));
    }
    for p in ["NO_PROXY", "no_proxy"] {
        env.push((p.into(), "127.0.0.1,localhost".into()));
    }
    env
}

impl Codex {
    /// Starts the binary in `h`'s working directory, leading a session of its own as the
    /// product's host starts it, with [`environment`] and `extra`.
    pub fn start(bin: &std::path::Path, h: &Home, rec: &Rec, extra: &[(&str, &str)]) -> Codex {
        let mut cmd = Command::new(bin);
        cmd.args(["app-server", "--listen", "stdio://"]).current_dir(&h.work).env_clear();
        for (k, v) in environment(h) {
            cmd.env(k, v);
        }
        for (k, v) in extra {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        // SAFETY: setsid is async-signal-safe and touches nothing of the parent.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = cmd.spawn().expect("codex app-server starts");
        let pid = child.id();
        rec.note("app-server", json!({"pid": pid}));
        let frames: Arc<(Mutex<Vec<Value>>, Condvar)> = Arc::new((Mutex::new(Vec::new()), Condvar::new()));
        let out = child.stdout.take().unwrap();
        let err = child.stderr.take().unwrap();
        let (f, r) = (frames.clone(), rec.clone());
        let a = std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                r.line("in", &line);
                let v: Value = serde_json::from_str(&line).unwrap_or(Value::String(line));
                f.0.lock().unwrap().push(v);
                f.1.notify_all();
            }
        });
        let r = rec.clone();
        let b = std::thread::spawn(move || {
            for line in BufReader::new(err).lines() {
                let Ok(line) = line else { break };
                r.line("err", &line);
            }
        });
        let stdin = child.stdin.take();
        Codex { child, stdin, frames, next: 0, rec: rec.clone(), pid, readers: vec![a, b] }
    }

    /// `initialize` and `initialized`. The reply.
    pub fn handshake(&mut self, experimental: bool) -> Value {
        let r = self.call("initialize", json!({"clientInfo": {"name": "workriver_tests", "version": "1"}, "capabilities": {"experimentalApi": experimental}}));
        let r = r.expect("initialize answers");
        self.notify("initialized", None);
        r
    }

    pub fn write(&mut self, v: &Value) {
        let line = v.to_string();
        self.rec.line("out", &line);
        if let Some(s) = self.stdin.as_mut() {
            let _ = s.write_all(line.as_bytes());
            let _ = s.write_all(b"\n");
            let _ = s.flush();
        }
    }

    pub fn notify(&mut self, method: &str, params: Option<Value>) {
        let mut v = json!({"method": method});
        if let Some(p) = params {
            v["params"] = p;
        }
        self.write(&v);
    }

    /// Writes a call and returns its id, without waiting.
    pub fn send(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        let id = self.next;
        self.write(&json!({"id": id, "method": method, "params": params}));
        id
    }

    /// The reply to the call `id`: `Ok(result)` or `Err(error)`; none within `limit`.
    pub fn reply_to(&self, id: u64, limit: Duration) -> Option<Result<Value, Value>> {
        let (_, f) = self.wait(0, limit, |f| f.get("method").is_none() && f.get("id") == Some(&json!(id)))?;
        Some(match f.get("error") {
            Some(e) => Err(e.clone()),
            None => Ok(f.get("result").cloned().unwrap_or(Value::Null)),
        })
    }

    /// A call and its reply. A call the binary never answers breaks the run.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, Value> {
        let id = self.send(method, params);
        self.reply_to(id, STEP).unwrap_or_else(|| panic!("no reply to {method} within {STEP:?}"))
    }

    /// The result for a request of the binary's, addressed by its id.
    pub fn answer(&mut self, id: &Value, result: Value) {
        self.write(&json!({"id": id, "result": result}));
    }

    pub fn answer_error(&mut self, id: &Value, code: i64, message: &str) {
        self.write(&json!({"id": id, "error": {"code": code, "message": message}}));
    }

    /// How many frames were read so far: a place to look from.
    pub fn mark(&self) -> usize {
        self.frames.0.lock().unwrap().len()
    }

    pub fn frames(&self) -> Vec<Value> {
        self.frames.0.lock().unwrap().clone()
    }

    /// The first frame from `from` on that `pred` holds of, waiting up to `limit`.
    pub fn wait(&self, from: usize, limit: Duration, mut pred: impl FnMut(&Value) -> bool) -> Option<(usize, Value)> {
        let end = Instant::now() + limit;
        let mut g = self.frames.0.lock().unwrap();
        let mut at = from;
        loop {
            while at < g.len() {
                if pred(&g[at]) {
                    return Some((at, g[at].clone()));
                }
                at += 1;
            }
            let now = Instant::now();
            if now >= end {
                return None;
            }
            g = self.frames.1.wait_timeout(g, end - now).unwrap().0;
        }
    }

    /// The first notification or request of `method` from `from` on.
    pub fn method(&self, from: usize, method: &str, limit: Duration) -> Option<(usize, Value)> {
        self.wait(from, limit, |f| f.get("method").and_then(Value::as_str) == Some(method))
    }

    /// The first request of the binary's (a frame with an id and a method) from `from` on.
    pub fn request(&self, from: usize, limit: Duration) -> Option<(usize, Value)> {
        self.wait(from, limit, |f| f.get("method").is_some() && f.get("id").is_some())
    }

    /// `turn/completed` of `turn` (any turn when none is named) from `from` on.
    pub fn turn_end(&self, from: usize, turn: Option<&str>, limit: Duration) -> Option<(usize, Value)> {
        self.wait(from, limit, |f| {
            f.get("method").and_then(Value::as_str) == Some("turn/completed") && turn.is_none_or(|t| f.pointer("/params/turn/id").and_then(Value::as_str) == Some(t))
        })
    }

    pub fn note(&self, what: &str, v: Value) {
        self.rec.note(what, v);
    }

    /// Closes the input and waits up to 5 s for the exit, then ends the process group the
    /// binary leads (it is this test's: it was started here, in a session of its own).
    pub fn close(mut self) -> Option<std::process::ExitStatus> {
        drop(self.stdin.take());
        let end = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Ok(Some(s)) = self.child.try_wait() {
                break Some(s);
            }
            if Instant::now() >= end {
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let status = match status {
            Some(s) => Some(s),
            None => {
                // SAFETY: a signal to the group this test's own child leads.
                unsafe { libc::kill(-(self.pid as i32), libc::SIGKILL) };
                self.child.wait().ok()
            }
        };
        self.rec.note("app-server exit", json!(status.map(|s| format!("{s:?}"))));
        for r in self.readers.drain(..) {
            let _ = r.join();
        }
        status
    }

    /// Kills the binary at once (and its group), as a crash.
    pub fn kill(mut self) {
        // SAFETY: as in `close`.
        unsafe { libc::kill(-(self.pid as i32), libc::SIGKILL) };
        let _ = self.child.wait();
        drop(self.stdin.take());
        for r in self.readers.drain(..) {
            let _ = r.join();
        }
    }
}

impl Drop for Codex {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            // SAFETY: as in `close`; a case that panicked leaves nothing running.
            unsafe { libc::kill(-(self.pid as i32), libc::SIGKILL) };
            let _ = self.child.wait();
        }
    }
}

/// The parameters of `thread/start` in the mode `ask` (5.1): the working directory, the
/// sandbox, the approval policy and the reviewer. `extra` is merged in.
pub fn thread_params(h: &Home, reviewer: &str, extra: Value) -> Value {
    let mut p = json!({"cwd": h.work_str(), "sandbox": "workspace-write", "approvalPolicy": "on-request", "approvalsReviewer": reviewer});
    if let (Some(m), Some(e)) = (p.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            m.insert(k.clone(), v.clone());
        }
    }
    p
}

/// A `turn/start` with one text input and an action id.
pub fn turn_params(thread: &str, text: &str, action: &str) -> Value {
    json!({"threadId": thread, "input": [{"type": "text", "text": text}], "clientUserMessageId": action})
}
