//! The desktop client (docs/design/next/client.md): one window that loads the page from the
//! daemon, with the terminal's pane docked at its bottom (decision 146).

mod pane;
#[cfg(feature = "test-hooks")]
mod hooks;

use std::sync::Mutex;

use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewBuilder, WebviewUrl, WindowBuilder, WindowEvent};

pub use pane::{Frames, Pane, Rect, frames};

/// The window's label.
pub const WINDOW: &str = "main";
/// The bundled view in the page's place while the daemon's page is not shown.
pub const SERVICE: &str = "service";
/// The bundled terminal view, docked at the window's bottom.
pub const TERMINAL: &str = "terminal";

/// What the window holds: where the pane is.
pub struct Layout {
    pub pane: Mutex<Pane>,
}

/// Sets the views' frames for the window's size and the pane.
pub fn arrange(app: &AppHandle) -> tauri::Result<()> {
    let Some(window) = app.get_window(WINDOW) else { return Ok(()) };
    let scale = window.scale_factor()?;
    let size = window.inner_size()?.to_logical::<f64>(scale);
    let pane = *app.state::<Layout>().pane.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let f = frames(size.width, size.height, pane);
    for (label, r) in [(SERVICE, f.page), (TERMINAL, f.terminal)] {
        if let Some(v) = app.get_webview(label) {
            v.set_position(LogicalPosition::new(r.x, r.y))?;
            v.set_size(LogicalSize::new(r.w, r.h))?;
        }
    }
    Ok(())
}

/// Puts the pane at `pane` and the views where it says.
pub fn set_pane(app: &AppHandle, pane: Pane) -> tauri::Result<()> {
    *app.state::<Layout>().pane.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = pane;
    arrange(app)
}

/// The window, with the `service` view above and the terminal's pane below.
fn compose(app: &AppHandle) -> tauri::Result<()> {
    app.manage(Layout { pane: Mutex::new(Pane::Collapsed) });
    let window = WindowBuilder::new(app, WINDOW).title("workriver").inner_size(1200.0, 800.0).min_inner_size(480.0, 320.0).build()?;
    let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
    let f = frames(size.width, size.height, Pane::Collapsed);
    window.add_child(WebviewBuilder::new(SERVICE, WebviewUrl::App("service.html".into())), LogicalPosition::new(f.page.x, f.page.y), LogicalSize::new(f.page.w, f.page.h))?;
    window.add_child(WebviewBuilder::new(TERMINAL, WebviewUrl::App("terminal.html".into())), LogicalPosition::new(f.terminal.x, f.terminal.y), LogicalSize::new(f.terminal.w, f.terminal.h))?;
    let handle = app.clone();
    window.on_window_event(move |e| {
        if let WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } = e {
            let _ = arrange(&handle);
        }
    });
    Ok(())
}

/// Brings the window forward: what a second start of the client does, and nothing else.
fn raise(app: &AppHandle) {
    if let Some(w) = app.get_window(WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Runs the client until it is quit.
pub fn run() {
    tauri::Builder::default()
        // Its arguments and directory are not read (client.md 2).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| raise(app)))
        .setup(|app| {
            compose(app.handle())?;
            #[cfg(feature = "test-hooks")]
            hooks::listen(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the client could not run");
}
