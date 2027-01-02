//! A0 (docs/design/next/page.md 21.3, 21.7): the development build's executable,
//! `workriver-next`, run as a process: `serve` on a data directory with the fake harness, and
//! `seed`'s profiles (perf.md 1, 5) with their writers (data.md 2). Every case runs the
//! executable on a temporary directory of its own and takes its port from the system; the
//! seeded source of ids and times is set only inside those processes, never in this one.

mod alone;
mod node;

use std::collections::{BTreeMap, BTreeSet};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use node::TestFacts;
use tempfile::TempDir;
use workriver::access::{self, Caller, Connection};
use workriver::ids::IntentId;
use workriver::dev::seed::profile::{self, Profile};
use workriver::projects::{self, Here, Model, NewProject};
use workriver_chat::{Channel, Place, Reader};
use workriver::store::Sqlite;
use workriver::store::rusqlite::{self, OpenFlags};
use workriver_unit::Backend;

const EXE: &str = env!("CARGO_BIN_EXE_workriver-next");

/// A port nothing listens on now, chosen by the system; never 47820.
fn free_port() -> u16 {
    loop {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = listener.local_addr().unwrap().port();
        if p != 47820 {
            node::reserve(listener);
            return p;
        }
    }
}

#[test]
fn the_system_skips_a_reserved_port_but_the_service_can_bind_it() {
    let port = free_port();
    let plain = tokio::net::TcpSocket::new_v4().unwrap();
    assert!(!plain.reuseaddr().unwrap());
    assert_eq!(plain.bind(([127, 0, 0, 1], port).into()).unwrap_err().kind(), std::io::ErrorKind::AddrInUse);
    for _ in 0..=u16::MAX {
        assert_ne!(TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port(), port);
    }
    TcpListener::bind(("127.0.0.1", port)).unwrap();
}

#[path = "node/served.rs"]
mod served;
use served::Pair as Serve;

impl Serve {
    fn command(data: &Path, port: u16) -> Command {
        let mut cmd = Command::new(EXE);
        cmd.args(["serve", "--data"]).arg(data).args(["--port", &port.to_string()]);
        cmd.env("RUST_LOG", "info").env_remove("WORKRIVER_TOKEN");
        cmd.env("SHELL", node::login_shell(data.parent().unwrap(), ""));
        cmd
    }

    /// `serve` on `data`, once it said it serves; or what it said when it ended first.
    fn start(data: &Path) -> Result<Serve, String> {
        Serve::on(data, free_port(), &[])
    }

    /// `serve` on `data` and `port` (0: the system's), with `env` beside `RUST_LOG`.
    fn on(data: &Path, port: u16, env: &[(&str, &str)]) -> Result<Serve, String> {
        let log = data.with_extension(format!("serve-{port}-{}.log", std::process::id()));
        let mut cmd = Serve::command(data, port);
        cmd.envs(env.iter().copied());
        Serve::spawn(cmd, data, &log, Duration::from_secs(60), None)
    }

    fn end(mut self) {
        self.stop().unwrap();
    }
}

/// The sidecars and harnesses of `data` still running ([`node::procs::left`]): what a stopped
/// daemon must not leave. A directory that cannot be read is a failure, never an empty list.
fn left(data: &Path) -> Vec<String> {
    listing(data).unwrap_or_else(|e| panic!("{e}"))
}

/// [`left`], or why it could not be read.
fn listing(data: &Path) -> Result<Vec<String>, String> {
    node::procs::left(data)
}

fn listens(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_err()
}

#[test]
fn the_project_count_decides_whether_a_profile_is_empty() {
    let mut p = profile::named("empty").unwrap();
    p.name = "unnamed".into();
    p.check().unwrap();
    p.name = "empty".into();
    p.projects = 1;
    assert!(p.check().is_err());
}

