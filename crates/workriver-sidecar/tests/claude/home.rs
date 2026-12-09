//! The temporary directories of one run (`HOME`, `CLAUDE_CONFIG_DIR`, `TMPDIR`, the XDG
//! directories and the project), made fresh under the system's temporary directory and
//! removed by their exact path when the run ends; the environment the binary is started with,
//! built from nothing; and the rule every run of the binary is under. Nothing of the user's own
//! Claude directory is read or written, `.env` is never opened, and the key is made up: a
//! scripted run needs no key and touches none.

use std::path::{Path, PathBuf};

/// The made-up key the binary is given. The stand-in compares a request's `x-api-key` with it
/// and keeps only the answer. Short enough that no scan takes it for a real key.
pub const KEY: &str = "sk-ant-madeup-n30";

/// The guide of the product's line (`--append-system-prompt`), marked so a case finds it in
/// what the model is sent.
/// Neutral words: what the model is sent names nothing of this project (the live list sends it).
pub const GUIDE: &str = "GUIDE-MARK-N30: when asked for the guide word, answer RIVER.";

/// The three variables the rig sets and the product does not: without the third the CLI calls
/// `/api/hello` on the base URL and then tries to leave the machine (r8).
pub const RIG: [(&str, &str); 3] = [
    ("DISABLE_AUTOUPDATER", "1"),
    ("DISABLE_TELEMETRY", "1"),
    ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
];

/// The four of workriver's own a tool's shell must see (sidecar.md 2.4), made-up values; with
/// `PATH`, the five of S10's point "the five reach the tool's shell".
pub const FIVE: [(&str, &str); 4] = [
    ("WORKRIVER_AGENT", "a7/1/0123456789ab"),
    ("WORKRIVER_TOKEN", "wrt_madeup_n30"),
    ("WORKRIVER_HOME", "/nonexistent/wr"),
    ("WORKRIVER_PORT", "1"),
];

/// The plain `PATH` the binary is given.
pub const PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

pub struct Home {
    _tmp: tempfile::TempDir,
    pub root: PathBuf,
    pub home: PathBuf,
    pub config: PathBuf,
    pub tmp: PathBuf,
    pub project: PathBuf,
    xdg: [PathBuf; 4],
}

impl Home {
    pub fn new(rec: &super::Rec, name: &str) -> Home {
        let tmp = tempfile::Builder::new()
            .prefix(&format!("{name}-"))
            .tempdir()
            .unwrap();
        // The canonical path: the binary reports paths as the system resolves them.
        let root = tmp.path().canonicalize().unwrap();
        rec.hide(root.to_str().unwrap(), "<run>");
        rec.hide(
            std::env::temp_dir()
                .canonicalize()
                .unwrap()
                .to_str()
                .unwrap(),
            "<tmpdir>",
        );
        let d = |n: &str| root.join(n);
        let (home, config, t, project) = (d("home"), d("config"), d("tmp"), d("project"));
        let xdg = [d("cache"), d("xdgconfig"), d("data"), d("state")];
        for p in [&home, &config, &t, &project].into_iter().chain(xdg.iter()) {
            std::fs::create_dir_all(p).unwrap();
        }
        Home {
            _tmp: tmp,
            root,
            home,
            config,
            tmp: t,
            project,
            xdg,
        }
    }

    /// The environment, from nothing: the directories, a plain `PATH`, the stand-in and the
    /// made-up key, the rig's three, and workriver's four of [`FIVE`].
    pub fn environment(&self, base_url: &str) -> Vec<(String, String)> {
        let s = |p: &Path| p.to_str().unwrap().to_string();
        let mut env: Vec<(String, String)> = vec![
            ("PATH".into(), PATH.into()),
            ("HOME".into(), s(&self.home)),
            ("CLAUDE_CONFIG_DIR".into(), s(&self.config)),
            ("TMPDIR".into(), s(&self.tmp)),
            ("XDG_CACHE_HOME".into(), s(&self.xdg[0])),
            ("XDG_CONFIG_HOME".into(), s(&self.xdg[1])),
            ("XDG_DATA_HOME".into(), s(&self.xdg[2])),
            ("XDG_STATE_HOME".into(), s(&self.xdg[3])),
            ("ANTHROPIC_BASE_URL".into(), base_url.into()),
            ("ANTHROPIC_API_KEY".into(), KEY.into()),
        ];
        env.extend(
            RIG.iter()
                .chain(FIVE.iter())
                .map(|(k, v)| (k.to_string(), v.to_string())),
        );
        env
    }

