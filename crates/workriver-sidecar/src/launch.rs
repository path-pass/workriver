//! `launch.json`, what the daemon writes in the instance directory before it starts the
//! sidecar (sidecar.md 2.2). No secret is in it: the tokens come in the environment.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The sidecar's token, for its connection only (2.2). **[two-way]**: daemon and sidecar
/// are one binary at a spawn.
pub const SIDECAR_TOKEN: &str = "WORKRIVER_SIDECAR_TOKEN";
/// The agent's token, for the sidecar to hand on to the harness as `WORKRIVER_TOKEN`.
pub const AGENT_TOKEN: &str = "WORKRIVER_AGENT_TOKEN";
/// The marker every process of a launch carries (6.2). **[one-way]**.
pub const MARKER: &str = "WORKRIVER_AGENT";
/// What the agent's command line reads (2.4). **[one-way]**.
pub const TOKEN: &str = "WORKRIVER_TOKEN";
pub const HOME: &str = "WORKRIVER_HOME";
pub const PORT: &str = "WORKRIVER_PORT";
/// The user's variable, never passed to a harness (2.4).
pub const USER: &str = "WORKRIVER_USER";

/// `launch.json` (2.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launch {
    pub protocol: u32,
    pub agent: String,
    pub generation: u32,
    pub role: String,
    pub name: String,
    pub harness: String,
    pub harness_path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub dir: PathBuf,
    /// The harness's session to resume (`agent.session`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<String>,
    /// `ws://127.0.0.1:<port>/api/sidecar`.
    pub daemon: String,
    pub home: PathBuf,
    /// **Not changed while an agent runs** (2.2).
    pub port: u16,
    /// The login shell's PATH (2.1).
    pub path: String,
    /// `<agent id>/<generation>/<tag>` (6.2).
    pub marker: String,
    /// The guide this binary gives a session: none, nothing is given and no row has one
    /// (5.1; 14.1.3, commit 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guide: Option<Guide>,
}

/// A guide: its text, and the hash rows name it by.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guide {
    pub hash: String,
    pub text: String,
}

/// The instance directory's files, by name **[one-way]** (11).
pub const LAUNCH_FILE: &str = "launch.json";
pub const HARNESS_FILE: &str = "harness.json";
pub const LOCK_FILE: &str = "lock";
pub const OUTPUT_FILE: &str = "output.sqlite";

/// One MiB for the whole launch, including the start guide's text and the login PATH.
pub const LAUNCH_MOST: u64 = 1024 * 1024;

/// Read without waiting. Only the settings follow links. Check the opened file,
/// then read at most one byte past the bound in case it grew. Only a missing name is
/// None. The lock's reader checks its deadline before each operation.
pub fn read_file(path: &Path, most: u64, follow: bool, check: impl Fn() -> Result<(), String>) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    check()?;
    let flags = libc::O_NONBLOCK | if follow { 0 } else { libc::O_NOFOLLOW };
    let file = match std::fs::OpenOptions::new().read(true).custom_flags(flags).open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot be opened: {e}")),
    };
    check()?;
    let meta = file.metadata().map_err(|e| format!("cannot be read: {e}"))?;
    if !meta.is_file() {
        return Err("is not a regular file".into());
    }
    if meta.len() > most {
        return Err(format!("is {} bytes, more than the limit of {most}", meta.len()));
    }
    check()?;
    let mut bytes = Vec::new();
    file.take(most + 1).read_to_end(&mut bytes).map_err(|e| format!("cannot be read: {e}"))?;
    if bytes.len() as u64 > most {
        return Err(format!("grew past the limit of {most} bytes"));
    }
    Ok(Some(bytes))
}

impl Launch {
    pub fn read(dir: &Path) -> Result<Launch, String> {
        let bytes = read_file(&dir.join(LAUNCH_FILE), LAUNCH_MOST, false, || Ok(())).map_err(|e| format!("{LAUNCH_FILE} {e}"))?.ok_or_else(|| format!("{LAUNCH_FILE} is missing"))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("cannot read {LAUNCH_FILE}: {e}"))
    }
}

