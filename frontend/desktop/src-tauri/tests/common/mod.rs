//! Drives the client's test build (feature `test-hooks`): the real executable, started with an
//! environment of the test's own (a temporary home, nothing of the user's), told what to do on
//! its standard input and read on its standard output (src/hooks.rs).
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The client's executable of this build.
pub fn exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_workriver-desktop"))
}

/// One window tests at a time: a second client would be a second start of the first.
pub fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A running client.
pub struct Client {
    pub child: Child,
    input: ChildStdin,
    lines: Receiver<Value>,
    /// Every line it wrote so far.
    pub seen: Vec<Value>,
}

impl Client {
    /// Starts the client with `env` alone (plus what the system needs to draw a window).
    pub fn start(home: &Path, env: &[(&str, &str)]) -> Client {
        Client::start_with(home, env, &[])
    }

    pub fn start_with(home: &Path, env: &[(&str, &str)], args: &[&str]) -> Client {
        let mut c = Command::new(exe());
        c.env_clear().env("HOME", home).env("TMPDIR", std::env::temp_dir()).env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin").args(args);
        for (k, v) in env {
            c.env(k, v);
        }
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().expect("the client starts");
        let input = child.stdin.take().unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if tx.send(v).is_err() {
                        break;
                    }
                }
            }
        });
        let mut client = Client { child, input, lines, seen: Vec::new() };
        client.wait(|v| v.get("ready").is_some(), Duration::from_secs(30));
        client
    }

    /// Sends one line.
    pub fn send(&mut self, v: Value) {
        writeln!(self.input, "{v}").expect("the client reads");
        self.input.flush().unwrap();
    }

    /// The first line from now on for which `pred` holds, within `limit`.
    pub fn wait(&mut self, pred: impl Fn(&Value) -> bool, limit: Duration) -> Value {
        self.try_wait(pred, limit).unwrap_or_else(|| panic!("nothing of the kind came within {limit:?}; seen: {:#?}", self.seen))
    }

    pub fn try_wait(&mut self, pred: impl Fn(&Value) -> bool, limit: Duration) -> Option<Value> {
        let until = Instant::now() + limit;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.lines.recv_timeout(left) {
                Ok(v) => {
                    self.seen.push(v.clone());
                    if pred(&v) {
                        return Some(v);
                    }
                }
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    /// The value of `js` in the view `label` (an error string if there is no such view).
    pub fn eval(&mut self, label: &str, js: &str) -> Value {
        self.send(json!({"eval": label, "js": js}));
        let l = label.to_string();
        let v = self.wait(move |v| v["evaled"] == l.as_str(), Duration::from_secs(10));
        if let Some(e) = v.get("error") { json!({"error": e}) } else { v["value"].clone() }
    }

    /// Quits as the menu's Quit does and waits for the process to end.
    pub fn quit(mut self) -> std::process::ExitStatus {
        self.send(json!({"quit": true}));
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(s) = self.child.try_wait().unwrap() {
                return s;
            }
            assert!(Instant::now() < until, "the client did not quit");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
