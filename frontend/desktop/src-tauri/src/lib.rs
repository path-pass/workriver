//! The desktop client (docs/design/next/client.md): one window that loads the page from the
//! daemon, with the terminal's pane docked at its bottom (decision 146). It carries the window,
//! the terminal (C2) and starting the service; the page does not know it exists.

mod action;
pub mod core;
pub mod login;
mod pane;
mod pipe;
pub mod pty;
pub mod single;
pub mod start;
mod webkit;
#[cfg(feature = "test-hooks")]
mod hooks;

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::ipc::Response;
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, RunEvent, Url, Webview, WebviewBuilder, WebviewUrl, WindowBuilder, WindowEvent};

use action::Effect;
pub use pane::{Frames, Pane, Rect, frames};
use start::{Shown, Signed, Why};


/// The window's label.
pub const WINDOW: &str = "main";
/// The daemon's page.
pub const PAGE: &str = "page";
/// The bundled view in the page's place while the daemon's page is not shown: `service` and
/// `page` are never both there.
pub const SERVICE: &str = "service";
/// The bundled terminal view, docked at the window's bottom.
pub const TERMINAL: &str = "terminal";
/// The bundled documents, each the one its view may hold.
const SERVICE_DOC: &str = "tauri://localhost/service.html";
const TERMINAL_DOC: &str = "tauri://localhost/terminal.html";
/// The daemon's sign-in path: the page goes there (a navigation of the top document) when its
/// session is refused, and the client, seeing it on the daemon's origin, signs it in again
/// (client.md 3). The only thing the page can cause in the client; nothing is read from it.
pub const SIGN_IN: &str = "/sign-in";
/// A navigation of the page that has not finished in this time has failed, and the client
/// asks `status` (wry gives no failure of its own) [two-way].
pub const NAVIGATION_WITHIN: Duration = Duration::from_secs(10);

/// The test build keeps its views' storage in memory: the system's web view keeps a window's
/// storage under the account's real Library whatever `HOME` says, and a test must leave
/// nothing there. A release keeps it, so that a window's session outlives the client.
const TEST_STORE: bool = cfg!(feature = "test-hooks");

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the page view's one waiter watches (client.md 3): one waiter per page view, which
/// ends when the view closes; navigations reset its one deadline and a sign-in is asked of it,
/// so a burst of navigations makes no threads and a burst of sign-ins one sign-in.
#[derive(Default)]
struct Watched {
    /// The generation of what the window shows: a new number each time the client decides to
    /// change it ([`decided`]). A waiter whose number is not this one ends, and a change queued
    /// for the main thread under another number is dropped (P3-1).
    view: u64,
    /// When the top document's own navigation under way has failed, if it has not finished.
    deadline: Option<Instant>,
    /// The page went to the sign-in path, and the sign-in page is the view's document.
    sign_in: bool,
    /// The top document's own navigation to the sign-in path was decided: the sign-in is asked
    /// once that navigation commits (the sign-in page is the document), not before (P2-3).
    sign_in_on_commit: bool,
    /// The address of the page view's document, as it last committed or finished loading: kept
    /// across generations while the view lives.
    at: Option<Url>,
    /// The client's own load that it found to change the fragment alone (`put`): its navigation
    /// sets no deadline.
    own: Option<Url>,
}

#[derive(Default)]
struct Watch {
    w: Mutex<Watched>,
    changed: Condvar,
}

/// What the waiter is to do.
enum Job {
    SignIn,
    Failed,
}

/// The client's state.
pub struct Client {
    /// The core, as last looked for; or why there is none. Looked for again by "Check again"
    /// while what was found may change.
    core: Mutex<Option<Result<core::Core, Why>>>,
    /// The client's log directory: each `serve` it starts writes a file of its own there.
    log: PathBuf,
    shown: Mutex<Shown>,
    /// The daemon's port while its page is shown.
    port: Mutex<Option<u16>>,
    /// The start of the daemon the client last signed in to by itself, and when.
    signed: Mutex<Option<Signed>>,
    /// Held while a start, a look or a sign-in runs: one at a time.
    busy: Mutex<()>,
    watch: Watch,
    pane: Mutex<Pane>,
    /// The height the pane opens at: the last one it was set open at, as it was (clamped).
    height: Mutex<f64>,
    /// The terminal's shell.
    ptys: pty::Ptys,
}