    /// The project's own `.claude/settings.json`.
    pub fn project_settings(&self, v: &serde_json::Value) {
        let d = self.project.join(".claude");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("settings.json"), v.to_string()).unwrap();
    }

    /// The files under `CLAUDE_CONFIG_DIR`, relative, a directory with a `/`.
    pub fn config_files(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![self.config.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                let rel = p
                    .strip_prefix(&self.config)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                if p.is_dir() {
                    out.push(format!("{rel}/"));
                    stack.push(p);
                } else {
                    out.push(rel);
                }
            }
        }
        out.sort();
        out
    }

    /// Whether the session `id` has its conversation file under `projects/`.
    pub fn session_file(&self, id: &str) -> bool {
        self.config_files()
            .iter()
            .any(|f| f.starts_with("projects/") && f.ends_with(&format!("/{id}.jsonl")))
    }
}

/// The rule every run of the binary is under (macOS, `sandbox-exec`): the process is **killed
/// at its first connection to anything but this machine and at its first name lookup**
/// through the system's resolver; reading the user's own Claude and Codex directories, the
/// keychains and any `.env` is denied. `c0_the_rule_kills` shows the kill and the read
/// denial. It holds the network and these five reads and nothing more: no write is denied,
/// every other file of the user is readable, every Unix socket and port of this machine is
/// reachable, and a process started through launchd is outside it. The home is the account's, from the password database ([`super::account`]),
/// never `HOME`, which a run sets to a temporary one; the text is never written to a dump.
pub fn rule() -> String {
    rule_of(&super::account().1)
}

/// [`rule`] with its read denials under `home`.
pub fn rule_of(home: &str) -> String {
    format!(
        r#"(version 1)
(allow default)
(deny network-outbound (with send-signal SIGKILL))
(allow network-outbound (remote unix-socket))
(deny network-outbound (literal "/private/var/run/mDNSResponder") (with send-signal SIGKILL))
(allow network-outbound (remote ip "localhost:*"))
(deny file-read* (subpath "{home}/.claude"))
(deny file-read* (literal "{home}/.claude.json"))
(deny file-read* (subpath "{home}/.codex"))
(deny file-read* (subpath "{home}/Library/Keychains"))
(deny file-read* (regex #"/\.env$"))
"#
    )
}

/// Whether the machine itself holds the rule: Linux, with `CLAUDE_MACHINE_RULE=1` (a
/// throwaway machine whose firewall lets the user the tests run as reach 127.0.0.1 and
/// nothing else), **and the rig has seen it**, once a process, before any run: a direct
/// connection to an address outside refused and a name lookup failing ([`machine_seen`]).
/// The variable without that is broken, never taken on its word.
pub fn machine_rule() -> bool {
    if !(cfg!(target_os = "linux") && std::env::var("CLAUDE_MACHINE_RULE").as_deref() == Ok("1")) {
        return false;
    }
    static SEEN: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    SEEN.get_or_init(|| {
        let curl = |url: &str| {
            std::process::Command::new("/usr/bin/curl")
                .args(["-s", "-o", "/dev/null", "--max-time", "5", "--noproxy", "*", url])
                .env_clear()
                .env("PATH", PATH)
                .status()
                .unwrap_or_else(|e| super::point::broken(format!("curl to see the machine's rule: {e}")))
                .code()
        };
        let (direct, lookup) = (curl("http://192.0.2.1/"), curl("http://wr-n30-rule-check.invalid/"));
        if !machine_seen(direct, lookup) {
            super::point::broken(format!(
                "CLAUDE_MACHINE_RULE=1, yet the machine does not hold the rule: a direct \
                 connection gave {direct:?} (refused is 7), a name lookup {lookup:?} (failed is 6)"
            ));
        }
    });
    true
}

/// What [`machine_rule`] must see: curl's codes for a direct connection outside (7, refused)
/// and a name lookup (6, not resolved).
pub fn machine_seen(direct: Option<i32>, lookup: Option<i32>) -> bool {
    direct == Some(7) && lookup == Some(6)
}

/// `program` under `rule`: through `sandbox-exec` on macOS; as it is where the machine holds
/// the rule ([`machine_rule`], seen by the rig). Anywhere else a run of the binary is
/// refused, never run without a rule.
pub fn under(rule: String, program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("/usr/bin/sandbox-exec");
        c.arg("-p").arg(rule).arg(program);
        c
    } else if machine_rule() {
        std::process::Command::new(program)
    } else {
        super::point::broken(
            "no rule here: sandbox-exec is macOS's, and on Linux only a machine that holds the \
             rule (CLAUDE_MACHINE_RULE=1, set by its run script) runs the real binary",
        )
    }
}
