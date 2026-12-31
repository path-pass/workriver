//! The desktop client (docs/design/next/client.md): a window that loads the page service's URL
//! from its settings, with a terminal docked at its bottom (decision 146). It carries the window,
//! the settings and the terminal; it runs no workriver command and knows nothing of the product,
//! and the page does not know it exists.

mod action;
mod download;
#[cfg(feature = "test-hooks")]
mod hooks;
mod instance;
mod notify;
mod pane;
mod place;
pub mod pty;
mod reach;
mod settings;
mod webkit;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};
use tauri::ipc::Response;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, RunEvent, Url, Webview, WebviewBuilder, WebviewUrl, WindowBuilder, WindowEvent};

use pane::{Pane, Rect, frames};
use place::{Place, Trouble};

/// The application's identifier (tauri.conf.json).
const IDENTIFIER: &str = "dev.workriver.desktop";
/// The window's label.
const WINDOW: &str = "main";
/// The page service's page.
const PAGE: &str = "page";
/// The bundled settings, in the page's place while there is no page, or over it when the user
/// opened them.
const SETTINGS: &str = "settings";
/// The bundled terminal view, docked at the window's bottom.
const TERMINAL: &str = "terminal";
/// The bundled documents, each the one its view may hold.
const SETTINGS_DOC: &str = "tauri://localhost/settings.html";
const TERMINAL_DOC: &str = "tauri://localhost/terminal.html";

/// How often the client asks the URL, from the start of one ask to the next, and how long one
/// has to be answered (client.md 2).
const ASK_EVERY: Duration = Duration::from_secs(5);
const ASK_WITHIN: Duration = Duration::from_secs(5);

/// The test build keeps its views' storage in memory, and never takes the focus from the user's
/// own windows: the system's web view keeps a window's storage under the account's real Library
/// whatever `HOME` says, and a test must leave nothing there. A release keeps it, so that a
/// window's session outlives the client.
const TEST: bool = cfg!(feature = "test-hooks");

/// Whether the page view's storage is in memory: in the test build, but where a test asks for it in
/// its own home (WebKit has no notifications for a storage in memory).
fn in_memory() -> bool {
    #[cfg(feature = "test-hooks")]
    return !hooks::notifies();
    #[cfg(not(feature = "test-hooks"))]
    false
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The client's state.
struct Client {
    /// The settings' file.
    file: PathBuf,
    /// The account's Downloads folder, and the files being saved in it, by their address.
    downloads: PathBuf,
    saving: Mutex<HashMap<String, PathBuf>>,
    place: Mutex<Place>,
    /// The URL asked for changed: who waits to ask the one before ends.
    asked_anew: Condvar,
    /// What the window was last made to show.
    shown: Mutex<Option<Shown>>,
    pane: Mutex<Pane>,
    /// How many states of the pane its document was given ([`pane_state`]).
    states: AtomicU64,
    /// The height the pane opens at: the last one it was set open at, as it was (clamped).
    height: Mutex<f64>,
    /// The terminal's shell.
    ptys: pty::Ptys,
}

/// What the window shows of [`Place`].
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    /// The number under which the URL is asked: another one, or the same set again, is told to the
    /// settings, whatever else stays.
    asking: Option<u64>,
    settings: bool,
    page: bool,
    in_bar: Option<Trouble>,
    in_settings: Option<Trouble>,
}

/// The height the pane first opens at.
const FIRST_HEIGHT: f64 = 320.0;
/// The client's two menu items, and their keys (client.md 2).
const MENU_SETTINGS: &str = "settings";
const MENU_SETTINGS_KEY: &str = "Cmd+,";
const MENU_TERMINAL: &str = "terminal";
const MENU_TERMINAL_KEY: &str = "Ctrl+`";

/// The two items' texts in the system's first language the client has; the bundled documents'
/// dictionaries hold the same three.
fn menu_texts() -> (&'static str, &'static str) {
    let first = objc2_foundation::NSLocale::preferredLanguages().firstObject().map(|l| l.to_string()).unwrap_or_default();
    match first.split('-').next() {
        Some("zh") => ("设置", "显示或收起终端"),
        Some("ja") => ("設定", "ターミナルを表示／畳む"),
        _ => ("Settings", "Show or Collapse the Terminal"),
    }
}

/// The menu: the system's usual one, with the client's items in its View menu.
fn menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let m = tauri::menu::Menu::default(app)?;
    let (settings, terminal) = menu_texts();
    let settings = tauri::menu::MenuItem::with_id(app, MENU_SETTINGS, settings, true, Some(MENU_SETTINGS_KEY))?;
    let terminal = tauri::menu::MenuItem::with_id(app, MENU_TERMINAL, terminal, true, Some(MENU_TERMINAL_KEY))?;
    let view = m.items()?.into_iter().filter_map(|i| i.as_submenu().cloned()).find(|s| s.text().is_ok_and(|t| t == "View"));
    match view {
        Some(v) => v.append_items(&[&settings, &terminal])?,
        None => m.append(&tauri::menu::Submenu::with_items(app, "View", true, &[&settings, &terminal])?)?,
    }
    Ok(m)
}

