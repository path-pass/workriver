//! The client's test build (client.md 4, "How these are tested"): macOS has no WebDriver for
//! its web view, so a test drives the client through standard input, one JSON object a line,
//! and reads what happened on standard output, one JSON object a line. No release has it.
//!
//! - `{"eval": "<view>", "js": "<script>"}`: the script's value, `{"evaled": "<view>", "value": …}`.
//! - `{"pane": <height> | null | "max"}`: the pane open at that height, collapsed, or maximized.
//! - `{"frames": true}`: each view's frame as AppKit has it (`{"frames": {<view>: [x, y, w, h,
//!   the height the title bar leaves of it, hidden (1) or not (0)]}, "window": [w, h], "views": [<every view's label>], "windows": n, "title":
//!   <the window's title>}`, from the window's top left, in points).
//! - `{"ime": "<view>", "marked": [<text>…], "text": <text>}`: an input method's composition in
//!   the view, as AppKit gives it to the view: each marked text in turn, then the text committed.
//! - `{"keys": true}`: whose the window's keys are (`{"keys": "<view>"}`).
//! - `{"menu": "terminal" | "settings"}`: what that item of the menu (and its key) does.
//! - `{"ask": "<url>"}`: the client's own ask of an address (`{"ask": "<url>", "error": …}`).
//! - `{"end_process": "<view>"}`: the process that runs the view's document ends, as by a crash.
//! - `{"pasteboard": true}`: the system pasteboard's change count (never what it holds).
//! - `{"size": [<width>, <height>]}`: the window's inner size, in logical pixels.
//! - `{"click": "<view>", "at": [<x>, <y>]}`: a click of the left button at that point of the
//!   view's document (CSS pixels from its top left), as AppKit's own events.
//! - `{"drag": "<view>", "from": [<x>, <y>], "to": [<x>, <y>]}`: the user's drag of what is at the
//!   first point of the view's document to the second (`{"dragged": "<view>", "began": <whether the
//!   page let it be dragged>, "over": <what would be done with it there, AppKit's bits, 0 nothing>,
//!   "taken": <whether it was>}`; src/hooks/drag.rs).
//! - `{"drop": "<view>", "by": [[<x>, <y>], …], "file": "<path>" | "link": "<url>" | "text": "<text>"}`:
//!   what is dragged from another application is moved by these points and let go at the last
//!   (`{"dropped": "<view>", "over": …, "taken": …}`).
//! - `{"screen_time": "<view>"}`: whether WebKit installed its Screen Time controller in the
//!   view (`{"screen_time": "<view>", "installed": true | false | null}`, null when WebKit does
//!   not say).
//! - `{"notify_answer": true | false}`: the user's answer to macOS's question whether the client may
//!   notify, once the client asked it (`{"notify": "ask"}`).
//! - `{"notify_macos": "allowed" | "denied" | "not asked"}`: what macOS says from now on when the
//!   client reads whether it may notify, as when the user changed it in the system's settings.
//! - `{"notify_click": "<id>"}`: the user's click on the notification macOS was given under that
//!   identifier (`{"notify": "show", "id": …, "title": …, "body": …}`, and `{"notify": "take_away",
//!   "id": …}`).
//! - `{"front": true | false}`: the window is the one the user is in, or not, as AppKit says it to
//!   the views (the client is never made the active application by a test).
//! - `{"close": true}`: the window is closed, as by its close button.
//! - `{"quit": true}`: the client quits as its menu's Quit does.

