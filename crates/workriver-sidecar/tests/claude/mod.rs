//! What the cases that measure the real Claude Code CLI share (N3.0: "Measure first; no
//! adapter"): the binary and its version, the frames a case keeps in memory, the findings, the
//! rule every run of the binary is under. No adapter and nothing of the product: a case drives
//! the real binary with the client of [`client`] against the scripted Messages stream of
//! [`stream`], in the temporary directories of [`home`], under the rule of [`home::rule`].
//! Nothing is written to the repository; a failed case's frames are written out only as a dump
//! for debugging ([`Case::finish`]), scrubbed and scanned.
//!
//! A point is `tests/codex/point.rs`, read where it is: an expectation stated up front in parts,
//! a verdict computed only from what the binary did.
#![allow(dead_code)]

pub mod client;
pub mod expected;
pub mod home;
pub mod live;
#[path = "../codex/point.rs"]
pub mod point;
pub mod product;
pub mod rig;
pub mod stream;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The one observation window: a case that waits for a frame that may never come waits this
/// long and then says "not seen within the window".
pub const WINDOW: Duration = Duration::from_secs(10);

/// How long a step the binary always answers (the handshake, a turn's `result` against the
/// scripted stream) may take before the run is not a run: a broken run, not a finding.
pub const STEP: Duration = Duration::from_secs(60);

/// The binary measured: `CLAUDE_BIN`, the file of one version (not the launcher link, which
/// moves at each update). A name with no directory is refused: a versioned file is named by
/// its path.
pub fn binary() -> PathBuf {
    let named = std::env::var_os("CLAUDE_BIN").unwrap_or_else(|| {
        point::broken("CLAUDE_BIN is not set: name the file of the claude version to measure")
    });
    let named = PathBuf::from(named);
    if named.components().count() < 2 {
        point::broken("CLAUDE_BIN names no path: give the versioned file's path");
    }
    match std::fs::metadata(&named) {
        Ok(m) if m.is_file() => named,
        Ok(_) => point::broken("CLAUDE_BIN is not a file"),
        Err(e) => point::broken(format!("CLAUDE_BIN: {e}")),
    }
}

/// The binary of this run and its version.
pub struct Measured {
    pub binary: PathBuf,
    pub version: String,
}

/// The binary and its version, read once per run from the handshake's `claude_code_version`,
/// the binary under the rule like every run.
pub fn measured() -> &'static Measured {
    static M: std::sync::OnceLock<Measured> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let binary = binary();
        let rec = Rec::new();
        let s = stream::Stream::start(rec.clone(), stream::Queue::new().script());
        let home = home::Home::new(&rec, "version");
        let mut c = client::Claude::start(
            &binary,
            &home,
            &s,
            &rec,
            &client::product(&client::new_session()),
            &[],
        );
        let reply = c
            .initialize()
            .unwrap_or_else(|| point::broken("no answer to the handshake"));
        c.close(Duration::from_secs(10));
        let version = reply
            .get("claude_code_version")
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty());
        let version = version
            .unwrap_or_else(|| point::broken("no claude_code_version in the handshake's answer"))
            .to_string();
        Measured { binary, version }
    })
}

/// Every line of a case, both directions, in the order they were read or written, kept in
/// memory. One line of a dump each: `<ms since the case began> <dir> <payload>`, where `dir` is
/// `out` (written to the binary), `in` (its stdout), `err` (its stderr), `model` (what the case
/// keeps of a request the scripted stream received: never a header's value), `note` or
/// `finding`.
///
/// A dump names no path of this machine, no user and no host: every path a run made is
/// registered ([`Rec::hide`]) and replaced by its placeholder in [`Rec::text`], and so are this
/// machine's names ([`machine_names`]). [`private`] is the scan a dump must pass.
#[derive(Clone)]
pub struct Rec {
    t0: Instant,
    lines: Arc<Mutex<Vec<String>>>,
    hidden: Arc<Mutex<Vec<Hidden>>>,
}

/// One thing a dump must not hold and what stands in its place. A name (`bounded`) is replaced
/// only where it stands alone; a path wherever it is. Both in any case.
struct Hidden {
    text: String,
    placeholder: String,
    bounded: bool,
}

impl Hidden {
    fn pattern(&self) -> regex::Regex {
        let e = regex::escape(&self.text);
        let e = if self.bounded {
            format!("(^|[^A-Za-z0-9_-])({e})($|[^A-Za-z0-9_-])")
        } else {
            format!("()({e})()")
        };
        regex::RegexBuilder::new(&e)
            .case_insensitive(true)
            .build()
            .unwrap()
    }
}

