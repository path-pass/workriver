//! A drag for the test build, given to a view by the calls AppKit makes on it, with nothing of the
//! system's in it: the pointer is not moved and no event is posted, what is dragged is on a
//! pasteboard of this process's own, and the drag a page starts, which WebKit hands to the system,
//! is kept here ([`never_the_systems`]).

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use std::sync::mpsc::channel;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSDragOperation, NSDraggingContext, NSDraggingDestination, NSDraggingFormation, NSDraggingInfo, NSEventType, NSPasteboard, NSPasteboardNameDrag, NSPasteboardWriting, NSSpringLoadingHighlight, NSView, NSWindow};
use objc2_foundation::{NSArray, NSObject, NSPoint, NSString, NSURL};
use serde_json::{Value, json};
use tauri::Webview;
use tauri::webview::PlatformWebview;

/// Between two events of the pointer, as a hand's: WebKit answers one with what its page's process
/// said of those before it.
const STEP: Duration = Duration::from_millis(40);

thread_local! {
    /// The source of the drag that a view asked the system for: the view itself.
    static ASKED: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static NOW: RefCell<Option<Retained<Dragged>>> = const { RefCell::new(None) };
}

/// What AppKit says of a drag to the view it is over.
struct Facts {
    board: Retained<NSPasteboard>,
    window: Retained<NSWindow>,
    /// The view it was started in, for one of this process's.
    source: Option<Retained<AnyObject>>,
    /// What the source lets be done.
    mask: NSDragOperation,
    at: Cell<NSPoint>,
    items: Cell<isize>,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and `Dragged` has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Facts]
    struct Dragged;

    unsafe impl NSObjectProtocol for Dragged {}

    unsafe impl NSDraggingInfo for Dragged {
        #[unsafe(method_id(draggingDestinationWindow))]
        fn window(&self) -> Option<Retained<NSWindow>> {
            Some(self.ivars().window.clone())
        }
        #[unsafe(method(draggingSourceOperationMask))]
        fn mask(&self) -> NSDragOperation {
            self.ivars().mask
        }
        #[unsafe(method(draggingLocation))]
        fn at(&self) -> NSPoint {
            self.ivars().at.get()
        }
        #[unsafe(method(draggedImageLocation))]
        fn image_at(&self) -> NSPoint {
            self.ivars().at.get()
        }
        #[unsafe(method(draggedImage))]
        fn image(&self) -> *mut AnyObject {
            std::ptr::null_mut()
        }
        #[unsafe(method_id(draggingPasteboard))]
        fn board(&self) -> Retained<NSPasteboard> {
            self.ivars().board.clone()
        }
        #[unsafe(method_id(draggingSource))]
        fn source(&self) -> Option<Retained<AnyObject>> {
            self.ivars().source.clone()
        }
        #[unsafe(method(draggingSequenceNumber))]
        fn number(&self) -> isize {
            1
        }
        #[unsafe(method(slideDraggedImageTo:))]
        fn slide(&self, _: NSPoint) {}
        #[unsafe(method(namesOfPromisedFilesDroppedAtDestination:))]
        fn promised(&self, _: *mut AnyObject) -> *mut AnyObject {
            std::ptr::null_mut()
        }
        #[unsafe(method(draggingFormation))]
        fn formation(&self) -> NSDraggingFormation {
            NSDraggingFormation::Default
        }
        #[unsafe(method(setDraggingFormation:))]
        fn set_formation(&self, _: NSDraggingFormation) {}
        #[unsafe(method(animatesToDestination))]
        fn animates(&self) -> bool {
            false
        }
        #[unsafe(method(setAnimatesToDestination:))]
        fn set_animates(&self, _: bool) {}
        #[unsafe(method(numberOfValidItemsForDrop))]
        fn items(&self) -> isize {
            self.ivars().items.get()
        }
        #[unsafe(method(setNumberOfValidItemsForDrop:))]
        fn set_items(&self, n: isize) {
            self.ivars().items.set(n);
        }
        #[unsafe(method(enumerateDraggingItemsWithOptions:forView:classes:searchOptions:usingBlock:))]
        fn each(&self, _: usize, _: *mut AnyObject, _: *mut AnyObject, _: *mut AnyObject, _: *mut AnyObject) {}
        #[unsafe(method(springLoadingHighlight))]
        fn highlight(&self) -> NSSpringLoadingHighlight {
            NSSpringLoadingHighlight::None
        }
        #[unsafe(method(resetSpringLoading))]
        fn reset(&self) {}
    }
);

/// The name of this process's pasteboard for what is dragged.
fn board_name() -> Retained<NSString> {
    NSString::from_str(&format!("workriver-test-drag-{}", std::process::id()))
}

type NamedFn = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut NSString) -> *mut AnyObject;
static NAMED: OnceLock<Imp> = OnceLock::new();

