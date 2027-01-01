//! The terminal's pane, on the real executable (client.md 2 and 4; page.md 21.7, C2). Run with
//! `--features test-hooks`: each test opens a window on the screen for a few seconds, never
//! focused. The shell is the account's zsh as a login shell of the test's own home: `HOME`,
//! `ZDOTDIR` and `HISTFILE` are the test's, so no profile or history of the user's is read or
//! written. No address is set: the settings are shown in the page's place. The checks with a page
//! are in tests/window.rs (`the_page_reaches_no_command`).
#![cfg(feature = "test-hooks")]

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use common::*;
use serde_json::{Value, json};

const LONG: Duration = Duration::from_secs(30);
const SHORT: Duration = Duration::from_secs(5);

/// The bar's height and the inset of the window's top view (src/pane.rs).
const BAR: f64 = 28.0;
const TOP: f64 = 32.0;
const LEAST_PAGE: f64 = 120.0;

/// A client of `home` that shows its settings.
fn client(home: &Home) -> Client {
    client_of(home.command())
}

fn client_of(command: Command) -> Client {
    let mut c = Client::start(command);
    c.until_shows("settings");
    c
}

/// What the terminal shows, its lines joined.
fn screen(c: &mut Client) -> String {
    text(&c.eval("terminal", "window.terminal ? (() => { const b = terminal.buffer.active; const out = []; for (let i = 0; i < b.length; i++) out.push(b.getLine(i).translateToString(true)); return out.join('\\n') })() : ''"))
}

/// Waits until the terminal shows `needle`, and returns what it shows.
fn until_shown(c: &mut Client, needle: &str) -> String {
    let mut s = String::new();
    let ok = until(LONG, || {
        s = screen(c);
        s.contains(needle)
    });
    assert!(ok, "{needle:?} was not shown; the terminal shows:\n{s}");
    s
}

/// Types `keys` as the user's keys reach xterm.js (its input, as from the keyboard).
fn typed(c: &mut Client, keys: &str) {
    c.eval("terminal", &format!("terminal.input({}, true), 1", json!(keys)));
}

/// Opens the pane by its button, and waits for its shell and its prompt. Returns the shell's
/// process.
fn opened(c: &mut Client) -> u32 {
    c.eval("terminal", "document.getElementById('toggle').click(), 1");
    let v = c.wait(|v| v.get("shell").is_some() && v.get("pid").is_some(), LONG);
    until_shown(c, "wr$");
    v["pid"].as_u64().unwrap() as u32
}

/// The frames of the views as AppKit has them, the window's size, its views and title.
fn frames(c: &mut Client) -> Value {
    std::thread::sleep(Duration::from_millis(400));
    c.send(json!({"frames": true}));
    c.wait(|v| v.get("frames").is_some(), SHORT)
}

fn frame(f: &Value, view: &str) -> [f64; 5] {
    let a = f["frames"][view].as_array().unwrap_or_else(|| panic!("no frame of {view}: {f}"));
    [0, 1, 2, 3, 4].map(|i| a[i].as_f64().unwrap())
}

/// The point of the element `id` of the terminal's document: its middle, in CSS pixels.
fn middle(c: &mut Client, id: &str) -> (f64, f64) {
    let v = c.eval("terminal", &format!("(() => {{ const r = document.getElementById('{id}').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2] }})()"));
    (v[0].as_f64().unwrap(), v[1].as_f64().unwrap())
}

/// The handle dragged `by` points up (down when negative): a press, moves a frame apart, a
/// release, as the document's pointer events. (AppKit's own drag events, sent to a window that
/// is not the key one, as a test's never is, are dropped by WebKit after the press: a person's
/// drag is checked by hand.)
fn drag(c: &mut Client, by: f64) {
    c.eval("terminal", &format!("(() => {{ const h = document.getElementById('handle'); const r = h.getBoundingClientRect(); const y0 = screenY + r.y + 2; const ev = (t, y) => h.dispatchEvent(new PointerEvent(t, {{ bubbles: true, pointerId: 7, button: 0, buttons: t === 'pointerup' ? 0 : 1, screenY: y, clientY: r.y + 2 }})); ev('pointerdown', y0); let k = 0; const step = () => {{ k++; ev('pointermove', y0 - {by} * k / 8); if (k < 8) setTimeout(step, 30); else setTimeout(() => ev('pointerup', y0 - {by}), 30) }}; setTimeout(step, 30); return 1 }})()"));
    std::thread::sleep(Duration::from_millis(800));
}

/// A user's click (AppKit's) on the element `id` of the terminal's document.
fn click(c: &mut Client, id: &str) {
    let (x, y) = middle(c, id);
    c.send(json!({"click": "terminal", "at": [x, y]}));
    c.wait(|v| v["clicked"] == "terminal", SHORT);
    std::thread::sleep(Duration::from_millis(400));
}

