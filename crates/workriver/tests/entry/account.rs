//! The account belongs to the data service. The page signs in over HTTP.
use super::*;
use std::os::unix::net::UnixStream;
use workriver::store::rusqlite::Connection;

const PATH: &str = "/api/v1/account/password";
pub(super) const PASSWORD: &str = "synthetic fixture phrase";

pub(super) fn body() -> String {
    json!({"name": "case", "password": PASSWORD}).to_string()
}

pub(super) fn prepare(s: &Serve) {
    assert_eq!(setup(s, JSON, &body()).status, 200);
}

fn setup(s: &Serve, content: &str, body: &str) -> Answer {
    let mut stream = UnixStream::connect(s.data.join("api.sock")).unwrap();
    // The service can reject the content type as soon as it sees the head.
    let request = format!("POST {PATH} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{content}Content-Length: {}\r\n\r\n{body}", body.len());
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    parse(&response)
}

const JSON: &str = "Content-Type: application/json\r\n";

#[test]
fn password_requires_json() {
    let (_fx, s, token) = served();
    for content in ["", "Content-Type: text/plain\r\n", "Content-Type: application/jsonx\r\n",
        "Content-Type: application/json\r\nContent-Type: text/plain\r\n"] {
        assert_eq!(setup(&s, content, &body()).status, 415);
    }
    assert_eq!(get(s.port, "/api/session", &token).status, 200);
    assert_eq!(setup(&s, "Content-Type: application/json; charset=utf-8\r\n", &body()).status, 200);
}

#[test]
fn password_only_on_data_socket() {
    let (fx, s, token) = served();
    for port in [s.port, machine_port(&fx, &s)] {
        let answer = request(port, "POST", PATH, &[("Authorization", &format!("Bearer {token}"))], Some(&body()));
        assert!(matches!(answer.status, 404 | 405), "TCP returned {}", answer.status);
    }
    assert_eq!(get(s.port, "/api/session", &token).status, 200);
    let answer = setup(&s, JSON, &body());
    assert_eq!(answer.status, 200);
    assert_eq!(ok(answer), json!({"created":false, "ended":1}));
    assert_eq!(get(s.port, "/api/session", &token).status, 401);
    assert_eq!(get(s.port, "/api/session", &session(&s)).status, 200);
}

