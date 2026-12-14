//! O5 and M5. The machine runs the selected programs only at the user's request.
use std::{path::{Path, PathBuf}, process::Stdio, time::Duration};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;
use ts_rs::TS;

#[derive(Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub(crate) enum HarnessRequest {
    Programs(Vec<Program>),
    Confirm(String),
}

#[derive(Clone, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export_to = "wire.ts", optional_fields = nullable)]
pub(crate) struct Program {
    pub harness: String,
    pub path: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export_to = "wire.ts")]
pub(crate) enum VersionError {
    NotFound, NotExecutable, Failed, Timeout, TooLong, NoVersion,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export_to = "wire.ts")]
pub(crate) struct Candidate {
    pub harness: String,
    pub path: Option<String>,
    pub version: Option<String>,
    pub reason: Option<VersionError>,
}

#[derive(Serialize, Deserialize, TS)]
#[ts(export_to = "wire.ts")]
pub(crate) struct Inspection {
    pub machine: String,
    pub request: String,
    pub programs: Vec<Candidate>,
}

use VersionError::*;

impl Program {
    pub fn valid(&self) -> bool {
        workriver_sidecar::adapter::PROGRAMS.contains(&self.harness.as_str()) &&
            self.path.as_ref().is_none_or(|p| Path::new(p).is_absolute() && !p.contains('\0'))
    }

    pub async fn inspect(self, search: &str) -> Candidate {
        use crate::agents::sidecars::executable;
        let path = match self.path {
            Some(path) => Some(PathBuf::from(path)),
            None => std::env::split_paths(search).filter(|p| p.is_absolute())
                .map(|p| p.join(&self.harness)).find(|p| executable(p)),
        };
        let result = match &path {
            None => Err(NotFound),
            Some(p) if !executable(p) => Err(NotExecutable),
            Some(p) => version(&self.harness, p, search).await,
        };
        let (version, reason) = match result {
            Ok(v) => (Some(v), None),
            Err(e) => (None, Some(e)),
        };
        Candidate { harness: self.harness, path: path.map(|p| p.to_string_lossy().into_owned()), version, reason }
    }
}

/// Only stdout, up to 4 KiB. Never pass the login shell a path to interpret.
async fn version(harness: &str, path: &Path, search: &str) -> Result<String, VersionError> {
    let mut child = tokio::process::Command::new(path).arg("--version")
        .current_dir("/").env_clear().env("PATH", search)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .kill_on_drop(true).spawn().map_err(|_| Failed)?;
    let read = async {
        let mut bytes = Vec::new();
        child.stdout.take().unwrap().take(4097).read_to_end(&mut bytes).await.map_err(|_| Failed)?;
        if bytes.len() > 4096 { return Err(TooLong) }
        if !child.wait().await.map_err(|_| Failed)?.success() { return Err(Failed) }
        workriver_sidecar::adapter::version(harness, &bytes).ok_or(NoVersion)
    };
    let result = tokio::time::timeout(Duration::from_secs(5), read).await.unwrap_or(Err(Timeout));
    if matches!(result, Err(Timeout | TooLong | Failed)) { let _ = child.kill().await; }
    result
}