/// Keeps every drag of this process from the system: one that a view starts is noted and nothing is
/// asked of the system's pointer, and the system's pasteboard for drags, by its name, is this
/// process's own, so that a drag the user makes meanwhile elsewhere is not touched. Called before the
/// application starts.
pub fn never_the_systems() {
    unsafe extern "C-unwind" fn old(_: *mut AnyObject, _: Sel, _: *mut AnyObject, _: NSPoint, _: objc2_foundation::NSSize, _: *mut AnyObject, _: *mut AnyObject, source: *mut AnyObject, _: bool) {
        // SAFETY: AppKit's method is given its source, alive.
        ASKED.set(unsafe { Retained::retain(source) });
    }
    unsafe extern "C-unwind" fn new(_: *mut AnyObject, _: Sel, _: *mut AnyObject, _: *mut AnyObject, source: *mut AnyObject) -> *mut AnyObject {
        // SAFETY: as `old`.
        ASKED.set(unsafe { Retained::retain(source) });
        std::ptr::null_mut()
    }
    unsafe extern "C-unwind" fn named(this: *mut AnyObject, cmd: Sel, name: *mut NSString) -> *mut AnyObject {
        // SAFETY: the original is the method this replaced, of this signature; the name is a string.
        unsafe {
            let original = std::mem::transmute::<Imp, NamedFn>(*NAMED.get().expect("put in place before it is called"));
            let own = board_name();
            let name = if name.as_ref().is_some_and(|n| n == NSPasteboardNameDrag) { Retained::as_ptr(&own).cast_mut() } else { name };
            original(this, cmd, name)
        }
    }
    type Old = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, NSPoint, objc2_foundation::NSSize, *mut AnyObject, *mut AnyObject, *mut AnyObject, bool);
    type New = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject, *mut AnyObject) -> *mut AnyObject;
    let view: &AnyClass = NSView::class();
    // SAFETY: each replacement takes and returns what the method it replaces does.
    unsafe {
        view.instance_method(sel!(dragImage:at:offset:event:pasteboard:source:slideBack:)).expect("AppKit").set_implementation(std::mem::transmute::<Old, Imp>(old));
        view.instance_method(sel!(beginDraggingSessionWithItems:event:source:)).expect("AppKit").set_implementation(std::mem::transmute::<New, Imp>(new));
        let m = NSPasteboard::class().class_method(sel!(pasteboardWithName:)).expect("AppKit");
        NAMED.set(m.implementation()).expect("once");
        m.set_implementation(std::mem::transmute::<NamedFn, Imp>(named));
    }
}

/// `f` with `v`'s view on the main thread, a turn of its own; what it gives, once it ran.
fn turn<T: Send + 'static>(v: &Webview, f: impl FnOnce(&PlatformWebview) -> T + Send + 'static) -> T {
    let (tx, rx) = channel();
    v.with_webview(move |w| drop(tx.send(f(&w)))).expect("the view");
    let r = rx.recv().expect("the main thread");
    std::thread::sleep(STEP);
    r
}

/// The view that AppKit gives a drag of what is on `board` to at `at`: the deepest one there that
/// takes a kind of it.
fn taker(window: &NSWindow, at: NSPoint, board: &NSPasteboard) -> Option<Retained<NSView>> {
    let mut v = window.contentView()?.hitTest(at);
    while let Some(on) = v {
        if board.availableTypeFromArray(&on.registeredDraggedTypes()).is_some() {
            return Some(on);
        }
        // SAFETY: a live view's parent, on the main thread.
        v = unsafe { on.superview() };
    }
    None
}

/// Moves the drag there is over the points `way` of `v`'s document, and lets go at the last: what
/// the view there would have done with it (0: nothing) and whether it took it.
fn move_and_let_go(v: &Webview, way: &[(f64, f64)]) -> (usize, bool) {
    let mut op = NSDragOperation::None;
    for (i, &(x, y)) in way.iter().enumerate() {
        op = NSDragOperation(turn(v, move |w| {
            let drag = NOW.with_borrow(|d| d.clone()).expect("a drag");
            // SAFETY: the live view and its window, on the main thread, where `with_webview` runs this.
            let (_, window, at) = unsafe { super::point(w, x, y) };
            drag.ivars().at.set(at);
            let Some(on) = taker(&window, at, &drag.ivars().board) else { return 0 };
            let info = ProtocolObject::from_ref(&*drag);
            let op = if i == 0 { on.draggingEntered(info) } else { on.draggingUpdated(info) };
            // What the source does not let be done is not done.
            (op & drag.ivars().mask).0
        }));
    }
    let nothing = op == NSDragOperation::None;
    let taken = turn(v, move |_| {
        let drag = NOW.take().expect("a drag");
        let f = drag.ivars();
        let Some(on) = taker(&f.window, f.at.get(), &f.board) else { return false };
        let info = ProtocolObject::from_ref(&*drag);
        let taken = if nothing {
            on.draggingExited(Some(info));
            false
        } else {
            let taken = on.prepareForDragOperation(info) && on.performDragOperation(info);
            if taken {
                on.concludeDragOperation(Some(info));
            }
            taken
        };
        if let Some(source) = &f.source {
            let nobodys: *mut AnyObject = std::ptr::null_mut();
            // SAFETY: a drag's source, which hears of its end; WebKit reads nothing of the session.
            let _: () = unsafe { msg_send![&**source, draggingSession: nobodys, endedAtPoint: f.window.convertPointToScreen(f.at.get()), operation: if taken { op } else { NSDragOperation::None }] };
        }
        taken
    });
    // The page's process reads what was dropped still.
    std::thread::sleep(Duration::from_millis(300));
    turn(v, |_| NSPasteboard::pasteboardWithName(&board_name()).clearContents());
    (op.0, taken)
}

