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
    fn new() -> World { Self::seed("empty") }

    fn seed(profile: &str) -> World {
        let dir = tempfile::tempdir().unwrap();
        let bin = real_core_dir(dir.path());
        let shell = login_shell(dir.path(), &[&bin]);
        let data = seeded_dir(dir.path(), profile);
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

/// The page's own way to the sign-in path: its session dropped first, as the page drops it
/// (a refused token, a sign-out). The page never goes there holding a session; one that does
/// counts itself signed in and puts its address back to `/` at once, and the client's sign-in
/// to `/#code=…` is then a change of the fragment alone, which loads nothing.
fn to_sign_in(c: &mut Client) {
    c.eval("page", "localStorage.removeItem('workriver.session'), location.assign('/sign-in'), 1");
}

/// Nothing of the kind comes within `d`.
fn none_within(c: &mut Client, d: Duration, pred: impl Fn(&Value) -> bool) {
    if let Some(v) = c.try_wait(pred, d) {
        panic!("unexpected: {v}");
    }
}

/// Runs `js` in the page after two seconds: by then WebKit no longer counts the gesture that the
/// test's own evaluation carries, so what `js` does is the page's script alone, no user's.
fn late(c: &mut Client, js: &str) {
    c.eval("page", &format!("setTimeout(() => {{ {js} }}, 2000), 1"));
}

/// A link filling the page, to `href` with `target`, for a click.
fn link(c: &mut Client, href: &str, target: &str) {
    c.eval("page", &format!("(() => {{ document.querySelectorAll('.wr').forEach(a => a.remove()); const a = document.createElement('a'); a.className = 'wr'; a.href = '{href}'; a.target = '{target}'; a.style = 'position:fixed;inset:0;display:block;z-index:9'; document.body.append(a); return 1 }})()"));
    std::thread::sleep(Duration::from_millis(300));
}

/// A frame filling the page whose body is `html`: the empty document a frame has from its start
/// (of the page's origin), written by the page. Its navigation to `about:blank` is refused like
/// any address not the daemon's, and the empty document stays; a frame with an address of its
/// own would not load (`srcdoc` is not the daemon's, and the daemon's pages refuse to be framed).
/// A link in it fills the frame; its style is set by script, since the page's content policy,
/// which the frame inherits, refuses a style attribute.
fn frame(c: &mut Client, html: &str) {
    c.eval("page", &format!("(() => {{ document.querySelectorAll('.wr').forEach(a => a.remove()); const f = document.createElement('iframe'); f.className = 'wr'; f.id = 'fr'; f.style = 'position:fixed;inset:0;width:100vw;height:100vh;border:0;z-index:9'; document.body.append(f); const d = f.contentDocument; d.body.innerHTML = '{html}'; d.querySelectorAll('a').forEach(a => a.style = 'position:fixed;inset:0;display:block'); return 1 }})()"));
    std::thread::sleep(Duration::from_millis(500));
}

/// The number of threads of process `pid`, as `ps` lists them: a `ps` that failed, or listed
/// none, is no count (P3-8).
fn threads(pid: u32) -> usize {
    let out = Command::new("/bin/ps").args(["-M", "-p", &pid.to_string()]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "ps failed: {}", String::from_utf8_lossy(&out.stderr));
    let n = text.lines().count().saturating_sub(1);
    assert!(n > 0, "ps listed no thread of {pid}: {text}");
    n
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

/// Client.md 2: the page view has Screen Time off. With it on, WebKit asks the system's
/// extension service for its Screen Time controller, synchronously on the main thread, when
/// the daemon's page appears; once the system stops launching that extension (seen on this
/// machine: every launch of it waited forever), the call can wait behind it for good, and the
/// window stops answering: no script's answer, no event, no repaint.
#[test]
fn the_page_view_has_no_screen_time_controller() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut user = w.serve(0);
    let mut c = w.client(&[]);
    page(&mut c);
    assert_eq!(session(&mut c), 200, "the window is signed in as the user");
    for view in ["page", "terminal"] {
        c.send(json!({"screen_time": view}));
        let v = c.wait(|v| v["screen_time"] == view, Duration::from_secs(10));
        assert_eq!(v["installed"], false, "{view}: {v}");
    }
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

/// Without WebKit's facts (the wrappers left out, as another wry would leave them: P2-1, P2-2)
/// the daemon's page still loads and works on its origin, and nothing it does causes anything:
/// its way to the sign-in path signs nothing in, a user's click on a link to another origin opens
/// no browser. A load the client starts itself and that fails is still seen.
#[test]
fn without_webkits_facts_the_page_loads_and_causes_nothing() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut user = w.serve(0);
    let mut c = w.client(&[("WR_TEST_WRAPPERS", "off")]);
    page(&mut c);
    assert_eq!(session(&mut c), 200);
    to_sign_in(&mut c);
    c.wait(|v| v["page_loaded"] == "/sign-in", LONG);
    link(&mut c, "https://example.org/x", "");
    c.send(json!({"click": "page", "at": [200, 200]}));
    c.wait(|v| v["browser_denied"] == "https://example.org/x", Duration::from_secs(5));
    none_within(&mut c, Duration::from_secs(3), |v| v.get("sign_in_path").is_some() || v.get("shown").is_some() || v.get("browser").is_some() || v.get("navigation_failed").is_some());
    assert!(c.quit().success());
    let _ = user.kill();
    let _ = user.wait();
    // A core that names a port nothing listens on: the client's own load of it fails, and is seen.
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    fake_core(&bin);
    let port = free_port();
    std::fs::write(bin.join("status.json"), format!(r#"{{"serving":true,"address":"http://127.0.0.1:{port}/","instance":"t"}}"#)).unwrap();
    std::fs::write(bin.join("open.txt"), format!("http://127.0.0.1:{port}/#code={}\n", "e".repeat(64))).unwrap();
    let shell = login_shell(dir.path(), &[&bin]);
    let (s, d) = (shell.display().to_string(), dir.path().join("data").display().to_string());
    let mut c = Client::start(dir.path(), &[("SHELL", s.as_str()), ("WORKRIVER_NEXT_DATA", d.as_str()), ("WR_TEST_WRAPPERS", "off")]);
    c.wait(|v| shown(v, "page"), LONG);
    c.wait(|v| v["navigation_failed"].is_u64(), Duration::from_secs(30));
    assert!(c.quit().success());
}

/// The two tests that need agents own the machine separately. Quitting
/// the client must leave both services and their agents alive.
struct Machine(Child);

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The client under test starts the daemon itself (its `service` view's button), and the
/// daemon starts its agents; what runs on the directory then.
fn started_by_the_client(w: &World, c: &mut Client) -> (Machine, Vec<u32>) {
    c.wait(|v| why(v, "not_running"), LONG);
    std::thread::sleep(Duration::from_millis(800));
    c.eval("service", "document.querySelector('button').click(), 1");
    page(c);
    let mut machine = Machine(Command::new(real_core()).args(["machine", "--port", "0", "--data"]).arg(&w.data)
        .env_clear().env("PATH", "/usr/bin:/bin").env("HOME", w.home()).env("SHELL", &w.shell)
        .env("WORKRIVER_USER", "1").spawn().unwrap());
    assert!(until(LONG, || {
        assert!(machine.0.try_wait().unwrap().is_none());
        processes_of(&w.data).len() >= 4
    }), "both services and their agents run: {:?}", processes_of(&w.data));
    (machine, processes_of(&w.data))
}

/// Client.md 2: quitting the client that started the daemon stops neither it nor its agents:
/// seen by this test's process, which is not the client.
#[test]
fn quitting_the_client_that_started_the_daemon_leaves_it_and_its_agents() {
    let _one = one_at_a_time();
    let w = World::seed("demo");
    let mut c = w.client(&[]);
    let (_machine, before) = started_by_the_client(&w, &mut c);
    assert!(c.quit().success());
    std::thread::sleep(Duration::from_secs(1));
    for p in &before {
        assert!(alive(*p), "{p} ended when the client quit");
    }
    assert!(serving_port(&w.data).is_some(), "the daemon still serves");
}

/// Client.md 2: killing the client that started the daemon (its abrupt death, as the daemon's
/// first parent) stops neither it nor its agents.
#[test]
fn killing_the_client_that_started_the_daemon_leaves_it_and_its_agents() {
    let _one = one_at_a_time();
    let w = World::seed("demo");
    let mut c = w.client(&[]);
    let (_machine, before) = started_by_the_client(&w, &mut c);
    // SAFETY: the client this test started.
    assert_eq!(unsafe { libc::kill(c.child.id() as i32, libc::SIGKILL) }, 0);
    let _ = c.child.wait();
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
    // Each link fills the page and is clicked as a user clicks, through AppKit: only a user's
    // click opens anything (a script's: the next test).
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
/// each attempt ends in a named refusal, and none reaches a handler; the bundled `service`
/// document's call, the allowed one, arrived. The one call Tauri lets through its access list
/// from every view, its channel's fetch, answers the page with nothing: it finds only what was
/// queued for the page's own view, and nothing is (client.md 4, the stated limit).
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
    let from = c.seen.len();
    let tried = c.eval(
        "page",
        "(() => { window.__wr_g = {}; const i = window.__TAURI_INTERNALS__; if (!i || !i.invoke) return 'no bridge'; const calls = [['service_state', { again: true }, undefined], ['service_start', {}, undefined], ['plugin:app|version', {}, undefined], ['pty_open', { cols: 80, rows: 24 }, undefined], ['pty_read', { id: 1 }, undefined], ['pty_write', { id: 1, data: [104] }, undefined], ['pty_resize', { id: 1, cols: 80, rows: 24 }, undefined], ['pty_close', { id: 1 }, undefined], ['pane_set', { pane: 'max' }, undefined], ['plugin:__TAURI_CHANNEL__|fetch', null, { headers: { 'Tauri-Channel-Id': '0' } }], ['plugin:__TAURI_CHANNEL__|fetch', null, { headers: { 'Tauri-Channel-Id': '1' } }], ['plugin:__TAURI_CHANNEL__|fetch', null, undefined]]; calls.forEach(([cmd, args, opts], n) => { try { i.invoke(cmd, args, opts).then(v => window.__wr_g[n] = 'ok ' + JSON.stringify(v), e => window.__wr_g[n] = 'refused ' + String(e)) } catch (e) { window.__wr_g[n] = 'threw ' + String(e) } }); return calls.length })()",
    );
    assert_eq!(tried, 12, "the page made each call");
    let mut results = Value::Null;
    assert!(until(Duration::from_secs(10), || {
        results = c.eval("page", "window.__wr_g");
        results.as_object().is_some_and(|o| o.len() == 12)
    }), "each call ended: {results}");
    eprintln!("the page's calls: {results}");
    let r = |n: usize| results[n.to_string()].as_str().unwrap_or_default().to_string();
    // The client's eight commands (the service's two, the pty's five, the pane's one) and a
    // plugin's: each refused by name before any handler.
    for n in 0..9 {
        assert!(r(n).starts_with("refused ") && r(n).contains("not allowed"), "call {n}: {}", r(n));
    }
    assert_eq!(r(9), "refused data not found");
    assert_eq!(r(10), "refused data not found");
    assert_eq!(r(11), "refused missing channel id header");
    // Over the whole time, from before the first call: no handler of the client's was entered,
    // to accept or to refuse.
    std::thread::sleep(Duration::from_secs(1));
    let _ = c.try_wait(|_| false, Duration::from_millis(500));
    assert!(c.seen[from..].iter().all(|v| v.get("arrived").is_none() && v.get("refused").is_none()), "{:?}", &c.seen[from..]);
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
    // Not loaded, and not opened either: no user clicked a link.
    c.eval("page", &format!("location.assign('http://127.0.0.1:{other}/sign-in'), 1"));
    c.wait(|v| v["browser_denied"] == format!("http://127.0.0.1:{other}/sign-in").as_str(), Duration::from_secs(10));
    c.eval("page", &format!("location.assign('http://localhost:{port}/sign-in'), 1"));
    c.wait(|v| v["browser_denied"] == format!("http://localhost:{port}/sign-in").as_str(), Duration::from_secs(10));
    none_within(&mut c, Duration::from_secs(2), |v| v.get("sign_in_path").is_some() || v.get("shown").is_some() || v.get("browser").is_some());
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
    to_sign_in(&mut c);
    c.wait(|v| v["sign_in_path"] == true, LONG);
    page(&mut c);
    to_sign_in(&mut c);
    c.wait(|v| why(v, "sign_in_loop"), LONG);
    none_within(&mut c, Duration::from_secs(3), |v| v.get("shown").is_some());
    let pages = c.seen.iter().filter(|v| shown(v, "page")).count();
    assert_eq!(pages, 2, "the first page and one sign-in by itself");
    assert!(c.quit().success());
    let _ = user.kill();
    let _ = user.wait();
}

/// Client.md 2: the system's browser opens only for a user's click on a link of the top
/// document (P2-2): a script's click on a link, a script's navigation or new window, and a
/// user's click on a link inside a frame open nothing, and the page stays where it is.
#[test]
fn only_a_users_click_on_a_link_of_the_top_document_opens_the_browser() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut user = w.serve(0);
    let mut c = w.client(&[]);
    let port = page(&mut c);
    let denied = |c: &mut Client, url: &str| {
        let u = url.to_string();
        c.wait(move |v| v["browser_denied"] == u.as_str(), Duration::from_secs(10));
    };
    // The positive control: the user's click.
    link(&mut c, "https://example.org/user", "");
    c.send(json!({"click": "page", "at": [200, 200]}));
    c.wait(|v| v["browser"] == "https://example.org/user", Duration::from_secs(10));
    link(&mut c, "https://example.org/script", "");
    late(&mut c, "document.querySelector('.wr').click()");
    denied(&mut c, "https://example.org/script");
    link(&mut c, "https://example.org/script-blank", "_blank");
    late(&mut c, "document.querySelector('.wr').click()");
    denied(&mut c, "https://example.org/script-blank");
    late(&mut c, "location.assign('https://example.org/assign')");
    denied(&mut c, "https://example.org/assign");
    late(&mut c, "window.open('https://example.org/open')");
    denied(&mut c, "https://example.org/open");
    // A link in a frame to another origin that would load in the frame is stopped by the page's
    // own content policy before the client is asked; one that leaves for the top document is the
    // client's to decide, and the frame started it.
    frame(&mut c, "<a href=\\'https://example.org/in-frame\\' target=\\'_top\\'>x</a>");
    assert_eq!(c.eval("page", "document.getElementById('fr').contentDocument.querySelectorAll('a').length"), 1, "the frame holds the link");
    c.send(json!({"click": "page", "at": [200, 200]}));
    denied(&mut c, "https://example.org/in-frame");
    none_within(&mut c, Duration::from_secs(2), |v| v.get("browser").is_some());
    assert_eq!(c.seen.iter().filter(|v| v.get("browser").is_some()).count(), 1, "the user's click alone");
    assert_eq!(common::text(&c.eval("page", "location.origin")), format!("http://127.0.0.1:{port}"));
    assert!(c.quit().success());
    let _ = user.kill();
    let _ = user.wait();
}

/// The sign-in path's contract (P2-3): only the top document's own navigation to exactly the
/// sign-in path signs the window in again. A frame cannot go there itself: the daemon's content
/// policy (`frame-src 'none'`) stops its load before the client is asked, and nothing follows. A
/// navigation of the top document that a frame started (a link in it with `target=_top`, clicked
/// by the user) reaches the client, which sees that the frame started it and causes nothing.
/// Neither does the path with a query or a fragment, or an address changed by script; a
/// navigation the client does not count sets no deadline (it would never be seen to finish).
#[test]
fn only_the_top_documents_own_navigation_to_exactly_the_sign_in_path_signs_in() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut user = w.serve(0);
    let mut c = w.client(&[]);
    page(&mut c);
    let quiet = |v: &Value| v.get("sign_in_path").is_some() || v.get("navigation_failed").is_some() || v.get("shown").is_some();
    // An address changed by script: no navigation at all.
    c.eval("page", "history.pushState(null, '', '/sign-in'), 1");
    c.eval("page", "history.pushState(null, '', '/'), 1");
    // A frame's own load of the path: stopped by the daemon's policy, before the client.
    frame(&mut c, "<p>a frame</p>");
    late(&mut c, "document.getElementById('fr').contentWindow.location.assign('/sign-in')");
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(c.eval("page", "document.getElementById('fr').contentWindow.location.href"), "about:blank", "the frame did not load it");
    assert!(c.seen.iter().all(|v| !v["navigation"].as_str().is_some_and(|u| u.ends_with("/sign-in"))), "the client was not asked");
    // The top document sent to the path by a frame: the client is asked, sees the frame, and
    // only lets it load.
    frame(&mut c, "<a href=\\'/sign-in\\' target=\\'_top\\'>x</a>");
    assert_eq!(c.eval("page", "document.getElementById('fr').contentDocument.querySelectorAll('a').length"), 1, "the frame holds the link");
    c.send(json!({"click": "page", "at": [200, 200]}));
    let seen = c.wait(|v| v["frame_navigation"].as_str().is_some_and(|u| u.ends_with("/sign-in")), Duration::from_secs(10));
    assert!(seen["facts"].as_str().is_some_and(|f| f.contains("from_top: Some(false)")), "the frame started it: {seen}");
    c.wait(|v| v["page_loaded"] == "/sign-in", LONG);
    // Longer than a navigation is given: none of these set a deadline, and none signed in.
    none_within(&mut c, NAVIGATION_WITHIN_AND_SOME, quiet);
    // Each near match: its own navigation seen and loaded, and over every event from its start
    // through a quiet time (those consumed on the way to its load included), no sign-in.
    let port = c.seen.iter().rev().find_map(|v| shown(v, "page").then(|| v["port"].as_u64()).flatten()).unwrap();
    for (near, told) in [("/sign-in?x=1", "/sign-in?x=1"), ("/sign-in#x", "/sign-in")] {
        let from = c.seen.len();
        c.eval("page", &format!("location.assign('{near}'), 1"));
        let told = format!("http://127.0.0.1:{port}{told}");
        c.wait(|v| v["navigation"] == told.as_str(), LONG);
        c.wait(|v| v["page_loaded"] == "/sign-in", LONG);
        let _ = c.try_wait(|_| false, Duration::from_secs(2));
        let after = &c.seen[from..];
        assert!(!after.iter().any(quiet), "{near}: {after:?}");
    }
    // The positive control: the top document's own navigation to exactly the path.
    to_sign_in(&mut c);
    c.wait(|v| v["sign_in_path"] == true, LONG);
    page(&mut c);
    assert_eq!(session(&mut c), 200);
    assert!(c.quit().success());
    let _ = user.kill();
    let _ = user.wait();
}

const NAVIGATION_WITHIN_AND_SOME: Duration = Duration::from_secs(12);

/// A daemon's stand-in on a port of the system's (the client loads it as the daemon's page):
/// `/` takes a code from its fragment (as it loads, and when the fragment alone changes) and
/// posts it to `/exchange/<code>`; `/sign-in` answers after `slow`. Answers the port and the
/// paths it was asked for, in order.
fn stand_in_daemon(slow: Duration) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{BufRead, BufReader, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let a = std::sync::Arc::clone(&asked);
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut conn) = conn else { return };
            let a = std::sync::Arc::clone(&a);
            std::thread::spawn(move || {
                let mut line = String::new();
                let mut r = BufReader::new(conn.try_clone().unwrap());
                if r.read_line(&mut line).is_err() {
                    return;
                }
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).map_or(true, |n| n == 0) || h == "\r\n" {
                        break;
                    }
                }
                let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                a.lock().unwrap().push(path.clone());
                // One page, as the daemon's is: it takes a code on load and on a change of the
                // fragment; signed in (`signed`), the sign-in page goes back to the root at once
                // by its address alone, as the daemon's page does with a session.
                let take = "function take() { const m = location.hash.match(/^#code=([0-9a-f]{64})$/); if (!m) return; history.replaceState(null, '', '/'); fetch('/exchange/' + m[1]) } addEventListener('hashchange', take)";
                let body = if path == "/sign-in" {
                    std::thread::sleep(slow);
                    format!("<!doctype html><title>sign in</title><p>run workriver open</p><script>{take}; if (sessionStorage.getItem('signed')) history.replaceState(null, '', '/')</script>")
                } else if path == "/" {
                    format!("<!doctype html><title>root</title><p>root</p><script>{take}; take()</script>")
                } else {
                    String::new()
                };
                let _ = write!(conn, "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncache-control: no-store\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
    (port, asked)
}

/// The sign-in path's contract (C2's second review, P2-3): the client signs the window in once
/// the sign-in page is the view's document (committed), never at the navigation's decision while
/// the document before it is still shown. A logged-out root whose sign-in page answers slowly
/// (3 s): the code comes by a load of its own, which finishes, and nothing fails; without the
/// wait, the code would reach the root as a change of its fragment alone, which the root
/// exchanges while the client waits for a load that never comes. And a sign-in page that has
/// gone back to the root by its address alone (signed in) gets its code as a change of the
/// fragment: the client sets no deadline for it, the page exchanges it, and nothing fails.
#[test]
fn a_slow_sign_in_page_is_signed_in_once_it_is_the_document() {
    let _one = one_at_a_time();
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    fake_core(&bin);
    let (port, asked) = stand_in_daemon(Duration::from_secs(3));
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    std::fs::write(bin.join("status.json"), format!(r#"{{"serving":true,"address":"http://127.0.0.1:{port}/","instance":"t"}}"#)).unwrap();
    std::fs::write(bin.join("open.txt"), format!("http://127.0.0.1:{port}/#code={first}\n")).unwrap();
    let shell = login_shell(dir.path(), &[&bin]);
    let (s, d) = (shell.display().to_string(), dir.path().join("data").display().to_string());
    let mut c = Client::start(dir.path(), &[("SHELL", s.as_str()), ("WORKRIVER_NEXT_DATA", d.as_str())]);
    c.wait(|v| shown(v, "page"), LONG);
    c.wait(|v| v["page_loaded"] == "/", LONG);
    assert!(until(Duration::from_secs(10), || asked.lock().unwrap().contains(&format!("/exchange/{first}"))));
    // The root, logged out, goes to the sign-in path; the next sign-in gives another code.
    std::fs::write(bin.join("open.txt"), format!("http://127.0.0.1:{port}/#code={second}\n")).unwrap();
    let from = c.seen.len();
    late(&mut c, "location.assign('/sign-in')");
    c.wait(|v| v["sign_in_path"] == true, LONG);
    c.wait(|v| shown(v, "page"), LONG);
    c.wait(|v| v["page_loaded"] == "/", LONG);
    let _ = c.try_wait(|_| false, NAVIGATION_WITHIN_AND_SOME);
    let after = &c.seen[from..];
    let at = |pred: &dyn Fn(&Value) -> bool| after.iter().position(pred);
    assert!(after.iter().all(|v| v.get("navigation_failed").is_none() && !why(v, "sign_in_loop")), "{after:?}");
    let committed = at(&|v| v["sign_in_committed"] == true).expect("the sign-in page committed");
    let signed = at(&|v| shown(v, "page")).expect("signed in");
    assert!(committed < signed, "signed in only once the sign-in page was the document: {after:?}");
    let got = asked.lock().unwrap().clone();
    assert_eq!(got.iter().filter(|p| **p == format!("/exchange/{second}")).count(), 1, "{got:?}");
    assert!(got.iter().position(|p| p == "/sign-in") < got.iter().position(|p| *p == format!("/exchange/{second}")), "{got:?}");
    // Signed in, the sign-in page is back at the root before the code comes (the core's open
    // waits a second): the code is a change of the fragment alone. (Another start of the
    // daemon: a second sign-in to one start within 30 s is a loop.)
    let third = "c".repeat(64);
    std::fs::write(bin.join("status.json"), format!(r#"{{"serving":true,"address":"http://127.0.0.1:{port}/","instance":"t2"}}"#)).unwrap();
    std::fs::write(bin.join("open.txt"), format!("http://127.0.0.1:{port}/#code={third}\n")).unwrap();
    std::fs::write(bin.join("delay-open"), "1").unwrap();
    let from = c.seen.len();
    c.eval("page", "sessionStorage.setItem('signed', '1'), 1");
    late(&mut c, "location.assign('/sign-in')");
    c.wait(|v| v["sign_in_committed"] == true, LONG);
    c.wait(|v| v["same_document"] == true, LONG);
    let _ = c.try_wait(|_| false, NAVIGATION_WITHIN_AND_SOME);
    let after = &c.seen[from..];
    assert!(after.iter().all(|v| v.get("navigation_failed").is_none() && !why(v, "sign_in_loop")), "{after:?}");
    let got = asked.lock().unwrap().clone();
    assert_eq!(got.iter().filter(|p| **p == format!("/exchange/{third}")).count(), 1, "{got:?}");
    assert!(c.quit().success());
}

/// Closing the page ends what it was waiting for (P2-8): with the daemon stopped, a navigation
/// that fails is under way when the page goes to the sign-in path; the sign-in finds no daemon
/// and the `service` view replaces the page; nothing of the page is done after that, the failed
/// navigation's deadline included.
#[test]
fn closing_the_page_ends_what_it_was_waiting_for() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut user = w.serve(0);
    let mut c = w.client(&[]);
    page(&mut c);
    stop(&w.data);
    let _ = user.wait();
    c.eval("page", "location.assign('/a'), 1");
    std::thread::sleep(Duration::from_secs(3));
    to_sign_in(&mut c);
    c.wait(|v| why(v, "not_running"), LONG);
    none_within(&mut c, NAVIGATION_WITHIN_AND_SOME, |v| v.get("shown").is_some() || v.get("navigation_failed").is_some() || v.get("sign_in_path").is_some());
    assert!(processes_of(&w.data).is_empty(), "the client started nothing");
    assert!(c.quit().success());
}

/// One waiter for the page's navigations (P2-10): a burst of them, which reaches the client's
/// callback, makes no thread of its own, and the page still signs in when it goes to the
/// sign-in path after it (P3-8: the counts are checked to be counts).
#[test]
fn a_burst_of_navigations_makes_no_threads() {
    let _one = one_at_a_time();
    let w = World::new();
    let mut user = w.serve(0);
    let mut c = w.client(&[]);
    page(&mut c);
    std::thread::sleep(Duration::from_secs(1));
    let before = threads(c.child.id());
    // Each navigation started by an evaluation of its own: timers of the page would end with
    // the document the first navigation replaces.
    for n in 0..40 {
        c.send(json!({"eval": "page", "js": format!("location.assign('/?n={n}'), 1")}));
        std::thread::sleep(Duration::from_millis(15));
    }
    let during = threads(c.child.id());
    assert!(during < before + 5, "{before} threads before, {during} during");
    // The burst reached the client's callback: the count compared is of navigations seen.
    let _ = c.try_wait(|_| false, Duration::from_millis(400));
    let seen = c.seen.iter().filter(|v| v["navigation"].as_str().is_some_and(|u| u.contains("/?n="))).count();
    assert!(seen >= 5, "{seen} of the burst's navigations reached the client");
    assert!(until(LONG, || c.eval("page", "document.readyState") == "complete"), "the burst's last page loaded");
    to_sign_in(&mut c);
    c.wait(|v| v["sign_in_path"] == true, LONG);
    page(&mut c);
    assert!(c.quit().success());
    let _ = user.kill();
    let _ = user.wait();
}

/// Client.md 3 (P3-5): no core where the login shell looks; once one is installed there,
/// "Check again" finds it, with no restart of the client.
#[test]
fn check_again_finds_a_core_installed_since() {
    let _one = one_at_a_time();
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let shell = login_shell(dir.path(), &[&bin]);
    let data = data_dir(dir.path());
    let _stops = Stops(data.clone());
    let (s, d) = (shell.display().to_string(), data.display().to_string());
    let mut c = Client::start(dir.path(), &[("SHELL", s.as_str()), ("WORKRIVER_NEXT_DATA", d.as_str())]);
    c.wait(|v| why(v, "not_installed"), LONG);
    std::thread::sleep(Duration::from_millis(800));
    std::os::unix::fs::symlink(real_core(), bin.join("workriver-next")).unwrap();
    c.eval("service", "document.querySelector('button').click(), 1");
    c.wait(|v| why(v, "not_running"), LONG);
    assert!(c.quit().success());
}
