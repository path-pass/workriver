//! What the system's web view says of a navigation and Tauri does not pass on (client.md 2, a
//! link to another origin): Tauri 2.13's navigation callback, and wry 0.58's below it, give a destination URL alone, with no frame and no way to tell a user's click from
//! a script's. WebKit's own `WKNavigationAction` has both: the frame the navigation targets
//! (`targetFrame.isMainFrame`), what started it (`navigationType`, `buttonNumber`), and whether
//! a user's gesture was being processed (`_isUserInitiated`, WebKit's own, not in its public
//! headers; asked only when the action answers to it).
//!
//! So the client wraps wry's navigation delegate's one method that receives the action
//! (`webView:decidePolicyForNavigationAction:decisionHandler:`): the wrapper notes what the
//! action says for the view, on the main thread, then calls wry's own method, which calls the
//! client's callback synchronously; the callback reads the note ([`now`]). The same for the
//! user-interface delegate's request for a new window. Of a download it keeps the address, since
//! the place to save it is asked for only later ([`take_begun`]); and the name the page gives it
//! comes to wry in whole characters ([`crate::webkit::text`]), which wry takes for granted. Nothing
//! else of wry's changes. The wrappers are put in place together or not at all; and whether the user
//! clicked is answered in one place, [`clicked`]: when the wrappers are not whole, or the action does not say a fact (its source
//! frame, the user's gesture), nothing the page does opens anything (fail closed).

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::runtime::{AnyClass, AnyObject, Imp, Method, Sel};
use objc2::{msg_send, sel};
use objc2::runtime::NSObjectProtocol;
use objc2_foundation::NSString;
use objc2_web_kit::{WKNavigationAction, WKNavigationType};

/// What the web view said of the navigation being decided now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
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

/// Whether the user clicked a link of the top document: only when the wrappers are both in place
/// (`whole`) and the web view said every fact. An unknown (no source frame, no answer to
/// `_isUserInitiated`) is never "the top document" and never "a click".
pub fn clicked(whole: bool, facts: Option<Facts>) -> bool {
    facts.is_some_and(|f| whole && f.from_top == Some(true) && f.user == Some(true) && f.link && f.button != 0 && (f.main_frame || f.new_window))
}

/// [`clicked`] with the wrappers as they are.
pub fn user_clicked(facts: Option<Facts>) -> bool {
    clicked(installed(), facts)
}

/// Whether a user's act in the top document started it, for a download: a link the user clicked,
/// or a script's part of what a click began (the page's button fetches a file, then clicks a link
/// it made: WebKit carries the gesture across the fetch). One a script starts by itself, or a
/// frame, is none, and an unknown never is.
pub fn begun_by_user(whole: bool, facts: Option<Facts>) -> bool {
    facts.is_some_and(|f| whole && f.from_top == Some(true) && f.user == Some(true))
}

thread_local! {
    static NOW: Cell<Option<Facts>> = const { Cell::new(None) };
    /// The addresses of the downloads the user began ([`begun_by_user`]) that WebKit has not asked
    /// a place for yet: it asks later, with the address alone.
    static BEGUN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Whether the download of `url`, which WebKit asks a place for now, is one the user began; asked
/// once for each.
pub fn take_begun(url: &str) -> bool {
    BEGUN.with_borrow_mut(|b| b.iter().position(|u| u == url).map(|at| b.remove(at)).is_some())
}

/// What the action being decided now said, while a callback of wry runs within the wrapper
/// (the main thread). `None` outside one, or when the wrapper is not in place.
pub fn now() -> Option<Facts> {
    NOW.with(Cell::get)
}

static POLICY: OnceLock<Imp> = OnceLock::new();
static NEW_WINDOW: OnceLock<Imp> = OnceLock::new();
static BECAME: OnceLock<Imp> = OnceLock::new();
static SAVE: OnceLock<Imp> = OnceLock::new();
/// The wrappers are in place: set once, after the last is.
static WHOLE: AtomicBool = AtomicBool::new(false);

/// Reads the action's facts.
///
/// # Safety
///
/// `action` is a live object of its class, on the main thread.
unsafe fn facts(action: &WKNavigationAction) -> Facts {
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
        Facts { main_frame: target.as_ref().is_some_and(|t| t.isMainFrame()), new_window: target.is_none(), from_top: source.map(|s| s.isMainFrame()), link: action.navigationType() == WKNavigationType::LinkActivated, button: action.buttonNumber(), user }
    }
}