/// The account this process runs as, from the password database (`getpwuid_r` of `getuid`):
/// its user name and its home. Never `USER` or `HOME`: a run sets `HOME` to a temporary
/// directory, and the rule, the scrub and the private words are about the user's real one.
pub fn account() -> (String, String) {
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    let mut buf = vec![0 as libc::c_char; 16384];
    // SAFETY: `pw`, `buf` and `out` are ours and live past the call; the buffer's length is
    // passed.
    let rc = unsafe { libc::getpwuid_r(libc::getuid(), &mut pw, buf.as_mut_ptr(), buf.len(), &mut out) };
    if rc != 0 || out.is_null() {
        point::broken(format!("this user is not in the password database (getpwuid_r: {rc})"));
    }
    // SAFETY: on success both fields point into `buf`, NUL-terminated.
    let field = |p: *const libc::c_char| unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned();
    let (name, dir) = (field(pw.pw_name), field(pw.pw_dir));
    if name.is_empty() || !dir.starts_with('/') {
        point::broken("the password database gives this user no name or no home");
    }
    (name, dir)
}

/// This machine's names and their placeholders: the account's home and user
/// ([`account`]), and its host.
pub fn machine_names() -> Vec<(String, &'static str, bool)> {
    let (user, home) = account();
    let mut v = vec![(home, "<home>", false), (user, "<user>", true)];
    let mut hosts = Vec::new();
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is ours and its length is passed.
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } == 0 {
        let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
        let full = String::from_utf8_lossy(&buf[..end]).into_owned();
        hosts.push(full.split('.').next().unwrap_or("").to_string());
        hosts.push(full);
    }
    if cfg!(target_os = "macos") {
        for what in ["LocalHostName", "ComputerName", "HostName"] {
            if let Ok(o) = std::process::Command::new("/usr/sbin/scutil")
                .args(["--get", what])
                .output()
            {
                if o.status.success() {
                    hosts.push(String::from_utf8_lossy(&o.stdout).trim().to_string());
                }
            }
        }
    }
    for h in hosts {
        if !h.is_empty()
            && h != "localhost"
            && !v.iter().any(|(n, _, _)| n.eq_ignore_ascii_case(&h))
        {
            v.push((h, "<host>", true));
        }
    }
    v
}

/// What in `text` names a machine or looks like a secret. Empty when the text is fit for the
/// public repository. What it does not look for: an IP address, an AWS account id, ARN or
/// instance id, an AWS temporary key (`ASIA...`), a path under `/root`, `/opt` or `/tmp`, a
/// mail address. Dumps are not committed; a dump copied back from another machine is read
/// with that in mind.
pub fn private(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (name, placeholder, bounded) in machine_names() {
        let h = Hidden {
            text: name,
            placeholder: placeholder.into(),
            bounded,
        };
        if h.pattern().is_match(text) {
            found.push(format!("this machine's name or home ({placeholder})"));
        }
    }
    let shapes = [
        ("a home directory", r"/Users/[^/<\s]|/home/[^/<\s]"),
        (
            "a temporary directory of the system",
            r"/var/folders/|/private/var/",
        ),
        // `settings.local.json` is a file's name, not a host: a `.local` followed by a dot is none.
        (
            "a host on the local network",
            r"(?i)\b[a-z0-9][a-z0-9-]*\.local($|[^.A-Za-z0-9_-])",
        ),
        (
            "a key or token",
            r"\bsk-[A-Za-z0-9_-]{20,}|\bgh[pousr]_[A-Za-z0-9]{20,}|\bgithub_pat_[A-Za-z0-9_]{20,}|\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}|(?i)bearer [A-Za-z0-9._~+/-]{20,}|\bAKIA[0-9A-Z]{16}\b|\bxox[abprs]-[A-Za-z0-9-]{10,}",
        ),
    ];
    for (what, re) in shapes {
        if let Some(m) = regex::Regex::new(re).unwrap().find(text) {
            let at = text[..m.start()].lines().count().max(1);
            found.push(format!("{what} (line {at})"));
        }
    }
    found
}

impl Rec {
    pub fn new() -> Rec {
        let rec = Rec {
            t0: Instant::now(),
            lines: Arc::new(Mutex::new(Vec::new())),
            hidden: Arc::new(Mutex::new(Vec::new())),
        };
        let exe = std::env::current_exe().unwrap();
        rec.hide(exe.to_str().unwrap(), "<test-binary>");
        for (name, placeholder, bounded) in machine_names() {
            rec.push(name, placeholder, bounded);
        }
        rec
    }

    /// Replaces `path` (and the same path under `/private`) by `placeholder` in what is written.
    pub fn hide(&self, path: &str, placeholder: &str) {
        let bare = path.strip_prefix("/private").unwrap_or(path);
        for p in [format!("/private{bare}"), bare.to_string()] {
            self.push(p, placeholder, false);
        }
    }

    fn push(&self, text: String, placeholder: &str, bounded: bool) {
        let mut h = self.hidden.lock().unwrap();
        if !text.is_empty() && !h.iter().any(|q| q.text.eq_ignore_ascii_case(&text)) {
            h.push(Hidden {
                text,
                placeholder: placeholder.to_string(),
                bounded,
            });
        }
        h.sort_by_key(|q| std::cmp::Reverse(q.text.len()));
    }

