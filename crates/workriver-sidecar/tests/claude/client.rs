//! The tests' stream-json client over the real binary's pipes: one JSON object a line on stdin
//! and stdout. The binary runs under the rule of [`super::home::rule`], in its own session (as
//! the product's host starts a harness), in the temporary project, with the environment of
//! [`Home::environment`]. Every line of both directions, and of its stderr, goes into the
//! case's frames as it went.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::home::{GUIDE, Home};
use super::stream::Stream;
use super::{Rec, STEP};

/// The flags of the product's line (plan, section 1 row 1), before the mode and the session.
pub const BASE: [&str; 10] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--include-partial-messages",
    "--replay-user-messages",
    "--permission-prompt-tool",
    "stdio",
];

/// The product's whole line for a new session `id`, but for its hook after a compaction (P10): the
/// mode `auto` and the guide.
pub fn product(id: &str) -> Vec<String> {
    line(&[
        "--permission-mode",
        "auto",
        "--append-system-prompt",
        GUIDE,
        "--session-id",
        id,
    ])
}

/// The product's whole line for a resume of `id`, but for that hook.
pub fn product_resume(id: &str) -> Vec<String> {
    line(&[
        "--permission-mode",
        "auto",
        "--append-system-prompt",
        GUIDE,
        "--resume",
        id,
    ])
}

/// A product line with the mode `default` for `auto`: for a case that must run a command the
/// classifier would judge (under the stand-in it does not run, and `auto` refuses the command
/// whatever the allow rules say). The command's environment and its end do not depend on the mode.
pub fn defaulted(line: Vec<String>) -> Vec<String> {
    line.into_iter()
        .map(|a| if a == "auto" { "default".into() } else { a })
        .collect()
}

/// [`BASE`] and `more`.
pub fn line(more: &[&str]) -> Vec<String> {
    BASE.iter()
        .chain(more.iter())
        .map(|s| s.to_string())
        .collect()
}

