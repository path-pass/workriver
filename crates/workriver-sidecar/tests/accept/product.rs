//! Each stage uses the product beside the rig, from the same build.
use serde_json::{Value, json};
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

/// The anonymous pipe to the driver is the only place the setup password goes.
pub fn password() -> String {
    uuid::Uuid::now_v7().to_string()
}

pub fn handoff(mut init: std::process::Command, data: &Path, pipe: &mut impl std::io::Write) -> Result<(), &'static str> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(data).map_err(|_| "expected a fresh run")?;
    let out = init.output().map_err(|_| "could not run workriver init")?;
    if !out.status.success() { return Err("workriver init failed"); }
    if !matches!(data.join("driver").try_exists(), Ok(false)) {
        return Err("unexpected driver file");
    }
    pipe.write_all(password().as_bytes()).map_err(|_| "cannot hand the password to the driver")
}

/// Only the machine writes the settings. The driver needs just the summary.
pub fn claude_settings(harness: &str, live: bool, model: &str, machine_config: Option<&Path>) -> Option<&'static str> {
    if harness != "claude" {
        return None;
    }
    if let Some(config) = machine_config {
        let mut settings = serde_json::json!({"model":model});
        if !live {
            let ask = crate::path_script::ask(config.parent().unwrap(), model);
            settings["permissions"] = serde_json::json!({"ask":ask});
        }
        fs::write(config.join("settings.json"), settings.to_string()).unwrap();
    }
    Some(if live {
        "The path sets the default model for every member of the team."
    } else {
        "The stand-in cannot serve /api/hello, so the rehearsal disables updates, telemetry and nonessential traffic. It uses ask rules for the scripted commands. It tests the driver, verdict and Claude adapter approval cards, not the automatic check."
    })
}

pub fn inspect(machine: &str, harness: &str, program: &Path,
    mut post: impl FnMut(&str, &Value) -> Result<(u16, Value), String>) -> Result<Value, String> {
    let route = format!("/api/machines/{machine}/harnesses");
    let (status, found) = post(&route, &json!({"programs":[{"harness":harness,"path":program}]}))?;
    if status != 200 || found["machine"] != machine || !found["request"].is_string()
        || !matches!(found["programs"].as_array().map(Vec::as_slice), Some([p])
            if p["harness"] == harness && p["path"] == json!(program) && p["version"].as_str().is_some_and(|v| !v.is_empty()) && p["reason"].is_null())
    {
        return Err(format!("checking {harness}: {status} {found}"));
    }
    Ok(found)
}

pub fn add_harness(machine: &str, harness: &str, program: &Path,
    mut post: impl FnMut(&str, &Value) -> Result<(u16, Value), String>) -> Result<Value, String> {
    let found = inspect(machine, harness, program, &mut post)?;
    let (status, answer) = post(&format!("/api/machines/{machine}/harnesses"), &json!({"confirm":found["request"]}))?;
    if status != 200 || answer != "added" {
        return Err(format!("confirming {harness}: {status} {answer}"));
    }
    Ok(found)
}

pub fn ready(session: &serde_json::Value, projects: &serde_json::Value, machines: &serde_json::Value,
    harness: &str, program: &Path) -> bool {
    session["user"] == true && session["version"] == env!("CARGO_PKG_VERSION")
        && machines["this"].is_string() && machines["this"] == session["machine"]["id"]
        && projects["items"].as_array().is_some_and(Vec::is_empty)
        && machines["items"].as_array().is_some_and(|items| matches!(items.as_slice(), [m]
            if m["id"] == machines["this"] && m["state"] == "active"
                && m["harnesses"].as_array().is_some_and(|list| matches!(list.as_slice(), [h] if
                    h["installed"] == true && h["harness"] == harness
                    && h["path"].as_str().map(Path::new) == Some(program)))))
}

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
