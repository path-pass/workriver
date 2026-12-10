//! What the cases that measure the real Codex share (sidecar.md 14.1.3, commit 4): the binary
//! and its version, the frames a case keeps in memory, the findings, the one observation window.
//! No adapter and nothing of the product: a case drives the real binary with the client of
//! [`client`] against the scripted model of [`stream`], in the temporary directories of
//! [`home`]. Nothing is written to the repository; a case's frames are written out only as a
//! dump for debugging ([`Case::finish`]).
#![allow(dead_code)]

pub mod asks;
pub mod client;
pub mod expected;
pub mod home;
pub mod mcp;
pub mod point;
pub mod product;
pub mod rig;
pub mod stream;
pub mod whole;
#[path = "../common/daemon.rs"]
pub mod daemon;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The one observation window (rule M, 4): a case that waits for a frame that may never come
/// waits this long and then writes "unknown: not seen in <the window>".
pub const WINDOW: Duration = Duration::from_secs(10);

/// How long a step the binary always answers (a reply to a call of ours, a turn's first
/// request to the model) may take before the run is not a run: a broken run, not a finding.
pub const STEP: Duration = Duration::from_secs(30);

/// The binary measured: `CODEX_BIN` (a path, or a name looked up on `PATH`), else `codex` on
/// `PATH`. A runner installs several versions and runs the same cases against each.
pub fn binary() -> PathBuf {
    let named = std::env::var_os("CODEX_BIN").unwrap_or_else(|| "codex".into());
    let named = PathBuf::from(named);
    if named.components().count() > 1 {
        return named;
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|d| d.join(&named))
        // A place that cannot be looked at is not skipped for a later one on PATH.
        .find(|p| match std::fs::metadata(p) {
            Ok(m) => m.is_file(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => panic!("{}: {e}", p.display()),
        })
        .unwrap_or_else(|| panic!("no {} on PATH: set CODEX_BIN to the codex binary to measure", named.display()))
}

/// The binary of this run and its version.
pub struct Measured {
    pub binary: PathBuf,
    pub version: String,
}

/// The binary and its version, read once per run from the handshake: `initialize`'s
/// `userAgent` is `<client name>/<version> (...)`.
pub fn measured() -> &'static Measured {
    static M: std::sync::OnceLock<Measured> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let binary = binary();
        let rec = Rec::new();
        let home = home::Home::new(&rec, "http://127.0.0.1:9/v1", "", "", "");
        let mut c = client::Codex::start(&binary, &home, &rec, &[]);
        let reply = c.handshake(false);
        c.close();
        let agent = reply["userAgent"].as_str().unwrap_or_default();
        let version = agent.split_once('/').and_then(|(_, v)| v.split(' ').next()).filter(|v| !v.is_empty());
        let version = version.unwrap_or_else(|| panic!("no version in the handshake's userAgent {agent:?}")).to_string();
        Measured { binary, version }
    })
}

/// The largest line read from the binary in this run, its bytes and its method (M11).
pub static LARGEST: Mutex<(usize, String)> = Mutex::new((0, String::new()));

/// Every line of a case, both directions, in the order they were read or written, kept in
/// memory for the case's assertions. One line of a dump each: `<ms since the case began> <dir> <payload>`, where `dir` is `out`
/// (written to the binary), `in` (its stdout), `err` (its stderr), `model` (what the case keeps
/// of a request the scripted stream received), `note` (what the test itself observed, such as a
/// process read of the system) or `finding`. For `out`, `in` and `err` the payload is the line
/// exactly as it went, so a replay reads the bytes as received; for the others it is JSON.
///
/// A dump names no path of this machine, no user and no host: it may be pasted into a report.
/// Every path a run made is registered ([`Rec::hide`]) and replaced by its placeholder when the
/// text is made ([`Rec::text`], the one place), and so are this machine's names
/// ([`machine_names`]), whatever else held them. [`private`] is the scan a dump must pass.
#[derive(Clone)]
pub struct Rec {
    t0: Instant,
    lines: Arc<Mutex<Vec<String>>>,
    hidden: Arc<Mutex<Vec<Hidden>>>,
}

