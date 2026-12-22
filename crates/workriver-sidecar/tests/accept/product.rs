//! Each stage uses the product beside the rig, from the same build.
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

pub fn check(bin: &Path, path: &Path, commit: &str) -> Result<String, &'static str> {
    if path != bin.join("workriver") || !path.is_absolute() || path.is_symlink() {
        return Err("unexpected product path");
    }
    if fs::read_to_string(bin.join("commit")).map_err(|_| "missing commit")?.trim() != commit {
        return Err("product and rig commits differ");
    }
    let bytes = fs::read(path).map_err(|_| "missing product")?;
    let digest = sha256(&bytes);
    if fs::read_to_string(bin.join("workriver.sha256")).map_err(|_| "missing digest")?.trim() != format!("{digest}  workriver") {
        return Err("product digest differs");
    }
    Ok(digest)
}

/// Only this stage sees the helper's output or the file. Its own stdout is
/// the write end of the anonymous pipe to the driver.
pub fn handoff(mut helper: std::process::Command, data: &Path, harness: &str, pipe: &mut impl std::io::Write) -> Result<(), &'static str> {
    let out = helper.output().map_err(|_| "could not run preparation")?;
    let inventory = format!("prepared by the rig, not through the product's page: settings, local machine, {harness} program, test teamlead, standing user");
    if !out.status.success() || !String::from_utf8_lossy(&out.stdout).lines().any(|line| line == inventory) {
        return Err("missing starting records");
    }
    let file = data.join("driver");
    let user = fs::read(&file).map_err(|_| "missing prepared user")?;
    fs::remove_file(file).map_err(|_| "cannot remove driver file")?;
    pipe.write_all(&user).map_err(|_| "cannot hand the user to the driver")
}

/// Only the machine writes the settings. The driver needs just the summary.
pub fn claude_settings(harness: &str, live: bool, refused: bool, machine_config: Option<&Path>) -> Option<&'static str> {
    if harness != "claude" || refused {
        return None;
    }
    if let Some(config) = machine_config {
        let allow = ["Bash(workriver brief)", "Bash(workriver chat post:*)"];
        fs::write(config.join("settings.json"), serde_json::json!({"permissions":{"allow":allow}}).to_string()).unwrap();
    }
    Some(if live {
        "As the user decided on 2026-12-22, the rig allows Bash(workriver brief) and Bash(workriver chat post:*) on the acceptance machine only. \
         This round does not show whether Claude Code’s safety check would allow those commands under a real sign-in."
    } else {
        "The stand-in cannot run auto mode’s safety check. The only change to the product’s Claude launch is to allow Bash(workriver brief) and Bash(workriver chat post:*) in the temporary user settings."
    })
}

pub fn ready(session: &serde_json::Value, projects: &serde_json::Value, machines: &serde_json::Value,
    harness: &str, program: &Path) -> bool {
    session["user"] == true && session["version"] == env!("CARGO_PKG_VERSION")
        && machines["this"].is_string() && machines["this"] == session["machine"]["id"]
        && projects["items"].as_array().is_some_and(Vec::is_empty)
        && machines["items"].as_array().is_some_and(|items| matches!(items.as_slice(), [m]
            if m["id"] == machines["this"] && m["state"] == "active"
                && m["harnesses"].as_array().is_some_and(|list| list.iter().any(|h|
                    h["installed"] == true && h["harness"] == harness
                    && h["path"].as_str().map(Path::new) == Some(program)))))
}

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
