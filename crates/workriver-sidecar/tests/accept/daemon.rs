//! The development daemon (`workriver-next serve`) as the rig runs it: on the run's own data
//! directory, on a port the system gives (never 47820), with an environment built from
//! nothing (`env_clear`) and the run's own `HOME`; on macOS under the sandbox rule of
//! `claude/home.rs` (no connection but to this machine, no read of the user's Claude or Codex
//! directories, keychains or `.env`), on Linux only on a machine the rig has seen hold its
//! rule. A stop ends the daemon, then every fake host by the end file, and waits until every
//! agent's instance lock is free.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

// The rig exits directly on a broken run. Keep both child handles here
// so that path reaps exactly the same processes as a normal stop.
static RUNNING: std::sync::Mutex<Option<(PathBuf, Vec<Child>)>> = std::sync::Mutex::new(None);

fn reap() -> Option<PathBuf> {
    let (data, mut children) = RUNNING.lock().unwrap().take()?;
    for child in children.iter_mut().rev() {
        let _ = child.kill();
        let _ = child.wait();
    }
    Some(data)
}

pub fn end_on_broken() {
    let Some(data) = reap() else { return };
    let _ = std::fs::write(data.join("end"), b"");
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until && locks(&data).iter().any(|l| held(l)) {
        std::thread::sleep(Duration::from_millis(200));
    }
    let left: Vec<PathBuf> = locks(&data).into_iter().filter(|l| held(l)).collect();
    if !left.is_empty() {
        eprintln!("{}", crate::evidence::scrubbed(&format!("accept: still held after the broken run's end: {left:?}")));
    }
}

pub struct Daemon {
    pub data: PathBuf,
    pub port: u16,
    pub log: PathBuf,
}

/// A port the system gives now, never 47820.
pub fn free_port() -> u16 {
    // On the machine the rule lets the rig's user reach a range of loopback ports alone
    // (`ACCEPT_PORTS`, `LOW-HIGH`, set by its run script); elsewhere any port.
    let range = match std::env::var("ACCEPT_PORTS") {
        Ok(r) => {
            let (lo, hi) = r.split_once('-').and_then(|(a, b)| Some((a.parse::<u16>().ok()?, b.parse::<u16>().ok()?))).unwrap_or_else(|| crate::broken(format!("ACCEPT_PORTS {r:?}: give it as LOW-HIGH")));
            lo..=hi
        }
        Err(_) => loop {
            let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            if port != 47820 {
                return port;
            }
        },
    };
    for port in range {
        if port != 47820 && std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
    crate::broken("no free port in ACCEPT_PORTS")
}

/// The daemon's command. On macOS, with no Codex given, under the rule (`claude/home.rs`):
/// no outside contact, and the process that tries is killed. With a Codex given, as it is:
/// macOS refuses a sandbox inside a sandbox, and Codex runs every command under its own
/// (seen: under the rule each command failed to open, "recorded sandbox violation ...
/// operation_not_permitted"); the run's environment then points every proxy variable at a
/// closed port, as the Codex tests start it (`codex/client.rs`). On a Linux machine that
/// holds the rule (its firewall and proxy, seen once): as it is. The whole path has
/// direct networking with instance metadata blocked by root. Refused anywhere else.
pub(super) fn command(next: &Path, codex: bool) -> Command {
    if crate::direct_path() || (cfg!(target_os = "macos") && codex) {
        return Command::new(next);
    }
    let (_, home) = crate::shim::account();
    crate::claude::home::under(crate::claude::home::rule_of(&home), next)
}

/// workriver's own lines at info; a harness started under it inherits the variable, and
/// Codex's lines at info would each be a notice of the agent's output.
const LOG: &str = "warn,workriver=info,workriver_next=info,workriver_sidecar=info";

impl Daemon {
    // Setup has only the page. No agent runs before its project settings
    // are in place. The second start runs both services.
    pub fn start(next: &Path, data: &Path, env: &[(String, String)], harness: Option<crate::Harness>, log: &Path) -> Daemon {
        Self::serve(next, data, env, harness, log, None)
    }

    /// With a configured port the product takes no --port and the
    /// supervisor starts the machine service after this one listens.
    pub fn serve(next: &Path, data: &Path, env: &[(String, String)], harness: Option<crate::Harness>, log: &Path, configured: Option<u16>) -> Daemon {
        let port = configured.unwrap_or_else(free_port);
        let launch = |role: &str, port: u16| {
            let mut cmd = command(next, harness == Some(crate::Harness::Codex));
            cmd.args([role, "--data"]).arg(data);
            if configured.is_none() {
                cmd.args(["--port", &port.to_string()]);
            }
            cmd.env_clear().envs(env.iter().map(|(k, v)| (k, v))).env("RUST_LOG", LOG);
            let err = std::fs::OpenOptions::new().create(true).append(true).open(log).unwrap();
            let mut child = cmd.stdout(Stdio::piped()).stderr(err).spawn().unwrap_or_else(|e| crate::broken(format!("{role}: {e}")));
            let out = child.stdout.take().unwrap();
            RUNNING.lock().unwrap().get_or_insert_with(|| (data.to_owned(), Vec::new())).1.push(child);
            out
        };
        let daemon = Daemon { data: data.to_path_buf(), port, log: log.to_path_buf() };
        let out = BufReader::new(launch("serve", port));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(line) = rx.recv_timeout(Duration::from_millis(100)) {
                if line.starts_with("serving ") {
                    if configured.is_some() {
                        if line != format!("serving on 127.0.0.1:{port}") {
                            crate::broken("INVALID unexpected product listener");
                        }
                        return daemon;
                    }
                    if harness.is_none() { return daemon }
                    drop(launch("machine", free_port()));
                } else if line.starts_with("bound ") {
                    return daemon;
                }
            }
            let exited = RUNNING.lock().unwrap().as_mut().unwrap().1.iter_mut().find_map(|c| c.try_wait().unwrap());
            if let Some(status) = exited {
                crate::broken(format!("service ended ({status}) before binding: see {}", log.display()));
            }
            if Instant::now() > until {
                crate::broken("serve did not say it serves within 60 s");
            }
        }
    }

    /// Ends the daemon, then the fake hosts (the end file), and waits until every agent's
    /// lock is free; a lock still held after 30 s is a failure of the stop, named.
    pub fn stop(self) -> Result<(), String> {
        reap();
        let end = self.data.join("end");
        std::fs::write(&end, b"").map_err(|e| format!("the end file: {e}"))?;
        let until = Instant::now() + Duration::from_secs(30);
        let r = loop {
            let held: Vec<PathBuf> = locks(&self.data).into_iter().filter(|l| held(l)).collect();
            if held.is_empty() {
                break Ok(());
            }
            if Instant::now() > until {
                break Err(format!("instance locks still held after the stop: {held:?}"));
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let _ = std::fs::remove_file(&end);
        r
    }
}

/// The instance locks of the data directory's agents.
fn locks(data: &Path) -> Vec<PathBuf> {
    let Ok(dir) = std::fs::read_dir(data.join("agents")) else { return Vec::new() };
    dir.flatten().filter(|e| e.path().is_dir()).map(|e| e.path().join("lock")).collect()
}

/// Whether `lock` is held now: tried as a host takes it (exclusive, not waiting), let go at once.
pub fn held(lock: &Path) -> bool {
    use std::os::fd::AsRawFd;
    let Ok(f) = std::fs::File::open(lock) else { return false };
    // SAFETY: the descriptor is the open file's, alive for the call.
    let rc = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    rc != 0
}
