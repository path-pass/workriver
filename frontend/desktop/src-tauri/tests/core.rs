//! The core's three commands and the start, with no window (client.md 3; page.md 21.7, C1):
//! a core of the test's own where a behaviour of the core must be chosen, the real development
//! executable (`WORKRIVER_NEXT_EXE`) where the real one can show it. Every data directory, home
//! and port is the test's own.

mod common;

use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};

use common::*;
use workriver_desktop::core::Core;
use workriver_desktop::login::Env;
use workriver_desktop::start::{self, Shown, Why};

fn env(pairs: &[(&str, &Path)]) -> Env {
    pairs.iter().map(|(k, v)| (OsString::from(k), v.as_os_str().to_os_string())).collect()
}

/// The client's own environment as the Dock gives it: the login shell, a home, and the
/// stand-in's directory; nothing of workriver's.
fn own(dir: &Path, shell: &Path, data: &Path) -> Env {
    let mut e = env(&[("SHELL", shell), ("HOME", dir), ("WORKRIVER_NEXT_DATA", data)]);
    e.push(("PATH".into(), "/usr/bin:/bin".into()));
    e
}

/// The core found as the client finds it, with `own`.
fn found(dir: &Path, own: &Env) -> Core {
    start::find(own, dir).unwrap_or_else(|w| panic!("no core: {w:?}"))
}

/// A core of the test's own, found through a login shell whose PATH has it.
fn fake(dir: &Path) -> Core {
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    fake_core(&bin);
    let shell = login_shell(dir, &[&bin]);
    found(dir, &own(dir, &shell, &dir.join("data")))
}

fn fake_dir(dir: &Path) -> std::path::PathBuf {
    dir.join("bin")
}

/// The real development executable, found through a login shell whose PATH has it, on a new
/// private data directory; its port the system's.
fn real(dir: &Path) -> (Core, std::path::PathBuf) {
    let bin = real_core_dir(dir);
    let data = data_dir(dir);
    let shell = login_shell(dir, &[&bin]);
    (found(dir, &own(dir, &shell, &data)), data)
}

fn workrivers(lines: &[String]) -> Vec<&str> {
    lines.iter().filter(|l| l.starts_with("WORKRIVER_")).map(String::as_str).collect()
}

/// Rule 2, point 5: each command's environment is built by the client: the login shell's, with
/// every `WORKRIVER_*` removed (one its profile set included), and `WORKRIVER_USER=1` for
/// `open` and `serve` alone.
#[test]
fn open_and_serve_get_the_marker_and_status_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let core = fake(dir.path());
    let bin = fake_dir(dir.path());
    std::fs::write(bin.join("open.txt"), "http://127.0.0.1:4000/#code=x\n").unwrap();
    let _ = core.status();
    let _ = core.open();
    let s = core.serve(&dir.path().join("serve.log")).unwrap();
    assert!(until(Duration::from_secs(5), || s.ended().is_some()));
    let calls = calls(&bin);
    let names: Vec<&str> = calls.iter().map(|(c, _)| c.as_str()).collect();
    assert_eq!(names, ["status", "open", "serve"]);
    for (cmd, lines) in &calls {
        assert!(lines.contains(&"SENTINEL=from-login".to_string()), "{cmd}: the login shell's environment: {lines:?}");
        let expected: Vec<&str> = if cmd == "status" { vec![] } else { vec!["WORKRIVER_USER=1"] };
        assert_eq!(workrivers(lines), expected, "{cmd}");
    }
}

/// Rule 2: a client whose own environment carries an agent's token was started from an agent's
/// shell: it runs no command at all, the login shell's neither, and says so.
#[test]
fn a_client_started_in_an_agents_environment_runs_nothing_as_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    fake_core(&bin);
    let ran = dir.path().join("shell-ran");
    let shell = script(dir.path(), "login-sh", &format!("#!/bin/sh\ntouch {}\nexport PATH={}:/usr/bin:/bin\nexec /bin/sh -c \"$3\"\n", ran.display(), bin.display()));
    let mut e = own(dir.path(), &shell, &dir.path().join("data"));
    e.push(("WORKRIVER_TOKEN".into(), "an-agents".into()));
    e.push(("WORKRIVER_USER".into(), "1".into()));
    assert_eq!(start::find(&e, dir.path()).unwrap_err(), Why::AgentShell);
    assert!(calls(&bin).is_empty(), "no command of the core ran");
    assert!(!ran.exists(), "not even the login shell ran");
}