pub mod drag;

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
    let mut env: Vec<String> = std::env::vars_os().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    env.sort();
    tell(json!({"ready": std::process::id(), "env": env}));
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
                // A height as the document's handle asks it (remembered as it was once clamped).
                let height = asked["pane"].as_f64();
                let pane = if asked["pane"] == "max" { Pane::Max } else { height.map_or(Pane::Collapsed, Pane::Open) };
                let a = app.clone();
                let _ = app.run_on_main_thread(move || {
                    let r = match height {
                        Some(h) => crate::open_at(&a, h),
                        None => set_pane(&a, pane),
                    };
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
                        let ok = click(&v, *x, *y);
                        tell(json!({"clicked": label, "ok": ok}));
                    }
                    _ => tell(json!({"clicked": label, "error": "no such view or point"})),
                }
            } else if let Some(label) = asked["drag"].as_str().or(asked["drop"].as_str()) {
                let at = |v: &Value| Some((v[0].as_f64()?, v[1].as_f64()?));
                let by: Vec<_> = asked["by"].as_array().into_iter().flatten().filter_map(at).collect();
                let (said, mut r) = match (app.get_webview(label), at(&asked["from"]), at(&asked["to"])) {
                    (Some(v), Some(from), Some(to)) => ("dragged", drag::drag(&v, from, to)),
                    (Some(v), _, _) if !by.is_empty() => ("dropped", drag::from_outside(&v, &by, &asked)),
                    _ => ("error", json!({})),
                };
                r[said] = json!(label);
                tell(r);
            } else if asked["frames"] == true {
                let a = app.clone();
                let _ = app.run_on_main_thread(move || frames(&a));
            } else if let Some(label) = asked["ime"].as_str() {
                let marked: Vec<String> = asked["marked"].as_array().map(|a| a.iter().filter_map(|m| m.as_str().map(str::to_string)).collect()).unwrap_or_default();
                let text = asked["text"].as_str().unwrap_or_default().to_string();
                match app.get_webview(label) {
                    Some(v) => {
                        let l = label.to_string();
                        let _ = v.with_webview(move |w| {
                            let ok = compose(&w, &marked, &text);
                            tell(json!({"ime": l, "ok": ok}));
                        });
                    }
                    None => tell(json!({"ime": label, "error": "no such view"})),
                }
            } else if asked["keys"] == true {
                for (l, v) in app.webviews() {
                    let _ = v.with_webview(move |w| {
                        // SAFETY: wry's live view, on the main thread, where `with_webview` runs this.
                        if unsafe { crate::webkit::has_keys(w.inner()) } {
                            tell(json!({"keys": l}));
                        }
                    });
                }
            } else if let Some(item) = asked["menu"].as_str() {
                let (a, item) = (app.clone(), item.to_string());
                let _ = app.run_on_main_thread(move || {
                    let r = crate::menu_item(&a, &item);
                    tell(json!({"menu": item, "ok": r.is_ok()}));
                });
            } else if let Some(url) = asked["ask"].as_str() {
                let r = crate::reach::ask(url, crate::ASK_WITHIN);
                tell(json!({"ask": url, "error": r.err()}));
            } else if let Some(label) = asked["end_process"].as_str() {
                if let Some(v) = app.get_webview(label) {
                    let _ = v.with_webview(|w| tell(json!({"end_process": end_process(&w)})));
                }
            } else if asked["pasteboard"] == true {
                let _ = app.run_on_main_thread(|| {
                    // AppKit's shared pasteboard; only its count is read.
                    let n = objc2_app_kit::NSPasteboard::generalPasteboard().changeCount();
                    tell(json!({"pasteboard": n}));
                });
            } else if let Some(label) = asked["screen_time"].as_str() {
                match app.get_webview(label) {
                    Some(v) => {
                        let l = label.to_string();
                        let _ = v.with_webview(move |w| tell(json!({"screen_time": l, "installed": screen_time(&w)})));
                    }
                    None => tell(json!({"screen_time": label, "error": "no such view"})),
                }
            } else if let Some(allowed) = asked["notify_answer"].as_bool() {
                let _ = app.run_on_main_thread(move || crate::notify::answered(allowed));
            } else if let Some(says) = asked["notify_macos"].as_str() {
                *system::SAYS.lock().unwrap() = Some(says.to_string());
            } else if let Some(id) = asked["notify_click"].as_str() {
                let (a, id) = (app.clone(), id.to_string());
                let _ = app.run_on_main_thread(move || crate::notify::clicked(&a, &id));
            } else if let Some(on) = asked["front"].as_bool() {
                let a = app.clone();
                let _ = app.run_on_main_thread(move || tell(json!({"front": on, "ok": front(&a, on)})));
            } else if asked["close"] == true {
                if let Some(w) = app.get_window(crate::WINDOW) {
                    let _ = w.close();
                }
            } else if asked["quit"].as_bool() == Some(true) {
                app.exit(0);
            }
        }
    });
}

/// Whether the test is of the page's notifications: `WR_TEST_NOTIFY` says what macOS lets the client
/// do as it starts (`allowed`, `denied` or `not asked`). The page's storage is then WebKit's usual one, in
/// the home `CFFIXED_USER_HOME` names, the test's own.
pub fn notifies() -> bool {
    let set = std::env::var_os("WR_TEST_NOTIFY").is_some();
    assert!(!set || std::env::var_os("CFFIXED_USER_HOME").is_some(), "a test keeps its storage in its own home");
    set
}

