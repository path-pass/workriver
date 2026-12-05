//! The development build (page.md 21.3, A0), behind the feature `dev`: what the executable
//! `workriver-next` runs. `serve` puts `node` together with the real runtime and the fake
//! harness as its only harness; `seed` writes a profile of made-up data through the owners'
//! functions. Nothing of the product names this module.

pub mod clock;
pub mod seed;
pub mod serve;
pub mod stand;
pub mod user;

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::Context;
use workriver_store::rusqlite;
use workriver_store::{Schema, Version};

use crate::agents::sidecars::{self, Bounds};
use crate::ids::MachineId;
use crate::node;

/// The node's schema with the stand-ins' tables: what `serve`, `seed` and the tests open
/// (`node::schema`'s modules, and `stand::v1` in the same step).
pub fn schema() -> Schema {
    fn v1(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
        node::v1(conn)?;
        stand::v1(conn)
    }
    Schema::new(vec![Version { tables: node::tables(), step: v1 }])
        .and_then(|s| s.with_part(workriver_chat::sqlite::part()))
        .and_then(|s| s.with_part(crate::delivery::sqlite::part()))
        .expect("the modules' schema is well formed")
}

/// The file in a data directory that names its machine: the store keeps the machine it was
/// made for and opens for no other.
const MACHINE: &str = "machine";

/// The file in a seeded data directory that names the directory it was made at: its records
/// name places under it.
const SEEDED: &str = "seeded";

/// A data directory held: its lock, and its machine and its tag (sidecar.md 6.2), read or
/// made under it. Dropped, the lock is let go (`serve` lets it go just before `node` takes it).
pub struct Claim {
    pub me: MachineId,
    pub tag: String,
    pub held: Held,
    _lock: File,
}

/// The data directory marked held, for as long as this lives: an exclusive lock on the
/// directory itself, which `status` probes with a shared one ([`user::daemon`]). `status`
/// never touches the lock a start claims (`claim`, `node`'s), so it never makes a start fail.
pub struct Held {
    _dir: File,
}

/// Marks `data` held. Taken only by the holder of its lock, so nothing else holds it but a
/// `status` for a moment: waited for.
fn held(data: &Path) -> anyhow::Result<Held> {
    let dir = File::open(data).with_context(|| format!("{} cannot be opened", data.display()))?;
    dir.lock().with_context(|| format!("{} cannot be marked held", data.display()))?;
    Ok(Held { _dir: dir })
}

impl Claim {
    /// Records that the directory, at `at`, was made by `seed` (under the lock held).
    pub fn seeded(&self, data: &Path) -> anyhow::Result<()> {
        let at = std::fs::canonicalize(data).with_context(|| format!("{} cannot be named", data.display()))?;
        publish(&data.join(SEEDED), at.as_os_str().as_encoded_bytes())
    }
}

/// Writes `bytes` as the file `path`, whole or not at all: a file beside it, then renamed.
fn publish(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let tmp = path.with_extension("new");
    let mut f = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp).with_context(|| format!("{} cannot be made", tmp.display()))?;
    f.write_all(bytes).and_then(|()| f.sync_all()).with_context(|| format!("{} cannot be written", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("{} cannot be written", path.display()))
}

/// Takes the data directory `data` (made private if it is not there) under its lock, and its
/// machine: the one it names, or a new one, named under the lock. A directory whose lock
/// another daemon or `seed` holds is refused with nothing written.
pub fn claim(data: &Path) -> anyhow::Result<Claim> {
    workriver_sidecar::dir::private(data, workriver_sidecar::dir::Policy::Check).map_err(|e| anyhow::anyhow!("the data directory: {e}"))?;
    // Taken as `node` takes it, by the same function: a lock that is no regular file is
    // refused before anything of the directory is written.
    let lock = node::take_lock(data)?;
    let held = held(data)?;
    let me = match machine_of(data)? {
        Some(me) => me,
        None => {
            let me = MachineId::parse(&workriver_unit::new_id()).expect("a new UUIDv7 is a machine id");
            publish(&data.join(MACHINE), me.as_str().as_bytes())?;
            me
        }
    };
    let tag = sidecars::tag(data).map_err(|e| anyhow::anyhow!("the data directory's tag: {e}"))?;
    Ok(Claim { me, tag, held, _lock: lock })
}

