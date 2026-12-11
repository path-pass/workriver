//! What the stand-ins of `codex_real` and `claude_real` need of their parent modules, for the
//! acceptance rig: a record that keeps what the stand-in was sent (no dump is written from it)
//! and the account's name and home from the password database. The stand-ins themselves
//! (`codex/stream.rs`, `claude/stream.rs`, `claude/home.rs`) are included unchanged.

use std::sync::{Arc, Mutex};

use serde_json::Value;

/// What a stand-in was sent, in order: `(what, body)`. Kept in memory for the run; the
/// evidence takes only the count of requests.
#[derive(Clone, Default)]
pub struct Rec {
    pub values: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Rec {
    pub fn value(&self, what: &str, body: Value) {
        self.values.lock().unwrap().push((what.to_owned(), body));
    }

    /// The stand-ins' homes name a path to hide from a dump: the rig scrubs its whole run
    /// directory anyway ([`crate::evidence`]).
    pub fn hide(&self, _path: &str, _placeholder: &str) {}

    pub fn count(&self) -> usize {
        self.values.lock().unwrap().len()
    }
}

/// The account's name and home, from the password database (never `HOME`, which the rig
/// sets to a temporary one).
pub fn account() -> (String, String) {
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    let mut buf = vec![0 as libc::c_char; 16384];
    // SAFETY: `pw`, `buf` and `out` are ours and live past the call; the buffer's length is
    // passed.
    let rc = unsafe { libc::getpwuid_r(libc::getuid(), &mut pw, buf.as_mut_ptr(), buf.len(), &mut out) };
    if rc != 0 || out.is_null() {
        crate::broken(format!("this user is not in the password database (getpwuid_r: {rc})"));
    }
    // SAFETY: on success both fields point into `buf`, NUL-terminated.
    let field = |p: *const libc::c_char| unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned();
    (field(pw.pw_name), field(pw.pw_dir))
}
