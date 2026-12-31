//! The page's notifications, shown by macOS (client.md 2). The page uses the web's `Notification`, as
//! in any browser; WebKit asks its host application for the permission and gives it what to show, and
//! this is the host's part, by WebKit's own way for one (in its source: `WKUIDelegatePrivate.h`,
//! `WKNotificationProvider.h`, `WKNotificationManager.h`). It is not in WebKit's public headers: each
//! function is looked up before any is used, and where one is missing the page is refused, as WebKit
//! does when no host takes part.
//!
//! The permission is macOS's, for the client as a whole; WebKit is told that the origin of the page
//! service's URL has it, and no other origin. Only text passes: a title, a body, and the tag that a
//! later notification replaces an earlier one by. All of it runs on the main thread but what macOS
//! calls back ([`system`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, c_int, c_void};
use std::mem::{ManuallyDrop, transmute, transmute_copy};
use std::ptr::null;

use block2::{Block, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{ffi, msg_send, sel};
use objc2_foundation::NSString;
use objc2_web_kit::{WKSecurityOrigin, WKWebViewConfiguration};
use tauri::{AppHandle, Url};

#[cfg(feature = "test-hooks")]
use crate::hooks::system;
// Of the release's part alone.
#[cfg(feature = "test-hooks")]
use objc2_user_notifications as _;

/// macOS's part: what the test build replaces by a line on standard output (src/hooks.rs), since
/// asking for the permission puts a question on the user's screen.
#[cfg(not(feature = "test-hooks"))]
mod system {
    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{AnyThread, DefinedClass, define_class, msg_send};
    use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotificationRequest, UNNotificationResponse, UNNotificationSettings, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };
    use std::ptr::NonNull;
    use tauri::AppHandle;

    define_class!(
        /// Hears of the clicks. macOS would ask it whether to show a notification while the client is
        /// in front, and shows none where it does not answer: the user is there.
        // SAFETY: NSObject asks nothing of a subclass, and this has no Drop.
        #[unsafe(super(NSObject))]
        #[ivars = AppHandle]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            // They have no action of their own: any answer is a click.
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(&self, _: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
                let (app, id) = (self.ivars().clone(), response.notification().request().identifier().to_string());
                on_main(self.ivars(), move || super::clicked(&app, &id));
                done.call(());
            }
        }
    );

    /// macOS calls back on threads of its own.
    fn on_main(app: &AppHandle, f: impl FnOnce() + Send + 'static) {
        if let Err(e) = app.run_on_main_thread(f) {
            eprintln!("what macOS says of a notification was not heard: {e}");
        }
    }

    /// macOS's notifications for this application; none for a program that is not in one, where
    /// asking for them would end it.
    fn center() -> Option<Retained<UNUserNotificationCenter>> {
        NSBundle::mainBundle().bundleIdentifier().map(|_| UNUserNotificationCenter::currentNotificationCenter())
    }

    /// Before the application has started, so that a click that starts it is heard too.
    pub fn start(app: &AppHandle) {
        let Some(center) = center() else { return eprintln!("the client runs outside its application: macOS shows no notification of it") };
        let delegate = Delegate::alloc().set_ivars(app.clone());
        // SAFETY: NSObject's own init.
        let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // The center does not keep it, and it is needed until the client ends.
        std::mem::forget(delegate);
        read(app);
    }

    /// Reads whether macOS lets the client notify. It asks the user nothing.
    pub fn read(app: &AppHandle) {
        let Some(center) = center() else { return };
        let app = app.clone();
        center.getNotificationSettingsWithCompletionHandler(&RcBlock::new(move |s: NonNull<UNNotificationSettings>| {
            // SAFETY: macOS's live settings, during the call.
            let allowed = match unsafe { s.as_ref() }.authorizationStatus() {
                UNAuthorizationStatus::Authorized => Some(true),
                UNAuthorizationStatus::Denied => Some(false),
                _ => None,
            };
            on_main(&app, move || super::known(allowed));
        }));
    }

    /// Asks macOS for the permission: it asks the user the first time, and answers by itself after.
    /// For the banner alone: the page plays its own sound.
    pub fn ask(app: &AppHandle) {
        let Some(center) = center() else { return super::answered(false) };
        let app = app.clone();
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert,
            &RcBlock::new(move |allowed: Bool, e: *mut NSError| {
                say("macOS did not take the client's request for notifications", e);
                on_main(&app, move || super::answered(allowed.as_bool()));
            }),
        );
    }

    pub fn show(id: &str, title: &str, body: &str) {
        let Some(center) = center() else { return };
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(id), &content, None);
        center.addNotificationRequest_withCompletionHandler(&request, Some(&RcBlock::new(|e: *mut NSError| say("macOS did not show a notification", e))));
    }

    pub fn take_away(id: &str) {
        if let Some(center) = center() {
            center.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&[NSString::from_str(id)]));
        }
    }

    /// Says on standard error what went wrong, when something did.
    fn say(what: &str, e: *mut NSError) {
        // SAFETY: macOS's live error or null, during the call.
        if let Some(e) = unsafe { e.as_ref() } {
            eprintln!("{what}: {} {} {}", e.domain(), e.code(), e.localizedDescription());
        }
    }
}