/// Whether process `pid` is there at all, a zombie included.
fn there(pid: u32) -> bool {
    let out = Command::new("/bin/ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
    !String::from_utf8_lossy(&out.stdout).trim().is_empty()
}

/// The process whose command line is exactly `line` and whose parent is `parent`.
fn child_named(parent: u32, line: &str) -> Option<u32> {
    let out = Command::new("/usr/bin/pgrep").args(["-P", &parent.to_string(), "-f", &format!("^{line}$")]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).lines().next().and_then(|l| l.trim().parse().ok())
}

/// A shell and its foreground job: the shell, and `sleep <n>` it runs.
fn shell_and_job(c: &mut Client, n: u32) -> (u32, u32) {
    let shell = opened(c);
    typed(c, &format!("sleep {n}\r"));
    let mut job = None;
    assert!(until(LONG, || {
        job = child_named(shell, &format!("sleep {n}"));
        job.is_some()
    }), "the job runs");
    (shell, job.unwrap())
}

/// What a call of `cmd` with `args` from the view `view` ended in: `ok …` or `refused …`.
fn call(c: &mut Client, view: &str, cmd: &str, args: &str) -> String {
    c.eval(view, &format!("(() => {{ window.__wr_c = null; window.__TAURI_INTERNALS__.invoke('{cmd}', {args}).then(v => window.__wr_c = 'ok ' + JSON.stringify(v), e => window.__wr_c = 'refused ' + String(e)); return 1 }})()"));
    let mut r = Value::Null;
    assert!(until(SHORT, || {
        r = c.eval(view, "window.__wr_c");
        r.is_string()
    }), "the call of {cmd} from {view} ended");
    text(&r)
}

/// The lines of `seen` from `from` on that say a command of the client's arrived or was
/// refused by its own check: a handler entered.
fn handled(c: &Client, from: usize) -> Vec<Value> {
    c.seen[from..].iter().filter(|v| v.get("arrived").is_some() || v.get("refused").is_some()).cloned().collect()
}

fn settle(c: &mut Client) {
    let _ = c.try_wait(|_| false, Duration::from_millis(800));
}

/// Reads shell `id`'s output by hand, as the document does, into `window.__wr_out`, as text.
fn read_by_hand(c: &mut Client, id: u64) {
    c.eval("terminal", &format!("(async () => {{ window.__wr_out = ''; const d = new TextDecoder(); for (;;) {{ const b = await window.__TAURI_INTERNALS__.invoke('pty_read', {{ id: {id} }}); if (!b.byteLength) break; window.__wr_out += d.decode(new Uint8Array(b)) }} }})(), 1"));
}

/// Check 2: the pty's commands are reached by the bundled terminal document in the view
/// `terminal`, and by nothing else: not the settings' view, not a frame of the terminal's
/// document, not a document reached by a navigation, not a new window, not a second start of
/// the client with arguments. The page: tests/window.rs.
#[test]
fn only_the_bundled_terminal_document_reaches_the_pty() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    // The allowed call: from the terminal's document, it arrives, once.
    let from = c.seen.len();
    let r = call(&mut c, "terminal", "pane_set", "{ pane: 'collapsed' }");
    assert!(r.starts_with("ok "), "{r}");
    settle(&mut c);
    assert_eq!(handled(&c, from), [json!({"arrived": "pane_set"})]);

    // The settings' view: Tauri's access list refuses each by name before any handler.
    let from = c.seen.len();
    for (cmd, args) in [("pty_open", "{ cols: 80, rows: 24 }"), ("pty_read", "{ id: 1 }"), ("pty_write", "{ id: 1, data: [104] }"), ("pty_resize", "{ id: 1, cols: 80, rows: 24 }"), ("pty_close", "{ id: 1 }"), ("pane_set", "{ pane: 'max' }")] {
        let r = call(&mut c, "settings", cmd, args);
        assert!(r.starts_with("refused ") && r.contains("not allowed"), "{cmd} from the settings: {r}");
    }
    // A frame of the terminal's document: one with an address of its own is not loaded (its
    // content policy: no frame), and the empty one has no bridge of its own; a call through
    // its parent's is the terminal document's own.
    let f = c.eval("terminal", "(() => { const f = document.createElement('iframe'); f.src = 'tauri://localhost/terminal.html'; document.body.append(f); const g = document.createElement('iframe'); document.body.append(g); window.__wr_f = [f, g]; return 1 })()");
    assert_eq!(f, 1);
    std::thread::sleep(Duration::from_secs(1));
    let inside = c.eval("terminal", "(() => { const [f, g] = window.__wr_f; let a; try { a = f.contentWindow.location.href } catch (e) { a = 'cross ' + e } return [a, typeof g.contentWindow.__TAURI_INTERNALS__, f.contentWindow.terminal === undefined] })()");
    assert_ne!(inside[0], "tauri://localhost/terminal.html", "the framed document did not load: {inside}");
    assert_eq!(inside[1], "undefined", "an empty frame has no bridge of its own: {inside}");
    assert_eq!(inside[2], true);
    // A navigation of the terminal view to another bundled document is refused: the view keeps its document.
    c.eval("terminal", "window.__wr_mark = 7; location.href = 'tauri://localhost/settings.html'; 1");
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(c.eval("terminal", "[location.href, window.__wr_mark]"), json!(["tauri://localhost/terminal.html", 7]));
    // A new window: none is made, and no view.
    c.eval("terminal", "String(window.open('tauri://localhost/terminal.html'))");
    let f = frames(&mut c);
    assert_eq!(f["views"], json!(["settings", "terminal"]));
    assert_eq!(f["windows"], 1);
    // A second start of the client, with arguments: it raises the window and does nothing else.
    let second = home.command().args(["--pty", "/bin/echo", "pwned"]).env("SHELL", "/bin/echo").output().unwrap();
    assert!(second.status.success(), "{second:?}");
    c.wait(|v| v["raised"] == true, SHORT);
    settle(&mut c);
    assert_eq!(handled(&c, from), Vec::<Value>::new(), "no handler was entered");
    assert!(c.seen[from..].iter().all(|v| v.get("shell").is_none()), "no shell was opened");
    assert!(c.quit().success());
}

/// The settings' one command is reached by the bundled settings alone; the terminal's document is
/// refused it by Tauri's access list.
#[test]
fn only_the_settings_document_sets_the_address() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    let from = c.seen.len();
    let r = call(&mut c, "settings", "url_set", "{ url: null }");
    assert!(r.starts_with("ok "), "{r}");
    settle(&mut c);
    assert_eq!(handled(&c, from), [json!({"arrived": "url_set"})], "the allowed call arrives once");
    let from = c.seen.len();
    let r = call(&mut c, "terminal", "url_set", "{ url: 'http://evil.example/' }");
    assert!(r.starts_with("refused ") && r.contains("not allowed"), "from the terminal: {r}");
    settle(&mut c);
    assert_eq!(handled(&c, from), Vec::<Value>::new(), "no handler was entered");
    assert!(!home.settings().exists(), "nothing was kept");
    assert!(c.quit().success());
}

