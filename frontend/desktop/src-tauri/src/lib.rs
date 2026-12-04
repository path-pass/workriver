//! The desktop client (docs/design/next/client.md): one window that loads the page from the
//! daemon, with the terminal's pane docked at its bottom (decision 146). It carries the window,
//! the terminal (C2) and starting the service; the page does not know it exists.

pub mod core;
pub mod login;
mod pane;
pub mod start;
#[cfg(feature = "test-hooks")]
mod hooks;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Url, Webview, WebviewBuilder, WebviewUrl, WindowBuilder, WindowEvent};

pub use pane::{Frames, Pane, Rect, frames};
use start::{Shown, Why};

use crate::core::Core;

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

/// The page view's last navigation: whether one is under way and has not finished.
#[derive(Default)]
struct Navigation {
    generation: u64,
    pending: bool,
    /// The address the page view last finished loading.
    at: Option<Url>,
}

/// The client's state.
pub struct Client {
    /// The core, found once at the start; or why there is none.
    core: OnceLock<Result<Core, Why>>,
    /// Where a `serve` the client starts writes its output.
    log: PathBuf,
    shown: Mutex<Shown>,
    /// The daemon's port while its page is shown.
    port: Mutex<Option<u16>>,
    /// When the client last signed the page in by itself.
    last_again: Mutex<Option<Instant>>,
    /// Held while a start or a look runs: one at a time.
    busy: Mutex<()>,
    navigation: Mutex<Navigation>,
    pane: Mutex<Pane>,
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

/// The frame of the page's place now.
fn upper_frame(app: &AppHandle) -> tauri::Result<Rect> {
    let window = app.get_window(WINDOW).ok_or(tauri::Error::WindowNotFound)?;
    let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
    Ok(frames(size.width, size.height, *lock(&client(app).pane)).page)
}

/// Opens `url` in the system's browser when it is `http` or `https`; nothing else is opened.
fn to_browser(url: &Url) {
    if !matches!(url.scheme(), "http" | "https") {
        tell(json!({"browser_refused": url.scheme()}));
        return;
    }
    #[cfg(feature = "test-hooks")]
    tell(json!({"browser": url.as_str()}));
    #[cfg(not(feature = "test-hooks"))]
    {
        let _ = std::process::Command::new("/usr/bin/open").arg(url.as_str()).env_clear().env("PATH", "/usr/bin:/bin").stdin(std::process::Stdio::null()).spawn().map(|mut c| std::thread::spawn(move || c.wait()));
    }
}

/// A bundled view stays on its one document: any other navigation is refused, and it opens no
/// window.
fn bundled(label: &str, doc: &'static str) -> WebviewBuilder<tauri::Wry> {
    let path = doc.trim_start_matches("tauri://localhost/");
    WebviewBuilder::new(label, WebviewUrl::App(path.into())).incognito(TEST_STORE).on_navigation(move |url| url.as_str() == doc).on_new_window(|_, _| NewWindowResponse::Deny)
}

/// What a navigation of the page view may do: stay on the daemon's origin; a link elsewhere
/// opens in the system's browser and the view stays. On the origin, the sign-in path makes the
/// client sign the page in again, and a navigation that does not finish in time makes it ask.
fn page_navigation(app: &AppHandle, url: &Url) -> bool {
    let c = client(app);
    let Some(port) = *lock(&c.port) else { return false };
    if !core::on_daemons_origin(url, port) {
        to_browser(url);
        return false;
    }
    let generation = {
        let mut n = lock(&c.navigation);
        // A change of the fragment alone stays in the document and finishes nothing.
        let same_document = url.fragment().is_some() && n.at.as_ref().is_some_and(|at| without_fragment(at) == without_fragment(url));
        if same_document {
            None
        } else {
            n.generation += 1;
            n.pending = true;
            Some(n.generation)
        }
    };
    if let Some(g) = generation {
        let a = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(NAVIGATION_WITHIN);
            let c = client(&a);
            let failed = {
                let n = lock(&c.navigation);
                n.pending && n.generation == g
            };
            if failed {
                tell(json!({"navigation_failed": g}));
                again(&a);
            }
        });
    }
    if url.path() == SIGN_IN {
        tell(json!({"sign_in_path": true}));
        let a = app.clone();
        std::thread::spawn(move || again(&a));
    }
    true
}

fn without_fragment(u: &Url) -> String {
    let mut u = u.clone();
    u.set_fragment(None);
    u.into()
}

/// Signs the page in again by itself ([`start::again`]), and shows what came of it.
fn again(app: &AppHandle) {
    let c = client(app);
    let Some(Ok(core)) = c.core.get() else { return };
    let Ok(_busy) = c.busy.try_lock() else { return };
    let shown = start::again(core, &mut lock(&c.last_again), Instant::now());
    show(app, shown);
}

/// Shows `shown`: the daemon's page (the `service` view closed), or the `service` view (the
/// page closed) made anew, so that its document asks what to say.
fn show(app: &AppHandle, shown: Shown) {
    let c = client(app);
    *lock(&c.shown) = shown.clone();
    let a = app.clone();
    let r = app.run_on_main_thread(move || {
        if let Err(e) = put(&a, shown) {
            eprintln!("the window could not be changed: {e}");
        }
    });
    if let Err(e) = r {
        eprintln!("the window could not be changed: {e}");
    }
}

