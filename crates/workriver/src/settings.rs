//! Both services read the settings in their own directory (services.md 10).
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use serde_json::Value;

use crate::ids::MachineId;

pub const FILE: &str = "workriver.json";

pub struct Settings {
    pub machine_id: MachineId,
    pub machine_name: String,
    pub socket: PathBuf,
    pub page_port: u16,
}

/// A struct lets serde name missing and repeated fields. Check values
/// by name too, so a type error also says which setting to change.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    machine_id: Value,
    machine_name: Value,
    socket: Value,
    page_port: Value,
}

pub fn read(data: &Path) -> anyhow::Result<Settings> {
    let file = data.join(FILE);
    let bytes = std::fs::read(&file).with_context(|| format!("{} cannot be read", file.display()))?;
    parse(&bytes).with_context(|| file.display().to_string())
}

fn parse(bytes: &[u8]) -> anyhow::Result<Settings> {
    let f: Fields = serde_json::from_slice(bytes)?;
    let machine_id = f.machine_id.as_str().and_then(|s| MachineId::parse(s).ok())
        .context("machine_id must be a lower-case UUID")?;
    let machine_name = f.machine_name.as_str().filter(|s| !s.trim().is_empty())
        .context("machine_name must be a nonempty string")?.to_owned();
    let socket = f.socket.as_str().map(PathBuf::from).filter(|p| p.is_absolute())
        .context("socket must be an absolute path")?;
    crate::link::check_path(&socket).context("socket")?;
    let page_port = f.page_port.as_u64().and_then(|n| u16::try_from(n).ok())
        .context("page_port must be an integer from 0 to 65535")?;
    Ok(Settings { machine_id, machine_name, socket, page_port })
}

pub fn for_serve(data: &Path) -> anyhow::Result<Settings> {
    let settings = read(data)?;
    let socket = data.join("api.sock");
    ensure!(settings.socket == socket, "{}: socket must be {}", data.join(FILE).display(), socket.display());
    Ok(settings)
}