/// A fresh random UUID (version 4): a session's id, a prompt's `uuid`.
pub fn new_session() -> String {
    let mut b = [0u8; 16];
    for x in b.iter_mut() {
        *x = fastrand::u8(..);
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

/// How the binary ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exit {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    /// From the close of its input (or the signal) to its end.
    pub ms: u64,
    /// The test ended it (it had not ended within the limit).
    pub by_test: bool,
}

struct Shared {
    frames: Vec<Value>,
    at: Vec<Instant>,
    eof: bool,
    err: Vec<String>,
}

pub struct Claude {
    child: Child,
    stdin: Option<ChildStdin>,
    shared: Arc<(Mutex<Shared>, Condvar)>,
    rec: Rec,
    pub pid: u32,
    pub t0: Instant,
    /// `t0` on the wall clock, in ms since the epoch: to line frames up with another process's log.
    pub t0_wall: u128,
    readers: std::sync::mpsc::Receiver<Result<(), String>>,
    /// A SIGKILL the test sent; any other is the rule's: the binary tried to leave the machine.
    killed_by_test: bool,
    /// The case is about a run the rule is to kill (r8): its kill is a finding, not a fault.
    pub rule_may_kill: bool,
    exit: Option<Exit>,
    /// The leader was reaped: its pid, and its group's, may be another's; nothing is sent to it.
    reaped: bool,
    next: u64,
}

impl Claude {
    /// Starts `bin` under the rule with `args`, in `h`'s project, with `h`'s environment for
    /// the stand-in `s` and `changes` (a value set, or `None`: removed).
    pub fn start(
        bin: &Path,
        h: &Home,
        s: &Stream,
        rec: &Rec,
        args: &[String],
        changes: &[(&str, Option<&str>)],
    ) -> Claude {
        let env = changed(h.environment(&s.base_url()), changes);
        rec.note("start", json!({"args": args.iter().filter(|a| a.as_str() != GUIDE).collect::<Vec<_>>(), "changes": changes.iter().map(|(k, v)| json!([k, if v.is_some() { "set" } else { "removed" }])).collect::<Vec<_>>()}));
        Claude::run(bin, super::home::rule(), env, h, rec, args)
    }

    /// A live start: the wrapper `CLAUDE_LIVE` names as the program, where the machine holds the
    /// rule (`super::live::wrapper`), with `env` (no key, no base URL: the wrapper gives the key, the proxy the way out).
    ///
    /// The wrapper's form: `<wrapper> <command> [args...]`, the key set for that one child;
    /// `bin` is the command. The wrapper's path is a path of this machine: hidden in the record.
    pub fn start_live(
        wrapper: &Path,
        bin: &Path,
        env: Vec<(String, String)>,
        h: &Home,
        rec: &Rec,
        args: &[String],
    ) -> Claude {
        rec.hide(wrapper.to_str().unwrap(), "<wrapper>");
        if let Some(d) = wrapper.parent().and_then(Path::to_str) {
            rec.hide(d, "<wrapper-dir>");
        }
        rec.note("start live", json!({"args": args.iter().filter(|a| a.as_str() != GUIDE).collect::<Vec<_>>(), "env": env.iter().map(|(k, _)| k).collect::<Vec<_>>()}));
        let mut all = vec![bin.to_str().unwrap().to_string()];
        all.extend(args.iter().cloned());
        Claude::run(wrapper, super::home::rule(), env, h, rec, &all)
    }

    fn run(
        bin: &Path,
        rule: String,
        env: Vec<(String, String)>,
        h: &Home,
        rec: &Rec,
        args: &[String],
    ) -> Claude {
        let mut cmd = super::home::under(rule, bin);
        cmd.args(args).current_dir(&h.project).env_clear();
        cmd.envs(env.iter().map(|(k, v)| (k, v)));
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // SAFETY: setsid is async-signal-safe and touches nothing of the parent.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = cmd.spawn().expect("the binary starts under the rule");
        let pid = child.id();
        let shared = Arc::new((
            Mutex::new(Shared {
                frames: Vec::new(),
                at: Vec::new(),
                eof: false,
                err: Vec::new(),
            }),
            Condvar::new(),
        ));
        let out = child.stdout.take().unwrap();
        let err = child.stderr.take().unwrap();
        let (done, readers) = std::sync::mpsc::channel();
        let (sh, r, d) = (shared.clone(), rec.clone(), done.clone());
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
                let mut g = sh.0.lock().unwrap();
                g.frames.push(v);
                g.at.push(Instant::now());
                sh.1.notify_all();
            }
            sh.0.lock().unwrap().eof = true;
            sh.1.notify_all();
            let _ = d.send(fault);
        });
        let (sh, r) = (shared.clone(), rec.clone());
        std::thread::spawn(move || {
            let mut fault = Ok(());
            for line in BufReader::new(err).lines() {
                match line {
                    Ok(l) => {
                        r.line("err", &l);
                        sh.0.lock().unwrap().err.push(l);
                    }
                    Err(e) => {
                        fault = Err(format!("stderr: {e}"));
                        break;
                    }
                }
            }
            let _ = done.send(fault);
        });
        let stdin = child.stdin.take();
        Claude {
            child,
            stdin,
            shared,
            rec: rec.clone(),
            pid,
            t0: Instant::now(),
            t0_wall: super::live::now_ms(),
            readers,
            killed_by_test: false,
            rule_may_kill: false,
            exit: None,
            reaped: false,
            next: 0,
        }
    }

    pub fn write(&mut self, v: &Value) {
        let line = v.to_string();
        self.rec.line("out", &line);
        let Some(s) = self.stdin.as_mut() else {
            super::point::broken(format!("a write after the input was closed: {line}"))
        };
        if let Err(e) = s
            .write_all(line.as_bytes())
            .and_then(|_| s.write_all(b"\n"))
            .and_then(|_| s.flush())
        {
            super::point::broken(format!("the write of {line}: {e}"));
        }
    }

    /// A write that may meet a closed pipe (the binary already gone): whether it went.
    pub fn try_write(&mut self, v: &Value) -> bool {
        let line = v.to_string();
        self.rec.line("out", &line);
        let Some(s) = self.stdin.as_mut() else {
            return false;
        };
        s.write_all(line.as_bytes())
            .and_then(|_| s.write_all(b"\n"))
            .and_then(|_| s.flush())
            .is_ok()
    }

    fn request_id(&mut self, what: &str) -> String {
        self.next += 1;
        format!("{what}-{}", self.next)
    }

    /// A control request of ours; its id.
    pub fn control(&mut self, request: Value) -> String {
        let what = request
            .get("subtype")
            .and_then(Value::as_str)
            .unwrap_or("req")
            .to_string();
        let id = self.request_id(&what);
        self.write(&json!({"type": "control_request", "request_id": id, "request": request}));
        id
    }

    /// The handshake: `initialize`, and the inner response of its `control_response`; none if
    /// none came within [`STEP`] or the binary ended first.
    pub fn initialize(&mut self) -> Option<Value> {
        let id = self.control(json!({"subtype": "initialize"}));
        self.response_to(&id, STEP).map(|(_, r)| r)
    }

    /// The `control_response` to our request `id`: where, and its inner `response`.
    pub fn response_to(&self, id: &str, limit: Duration) -> Option<(usize, Value)> {
        let (i, f) = self.wait(0, limit, |f| {
            f.get("type").and_then(Value::as_str) == Some("control_response")
                && f.pointer("/response/request_id").and_then(Value::as_str) == Some(id)
        })?;
        Some((
            i,
            f.pointer("/response/response")
                .cloned()
                .unwrap_or(Value::Null),
        ))
    }

    /// A prompt with a fresh UUID; the UUID.
    pub fn prompt(&mut self, text: &str) -> String {
        let id = new_session();
        self.prompt_as(&id, text, json!({}));
        id
    }

    /// A `user` frame of `uuid` and `text`, with the fields of `extra` added.
    pub fn prompt_as(&mut self, uuid: &str, text: &str, extra: Value) {
        let mut f = json!({"type": "user", "uuid": uuid, "session_id": "", "parent_tool_use_id": null, "message": {"role": "user", "content": text}});
        if let (Some(m), Some(e)) = (f.as_object_mut(), extra.as_object()) {
            for (k, v) in e {
                m.insert(k.clone(), v.clone());
            }
        }
        self.write(&f);
    }

    pub fn interrupt(&mut self) -> String {
        self.control(json!({"subtype": "interrupt"}))
    }

    /// Our answer to the binary's control request `request_id`.
    pub fn respond(&mut self, request_id: &str, response: Value) {
        self.write(&json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": response}}));
    }

    pub fn mark(&self) -> usize {
        self.shared.0.lock().unwrap().frames.len()
    }

    pub fn frames(&self) -> Vec<Value> {
        self.shared.0.lock().unwrap().frames.clone()
    }

    /// Frame `i`'s time on the wall clock, in ms since the epoch.
    pub fn wall_ms(&self, i: usize) -> u128 {
        self.t0_wall + u128::from(self.ms_at(i))
    }

    /// Milliseconds from the start to frame `i`.
    pub fn ms_at(&self, i: usize) -> u64 {
        let g = self.shared.0.lock().unwrap();
        g.at[i].duration_since(self.t0).as_millis() as u64
    }

    pub fn stderr(&self) -> String {
        self.shared.0.lock().unwrap().err.join("\n")
    }

    /// The first frame from `from` on that `pred` holds of, waiting up to `limit`; none once the
    /// binary's output has ended without one.
    pub fn wait(
        &self,
        from: usize,
        limit: Duration,
        mut pred: impl FnMut(&Value) -> bool,
    ) -> Option<(usize, Value)> {
        let end = Instant::now() + limit;
        let mut g = self.shared.0.lock().unwrap();
        let mut at = from;
        loop {
            while at < g.frames.len() {
                if pred(&g.frames[at]) {
                    return Some((at, g.frames[at].clone()));
                }
                at += 1;
            }
            let now = Instant::now();
            if now >= end || g.eof {
                return None;
            }
            g = self.shared.1.wait_timeout(g, end - now).unwrap().0;
        }
    }

    /// The first frame of `ty` (and `subtype`, if given) from `from` on.
    pub fn wait_type(
        &self,
        from: usize,
        ty: &str,
        subtype: Option<&str>,
        limit: Duration,
    ) -> Option<(usize, Value)> {
        self.wait(from, limit, |f| is(f, ty, subtype))
    }

    /// Waits for the next `result` from `from` on, answering each `can_use_tool` request of the
    /// binary with `answer` (none: left open). Where the result is.
    pub fn result(
        &mut self,
        from: usize,
        limit: Duration,
        answer: &mut dyn FnMut(&Value) -> Option<Value>,
    ) -> Option<usize> {
        let end = Instant::now() + limit;
        let mut at = from;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let (i, f) = self.wait(at, left, |f| {
                is(f, "result", None) || is(f, "control_request", None)
            })?;
            if is(&f, "result", None) {
                return Some(i);
            }
            if let Some(r) = answer(&f) {
                let id = f
                    .get("request_id")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| super::point::broken("a control request with no request_id"))
                    .to_string();
                self.respond(&id, r);
            }
            at = i + 1;
        }
    }

    /// A prompt and its turn's `result`, every request allowed as it came. The prompt's UUID and
    /// where its result is; a turn with no result within [`STEP`] breaks the run.
    pub fn turn(&mut self, text: &str) -> (String, usize) {
        let from = self.mark();
        let id = self.prompt(text);
        let r = self.result(from, STEP, &mut allow).unwrap_or_else(|| {
            super::point::broken(format!("no result of the turn {text:?} within {STEP:?}"))
        });
        (id, r)
    }

    pub fn note(&self, what: &str, v: Value) {
        self.rec.note(what, v);
    }

    /// Sends `sig` to the binary alone.
    pub fn signal(&mut self, sig: i32) {
        if sig == libc::SIGKILL {
            self.killed_by_test = true;
        }
        self.rec.note("signal", json!(sig));
        // SAFETY: a signal to this test's own child, not yet reaped.
        unsafe { libc::kill(self.pid as i32, sig) };
    }

    /// Closes the input and waits up to `limit` for the binary to end; then ends what is left.
    pub fn close(&mut self, limit: Duration) -> Exit {
        drop(self.stdin.take());
        self.wait_exit(limit)
    }

    /// Waits up to `limit` for the binary to end (from now), then ends it and its group.
    pub fn wait_exit(&mut self, limit: Duration) -> Exit {
        if let Some(e) = self.exit {
            return e;
        }
        let t = Instant::now();
        let gone = exited(self.pid, limit);
        let ms = t.elapsed().as_millis() as u64;
        if !gone {
            self.killed_by_test = true;
        }
        let status = self.end();
        let e = Exit {
            code: status.and_then(|s| s.code()),
            signal: status.and_then(|s| s.signal()),
            ms,
            by_test: !gone,
        };
        self.rec.note(
            "exit",
            json!({"code": e.code, "signal": e.signal, "ms": e.ms, "by_test": e.by_test}),
        );
        if e.signal == Some(libc::SIGKILL) && !self.killed_by_test && !self.rule_may_kill {
            super::point::broken(
                "the binary was killed by the rule: it tried to reach outside this machine",
            );
        }
        self.exit = Some(e);
        e
    }

    /// The host's close (sidecar.md 6.1; `host/ending.rs`): the input closed, TERM to the
    /// binary 1 s later if it still runs, KILL 2 s after that; `seen` is called once the binary
    /// has ended (not yet reaped), before anything else of it is ended. Its exit, the signals
    /// sent, and what `seen` gave.
    pub fn close_as_host<T>(&mut self, seen: impl FnOnce() -> T) -> (Exit, Vec<&'static str>, T) {
        let t = Instant::now();
        drop(self.stdin.take());
        let mut sent = Vec::new();
        if !exited(self.pid, Duration::from_secs(1)) {
            self.signal(libc::SIGTERM);
            sent.push("TERM");
            if !exited(self.pid, Duration::from_secs(2)) {
                self.signal(libc::SIGKILL);
                sent.push("KILL");
                exited(self.pid, Duration::from_secs(2));
            }
        }
        let ms = t.elapsed().as_millis() as u64;
        let what = seen();
        let mut e = self.wait_exit(Duration::from_secs(1));
        e.ms = ms;
        self.exit = Some(e);
        (e, sent, what)
    }

    /// Kills the binary and its group, as a crash.
    pub fn kill(&mut self) -> Exit {
        self.signal(libc::SIGKILL);
        self.wait_exit(Duration::from_secs(5))
    }

    /// The end of what this client started: the group killed whether or not its leader exited,
    /// the leader reaped, the readers waited for at most 5 s.
    fn end(&mut self) -> Option<std::process::ExitStatus> {
        drop(self.stdin.take());
        // SAFETY: a signal to the group this test's own child leads; the child is not reaped.
        unsafe { libc::kill(-(self.pid as i32), libc::SIGKILL) };
        let status = self.child.wait().ok();
        self.reaped = true;
        let end = Instant::now() + Duration::from_secs(5);
        for _ in 0..2 {
            let left = end.saturating_duration_since(Instant::now());
            match self.readers.recv_timeout(left) {
                Ok(Ok(())) => {}
                Ok(Err(e)) => super::point::broken(format!("a pipe: {e}")),
                Err(_) => super::point::broken("a pipe was still open 5 s after the end"),
            }
        }
        status
    }
}