/// What a menu item does, by its id.
fn menu_item(app: &AppHandle, id: &str) -> tauri::Result<()> {
    match id {
        MENU_TERMINAL => toggle_pane(app),
        MENU_SETTINGS => {
            let c = client(app);
            // Standing behind the terminal already, they are not left by this.
            let behind = uncover(app)?;
            {
                let mut p = lock(&c.place);
                if !(behind && p.shows_settings()) {
                    p.settings();
                }
            }
            settle(app)?;
            leave_folded(app)
        }
        _ => Ok(()),
    }
}

/// A terminal that has the whole window gives the page's place back, so that what is there is seen;
/// whether it had it.
fn uncover(app: &AppHandle) -> tauri::Result<bool> {
    let c = client(app);
    let covered = *lock(&c.pane) == Pane::Max;
    if covered {
        let height = *lock(&c.height);
        move_pane(app, Pane::Open(height))?;
    }
    Ok(covered)
}

/// Brings the window forward with the page in it, for what a click on a notification of the page
/// opens there: the settings opened over the page are left.
fn show_page(app: &AppHandle) -> tauri::Result<()> {
    raise(app);
    uncover(app)?;
    lock(&client(app).place).leave();
    settle(app)?;
    leave_folded(app)
}

/// Puts the pane at `pane` without its document, which is told what the pane now is.
fn move_pane(app: &AppHandle, pane: Pane) -> tauri::Result<()> {
    set_pane(app, pane)?;
    app.get_webview(TERMINAL).map_or(Ok(()), |t| event(&t, "workriver-pane", &pane_state(app)))
}

/// The terminal's menu item and its key: the pane opens at its height, or collapses.
fn toggle_pane(app: &AppHandle) -> tauri::Result<()> {
    let c = client(app);
    let next = match *lock(&c.pane) {
        Pane::Collapsed => Pane::Open(*lock(&c.height)),
        _ => Pane::Collapsed,
    };
    move_pane(app, next)?;
    if next == Pane::Collapsed {
        return leave_terminal(app);
    }
    app.get_webview(TERMINAL).map_or(Ok(()), |t| focus(&t))
}

fn client(app: &AppHandle) -> Arc<Client> {
    Arc::clone(&app.state::<Arc<Client>>())
}

/// Says what happened, for the test build; nothing in a release.
fn tell(_v: Value) {
    #[cfg(feature = "test-hooks")]
    hooks::tell(_v);
}

/// Gives `v` the keys of the window (they come while the client is the active application, which this
/// does not make it).
fn focus(v: &Webview) -> tauri::Result<()> {
    tell(json!({"focus": v.label()}));
    v.set_focus()
}

/// Gives the keys to `v`, the page's view or the settings', as it comes by itself: never from an open
/// terminal, where the user may be typing a password, nor from one that folded by itself meanwhile
/// and has them still.
fn focus_above(v: &Webview) -> tauri::Result<()> {
    let to = v.clone();
    folded(v.app_handle(), move |has_keys| if has_keys { Ok(()) } else { focus(&to) })
}

/// Runs `f` where the terminal is folded, with whether its view has the keys still. On the main thread.
fn folded(app: &AppHandle, f: impl FnOnce(bool) -> tauri::Result<()> + Send + 'static) -> tauri::Result<()> {
    if *lock(&client(app).pane) != Pane::Collapsed {
        return Ok(());
    }
    let Some(terminal) = app.get_webview(TERMINAL) else { return f(false) };
    // SAFETY: wry's live view, on the main thread, where `with_webview` runs this.
    terminal.with_webview(move |t| drop(f(unsafe { webkit::has_keys(t.inner()) })))
}

/// Tells a bundled document something, which no other document hears: as an event of its window,
/// and left on the window for a document whose script has not run yet (src/told.js).
fn event(v: &Webview, name: &str, detail: &Value) -> tauri::Result<()> {
    v.eval(format!("window['{name}'] = {detail}; window.dispatchEvent(new CustomEvent('{name}', {{ detail: {detail} }}))"))
}

/// Runs `f` on the main thread, after what runs there now: a view is not closed within its own
/// callback.
fn later(app: &AppHandle, f: impl FnOnce(&AppHandle) -> tauri::Result<()> + Send + 'static) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let a = app.clone();
        let r = app.run_on_main_thread(move || {
            if let Err(e) = f(&a) {
                eprintln!("the window could not be changed: {e}");
            }
        });
        if let Err(e) = r {
            eprintln!("the window could not be changed: {e}");
        }
    });
}

/// The window's size, in logical pixels.
fn window_size(app: &AppHandle) -> tauri::Result<LogicalSize<f64>> {
    let window = app.get_window(WINDOW).ok_or(tauri::Error::WindowNotFound)?;
    Ok(window.inner_size()?.to_logical(window.scale_factor()?))
}

