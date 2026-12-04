//! The client's test build (client.md 4, "How these are tested"): macOS has no WebDriver for
//! its web view, so a test drives the client through standard input, one JSON object a line,
//! and reads what happened on standard output, one JSON object a line. No release has it.
//!
//! - `{"eval": "<view>", "js": "<script>"}`: the script's value, `{"evaled": "<view>", "value": …}`.
//! - `{"pane": <height> | null}`: the pane open at that height, or collapsed.
//! - `{"size": [<width>, <height>]}`: the window's inner size, in logical pixels.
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
            } else if asked["quit"].as_bool() == Some(true) {
                app.exit(0);
            }
        }
    });
}
