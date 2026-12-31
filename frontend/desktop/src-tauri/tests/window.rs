//! The window, its settings and the page in it, on the real executable (client.md 2 to 4). Run
//! with `--features test-hooks`: each test opens a window on the screen for a few seconds, never
//! focused. The page service is a stand-in of the test's own (tests/common), and in one test the
//! real one (`WORKRIVER_NEXT_EXE`), always on a port the system gives.
#![cfg(feature = "test-hooks")]

mod common;

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use common::*;
use serde_json::{Value, json};

const LONG: Duration = Duration::from_secs(40);
const SHORT: Duration = Duration::from_secs(5);
/// How often the client asks the address (src/lib.rs).
const ASK_EVERY: Duration = Duration::from_secs(5);

/// A client whose settings hold `url`, with its page shown.
fn on_page(home: &Home) -> Client {
    let mut c = home.client(&[]);
    c.until_shows("page");
    assert!(until(SHORT, || c.eval("page", "document.readyState") == "complete"));
    c
}

/// What the settings show: the address in the field, the sentence, and whether they offer the way
/// back to the page.
fn settings(c: &mut Client) -> (String, String, bool) {
    let v = c.eval("settings", "[document.getElementById('url').value, document.getElementById('said').textContent, !document.getElementById('back').hidden]");
    assert!(v.is_array(), "the settings are shown: {v}");
    (text(&v[0]), text(&v[1]), v[2] == true)
}

/// The address `url` typed into the settings, and "Open" pressed.
fn set(c: &mut Client, url: &str) {
    c.eval("settings", &format!("document.getElementById('url').value = {}, document.getElementById('open').click(), 1", json!(url)));
}

/// Waits until the client loads the page again and its document is there. (The page's view is a new
/// one then, and a script given to the one before is never answered.)
fn loaded_again(c: &mut Client) {
    c.wait(|v| v.get("loading").is_some(), ASK_EVERY * 3);
    c.wait(|v| v["page_load"] == "Started", SHORT);
}

/// Whether the code of [`APP`] drew its page.
fn drawn(c: &mut Client) -> bool {
    c.eval("page", "document.getElementById('here')?.textContent") == "the page"
}

fn press(c: &mut Client, id: &str) {
    c.eval("terminal", &format!("document.getElementById('{id}').click(), 1"));
}

/// Whose the window's keys are.
fn keys(c: &mut Client) -> Value {
    c.send(json!({"keys": true}));
    c.wait(|v| v.get("keys").is_some(), SHORT)["keys"].clone()
}

/// The terminal opened by its button; the shell's process.
fn terminal(c: &mut Client) -> u32 {
    assert!(until(SHORT, || c.eval("terminal", "document.getElementById('toggle').title !== ''") == true), "its script has run");
    press(c, "toggle");
    c.wait(|v| v.get("shell").is_some() && v.get("pid").is_some(), LONG)["pid"].as_u64().unwrap() as u32
}

/// What the client's bar says of the page service.
fn bar(c: &mut Client) -> String {
    text(&c.eval("terminal", "document.getElementById('reach').textContent"))
}

/// Marks the page's document, so that a load of another is seen.
fn mark(c: &mut Client) {
    assert_eq!(c.eval("page", "window.__wr_mark = 'the same document'"), "the same document");
}

fn marked(c: &mut Client) -> bool {
    c.eval("page", "window.__wr_mark") == "the same document"
}

fn frames(c: &mut Client) -> Value {
    std::thread::sleep(Duration::from_millis(400));
    c.send(json!({"frames": true}));
    c.wait(|v| v.get("frames").is_some(), SHORT)
}

/// Whether AppKit has the view hidden.
fn hidden(f: &Value, view: &str) -> bool {
    f["frames"][view][5] == 1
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

/// The user's click (AppKit's) on the page.
fn click(c: &mut Client) {
    c.send(json!({"click": "page", "at": [200, 200]}));
}

fn denied(c: &mut Client, url: &str) {
    let u = url.to_string();
    c.wait(move |v| v["browser_denied"] == u.as_str(), Duration::from_secs(10));
}

fn no_browser(seen: &[Value]) {
    assert!(seen.iter().all(|v| v.get("browser").is_none()), "nothing was opened: {seen:?}");
}

// ---- the window

/// Decision 146: the terminal's pane is a second view of the one window, docked at its bottom; the
/// client's Rust side sets both views' frames, for the pane's height and for the window's size.
#[test]
fn the_pane_is_a_second_view_of_the_window() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = home.client(&[]);
    c.until_shows("settings");
    std::thread::sleep(Duration::from_millis(500));
    let heights = |c: &mut Client| {
        std::thread::sleep(Duration::from_millis(500));
        (c.eval("settings", "innerHeight").as_i64().unwrap(), c.eval("terminal", "innerHeight").as_i64().unwrap())
    };
    assert_eq!(c.eval("settings", "location.href"), "tauri://localhost/settings.html");
    assert_eq!(c.eval("terminal", "location.href"), "tauri://localhost/terminal.html");
    let (s0, t0) = heights(&mut c);
    assert_eq!(t0, 28, "collapsed, the pane is its bar");
    c.send(json!({"pane": 300}));
    let (s1, t1) = heights(&mut c);
    assert_eq!(t1, 300);
    assert_eq!(s0 + t0, s1 + t1, "the upper view gives the pane what it takes");
    c.send(json!({"size": [900, 600]}));
    let (s2, t2) = heights(&mut c);
    assert_eq!((s1 - s2, t2), (200, 300), "the pane keeps its height when the window is resized");
    c.send(json!({"pane": 5000}));
    assert!(heights(&mut c).0 > 0, "the upper view keeps some room under an open pane");
    assert!(c.quit().success());
}

/// Client.md 2: the page view has Screen Time off. With it on, WebKit asks the system's
/// extension service for its Screen Time controller, synchronously on the main thread, when
/// a page appears; once the system stops launching that extension, the call can wait behind it for
/// good, and the window stops answering.
#[test]
fn the_page_view_has_no_screen_time_controller() {
    let _one = one_at_a_time();
    let service = Service::start();
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    for view in ["page", "terminal"] {
        c.send(json!({"screen_time": view}));
        let v = c.wait(|v| v["screen_time"] == view, Duration::from_secs(10));
        assert_eq!(v["installed"], false, "{view}: {v}");
    }
    assert!(c.quit().success());
}

/// Client.md 2: a second start of the client brings the running window forward and does nothing
/// else: it ends, and its arguments are not read.
#[test]
fn a_second_start_raises_the_window_and_its_arguments_do_nothing() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = home.client(&[]);
    c.until_shows("settings");
    c.during(Duration::from_secs(1));
    let mut second = home.command().args(["--url", "http://evil.example/", "http://evil.example/", "workriver://open"]).stdin(Stdio::null()).stdout(Stdio::null()).spawn().unwrap();
    assert!(until(Duration::from_secs(15), || second.try_wait().unwrap().is_some()), "the second start ended");
    assert!(second.wait().unwrap().success());
    c.wait(|v| v["raised"] == true, Duration::from_secs(10));
    let after = c.during(Duration::from_secs(2));
    assert_eq!(after, Vec::<Value>::new());
    assert!(!home.settings().exists(), "no address was kept");
    assert!(c.quit().success());
}

/// The single-instance plugin's socket has a fixed path in `/tmp`, where another account could
/// make it first (src/instance.rs): it is in a directory of this account's alone. Where that
/// directory is another's, or open to others, the client starts without the plugin, and nothing is
/// sent anywhere.
#[test]
fn a_running_client_is_met_only_in_a_directory_of_this_accounts() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = home.client(&[]);
    c.until_shows("settings");
    let dir = std::fs::symlink_metadata(home.socket_dir()).unwrap();
    // SAFETY: always succeeds.
    assert_eq!((dir.is_dir(), dir.mode() & 0o7777, dir.uid()), (true, 0o700, unsafe { libc::getuid() }));
    let inside: Vec<_> = std::fs::read_dir(home.socket_dir()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(inside, ["client_si.sock"]);
    assert!(!std::path::Path::new("/tmp/dev_workriver_desktop_si.sock").exists(), "nothing at the plugin's own path");
    assert!(c.quit().success());

    let home = Home::new();
    std::fs::create_dir(home.socket_dir()).unwrap();
    std::fs::set_permissions(home.socket_dir(), std::fs::Permissions::from_mode(0o777)).unwrap();
    // What another account would leave there to be met: it hears nothing.
    let trap = std::os::unix::net::UnixListener::bind(home.socket_dir().join("client_si.sock")).unwrap();
    trap.set_nonblocking(true).unwrap();
    let mut c = home.client(&[]);
    c.until_shows("settings");
    assert!(trap.accept().is_err_and(|e| e.kind() == std::io::ErrorKind::WouldBlock), "the client did not connect to it");
    assert!(c.quit().success());
}

// ---- the settings and the page service's address

