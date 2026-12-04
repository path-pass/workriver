//! The window, on the real executable (client.md 2 and 3; page.md 21.7, C1). Run with
//! `--features test-hooks` and `WORKRIVER_NEXT_EXE` (tests/common): each test opens a window on
//! the screen for a few seconds. The daemon is the real development executable on the test's
//! own data directory and a port the system gives; its home is the test's own.
#![cfg(feature = "test-hooks")]

mod common;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use common::*;
use serde_json::{Value, json};

const LONG: Duration = Duration::from_secs(40);

/// A test's world: a home, a login shell whose PATH has the real core, a data directory.
struct World {
    dir: tempfile::TempDir,
    data: PathBuf,
    shell: PathBuf,
    _stops: Stops,
}

impl World {
    fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        let bin = real_core_dir(dir.path());
        let shell = login_shell(dir.path(), &[&bin]);
        let data = data_dir(dir.path());
        World { _stops: Stops(data.clone()), dir, data, shell }
    }

    /// The client's own environment, as the Dock gives it, with `more`.
    fn client(&self, more: &[(&str, &str)]) -> Client {
        let (shell, data) = (self.shell.display().to_string(), self.data.display().to_string());
        let mut env = vec![("SHELL", shell.as_str()), ("WORKRIVER_NEXT_DATA", data.as_str())];
        env.extend_from_slice(more);
        Client::start(self.home(), &env)
    }

    fn home(&self) -> &Path {
        self.dir.path()
    }

    /// The user's own `serve` in a terminal, on `port`.
    fn serve(&self, port: u16) -> Child {
        let log = std::fs::OpenOptions::new().create(true).append(true).open(self.home().join("user-serve.log")).unwrap();
        let child = Command::new(real_core())
            .args(["serve", "--port", &port.to_string(), "--data"])
            .arg(&self.data)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.home())
            .env("WORKRIVER_USER", "1")
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        assert!(until(LONG, || serving_port(&self.data).is_some()), "the user's serve serves");
        child
    }
}

/// A port the system gives now, free again when this returns.
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn shown(v: &Value, what: &str) -> bool {
    v["shown"] == what
}

fn why(v: &Value, kind: &str) -> bool {
    v["shown"] == "service" && v["why"]["kind"] == kind
}

/// Waits for the daemon's page shown, loaded at its root, and its code exchanged: the page
/// holds a session and the code is out of its address.
fn page(c: &mut Client) -> u16 {
    let v = c.wait(|v| shown(v, "page"), LONG);
    c.wait(|v| v["page_loaded"] == "/", LONG);
    let signed = until(LONG, || c.eval("page", "localStorage.getItem('workriver.session') !== null && !location.hash.startsWith('#code=')") == true);
    assert!(signed, "the page exchanged its code");
    v["port"].as_u64().unwrap() as u16
}