    fn ms(&self) -> u64 {
        self.t0.elapsed().as_millis() as u64
    }

    pub fn line(&self, dir: &str, line: &str) {
        let l = format!("{} {dir} {line}", self.ms());
        self.lines.lock().unwrap().push(l);
    }

    pub fn value(&self, dir: &str, body: Value) {
        let l = format!("{} {dir} {body}", self.ms());
        self.lines.lock().unwrap().push(l);
    }

    pub fn note(&self, what: &str, body: Value) {
        self.value("note", json!({"what": what, "value": body}));
    }

    /// Writes the text to `dir/<name>.rec`, unless the scan finds something in it.
    pub fn dump(&self, dir: &Path, name: &str) -> Result<PathBuf, String> {
        let text = self.text();
        let found = private(&text);
        if !found.is_empty() {
            return Err(format!("not written, it would hold {}", found.join(", ")));
        }
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("{name}.rec"));
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn text(&self) -> String {
        let mut s = self.lines.lock().unwrap().join("\n");
        s.push('\n');
        self.scrub(s)
    }

    /// `s` with every path and name registered replaced by its placeholder: the one place.
    pub fn scrub(&self, mut s: String) -> String {
        for h in self.hidden.lock().unwrap().iter() {
            let to = format!("${{1}}{}${{3}}", h.placeholder.replace('$', "$$"));
            for _ in 0..2 {
                s = h.pattern().replace_all(&s, to.as_str()).into_owned();
            }
        }
        s
    }

    /// What may be printed of `s`: scrubbed, and withheld whole if the scan still finds
    /// something in it.
    pub fn out(&self, s: String) -> String {
        let s = self.scrub(s);
        let found = private(&s);
        if found.is_empty() {
            s
        } else {
            format!("  (output withheld: it would hold {})\n", found.join(", "))
        }
    }
}

/// What a case found about one point: what it triggered and saw, and nothing more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Found,
    NotFound,
    NotTriggered,
    Unknown,
}

impl Verdict {
    pub fn word(self) -> &'static str {
        match self {
            Verdict::Found => "found",
            Verdict::NotFound => "not found",
            Verdict::NotTriggered => "not triggered",
            Verdict::Unknown => "unknown",
        }
    }
}

/// One case's run: its name, its frames and its findings.
pub struct Case {
    pub name: String,
    pub rec: Rec,
    pub version: String,
    pub binary: PathBuf,
    findings: Mutex<Vec<(String, Verdict, String)>>,
}

impl Case {
    pub fn new(name: &str) -> Case {
        let m = measured();
        let rec = Rec::new();
        if let Some(dir) = m
            .binary
            .canonicalize()
            .ok()
            .and_then(|b| b.parent().map(Path::to_path_buf))
        {
            rec.hide(dir.to_str().unwrap(), "<claude-install>");
        }
        Case {
            name: name.to_string(),
            rec,
            version: m.version.clone(),
            binary: m.binary.clone(),
            findings: Mutex::new(Vec::new()),
        }
    }

    /// One point: its verdict computed from what it saw; no case gives a verdict of its own.
    pub fn point(&self, p: point::Point) {
        let (v, d) = (p.verdict(), p.detail());
        self.rec.value(
            "finding",
            json!({"point": p.name, "verdict": v.word(), "detail": d}),
        );
        self.findings.lock().unwrap().push((p.name.clone(), v, d));
    }

    pub fn points(&self, ps: Vec<point::Point>) {
        for p in ps {
            self.point(p);
        }
    }

    pub fn findings(&self) -> Vec<(String, Verdict, String)> {
        self.findings.lock().unwrap().clone()
    }

    /// The case's findings, as printed; and, when the case `failed`, its frames written to a
    /// temporary directory of the run. Both through the scrub and the scan.
    pub fn finish(&self, failed: bool) -> String {
        let mut out = String::new();
        for (point, v, detail) in self.findings() {
            out.push_str(&format!("  [{}] {}: {}\n", v.word(), point, detail));
        }
        if failed {
            match self.rec.dump(failed_dir(), &self.name) {
                Ok(p) => out.push_str(&format!("  frames kept: {}\n", p.display())),
                Err(e) => out.push_str(&format!("  frames: {e}\n")),
            }
        }
        self.rec.out(out)
    }
}

/// The one temporary directory of the run that failed cases' frames go to.
pub fn failed_dir() -> &'static Path {
    static D: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    D.get_or_init(|| {
        tempfile::Builder::new()
            .prefix("claude-measure-")
            .tempdir()
            .unwrap()
            .keep()
    })
}

/// Waits until `f` gives something or `limit` passes, looking every 20 ms.
pub fn until<T>(limit: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let end = Instant::now() + limit;
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if Instant::now() >= end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