/// Sets the views' frames for the window's size and the pane.
fn arrange(app: &AppHandle) -> tauri::Result<()> {
    let size = window_size(app)?;
    let f = frames(size.width, size.height, *lock(&client(app).pane));
    for (label, r) in [(PAGE, f.page), (SETTINGS, f.page), (TERMINAL, f.terminal)] {
        if let Some(v) = app.get_webview(label) {
            v.set_position(LogicalPosition::new(r.x, r.y))?;
            v.set_size(LogicalSize::new(r.w, r.h))?;
        }
    }
    Ok(())
}

/// Puts the pane at `pane` and the views where it says. The keys stay where they are.
fn set_pane(app: &AppHandle, pane: Pane) -> tauri::Result<()> {
    *lock(&client(app).pane) = pane;
    arrange(app)
}

/// The user's own act shows the view above the terminal (the settings' item chosen, a notification
/// clicked): the keys do not stay in a terminal that folded by itself.
fn leave_folded(app: &AppHandle) -> tauri::Result<()> {
    let a = app.clone();
    folded(app, move |has_keys| if has_keys { leave_terminal(&a) } else { Ok(()) })
}

/// The user's own act leaves the terminal, folded now: its menu item or its own button folded it, or
/// by [`leave_folded`]. The keys go to the view above it. Not when it folds by itself (its
/// document loaded again), as the user may be typing a password.
fn leave_terminal(app: &AppHandle) -> tauri::Result<()> {
    let above = if lock(&client(app).place).shows_settings() { SETTINGS } else { PAGE };
    app.get_webview(above).map_or(Ok(()), |v| focus(&v))
}

/// Opens the pane at `h` asked (the handle dragged, or a height given): at the height it has
/// once clamped to the window, which is the height it is remembered at, so that it opens again as
/// it was seen, whatever the window became since.
fn open_at(app: &AppHandle, h: f64) -> tauri::Result<()> {
    let size = window_size(app)?;
    let had = frames(size.width, size.height, Pane::Open(h)).terminal.h;
    *lock(&client(app).height) = had;
    set_pane(app, Pane::Open(had))
}

/// The frame of the page's place now.
fn upper_frame(app: &AppHandle) -> tauri::Result<Rect> {
    let size = window_size(app)?;
    Ok(frames(size.width, size.height, *lock(&client(app).pane)).page)
}

/// Puts a view of `b` in the window at `r`. What it shows takes no keys by itself: they go to it by
/// the user's click or by [`focus`]. Nor is it "focused" as it is made: wry makes the client the
/// active application then, and a page loaded again while the user is in another would take them.
fn add(app: &AppHandle, b: WebviewBuilder<tauri::Wry>, r: Rect) -> tauri::Result<Webview> {
    let v = app.get_window(WINDOW).ok_or(tauri::Error::WindowNotFound)?.add_child(b.focused(false), LogicalPosition::new(r.x, r.y), LogicalSize::new(r.w, r.h))?;
    // SAFETY: wry's live view, on the main thread, where `with_webview` runs this.
    v.with_webview(|w| unsafe { webkit::take_no_keys(w.inner()) })?;
    #[cfg(feature = "test-hooks")]
    hooks::drawn_though_covered(&v);
    Ok(v)
}

/// Makes the window show what [`Place`] says, when that is not what it shows: the settings' view
/// made or closed, the page's hidden behind them, and both bundled documents told what is said.
/// On the main thread.
fn settle(app: &AppHandle) -> tauri::Result<()> {
    let c = client(app);
    let now = {
        let p = lock(&c.place);
        Shown { asking: p.asking(), settings: p.shows_settings(), page: p.page_is_there(), in_bar: p.said_in_bar(), in_settings: p.said_in_settings() }
    };
    let before = lock(&c.shown).replace(now);
    if before == Some(now) {
        return Ok(());
    }
    let page = app.get_webview(PAGE);
    match (app.get_webview(SETTINGS), now.settings) {
        (None, true) => {
            if let Some(p) = &page {
                p.hide()?;
            }
            let (load, r) = (app.clone(), upper_frame(app)?);
            let b = bundled(SETTINGS, SETTINGS_DOC).on_page_load(move |v, p| {
                if p.event() == PageLoadEvent::Finished {
                    let _ = event(&v, "workriver-settings", &settings_state(&load));
                    tell(json!({"document": SETTINGS}));
                }
            });
            focus_above(&add(app, b, r)?)?;
        }
        (Some(s), false) => {
            s.close()?;
            if let Some(p) = &page {
                p.show()?;
                focus_above(p)?;
            }
        }
        (Some(s), true) => event(&s, "workriver-settings", &settings_state(app))?,
        (None, false) => {}
    }
    if let Some(t) = app.get_webview(TERMINAL) {
        event(&t, "workriver-reach", &trouble(now.in_bar))?;
    }
    tell(json!({"shown": if now.settings { SETTINGS } else if now.page { PAGE } else { "nothing" }, "page": now.page, "in_bar": trouble(now.in_bar), "in_settings": trouble(now.in_settings)}));
    Ok(())
}

