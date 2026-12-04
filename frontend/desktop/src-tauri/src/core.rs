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
use std::os::fd::{AsRawFd, FromRawFd};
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
/// How many logs of the client's starts of the service are kept: a start removes the older ones.
pub const LOGS_KEPT: usize = 10;

/// What `status` said.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// A daemon serves the page on `port`; `instance` is the tag of its start, when the core
    /// gives one.
    Serving { port: u16, instance: Option<String> },
    /// No daemon runs.
    NotServing,
    /// A daemon holds the data directory and does not serve yet: a start under way, which names
    /// no port and no tag of its own yet (and never an earlier start's).
    Starting,
    /// An answer the client cannot read, or the command failed: its words.
    Unreadable(String),
}

/// The core, as found: its executable, the environment its commands are given, and the
/// stand-in's directory and port.
#[derive(Clone, Debug)]
pub struct Core {
    /// The executable as found, its links resolved: what the `service` view names.
    pub exe: PathBuf,
    /// The file as named on the login shell's PATH: resolved and checked again at each command.
    named: PathBuf,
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
    /// The core named `named` on the PATH, found to be `exe`, its commands run with `login`
    /// (workriver's own variables removed) in `home`.
    pub fn new(named: PathBuf, exe: PathBuf, login: &Env, data: PathBuf, port: u16, home: PathBuf) -> Core {
        Core { exe, named, env: without_workrivers(login.iter().cloned()), data, port, home }
    }