/// An object of WebKit's C interface.
type Ref = *const c_void;

/// The functions of WebKit's that this needs, named as in its headers.
#[derive(Clone, Copy)]
struct WebKit {
    context_get_notification_manager: unsafe extern "C" fn(Ref) -> Ref,
    manager_set_provider: unsafe extern "C" fn(Ref, *const Provider),
    manager_did_update_policy: unsafe extern "C" fn(Ref, Ref, bool),
    manager_did_click: unsafe extern "C" fn(Ref, u64),
    notification_get_id: unsafe extern "C" fn(Ref) -> u64,
    notification_copy_title: unsafe extern "C" fn(Ref) -> Ref,
    notification_copy_body: unsafe extern "C" fn(Ref) -> Ref,
    notification_copy_tag: unsafe extern "C" fn(Ref) -> Ref,
    origin_create: unsafe extern "C" fn(Ref) -> Ref,
    string_create: unsafe extern "C" fn(*const NSString) -> Ref,
    string_copy: unsafe extern "C" fn(Ref, Ref) -> *mut NSString,
    release: unsafe extern "C" fn(Ref),
}

/// `WKNotificationProviderV0`: what WebKit calls of the host.
#[repr(C)]
struct Provider {
    version: c_int,
    info: Ref,
    show: unsafe extern "C" fn(Ref, Ref, Ref),
    cancel: unsafe extern "C" fn(Ref, Ref),
    /// Did destroy, manager added, manager removed, permissions, clear: not taken part in.
    others: [Ref; 5],
}

/// The function `name` of WebKit's, or why there is none.
///
/// # Safety
///
/// `F` is the type of that function.
unsafe fn function<F: Copy>(name: &CStr) -> Result<F, String> {
    // SAFETY: a look-up by name in what is loaded; the caller's for the type.
    unsafe {
        let f = libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr());
        if f.is_null() { Err(format!("WebKit has no {}", name.to_string_lossy())) } else { Ok(transmute_copy(&f)) }
    }
}

impl WebKit {
    fn find() -> Result<WebKit, String> {
        // SAFETY: the types are those of WebKit's headers.
        unsafe {
            Ok(WebKit {
                context_get_notification_manager: function(c"WKContextGetNotificationManager")?,
                manager_set_provider: function(c"WKNotificationManagerSetProvider")?,
                manager_did_update_policy: function(c"WKNotificationManagerProviderDidUpdateNotificationPolicy")?,
                manager_did_click: function(c"WKNotificationManagerProviderDidClickNotification")?,
                notification_get_id: function(c"WKNotificationGetID")?,
                notification_copy_title: function(c"WKNotificationCopyTitle")?,
                notification_copy_body: function(c"WKNotificationCopyBody")?,
                notification_copy_tag: function(c"WKNotificationCopyTag")?,
                origin_create: function(c"WKSecurityOriginCreateFromString")?,
                string_create: function(c"WKStringCreateWithCFString")?,
                string_copy: function(c"WKStringCopyCFString")?,
                release: function(c"WKRelease")?,
            })
        }
    }

    /// The text that `copy` gives of `notification`.
    ///
    /// # Safety
    ///
    /// `notification` is one WebKit is giving now.
    unsafe fn text(&self, copy: unsafe extern "C" fn(Ref) -> Ref, notification: Ref) -> String {
        // SAFETY: the caller's; both copies are this function's to release.
        unsafe {
            let s = copy(notification);
            let text = Retained::from_raw((self.string_copy)(null(), s));
            (self.release)(s);
            text.map(|t| crate::webkit::text(&t)).unwrap_or_default()
        }
    }
}