/// What the daemon answers the page view's session: the status of `GET /api/projects` with the
/// token the page holds (0 when the request did not go through).
fn session(c: &mut Client) -> i64 {
    c.eval("page", "(() => { window.__wr = null; const t = localStorage.getItem('workriver.session'); fetch('/api/projects', { headers: t ? { authorization: 'Bearer ' + t } : {} }).then(r => { window.__wr = r.status }, () => { window.__wr = 0 }); return 1 })()");
    for _ in 0..100 {
        if let Some(s) = c.eval("page", "window.__wr").as_i64() {
            return s;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("the request did not end")
}

/// The page's part of the sign-in path's contract, as P1 will build it (a stand-in here): when
/// the daemon refuses its token, the page drops it and goes to the sign-in path.
fn stand_in_page(c: &mut Client) {
    c.eval("page", "(() => { const t = localStorage.getItem('workriver.session'); fetch('/api/projects', { headers: t ? { authorization: 'Bearer ' + t } : {} }).then(r => { if (r.status === 401) { localStorage.removeItem('workriver.session'); location.assign('/sign-in') } }); return 1 })()");
}

/// Nothing of the kind comes within `d`.
fn none_within(c: &mut Client, d: Duration, pred: impl Fn(&Value) -> bool) {
    if let Some(v) = c.try_wait(pred, d) {
        panic!("unexpected: {v}");
    }
}

/// Captures the client's window alone (by its own process's window number) into `name` when
/// `WR_SHOTS` names a directory and `WR_WINID` a program that prints a process's windows.
fn shot(c: &Client, name: &str) {
    let (Some(dir), Some(winid)) = (std::env::var_os("WR_SHOTS"), std::env::var_os("WR_WINID")) else { return };
    let out = Command::new(winid).arg(c.child.id().to_string()).output().unwrap();
    let id = String::from_utf8_lossy(&out.stdout).lines().find(|l| l.split_whitespace().nth(4) == Some("1") && l.split_whitespace().nth(1) == Some("0")).and_then(|l| l.split_whitespace().next().map(str::to_string));
    if let Some(id) = id {
        let to = Path::new(&dir).join(name);
        let s = Command::new("/usr/sbin/screencapture").args(["-x", "-o", &format!("-l{id}")]).arg(&to).status().unwrap();
        assert!(s.success(), "screencapture");
    }
}

/// The heights of the views `service` and `terminal`, as their documents see them.
fn heights(c: &mut Client) -> (i64, i64) {
    let s = c.eval("service", "innerHeight").as_i64().unwrap();
    let t = c.eval("terminal", "innerHeight").as_i64().unwrap();
    (s, t)
}

/// Decision 146's first check (C1's first commit): the terminal's pane is a second view of the
/// one window, docked at its bottom; the client's Rust side sets both views' frames, for the
/// pane's height and for the window's size.
#[test]
fn the_pane_is_a_second_view_of_the_window() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut c = w.client(&[]);
    c.wait(|v| why(v, "not_running"), LONG);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(c.eval("service", "location.href"), "tauri://localhost/service.html");
    assert_eq!(c.eval("terminal", "location.href"), "tauri://localhost/terminal.html");
    let (s0, t0) = heights(&mut c);
    assert_eq!(t0, 28, "collapsed, the pane is its bar");
    c.send(json!({"pane": 300}));
    c.wait(|v| v["pane"].is_string(), Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(300));
    let (s1, t1) = heights(&mut c);
    assert_eq!(t1, 300);
    assert_eq!(s0 + t0, s1 + t1, "the page gives the pane what it takes");
    c.send(json!({"size": [900, 600]}));
    c.wait(|v| v["size"].is_array(), Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(500));
    let (s2, t2) = heights(&mut c);
    assert_eq!(t2, 300, "the pane keeps its height when the window is resized");
    assert_eq!(s1 - s2, 200, "the page takes the window's change");
    c.send(json!({"pane": 5000}));
    c.wait(|v| v["pane"].is_string(), Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(300));
    let (s3, _) = heights(&mut c);
    assert!(s3 > 0, "the page keeps some room under an open pane");
    assert!(c.quit().success());
}

/// Rule 2: started from the Dock with nothing of workriver's in its environment, the client
/// signs its window in as the user (it gives `open` the marker itself) and the page holds a
/// session the daemon takes.
#[test]
fn a_client_started_with_no_marker_opens_the_page_as_the_user() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut user = w.serve(0);
    let mut c = w.client(&[]);
    let port = page(&mut c);
    assert_eq!(Some(port), serving_port(&w.data));
    let href = common::text(&c.eval("page", "location.href"));
    assert_eq!(href, format!("http://127.0.0.1:{port}/"), "the code was taken out of the address");
    assert_eq!(session(&mut c), 200, "the window is signed in as the user");
    assert!(c.quit().success());
    let _ = user.kill();
    let _ = user.wait();
}