/// What is said, as the bundled documents take it: null for nothing.
fn trouble(t: Option<Trouble>) -> Value {
    match t {
        None => Value::Null,
        Some(Trouble::NotLoaded) => json!({"kind": "not_loaded"}),
        Some(Trouble::Unreachable(since)) => json!({"kind": "unreachable", "since": since.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64)}),
    }
}

/// What the settings' document shows: the URL kept, whether there is a page to go back to, and
/// what is said (nothing said and no page: it is being opened).
fn settings_state(app: &AppHandle) -> Value {
    let c = client(app);
    let p = lock(&c.place);
    json!({"url": p.url().map(Url::as_str), "page": p.page_is_there(), "said": trouble(p.said_in_settings())})
}

/// Asks the URL set under `set` on a thread of its own, every [`ASK_EVERY`], until another is
/// asked for.
fn start_asking(app: &AppHandle, set: u64) {
    let app = app.clone();
    let asker = std::thread::Builder::new().name("ask".into()).spawn(move || {
        let c = client(&app);
        loop {
            let Some(url) = lock(&c.place).to_ask(set) else { return };
            let from = Instant::now();
            let answer = reach::ask(url.as_str(), ASK_WITHIN);
            tell(json!({"asked": url.as_str(), "error": answer.as_ref().err()}));
            let load = lock(&c.place).answer(set, answer.is_ok(), Instant::now(), SystemTime::now());
            later(&app, move |a| {
                if let Some(n) = load {
                    load_page(a, n)?;
                }
                settle(a)?;
                if answer.is_ok() { ask_page(a) } else { Ok(()) }
            });
            let left = (from + ASK_EVERY).saturating_duration_since(Instant::now());
            drop(c.asked_anew.wait_timeout_while(lock(&c.place), left, |p| p.is_set(set)));
        }
    });
    if let Err(e) = asker {
        eprintln!("the page service's address cannot be asked ({e}): the page is not loaded");
    }
}

/// Loads the page of load `n` in a view of its own, the one before closed: nothing of an earlier
/// load can be taken for this one's. On the main thread.
fn load_page(app: &AppHandle, n: u64) -> tauri::Result<()> {
    let c = client(app);
    let Some(url) = lock(&c.place).to_load(n) else { return Ok(()) };
    if let Some(p) = app.get_webview(PAGE) {
        p.close()?;
    }
    if !action::installed() {
        eprintln!("what WebKit says of a navigation cannot be read: no link of the page opens in the browser");
    }
    tell(json!({"loading": url.as_str()}));
    let (nav, down, load) = (app.clone(), app.clone(), app.clone());
    let mut b = WebviewBuilder::new(PAGE, WebviewUrl::External(url)).incognito(TEST);
    // On the main thread here: the configuration is always made.
    if let Some(config) = webkit::page_configuration(in_memory()) {
        notify::provide(&config);
        b = b.with_webview_configuration(config);
    }
    let b = b
        // What the user drags is the page's: Tauri would take every drag over a view for its own events.
        .disable_drag_drop_handler()
        .on_navigation(move |u| page_navigation(&nav, u))
        .on_new_window(|u, _| {
            leave(&u);
            NewWindowResponse::Deny
        })
        .on_download(move |_, e| download(&down, e))
        // WebKit reports the top document's loads alone; it is there once it is committed.
        .on_page_load(move |_, p| {
            tell(json!({"page_load": format!("{:?}", p.event()), "url": p.url().as_str()}));
            if p.event() == PageLoadEvent::Started {
                notify::page_came();
            }
            if p.event() == PageLoadEvent::Started && lock(&client(&load).place).committed(n, SystemTime::now()) {
                later(&load, settle);
            }
        });
    let p = add(app, b, upper_frame(app)?)?;
    // SAFETY: wry's live view, on the main thread, where `with_webview` runs this.
    p.with_webview(|w| unsafe {
        webkit::take_no_messages(w.controller());
        webkit::answer_drags_as_webkit(w.inner());
    })?;
    if lock(&c.place).shows_settings() { p.hide() } else { focus_above(&p) }
}

/// Asks the page's document whether its code ran, while that is not known, and loads the page again
/// when it never came (client.md 2): nothing of the page is there then to recover. The answer is
/// the page's, and does nothing else.
fn ask_page(app: &AppHandle) -> tauri::Result<()> {
    let Some(document) = lock(&client(app).place).to_ask_page() else { return Ok(()) };
    let Some(page) = app.get_webview(PAGE) else { return Ok(()) };
    let app = app.clone();
    page.with_webview(move |w| {
        // SAFETY: wry's live view, on the main thread, where `with_webview` runs this.
        unsafe {
            webkit::ask_page(w.inner(), move |runs| {
                let again = lock(&client(&app).place).page_says(document, runs, Instant::now());
                if let Some(n) = again {
                    later(&app, move |a| {
                        load_page(a, n)?;
                        settle(a)
                    });
                }
            });
        }
    })
}