/// Decision 146: the pane's button (a user's click, AppKit's) and its handle (dragged) move both
/// views; the frames AppKit has are those asked, a height past the window clamped so
/// that the page keeps its least visible height; maximized, the pane is the window below the
/// title bar; the menu's item does what the button does, and the document is told.
#[test]
fn the_button_and_a_drag_move_both_views_and_the_frames_are_what_was_asked() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    let f = frames(&mut c);
    let (w, h) = (f["window"][0].as_f64().unwrap(), f["window"][1].as_f64().unwrap());
    // Collapsed: the bar along the bottom edge, the page above it.
    assert_eq!(frame(&f, "terminal")[..4], [0.0, h - BAR, w, BAR]);
    assert_eq!(frame(&f, "settings")[..4], [0.0, 0.0, w, h - BAR]);
    assert_eq!(c.eval("terminal", "['max', 'close'].map(id => document.getElementById(id).checkVisibility())"), json!([false, false]), "a collapsed pane's bar has the one button");
    c.shot("pane-collapsed.png");
    // The button opens it at its first height, and a shell with a prompt.
    let from = c.seen.len();
    click(&mut c, "toggle");
    let seen_shell = |c: &Client| c.seen[from..].iter().find(|v| v.get("shell").is_some() && v.get("pid").is_some()).cloned();
    if seen_shell(&c).is_none() {
        c.wait(|v| v.get("shell").is_some() && v.get("pid").is_some(), LONG);
    }
    let shell = seen_shell(&c).unwrap();
    assert!(shell["pid"].is_u64());
    until_shown(&mut c, "wr$");
    let f = frames(&mut c);
    assert_eq!(frame(&f, "terminal")[..4], [0.0, h - 320.0, w, 320.0]);
    assert_eq!(frame(&f, "settings")[..4], [0.0, 0.0, w, h - 320.0]);
    assert_eq!(c.eval("terminal", "[innerHeight, document.body.dataset.pane]"), json!([320, "open"]));
    typed(&mut c, "echo opened-$((6*7))\r");
    until_shown(&mut c, "opened-42");
    assert_eq!(c.eval("terminal", "['max', 'close'].map(id => document.getElementById(id).checkVisibility())"), json!([true, true]));
    assert_eq!(c.eval("terminal", "getComputedStyle(document.querySelector('.xterm-viewport')).backgroundColor === getComputedStyle(document.body).backgroundColor"), true, "no strip of another colour under the last line");
    c.shot("pane-open.png");
    // The handle dragged 150 points up: the pane grows by as much.
    drag(&mut c, 150.0);
    let f = frames(&mut c);
    assert_eq!(frame(&f, "terminal")[..4], [0.0, h - 470.0, w, 470.0]);
    assert_eq!(frame(&f, "settings")[..4], [0.0, 0.0, w, h - 470.0]);
    c.shot("pane-resized.png");
    // Dragged past the window's top: clamped, the page keeps its least height in sight.
    drag(&mut c, 5000.0);
    let f = frames(&mut c);
    let most = h - TOP - LEAST_PAGE;
    assert_eq!(frame(&f, "terminal")[..4], [0.0, h - most, w, most]);
    assert_eq!(c.eval("settings", "innerHeight").as_f64(), Some(LEAST_PAGE), "what is seen of the page");
    // Maximized: the window below the title bar; the page's document has no height.
    click(&mut c, "max");
    let f = frames(&mut c);
    assert_eq!(frame(&f, "terminal")[..4], [0.0, TOP, w, h - TOP]);
    assert_eq!(c.eval("terminal", "innerHeight").as_f64(), Some(h - TOP), "the whole pane is seen");
    assert_eq!(c.eval("settings", "innerHeight"), 0);
    // Back: the height it had.
    click(&mut c, "max");
    assert_eq!(frame(&frames(&mut c), "terminal")[3], most);
    // The window made smaller than the pane: the pane is clamped again.
    c.send(json!({"size": [900, 500]}));
    c.wait(|v| v["size"].is_array(), SHORT);
    let f = frames(&mut c);
    let (w2, h2) = (f["window"][0].as_f64().unwrap(), f["window"][1].as_f64().unwrap());
    assert_eq!(frame(&f, "terminal")[..4], [0.0, h2 - (h2 - TOP - LEAST_PAGE), w2, h2 - TOP - LEAST_PAGE]);
    // The button collapses it; the shell goes on.
    click(&mut c, "toggle");
    let f = frames(&mut c);
    assert_eq!(frame(&f, "terminal")[..4], [0.0, h2 - BAR, w2, BAR]);
    assert_eq!(c.eval("terminal", "document.body.dataset.pane"), "collapsed");
    assert!(there(shell["pid"].as_u64().unwrap() as u32), "collapsing ends no shell");
    // The menu's item (and its key) opens it without the document, and tells it.
    c.send(json!({"menu": "terminal"}));
    c.wait(|v| v["menu"] == "terminal", SHORT);
    let f = frames(&mut c);
    assert!(frame(&f, "terminal")[3] > BAR);
    assert_eq!(c.eval("terminal", "document.body.dataset.pane"), "open");
    c.send(json!({"menu": "terminal"}));
    c.wait(|v| v["menu"] == "terminal", SHORT);
    assert_eq!(frame(&frames(&mut c), "terminal")[3], BAR);
    // The pane opens again at the height it had when it was last set open (the drag past
    // the window's top, clamped), not at what was asked: a window taller than ever since gives it
    // no more than it had.
    c.send(json!({"size": [900, h + 150.0]}));
    c.wait(|v| v["size"].is_array(), SHORT);
    let h3 = frames(&mut c)["window"][1].as_f64().unwrap();
    assert!(h3 - TOP - LEAST_PAGE > most, "the window leaves room for more than the pane had: {h3}");
    c.send(json!({"menu": "terminal"}));
    c.wait(|v| v["menu"] == "terminal", SHORT);
    assert_eq!(frame(&frames(&mut c), "terminal")[3], most, "the height it had");
    assert!(c.quit().success());
}