impl Drop for Claude {
    fn drop(&mut self) {
        // A case that failed after `end` reaped the leader (a pipe's fault, the rule's kill)
        // has no exit recorded: its group is no longer ours to signal.
        if !self.reaped {
            drop(self.stdin.take());
            // SAFETY: as in `end`: the leader is not reaped.
            unsafe { libc::kill(-(self.pid as i32), libc::SIGKILL) };
            let _ = self.child.wait();
        }
    }
}

/// Whether the child `pid` exited within `limit`, without reaping it.
fn exited(pid: u32, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    loop {
        // SAFETY: a wait that leaves the child as it is (WNOWAIT) and does not block.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        let r = unsafe {
            libc::waitid(
                libc::P_PID,
                pid,
                &mut info,
                libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
            )
        };
        if r == 0 && unsafe { info.si_pid() } != 0 {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `env` with `changes`: a name set to a value, or removed.
pub fn changed(
    mut env: Vec<(String, String)>,
    changes: &[(&str, Option<&str>)],
) -> Vec<(String, String)> {
    for (k, v) in changes {
        env.retain(|(n, _)| n != k);
        if let Some(v) = v {
            env.push((k.to_string(), v.to_string()));
        }
    }
    env
}

/// Whether `f` is of `ty` (and of `subtype`, if given).
pub fn is(f: &Value, ty: &str, subtype: Option<&str>) -> bool {
    f.get("type").and_then(Value::as_str) == Some(ty)
        && subtype.is_none_or(|s| f.get("subtype").and_then(Value::as_str) == Some(s))
}

/// Allows every `can_use_tool` request with its input as it came; anything else is left.
pub fn allow(f: &Value) -> Option<Value> {
    let r = f.get("request")?;
    (r.get("subtype").and_then(Value::as_str) == Some("can_use_tool")).then(|| json!({"behavior": "allow", "updatedInput": r.get("input").cloned().unwrap_or(json!({}))}))
}

/// Leaves every request open.
pub fn leave(_: &Value) -> Option<Value> {
    None
}