type PolicyFn = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut WKNavigationAction, *mut c_void);
type NewWindowFn = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject, *mut WKNavigationAction, *mut AnyObject) -> *mut AnyObject;

unsafe extern "C-unwind" fn policy(this: *mut AnyObject, cmd: Sel, view: *mut AnyObject, action: *mut WKNavigationAction, handler: *mut c_void) {
    // SAFETY: WebKit calls this with live objects on the main thread; the original is the
    // method this replaced, of this signature.
    unsafe {
        let f = facts(&*action);
        if (*action).shouldPerformDownload()
            && begun_by_user(installed(), Some(f))
            && let Some(url) = (*action).request().URL().and_then(|u| u.absoluteString())
        {
            BEGUN.with_borrow_mut(|b| b.push(url.to_string()));
        }
        let before = NOW.with(|n| n.replace(Some(f)));
        let original: PolicyFn = std::mem::transmute::<Imp, PolicyFn>(*POLICY.get().expect("put in place before it is called"));
        original(this, cmd, view, action, handler);
        NOW.with(|n| n.set(before));
    }
}

unsafe extern "C-unwind" fn new_window(this: *mut AnyObject, cmd: Sel, view: *mut AnyObject, configuration: *mut AnyObject, action: *mut WKNavigationAction, features: *mut AnyObject) -> *mut AnyObject {
    // SAFETY: as `policy`.
    unsafe {
        let f = facts(&*action);
        let before = NOW.with(|n| n.replace(Some(f)));
        let original: NewWindowFn = std::mem::transmute::<Imp, NewWindowFn>(*NEW_WINDOW.get().expect("put in place before it is called"));
        let r = original(this, cmd, view, configuration, action, features);
        NOW.with(|n| n.set(before));
        r
    }
}

type BecameFn = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject, *mut AnyObject);
type SaveFn = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject, *mut NSString, *mut c_void);

/// A navigation became a download, and wry gave it the delegate that is asked for its place: that
/// one's method is wrapped at the first (no view leads to it before).
unsafe extern "C-unwind" fn became(this: *mut AnyObject, cmd: Sel, view: *mut AnyObject, action: *mut AnyObject, download: *mut AnyObject) {
    // SAFETY: as `policy`; the method replaced has the signature of `SaveFn` (WKDownloadDelegate's).
    unsafe {
        let original: BecameFn = std::mem::transmute::<Imp, BecameFn>(*BECAME.get().expect("put in place before it is called"));
        original(this, cmd, view, action, download);
        let delegate: *mut AnyObject = msg_send![download, delegate];
        if let Some(d) = delegate.as_ref()
            && let Ok(m) = method(d.class(), sel!(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))
            && SAVE.set(m.implementation()).is_ok()
        {
            m.set_implementation(std::mem::transmute::<*const (), Imp>(save as SaveFn as *const ()));
        }
    }
}

unsafe extern "C-unwind" fn save(this: *mut AnyObject, cmd: Sel, download: *mut AnyObject, response: *mut AnyObject, name: *mut NSString, handler: *mut c_void) {
    // SAFETY: as `policy`.
    unsafe {
        let name = NSString::from_str(&crate::webkit::text(&*name));
        let original: SaveFn = std::mem::transmute::<Imp, SaveFn>(*SAVE.get().expect("put in place before it is called"));
        original(this, cmd, download, response, (&raw const *name).cast_mut(), handler);
    }
}

/// Whether the wrappers are in place. Until they are, [`clicked`] answers no to everything.
pub fn installed() -> bool {
    WHOLE.load(Ordering::Acquire)
}