#[test]
fn reset_rollback_keeps_sessions() {
    let (fx, s, _) = served();
    assert_eq!(setup(&s, JSON, &body()).status, 200);
    let db = Connection::open(s.data.join("workriver.sqlite")).unwrap();
    let hash = || db.query_row("SELECT password_hash FROM account", [], |r| r.get::<_, String>(0)).unwrap();
    let before = hash();
    let a = session(&s);
    let b = session(&s);
    let mut streams = [&a, &b].map(|id| Stream::open(s.port, id).ok().unwrap());
    for stream in &mut streams { stream.next(); }
    db.execute_batch("CREATE TRIGGER refuse_reset AFTER UPDATE OF ended_at ON session
        BEGIN SELECT RAISE(ABORT, 'reset control'); END").unwrap();
    assert!(setup(&s, JSON, &body()).status >= 500);
    assert!(hash() == before);
    db.execute_batch("DROP TRIGGER refuse_reset").unwrap();
    assert_eq!(get(s.port, "/api/session", &a).status, 200);
    ok(post(s.port, &format!("/api/projects/{}/edit", fx.w.project.as_str()), &b, &json!({"title": "after rollback"})));
    for stream in &mut streams { stream.change("projects"); }
    assert_eq!(setup(&s, JSON, &body()).status, 200);
    assert!(hash() != before);
    let deadline = Instant::now() + Duration::from_secs(16);
    for id in [&a, &b] { assert_eq!(get(s.port, "/api/session", id).status, 401); }
    for stream in &mut streams { assert!(ends(stream, deadline), "still open after the next session check"); }
}

#[test]
fn trace_contains_no_login_secrets() {
    let (_fx, s, token) = served();
    ok(post(s.port, "/api/sign-out", &token, &json!({})));
    let other = session(&s);
    let db = Connection::open(s.data.join("workriver.sqlite")).unwrap();
    db.execute_batch("CREATE TRIGGER refuse_setup BEFORE INSERT ON account
        BEGIN SELECT RAISE(ABORT, 'logging control'); END").unwrap();
    let failed = setup(&s, JSON, &body());
    assert!(failed.status >= 500);
    db.execute_batch("DROP TRIGGER refuse_setup").unwrap();
    let bad = setup(&s, JSON, &format!(r#"{{"{PASSWORD}":1}}"#));
    assert_eq!(bad.status, 422);
    let short = setup(&s, JSON, &json!({"name": "case", "password": "sensitive"}).to_string());
    assert_eq!(short.status, 422);
    assert_eq!(setup(&s, JSON, &body()).status, 200);
    assert_eq!(setup(&s, JSON, &body()).status, 200);
    let wrong = json!({"name":"case", "password":"sensitive"}).to_string();
    let refused = request(s.port, "POST", "/api/sign-in", &[], Some(&wrong));
    assert_eq!(refused.status, 401);
    let log = s.log();
    assert!(log.contains("a request ended on a fault"));
    for text in [log, failed.body, bad.body, short.body, refused.body] {
        for value in [PASSWORD, "sensitive", "$argon2", &token, &other, "Bearer "] {
            assert!(!text.contains(value), "login secret exposed");
        }
    }
}

fn command(exe: &str, data: &Path, name: &str) -> Command {
    let mut cmd = Command::new(exe);
    cmd.args(["account", "password", name, "--data"]).arg(data)
        .env("WORKRIVER_TOKEN", "agent-marker").env("WORKRIVER_PASSWORD", PASSWORD);
    cmd
}

/// Only the child has this controlling terminal. Wait for each prompt and
/// for the terminal driver to disable echo before typing.
pub(super) fn terminal(mut command: Command, input: &[&str]) -> std::process::Output {
    use std::fs::File;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    use std::ptr::null_mut;

    fn echo(tty: &File) -> bool {
        // SAFETY: tcgetattr initializes the value on success.
        unsafe {
            let mut state = std::mem::MaybeUninit::uninit();
            assert_eq!(libc::tcgetattr(tty.as_raw_fd(), state.as_mut_ptr()), 0);
            state.assume_init().c_lflag & libc::ECHO != 0
        }
    }

    let (mut master, mut slave) = (-1, -1);
    // SAFETY: openpty supplies two new descriptors on success. Do not
    // inherit either one beyond the child's copy of stdin.
    let mut tty = unsafe {
        assert_eq!(libc::openpty(&mut master, &mut slave, null_mut(), null_mut(), null_mut()), 0);
        for fd in [master, slave] {
            assert_eq!(libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC), 0);
        }
        command.stdin(File::from_raw_fd(slave)).stdout(Stdio::piped()).stderr(Stdio::piped());
        command.pre_exec(|| {
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
        File::from_raw_fd(master)
    };
    let mut child = command.spawn().unwrap();
    drop(command);
    let mut seen = Vec::new();
    // An unexpected prompt would leave the child waiting for input.
    if input.is_empty() && tty.read_exact(&mut [0]).is_ok() {
        drop(tty);
        child.wait().unwrap();
        panic!("the command prompted before finding its service");
    }
    for (i, line) in input.iter().enumerate() {
        let prompt = if i == 0 { "Password: " } else { "Repeat password: " };
        while !seen.ends_with(prompt.as_bytes()) {
            let mut byte = [0];
            tty.read_exact(&mut byte).expect("terminal ended before the password prompt");
            seen.push(byte[0]);
        }
        while echo(&tty) {
            assert!(child.try_wait().unwrap().is_none());
            std::thread::yield_now();
        }
        tty.write_all(line.as_bytes()).unwrap();
    }
    // Drain the last line before waiting. A session leader exiting on
    // macOS waits for its terminal output to drain.
    let _ = tty.read_to_end(&mut seen); // EOF on macOS, EIO on Linux.
    let out = child.wait_with_output().unwrap();
    assert!(echo(&tty), "the command left terminal echo off");
    assert!(!String::from_utf8_lossy(&seen).contains(PASSWORD));
    assert_private(&out);
    out
}

fn assert_private(out: &std::process::Output) {
    for bytes in [&out.stdout, &out.stderr] {
        let text = String::from_utf8_lossy(bytes);
        for secret in [PASSWORD, "$argon2", "#code=", "Bearer ", "agent-marker"] {
            assert!(!text.contains(secret), "a secret reached command output");
        }
    }
}

const BUILDS: [&str; 2] = [env!("CARGO_BIN_EXE_workriver"), EXE];

#[test]
fn password_needs_a_running_data_service() {
    let dir = TempDir::new().unwrap();
    for exe in BUILDS {
        let out = terminal(command(exe, dir.path(), "case"), &[]);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("no data service is running at"));
    }
}

#[test]
fn password_requires_a_tty() {
    let (_fx, s, token) = served();
    let line = format!("{PASSWORD}\n");
    for exe in BUILDS {
        let mut pipe = command(exe, &s.data, "case").stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
        // The command can refuse and end before it is written to.
        let sent = pipe.stdin.take().unwrap().write_all(line.repeat(2).as_bytes());
        assert!(sent.as_ref().err().is_none_or(|e| e.kind() == std::io::ErrorKind::BrokenPipe), "{sent:?}");
        let out = pipe.wait_with_output().unwrap();
        assert_private(&out);
        assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("terminal"));
        let arg = command(exe, &s.data, "case").arg(PASSWORD).output().unwrap();
        assert!(!arg.status.success());
        assert_private(&arg);
        for name in ["", " \u{3000}", "a\nb"] {
            let out = command(exe, &s.data, name).output().unwrap();
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr).contains("nonblank"));
        }
        let mismatch = terminal(command(exe, &s.data, "case"), &[&line, "different\n"]);
        assert!(!mismatch.status.success() && String::from_utf8_lossy(&mismatch.stderr).contains("match"));
        assert!(!terminal(command(exe, &s.data, "case"), &[&line, "\x03"]).status.success());
    }
    assert_eq!(get(s.port, "/api/session", &token).status, 200);
}

#[test]
fn password_command_on_both_builds() {
    let line = format!("{PASSWORD}\n");
    for exe in BUILDS {
        let (_dir, s) = fresh();
        let out = terminal(command(exe, &s.data, " 客户 "), &[&line, &line]);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), "Account « 客户 » created.\n");
        let sessions = [(); 2].map(|_| {
            let body = json!({"name":" 客户 ", "password":PASSWORD}).to_string();
            ok(request(s.port, "POST", "/api/sign-in", &[], Some(&body)))["token"].as_str().unwrap().to_string()
        });
        let refused = terminal(command(exe, &s.data, "客户"), &[&line, &line]);
        assert!(!refused.status.success());
        assert!(String::from_utf8_lossy(&refused.stderr).contains("the account is named « 客户 »; run the command with that name"));
        let reset = terminal(command(exe, &s.data, " 客户 "), &[&line, &line]);
        assert!(reset.status.success(), "{}", String::from_utf8_lossy(&reset.stderr));
        assert_eq!(String::from_utf8_lossy(&reset.stdout), "Password of « 客户 » replaced; 2 page sessions ended.\n");
        for id in sessions { assert_eq!(get(s.port, "/api/session", &id).status, 401); }
    }
}

