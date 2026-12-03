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
}

impl HarnessFile {
    /// The file in `dir`; none if it is not there or cannot be read.
    pub fn read(dir: &Path) -> Option<HarnessFile> {
        HarnessFile::read_checked(dir).ok().flatten()
    }

    /// The file in `dir`: none when it is not there; why, when it is there and cannot be
    /// read or makes no sense (no evidence of anything, sidecar.md 2.6).
    pub fn read_checked(dir: &Path) -> Result<Option<HarnessFile>, String> {
        let bytes = match std::fs::read(dir.join(HARNESS_FILE)) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("{HARNESS_FILE} cannot be read: {e}")),
        };
        serde_json::from_slice(&bytes).map(Some).map_err(|e| format!("{HARNESS_FILE} makes no sense: {e}"))
    }
}