/// Rule 2: started from an agent's shell (its token in the client's environment), the client
/// runs nothing as the user and its `service` view says so.
#[test]
fn a_client_started_in_an_agents_environment_runs_nothing_as_the_user() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut c = w.client(&[("WORKRIVER_TOKEN", "an-agents"), ("WORKRIVER_USER", "1")]);
    c.wait(|v| why(v, "agent_shell"), LONG);
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(c.eval("service", "document.getElementById('main').dataset.why"), "agent_shell");
    assert!(processes_of(&w.data).is_empty(), "nothing was started");
    assert!(c.quit().success());
}

/// Client.md 3: no daemon: the `service` view offers to start it; its button starts it and the
/// window shows the page, signed in.
#[test]
fn not_running_shows_the_start_and_starts() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut c = w.client(&[]);
    c.wait(|v| why(v, "not_running"), LONG);
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(c.eval("service", "document.getElementById('main').dataset.why"), "not_running");
    shot(&c, "c1-service-not-running.png");
    c.eval("service", "document.querySelector('button').click(), 1");
    let port = page(&mut c);
    assert_eq!(Some(port), serving_port(&w.data));
    assert_eq!(session(&mut c), 200);
    c.send(json!({"pane": 240}));
    c.wait(|v| v["pane"].is_string(), Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(800));
    shot(&c, "c1-page-and-pane.png");
    assert!(c.quit().success());
}

/// Client.md 3: the user stopped the daemon under an open page; a navigation then fails, the
/// client asks and shows that nothing runs, and starts nothing.
#[test]
fn a_daemon_the_user_stopped_is_not_started_again_by_itself() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut user = w.serve(0);
    let mut c = w.client(&[]);
    page(&mut c);
    stop(&w.data);
    let _ = user.wait();
    c.eval("page", "location.reload(), 1");
    c.wait(|v| v["navigation_failed"].is_u64(), Duration::from_secs(30));
    c.wait(|v| why(v, "not_running"), LONG);
    std::thread::sleep(Duration::from_secs(2));
    assert!(processes_of(&w.data).is_empty(), "the client started nothing");
    assert!(c.quit().success());
}

/// Client.md 2: quitting the client, or killing it, stops neither the daemon it started nor its
/// agents: seen by this test's process, which is not the client.
#[test]
fn quitting_and_a_killed_client_both_leave_the_daemon_and_its_agents() {
    let _one = one_at_a_time();
    let w = World::new();
    // A data directory with agents: the demo profile, whose manager and team lead the daemon
    // starts again (on the fake harness).
    std::fs::remove_dir(&w.data).unwrap();
    let seeded = Command::new(real_core()).args(["seed", "--profile", "demo", "--data"]).arg(&w.data).env_clear().env("PATH", "/usr/bin:/bin").env("HOME", w.home()).stdout(Stdio::null()).status().unwrap();
    assert!(seeded.success());
    let mut c = w.client(&[]);
    c.wait(|v| why(v, "not_running"), LONG);
    std::thread::sleep(Duration::from_millis(800));
    c.eval("service", "document.querySelector('button').click(), 1");
    page(&mut c);
    assert!(until(LONG, || processes_of(&w.data).len() >= 3), "the daemon and its agents run: {:?}", processes_of(&w.data));
    std::thread::sleep(Duration::from_secs(2));
    let before = processes_of(&w.data);
    assert!(c.quit().success());
    std::thread::sleep(Duration::from_secs(1));
    for p in &before {
        assert!(alive(*p), "{p} ended when the client quit");
    }
    let mut again = w.client(&[]);
    page(&mut again);
    // SAFETY: the client this test started.
    assert_eq!(unsafe { libc::kill(again.child.id() as i32, libc::SIGKILL) }, 0);
    let _ = again.child.wait();
    std::thread::sleep(Duration::from_secs(1));
    for p in &before {
        assert!(alive(*p), "{p} ended when the client was killed");
    }
    assert!(serving_port(&w.data).is_some(), "the daemon still serves");
}

