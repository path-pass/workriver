use super::server::Listener;
use crate::node::take_lock;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use tokio::net::UnixStream;

#[tokio::test]
async fn the_two_services_lock_independently_in_private_directories() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path().join("shared");
    let server = Listener::bind(&d).await.unwrap();
    assert_eq!(fs::metadata(&d).unwrap().mode() & 0o777, 0o700);
    let _machine = take_lock(&d).unwrap();
    assert!(take_lock(&d).is_err());
    assert!(Listener::bind(&d).await.is_err());
    drop(server);
    let _again = Listener::bind(&d).await.unwrap();
    let other = root.path().join("other");
    let _separate = take_lock(&other).unwrap();
    assert!(other.join("lock").is_file());
    assert!(d.join("serve.lock").is_file());
    let public = root.path().join("public");
    fs::create_dir(&public).unwrap();
    fs::set_permissions(&public, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(Listener::bind(&public).await.is_err());
    assert!(take_lock(&public).is_err());
    assert_eq!(fs::read_dir(&public).unwrap().count(), 0);
}

#[tokio::test]
async fn only_a_stale_socket_under_the_lock_is_replaced() {
    let d = tempfile::tempdir().unwrap();
    fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = d.path().join("api.sock");
    fs::write(&path, "keep").unwrap();
    assert!(Listener::bind(d.path()).await.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "keep");
    fs::remove_file(&path).unwrap();
    symlink(d.path().join("absent"), &path).unwrap();
    assert!(Listener::bind(d.path()).await.is_err());
    assert!(path.is_symlink());
    fs::remove_file(&path).unwrap();
    let live = tokio::net::UnixListener::bind(&path).unwrap();
    let ino = fs::metadata(&path).unwrap().ino();
    assert!(Listener::bind(d.path()).await.is_err());
    assert_eq!(fs::metadata(&path).unwrap().ino(), ino);
    drop(live);
    let lock = crate::node::serve_lock(d.path()).unwrap();
    assert!(Listener::bind(d.path()).await.is_err());
    assert_eq!(fs::metadata(&path).unwrap().ino(), ino);
    drop(lock);
    let _server = Listener::bind(d.path()).await.unwrap();
    UnixStream::connect(path).await.unwrap();
}

#[tokio::test]
async fn socket_path_counts_bytes_and_the_terminator() {
    let root = tempfile::tempdir().unwrap();
    let max = if cfg!(target_os = "macos") { 104 } else { 108 };
    let n = max - root.path().join("界/api.sock").as_os_str().len() - 1;
    let d = |n| root.path().join(format!("界{}", "a".repeat(n)));
    let _server = Listener::bind(&d(n)).await.unwrap();
    assert!(Listener::bind(&d(n + 1)).await.is_err());
}

use crate::access::{self, Caller, Connection, Standing};
use crate::agents::{AccessFacts, ActionId};
use crate::ids::{AgentId, MachineId};
use crate::projects;
use crate::store::{Sqlite, machine::Record};
use workriver_unit::new_id;

fn machine() -> MachineId {
    MachineId::parse(&new_id()).unwrap()
}

fn user<'a>(facts: &'a AccessFacts<'_, Sqlite>) -> Caller<'a, Sqlite> {
    let secret = access::standing(facts.b, Standing::User).unwrap();
    Caller::new(access::authenticate(facts.b, secret.expose()).unwrap(), Connection::default(), facts)
}

#[test]
fn a_machine_keeps_its_ledger_even_after_removal_and_restart() {
    let d = tempfile::tempdir().unwrap();
    let (a, b, ledger) = (machine(), machine(), new_id());
    {
        let db = Sqlite::open_main(d.path()).unwrap();
        let facts = AccessFacts { b: &db };
        let who = user(&facts);
        assert!(projects::open_machine(&db, &a, &ledger).is_err());
        projects::add_machine(&db, &who, &a, "a").unwrap();
        projects::add_machine(&db, &who, &b, "b").unwrap();
        projects::open_machine(&db, &a, &ledger).unwrap();
        projects::open_machine(&db, &a, &ledger).unwrap();
        assert!(projects::open_machine(&db, &b, &ledger).is_err());
    }
    let db = Sqlite::open_main(d.path()).unwrap();
    assert!(projects::open_machine(&db, &a, &new_id()).is_err());
    let facts = AccessFacts { b: &db };
    projects::remove_machine(&db, &user(&facts), &b, &a).unwrap();
    assert!(projects::open_machine(&db, &a, &ledger).is_err());
    assert!(projects::open_machine(&db, &b, &ledger).is_err());
    projects::open_machine(&db, &b, &new_id()).unwrap();
}

#[test]
fn only_the_highest_launch_acted_on_is_reported_for_each_agent() {
    let d = tempfile::tempdir().unwrap();
    fs::create_dir(d.path().join("agents")).unwrap();
    let r = Record::open(d.path()).unwrap();
    let (a, b) = (AgentId::parse(&new_id()).unwrap(), AgentId::parse(&new_id()).unwrap());
    let accept = |agent: &AgentId, n| {
        let id = ActionId::launch(agent, n).0;
        r.accept(&id, "launch", n, agent.as_str(), Some(agent), None).unwrap();
        id
    };
    let id = accept(&a, 1);
    assert!(r.acted().unwrap().is_empty());
    r.issued(&id, "interrupted").unwrap();
    assert_eq!(r.acted().unwrap(), [(a.to_string(), 1)]);
    r.done(&accept(&a, 2), "done").unwrap();
    accept(&a, 3);
    accept(&b, 1);
    r.mark(&b, 1).unwrap();
    r.accept("other", "marker", 9, b.as_str(), Some(&b), None).unwrap();
    r.done("other", "done").unwrap();
    let mut expected = [(a.to_string(), 2), (b.to_string(), 1)];
    expected.sort();
    assert_eq!(r.acted().unwrap(), expected);
}
