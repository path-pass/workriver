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
//! `open` and `serve` alone. Each command is given the deadline of the act that runs it (one
//! clock per start): it and both its output readers end by it.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::login::{Env, without_workrivers};
use crate::pipe::{self, Cut, Reading};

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
/// The most of a command's output, on each of its two streams, the client reads; an answer
/// longer than this is refused, never cut.
pub const MOST: usize = 64 * 1024;
/// The most of the log the client keeps before a start moves it aside.
pub const LOG_MOST: u64 = 1024 * 1024;

/// What `status` said.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// A daemon serves the page on `port`; `instance` is the tag of its start, when the core
    /// gives one.
    Serving { port: u16, instance: Option<String> },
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

    /// Runs `args` and reads both its outputs, all by `until`: a command still running then is
    /// ended, and an answer longer than [`MOST`] is refused.
    fn run(&self, args: &[&str], as_user: bool, until: Instant) -> Result<Ran, String> {
        let name = format!("{} {}", self.exe.display(), args[0]);
        if Instant::now() >= until {
            return Err(format!("{name} was not run: the time for it had passed"));
        }
        let mut child = self.command(args, as_user).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{} could not be run: {e}", self.exe.display()))?;
        let ended = |child: &mut Child, why: String| {
            let _ = child.kill();
            let _ = child.wait();
            Err(why)
        };
        let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else { return ended(&mut child, format!("{name}: no output")) };
        let mut pipes = [Reading::new(out, MOST), Reading::new(err, MOST)];
        match pipe::read(&mut pipes, until, |_| false) {
            Ok(()) => {}
            Err(Cut::Late) => return ended(&mut child, format!("{name} did not answer in time")),
            Err(Cut::TooLong(_)) => return ended(&mut child, format!("{name} answered more than {MOST} bytes")),
            Err(Cut::Failed(e)) => return ended(&mut child, format!("{name}: its output could not be read: {e}")),
        }
        let [out, err] = pipes;
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(5)),
                Ok(None) => return ended(&mut child, format!("{name} did not end in time")),
                Err(e) => return ended(&mut child, e.to_string()),
            }
        };
        Ok(Ran { status, out: String::from_utf8_lossy(&out.got).into_owned(), err: String::from_utf8_lossy(&err.got).into_owned() })
    }

    /// `status`, as nobody: no credential is read.
    pub fn status(&self, until: Instant) -> Status {
        let ran = match self.run(&["status"], false, until) {
            Ok(r) => r,
            Err(e) => return Status::Unreadable(e),
        };
        if !ran.status.success() {
            return Status::Unreadable(words(&ran.err, &ran.out));
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(ran.out.trim()) else { return Status::Unreadable(words(&ran.out, "")) };
        let instance = match &v["instance"] {
            serde_json::Value::Null => None,
            serde_json::Value::String(s) if s.len() <= 128 => Some(s.clone()),
            _ => return Status::Unreadable(words(&ran.out, "")),
        };
        match (v["serving"].as_bool(), v["address"].as_str()) {
            (Some(false), _) => Status::NotServing,
            (Some(true), Some(a)) => match daemon_port(a) {
                Some(port) => Status::Serving { port, instance },
                None => Status::Unreadable(format!("the address it gave is not a loopback address: {a}")),
            },
            _ => Status::Unreadable(words(&ran.out, "")),
        }
    }

    /// `open --print`, as the user: what it printed (the page's address with a one-time code,
    /// [`signed_in`] checks it), or the command's words.
    pub fn open(&self, until: Instant) -> Result<String, String> {
        let ran = self.run(&["open", "--print"], true, until)?;
        if !ran.status.success() {
            return Err(words(&ran.err, &ran.out));
        }
        Ok(ran.out)
    }

    /// `serve`, as the user, detached from the client: in a session of its own, its output
    /// appended to `log` after a line that marks this start, its standard input nothing. Its end
    /// is waited for on a thread of its own, so that it is never left a zombie of the client's;
    /// what it ended with is in the returned cell. Not run when `until` has passed.
    pub fn serve(&self, log: &Path, until: Instant) -> Result<Serving, String> {
        if Instant::now() >= until {
            return Err("the start's time had passed before the service was run".into());
        }
        let (out, from) = log_for_a_start(log)?;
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
        std::thread::Builder::new()
            .name("serve-wait".into())
            .spawn(move || {
                let mut child: Child = child;
                let s = child.wait().ok();
                *cell.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = s;
            })
            .map_err(|e| format!("the service was started (process {pid}) and cannot be waited for: {e}"))?;
        Ok(Serving { pid, ended, from })
    }

    /// The stand-in's data directory.
    pub fn data(&self) -> &Path {
        &self.data
    }
}