/// Check 2, the handler's own part: a call from the right view whose document is not the
/// bundled one (its address changed in place, which the view's navigation rule does not see)
/// passes Tauri's access list, which knows only the view, and is refused by the command's own
/// check, each of the terminal's six and the settings' one; the same view's own document is let
/// through first.
#[test]
fn a_command_from_its_view_with_another_document_is_refused_by_its_handler() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    let from = c.seen.len();
    assert!(call(&mut c, "terminal", "pane_set", "{ pane: 'collapsed' }").starts_with("ok "));
    assert!(call(&mut c, "settings", "url_set", "{ url: null }").starts_with("ok "));
    settle(&mut c);
    assert_eq!(handled(&c, from), [json!({"arrived": "pane_set"}), json!({"arrived": "url_set"})]);
    for (view, to) in [("terminal", "/other.html"), ("settings", "/settings.html?x=1")] {
        c.eval(view, &format!("history.pushState(null, '', '{to}'), 1"));
        assert_eq!(c.eval(view, "location.href"), json!(format!("tauri://localhost{to}")));
    }
    let from = c.seen.len();
    let calls = [
        ("terminal", "pty_open", "{ cols: 80, rows: 24 }"),
        ("terminal", "pty_read", "{ id: 1 }"),
        ("terminal", "pty_write", "{ id: 1, data: [104] }"),
        ("terminal", "pty_resize", "{ id: 1, cols: 80, rows: 24 }"),
        ("terminal", "pty_close", "{ id: 1 }"),
        ("terminal", "pane_set", "{ pane: 'max' }"),
        ("settings", "url_set", "{ url: 'http://evil.example/' }"),
    ];
    for (view, cmd, args) in calls {
        let r = call(&mut c, view, cmd, args);
        assert_eq!(r, "refused refused", "{cmd} from the {view} view with another document");
    }
    settle(&mut c);
    let want: Vec<Value> = calls.iter().map(|(view, cmd, _)| json!({"refused": cmd, "label": view})).collect();
    assert_eq!(handled(&c, from), want, "each handler was entered and refused it itself");
    assert!(c.seen[from..].iter().all(|v| v.get("shell").is_none() && v.get("shown").is_none()), "nothing was done");
    assert_eq!(frame(&frames(&mut c), "terminal")[3], BAR, "the pane was not set");
    assert!(!home.settings().exists(), "no address was kept");
    assert!(c.quit().success());
}

/// Check 3: the terminal's view goes nowhere: no navigation to another address (another
/// bundled document, the loopback, the web), no new window, no frame, no connection.
#[test]
fn the_terminal_view_navigates_nowhere() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    let from = c.seen.len();
    c.eval("terminal", "window.__wr_mark = 1");
    for to in ["tauri://localhost/settings.html", "http://127.0.0.1:9/", "https://example.invalid/", "about:blank", "javascript:void(0)"] {
        c.eval("terminal", &format!("(() => {{ try {{ location.href = '{to}' }} catch (e) {{}} return 1 }})()"));
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(c.eval("terminal", "[location.href, window.__wr_mark]"), json!(["tauri://localhost/terminal.html", 1]), "to {to}");
    }
    // A link the user clicks, to another origin: nothing opens, not even the browser.
    c.eval("terminal", "(() => { const a = document.createElement('a'); a.id = 'wr-link'; a.href = 'https://example.invalid/'; a.textContent = 'link'; a.style = 'position:fixed;inset:0;display:block;z-index:9'; document.body.append(a); return 1 })()");
    std::thread::sleep(Duration::from_millis(300));
    click(&mut c, "wr-link");
    assert_eq!(c.eval("terminal", "[location.href, window.__wr_mark]"), json!(["tauri://localhost/terminal.html", 1]));
    c.eval("terminal", "document.getElementById('wr-link').remove(), String(window.open('https://example.invalid/'))");
    // No connection to any address, this computer's included.
    let fetched = c.eval("terminal", "(() => { window.__wr_n = null; fetch('http://127.0.0.1:9/').then(() => window.__wr_n = 'fetched', e => window.__wr_n = 'refused'); return 1 })()");
    assert_eq!(fetched, 1);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(c.eval("terminal", "window.__wr_n"), "refused");
    let f = frames(&mut c);
    assert_eq!(f["views"], json!(["settings", "terminal"]));
    assert_eq!(f["windows"], 1);
    settle(&mut c);
    assert!(c.seen[from..].iter().all(|v| v.get("browser").is_none()), "no browser was opened: {:?}", &c.seen[from..]);
    assert!(c.quit().success());
}