/// Client.md 2: a second start of the client brings the running window forward and does
/// nothing else: it ends, and its arguments are not read.
#[test]
fn a_second_start_raises_the_window_and_its_arguments_do_nothing() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut c = w.client(&[]);
    c.wait(|v| why(v, "not_running"), LONG);
    c.wait(|v| v["arrived"] == "service_state", LONG);
    let mut second = Command::new(exe())
        .args(["--data", "/", "http://evil.example/", "workriver://open"])
        .env_clear()
        .env("HOME", w.home())
        .env("CFFIXED_USER_HOME", w.home())
        .env("SHELL", &w.shell)
        .env("WORKRIVER_NEXT_DATA", &w.data)
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    assert!(until(Duration::from_secs(15), || second.try_wait().unwrap().is_some()), "the second start ended");
    assert!(second.wait().unwrap().success());
    c.wait(|v| v["raised"] == true, Duration::from_secs(10));
    none_within(&mut c, Duration::from_secs(2), |v| v.get("shown").is_some() || v.get("browser").is_some() || v.get("arrived").is_some());
    assert!(processes_of(&w.data).is_empty());
    assert!(c.quit().success());
}

/// Client.md 2: a link in the page to another origin opens in the system's browser, only an
/// `http` or `https` one; the page view stays on the daemon's origin and opens no window.
#[test]
fn a_link_to_another_origin_opens_in_the_browser_and_only_http() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut user = w.serve(0);
    let mut c = w.client(&[]);
    let port = page(&mut c);
    // Each link fills the page and is clicked as a user clicks, through AppKit: WebKit follows
    // no click a script makes on a link.
    let mut opened = Vec::new();
    let mut refused = Vec::new();
    for (href, target) in [("https://example.org/x", ""), ("http://example.com/y", "_blank"), ("mailto:someone@example.org", ""), ("file:///etc/hosts", ""), ("ftp://example.org/", "_blank"), ("javascript:void(0)", "")] {
        c.eval("page", &format!("(() => {{ document.querySelectorAll('a.wr').forEach(a => a.remove()); const a = document.createElement('a'); a.className = 'wr'; a.href = '{href}'; a.target = '{target}'; a.style = 'position:fixed;inset:0;display:block'; document.body.append(a); return 1 }})()"));
        std::thread::sleep(Duration::from_millis(300));
        c.send(json!({"click": "page", "at": [200, 200]}));
        if let Some(v) = c.try_wait(|v| v.get("browser").is_some() || v.get("browser_refused").is_some(), Duration::from_secs(2)) {
            match v["browser"].as_str() {
                Some(b) => opened.push(b.to_string()),
                None => refused.push(href),
            }
        }
    }
    eprintln!("opened {opened:?}, refused {refused:?}");
    opened.sort();
    assert_eq!(opened, ["http://example.com/y", "https://example.org/x"], "http and https alone, the new window's link too");
    assert_eq!(common::text(&c.eval("page", "location.origin")), format!("http://127.0.0.1:{port}"));
    assert!(c.seen.iter().all(|v| v.get("shown").is_none() || v["shown"] == "page"));
    assert!(c.quit().success());
    let _ = user.kill();
    let _ = user.wait();
}

