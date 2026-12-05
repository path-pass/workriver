//! The temporary directories of one run: `HOME`, `CODEX_HOME`, `TMPDIR` and the thread's
//! working directory, made fresh and removed by their exact path when the run ends. Nothing
//! of the user's own Codex directory is read or written.

use std::path::PathBuf;

/// The made-up value where a user's secret would be (F0's control): the environment of an
/// MCP server's entry in the temporary `config.toml`.
pub const SENTINEL: &str = "made-up-sentinel-6b1f0c2e";

pub struct Home {
    _tmp: tempfile::TempDir,
    pub root: PathBuf,
    pub home: PathBuf,
    pub codex: PathBuf,
    pub work: PathBuf,
    pub tmp: PathBuf,
}

impl Home {
    /// The directories, and a `config.toml` that points the model at `base_url` and keeps
    /// the binary off the network: no retries, no update check, no analytics, no request
    /// compression (the stream reads the bodies as sent). `top` goes among the top-level
    /// keys, `features` under `[features]`, `tables` after every table.
    pub fn new(rec: &super::Rec, base_url: &str, top: &str, features: &str, tables: &str) -> Home {
        let tmp = tempfile::Builder::new().prefix("wr-codex-").tempdir().unwrap();
        // The canonical path: the binary reports paths as the system resolves them.
        let root = tmp.path().canonicalize().unwrap();
        rec.hide(root.to_str().unwrap(), "<run>");
        // The system's temporary directory too (the binary may name it, or a sibling).
        rec.hide(std::env::temp_dir().canonicalize().unwrap().to_str().unwrap(), "<tmpdir>");
        let (home, codex, work, t) = (root.join("home"), root.join("codex"), root.join("work"), root.join("tmp"));
        for d in [&home, &codex, &work, &t] {
            std::fs::create_dir_all(d).unwrap();
        }
        let config = format!(
            r#"model = "gpt-6.2-sol"
model_provider = "scripted"
model_reasoning_effort = "low"
check_for_update_on_startup = false
{top}

[model_providers.scripted]
name = "Scripted stream"
base_url = "{base_url}"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = 0

[analytics]
enabled = false

[features]
enable_request_compression = false
{features}

{tables}
"#
        );
        std::fs::write(codex.join("config.toml"), config).unwrap();
        Home { _tmp: tmp, root, home, codex, work, tmp: t }
    }

    /// Appends to the temporary `config.toml`.
    pub fn append(&self, text: &str) {
        let p = self.codex.join("config.toml");
        let mut s = std::fs::read_to_string(&p).unwrap();
        s.push('\n');
        s.push_str(text);
        s.push('\n');
        std::fs::write(p, s).unwrap();
    }

    pub fn work_str(&self) -> String {
        self.work.to_str().unwrap().to_string()
    }
}