/// `seed`, and what it reported.
fn seed(data: &Path, profile: &str, seed: u64) -> serde_json::Value {
    let out = Command::new(EXE).args(["seed", "--data"]).arg(data).args(["--profile", profile, "--seed", &seed.to_string()]).output().unwrap();
    assert!(out.status.success(), "seed {profile}: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

/// A read-only connection to a data directory's store (while `serve` may be running).
fn peek(data: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open_with_flags(data.join("workriver.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn one<T: rusqlite::types::FromSql>(c: &rusqlite::Connection, sql: &str) -> T {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// The store of a stopped data directory.
fn open(data: &Path) -> Sqlite {
    Sqlite::open(&data.join("workriver.sqlite"), &workriver::store::schema()).unwrap()
}

fn user<'a>(b: &Sqlite, facts: &'a TestFacts) -> Caller<'a, Sqlite> {
    let secret = node::fixture_user(b).unwrap();
    Caller::new(access::authenticate(b, secret.expose()).unwrap(), Connection::default(), facts)
}

/// A prepared empty project list still names its machine and local harnesses.
fn prepared(root: &Path) -> PathBuf {
    let data = root.join("data");
    seed(&data, "empty", 1);
    data
}

#[test]
fn both_stores_reopen_readers_without_the_link_above_the_data_directory() {
    let root = TempDir::new().unwrap();
    let alias = root.path().join("alias");
    std::os::unix::fs::symlink(".", &alias).unwrap();
    let given = alias.join("data");
    node::here(&given, &given, 0);
    let (opened, _held) = workriver::dev::serve::open(&given, Some(0)).unwrap();
    let parts = opened.parts();
    assert_eq!(parts.data, given.canonicalize().unwrap());
    std::fs::remove_file(alias).unwrap();
    let main = parts.b.read_handle().reader();
    let output = parts.output.position(&workriver::ids::AgentId::parse(CASE_ID).unwrap(), "file", 1);
    assert!(main.is_ok() && output.is_ok(), "main: {:?}, output: {:?}", main.err(), output.err());
}

const CASE_ID: &str = "01939f5a-0000-7000-8000-00000000c0de";

fn settings(data: &Path, port: u16) -> serde_json::Value {
    serde_json::json!({"machine_id": CASE_ID, "machine_name": "case-host", "socket": data.join("api.sock"), "page_port": port})
}

use node::configure;

#[test]
fn seed_keeps_the_supplied_id_and_name() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    let bytes = configure(&data, &settings(&data, 0));
    seed(&data, "empty", 1);
    assert_eq!(std::fs::read(data.join("workriver.json")).unwrap(), bytes);
    assert_eq!(one::<String>(&peek(&data), "SELECT id FROM machine"), CASE_ID);
    assert_eq!(one::<String>(&peek(&data), "SELECT name FROM machine"), "case-host");
}

#[test]
fn both_entries_report_the_file_and_the_bad_field_without_rewriting_it() {
    use serde_json::json;
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    let path = tmp.path().canonicalize().unwrap().join("data/workriver.json");
    let reject = |role: &str, field: &str| {
        let mut child = Command::new(EXE).args([role, "--data"]).arg(&data)
            .env_remove("WORKRIVER_TOKEN").env("SHELL", node::login_shell(tmp.path(), ""))
            .stderr(std::process::Stdio::piped()).spawn().unwrap();
        let by = Instant::now() + Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= by {
                let _ = child.kill();
                let _ = child.wait();
                panic!("{role} did not refuse {field}");
            }
            std::thread::yield_now();
        }
        let output = child.wait_with_output().unwrap();
        let why = String::from_utf8(output.stderr).unwrap();
        assert!(!output.status.success() && why.contains(path.to_str().unwrap()) && why.contains(field), "{role} {field}: {why}");
        assert!(!data.join("workriver.sqlite").exists() && !data.join("agents").exists());
    };
    for role in ["serve", "machine"] {
        reject(role, "cannot be read");
        assert!(!path.exists());
    }
    assert!(Command::new("mkfifo").arg(&path).status().unwrap().success());
    for role in ["serve", "machine"] { reject(role, "is not a regular file"); }
    std::fs::remove_file(&path).unwrap();
    // The path may be a link. At the limit the reader reaches the
    // missing field, even with a final byte of whitespace.
    let target = tmp.path().join("settings");
    let mut text = "{}".to_owned();
    text.push_str(&" ".repeat(65536 - text.len()));
    std::fs::write(&target, &text).unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    for role in ["serve", "machine"] { reject(role, "machine_id"); }
    text.push(' ');
    std::fs::write(&target, &text).unwrap();
    for role in ["serve", "machine"] { reject(role, "is 65537 bytes, more than the limit of 65536"); }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    std::fs::remove_file(&path).unwrap();
    for (key, wrong) in [("machine_id", json!("bad")), ("machine_name", json!("  ")), ("socket", json!("relative/api.sock")),
        ("socket", json!(data.join("x".repeat(120)))), ("page_port", json!(65536)), ("page_port", json!("0"))] {
        let mut file = settings(&data, 0);
        file.as_object_mut().unwrap().remove(key);
        for value in [None, Some(wrong)] {
            if let Some(v) = value { file[key] = v }
            let bytes = configure(&data, &file);
            for role in ["serve", "machine"] {
                reject(role, key);
                assert_eq!(std::fs::read(&path).unwrap(), bytes);
            }
        }
    }
    configure(&data, &settings(tmp.path(), 0));
    reject("serve", "socket");
}

#[test]
fn the_first_start_in_either_order_and_reopening_use_one_local_row() {
    for separate in [false, true] {
        for first in [false, true] {
            let tmp = TempDir::new().unwrap();
            let data = tmp.path().join("data");
            let machine = if separate { tmp.path().join("other") } else { data.clone() };
            let port = free_port();
            #[cfg(target_os = "macos")]
            assert_eq!(Command::new("lsof").args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN"]).status().unwrap().code(), Some(1));
            let file = settings(&data, port);
            let bytes = configure(&data, &file);
            if separate { configure(&machine, &file); }
            for start in 1..=2 {
                let mut cmd = Command::new(EXE);
                cmd.args(["serve", "--data"]).arg(&data).env_remove("WORKRIVER_TOKEN").env("SHELL", node::login_shell(tmp.path(), ""));
                let s = Serve::start_pair(cmd, &data, &tmp.path().join("log"), Duration::from_secs(10), None, &machine, first && start == 1).unwrap();
                assert_eq!(s.port, port);
                assert!(data.join("output.sqlite").is_file());
                let db = peek(&data);
                assert_eq!(one::<i64>(&db, "SELECT count(*) FROM machine"), 1);
                assert_eq!(one::<String>(&db, "SELECT id FROM machine"), CASE_ID);
                assert_eq!(one::<String>(&db, "SELECT name FROM machine"), "case-host");
                assert!(one::<bool>(&db, "SELECT service_start IS NOT NULL FROM machine"));
                assert_eq!(one::<i64>(&db, "SELECT count(*) FROM machine_harness"), 0);
                s.end();
                assert_eq!(std::fs::read(data.join("workriver.json")).unwrap(), bytes);
                assert_eq!(std::fs::read(machine.join("workriver.json")).unwrap(), bytes);
                if separate {
                    assert!(!machine.join("output.sqlite").exists());
                    assert!(!machine.join("workriver.sqlite").exists());
                    assert!(!data.join("agents/machine.sqlite").exists());
                }
            }
        }
    }
}

#[test]
fn a_changed_local_machine_and_another_id_even_if_removed_are_refused() {
    if crate::alone::in_parent() { return }
    let tmp = TempDir::new().unwrap();
    let data = prepared(tmp.path());
    let file: serde_json::Value = serde_json::from_slice(&std::fs::read(data.join("workriver.json")).unwrap()).unwrap();
    let b = open(&data);
    let facts = TestFacts::default();
    projects::add_machine(&b, &user(&b, &facts), &node::mid(node::B), "other").unwrap();
    drop(b);
    let refuse = |id: &str, name: &str, why: &str| {
        let mut bad = file.clone();
        bad["machine_id"] = id.into();
        bad["machine_name"] = name.into();
        configure(&data, &bad);
        let e = Serve::start(&data).err().expect("accepted the wrong machine");
        assert!(e.contains("workriver.json") && e.contains(why), "{e}");
        assert_eq!(one::<i64>(&peek(&data), "SELECT count(*) FROM machine"), 2);
    };
    let id = file["machine_id"].as_str().unwrap();
    refuse(node::B, "other", "another machine");
    refuse(node::A, "desk", "machine_id");
    refuse(id, "renamed", "machine_name");
    let b = open(&data);
    workriver::agents::remove_machine(&b, &user(&b, &facts), &node::mid(id), &node::mid(node::B)).unwrap();
    drop(b);
    refuse(node::B, "other", "belongs to another machine");
}

#[test]
fn the_upgrade_reports_an_unregistered_machine() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    let other = tmp.path().join("other");
    configure(&data, &settings(&data, 0));
    let mut file = settings(&data, 0);
    file["machine_id"] = node::B.into();
    configure(&other, &file);
    let refused = Serve::start_pair(Serve::command(&data, 0), &data, &tmp.path().join("log"),
        Duration::from_secs(10), None, &other, false).err().expect("an unknown machine was accepted");
    assert_eq!(refused, format!("refused {}: 401", node::B));
}

#[test]
fn a_refused_opening_reports_the_machine_and_reason() {
    let tmp = TempDir::new().unwrap();
    let data = prepared(tmp.path());
    let me = workriver::settings::read(&data).unwrap().machine_id;
    let db = rusqlite::Connection::open(data.join("workriver.sqlite")).unwrap();
    db.execute("UPDATE machine SET command_table=?1", [workriver_unit::new_id()]).unwrap();
    let refused = Serve::start(&data).err().expect("a different command table was accepted");
    assert_eq!(refused, format!("refused {me}: projects.other_table"));
}

#[test]
fn a_start_neither_registers_harnesses_nor_changes_the_machine() {
    let tmp = TempDir::new().unwrap();
    let data = prepared(tmp.path());
    let me = workriver::settings::read(&data).unwrap().machine_id;
    let db = rusqlite::Connection::open(data.join("workriver.sqlite")).unwrap();
    assert_eq!(one::<String>(&db, "SELECT id FROM machine"), me.to_string());
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM machine_harness"), 2);
    db.execute("DELETE FROM machine_harness", []).unwrap();
    let pair = Serve::start(&data).unwrap();
    assert_eq!(one::<i64>(&db, "SELECT count(*) FROM machine_harness"), 0);
    assert!(one::<bool>(&db, "SELECT service_start IS NOT NULL FROM machine"));
    pair.end();
    let mut changed = settings(&data, 0);
    changed["machine_id"] = node::B.into();
    configure(&data, &changed);
    let refused = Serve::start(&data).err().expect("an unregistered machine was accepted");
    assert!(refused.contains("not registered"), "{refused}");
    assert_eq!(one::<String>(&db, "SELECT id FROM machine"), me.to_string());
}

#[test]
fn the_machine_and_page_have_independent_lifetimes() {
    if crate::alone::in_parent() { return }
    let tmp = TempDir::new().unwrap();
    let data = prepared(tmp.path());
    let mut pair = Serve::start(&data).unwrap();
    let checked = workriver::node::data_dir(&data).unwrap();
    assert!(workriver::node::take_lock(&checked).is_err());
    let lock = std::fs::File::open(data.join("serve.lock")).unwrap();
    assert!(matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
    pair.child.kill().unwrap();
    pair.child.wait().unwrap();
    node::released(&data, node::DATA_LOCKS);
    assert_eq!(pair.machine.as_mut().unwrap().try_wait().unwrap(), None);
    assert!(workriver::node::take_lock(&checked).is_err());
    assert_eq!(workriver::dev::user::daemon(&data).unwrap(), workriver::dev::user::Daemon::None);
    pair.end();
    let mut pair = Serve::start(&data).unwrap();
    let machine = pair.machine.as_mut().unwrap();
    machine.kill().unwrap();
    machine.wait().unwrap();
    node::released(&data, node::MACHINE_LOCK);
    assert_eq!(pair.child.try_wait().unwrap(), None);
    assert!(listens(pair.port));
    assert!(workriver::node::take_lock(&checked).is_ok());
    pair.end();
}

/// An unprepared directory.
fn private(data: &Path) -> PathBuf {
    data.join("data")
}

// ---- serve ------------------------------------------------------------------------------

#[test]
fn serve_holds_the_data_directory_and_a_second_serve_is_refused() {
    let tmp = TempDir::new().unwrap();
    let data = prepared(tmp.path());
    let first = Serve::start(&data).unwrap();
    // The directory is the daemon's alone: private, and locked against a second daemon.
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o777, 0o700);
    let second = Serve::start(&data).err().expect("a second serve on the same directory is refused");
    assert!(second.contains("another daemon"), "{second}");
    // The first still serves.
    assert!(first.child.id() > 0 && listens(first.port));
    first.end();
    // Once it is stopped, the directory can be served again.
    Serve::start(&data).unwrap().end();
}

/// `status` names the start that serves (client.md 3): two starts on one directory and one port
/// have two tags, each the one `status` gives while it serves.
#[test]
fn status_tells_one_start_from_the_next() {
    let tmp = TempDir::new().unwrap();
    let data = prepared(tmp.path());
    let port = free_port();
    let tag = || -> String {
        let out = Command::new(EXE).args(["status", "--data"]).arg(&data).output().unwrap();
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        v["instance"].as_str().unwrap().to_string()
    };
    let first = Serve::on(&data, port, &[]).unwrap();
    let a = tag();
    first.end();
    let second = Serve::on(&data, port, &[]).unwrap();
    let b = tag();
    second.end();
    assert!(a.len() == 32 && b.len() == 32 && a != b, "{a} {b}");
}

/// A start's record is invalid until that start writes it (client.md 3): while a second start
/// on the same directory and port holds the lock and does not serve yet (here, opened
/// before starting its listeners), `status` says it is starting and names no port and no tag,
/// never the first start's; once it serves, its own tag.
#[test]
fn status_names_no_earlier_start_while_the_next_one_starts() {
    let tmp = TempDir::new().unwrap();
    let data = prepared(tmp.path());
    let port = free_port();
    let status = || -> serde_json::Value {
        let out = Command::new(EXE).args(["status", "--data"]).arg(&data).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let first = Serve::on(&data, port, &[]).unwrap();
    let a = status()["instance"].as_str().unwrap().to_string();
    first.end();
    let (opening, held) = workriver::dev::serve::open(&data, Some(port)).unwrap();
    let early = status();
    let second = workriver::dev::serve::listen(opening, held, None).unwrap();
    let late = status();
    drop(second);
    assert_eq!((early["serving"].clone(), early["starting"].clone(), early["address"].clone(), early["instance"].clone()), (serde_json::json!(false), serde_json::json!(true), serde_json::Value::Null, serde_json::Value::Null), "{early}");
    let b = late["instance"].as_str().unwrap();
    assert!(late["serving"] == serde_json::json!(true) && late["starting"] == serde_json::json!(false) && b != a, "{late}");
}

/// `status` never makes a start fail (client.md 3: the client asks for it while it starts the
/// daemon): with two threads asking what a directory says of its daemon as fast as they can,
/// before each start's claim and all through it, every start on a fresh directory serves; and
/// while it serves, `status` says so.
#[test]
fn status_in_a_tight_loop_never_makes_a_start_fail() {
    let tmp = TempDir::new().unwrap();
    for n in 0..24 {
        let base = tmp.path().join(n.to_string());
        std::fs::create_dir(&base).unwrap();
        let data = prepared(&base);
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let askers: Vec<_> = (0..2)
            .map(|_| {
                let (data, stop) = (data.clone(), Arc::clone(&stop));
                std::thread::spawn(move || {
                    let mut asked = 0u64;
                    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                        // The directory may not be there yet, or be being made.
                        let _ = workriver::dev::user::daemon(&data);
                        asked += 1;
                    }
                    asked
                })
            })
            .collect();
        // Asked before the start's claim as well as during it.
        std::thread::sleep(Duration::from_millis(20));
        let served = Serve::start(&data);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let asked: u64 = askers.into_iter().map(|a| a.join().unwrap()).sum();
        let served = served.unwrap_or_else(|e| panic!("start {n} failed while status was asked {asked} times: {e}"));
        assert!(matches!(workriver::dev::user::daemon(&data).unwrap(), workriver::dev::user::Daemon::Serving { port, .. } if port == served.port));
        served.end();
        assert_eq!(workriver::dev::user::daemon(&data).unwrap(), workriver::dev::user::Daemon::None);
    }
}

/// A project added by the user to a stopped data directory: its manager is what the daemon
/// starts when it starts.
fn add_project(data: &Path) {
    let me = workriver::settings::read(data).unwrap().machine_id;
    let b = open(data);
    let facts = TestFacts::default();
    let user = user(&b, &facts);
    let here = Here { me };
    let new = NewProject { title: "harbor".into(), manager: Model { harness: "claude".into(), model: None }, lead: Model { harness: "codex".into(), model: None } };
    projects::add_project(&b, &here, &user, &workriver::agents::RoleRows(&b), &new).unwrap();
}

/// The manager's id, once its row is `idle`.
fn manager_up(data: &Path, serve: &Serve) -> String {
    let c = peek(data);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let row: Option<(String, String, Option<String>)> = c.query_row("SELECT id, state, start_error FROM agent WHERE role = 'manager'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).ok();
        if let Some((id, state, _)) = &row
            && state == "idle"
        {
            return id.clone();
        }
        if Instant::now() >= deadline {
            panic!("the manager did not come up: {row:?}\n{}", serve.log());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_fake_agent_starts_and_its_sidecar_connects() {
    if crate::alone::in_parent() { return }
    let tmp = TempDir::new().unwrap();
    let data = prepared(tmp.path());
    add_project(&data);
    let serve = Serve::start(&data).unwrap();
    let id = manager_up(&data, &serve);
    // Its sidecar connected and wrote its output: the state it reported is in the file.
    let output = data.join("agents").join(&id).join("output.sqlite");
    let states: i64 = rusqlite::Connection::open_with_flags(&output, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap().query_row("SELECT COUNT(*) FROM event WHERE kind = 'state'", [], |r| r.get(0)).unwrap();
    assert!(states > 0, "no state in {}", output.display());
    serve.end();
    assert!(left(&data).is_empty());
}

/// `seed --harness claude=<path>`: an agent of that harness is started with the program at
/// `path` and the adapters' table's adapter (here Claude's command line, which the fake never
/// writes), not with the fake. The program stands in for a real harness: it writes the
/// arguments it was given and exits.
#[test]
fn a_harness_given_by_path_is_started_with_its_own_adapter() {
    if crate::alone::in_parent() { return }
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    let args = tmp.path().join("args");
    let program = tmp.path().join("harness");
    std::fs::write(&program, format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}.part' && mv '{0}.part' '{0}'\nexit 1\n", args.display())).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let given = format!("claude={}", program.display());
    let out = Command::new(EXE).args(["seed", "--data"]).arg(&data).args(["--profile", "empty", "--harness", &given]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    add_project(&data);
    let serve = Serve::start(&data).unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !args.exists() {
        assert!(Instant::now() < deadline, "the program was not started\n{}", serve.log());
        std::thread::sleep(Duration::from_millis(50));
    }
    let given: Vec<String> = std::fs::read_to_string(&args).unwrap().lines().map(str::to_owned).collect();
    for want in ["-p", "--input-format", "stream-json", "--permission-mode", "auto"] {
        assert!(given.iter().any(|a| a == want), "{want} not among {given:?}");
    }
    assert!(!given.iter().any(|a| a == "--fake-harness"), "the fake's command: {given:?}");
    serve.end();
}

/// A `--harness` that names no adapter, a path that is not absolute or not there, or one
/// harness twice: refused before anything is started, with one line.
#[test]
fn a_harness_given_wrongly_is_refused_before_anything_starts() {
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    // A folder, and a file that is not executable: neither is a program to start.
    let folder = tmp.path().join("a-folder");
    std::fs::create_dir(&folder).unwrap();
    let plain = tmp.path().join("not-executable");
    std::fs::write(&plain, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&plain, std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
    let (folder, plain) = (format!("claude={}", folder.display()), format!("codex={}", plain.display()));
    for (given, says) in [
        (vec![folder.as_str()], "not a regular file"),
        (vec![plain.as_str()], "not executable"),
        (vec!["gemini=/bin/sh"], "no adapter"),
        (vec!["claude=sh"], "absolute"),
        (vec!["claude=/nonexistent/claude"], "cannot be read"),
        (vec!["claude"], "NAME=PATH"),
        (vec!["claude=/bin/sh", "claude=/bin/ls"], "twice"),
    ] {
        let mut cmd = Command::new(EXE);
        cmd.args(["seed", "--data"]).arg(&data).args(["--profile", "empty"]);
        for g in &given {
            cmd.args(["--harness", g]);
        }
        let out = cmd.output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{given:?} was taken");
        assert!(err.contains(says), "{given:?}: {err}");
        assert!(!data.exists(), "{given:?} made the data directory");
    }
}

#[test]
fn the_machine_gives_its_sidecars_its_own_port_not_the_page_port() {
    if crate::alone::in_parent() { return }
    let tmp = TempDir::new().unwrap();
    let data = prepared(tmp.path());
    add_project(&data);
    let serve = Serve::on(&data, 0, &[]).unwrap();
    assert!(serve.port != 0 && listens(serve.port));
    let id = manager_up(&data, &serve);
    // The sidecar connected (the manager is up), to the port in its launch settings.
    let launch = workriver_sidecar::launch::Launch::read(&data.join("agents").join(&id)).unwrap();
    assert_ne!(launch.port, serve.port);
    assert_eq!(launch.daemon, format!("ws://127.0.0.1:{}/api/sidecar", launch.port));
}

#[test]
fn a_start_that_loses_the_directory_changes_nothing_in_it() {
    if crate::alone::in_parent() { return }
    let tmp = TempDir::new().unwrap();
    let data = private(tmp.path());
    // The directory's lock held, as a daemon holds it, and no machine named yet.
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().mode(0o700).create(&data).unwrap();
    let held = std::fs::File::options().write(true).create(true).truncate(false).open(data.join("lock")).unwrap();
    held.try_lock().unwrap();
    let page = std::fs::File::create(data.join("serve.lock")).unwrap();
    page.try_lock().unwrap();
    let names = || -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&data).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    };
    let refused = Serve::start(&data).err().expect("a second start is refused");
    assert!(refused.contains("another daemon"), "{refused}");
    let out = Command::new(EXE).args(["seed", "--data"]).arg(&data).args(["--profile", "demo"]).output().unwrap();
    assert!(!out.status.success());
    // Nothing written: no store, no machine named.
    assert_eq!(names(), vec!["lock".to_string(), "serve.lock".to_string()]);
    // Let go, the directory is served, and its machine named once.
    drop(page);
    drop(held);
    seed(&data, "empty", 1);
    Serve::start(&data).unwrap().end();
    let me = workriver::settings::read(&data).unwrap().machine_id;
    Serve::start(&data).unwrap().end();
    assert_eq!(workriver::settings::read(&data).unwrap().machine_id, me);
}

#[test]
fn a_seeded_directory_moved_elsewhere_is_refused_with_one_line() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let moved = tmp.path().join("moved");
    std::fs::rename(&data, &moved).unwrap();
    // What the directory holds, each file with its size and time.
    let held = || -> Vec<(String, u64, std::time::SystemTime)> {
        let mut v: Vec<_> = std::fs::read_dir(&moved).unwrap().map(|e| e.unwrap()).map(|e| { let m = e.metadata().unwrap(); (e.file_name().to_string_lossy().into_owned(), m.len(), m.modified().unwrap()) }).collect();
        v.sort();
        v
    };
    let before = held();
    let port = free_port();
    let refused = Serve::on(&moved, port, &[]).err().expect("a moved seeded directory is refused");
    let line = refused.lines().filter(|l| l.contains("was seeded at")).collect::<Vec<_>>();
    assert_eq!(line.len(), 1, "{refused}");
    let made = std::fs::canonicalize(tmp.path()).unwrap().join("demo");
    assert!(line[0].contains(&made.display().to_string()) && line[0].contains("used where it was made"), "{refused}");
    // Nothing started, nothing listening, nothing written.
    assert!(left(&moved).is_empty() && !listens(port));
    assert_eq!(held(), before);
    // Back where it was made, it serves.
    std::fs::rename(&moved, &data).unwrap();
    Serve::start(&data).unwrap().end();
}

#[test]
fn a_serve_that_never_says_it_serves_is_ended_by_its_guard() {
    // A child that lives and says nothing, and tells its pid; its start time is read while it
    // surely runs (well before the deadline), so that its end is shown by pid and start time.
    // Once with the directory there, once before it is made.
    for made in [true, false] {
        let tmp = TempDir::new().unwrap();
        let data = tmp.path().join("quiet");
        if made {
            std::fs::create_dir(&data).unwrap();
        }
        let told = tmp.path().join("pid");
        let mut cmd = Command::new("/bin/sh");
        cmd.arg("-c").arg("echo $$ > \"$1.part\" && mv \"$1.part\" \"$1\" && exec /bin/sleep 30").arg("sh").arg(&told);
        let log = tmp.path().join("quiet.log");
        let watched = std::thread::spawn({
            let told = told.clone();
            move || -> Option<(u32, u64)> {
                let until = Instant::now() + Duration::from_millis(1500);
                while Instant::now() < until {
                    if let Some(pid) = std::fs::read_to_string(&told).ok().and_then(|t| t.trim().parse().ok()) {
                        return workriver_sidecar::process::start(pid).map(|start| (pid, start));
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                None
            }
        });
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Serve::spawn(cmd, &data, &log, Duration::from_secs(2), None).map(|_| ())));
        assert!(r.is_err(), "the deadline is a failure");
        let (pid, start) = watched.join().unwrap().expect("the child told its pid while it ran");
        assert!(!node::procs::alive(pid, start), "made {made}: the guard left its child {pid} running");
        assert!(left(&data).is_empty(), "made {made}: {:?}", left(&data));
    }
}

/// The check sees what it is to see: an instance directory whose lock is held and whose
/// harness record names a process that runs, as a running sidecar and harness leave it.
#[test]
fn the_check_sees_a_held_sidecar_and_a_live_harness() {
    if crate::alone::in_parent() { return }
    use std::os::unix::fs::DirBuilderExt;
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("data");
    let dir = data.join("agents").join(<workriver::ids::AgentId as workriver::ids::Fresh>::new().as_str());
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).unwrap();
    assert!(left(&data).is_empty(), "{:?}", left(&data));
    let mut child = Command::new("/bin/sleep").arg("15").spawn().unwrap();
    let start = workriver_sidecar::process::start(child.id()).expect("a child that runs has a start");
    let record = workriver_sidecar::launch::HarnessFile { generation: 1, pid: Some(child.id()), start: Some(start), pgid: None, sid: None, boot: Some(workriver_sidecar::process::boot().unwrap()) };
    std::fs::write(dir.join(workriver_sidecar::launch::HARNESS_FILE), serde_json::to_vec(&record).unwrap()).unwrap();
    let held = workriver_sidecar::host::lock::try_once(&dir).unwrap();
    let seen = left(&data);
    drop(held);
    let after_lock = left(&data);
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(after_lock.len(), 1, "{after_lock:?}");
    assert!(left(&data).is_empty(), "{:?}", left(&data));
}

// ---- seed -------------------------------------------------------------------------------

/// One value of a row, by its type: a row is a list of them, so no separator in a text can
/// make two rows alike.
#[derive(Debug, PartialEq)]
enum Val {
    Null,
    Int(i64),
    Real(u64),
    Text(String),
    Blob(Vec<u8>),
}

/// Every row of a store's records ([`records`]), every row of every output file and
/// the machine the directory names, ids and times included, each table's rows in the order of
/// all their columns, under keys that cannot meet: `store/<table>`, `file/<agent>/<table>`,
/// `workriver.json`. The data directory's own path, which the records name (the agents' places
/// are under it), is written `<data>`: two runs write two directories.
fn generated(data: &Path) -> BTreeMap<String, Vec<Vec<Val>>> {
    // The records name the real directory. The configured socket keeps the given path.
    let given = data.components().collect::<PathBuf>().display().to_string();
    let at = data.canonicalize().unwrap().display().to_string();
    let dump = |c: &rusqlite::Connection, tables: &[String], prefix: &str, into: &mut BTreeMap<String, Vec<Vec<Val>>>| {
        for t in tables {
            let n = c.query_row(&format!("SELECT COUNT(*) FROM pragma_table_info('{t}')"), [], |r| r.get::<_, i64>(0)).unwrap() as usize;
            let order: Vec<String> = (1..=n).map(|i| i.to_string()).collect();
            let mut st = c.prepare(&format!("SELECT * FROM \"{t}\" ORDER BY {}", order.join(","))).unwrap();
            let rows = st
                .query_map([], |r| {
                    Ok((0..n)
                        .map(|i| match r.get_ref(i).unwrap() {
                            rusqlite::types::ValueRef::Null => Val::Null,
                            rusqlite::types::ValueRef::Integer(v) => Val::Int(v),
                            rusqlite::types::ValueRef::Real(v) => Val::Real(v.to_bits()),
                            rusqlite::types::ValueRef::Text(v) => Val::Text(String::from_utf8_lossy(v).replace(&at, "<data>").replace(&given, "<data>")),
                            rusqlite::types::ValueRef::Blob(v) => Val::Blob(v.to_vec()),
                        })
                        .collect())
                })
                .unwrap()
                .map(Result::unwrap)
                .collect();
            into.insert(format!("{prefix}{t}"), rows);
        }
    };
    let mut out = BTreeMap::new();
    let c = peek(data);
    let tables = records(&c);
    assert!(tables.len() > 20 && tables.iter().any(|t| t == "machine"), "{tables:?}");
    dump(&c, &tables, "store/", &mut out);
    let mut files: Vec<PathBuf> = std::fs::read_dir(data.join("agents")).unwrap().map(|e| e.unwrap().path()).filter(|p| node::procs::instance(p)).map(|p| p.join("output.sqlite")).collect();
    files.sort();
    for f in files {
        let c = rusqlite::Connection::open_with_flags(&f, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        // Every table but `meta`, which holds the file's own identity (random, made by the
        // sidecar crate's writer) and its format: not a row of the output.
        let tables: Vec<String> = c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name <> 'meta' ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        let name = f.parent().unwrap().file_name().unwrap().to_string_lossy().to_string();
        dump(&c, &tables, &format!("file/{name}/"), &mut out);
    }
    out.insert("workriver.json".into(), vec![vec![Val::Text(std::fs::read_to_string(data.join("workriver.json")).unwrap().replace(&at, "<data>").replace(&given, "<data>"))]]);
    // The attachments' bytes, by their names (their hashes, which the rows name).
    let mut files: Vec<String> = std::fs::read_dir(workriver::files::dir(data)).map(|d| d.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    files.sort();
    out.insert("attachments".into(), files.into_iter().map(|f| vec![Val::Text(f)]).collect());
    out
}

#[test]
fn seed_twice_with_one_seed_generates_the_same_rows() {
    let tmp = TempDir::new().unwrap();
    let (a, b, c) = (tmp.path().join("a"), tmp.path().join("b"), tmp.path().join("c"));
    seed(&a, "demo", 7);
    seed(&b, "demo", 7);
    seed(&c, "demo", 8);
    let (ga, gb, gc) = (generated(&a), generated(&b), generated(&c));
    let rows: usize = ga.values().map(Vec::len).sum();
    assert!(rows > 1000 && ga.keys().any(|k| k.ends_with("/event")) && ga["store/machine"].len() == 2, "{rows} rows");
    for (k, v) in &ga {
        assert_eq!(Some(v), gb.get(k), "{k} differs between two runs of one seed");
    }
    assert_eq!(ga.len(), gb.len());
    // The comparison can tell: another seed gives other rows.
    assert_ne!(ga, gc);
}

#[test]
fn the_comparison_of_two_runs_sees_one_changed_value_of_any_table() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let before = generated(&data);
    assert_eq!(before, generated(&data));
    let writer = rusqlite::Connection::open(data.join("workriver.sqlite")).unwrap();
    // A machine's name, the machine table being one like any other.
    assert_eq!(writer.execute("UPDATE machine SET name = 'renamed' WHERE name = 'desk'", []).unwrap(), 1);
    assert_ne!(before, generated(&data), "a machine's name changed");
    // A text that would join two columns into the same words.
    let after = generated(&data);
    assert_eq!(writer.execute("UPDATE machine SET name = 'desk|x' WHERE name = 'renamed'", []).unwrap(), 1);
    assert_ne!(after, generated(&data));
}

/// The tables of a store whose rows are digested: all but [`NOT_RECORDS`].
fn records(c: &rusqlite::Connection) -> Vec<String> {
    node::store::tables(c).into_iter().filter(|t| !NOT_RECORDS.contains(&t.as_str())).collect()
}

/// The tables that are not the records the generator makes, and never were among those
/// digested: the store's own (`meta`), a process's memory of its sidecars (positions), the
/// tokens (secrets drawn at random).
const NOT_RECORDS: &[&str] = &["agent_position", "meta", "token"];

/// What [`earlier_rows`] leaves out: the kinds of records the generator came to write after
/// the rows it pins were made, and the columns added since. A slice that adds a kind adds
/// its rows here (a whole table, or a filter on a table that existed) and its new columns;
/// the pinned digests never change.
// The inputs' tables (A2), attachments (A5b) and page accounts and sessions.
const LATER_TABLES: &[&str] = &["todo", "approval", "approval_answer", "gate_answer", "sweep", "attachment", "account", "session", "manager_move", "task_cause", "task_output", "task_input", "commit_link", "project_rules", "schedule", "question"];
const LATER_COLUMNS: &[(&str, &str)] = &[
    ("intent", "size"),
    // The command table bound at the first machine opening (machines.md 3.3).
    ("machine", "local"),
    ("machine", "command_table"),
    ("machine", "service_start"),
    // The connection time and service version (machines.md 7.1).
    ("machine", "heard_at"),
    ("machine", "version"),
    // The last command's position, mark and answer (data.md 6.1; multi-machine step 3, part 2).
    ("machine", "command_seq"),
    ("machine", "command_mark"),
    ("machine", "command_outcome"),
    // An agent's machine as a column (data.md 2; services.md 11.3 step 1).
    ("agent", "machine_id"),
    // The reason a harness failed to start (data.md 6.1).
    ("agent", "harness_error"),
    // How long a start was up, and the short ones in a row (runtime.md 7, X10).
    ("agent", "up_since"),
    ("agent", "short_runs"),
    // A message's place in its channel, given at the post (services.md 11.3 step 2).
    ("message", "pos"),
    // The page's draft id of the user's post (chat.md 2; page.md P5).
    ("message", "draft"),
    // The kind and values of a notice beside its text.
    ("message", "said"),
    // What a line is for; when it was closed or dropped, by whom and why (data.md 6.1).
    ("line", "purpose"), ("line", "ended_by"), ("line", "ended_at"), ("line", "ended_why"),
    // Whether its repository's source was changed after its end (data.md 6.1).
    ("line", "left_behind"),
    // A waiting gate's card, kept on its task (data.md 6, `card_message_id`).
    ("task", "card_message_id"),
    // A merge request's project, its intent's, read without the intent (data.md 6).
    ("merge_request", "project_id"),
    // What a task's kind says more, who made it, when it was started and delivered (data.md, `task`).
    ("task", "subkind"), ("task", "made_by"), ("task", "started_at"), ("task", "delivered_at"),
    ("task", "counted"),
    // What came of a check (data.md, `evidence`).
    ("evidence", "outcome"),
    // What a finding says besides its text, and the finding a note was added to (data.md 6).
    ("finding", "impact"), ("finding", "places"), ("finding", "suggestion"), ("finding", "external"),
    ("note", "finding_id"),
    // Whose an intent's findings are to decide; who decided one, when, and what it was before.
    ("intent", "findings"), ("finding", "decided_by"), ("finding", "decided_at"), ("finding", "decided_before"),
    // Who dropped a task, when and why.
    ("task", "dropped_by"), ("task", "dropped_at"), ("task", "dropped_why"),
    // What a gate offers the user to pick from, what was picked, and the answer that says so.
    ("task", "options"), ("task", "picked"), ("task", "blocks"),
    // Which of what a task comes after is its main one.
    ("task_dep", "main"),
    // Whether a merge needs the user's yes.
    ("project", "merge_yes"),
    // A frame's bytes as received, in an agent's file (sidecar.md 4.1, format 4). `raw` stays in:
    // the frames here are too short to get smaller, so each is kept as it came, as in format 3.
    ("event", "raw_size"),
];
/// The columns gone since, empty in every row pinned: (table, column, the one it followed).
const GONE_COLUMNS: &[(&str, &str, &str)] = &[("task", "cause", "reviewed_sha"), ("finding", "fix_task_id", "decided_note")];
const LATER_ROWS: &[(&str, &str)] = &[
    // A started to-do's draft, its record card and the card's place in the order.
    ("intent", "id NOT IN (SELECT intent_id FROM todo WHERE intent_id IS NOT NULL)"),
    ("message", "record_kind IS NOT 'todo'"),
    // Each machine's harnesses, which a blind review's worker is made with (T6a).
    ("machine_harness", "0"),
    // The receipts' kind: the user's messages whose rows ended as no kind before ends one,
    // their rows, and the notices of those ends in their threads.
    ("message", workriver::store::seed::NOT_A_RECEIPT),
    // Its workers, whose harness cannot be used: no earlier kind writes that.
    ("agent", "unusable_reason IS NULL"),
    ("delivery", "state NOT IN ('not_done', 'unknown', 'taken_back')"),
    // The inputs (A2): the gates made to answer, which never stay waiting (every gate of the
    // kinds before waits), with what they come after and their posts; the requests' cards;
    // the answers', stops' and closes' deliveries of the user, and those of the gates' answers
    // to their teamleads. The notices of what did not get through are the receipts' filter's.
    ("task", "NOT (kind = 'gate' AND state <> 'waiting')"),
    ("task_dep", "task_id NOT IN (SELECT id FROM task WHERE kind = 'gate' AND state <> 'waiting')"),
    ("message", workriver::store::seed::NOT_AN_INPUT),
    // The checks that failed: every check of the kinds before passed.
    ("evidence", "outcome = 'passed'"),
    // The attachments (A5b): their posts, to nobody (no delivery).
    ("message", workriver::store::seed::NOT_WITH_FILES),
    // What was added to findings and to a task, the tasks dropped, and the notices of both.
    ("note", "0"),
    ("task", "state <> 'dropped'"),
    // The questions with options.
    ("task", "options IS NULL"),
    ("message", workriver::store::seed::NOT_AN_ADDITION),
    ("delivery", "thing_id NOT IN (SELECT id FROM message WHERE record_kind IN ('finding_noted', 'task_noted', 'task_dropped'))"),
    // The findings put off that the user picked, told their teamleads.
    ("message", workriver::store::seed::NOT_PICKED),
    ("delivery", "thing_id NOT IN (SELECT id FROM message WHERE record_kind = 'intent' AND text LIKE 'The user picked %')"),
    (
        "delivery",
        "kind <> 'answer' AND NOT (by = 'human' AND kind IN ('stop', 'close'))
         AND thing_id NOT IN (SELECT m.id FROM message m JOIN task t ON t.id = m.record_id WHERE t.kind = 'gate' AND t.state <> 'waiting')",
    ),
];

/// The tables [`earlier_rows`] does not digest because they only count what another table
/// holds: `counter`, delivery's next number, one more than the deliveries written. Every kind
/// that writes a delivery moves it, so it is taken out of the pin (when the inputs came to
/// write deliveries, A2) and checked against the rows instead
/// ([`a_kind_added_to_the_generator_moves_no_earlier_row`]).
const COUNTS: &[&str] = &["counter"];

/// A digest of each record table's rows (and of each output file's tables, by agent) of a
/// data directory, leaving out [`COUNTS`] and what [`LATER_TABLES`], [`LATER_COLUMNS`] and [`LATER_ROWS`]
/// name: the rows a profile had before those kinds were generated. The directory's path is
/// written `<data>`.
fn earlier_rows(data: &Path) -> BTreeMap<String, String> {
    use sha2::{Digest, Sha256};
    let at = data.canonicalize().unwrap().display().to_string();
    let digest = |c: &rusqlite::Connection, t: &str| -> String {
        let mut cols: Vec<String> = c
            .prepare(&format!("SELECT name FROM pragma_table_info('{t}') ORDER BY cid"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .filter(|n: &String| !LATER_COLUMNS.contains(&(t, n.as_str())))
            .collect();
        let filter: Vec<&str> = LATER_ROWS.iter().filter(|(x, _)| *x == t).map(|(_, f)| *f).collect();
        let filter = if filter.is_empty() { String::new() } else { format!(" WHERE {}", filter.join(" AND ")) };
        // An odd task was research; since the kinds came it is a design or tests in turn.
        // Some accepted findings are revised since that decision came, some deferred ones picked since.
        for (_, gone, after) in GONE_COLUMNS.iter().filter(|(x, ..)| *x == t) {
            let at = cols.iter().position(|n| n == after).unwrap();
            cols.insert(at + 1, gone.to_string());
        }
        let list = cols.iter().map(|n| match (t, n.as_str()) {
            ("task", "kind") => "CASE WHEN kind IN ('design','tests') THEN 'research' ELSE kind END".to_string(),
            // Every line has a repository, a branch and a base, and every task a line: a spike had
            // none of the first two, a gate and an odd task no line.
            ("line", "repository_id" | "branch") => format!("CASE WHEN branch LIKE 'spike/%' THEN NULL ELSE {n} END"),
            ("line", "base") => "NULL".to_string(),
            ("task", "line_id") => "CASE WHEN kind IN ('gate', 'design', 'tests') THEN NULL ELSE line_id END".to_string(),
            ("finding", "state") => "CASE WHEN state = 'revised' THEN 'accepted' WHEN state IN ('scheduled', 'done') THEN 'deferred' ELSE state END".to_string(),
            // One picked was last written when it was put off.
            ("finding", "updated_at") => "CASE WHEN state IN ('scheduled', 'done') THEN decided_at ELSE updated_at END".to_string(),
            // The pick and the yes to a merge are told among the kinds before them: each delivery after one is one further on.
            ("delivery", "no") => "no - (SELECT COUNT(*) FROM delivery d JOIN message m ON m.id = d.thing_id WHERE d.no < delivery.no
                AND (m.record_kind = 'intent' AND m.text LIKE 'The user picked %' OR m.record_id IN (SELECT id FROM task WHERE subkind = 'merge')))".to_string(),
            // A merge request names its line's own branch; the generator had made one up of the line's id.
            ("merge_request", "branch") => "'feat/' || substr(line_id, 31)".to_string(),
            ("message", "text") => "coalesce((SELECT replace(text, 'branch ' || r.branch || ' ', 'branch feat/' || substr(r.line_id, 31) || ' ') FROM merge_request r WHERE r.id = record_id), text)".to_string(),
            // The posts of a merge gate come before some of those read.
            ("chat_read", "upto") => "upto - (SELECT COUNT(*) FROM message m WHERE m.intent_id = chat_read.intent_id AND m.pos <= upto AND m.record_id IN (SELECT id FROM task WHERE subkind = 'merge'))".to_string(),
            (t, n) if GONE_COLUMNS.iter().any(|(x, gone, _)| (*x, *gone) == (t, n)) => "NULL".to_string(),
            _ => format!("\"{n}\""),
        }).collect::<Vec<_>>().join(", ");
        let mut st = c.prepare(&format!("SELECT {list} FROM \"{t}\"{filter}")).unwrap();
        let mut rows: Vec<Vec<u8>> = st
            .query_map([], |r| {
                let mut b = Vec::new();
                for i in 0..cols.len() {
                    let (tag, bytes): (u8, Vec<u8>) = match r.get_ref(i).unwrap() {
                        rusqlite::types::ValueRef::Null => (0, Vec::new()),
                        rusqlite::types::ValueRef::Integer(v) => (1, v.to_be_bytes().to_vec()),
                        rusqlite::types::ValueRef::Real(v) => (2, v.to_bits().to_be_bytes().to_vec()),
                        rusqlite::types::ValueRef::Text(v) => (3, String::from_utf8_lossy(v).replace(&at, "<data>").into_bytes()),
                        rusqlite::types::ValueRef::Blob(v) => (4, v.to_vec()),
                    };
                    b.push(tag);
                    b.extend((bytes.len() as u64).to_be_bytes());
                    b.extend(bytes);
                }
                Ok(b)
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        rows.sort();
        let mut h = Sha256::new();
        h.update(cols.join(",").as_bytes());
        for r in &rows {
            h.update((r.len() as u64).to_be_bytes());
            h.update(r);
        }
        format!("{} {}", rows.len(), h.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>())
    };
    let mut out = BTreeMap::new();
    let c = peek(data);
    let tables = records(&c);
    for t in tables.iter().filter(|t| !LATER_TABLES.contains(&t.as_str()) && !COUNTS.contains(&t.as_str())) {
        out.insert(format!("store/{t}"), digest(&c, t));
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(data.join("agents")).unwrap().map(|e| e.unwrap().path()).filter(|p| node::procs::instance(p)).map(|p| p.join("output.sqlite")).collect();
    files.sort();
    for f in files {
        let c = rusqlite::Connection::open_with_flags(&f, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        // `meta` holds the file's own identity, random: not a row of the output.
        let tables: Vec<String> = c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name <> 'meta' ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        let name = f.parent().unwrap().file_name().unwrap().to_string_lossy().to_string();
        for t in tables {
            out.insert(format!("file/{name}/{t}"), digest(&c, &t));
        }
    }
    out
}


/// The rows of `demo` seed 17 as the generator wrote them before it wrote to-dos (at
/// 4a86edf): [`earlier_rows`]' digest of each table and output file, by this same function
/// run on that tree. Pinned again once, for `message`, `chat_order` and `delivery`, when a
/// blind review's worker came to be made by T6a's one unit: its "Assigned to you" message is
/// written in the claim's unit, before the generator's own write of the worker's row, so the
/// two such messages of this profile take another id from the run's stream; compared row by
/// row with the generator before it, every other value of those three tables is the same.
/// Pinned again once more when chat came to give `pos` at the post (services.md 11.3 step 2):
/// placing what arrived was deleted, and each of its units had drawn a packet mark's id from
/// the run's stream, so every later id of the run moved; and the generator's agents' posts
/// came to be written on the first machine (one writer), on its stream. `message.pos` is a
/// later column; `chat_order` is gone.
/// Pinned again when delivery came to have one keeper (services.md 11.3 step 3): `message`
/// lost the author's turn and generation (no reply tracking), `delivery` lost `handed_to`,
/// `not_made`, `taken_in` and `reply` and has `no` for `arrival_no`, and an effect message
/// names its turn; `delivery_attempt` is gone and the counter is named `delivery`. Compared
/// with the generator before it, on the columns both have: every other value is the same.
/// Pinned again when the merge queue and resending were deleted (services.md U10): the
/// generator no longer queues a request and gives it the turn, so the `merge` table, its four
/// "your turn" messages and their deliveries are gone, `merge_result` lost `with_turn` and
/// `message` lost `resend_of`; each queue and turn unit had drawn a packet mark's id from the
/// run's stream, so every later id moved. Compared with the generator before it, table by table:
/// those are the only counts that changed, but `packet` (14 fewer units) and the plain messages
/// that bring chat to its count (4 more).
/// Pinned again when lists came back whole (services.md U8): `intent` lost `ranked_no`, the
/// number a reading's position skipped what was ranked after it by. Compared with the generator
/// before it, on the columns both have: every value is the same.
/// Pinned again when every process came to serve (services.md 11.3 step 4 (c)): the table that
/// named the one machine serving the page is gone with its one row, and the generator no
/// longer takes that role, a unit that had drawn the row's id and a packet mark's from the
/// run's stream, so every later id moved (and the branch names made of a line's id, with the
/// messages that quote them). Compared with the generator before it, ids blanked: every other
/// table holds the same rows, and `packet` one fewer.
/// Pinned again when the store stopped syncing (services.md 11.3 step 4 (d), commit 2): no
/// unit draws an id for a packet mark any more, so every later id moved (and the output
/// files' keys, made of agent ids); and every machine of the profile writes the one store.
/// The output files' digests are the same. Pinned again in the same step (commit 3) when a
/// message's delivery row came to be written in the unit of its post: `message` lost `ord`
/// and `recipient_side`, a delivery's `no` is given at the post, and the table of arrival
/// marks is gone. The ids did not move; `delivery.state`, `reason` and the rows per agent are
/// those of the generator before it. Pinned the last time in the same step (commit 4) when
/// `owner` left every table: compared with the generator before it on the columns both have,
/// every row is the same but `delivery.no`, now numbered by one counter (whose three rows, one
/// a side, are one), with each agent's rows in the same order. The proof of the whole step
/// compares the generator before it with the one after, ids blanked.
/// Pinned again when a project's approval mode stopped being a setting (every agent starts
/// under `auto`): `project` lost `approvals` and the empty `project_machine` is gone. The
/// project rows written now, with that column put back as the generator gave it (`ask`, then
/// `auto`), give the digest pinned before.
/// Pinned again when a turn's end lost the two fields nobody read (services.md 11.3 step 4
/// (h)): the output files' `turn` rows lost `stopped_by` and `posts`. Compared with the
/// generator before it, row by row: those two keys of the ended turns' bodies are the only
/// difference.
/// Pinned again when a role's row came to be made with its project or its intent (data.md
/// 6.1): each made row draws an id from the run's stream, so every later id moved (and the
/// output files' keys, made of agent ids; their digests are the same). Compared with the
/// generator before it, ids blanked: every table holds the same rows but `agent`, where each
/// teamlead's row is made when its intent is (an earlier `created_at`), and the four intents
/// never delegated have their teamlead's row, `closed` at start 0.
/// Pinned again when "its harness cannot be used now" became a fact beside the state
/// (runtime.md 6): `agent` lost `quota_until` and has `unusable_reason` and `unusable_since`,
/// `machine_harness` lost `quota` and `quota_until`. Compared with the generator before it on
/// the columns both have: every row of every table is the same; the columns gone held
/// nothing but `ok` and null, the new ones hold null.
/// Pinned again when the agent's file got its `entry` table (sidecar.md 4.1): each output
/// file has it, empty (the generator writes no entry yet); every other digest is the same.
/// Pinned again when "closed by the user" came to be read from the start counters (data.md
/// 6.1): `delivery` lost `closed_try` and `intent` lost `human_try`. Compared with the
/// generator before it on the columns both have, ids blanked: every row of every table is
/// the same; the columns gone held 0 (each of the 20 closes, all workriver's, and every
/// intent) and null. The generator writes no close of the user's, so no mark moved.
/// Pinned again when delivery came to be given and stated by the entries (delivery.md R2, R6):
/// `delivery` lost `recipient`, `project_id`, `intent_id` and `at_message` and has
/// `begun_at`; the output files lost `action`, the `outcome` and `used` rows, and have their
/// entries. Compared with the generator before it, column by column on the columns both
/// have: the same 151 rows by their ids; `handed` is `begun` (5), the 145 in effect and the
/// one waiting are as they were; a message's `by` is empty (its sender is its author) and
/// its `generation` is the one its entry states (1, for the 130 begun or in effect); the 20
/// closes have the order number of their kind (100, not 0). Each file's events are the same
/// rows in the same order without the 84 `outcome` and `used` rows (a prompt's row names its
/// `id`, not its `action`), and each action is an entry of the same id, ended `effect`.
/// `counter` pinned again when the receipts' kind came to write delivery rows (page.md
/// section 9), the first kind added since the to-dos that takes delivery numbers: the counter
/// holds the next number, 152 before and 164 now; the kind's 12 rows took 152 to 163, and
/// every earlier row keeps its number (the `delivery` digest, which leaves the kind's rows
/// out, is unchanged). Taken out of the pin ([`COUNTS`]) when the inputs' kind came to take
/// delivery numbers too: it follows from the pinned `delivery` rows. The three files of
/// agents with five ended turns and more pinned again when the output's kind came to write
/// a quota used up and back (`unusable`, `usable`) after every fifth turn: two rows more
/// each, and the later rows' and entries' times 800 ms on; no other row moved.
/// The seven files with a streamed message pinned again when a `delta` row came to say what
/// its text is a piece of (sidecar.md 4.3 `of`, written by the output's kind itself): each
/// delta's body has `"of": "message"`; the same rows, the same count, no other row moved.
/// Pinned again when W12 came to write its notice to the teamlead ("This intent is delegated to
/// you.", agents-cli.md 5.2) in its own unit: the seed delegates through W12, so each of the six
/// delegated intents has that message and its delivery, drawn from the run's one stream of ids;
/// the managers' words, which fill up to the profile's messages, are six fewer, and the ids
/// drawn after the first notice moved (the agents' files are named by their agents' ids).
const DEMO_17_BEFORE_TODOS: &[(&str, &str)] = &[
    ("file/019b76df-1027-7001-b7cb-b7b134d86198/entry", "5 d28289121b1fa58143fc2f09c0c3cdddccadd5126b03d844c853af038d4817d8"),
    ("file/019b76df-1027-7001-b7cb-b7b134d86198/event", "66 05efac5d98e2d8a26cfc35b2a47d44d7b5a78981d2fd26cf43a82e9501f37e2b"),
    ("file/019b76df-1027-7001-b7cb-b7b134d86198/sqlite_sequence", "1 423fcc20ed691a40084161bc30a6c49cf6299898a563de2376a759db73bf6dc7"),
    ("file/019b76e3-5ea2-7001-bfb7-059fd7d13107/entry", "5 58aacf39c062270d20f2c104eaf850ad4818323033d15631fd2f8564aabd321b"),
    ("file/019b76e3-5ea2-7001-bfb7-059fd7d13107/event", "68 b9104a8c70059316fd21375519f18c7e444dd9277376536e25a3bf4431841148"),
    ("file/019b76e3-5ea2-7001-bfb7-059fd7d13107/sqlite_sequence", "1 69620e62e3ef506f4aa90f782f903d69bd6c3e6a98d810bf82de025974ff8596"),
    ("file/019b76e3-5ea2-7006-9c85-649b41efeb30/entry", "7 0bdabcebdea670da90813560c009baebce9c9f312d4bdb0eaa0c4de9cadf83c5"),
    ("file/019b76e3-5ea2-7006-9c85-649b41efeb30/event", "81 d212fff69417106f7fa50e59c69e581c0273a8f0fde71bf01042712828a4837e"),
    ("file/019b76e3-5ea2-7006-9c85-649b41efeb30/sqlite_sequence", "1 097d75f6331a8749be922def3f145232919f583e2d4116a65a5c0b70663fd999"),
    ("file/019b885f-3322-7001-9e9e-18344e0da358/entry", "8 7400502a8fe49fdd945e7720d5decbd71c42652346c3956f1af00f9c96083cbe"),
    ("file/019b885f-3322-7001-9e9e-18344e0da358/event", "104 8601f7272523a8f6a3604cb3f62c731a40824add1db5544b8a6d2f14a09e5c62"),
    ("file/019b885f-3322-7001-9e9e-18344e0da358/sqlite_sequence", "1 69fb302fd1363ec176a853d155d4d992d474ccabcd2cedf87dfdf35db53717c5"),
    ("file/019b888c-5e60-7002-828e-d97110231897/entry", "5 d7a5cb3cb03b5489110063abd58635d63feb9b01ff775cd5cf92598e0240a11b"),
    ("file/019b888c-5e60-7002-828e-d97110231897/event", "70 38ef05b7a14d9802aceb93b72564b2dcfbf3b14c7d76f29f2f6c5e2615116e99"),
    ("file/019b888c-5e60-7002-828e-d97110231897/sqlite_sequence", "1 482dd2337f2a329d4062c452fad9a5fa548ef6de41539649bcde90065d70530b"),
    ("file/019b911d-1d62-7001-b0ca-66e1db87a345/entry", "8 85c198130d390d9f1878ab2880c205f59475dc400e71023a4063e19d3345d8ba"),
    ("file/019b911d-1d62-7001-b0ca-66e1db87a345/event", "107 c60736a2cc64b1dcb2e589cb56c4933384940f4380fc088953a3a626d2755688"),
    ("file/019b911d-1d62-7001-b0ca-66e1db87a345/sqlite_sequence", "1 d36bd1f8d225a08d063fc5e36feb92a7a307c66a9b37fe8f19e2f41a7950335e"),
    ("file/019b9164-84d9-7002-a995-466ce4a43818/entry", "5 d3979545aec333f175aae41b41fc45b90c9cf99e3cfe4298db0891b2369bc380"),
    ("file/019b9164-84d9-7002-a995-466ce4a43818/event", "68 295f1e898f5dd2399fbc3586b94489d8b06d10c7cc2290f5af42af3f93a92311"),
    ("file/019b9164-84d9-7002-a995-466ce4a43818/sqlite_sequence", "1 69620e62e3ef506f4aa90f782f903d69bd6c3e6a98d810bf82de025974ff8596"),
    ("store/agent", "34 0c82d1e16ef2c972d665a8ee34d8c25e173adca9bb48c6db7816e431f0cea526"),
    ("store/chat_read", "2 851eb1e847aa433c8514c29978dbb44f4c8d056b10f343a13bd7831423a7972d"),
    ("store/delivery", "157 04154a64d68125137a43bdf3194b13b89184fe8eb5af31216a96fbc1ec091ddc"),
    ("store/evidence", "16 dbcfbdb7725caf59e2ec64293e93108865ff6e1899b0524053c5b1196c1856f0"),
    ("store/finding", "50 2aae0ccf82ce0e5b8068c20d28c7d361234fb1f0d31fafc9897adfa9af3d5082"),
    ("store/intent", "8 fb2e455caf28f97542ddfa671936c9e93ab97f6bf216c82761569c4fa8007928"),
    ("store/line", "14 34e89b03d3c0c5de0170cb4645399e2f801eb33d4fb6956601dbab2c0cf865c1"),
    ("store/machine", "2 243a101a4d539176c13178949f8af86aba1cf794e32bc75442c8b75b983c2fd4"),
    ("store/machine_harness", "0 83665d68d527edc24e61a0fa6772ebedd64f81b1b21e3831fa2a7b671c282c76"),
    ("store/merge_request", "4 a6ed4ce3fecc25f4141a7f18ad1da2ff95e420f346af6600232dd773c8dbcd63"),
    ("store/merge_result", "4 7804314a39388db60b82e9cf4a557dacb1f1b52676cddcf4ddfe80c5911b77b2"),
    // A task's cards name their event since the page's cards (page.md 8.1): 82 of these rows
    // changed `record_kind` from `task` to `assigned`, `delivered`, `gate` or `gate_answered`,
    // and nothing else; with those mapped back to `task` the digest was the one pinned before
    // (0059e4c1…).
    // The 60 task roots here now say "A task was created." The titles stay on the tasks.
    // The two waiting gate cards have no recipient. Reading just their recipients
    // as human again gives the previous digest (3cca7fb9…). Approval cards are outside this pin.
    // The 44 assignments now also name the evidence command. Reading their text without
    // that sentence again gives the previous digest (9f85be01…).
    // They now also say how a check that passed or failed is recorded; with the sentence as it
    // was the digest is the one before (e20e8877…).
    // They now say to start the task first, then to read it and the input it names; with the
    // words as they were the digest is the one before (8a465903…).
    // They now say to deliver as the end of `task show` says; with the command as it was the digest
    // is the one before (777df0dc…).
    ("store/message", "400 4cfb120be680535c744938ea76d600f9cbfa9dd3f9bf6f445345081d6e0c5b25"),
    ("store/note", "0 0bb5e864c14bf4ffc6f9ffb1bb1a3c672732fb22ac12c0954709b72b698befd6"),
    ("store/project", "2 e295245d16c85166723c800cb3ec844adf29fda1ea7a09eef28fcf666e648ef0"),
    ("store/reminder", "0 dc290a8e49d711500b631084284873d9854e05e3083d0ae09cb34eec1c0ca6ff"),
    ("store/repository", "5 e7e3fa34c3a2d2323f577c19f7bffcfaa33d4abe2a7e6530381eec41e082b5fe"),
    ("store/task", "60 70cd3cf208a22c9308c389b43fb0a7c827afd0fe71ed68fe55c08bd05eea897e"),
    ("store/task_dep", "28 b85651b8afacf436bddbb3c811f3b364cb08a252e3c1033d594033328e0fa155"),
    ("store/team", "6 8f1728c3ece229ab791d66aed6d3517b64831f8747ddf933c3f1dc906abc0d54"),
];

/// A kind added to the generator moves no row of the kinds before it (the module's rule):
/// `demo` seed 17 has the rows it had before the to-dos, beside the to-dos' own.
#[test]
fn a_kind_added_to_the_generator_moves_no_earlier_row() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 17);
    let now = earlier_rows(&data);
    let before: BTreeMap<String, String> = DEMO_17_BEFORE_TODOS.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let differ: Vec<String> = before.keys().chain(now.keys()).collect::<std::collections::BTreeSet<_>>().into_iter().filter(|k| before.get(*k) != now.get(*k)).map(|k| format!("{k}: {:?} then, {:?} now", before.get(k), now.get(k))).collect();
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    let c = peek(&data);
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM manager_move"), 0);
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM account"), 0);
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM session"), 0);
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM token WHERE kind NOT IN ('agent', 'sidecar')"), 0);
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM machine WHERE command_seq = 0 AND command_mark IS NULL AND command_outcome IS NULL"), 2);
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM machine WHERE julianday(heard_at) = julianday(created_at) AND version IS NULL"), 2);
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM line WHERE (state = 'open') != (ended_at IS NULL)"), 0);
    // The next written number, left out of the pin, is one above the last written: no later
    // delivery can take a number one has.
    assert_eq!(one::<i64>(&c, "SELECT next FROM counter WHERE name = 'delivery'"), one::<i64>(&c, "SELECT MAX(no) + 1 FROM delivery"), "delivery's counter");
    // What the pinned comparison leaves out of `task`: the mix of kinds as it is now, a review's
    // and a gate's own kind, who made each and when.
    let mix: Vec<(String, Option<String>, i64)> = c
        .prepare("SELECT kind, subkind, COUNT(*) FROM task WHERE state <> 'dropped' GROUP BY 1, 2 ORDER BY 1, 2")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(mix.iter().map(|(k, s, n)| (k.as_str(), s.as_deref(), *n)).collect::<Vec<_>>(), [
        ("design", None, 1),
        ("gate", Some("decide"), 2),
        ("gate", Some("merge"), 4),
        ("gate", Some("test"), 5),
        ("implement", None, 40),
        ("review", Some("architecture-review"), 2),
        ("review", Some("code-review"), 8),
        ("review", Some("security-review"), 6),
        ("tests", None, 1),
    ]);
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM task WHERE made_by = '' OR (state = 'delivered') != (delivered_at IS NOT NULL) OR (state IN ('doing', 'delivered') AND started_at IS NULL)"), 0);
    assert!(one::<i64>(&c, "SELECT COUNT(*) FROM evidence WHERE outcome = 'failed'") > 0, "a check that failed is there to be drawn");
    // The to-dos are there beside them, with their drafts and cards.
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM todo"), 9);
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM message WHERE record_kind = 'todo'"), 2);
}

/// The shapes perf.md 1 asks of a profile, for A0's tables: the one check of a profile's
/// shape, given the numbers to meet.
struct Shape {
    projects: usize,
    machines: usize,
    intents: usize,
    lines: usize,
    tasks: usize,
    findings: usize,
    messages: usize,
    agents: usize,
    /// The longest channel at least, then the next ones each over.
    longest_channel: usize,
    channels_over: (usize, usize),
    longest_thread: usize,
    threads_over: (usize, usize),
    /// Hundredths of the messages that are 2 to 20 KB.
    long_messages: usize,
    live: usize,
    live_agents: usize,
    needing_you: usize,
    /// Lines, tasks and findings of the largest intent.
    large: Option<(usize, usize, usize)>,
    /// The to-dos: open, archived, started.
    todos: (usize, usize, usize),
    /// The posts with files (A5b).
    file_posts: usize,
    /// The days from the first message to the last, at most.
    days: u64,
}

/// The year of perf.md 1, its numbers written here: never read from the generator's profile.
const YEAR: Shape = Shape {
    projects: 6,
    machines: 4,
    intents: 1500,
    lines: 3500,
    tasks: 30_000,
    findings: 45_000,
    messages: 500_000,
    agents: 12_000,
    longest_channel: 60_000,
    channels_over: (5, 10_000),
    longest_thread: 800,
    threads_over: (20, 300),
    long_messages: 5,
    live: 60,
    live_agents: 200,
    needing_you: 30,
    large: Some((120, 1500, 4000)),
    // perf.md names none: the generator's own numbers (profile.rs).
    todos: (120, 60, 20),
    // perf.md names none: about one post in 120 (the manager, 2026-12-10; profile.rs).
    file_posts: 4_000,
    // 26 times today's two weeks.
    days: 364,
};

impl Shape {
    /// What a profile declares, as the generator's parameters say: for a profile perf.md gives
    /// no numbers to (the year scaled down), whose check is only that the generator does what
    /// it is asked, on the year's shapes. DERIVED from the profile under test, so it cannot
    /// catch a change of the profile itself: [`YEAR`] does.
    fn declared(p: &Profile) -> Shape {
        Shape {
            projects: p.projects,
            machines: p.machines,
            intents: p.intents,
            lines: p.lines,
            tasks: p.tasks,
            findings: p.findings,
            messages: p.messages,
            agents: p.agents,
            longest_channel: p.long_channels[0],
            channels_over: (p.long_channels.len() - 1, p.long_channels[1..].iter().copied().min().unwrap_or(0).saturating_sub(1)),
            longest_thread: p.long_threads[0],
            threads_over: (p.long_threads.len() - 1, p.long_threads[1..].iter().copied().min().unwrap_or(0).saturating_sub(1)),
            long_messages: p.long_messages,
            live: p.live,
            live_agents: p.live_agents,
            needing_you: p.needing_you,
            large: p.large,
            todos: (p.open_todos, p.archived_todos, p.started_todos),
            file_posts: p.file_posts,
            days: p.days,
        }
    }
}

/// The counts and shapes of `want` in the seeded directory `data`.
fn has_shape(data: &Path, want: &Shape) {
    let c = peek(data);
    let n = |sql: &str| one::<i64>(&c, sql) as usize;
    let list = |sql: &str| -> Vec<usize> { c.prepare(sql).unwrap().query_map([], |r| r.get::<_, i64>(0)).unwrap().map(|x| x.unwrap() as usize).collect() };
    // The counts.
    assert_eq!(n("SELECT COUNT(*) FROM project"), want.projects);
    assert_eq!(n("SELECT COUNT(*) FROM machine"), want.machines);
    // The intents and messages perf.md counts; a started to-do's draft and card come beside
    // them (`todos` below).
    assert_eq!(n("SELECT COUNT(*) FROM intent"), want.intents + want.todos.2);
    assert_eq!(n("SELECT COUNT(*) FROM intent WHERE id NOT IN (SELECT intent_id FROM todo WHERE intent_id IS NOT NULL)"), want.intents);
    assert_eq!(n("SELECT COUNT(*) FROM line"), want.lines);
    // The tasks perf.md counts; the gates the inputs made to answer come beside them, none
    // left waiting (A2).
    // and so do the two dropped, one by the teamlead and one by the user, each with why.
    assert_eq!(n("SELECT COUNT(*) FROM task WHERE NOT (kind = 'gate' AND state <> 'waiting') AND state <> 'dropped' AND options IS NULL"), want.tasks);
    // Two questions with options: one waits, one was answered with an option and its note.
    assert_eq!(list("SELECT COUNT(*) FROM task WHERE options IS NOT NULL GROUP BY state, picked ORDER BY state"), [1, 1]);
    assert_eq!(n("SELECT COUNT(*) FROM task t JOIN gate_answer a ON a.id = t.answer_id AND a.option = t.picked AND a.text <> '' WHERE t.result = 'answered'"), 1);
    assert_eq!(n("SELECT COUNT(*) FROM task WHERE state = 'dropped'"), 2);
    assert_eq!(n("SELECT COUNT(*) FROM task WHERE state = 'dropped' AND dropped_by = 'human' AND dropped_at > created_at AND dropped_why <> ''"), 1);
    assert_eq!(n("SELECT COUNT(*) FROM task WHERE state = 'dropped' AND dropped_by <> 'human' AND dropped_at > created_at AND dropped_why <> ''"), 1);
    assert_eq!(n("SELECT COUNT(*) FROM task WHERE kind = 'gate' AND subkind <> 'merge' AND state <> 'waiting'"), 4);
    // Each merge requested was agreed to, for its commit and from its line's own branch.
    let agreed = "SELECT COUNT(*) FROM merge_request r JOIN line l ON l.id = r.line_id AND l.branch = r.branch
        JOIN task t ON t.line_id = r.line_id AND t.subkind = 'merge' AND t.reviewed_sha = r.head_sha AND t.result = 'done'";
    let all = n("SELECT COUNT(*) FROM merge_request");
    assert_eq!((n(agreed), n("SELECT COUNT(*) FROM task WHERE subkind = 'merge'")), (all, all));
    // Every kind is among them, and every reviewer.
    assert_eq!(n("SELECT COUNT(DISTINCT kind) FROM task"), 6);
    assert_eq!(n("SELECT COUNT(DISTINCT subkind) FROM task WHERE kind = 'review'"), 3);
    assert_eq!(n("SELECT COUNT(*) FROM finding"), want.findings);
    // The receipts' kind's messages and notices, and its workers, come beside them too; and
    // the inputs' posts (A2): the requests' cards, the posts of the gates made to answer.
    let receipts = format!("SELECT COUNT(*) FROM message WHERE NOT ({})", workriver::store::seed::NOT_A_RECEIPT);
    let notices = n("SELECT COUNT(*) FROM delivery WHERE state = 'unknown' OR (state = 'not_done' AND NOT (kind = 'stop' AND reason IS 'turn_ended'))");
    assert_eq!(n(&receipts), want.projects * 6 + notices);
    let inputs = format!("SELECT COUNT(*) FROM message WHERE NOT ({})", workriver::store::seed::NOT_AN_INPUT);
    // And the attachments' posts (A5b), each with its files.
    let with_files = format!("SELECT COUNT(*) FROM message WHERE NOT ({})", workriver::store::seed::NOT_WITH_FILES);
    assert_eq!(n(&with_files), want.file_posts);
    assert_eq!(n("SELECT COUNT(*) FROM attachment WHERE size < 1024 OR size > 50 * 1024"), 0, "each file 1 to 50 KiB");
    // Each finding added to has a line of its reviewer's, which the teamlead is told, and a picture
    // of the teamlead's.
    let additions = format!("SELECT COUNT(*) FROM message WHERE NOT ({})", workriver::store::seed::NOT_AN_ADDITION);
    let pictures = n("SELECT COUNT(*) FROM attachment WHERE owner = 'note'");
    assert!(pictures > 0);
    assert_eq!(n("SELECT COUNT(*) FROM note WHERE agent_id IS NOT NULL"), 2 * pictures);
    // The user's, one on a finding and one on a task at work.
    assert_eq!(n("SELECT COUNT(*) FROM note WHERE agent_id IS NULL AND finding_id IS NOT NULL"), 1);
    assert_eq!(n("SELECT COUNT(*) FROM note n JOIN task t ON t.id = n.task_id WHERE n.agent_id IS NULL AND n.finding_id IS NULL AND t.state = 'doing'"), 1);
    assert!(n("SELECT COUNT(*) FROM finding WHERE state = 'revised'") > 0);
    // Findings put off: some still are, some are picked, some of those done, each by a task delivered.
    let picked = format!("SELECT COUNT(*) FROM message WHERE NOT ({})", workriver::store::seed::NOT_PICKED);
    for state in ["deferred", "scheduled", "done"] {
        assert!(n(&format!("SELECT COUNT(*) FROM finding WHERE state = '{state}'")) > 0, "{state}");
    }
    let by = "FROM finding f JOIN task_cause c ON c.finding_id = f.id JOIN task t ON t.id = c.task_id JOIN task r ON r.id = f.task_id JOIN message m ON m.record_kind = 'intent' AND m.text LIKE 'The user picked %' || f.id || '%'";
    assert_eq!(n("SELECT COUNT(*) FROM finding WHERE state = 'done'"), n("SELECT COUNT(*) FROM task_cause"));
    // Made after the review that found it and after the pick.
    assert_eq!(n("SELECT COUNT(*) FROM task_cause"), n(&format!("SELECT COUNT(*) {by} WHERE t.state = 'delivered' AND r.delivered_at <= m.created_at AND m.created_at < t.created_at")));
    assert_eq!(n("SELECT COUNT(*) FROM message"), n(&picked) + want.messages + want.todos.2 + n(&receipts) + n(&inputs) + n(&with_files) + n(&additions));
    assert_eq!(
        n(&format!(
            "SELECT COUNT(*) FROM message WHERE record_kind IS NOT 'todo' AND {} AND {} AND {} AND {} AND {}",
            workriver::store::seed::NOT_A_RECEIPT,
            workriver::store::seed::NOT_AN_INPUT,
            workriver::store::seed::NOT_WITH_FILES,
            workriver::store::seed::NOT_AN_ADDITION,
            workriver::store::seed::NOT_PICKED
        )),
        want.messages
    );
    // The agents ever started: a role's row never started (start 0) is not one.
    assert_eq!(n("SELECT COUNT(*) FROM agent WHERE generation > 0 AND unusable_reason IS NULL"), want.agents);
    assert_eq!(n("SELECT COUNT(*) FROM agent WHERE unusable_reason IS NOT NULL"), 3);
    // Long channels and threads, the longest first.
    let (more, over) = want.channels_over;
    let channels = list(&format!("SELECT COUNT(*) AS k FROM message WHERE intent_id IS NOT NULL AND thread_root IS NULL GROUP BY intent_id ORDER BY k DESC LIMIT {}", more + 1));
    assert!(channels.len() == more + 1 && channels[0] >= want.longest_channel && channels[1..].iter().all(|k| *k > over), "channels {channels:?}");
    let (more, over) = want.threads_over;
    let threads = list(&format!("SELECT COUNT(*) AS k FROM message WHERE thread_root IS NOT NULL GROUP BY thread_root ORDER BY k DESC LIMIT {}", more + 1));
    assert!(threads.len() == more + 1 && threads[0] >= want.longest_thread && threads[1..].iter().all(|k| *k > over), "threads {threads:?}");
    // Long messages (2 to 20 KB): their share, within a point.
    let long = n("SELECT COUNT(*) FROM message WHERE length(text) BETWEEN 2048 AND 20480");
    let share = long as f64 * 100.0 / want.messages as f64;
    assert!((share - want.long_messages as f64).abs() <= 1.0, "{long} long messages: {share:.2}%");
    // Many at once: the intents under way, on every machine they can be, the live agent rows,
    // the intents with a gate waiting for the user.
    assert_eq!(n("SELECT COUNT(*) FROM intent WHERE state = 'delegated'"), want.live);
    assert_eq!(n("SELECT COUNT(DISTINCT machine_id) FROM intent WHERE state = 'delegated'"), want.live.min(want.machines));
    assert_eq!(n("SELECT COUNT(*) FROM agent WHERE state <> 'closed' AND unusable_reason IS NULL"), want.live_agents);
    assert_eq!(n("SELECT COUNT(DISTINCT intent_id) FROM task WHERE kind = 'gate' AND state = 'waiting'"), want.needing_you);
    // Each of them has a request of one of its workers waiting beside its gate (A2): what
    // "needs you" lists of it is whole.
    assert_eq!(n("SELECT COUNT(*) FROM approval WHERE state = 'pending'"), want.needing_you);
    assert_eq!(
        n("SELECT COUNT(DISTINCT g.intent_id) FROM approval a JOIN agent g ON g.id = a.agent_id AND g.role = 'worker' AND g.state <> 'closed'
           WHERE a.state = 'pending' AND a.generation = g.generation
           AND EXISTS (SELECT 1 FROM task t WHERE t.intent_id = g.intent_id AND t.kind = 'gate' AND t.state = 'waiting')"),
        want.needing_you
    );
    // The large intent.
    if let Some(large) = want.large {
        let have: (i64, i64, i64) = c
            .query_row(
                "SELECT (SELECT COUNT(*) FROM line l WHERE l.intent_id = i.id), (SELECT COUNT(*) FROM task t WHERE t.intent_id = i.id AND t.subkind IS NOT 'merge'),
                        (SELECT COUNT(*) FROM finding f JOIN task t ON t.id = f.task_id WHERE t.intent_id = i.id)
                 FROM intent i ORDER BY 2 DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((have.0 as usize, have.1 as usize, have.2 as usize), large);
    }
    // The to-dos in each state; a started one names a draft of its title, with its card.
    let todos = (n("SELECT COUNT(*) FROM todo WHERE state = 'open'"), n("SELECT COUNT(*) FROM todo WHERE state = 'archived'"), n("SELECT COUNT(*) FROM todo WHERE state = 'started'"));
    assert_eq!(todos, want.todos);
    let begun = n("SELECT COUNT(*) FROM todo t JOIN intent i ON i.id = t.intent_id AND i.title = t.title AND i.state = 'draft' AND i.size IS t.size
                   WHERE t.state = 'started' AND EXISTS (SELECT 1 FROM message m WHERE m.record_kind = 'todo' AND m.record_id = t.id AND coalesce(m.intent_id, '') = '')");
    assert_eq!(begun, want.todos.2);
    has_days(data, want.days);
}

/// The records span the profile's days: from the first message to the last, at most that
/// many and more than nine tenths of them.
fn has_days(data: &Path, days: u64) {
    let c = peek(data);
    let (first, last): (String, String) = c.query_row("SELECT MIN(created_at), MAX(created_at) FROM message", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let t = |s: &str| humantime::parse_rfc3339(s).unwrap();
    let span = t(&last).duration_since(t(&first)).unwrap().as_secs_f64() / 86_400.0;
    assert!(span <= days as f64 && span > days as f64 * 0.9, "{span:.2} days from {first} to {last}, for {days}");
}

/// The year itself takes minutes in a release build and about an hour in a debug one: run it
/// with `cargo test --release -p workriver --test dev -- --ignored seed_year_has_perfs_shapes`.
/// The default suite runs the same generator and the same check on the year scaled down.
#[test]
#[ignore = "the year profile: run in a release build (see the comment)"]
fn seed_year_has_perfs_shapes() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("year");
    let report = seed(&data, "year", 1);
    has_shape(&data, &YEAR);
    eprintln!("year: {report}");
}

#[test]
fn seed_year_scaled_down_has_perfs_shapes() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("year-10");
    seed(&data, "year/10", 1);
    has_shape(&data, &Shape::declared(&profile::named("year/10").unwrap()));
}

/// The demo's to-dos, for the page: some in each state, sizes on to-dos and intents, a
/// restored one among the open ones, the order not the order they were added in.
#[test]
fn the_demo_has_to_dos_in_each_state_and_sizes() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let c = peek(&data);
    let n = |sql: &str| one::<i64>(&c, sql);
    for (state, want) in [("open", 5), ("archived", 2), ("started", 2)] {
        assert_eq!(n(&format!("SELECT COUNT(*) FROM todo WHERE state = '{state}'")), want, "{state}");
    }
    assert!(n("SELECT COUNT(DISTINCT project_id) FROM todo WHERE state = 'open'") >= 2, "in every project");
    assert!(n("SELECT COUNT(DISTINCT size) FROM todo") == 3 && n("SELECT COUNT(*) FROM todo WHERE size IS NULL") > 0, "every size, and none");
    assert!(n("SELECT COUNT(DISTINCT size) FROM intent") == 3 && n("SELECT COUNT(*) FROM intent WHERE size IS NULL") > 0, "every size, and none");
    assert!(n("SELECT COUNT(*) FROM todo WHERE added_by = 'human'") > 0 && n("SELECT COUNT(*) FROM todo WHERE added_by <> 'human'") > 0, "by the user and by a manager");
    // Restored: open, last written after a later one was added.
    assert!(n("SELECT COUNT(*) FROM todo t WHERE t.state = 'open' AND EXISTS (SELECT 1 FROM todo u WHERE u.created_at > t.created_at AND u.rank < t.rank AND u.project_id = t.project_id AND u.state = 'open')") > 0, "an order that is not the order of adding");
}

/// The demo's inputs, for the page (page.md 21.3, A2): requests of every kind, pending and
/// settled each way, with the user's answers and what became of them; gates answered both
/// ways and each refusal the generator can make; the user's stops, closes and sweeps.
#[test]
fn the_demo_has_inputs_of_every_kind() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let c = peek(&data);
    let rows = |sql: &str| -> Vec<String> { c.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect() };
    let n = |sql: &str| one::<i64>(&c, sql);
    // Several intents would do. The three workers with unusable harnesses share
    // one delegated intent on the first machine.
    assert!(n("SELECT count(*) FROM intent i JOIN machine m ON i.machine_id=m.id WHERE m.local=1 AND i.state='delegated'") > 1);
    assert_eq!(n("SELECT count(*) FROM (SELECT i.id FROM agent a JOIN intent i ON i.id=a.intent_id AND i.project_id=a.project_id
        JOIN machine m ON m.id=i.machine_id WHERE m.local=1 AND i.state='delegated' AND a.machine_id=m.id
        AND a.role='worker' AND a.unusable_reason IS NOT NULL GROUP BY i.id HAVING count(*)=3)"), 1);
    // Only one worker restarted without a close. The user's close settled its earlier start.
    assert_eq!(n("SELECT count(*) FROM agent WHERE role='worker' AND generation>1 AND closed_generation IS NULL"), 1);
    assert_eq!(n("SELECT count(*) FROM delivery d JOIN agent a ON d.agent_id=a.id WHERE a.role='worker'
        AND a.closed_generation IS NULL AND d.generation=a.generation-1 AND d.by='human' AND d.kind='close' AND d.state='effect'"), 1);
    // Requests: every kind; pending, answered, withdrawn, gone; each with its card.
    assert_eq!(rows("SELECT DISTINCT kind FROM approval ORDER BY kind"), ["command", "denied", "file", "permissions", "question"]);
    assert_eq!(rows("SELECT DISTINCT coalesce(settled_how, state) FROM approval ORDER BY 1"), ["answered", "gone", "pending", "withdrawn"]);
    assert_eq!(n("SELECT COUNT(*) FROM approval a WHERE NOT EXISTS (SELECT 1 FROM message m WHERE m.id = a.card AND m.record_kind = 'approval' AND m.record_id = a.id)"), 0);
    assert_eq!(n("SELECT COUNT(*) FROM approval WHERE shape = 'form' AND kind = 'question'"), 1);
    // Answers: each a delivery, that got through or came after its request ended, with the
    // notice on the request's card.
    assert_eq!(rows("SELECT d.state || coalesce(' ' || d.reason, '') FROM approval_answer x JOIN delivery d ON d.thing_id = x.id ORDER BY 1"), ["effect", "effect", "effect", "effect", "not_done request_ended"]);
    // Only the failed answer and unreadable stop leave unread notices. The late stop stays quiet.
    assert_eq!(rows("SELECT d.kind || ' ' || d.reason FROM message m JOIN delivery d ON d.thing_id = m.record_id
        LEFT JOIN chat_read r ON r.project_id = m.project_id AND r.intent_id = coalesce(m.intent_id, '') AND r.thread_root = coalesce(m.thread_root, '')
        WHERE m.record_kind = 'delivery_failed' AND m.recipient = 'human' AND d.kind IN ('answer', 'stop')
          AND m.void_at IS NULL AND m.pos > coalesce(r.upto, 0) ORDER BY 1"),
        ["answer request_ended", "stop cannot_read"]);
    // Gates: both results, and the refusals; beside the yes to each merge.
    assert_eq!(rows("SELECT result || ' ' || progress || coalesce(' ' || reason, '') FROM gate_answer WHERE task_id NOT IN (SELECT id FROM task WHERE subkind = 'merge') ORDER BY 1"), [
        "answered confirmed",
        "done confirmed",
        "done not_accepted already_answered",
        "done not_accepted no_target",
        "done not_accepted not_waiting",
        "problem confirmed"
    ]);
    // The user's stops and closes: both stop results, a close that took effect, and both waiting.
    assert_eq!(rows("SELECT kind || ' ' || state || coalesce(' ' || reason, '') FROM delivery WHERE by = 'human' AND kind IN ('stop', 'close') ORDER BY 1"), [
        "close effect",
        "close waiting",
        "stop not_done cannot_read",
        "stop not_done turn_ended",
        "stop waiting"
    ]);
    // Sweeps: confirmed with what each process came to, and one still owed by a machine the
    // first machine's service never acts for.
    assert_eq!(rows("SELECT progress FROM sweep ORDER BY 1"), ["accepted", "confirmed", "confirmed"]);
    assert_eq!(n("SELECT COUNT(*) FROM sweep WHERE progress = 'confirmed' AND result LIKE '%\"unverifiable\":[{%'"), 1);
    let first: String = one(&c, "SELECT machine_id FROM agent WHERE role = 'manager' ORDER BY created_at LIMIT 1");
    assert_eq!(n(&format!("SELECT COUNT(*) FROM sweep WHERE progress = 'accepted' AND machine_id = '{first}'")), 0);
}

/// Every `delta` row the seed writes says an `of` of the page's type
/// (`workriver_sidecar::testing::page_delta_of`), whose reader fails at once on any other.
/// Red: an `of` the page does not draw, or none.
#[test]
fn the_seed_s_deltas_are_of_the_page_s_type() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let page = workriver_sidecar::testing::page_delta_of();
    let mut seen = 0;
    for e in std::fs::read_dir(data.join("agents")).unwrap() {
        let at = e.unwrap().path();
        if !node::procs::instance(&at) {
            continue;
        }
        let c = rusqlite::Connection::open_with_flags(at.join("output.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let of: Vec<Option<String>> = c.prepare("SELECT json_extract(body, '$.of') FROM event WHERE kind = 'delta'").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        for o in of {
            assert!(o.as_ref().is_some_and(|o| page.contains(o)), "{o:?} in {} is not of the page's DeltaOf {page:?}", at.display());
            seen += 1;
        }
    }
    assert!(seen > 0, "the demo streams messages");
}

/// The demo's attachments, for the page (page.md 21.3, A5b): posts with files in project and
/// intent channels, of each kind the page shows, one or two files a post, none with a
/// delivery; each file 1 to 50 KiB, on disk under the hash of its bytes, and no
/// file there that no row names.
#[test]
fn the_demo_has_attachments_of_every_kind_the_page_shows() {
    use sha2::{Digest, Sha256};
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let c = peek(&data);
    let rows = |sql: &str| -> Vec<String> { c.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect() };
    let n = |sql: &str| one::<i64>(&c, sql);
    let posts = format!("SELECT id FROM message WHERE NOT {}", workriver::store::seed::NOT_WITH_FILES);
    assert_eq!(rows(&posts).len(), 24);
    // Beside the posts: a check's, a delivery's, a finding's and an addition's, for the panel.
    assert_eq!(rows("SELECT DISTINCT owner FROM attachment ORDER BY 1"), ["evidence", "finding", "message", "note"]);
    assert!(n("SELECT COUNT(*) FROM message WHERE record_kind = 'delivered' AND id IN (SELECT owner_id FROM attachment)") > 0);
    assert_eq!(rows("SELECT DISTINCT mime FROM attachment ORDER BY 1"), ["application/octet-stream", "image/svg+xml", "text/markdown", "text/plain"]);
    assert!(n("SELECT COUNT(*) FROM (SELECT owner_id FROM attachment WHERE owner = 'message' GROUP BY owner_id HAVING COUNT(*) = 2)") > 0, "a post with two files");
    assert_eq!(rows("SELECT DISTINCT CASE WHEN intent_id IS NULL THEN 'project' ELSE 'intent' END FROM message WHERE record_kind IS NULL AND id IN (SELECT owner_id FROM attachment) ORDER BY 1"), ["intent", "project"]);
    assert_eq!(n(&format!("SELECT COUNT(*) FROM delivery WHERE thing_id IN ({posts})")), 0);
    assert_eq!(n("SELECT COUNT(*) FROM attachment WHERE size < 1024 OR size > 50 * 1024"), 0);
    let named: BTreeSet<String> = rows("SELECT DISTINCT sha256 FROM attachment").into_iter().collect();
    let dir = workriver::files::dir(&data);
    let on_disk: BTreeSet<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(on_disk, named, "every named file there, and no other");
    for f in &on_disk {
        let bytes = std::fs::read(dir.join(f)).unwrap();
        assert_eq!(&Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect::<String>(), f);
    }
}

#[test]
fn a_scale_that_cannot_keep_the_years_shapes_is_refused() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("year-1500");
    let out = Command::new(EXE).args(["seed", "--data"]).arg(&data).args(["--profile", "year/1500"]).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && said.contains("year/1500"), "{} {said}", out.status);
    // Refused before anything is made.
    assert!(!data.exists());
}

#[test]
fn the_store_opens_what_seed_wrote() {
    if crate::alone::in_parent() { return }
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 5);
    // The owners' reads read it.
    {
        let b = open(&data);
        let facts = TestFacts::default();
        let user = user(&b, &facts);
        let projects = b.read(|v| Ok::<_, workriver_unit::Fault>(projects::open_projects(&b, v, &user))).unwrap().unwrap();
        assert_eq!(projects.len(), 2);
        let longest: String = one(&peek(&data), "SELECT intent_id FROM message WHERE intent_id IS NOT NULL AND thread_root IS NULL GROUP BY intent_id ORDER BY COUNT(*) DESC LIMIT 1");
        let intent = IntentId::parse(&longest).unwrap();
        let shown = b.read(|v| workriver::work::intent(&b, v, &intent)).unwrap().expect("its intent");
        assert_eq!(shown.id, intent);
        let b = Arc::new(b);
        let chat = Reader::<Sqlite>::reader(Arc::clone(&b), |b: &Sqlite, v: &workriver::store::View<'_>, i: &IntentId| workriver::work::team_of(b, v, i).map(|t| t.map(|(project, _)| project)));
        let page = b
            .read(|v| {
                let scope = access::chat::scope(&user.principal(v).unwrap()).unwrap();
                Ok::<_, workriver_unit::Fault>(chat.read(v, &scope, Place { channel: Channel::Intent(intent.clone()), root: None }, None, 50).unwrap())
            })
            .unwrap();
        assert_eq!(page.messages.len(), 50);
        assert!(page.older.is_some());
    }
    // The daemon opens it, and serves.
    let serve = Serve::start(&data).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(listens(serve.port));
    serve.end();
}

/// `seed` with the file mode mask `mask` in its process.
fn seed_masked(data: &Path, profile: &str, seed: u64, mask: libc::mode_t) {
    let mut cmd = Command::new(EXE);
    cmd.args(["seed", "--data"]).arg(data).args(["--profile", profile, "--seed", &seed.to_string()]);
    masked(&mut cmd, mask);
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "seed {profile}: {}", String::from_utf8_lossy(&out.stderr));
}

fn masked(cmd: &mut Command, mask: libc::mode_t) {
    use std::os::unix::process::CommandExt;
    // SAFETY: umask touches nothing but the child's own mask, and is safe after a fork.
    unsafe {
        cmd.pre_exec(move || {
            libc::umask(mask);
            Ok(())
        })
    };
}

/// The agent rows not closed, grouped: (on this machine, role, state, generation, how many).
fn agents_now(data: &Path) -> Vec<(bool, String, String, i64, i64)> {
    let me = workriver::settings::read(data).unwrap().machine_id;
    node::store::open_agents(&peek(data), me.as_str())
}

/// Every agent row whole, for telling whether any changed.
fn agent_rows(data: &Path) -> Vec<Vec<Val>> {
    let c = peek(data);
    let n = c.query_row("SELECT COUNT(*) FROM pragma_table_info('agent')", [], |r| r.get::<_, i64>(0)).unwrap() as usize;
    let mut st = c.prepare("SELECT * FROM agent ORDER BY id").unwrap();
    st.query_map([], |r| {
        Ok((0..n)
            .map(|i| match r.get_ref(i).unwrap() {
                rusqlite::types::ValueRef::Null => Val::Null,
                rusqlite::types::ValueRef::Integer(v) => Val::Int(v),
                rusqlite::types::ValueRef::Real(v) => Val::Real(v.to_bits()),
                rusqlite::types::ValueRef::Text(v) => Val::Text(String::from_utf8_lossy(v).into_owned()),
                rusqlite::types::ValueRef::Blob(v) => Val::Blob(v.to_vec()),
            })
            .collect())
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

/// What `serve` makes of the demo (`dev::seed::profile`, "After serve"): the first machine's
/// managers and live teamleads started again as generation 2, one teamlead at work on the
/// message its harness holds a turn open on, the others idle; its live workers stopped (the
/// three of the receipts' kind among them, one of them on its second start); the
/// other machine's agents as that machine left them (two teamleads idle, a worker
/// working, one lost); twenty closed.
fn after_serve_on_demo() -> Vec<(bool, String, String, i64, i64)> {
    let row = |here: bool, role: &str, state: &str, generation: i64, n: i64| (here, role.to_string(), state.to_string(), generation, n);
    vec![
        row(true, "manager", "idle", 2, 2),
        row(true, "teamlead", "idle", 2, 1),
        row(true, "teamlead", "working", 2, 1),
        row(true, "worker", "stopped", 1, 4),
        row(true, "worker", "stopped", 2, 1),
        row(false, "teamlead", "idle", 1, 2),
        row(false, "worker", "lost", 1, 1),
        row(false, "worker", "working", 1, 1),
    ]
}

/// A seeded directory is a daemon's directory after it stopped: `serve` on it does what the
/// product does at a start, and it succeeds, whatever the file mode mask the seed and the
/// daemon ran with; then nothing changes.
#[test]
fn serve_on_a_seeded_demo_starts_its_agents_again_and_settles() {
    if crate::alone::in_parent() { return }
    for mask in [0o022, 0o077] {
        let tmp = TempDir::new().unwrap();
        let data = tmp.path().join("demo");
        seed_masked(&data, "demo", 1, mask);
        let port = free_port();
        let mut cmd = Serve::command(&data, port);
        masked(&mut cmd, mask);
        let mut serve = Serve::spawn(cmd, &data, &tmp.path().join("serve.log"), Duration::from_secs(60), Some(mask)).unwrap();
        // The states it comes to, once the agents started again have taken what waited for
        // them (a second of no change to any row).
        let want = after_serve_on_demo();
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut rows = agent_rows(&data);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let now = agent_rows(&data);
            if now == rows && agents_now(&data) == want {
                break;
            }
            rows = now;
            assert!(Instant::now() < deadline, "mask {mask:o}: {:?}\n{}", agents_now(&data), serve.log());
        }
        assert_eq!(one::<i64>(&peek(&data), "SELECT COUNT(*) FROM agent WHERE state = 'closed' AND generation > 0"), 20);
        // The receipts' kind's workers keep what their harness cannot do.
        assert_eq!(one::<i64>(&peek(&data), "SELECT COUNT(*) FROM agent WHERE unusable_reason IS NOT NULL AND state = 'stopped'"), 3);
        // The teamleads of the intents never delegated: their rows, never started, stay so.
        assert_eq!(one::<i64>(&peek(&data), "SELECT COUNT(*) FROM agent WHERE generation = 0"), 4);
        // Settled: no agent row changes for five seconds more, nothing is refused or retried.
        std::thread::sleep(Duration::from_secs(5));
        assert!(rows == agent_rows(&data), "mask {mask:o}: an agent row changed\n{}", serve.log());
        let log = serve.log();
        assert!(!log.contains("WARN") && !log.contains("ERROR"), "mask {mask:o}:\n{log}");
        // The daemon runs, with a sidecar and a harness for each of the four agents it started.
        assert!(matches!(serve.child.try_wait(), Ok(None)), "the daemon runs");
        assert_eq!(left(&data).len(), 8, "{:?}", left(&data));
        // Spawn consumed the first binding. A reconnect has the same start,
        // so check every later binding through EOF, once the agents settled.
        serve.stop().unwrap();
        assert!(!serve.stdout.iter().any(|l| l.starts_with("bound ")), "machine rebound\n{log}");
    }
}

/// The user's marker is consumed by the one process it was given to (page.md 21.2 rule 2
/// point 3): `serve` on a seeded demo, started with the marker and a stray `WORKRIVER_*`,
/// removes both from its own environment before it starts anything. Each process tells its
/// own environment's names (none is read from another process): the login shell `serve`
/// reads PATH from (a child of the daemon, so the daemon's environment as it starts
/// children) holds no `WORKRIVER_*`; a sidecar exactly its two tokens and the agent's marker;
/// a harness exactly its token, the marker, `WORKRIVER_HOME` and `WORKRIVER_PORT`.
#[test]
fn the_users_marker_reaches_no_process_serve_starts() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let names = tmp.path().join("names");
    std::fs::create_dir(&names).unwrap();
    // A login shell that tells its environment's names, then does what it was asked.
    let shell = node::login_shell(tmp.path(), "env | sed 's/=.*//' > \"$FAKE_ENV_NAMES/login-$$.part\" && mv \"$FAKE_ENV_NAMES/login-$$.part\" \"$FAKE_ENV_NAMES/login-$$\"");
    let port = free_port();
    let mut cmd = Serve::command(&data, port);
    cmd.env("WORKRIVER_STRAY", "1").env(workriver::dev::ENV_NAMES, &names).env("SHELL", &shell);
    let serve = Serve::spawn(cmd, &data, &tmp.path().join("serve.log"), Duration::from_secs(60), None).unwrap();
    // Each role's files, once the four agents the demo starts again have a sidecar and a
    // harness each.
    let told = |role: &str| -> Vec<Vec<String>> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(&names).unwrap() {
            let n = e.unwrap().file_name().to_string_lossy().into_owned();
            if n.starts_with(&format!("{role}-")) && !n.ends_with(".part") {
                let text = std::fs::read_to_string(names.join(&n)).unwrap();
                v.push(text.lines().filter(|l| l.starts_with("WORKRIVER_")).map(str::to_owned).collect::<std::collections::BTreeSet<_>>().into_iter().collect());
            }
        }
        v
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while told("login").is_empty() || told("host").len() < 4 || told("harness").len() < 4 {
        assert!(Instant::now() < deadline, "login {:?} host {:?} harness {:?}\n{}", told("login"), told("host"), told("harness"), serve.log());
        std::thread::sleep(Duration::from_millis(100));
    }
    for l in told("login") {
        assert!(l.is_empty(), "the login shell was given {l:?}");
    }
    for h in told("host") {
        assert_eq!(h, ["WORKRIVER_AGENT", "WORKRIVER_AGENT_TOKEN", "WORKRIVER_SIDECAR_TOKEN"], "a sidecar");
    }
    for h in told("harness") {
        assert_eq!(h, ["WORKRIVER_AGENT", "WORKRIVER_HOME", "WORKRIVER_PORT", "WORKRIVER_TOKEN"], "a harness");
    }
    serve.end();
}

/// A seeded fact is written once and everything that shows it agrees: an agent's row and its
/// output file tell the same generation, session and turns; the file has the kinds of
/// sidecar.md 4.3 such a history has, a closed agent's its close; a closed agent's tokens are
/// ended and its close carried out on the side that keeps its deliveries.
#[test]
fn an_agents_row_and_its_output_file_tell_one_history() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 2);
    let c = peek(&data);
    let mut files = 0;
    let mut closed_files = 0;
    let mut out_and_back = 0;
    for e in std::fs::read_dir(data.join("agents")).unwrap() {
        let dir = e.unwrap().path();
        if !node::procs::instance(&dir) {
            continue;
        }
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700, "{}", dir.display());
        let id = dir.file_name().unwrap().to_string_lossy().into_owned();
        let (generation, session, turn, ended, state): (i64, String, i64, Option<i64>, String) =
            c.query_row("SELECT generation, session, turn, ended_turn, state FROM agent WHERE id = ?1", [&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap();
        let f = rusqlite::Connection::open_with_flags(dir.join("output.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let q = |sql: &str| -> Vec<String> { f.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect() };
        // One generation, the row's; launched in the row's session.
        let gens: Vec<i64> = f.prepare("SELECT DISTINCT generation FROM event").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(gens, vec![generation]);
        assert_eq!(q("SELECT json_extract(body, '$.session') FROM event WHERE kind = 'launch'"), vec![session.clone()]);
        assert_eq!(q("SELECT json_extract(body, '$.session') FROM event WHERE kind = 'state' ORDER BY seq LIMIT 1"), vec![session]);
        // Its turns: the last started is the row's turn, the last ended its ended turn.
        let last: i64 = f.query_row("SELECT MAX(turn) FROM event WHERE kind = 'turn'", [], |r| r.get(0)).unwrap();
        let last_ended: Option<i64> = f.query_row("SELECT MAX(turn) FROM event WHERE kind = 'turn' AND json_extract(body, '$.phase') = 'ended'", [], |r| r.get(0)).unwrap();
        assert_eq!((last, last_ended), (turn, ended), "agent {id}");
        // The kinds of such a history.
        let kinds = q("SELECT DISTINCT kind FROM event ORDER BY kind");
        for k in ["launch", "state", "prompt", "turn", "reasoning", "delta", "message", "tool", "notice", "compacted", "frame", "other"] {
            assert!(kinds.iter().any(|x| x == k), "agent {id}: no {k} in {kinds:?}");
        }
        // Each ended turn with its usage and whole diff; a file's change with its diff.
        assert_eq!(one::<i64>(&f, "SELECT COUNT(*) FROM event WHERE kind = 'turn' AND json_extract(body, '$.phase') = 'ended' AND (json_extract(body, '$.diff') IS NULL OR json_extract(body, '$.usage') IS NULL)"), 0);
        assert!(one::<i64>(&f, "SELECT COUNT(*) FROM event WHERE kind = 'tool' AND json_extract(body, '$.tool') = 'file' AND json_extract(body, '$.diff') IS NOT NULL") > 0);
        // A quota used up after every fifth turn that a later one follows, back before it:
        // each `unusable` the row just before a `usable`.
        let unusable = q("SELECT e.turn || ' ' || json_extract(e.body, '$.reason') || ' ' || (SELECT n.kind FROM event n WHERE n.seq = e.seq + 1) FROM event e WHERE e.kind = 'unusable' ORDER BY e.seq");
        let fifths: Vec<String> = (1..turn).filter(|t| t % 5 == 0).map(|t| format!("{t} quota usable")).collect();
        assert_eq!(unusable, fifths, "agent {id}");
        out_and_back += unusable.len();
        // Each prompt has its entry, ended in effect: the model's first output came.
        assert_eq!(one::<i64>(&f, "SELECT COUNT(*) FROM event e WHERE e.kind = 'prompt' AND NOT EXISTS (SELECT 1 FROM entry n WHERE n.id = json_extract(e.body, '$.id') AND n.state = 'ended' AND n.result = 'effect')"), 0);
        // How it ended.
        let end = q("SELECT kind FROM event ORDER BY seq DESC LIMIT 1").remove(0);
        match state.as_str() {
            "closed" => {
                closed_files += 1;
                assert_eq!(end, "closed", "agent {id}");
                // Its close: the entry ended in effect, and the close's delivery row says so.
                let entry: String = f.query_row("SELECT id FROM entry WHERE kind = 'close' AND state = 'ended' AND result = 'effect'", [], |r| r.get(0)).unwrap();
                let thing = entry.strip_prefix("close:").unwrap();
                assert_eq!(one::<String>(&c, &format!("SELECT state FROM delivery WHERE thing_id = '{thing}' AND agent_id = '{id}' AND kind = 'close'")), "effect");
            }
            "stopped" => assert_eq!(end, "stopped", "agent {id}"),
            _ => assert!(end == "state" || end == "delta", "agent {id} {state}: ends with {end}"),
        }
        files += 1;
    }
    assert!(files >= 7 && closed_files >= 1 && out_and_back >= 1, "{files} files, {closed_files} closed, {out_and_back} quotas out and back");
    // A closed agent's tokens are ended, as its close ended them.
    assert_eq!(one::<i64>(&c, "SELECT COUNT(*) FROM token t JOIN agent a ON a.id = t.agent_id WHERE a.state = 'closed' AND t.ended_at IS NULL"), 0);
    assert!(one::<i64>(&c, "SELECT COUNT(*) FROM token t JOIN agent a ON a.id = t.agent_id WHERE a.state = 'closed'") > 0);
}

fn claim(given: &Path) -> anyhow::Result<workriver::dev::Claim> {
    workriver::dev::claim(&workriver::node::data_dir(given)?, given)
}

/// A marker's tag is the data directory's own (sidecar.md 6.2): made once, kept in it, never a
/// constant and never of the machine id (two seeds of one seed name one machine). Two
/// directories seeded alike have the same agent and generation and two markers, so a daemon
/// of one never admits a process of the other's by its marker; a directory keeps its tag.
#[test]
fn each_data_directory_has_a_tag_of_its_own_and_keeps_it() {
    let t = TempDir::new().unwrap();
    let mut seen = Vec::new();
    for dir in ["a", "b"] {
        let d = t.path().join(dir);
        seed(&d, "demo", 7);
        let (id, generation): (String, i64) =
            peek(&d).query_row("SELECT id, generation FROM agent WHERE role = 'manager' ORDER BY id LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let tag = workriver::agents::sidecars::read_tag(&d).unwrap().expect("a seeded directory has its tag");
        let claim = claim(&d).unwrap();
        assert_eq!(claim.tag, tag, "the tag is kept in its directory");
        let target = t.path().join(format!("tag-{dir}"));
        std::fs::rename(d.join("tag"), &target).unwrap();
        std::os::unix::fs::symlink(target, d.join("tag")).unwrap();
        assert!(workriver::agents::sidecars::read_tag(&d).is_err());
        seen.push((id, generation, tag));
    }
    assert_eq!((&seen[0].0, seen[0].1), (&seen[1].0, seen[1].1), "the two seeds name one agent and generation");
    assert_ne!(seen[0].2, seen[1].2, "two data directories have one tag");
}

/// The dev entry opens `<data>/lock` as `node` does, by the one function: a lock that is a FIFO
/// is refused at once (no wait for a writer's reader), one that is a link is refused and what
/// it names is not made, and nothing of the directory (its machine) is written before.
#[test]
fn a_lock_that_is_no_regular_file_is_refused_at_once_with_nothing_written() {
    use std::os::unix::fs::DirBuilderExt;
    let t = TempDir::new().unwrap();
    let fifo = t.path().join("fifo");
    std::fs::DirBuilder::new().mode(0o700).create(&fifo).unwrap();
    assert!(Command::new("mkfifo").arg(fifo.join("lock")).status().unwrap().success());
    let (tx, rx) = std::sync::mpsc::channel();
    let d = fifo.clone();
    std::thread::spawn(move || tx.send(claim(&d).map(|_| ()).map_err(|e| e.to_string())));
    let r = rx.recv_timeout(Duration::from_secs(5));
    if r.is_err() {
        // Let the waiting open go, so the thread ends.
        let _ = std::fs::File::open(fifo.join("lock"));
    }
    assert!(matches!(r, Ok(Err(_))), "a FIFO lock: {r:?}");
    assert!(!fifo.join("workriver.json").exists(), "the machine was written");

    let link = t.path().join("link");
    std::fs::DirBuilder::new().mode(0o700).create(&link).unwrap();
    std::os::unix::fs::symlink(link.join("elsewhere"), link.join("lock")).unwrap();
    assert!(claim(&link).is_err(), "a lock that is a link was taken");
    assert!(!link.join("elsewhere").exists(), "what the link names was made");
    assert!(!link.join("workriver.json").exists(), "the machine was written");
}

/// A3a's measurement (page.md 21.3, 21.7): chat's reads on the longest channel of a seeded
/// directory, each the median of 7 runs in one process: the first page, a page around a
/// message in the middle, catching up 1,000 newer by `read_after`, catching up with nothing
/// new, the user's unread rows, and a page of long threads (page.md 21.2 item 1): the
/// longest thread's root and twenty roots of 320 replies each, with their counts. The
/// profile gives each long thread its own intent, so that page is made for the measurement,
/// last, on the directory itself: the twenty roots and their replies are written into the
/// longest thread's channel right after its root, and the page is read around that root.
/// `A3A_SEEDED` names a seeded directory to read and change so (it gets a
/// page session); without it `year/10` is seeded into a temporary one. Run in a release build: `A3A_SEEDED=<dir> cargo test --release -p
/// workriver --test dev -- --ignored --nocapture chats_reads_on_the_longest_channel`.
#[test]
#[ignore = "a measurement: run in a release build (see the comment)"]
fn chats_reads_on_the_longest_channel() {
    if crate::alone::in_parent() { return }
    use workriver_chat::{Scope, Within};
    let tmp = TempDir::new().unwrap();
    let data = match std::env::var_os("A3A_SEEDED") {
        Some(d) => PathBuf::from(d),
        None => {
            let d = tmp.path().join("year-10");
            seed(&d, "year/10", 1);
            d
        }
    };
    let c = peek(&data);
    let longest: String = one(&c, "SELECT intent_id FROM message WHERE intent_id IS NOT NULL AND thread_root IS NULL GROUP BY intent_id ORDER BY COUNT(*) DESC LIMIT 1");
    let messages: i64 = c.query_row("SELECT count(*) FROM message WHERE intent_id = ?1", [&longest], |r| r.get(0)).unwrap();
    let main: i64 = c.query_row("SELECT count(*) FROM message WHERE intent_id = ?1 AND thread_root IS NULL", [&longest], |r| r.get(0)).unwrap();
    let (thread_root, replies): (String, i64) = c.query_row("SELECT thread_root, count(*) FROM message WHERE thread_root IS NOT NULL GROUP BY thread_root ORDER BY 2 DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    let thread_intent: String = c.query_row("SELECT intent_id FROM message WHERE id = ?1", [&thread_root], |r| r.get(0)).unwrap();
    drop(c);
    let b = open(&data);
    let facts = TestFacts::default();
    let user = user(&b, &facts);
    let b = Arc::new(b);
    let chat = Reader::<Sqlite>::reader(Arc::clone(&b), |b: &Sqlite, v: &workriver::store::View<'_>, i: &IntentId| workriver::work::team_of(b, v, i).map(|t| t.map(|(project, _)| project)));
    let scope: Scope = b.read(|v| Ok::<_, workriver_unit::Fault>(access::chat::scope(&user.principal(v).unwrap()).unwrap())).unwrap();
    let place = Place { channel: Channel::Intent(IntentId::parse(&longest).unwrap()), root: None };
    let median = |f: &dyn Fn() -> usize| -> (Duration, usize) {
        let mut runs: Vec<(Duration, usize)> = (0..7)
            .map(|_| {
                let t = Instant::now();
                let n = f();
                (t.elapsed(), n)
            })
            .collect();
        runs.sort();
        runs[3]
    };
    let read = |f: &dyn Fn(&workriver::store::View<'_>) -> workriver_chat::Result<usize>| -> usize { b.read(|v| f(v)).unwrap() };
    eprintln!("longest channel: {messages} messages, {main} on its main line; longest thread: {replies} replies");
    let first = median(&|| read(&|v| Ok(chat.read(v, &scope, place.clone(), None, 50)?.messages.len())));
    eprintln!("first page (read from the newest, 50): {:?} for {} messages", first.0, first.1);
    let middle: workriver_chat::MessageId = b
        .read(|v| {
            let mut p = chat.read(v, &scope, place.clone(), None, 200)?;
            for _ in 0..(main / 2 / 200) {
                p = chat.read(v, &scope, place.clone(), p.older.clone(), 200)?;
            }
            Ok::<_, workriver_chat::Error>(p.messages[0].id.clone())
        })
        .unwrap();
    let around = median(&|| read(&|v| Ok(chat.read_around(v, &scope, place.clone(), middle.clone(), 50)?.messages.len())));
    eprintln!("around a message in the middle (50): {:?} for {} messages", around.0, around.1);
    // 1,000 back from the newest, then forward to the end, 50 a page.
    let from = b
        .read(|v| {
            let mut p = chat.read(v, &scope, place.clone(), None, 200)?;
            for _ in 0..4 {
                p = chat.read(v, &scope, place.clone(), p.older.clone(), 200)?;
            }
            Ok::<_, workriver_chat::Error>(chat.read_around(v, &scope, place.clone(), p.messages[0].id.clone(), 1)?.upto)
        })
        .unwrap();
    let pages = std::cell::Cell::new(0);
    let slowest = std::cell::Cell::new(Duration::ZERO);
    let catch = median(&|| {
        let mut seen = 0;
        let mut at = from.clone();
        let mut n = 0;
        loop {
            let t = Instant::now();
            let p = b.read(|v| chat.read_after(v, &scope, place.clone(), at.clone(), 50)).unwrap();
            slowest.set(slowest.get().max(t.elapsed()));
            seen += p.messages.len();
            n += 1;
            match p.newer {
                Some(c) => at = c,
                None => break,
            }
        }
        pages.set(n);
        seen
    });
    eprintln!("catching up {} newer: {:?} in {} pages of 50 ({:?} a page, the slowest {:?})", catch.1, catch.0, pages.get(), catch.0 / pages.get(), slowest.get());
    let upto = b.read(|v| Ok::<_, workriver_chat::Error>(chat.read(v, &scope, place.clone(), None, 1)?.upto)).unwrap();
    let at_end = median(&|| read(&|v| Ok(chat.read_after(v, &scope, place.clone(), upto.clone(), 50)?.messages.len())));
    eprintln!("catching up with nothing new (after the first page's upto): {:?}", at_end.0);
    let projects = b.read(|v| Ok::<_, workriver_chat::Error>(workriver::projects::open_projects_here(&*b, v)?.into_iter().map(|p| p.id).collect())).unwrap();
    for (what, within) in [("every open project", Within::Projects(projects)), ("the longest channel", Within::Place(place.clone()))] {
        let rows = median(&|| read(&|v| Ok(chat.unread_messages(v, &scope, within.clone(), None, 50)?.messages.len())));
        eprintln!("unread rows, first page of 50, {what}: {:?} for {} rows", rows.0, rows.1);
    }
    // The longest thread: its newest page, then all of it forward from its root.
    let root = workriver_chat::MessageId::parse(&thread_root).unwrap();
    let thread = Place { channel: Channel::Intent(IntentId::parse(&thread_intent).unwrap()), root: Some(root.clone()) };
    let newest = median(&|| read(&|v| Ok(chat.read(v, &scope, thread.clone(), None, 50)?.messages.len())));
    eprintln!("the longest thread, its newest page (50): {:?} for {} messages", newest.0, newest.1);
    let whole = median(&|| {
        read(&|v| {
            let mut p = chat.read_around(v, &scope, thread.clone(), root.clone(), 50)?;
            let mut seen = p.messages.len();
            while let Some(at) = p.newer.clone() {
                p = chat.read_after(v, &scope, thread.clone(), at, 50)?;
                seen += p.messages.len();
            }
            Ok(seen)
        })
    });
    eprintln!("the longest thread forward from its root, 50 a page: {:?} for {} messages", whole.0, whole.1);
    // The page of long threads, on the store opened again after it is written (chat looks at
    // what came when it opens, as it does in the unit that writes).
    drop(chat);
    drop(b);
    long_threads_beside(&data, &thread_root, 20, 320);
    let b = open(&data);
    let b = Arc::new(b);
    let chat = Reader::<Sqlite>::reader(Arc::clone(&b), |b: &Sqlite, v: &workriver::store::View<'_>, i: &IntentId| workriver::work::team_of(b, v, i).map(|t| t.map(|(project, _)| project)));
    let thread_place = Place { channel: Channel::Intent(IntentId::parse(&thread_intent).unwrap()), root: None };
    let page = median(&|| {
        b.read(|v| {
            let p = chat.read_around(v, &scope, thread_place.clone(), root.clone(), 50)?;
            let counts: Vec<u32> = p.messages.iter().filter_map(|m| m.replies).map(|r| r.all).filter(|&n| n > 0).collect();
            assert_eq!(counts.iter().filter(|&&n| n == 320).count(), 20, "twenty of 320 on the page: {counts:?}");
            assert!(counts.contains(&(replies as u32)), "the longest thread's root: {counts:?}");
            Ok::<_, workriver_chat::Error>(counts.iter().sum::<u32>() as usize)
        })
        .unwrap()
    });
    eprintln!("a page around the longest thread's root, with twenty of 320 after it (50): {:?}, {} replies counted", page.0, page.1);
}

/// Writes `roots` roots of `each` replies into the channel of the thread `root`, right after
/// `root` on the main line: every row of the channel above `root` moves up by `roots`, so the
/// channel's `pos` stay whole. The replies go after the channel's last row.
fn long_threads_beside(data: &Path, root: &str, roots: u32, each: u32) {
    let w = rusqlite::Connection::open(data.join("workriver.sqlite")).unwrap();
    // A directory measured before has them.
    if w.query_row("SELECT EXISTS (SELECT 1 FROM message WHERE id LIKE '0193ffff-%')", [], |r| r.get(0)).unwrap() {
        return;
    }
    w.execute_batch("BEGIN").unwrap();
    let (at, top): (i64, i64) = w
        .query_row(
            "SELECT r.pos, (SELECT max(o.pos) FROM message o WHERE o.project_id = r.project_id AND o.intent_id IS r.intent_id)
               FROM message r WHERE r.id = ?1 AND r.thread_root IS NULL",
            [root],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    // The rows above `root` move in place, which no unit does (a `pos` is given once).
    w.execute(
        "UPDATE message SET pos = pos + ?2
          WHERE pos > ?3 AND project_id = (SELECT project_id FROM message WHERE id = ?1) AND intent_id IS (SELECT intent_id FROM message WHERE id = ?1)",
        rusqlite::params![root, roots, at],
    )
    .unwrap();
    // The roots at `at` + 1 to `at` + `roots`; the replies after the channel's last row, in the
    // order they were written.
    node::store::thread_roots(&w, root, roots, at);
    node::store::thread_replies(&w, root, roots, each, top);
    w.execute_batch("COMMIT").unwrap();
}

/// The machine entry is for the user's own launch. It owns no public command yet.
#[test]
fn the_machine_entry_is_hidden() {
    let help = Command::new(EXE).arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(!String::from_utf8(help.stdout).unwrap().lines().any(|l| l.trim_start().starts_with("machine ")));
}
#[test]
fn seeded_output_matches_each_local_file_except_one_unsent_history() {
    let tmp = TempDir::new().unwrap();
    let data = tmp.path().join("demo");
    seed(&data, "demo", 1);
    let data = data.canonicalize().unwrap();
    let db = rusqlite::Connection::open_with_flags(data.join("output.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let machine = rusqlite::Connection::open_with_flags(data.join("agents/machine.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut missing = 0;
    let mut copied = 0;
    for dir in std::fs::read_dir(data.join("agents")).unwrap() {
        let dir = dir.unwrap().path();
        if !node::procs::instance(&dir) { continue }
        let agent = dir.file_name().unwrap().to_str().unwrap();
        let source = rusqlite::Connection::open_with_flags(dir.join("output.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let file = workriver_sidecar::file::Reader::open(&dir.join("output.sqlite")).unwrap().file().unwrap();
        let launch = workriver_sidecar::launch::Launch::read(&dir).unwrap();
        let pos: Option<u64> = db.query_row("SELECT max(seq) FROM output_file WHERE agent_id=?1 AND file=?2 AND generation=?3",
            (agent,&file,launch.generation), |r| r.get(0)).unwrap();
        assert_eq!(launch.agent,agent);
        assert!(machine.query_row("SELECT may_have_run FROM beside JOIN action USING(id) WHERE agent=?1 AND generation=?2",
            (agent,launch.generation),|r|r.get::<_,bool>(0)).unwrap());
        let Some(pos) = pos else { missing += 1; continue };
        assert_eq!(pos, one::<u64>(&source, "SELECT max(seq) FROM event"));
        let bodies: String = db.query_row("SELECT group_concat(body,'' ORDER BY seq,part) FROM output WHERE agent_id=?1 AND file=?2", [agent,&file], |r| r.get(0)).unwrap();
        assert!(bodies == one::<String>(&source,"SELECT group_concat(body,'' ORDER BY seq) FROM event WHERE kind!='frame'"));
        copied += 1;
    }
    assert_eq!(missing, 1);
    assert!(copied > 0);
    assert_eq!(copied, one::<usize>(&db,"SELECT count(*) FROM output_file"));
}