/// Whether the page's view may go to `url`: on its URL's origin, yes; else it stays, and
/// [`leave`] says what becomes of it.
fn page_navigation(app: &AppHandle, url: &Url) -> bool {
    let stays = lock(&client(app).place).url().is_some_and(|set| set.origin() == url.origin());
    if !stays || action::now().is_some_and(|f| f.new_window) {
        leave(url);
        return false;
    }
    true
}

/// A navigation that would leave the page's view (another origin, or a new window): it is never
/// followed in the client; it opens in the system's browser only when the user clicked a link
/// of the top document. Anything else (a script's, a redirect's, a frame's) opens nothing.
fn leave(url: &Url) {
    let facts = action::now();
    if !action::user_clicked(facts) {
        tell(json!({"browser_denied": url.as_str(), "facts": format!("{facts:?}")}));
        return;
    }
    if !matches!(url.scheme(), "http" | "https") {
        tell(json!({"browser_refused": url.scheme()}));
        return;
    }
    #[cfg(feature = "test-hooks")]
    tell(json!({"browser": url.as_str()}));
    #[cfg(not(feature = "test-hooks"))]
    {
        let url = url.to_string();
        // On a thread that waits for it, so that nothing is left unreaped.
        let opened = std::thread::Builder::new().name("open".into()).spawn(move || {
            if let Err(e) = std::process::Command::new("/usr/bin/open").arg(url).env_clear().env("PATH", "/usr/bin:/bin").stdin(std::process::Stdio::null()).status() {
                eprintln!("the browser was not opened: {e}");
            }
        });
        if let Err(e) = opened {
            eprintln!("the browser was not opened: {e}");
        }
    }
}

/// A file the page offers (client.md 2): saved in the account's Downloads folder when the user
/// began it, and dropped when not; the client's bar says which file, or that it could not be.
fn download(app: &AppHandle, e: DownloadEvent<'_>) -> bool {
    let c = client(app);
    match e {
        DownloadEvent::Requested { url, destination } => {
            if !action::take_begun(url.as_str()) {
                tell(json!({"download_dropped": url.as_str()}));
                return false;
            }
            let mut saving = lock(&c.saving);
            let to = download::save_as(&c.downloads, destination, |p| saving.values().any(|s| s == p));
            destination.clone_from(&to);
            saving.insert(url.into(), to);
        }
        DownloadEvent::Finished { url, success, .. } => {
            let Some(to) = lock(&c.saving).remove(url.as_str()) else { return true };
            let name = to.file_name().unwrap_or_default().to_string_lossy();
            tell(json!({"saved": name, "ok": success}));
            if let Some(t) = app.get_webview(TERMINAL) {
                let _ = event(&t, "workriver-saved", &json!({"name": name, "saved": success}));
            }
        }
        _ => {}
    }
    true
}

/// A bundled view stays on its one document: any other navigation is refused, and it opens no
/// window.
fn bundled(label: &str, doc: &'static str) -> WebviewBuilder<tauri::Wry> {
    let path = doc.trim_start_matches("tauri://localhost/");
    WebviewBuilder::new(label, WebviewUrl::App(path.into())).incognito(TEST).on_navigation(move |url| url.as_str() == doc).on_new_window(|_, _| NewWindowResponse::Deny)
}

/// The process that ran `v`'s document ended (the system ended it for memory, or it crashed),
/// and left an empty view: the page is loaded again once its URL answers, a bundled document at
/// once.
fn process_ended(v: &Webview) {
    let app = v.app_handle();
    tell(json!({"process_ended": v.label()}));
    if v.label() != PAGE {
        let label = v.label().to_string();
        later(app, move |a| a.get_webview(&label).map_or(Ok(()), |v| v.reload()));
        return;
    }
    let c = client(app);
    let again = lock(&c.place).ended();
    if let Some(set) = again {
        c.asked_anew.notify_all();
        start_asking(app, set);
        later(app, settle);
    }
}

/// Whether a caller in the view `label` showing `url` is the bundled document `doc` in the view
/// `view` (client.md 4, check 2): the label, and the address exactly that one document.
fn is_document(label: &str, url: Option<&Url>, view: &str, doc: &str) -> bool {
    label == view && url.is_some_and(|u| u.as_str() == doc)
}

/// The caller is the bundled document `doc` in the view `view`, or the command is refused.
fn from(w: &Webview, view: &str, doc: &str, command: &str) -> Result<(), String> {
    if is_document(w.label(), w.url().ok().as_ref(), view, doc) {
        tell(json!({"arrived": command}));
        Ok(())
    } else {
        tell(json!({"refused": command, "label": w.label()}));
        Err("refused".into())
    }
}

/// Whether the caller is the bundled `settings` document in the view `settings`.
fn from_settings(w: &Webview, command: &str) -> Result<(), String> {
    from(w, SETTINGS, SETTINGS_DOC, command)
}

/// Whether the caller is the bundled `terminal` document in the view `terminal`.
fn from_terminal(w: &Webview, command: &str) -> Result<(), String> {
    from(w, TERMINAL, TERMINAL_DOC, command)
}