    /// The executable to run now (P2-4): the PATH's file resolved and checked again as at the
    /// client's start ([`crate::login::trusted`]: a core upgraded since is followed, one changed
    /// or gone is not run), then opened without following a link or waiting on a special file,
    /// and the open file's identity (device and inode) compared with the one checked. What
    /// remains: macOS cannot run an open file (it has no `fexecve`), so the exec looks the path
    /// up once more; changing what it finds in that moment needs the right to write a directory
    /// of the checked chain, which only the account, root or an administrator has.
    fn checked(&self) -> Result<PathBuf, String> {
        use std::os::unix::fs::MetadataExt;
        let c = crate::login::trusted(&self.named).map_err(|(p, why)| format!("{} is not run: {why}", p.display()))?;
        let f = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&c.path).map_err(|e| format!("{} is not run: it cannot be opened: {e}", c.path.display()))?;
        let m = f.metadata().map_err(|e| format!("{} is not run: {e}", c.path.display()))?;
        if !m.is_file() || m.dev() != c.dev || m.ino() != c.ino {
            return Err(format!("{} is not run: it changed while it was checked", c.path.display()));
        }
        Ok(c.path)
    }

    /// A command of the core, `exe` as [`Core::checked`] gave it, with its environment built:
    /// the user's marker only when `as_user`.
    fn command(&self, exe: &Path, args: &[&str], as_user: bool) -> Command {
        let mut c = Command::new(exe);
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
        let exe = self.checked()?;
        let mut child = self.command(&exe, args, as_user).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{} could not be run: {e}", self.exe.display()))?;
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
            (Some(false), _) if v["starting"].as_bool() == Some(true) => Status::Starting,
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

    /// `serve`, as the user, detached from the client: in a session of its own, its output to a
    /// log of this start's own in the directory `logs` ([`log_for_a_start`]), its standard input
    /// nothing. Its end is waited for on a thread made before it runs, so that it is never left
    /// a zombie of the client's; what it ended with is in the returned cell. Not run when
    /// `until` has passed.
    pub fn serve(&self, logs: &Path, until: Instant) -> Result<Serving, String> {
        if Instant::now() >= until {
            return Err("the start's time had passed before the service was run".into());
        }
        let exe = self.checked()?;
        let (out, log) = log_for_a_start(logs)?;
        let err = out.try_clone().map_err(|e| e.to_string())?;
        let port = self.port.to_string();
        let mut c = self.command(&exe, &["serve", "--port", &port], true);
        c.stdout(out).stderr(err);
        // SAFETY: setsid is async-signal-safe; nothing else runs between fork and exec.
        unsafe {
            c.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
        let (pid, ended) = spawn_reaped(&mut c, "serve-wait").map_err(|e| format!("{} could not be run: {e}", self.exe.display()))?;
        Ok(Serving { pid, ended, log })
    }

    /// The stand-in's data directory.
    pub fn data(&self) -> &Path {
        &self.data
    }
}

/// A log of this start's own (P3-3, P3-4, P3-5): in the client's log directory `logs`, made
/// if it is not there; opened without following a link, it must be a directory of this account,
/// and is made `0700` through the open directory when it is not. In it a new file of this start
/// alone, `serve-<milliseconds since 1970>-<the client's process>.log`, made `0600` and opened
/// without following a link or waiting (an entry already there by that name, whatever it is, is
/// refused), then checked through the open file to be a regular file of this account. So the
/// words a start shows are its own `serve`'s alone, whatever an earlier one still writes.
/// Nothing is rotated or cut: a `serve` writes its own file for as long as it runs, bounded by
/// its own logging, not by the client. The files of earlier starts beyond the newest
/// [`LOGS_KEPT`] are removed (a daemon still writing one keeps writing to what it opened). The
/// file to write and its path.
pub fn log_for_a_start(logs: &Path) -> Result<(File, PathBuf), String> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let said = |what: &str, e: std::io::Error| format!("{what} {}: {e}", logs.display());
    if let Some(parent) = logs.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{} cannot be made: {e}", parent.display()))?;
    }
    match std::fs::DirBuilder::new().mode(0o700).create(logs) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(said("cannot make", e)),
    }
    let dir = OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(logs).map_err(|e| said("is not a directory that can be opened (a link is not one):", e))?;
    let m = dir.metadata().map_err(|e| said("cannot read", e))?;
    // SAFETY: getuid cannot fail.
    let me = unsafe { libc::getuid() };
    if !m.is_dir() || m.uid() != me {
        return Err(format!("{} must be a directory of this account", logs.display()));
    }
    if m.mode() & 0o077 != 0 {
        dir.set_permissions(std::fs::Permissions::from_mode(0o700)).map_err(|e| said("cannot be made private:", e))?;
    }
    let millis = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let name = format!("serve-{millis:015}-{}.log", std::process::id());
    let c = std::ffi::CString::new(name.as_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: a valid directory descriptor and name; the descriptor returned is owned below.
    let fd = unsafe { libc::openat(dir.as_raw_fd(), c.as_ptr(), libc::O_WRONLY | libc::O_APPEND | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC, 0o600 as libc::c_uint) };
    let path = logs.join(&name);
    if fd < 0 {
        return Err(format!("{} cannot be made: {}", path.display(), std::io::Error::last_os_error()));
    }
    // SAFETY: a descriptor openat just gave, owned by nobody else.
    let mut f = unsafe { File::from_raw_fd(fd) };
    let fm = f.metadata().map_err(|e| e.to_string())?;
    if !fm.is_file() || fm.uid() != me {
        return Err(format!("{} is not a file of this account", path.display()));
    }
    if fm.mode() & 0o7777 != 0o600 {
        f.set_permissions(std::fs::Permissions::from_mode(0o600)).map_err(|e| format!("{} cannot be made private: {e}", path.display()))?;
    }
    // Blocking again: the daemon writes to it as to any file.
    // SAFETY: fcntl on a descriptor this owns.
    unsafe { libc::fcntl(f.as_raw_fd(), libc::F_SETFL, libc::O_WRONLY | libc::O_APPEND) };
    writeln!(f, "--- a start of the service by the client, at {millis} (milliseconds since 1970) ---").map_err(|e| format!("{} cannot be written: {e}", path.display()))?;
    // The files of earlier starts beyond the newest few: names sort as their times.
    let mut earlier: Vec<std::ffi::OsString> = std::fs::read_dir(logs).map(|r| r.flatten().map(|e| e.file_name()).filter(|n| n.as_bytes().starts_with(b"serve-") && n.as_bytes().ends_with(b".log")).collect()).unwrap_or_default();
    earlier.sort();
    let drop = earlier.len().saturating_sub(LOGS_KEPT);
    for n in &earlier[..drop] {
        if let Ok(c) = std::ffi::CString::new(n.as_bytes()) {
            // SAFETY: a valid directory descriptor and name; a link is removed, never followed.
            unsafe { libc::unlinkat(dir.as_raw_fd(), c.as_ptr(), 0) };
        }
    }
    Ok((f, path))
}

/// What a reaped child ended with, once it ended.
pub type Ended = Arc<Mutex<Option<ExitStatus>>>;

