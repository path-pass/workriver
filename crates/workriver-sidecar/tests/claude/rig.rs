//! The rig for Real cases of the product (sidecar.md 5B): the Claude adapter from the adapters'
//! table and the real core over a real file, made in the host's order (`Rig::hosted`), on the
//! real binary's pipes, against the scripted stream, in a case's temporary directories and under
//! the rule of [`super::home::rule`], as `tests/codex/rig.rs` is for Codex. The test is the loop:
//! it gives the core each line the binary wrote and performs what the core returns (a write to
//! the binary's input, the harness's start and end, the core's flush and head timers at once).
//!
//! What a judge reads is [`Got`]: every line the binary wrote, as it came, and what the product
//! made of them (rows, frames to the daemon, writes to the binary).

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::Value;
use workriver_sidecar::adapter::{Command, Environment};
use workriver_sidecar::core::{Effect, Input, Timer};
use workriver_sidecar::file::Row;
use workriver_sidecar::launch::{Guide, Launch};
use workriver_sidecar::protocol::{CloseOutcome, FromDaemon, Given, ToDaemon};
use workriver_sidecar::testing::Rig;

use super::home::Home;
use super::point::broken;
use super::stream::Stream;
use super::{Case, Rec};

/// The agent's token the harness is given: made up, no agent's.
pub const TOKEN: &str = "wrt_madeup_product_c1a7";

/// The environment the host would build (2.4): the five, the sidecar's own directory first in
/// `PATH`.
pub fn environment(generation: u32) -> Environment {
    Environment::new(vec![
        ("WORKRIVER_TOKEN".into(), TOKEN.into()),
        ("WORKRIVER_AGENT".into(), format!("a7/{generation}/0123456789ab")),
        ("WORKRIVER_HOME".into(), "/nonexistent/workriver-home".into()),
        ("WORKRIVER_PORT".into(), "1".into()),
        ("PATH".into(), format!("/nonexistent/sidecar-dir:{}", super::home::PATH)),
    ])
}

/// A `launch.json` for the binary measured, in the case's project.
pub fn launch(case: &Case, home: &Home, generation: u32, resume: Option<&str>, guide: Option<Guide>) -> Launch {
    let mut l = workriver_sidecar::testing::launch(generation, &case.binary, "ws://127.0.0.1:1/api/sidecar", &home.project);
    l.harness = "claude".into();
    l.resume = resume.map(str::to_owned);
    l.guide = guide;
    l.marker = format!("a7/{generation}/0123456789ab");
    l
}

/// What the binary wrote and what the product made of it: all a judge reads.
#[derive(Clone, Debug, Default)]
pub struct Got {
    /// Every line of the binary's stdout, parsed (a line that is not JSON as a string).
    pub frames: Vec<Value>,
    pub rows: Vec<Row>,
    pub sent: Vec<ToDaemon>,
    /// Every write of the product to the binary, parsed.
    pub written: Vec<Value>,
    /// For each write, how many of the binary's lines were read before it.
    pub at: Vec<usize>,
    /// The command the product started the binary with.
    pub command: Option<Command>,
}

impl Got {
    pub fn rows(&self, kind: &str) -> Vec<&Row> {
        self.rows.iter().filter(|r| r.kind == kind).collect()
    }

    /// The `turn` rows that end a span.
    pub fn ends(&self) -> Vec<&Value> {
        self.rows("turn").into_iter().map(|r| &r.body).filter(|b| b["phase"] == "ended").collect()
    }

    /// The prompts the product wrote.
    pub fn prompts(&self) -> Vec<&Value> {
        self.written.iter().filter(|w| w["type"] == "user").collect()
    }

    /// Where the frame `pred` holds of first is, among the binary's lines.
    pub fn first(&self, pred: impl Fn(&Value) -> bool) -> Option<usize> {
        self.frames.iter().position(pred)
    }
}

/// One generation of the product on the real binary.
pub struct Product {
    pub rig: Rig,
    pub got: Got,
    env: Environment,
    rec: Rec,
    project: std::path::PathBuf,
    base: Vec<(String, String)>,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    pid: u32,
    lines: Option<Receiver<Result<Vec<u8>, String>>>,
    readers: Vec<std::thread::JoinHandle<()>>,
    faults: Vec<String>,
}

