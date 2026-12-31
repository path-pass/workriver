//! What the client has of WebKit beyond wry (client.md 2): the page view's configuration, the keys
//! that a document may not take ([`take_no_keys`]) and which view has them ([`has_keys`]), the
//! page's want of a message handler ([`take_no_messages`]), its answer to what is dragged over it
//! ([`answer_drags_as_webkit`]), the one question the client asks the page ([`ask_page`]), and a text
//! the page chose ([`text`]).
//!
//! The configuration is what wry would make, with WebKit's Screen Time off. With it on, WebKit asks
//! the system's extension service for its Screen Time controller synchronously, on the main thread,
//! when an `http` page appears in a view (the bundled views, of the client's own scheme, never ask).
//! When the system stops launching that extension, the call can wait for good, and the whole window
//! with it: no repaint, no event, no answer to anything. Screen Time's limits for a website mean
//! nothing for the page service's page. The switch is WebKit's own feature `ScreenTimeEnabled`, not
//! in its public headers: it is set only when WebKit answers to it; otherwise Screen Time stays as
//! WebKit has it and the client says so on its standard error.

use std::cell::Cell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::OnceLock;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{ClassType, MainThreadMarker, msg_send, sel};
use objc2_foundation::{NSArray, NSError, NSRange, NSString, NSUInteger};
use objc2_web_kit::{WKPreferences, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};

/// The configuration for the page view, on the main thread (`None` elsewhere): its storage kept
/// in memory when `in_memory` (as wry's incognito, which wry no longer applies to a
/// configuration it is given), else the default store, as wry's own; Screen Time off.
pub fn page_configuration(in_memory: bool) -> Option<Retained<WKWebViewConfiguration>> {
    let mtm = MainThreadMarker::new()?;
    // SAFETY: WebKit's configuration made and changed on the main thread before any view has
    // it; the private selectors are checked before they are sent.
    unsafe {
        let config = WKWebViewConfiguration::new(mtm);
        if in_memory {
            config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        }
        if !screen_time_off(&config.preferences()) {
            eprintln!("WebKit's Screen Time could not be turned off: the page view keeps it as WebKit has it");
        }
        Some(config)
    }
}

/// Keeps what `view` shows from giving the window's keys to `view`. WebKit does that when a field of
/// a document gets the focus, also by a script or as the document loads: from under the user's hands
/// in the terminal. The user's click gives them still, and so does the client. The switch is WebKit's
/// own, not in its public headers; where WebKit does not answer to it, the client says so.
///
/// # Safety
///
/// `view` is a live WKWebView, and this runs on the main thread.
pub unsafe fn take_no_keys(view: *mut c_void) {
    // SAFETY: the caller's; the selector is checked before it is sent, and takes a BOOL.
    unsafe {
        let view = &*(view as *mut AnyObject);
        let takes: bool = msg_send![view, respondsToSelector: sel!(_setShouldSuppressFirstResponderChanges:)];
        if takes {
            let _: () = msg_send![view, _setShouldSuppressFirstResponderChanges: true];
        } else {
            eprintln!("WebKit does not let the client keep a page from taking the keyboard: a page may take it from the terminal");
        }
    }
}

/// Whether the page's own code came and ran, as its document says it, asked while the view is loading
/// nothing: what is not there by then does not come. A document that is not complete was cut. An
/// empty `#root` a while after the document was: the code that fills it never came, or the way to the
/// sign-in page that it took was cut. (A moment is left to code that ran and has not drawn yet, and
/// between a script's `location.replace` and WebKit's beginning of it.) A complete document with no
/// `#root` is no page of workriver's: nothing is known of its code, and it is taken to run.
const RUNS: &str = "(() => {
    const root = document.getElementById('root')
    if (root?.hasChildNodes()) return 'runs'
    if (document.readyState !== 'complete') return 'empty'
    if (!root) return 'runs'
    return performance.now() - performance.getEntriesByType('navigation')[0].domComplete < 3000 ? 'loading' : 'empty'
})()";

