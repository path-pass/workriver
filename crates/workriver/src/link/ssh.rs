//! The ssh that brings the data service's socket file to a machine that joined (machines.md 3.2).
//! It is the system's program with the user's own settings, keys and known hosts.
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, ensure};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::{task::JoinHandle, time};

use super::wire::SILENCE;

/// The end of the forward here, in the data directory.
pub(crate) const SOCKET: &str = "link.sock";

/// Whatever the user's settings say: ask nothing, take no host key, lend no key, give up on a
/// line that is dead. A forward of their own that cannot be made does not end ours.
const OPTIONS: [&str; 8] = ["BatchMode=yes", "StrictHostKeyChecking=yes", "ForwardAgent=no", "ConnectTimeout=10",
    "ExitOnForwardFailure=no", "StreamLocalBindUnlink=yes", "ServerAliveInterval=10", "ServerAliveCountMax=3"];

/// Ends ssh once its input closes, so that it does not outlive this service however that ends.
/// The words are ssh's alone: a shell that tells of what it ended tells nobody.
const TIED: &str = r#"exec 3<&0; "$@" </dev/null 3<&- & ssh=$!
(read -r end <&3; kill $ssh) 2>/dev/null & tie=$!
wait $ssh 2>/dev/null; code=$?; kill $tie 2>/dev/null; exit $code"#;

/// What the user calls the always-on machine in their own ssh settings, where its port, key and
/// jump hosts are too. Never an option or a word of a shell.
#[derive(PartialEq)]
pub struct Name(String);

impl Name {
    pub(crate) fn parse(name: &str) -> anyhow::Result<Self> {
        let plain = name.chars().all(|c| c.is_ascii_alphanumeric() || "._-@".contains(c));
        ensure!(plain && name.split('@').all(|part| !part.is_empty() && !part.starts_with('-')),
            "ssh must be a name as you give it to ssh, of letters, digits and . _ - @, and not begin with -");
        Ok(Self(name.into()))
    }
}

impl std::fmt::Display for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
}

/// Whether a path can be an end of ssh's `-L`, which reads some characters itself.
pub(crate) fn check_forward(path: &Path) -> anyhow::Result<()> {
    super::check_path(path)?;
    ensure!(!path.to_string_lossy().chars().any(|c| c.is_control() || r":\%$".contains(c)),
        "{} cannot be forwarded by ssh: it holds one of : \\ % $ or a control character", path.display());
    Ok(())
}

struct Running {
    shell: Child,
    /// Closed, it ends ssh.
    tie: ChildStdin,
    reading: JoinHandle<()>,
    last: Arc<Mutex<Option<String>>>,
}

impl Running {
    /// Its last words, once it has ended.
    async fn end(self) -> Option<String> {
        let Self { mut shell, tie, reading, last } = self;
        drop(tie);
        // What ssh started itself may hold the output open for longer.
        let _ = time::timeout(Duration::from_secs(2), async { (shell.wait().await, reading.await) }).await;
        last.lock().unwrap().take()
    }
}

pub(crate) struct Ssh {
    name: Name,
    there: PathBuf,
    pub here: PathBuf,
    running: tokio::sync::Mutex<Option<Running>>,
    /// Each line of ssh's own since a connection last stood: a line is logged once.
    said: Arc<Mutex<HashSet<String>>>,
    greeted: AtomicBool,
}

impl Ssh {
    pub fn new(name: Name, there: PathBuf, data: &Path) -> anyhow::Result<Self> {
        let here = data.join(SOCKET);
        check_forward(&here)?;
        Ok(Self { name, there, here, running: Default::default(), said: Default::default(), greeted: Default::default() })
    }

    /// Before each try of the link's one loop: an ssh that runs with its forward is left as it
    /// is, whatever became of the connection through it; else one is started. An error is ssh's
    /// own reason, and no ssh is left then.
    pub async fn up(&self) -> anyhow::Result<()> {
        let mut running = self.running.lock().await;
        if running.as_mut().is_none_or(|r| !matches!(r.shell.try_wait(), Ok(None))) { *running = Some(self.start()?) }
        let shell = &mut running.as_mut().expect("it was started").shell;
        let listens = async {
            use std::os::unix::fs::FileTypeExt;
            while !std::fs::symlink_metadata(&self.here).is_ok_and(|m| m.file_type().is_socket()) { time::sleep(Duration::from_millis(50)).await }
        };
        let why = tokio::select! {
            biased;
            status = shell.wait() => format!("ssh ended: {}", status?),
            listens = time::timeout(SILENCE, listens) => match listens {
                Ok(()) => return Ok(()),
                Err(_) => format!("ssh made no connection within {} seconds", SILENCE.as_secs()),
            },
        };
        let said = running.take().expect("it was started").end().await;
        anyhow::bail!(said.unwrap_or(why))
    }

    pub async fn end(&self) {
        if let Some(r) = self.running.lock().await.take() { r.end().await; }
    }

    /// The data service took this machine's opening.
    pub fn connected(&self) {
        self.said.lock().unwrap().clear();
        // A terminal that is gone does not end the service.
        if !self.greeted.swap(true, Ordering::Relaxed) { let _ = writeln!(std::io::stdout(), "connected to {}", self.name); }
    }

    fn start(&self) -> anyhow::Result<Running> {
        // One that was killed leaves the file, and the file says that this one listens.
        let _ = std::fs::remove_file(&self.here);
        let mut forward = self.here.clone().into_os_string();
        forward.push(":");
        forward.push(&self.there);
        // `-S none`: with a connection the user shares, ours would hand the forward over and end.
        let mut shell = Command::new("/bin/sh").args(["-c", TIED, "sh", "ssh", "-N", "-S", "none"])
            .args(OPTIONS.iter().flat_map(|o| ["-o", o])).arg("-L").arg(forward).args(["--", &self.name.0])
            .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().context("ssh cannot be started")?;
        let mut lines = BufReader::new(shell.stderr.take().expect("piped")).split(b'\n');
        let (said, last) = (self.said.clone(), Arc::new(Mutex::new(None)));
        let latest = last.clone();
        let reading = tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_segment().await {
                let line: String = String::from_utf8_lossy(&line).chars().filter(|c| !c.is_control()).collect();
                if line.trim().is_empty() { continue }
                if said.lock().unwrap().insert(line.clone()) { tracing::warn!("ssh says: {line}") }
                *latest.lock().unwrap() = Some(line);
            }
        });
        Ok(Running { tie: shell.stdin.take().expect("piped"), shell, reading, last })
    }
}
