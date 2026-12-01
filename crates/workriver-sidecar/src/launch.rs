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

impl Launch {
    pub fn read(dir: &Path) -> Result<Launch, String> {
        let bytes = std::fs::read(dir.join("launch.json")).map_err(|e| format!("cannot read launch.json: {e}"))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("cannot read launch.json: {e}"))
    }
}