/// Client.md 2: with no address set the window shows the settings. What is no `http` or `https`
/// address is refused and not kept; an address is kept and loaded once it answers, and the next
/// start goes to the page with no settings on the way.
#[test]
fn with_no_address_the_window_shows_the_settings_and_the_one_set_is_kept_and_loaded() {
    let _one = one_at_a_time();
    let service = Service::start();
    let home = Home::new();
    let mut c = home.client(&[]);
    c.until_shows("settings");
    assert_eq!(settings(&mut c), (String::new(), String::new(), false), "nothing is wrong, and there is nothing to go back to");
    assert!(c.during(Duration::from_secs(1)).iter().all(|v| v.get("asked").is_none()), "nothing is asked");
    c.shot("settings.png");
    for wrong in ["", "127.0.0.1:1", "file:///etc/hosts", "tauri://localhost/terminal.html"] {
        c.eval("settings", "document.getElementById('said').textContent = '', 1");
        set(&mut c, wrong);
        assert!(until(SHORT, || settings(&mut c).1.contains("http://")), "{wrong} is refused, and why is said");
        assert!(!home.settings().exists(), "{wrong} is not kept");
    }
    set(&mut c, &format!("  {} ", service.url()));
    c.until_shows("page");
    assert_eq!(c.eval("page", "document.getElementById('here').textContent"), "the page");
    assert_eq!(bar(&mut c), "");
    let kept: Value = serde_json::from_slice(&std::fs::read(home.settings()).unwrap()).unwrap();
    assert_eq!(kept, json!({"url": service.url()}));
    let f = frames(&mut c);
    assert_eq!(f["views"], json!(["page", "terminal"]), "the settings are gone");
    assert!(c.quit().success());

    let c = on_page(&home);
    let shown: Vec<&Value> = c.seen.iter().filter_map(|v| v.get("shown")).collect();
    assert_eq!(shown, ["nothing", "page"], "no settings on the way");
    c.shot("page.png");
    assert!(c.quit().success());
}

/// Client.md 2: the page service does not answer when the client starts: the settings, with the
/// sentence; the client goes on asking by itself, and loads the page when the address answers.
#[test]
fn an_address_that_does_not_answer_shows_the_settings_and_is_loaded_when_it_does() {
    let _one = one_at_a_time();
    let mut service = Service::start();
    service.stop();
    let home = Home::with(&service.url());
    let mut c = home.client(&[]);
    let v = c.until_shows("settings");
    assert_eq!((&v["in_settings"], &v["in_bar"]), (&json!({"kind": "unreachable", "since": null}), &Value::Null));
    assert!(until(SHORT, || !settings(&mut c).1.is_empty()), "the sentence");
    let (url, _, back) = settings(&mut c);
    assert_eq!((url, back), (service.url(), false));
    c.shot("settings-unreachable.png");
    service.again();
    c.wait(|v| v["shown"] == "page", ASK_EVERY + Duration::from_secs(5));
    assert_eq!(service.counts().0, 1, "loaded once");
    assert_eq!(bar(&mut c), "");
    assert!(c.quit().success());
}

/// Client.md 2: the page service stops answering while its page is there: said in the client's own
/// bar alone, with the time it last answered; the page is neither replaced nor loaded again, then
/// or when it answers again. A load the page itself tries meanwhile leaves the page there.
#[test]
fn an_address_lost_under_its_page_is_said_in_the_bar_alone() {
    let _one = one_at_a_time();
    let mut service = Service::with_page(APP);
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    assert!(until(SHORT, || drawn(&mut c)));
    mark(&mut c);
    // Asked every 5 s, from the start of one ask to the next.
    let asks = service.counts().1;
    c.during(ASK_EVERY * 2 + Duration::from_secs(1));
    let asked = service.counts().1 - asks;
    assert!((2..=3).contains(&asked), "{asked} asks in 11 s");
    let last = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis() as i64;
    service.stop();
    let v = c.wait(|v| v["in_bar"]["kind"] == "unreachable", LONG);
    assert_eq!((&v["shown"], &v["in_settings"]), (&json!("page"), &Value::Null));
    let since = v["in_bar"]["since"].as_i64().unwrap();
    assert!((last - 7_000..=last + 1_000).contains(&since), "since its last answer: {since}, stopped at {last}");
    let clock = text(&c.eval("terminal", &format!("(() => {{ const d = new Date({since}); return String(d.getHours()).padStart(2, '0') + ':' + String(d.getMinutes()).padStart(2, '0') }})()")));
    assert!(until(SHORT, || bar(&mut c).contains(&clock)), "{:?} says {clock}", bar(&mut c));
    c.shot("page-unreachable.png");
    late(&mut c, "location.reload()");
    let quiet = c.during(ASK_EVERY + Duration::from_secs(2));
    assert!(quiet.iter().all(|v| v.get("shown").is_none() && v.get("loading").is_none()), "{quiet:?}");
    assert!(marked(&mut c), "the page is as it was");
    service.again();
    let v = c.wait(|v| v.get("shown").is_some(), ASK_EVERY + Duration::from_secs(5));
    assert_eq!((&v["shown"], &v["in_bar"]), (&json!("page"), &Value::Null));
    assert!(until(SHORT, || bar(&mut c).is_empty()));
    c.during(ASK_EVERY + Duration::from_secs(1));
    assert!(marked(&mut c) && service.counts().0 == 1, "not loaded again");
    // Not even one that shows nothing any more: its code came and ran.
    c.eval("page", "document.getElementById('root').replaceChildren(), 1");
    c.during(ASK_EVERY * 2);
    assert!(marked(&mut c) && service.counts().0 == 1, "a page that ran is left alone");
    assert!(c.quit().success());
}

/// Client.md 2: the page's document came and its code did not, so that nothing of the page runs that
/// could recover: it is loaded again when the address answers. Here the cut is shorter than the
/// time between two asks, so nothing was ever said; the keys stay in the open terminal.
#[test]
fn a_page_whose_code_never_came_is_loaded_again() {
    let _one = one_at_a_time();
    let service = Service::with_page(APP);
    service.answers(Answers::NoCode);
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    mark(&mut c);
    c.send(json!({"pane": 300}));
    service.answers(Answers::All);
    let from = c.seen.len();
    loaded_again(&mut c);
    assert!(until(SHORT, || drawn(&mut c)), "still empty: {}", c.eval("page", "document.documentElement.outerHTML"));
    assert!(!marked(&mut c));
    assert!(c.seen.iter().filter_map(|v| v.get("in_bar")).all(Value::is_null), "nothing was said");
    assert!(c.seen[from..].iter().all(|v| v["focus"] != "page"), "the keys are not taken from the terminal");
    // Once: from now on it is a page that runs.
    mark(&mut c);
    c.during(ASK_EVERY * 2);
    assert!(marked(&mut c));
    assert_eq!(service.counts().0, 2);
    assert!(c.quit().success());
}

/// The same with the service gone for longer: the bar says so, and the page comes with the service.
#[test]
fn a_page_cut_off_before_its_code_comes_when_the_service_is_back() {
    let _one = one_at_a_time();
    let mut service = Service::with_page(APP);
    service.answers(Answers::NoCode);
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    service.stop();
    c.wait(|v| v["in_bar"]["kind"] == "unreachable", LONG);
    service.answers(Answers::All);
    service.again();
    loaded_again(&mut c);
    assert!(until(SHORT, || drawn(&mut c)), "still empty: {}", c.eval("page", "document.documentElement.outerHTML"));
    assert_eq!(bar(&mut c), "");
    assert!(c.quit().success());
}

/// The page's own way to its sign-in was cut: its code ran and drew nothing, and it does not try
/// again.
#[test]
fn a_page_whose_way_to_the_sign_in_was_cut_is_loaded_again() {
    let _one = one_at_a_time();
    let service = Service::with_page(SIGNED_OUT);
    service.answers(Answers::NoSignIn);
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    assert!(until(SHORT, || service.sign_ins() > 0));
    // WebKit itself asks a few times more.
    c.during(Duration::from_secs(1));
    service.answers(Answers::All);
    loaded_again(&mut c);
    assert!(until(SHORT, || drawn(&mut c)), "still empty: {}", c.eval("page", "document.documentElement.outerHTML"));
    assert_eq!(c.eval("page", "location.pathname"), "/sign-in");
    mark(&mut c);
    c.during(ASK_EVERY * 2);
    assert!(marked(&mut c) && service.counts().0 == 2, "once");
    assert!(c.quit().success());
}

/// The page's document itself was cut half way: it never becomes whole.
#[test]
fn a_page_cut_half_way_is_loaded_again() {
    let _one = one_at_a_time();
    let service = Service::with_page(APP);
    service.answers(Answers::HalfPage);
    let home = Home::with(&service.url());
    let mut c = home.client(&[]);
    c.until_shows("page");
    c.during(Duration::from_secs(1));
    assert_eq!(c.eval("page", "document.readyState"), "loading");
    service.answers(Answers::All);
    loaded_again(&mut c);
    assert!(until(SHORT, || drawn(&mut c)), "still cut: {}", c.eval("page", "document.documentElement.outerHTML"));
    assert_eq!(service.counts().0, 2);
    assert!(c.quit().success());
}

/// A sign-in page that is only slow looks the same from the document before it, and is waited for.
#[test]
fn a_slow_sign_in_is_waited_for() {
    let _one = one_at_a_time();
    let service = Service::with_page(SIGNED_OUT);
    service.answers(Answers::LateSignIn);
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    c.wait(|v| v["page_load"] == "Started" && v["url"].as_str().is_some_and(|u| u.ends_with("/sign-in")), ASK_EVERY * 4);
    assert!(until(SHORT, || drawn(&mut c)));
    c.during(ASK_EVERY);
    assert_eq!((service.counts().0, service.sign_ins()), (1, 1), "never cut off");
    assert!(service.counts().1 >= 3, "asked all the while");
    assert!(c.quit().success());
}

