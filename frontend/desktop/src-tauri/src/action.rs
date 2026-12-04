//! What the system's web view says of a navigation and Tauri does not pass on (client.md 3, the
//! sign-in path; 2, a link to another origin): Tauri 2.13's navigation callback, and wry 0.58's
//! below it, give a destination URL alone, with no frame and no way to tell a user's click from
//! a script's. WebKit's own `WKNavigationAction` has both: the frame the navigation targets
//! (`targetFrame.isMainFrame`), what started it (`navigationType`, `buttonNumber`), and whether
//! a user's gesture was being processed (`_isUserInitiated`, WebKit's own, not in its public
//! headers; asked only when the action answers to it).
//!
//! So the client wraps wry's navigation delegate's one method that receives the action
//! (`webView:decidePolicyForNavigationAction:decisionHandler:`): the wrapper notes what the
//! action says for the view, on the main thread, then calls wry's own method, which calls the
//! client's callback synchronously; the callback reads the note ([`now`]). The same for the
//! user-interface delegate's request for a new window. Nothing else of wry's changes. Both
//! wrappers are put in place or neither; and what a navigation may cause is answered in one
//! place, [`may`]: when the wrappers are not whole, or the action does not say a fact (its
//! source frame, the user's gesture), nothing the page does causes anything (fail closed).

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::runtime::{AnyClass, AnyObject, Imp, Method, Sel};
use objc2::{msg_send, sel};
use objc2::runtime::NSObjectProtocol;
use objc2_web_kit::{WKNavigationAction, WKNavigationType};

/// What the web view said of the navigation being decided now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The web view it is in (its address, for comparison only).
    pub view: usize,
    /// It targets the view's top document (false: a frame's, or a new window's).
    pub main_frame: bool,
    /// It asks for a new window (it targets no frame of the view).
    pub new_window: bool,
    /// What started it: the top document (`Some(true)`), a frame (`Some(false)`), or the web view
    /// does not say (`None`: WebKit's `sourceFrame` may be absent).
    pub from_top: Option<bool>,
    /// A link was activated (`WKNavigationTypeLinkActivated`).
    pub link: bool,
    /// The mouse button WebKit names for it (0: none).
    pub button: isize,
    /// A user's gesture was being processed when it started (`None`: the web view does not say).
    pub user: Option<bool>,
}

/// What a navigation of the page view could cause in the client (client.md 2 and 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The system's browser opens its address: the user clicked a link of the top document.
    Browser,
    /// The client watches it (the sign-in path, and the deadline by which it must finish): the
    /// top document's own navigation.
    Watched,
}

/// The one answer to "may this navigation cause `effect`", for every caller: only when the
/// wrappers are both in place (`whole`) and the web view said every fact. When the wrappers
/// are not whole, or a fact is absent (no source frame, no answer to `_isUserInitiated`),
/// nothing the page does causes anything: an unknown is never "the top document" and never
/// "a click". The page's own navigations on the daemon's origin still load either way.
pub fn may(whole: bool, facts: Option<Facts>, effect: Effect) -> bool {
    let Some(f) = facts.filter(|_| whole) else { return false };
    let (Some(from_top), Some(user)) = (f.from_top, f.user) else { return false };
    match effect {
        Effect::Browser => from_top && user && f.link && f.button != 0 && (f.main_frame || f.new_window),
        Effect::Watched => from_top && f.main_frame,
    }
}

/// [`may`] with the wrappers as they are.
pub fn may_cause(facts: Option<Facts>, effect: Effect) -> bool {
    may(installed(), facts, effect)
}

thread_local! {
    static NOW: Cell<Option<Facts>> = const { Cell::new(None) };
}

/// What the action being decided now said, while a callback of wry runs within the wrapper
/// (the main thread). `None` outside one, or when the wrapper is not in place.
pub fn now() -> Option<Facts> {
    NOW.with(Cell::get)
}

static POLICY: OnceLock<Imp> = OnceLock::new();
static NEW_WINDOW: OnceLock<Imp> = OnceLock::new();
/// Both wrappers are in place: set once, after the second is.
static WHOLE: AtomicBool = AtomicBool::new(false);

/// Reads the action's facts in `view`.
///
/// # Safety
///
/// `view` and `action` are live objects of their classes, on the main thread.
unsafe fn facts(view: *mut AnyObject, action: &WKNavigationAction) -> Facts {
    // SAFETY: the caller's.
    unsafe {
        let target = action.targetFrame();
        let source = action.sourceFrame();
        let user = if action.respondsToSelector(sel!(_isUserInitiated)) {
            let u: bool = msg_send![action, _isUserInitiated];
            Some(u)
        } else {
            None
        };
        Facts { view: view as usize, main_frame: target.as_ref().is_some_and(|t| t.isMainFrame()), new_window: target.is_none(), from_top: source.map(|s| s.isMainFrame()), link: action.navigationType() == WKNavigationType::LinkActivated, button: action.buttonNumber(), user }
    }
}

type PolicyFn = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut WKNavigationAction, *mut c_void);
type NewWindowFn = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject, *mut WKNavigationAction, *mut AnyObject) -> *mut AnyObject;

