//! The development build (page.md 21.3, A0), behind the feature `dev`: what the executable
//! `workriver-next` runs. `serve` puts `node` together with the real runtime and the fake
//! harness as its only harness; `seed` writes a profile of made-up data through the owners'
//! functions. Nothing of the product names this module.

pub mod clock;
pub mod seed;
pub mod serve;
pub mod stand;

use std::ffi::OsString;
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

/// The machine of the data directory `data`: the one it names, or a new one, named from here
/// on. `None` when it names none and `make` is false.
pub fn machine_of(data: &Path, make: bool) -> anyhow::Result<Option<MachineId>> {
    let file = data.join(MACHINE);
    match std::fs::read_to_string(&file) {
        Ok(text) => MachineId::parse(text.trim()).map(Some).map_err(|e| anyhow::anyhow!("{} does not name a machine: {e}", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && make => {
            let me = MachineId::parse(&workriver_unit::new_id()).expect("a new UUIDv7 is a machine id");
            std::fs::write(&file, me.as_str()).with_context(|| format!("{} cannot be written", file.display()))?;
            Ok(Some(me))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("{} cannot be read", file.display())),
    }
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
