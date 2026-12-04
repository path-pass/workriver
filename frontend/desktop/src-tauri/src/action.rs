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
//! user-interface delegate's request for a new window. Nothing else of wry's changes. When the
//! wrapping cannot be put in place (another wry), [`now`] gives nothing, and every navigation
//! counts as a frame's and no user's: nothing it could cause is done (fail closed).

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::OnceLock;

use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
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
    /// It was started by a frame other than the top document.
    pub from_frame: bool,
    /// A link was activated (`WKNavigationTypeLinkActivated`).
    pub link: bool,
    /// The mouse button WebKit names for it (0: none).
    pub button: isize,
    /// A user's gesture was being processed when it started (`None`: the web view does not say).
    pub user: Option<bool>,
}

impl Facts {
    /// Whether the user started it with a click on a link of the top document: a link
    /// activated, by a mouse button, while WebKit processed a user's gesture, from the top
    /// document. A script's click on a link has no button and no gesture; a frame's is a frame's.
    pub fn users_click(&self) -> bool {
        self.link && self.button != 0 && self.user == Some(true) && !self.from_frame
    }

    /// Whether it is the top document's own navigation: it targets the top document and the
    /// top document started it.
    pub fn top_documents_own(&self) -> bool {
        self.main_frame && !self.from_frame
    }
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
        Facts { view: view as usize, main_frame: target.as_ref().is_some_and(|t| t.isMainFrame()), new_window: target.is_none(), from_frame: source.is_some_and(|s| !s.isMainFrame()), link: action.navigationType() == WKNavigationType::LinkActivated, button: action.buttonNumber(), user }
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

/// Whether the wrappers are in place.
pub fn installed() -> bool {
    POLICY.get().is_some() && NEW_WINDOW.get().is_some()
}

/// Puts the wrappers in place, once, on the classes of the delegates wry gave `view` (a
/// WKWebView of wry's, on the main thread): wry's classes are named by its version, so they are
/// taken from a live view of its own and not by a name. Called with a bundled view, before the
/// daemon's page is made. An error says what is missing.
///
/// # Safety
///
/// `view` is a live WKWebView, and this runs on the main thread.
pub unsafe fn install(view: *mut c_void) -> Result<(), String> {
    static DONE: OnceLock<Result<(), String>> = OnceLock::new();
    DONE.get_or_init(|| {
        // SAFETY: the caller's; the methods replaced have the signatures of `PolicyFn` and
        // `NewWindowFn` (WKNavigationDelegate's and WKUIDelegate's), and each original is kept
        // to be called.
        unsafe {
            let view = view as *mut AnyObject;
            let nav: *mut AnyObject = msg_send![view, navigationDelegate];
            let ui: *mut AnyObject = msg_send![view, UIDelegate];
            let (Some(nav), Some(ui)) = (nav.as_ref(), ui.as_ref()) else { return Err("the view has no delegate".into()) };
            wrap(nav.class(), sel!(webView:decidePolicyForNavigationAction:decisionHandler:), policy as PolicyFn as *const (), &POLICY)?;
            wrap(ui.class(), sel!(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:), new_window as NewWindowFn as *const (), &NEW_WINDOW)
        }
    })
    .clone()
}

unsafe fn wrap(c: &AnyClass, sel: Sel, with: *const (), keep: &OnceLock<Imp>) -> Result<(), String> {
    let name = c.name().to_string_lossy();
    let m = c.instance_method(sel).ok_or_else(|| format!("{name} has no {sel}"))?;
    // The original is kept before the wrapper can be called.
    keep.set(m.implementation()).map_err(|_| format!("{name} {sel} was wrapped twice"))?;
    // SAFETY: the caller's: `with` has the method's signature.
    unsafe {
        let new: Imp = std::mem::transmute::<*const (), Imp>(with);
        m.set_implementation(new);
    }
    Ok(())
}