/// A page whose code is still on its way is left its time, however often the address answers.
#[test]
fn a_page_still_loading_is_left_alone() {
    let _one = one_at_a_time();
    let service = Service::with_page(APP);
    service.answers(Answers::LateCode);
    let home = Home::with(&service.url());
    let mut c = home.client(&[]);
    c.until_shows("page");
    mark(&mut c);
    assert!(until(ASK_EVERY * 3, || drawn(&mut c)));
    c.during(ASK_EVERY);
    assert!(marked(&mut c) && service.counts().0 == 1);
    assert!(c.quit().success());
}

/// The client's question to the page is no act of the user's: a script that the page runs while it is
/// asked is a script by itself, and the file it starts is dropped.
#[test]
fn the_clients_question_to_the_page_lends_it_no_gesture() {
    let _one = one_at_a_time();
    let service = Service::with_page("<!doctype html><div id=root><p>the page</p></div><script>const real = document.getElementById.bind(document); document.getElementById = id => { if (!window.asked) { window.asked = 1; const a = document.createElement('a'); a.href = URL.createObjectURL(new Blob(['x'])); a.download = 'x.txt'; document.body.append(a); a.click() } return real(id) }</script>");
    let home = Home::with(&service.url());
    std::fs::create_dir(home.path().join("Downloads")).unwrap();
    let mut c = home.client(&[]);
    let v = c.wait(|v| v.get("download_dropped").is_some() || v.get("saved").is_some(), ASK_EVERY * 3);
    assert!(v.get("download_dropped").is_some(), "{v}");
    assert!(c.quit().success());
}

/// Client.md 2, "a load that failed": the address answers the client and its page does not come:
/// the settings say so, and it is tried again until it does.
#[test]
fn a_load_that_brings_no_page_is_said_and_tried_again() {
    let _one = one_at_a_time();
    let service = Service::start();
    service.answers(Answers::AskAlone);
    let home = Home::new();
    let mut c = home.client(&[]);
    c.until_shows("settings");
    // An address refused, then a right one: from then on it is being opened, no longer refused.
    let wrong = |c: &mut Client| c.eval("settings", "document.getElementById('said').classList.contains('wrong')") == true;
    set(&mut c, "no address");
    assert!(until(SHORT, || wrong(&mut c)));
    set(&mut c, &service.url());
    assert!(until(Duration::from_secs(3), || !wrong(&mut c) && !settings(&mut c).1.is_empty()), "it is being opened: {:?}", settings(&mut c));
    c.wait(|v| v["in_settings"] == json!({"kind": "not_loaded"}), Duration::from_secs(20));
    assert!(until(SHORT, || wrong(&mut c)));
    service.answers(Answers::All);
    c.wait(|v| v["shown"] == "page", Duration::from_secs(20));
    assert!(c.quit().success());
}

/// Client.md 2: while the page is open the settings are reached by the menu's item; they are left
/// for the page as it was, and another address set in them replaces it.
#[test]
fn the_menu_opens_the_settings_over_the_page_and_they_are_left_for_it() {
    let _one = one_at_a_time();
    let (mut service, other) = (Service::start(), Service::with_page("<!doctype html><title>other</title><p id=here>the other page</p>"));
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    mark(&mut c);
    let open = |c: &mut Client| {
        c.send(json!({"menu": "settings"}));
        c.until_shows("settings");
        assert!(until(SHORT, || !settings(c).0.is_empty()));
    };
    open(&mut c);
    assert_eq!(settings(&mut c), (service.url(), String::new(), true));
    let f = frames(&mut c);
    assert_eq!((hidden(&f, "page"), hidden(&f, "settings")), (true, false), "{f}");
    c.eval("settings", "document.getElementById('back').click(), 1");
    c.wait(|v| v["shown"] == "page", SHORT);
    let f = frames(&mut c);
    assert_eq!((hidden(&f, "page"), &f["views"]), (false, &json!(["page", "terminal"])));
    assert!(marked(&mut c) && service.counts().0 == 1, "the page is as it was");
    // The item leaves them too.
    open(&mut c);
    c.send(json!({"menu": "settings"}));
    c.wait(|v| v["shown"] == "page", SHORT);
    // A service lost behind them is said in the bar, where it is said when the page is there.
    open(&mut c);
    service.stop();
    let v = c.wait(|v| v["in_bar"]["kind"] == "unreachable", LONG);
    assert_eq!((&v["shown"], &v["in_settings"]), (&json!("settings"), &Value::Null));
    // Another address: its page, and nothing more of the one before.
    set(&mut c, &other.url());
    c.wait(|v| v["shown"] == "page", LONG);
    assert_eq!(c.eval("page", "document.getElementById('here').textContent"), "the other page");
    assert_eq!(bar(&mut c), "");
    let after = c.during(ASK_EVERY * 2);
    assert!(after.iter().filter_map(|v| v["asked"].as_str()).all(|u| u == other.url()), "{after:?}");
    let kept: Value = serde_json::from_slice(&std::fs::read(home.settings()).unwrap()).unwrap();
    assert_eq!(kept, json!({"url": other.url()}));
    assert!(c.quit().success());
}

/// The settings chosen while the terminal has the whole window: the terminal gives the page's place
/// back, with its shell as it was, so that the form is seen.
#[test]
fn the_settings_are_seen_when_chosen_over_a_maximized_terminal() {
    let _one = one_at_a_time();
    let service = Service::start();
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    let shell = terminal(&mut c);
    let from = c.seen.len();
    // Chosen twice: the second time over settings that stand behind the terminal already.
    for _ in 0..2 {
        press(&mut c, "max");
        assert_eq!(frames(&mut c)["frames"]["page"][4], 0.0, "nothing is seen above the terminal");
        c.send(json!({"menu": "settings"}));
        c.wait(|v| v.get("menu").is_some(), SHORT);
        c.until_shows("settings");
        let f = frames(&mut c);
        assert!(f["frames"]["settings"][4].as_f64().unwrap() >= 120.0, "the form is seen: {f}");
        assert_eq!(c.eval("terminal", "document.body.dataset.pane"), "open");
    }
    assert!(c.seen[from..].iter().all(|v| v.get("shell_ended").is_none() && v.get("shell").is_none()));
    // SAFETY: signal 0 only asks whether the process is there.
    assert_eq!(unsafe { libc::kill(shell as i32, 0) }, 0, "the shell stays");
    assert!(c.quit().success());
}

/// The client gives the keys to the page or the settings while the terminal is folded, and never
/// takes them from an open one: who types a password there must not type its end into a page.
/// Nor does a document take them that focuses a field as it loads, as the settings and this page do.
#[test]
fn the_keys_stay_in_an_open_terminal() {
    let _one = one_at_a_time();
    let mut service = Service::with_page("<!doctype html><title>stand-in</title><input autofocus>");
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    let given = |seen: &[Value]| seen.iter().filter_map(|v| v["focus"].as_str()).filter(|l| *l != "terminal").map(str::to_string).collect::<Vec<_>>();
    assert_eq!(given(&c.seen), ["page"], "with the terminal folded the page has them");
    assert_eq!(keys(&mut c), "page");
    let settings_and_back = |c: &mut Client| {
        c.send(json!({"menu": "settings"}));
        c.wait(|v| v["shown"] == "settings", SHORT);
        c.send(json!({"menu": "settings"}));
        c.wait(|v| v["shown"] == "page", SHORT);
    };
    let from = c.seen.len();
    settings_and_back(&mut c);
    assert_eq!(given(&c.seen[from..]), ["settings", "page"]);
    // By its menu item, which gives it the keys as a user's click in it does.
    c.send(json!({"menu": "terminal"}));
    c.wait(|v| v.get("shell").is_some(), LONG);
    assert_eq!(keys(&mut c), "terminal");
    let from = c.seen.len();
    settings_and_back(&mut c);
    assert_eq!(keys(&mut c), "terminal", "after the settings");
    // A load of the client's own: the page's process ended.
    c.send(json!({"end_process": "page"}));
    c.wait(|v| v["process_ended"] == "page", LONG);
    c.wait(|v| v["shown"] == "page", LONG);
    c.during(Duration::from_millis(500));
    assert_eq!(keys(&mut c), "terminal", "after the page was loaded again");
    // The settings for want of a page, and the page once it is back.
    service.stop();
    c.send(json!({"end_process": "page"}));
    c.wait(|v| v["shown"] == "settings", LONG);
    service.again();
    c.wait(|v| v["shown"] == "page", LONG);
    c.during(Duration::from_millis(500));
    assert_eq!(given(&c.seen[from..]), [""; 0], "taken from the terminal");
    assert_eq!(keys(&mut c), "terminal");
    // Nor from another application: a page loaded while the user is in one stays behind it.
    assert!(c.seen.iter().all(|v| v.get("activated").is_none()), "the client made itself the active application");
    assert!(c.quit().success());
}