/// Refuses a seeded data directory that is not where it was made: its records name places
/// under that directory, and nothing would start there. One line, before anything is changed
/// or started.
pub fn where_seeded(data: &Path) -> anyhow::Result<()> {
    let made = match std::fs::read(data.join(SEEDED)) {
        Ok(bytes) => PathBuf::from(std::ffi::OsString::from(String::from_utf8_lossy(&bytes).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("{} cannot be read", data.join(SEEDED).display())),
    };
    let here = std::fs::canonicalize(data).with_context(|| format!("{} cannot be named", data.display()))?;
    if std::fs::canonicalize(&made).ok().as_ref() != Some(&here) {
        anyhow::bail!("{} was seeded at {}, and a seeded directory is used where it was made: seed it again here, or move it back", data.display(), made.display());
    }
    Ok(())
}

/// The machine the data directory `data` names, read without its lock (a stopped
/// directory's, for a reader); `None` when it names none.
pub fn machine_of(data: &Path) -> anyhow::Result<Option<MachineId>> {
    let file = data.join(MACHINE);
    match std::fs::read_to_string(&file) {
        Ok(text) if text.trim().is_empty() => Ok(None),
        Ok(text) => MachineId::parse(text.trim()).map(Some).map_err(|e| anyhow::anyhow!("{} does not name a machine: {e}", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("{} cannot be read", file.display())),
    }
}

/// Each directory from `under` down to `path` made, or found, a directory of this account
/// with mode 700, whatever the process's mask: as the runtime makes an instance directory
/// (`dir::Policy::Repair`).
fn private_down(under: &Path, path: &Path) -> anyhow::Result<()> {
    let rest = path.strip_prefix(under).with_context(|| format!("{} is not under {}", path.display(), under.display()))?;
    let mut at = under.to_path_buf();
    for part in rest.components() {
        at.push(part);
        workriver_sidecar::dir::private(&at, workriver_sidecar::dir::Policy::Repair).map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    Ok(())
}

/// The places a project's agents start in on this machine, under the data directory `data`:
/// the manager's and the project's (`projects::manager_dir`, `projects::project_dir`). Nothing
/// of the next model makes them yet, and a start runs its harness there.
pub fn places(data: &Path, project: &crate::ids::ProjectId) -> anyhow::Result<()> {
    private_down(data, &crate::projects::manager_dir(data, project))?;
    private_down(data, &crate::projects::project_dir(data, project))
}

/// An agent's instance directory, `<data>/agents/<id>/`, as the runtime makes it.
pub fn instance(data: &Path, agent: &crate::ids::AgentId) -> anyhow::Result<PathBuf> {
    let dir = data.join("agents").join(agent.as_str());
    private_down(data, &dir)?;
    Ok(dir)
}

/// The file whose appearance ends every sidecar and fake harness of a data directory: the
/// development build's way to end them with no signal (a daemon's stop signals no child).
pub fn end_file(data: &Path) -> PathBuf {
    data.join("end")
}

/// How the development daemon launches a sidecar, in one place (page.md 21.3: N2.3 changes
/// how a sidecar is launched, and whichever of the two merges second adapts this alone): this
/// executable as `host`; the daemon adds `--lock-fd <n>` (the lock the sidecar is born
/// holding, sidecar.md 2.2) and the instance directory, last. `tag` is the directory's own
/// ([`Claim::tag`], sidecar.md 6.2), never a constant.
pub fn sidecar_settings(data: &Path, port: u16, exe: &Path, tag: String) -> sidecars::Settings {
    let command: Vec<OsString> = vec![exe.into(), "host".into()];
    sidecars::Settings { data: data.to_path_buf(), port, path: node::login_path(), tag, command, bounds: Bounds::default(), second: sidecars::Second::none() }
}

/// The role `host [--lock-fd <n>] <dir>`: a sidecar with the fake adapter, whose harness is
/// this executable as `--fake-harness`, taking the instance lock it was born holding as every
/// sidecar does (sidecar.md 2.2). It and its harness end when the data directory's end file
/// appears.
pub fn host(dir: &Path, lock_fd: Option<std::os::fd::RawFd>) -> i32 {
    // <data>/agents/<agent>/: the data directory is two levels up.
    let Some(data) = dir.parent().and_then(Path::parent).map(Path::to_path_buf) else {
        eprintln!("{} is not an instance directory", dir.display());
        return 2;
    };
    tell_names("host");
    let end = end_file(&data);
    // SAFETY: no other thread runs in this process yet.
    unsafe { std::env::set_var("FAKE_END", &end) };
    std::thread::spawn(move || {
        loop {
            if end.exists() {
                std::process::exit(0);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    });
    workriver_sidecar::testing::program::host(dir, lock_fd)
}

/// The role `--fake-harness`: the fake harness's program.
pub fn fake_harness() -> i32 {
    tell_names("harness");
    workriver_sidecar::testing::program::fake_harness()
}

/// The variable naming the directory [`tell_names`] writes to (tests only).
pub const ENV_NAMES: &str = "FAKE_ENV_NAMES";

/// When [`ENV_NAMES`] names a directory: the names of this process's own environment, never a
/// value, written whole to `<dir>/<role>-<pid>`. How a test sees what a sidecar and a harness
/// were given, from the process itself and not by reading another.
fn tell_names(role: &str) {
    let Some(dir) = std::env::var_os(ENV_NAMES) else { return };
    let names: Vec<String> = std::env::vars_os().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    let file = Path::new(&dir).join(format!("{role}-{}", std::process::id()));
    let part = file.with_extension("part");
    if std::fs::write(&part, names.join("\n")).is_ok() {
        let _ = std::fs::rename(&part, &file);
    }
}
