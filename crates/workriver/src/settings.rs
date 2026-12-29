//! Init writes the settings once. Both services read them (services.md 10).
//! A machine that joined over ssh has three of its own (machines.md 4).
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use serde_json::Value;

use crate::ids::MachineId;
use crate::link::ssh;

pub const FILE: &str = "workriver.json";
pub const PAGE_PORT: u16 = 47820;
pub(crate) const INIT_HINT: &str = "run `workriver init --data DIR --name NAME` once";
const MAX_BYTES: u64 = 64 * 1024;

/// Single quotes also prevent history expansion in an interactive shell.
pub fn command(role: &str, dir: &Path) -> String {
    format!("workriver {role} --data '{}'", dir.to_string_lossy().replace('\'', "'\\''"))
}

/// The installer's package a program is in: `dir/version`, with its `install.sh`
/// (packaging/install.sh). The page builds the commands that take it to other machines.
#[derive(Clone, Debug, PartialEq, serde::Serialize, ts_rs::TS)]
#[ts(export_to = "wire.ts")]
pub struct Package {
    pub dir: String,
    pub version: String,
}

/// A folder as install.sh takes it, so that it can go into a command as it is.
pub(crate) fn plain(dir: &Path) -> Option<&str> {
    dir.to_str().filter(|d| d.starts_with('/') && d.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b)))
}

/// None for a program that was not installed, as in development, and for a folder the installer
/// would refuse.
pub(crate) fn package(program: &Path) -> Option<Package> {
    let program = program.canonicalize().ok()?;
    let root = program.parent()?.parent()?;
    let (dir, version) = (plain(root.parent()?)?, root.file_name()?.to_str()?);
    (version == env!("CARGO_PKG_VERSION") && root.join("install.sh").is_file())
        .then(|| Package { dir: dir.into(), version: version.into() })
}

/// The socket keeps the spelling serve will compare. Only the checked
/// directory is used to publish the file.
pub fn init(given: &Path, name: &str, page_port: u16) -> anyhow::Result<PathBuf> {
    let socket = given.join("api.sock");
    let (file, new) = publish(given, &serde_json::json!({
        "machine_id": workriver_unit::new_id(),
        "machine_name": name,
        "socket": socket.to_str().context("socket must be a UTF-8 path")?,
        "page_port": page_port,
    }))?;
    let role = if matches!(self::file(given), Ok(File::Joined(_))) { "machine" } else { "serve" };
    ensure!(new, "{} exists: start `workriver {role} --data DIR`", file.display());
    Ok(file)
}

/// Joins the workriver whose page gave `page`, by the name the user gives ssh for its machine.
/// The file, and whether it was written now: an installer may run this again.
pub fn join(given: &Path, ssh: &str, page: &str) -> anyhow::Result<(PathBuf, bool)> {
    let page: Page = object(page.as_bytes()).context("--join takes the JSON object the page gives")?;
    let value = serde_json::json!({"machine_id": page.machine_id, "socket": page.socket, "ssh": ssh});
    let real = given.parent().and_then(|p| p.canonicalize().ok()).zip(given.file_name()).map(|(p, name)| p.join(name));
    ssh::check_forward(&real.as_deref().unwrap_or(given).join(ssh::SOCKET))?;
    let (file, new) = publish(given, &value)?;
    if !new {
        let same = matches!((self::file(given), parse(&serde_json::to_vec(&value)?)?), (Ok(File::Joined(old)), File::Joined(new)) if old == new);
        ensure!(same, "{} exists and says something else: nothing was changed. Correct it by hand, or remove it and run this again", file.display());
    }
    Ok((file, new))
}

/// The one writer of the file. False when there is one: it is never replaced.
fn publish(given: &Path, value: &Value) -> anyhow::Result<(PathBuf, bool)> {
    let bytes = serde_json::to_vec_pretty(value)?;
    ensure!(bytes.len() as u64 <= MAX_BYTES, "{FILE} exceeds the limit of {MAX_BYTES} bytes");
    parse(&bytes)?;
    let data = crate::node::checked_data_dir(given, true)?;
    let file = data.path().join(FILE);
    let mut tmp = tempfile::NamedTempFile::new_in(data.path()).with_context(|| file.display().to_string())?;
    tmp.write_all(&bytes).with_context(|| file.display().to_string())?;
    tmp.as_file().sync_all()?;
    if let Err(e) = tmp.persist_noclobber(&file) {
        if e.error.kind() == ErrorKind::AlreadyExists { return Ok((file, false)) }
        return Err(e.error).with_context(|| file.display().to_string());
    }
    std::fs::File::open(data.path())?.sync_all()?;
    Ok((file, true))
}

pub enum File {
    Own(Settings),
    Joined(Joined),
}

/// A machine that joined: the always-on machine has everything else (machines.md 4).
#[derive(PartialEq)]
pub struct Joined {
    pub machine_id: MachineId,
    /// On the always-on machine.
    pub socket: PathBuf,
    pub ssh: ssh::Name,
}

pub struct Settings {
    pub machine_id: MachineId,
    pub machine_name: String,
    pub socket: PathBuf,
    pub page_port: u16,
    /// Where the data service keeps the copies of the code, when not beside its database. The
    /// user's own directory: never made, and never needed to start (machines.md 5.8).
    pub mirrors: Option<PathBuf>,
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
    #[serde(default, deserialize_with = "given")]
    mirrors: Option<Value>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct JoinedFields {
    machine_id: Value,
    socket: Value,
    ssh: Value,
}

/// The two settings the page gives.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    machine_id: Value,
    socket: Value,
}

/// A field that may be left out, and is refused as `null`.
fn given<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    serde::Deserialize::deserialize(d).map(Some)
}