/// Client.md 4, check 1 (as C2 makes it): the daemon's page tries the client's commands itself,
/// and none arrives; the bundled `service` document's call, the allowed one, arrived.
#[test]
fn the_daemons_page_reaches_no_command() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut c = w.client(&[]);
    c.wait(|v| why(v, "not_running"), LONG);
    c.wait(|v| v["arrived"] == "service_state", LONG);
    let mut user = w.serve(0);
    c.eval("service", "document.querySelector('button')?.click(), 1");
    page(&mut c);
    let arrived_before = c.seen.iter().filter(|v| v.get("arrived").is_some()).count();
    let tried = c.eval(
        "page",
        "(() => { window.__wr_g = []; const i = window.__TAURI_INTERNALS__; if (!i || !i.invoke) { window.__wr_g.push('no ipc'); return 'no ipc' } for (const [cmd, args] of [['service_state', { again: true }], ['service_start', {}], ['plugin:single-instance|ping', {}]]) { try { i.invoke(cmd, args).then(() => window.__wr_g.push('ok ' + cmd), e => window.__wr_g.push('refused ' + cmd + ': ' + e)) } catch (e) { window.__wr_g.push('threw ' + cmd) } } return 'tried' })()",
    );
    std::thread::sleep(Duration::from_secs(2));
    let results = c.eval("page", "window.__wr_g");
    eprintln!("the page's tries: {tried} {results}");
    assert!(!results.to_string().contains("\"ok "), "{results}");
    none_within(&mut c, Duration::from_secs(1), |v| v.get("arrived").is_some() || v.get("refused").is_some());
    assert_eq!(c.seen.iter().filter(|v| v.get("arrived").is_some()).count(), arrived_before);
    assert!(c.quit().success());
    let _ = user.kill();
    let _ = user.wait();
}

/// The sign-in path's contract: a daemon restarted under an open page (its sessions ended) makes
/// the page go to the sign-in path, and the client signs it in again with no reload.
#[test]
fn a_daemon_restarted_under_an_open_page_signs_in_again_without_a_reload() {
    let _one = one_at_a_time();
    let w = World::new();
    let port = free_port();
    let mut user = w.serve(port);
    let mut c = w.client(&[]);
    assert_eq!(page(&mut c), port);
    assert_eq!(session(&mut c), 200);
    stop(&w.data);
    let _ = user.wait();
    let mut user = w.serve(port);
    stand_in_page(&mut c);
    c.wait(|v| v["sign_in_path"] == true, LONG);
    assert_eq!(page(&mut c), port);
    assert_eq!(session(&mut c), 200, "signed in again by itself");
    assert!(c.quit().success());
    let _ = user.kill();
    let _ = user.wait();
}

/// The sign-in path's contract: only the daemon's own origin counts; a page elsewhere going to
/// that path causes nothing in the client (and it is not loaded in the window).
#[test]
fn a_page_on_another_origin_going_to_the_sign_in_path_causes_nothing() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut user = w.serve(0);
    let mut c = w.client(&[]);
    let port = page(&mut c);
    let other = free_port();
    c.eval("page", &format!("location.assign('http://127.0.0.1:{other}/sign-in'), 1"));
    c.wait(|v| v["browser"] == format!("http://127.0.0.1:{other}/sign-in").as_str(), Duration::from_secs(10));
    c.eval("page", &format!("location.assign('http://localhost:{port}/sign-in'), 1"));
    c.wait(|v| v["browser"] == format!("http://localhost:{port}/sign-in").as_str(), Duration::from_secs(10));
    none_within(&mut c, Duration::from_secs(2), |v| v.get("sign_in_path").is_some() || v.get("shown").is_some());
    assert_eq!(common::text(&c.eval("page", "location.origin")), format!("http://127.0.0.1:{port}"));
    assert!(c.quit().success());
    let _ = user.kill();
    let _ = user.wait();
}

/// The sign-in path's contract: a daemon that refuses the window's sign-in right after it signed
/// in does not make the client loop: one sign-in by itself, then the `service` view says why.
#[test]
fn a_refusing_daemon_does_not_make_the_client_loop() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut user = w.serve(0);
    let mut c = w.client(&[]);
    page(&mut c);
    c.eval("page", "location.assign('/sign-in'), 1");
    c.wait(|v| v["sign_in_path"] == true, LONG);
    page(&mut c);
    c.eval("page", "location.assign('/sign-in'), 1");
    c.wait(|v| why(v, "sign_in_loop"), LONG);
    none_within(&mut c, Duration::from_secs(3), |v| v.get("shown").is_some());
    let pages = c.seen.iter().filter(|v| shown(v, "page")).count();
    assert_eq!(pages, 2, "the first page and one sign-in by itself");
    assert!(c.quit().success());
    let _ = user.kill();
    let _ = user.wait();
}
