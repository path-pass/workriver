//! The development build (page.md 21.3, A0), behind the feature `dev`: what the executable
//! `workriver-next` runs. `serve` puts `node` together with the real runtime and the fake
//! harness as its only harness; `seed` writes a profile of made-up data through the owners'
//! functions. Nothing of the product names this module.

pub mod clock;
pub mod seed;
pub mod serve;
pub mod stand;

use std::ffi::OsString;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Write};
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
    use crate::{access, agents, merges, projects, work};
    fn v1(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
        access::sqlite::v1(conn)?;
        projects::sqlite::v1(conn)?;
        work::sqlite::v1(conn)?;
        merges::sqlite::v1(conn)?;
        agents::sqlite::v1(conn)?;
        stand::v1(conn)
    }
    let tables = [access::sqlite::V1, projects::sqlite::V1, work::sqlite::V1, merges::sqlite::V1, agents::sqlite::V1].concat();
    Schema::new(vec![Version { tables, step: v1 }])
        .and_then(|s| s.with_part(workriver_chat::sqlite::part()))
        .and_then(|s| s.with_part(crate::delivery::sqlite::part()))
        .expect("the modules' schema is well formed")
}

/// The file in a data directory that names its machine: the store keeps the machine it was
/// made for and opens for no other.
const MACHINE: &str = "machine";

/// A data directory's machine, held: the file that names it is locked for as long as this
/// lives, so a second `serve` or `seed` on the directory is refused before it changes
/// anything in it.
pub struct Claim {
    pub me: MachineId,
    _file: File,
}

/// Takes the data directory `data` (made private if it is not there) and its machine: the
/// one its file names, or a new one, written under the file's lock. A directory another
/// `serve` or `seed` holds is refused with nothing written.
pub fn claim(data: &Path) -> anyhow::Result<Claim> {
    workriver_sidecar::dir::private(data, workriver_sidecar::dir::Policy::Check).map_err(|e| anyhow::anyhow!("the data directory: {e}"))?;
    let path = data.join(MACHINE);
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(&path).with_context(|| format!("{} cannot be opened", path.display()))?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => anyhow::bail!("another daemon runs on {} (or a seed writes it)", data.display()),
        Err(TryLockError::Error(e)) => return Err(e).with_context(|| format!("{} cannot be locked", path.display())),
    }
    let mut text = String::new();
    file.read_to_string(&mut text).with_context(|| format!("{} cannot be read", path.display()))?;
    let me = if text.trim().is_empty() {
        // Empty: made by this claim, or by one that ended before it wrote.
        let me = MachineId::parse(&workriver_unit::new_id()).expect("a new UUIDv7 is a machine id");
        file.set_len(0).and_then(|()| file.write_all(me.as_str().as_bytes())).and_then(|()| file.sync_all()).with_context(|| format!("{} cannot be written", path.display()))?;
        me
    } else {
        MachineId::parse(text.trim()).map_err(|e| anyhow::anyhow!("{} does not name a machine: {e}", path.display()))?
    };
    Ok(Claim { me, _file: file })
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
/// executable as `host`, the instance directory last.
pub fn sidecar_settings(data: &Path, port: u16, exe: &Path) -> sidecars::Settings {
    let command: Vec<OsString> = vec![exe.into(), "host".into()];
    sidecars::Settings { data: data.to_path_buf(), port, path: node::login_path(), tag: "workriver-next".into(), command, bounds: Bounds::default() }
}

/// The role `host <dir>`: a sidecar with the fake adapter, whose harness is this executable
/// as `--fake-harness`. It and its harness end when the data directory's end file appears.
pub fn host(dir: &Path) -> i32 {
    // <data>/agents/<agent>/: the data directory is two levels up.
    let Some(data) = dir.parent().and_then(Path::parent).map(Path::to_path_buf) else {
        eprintln!("{} is not an instance directory", dir.display());
        return 2;
    };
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
    workriver_sidecar::testing::program::host(dir)
}

/// The role `--fake-harness`: the fake harness's program.
pub fn fake_harness() -> i32 {
    workriver_sidecar::testing::program::fake_harness()
}