/// The client's part in the page's notifications.
struct Host {
    app: AppHandle,
    webkit: WebKit,
    /// The pool of the page's view: WebKit keeps one notification manager in each.
    pool: Option<Retained<AnyObject>>,
    /// Whether macOS lets the client notify, as last heard; none while the user was never asked.
    allowed: Option<bool>,
    /// The page's requests that wait for the user's answer.
    asked: Vec<RcBlock<dyn Fn(Bool)>>,
    /// WebKit's number of the notification shown last under each of macOS's identifiers.
    shown: HashMap<String, u64>,
}

thread_local! {
    /// Never dropped: WebKit ends the program when a request is dropped with no answer, as one that
    /// the user has not answered would be when the client quits.
    static HOST: ManuallyDrop<RefCell<Option<Host>>> = const { ManuallyDrop::new(RefCell::new(None)) };
}

/// `f` of the host, once it is [`install`]ed.
fn host<T>(f: impl FnOnce(&mut Host) -> T) -> Option<T> {
    HOST.with(|h| h.borrow_mut().as_mut().map(f))
}

/// Takes the host's part, on the class of the delegate wry gave `view` (as `action::install`): the
/// one method by which WebKit asks for the permission is added to it. WebKit looks for it as a view
/// is given its delegate, so this comes before the page's view is made. An error says what is missing.
///
/// # Safety
///
/// `view` is a live WKWebView, and this runs on the main thread.
pub unsafe fn install(app: &AppHandle, view: *mut c_void) -> Result<(), String> {
    let webkit = WebKit::find()?;
    // SAFETY: the caller's; `ask` has the signature its type string and WebKit's header give.
    unsafe {
        let delegate: *mut AnyObject = msg_send![view as *mut AnyObject, UIDelegate];
        let class: *const AnyClass = delegate.as_ref().ok_or("the view has no delegate")?.class();
        let ask = transmute::<AskFn, Imp>(ask);
        if !ffi::class_addMethod(class.cast_mut(), sel!(_webView:requestNotificationPermissionForSecurityOrigin:decisionHandler:), ask, c"v@:@@@?".as_ptr()).as_bool() {
            return Err("the view's delegate answers for notifications itself".into());
        }
    }
    HOST.with(|h| h.replace(Some(Host { app: app.clone(), webkit, pool: None, allowed: None, asked: Vec::new(), shown: HashMap::new() })));
    system::start(app);
    Ok(())
}

/// Takes the host's part for the view that will be made with `config`, the page's.
pub fn provide(config: &WKWebViewConfiguration) {
    host(|h| {
        let provider = Provider { version: 0, info: null(), show, cancel, others: [null(); 5] };
        // SAFETY: a live configuration on the main thread; WebKit copies the provider, and the pool,
        // which its manager lives as long as, is kept.
        unsafe {
            let pool: Retained<AnyObject> = msg_send![config, processPool];
            (h.webkit.manager_set_provider)(h.manager(&pool), &provider);
            h.pool = Some(pool);
        }
    });
}

impl Host {
    /// The notification manager of `pool`.
    fn manager(&self, pool: &Retained<AnyObject>) -> Ref {
        // SAFETY: a pool is what WebKit's C interface calls a context.
        unsafe { (self.webkit.context_get_notification_manager)(Retained::as_ptr(pool).cast()) }
    }

    /// Tells the page's processes whether the page's origin has the permission: macOS's answer, and
    /// nothing while there is none, so that the page may ask.
    fn tell_page(&self) {
        let (Some(allowed), Some(pool), Some(url)) = (self.allowed, &self.pool, page_url(&self.app)) else { return };
        let w = &self.webkit;
        // SAFETY: a live manager; the string and the origin made here are released here.
        unsafe {
            let text = (w.string_create)(&*NSString::from_str(&url.origin().ascii_serialization()));
            let origin = (w.origin_create)(text);
            (w.manager_did_update_policy)(self.manager(pool), origin, allowed);
            (w.release)(origin);
            (w.release)(text);
        }
    }
}

/// The page service's URL.
fn page_url(app: &AppHandle) -> Option<Url> {
    crate::lock(&crate::client(app).place).url().cloned()
}

/// A document of the page came, maybe in a process that knows nothing yet.
pub fn page_came() {
    host(|h| h.tell_page());
}

/// Reads anew whether macOS lets the client notify, which the user may change at any time.
pub fn read() {
    if let Some(app) = host(|h| h.app.clone()) {
        system::read(&app);
    }
}

/// macOS says whether it lets the client notify; none: the user was never asked.
pub fn known(allowed: Option<bool>) {
    host(|h| {
        h.allowed = allowed;
        h.tell_page();
    });
}