/// The settings' one command (client.md 4): sets the page service's URL, which is kept and
/// loaded once it answers, the same one too; with none, the settings are left as they are, for
/// the page behind them. Refused with `address` when it is no `http` or `https` address.
#[tauri::command]
fn url_set(webview: Webview, url: Option<String>) -> Result<(), String> {
    from_settings(&webview, "url_set")?;
    let app = webview.app_handle();
    let c = client(app);
    let Some(text) = url else {
        lock(&c.place).leave();
        later(app, settle);
        return Ok(());
    };
    let url = settings::address(&text).ok_or("address")?;
    settings::write(&c.file, &url)?;
    let set = lock(&c.place).set(url);
    c.asked_anew.notify_all();
    // The page of the URL before goes now, not when the new one answers.
    later(app, |a| {
        if let Some(p) = a.get_webview(PAGE) {
            p.close()?;
        }
        settle(a)
    });
    start_asking(app, set);
    Ok(())
}

/// Opens the terminal's shell (client.md 4, check 4): no argument names a program, an argument,
/// an environment or a directory; the shell is the account's login shell in its home. Answers
/// the new shell's number at once, which the other four commands name, and starts the shell
/// under it on a thread of its own: its output, or why it did not start, is what `pty_read` of
/// that number answers; input and a size for it that come before the shell is there wait for
/// it (`pty::Ptys::write`, `pty::Ptys::resize`). A shell already open is ended first, and what
/// was left of it is said as closing says it.
///
/// Not `async`: the number is taken on the main thread, where the terminal document's loads are
/// told too, so that a document reloaded after this call ends the shell it made, and one reloaded
/// before it is no caller.
#[tauri::command]
fn pty_open(webview: Webview, cols: u16, rows: u16) -> Result<u64, String> {
    from_terminal(&webview, "pty_open")?;
    let home = home().ok_or("the account's home is not known")?;
    let app = webview.app_handle().clone();
    let n = client(&app).ptys.ask();
    tauri::async_runtime::spawn_blocking(move || match client(&app).ptys.open(n, &std::env::vars_os().collect(), &home, pty::Cells { cols, rows }) {
        Ok(o) => {
            if let Some((m, left)) = o.replaced {
                said_left(m, left);
            }
            tell(json!({"shell": n, "pid": o.pid}));
        }
        Err(e) => tell(json!({"shell_failed": n, "why": e})),
    });
    Ok(n)
}

/// The output of shell `id` since the document's last read, waiting for some: the document reads
/// again only once its terminal drew what it got, so the shell's output is read no faster than
/// it is drawn. Empty at its end; refused when it has none (it did not start).
#[tauri::command]
async fn pty_read(webview: Webview, id: u64) -> Result<Response, String> {
    from_terminal(&webview, "pty_read")?;
    let app = webview.app_handle().clone();
    let got = tauri::async_runtime::spawn_blocking(move || client(&app).ptys.read(id)).await.map_err(|e| e.to_string())??;
    Ok(Response::new(got.unwrap_or_default()))
}

/// Writes the user's keys (or paste) to shell `id`.
#[tauri::command]
async fn pty_write(webview: Webview, id: u64, data: Vec<u8>) -> Result<(), String> {
    from_terminal(&webview, "pty_write")?;
    let app = webview.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || client(&app).ptys.write(id, &data)).await.map_err(|e| e.to_string())?
}

/// Gives shell `id`'s terminal a size in cells.
#[tauri::command]
fn pty_resize(webview: Webview, id: u64, cols: u16, rows: u16) -> Result<(), String> {
    from_terminal(&webview, "pty_resize")?;
    client(webview.app_handle()).ptys.resize(id, pty::Cells { cols, rows })
}

/// Ends shell `id`: closing the pane (once an open of it under way has finished). Answers what
/// was left of it (client.md 4, check 8): `{shell, terminal}`, each true when not ended.
#[tauri::command]
async fn pty_close(webview: Webview, id: u64) -> Result<Value, String> {
    from_terminal(&webview, "pty_close")?;
    let app = webview.app_handle().clone();
    let left = tauri::async_runtime::spawn_blocking(move || client(&app).ptys.close(id)).await.map_err(|e| e.to_string())??;
    said_left(id, left);
    Ok(json!({"shell": left.shell, "terminal": left.terminal}))
}

/// Says what closing shell `n` could not end, if anything.
fn said_left(n: u64, left: pty::Left) {
    if !left.nothing() {
        eprintln!("the terminal's shell {n} did not end with its pane: {left:?}");
        tell(json!({"shell_left": n, "shell": left.shell, "terminal": left.terminal}));
    }
}

