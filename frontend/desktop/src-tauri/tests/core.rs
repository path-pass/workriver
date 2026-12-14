//! The core's three commands and the start, with no window (client.md 3; page.md 21.7, C1):
//! a core of the test's own where a behaviour of the core must be chosen, the real development
//! executable (`WORKRIVER_NEXT_EXE`) where the real one can show it. Every data directory, home
//! and port is the test's own.

mod common;

use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};

use common::*;
use workriver_desktop::core::{self, Core, Status};
use workriver_desktop::login::Env;
use workriver_desktop::start::{self, Shown, Signed, Why};

/// The one log a start of the client wrote in `logs`.
fn the_log(logs: &Path) -> std::path::PathBuf {
    let files: Vec<_> = std::fs::read_dir(logs).unwrap().flatten().map(|e| e.path()).collect();
    assert_eq!(files.len(), 1, "{files:?}");
    files[0].clone()
}

/// A look's deadline from now.
fn soon() -> Instant {
    Instant::now() + start::LOOK_WITHIN
}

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
    let data = seeded_dir(dir, "empty");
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
    let _ = core.status(soon());
    let _ = core.open(soon());
    let s = core.serve(&dir.path().join("logs"), soon()).unwrap();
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
    assert_eq!(start::look(&core, soon()), Shown::Page { address: format!("http://127.0.0.1:4000/#code={code}"), port: 4000 });
    for bad in [format!("http://127.0.0.1:4001/#code={code}"), format!("http://localhost:4000/#code={code}"), format!("https://127.0.0.1:4000/#code={code}"), "http://evil.example/".to_string(), format!("http://127.0.0.1:4000@evil.example/#code={code}")] {
        std::fs::write(bin.join("open.txt"), format!("{bad}\n")).unwrap();
        assert_eq!(start::look(&core, soon()), Shown::Service(Why::NotTheDaemons), "{bad}");
    }
    // A status that names another place is not read as a daemon.
    std::fs::write(bin.join("status.json"), r#"{"serving":true,"address":"http://10.0.0.2:4000/"}"#).unwrap();
    assert!(matches!(start::look(&core, soon()), Shown::Service(Why::Unreadable { .. })));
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
    let log = dir.path().join("logs");
    let t = Instant::now();
    let shown = start::start(&core, &log, Duration::from_secs(2), Duration::from_millis(100));
    // The limit is checked between asks: an ask under way at the limit ends first.
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
    assert_eq!(shown, Shown::Service(Why::Deadline { seconds: 2, log: the_log(&log).display().to_string() }));
    assert!(until(Duration::from_secs(10), || std::fs::read_to_string(&pid_file).is_ok_and(|p| p.ends_with('\n'))), "the serve ran");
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
    let log = dir.path().join("logs");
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
    assert_eq!(start::look(&core, soon()), Shown::Service(Why::NotRunning));
    match start::start(&core, &dir.path().join("logs"), Duration::from_secs(30), Duration::from_millis(100)) {
        Shown::Page { address, port } => {
            assert_eq!(serving_port(&data), Some(port));
            assert!(core::signed_in(&address, port).is_some(), "{address}");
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
    let lock = data.join("serve.lock");
    assert!(until(Duration::from_secs(10), || std::fs::File::open(&lock).is_ok_and(|f| matches!(f.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock)))));
    let log = dir.path().join("logs");
    let shown = start::start(&core, &log, Duration::from_secs(30), Duration::from_millis(100));
    let port = match shown {
        Shown::Page { port, .. } => port,
        other => panic!("{other:?}"),
    };
    assert_eq!(serving_port(&data), Some(port));
    assert!(winner.try_wait().unwrap().is_none(), "the winner serves");
    assert!(core::log_words(&the_log(&log)).contains("another daemon runs"), "the client's serve lost: {}", core::log_words(&the_log(&log)));
    let _ = winner.kill();
    let _ = winner.wait();
}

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

fn serving(bin: &Path, port: u16, instance: &str) {
    std::fs::write(bin.join("status.json"), format!(r#"{{"serving":true,"address":"http://127.0.0.1:{port}/","instance":"{instance}"}}"#)).unwrap();
    std::fs::write(bin.join("open.txt"), format!("http://127.0.0.1:{port}/#code={}\n", "e".repeat(64))).unwrap();
}

/// One clock per start (P2-6): a slow `open` is ended at the start's deadline, not given a
/// budget of its own, and the start ends then; a look's slow `status` ends at the look's.
#[test]
fn a_slow_command_ends_at_the_acts_one_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let core = fake(dir.path());
    let bin = fake_dir(dir.path());
    serving(&bin, 4000, "a");
    std::fs::write(bin.join("delay-open"), "3").unwrap();
    let log = dir.path().join("logs");
    let t = Instant::now();
    let shown = start::start(&core, &log, Duration::from_millis(400), Duration::from_millis(50));
    assert!(t.elapsed() < Duration::from_millis(1200), "{:?}", t.elapsed());
    assert_eq!(shown, Shown::Service(Why::Deadline { seconds: 0, log: the_log(&log).display().to_string() }));
    std::fs::write(bin.join("delay-status"), "3").unwrap();
    let t = Instant::now();
    match start::look(&core, Instant::now() + Duration::from_millis(400)) {
        Shown::Service(Why::Unreadable { said }) => assert!(said.contains("did not answer in time"), "{said}"),
        other => panic!("{other:?}"),
    }
    assert!(t.elapsed() < Duration::from_millis(1200), "{:?}", t.elapsed());
}

/// The sign-in path's limit is per start of the daemon (P2-9): another port or another start
/// on the same port is a new daemon; only a sign-in that ran counts, and a look that found no
/// daemon, or could not read it, counts nothing.
#[test]
fn the_limit_of_one_sign_in_is_per_start_of_the_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let core = fake(dir.path());
    let bin = fake_dir(dir.path());
    let t0 = Instant::now();
    let at = |s: u64| t0 + Duration::from_secs(s);
    let mut last: Option<Signed> = None;
    // No daemon, then one that cannot be read: nothing is counted.
    assert_eq!(start::again(&core, &mut last, at(0)), Shown::Service(Why::NotRunning));
    std::fs::write(bin.join("status.json"), "not json").unwrap();
    assert!(matches!(start::again(&core, &mut last, at(0)), Shown::Service(Why::Unreadable { .. })));
    assert_eq!(last, None);
    serving(&bin, 4000, "a");
    assert!(matches!(start::again(&core, &mut last, at(1)), Shown::Page { port: 4000, .. }));
    assert_eq!(start::again(&core, &mut last, at(2)), Shown::Service(Why::SignInLoop), "the same start right after");
    serving(&bin, 4001, "a");
    assert!(matches!(start::again(&core, &mut last, at(3)), Shown::Page { port: 4001, .. }), "another port");
    serving(&bin, 4001, "b");
    assert!(matches!(start::again(&core, &mut last, at(4)), Shown::Page { port: 4001, .. }), "another start on the same port");
    assert_eq!(start::again(&core, &mut last, at(5)), Shown::Service(Why::SignInLoop));
    assert_eq!(calls(&bin).iter().filter(|(c, _)| c == "open").count(), 3, "an open for each sign-in, none for a refused one");
}

/// What `open` printed is loaded only when it is the exact address that signs the window in
/// (P3-3): with the code, 64 lowercase hex digits, and nothing else; an answer over the bound is
/// refused, not cut.
#[test]
fn only_the_exact_sign_in_address_is_loaded() {
    let dir = tempfile::tempdir().unwrap();
    let core = fake(dir.path());
    let bin = fake_dir(dir.path());
    serving(&bin, 4000, "a");
    assert!(matches!(start::look(&core, soon()), Shown::Page { .. }));
    for bad in ["http://127.0.0.1:4000/\n", "http://127.0.0.1:4000/#other=1\n", "http://127.0.0.1:4000/#code=\n", "http://127.0.0.1:4000/#code=abc\n"] {
        std::fs::write(bin.join("open.txt"), bad).unwrap();
        assert_eq!(start::look(&core, soon()), Shown::Service(Why::NotTheDaemons), "{bad:?}");
    }
    let mut long = format!("http://127.0.0.1:4000/#code={}\n", "e".repeat(64));
    long.push_str(&"x".repeat(core::MOST + 1));
    std::fs::write(bin.join("open.txt"), long).unwrap();
    match start::look(&core, soon()) {
        Shown::Service(Why::SignInRefused { said }) => assert!(said.contains("more than"), "{said}"),
        other => panic!("{other:?}"),
    }
}

/// A daemon on port 80 is read as the core writes it, `http://127.0.0.1:80/` (P3-4).
#[test]
fn a_daemon_on_port_80_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let core = fake(dir.path());
    let bin = fake_dir(dir.path());
    serving(&bin, 80, "a");
    assert_eq!(core.status(soon()), Status::Serving { port: 80, instance: Some("a".into()) });
    assert!(matches!(start::look(&core, soon()), Shown::Page { port: 80, .. }));
}