/// A script of the page moves the focus within the page, never the keys to it. AppKit gives them to
/// the page still, as it does for a user's click, and what is typed then reaches the field. (A
/// test's own click goes to the view without the window, which is what gives the keys.)
#[test]
fn a_script_of_the_page_never_takes_the_keys_from_the_terminal() {
    let _one = one_at_a_time();
    let service = Service::with_page("<!doctype html><title>stand-in</title><input id=i style='position:fixed;inset:0'>");
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    c.send(json!({"menu": "terminal"}));
    c.wait(|v| v.get("shell").is_some(), LONG);
    late(&mut c, "(() => { const i = document.getElementById('i'); i.blur(); window.focus(); i.focus() })()");
    assert!(until(SHORT, || c.eval("page", "document.activeElement.id") == "i"));
    c.during(Duration::from_millis(500));
    assert_eq!(keys(&mut c), "terminal");
    c.send(json!({"ime": "page", "marked": [], "text": "typed"}));
    assert_eq!(c.wait(|v| v["ime"] == "page", SHORT)["ok"], true);
    assert_eq!(keys(&mut c), "page");
    assert!(until(SHORT, || c.eval("page", "document.getElementById('i').value") == "typed"));
    assert!(c.quit().success());
}

/// What the page takes for the user being there (`document.hasFocus`) is so only with the window in
/// front and the keys in the page: not beside another application's window, nor while the user types
/// in the terminal. The page hears of it as its window's focus event, when it is so already.
#[test]
fn the_page_has_the_focus_only_in_front_and_with_the_keys() {
    let _one = one_at_a_time();
    let service = Service::with_page("<!doctype html><title>stand-in</title><input id=i style='position:fixed;inset:0'>");
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    c.eval("page", "window.__f = [], ['focus', 'blur'].forEach(e => window.addEventListener(e, () => __f.push([e, document.hasFocus()]))), 1");
    let has = |c: &mut Client, focus: bool| {
        assert!(until(SHORT, || c.eval("page", "document.hasFocus()") == focus), "the page's focus is not {focus}: {}", c.eval("page", "__f"));
        assert_eq!(c.eval("page", "document.visibilityState"), "visible");
    };
    let front = |c: &mut Client, on: bool| {
        c.send(json!({"front": on}));
        assert_eq!(c.wait(|v| v.get("front").is_some(), SHORT)["ok"], true);
    };
    has(&mut c, false);
    front(&mut c, true);
    has(&mut c, true);
    front(&mut c, false);
    has(&mut c, false);
    front(&mut c, true);
    has(&mut c, true);
    assert_eq!(c.eval("page", "__f"), json!([["focus", true], ["blur", false], ["focus", true]]));
    c.send(json!({"menu": "terminal"}));
    c.wait(|v| v.get("shell").is_some(), LONG);
    has(&mut c, false);
    c.send(json!({"ime": "page", "marked": [], "text": "typed"}));
    assert_eq!(c.wait(|v| v["ime"] == "page", SHORT)["ok"], true);
    has(&mut c, true);
    assert!(c.quit().success());
}

/// The terminal folded away leaves the keys to the view above it, by its menu item and by its own
/// button: the page, which then has the focus, or the settings that cover it.
#[test]
fn folding_the_terminal_gives_the_keys_to_the_view_above() {
    let _one = one_at_a_time();
    let service = Service::start();
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    c.send(json!({"front": true}));
    let open = |c: &mut Client| {
        c.send(json!({"menu": "terminal"}));
        assert!(until(SHORT, || keys(c) == "terminal"));
        assert!(until(SHORT, || c.eval("page", "document.hasFocus()") == false));
        // Its document is told a moment later: until then its button would open it.
        assert!(until(SHORT, || c.eval("terminal", "document.getElementById('toggle').ariaExpanded") == "true"));
    };
    open(&mut c);
    c.send(json!({"menu": "terminal"}));
    assert!(until(SHORT, || keys(&mut c) == "page"), "by the menu");
    assert!(until(SHORT, || c.eval("page", "document.hasFocus()") == true));
    open(&mut c);
    press(&mut c, "toggle");
    assert!(until(SHORT, || keys(&mut c) == "page"), "by the button");
    open(&mut c);
    c.send(json!({"menu": "settings"}));
    c.wait(|v| v["shown"] == "settings", SHORT);
    assert_eq!(keys(&mut c), "terminal");
    c.send(json!({"menu": "terminal"}));
    assert!(until(SHORT, || keys(&mut c) == "settings"), "under the settings");
    assert!(c.quit().success());
}

/// The terminal folded by no act of the user's leaves the keys where they are: its process ended
/// and its document is loaded again, collapsed, while the user may be typing a password. So they
/// stay as the page is loaded again after that; the user's own opening of the settings takes them.
#[test]
fn a_terminal_that_folds_by_itself_gives_the_keys_to_nobody() {
    let _one = one_at_a_time();
    let service = Service::start();
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    c.send(json!({"front": true}));
    c.send(json!({"menu": "terminal"}));
    assert!(until(SHORT, || keys(&mut c) == "terminal"));
    c.wait(|v| v.get("shell").is_some(), LONG);
    let from = c.seen.len();
    c.send(json!({"end_process": "terminal"}));
    c.wait(|v| v["process_ended"] == "terminal", LONG);
    c.wait(|v| v["by"] == "reload", LONG);
    c.during(Duration::from_millis(500));
    assert!(!c.seen[from..].iter().any(|v| v.get("focus").is_some()), "{:?}", &c.seen[from..]);
    assert_eq!(keys(&mut c), "terminal");
    assert_eq!(c.eval("page", "document.hasFocus()"), false);
    c.send(json!({"end_process": "page"}));
    c.wait(|v| v["process_ended"] == "page", LONG);
    c.wait(|v| v["shown"] == "page", LONG);
    c.during(Duration::from_millis(500));
    assert!(!c.seen[from..].iter().any(|v| v.get("focus").is_some()), "{:?}", &c.seen[from..]);
    assert_eq!(keys(&mut c), "terminal");
    assert_eq!(c.eval("page", "document.hasFocus()"), false);
    c.send(json!({"menu": "settings"}));
    c.until_shows("settings");
    assert!(until(SHORT, || keys(&mut c) == "settings"), "the user's own act");
    c.send(json!({"menu": "settings"}));
    assert!(c.quit().success());
}

/// The process that runs the page ended (the system ended it for memory, or it crashed): the view
/// is empty, so the page is loaded again. The terminal's shell is not touched.
#[test]
fn a_page_whose_process_ended_is_loaded_again() {
    let _one = one_at_a_time();
    let service = Service::start();
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    mark(&mut c);
    c.send(json!({"end_process": "page"}));
    assert_eq!(c.wait(|v| v.get("end_process").is_some(), SHORT)["end_process"], true);
    c.wait(|v| v["process_ended"] == "page", LONG);
    c.wait(|v| v["shown"] == "page", LONG);
    assert!(!marked(&mut c));
    assert_eq!(c.eval("page", "document.getElementById('here').textContent"), "the page");
    assert_eq!(service.counts().0, 2);
    assert!(c.quit().success());
}

/// The address is loaded as it is (client.md 2), a plain `http` one too: the system's rule for
/// applications (App Transport Security), which refuses such an address of any computer but this
/// one before it is looked up (-1022), is off in the package (src-tauri/Info.plist).
#[test]
fn an_http_address_of_another_computer_is_not_refused_by_the_system() {
    let _one = one_at_a_time();
    let home = Home::new();
    let mut c = home.client(&[]);
    c.send(json!({"ask": "http://workriver.invalid:9/"}));
    let v = c.wait(|v| v.get("ask").is_some(), LONG);
    let e = v["error"].as_str().expect("there is no such computer");
    assert!(e.contains("NSURLErrorDomain") && !e.contains("-1022"), "{e}");
    assert!(c.quit().success());
}

/// Where `js` says something of `view`'s document is, once it stays there: what comes above it later
/// moves it.
fn at_rest(c: &mut Client, view: &str, js: &str) -> Value {
    let mut was = c.eval(view, js);
    assert!(until(LONG, || {
        c.during(Duration::from_millis(400));
        let now = c.eval(view, js);
        std::mem::replace(&mut was, now.clone()) == now
    }), "it moves still: {js}");
    was
}

/// Fills the real page's sign-in form with the test's account and sends it.
fn sign_in(c: &mut Client) {
    let (name, password) = ACCOUNT;
    c.eval("page", &format!("(() => {{ const put = (q, v) => {{ const e = document.querySelector(q); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(e, v); e.dispatchEvent(new Event('input', {{ bubbles: true }})); return e }}; put('input[autocomplete=username]', {}); put('input[autocomplete=current-password]', {}).form.requestSubmit(); return 1 }})()", json!(name), json!(password)));
    assert!(until(LONG, || c.eval("page", "localStorage.getItem('workriver.session') !== null && !location.pathname.includes('sign-in')") == true), "signed in: {}", c.eval("page", "location.href + ' ' + document.body.innerText"));
}

/// Client.md 3, on the real page service: the client shows its sign-in form and does nothing of its
/// own to sign in; the form signs the window in, and the page works.
#[test]
fn the_real_pages_own_form_signs_the_window_in() {
    let _one = one_at_a_time();
    let service = RealService::start();
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    assert!(until(LONG, || c.eval("page", "document.querySelectorAll('input[autocomplete=username], input[autocomplete=current-password]').length") == 2), "the form");
    assert_eq!(c.eval("page", "localStorage.getItem('workriver.session')"), Value::Null, "nobody signed in before");
    c.shot("sign-in.png");
    sign_in(&mut c);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(bar(&mut c), "");
    c.shot("page-signed-in.png");
    assert!(c.quit().success());
}

// ---- what is dragged

