//! Init writes the settings once. Both services read them (services.md 10).
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use serde_json::Value;

use crate::ids::MachineId;

pub const FILE: &str = "workriver.json";
pub const PAGE_PORT: u16 = 47820;
pub(crate) const INIT_HINT: &str = "run `workriver init --data DIR --name NAME` once";
const MAX_BYTES: u64 = 64 * 1024;

/// Single quotes also prevent history expansion in an interactive shell.
pub fn serve_command(dir: &Path) -> String {
    format!("workriver serve --data '{}'", dir.to_string_lossy().replace('\'', "'\\''"))
}

/// The socket keeps the spelling serve will compare. Only the checked
/// directory is used to publish the file.
pub fn init(given: &Path, name: &str, page_port: u16) -> anyhow::Result<PathBuf> {
    let socket = given.join("api.sock");
    let bytes = serde_json::to_vec_pretty(&serde_json::json!({
        "machine_id": workriver_unit::new_id(),
        "machine_name": name,
        "socket": socket.to_str().context("socket must be a UTF-8 path")?,
        "page_port": page_port,
    }))?;
    ensure!(bytes.len() as u64 <= MAX_BYTES, "{FILE} exceeds the limit of {MAX_BYTES} bytes");
    parse(&bytes)?;
    let data = crate::node::checked_data_dir(given, true)?;
    let file = data.path().join(FILE);
    let mut tmp = tempfile::NamedTempFile::new_in(data.path()).with_context(|| file.display().to_string())?;
    tmp.write_all(&bytes).with_context(|| file.display().to_string())?;
    tmp.as_file().sync_all()?;
    if let Err(e) = tmp.persist_noclobber(&file) {
        if e.error.kind() == ErrorKind::AlreadyExists {
            anyhow::bail!("{} exists: start `workriver serve --data DIR`", file.display());
        }
        return Err(e.error).with_context(|| file.display().to_string());
    }
    std::fs::File::open(data.path())?.sync_all()?;
    Ok(file)
}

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
    let bytes = workriver_sidecar::launch::read_file(&file, MAX_BYTES, true, || Ok(()))
        .map_err(|why| anyhow::anyhow!("{} {why}", file.display()))?
        .with_context(|| format!("{} cannot be read: file not found; {INIT_HINT}", file.display()))?;
    parse(&bytes).with_context(|| file.display().to_string())
}

fn parse(bytes: &[u8]) -> anyhow::Result<Settings> {
    // serde also accepts a struct as a positional array.
    ensure!(bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'), "expected a JSON object");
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

pub fn for_serve(data: &Path, socket_dir: &Path) -> anyhow::Result<Settings> {
    let settings = read(data)?;
    let socket = socket_dir.join("api.sock");
    if settings.socket != socket {
        let dir = settings.socket.parent().context("socket has no parent directory")?;
        anyhow::bail!("{} was written by init for socket {}: start with `{}`",
            data.join(FILE).display(), settings.socket.display(), serve_command(dir));
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_named_object_with_one_of_each_setting() {
        let id = "01939f5a-0000-7000-8000-00000000c0de";
        let valid = format!(r#""machine_id":"{id}","machine_name":"host","socket":"/tmp/api.sock","page_port":0"#);
        assert!(super::parse(format!("{{{valid}}}").as_bytes()).is_ok());
        for wrong in [
            format!(r#"{{{valid},"page_port":1}}"#),
            format!(r#"{{{valid},"extra":true}}"#),
            format!(r#"["{id}","host","/tmp/api.sock",0]"#),
        ] {
            assert!(super::parse(wrong.as_bytes()).is_err(), "{wrong}");
        }
    }
}