/// The user's drag of what is at `from` of `v`'s document to `to`: the button pressed, the pointer
/// moved, and the button let go. Whether the page began a drag by it, and what became of it.
pub fn drag(v: &Webview, from: (f64, f64), to: (f64, f64)) -> Value {
    let between = |k: f64| (from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
    let mouse = |kind: NSEventType, (x, y): (f64, f64)| {
        turn(v, move |w| {
            // SAFETY: the live view and its window, on the main thread, where `with_webview` runs this.
            let (_, window, at) = unsafe { super::point(w, x, y) };
            super::send(&window, kind, at);
        });
    };
    turn(v, |_| ASKED.set(None));
    mouse(NSEventType::LeftMouseDown, from);
    let mut began = false;
    for k in 1..=10 {
        mouse(NSEventType::LeftMouseDragged, between(f64::from(k) / 20.0));
        began = turn(v, |w| {
            let Some(source) = ASKED.take() else { return false };
            // SAFETY: the live view and its window, on the main thread; a drag's source answers what
            // it lets be done, and WebKit reads nothing of the session.
            unsafe {
                let (_, window, at) = super::point(w, 0.0, 0.0);
                let nobodys: *mut AnyObject = std::ptr::null_mut();
                let mask: NSDragOperation = msg_send![&*source, draggingSession: nobodys, sourceOperationMaskForDraggingContext: NSDraggingContext::WithinApplication];
                begin(Facts { board: NSPasteboard::pasteboardWithName(&board_name()), window, source: Some(source), mask, at: Cell::new(at), items: Cell::new(1) });
            }
            true
        });
        if began {
            break;
        }
    }
    if !began {
        mouse(NSEventType::LeftMouseUp, to);
        return json!({"began": false, "over": 0, "taken": false});
    }
    let (over, taken) = move_and_let_go(v, &[between(0.5), between(0.75), to, to, to, to]);
    json!({"began": true, "over": over, "taken": taken})
}

/// What another application drags is taken over `v`'s document by the points `by`, one event of the
/// pointer at each, and let go at the last: the file `file`, the link `link` or the text `text`. What
/// became of it. One event at a point is a quick hand's: AppKit has only what the view answered of the
/// point before.
pub fn from_outside(v: &Webview, by: &[(f64, f64)], what: &Value) -> Value {
    let own = |k: &str| what[k].as_str().map(str::to_string);
    let (file, link, text) = (own("file"), own("link"), own("text"));
    turn(v, move |w| {
        let board = NSPasteboard::pasteboardWithName(&board_name());
        board.clearContents();
        let object: Retained<ProtocolObject<dyn NSPasteboardWriting>> = match (file, link, text) {
            (Some(f), _, _) => ProtocolObject::from_retained(NSURL::fileURLWithPath(&NSString::from_str(&f))),
            (_, Some(l), _) => ProtocolObject::from_retained(NSURL::URLWithString(&NSString::from_str(&l)).expect("a link")),
            (_, _, t) => ProtocolObject::from_retained(NSString::from_str(&t.unwrap_or_default())),
        };
        assert!(board.writeObjects(&NSArray::from_retained_slice(&[object])), "on the pasteboard");
        // SAFETY: the live view and its window, on the main thread, where `with_webview` runs this.
        let (_, window, at) = unsafe { super::point(w, 0.0, 0.0) };
        begin(Facts { board, window, source: None, mask: NSDragOperation::Every, at: Cell::new(at), items: Cell::new(1) });
    });
    let (over, taken) = move_and_let_go(v, by);
    json!({"over": over, "taken": taken})
}

fn begin(facts: Facts) {
    let this = Dragged::alloc(MainThreadMarker::new().expect("the main thread")).set_ivars(facts);
    // SAFETY: NSObject's own `init`.
    NOW.set(Some(unsafe { msg_send![super(this), init] }));
}