/// macOS's part in the page's notifications (src/notify.rs), said and never done.
pub mod system {
    use super::{AppHandle, json, tell};
    use std::sync::Mutex;

    /// What macOS says, once a test changed it.
    pub static SAYS: Mutex<Option<String>> = Mutex::new(None);

    pub fn start(app: &AppHandle) {
        read(app);
    }

    /// Answered from another thread and a little later, as macOS does.
    pub fn read(app: &AppHandle) {
        let says = SAYS.lock().unwrap().clone().or_else(|| std::env::var("WR_TEST_NOTIFY").ok());
        let allowed = match says.as_deref() {
            Some("allowed") => Some(true),
            Some("denied") => Some(false),
            _ => None,
        };
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            let _ = app.run_on_main_thread(move || crate::notify::known(allowed));
        });
    }

    pub fn ask(_: &AppHandle) {
        tell(json!({"notify": "ask"}));
    }

    pub fn show(id: &str, title: &str, body: &str) {
        tell(json!({"notify": "show", "id": id, "title": title, "body": body}));
    }

    pub fn take_away(id: &str) {
        tell(json!({"notify": "take_away", "id": id}));
    }
}

use objc2::rc::Retained;
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType, NSView, NSWindow};
use objc2_foundation::NSPoint;

/// The view and window of `w`, and the window's point for (`x`, `y`) of the view's document.
///
/// SAFETY: `w` is a live web view, and this runs on the main thread.
unsafe fn point(w: &tauri::webview::PlatformWebview, x: f64, y: f64) -> (Retained<NSView>, Retained<NSWindow>, NSPoint) {
    unsafe {
        let view: Retained<NSView> = Retained::retain(w.inner().cast()).expect("the view");
        let window: Retained<NSWindow> = Retained::retain(w.ns_window().cast()).expect("the window");
        // The document starts below what the window's title bar covers of the view.
        let frame = view.frame();
        let covered = view.safeAreaInsets().top;
        let local = if view.isFlipped() { NSPoint::new(x, covered + y) } else { NSPoint::new(x, frame.size.height - covered - y) };
        let at = view.convertPoint_toView(local, None);
        (view, window, at)
    }
}

/// The time base of AppKit's events: seconds since the system started, asleep time left out.
fn uptime() -> f64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: a clock read into a local.
    unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &mut t) };
    t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
}

/// A gesture's number: a down and the moves and the up after it share one, as AppKit's do.
static GESTURE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(1000);

/// Gives a mouse event of the left button at `window`'s point `at` to the view there, as AppKit does:
/// stamped with the time it is sent (WebKit drops what seems older than what it had), with its
/// gesture's number; a down starts a new gesture.
fn send(window: &NSWindow, kind: NSEventType, at: NSPoint) {
    use std::sync::atomic::Ordering;
    let n = if kind == NSEventType::LeftMouseDown { GESTURE.fetch_add(1, Ordering::Relaxed) + 1 } else { GESTURE.load(Ordering::Relaxed) };
    let e = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(kind, at, NSEventModifierFlags::empty(), uptime(), window.windowNumber(), None, n, 1, 1.0).expect("an event");
    // To the view under the point, as the window gives it: the window itself keeps for its own use
    // the first press it gets while it is not the key one (macOS 27), as a test's never is.
    let Some(view) = window.contentView().and_then(|v| v.hitTest(at)) else { return };
    match kind {
        NSEventType::LeftMouseDown => view.mouseDown(&e),
        NSEventType::LeftMouseDragged => view.mouseDragged(&e),
        _ => view.mouseUp(&e),
    }
}

/// A click of the left button at (`x`, `y`) of `v`'s document, given to the view there as AppKit
/// gives a user's: a down and, a moment later as a person's, an up, at the window's point for
/// it. (Sent in one turn of the main thread, WebKit may take the up before the down, and no
/// click is made.)
fn click(v: &tauri::Webview, x: f64, y: f64) -> bool {
    let mut ok = true;
    for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
        ok &= v
            .with_webview(move |w| {
                // SAFETY: the live WKWebView and its window, on the main thread, where
                // `with_webview` runs this.
                let (_, window, at) = unsafe { point(&w, x, y) };
                send(&window, kind, at);
            })
            .is_ok();
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    ok
}