/// The user's own `serve` wins the directory and has not yet said where it serves (P3-1): the
/// client's `serve` ends, having lost; `status` cannot read the address yet, as the real one
/// cannot on a new directory; the client keeps asking past the time a refused start settles,
/// and once the winner says where it serves, it signs in to it.
#[test]
fn a_serve_that_lost_waits_for_the_winner_to_say_where_it_serves() {
    let dir = tempfile::tempdir().unwrap();
    let core = fake(dir.path());
    let bin = fake_dir(dir.path());
    let published = bin.join("published");
    std::fs::write(bin.join("serve.sh"), format!("echo 'another daemon runs on the directory' >&2\ntouch {}\nexit 1\n", bin.join("lost").display())).unwrap();
    std::fs::write(bin.join("status.sh"), format!("if [ -f {} ]; then cat {}; else echo 'the serving file cannot be read' >&2; exit 1; fi\n", published.display(), bin.join("status.json").display())).unwrap();
    serving(&bin, 4000, "w");
    let log = dir.path().join("logs");
    let c = core.clone();
    let l = log.clone();
    let started = std::thread::spawn(move || start::start(&c, &l, Duration::from_secs(30), Duration::from_millis(50)));
    // The client's serve lost, and the client asked at least once after, before the winner said
    // where it serves, for longer than a refused start takes to settle.
    assert!(until(Duration::from_secs(10), || bin.join("lost").exists()));
    std::thread::sleep(start::SETTLE * 2);
    let after_loss = calls(&bin).iter().skip_while(|(c, _)| c != "serve").filter(|(c, _)| c == "status").count();
    assert!(after_loss >= 2, "{after_loss} looks after the loss: {:?}\n{}", calls(&bin).iter().map(|(c, _)| c.clone()).collect::<Vec<_>>(), std::fs::read_to_string(bin.join("calls")).unwrap_or_default());
    assert!(!started.is_finished(), "the client still waits");
    std::fs::write(&published, "").unwrap();
    assert!(matches!(started.join().unwrap(), Shown::Page { port: 4000, .. }));
    assert!(core::log_words(&the_log(&log)).contains("another daemon runs"));
}

