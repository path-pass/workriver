//! The core's three commands (client.md 3): everything the client knows of the daemon it asks
//! of the core's command line; it reads no file of the data directory and holds no token.
//!
//! **Until the cutover the development executable stands for the core** (page.md 21.6, C1):
//! `workriver-next status --data <dir>`, `open --data <dir> --print` and `serve --data <dir>
//! --port <n>`. Unlike the core's, they need the data directory and the port, which the
//! client takes from its own environment ([`STAND_IN_DATA`], [`STAND_IN_PORT`]); that is the
//! stand-in's alone, and goes at the cutover.
//!
//! Each command's environment is built here and nothing is inherited (page.md 21.2 rule 2,
//! point 5): the login shell's, every `WORKRIVER_*` removed, and `WORKRIVER_USER=1` added for
//! `open` and `serve` alone.

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::login::{Env, without_workrivers};

/// The core's executable, found on the login shell's PATH.
pub const EXE: &str = "workriver-next";
/// The stand-in's data directory, in the client's own environment.
pub const STAND_IN_DATA: &str = "WORKRIVER_NEXT_DATA";
/// The stand-in's port for `serve` (0, the system's choice, when it is not set).
pub const STAND_IN_PORT: &str = "WORKRIVER_NEXT_PORT";
/// The marker of the user's own shell (runtime.md 4.1).
pub const MARKER: &str = "WORKRIVER_USER";
/// An agent's token, which an agent's shell carries.
pub const AGENT_TOKEN: &str = "WORKRIVER_TOKEN";
/// How long the client waits for `status` or `open` (each holds its own exchange to 10 s).
const ANSWER_WITHIN: Duration = Duration::from_secs(15);
/// The most of a command's output the client reads.
const MOST: u64 = 64 * 1024;

/// What `status` said.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// A daemon serves the page on this port.
    Serving(u16),
    /// No daemon runs.
    NotServing,
    /// An answer the client cannot read, or the command failed: its words.
    Unreadable(String),
}

/// The core, as found: its executable, the environment its commands are given, and the
/// stand-in's directory and port.
#[derive(Clone, Debug)]
pub struct Core {
    pub exe: PathBuf,
    env: Env,
    data: PathBuf,
    port: u16,
    home: PathBuf,
}

/// A command's outcome: its status, standard output and standard error.
struct Ran {
    status: ExitStatus,
    out: String,
    err: String,
}

impl Core {
    /// The core at `exe`, its commands run with `login` (workriver's own variables removed) in
    /// `home`.
    pub fn new(exe: PathBuf, login: &Env, data: PathBuf, port: u16, home: PathBuf) -> Core {
        Core { exe, env: without_workrivers(login.iter().cloned()), data, port, home }
    }

    /// A command of the core, with its environment built: the user's marker only when
    /// `as_user`.
    fn command(&self, args: &[&str], as_user: bool) -> Command {
        let mut c = Command::new(&self.exe);
        c.args(args).arg("--data").arg(&self.data).env_clear().envs(self.env.iter().cloned()).current_dir(&self.home).stdin(Stdio::null());
        if as_user {
            c.env(MARKER, "1");
        }
        c
    }

