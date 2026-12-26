//! The rig for Real cases of the product (sidecar.md 14.1.3, commit 5): the Codex adapter,
//! made directly (the table has no entry until commit 7), and the real core over a real file,
//! on the real binary's pipes, against the scripted stream, in a case's temporary directories.
//! The test is the loop: it gives the core each line the binary wrote, performs what the core
//! returns (a write to the binary's input, the harness's start and end, the core's flush and
//! head timers at once), and counts the minutes the core asks for, for the case to give.
//!
//! What a judge reads is [`Got`]: every line the binary wrote, as it came, and what the
//! product made of them (rows, frames to the daemon, writes to the binary).

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::Value;
use workriver_sidecar::adapter::Environment;
use workriver_sidecar::adapter::codex::Codex;
use workriver_sidecar::core::{Effect, Input, Timer};
use workriver_sidecar::file::Row;
use workriver_sidecar::launch::{Guide, Launch};
use workriver_sidecar::protocol::{CloseOutcome, FromDaemon, Given, ToDaemon};
use workriver_sidecar::testing::Rig;

use super::home::Home;
use super::point::broken;
use super::{Case, Rec};

/// The agent's token the harness is given: made up, no agent's.
pub const TOKEN: &str = "wrt_madeup_product_7d1e";

/// The environment the host would build (5.1): the five, the sidecar's own directory first in
/// `PATH`.
pub fn environment(generation: u32) -> Environment {
    Environment::new(vec![
        ("WORKRIVER_TOKEN".into(), TOKEN.into()),
        ("WORKRIVER_AGENT".into(), format!("a7/{generation}/0123456789ab")),
        ("WORKRIVER_HOME".into(), "/nonexistent/workriver-home".into()),
        ("WORKRIVER_PORT".into(), "1".into()),
        ("PATH".into(), "/nonexistent/sidecar-dir:/usr/bin:/bin:/usr/sbin:/sbin".into()),
    ])
}

/// A `launch.json` for the binary measured, in the case's working directory.
pub fn launch(case: &Case, home: &Home, generation: u32, resume: Option<&str>, guide: Option<Guide>) -> Launch {
    let mut l = workriver_sidecar::testing::launch(generation, &case.binary, "ws://127.0.0.1:1/api/sidecar", &home.work);
    l.harness = "codex".into();
    l.resume = resume.map(str::to_owned);
    l.guide = guide;
    l.marker = format!("a7/{generation}/0123456789ab");
    l
}

/// What the binary wrote and what the product made of it: all a judge reads.
#[derive(Clone, Debug, Default)]
pub struct Got {
    /// Every line of the binary's stdout, as it came.
    pub lines: Vec<Vec<u8>>,
    /// The same, parsed (a line that is not JSON as a string).
    pub frames: Vec<Value>,
    pub rows: Vec<Row>,
    pub sent: Vec<ToDaemon>,
    /// For each frame sent, how many of the binary's lines were read before it.
    pub sent_at: Vec<usize>,
    /// Every write of the product to the binary, parsed.
    pub written: Vec<Value>,
    /// For each write, how many of the binary's lines were read before it.
    pub at: Vec<usize>,
    /// The core asked for the harness's end.
    pub ended: bool,
}

/// The test's change to a call on its way to the binary ([`Product::rewrite`]).
pub type Rewrite = Option<Box<dyn Fn(&mut Value)>>;

/// One generation of the product on the real binary.
pub struct Product {
    pub rig: Rig,
    pub env: Environment,
    pub got: Got,
    /// The minutes the core asked for (8.2): the case gives them.
    pub minutes: usize,
    rec: Rec,
    work: std::path::PathBuf,
    base: Vec<(String, String)>,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    pid: u32,
    lines: Option<Receiver<Result<Vec<u8>, String>>>,
    readers: Vec<std::thread::JoinHandle<()>>,
    faults: Vec<String>,
    /// The test's own change to a call before it reaches the binary (the product's write is
    /// kept in `got.written` as it was made): for a case whose given is a use case's that the
    /// product's own call cannot make (a reviewer of `user`, 14.1.3 rows 6 and 7). Never the
    /// product's.
    pub rewrite: Rewrite,
}

impl Product {
    /// The product of `launch` on `file`, connected: it has started the binary and written its
    /// handshake.
    pub fn start(case: &Case, home: &Home, launch: Launch, file: &Path) -> Product {
        Product::start_with(case, home, launch, file, None)
    }

    /// The same, with the test's change to each call before it reaches the binary
    /// ([`Product::rewrite`]): set before the handshake is written.
    pub fn start_with(case: &Case, home: &Home, launch: Launch, file: &Path, rewrite: Rewrite) -> Product {
        let env = environment(launch.generation);
        let adapter = Box::new(Codex::new(&launch, &env));
        let mut rig = Rig::adapted(file, launch, adapter);
        rig.records = true;
        let mut p = Product {
            rig,
            env,
            got: Got::default(),
            minutes: 0,
            rec: case.rec.clone(),
            work: home.work.clone(),
            base: super::client::environment(home),
            child: None,
            stdin: None,
            pid: 0,
            lines: None,
            readers: Vec::new(),
            faults: Vec::new(),
            rewrite,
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
                    Effect::Send(f) => {
                        self.got.sent.push(f);
                        self.got.sent_at.push(self.got.lines.len());
                    }
                    // Written whole when this returns: the host's writer then reports it (4.5).
                    Effect::Write { bytes, entry } => {
                        self.write(&bytes);
                        if let Some(entry) = entry {
                            due.push_back(Input::Written { entry });
                        }
                    }
                    Effect::StartHarness(cmd) => due.push_back(self.spawn(&cmd)),
                    Effect::SetTimer(Timer::Minute, _) => self.minutes += 1,
                    Effect::SetTimer(t @ (Timer::Flush | Timer::Head), _) => due.push_back(Input::Timer(t)),
                    Effect::EndHarness { .. } => {
                        self.got.ended = true;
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
        self.got.at.push(self.got.lines.len());
        let made: Value = serde_json::from_slice(bytes).unwrap_or_else(|e| broken(format!("the product wrote a line that is not JSON: {e}")));
        let sent = match &self.rewrite {
            Some(f) => {
                let mut v = made.clone();
                f(&mut v);
                let mut b = v.to_string().into_bytes();
                b.push(b'\n');
                b
            }
            None => bytes.to_vec(),
        };
        self.got.written.push(made);
        let Some(s) = self.stdin.as_mut() else { broken(format!("a write with the harness's input closed: {text}")) };
        if let Err(e) = s.write_all(&sent).and_then(|_| s.flush()) {
            broken(format!("the write of {text}: {e}"));
        }
    }

    /// Starts the command the adapter gave, as the host starts a harness: a session of its own,
    /// the case's environment with the five of the adapter's value over it.
    fn spawn(&mut self, cmd: &workriver_sidecar::adapter::Command) -> Input {
        let mut c = std::process::Command::new(&cmd.program);
        c.args(&cmd.args).current_dir(&self.work).env_clear();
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
                    self.got.lines.push(line.clone());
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
                    self.got.frames.push(serde_json::from_slice(&line).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&line).into_owned())));
                    self.got.lines.push(line.clone());
                    // The harness is being ended: its last lines are still its output.
                    let effects = self.rig.step(Input::Line(line));
                    for e in effects {
                        match e {
                            Effect::Commit(tx) => self.got.rows.extend(tx.rows),
                            Effect::Send(f) => {
                                self.got.sent.push(f);
                                self.got.sent_at.push(self.got.lines.len());
                            }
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