/// One thing a dump must not hold and what stands in its place. A name (`bounded`) is
/// replaced only where it stands alone, so that a short one does not cut a longer word; a
/// path wherever it is. Both in any case: the system's paths and names ignore it.
struct Hidden {
    text: String,
    placeholder: String,
    bounded: bool,
}

impl Hidden {
    fn pattern(&self) -> regex::Regex {
        let e = regex::escape(&self.text);
        let e = if self.bounded { format!("(^|[^A-Za-z0-9_-])({e})($|[^A-Za-z0-9_-])") } else { format!("()({e})()") };
        regex::RegexBuilder::new(&e).case_insensitive(true).build().unwrap()
    }
}

/// This machine's names and their placeholders: its home directory, its user, and its host as
/// `hostname` gives it, its short form, and (on macOS) the local host and computer names.
pub fn machine_names() -> Vec<(String, &'static str, bool)> {
    let mut v = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        v.push((home.to_string_lossy().into_owned(), "<home>", false));
    }
    if let Ok(user) = std::env::var("USER") {
        v.push((user, "<user>", true));
    }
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
            if let Ok(o) = std::process::Command::new("/usr/sbin/scutil").args(["--get", what]).output() {
                if o.status.success() {
                    hosts.push(String::from_utf8_lossy(&o.stdout).trim().to_string());
                }
            }
        }
    }
    for h in hosts {
        if !h.is_empty() && h != "localhost" && !v.iter().any(|(n, _, _)| n.eq_ignore_ascii_case(&h)) {
            v.push((h, "<host>", true));
        }
    }
    v
}

/// What in `text` names a machine or looks like a secret: this machine's names in any case, a
/// home or temporary directory of any machine, a host on the local network, and the shapes of
/// common keys and tokens. Empty when the text is fit for the public repository.
pub fn private(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (name, placeholder, bounded) in machine_names() {
        let h = Hidden { text: name, placeholder: placeholder.into(), bounded };
        if h.pattern().is_match(text) {
            found.push(format!("this machine's name or home ({placeholder})"));
        }
    }
    let shapes = [
        ("a home directory", r"/Users/[^/<\s]|/home/[^/<\s]"),
        ("a temporary directory of the system", r"/var/folders/|/private/var/"),
        ("a host on the local network", r"(?i)\b[a-z0-9][a-z0-9-]*\.local\b"),
        ("a key or token", r"\bsk-[A-Za-z0-9_-]{20,}|\bgh[pousr]_[A-Za-z0-9]{20,}|\bgithub_pat_[A-Za-z0-9_]{20,}|\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}|(?i)bearer [A-Za-z0-9._~+/-]{20,}|\bAKIA[0-9A-Z]{16}\b|\bxox[abprs]-[A-Za-z0-9-]{10,}"),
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
        let rec = Rec { t0: Instant::now(), lines: Arc::new(Mutex::new(Vec::new())), hidden: Arc::new(Mutex::new(Vec::new())) };
        // This test binary (the MCP server and the witness Codex starts) and its directory.
        let exe = std::env::current_exe().unwrap();
        rec.hide(exe.to_str().unwrap(), "<test-binary>");
        for (name, placeholder, bounded) in machine_names() {
            rec.push(name, placeholder, bounded);
        }
        rec
    }

    /// Replaces `path` (and the same path under `/private`, as the system resolves it) by
    /// `placeholder` in what is written.
    pub fn hide(&self, path: &str, placeholder: &str) {
        let bare = path.strip_prefix("/private").unwrap_or(path);
        for p in [format!("/private{bare}"), bare.to_string()] {
            self.push(p, placeholder, false);
        }
    }

    fn push(&self, text: String, placeholder: &str, bounded: bool) {
        let mut h = self.hidden.lock().unwrap();
        if !text.is_empty() && !h.iter().any(|q| q.text.eq_ignore_ascii_case(&text)) {
            h.push(Hidden { text, placeholder: placeholder.to_string(), bounded });
        }
        // The longest first, so that a path is never cut by a shorter one inside it.
        h.sort_by_key(|q| std::cmp::Reverse(q.text.len()));
    }

    fn ms(&self) -> u64 {
        self.t0.elapsed().as_millis() as u64
    }

    /// A line of the binary's pipes, as text.
    pub fn line(&self, dir: &str, line: &str) {
        if dir == "in" {
            let mut m = LARGEST.lock().unwrap();
            if line.len() > m.0 {
                let f: Value = serde_json::from_str(line).unwrap_or(Value::Null);
                let what = f.get("method").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| "a reply".into());
                *m = (line.len(), what);
            }
        }
        let l = format!("{} {dir} {line}", self.ms());
        self.lines.lock().unwrap().push(l);
    }

    /// A value of the test's own (a model request's body, a note, a finding).
    pub fn value(&self, dir: &str, body: Value) {
        let l = format!("{} {dir} {body}", self.ms());
        self.lines.lock().unwrap().push(l);
    }

    pub fn note(&self, what: &str, body: Value) {
        self.value("note", json!({"what": what, "value": body}));
    }

    pub fn len(&self) -> usize {
        self.lines.lock().unwrap().len()
    }

    /// Writes the text to `dir/<name>.rec`, unless the scan finds something in it: then
    /// nothing is written and the error says what.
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
            // A bounded match takes the character after it: a second pass finds a name that
            // follows another at once.
            for _ in 0..2 {
                s = h.pattern().replace_all(&s, to.as_str()).into_owned();
            }
        }
        s
    }
}