/// An input method's composition, as AppKit gives it to the view taking the keys
/// (`NSTextInputClient`): the view is made its window's first responder (the window is not made
/// key, and the client not active), each marked text is set in turn, then the text committed.
fn compose(w: &tauri::webview::PlatformWebview, marked: &[String], text: &str) -> bool {
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, Sel};
    use objc2_foundation::{NSRange, NSString};
    let none = NSRange::new(usize::MAX >> 1, 0);
    // SAFETY: the live WKWebView and its window, on the main thread, where `with_webview` runs
    // this; the selectors are NSTextInputClient's, checked before each is sent.
    unsafe {
        let view: &AnyObject = &*w.inner().cast::<AnyObject>();
        let window: Retained<NSWindow> = Retained::retain(w.ns_window().cast()).expect("the window");
        let responder: &objc2_app_kit::NSResponder = &*w.inner().cast::<objc2_app_kit::NSResponder>();
        if !window.makeFirstResponder(Some(responder)) {
            return false;
        }
        let set = Sel::register(c"setMarkedText:selectedRange:replacementRange:");
        let insert = Sel::register(c"insertText:replacementRange:");
        let responds = |s: Sel| -> bool { msg_send![view, respondsToSelector: s] };
        if !responds(set) || !responds(insert) {
            return false;
        }
        for m in marked {
            let s = NSString::from_str(m);
            let len = m.encode_utf16().count();
            let _: () = msg_send![view, setMarkedText: &*s, selectedRange: NSRange::new(len, 0), replacementRange: none];
        }
        let t = NSString::from_str(text);
        let _: () = msg_send![view, insertText: &*t, replacementRange: none];
    }
    true
}

/// Says when the client asks to be the active application over the one the user is in
/// (`{"activated": true}`), and does not let it: no test takes the user's focus. Called before the
/// application starts, which asks for it too.
pub fn never_active() {
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2::sel;
    unsafe extern "C-unwind" fn activate(_: *mut AnyObject, _: Sel) {
        tell(json!({"activated": true}));
    }
    unsafe extern "C-unwind" fn over_others(_: *mut AnyObject, _: Sel, over: Bool) {
        if over.as_bool() {
            tell(json!({"activated": true}));
        }
    }
    let c = AnyClass::get(c"NSApplication").expect("AppKit");
    // SAFETY: each replacement takes and returns what the method it replaces does.
    unsafe {
        c.instance_method(sel!(activate)).expect("activate").set_implementation(std::mem::transmute::<unsafe extern "C-unwind" fn(*mut AnyObject, Sel), Imp>(activate));
        c.instance_method(sel!(activateIgnoringOtherApps:)).expect("activateIgnoringOtherApps:").set_implementation(std::mem::transmute::<unsafe extern "C-unwind" fn(*mut AnyObject, Sel, Bool), Imp>(over_others));
    }
}

/// Has the window say that it is the key window, or not, and AppKit's notice of it sent: what WebKit
/// goes by, with the first responder, to give a document the focus. Whether there is a window.
fn front(app: &AppHandle, on: bool) -> bool {
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2::{ffi, sel};
    use std::sync::atomic::{AtomicBool, Ordering};
    static FRONT: AtomicBool = AtomicBool::new(false);
    unsafe extern "C-unwind" fn is_key(_: *mut AnyObject, _: Sel) -> Bool {
        Bool::new(FRONT.load(Ordering::Relaxed))
    }
    let Some(window) = app.get_window(crate::WINDOW).and_then(|w| w.ns_window().ok()) else { return false };
    FRONT.store(on, Ordering::Relaxed);
    // SAFETY: the live window, on the main thread; the replacement takes and returns what the method
    // does, for the class of this window alone.
    unsafe {
        let window: &AnyObject = &*window.cast();
        let class: *const AnyClass = window.class();
        ffi::class_replaceMethod(class.cast_mut(), sel!(isKeyWindow), std::mem::transmute::<unsafe extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool, Imp>(is_key), c"B@:".as_ptr());
        let name = if on { objc2_app_kit::NSWindowDidBecomeKeyNotification } else { objc2_app_kit::NSWindowDidResignKeyNotification };
        objc2_foundation::NSNotificationCenter::defaultCenter().postNotificationName_object(name, Some(window));
    }
    true
}

