//! The evidence of a run: text files only (the API's answers as JSON, the daemon's log, the
//! verdicts), each scrubbed before it is written and scanned after; one tarball. **Nothing
//! that could hold a secret is copied as it is**: no SQLite file, no harness configuration.
//!
//! The scrub replaces, wherever they stand: every secret the run knows by value (the key in
//! the environment, the page session's bearer), the run directory, the account's home and
//! name, this machine's host names; and by shape: Anthropic keys, Bedrock API keys (short and
//! long term), AWS access key ids, ARNs, twelve-digit numbers (an account id's shape), EC2
//! host names, and the values of workriver's own tokens in an environment; every run of exactly
//! twelve digits (an account id's shape, wherever it stands, beside another or not) and EC2's
//! resource ids (`i-…`, `vol-…`, `eni-…`, `sg-…`, …). The scan then looks for every one of
//! them again, in each file's bytes and its name: a file that still holds one fails the run,
//! and no tarball is written. What the rig prints (its summary, a broken run's reason: what
//! SSM keeps of a run) goes through the same scrub ([`say`]).

use std::path::{Path, PathBuf};

use regex::Regex;

#[derive(Clone)]
pub struct Scrub {
    /// Exact texts and their placeholders, longest first.
    exact: Vec<(String, &'static str)>,
    shapes: Vec<(Regex, &'static str)>,
}

/// The names of the environment variables whose values are secrets, when the runner has them.
pub const SECRET_VARS: [&str; 5] = ["ANTHROPIC_API_KEY", "AWS_BEARER_TOKEN_BEDROCK", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN", "AWS_ACCESS_KEY_ID"];

impl Scrub {
    pub fn new(run: &Path, secrets: &[String]) -> Scrub {
        let (user, home) = crate::shim::account();
        let mut exact: Vec<(String, &'static str)> = secrets.iter().filter(|s| s.len() >= 8).map(|s| (s.clone(), "<secret>")).collect();
        for v in SECRET_VARS {
            if let Ok(s) = std::env::var(v)
                && s.len() >= 8
            {
                exact.push((s, "<secret>"));
            }
        }
        let mut runs = vec![run.display().to_string()];
        if let Ok(c) = run.canonicalize() {
            runs.push(c.display().to_string());
        }
        for r in runs {
            // Also as a harness names a folder in a file name: every `/` a `-` (Claude Code's
            // per-project folders).
            exact.push((r.replace('/', "-"), "<run>"));
            exact.push((r, "<run>"));
        }
        exact.push((home, "<home>"));
        for h in hosts() {
            exact.push((h, "<host>"));
        }
        if user.len() >= 3 {
            exact.push((user, "<user>"));
        }
        exact.sort_by_key(|(s, _)| std::cmp::Reverse(s.len()));
        let shape = |p: &str| Regex::new(p).unwrap();
        let shapes = vec![
            (shape(r"\b(?:(?:127|10)\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01])|192\.168|169\.254)(?:\.\d{1,3}){2}\b"), "<address>"),
            (shape(r#"("WORKRIVER_[A-Z_]*TOKEN"\s*:\s*)"[^"]*""#), "$1\"<token>\""),
            (shape(r"(WORKRIVER_[A-Z_]*TOKEN=)[^\s\x22']+"), "${1}<token>"),
            // A bearer written out (an agent's own token, if a command shows it expanded).
            (shape(r"(Bearer\s+)[A-Za-z0-9._~+/=\-]{8,}"), "${1}<token>"),
            (shape(r"sk-ant-[A-Za-z0-9_\-]{6,}"), "<key>"),
            (shape(r"bedrock-api-key-[A-Za-z0-9+/=_\-]{8,}"), "<key>"),
            (shape(r"ABSK[A-Za-z0-9+/=]{16,}"), "<key>"),
            (shape(r"\b(AKIA|ASIA)[A-Z0-9]{16}\b"), "<aws-key-id>"),
            (shape(r#"arn:aws[a-z\-]*:[^\s"',]*"#), "<arn>"),
            (shape(r"\bip-\d{1,3}-\d{1,3}-\d{1,3}-\d{1,3}(\.[A-Za-z0-9.\-]+)?"), "<host>"),
            (shape(r"\b(i|vol|eni|sg|subnet|vpc|snap|ami|r)-(?:[0-9a-f]{17}|[0-9a-f]{8})\b"), "<${1}-id>"),
        ];
        Scrub { exact, shapes }
    }

    pub fn apply(&self, text: &str) -> String {
        let mut s = text.to_owned();
        for (from, to) in &self.exact {
            s = s.replace(from.as_str(), to);
        }
        for (re, to) in &self.shapes {
            s = re.replace_all(&s, *to).into_owned();
        }
        // Each whole run of digits, read as a whole: twelve is an account id's shape, and
        // nothing of a run is eaten by its neighbour's match.
        digits().replace_all(&s, |c: &regex::Captures| if c[0].len() == 12 { "<twelve-digits>".to_owned() } else { c[0].to_owned() }).into_owned()
    }

    /// What of the scrubbed text still matches: none, or the first finding's kind.
    pub fn left(&self, text: &str) -> Option<String> {
        for (from, to) in &self.exact {
            if text.contains(from.as_str()) {
                return Some(format!("a {to} by value"));
            }
        }
        for (re, to) in &self.shapes {
            if re.find_iter(text).any(|m| !m.as_str().contains('<')) {
                return Some(format!("a {to} by shape"));
            }
        }
        if digits().find_iter(text).any(|m| m.as_str().len() == 12) {
            return Some("a run of twelve digits".into());
        }
        None
    }
}

/// Every maximal run of ASCII digits.
fn digits() -> Regex {
    Regex::new(r"[0-9]+").unwrap()
}

/// The scrub of what the rig prints, once the run knows its secrets ([`set`]).
static SAID: std::sync::Mutex<Option<Scrub>> = std::sync::Mutex::new(None);

/// What [`say`] scrubs with from now on.
pub fn set(scrub: &Scrub) {
    *SAID.lock().unwrap() = Some(scrub.clone());
}

/// A line of the rig's own output, scrubbed (before [`set`]: of the account, the host and the
/// shapes alone).
pub fn scrubbed(line: &str) -> String {
    let held = SAID.lock().unwrap().clone();
    held.unwrap_or_else(|| Scrub::new(Path::new("/nonexistent-run"), &[])).apply(line)
}

/// Prints a line of the rig's own output, scrubbed.
pub fn say(line: &str) {
    println!("{}", scrubbed(line));
}

/// This machine's host names, long and short.
fn hosts() -> Vec<String> {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is ours; its length is passed.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if rc != 0 {
        return Vec::new();
    }
    let name = String::from_utf8_lossy(&buf[..buf.iter().position(|b| *b == 0).unwrap_or(0)]).into_owned();
    let mut v = vec![name.clone()];
    if let Some((short, _)) = name.split_once('.') {
        v.push(short.to_owned());
    }
    v.retain(|h| h.len() >= 3 && h != "localhost");
    v
}

/// The evidence folder of a run.
pub struct Evidence {
    pub dir: PathBuf,
    scrub: Scrub,
}

impl Evidence {
    pub fn new(dir: PathBuf, scrub: Scrub) -> Evidence {
        std::fs::create_dir_all(&dir).unwrap();
        Evidence { dir, scrub }
    }

    /// Writes `name` (a path under the folder) scrubbed; a text that still holds a secret after
    /// the scrub is a broken run.
    pub fn write(&self, name: &str, text: &str) {
        let clean = self.scrub.apply(text);
        if let Some(what) = self.scrub.left(&clean) {
            crate::broken(format!("{name} still holds {what} after the scrub: nothing is written"));
        }
        let p = self.dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, clean).unwrap();
    }

    pub fn output(&self, id: &str, rows: &serde_json::Value) -> usize {
        let text = serde_json::to_string_pretty(rows).unwrap();
        // Count on the original. An exact value or a Bearer header can mask a key first.
        let count = self.scrub.shapes.iter()
            .filter(|(_, replacement)| *replacement == "<key>")
            .map(|(re, _)| re.find_iter(&text).count())
            .sum();
        self.write(&format!("output-{id}.json"), &text);
        count
    }

    pub fn json(&self, name: &str, v: &serde_json::Value) {
        self.write(name, &serde_json::to_string_pretty(v).unwrap());
    }

    /// One tarball of the folder at `out`, its name `name`; every file scanned once more first.
    pub fn pack(&self, out: &Path, name: &str) -> PathBuf {
        for e in walk(&self.dir) {
            let rel = e.strip_prefix(&self.dir).unwrap().display().to_string();
            if let Some(what) = self.scrub.left(&rel) {
                crate::broken(format!("a file's name holds {what}: no tarball"));
            }
            let text = std::fs::read_to_string(&e).unwrap_or_else(|_| crate::broken(format!("{rel} is not text")));
            if let Some(what) = self.scrub.left(&text) {
                crate::broken(format!("{rel} holds {what}: no tarball"));
            }
        }
        if let Some(what) = self.scrub.left(name) {
            crate::broken(format!("the tarball's name holds {what}"));
        }
        std::fs::create_dir_all(out).unwrap();
        let tar = out.join(format!("{name}.tar.gz"));
        // Made once: an archive of the same name is never written over (each run names its own).
        if tar.exists() {
            crate::broken(format!("{name}.tar.gz exists already: each run names its own"));
        }
        // Only the scanned files may leave. macOS tar otherwise adds
        // AppleDouble entries beside them, even beside the root folder.
        let mut pack = std::process::Command::new("tar");
        if cfg!(target_os = "macos") {
            pack.env("COPYFILE_DISABLE", "1").args(["--no-xattrs", "--uid=0", "--gid=0"]);
        } else {
            pack.args(["--owner=0", "--group=0"]);
        }
        let ok = pack.args(["--numeric-owner", "-czf"]).arg(&tar).arg("-C")
            .arg(self.dir.parent().unwrap()).arg(self.dir.file_name().unwrap()).status().is_ok_and(|s| s.success());
        if !ok {
            crate::broken("tar failed");
        }
        tar
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() { stack.push(p) } else { out.push(p) }
        }
    }
    out
}

/// The largest answer body the API log keeps whole; a larger one keeps its size and its head.
pub const KEPT_BODY: usize = 64 * 1024;

/// The bytes one case's API log keeps; past them an exchange is counted, not kept.
pub const CASE_LOG_BUDGET: usize = 4 * 1024 * 1024;

/// The API log of a run: every exchange, bounded (run 2's paid-3 kept 160 MB of polls).
#[derive(Default)]
pub struct Log {
    pub entries: Vec<serde_json::Value>,
    /// Where the case being run began in `entries`.
    case_from: usize,
    /// The bytes the case's kept exchanges take, and what its budget left out.
    case_bytes: usize,
    omitted: u64,
    omitted_bytes: u64,
}

impl Log {
    /// A case begins: its exchanges are those kept from here on.
    pub fn begin(&mut self) -> usize {
        self.case_from = self.entries.len();
        (self.case_bytes, self.omitted, self.omitted_bytes) = (0, 0, 0);
        self.case_from
    }

    /// Adds one API exchange. An output read keeps the rows' count and first and last `seq` only
    /// (output.json holds every row); an exchange equal to the last one of the same method and
    /// path adds to its `repeats`; a body over `KEPT_BODY` keeps its size and head; past the
    /// case's `CASE_LOG_BUDGET` an exchange is counted, with its size, and not kept.
    pub fn keep(&mut self, mut entry: serde_json::Value) {
        let path = entry["path"].as_str().unwrap_or("").to_owned();
        if entry["method"] == "GET" && path.contains("/output") {
            let items = entry["got"]["items"].as_array().cloned().unwrap_or_default();
            let seq = |v: Option<&serde_json::Value>| v.and_then(|r| r["seq"].as_u64());
            entry["got"] = serde_json::json!({"items": items.len(), "first_seq": seq(items.first()), "last_seq": seq(items.last()), "older": entry["got"]["older"].clone()});
        }
        let text = entry["got"].to_string();
        if text.len() > KEPT_BODY {
            let head: String = text.chars().take(2048).collect();
            entry["got"] = serde_json::json!({"bytes": text.len(), "head": head});
        }
        if let Some(last) = self.entries.iter_mut().rev().find(|e| e["method"] == entry["method"] && e["path"] == entry["path"]) {
            if last["status"] == entry["status"] && last["sent"] == entry["sent"] && last["got"] == entry["got"] {
                last["repeats"] = serde_json::json!(last["repeats"].as_u64().unwrap_or(0) + 1);
                return;
            }
        }
        // The array's comma counted with each entry.
        let size = entry.to_string().len() + 1;
        if self.case_bytes + size > CASE_LOG_BUDGET {
            self.omitted += 1;
            self.omitted_bytes += size as u64;
            return;
        }
        self.case_bytes += size;
        self.entries.push(entry);
    }

    /// The case's exchanges, and what its budget left out (count, bytes).
    pub fn case(&self) -> (Vec<serde_json::Value>, serde_json::Value) {
        (self.entries[self.case_from..].to_vec(), serde_json::json!({"count": self.omitted, "bytes": self.omitted_bytes}))
    }
}