/// What a case found about one point (rule M): what it triggered and saw, and nothing more.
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

/// One case's run: its name (its dump's file name), its frames and its findings.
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
        let (binary, version) = (m.binary.clone(), m.version.clone());
        let rec = Rec::new();
        // Where the binary is installed (Codex puts a directory of its own first in a tool's PATH).
        // The package's directory: the binary is in its `bin`.
        if let Some(dir) = binary.canonicalize().ok().and_then(|b| b.parent().and_then(Path::parent).map(Path::to_path_buf)) {
            rec.hide(dir.to_str().unwrap(), "<codex-install>");
        }
        Case { name: name.to_string(), rec, version, binary, findings: Mutex::new(Vec::new()) }
    }

    /// One point: its verdict computed from what it saw ([`point::Point::verdict`]); no case
    /// gives a verdict of its own.
    pub fn point(&self, p: point::Point) {
        self.record(&p.name, p.verdict(), p.detail());
    }

    fn record(&self, point: &str, verdict: Verdict, detail: String) {
        self.rec.value("finding", json!({"point": point, "verdict": verdict.word(), "detail": detail}));
        self.findings.lock().unwrap().push((point.to_string(), verdict, detail));
    }

    pub fn findings(&self) -> Vec<(String, Verdict, String)> {
        self.findings.lock().unwrap().clone()
    }

    /// The case's findings, as printed; and, when the case `failed`, its frames written to a
    /// temporary directory of the run, for debugging only. Both go out only through the scrub
    /// and the scan ([`Rec::out`]).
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

impl Rec {
    /// What may be printed of `s`: scrubbed, and withheld whole if the scan still finds
    /// something in it (the same rule as a dump's).
    pub fn out(&self, s: String) -> String {
        let s = self.scrub(s);
        let found = private(&s);
        if found.is_empty() { s } else { format!("  (output withheld: it would hold {})\n", found.join(", ")) }
    }
}

/// The one temporary directory of the run that failed cases' frames go to, made by the run
/// and left in place for whoever reads them. No caller-given path.
pub fn failed_dir() -> &'static Path {
    static D: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    D.get_or_init(|| tempfile::Builder::new().prefix("codex-measure-").tempdir().unwrap().keep())
}

/// One line of a dump: its time, its direction and its payload.
pub fn parse(line: &str) -> Option<(u64, &str, &str)> {
    let mut it = line.splitn(3, ' ');
    Some((it.next()?.parse().ok()?, it.next()?, it.next().unwrap_or("")))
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