/// Client.md 3: the address `open` printed is loaded only when it is `http://127.0.0.1:` and the
/// port `status` gave.
#[test]
fn an_address_that_is_not_the_daemons_loopback_is_not_loaded() {
    let dir = tempfile::tempdir().unwrap();
    let core = fake(dir.path());
    let bin = fake_dir(dir.path());
    std::fs::write(bin.join("status.json"), r#"{"serving":true,"address":"http://127.0.0.1:4000/"}"#).unwrap();
    let code = "c".repeat(64);
    std::fs::write(bin.join("open.txt"), format!("http://127.0.0.1:4000/#code={code}\n")).unwrap();
    assert_eq!(start::look(&core), Shown::Page { address: format!("http://127.0.0.1:4000/#code={code}"), port: 4000 });
    for bad in [format!("http://127.0.0.1:4001/#code={code}"), format!("http://localhost:4000/#code={code}"), format!("https://127.0.0.1:4000/#code={code}"), "http://evil.example/".to_string(), format!("http://127.0.0.1:4000@evil.example/#code={code}")] {
        std::fs::write(bin.join("open.txt"), format!("{bad}\n")).unwrap();
        assert_eq!(start::look(&core), Shown::Service(Why::NotTheDaemons), "{bad}");
    }
    // A status that names another place is not read as a daemon.
    std::fs::write(bin.join("status.json"), r#"{"serving":true,"address":"http://10.0.0.2:4000/"}"#).unwrap();
    assert!(matches!(start::look(&core), Shown::Service(Why::Unreadable { .. })));
}

/// Client.md 3: the start's limit passes; the client says so with the log's path and ends
/// nothing (the `serve` it started still runs).
#[test]
fn a_start_that_never_serves_ends_at_its_deadline_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let core = fake(dir.path());
    let bin = fake_dir(dir.path());
    let pid_file = dir.path().join("serve.pid");
    std::fs::write(bin.join("serve.sh"), format!("echo $$ > {}\nexec sleep 60\n", pid_file.display())).unwrap();
    let log = dir.path().join("logs/serve.log");
    let t = Instant::now();
    let shown = start::start(&core, &log, Duration::from_secs(2), Duration::from_millis(100));
    // The limit is checked between asks: an ask under way at the limit ends first.
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
    assert_eq!(shown, Shown::Service(Why::Deadline { seconds: 2, log: log.display().to_string() }));
    let pid: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    assert!(alive(pid), "nothing is ended");
    std::process::Command::new("/bin/kill").arg(pid.to_string()).status().unwrap();
}

/// Client.md 3: `serve` refused; the command's own words, and nothing offered beyond them. The
/// real core refuses a data directory others may enter.
#[test]
fn a_refused_serve_shows_the_commands_words() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (core, data) = real(dir.path());
    let _stops = Stops(data.clone());
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o755)).unwrap();
    let log = dir.path().join("logs/serve.log");
    match start::start(&core, &log, Duration::from_secs(30), Duration::from_millis(100)) {
        Shown::Service(Why::Refused { words }) => {
            assert!(words.contains(&data.display().to_string()), "the command's words: {words}");
            assert!(words.contains("only it may enter"), "the command's words: {words}");
        }
        other => panic!("{other:?}"),
    }
}

/// Client.md 3: no daemon runs: the client offers to start it, and the start ends in the page.
#[test]
fn not_running_shows_the_start_and_starts() {
    let dir = tempfile::tempdir().unwrap();
    let (core, data) = real(dir.path());
    let _stops = Stops(data.clone());
    assert_eq!(start::look(&core), Shown::Service(Why::NotRunning));
    match start::start(&core, &dir.path().join("logs/serve.log"), Duration::from_secs(30), Duration::from_millis(100)) {
        Shown::Page { address, port } => {
            assert_eq!(serving_port(&data), Some(port));
            assert!(workriver_desktop::core::loadable(&address, port), "{address}");
        }
        other => panic!("{other:?}"),
    }
}

