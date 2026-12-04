//! The client's test build (client.md 4, "How these are tested"): macOS has no WebDriver for
//! its web view, so a test drives the client through standard input, one JSON object a line,
//! and reads what happened on standard output, one JSON object a line. No release has it.
//!
//! - `{"eval": "<view>", "js": "<script>"}`: the script's value, `{"evaled": "<view>", "value": …}`.
//! - `{"pane": <height> | null}`: the pane open at that height, or collapsed.
//! - `{"size": [<width>, <height>]}`: the window's inner size, in logical pixels.
//! - `{"click": "<view>", "at": [<x>, <y>]}`: a click of the left button at that point of the
//!   view's document (CSS pixels from its top left), sent to the window through AppKit.
//! - `{"quit": true}`: the client quits as its menu's Quit does.

use std::io::{BufRead, Write};

use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use crate::{Pane, set_pane};

/// Writes one line of what happened.
pub fn tell(v: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

/// Reads the test's lines on a thread of their own until standard input ends.
pub fn listen(app: AppHandle) {
    tell(json!({"ready": std::process::id()}));
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let Ok(asked) = serde_json::from_str::<Value>(&line) else {
                tell(json!({"error": "not JSON", "line": line}));
                continue;
            };
            if let Some(label) = asked["eval"].as_str() {
                let label = label.to_string();
                match app.get_webview(&label) {
                    Some(v) => {
                        let l = label.clone();
                        let js = asked["js"].as_str().unwrap_or("null").to_string();
                        if let Err(e) = v.eval_with_callback(js, move |value| tell(json!({"evaled": l, "value": serde_json::from_str::<Value>(&value).unwrap_or(Value::String(value))}))) {
                            tell(json!({"evaled": label, "error": e.to_string()}));
                        }
                    }
                    None => tell(json!({"evaled": label, "error": "no such view"})),
                }
            } else if asked.get("pane").is_some() {
                let pane = asked["pane"].as_f64().map_or(Pane::Collapsed, Pane::Open);
                let a = app.clone();
                let _ = app.run_on_main_thread(move || {
                    let r = set_pane(&a, pane);
                    tell(json!({"pane": format!("{pane:?}"), "ok": r.is_ok()}));
                });
            } else if let Some([w, h]) = asked["size"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
                let r = app.get_window(crate::WINDOW).map(|win| win.set_size(tauri::LogicalSize::new(*w, *h)));
                tell(json!({"size": [w, h], "ok": matches!(r, Some(Ok(())))}));
            } else if let Some(label) = asked["click"].as_str() {
                let at = asked["at"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).unwrap_or_default();
                let label = label.to_string();
                match (app.get_webview(&label), at.as_slice()) {
                    (Some(v), [x, y]) => {
                        let (x, y) = (*x, *y);
                        let r = v.with_webview(move |w| click(w, x, y));
                        tell(json!({"clicked": label, "ok": r.is_ok()}));
                    }
                    _ => tell(json!({"clicked": label, "error": "no such view or point"})),
                }
            } else if asked["quit"].as_bool() == Some(true) {
                app.exit(0);
            }
        }
    });
}

/// A click of the left button at (`x`, `y`) of the view's document, sent to its window as
/// AppKit sends a user's: a down and an up, at the window's point for it.
fn click(w: tauri::webview::PlatformWebview, x: f64, y: f64) {
    use objc2::rc::Retained;
    use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSView, NSWindow};
    use objc2_foundation::NSPoint;
    // SAFETY: the pointers are the live WKWebView and its window, on the main thread, where
    // `with_webview` runs this.
    unsafe {
        let view: Retained<NSView> = Retained::retain(w.inner().cast()).expect("the view");
        let window: Retained<NSWindow> = Retained::retain(w.ns_window().cast()).expect("the window");
        // The document starts below what the window's title bar covers of the view.
        let frame = view.frame();
        let inner: f64 = view.visibleRect().size.height;
        let covered = (frame.size.height - inner).max(0.0);
        let local = if view.isFlipped() { NSPoint::new(x, covered + y) } else { NSPoint::new(x, frame.size.height - covered - y) };
        let at = view.convertPoint_toView(local, None);
        for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
            let e = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(kind, at, NSEventModifierFlags::empty(), 0.0, window.windowNumber(), None, 0, 1, 1.0).expect("an event");
            window.sendEvent(&e);
        }
    }
}