/// The log for a start: the client's log directory private to the account; the file the
/// account's alone, kept (another start may still write to it) and appended to; moved aside
/// to `<log>.1` first when it is over [`LOG_MOST`] (a `serve` still writing to it goes on
/// writing there). A line marks where this start's output begins; the offset after it is
/// returned. A daemon writes to the file it was given for as long as it runs: what it writes
/// is bounded by its own logging, not by the client.
fn log_for_a_start(log: &Path) -> Result<(File, u64), String> {
    if let Some(d) = log.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{} could not be made: {e}", d.display()))?;
        let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700));
    }
    if std::fs::symlink_metadata(log).is_ok_and(|m| m.len() > LOG_MOST) {
        let aside = log.with_extension("log.1");
        std::fs::rename(log, &aside).map_err(|e| format!("{} could not be moved aside: {e}", log.display()))?;
    }
    let mut f = OpenOptions::new().create(true).append(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(log).map_err(|e| format!("{} could not be written: {e}", log.display()))?;
    let at = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    writeln!(f, "\n--- a start of the service by the client, at {at} (seconds since 1970) ---").map_err(|e| format!("{} could not be written: {e}", log.display()))?;
    let from = f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    Ok((f, from))
}

/// A `serve` the client started.
pub struct Serving {
    pub pid: u32,
    ended: Arc<Mutex<Option<ExitStatus>>>,
    /// Where its output begins in the log.
    pub from: u64,
}