/// The height the pane first opens at.
pub const FIRST_HEIGHT: f64 = 320.0;
/// The menu item that opens and collapses the pane, and its key (client.md 2).
const MENU_TERMINAL: &str = "terminal";
const MENU_KEY: &str = "Ctrl+`";

/// The menu item's text in the system's first language the client has; the bundled documents'
/// dictionaries hold the same three.
fn menu_text() -> &'static str {
    let first = objc2_foundation::NSLocale::preferredLanguages().firstObject().map(|l| l.to_string()).unwrap_or_default();
    match first.split('-').next() {
        Some("zh") => "显示或收起终端",
        Some("ja") => "ターミナルを表示／畳む",
        _ => "Show or Collapse the Terminal",
    }
}

/// The menu: the system's usual one, with the terminal's item in its View menu.
fn menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let m = tauri::menu::Menu::default(app)?;
    let item = tauri::menu::MenuItem::with_id(app, MENU_TERMINAL, menu_text(), true, Some(MENU_KEY))?;
    let view = m.items()?.into_iter().filter_map(|i| i.as_submenu().cloned()).find(|s| s.text().is_ok_and(|t| t == "View"));
    match view {
        Some(v) => v.append(&item)?,
        None => m.append(&tauri::menu::Submenu::with_items(app, "View", true, &[&item])?)?,
    }
    Ok(m)
}

/// The menu item and its key: the pane opens at its height, or collapses, without the
/// document; the document is told what the pane now is.
pub fn toggle_pane(app: &AppHandle) -> tauri::Result<()> {
    let c = client(app);
    let next = match *lock(&c.pane) {
        Pane::Collapsed => Pane::Open(*lock(&c.height)),
        _ => Pane::Collapsed,
    };
    set_pane(app, next)?;
    if let Some(t) = app.get_webview(TERMINAL) {
        t.eval(format!("window.dispatchEvent(new CustomEvent('workriver-pane', {{ detail: {} }}))", pane_state(app)))?;
        // The test build never takes the focus from the user's own windows.
        if next != Pane::Collapsed && !TEST_STORE {
            t.set_focus()?;
        }
    }
    Ok(())
}

fn client(app: &AppHandle) -> Arc<Client> {
    Arc::clone(&app.state::<Arc<Client>>())
}

/// Says what happened, for the test build; nothing in a release.
fn tell(_v: Value) {
    #[cfg(feature = "test-hooks")]
    hooks::tell(_v);
}

/// The view in the page's place: the daemon's page, or the `service` view.
fn upper(app: &AppHandle) -> Option<Webview> {
    app.get_webview(PAGE).or_else(|| app.get_webview(SERVICE))
}

/// Sets the views' frames for the window's size and the pane.
pub fn arrange(app: &AppHandle) -> tauri::Result<()> {
    let Some(window) = app.get_window(WINDOW) else { return Ok(()) };
    let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
    let f = frames(size.width, size.height, *lock(&client(app).pane));
    for (view, r) in [(upper(app), f.page), (app.get_webview(TERMINAL), f.terminal)] {
        if let Some(v) = view {
            v.set_position(LogicalPosition::new(r.x, r.y))?;
            v.set_size(LogicalSize::new(r.w, r.h))?;
        }
    }
    Ok(())
}

/// Puts the pane at `pane` and the views where it says.
pub fn set_pane(app: &AppHandle, pane: Pane) -> tauri::Result<()> {
    *lock(&client(app).pane) = pane;
    arrange(app)
}