/// Asks the page in `view` whether its code runs, and gives `answered` what it says, unless it says
/// nothing or it is too early to say. The answer is the page's own word. While the view is loading
/// (WebKit's word: a document or a navigation is on its way, however slowly) nothing is asked: a
/// sign-in page that is slow and one whose request failed look the same from the document before it.
///
/// Not wry's `eval`: WebKit runs a script given that way as a user's act, and for some seconds
/// takes what the page's scripts do for the user's too (a download, src/action.rs). The method that
/// lends no gesture is WebKit's own, not in its public headers: where WebKit does not answer to it,
/// nothing is asked.
///
/// # Safety
///
/// `view` is a live WKWebView, and this runs on the main thread.
pub unsafe fn ask_page(view: *mut c_void, answered: impl Fn(bool) + 'static) {
    // SAFETY: the caller's; the selector is checked before it is sent, and the block takes the two
    // objects WebKit gives it, each alive during the call or null.
    unsafe {
        let view = &*(view as *mut AnyObject);
        let loading: bool = msg_send![view, isLoading];
        let asks: bool = msg_send![view, respondsToSelector: sel!(_evaluateJavaScriptWithoutUserGesture:completionHandler:)];
        if loading || !asks {
            return;
        }
        let done = RcBlock::new(move |said: *mut AnyObject, _: *mut NSError| match said.as_ref().and_then(|s| s.downcast_ref::<NSString>()).map(|s| s.to_string()).as_deref() {
            Some("runs") => answered(true),
            Some("empty") => answered(false),
            _ => {}
        });
        let _: () = msg_send![view, _evaluateJavaScriptWithoutUserGesture: &*NSString::from_str(RUNS), completionHandler: &*done];
    }
}

/// Takes every message handler off the page view's content controller, which is wry's one, `ipc`:
/// Tauri's bridge falls back to it where its own scheme is refused, and the page has no command to
/// call. It reads a text of the page's as if it were always whole characters: half of one ends the
/// client (wry 0.58, `did_receive`). Called as the view is made, before the main thread is left:
/// WebKit asks there whether the page may load, so no script of it has run.
///
/// # Safety
///
/// `controller` is the live WKUserContentController of a view, and this runs on the main thread.
pub unsafe fn take_no_messages(controller: *mut c_void) {
    // SAFETY: the caller's; the method is WebKit's public one, of macOS 11.
    unsafe {
        let controller = &*(controller as *mut AnyObject);
        let _: () = msg_send![controller, removeAllScriptMessageHandlers];
    }
}

thread_local! {
    /// The page's view, by its address alone: it is compared and never read.
    static PAGE: Cell<*const c_void> = const { Cell::new(std::ptr::null()) };
}
type UpdatedFn = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> NSUInteger;
static UPDATED: OnceLock<Imp> = OnceLock::new();

/// Has the page's view, `view`, answer what is dragged over it with WebKit's own word. wry says "copy"
/// where WebKit says that nothing there takes it (wry 0.58, `dragging_updated`): AppKit then lets it go
/// there all the same, and WebKit, which does not reckon with that, loads the link or the file in the
/// page's place, with what the user was writing there. [`crate::page_navigation`] stops that for
/// another origin, not for a link to the page's own.
///
/// # Safety
///
/// `view` is a live view of wry's, and this runs on the main thread.
pub unsafe fn answer_drags_as_webkit(view: *mut c_void) {
    unsafe extern "C-unwind" fn updated(this: *mut AnyObject, cmd: Sel, info: *mut AnyObject) -> NSUInteger {
        // SAFETY: AppKit calls this with live objects on the main thread; the original is the method
        // this replaced, of this signature, and WKWebView, the view's class above wry's, has its own.
        unsafe {
            if this.cast_const().cast() == PAGE.get() {
                return msg_send![super(&*this, WKWebView::class()), draggingUpdated: info];
            }
            let original = std::mem::transmute::<Imp, UpdatedFn>(*UPDATED.get().expect("put in place before it is called"));
            original(this, cmd, info)
        }
    }
    PAGE.set(view);
    // SAFETY: the caller's; the replacement takes and returns what the method it replaces does.
    unsafe {
        let class = (*(view as *mut AnyObject)).class();
        let Some(m) = class.instance_method(sel!(draggingUpdated:)) else { return };
        if UPDATED.set(m.implementation()).is_ok() {
            m.set_implementation(std::mem::transmute::<UpdatedFn, Imp>(updated));
        }
    }
}