unsafe extern "C-unwind" fn policy(this: *mut AnyObject, cmd: Sel, view: *mut AnyObject, action: *mut WKNavigationAction, handler: *mut c_void) {
    // SAFETY: WebKit calls this with live objects on the main thread; the original is the
    // method this replaced, of this signature.
    unsafe {
        let f = facts(view, &*action);
        let before = NOW.with(|n| n.replace(Some(f)));
        let original: PolicyFn = std::mem::transmute::<Imp, PolicyFn>(*POLICY.get().expect("put in place before it is called"));
        original(this, cmd, view, action, handler);
        NOW.with(|n| n.set(before));
    }
}

unsafe extern "C-unwind" fn new_window(this: *mut AnyObject, cmd: Sel, view: *mut AnyObject, configuration: *mut AnyObject, action: *mut WKNavigationAction, features: *mut AnyObject) -> *mut AnyObject {
    // SAFETY: as `policy`.
    unsafe {
        let f = facts(view, &*action);
        let before = NOW.with(|n| n.replace(Some(f)));
        let original: NewWindowFn = std::mem::transmute::<Imp, NewWindowFn>(*NEW_WINDOW.get().expect("put in place before it is called"));
        let r = original(this, cmd, view, configuration, action, features);
        NOW.with(|n| n.set(before));
        r
    }
}

/// Whether both wrappers are in place. Until they are, [`may`] answers no to everything.
pub fn installed() -> bool {
    WHOLE.load(Ordering::Acquire)
}

/// Puts the wrappers in place, once, on the classes of the delegates wry gave `view` (a
/// WKWebView of wry's, on the main thread): wry's classes are named by its version, so they are
/// taken from a live view of its own and not by a name. Both methods are looked up before
/// either is replaced: both are put in place or neither (P2-1). Called with a bundled view,
/// before the daemon's page is made. An error says what is missing.
///
/// # Safety
///
/// `view` is a live WKWebView, and this runs on the main thread.
pub unsafe fn install(view: *mut c_void) -> Result<(), String> {
    static DONE: OnceLock<Result<(), String>> = OnceLock::new();
    DONE.get_or_init(|| {
        // SAFETY: the caller's; the methods replaced have the signatures of `PolicyFn` and
        // `NewWindowFn` (WKNavigationDelegate's and WKUIDelegate's), and each original is kept
        // to be called before its wrapper can be.
        unsafe {
            let view = view as *mut AnyObject;
            let nav: *mut AnyObject = msg_send![view, navigationDelegate];
            let ui: *mut AnyObject = msg_send![view, UIDelegate];
            let (Some(nav), Some(ui)) = (nav.as_ref(), ui.as_ref()) else { return Err("the view has no delegate".into()) };
            let policy_m = method(nav.class(), sel!(webView:decidePolicyForNavigationAction:decisionHandler:))?;
            let new_m = method(ui.class(), sel!(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))?;
            POLICY.set(policy_m.implementation()).map_err(|_| "the navigation method was wrapped twice".to_string())?;
            NEW_WINDOW.set(new_m.implementation()).map_err(|_| "the new window's method was wrapped twice".to_string())?;
            policy_m.set_implementation(std::mem::transmute::<*const (), Imp>(policy as PolicyFn as *const ()));
            new_m.set_implementation(std::mem::transmute::<*const (), Imp>(new_window as NewWindowFn as *const ()));
            WHOLE.store(true, Ordering::Release);
            Ok(())
        }
    })
    .clone()
}

fn method(c: &AnyClass, sel: Sel) -> Result<&Method, String> {
    c.instance_method(sel).ok_or_else(|| format!("{} has no {sel}", c.name().to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A user's click on a link of the top document, every fact said.
    const CLICK: Facts = Facts { view: 1, main_frame: true, new_window: false, from_top: Some(true), link: true, button: 1, user: Some(true) };

    fn both(whole: bool, f: Facts) -> (bool, bool) {
        (may(whole, Some(f), Effect::Browser), may(whole, Some(f), Effect::Watched))
    }

    /// Each fact present, absent or unknown: an unknown is never the top document and never a
    /// click, and wrappers that are not whole cause nothing (P2-1, P2-2).
    #[test]
    fn an_unknown_fact_causes_nothing() {
        assert_eq!(both(true, CLICK), (true, true), "a user's click of the top document");
        assert_eq!(both(false, CLICK), (false, false), "the wrappers not whole");
        for e in [Effect::Browser, Effect::Watched] {
            assert!(!may(true, None, e), "no facts");
        }
        // Who started it.
        assert_eq!(both(true, Facts { from_top: None, ..CLICK }), (false, false), "no source frame");
        assert_eq!(both(true, Facts { from_top: Some(false), ..CLICK }), (false, false), "a frame's");
        // The gesture.
        assert_eq!(both(true, Facts { user: None, ..CLICK }), (false, false), "the gesture not said");
        assert_eq!(both(true, Facts { user: Some(false), ..CLICK }), (false, true), "a script's: watched, never a click");
        // How.
        assert_eq!(both(true, Facts { link: false, ..CLICK }), (false, true), "no link");
        assert_eq!(both(true, Facts { button: 0, ..CLICK }), (false, true), "no button");
        // What it targets.
        assert_eq!(both(true, Facts { main_frame: false, new_window: true, ..CLICK }), (true, false), "a new window the user clicked");
        assert_eq!(both(true, Facts { main_frame: false, new_window: true, from_top: None, ..CLICK }), (false, false));
        assert_eq!(both(true, Facts { main_frame: false, ..CLICK }), (false, false), "a frame's document");
    }
}