/// Opens the pane at `h` asked (the handle dragged, or a height given): at the height it has
/// once clamped to the window, which is the height it is remembered at (P3-4), so that it opens
/// again as it was seen, whatever the window became since.
pub fn open_at(app: &AppHandle, h: f64) -> tauri::Result<()> {
    let window = app.get_window(WINDOW).ok_or(tauri::Error::WindowNotFound)?;
    let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
    let had = frames(size.width, size.height, Pane::Open(h)).terminal.h;
    *lock(&client(app).height) = had;
    set_pane(app, Pane::Open(had))
}

/// The frame of the page's place now.
fn upper_frame(app: &AppHandle) -> tauri::Result<Rect> {
    let window = app.get_window(WINDOW).ok_or(tauri::Error::WindowNotFound)?;
    let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
    Ok(frames(size.width, size.height, *lock(&client(app).pane)).page)
}

/// Opens `url` in the system's browser when it is `http` or `https`; nothing else is opened.
/// Called only for a user's click on a link (client.md 2).
fn to_browser(url: &Url) {
    if !matches!(url.scheme(), "http" | "https") {
        tell(json!({"browser_refused": url.scheme()}));
        return;
    }
    #[cfg(feature = "test-hooks")]
    tell(json!({"browser": url.as_str()}));
    #[cfg(not(feature = "test-hooks"))]
    {
        let mut c = std::process::Command::new("/usr/bin/open");
        c.arg(url.as_str()).env_clear().env("PATH", "/usr/bin:/bin").stdin(std::process::Stdio::null());
        if let Err(e) = core::spawn_reaped(&mut c, "open-wait") {
            eprintln!("the browser was not opened: {e}");
        }
    }
}

/// A navigation that would leave the page view (another origin, or a new window): it is never
/// followed in the client; it opens in the system's browser only when the user clicked a link
/// of the top document. Anything else (a script's, a redirect's, a frame's) is refused and
/// nothing is opened.
fn leave(url: &Url, facts: Option<action::Facts>) {
    if action::may_cause(facts, Effect::Browser) {
        to_browser(url);
    } else {
        tell(json!({"browser_denied": url.as_str(), "facts": format!("{facts:?}")}));
    }
}

/// A bundled view stays on its one document: any other navigation is refused, and it opens no
/// window.
fn bundled(label: &str, doc: &'static str) -> WebviewBuilder<tauri::Wry> {
    let path = doc.trim_start_matches("tauri://localhost/");
    WebviewBuilder::new(label, WebviewUrl::App(path.into())).incognito(TEST_STORE).on_navigation(move |url| url.as_str() == doc).on_new_window(|_, _| NewWindowResponse::Deny)
}

/// What a navigation of the page view may do (client.md 3, the sign-in path): stay on the
/// daemon's origin, or [`leave`]. On the origin, only the top document's own navigation counts,
/// as WebKit tells it ([`action::may`]): to exactly the sign-in path (no query, no fragment) it
/// asks for a sign-in; any other that is not a change of the fragment alone sets the deadline by
/// which it must finish. A frame's navigation causes nothing; when WebKit does not say every
/// fact, nothing does (it still loads: it is on the daemon's origin).
fn page_navigation(app: &AppHandle, url: &Url) -> bool {
    let facts = action::now();
    tell(json!({"navigation": without_fragment(url)}));
    let c = client(app);
    let own = lock(&c.watch.w).own.take();
    let Some(port) = *lock(&c.port) else { return false };
    if !core::on_daemons_origin(url, port) || facts.is_some_and(|f| f.new_window) {
        leave(url, facts);
        return false;
    }
    let Some(f) = facts.filter(|_| action::may_cause(facts, Effect::Watched)) else {
        tell(json!({"frame_navigation": url.as_str(), "facts": format!("{facts:?}")}));
        return true;
    };
    let mut w = lock(&c.watch.w);
    // A change of the fragment alone stays in the document and finishes nothing: one of the
    // document last committed or loaded, or the client's own that it found to be one (`put`).
    let same_document = url.fragment().is_some() && (own.as_ref() == Some(url) || w.at.as_ref().is_some_and(|at| without_fragment(at) == without_fragment(url)));
    if !same_document {
        w.deadline = Some(Instant::now() + NAVIGATION_WITHIN);
        // A navigation decided after the sign-in path's replaces it: no sign-in at its commit.
        w.sign_in_on_commit = false;
    }
    if url.path() == SIGN_IN && url.query().is_none() && url.fragment().is_none() {
        tell(json!({"sign_in_path": true, "user": f.user}));
        w.sign_in_on_commit = true;
    }
    c.watch.changed.notify_all();
    true
}