pub fn file(data: &Path) -> anyhow::Result<File> {
    let file = data.join(FILE);
    let bytes = workriver_sidecar::launch::read_file(&file, MAX_BYTES, true, || Ok(()))
        .map_err(|why| anyhow::anyhow!("{} {why}", file.display()))?
        .with_context(|| format!("{} cannot be read: file not found; {INIT_HINT}", file.display()))?;
    parse(&bytes).with_context(|| file.display().to_string())
}

pub fn read(data: &Path) -> anyhow::Result<Settings> {
    match file(data)? {
        File::Own(settings) => Ok(settings),
        File::Joined(j) => anyhow::bail!("{}: this machine joined `{}`, and the data service runs there: start with `{}`",
            data.join(FILE).display(), j.ssh, command("machine", data)),
    }
}

/// serde also accepts a struct as a positional array.
fn object<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> anyhow::Result<T> {
    ensure!(bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'), "expected a JSON object");
    Ok(serde_json::from_slice(bytes)?)
}

fn parse(bytes: &[u8]) -> anyhow::Result<File> {
    let id = |v: Value| v.as_str().and_then(|s| MachineId::parse(s).ok()).context("machine_id must be a lower-case UUID");
    let socket = |v: Value| v.as_str().map(PathBuf::from).filter(|p| p.is_absolute()).context("socket must be an absolute path");
    // Its ssh name says which of the two files it is.
    if object::<serde_json::Map<String, Value>>(bytes)?.contains_key("ssh") {
        let f: JoinedFields = object(bytes)?;
        let joined = Joined { machine_id: id(f.machine_id)?, socket: socket(f.socket)?, ssh: ssh::Name::parse(f.ssh.as_str().unwrap_or_default())? };
        ssh::check_forward(&joined.socket).context("socket")?;
        return Ok(File::Joined(joined));
    }
    let f: Fields = object(bytes)?;
    let machine_id = id(f.machine_id)?;
    let machine_name = f.machine_name.as_str().filter(|s| !s.trim().is_empty())
        .context("machine_name must be a nonempty string")?.to_owned();
    let socket = socket(f.socket)?;
    crate::link::check_path(&socket).context("socket")?;
    let page_port = f.page_port.as_u64().and_then(|n| u16::try_from(n).ok())
        .context("page_port must be an integer from 0 to 65535")?;
    let mirrors = f.mirrors.map(|v| v.as_str().map(PathBuf::from).filter(|p| p.is_absolute())
        .context("mirrors must be an absolute path")).transpose()?;
    Ok(File::Own(Settings { machine_id, machine_name, socket, page_port, mirrors }))
}

pub fn for_serve(data: &Path, socket_dir: &Path) -> anyhow::Result<Settings> {
    let settings = read(data)?;
    let socket = socket_dir.join("api.sock");
    if settings.socket != socket {
        let dir = settings.socket.parent().context("socket has no parent directory")?;
        anyhow::bail!("{} was written by init for socket {}: start with `{}`",
            data.join(FILE).display(), settings.socket.display(), command("serve", dir));
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_package_is_a_version_s_folder_with_its_installer() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let put = |dir: &str, version: &str| {
            let build = root.join(dir).join(version).join("linux-arm64");
            std::fs::create_dir_all(&build).unwrap();
            std::fs::write(build.join("workriver"), "").unwrap();
            std::fs::write(build.join("../install.sh"), "").unwrap();
            build.join("workriver")
        };
        let ours = env!("CARGO_PKG_VERSION");
        let program = put("home", ours);
        let found = super::Package { dir: root.join("home").to_str().unwrap().into(), version: ours.into() };
        assert_eq!(super::package(&program), Some(found.clone()));
        // The link the installer moves.
        std::os::unix::fs::symlink(program.parent().unwrap(), root.join("bin")).unwrap();
        assert_eq!(super::package(&root.join("bin/workriver")), Some(found));
        for (dir, version) in [("home", "0.0.0-other"), ("a b", ours), ("a'b", ours), ("a$b", ours)] {
            assert_eq!(super::package(&put(dir, version)), None, "{dir}/{version}");
        }
        std::fs::remove_file(root.join("home").join(ours).join("install.sh")).unwrap();
        assert_eq!(super::package(&program), None);
    }

    #[test]
    fn only_a_named_object_with_one_of_each_setting() {
        let id = "01939f5a-0000-7000-8000-00000000c0de";
        let valid = format!(r#""machine_id":"{id}","machine_name":"host","socket":"/tmp/api.sock","page_port":0"#);
        assert!(super::parse(format!("{{{valid}}}").as_bytes()).is_ok());
        for wrong in [
            format!(r#"{{{valid},"page_port":1}}"#),
            format!(r#"{{{valid},"extra":true}}"#),
            format!(r#"{{{valid},"mirrors":"copies"}}"#),
            format!(r#"{{{valid},"mirrors":""}}"#),
            format!(r#"{{{valid},"mirrors":null}}"#),
            format!(r#"{{{valid},"mirrors":true}}"#),
            format!(r#"{{{valid},"mirrors":"/a","mirrors":"/b"}}"#),
            format!(r#"["{id}","host","/tmp/api.sock",0]"#),
        ] {
            assert!(super::parse(wrong.as_bytes()).is_err(), "{wrong}");
        }
        // Not looked for: a disk that is away stops neither service (machines.md 5.8).
        let mirrors = |line: &str| match super::parse(format!("{{{valid}{line}}}").as_bytes()) { Ok(super::File::Own(s)) => s.mirrors, _ => panic!("{line}") };
        assert_eq!(mirrors(""), None);
        assert_eq!(mirrors(r#","mirrors":"/Volumes/away/copies""#), Some("/Volumes/away/copies".into()));
    }
}
