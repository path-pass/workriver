//! The harness process (sidecar.md 2.4): started in `dir` as the leader of a new session and
//! process group, with pipes for its input, output and errors. Threads read its output and
//! errors line by line and wait for its exit without reaping it; the loop gets each as one
//! input.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::mpsc;

use serde_json::json;
use tokio::sync::mpsc::UnboundedSender;

use super::Ev;
use crate::adapter::Command;
use crate::launch::{AGENT_TOKEN, HOME, Launch, MARKER, PORT, SIDECAR_TOKEN, TOKEN, USER};
use crate::process;

/// A line of the harness longer than this is not read as a frame (3.1's bound on a frame).
pub const LINE: usize = 64 * 1024 * 1024;

/// One write to the harness's input; `ack` is told when it is written (for a fail point).
type Queued = (Vec<u8>, Option<mpsc::SyncSender<()>>);

pub struct Harness {
    pub child: Child,
    pub pid: u32,
    pub start: u64,
    input: Option<mpsc::Sender<Queued>>,
}

impl Harness {
    /// Queues bytes for the harness's input; with `ack`, waits until they are written.
    pub fn write(&self, bytes: Vec<u8>, ack: bool) {
        let Some(input) = &self.input else { return };
        if ack {
            let (tx, rx) = mpsc::sync_channel(1);
            if input.send((bytes, Some(tx))).is_ok() {
                let _ = rx.recv();
            }
        } else {
            let _ = input.send((bytes, None));
        }
    }

    /// Closes the harness's input (6.1 step 4).
    pub fn close_input(&mut self) {
        self.input = None;
    }
}

fn save(dir: &Path, value: serde_json::Value) -> std::io::Result<()> {
    let tmp = dir.join("harness.json.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(value.to_string().as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&tmp, dir.join("harness.json"))?;
    std::fs::File::open(dir)?.sync_all()
}

/// Starts the harness. `harness.json` says "a harness of this generation is being started"
/// before, and names the process right after (2.4).
pub fn start(dir: &Path, launch: &Launch, command: &Command, agent_token: &str, ev: UnboundedSender<Ev>) -> Result<Harness, String> {
    save(dir, json!({"generation": launch.generation})).map_err(|e| format!("cannot write harness.json: {e}"))?;
    let own = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    let path = match own {
        Some(d) => format!("{}:{}", d.display(), launch.path),
        None => launch.path.clone(),
    };
    let mut cmd = std::process::Command::new(&command.program);
    cmd.args(&command.args)
        .current_dir(&launch.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PATH", path)
        .env(TOKEN, agent_token)
        .env(MARKER, &launch.marker)
        .env(HOME, &launch.home)
        .env(PORT, launch.port.to_string())
        .env_remove(USER)
        .env_remove(SIDECAR_TOKEN)
        .env_remove(AGENT_TOKEN);
    for v in &command.remove {
        cmd.env_remove(v);
    }
    // SAFETY: setsid is async-signal-safe and touches no memory of the parent.
    unsafe {
        cmd.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot start {}: {e}", command.program.display()))?;
    let pid = child.id();
    let start = process::start(pid).unwrap_or(0);
    if let Err(e) = save(dir, json!({"generation": launch.generation, "pid": pid, "start": start, "pgid": pid, "sid": pid})) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("cannot write harness.json: {e}"));
    }

    let stdout = child.stdout.take().expect("piped");
    let stderr = child.stderr.take().expect("piped");
    let mut stdin = child.stdin.take().expect("piped");
    let (input, writes) = mpsc::channel::<Queued>();
    std::thread::spawn(move || {
        // The input closes when the sender is dropped (6.1 step 4) or the harness is gone.
        for (bytes, ack) in writes {
            let ok = stdin.write_all(&bytes).and_then(|_| stdin.flush()).is_ok();
            if let Some(ack) = ack {
                let _ = ack.send(());
            }
            if !ok {
                break;
            }
        }
    });
    let out = ev.clone();
    std::thread::spawn(move || {
        lines(stdout, |line| {
            let _ = out.send(Ev::Line(line));
        });
        let _ = out.send(Ev::StdoutClosed);
    });
    let err = ev.clone();
    std::thread::spawn(move || {
        lines(stderr, |line| {
            let _ = err.send(Ev::Stderr(String::from_utf8_lossy(&line).into_owned()));
        });
    });
    std::thread::spawn(move || {
        let status = process::wait_held(pid).unwrap_or_else(|e| format!("its exit cannot be read: {e}"));
        let _ = ev.send(Ev::LeaderExited(status));
    });
    Ok(Harness { child, pid, start, input: Some(input) })
}

/// Each line of `r`, without its newline; a line over [`LINE`] is skipped whole.
fn lines(r: impl Read, mut each: impl FnMut(Vec<u8>)) {
    let mut r = BufReader::new(r);
    loop {
        let mut line = Vec::new();
        match (&mut r).take(LINE as u64 + 1).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if line.last() != Some(&b'\n') && line.len() > LINE {
            // Skip the rest of a line that is too long, without keeping it.
            loop {
                let Ok(buf) = r.fill_buf() else { return };
                if buf.is_empty() {
                    return;
                }
                match buf.iter().position(|b| *b == b'\n') {
                    Some(i) => {
                        r.consume(i + 1);
                        break;
                    }
                    None => {
                        let n = buf.len();
                        r.consume(n);
                    }
                }
            }
            continue;
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        each(line);
    }
}