/// The page view's top document committed at `url` (WebKit's commit, wry's `Started`): it is
/// the view's document from now on; when it is the sign-in page that the top document's own
/// navigation went to, the sign-in is asked now (P2-3).
fn page_committed(app: &AppHandle, url: &Url) {
    let c = client(app);
    let port = *lock(&c.port);
    let mut w = lock(&c.watch.w);
    w.at = Some(url.clone());
    let to_sign_in = port.is_some_and(|port| core::on_daemons_origin(url, port)) && url.path() == SIGN_IN && url.query().is_none() && url.fragment().is_none();
    if std::mem::take(&mut w.sign_in_on_commit) && to_sign_in {
        tell(json!({"sign_in_committed": true}));
        w.sign_in = true;
        c.watch.changed.notify_all();
    }
}

fn without_fragment(u: &Url) -> String {
    let mut u = u.clone();
    u.set_fragment(None);
    u.into()
}

/// The page view `view`'s one waiter: it waits for a sign-in asked or a deadline passed, then
/// signs the page in again by itself ([`start::again`]) when the view is still the one shown,
/// checked again once it holds the right to change the window. It ends when the view closes or
/// is replaced.
fn waiter(app: AppHandle, view: u64) {
    let c = client(&app);
    loop {
        let job = {
            let mut w = lock(&c.watch.w);
            loop {
                if w.view != view {
                    return;
                }
                if w.sign_in {
                    w.sign_in = false;
                    w.deadline = None;
                    break Job::SignIn;
                }
                match w.deadline {
                    Some(d) if Instant::now() >= d => {
                        w.deadline = None;
                        break Job::Failed;
                    }
                    Some(d) => w = c.watch.changed.wait_timeout(w, d.saturating_duration_since(Instant::now())).unwrap_or_else(PoisonError::into_inner).0,
                    None => w = c.watch.changed.wait(w).unwrap_or_else(PoisonError::into_inner),
                }
            }
        };
        let _busy = lock(&c.busy);
        if lock(&c.watch.w).view != view || lock(&c.port).is_none() {
            return;
        }
        if let Job::Failed = job {
            tell(json!({"navigation_failed": view}));
        }
        let Some(Ok(core)) = lock(&c.core).clone() else { return };
        let shown = start::again(&core, &mut lock(&c.signed), Instant::now());
        show(&app, shown, Some(view));
    }
}

/// The client decided to change what the window shows, on the waiter of generation `from`
/// (`None`: the user's act or the client's start, which always counts): a new generation, which
/// ends the waiter and drops every change queued under an older one; or `None` when `from` is no
/// longer the generation shown, and the decision is dropped (P3-1).
fn decided(w: &mut Watched, from: Option<u64>) -> Option<u64> {
    if from.is_some_and(|g| g != w.view) {
        return None;
    }
    *w = Watched { view: w.view + 1, at: w.at.take(), ..Watched::default() };
    Some(w.view)
}

/// Starts the waiter of the page view of generation `view`; the one before it ended when that
/// generation was decided.
fn start_waiter(app: &AppHandle, view: u64) {
    let a = app.clone();
    if let Err(e) = std::thread::Builder::new().name("page-waiter".into()).spawn(move || waiter(a, view)) {
        eprintln!("the page's waiter cannot start ({e}): a refused sign-in or a failed navigation will not be seen");
    }
}

