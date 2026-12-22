//! The product entry test's initial records, before either service starts.
mod node;

use std::{fs, path::Path};
use workriver::{access, agents, projects, store::Sqlite};
use workriver_unit::Backend;

fn prepare(root: &Path, data: &Path, port: u16, harness: &str, program: &str, lead: &str) -> anyhow::Result<()> {
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let root = root.canonicalize()?;
    anyhow::ensure!(!data.is_symlink() && data.canonicalize()? == root.join("data")
        && data.read_dir()?.next().is_none(), "expected the run's empty data directory");
    let data = root.join("data");
    node::here(&data, &data, port);
    let config = workriver::settings::for_serve(&data)?;
    let b = Sqlite::open(&data.join("workriver.sqlite"), &node::schema())?;
    projects::local_machine(&b, &config.machine_id, &config.machine_name)?;
    agents::record_harnesses(&b, &config.machine_id, &[agents::Detected {
        harness: harness.into(), path: program.into(), version: None, models: None,
    }, agents::Detected {
        harness: if harness == "codex" { "claude" } else { "codex" }.into(),
        path: lead.into(), version: None, models: None,
    }])?;
    let user = access::standing(&b, access::Standing::User)?;
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600)
        .open(data.join("driver"))?.write_all(user.expose().as_bytes())?;
    Ok(())
}

#[test]
#[ignore = "only accept_real prepare in the bundle"]
fn initialise_round() -> anyhow::Result<()> {
    use std::env::var;
    let harness = var("ACCEPT_HARNESS")?;
    anyhow::ensure!(matches!(harness.as_str(), "codex" | "claude"));
    prepare(Path::new(&var("ACCEPT_ROOT")?), Path::new(&var("ACCEPT_DATA")?),
        var("ACCEPT_PAGE_PORT")?.parse()?, &harness, &var("ACCEPT_BIN")?, &var("ACCEPT_LEAD")?)?;
    println!("prepared by the rig, not through the product's page: settings, local machine, {harness} program, test teamlead, standing user");
    Ok(())
}

#[test]
fn only_an_empty_directory_inside_the_run() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let attempt = |p: &Path| prepare(root.path(), p, 47900, "codex", "/bin/false", "/test/lead");
    assert!(attempt(outside.path()).is_err(), "other directory");
    assert!(attempt(root.path()).is_err(), "root itself");
    std::os::unix::fs::symlink(outside.path(), &data).unwrap();
    assert!(attempt(&data).is_err(), "link outside");
    assert!(outside.path().read_dir().unwrap().next().is_none());
    fs::remove_file(&data).unwrap();
    fs::create_dir(&data).unwrap();
    fs::write(data.join("existing"), "").unwrap();
    assert!(attempt(&data).is_err(), "nonempty");
    assert_eq!(data.read_dir().unwrap().count(), 1);
}

#[test]
fn the_driver_is_the_user_and_the_registered_program_has_no_project_yet() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    prepare(root.path(), &data, 47900, "claude", "/bin/false", "/test/lead").unwrap();
    let config = workriver::settings::for_serve(&data).expect("missing machine configuration");
    assert_eq!(config.page_port, 47900);
    assert_eq!(config.socket, data.canonicalize().unwrap().join("api.sock"));
    let b = Sqlite::open(&data.join("workriver.sqlite"), &node::schema()).unwrap();
    let token = fs::read_to_string(data.join("driver")).unwrap();
    let facts = node::TestFacts::default();
    let caller = access::Caller::new(access::authenticate(&b, &token).unwrap(), Default::default(), &facts);
    assert!(matches!(caller.bound(), Some(access::Bound::User)));
    let programs = b.read(|v| agents::harnesses(&b, v, &caller, &config.machine_id)).unwrap();
    assert_eq!(programs.len(), 2);
    let installed = |name: &str| programs.iter().find(|p| p.harness == name).unwrap().path.clone();
    assert_eq!(installed("claude").as_deref(), Some("/bin/false"));
    assert_eq!(installed("codex").as_deref(), Some("/test/lead"));
    assert!(b.read(|v| projects::open_projects_here(&b, v)).unwrap().is_empty());
}