/// The user answered macOS's question, or macOS answered by itself.
pub fn answered(allowed: bool) {
    known(Some(allowed));
    for a in host(|h| std::mem::take(&mut h.asked)).unwrap_or_default() {
        a.call((Bool::new(allowed),));
    }
}

/// The user clicked the notification `id`: the page is shown, and has its click when it is one that
/// this run of the client showed.
pub fn clicked(app: &AppHandle, id: &str) {
    if let Err(e) = crate::show_page(app) {
        eprintln!("the window could not be changed: {e}");
    }
    host(|h| {
        if let (Some(pool), Some(n)) = (&h.pool, h.shown.get(id)) {
            // SAFETY: a live manager, which knows its own notifications by their number.
            unsafe { (h.webkit.manager_did_click)(h.manager(pool), *n) }
        }
    });
}

/// Whether `url` is of the origin that WebKit names by these three (port 0: the scheme's own).
fn is_origin(url: &Url, protocol: &str, host: &str, port: isize) -> bool {
    url.scheme() == protocol && url.host_str() == Some(host) && url.port().map_or(0, |p| p as isize) == port
}

type AskFn = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut WKSecurityOrigin, *mut Block<dyn Fn(Bool)>);

/// WebKit asks for `origin`, whose top document's script asked within a user's act (WebKit refuses
/// any other itself).
unsafe extern "C-unwind" fn ask(_: *mut AnyObject, _: Sel, _: *mut AnyObject, origin: *mut WKSecurityOrigin, answer: *mut Block<dyn Fn(Bool)>) {
    // SAFETY: WebKit calls this with live objects on the main thread.
    unsafe {
        let (o, answer) = (&*origin, RcBlock::copy(answer).expect("a block"));
        let app = host(|h| h.app.clone()).filter(|a| page_url(a).is_some_and(|u| is_origin(&u, &o.protocol().to_string(), &o.host().to_string(), o.port())));
        match app {
            Some(app) => {
                host(|h| h.asked.push(answer));
                system::ask(&app);
            }
            None => answer.call((Bool::NO,)),
        }
    }
}

/// WebKit gives a notification to show. macOS replaces one by the next of the same identifier, which
/// is the page's tag; one with no tag has an identifier of its own.
unsafe extern "C" fn show(_: Ref, notification: Ref, _: Ref) {
    let given = host(|h| {
        let w = &h.webkit;
        // SAFETY: WebKit calls this with a live notification on the main thread.
        let (n, title, body, tag) = unsafe { ((w.notification_get_id)(notification), w.text(w.notification_copy_title, notification), w.text(w.notification_copy_body, notification), w.text(w.notification_copy_tag, notification)) };
        let id = if tag.is_empty() { format!("number:{n}") } else { format!("tag:{tag}") };
        h.shown.insert(id.clone(), n);
        (id, title, body)
    });
    if let Some((id, title, body)) = given {
        system::show(&id, &title, &body);
    }
}

/// The page closes a notification: it is taken away, unless another took its place.
unsafe extern "C" fn cancel(notification: Ref, _: Ref) {
    let id = host(|h| {
        // SAFETY: as `show`.
        let n = unsafe { (h.webkit.notification_get_id)(notification) };
        let id = h.shown.iter().find(|(_, shown)| **shown == n).map(|(id, _)| id.clone())?;
        h.shown.remove(&id);
        Some(id)
    });
    if let Some(id) = id.flatten() {
        system::take_away(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_origin_is_its_scheme_host_and_port() {
        let u = |s: &str| Url::parse(s).unwrap();
        assert!(is_origin(&u("http://127.0.0.1:47820/x"), "http", "127.0.0.1", 47820));
        assert!(is_origin(&u("https://page.example/"), "https", "page.example", 0), "the scheme's own port");
        for (protocol, host, port) in [("https", "127.0.0.1", 47820), ("http", "localhost", 47820), ("http", "127.0.0.1", 47821), ("http", "127.0.0.1", 0), ("", "", 0)] {
            assert!(!is_origin(&u("http://127.0.0.1:47820/"), protocol, host, port), "{protocol} {host} {port}");
        }
    }

    /// On this macOS every function is there; one that is not is named.
    #[test]
    fn a_function_webkit_does_not_have_is_said() {
        assert!(WebKit::find().is_ok());
        // SAFETY: never called.
        let none = unsafe { function::<unsafe extern "C" fn(Ref)>(c"WKNotificationNoSuch") };
        assert_eq!(none.err().as_deref(), Some("WebKit has no WKNotificationNoSuch"));
    }
}
