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
    /// Each reader thread says here that its pipe has ended: whole (end of file, every line
    /// read and, on stdout, JSON), or with the fault that ended or spoiled it.
    readers: std::sync::mpsc::Receiver<Result<(), String>>,
    ended: bool,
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
        let (done, readers) = std::sync::mpsc::channel();
        let (f, r, d) = (frames.clone(), rec.clone(), done.clone());
        // A read error (a line not UTF-8 included) is not an end of file, and a line of stdout
        // that is not JSON is not a frame: either is the reader's fault, which `close` turns
        // into the case's failure. The line is kept as it came, as a string.
        std::thread::spawn(move || {
            let mut fault = Ok(());
            for line in BufReader::new(out).lines() {
                let line = match line {
                    Ok(l) => l,
                    Err(e) => {
                        fault = Err(format!("stdout: {e}"));
                        break;
                    }
                };
                r.line("in", &line);
                let v: Value = serde_json::from_str(&line).unwrap_or_else(|e| {
                    if fault.is_ok() {
                        fault = Err(format!("stdout: a line that is not JSON: {e}"));
                    }
                    Value::String(line)
                });
                f.0.lock().unwrap().push(v);
                f.1.notify_all();
            }
            // The receiver is gone only once the client is: nobody is left to tell.
            let _ = d.send(fault);
        });
        let r = rec.clone();
        std::thread::spawn(move || {
            let mut fault = Ok(());
            for line in BufReader::new(err).lines() {
                match line {
                    Ok(l) => r.line("err", &l),
                    Err(e) => {
                        fault = Err(format!("stderr: {e}"));
                        break;
                    }
                }
            }
            let _ = done.send(fault);
        });
        let stdin = child.stdin.take();
        Codex { child, stdin, frames, next: 0, rec: rec.clone(), pid, readers, ended: false }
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
        // A line the binary did not get is not a message sent: the case fails.
        let Some(s) = self.stdin.as_mut() else { super::point::broken(format!("a write after the input was closed: {line}")) };
        if let Err(e) = s.write_all(line.as_bytes()).and_then(|_| s.write_all(b"\n")).and_then(|_| s.flush()) {
            super::point::broken(format!("the write of {line}: {e}"));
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
            None => Ok(f.get("result").cloned().unwrap_or_else(|| super::point::broken(format!("a reply to {id} with neither result nor error")))),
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

    /// Closes the input, waits up to 5 s for the binary to exit, then ends what it leaves
    /// ([`Codex::end`]). Every frame it sent, read after its pipes are drained: the one place a
    /// scan of what the binary said is made.
    /// A pipe still open after the bound is a run that could not collect: the case fails.
    pub fn close(mut self) -> Vec<Value> {
        drop(self.stdin.take());
        let gone = exited(self.pid, Duration::from_secs(5));
        let drained = self.end();
        self.rec.note("app-server exit", json!(if gone { "exited" } else { "ended by the test" }));
        if let Err(e) = drained {
            super::point::broken(format!("not every frame was read: {e}"));
        }
        self.frames()
    }

    /// Kills the binary at once (and its group), as a crash. What a killed binary's pipes
    /// still held is not read: a caller of `kill` judges no frame of it after this point.
    pub fn kill(mut self) {
        let _ = self.end();
    }

    /// The bounded end of what this client started, in close and in Drop alike: the group the
    /// binary leads is killed whether or not its leader has exited (while the leader is not yet
    /// reaped its id, the group's, cannot be another's), the leader reaped, and the reader
    /// threads waited for at most 5 s: a pipe a stray child still holds does not hang the run.
    /// Whether both pipes ended within the bound, each whole (Ok when already ended).
    fn end(&mut self) -> Result<(), String> {
        if self.ended {
            return Ok(());
        }
        self.ended = true;
        drop(self.stdin.take());
        // SAFETY: a signal to the group this test's own child leads; the child is not reaped.
        unsafe { libc::kill(-(self.pid as i32), libc::SIGKILL) };
        // Reaps the leader; its exit status is not a frame and no judge reads it.
        let _ = self.child.wait();
        let end = Instant::now() + Duration::from_secs(5);
        let mut faults = Vec::new();
        for _ in 0..2 {
            let left = end.saturating_duration_since(Instant::now());
            match self.readers.recv_timeout(left) {
                Ok(Ok(())) => {}
                Ok(Err(e)) => faults.push(e),
                Err(_) => faults.push("a pipe was still open 5 s after the end".into()),
            }
        }
        if faults.is_empty() {
            Ok(())
        } else {
            self.rec.note("reader", json!(faults));
            Err(faults.join("; "))
        }
    }
}

/// Whether the child `pid` exited within `limit`, without reaping it.
fn exited(pid: u32, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    loop {
        // SAFETY: a wait that leaves the child as it is (WNOWAIT) and does not block.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::waitid(libc::P_PID, pid, &mut info, libc::WEXITED | libc::WNOHANG | libc::WNOWAIT) };
        if r == 0 && unsafe { info.si_pid() } != 0 {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

impl Drop for Codex {
    fn drop(&mut self) {
        // A case that panicked leaves nothing running; it has its failure already.
        let _ = self.end();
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