/// Whether WebKit installed its Screen Time controller in `w` (`_screenTimeWebpageController`,
/// WebKit's own, asked only when the view answers to it): `None` when it does not say.
fn screen_time(w: &tauri::webview::PlatformWebview) -> Option<bool> {
    use objc2::runtime::AnyObject;
    use objc2::{msg_send, sel};
    // SAFETY: the live WKWebView, on the main thread, where `with_webview` runs this; the
    // selector is checked before it is sent, and its answer is an object or nil.
    unsafe {
        let view: &AnyObject = &*w.inner().cast::<AnyObject>();
        let responds: bool = msg_send![view, respondsToSelector: sel!(_screenTimeWebpageController)];
        if !responds {
            return None;
        }
        let controller: *mut AnyObject = msg_send![view, _screenTimeWebpageController];
        Some(!controller.is_null())
    }
}

/// Keeps `v` drawing whatever covers its window (`_setWindowOcclusionDetectionEnabled:`, WebKit's
/// own, asked only when the view answers to it): a test's window never takes the focus, so it can
/// stand behind the user's own, where WebKit gives a document no frame (`requestAnimationFrame`)
/// until it is seen.
pub fn drawn_though_covered(v: &tauri::Webview) {
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{msg_send, sel};
    let _ = v.with_webview(|w| {
        // SAFETY: the live WKWebView, on the main thread, where `with_webview` runs this; the
        // selector is checked before it is sent.
        unsafe {
            let view: &AnyObject = &*w.inner().cast::<AnyObject>();
            let responds: bool = msg_send![view, respondsToSelector: sel!(_setWindowOcclusionDetectionEnabled:)];
            if responds {
                let _: () = msg_send![view, _setWindowOcclusionDetectionEnabled: Bool::NO];
                // WebKit asks what is seen again when the view is hidden or shown.
                let view: &NSView = &*w.inner().cast::<NSView>();
                view.setHidden(true);
                view.setHidden(false);
            } else {
                tell(json!({"error": "a covered window's documents are given no frame"}));
            }
        }
    });
}

/// Ends the process that runs `w`'s document, as a crash would: by its number
/// (`_webProcessIdentifier`, WebKit's own, asked only when the view answers to it), since WebKit
/// does not report an end it was itself asked for. Whether it was ended.
fn end_process(w: &tauri::webview::PlatformWebview) -> bool {
    use objc2::runtime::AnyObject;
    use objc2::{msg_send, sel};
    // SAFETY: the live WKWebView, on the main thread, where `with_webview` runs this; the
    // selector is checked before it is sent. The process is this client's own.
    unsafe {
        let view: &AnyObject = &*w.inner().cast::<AnyObject>();
        let responds: bool = msg_send![view, respondsToSelector: sel!(_webProcessIdentifier)];
        let pid: libc::pid_t = if responds { msg_send![view, _webProcessIdentifier] } else { 0 };
        pid > 1 && libc::kill(pid, libc::SIGKILL) == 0
    }
}

/// Tells each view's frame as AppKit has it, from the window's content's top left, and the
/// height the title bar leaves of it; and the window's content size.
fn frames(app: &AppHandle) {
    let mut out = serde_json::Map::new();
    let mut size = json!(null);
    for label in [crate::PAGE, crate::SETTINGS, crate::TERMINAL] {
        let Some(v) = app.get_webview(label) else { continue };
        let (tx, rx) = std::sync::mpsc::channel();
        // Already on the main thread: `with_webview` runs the closure at once there.
        let _ = v.with_webview(move |w| {
            // SAFETY: the live view, on the main thread.
            unsafe {
                let view: Retained<NSView> = Retained::retain(w.inner().cast()).expect("the view");
                let parent = view.superview().expect("a view of the window");
                let (f, b) = (view.frame(), parent.bounds());
                let y = if parent.isFlipped() { f.origin.y } else { b.size.height - f.origin.y - f.size.height };
                let _ = tx.send((json!([f.origin.x, y, f.size.width, f.size.height, f.size.height - view.safeAreaInsets().top, u8::from(view.isHidden())]), json!([b.size.width, b.size.height])));
            }
        });
        if let Ok((f, s)) = rx.recv_timeout(std::time::Duration::from_secs(1)) {
            out.insert(label.to_string(), f);
            size = s;
        }
    }
    let mut views: Vec<String> = app.webviews().into_keys().collect();
    views.sort();
    let title = app.get_window(crate::WINDOW).and_then(|w| w.title().ok());
    tell(json!({"frames": out, "window": size, "views": views, "windows": app.windows().len(), "title": title}));
}
