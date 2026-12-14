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

// On every exit from the check, including a cut link, end the group and
// the program by pid even if it changed groups. If a signal ends the machine
// service during the check, the program runs until it exits on its own.
struct Group(libc::pid_t);

impl Drop for Group {
    fn drop(&mut self) {
        // The program was started as the leader of its own process group.
        unsafe { libc::killpg(self.0, libc::SIGKILL); }
    }
}

/// Pass the path and one argument without constructing a command line.
/// The system may itself run executable text without a #! line via /bin/sh.
async fn version(harness: &str, path: &Path, search: &str) -> Result<String, VersionError> {
    let mut child = tokio::process::Command::new(path).arg("--version")
        .current_dir("/").env_clear().env("PATH", search)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .process_group(0).kill_on_drop(true).spawn().map_err(|_| Failed)?;
    let group = Group(child.id().unwrap() as libc::pid_t);
    let stdout = child.stdout.take().unwrap();
    let exit = async {
        let status = child.wait().await;
        drop(group);
        status.map_err(|_| Failed)
    };
    // Drain while waiting so even a writer that fills the pipe trips the
    // output bound. A child holding the pipe cannot delay the group kill.
    let read = async {
        let mut bytes = Vec::new();
        stdout.take(4097).read_to_end(&mut bytes).await.map_err(|_| Failed)?;
        if bytes.len() > 4096 { return Err(TooLong) }
        Ok(bytes)
    };
    let run = async { tokio::try_join!(exit, read) };
    let result = tokio::time::timeout(Duration::from_secs(5), run).await.unwrap_or(Err(Timeout));
    if result.is_err() {
        let _ = child.start_kill();
        let _ = child.wait().await;
    }
    let (status, bytes) = result?;
    if !status.success() { return Err(Failed) }
    workriver_sidecar::adapter::version(harness, &bytes).ok_or(NoVersion)
}
