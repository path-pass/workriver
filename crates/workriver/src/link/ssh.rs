//! The ssh that brings the data service's socket file to a machine that joined (machines.md 3.2).
//! It is the system's program with the user's own settings, keys and known hosts.
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, ensure};
use tokio::io::{AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::{task::JoinHandle, time};
use workriver_scan::mirror::Far;

use super::wire::SILENCE;

/// The end of the forward here, in the data directory.
pub(crate) const SOCKET: &str = "link.sock";

/// Whatever the user's settings say (the table of machines.md 3.2), for the link and for pushes: ask
/// nothing, take no host key not known, write no file of theirs, lend nothing, run nothing, stay in
/// our hands, and give up on a line that is dead. A forward of their own that cannot be made does not
/// end ours. The first lets an older ssh pass over those it does not have; naming them there would
/// undo the user's own.
const OPTIONS: &str = "IgnoreUnknown=* BatchMode=yes StrictHostKeyChecking=yes VerifyHostKeyDNS=no \
    NoHostAuthenticationForLocalhost=no NoHostAuthenticationForProxyCommand=no CheckHostIP=no UpdateHostKeys=no \
    ForwardAgent=no ForwardX11=no GSSAPIDelegateCredentials=no AddKeysToAgent=no PermitLocalCommand=no \
    ForkAfterAuthentication=no ExitOnForwardFailure=no StreamLocalBindUnlink=no \
    Tunnel=no ConnectTimeout=10 ServerAliveInterval=10 ServerAliveCountMax=3 LogLevel=INFO";
const LINK: &str = "ClearAllForwardings=no";
/// A push is git's command over there and its bytes, and nothing else (machines.md 5.4).
const PUSH: &str = "ClearAllForwardings=yes RequestTTY=no RemoteCommand=none SessionType=default StdinNull=no";

/// Ends ssh once its input closes, so that it does not outlive this service however that ends:
/// asked, and two seconds later made to. The words are ssh's alone: a shell that tells of what it
/// ended tells nobody.
const TIED: &str = r#"exec 3<&0
ssh "$@" </dev/null 3<&- & ssh=$!
(read -r end <&3; kill $ssh; sleep 2; kill -KILL $ssh) 2>/dev/null & tie=$!
wait $ssh 2>/dev/null; code=$?; kill $tie 2>/dev/null; exit $code"#;

/// Of ssh's last line. What it says can be as long as a server likes.
const WORDS: usize = 500;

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

/// Whether git can give a path to the shell over there: some read these inside quotes, and git
/// takes `/~` for a home.
pub(crate) fn takes(path: &str) -> bool { !path.starts_with("/~") && !path.chars().any(|c| c.is_control() || r"'\!".contains(c)) }

fn options(own: &'static str) -> impl Iterator<Item = &'static str> { OPTIONS.split(' ').chain(own.split(' ')) }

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
        // Longer than it gives ssh: then it is not ssh that holds it.
        if time::timeout(Duration::from_secs(5), shell.wait()).await.is_err() { let _ = shell.kill().await; }
        // What ssh started itself may hold the output open for longer.
        let _ = time::timeout(Duration::from_secs(1), reading).await;
        last.lock().unwrap().take()
    }
}

pub(crate) struct Ssh {
    name: Name,
    there: PathBuf,
    pub here: PathBuf,
    running: tokio::sync::Mutex<Option<Running>>,
    greeted: AtomicBool,
}

impl Ssh {
    pub fn new(name: Name, there: PathBuf, data: &Path) -> anyhow::Result<Self> {
        let here = data.join(SOCKET);
        check_forward(&here)?;
        Ok(Self { name, there, here, running: Default::default(), greeted: Default::default() })
    }

    pub fn name(&self) -> String { self.name.to_string() }

    /// For git's pushes, each over a connection of its own.
    pub fn far(&self) -> std::io::Result<Far> {
        let options: String = options(PUSH).map(|o| format!(" -o '{o}'")).collect();
        Far::new(self.name.0.clone(), format!("ssh -S none{options}"))
    }

    /// Before each try of the link's one loop: an ssh that runs with its forward is left as it
    /// is, whatever became of the connection through it; else one is started. An error is ssh's
    /// own reason, and no ssh is left then.
    pub async fn up(&self) -> anyhow::Result<()> {
        let mut running = self.running.lock().await;
        if running.as_mut().is_none_or(|r| !matches!(r.shell.try_wait(), Ok(None))) { *running = Some(self.start()?) }
        let shell = &mut running.as_mut().expect("it was started").shell;
        let listens = async {
            while !std::fs::symlink_metadata(&self.here).is_ok_and(|m| m.file_type().is_socket()) { time::sleep(Duration::from_millis(50)).await }
        };
        let listens = tokio::select! {
            biased;
            status = shell.wait() => Err(format!("ssh ended: {}", status?)),
            listens = time::timeout(SILENCE, listens) => listens.map_err(|_| format!("ssh made no connection within {} seconds", SILENCE.as_secs())),
        };
        let Err(why) = listens else {
            // An ssh before 10.6 lets the user's StreamLocalBindMask win over the command line's.
            let private = std::fs::set_permissions(&self.here, std::fs::Permissions::from_mode(0o600));
            if private.is_err() { running.take().expect("it was started").end().await; }
            return private.with_context(|| format!("{} cannot be given mode 0600", self.here.display()));
        };
        let said = running.take().expect("it was started").end().await;
        anyhow::bail!(said.unwrap_or(why))
    }

    pub async fn end(&self) {
        if let Some(r) = self.running.lock().await.take() { r.end().await; }
    }

    /// The data service took this machine's opening.
    pub fn connected(&self) {
        // A terminal that is gone does not end the service.
        if !self.greeted.swap(true, Ordering::Relaxed) { let _ = writeln!(std::io::stdout(), "connected to {}", self.name); }
    }

    fn start(&self) -> anyhow::Result<Running> {
        // One that was killed leaves its socket, and a socket there says that this one listens.
        match std::fs::symlink_metadata(&self.here) {
            Ok(m) if m.file_type().is_socket() => std::fs::remove_file(&self.here).with_context(|| self.here.display().to_string())?,
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            _ => anyhow::bail!("{} is no socket and is in the way: move it", self.here.display()),
        }
        let mut forward = self.here.clone().into_os_string();
        forward.push(":");
        forward.push(&self.there);
        // `-S none`: with a connection the user shares, ours would hand the forward over and end.
        let mut shell = Command::new("/bin/sh").args(["-c", TIED, "sh", "-N", "-S", "none"])
            .args(options(LINK).flat_map(|o| ["-o", o])).arg("-L").arg(forward).args(["--", &self.name.0])
            .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped())
            // Not the terminal's: a Ctrl-C there ends the service, and its end ends these.
            .process_group(0).spawn().context("ssh cannot be started")?;
        let mut words = BufReader::new(shell.stderr.take().expect("piped"));
        let last = Arc::new(Mutex::new(None));
        let latest = last.clone();
        let reading = tokio::spawn(async move {
            let mut line = Vec::new();
            while let Ok(byte) = words.read_u8().await {
                if byte != b'\n' {
                    if line.len() < WORDS { line.push(byte) }
                    continue
                }
                let said: String = String::from_utf8_lossy(&line).chars().filter(|c| !c.is_control()).collect();
                if !said.trim().is_empty() { *latest.lock().unwrap() = Some(said) }
                line.clear();
            }
        });
        Ok(Running { tie: shell.stdin.take().expect("piped"), shell, reading, last })
    }
}