impl Product {
    /// The product of `launch` on `file`, connected: it has started the binary and written its
    /// handshake.
    pub fn start(case: &Case, home: &Home, stream: &Stream, launch: Launch, file: &Path) -> Product {
        let env = environment(launch.generation);
        let made = env.clone();
        let mut rig = Rig::hosted(file, launch, |l| workriver_sidecar::adapter::make("claude", l, &made).unwrap_or_else(|e| broken(e)));
        rig.records = true;
        let mut p = Product {
            rig,
            got: Got::default(),
            env,
            rec: case.rec.clone(),
            project: home.project.clone(),
            base: home.environment(&stream.base_url()),
            child: None,
            stdin: None,
            pid: 0,
            lines: None,
            readers: Vec::new(),
            faults: Vec::new(),
        };
        p.input(Input::Connected);
        p.input(Input::Frame(FromDaemon::Give { deliveries: vec![] }));
        p.input(Input::Frame(FromDaemon::Events { after: 0 }));
        if p.child.is_none() {
            broken("the core started no harness");
        }
        p
    }

    /// Gives the core one input and performs what it returns, and what that brings, in order.
    pub fn input(&mut self, input: Input) {
        let mut due = VecDeque::from([input]);
        while let Some(i) = due.pop_front() {
            let effects = self.rig.step(i);
            for e in effects {
                match e {
                    Effect::Commit(tx) => self.got.rows.extend(tx.rows),
                    Effect::Send(f) => self.got.sent.push(f),
                    // Written whole when this returns: the host's writer then reports it (4.5).
                    Effect::Write { bytes, entry } => {
                        self.write(&bytes);
                        if let Some(entry) = entry {
                            due.push_back(Input::Written { entry });
                        }
                    }
                    Effect::StartHarness(cmd) => due.push_back(self.spawn(&cmd)),
                    Effect::SetTimer(t @ (Timer::Flush | Timer::Head), _) => due.push_back(Input::Timer(t)),
                    Effect::EndHarness { .. } => {
                        self.end();
                        due.push_back(Input::Ended { reason: None, group: CloseOutcome::default(), unlisted: false, left: Duration::ZERO, leader_gone: true });
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn give(&mut self, delivery: Given) {
        self.input(Input::Frame(FromDaemon::Give { deliveries: vec![delivery] }));
    }

    fn write(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        self.rec.line("out", text.trim_end());
        self.got.at.push(self.got.frames.len());
        self.got.written.push(serde_json::from_slice(bytes).unwrap_or_else(|e| broken(format!("the product wrote a line that is not JSON: {e}"))));
        let Some(s) = self.stdin.as_mut() else { broken(format!("a write with the harness's input closed: {text}")) };
        if let Err(e) = s.write_all(bytes).and_then(|_| s.flush()) {
            broken(format!("the write of {text}: {e}"));
        }
    }

    /// Starts the command the adapter gave, as the host starts a harness (a session of its
    /// own), under the rule: the case's environment with the five of the adapter's value over
    /// it, less what the command removes.
    fn spawn(&mut self, cmd: &Command) -> Input {
        self.got.command = Some(cmd.clone());
        let mut c = super::home::under(super::home::rule(), &cmd.program);
        c.args(&cmd.args).current_dir(&self.project).env_clear();
        for (k, v) in self.base.iter().chain(self.env.vars()) {
            c.env(k, v);
        }
        for k in &cmd.remove {
            c.env_remove(k);
        }
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        // SAFETY: setsid is async-signal-safe and touches nothing of the parent.
        unsafe {
            c.pre_exec(|| if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
        let mut child = c.spawn().unwrap_or_else(|e| broken(format!("the binary did not start: {e}")));
        self.pid = child.id();
        let (tx, rx) = std::sync::mpsc::channel();
        let out = child.stdout.take().unwrap();
        let err = child.stderr.take().unwrap();
        let rec = self.rec.clone();
        self.readers.push(std::thread::spawn(move || {
            let mut r = BufReader::new(out);
            loop {
                let mut line = Vec::new();
                match r.read_until(b'\n', &mut line) {
                    Ok(0) => return,
                    Ok(_) => {
                        if line.last() == Some(&b'\n') {
                            line.pop();
                        }
                        rec.line("in", &String::from_utf8_lossy(&line));
                        if tx.send(Ok(line)).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(format!("stdout: {e}")));
                        return;
                    }
                }
            }
        }));
        let rec = self.rec.clone();
        self.readers.push(std::thread::spawn(move || {
            for line in BufReader::new(err).lines().map_while(Result::ok) {
                rec.line("err", &line);
            }
        }));
        self.stdin = child.stdin.take();
        self.child = Some(child);
        self.lines = Some(rx);
        Input::Spawned { pid: self.pid, start: None, pgid: self.pid, sid: self.pid, boot: None }
    }

    fn read(&mut self, line: Vec<u8>) -> Vec<Effect> {
        self.got.frames.push(serde_json::from_slice(&line).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&line).into_owned())));
        self.rig.step(Input::Line(line))
    }

    /// Reads the binary's lines into the core until `done` holds of what was got, or `limit`
    /// passes (false: not seen within it), or the binary's output ends.
    pub fn until(&mut self, limit: Duration, done: impl Fn(&Got) -> bool) -> bool {
        let end = Instant::now() + limit;
        loop {
            if done(&self.got) {
                return true;
            }
            let Some(rx) = &self.lines else { return false };
            match rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(Ok(line)) => {
                    self.got.frames.push(serde_json::from_slice(&line).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&line).into_owned())));
                    self.input(Input::Line(line));
                }
                Ok(Err(fault)) => self.faults.push(fault),
                Err(RecvTimeoutError::Timeout) => return false,
                Err(RecvTimeoutError::Disconnected) => {
                    self.lines = None;
                    return done(&self.got);
                }
            }
        }
    }

    /// The same, and a case that cannot go on without it fails.
    pub fn needs(&mut self, what: &str, done: impl Fn(&Got) -> bool) {
        if !self.until(super::STEP, done) {
            broken(format!("{what}: not within {:?}", super::STEP));
        }
    }

    /// Ends the binary and its group (ours, not yet reaped), and every reader; a fault of a
    /// reader fails the case: what it read is not whole.
    fn end(&mut self) {
        drop(self.stdin.take());
        if let Some(mut child) = self.child.take() {
            // SAFETY: a signal to the group our own unreaped child leads.
            unsafe { libc::kill(-(self.pid as i32), libc::SIGKILL) };
            let _ = child.wait();
        }
        // What the binary wrote before its end is still read into the core.
        while let Some(rx) = &self.lines {
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(Ok(line)) => {
                    for e in self.read(line) {
                        match e {
                            Effect::Commit(tx) => self.got.rows.extend(tx.rows),
                            Effect::Send(f) => self.got.sent.push(f),
                            _ => {}
                        }
                    }
                }
                Ok(Err(fault)) => self.faults.push(fault),
                Err(RecvTimeoutError::Disconnected) => self.lines = None,
                Err(RecvTimeoutError::Timeout) => {
                    self.faults.push("stdout still open 5 s after the end".into());
                    self.lines = None;
                }
            }
        }
        for r in self.readers.drain(..) {
            let _ = r.join();
        }
    }

    /// Closes the generation as the daemon would (a close), and gives back what was got.
    pub fn close(mut self) -> Got {
        let generation = self.rig.generation;
        self.give(workriver_sidecar::testing::close(generation));
        self.end();
        if !self.faults.is_empty() {
            broken(format!("not every line was read: {}", self.faults.join("; ")));
        }
        std::mem::take(&mut self.got)
    }
}

impl Drop for Product {
    fn drop(&mut self) {
        // A case that panicked leaves nothing running; it has its failure already.
        drop(self.stdin.take());
        if let Some(mut child) = self.child.take() {
            // SAFETY: as in `end`.
            unsafe { libc::kill(-(self.pid as i32), libc::SIGKILL) };
            let _ = child.wait();
        }
    }
}