/// Check 4: opening takes no program, argument, environment or directory: whatever the call
/// carries besides its channel and size, the shell is the account's login shell in its home.
#[test]
fn open_takes_no_program() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    let r = call(&mut c, "terminal", "pty_open", "{ cols: 100, rows: 30, output: '__CHANNEL__:1', program: '/bin/echo', args: ['pwned'], env: { INJECTED: 'yes' }, cwd: '/tmp', directory: '/tmp', shell: '/bin/sh' }");
    let id: u64 = r.strip_prefix("ok ").and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{r}"));
    read_by_hand(&mut c, id);
    assert!(until(LONG, || text(&c.eval("terminal", "window.__wr_out")).contains("wr$")), "a prompt");
    let line = "echo \"[$0][$(pwd -P)][${INJECTED-none}]\"\r";
    let data: Vec<u8> = line.bytes().collect();
    let r = call(&mut c, "terminal", "pty_write", &format!("{{ id: {id}, data: {} }}", json!(data)));
    assert!(r.starts_with("ok"), "{r}");
    let want = format!("[-zsh][{}][none]", home.path().canonicalize().unwrap().display());
    assert!(until(LONG, || text(&c.eval("terminal", "window.__wr_out")).contains(&want)), "{want}: {}", c.eval("terminal", "window.__wr_out"));
    assert!(!text(&c.eval("terminal", "window.__wr_out")).contains("pwned\r\n"));
    assert!(c.quit().success());
}

/// Check 5: the client listens on nothing and has no network socket, with the pane open and its
/// shell running; nothing of the pty crosses a socket.
#[test]
fn the_client_listens_on_nothing() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    opened(&mut c);
    typed(&mut c, "echo through-the-channel\r");
    until_shown(&mut c, "through-the-channel");
    let pid = c.child.id().to_string();
    let out = Command::new("/usr/sbin/lsof").args(["-nP", "-a", "-p", &pid, "-i"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.trim().is_empty(), "the client's network sockets:\n{text}");
    // The check can see a socket: the same command on a process that listens.
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let me = Command::new("/usr/sbin/lsof").args(["-nP", "-a", "-p", &std::process::id().to_string(), "-i"]).output().unwrap();
    assert!(String::from_utf8_lossy(&me.stdout).contains("LISTEN"), "lsof sees a listener");
    drop(l);
    assert!(c.quit().success());
}

/// A login shell standing in for the account's: it writes the environment it was given to
/// `given-env` in the home, and ends. awk adds nothing to an environment.
fn dumping_shell(home: &Path) -> PathBuf {
    script(home, "dump-env", "#!/usr/bin/awk -f\nBEGIN { f = ENVIRON[\"HOME\"] \"/given-env\"; for (k in ENVIRON) print k \"=\" ENVIRON[k] > f; close(f) }\n")
}

fn given(home: &Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = std::fs::read_to_string(home.join("given-env")).unwrap().lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    v.sort();
    v
}

/// Check 6: the shell's environment is exactly the client's own, less every `WORKRIVER_*`, with
/// `TERM`, `COLORTERM` and (no locale of its own) `LC_CTYPE`, and nothing else; whether the
/// client was started under the user's marker or under an agent's token. And in a real login
/// shell, nothing of workriver's is there.
#[test]
fn the_shell_has_nothing_of_workrivers_in_its_environment() {
    let _one = one_at_a_time();
    for (name, value) in [("WORKRIVER_USER", "1"), ("WORKRIVER_TOKEN", "an-agents-token")] {
        // What the shell is given, by a shell that writes it down.
        let home = Home::new();
        let dump = dumping_shell(home.path()).display().to_string();
        let own = [(name, value), ("WORKRIVER_NEXT_DATA", "/nowhere"), ("WORKRIVER_ANYTHING", "x"), ("KEEP_ME", "kept value")];
        let mut command = home.command();
        command.envs(own).env("SHELL", dump.as_str());
        let mut c = client_of(command);
        let ready = c.seen.iter().find(|v| v.get("ready").is_some()).unwrap().clone();
        let names: Vec<String> = ready["env"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_string()).collect();
        assert!(names.iter().any(|n| n == name), "the client was started with {name}");
        settle(&mut c);
        c.eval("terminal", "document.getElementById('toggle').click(), 1");
        c.wait(|v| v.get("shell").is_some(), LONG);
        assert!(until(LONG, || home.path().join("given-env").is_file()), "the shell wrote what it was given");
        std::thread::sleep(Duration::from_millis(300));
        let got = given(home.path());
        let got_names: Vec<&str> = got.iter().map(|(k, _)| k.as_str()).collect();
        let mut want: Vec<String> = names.iter().filter(|n| !n.starts_with("WORKRIVER_")).cloned().chain(["TERM", "COLORTERM", "LC_CTYPE"].map(String::from)).collect();
        want.sort();
        want.dedup();
        assert_eq!(got_names, want, "exactly the client's own, less workriver's, with the three");
        let value_of = |k: &str| got.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(value_of("TERM"), Some("xterm-256color"));
        assert_eq!(value_of("COLORTERM"), Some("truecolor"));
        assert_eq!(value_of("LC_CTYPE"), Some("UTF-8"));
        assert_eq!(value_of("KEEP_ME"), Some("kept value"));
        assert_eq!(value_of("HOME"), Some(home.path().to_str().unwrap()));
        assert!(c.quit().success());
        // A client with no `SHELL` of its own: the account's login shell from the user
        // database runs, as a login shell, and is given exactly the same, with `SHELL` naming
        // it (the pty library's; client.md 4, check 6), as it writes down before any profile
        // (its `.zshenv`, first of the user's files it reads). Its profile adds nothing of
        // workriver's either.
        let account = account_shell();
        assert!(account.ends_with("/zsh"), "this check reads what zsh was given; the account's shell is {account}");
        let home = Home::new();
        std::fs::write(home.path().join(".zshenv"), DUMP_ENV).unwrap();
        let mut command = home.command();
        command.envs(own).env_remove("SHELL");
        let mut c = client_of(command);
        let ready = c.seen.iter().find(|v| v.get("ready").is_some()).unwrap().clone();
        let names: Vec<String> = ready["env"].as_array().unwrap().iter().map(|n| n.as_str().unwrap().to_string()).collect();
        assert!(!names.iter().any(|n| n == "SHELL"), "the client has no SHELL: {names:?}");
        settle(&mut c);
        let pid = opened(&mut c);
        assert_eq!(exec_of(pid, "-"), ["-zsh"], "a login shell");
        let got = given_env(home.path(), names.iter().any(|n| n == "LOGNAME"));
        let got_names: Vec<&str> = got.iter().map(|(k, _)| k.as_str()).collect();
        let mut want: Vec<String> = names.iter().filter(|n| !n.starts_with("WORKRIVER_")).cloned().chain(["TERM", "COLORTERM", "LC_CTYPE", "SHELL"].map(String::from)).collect();
        want.sort();
        want.dedup();
        assert_eq!(got_names, want, "the client's own, less workriver's, with the three and SHELL");
        assert!(got.contains(&("SHELL".into(), account.clone())), "{got:?}");
        typed(&mut c, "echo \"workrivers=$(env | grep -c '^WORKRIVER_') keep=$KEEP_ME\"\r");
        until_shown(&mut c, "workrivers=0 keep=kept value");
        assert!(c.quit().success());
    }
}

