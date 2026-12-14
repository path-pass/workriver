//! Both services read the settings in their own directory (services.md 10).
use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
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

/// The settings may be a link. The directory tag asks for O_NOFOLLOW.
/// Check the opened file and bound the read even if the file grows.
pub(crate) fn read_regular(path: &Path, limit: u64, flags: i32) -> anyhow::Result<Vec<u8>> {
    let why = || format!("{} cannot be read", path.display());
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | flags).open(path).with_context(why)?;
    ensure!(file.metadata().with_context(why)?.is_file(), "{} is not a regular file", path.display());
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).with_context(why)?;
    ensure!(bytes.len() as u64 <= limit, "{} is larger than {limit} bytes", path.display());
    Ok(bytes)
}

pub fn read(data: &Path) -> anyhow::Result<Settings> {
    let file = data.join(FILE);
    let bytes = read_regular(&file, 64 * 1024, 0)?;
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

pub fn for_serve(data: &Path) -> anyhow::Result<Settings> {
    let settings = read(data)?;
    let socket = data.join("api.sock");
    ensure!(settings.socket == socket, "{}: socket must be {}", data.join(FILE).display(), socket.display());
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
