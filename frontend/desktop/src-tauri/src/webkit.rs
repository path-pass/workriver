//! The page view's WebKit configuration (client.md 2): what wry would make, with WebKit's Screen
//! Time off. With it on, WebKit asks the system's extension service for its Screen Time
//! controller synchronously, on the main thread, when an `http` page appears in a view (the
//! bundled views, of the client's own scheme, never ask). When the system stops launching that
//! extension, the call can wait for good, and the whole window with it: no repaint, no event, no
//! answer to anything. Screen Time's limits for a website mean nothing for the daemon's page on
//! `127.0.0.1`. The switch is WebKit's own feature `ScreenTimeEnabled`, not in its public
//! headers: it is set only when WebKit answers to it; otherwise Screen Time stays as WebKit has
//! it and the client says so on its standard error.

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{ClassType, MainThreadMarker, msg_send, sel};
use objc2_foundation::{NSArray, NSString};
use objc2_web_kit::{WKPreferences, WKWebViewConfiguration, WKWebsiteDataStore};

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