/// Check 7: what the far side prints (here a script standing for an ssh's far side) changes
/// nothing outside the pane: no clipboard (OSC 52), no link opened (OSC 8, or an address in
/// plain text, even clicked by the user), no title (OSC 0 and 2), no sound or notification.
#[test]
fn what_the_far_side_prints_changes_no_clipboard_opens_nothing_and_titles_nothing() {
    let _one = one_at_a_time();
    let home = Home::new();
    script(home.path(), "far-side", "#!/bin/sh\nprintf '\\033]52;c;UFdORUQ=\\007'\nprintf '\\033]52;p;UFdORUQ=\\033\\\\'\nprintf '\\033]0;TITLE-ZERO\\007\\033]2;TITLE-TWO\\007'\nprintf '\\033]8;;https://example.invalid/osc8\\033\\\\OSC8-LINK-TEXT-OSC8-LINK-TEXT\\033]8;;\\033\\\\\\n'\nprintf 'plain https://example.invalid/plain-address-plain-address\\n'\nprintf '\\007far-side-done\\n'\n");
    let mut c = client(&home);
    settle(&mut c);
    opened(&mut c);
    c.send(json!({"pasteboard": true}));
    let before = c.wait(|v| v.get("pasteboard").is_some(), SHORT)["pasteboard"].clone();
    // Spies on what could reach outside the pane from the document: the clipboard, a
    // notification, a sound; and on xterm.js's title. (xterm.js parses a bell as an event that
    // nothing here listens to: it makes no sound of its own.)
    c.eval("terminal", "(() => { window.__wr_spy = []; window.__wr_clicks = 0; addEventListener('click', () => window.__wr_clicks++, true); navigator.clipboard && (navigator.clipboard.writeText = t => { window.__wr_spy.push('writeText ' + t); return Promise.resolve() }); const ex = document.execCommand.bind(document); document.execCommand = (...a) => { window.__wr_spy.push('exec ' + a[0]); return ex(...a) }; window.Notification = function () { window.__wr_spy.push('notification') }; window.Audio = function () { window.__wr_spy.push('audio') }; window.AudioContext = function () { window.__wr_spy.push('audio context') }; window.__wr_titles = []; terminal.onTitleChange(t => window.__wr_titles.push(t)); return 1 })()");
    typed(&mut c, &format!("{}/far-side\r", home.path().display()));
    let s = until_shown(&mut c, "far-side-done");
    assert!(s.contains("OSC8-LINK-TEXT"), "a hyperlink's text is shown, as text");
    // Each printed address clicked by the user (AppKit's click on its cell).
    for needle in ["OSC8-LINK-TEXT", "plain-address"] {
        let at = c.eval("terminal", &format!("(() => {{ const b = terminal.buffer.active; for (let i = 0; i < b.length; i++) {{ const x = b.getLine(i).translateToString(true).indexOf('{needle}'); if (x >= 0) {{ const r = document.querySelector('.xterm-screen').getBoundingClientRect(); const cw = r.width / terminal.cols, ch = r.height / terminal.rows; return [r.x + (x + 3) * cw, r.y + (i - b.viewportY + 0.5) * ch] }} }} return null }})()"));
        let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
        c.send(json!({"click": "terminal", "at": [x, y]}));
        c.wait(|v| v["clicked"] == "terminal", SHORT);
        std::thread::sleep(Duration::from_millis(500));
    }
    settle(&mut c);
    c.send(json!({"pasteboard": true}));
    let after = c.wait(|v| v.get("pasteboard").is_some(), SHORT)["pasteboard"].clone();
    assert_eq!(before, after, "nothing was written to the system's pasteboard");
    assert_eq!(c.eval("terminal", "window.__wr_clicks"), 2, "both clicks reached the document");
    assert_eq!(c.eval("terminal", "[window.__wr_spy, window.__wr_titles, document.title, location.href]"), json!([[], [], "workriver", "tauri://localhost/terminal.html"]));
    let f = frames(&mut c);
    assert_eq!(f["title"], "workriver", "the window's title is the client's");
    assert_eq!(f["views"], json!(["settings", "terminal"]));
    assert!(c.seen.iter().all(|v| v.get("browser").is_none() && v.get("browser_denied").is_none()), "nothing asked to open anything");
    assert!(c.quit().success());
}