/// Client.md 3: the user's own `serve` in a terminal at the same moment wins the directory; the
/// client's ends because it is held, which is no failure: the winner's page opens.
#[test]
fn a_serve_that_lost_to_another_ends_in_the_winners_page() {
    let dir = tempfile::tempdir().unwrap();
    let (core, data) = real(dir.path());
    let _stops = Stops(data.clone());
    let mut winner = std::process::Command::new(real_core())
        .args(["serve", "--port", "0", "--data"])
        .arg(&data)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", dir.path())
        .env("WORKRIVER_USER", "1")
        .stdout(std::fs::File::create(dir.path().join("winner.log")).unwrap())
        .stderr(std::fs::File::create(dir.path().join("winner.err")).unwrap())
        .spawn()
        .unwrap();
    // The winner holds the directory's lock before the client's `serve` runs.
    let lock = data.join("lock");
    assert!(until(Duration::from_secs(10), || std::fs::File::open(&lock).is_ok_and(|f| matches!(f.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock)))));
    let log = dir.path().join("logs/serve.log");
    let shown = start::start(&core, &log, Duration::from_secs(30), Duration::from_millis(100));
    let port = match shown {
        Shown::Page { port, .. } => port,
        other => panic!("{other:?}"),
    };
    assert_eq!(serving_port(&data), Some(port));
    assert!(winner.try_wait().unwrap().is_none(), "the winner serves");
    assert!(core::log_words(&log).contains("another daemon runs"), "the client's serve lost: {}", core::log_words(&log));
    let _ = winner.kill();
    let _ = winner.wait();
}

use workriver_desktop::core;

/// Client.md 3: a daemon the user stopped is not started again by the client: a failed
/// navigation or the sign-in path makes it look, and it shows that nothing runs.
#[test]
fn a_daemon_the_user_stopped_is_not_started_again_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let core = fake(dir.path());
    let bin = fake_dir(dir.path());
    let mut last = None;
    assert_eq!(start::again(&core, &mut last, Instant::now()), Shown::Service(Why::NotRunning));
    assert_eq!(start::again(&core, &mut last, Instant::now()), Shown::Service(Why::NotRunning));
    assert!(calls(&bin).iter().all(|(c, _)| c == "status"), "only status ran: {:?}", calls(&bin));
}

/// The sign-in path's contract: at most one sign-in by itself in its time; a second refusal
/// right after shows why instead of trying again, and one later signs in again.
#[test]
fn a_refusing_daemon_does_not_make_the_client_sign_in_again_and_again() {
    let dir = tempfile::tempdir().unwrap();
    let core = fake(dir.path());
    let bin = fake_dir(dir.path());
    std::fs::write(bin.join("status.json"), r#"{"serving":true,"address":"http://127.0.0.1:4000/"}"#).unwrap();
    std::fs::write(bin.join("open.txt"), format!("http://127.0.0.1:4000/#code={}\n", "d".repeat(64))).unwrap();
    let mut last = None;
    let t0 = Instant::now();
    assert!(matches!(start::again(&core, &mut last, t0), Shown::Page { .. }));
    assert_eq!(start::again(&core, &mut last, t0 + Duration::from_secs(1)), Shown::Service(Why::SignInLoop));
    let opens = || calls(&bin).iter().filter(|(c, _)| c == "open").count();
    assert_eq!(opens(), 1, "no second open right after");
    assert!(matches!(start::again(&core, &mut last, t0 + start::AGAIN_EVERY), Shown::Page { .. }));
    assert_eq!(opens(), 2);
}

/// Client.md 3: no core on the login shell's PATH: the `service` view says how to install it.
#[test]
fn no_core_on_the_path_says_how_to_install() {
    let dir = tempfile::tempdir().unwrap();
    let empty = dir.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let shell = login_shell(dir.path(), &[&empty]);
    match start::find(&own(dir.path(), &shell, &dir.path().join("data")), dir.path()) {
        Err(Why::NotInstalled { install }) => assert!(install.contains("workriver-next"), "{install}"),
        other => panic!("{other:?}"),
    }
}

/// The stand-in needs its data directory: without it, the `service` view names the setting.
#[test]
fn the_stand_in_without_its_directory_names_the_setting() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    fake_core(&bin);
    let shell = login_shell(dir.path(), &[&bin]);
    let e: Env = env(&[("SHELL", &shell), ("HOME", dir.path())]);
    assert_eq!(start::find(&e, dir.path()).unwrap_err(), Why::Setting { name: "WORKRIVER_NEXT_DATA".into() });
}