    fn run(&self, args: &[&str], as_user: bool) -> Result<Ran, String> {
        let mut child = self.command(args, as_user).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{} could not be run: {e}", self.exe.display()))?;
        let read = |r: Option<Box<dyn Read + Send>>| {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut s = Vec::new();
                if let Some(r) = r {
                    let _ = r.take(MOST).read_to_end(&mut s);
                }
                let _ = tx.send(String::from_utf8_lossy(&s).into_owned());
            });
            rx
        };
        let out = read(child.stdout.take().map(|o| Box::new(o) as Box<dyn Read + Send>));
        let err = read(child.stderr.take().map(|o| Box::new(o) as Box<dyn Read + Send>));
        let until = Instant::now() + ANSWER_WITHIN;
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(10)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{} {} did not answer within {} s", self.exe.display(), args[0], ANSWER_WITHIN.as_secs()));
                }
            }
        };
        let left = until.saturating_duration_since(Instant::now()).max(Duration::from_millis(200));
        Ok(Ran { status, out: out.recv_timeout(left).unwrap_or_default(), err: err.recv_timeout(left).unwrap_or_default() })
    }

    /// `status`, as nobody: no credential is read.
    pub fn status(&self) -> Status {
        let ran = match self.run(&["status"], false) {
            Ok(r) => r,
            Err(e) => return Status::Unreadable(e),
        };
        if !ran.status.success() {
            return Status::Unreadable(words(&ran.err, &ran.out));
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(ran.out.trim()) else { return Status::Unreadable(words(&ran.out, "")) };
        match (v["serving"].as_bool(), v["address"].as_str()) {
            (Some(false), _) => Status::NotServing,
            (Some(true), Some(a)) => match daemon_port(a) {
                Some(p) => Status::Serving(p),
                None => Status::Unreadable(format!("the address it gave is not a loopback address: {a}")),
            },
            _ => Status::Unreadable(words(&ran.out, "")),
        }
    }

    /// `open --print`, as the user: the page's address with a one-time code, or the command's
    /// words.
    pub fn open(&self) -> Result<String, String> {
        let ran = self.run(&["open", "--print"], true)?;
        if !ran.status.success() {
            return Err(words(&ran.err, &ran.out));
        }
        Ok(ran.out.trim().to_string())
    }

    /// `serve`, as the user, detached from the client: in a session of its own, its output to
    /// `log` (made anew), its standard input nothing. Its end is waited for on a thread of its
    /// own, so that it is never left a zombie of the client's; what it ended with is in the
    /// returned cell.
    pub fn serve(&self, log: &Path) -> Result<Serving, String> {
        if let Some(d) = log.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{} could not be made: {e}", d.display()))?;
        }
        let out = File::create(log).map_err(|e| format!("{} could not be written: {e}", log.display()))?;
        let err = out.try_clone().map_err(|e| e.to_string())?;
        let port = self.port.to_string();
        let mut c = self.command(&["serve", "--port", &port], true);
        c.stdout(out).stderr(err);
        // SAFETY: setsid is async-signal-safe; nothing else runs between fork and exec.
        unsafe {
            c.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
        let child = c.spawn().map_err(|e| format!("{} could not be run: {e}", self.exe.display()))?;
        let pid = child.id();
        let ended = Arc::new(Mutex::new(None));
        let cell = Arc::clone(&ended);
        std::thread::spawn(move || {
            let mut child: Child = child;
            let s = child.wait().ok();
            *cell.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = s;
        });
        Ok(Serving { pid, ended })
    }

    /// The stand-in's data directory.
    pub fn data(&self) -> &Path {
        &self.data
    }
}

/// A `serve` the client started.
pub struct Serving {
    pub pid: u32,
    ended: Arc<Mutex<Option<ExitStatus>>>,
}