/// `harness.json` is a few numbers: one larger than this is not read.
pub const HARNESS_MOST: u64 = 64 * 1024;

/// `harness.json` (2.4, D3 **[one-way]**): with `generation` alone, "a harness of this
/// generation is being started"; then also the process. `start` is
/// [`crate::process::start`]'s, and is compared only through it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessFile {
    pub generation: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pgid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sid: Option<u32>,
    /// The system's name for this run of the machine (2.4; 6.0, A3), a text compared whole;
    /// absent when it could not be read, and then the record is not whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot: Option<String>,
}

impl HarnessFile {
    /// The file in `dir`; none if it is not there or cannot be read.
    pub fn read(dir: &Path) -> Option<HarnessFile> {
        HarnessFile::read_checked(dir).ok().flatten()
    }

    /// The file in `dir`: none when it is not there; why, when it is there and cannot be
    /// read or makes no sense (no evidence of anything, sidecar.md 2.6). Never a wait: it is
    /// opened without blocking and without following a link, and read only when what was
    /// opened is a regular file of at most [`HARNESS_MOST`] bytes.
    pub fn read_checked(dir: &Path) -> Result<Option<HarnessFile>, String> {
        let Some(bytes) = read_file(&dir.join(HARNESS_FILE), HARNESS_MOST, false, || Ok(())).map_err(|e| format!("{HARNESS_FILE} {e}"))? else {
            return Ok(None);
        };
        serde_json::from_slice(&bytes).map(Some).map_err(|e| format!("{HARNESS_FILE} makes no sense: {e}"))
    }

    /// The record of a harness about to be started: its generation alone, no identity (2.4).
    pub fn before_start(&self) -> bool {
        self.pid.is_none() && self.start.is_none() && self.pgid.is_none() && self.sid.is_none() && self.boot.is_none()
    }

    /// The process the record identifies, when it is whole: `pid`, `start`, `pgid`, `sid`
    /// and `boot` all there, and `start` not the 0 an older sidecar wrote for a start it could
    /// not read. Anything less identifies nothing (2.6); it is compared only under its boot.
    pub fn identity(&self) -> Option<crate::process::Identity> {
        match (self.pid, self.start, self.pgid, self.sid, &self.boot) {
            (Some(pid), Some(start), Some(_), Some(_), Some(boot)) if start != 0 => Some(crate::process::Identity { pid, start, boot: boot.clone() }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::OpenOptionsExt;

    fn launch(dir: &Path) -> Launch {
        crate::testing::launch(1, Path::new("fake"), "", dir)
    }

    #[test]
    fn a_launch_does_not_wait_for_a_fifo_writer() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let path = dir.join(LAUNCH_FILE);
        assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
        std::thread::scope(|s| {
            let (send, recv) = std::sync::mpsc::channel();
            s.spawn(move || send.send(Launch::read(dir)).unwrap());
            // A watchdog only: release a regressed blocking open before joining the thread.
            let result = recv.recv_timeout(std::time::Duration::from_secs(5));
            if result.is_err() {
                let _release = std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(&path).unwrap();
                std::fs::remove_file(&path).unwrap();
            }
            assert!(result.expect("waited for a writer").is_err());
        });
    }

    #[test]
    fn a_launch_is_never_read_through_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("other");
        std::fs::write(&file, serde_json::to_vec(&launch(tmp.path())).unwrap()).unwrap();
        std::os::unix::fs::symlink(file, tmp.path().join(LAUNCH_FILE)).unwrap();
        assert!(Launch::read(tmp.path()).is_err());
    }

    #[test]
    fn a_launch_can_hold_a_guide_but_is_bounded() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(LAUNCH_FILE);
        let mut l = launch(tmp.path());
        l.guide = Some(Guide { hash: "guide".into(), text: "x".repeat(256 * 1024) });
        let mut bytes = serde_json::to_vec(&l).unwrap();
        bytes.resize(1024 * 1024, b' ');
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(Launch::read(tmp.path()).unwrap(), l);
        bytes.push(b' ');
        std::fs::write(&path, &bytes).unwrap();
        assert!(Launch::read(tmp.path()).is_err());
    }
}