/// Whether the window's keys go to `view`: its first responder is the view, or one within it.
///
/// # Safety
///
/// `view` is a live WKWebView, and this runs on the main thread.
pub unsafe fn has_keys(view: *mut c_void) -> bool {
    // SAFETY: the caller's; a responder that is no view does not answer to the last selector, which
    // is checked before it is sent.
    unsafe {
        let view = &*(view as *mut AnyObject);
        let window: Option<Retained<AnyObject>> = msg_send![view, window];
        let first: Option<Retained<AnyObject>> = window.and_then(|w| msg_send![&*w, firstResponder]);
        first.is_some_and(|r| {
            let is_view: bool = msg_send![&*r, respondsToSelector: sel!(isDescendantOf:)];
            is_view && msg_send![&*r, isDescendantOf: view]
        })
    }
}

/// `s` in whole characters. A string of the page's is UTF-16 units, and one that is half a character
/// stands in it as any other: it becomes U+FFFD, and the rest is kept. (`NSString::to_string` takes
/// for granted that there is none, and is undefined where there is.)
pub fn text(s: &NSString) -> String {
    let mut units = vec![0u16; s.length()];
    if let Some(to) = NonNull::new(units.as_mut_ptr()) {
        // SAFETY: `units` has room for the whole of the string.
        unsafe { s.getCharacters_range(to, NSRange::new(0, units.len())) };
    }
    String::from_utf16_lossy(&units)
}

/// Turns WebKit's feature `ScreenTimeEnabled` off in `prefs`; whether it is off.
///
/// SAFETY: on the main thread, before a view has `prefs`.
unsafe fn screen_time_off(prefs: &WKPreferences) -> bool {
    let class: &AnyClass = WKPreferences::class();
    unsafe {
        let lists: bool = msg_send![class, respondsToSelector: sel!(_features)];
        let set: bool = msg_send![prefs, respondsToSelector: sel!(_setEnabled:forFeature:)];
        let get: bool = msg_send![prefs, respondsToSelector: sel!(_isEnabledForFeature:)];
        if !(lists && set && get) {
            return false;
        }
        let features: Retained<NSArray<AnyObject>> = msg_send![class, _features];
        for i in 0..features.count() {
            let f = features.objectAtIndex(i);
            let key: Option<Retained<NSString>> = msg_send![&*f, key];
            if key.is_some_and(|k| k.to_string() == "ScreenTimeEnabled") {
                let _: () = msg_send![prefs, _setEnabled: false, forFeature: &*f];
                let on: bool = msg_send![prefs, _isEnabledForFeature: &*f];
                return !on;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the page gives need not be whole characters: a unit that stands for none is replaced, and
    /// the rest is kept.
    #[test]
    fn a_text_with_half_a_character_keeps_the_rest() {
        let units = |u: &[u16]| {
            // SAFETY: `u` is that many units, which the string copies.
            unsafe { NSString::stringWithCharacters_length(NonNull::from(u).cast(), u.len()) }
        };
        let mut broken: Vec<u16> = "Approve ".encode_utf16().collect();
        broken.push(0xd800);
        broken.extend("「確認」😀".encode_utf16());
        assert_eq!(text(&units(&broken)), "Approve \u{fffd}「確認」😀");
        assert_eq!(text(&units(&[0xdc00])), "\u{fffd}");
        assert_eq!(text(&NSString::from_str("")), "");
    }
}