fn put(app: &AppHandle, shown: Shown) -> tauri::Result<()> {
    let c = client(app);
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
            match app.get_webview(PAGE) {
                Some(p) => p.navigate(url)?,
                None => {
                    let (nav, load) = (app.clone(), app.clone());
                    let b = WebviewBuilder::new(PAGE, WebviewUrl::External(url))
                        .incognito(TEST_STORE)
                        .on_navigation(move |u| page_navigation(&nav, u))
                        .on_new_window(|u, _| {
                            to_browser(&u);
                            NewWindowResponse::Deny
                        })
                        .on_page_load(move |_, p| {
                            if p.event() == PageLoadEvent::Finished {
                                let c = client(&load);
                                let mut n = lock(&c.navigation);
                                n.pending = false;
                                n.at = Some(p.url().clone());
                                tell(json!({"page_loaded": p.url().path()}));
                            }
                        });
                    window.add_child(b, LogicalPosition::new(r.x, r.y), LogicalSize::new(r.w, r.h))?;
                }
            }
        }
        Shown::Service(why) => {
            *lock(&c.port) = None;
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

/// Whether the caller is the bundled `service` document in the view `service` (client.md 4,
/// check 2): its label, and its address that one document.
fn from_service(w: &Webview, command: &str) -> Result<(), String> {
    let ok = w.label() == SERVICE && w.url().is_ok_and(|u| u.as_str() == SERVICE_DOC);
    if ok {
        tell(json!({"arrived": command}));
        Ok(())
    } else {
        tell(json!({"refused": command, "label": w.label()}));
        Err("refused".into())
    }
}

/// What the `service` document shows: why, and the core's executable when it was found.
fn state(c: &Client) -> Value {
    let why = match &*lock(&c.shown) {
        Shown::Service(w) => w.clone(),
        Shown::Page { .. } => Why::Looking,
    };
    let exe = match c.core.get() {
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
            let Some(Ok(core)) = c.core.get() else { return };
            let Ok(_busy) = c.busy.try_lock() else { return };
            let shown = start::look(core);
            show(&a, shown);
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
        let Some(Ok(core)) = c.core.get() else { return Err("no core".to_string()) };
        let Ok(_busy) = c.busy.try_lock() else { return Err("busy".to_string()) };
        let shown = start::start(core, &c.log, start::START_WITHIN, start::ASK_EVERY);
        show(&a, shown);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(state(&client(&app)))
}

/// The window: the `service` view in the page's place until the client knows more, and the
/// terminal's pane below.
fn compose(app: &AppHandle) -> tauri::Result<()> {
    let window = WindowBuilder::new(app, WINDOW).title("workriver").inner_size(1200.0, 800.0).min_inner_size(480.0, 320.0).build()?;
    let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
    let f = frames(size.width, size.height, Pane::Collapsed);
    window.add_child(bundled(SERVICE, SERVICE_DOC), LogicalPosition::new(f.page.x, f.page.y), LogicalSize::new(f.page.w, f.page.h))?;
    window.add_child(bundled(TERMINAL, TERMINAL_DOC), LogicalPosition::new(f.terminal.x, f.terminal.y), LogicalSize::new(f.terminal.w, f.terminal.h))?;
    let handle = app.clone();
    window.on_window_event(move |e| {
        if let WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } = e {
            let _ = arrange(&handle);
        }
    });
    Ok(())
}

/// Finds the core and looks, on a thread of its own: what the client does at its start.
fn begin(app: &AppHandle) {
    let a = app.clone();
    std::thread::spawn(move || {
        let c = client(&a);
        let own = core::own_env();
        let home = login::get(&own, "HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"));
        let found = c.core.get_or_init(|| start::find(&own, &home));
        let shown = match found {
            Ok(core) => {
                let _busy = lock(&c.busy);
                start::look(core)
            }
            Err(why) => Shown::Service(why.clone()),
        };
        show(&a, shown);
    });
}

/// Brings the window forward: what a second start of the client does, and nothing else.
fn raise(app: &AppHandle) {
    tell(json!({"raised": true}));
    if let Some(w) = app.get_window(WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Runs the client until it is quit. Quitting stops nothing but the client: the daemon a
/// `serve` started runs in a session of its own.
pub fn run() {
    tauri::Builder::default()
        // Its arguments and directory are not read (client.md 2).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| raise(app)))
        .invoke_handler(tauri::generate_handler![service_state, service_start])
        .setup(|app| {
            let logs = app.path().app_log_dir()?;
            app.manage(Arc::new(Client {
                core: OnceLock::new(),
                log: start::serve_log(logs),
                shown: Mutex::new(Shown::Service(Why::Looking)),
                port: Mutex::new(None),
                last_again: Mutex::new(None),
                busy: Mutex::new(()),
                navigation: Mutex::new(Navigation::default()),
                pane: Mutex::new(Pane::Collapsed),
            }));
            compose(app.handle())?;
            #[cfg(feature = "test-hooks")]
            hooks::listen(app.handle().clone());
            begin(app.handle());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the client could not run");
}