/// Shows `shown`, decided by the waiter of generation `from` (`None`: by the user's act or the
/// client's start): the daemon's page (the `service` view closed), or the `service` view (the
/// page closed) made anew, so that its document asks what to say. The decision takes a new
/// generation at once (a waiter's that is no longer current is dropped here), and the main
/// thread applies it only while that generation is still the last decided.
fn show(app: &AppHandle, shown: Shown, from: Option<u64>) {
    let c = client(app);
    let generation = {
        let mut w = lock(&c.watch.w);
        let g = decided(&mut w, from);
        c.watch.changed.notify_all();
        g
    };
    let Some(generation) = generation else {
        tell(json!({"dropped": kind(&shown), "from": from}));
        return;
    };
    *lock(&c.shown) = shown.clone();
    let a = app.clone();
    let r = app.run_on_main_thread(move || {
        if let Err(e) = put(&a, shown, generation) {
            eprintln!("the window could not be changed: {e}");
        }
    });
    if let Err(e) = r {
        eprintln!("the window could not be changed: {e}");
    }
}

/// What `shown` is, without its address (which carries a sign-in code).
fn kind(shown: &Shown) -> &'static str {
    match shown {
        Shown::Page { .. } => "page",
        Shown::Service(_) => "service",
    }
}

fn put(app: &AppHandle, shown: Shown, generation: u64) -> tauri::Result<()> {
    let c = client(app);
    if lock(&c.watch.w).view != generation {
        tell(json!({"dropped": kind(&shown), "generation": generation}));
        return Ok(());
    }
    let window = app.get_window(WINDOW).ok_or(tauri::Error::WindowNotFound)?;
    let r = upper_frame(app)?;
    match shown {
        Shown::Page { address, port } => {
            *lock(&c.port) = Some(port);
            let url = Url::parse(&address).map_err(tauri::Error::InvalidUrl)?;
            tell(json!({"shown": "page", "port": port}));
            if let Some(s) = app.get_webview(SERVICE) {
                s.close()?;
            }
            // The client's own load: it has its deadline whatever the page's navigations say
            // (a failed load is seen even when WebKit says nothing of them), and its waiter;
            // but a load that changes the fragment alone of the view's document loads no
            // document and would never meet one: the page takes the code there itself.
            let same = app.get_webview(PAGE).is_some_and(|p| {
                let w = lock(&c.watch.w);
                [p.url().ok(), w.at.clone()].iter().flatten().any(|u| without_fragment(u) == without_fragment(&url))
            });
            {
                let mut w = lock(&c.watch.w);
                if same {
                    w.own = Some(url.clone());
                } else {
                    w.deadline = Some(Instant::now() + NAVIGATION_WITHIN);
                }
            }
            if same {
                tell(json!({"same_document": true}));
            }
            start_waiter(app, generation);
            match app.get_webview(PAGE) {
                Some(p) => p.navigate(url)?,
                None => {
                    if !action::installed() {
                        eprintln!("what WebKit says of a navigation cannot be read: the page can cause nothing in the client");
                    }
                    let (nav, load) = (app.clone(), app.clone());
                    let mut b = WebviewBuilder::new(PAGE, WebviewUrl::External(url)).incognito(TEST_STORE);
                    // On the main thread here (`put`): the configuration is always made.
                    if let Some(config) = webkit::page_configuration(TEST_STORE) {
                        b = b.with_webview_configuration(config);
                    }
                    let b = b
                        .on_navigation(move |u| page_navigation(&nav, u))
                        .on_new_window(|u, _| {
                            leave(&u, action::now());
                            NewWindowResponse::Deny
                        })
                        .on_page_load(move |_, p| {
                            // WebKit reports the top document's loads alone.
                            if p.event() == PageLoadEvent::Started {
                                page_committed(&load, p.url());
                            }
                            if p.event() == PageLoadEvent::Finished {
                                let c = client(&load);
                                let mut w = lock(&c.watch.w);
                                w.deadline = None;
                                w.at = Some(p.url().clone());
                                tell(json!({"page_loaded": p.url().path()}));
                            }
                        });
                    window.add_child(b, LogicalPosition::new(r.x, r.y), LogicalSize::new(r.w, r.h))?;
                }
            }
        }
        Shown::Service(why) => {
            *lock(&c.port) = None;
            lock(&c.watch.w).at = None;
            tell(json!({"shown": "service", "why": why}));
            if let Some(p) = app.get_webview(PAGE) {
                p.close()?;
            }
            if let Some(s) = app.get_webview(SERVICE) {
                s.close()?;
            }
            window.add_child(bundled(SERVICE, SERVICE_DOC), LogicalPosition::new(r.x, r.y), LogicalSize::new(r.w, r.h))?;
        }
    }
    arrange(app)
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

/// Whether the caller is the bundled `service` document in the view `service`.
fn from_service(w: &Webview, command: &str) -> Result<(), String> {
    from(w, SERVICE, SERVICE_DOC, command)
}

/// Whether the caller is the bundled `terminal` document in the view `terminal`.
fn from_terminal(w: &Webview, command: &str) -> Result<(), String> {
    from(w, TERMINAL, TERMINAL_DOC, command)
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
/// before it is no caller (P2-2).
#[tauri::command]
fn pty_open(webview: Webview, cols: u16, rows: u16) -> Result<u64, String> {
    from_terminal(&webview, "pty_open")?;
    let home = home().ok_or("the account's home is not known")?;
    let app = webview.app_handle().clone();
    let n = client(&app).ptys.ask();
    tauri::async_runtime::spawn_blocking(move || match client(&app).ptys.open(n, &core::own_env(), &home, pty::Cells { cols, rows }) {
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
/// it is drawn (P2-7). Empty at its end; refused when it has none (it did not start).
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
        ("collapsed", _) => set_pane(app, Pane::Collapsed),
        ("max", _) => set_pane(app, Pane::Max),
        ("open", Some(h)) if h.is_finite() => open_at(app, h),
        ("open", None) => set_pane(app, Pane::Open(*lock(&c.height))),
        _ => return Err("no such pane".into()),
    }
    .map_err(|e| e.to_string())?;
    Ok(pane_state(app))
}

/// The pane as it is: its kind and the terminal view's height.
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
    json!({"pane": kind, "height": h})
}

/// What the `service` document shows: why, and the core's executable when it was found.
fn state(c: &Client) -> Value {
    let why = match &*lock(&c.shown) {
        Shown::Service(w) => w.clone(),
        Shown::Page { .. } => Why::Looking,
    };
    let exe = match &*lock(&c.core) {
        Some(Ok(core)) => Some(core.exe.display().to_string()),
        _ => None,
    };
    json!({"why": why, "exe": exe})
}

/// The `service` document asks what to say; with `again`, the client looks again first
/// (`status`, and `open` when a daemon serves). Nothing is started.
#[tauri::command]
async fn service_state(webview: Webview, again: bool) -> Result<Value, String> {
    from_service(&webview, "service_state")?;
    let app = webview.app_handle().clone();
    let c = client(&app);
    if again {
        let a = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let c = client(&a);
            let Ok(_busy) = c.busy.try_lock() else { return };
            let shown = match found(&c) {
                Ok(core) => start::look(&core, Instant::now() + start::LOOK_WITHIN),
                Err(why) => Shown::Service(why),
            };
            show(&a, shown, None);
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    Ok(state(&c))
}

/// "Start the service" (client.md 3): `serve`, then `status` until the start ends, within its
/// limit. Only the `service` document's button calls it.
#[tauri::command]
async fn service_start(webview: Webview) -> Result<Value, String> {
    from_service(&webview, "service_start")?;
    let app = webview.app_handle().clone();
    let a = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let c = client(&a);
        let Ok(_busy) = c.busy.try_lock() else { return Err("busy".to_string()) };
        let Some(Ok(core)) = lock(&c.core).clone() else { return Err("no core".to_string()) };
        let shown = start::start(&core, &c.log, start::START_WITHIN, start::ASK_EVERY);
        show(&a, shown, None);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(state(&client(&app)))
}

/// The window: the `service` view in the page's place until the client knows more, and the
/// terminal's pane below.
fn compose(app: &AppHandle) -> tauri::Result<()> {
    // The test build's window never takes the focus from the user's own (it runs on their
    // screen while they work); a release's does.
    let window = WindowBuilder::new(app, WINDOW).title("workriver").inner_size(1200.0, 800.0).min_inner_size(480.0, 320.0).focused(!TEST_STORE).build()?;
    let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
    let f = frames(size.width, size.height, Pane::Collapsed);
    window.add_child(bundled(SERVICE, SERVICE_DOC), LogicalPosition::new(f.page.x, f.page.y), LogicalSize::new(f.page.w, f.page.h))?;
    // A document loaded anew in the terminal view (a reload) ends the shell the one before had,
    // and starts collapsed, as the document does: nothing reaches a shell but the document that
    // opened it.
    let reload = app.clone();
    let terminal = bundled(TERMINAL, TERMINAL_DOC).on_page_load(move |_, p| {
        if p.event() != PageLoadEvent::Started {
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
    window.add_child(terminal, LogicalPosition::new(f.terminal.x, f.terminal.y), LogicalSize::new(f.terminal.w, f.terminal.h))?;
    // The test build can leave the wrappers out, as another wry would (P2-1): the page must
    // still load, and cause nothing.
    #[cfg(feature = "test-hooks")]
    let wrap = std::env::var_os("WR_TEST_WRAPPERS").is_none_or(|v| v != "off");
    #[cfg(not(feature = "test-hooks"))]
    let wrap = true;
    if let Some(t) = app.get_webview(TERMINAL).filter(|_| wrap) {
        t.with_webview(|w| {
            // SAFETY: wry's live view, on the main thread, where `with_webview` runs this.
            if let Err(e) = unsafe { action::install(w.inner()) } {
                eprintln!("what WebKit says of a navigation cannot be read ({e}): the page can cause nothing in the client");
            }
        })?;
    }
    let handle = app.clone();
    window.on_window_event(move |e| {
        if let WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } = e {
            let _ = arrange(&handle);
        }
    });
    Ok(())
}

/// The core found again (a core installed, upgraded or removed since, a login shell mended):
/// what "Check again" and the client's start look for; only an agent's shell, which is the
/// client's own environment, is not looked at again. Each command checks the core again too
/// (`core::Core::checked`). The caller holds `busy`.
fn found(c: &Client) -> Result<core::Core, Why> {
    let cached = lock(&c.core).clone();
    match cached {
        Some(Err(why)) if !why.may_change() => Err(why),
        _ => {
            let own = core::own_env();
            let home = login::get(&own, "HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"));
            let f = start::find(&own, &home);
            *lock(&c.core) = Some(f.clone());
            f
        }
    }
}

/// Finds the core and looks, on a thread of its own: what the client does at its start.
fn begin(app: &AppHandle) -> tauri::Result<()> {
    let a = app.clone();
    std::thread::Builder::new().name("begin".into()).spawn(move || {
        let c = client(&a);
        let _busy = lock(&c.busy);
        let shown = match found(&c) {
            Ok(core) => start::look(&core, Instant::now() + start::LOOK_WITHIN),
            Err(why) => Shown::Service(why),
        };
        show(&a, shown, None);
    })?;
    Ok(())
}

/// Brings the window forward: what a second start of the client does, and nothing else.
fn raise(app: &AppHandle) {
    tell(json!({"raised": true}));
    if let Some(w) = app.get_window(WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        // The test build tells it and takes no focus.
        if !TEST_STORE {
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

/// Runs the client until it is quit. Quitting stops nothing but the client: the daemon a
/// `serve` started runs in a session of its own. A second start of the client brings the first
/// one's window forward and ends (single.rs).
pub fn run() {
    let Some(home) = home() else {
        eprintln!("the account's home is not known");
        std::process::exit(1);
    };
    let held = match single::claim(&single::dir(&home)) {
        Ok(single::Start::First(h)) => h,
        Ok(single::Start::Second) => std::process::exit(0),
        Err(e) => {
            eprintln!("the client does not start: {e}");
            std::process::exit(1);
        }
    };
    tauri::Builder::default()
        .menu(menu)
        .on_menu_event(|app, e| {
            if e.id() == MENU_TERMINAL
                && let Err(e) = toggle_pane(app)
            {
                eprintln!("the pane could not be changed: {e}");
            }
        })
        .invoke_handler(tauri::generate_handler![service_state, service_start, pty_open, pty_read, pty_write, pty_resize, pty_close, pane_set])
        .setup(move |app| {
            // The test build is no application of the Dock and is never made the active one.
            #[cfg(feature = "test-hooks")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let logs = app.path().app_log_dir()?;
            app.manage(Arc::new(Client {
                core: Mutex::new(None),
                log: logs,
                shown: Mutex::new(Shown::Service(Why::Looking)),
                port: Mutex::new(None),
                signed: Mutex::new(None),
                busy: Mutex::new(()),
                watch: Watch::default(),
                pane: Mutex::new(Pane::Collapsed),
                height: Mutex::new(FIRST_HEIGHT),
                ptys: pty::Ptys::default(),
            }));
            compose(app.handle())?;
            let h = app.handle().clone();
            held.listen(move || {
                let a = h.clone();
                let _ = h.run_on_main_thread(move || raise(&a));
            })?;
            app.manage(held);
            #[cfg(feature = "test-hooks")]
            hooks::listen(app.handle().clone());
            begin(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the client could not run")
        .run(|app, e| {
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
        assert!(is_document(SERVICE, u(SERVICE_DOC).as_ref(), SERVICE, SERVICE_DOC));
        for (label, url) in [
            (PAGE, TERMINAL_DOC),
            (SERVICE, TERMINAL_DOC),
            (TERMINAL, SERVICE_DOC),
            (TERMINAL, "tauri://localhost/terminal.html?x"),
            (TERMINAL, "tauri://localhost/terminal.html#x"),
            (TERMINAL, "tauri://localhost/other.html"),
            (TERMINAL, "http://127.0.0.1:47820/terminal.html"),
            (TERMINAL, "tauri://evil/terminal.html"),
        ] {
            assert!(!is_document(label, u(url).as_ref(), TERMINAL, TERMINAL_DOC), "{label} at {url}");
        }
        assert!(!is_document(TERMINAL, None, TERMINAL, TERMINAL_DOC), "an address not known is no document");
    }

    /// A change decided later drops one queued before it; a waiter's decision made under a
    /// generation that is no longer shown is dropped at once (P3-1).
    #[test]
    fn a_result_of_an_older_generation_is_dropped() {
        let mut w = Watched::default();
        let page = decided(&mut w, None).unwrap();
        // The page's waiter decides a sign-in (its result queued), then the user's look decides
        // the service view before the main thread applies the first.
        let signed = decided(&mut w, Some(page)).unwrap();
        let service = decided(&mut w, None).unwrap();
        assert!(signed != w.view && service == w.view, "only the last decided is applied");
        // A second notification of the old waiter, pending before the close: dropped.
        assert_eq!(decided(&mut w, Some(page)), None);
        assert_eq!(decided(&mut w, Some(signed)), None);
        assert_eq!(w.view, service);
    }
}