/// The pane's one command (client.md 2): `collapsed`, `open` (at `height`, or the height it
/// was last open at) or `max`. The client clamps it to the window and sets the two views'
/// frames; it does nothing else. Answers the pane as set and the terminal view's height.
#[tauri::command]
fn pane_set(webview: Webview, pane: String, height: Option<f64>) -> Result<Value, String> {
    from_terminal(&webview, "pane_set")?;
    let app = webview.app_handle();
    let c = client(app);
    match (pane.as_str(), height) {
        ("collapsed", _) => {
            let folds = *lock(&c.pane) != Pane::Collapsed;
            set_pane(app, Pane::Collapsed).and_then(|()| if folds { leave_terminal(app) } else { Ok(()) })
        }
        ("max", _) => set_pane(app, Pane::Max),
        ("open", Some(h)) if h.is_finite() => open_at(app, h),
        ("open", None) => set_pane(app, Pane::Open(*lock(&c.height))),
        _ => return Err("no such pane".into()),
    }
    .map_err(|e| e.to_string())?;
    Ok(pane_state(app))
}

/// The pane as it is, for its document: its kind, the terminal view's height, and the number of this
/// state. An answer and the client's own word reach the document in either order, and by the number
/// the later is known; they are made on the main thread, one after another.
fn pane_state(app: &AppHandle) -> Value {
    let c = client(app);
    let kind = match *lock(&c.pane) {
        Pane::Collapsed => "collapsed",
        Pane::Open(_) => "open",
        Pane::Max => "max",
    };
    let h = app.get_window(WINDOW).and_then(|w| Some((w.inner_size().ok()?, w.scale_factor().ok()?))).map(|(s, f)| {
        let s = s.to_logical::<f64>(f);
        frames(s.width, s.height, *lock(&c.pane)).terminal.h
    });
    json!({"pane": kind, "height": h, "n": c.states.fetch_add(1, Ordering::Relaxed) + 1})
}

/// The window: the terminal's pane, and above it what [`Place`] says.
fn compose(app: &AppHandle) -> tauri::Result<()> {
    // A test's stands below every window of the user's, whose click would else be the test's.
    let window = WindowBuilder::new(app, WINDOW).title("workriver").inner_size(1200.0, 800.0).min_inner_size(480.0, 320.0).focused(!TEST).always_on_bottom(TEST).build()?;
    // A document loaded anew in the terminal view (a reload) ends the shell the one before had,
    // and starts collapsed, as the document does: nothing reaches a shell but the document that
    // opened it.
    let reload = app.clone();
    let terminal = bundled(TERMINAL, TERMINAL_DOC).on_page_load(move |v, p| {
        if p.event() != PageLoadEvent::Started {
            let said = trouble(lock(&client(&reload).place).said_in_bar());
            let _ = event(&v, "workriver-reach", &said);
            return;
        }
        if *lock(&client(&reload).pane) != Pane::Collapsed {
            let _ = set_pane(&reload, Pane::Collapsed);
        }
        // On the main thread, in the order of the document's own calls (`pty_open` takes its
        // number here too): no shell asked for before this load is wanted any more, and the one
        // there is, or an open of one under way, ends. A shell the new document asks for is not
        // touched.
        let last = client(&reload).ptys.forget();
        let a = reload.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if let Some((n, left)) = client(&a).ptys.end_up_to(last) {
                said_left(n, left);
                tell(json!({"shell_ended": n, "by": "reload"}));
            }
        });
    });
    let size = window_size(app)?;
    let terminal = add(app, terminal, frames(size.width, size.height, Pane::Collapsed).terminal)?;
    // The test build can leave the wrappers out, as another wry would: the page must still
    // load, and open nothing.
    #[cfg(feature = "test-hooks")]
    let wrap = std::env::var_os("WR_TEST_WRAPPERS").is_none_or(|v| v != "off");
    #[cfg(not(feature = "test-hooks"))]
    let wrap = true;
    if wrap {
        let a = app.clone();
        terminal.with_webview(move |w| {
            // SAFETY: wry's live view, on the main thread, where `with_webview` runs this.
            if let Err(e) = unsafe { action::install(w.inner()) } {
                eprintln!("what WebKit says of a navigation cannot be read ({e}): no link of the page opens in the browser");
            }
            // SAFETY: as above.
            if let Err(e) = unsafe { notify::install(&a, w.inner()) } {
                eprintln!("the page's notifications cannot be shown ({e}): the page is refused them");
            }
        })?;
    }
    let handle = app.clone();
    window.on_window_event(move |e| match e {
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            let _ = arrange(&handle);
        }
        // The user may come from the system's settings.
        WindowEvent::Focused(true) => notify::read(),
        _ => {}
    });
    settle(app)
}

/// Brings the window forward: all that a second start of the client does here.
fn raise(app: &AppHandle) {
    tell(json!({"raised": true}));
    if let Some(w) = app.get_window(WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        if !TEST {
            let _ = w.set_focus();
        }
    }
}

/// The account's home: `HOME`, else the system's user database.
fn home() -> Option<PathBuf> {
    if let Some(h) = std::env::var_os("HOME").map(PathBuf::from).filter(|h| h.is_absolute()) {
        return Some(h);
    }
    // SAFETY: getpwuid returns a pointer into static storage or null; it is read at once, before
    // any other thread asks.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() || (*pw).pw_dir.is_null() {
            return None;
        }
        let d = std::ffi::CStr::from_ptr((*pw).pw_dir).to_bytes();
        (!d.is_empty()).then(|| PathBuf::from(std::ffi::OsStr::from_encoded_bytes_unchecked(d)))
    }
}