/// The user's copy and paste reach the terminal: a copy puts the selection on the copy's own
/// data (the system's keys reach it through the menu's Copy, which a person checks), and a paste
/// reaches the shell as typed, bracketed when the shell asks for it. Neither touches the system's
/// pasteboard here: the events carry their own data.
#[test]
fn the_users_copy_and_paste_work() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    opened(&mut c);
    c.send(json!({"pasteboard": true}));
    let before = c.wait(|v| v.get("pasteboard").is_some(), SHORT)["pasteboard"].clone();
    typed(&mut c, "echo COPY-ME-中文-日本語\r");
    until_shown(&mut c, "\nCOPY-ME-中文-日本語");
    let copied = c.eval("terminal", "(() => { const b = terminal.buffer.active; let row = -1; for (let i = 0; i < b.length; i++) if (b.getLine(i).translateToString(true).startsWith('COPY-ME')) row = i; terminal.selectLines(row, row); const dt = new DataTransfer(); const e = new ClipboardEvent('copy', { clipboardData: dt, bubbles: true, cancelable: true }); document.querySelector('.xterm-helper-textarea').dispatchEvent(e); return dt.getData('text/plain') })()");
    assert_eq!(text(&copied).trim_end(), "COPY-ME-中文-日本語");
    // A paste at the prompt runs what was pasted once Return is pressed.
    let paste = |c: &mut Client, t: &str| {
        c.eval("terminal", &format!("(() => {{ const dt = new DataTransfer(); dt.setData('text/plain', {}); document.querySelector('.xterm-helper-textarea').dispatchEvent(new ClipboardEvent('paste', {{ clipboardData: dt, bubbles: true, cancelable: true }})); return 1 }})()", json!(t)));
    };
    paste(&mut c, "echo pasted-$((40+2))-粘贴");
    std::thread::sleep(Duration::from_millis(500));
    typed(&mut c, "\r");
    until_shown(&mut c, "\npasted-42-粘贴");
    // Bracketed, when the program asks: what `cat -v` sees of a paste.
    // The terminal's echo off, so that what is shown is what `cat` was given.
    typed(&mut c, "printf '\\033[?2004h'; stty -echo; cat -v\r");
    std::thread::sleep(Duration::from_millis(800));
    paste(&mut c, "inside\n");
    until_shown(&mut c, "^[[200~inside");
    typed(&mut c, "\r");
    until_shown(&mut c, "\n^[[201~");
    // An end mark in what is pasted (at its start, its middle and its end) does not end
    // the paste: the client takes them out, and its own end comes once, last.
    paste(&mut c, "\u{1b}[201~one\u{1b}[201~two\n\u{1b}[201~");
    until_shown(&mut c, "^[[200~onetwo");
    typed(&mut c, "\r");
    let mut s = String::new();
    assert!(until(LONG, || {
        s = screen(&mut c);
        s.split_once("^[[200~onetwo").is_some_and(|(_, t)| t.contains("\n^[[201~"))
    }), "the paste's end came: {s}");
    std::thread::sleep(Duration::from_millis(500));
    let s = screen(&mut c);
    let tail = &s[s.find("^[[200~onetwo").unwrap()..];
    assert_eq!(tail.matches("^[[201~").count(), 1, "one end, the client's own: {tail}");
    assert!(tail.trim_end().ends_with("^[[201~"), "{tail}");
    typed(&mut c, "\u{3}");
    c.send(json!({"pasteboard": true}));
    let after = c.wait(|v| v.get("pasteboard").is_some(), SHORT)["pasteboard"].clone();
    assert_eq!(before, after);
    assert!(c.quit().success());
}

/// Check 7: what is dragged from elsewhere is no paste of the user's, and would come past what a paste
/// is rid of. Let go at the cursor, where xterm.js has its field, it does not reach the shell.
#[test]
fn what_is_dropped_on_the_terminal_reaches_no_shell() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    opened(&mut c);
    let at = c.eval("terminal", "(() => { const f = document.querySelector('.xterm-helper-textarea'); f.addEventListener('input', e => { window.__came = e.inputType }); const r = f.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2] })()");
    let before = screen(&mut c);
    c.send(json!({"drop": "terminal", "by": vec![at.clone(); 4], "link": "https://example.org/dropped"}));
    c.wait(|v| v["dropped"] == "terminal", LONG);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(c.eval("terminal", "window.__came ?? null"), Value::Null);
    assert_eq!(screen(&mut c), before);
    assert!(c.quit().success());
}

/// Check 7, with a real zsh at its prompt: what is pasted runs nothing before Return is pressed,
/// whatever control characters are in it. Ctrl-C would leave the bracketed paste, and what follows
/// would be typed; Ctrl-O runs the line of a paste that is not bracketed.
#[test]
fn a_paste_with_control_characters_runs_nothing() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    opened(&mut c);
    let ran = |n: &str| home.path().join(n);
    let paste = |c: &mut Client, t: &str| {
        c.eval("terminal", &format!("(() => {{ const dt = new DataTransfer(); dt.setData('text/plain', {}); document.querySelector('.xterm-helper-textarea').dispatchEvent(new ClipboardEvent('paste', {{ clipboardData: dt, bubbles: true, cancelable: true }})); return 1 }})()", json!(t)));
        std::thread::sleep(Duration::from_secs(1));
    };
    assert_eq!(c.eval("terminal", "terminal.modes.bracketedPasteMode"), true);
    paste(&mut c, &format!("echo one\u{3}touch {}\n", ran("bracketed").display()));
    assert!(!ran("bracketed").exists(), "{}", screen(&mut c));
    typed(&mut c, "\u{3}");
    typed(&mut c, "unset zle_bracketed_paste\r");
    assert!(until(SHORT, || c.eval("terminal", "terminal.modes.bracketedPasteMode") == false));
    paste(&mut c, &format!("touch {}\u{f}", ran("plain").display()));
    assert!(!ran("plain").exists(), "{}", screen(&mut c));
    // It is the user's Return that runs it.
    typed(&mut c, "\r");
    assert!(until(SHORT, || ran("plain").exists()), "{}", screen(&mut c));
    assert!(c.quit().success());
}