/// The page's rows that are ordered by dragging them, as its to-dos and its intents are: each with a
/// button under the pointer. What ends a drag is noted.
const ROWS: &str = "<!doctype html><title>rows</title><style>body, ol { margin: 0; padding: 0 } li { height: 60px } button { width: 40px; height: 40px }</style>
<ol><li id=a draggable=true><button>=</button> a</li><li id=b draggable=true><button>=</button> b</li><li id=c draggable=true><button>=</button> c</li></ol>
<script>
let dragged = null
for (const li of document.querySelectorAll('li')) {
  li.addEventListener('dragstart', e => { e.dataTransfer.effectAllowed = 'move'; e.dataTransfer.setData('text/plain', li.id); dragged = li })
  li.addEventListener('dragover', e => { if (dragged) e.preventDefault() })
  li.addEventListener('drop', e => { e.preventDefault(); window.__data = e.dataTransfer.getData('text/plain'); li.before(dragged) })
  li.addEventListener('dragend', e => { dragged = null; window.__ended = e.dataTransfer.dropEffect })
}
</script>";

/// The page's own drag and drop: what it lets be dragged is taken along by the user, by its button
/// too, and dropped where the page takes it.
#[test]
fn a_row_of_the_page_is_dragged_to_its_place() {
    let _one = one_at_a_time();
    let service = Service::with_page(ROWS);
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    let order = |c: &mut Client| c.eval("page", "window.__ended ? [...document.querySelectorAll('li')].map(l => l.id).join('') + ' ' + window.__data + ' ' + window.__ended : null");
    for (by, from, to, after) in [("its button", [20, 140], [100, 10], "cab c move"), ("its text", [100, 90], [100, 10], "acb a move")] {
        c.eval("page", "window.__ended = null, 1");
        c.send(json!({"drag": "page", "from": from, "to": to}));
        let d = c.wait(|v| v["dragged"] == "page", LONG);
        assert_eq!((&d["began"], &d["taken"]), (&json!(true), &json!(true)), "{by}: {d}");
        assert!(until(SHORT, || order(&mut c) == after), "{by}: {}", order(&mut c));
    }
    assert!(c.quit().success());
}

