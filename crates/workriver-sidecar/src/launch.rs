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
    pub approvals: String,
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

impl Launch {
    pub fn read(dir: &Path) -> Result<Launch, String> {
        let bytes = std::fs::read(dir.join(LAUNCH_FILE)).map_err(|e| format!("cannot read {LAUNCH_FILE}: {e}"))?;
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
        use std::io::Read as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let file = match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW).open(dir.join(HARNESS_FILE)) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("{HARNESS_FILE} cannot be opened: {e}")),
        };
        let meta = file.metadata().map_err(|e| format!("{HARNESS_FILE} cannot be read: {e}"))?;
        if !meta.is_file() {
            return Err(format!("{HARNESS_FILE} is not a regular file"));
        }
        if meta.len() > HARNESS_MOST {
            return Err(format!("{HARNESS_FILE} is {} bytes, more than such a file holds", meta.len()));
        }
        let mut bytes = Vec::new();
        file.take(HARNESS_MOST + 1).read_to_end(&mut bytes).map_err(|e| format!("{HARNESS_FILE} cannot be read: {e}"))?;
        if bytes.len() as u64 > HARNESS_MOST {
            return Err(format!("{HARNESS_FILE} grew past what such a file holds"));
        }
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
