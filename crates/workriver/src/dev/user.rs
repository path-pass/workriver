//! The development daemon's public address and start tag for status.
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use anyhow::Context;

/// The daemon's address, written once it listens: what `status` reads. It holds no
/// credential. A start removes the one an earlier start left before it does anything else
/// under the directory's lock ([`forget_earlier_start`]), and writes its own whole, at once.
pub fn serving_file(data: &Path) -> PathBuf {
    data.join("serving")
}

/// What a start does first under `data`'s lock (client.md 3: a start's record is invalid until
/// that start writes it): the address file an earlier start left is removed, so that until this
/// start writes its own, `status` says a daemon is starting and names no port and no tag, never
/// the earlier one's. Called only by the holder of the lock.
pub fn forget_earlier_start(data: &Path) -> anyhow::Result<()> {
    let file = serving_file(data);
    match std::fs::remove_file(&file) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("{} cannot be removed", file.display())),
    }
}

/// Writes this start's address file, whole: its port and its tag, put in place at once, so that
/// `status` reads all of it or none.
pub fn write_serving(data: &Path, port: u16, tag: &str) -> anyhow::Result<()> {
    let file = serving_file(data);
    let part = file.with_extension("new");
    let _ = std::fs::remove_file(&part);
    let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&part).with_context(|| format!("{} cannot be written", part.display()))?;
    f.write_all(format!("{port}\n{tag}\n").as_bytes())?;
    std::fs::rename(&part, &file).with_context(|| format!("{} cannot be put in place", file.display()))
}

/// What `data` says of its daemon.
#[derive(Debug, PartialEq, Eq)]
pub enum Daemon {
    /// None holds the directory's lock.
    None,
    /// One holds it and has not written its address yet: it does not serve yet.
    Starting,
    /// One serves on `port`; `tag` is its start's, when the file holds one.
    Serving { port: u16, tag: Option<String> },
}

/// What `data` says of its daemon: the directory marked held (`super::Held`, probed with a
/// shared lock on the directory itself: never the lock a start claims), and the address file
/// its start wrote.
pub fn daemon(data: &Path) -> anyhow::Result<Daemon> {
    let held = match std::fs::File::open(data) {
        Ok(f) => match f.try_lock_shared() {
            Ok(()) => false,
            Err(std::fs::TryLockError::WouldBlock) => true,
            Err(std::fs::TryLockError::Error(e)) => return Err(e).with_context(|| format!("{} cannot be read", data.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e).with_context(|| format!("{} cannot be read", data.display())),
    };
    if !held {
        return Ok(Daemon::None);
    }
    let file = serving_file(data);
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Daemon::Starting),
        Err(e) => return Err(e).with_context(|| format!("{} cannot be read", file.display())),
    };
    let mut lines = text.lines();
    let port = lines.next().unwrap_or_default().trim().parse().with_context(|| format!("{} does not hold a port", file.display()))?;
    Ok(Daemon::Serving { port, tag: lines.next().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) })
}

/// Whether `shown` (a listener's answer, hex) is this start's proof for `port` and `nonce`:

/// The address and public tag of the start that holds this directory.
pub fn status(data: &Path) -> anyhow::Result<serde_json::Value> {
    let d = daemon(data)?;
    let (port, instance) = match &d {
        Daemon::Serving { port, tag } => (Some(*port), tag.clone()),
        Daemon::None | Daemon::Starting => (None, None),
    };
    Ok(serde_json::json!({
        "serving": port.is_some(),
        "starting": d == Daemon::Starting,
        "address": port.map(|p| format!("http://127.0.0.1:{p}/")),
        "instance": instance,
    }))
}