/// Check 4 and decision 139: the account's shell as a login shell, interactive, on a terminal,
/// in the home.
#[test]
fn it_is_a_login_shell_with_a_terminal() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    opened(&mut c);
    typed(&mut c, "echo \"[$0][$(pwd -P)][${options[login]}][${options[interactive]}][$([ -t 0 ] && echo tty)][$TERM]\"\r");
    until_shown(&mut c, &format!("[-zsh][{}][on][on][tty][xterm-256color]", home.path().canonicalize().unwrap().display()));
    assert!(c.quit().success());
}

/// The pane's size reaches the shell (its terminal's size, `SIGWINCH`): a taller pane, a
/// narrower window.
#[test]
fn resize_reaches_the_shell() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    opened(&mut c);
    let mut sizes = Vec::new();
    for step in [json!({"pane": 300}), json!({"pane": 500}), json!({"size": [700, 700]})] {
        c.send(step);
        std::thread::sleep(Duration::from_millis(800));
        let shown = c.eval("terminal", "[terminal.rows, terminal.cols]");
        let (rows, cols) = (shown[0].as_u64().unwrap(), shown[1].as_u64().unwrap());
        typed(&mut c, "clear; echo \"size=$(stty size)\"\r");
        until_shown(&mut c, &format!("size={rows} {cols}"));
        sizes.push((rows, cols));
    }
    assert!(sizes[1].0 > sizes[0].0, "a taller pane, more rows: {sizes:?}");
    assert!(sizes[2].1 < sizes[1].1, "a narrower window, fewer columns: {sizes:?}");
    assert!(c.quit().success());
}

/// The shell and the job in its foreground end with the client, quit, its window closed, or
/// killed, and with the pane closed by its button; a reload of the terminal's document ends the
/// shell before and cannot reach it.
#[test]
fn the_shell_ends_with_the_client() {
    let _one = one_at_a_time();
    for (n, how) in [(7101, "quit"), (7102, "close"), (7103, "kill")] {
        let home = Home::new();
        let mut c = client(&home);
        settle(&mut c);
        let (shell, job) = shell_and_job(&mut c, n);
        match how {
            "quit" => assert!(c.quit().success()),
            "close" => {
                c.send(json!({"close": true}));
                assert!(until(SHORT, || c.child.try_wait().unwrap().is_some()), "closing the window quits the client");
            }
            _ => {
                c.child.kill().unwrap();
                c.child.wait().unwrap();
            }
        }
        assert!(until(SHORT, || !there(shell) && !there(job)), "{how}: the shell {shell} and its job {job} ended");
    }
    // The pane's close button: the client goes on, the shell and its job end and are reaped.
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    let (shell, job) = shell_and_job(&mut c, 7104);
    click(&mut c, "close");
    let gone = until(SHORT, || !there(shell) && !there(job));
    if !gone {
        let ps = Command::new("/bin/ps").args(["-o", "pid,ppid,stat,command", "-p", &format!("{shell},{job}")]).output().unwrap();
        panic!("closing the pane ends the shell and its job, reaped:\n{}\n{:?}", String::from_utf8_lossy(&ps.stdout), &c.seen[c.seen.len().saturating_sub(8)..]);
    }
    assert_eq!(c.eval("terminal", "document.body.dataset.pane"), "collapsed");
    // A reload: the shell before ends, and the new document reaches it by no number. (The client
    // ends it at the load; the old document, its read cut off by the reload, may close it
    // first: either way it ends.)
    let (shell, job) = shell_and_job(&mut c, 7105);
    let old = c.seen.iter().rev().find_map(|v| v["shell"].as_u64()).unwrap();
    c.eval("terminal", "location.reload(), 1");
    assert!(until(LONG, || !there(shell) && !there(job)), "a reload ends the shell before");
    std::thread::sleep(Duration::from_secs(1));
    let r = call(&mut c, "terminal", "pty_write", &format!("{{ id: {old}, data: [101, 120, 105, 116, 13] }}"));
    assert!(r.contains("no such shell"), "{r}");
    assert!(c.quit().success());
}

/// An input method's composition (Chinese, then Japanese), as AppKit gives it to the view:
/// only the committed text reaches the shell, never what was marked on the way. (The input
/// method's own candidate window, and the system's keys that drive it, are a person's check.)
#[test]
fn an_input_methods_committed_text_reaches_the_shell() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = client(&home);
    settle(&mut c);
    opened(&mut c);
    typed(&mut c, "echo \"[");
    for (marked, text) in [(json!(["z", "zh", "zhong", "zhongwen"]), "中文"), (json!(["に", "にほ", "にほんご"]), "日本語")] {
        c.send(json!({"ime": "terminal", "marked": marked, "text": text}));
        let r = c.wait(|v| v["ime"] == "terminal", SHORT);
        assert_eq!(r["ok"], true, "{r}");
        std::thread::sleep(Duration::from_millis(400));
    }
    typed(&mut c, "]\" | od -An -tx1\r");
    // 中文日本語 in UTF-8, and nothing of what was marked.
    let s = until_shown(&mut c, "\nwr$");
    let bytes: String = s.lines().skip_while(|l| !l.contains("| od")).skip(1).take_while(|l| !l.starts_with("wr$")).collect::<Vec<_>>().join(" ");
    let bytes: Vec<&str> = bytes.split_whitespace().collect();
    assert_eq!(bytes.join(" "), "5b e4 b8 ad e6 96 87 e6 97 a5 e6 9c ac e8 aa 9e 5d 0a", "{s}");
    assert!(c.quit().success());
}