impl Serving {
    /// What it ended with, if it ended.
    pub fn ended(&self) -> Option<ExitStatus> {
        *self.ended.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A command's words: its first non-empty output, trimmed and bounded to its last 4000 bytes.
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

/// The last words a start wrote to `log`: the end of the file, at most [`MOST`] bytes, and
/// nothing before `from` (where that start's output began).
pub fn log_words(log: &Path, from: u64) -> String {
    let mut s = Vec::new();
    if let Ok(mut f) = File::open(log) {
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        let start = from.max(len.saturating_sub(MOST as u64)).min(len);
        if f.seek(SeekFrom::Start(start)).is_ok() {
            let _ = f.take(MOST as u64).read_to_end(&mut s);
        }
    }
    words(&String::from_utf8_lossy(&s), "")
}

/// The decimal digits of a port as the core writes it: no sign, no leading zero, in range.
fn port_text(s: &str) -> Option<u16> {
    let canonical = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'));
    canonical.then(|| s.parse().ok()).flatten().filter(|p| *p != 0)
}

/// The port of `address` when it is the daemon's loopback page, exactly
/// `http://127.0.0.1:<port>/` as the core writes it (port 80 included, which a parsed address
/// would drop as the scheme's own).
pub fn daemon_port(address: &str) -> Option<u16> {
    let port = port_text(address.strip_prefix("http://127.0.0.1:")?.strip_suffix('/')?)?;
    let url = tauri::Url::parse(address).ok()?;
    (url.scheme() == "http" && url.host_str() == Some("127.0.0.1") && url.port_or_known_default() == Some(port) && url.path() == "/" && url.query().is_none() && url.fragment().is_none()).then_some(port)
}

/// The address `open` printed, when it is exactly what signs a window in to the daemon on
/// `port`: `http://127.0.0.1:<port>/#code=<64 lowercase hex>`, one line (client.md 3).
pub fn signed_in(printed: &str, port: u16) -> Option<String> {
    let address = printed.strip_suffix('\n').unwrap_or(printed);
    let code = address.strip_prefix(&format!("http://127.0.0.1:{port}/#code="))?;
    let well_formed = code.len() == 64 && code.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let url = tauri::Url::parse(address).ok()?;
    (well_formed && url.host_str() == Some("127.0.0.1") && url.port_or_known_default() == Some(port) && url.path() == "/" && url.query().is_none()).then(|| address.to_string())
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
    fn only_the_exact_sign_in_address_of_the_daemon_is_taken() {
        let code = "a".repeat(64);
        assert_eq!(signed_in(&format!("http://127.0.0.1:4000/#code={code}\n"), 4000).as_deref(), Some(format!("http://127.0.0.1:4000/#code={code}").as_str()));
        assert!(signed_in(&format!("http://127.0.0.1:80/#code={code}"), 80).is_some(), "port 80 as the core writes it");
        for bad in [
            format!("http://127.0.0.1:4001/#code={code}"),
            format!("http://localhost:4000/#code={code}"),
            format!("https://127.0.0.1:4000/#code={code}"),
            format!("http://127.0.0.1:4000/x#code={code}"),
            format!("http://127.0.0.1:4000/?a=1#code={code}"),
            format!("http://u@127.0.0.1:4000/#code={code}"),
            format!("http://127.0.0.1:4000@evil.example/#code={code}"),
            format!(" http://127.0.0.1:4000/#code={code}"),
            format!("http://127.0.0.1:4000/#code={code}\n\n"),
            format!("http://127.000.000.001:4000/#code={code}"),
            format!("http://127.0.0.1:04000/#code={code}"),
            format!("http://[::1]:4000/#code={code}"),
            // The code: there, 64 lowercase hex digits, and nothing after it.
            "http://127.0.0.1:4000/".to_string(),
            "http://127.0.0.1:4000/#other=1".to_string(),
            "http://127.0.0.1:4000/#code=".to_string(),
            format!("http://127.0.0.1:4000/#code={}", "a".repeat(63)),
            format!("http://127.0.0.1:4000/#code={}", "a".repeat(65)),
            format!("http://127.0.0.1:4000/#code={}", "A".repeat(64)),
            format!("http://127.0.0.1:4000/#code={code}&x=1"),
            "http://evil.example/".to_string(),
            String::new(),
        ] {
            assert!(signed_in(&bad, 4000).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn the_status_address_is_read_only_as_the_loopback_root() {
        assert_eq!(daemon_port("http://127.0.0.1:4000/"), Some(4000));
        assert_eq!(daemon_port("http://127.0.0.1:80/"), Some(80), "the scheme's own port, as the core writes it");
        for bad in ["http://127.0.0.1/", "http://127.0.0.1:0/", "http://127.0.0.1:080/", "http://127.0.0.1:70000/", "http://localhost:4000/", "http://127.0.0.1:4000/x", "https://127.0.0.1:4000/", "http://10.0.0.1:4000/", "http://127.0.0.1:4000/#x"] {
            assert_eq!(daemon_port(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_daemons_origin_is_its_scheme_host_and_port() {
        let u = |s: &str| tauri::Url::parse(s).unwrap();
        assert!(on_daemons_origin(&u("http://127.0.0.1:4000/sign-in"), 4000));
        assert!(on_daemons_origin(&u("http://127.0.0.1:80/sign-in"), 80));
        assert!(!on_daemons_origin(&u("http://127.0.0.1:4001/"), 4000));
        assert!(!on_daemons_origin(&u("http://localhost:4000/"), 4000));
        assert!(!on_daemons_origin(&u("https://127.0.0.1:4000/"), 4000));
    }

    /// The log keeps what came before (another start may still write to it), marks each start,
    /// is the account's alone, and is moved aside when it is over its bound; its words are the
    /// end of this start's output.
    #[test]
    fn the_log_keeps_each_start_and_its_words_are_its_end() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("logs/serve.log");
        let (mut f, from) = log_for_a_start(&log).unwrap();
        writeln!(f, "first start").unwrap();
        let (mut g, from2) = log_for_a_start(&log).unwrap();
        assert!(from2 > from);
        writeln!(g, "{}", "x".repeat(100_000)).unwrap();
        writeln!(g, "the last line").unwrap();
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.contains("first start") && text.matches("--- a start").count() == 2);
        assert_eq!(std::fs::metadata(&log).unwrap().permissions().mode() & 0o777, 0o600);
        let w = log_words(&log, from2);
        assert!(w.ends_with("the last line") && !w.contains("first start"), "{}", &w[w.len() - 40..]);
        assert_eq!(log_words(&log, from), log_words(&log, from), "bounded to the end, whatever the start");
        assert!(log_words(&log, from).len() <= 4000);
        // Over its bound, a start moves it aside.
        let (_h, _) = log_for_a_start(&log).unwrap();
        std::fs::OpenOptions::new().append(true).open(&log).unwrap().write_all(&vec![b'y'; LOG_MOST as usize + 1]).unwrap();
        let (_k, from4) = log_for_a_start(&log).unwrap();
        assert!(dir.path().join("logs/serve.log.1").exists());
        assert!(from4 < 200, "a new file: {from4}");
    }
}