/// The same on the real page: its to-dos, by the handle the user takes, and the order is the service's
/// after it. What is let go where it takes nothing leaves it and what is being written there, on its
/// sign-in page too.
#[test]
fn the_real_pages_to_dos_are_ordered_by_their_handles() {
    let _one = one_at_a_time();
    let service = RealService::start();
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    assert!(until(LONG, || c.eval("page", "document.querySelectorAll('form input').length") == 2), "the sign-in form");
    dropped_beside(&mut c, &home, "page", &service.url(), Some("input"), &PATHS);
    sign_in(&mut c);
    c.eval(
        "page",
        "(async () => {
            const post = async (to, body) => (await fetch(to, { method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${localStorage.getItem('workriver.session')}` }, body: JSON.stringify(body) })).json()
            const made = await post('/api/projects', { title: 'harbor', manager: { harness: 'codex' }, lead: { harness: 'codex' } })
            for (const title of ['one', 'two', 'three']) await post(`/api/projects/${made.project.id}/todos`, { title, text: '', size: null })
            location.assign(`/p/${made.project.id}`)
        })().catch(e => { window.__failed = String(e) }), 1",
    );
    let titles = "[...document.querySelectorAll('[data-open-todos] > li')].map(l => l.querySelector('b').textContent)";
    assert!(until(LONG, || c.eval("page", titles) == json!(["one", "two", "three"])), "{}", c.eval("page", "[window.__failed, location.href, document.body.innerText]"));
    let handles = at_rest(&mut c, "page", "[...document.querySelectorAll('[data-open-todos] > li')].map(l => { const r = l.querySelector('button').getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2] })");
    c.send(json!({"drag": "page", "from": handles[2], "to": handles[0]}));
    let d = c.wait(|v| v["dragged"] == "page", LONG);
    assert_eq!((&d["began"], &d["taken"]), (&json!(true), &json!(true)), "{d}");
    assert!(until(SHORT, || c.eval("page", titles) == json!(["three", "one", "two"])), "{}", c.eval("page", titles));
    c.shot("to-dos-dragged.png");
    c.eval("page", "location.reload(), 1");
    c.wait(|v| v["page_load"] == "Finished", LONG);
    assert!(until(LONG, || c.eval("page", titles) == json!(["three", "one", "two"])), "kept");
    dropped_beside(&mut c, &home, "page", &service.url(), Some("textarea"), &PATHS);
    assert!(c.quit().success());
}

/// A file from another application is the page's where the page takes files, as a gate's form does.
#[test]
fn a_file_is_dropped_in_the_pages_form() {
    let _one = one_at_a_time();
    let service = Service::with_page(
        "<!doctype html><title>form</title><form style='position:fixed;inset:0'></form><script>
const f = document.querySelector('form')
f.addEventListener('dragover', e => e.preventDefault())
f.addEventListener('drop', async e => { e.preventDefault(); const [x] = e.dataTransfer.files; window.__got = [x.name, await x.text()] })
</script>",
    );
    let home = Home::with(&service.url());
    let file = home.path().join("notes.txt");
    std::fs::write(&file, "what is in it").unwrap();
    let mut c = on_page(&home);
    c.send(json!({"drop": "page", "by": vec![[200, 200]; 4], "file": file}));
    let d = c.wait(|v| v["dropped"] == "page", LONG);
    assert_eq!(d["taken"], true, "{d}");
    assert!(until(SHORT, || c.eval("page", "window.__got ?? null") == json!(["notes.txt", "what is in it"])));
    assert!(c.quit().success());
}

/// What is let go over the client's own documents changes nothing: not over the settings, for want of
/// the page, nor over the terminal's bar; and nothing opens in the browser.
#[test]
fn what_is_dropped_on_the_clients_own_documents_changes_nothing() {
    let _one = one_at_a_time();
    let mut service = Service::start();
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    service.stop();
    c.send(json!({"end_process": "page"}));
    c.until_shows("settings");
    for view in ["settings", "terminal"] {
        dropped_beside(&mut c, &home, view, &service.url(), None, &["settled", "at once"]);
    }
    assert!(c.quit().success());
}

/// The ways to the place where a thing is let go: over it for a while, or no longer than one event of
/// the pointer, when AppKit has only what the view answered before; straight there, or from a field
/// that takes a text or a link.
const PATHS: [&str; 4] = ["settled", "at once", "from a field, settled", "from a field, at once"];

/// A file, a link to another origin, one to the page's own and its address as a text are let go in
/// `view` by each of `paths`, where nothing takes them: the document there stays with what was being
/// written in `field` (the first of these in it), and nothing is loaded or opened.
fn dropped_beside(c: &mut Client, home: &Home, view: &str, url: &str, field: Option<&str>, paths: &[&str]) {
    let file = home.path().join("other.html");
    std::fs::write(&file, "<title>another document</title>").unwrap();
    let from = c.seen.len();
    let written = field.map(|f| format!("document.querySelector({f:?})"));
    let there = match view {
        "terminal" => json!([400, 14]),
        // A place with nothing of the document's own in it but its ground.
        _ => at_rest(c, view, "(() => { for (let y = innerHeight - 6; y > 0; y -= 6) for (let x = 6; x < innerWidth; x += 6) { const e = document.elementFromPoint(x, y); if (e && !e.closest('form, li, button, a, input, textarea')) return [x, y] } })()"),
    };
    let on_field = written.as_ref().map(|f| at_rest(c, view, &format!("(() => {{ const r = {f}.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2] }})()")));
    for path in paths {
        let mut by = vec![on_field.clone().unwrap_or(json!(null)); if path.starts_with("from") { 3 } else { 0 }];
        by.extend(vec![there.clone(); if path.ends_with("settled") { 4 } else { 1 }]);
        for what in [json!({"file": file}), json!({"link": "https://example.org/x"}), json!({"link": format!("{url}other")}), json!({"text": format!("{url}other")})] {
            // Written as by the user: the page's own drawing keeps what it heard of.
            let write = written.as_ref().map_or(String::new(), |f| format!("const f = {f}; Object.getOwnPropertyDescriptor(Object.getPrototypeOf(f), 'value').set.call(f, 'half written'); f.dispatchEvent(new Event('input', {{ bubbles: true }}));"));
            c.eval(view, &format!("(() => {{ window.__wr_mark = 'the same document'; {write} return 1 }})()"));
            let mut asked = what.clone();
            asked["drop"] = json!(view);
            asked["by"] = json!(by);
            c.send(asked);
            let d = c.wait(|v| v["dropped"] == view, LONG);
            c.during(Duration::from_millis(300));
            let left = c.eval(view, &format!("[window.__wr_mark ?? null, {}]", written.as_ref().map_or("null".into(), |f| format!("{f}?.value ?? null"))));
            assert_eq!(left, json!(["the same document", field.map(|_| "half written")]), "{view}, {path}: {what}: {d}");
        }
    }
    no_browser(&c.seen[from..]);
    assert!(c.seen[from..].iter().all(|v| v.get("page_load").is_none()), "{view}: {:?}", &c.seen[from..]);
}

// ---- what the page may cause

/// Client.md 2: a link in the page to another origin opens in the system's browser, only an
/// `http` or `https` one; the page view stays on its address's origin and opens no window.
#[test]
fn a_link_to_another_origin_opens_in_the_browser_and_only_http() {
    let _one = one_at_a_time();
    let service = Service::start();
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    mark(&mut c);
    let (mut opened, mut refused) = (Vec::new(), Vec::new());
    for (href, target) in [("https://example.org/x", ""), ("http://example.com/y", "_blank"), ("mailto:someone@example.org", ""), ("file:///etc/hosts", ""), ("ftp://example.org/", "_blank"), ("javascript:void(0)", "")] {
        link(&mut c, href, target);
        click(&mut c);
        if let Some(v) = c.try_wait(|v| v.get("browser").is_some() || v.get("browser_refused").is_some(), Duration::from_secs(2)) {
            match v["browser"].as_str() {
                Some(b) => opened.push(b.to_string()),
                None => refused.push(href),
            }
        }
    }
    opened.sort();
    assert_eq!(opened, ["http://example.com/y", "https://example.org/x"], "http and https alone, the new window's link too; refused: {refused:?}");
    assert!(marked(&mut c), "the page stays");
    assert!(c.quit().success());
}

/// Client.md 2: the system's browser opens only for a user's click on a link of the top document:
/// a script's click on a link, a script's navigation or new window, and a user's click on a link
/// inside a frame open nothing, and the page stays where it is.
#[test]
fn only_a_users_click_on_a_link_of_the_top_document_opens_the_browser() {
    let _one = one_at_a_time();
    let service = Service::start();
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    mark(&mut c);
    // The positive control: the user's click.
    link(&mut c, "https://example.org/user", "");
    click(&mut c);
    c.wait(|v| v["browser"] == "https://example.org/user", Duration::from_secs(10));
    let from = c.seen.len();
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
    // The same computer under another name, or another port, is another origin.
    late(&mut c, &format!("location.assign('http://localhost:{}/')", service.port));
    denied(&mut c, &format!("http://localhost:{}/", service.port));
    // A link in a frame, which the user clicks, that leaves for the top document.
    c.eval("page", "(() => { document.querySelectorAll('.wr').forEach(a => a.remove()); const f = document.createElement('iframe'); f.className = 'wr'; f.id = 'fr'; f.style = 'position:fixed;inset:0;width:100vw;height:100vh;border:0;z-index:9'; document.body.append(f); const d = f.contentDocument; d.body.innerHTML = '<a href=\"https://example.org/in-frame\" target=\"_top\" style=\"position:fixed;inset:0;display:block\">x</a>'; return 1 })()");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(c.eval("page", "document.getElementById('fr').contentDocument.querySelectorAll('a').length"), 1, "the frame holds the link");
    click(&mut c);
    denied(&mut c, "https://example.org/in-frame");
    c.during(Duration::from_secs(1));
    no_browser(&c.seen[from..]);
    assert!(marked(&mut c), "the page stays");
    assert_eq!(frames(&mut c)["windows"], 1);
    assert!(c.quit().success());
}

/// Client.md 2: a file the page offers is saved in the account's Downloads folder (here the test's
/// home's) when a user's act in the top document began it: a link clicked, or a button whose script
/// fetches the bytes and clicks a link it made, as the page's attachments do. Its name's last part
/// alone is used, numbered when it is taken, and the bar says it. One a script starts by itself, or
/// a user's click in a frame, is dropped.
#[test]
fn a_file_the_user_asks_for_is_saved_in_downloads_and_a_scripts_own_is_dropped() {
    let _one = one_at_a_time();
    let service = Service::start();
    let home = Home::with(&service.url());
    let downloads = home.path().join("Downloads");
    std::fs::create_dir(&downloads).unwrap();
    std::fs::write(downloads.join("a.txt"), "the user's own").unwrap();
    let mut c = on_page(&home);
    let offer = "window.__wr_offer = async (d, name) => { const u = URL.createObjectURL(new Blob([await (await fetch('/')).arrayBuffer()], { type: 'application/octet-stream' })); const l = d.createElement('a'); l.href = u; l.download = name; d.body.append(l); l.click(); setTimeout(() => { URL.revokeObjectURL(u); l.remove() }, 0) }, 1";
    c.eval("page", offer);
    let cover = |c: &mut Client, js: &str| {
        c.eval("page", &format!("(() => {{ document.querySelectorAll('.wr').forEach(a => a.remove()); const e = document.createElement('div'); e.className = 'wr'; e.style = 'position:fixed;inset:0;z-index:9'; {js}; document.body.append(e); return 1 }})()"));
        std::thread::sleep(Duration::from_millis(300));
    };
    // The page's way.
    cover(&mut c, "e.onclick = () => __wr_offer(document, 'a.txt')");
    click(&mut c);
    let v = c.wait(|v| v.get("saved").is_some(), Duration::from_secs(10));
    assert_eq!(v, json!({"saved": "a (1).txt", "ok": true}));
    assert_eq!(std::fs::read_to_string(downloads.join("a.txt")).unwrap(), "the user's own");
    assert!(std::fs::read_to_string(downloads.join("a (1).txt")).unwrap().contains("the page"));
    // Marked as what a browser saves is, so that the system asks before it opens a program.
    let mark = std::process::Command::new("/usr/bin/xattr").args(["-p", "com.apple.quarantine"]).arg(downloads.join("a (1).txt")).output().unwrap();
    assert!(mark.status.success(), "the file has no quarantine: {}", String::from_utf8_lossy(&mark.stderr));
    assert!(until(SHORT, || text(&c.eval("terminal", "document.getElementById('saved').textContent")).contains("a (1).txt")));
    c.shot("saved.png");
    // A link of the page's, clicked; a name that would hide the file.
    cover(&mut c, "const l = document.createElement('a'); l.href = URL.createObjectURL(new Blob(['linked'])); l.download = '.zshrc'; l.style = 'position:absolute;inset:0'; e.append(l)");
    click(&mut c);
    assert_eq!(c.wait(|v| v.get("saved").is_some(), Duration::from_secs(10))["saved"], "zshrc");
    // A name that would show its end as another: "invoiceexe.pdf", for a program.
    cover(&mut c, "const l = document.createElement('a'); l.href = URL.createObjectURL(new Blob(['x'])); l.download = 'invoice\\u202efdp\\u200b.command'; l.style = 'position:absolute;inset:0'; e.append(l)");
    click(&mut c);
    assert_eq!(c.wait(|v| v.get("saved").is_some(), Duration::from_secs(10))["saved"], "invoicefdp.command");
    // One with half a character: it is replaced, and the rest is kept.
    cover(&mut c, "const l = document.createElement('a'); l.href = URL.createObjectURL(new Blob(['x'])); l.download = 'half\\ud800way.txt'; l.style = 'position:absolute;inset:0'; e.append(l)");
    click(&mut c);
    assert_eq!(c.wait(|v| v.get("saved").is_some(), Duration::from_secs(10))["saved"], "half\u{fffd}way.txt");
    // A script by itself.
    cover(&mut c, "");
    late(&mut c, "__wr_offer(document, 'script.txt')");
    c.wait(|v| v.get("download_dropped").is_some(), Duration::from_secs(10));
    // The user's click in a frame.
    c.eval("page", "(() => { const f = document.createElement('iframe'); f.className = 'wr'; f.style = 'position:fixed;inset:0;width:100vw;height:100vh;border:0;z-index:10'; document.body.append(f); const d = f.contentDocument, l = d.createElement('a'); l.href = f.contentWindow.URL.createObjectURL(new f.contentWindow.Blob(['framed'])); l.download = 'framed.txt'; l.style = 'position:fixed;inset:0;display:block'; d.body.append(l); return 1 })()");
    std::thread::sleep(Duration::from_millis(500));
    click(&mut c);
    c.wait(|v| v.get("download_dropped").is_some(), Duration::from_secs(10));
    c.during(Duration::from_secs(1));
    let mut there: Vec<String> = std::fs::read_dir(&downloads).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    there.sort();
    assert_eq!(there, ["a (1).txt", "a.txt", "half\u{fffd}way.txt", "invoicefdp.command", "zshrc"]);
    assert!(c.quit().success());
}

/// A page whose first script says whether it finds wry's message handler, and one of a frame of
/// another origin in it; each sends half a character by it when told, and says how that went.
const SENDS: &str = r#"<!doctype html><script>
const S = `const found = !!window.webkit?.messageHandlers?.ipc;
const half = () => [() => webkit.messageHandlers.ipc.postMessage('\\ud800'), () => ipc.postMessage('\\ud800')].map(f => { try { f(); return 'sent' } catch { return 'nothing there' } });`
window.__said = {}
onmessage = e => Object.assign(__said, e.data)
eval(S + "__said.page = found; window.__half = half")
const f = document.createElement('iframe')
f.sandbox = 'allow-scripts'
f.src = URL.createObjectURL(new Blob(['<script>' + S + "parent.postMessage({ frame: found }, '*'); onmessage = () => parent.postMessage({ frame_sent: half() }, '*')</" + 'script>'], { type: 'text/html' }))
document.documentElement.append(f)
</script><title>stand-in</title><p id=here>the page</p>"#;

/// Client.md 4, check 1: the page has no message handler of the client's, from its first script on,
/// nor has a frame in it; so half a character, at which wry's ends the client and the terminal's
/// shell with it, reaches nothing. It holds for each view made for the page.
#[test]
fn the_page_has_no_message_handler_to_end_the_client_by() {
    let _one = one_at_a_time();
    let (service, other) = (Service::with_page(SENDS), Service::with_page(SENDS));
    let home = Home::with(&service.url());
    let mut c = on_page(&home);
    let shell = terminal(&mut c);
    let none = |c: &mut Client, when: &str| {
        assert!(until(SHORT, || c.eval("page", "window.__said?.frame ?? null") != Value::Null), "the frame's script ran, {when}");
        // Not by `eval`, which waits for an answer that a client that ended does not give.
        c.send(json!({"eval": "page", "js": "__said.sent = __half(), document.querySelector('iframe').contentWindow.postMessage('send', '*'), 1"}));
        c.during(Duration::from_secs(1));
        assert!(c.child.try_wait().unwrap().is_none(), "the page ended the client, {when}");
        assert_eq!(unsafe { libc::kill(shell as i32, 0) }, 0, "the shell stays, {when}");
        let nothing = ["nothing there", "nothing there"];
        assert_eq!(c.eval("page", "__said"), json!({"page": false, "frame": false, "sent": nothing, "frame_sent": nothing}), "{when}");
    };
    none(&mut c, "as it was loaded first");
    c.send(json!({"end_process": "page"}));
    c.wait(|v| v["process_ended"] == "page", LONG);
    c.wait(|v| v["shown"] == "page", LONG);
    none(&mut c, "loaded again after its process ended");
    c.send(json!({"menu": "settings"}));
    c.until_shows("settings");
    set(&mut c, &other.url());
    c.wait(|v| v["shown"] == "page", LONG);
    none(&mut c, "at another address");
    assert!(c.quit().success());
}

// ---- the page's notifications

/// A page that asks for the permission at a click, as the page's switch does, and keeps the answer.
const ASKS: &str = "<!doctype html><title>stand-in</title><p id=here>the page</p><script>onclick = () => Notification.requestPermission().then(p => window.__answered = p); window.__n = {}; window.__clicked = []; const show = (name, title, o) => { const n = new Notification(title, o); n.onclick = () => __clicked.push(name); __n[name] = n; return 1 }</script>";

/// A client whose macOS allows its notifications (`allowed`) or was never asked, on the page.
fn notifying(home: &Home, macos: &str) -> Client {
    let mut c = home.client(&[("WR_TEST_NOTIFY", macos)]);
    c.until_shows("page");
    assert!(until(SHORT, || c.eval("page", "document.readyState") == "complete"));
    c
}

/// The next thing the client asks of macOS for a notification.
fn asked_of_macos(c: &mut Client) -> Value {
    c.wait(|v| v.get("notify").is_some(), SHORT)
}

/// What the client asks of macOS for `js` of the page, which may come before the script's value does.
fn asked_of_macos_by(c: &mut Client, js: &str) -> Value {
    let from = c.seen.len();
    c.eval("page", js);
    let told = c.seen[from..].iter().find(|v| v.get("notify").is_some()).cloned();
    told.unwrap_or_else(|| asked_of_macos(c))
}

/// Nothing more of a notification reached macOS, from line `from` on.
fn nothing_of_macos(c: &mut Client, from: usize) {
    c.during(Duration::from_secs(1));
    assert!(c.seen[from..].iter().all(|v| v.get("notify").is_none()), "{:?}", &c.seen[from..]);
}

/// Client.md 2: the page asks at the user's click, macOS is asked once and the page has its answer; a
/// notification is macOS's, plain text; one of the same tag replaces the one before, which can no
/// longer take it away; a click reaches the page's own handler; `close()` takes it away.
#[test]
fn a_notification_of_the_page_is_macos_own_and_its_click_reaches_the_page() {
    let _one = one_at_a_time();
    let service = Service::with_page(ASKS);
    let home = Home::with(&service.url());
    let mut c = notifying(&home, "not asked");
    // A script by itself asks nobody.
    let from = c.seen.len();
    late(&mut c, "Notification.requestPermission().then(p => window.__alone = p)");
    assert!(until(SHORT, || c.eval("page", "window.__alone") == "denied"));
    nothing_of_macos(&mut c, from);
    assert_eq!(c.eval("page", "Notification.permission"), "default");
    click(&mut c);
    assert_eq!(asked_of_macos(&mut c)["notify"], "ask");
    assert_eq!(c.eval("page", "[Notification.permission, window.__answered ?? null]"), json!(["default", null]), "until the user answers");
    c.send(json!({"notify_answer": true}));
    assert!(until(SHORT, || c.eval("page", "window.__answered") == "granted"));
    assert_eq!(c.eval("page", "Notification.permission"), "granted");

    let first = asked_of_macos_by(&mut c, "show('first', 'i3#8 <b>50% %@</b>', { body: 'needs \u{201c}you\u{201d}\\nnow', tag: 'workriver:a' })");
    assert_eq!((&first["notify"], &first["title"], &first["body"]), (&json!("show"), &json!("i3#8 <b>50% %@</b>"), &json!("needs \u{201c}you\u{201d}\nnow")));
    let second = asked_of_macos_by(&mut c, "show('second', 'again', { tag: 'workriver:a' })");
    assert_eq!((&second["notify"], &second["title"], &second["body"], &second["id"]), (&json!("show"), &json!("again"), &json!(""), &first["id"]));
    let other = asked_of_macos_by(&mut c, "show('other', 'no tag', {})");
    assert!(asked_of_macos_by(&mut c, "show('more', 'no tag', {})")["id"] != other["id"] && other["id"] != first["id"]);

    // The one that was replaced is gone: closing it leaves the one in its place.
    let from = c.seen.len();
    c.eval("page", "__n.first.close(), 1");
    nothing_of_macos(&mut c, from);
    c.send(json!({"notify_click": second["id"]}));
    c.wait(|v| v["raised"] == true, SHORT);
    assert!(until(SHORT, || c.eval("page", "window.__clicked") == json!(["second"])));
    assert_eq!(asked_of_macos_by(&mut c, "__n.second.close(), 1"), json!({"notify": "take_away", "id": second["id"]}));
    // One of an earlier run of the client, still in Notification Center: the window alone.
    c.send(json!({"notify_click": "tag:of another run"}));
    c.wait(|v| v["raised"] == true, SHORT);
    c.during(Duration::from_millis(500));
    assert_eq!(c.eval("page", "window.__clicked"), json!(["second"]));
    assert!(c.quit().success());
}

/// Refused by the user or the system: the page has that answer, and nothing it shows reaches macOS.
/// Asked again by the user's click, macOS is asked again (it answers by itself then).
#[test]
fn a_notification_macos_refuses_is_refused_to_the_page() {
    let _one = one_at_a_time();
    let service = Service::with_page(ASKS);
    let home = Home::with(&service.url());
    let mut c = notifying(&home, "not asked");
    for allowed in [false, true] {
        c.eval("page", "window.__answered = null");
        click(&mut c);
        assert_eq!(asked_of_macos(&mut c)["notify"], "ask");
        c.send(json!({"notify_answer": allowed}));
        let answer = if allowed { "granted" } else { "denied" };
        assert!(until(SHORT, || c.eval("page", "window.__answered") == answer));
        let from = c.seen.len();
        if allowed {
            assert_eq!(asked_of_macos_by(&mut c, "show('one', 'one', {})")["title"], "one");
        } else {
            c.eval("page", "show('one', 'one', {})");
            nothing_of_macos(&mut c, from);
        }
    }
    assert!(c.quit().success());
}

/// What the user changes in the system's settings holds when the client comes to the front again:
/// the permission taken away is gone from the page and nothing it shows reaches macOS; given again,
/// it is there with nobody asked. WebKit tells a page that never asked `default` of a refusal, and
/// one that did `denied`.
#[test]
fn a_permission_changed_in_the_system_is_the_pages_as_the_client_comes_to_the_front() {
    let _one = one_at_a_time();
    let service = Service::with_page(ASKS);
    let home = Home::with(&service.url());
    let mut c = notifying(&home, "allowed");
    let has = |c: &mut Client, p: &str| assert!(until(SHORT, || c.eval("page", "Notification.permission") == p), "not {p}: {}", c.eval("page", "Notification.permission"));
    let changed = |c: &mut Client, macos: &str| {
        c.send(json!({"front": false}));
        assert!(until(SHORT, || c.eval("page", "document.hasFocus()") == false));
        c.send(json!({"notify_macos": macos}));
        c.send(json!({"front": true}));
        assert!(until(SHORT, || c.eval("page", "document.hasFocus()") == true));
    };
    has(&mut c, "granted");
    changed(&mut c, "denied");
    has(&mut c, "default");
    let from = c.seen.len();
    c.eval("page", "show('one', 'one', {})");
    nothing_of_macos(&mut c, from);
    changed(&mut c, "allowed");
    has(&mut c, "granted");
    changed(&mut c, "denied");
    has(&mut c, "default");
    click(&mut c);
    assert_eq!(asked_of_macos(&mut c)["notify"], "ask");
    c.send(json!({"notify_answer": false}));
    has(&mut c, "denied");
    changed(&mut c, "allowed");
    has(&mut c, "granted");
    assert!(c.quit().success());
    // A client started while macOS refuses: the page may ask, and has macOS's answer.
    let mut c = notifying(&home, "denied");
    c.during(Duration::from_millis(500));
    assert_eq!(c.eval("page", "Notification.permission"), "default");
    click(&mut c);
    assert_eq!(asked_of_macos(&mut c)["notify"], "ask");
    c.send(json!({"notify_answer": false}));
    has(&mut c, "denied");
    assert!(c.quit().success());
}

/// The permission is macOS's: a client started again has it with nobody asked, in a page loaded again
/// too, for the address of the settings alone.
#[test]
fn the_permission_is_there_after_a_restart_for_the_pages_origin_alone() {
    let _one = one_at_a_time();
    let (service, other) = (Service::with_page(ASKS), Service::with_page(ASKS));
    let home = Home::with(&service.url());
    let mut c = notifying(&home, "allowed");
    let granted = |c: &mut Client| until(SHORT, || c.eval("page", "Notification.permission") == "granted");
    assert!(granted(&mut c));
    assert_eq!(asked_of_macos_by(&mut c, "show('one', 'one', { tag: 'a' })")["notify"], "show");
    // A document of the page's process that is not of its origin has none.
    c.eval("page", "(() => { onmessage = e => window.__frame = e.data; const f = document.createElement('iframe'); f.sandbox = 'allow-scripts'; f.src = URL.createObjectURL(new Blob([`<script>const n = Notification.permission; let e = 'made'; try { new Notification('of a frame') } catch { e = 'thrown' } parent.postMessage(n, '*')</` + `script>`], { type: 'text/html' })); document.body.append(f); return 1 })()");
    let from = c.seen.len();
    assert!(until(SHORT, || c.eval("page", "window.__frame ?? null") != Value::Null), "the frame's script ran");
    assert_ne!(c.eval("page", "window.__frame"), "granted");
    nothing_of_macos(&mut c, from);
    // The page's process ended: the next one knows it too.
    c.send(json!({"end_process": "page"}));
    c.wait(|v| v["process_ended"] == "page", LONG);
    c.wait(|v| v["shown"] == "page", LONG);
    assert!(granted(&mut c));
    // Another address set by the user: its page has it, in a process that knows no other.
    c.send(json!({"menu": "settings"}));
    c.until_shows("settings");
    set(&mut c, &other.url());
    c.wait(|v| v["shown"] == "page", LONG);
    assert!(granted(&mut c));
    assert!(c.seen.iter().all(|v| v["notify"] != "ask"), "nobody was asked");
    assert!(c.quit().success());
}

/// What the click opens in the page is seen: the settings opened over it are left, and a terminal
/// that has the whole window gives the page's place back, with its shell and the keys as they were.
#[test]
fn a_clicked_notification_shows_the_page() {
    let _one = one_at_a_time();
    let service = Service::with_page(ASKS);
    let home = Home::with(&service.url());
    let mut c = notifying(&home, "allowed");
    assert!(until(SHORT, || c.eval("page", "Notification.permission") == "granted"));
    let id = asked_of_macos_by(&mut c, "show('one', 'one', { tag: 'a' })")["id"].clone();
    c.send(json!({"menu": "settings"}));
    c.until_shows("settings");
    c.send(json!({"menu": "terminal"}));
    c.wait(|v| v.get("pid").is_some(), LONG);
    press(&mut c, "max");
    assert_eq!(frames(&mut c)["frames"]["page"][4], 0.0, "nothing is seen above the terminal");
    let from = c.seen.len();
    c.send(json!({"notify_click": id}));
    c.wait(|v| v["shown"] == "page", SHORT);
    assert!(until(SHORT, || c.eval("page", "window.__clicked") == json!(["one"])));
    let f = frames(&mut c);
    assert!(!hidden(&f, "page") && f["frames"]["page"][4].as_f64().unwrap() >= 120.0, "the page is seen: {f}");
    assert_eq!(keys(&mut c), "terminal");
    assert!(c.seen[from..].iter().all(|v| v.get("shell_ended").is_none()));
    assert!(c.quit().success());
}

/// The click is the user's act: what they type after it goes to the page, and not to a terminal that
/// folded by itself with the keys, where nothing is seen; the settings opened over the page or not.
#[test]
fn a_clicked_notification_takes_the_keys_from_a_terminal_that_folded_by_itself() {
    let _one = one_at_a_time();
    let service = Service::with_page(ASKS);
    let home = Home::with(&service.url());
    for settings in [false, true] {
        let mut c = notifying(&home, "allowed");
        assert!(until(SHORT, || c.eval("page", "Notification.permission") == "granted"));
        let id = asked_of_macos_by(&mut c, "show('one', 'one', { tag: 'a' })")["id"].clone();
        if settings {
            c.send(json!({"menu": "settings"}));
            c.until_shows("settings");
        }
        c.send(json!({"menu": "terminal"}));
        c.wait(|v| v.get("pid").is_some(), LONG);
        c.send(json!({"end_process": "terminal"}));
        c.wait(|v| v["by"] == "reload", LONG);
        c.during(Duration::from_millis(500));
        assert_eq!(keys(&mut c), "terminal", "it folded by itself");
        c.send(json!({"notify_click": id}));
        assert!(until(SHORT, || c.eval("page", "window.__clicked") == json!(["one"])));
        assert!(until(SHORT, || keys(&mut c) == "page"), "the settings open: {settings}");
        assert!(c.quit().success());
    }
}

/// Where the client cannot take part (another wry, another WebKit) the page is refused, as WebKit
/// does by itself, and nothing is asked of macOS.
#[test]
fn without_the_clients_part_the_page_is_refused() {
    let _one = one_at_a_time();
    let service = Service::with_page(ASKS);
    let home = Home::with(&service.url());
    let mut c = home.client(&[("WR_TEST_NOTIFY", "allowed"), ("WR_TEST_WRAPPERS", "off")]);
    c.until_shows("page");
    assert!(until(SHORT, || c.eval("page", "document.readyState") == "complete"));
    click(&mut c);
    assert!(until(SHORT, || c.eval("page", "window.__answered ?? null") == "denied"));
    c.eval("page", "show('one', 'one', {})");
    nothing_of_macos(&mut c, 0);
    assert!(c.quit().success());
}

/// Without WebKit's facts (the wrappers left out, as another wry would leave them) the page still
/// loads and works on its origin, and a user's click on a link to another origin opens nothing.
#[test]
fn without_webkits_facts_the_page_loads_and_opens_nothing() {
    let _one = one_at_a_time();
    let service = Service::start();
    let home = Home::with(&service.url());
    let mut c = home.client(&[("WR_TEST_WRAPPERS", "off")]);
    c.until_shows("page");
    c.eval("page", "location.assign('/second'), 1");
    assert!(until(LONG, || c.eval("page", "location.pathname") == "/second"), "its own origin");
    link(&mut c, "https://example.org/x", "");
    click(&mut c);
    denied(&mut c, "https://example.org/x");
    c.during(Duration::from_secs(1));
    no_browser(&c.seen);
    assert!(c.quit().success());
}

/// Client.md 4, check 1: the page tries the client's commands itself, each attempt ends in a named
/// refusal, and none reaches a handler; the bundled settings' call, the allowed one, arrived. The
/// one call Tauri lets through its access list from every view, its channel's fetch, answers the
/// page with nothing: it finds only what was queued for the page's own view, and nothing is.
#[test]
fn the_page_reaches_no_command() {
    let _one = one_at_a_time();
    let service = Service::start();
    let home = Home::new();
    let mut c = home.client(&[]);
    c.until_shows("settings");
    set(&mut c, &service.url());
    c.until_shows("page");
    assert_eq!(c.seen.iter().filter(|v| v["arrived"] == "url_set").count(), 1, "the allowed call arrives once");
    let from = c.seen.len();
    let calls = json!([
        ["url_set", {"url": "http://evil.example/"}, null], ["plugin:app|version", {}, null],
        ["pty_open", {"cols": 80, "rows": 24}, null], ["pty_read", {"id": 1}, null], ["pty_write", {"id": 1, "data": [104]}, null],
        ["pty_resize", {"id": 1, "cols": 80, "rows": 24}, null], ["pty_close", {"id": 1}, null], ["pane_set", {"pane": "max"}, null],
        ["plugin:__TAURI_CHANNEL__|fetch", null, {"headers": {"Tauri-Channel-Id": "0"}}],
        ["plugin:__TAURI_CHANNEL__|fetch", null, {"headers": {"Tauri-Channel-Id": "1"}}],
        ["plugin:__TAURI_CHANNEL__|fetch", null, null]
    ]);
    let n = calls.as_array().unwrap().len();
    let tried = c.eval("page", &format!("(() => {{ window.__wr_g = {{}}; const i = window.__TAURI_INTERNALS__; if (!i || !i.invoke) return 'no bridge'; const calls = {calls}; calls.forEach(([cmd, args, o], k) => i.invoke(cmd, args ?? undefined, o ?? undefined).then(v => window.__wr_g[k] = 'ok ' + JSON.stringify(v), e => window.__wr_g[k] = 'refused ' + String(e))); return calls.length }})()"));
    assert_eq!(tried, n, "the page made each call");
    let mut results = Value::Null;
    assert!(until(Duration::from_secs(10), || {
        results = c.eval("page", "window.__wr_g");
        results.as_object().is_some_and(|o| o.len() == n)
    }), "each call ended: {results}");
    let r = |k: usize| results[k.to_string()].as_str().unwrap_or_default().to_string();
    for k in 0..8 {
        assert!(r(k).starts_with("refused ") && r(k).contains("not allowed"), "call {k}: {}", r(k));
    }
    assert_eq!([r(8), r(9), r(10)], ["refused data not found", "refused data not found", "refused missing channel id header"]);
    // Over the whole time, from before the first call: no handler was entered, to accept or to
    // refuse.
    c.during(Duration::from_secs(1));
    assert!(c.seen[from..].iter().all(|v| v.get("arrived").is_none() && v.get("refused").is_none()), "{:?}", &c.seen[from..]);
    assert!(c.quit().success());
}