/// A login shell that cannot be read finds nothing (P2-7): the client's own PATH, where a core
/// is, is not searched instead, and no command runs.
#[test]
fn a_login_shell_that_fails_finds_nothing_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    fake_core(&bin);
    let shell = script(dir.path(), "login-sh", "#!/bin/sh\nexit 3\n");
    let mut e = own(dir.path(), &shell, &dir.path().join("data"));
    e.retain(|(k, _)| k != "PATH");
    e.push(("PATH".into(), format!("{}:/usr/bin:/bin", bin.display()).into()));
    match start::find(&e, dir.path()) {
        Err(Why::LoginShell { said }) => assert!(said.contains("ended with") || said.contains("did not"), "{said}"),
        other => panic!("{other:?}"),
    }
    assert!(calls(&bin).is_empty());
}

/// A core in a directory another account may write is said and not run (P2-7).
#[test]
fn a_core_another_account_could_replace_is_not_run() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    fake_core(&bin);
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o777)).unwrap();
    let shell = login_shell(dir.path(), &[&bin]);
    match start::find(&own(dir.path(), &shell, &dir.path().join("data")), dir.path()) {
        Err(Why::Untrusted { path, why }) => {
            assert!(path.ends_with("workriver-next"), "{path}");
            assert!(why.contains("written by everyone"), "{why}");
        }
        other => panic!("{other:?}"),
    }
    assert!(calls(&bin).is_empty());
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The core is checked again at each command, and what was checked is what runs (P2-4): found
/// through a link on the PATH (as brew's `bin` names a version in its Cellar), then made
/// writable by everyone, it is not run; the link moved to another version (an upgrade, the old
/// one removed), the new one is checked and run; that one removed, nothing is run.
#[test]
fn the_core_is_checked_again_at_each_command() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let version = |n: &str| {
        let v = dir.path().join("Cellar").join(n);
        std::fs::create_dir_all(&v).unwrap();
        std::fs::set_permissions(&v, std::fs::Permissions::from_mode(0o755)).unwrap();
        fake_core(&v);
        v
    };
    let (one, bin) = (version("1"), dir.path().join("bin"));
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(one.join("workriver-next"), bin.join("workriver-next")).unwrap();
    let shell = login_shell(dir.path(), &[&bin]);
    let core = found(dir.path(), &own(dir.path(), &shell, &dir.path().join("data")));
    assert_eq!(core.status(soon()), Status::NotServing);
    assert_eq!(calls(&one).len(), 1);
    std::fs::set_permissions(&one, std::fs::Permissions::from_mode(0o777)).unwrap();
    match core.status(soon()) {
        Status::Unreadable(said) => assert!(said.contains("not run") && said.contains("everyone"), "{said}"),
        other => panic!("{other:?}"),
    }
    assert!(core.open(soon()).unwrap_err().contains("not run"));
    assert_eq!(calls(&one).len(), 1, "nothing ran");
    std::fs::set_permissions(&one, std::fs::Permissions::from_mode(0o755)).unwrap();
    // An upgrade: the link names a new version, and the old one is gone.
    let two = version("2");
    std::fs::remove_file(bin.join("workriver-next")).unwrap();
    std::os::unix::fs::symlink(two.join("workriver-next"), bin.join("workriver-next")).unwrap();
    std::fs::remove_dir_all(&one).unwrap();
    assert_eq!(core.status(soon()), Status::NotServing);
    assert_eq!(calls(&two).len(), 1, "the new version ran");
    std::fs::remove_dir_all(&two).unwrap();
    assert!(matches!(core.status(soon()), Status::Unreadable(said) if said.contains("not run")));
}