impl Serving {
    /// What it ended with, if it ended.
    pub fn ended(&self) -> Option<ExitStatus> {
        *self.ended.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A command's words: its first non-empty output, trimmed and bounded.
fn words(first: &str, second: &str) -> String {
    let w = if first.trim().is_empty() { second.trim() } else { first.trim() };
    let mut w = w.to_string();
    if w.len() > 4000 {
        let mut at = w.len() - 4000;
        while !w.is_char_boundary(at) {
            at += 1;
        }
        w = w[at..].to_string();
    }
    w
}

/// The last words a `serve` wrote to its log.
pub fn log_words(log: &Path) -> String {
    let mut s = Vec::new();
    if let Ok(f) = File::open(log) {
        let _ = f.take(MOST).read_to_end(&mut s);
    }
    words(&String::from_utf8_lossy(&s), "")
}

/// The port of `address` when it is the daemon's loopback page, `http://127.0.0.1:<port>/`.
pub fn daemon_port(address: &str) -> Option<u16> {
    let url = tauri::Url::parse(address).ok()?;
    let port = url.port()?;
    (url.as_str() == address && address == format!("http://127.0.0.1:{port}/")).then_some(port)
}

/// Whether `address` (what `open` printed) may be loaded: `http://127.0.0.1:` and the port
/// `status` gave, the page's root, with the code in its fragment and nothing else (client.md 3).
pub fn loadable(address: &str, port: u16) -> bool {
    let Ok(url) = tauri::Url::parse(address) else { return false };
    let root = format!("http://127.0.0.1:{port}/");
    url.as_str() == address && address.starts_with(&root) && url.scheme() == "http" && url.host_str() == Some("127.0.0.1") && url.port() == Some(port) && url.username().is_empty() && url.password().is_none() && url.path() == "/" && url.query().is_none()
}

/// Whether `url` is on the daemon's own origin, `http://127.0.0.1:<port>`.
pub fn on_daemons_origin(url: &tauri::Url, port: u16) -> bool {
    url.scheme() == "http" && url.host_str() == Some("127.0.0.1") && url.port_or_known_default() == Some(port) && url.username().is_empty() && url.password().is_none()
}

/// The client's own environment as names and values.
pub fn own_env() -> Env {
    std::env::vars_os().collect()
}

/// The stand-in's data directory and port from the client's own environment: an error names
/// the setting that is missing or wrong.
pub fn stand_in(own: &Env) -> Result<(PathBuf, u16), String> {
    let data = crate::login::get(own, STAND_IN_DATA).map(PathBuf::from).filter(|p| p.is_absolute()).ok_or_else(|| STAND_IN_DATA.to_string())?;
    let port = match crate::login::get(own, STAND_IN_PORT) {
        None => 0,
        Some(p) => p.to_str().and_then(|p| p.parse::<u16>().ok()).ok_or_else(|| STAND_IN_PORT.to_string())?,
    };
    Ok((data, port))
}

/// Whether the client's own environment is an agent's: it carries an agent's token.
pub fn agents(own: &Env) -> bool {
    own.iter().any(|(k, _)| k == AGENT_TOKEN)
}

/// The names of `env`, for a check in tests.
pub fn names(env: &[(OsString, OsString)]) -> Vec<String> {
    env.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_daemons_loopback_root_is_loadable() {
        let code = "a".repeat(64);
        assert!(loadable(&format!("http://127.0.0.1:4000/#code={code}"), 4000));
        for bad in [
            format!("http://127.0.0.1:4001/#code={code}"),
            format!("http://localhost:4000/#code={code}"),
            format!("https://127.0.0.1:4000/#code={code}"),
            format!("http://127.0.0.1:4000/x#code={code}"),
            format!("http://127.0.0.1:4000/?a=1#code={code}"),
            format!("http://u@127.0.0.1:4000/#code={code}"),
            format!("http://127.0.0.1:4000@evil.example/#code={code}"),
            format!(" http://127.0.0.1:4000/#code={code}"),
            format!("http://127.0.0.1:4000/#code={code}\n"),
            format!("http://127.000.000.001:4000/#code={code}"),
            format!("http://[::1]:4000/#code={code}"),
            "http://evil.example/".to_string(),
            String::new(),
        ] {
            assert!(!loadable(&bad, 4000), "{bad:?}");
        }
    }

    #[test]
    fn the_status_address_is_read_only_as_the_loopback_root() {
        assert_eq!(daemon_port("http://127.0.0.1:4000/"), Some(4000));
        for bad in ["http://127.0.0.1/", "http://localhost:4000/", "http://127.0.0.1:4000/x", "https://127.0.0.1:4000/", "http://10.0.0.1:4000/"] {
            assert_eq!(daemon_port(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_daemons_origin_is_its_scheme_host_and_port() {
        let u = |s: &str| tauri::Url::parse(s).unwrap();
        assert!(on_daemons_origin(&u("http://127.0.0.1:4000/sign-in"), 4000));
        assert!(!on_daemons_origin(&u("http://127.0.0.1:4001/"), 4000));
        assert!(!on_daemons_origin(&u("http://localhost:4000/"), 4000));
        assert!(!on_daemons_origin(&u("https://127.0.0.1:4000/"), 4000));
    }
}
