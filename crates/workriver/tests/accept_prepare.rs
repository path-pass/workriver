//! The product entry test's initial records, before either service starts.
mod node;

use std::{fs, path::Path};
use workriver::{access, agents, projects, store::Sqlite};
use workriver_unit::Backend;

fn prepare(root: &Path, data: &Path, port: u16, harness: &str, program: &str) -> anyhow::Result<()> {
    let root = root.canonicalize()?;
    anyhow::ensure!(!data.is_symlink() && data.canonicalize()? == root.join("data")
        && data.read_dir()?.next().is_none(), "expected the run's empty data directory");
    let data = root.join("data");
    node::here(&data, &data, port);
    let config = workriver::settings::for_serve(&data, &data)?;
    let b = Sqlite::open(&data.join("workriver.sqlite"), &node::schema())?;
    projects::local_machine(&b, &config.machine_id, &config.machine_name)?;
    let programs = [agents::Detected {
        harness: harness.into(), path: program.into(), version: None, models: None,
    }];
    agents::record_harnesses(&b, &config.machine_id, &programs)?;
    Ok(())
}

#[test]
#[ignore = "only accept_real prepare in the bundle"]
fn initialise_round() -> anyhow::Result<()> {
    use std::env::var;
    let harness = var("ACCEPT_HARNESS")?;
    anyhow::ensure!(matches!(harness.as_str(), "codex" | "claude"));
    prepare(Path::new(&var("ACCEPT_ROOT")?), Path::new(&var("ACCEPT_DATA")?),
        var("ACCEPT_PAGE_PORT")?.parse()?, &harness, &var("ACCEPT_BIN")?)?;
    println!("prepared by the rig, not through the product's page: settings, local machine, {harness} program");
    Ok(())
}

#[test]
fn only_an_empty_directory_inside_the_run() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let attempt = |p: &Path| prepare(root.path(), p, 47900, "codex", "/bin/false");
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
fn prepared_programs_have_no_project_account_or_session() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    prepare(root.path(), &data, 47900, "claude", "/bin/false").unwrap();
    let data = data.canonicalize().unwrap();
    let config = workriver::settings::for_serve(&data, &data).expect("missing machine configuration");
    assert_eq!(config.page_port, 47900);
    assert_eq!(config.socket, data.join("api.sock"));
    let b = Sqlite::open(&data.join("workriver.sqlite"), &node::schema()).unwrap();
    assert!(!data.join("driver").exists());
    let db = workriver::store::rusqlite::Connection::open(data.join("workriver.sqlite")).unwrap();
    for table in ["account", "session"] {
        assert_eq!(db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get::<_, i64>(0)).unwrap(), 0);
    }
    let token = node::fixture_user(&b).unwrap();
    let facts = node::TestFacts::default();
    let caller = access::Caller::new(access::authenticate(&b, token.expose()).unwrap(), Default::default(), &facts);
    let programs = b.read(|v| agents::harnesses(&b, v, &caller, &config.machine_id)).unwrap();
    assert_eq!(programs.len(), 1);
    assert_eq!(programs[0].harness, "claude");
    assert_eq!(programs[0].path.as_deref(), Some("/bin/false"));
    assert!(b.read(|v| projects::open_projects_here(&b, v)).unwrap().is_empty());
}

#[test]
fn a_whole_team_has_only_the_harness_under_test() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    prepare(root.path(), &data, 47900, "codex", "/bin/false").unwrap();
    let data = data.canonicalize().unwrap();
    let config = workriver::settings::for_serve(&data, &data).unwrap();
    let b = Sqlite::open(&data.join("workriver.sqlite"), &node::schema()).unwrap();
    let token = node::fixture_user(&b).unwrap();
    let facts = node::TestFacts::default();
    let caller = access::Caller::new(access::authenticate(&b, token.expose()).unwrap(), Default::default(), &facts);
    let installed = b.read(|v| agents::harnesses(&b,v,&caller,&config.machine_id)).unwrap();
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].harness,"codex");
}