/// A daemon that holds its directory and does not serve yet is starting (client.md 3; the core
/// names no port and no tag for it, never an earlier start's): a look says so and starts nothing,
/// a sign-in by itself signs nothing in and counts nothing, and a start waits for it, even once
/// its own `serve` lost and longer than a refused start takes to settle.
#[test]
fn a_daemon_still_starting_is_not_serving_yet() {
    let dir = tempfile::tempdir().unwrap();
    let core = fake(dir.path());
    let bin = fake_dir(dir.path());
    let published = bin.join("published");
    let starting = bin.join("starting.json");
    std::fs::write(&starting, r#"{"serving":false,"starting":true,"address":null,"instance":null}"#).unwrap();
    std::fs::write(bin.join("status.sh"), format!("if [ -f {} ]; then cat {}; else cat {}; fi\n", published.display(), bin.join("status.json").display(), starting.display())).unwrap();
    serving(&bin, 4000, "s");
    assert_eq!(start::look(&core, soon()), Shown::Service(Why::Starting));
    let mut last = None;
    assert_eq!(start::again(&core, &mut last, Instant::now()), Shown::Service(Why::Starting));
    assert_eq!(last, None, "nothing was signed in");
    assert!(!calls(&bin).iter().any(|(c, _)| c == "open" || c == "serve"), "nothing signed in, nothing started");
    std::fs::write(bin.join("serve.sh"), "echo 'another daemon runs on the directory' >&2\nexit 1\n").unwrap();
    let (c, logs) = (core.clone(), dir.path().join("logs"));
    let started = std::thread::spawn(move || start::start(&c, &logs, Duration::from_secs(30), Duration::from_millis(50)));
    std::thread::sleep(start::SETTLE * 2);
    assert!(!started.is_finished(), "the client still waits for the daemon that is starting");
    std::fs::write(&published, "").unwrap();
    assert!(matches!(started.join().unwrap(), Shown::Page { port: 4000, .. }));
}