/// Runs `c` with the thread that waits for its end made first (P3-6): when no thread can be
/// made, nothing is run, so no child of the client is ever left without its waiter (a zombie for
/// the client's life). Its process number, and the cell its end is written to.
pub fn spawn_reaped(c: &mut Command, name: &str) -> Result<(u32, Ended), String> {
    let (tx, rx) = std::sync::mpsc::channel::<Child>();
    let ended: Ended = Arc::new(Mutex::new(None));
    let cell = Arc::clone(&ended);
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            // No child comes when the spawn failed: the sender is dropped and this ends.
            if let Ok(mut child) = rx.recv() {
                let s = child.wait().ok();
                *cell.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = s;
            }
        })
        .map_err(|e| format!("no thread can wait for it, so it was not run: {e}"))?;
    let child = c.spawn().map_err(|e| e.to_string())?;
    let pid = child.id();
    // The waiter is there and waits for this one message: it cannot have gone.
    tx.send(child).map_err(|std::sync::mpsc::SendError(mut child)| {
        let _ = child.wait();
        "its waiter was gone".to_string()
    })?;
    Ok((pid, ended))
}

/// A `serve` the client started.
pub struct Serving {
    pub pid: u32,
    ended: Ended,
    /// Its log, its own alone.
    pub log: PathBuf,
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

/// The last words a start wrote to its own `log`: the end of the file, at most [`MOST`] bytes.
/// Opened without following a link or waiting, and read only when it is a regular file.
pub fn log_words(log: &Path) -> String {
    let mut s = Vec::new();
    if let Ok(mut f) = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(log)
        && let Ok(m) = f.metadata()
        && m.is_file()
    {
        let start = m.len().saturating_sub(MOST as u64);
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

    /// Each start writes a file of its own, private, in a private directory: what an earlier
    /// `serve` still writes is never in this start's words; a directory or a file others could
    /// read is made private; a link is not followed; old files beyond the newest few go.
    #[test]
    fn each_start_has_a_log_of_its_own() {
        use std::os::unix::fs::MetadataExt;
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        std::fs::create_dir(&logs).unwrap();
        std::fs::set_permissions(&logs, std::fs::Permissions::from_mode(0o755)).unwrap();
        // What a client before this one left: an old shared log others may read.
        std::fs::write(logs.join("serve.log"), "an earlier start\n").unwrap();
        std::fs::set_permissions(logs.join("serve.log"), std::fs::Permissions::from_mode(0o644)).unwrap();
        let mut earlier = OpenOptions::new().append(true).open(logs.join("serve.log")).unwrap();
        let (mut f, path) = log_for_a_start(&logs).unwrap();
        assert_eq!(std::fs::metadata(&logs).unwrap().mode() & 0o777, 0o700, "the directory made private");
        assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        writeln!(f, "{}", "x".repeat(100_000)).unwrap();
        writeln!(earlier, "the earlier writer, after this start began").unwrap();
        writeln!(f, "the last line").unwrap();
        let w = log_words(&path);
        assert!(w.ends_with("the last line") && !w.contains("earlier"), "{}", &w[w.len() - 40..]);
        assert!(w.len() <= 4000);
        // Another start: another file.
        std::thread::sleep(Duration::from_millis(2));
        let (_g, second) = log_for_a_start(&logs).unwrap();
        assert_ne!(path, second);
        assert!(!log_words(&second).contains("the last line"));
        // Only the newest few are kept.
        for _ in 0..LOGS_KEPT + 3 {
            std::thread::sleep(Duration::from_millis(2));
            log_for_a_start(&logs).unwrap();
        }
        let kept = std::fs::read_dir(&logs).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("serve-")).count();
        assert_eq!(kept, LOGS_KEPT);
        assert!(!path.exists() && logs.join("serve.log").exists(), "the oldest of this client's went; nothing else");
        // A link in the log directory's place is not followed.
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        std::fs::set_permissions(&elsewhere, std::fs::Permissions::from_mode(0o755)).unwrap();
        let link = dir.path().join("linked");
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
        assert!(log_for_a_start(&link).is_err());
        assert_eq!(std::fs::metadata(&elsewhere).unwrap().mode() & 0o777, 0o755, "its target's mode is untouched");
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    }

    /// A special file where a log is read is not waited on (P3-7).
    #[test]
    fn a_pipe_where_the_log_is_is_not_waited_on() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("serve.log");
        let c = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let t = std::time::Instant::now();
        assert_eq!(log_words(&p), "");
        assert!(t.elapsed() < Duration::from_secs(1));
    }
}