/// Puts the wrappers in place, once, on the classes of the delegates wry gave `view` (a
/// WKWebView of wry's, on the main thread): wry's classes are named by its version, so they are
/// taken from a live view of its own and not by a name. Every method is looked up before
/// any is replaced: all are put in place or none. Called with a bundled view, before the
/// page's is made. An error says what is missing.
///
/// # Safety
///
/// `view` is a live WKWebView, and this runs on the main thread.
pub unsafe fn install(view: *mut c_void) -> Result<(), String> {
    static DONE: OnceLock<Result<(), String>> = OnceLock::new();
    DONE.get_or_init(|| {
        // SAFETY: the caller's; the methods replaced have the signatures of `PolicyFn`, `BecameFn`
        // and `NewWindowFn` (WKNavigationDelegate's and WKUIDelegate's), and each original is kept
        // to be called before its wrapper can be.
        unsafe {
            let view = view as *mut AnyObject;
            let nav: *mut AnyObject = msg_send![view, navigationDelegate];
            let ui: *mut AnyObject = msg_send![view, UIDelegate];
            let (Some(nav), Some(ui)) = (nav.as_ref(), ui.as_ref()) else { return Err("the view has no delegate".into()) };
            let policy_m = method(nav.class(), sel!(webView:decidePolicyForNavigationAction:decisionHandler:))?;
            let new_m = method(ui.class(), sel!(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))?;
            let became_m = method(nav.class(), sel!(webView:navigationAction:didBecomeDownload:))?;
            POLICY.set(policy_m.implementation()).map_err(|_| "the navigation method was wrapped twice".to_string())?;
            NEW_WINDOW.set(new_m.implementation()).map_err(|_| "the new window's method was wrapped twice".to_string())?;
            BECAME.set(became_m.implementation()).map_err(|_| "the download's method was wrapped twice".to_string())?;
            became_m.set_implementation(std::mem::transmute::<*const (), Imp>(became as BecameFn as *const ()));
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
    const CLICK: Facts = Facts { main_frame: true, new_window: false, from_top: Some(true), link: true, button: 1, user: Some(true) };

    /// Each fact present, absent or unknown: an unknown is never the top document and never a
    /// click, and wrappers that are not whole open nothing.
    #[test]
    fn an_unknown_fact_is_no_click() {
        assert!(clicked(true, Some(CLICK)), "a user's click of the top document");
        assert!(clicked(true, Some(Facts { main_frame: false, new_window: true, ..CLICK })), "one that asks for a new window");
        assert!(!clicked(false, Some(CLICK)), "the wrappers not whole");
        assert!(!clicked(true, None), "no facts");
        for (what, f) in [
            ("no source frame", Facts { from_top: None, ..CLICK }),
            ("a frame's", Facts { from_top: Some(false), ..CLICK }),
            ("the gesture not said", Facts { user: None, ..CLICK }),
            ("a script's", Facts { user: Some(false), ..CLICK }),
            ("no link", Facts { link: false, ..CLICK }),
            ("no button", Facts { button: 0, ..CLICK }),
            ("a frame's document", Facts { main_frame: false, ..CLICK }),
        ] {
            assert!(!clicked(true, Some(f)), "{what}");
        }
    }

    #[test]
    fn a_download_is_begun_by_the_users_act_in_the_top_document_alone() {
        assert!(begun_by_user(true, Some(CLICK)), "a link clicked");
        assert!(begun_by_user(true, Some(Facts { button: 0, ..CLICK })), "a script's part of a click");
        assert!(!begun_by_user(false, Some(CLICK)), "the wrappers not whole");
        assert!(!begun_by_user(true, None), "no facts");
        for (what, f) in [
            ("a script's own", Facts { user: Some(false), button: 0, ..CLICK }),
            ("the gesture not said", Facts { user: None, ..CLICK }),
            ("a frame's", Facts { from_top: Some(false), ..CLICK }),
            ("no source frame", Facts { from_top: None, ..CLICK }),
        ] {
            assert!(!begun_by_user(true, Some(f)), "{what}");
        }
    }
}