#[test]
fn session_cannot_be_an_agent() {
    let (fx, s, token) = served();
    let port = machine_port(&fx, &s);
    assert_eq!(get(s.port, "/api/session", &token).status, 200);
    assert_eq!(get(port, "/api/kept", &token).status, 401);
    assert_eq!(get(port, "/api/brief", &token).status, 401);
    assert_eq!(post(port, "/api/chat/post", &token, &json!({})).status, 401);
    let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(socket, "GET /api/sidecar HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n").unwrap();
    let mut status = String::new();
    std::io::BufReader::new(socket).read_line(&mut status).unwrap();
    assert!(status.starts_with("HTTP/1.1 401 "));
}

fn fresh() -> (TempDir, Serve) {
    let dir = TempDir::new().unwrap();
    let data = dir.path().join("data");
    empty(&data);
    let s = Serve::with_log(&data, &[], None).unwrap();
    (dir, s)
}

#[test]
fn no_legacy_entry() {
    let (_dir, s) = fresh();
    for exe in BUILDS {
        let out = Command::new(exe).args(["open", "--data"]).arg(&s.data).arg("--print")
            .env("WORKRIVER_USER", "1").output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
    }
    for path in ["user/token", "user/instance"] { assert!(!s.data.join(path).exists()); }
    let old = "b".repeat(64);
    let db = Connection::open(s.data.join("workriver.sqlite")).unwrap();
    assert_eq!(db.query_row("SELECT count(*) FROM token WHERE kind='user'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    assert_eq!(get(s.port, "/api/session", &old).status, 401);
    assert_eq!(get(s.port, &format!("/api/instance?nonce={old}"), &old).status, 404);
    assert_eq!(post(s.port, "/api/codes", &old, &json!({})).status, 404);
    assert_eq!(post(s.port, "/api/sign-in", &old, &json!({"code":old})).status, 422);
}

#[test]
fn wrong_credentials_never_issue() {
    let (_dir, s) = fresh();
    let login = |body: &str| request(s.port, "POST", "/api/sign-in", &[], Some(body));
    let missing = login(&body());
    assert_eq!(missing.status, 401);
    assert_eq!(missing.header("cache-control"), Some("no-store"));
    assert_eq!(setup(&s, JSON, &body()).status, 200);
    for input in [json!({"name":"Case","password":PASSWORD}), json!({"name":"case","password":"wrong"})] {
        let refused = login(&input.to_string());
        assert_eq!(refused.status, 401);
        assert_eq!(refused.body, missing.body);
    }
    let db = Connection::open(s.data.join("workriver.sqlite")).unwrap();
    let count = || db.query_row("SELECT count(*) FROM session", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(count(), 0);
    assert_eq!(login(&body()).status, 200);
    assert_eq!(count(), 1);
}

// Cargo unifies dev features here. tests/product.sh checks the release build before merge.
#[test]
fn password_works_on_both_builds() {
    struct Service(std::process::Child);
    impl Drop for Service {
        fn drop(&mut self) {
            let _ = self.0.kill();
            self.0.wait().unwrap();
        }
    }

    // The same program as the installer leaves it, run through its link.
    let home = TempDir::new().unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let build = home.path().join(version).join("linux-arm64");
    std::fs::create_dir_all(&build).unwrap();
    std::fs::copy(BUILDS[0], build.join("workriver")).unwrap();
    std::fs::write(build.join("../install.sh"), "").unwrap();
    std::os::unix::fs::symlink(&build, home.path().join("bin")).unwrap();
    let installed = home.path().join("bin/workriver").display().to_string();
    let package = json!({"dir": home.path().canonicalize().unwrap(), "version": version});

    let line = format!("{PASSWORD}\n");
    for (exe, package) in [(BUILDS[0], None), (BUILDS[1], None), (&installed, Some(&package))] {
        let dir = TempDir::new().unwrap();
        let data = dir.path().join("data");
        empty(&data);
        let mut service = Service(Command::new(exe).args(["serve", "--data"]).arg(&data)
            .stdout(std::process::Stdio::piped()).spawn().unwrap());
        let stdout = service.0.stdout.take().unwrap();
        let ready = std::io::BufReader::new(stdout).lines().next().expect("serve exited").unwrap();
        let port = ready.rsplit_once(" on 127.0.0.1:").unwrap().1.parse().unwrap();
        assert!(!matches!(port, 0 | 47820));
        let out = terminal(command(exe, &data, "case"), &[&line, &line]);
        assert!(out.status.success());
        let login = request(port, "POST", "/api/sign-in", &[], Some(&body()));
        assert_eq!(login.status, 200);
        assert_eq!(keys(&login.json()), BTreeSet::from(["token".to_owned()]));
        let token = login.json()["token"].as_str().unwrap().to_owned();
        assert_eq!(ok(get(port, "/api/machines", &token)).get("package"), package, "{exe}");
        let me = ok(get(port, "/api/session", &token));
        assert_eq!(me["name"], "case");
        assert_eq!(me["user"], true);
        assert!(me["machine"]["id"].is_string() && me["version"].is_string());
    }
}