/// The directory in `/tmp` where the running client is met (instance.rs): the account's; a test's
/// own, so that no test meets the user's client, or another test's.
fn instance_name() -> String {
    #[cfg(feature = "test-hooks")]
    return std::env::var("WR_TEST_INSTANCE").expect("a test names its own instance");
    // SAFETY: always succeeds.
    #[cfg(not(feature = "test-hooks"))]
    instance::name(unsafe { libc::getuid() })
}

/// Runs the client until it is quit. Quitting stops nothing but the client and its terminal's
/// shell. A second start of the client brings the first one's window forward and ends. The plugin
/// hands its arguments and its directory over to the first, through the account's own socket; the
/// client ignores them.
pub fn run() {
    #[cfg(feature = "test-hooks")]
    {
        hooks::never_active();
        hooks::drag::never_the_systems();
    }
    let Some(home) = home() else {
        eprintln!("the account's home is not known");
        std::process::exit(1);
    };
    let mut context = tauri::generate_context!();
    let mut builder = tauri::Builder::default();
    match instance::identifier(Path::new(instance::TMP), &instance_name()) {
        Ok(id) => {
            context.config_mut().identifier = id;
            builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
                let a = app.clone();
                let _ = app.run_on_main_thread(move || raise(&a));
            }));
        }
        Err(e) => eprintln!("a client already running is not looked for: {e}"),
    }
    let file = settings::file(&home);
    let place = match settings::read(&file) {
        Ok(url) => url.map(Place::kept).unwrap_or_default(),
        Err(e) => {
            eprintln!("the page service's address is not known: {e}");
            Place::default()
        }
    };
    #[cfg_attr(not(feature = "test-hooks"), allow(unused_mut))]
    let mut app = builder
        // The user opens the client and it comes to the front; a test's never does.
        .activate_ignoring_other_apps(!TEST)
        .menu(menu)
        .on_menu_event(|app, e| {
            if let Err(e) = menu_item(app, e.id().as_ref()) {
                eprintln!("the window could not be changed: {e}");
            }
        })
        .on_web_content_process_terminate(process_ended)
        .invoke_handler(tauri::generate_handler![url_set, pty_open, pty_read, pty_write, pty_resize, pty_close, pane_set])
        .setup(move |app| {
            let set = place.asking();
            app.manage(Arc::new(Client {
                file,
                downloads: home.join("Downloads"),
                saving: Mutex::default(),
                place: Mutex::new(place),
                states: AtomicU64::new(0),
                asked_anew: Condvar::new(),
                shown: Mutex::new(None),
                pane: Mutex::new(Pane::Collapsed),
                height: Mutex::new(FIRST_HEIGHT),
                ptys: pty::Ptys::default(),
            }));
            #[cfg(feature = "test-hooks")]
            hooks::listen(app.handle().clone());
            compose(app.handle())?;
            if let Some(set) = set {
                start_asking(app.handle(), set);
            }
            Ok(())
        })
        .build(context)
        .expect("the client could not run");
    // Before it starts: the test build is no application of the Dock.
    #[cfg(feature = "test-hooks")]
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    app.run(|app, e| {
        // The terminal's shell ends with the client (client.md 2): a hang-up, and it is
        // reaped. Killed, the client closes its terminal all the same, and the system hangs it up.
        if let RunEvent::Exit = e {
            let p = &client(app).ptys;
            if let Some((n, left)) = p.end_up_to(p.forget()) {
                said_left(n, left);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Check 2: each command checks its caller's label and that its address is that bundled
    /// document, exactly.
    #[test]
    fn a_command_is_reached_by_its_one_document_in_its_one_view() {
        let u = |s: &str| Url::parse(s).ok();
        assert!(is_document(TERMINAL, u(TERMINAL_DOC).as_ref(), TERMINAL, TERMINAL_DOC));
        assert!(is_document(SETTINGS, u(SETTINGS_DOC).as_ref(), SETTINGS, SETTINGS_DOC));
        for (label, url) in [
            (PAGE, TERMINAL_DOC),
            (SETTINGS, TERMINAL_DOC),
            (TERMINAL, SETTINGS_DOC),
            (TERMINAL, "tauri://localhost/terminal.html?x"),
            (TERMINAL, "tauri://localhost/terminal.html#x"),
            (TERMINAL, "tauri://localhost/other.html"),
            (TERMINAL, "http://127.0.0.1:1/terminal.html"),
            (TERMINAL, "tauri://evil/terminal.html"),
        ] {
            assert!(!is_document(label, u(url).as_ref(), TERMINAL, TERMINAL_DOC), "{label} at {url}");
        }
        assert!(!is_document(TERMINAL, None, TERMINAL, TERMINAL_DOC), "an address not known is no document");
    }
}
