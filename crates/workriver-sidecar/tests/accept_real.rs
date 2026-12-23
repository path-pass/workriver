//! The real-model acceptance of what next has merged (docs/design/next/accept.md): one harness's
//! agent driven end to end through the page's own API: a project's manager, started by the
//! development daemon (`workriver-next seed --harness NAME=PATH`) with the real binary under
//! its real adapter, given messages, its cards answered, stopped and closed, every verdict read
//! from what the API and the agent's folder show; never by eye.
//!
//! Two modes, one code path:
//! - `ACCEPT=dry`: the real binary against the stand-in already in the tree (Codex: the
//!   scripted Responses stream of `codex/stream.rs`; Claude: the scripted Messages stream of
//!   `claude/stream.rs`), each case's script pushed before its prompt. No model, no account,
//!   no cost. On macOS the daemon runs under the sandbox rule of `claude/home.rs`.
//! - `ACCEPT=live`: the same cases against a real model, **only on a Linux machine that holds
//!   the rule** (`CLAUDE_MACHINE_RULE=1`, seen by the rig: no direct connection out, no name
//!   lookup; the model is reached through the proxy the run script set up). Refused on macOS.
//!
//! The variables (all required unless said):
//! - `ACCEPT_HARNESS`: `codex` or `claude`; `ACCEPT_BIN`: the harness's binary (absolute);
//!   `ACCEPT_NEXT`: the `workriver-next` binary (absolute); `ACCEPT_OUT`: where the tarball goes.
//! - `ACCEPT_CASES`: case ids, comma-separated, in the order to run (default: the harness's
//!   first batch, `accept/cases.rs`).
//! - live: `ACCEPT_MODEL`; Codex: `ACCEPT_CODEX_CONFIG`, the `config.toml` to run with (it must
//!   turn the question feature on); Claude: `ANTHROPIC_BASE_URL` (run.sh gives the key broker on
//!   loopback: accept-ec2.md 2.2) and `ANTHROPIC_API_KEY` (its placeholder; the key itself never
//!   reaches the rig).
//!   Proxy variables (`HTTPS_PROXY`, `HTTP_PROXY`, `NO_PROXY`), `AWS_REGION` and
//!   `AWS_BEARER_TOKEN_BEDROCK` are passed to the daemon when set; nothing else of the runner's
//!   environment is. `ACCEPT_PATH` (optional) goes before the daemon's plain `PATH`.
//!
//! Exit: 0 every case passed or was not triggered (the model did not do the action: said);
//! 1 a case failed; 2 the rig could not run (nothing judged); **3 a budget, quota or sign-in
//! failure was seen: the run stopped there, no prompt after it, nothing tried again**. Every
//! prompt is sent once. Exit 7 is a CLI rig stop with partial evidence.
//! Without `ACCEPT` it runs nothing and exits 0 (`cargo test --workspace`
//! builds and runs it so).

#![allow(dead_code)]

#[path = "accept/api.rs"]
mod api;
#[path = "accept/cases.rs"]
mod cases;
#[path = "accept/questions.rs"]
mod questions;
#[path = "accept/product.rs"]
mod product;
#[path = "accept/daemon.rs"]
mod daemon;
#[path = "accept/evidence.rs"]
mod evidence;
#[path = "accept/report.rs"]
mod report;
#[path = "accept/shell.rs"]
mod shell;
#[path = "accept/shim.rs"]
mod shim;

/// The Codex stand-in, as `codex_real` has it.
mod codex {
    pub use crate::shim::Rec;
    pub mod point {
        pub fn broken(why: impl std::fmt::Display) -> ! {
            crate::broken(why)
        }
    }
    pub mod stream;
}

/// The Claude stand-in and its home and rule, as `claude_real` has them.
mod claude {
    pub use crate::codex::point;
    pub use crate::shim::{Rec, account};
    pub mod home;
    pub mod stream;
}

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// The rig cannot go on: exit 2, nothing judged after it.
pub fn broken(why: impl std::fmt::Display) -> ! {
    eprintln!("{}", evidence::scrubbed(&format!("accept: BROKEN: {why}")));
    daemon::end_on_broken();
    std::process::exit(2)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Harness {
    Codex,
    Claude,
}

impl Harness {
    pub fn name(self) -> &'static str {
        match self {
            Harness::Codex => "codex",
            Harness::Claude => "claude",
        }
    }

    /// The version whose lists the cases were written against (rule M): a run on another
    /// version is said in the verdicts and the summary, not refused (the acceptance's purpose is
    /// to see what breaks), and no expected list of `*_real` is compared here.
    pub fn version(self) -> &'static str {
        match self {
            Harness::Codex => "0.174.0",
            Harness::Claude => "2.1.340",
        }
    }
}

fn var(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| broken(format!("{name} is not set")))
}

fn absolute(name: &str) -> PathBuf {
    let p = PathBuf::from(var(name));
    if !p.is_absolute() || !p.exists() {
        broken(format!("{name} must be an absolute path that exists"));
    }
    p
}

/// The run directory: short (a Unix socket path is bounded), private, under `TMPDIR`.
fn run_dir() -> PathBuf {
    let base = std::env::temp_dir();
    let dir = tempfile::Builder::new().prefix("acc-").tempdir_in(&base).unwrap_or_else(|e| broken(format!("the run directory: {e}"))).keep();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    dir.canonicalize().unwrap()
}

/// The stand-in of a dry run, its script a queue each case fills before its prompt.
pub enum Stand {
    Codex(codex::stream::Stream, codex::stream::Queue),
    Claude(claude::stream::Stream, claude::stream::Queue),
}

#[path = "accept/round.rs"]
mod round;

fn environment(run: &Path, harness: Harness, live: bool) -> (Vec<(String, String)>, PathBuf, PathBuf, PathBuf, PathBuf) {
    let d = |n: &str| {
        let p = run.join(n);
        std::fs::create_dir_all(&p).unwrap();
        p
    };
    let (home, data, codex_home, config, tmp) = (d("home"), run.join("data"), d("codex"), d("claude"), d("tmp"));
    let s = |p: &Path| p.display().to_string();
    let mut env: Vec<(String, String)> = vec![
        // A plain PATH; `ACCEPT_PATH` before it (the machine's Node, which the npm-installed
        // harnesses run on).
        ("PATH".into(), match std::env::var("ACCEPT_PATH") {
            Ok(p) => format!("{p}:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"),
            Err(_) => "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin".into(),
        }),
        ("HOME".into(), s(&home)),
        ("TMPDIR".into(), s(&tmp)),
        // Claude Code keeps its task output under its own temporary root, not `TMPDIR`.
        ("CLAUDE_CODE_TMPDIR".into(), s(&tmp)),
        ("SHELL".into(), "/bin/sh".into()),
        ("CODEX_HOME".into(), s(&codex_home)),
        ("CLAUDE_CONFIG_DIR".into(), s(&config)),
        ("XDG_CACHE_HOME".into(), s(&d("xdg/cache"))),
        ("XDG_CONFIG_HOME".into(), s(&d("xdg/config"))),
        ("XDG_DATA_HOME".into(), s(&d("xdg/data"))),
        ("XDG_STATE_HOME".into(), s(&d("xdg/state"))),
    ];
    env.extend(claude::home::RIG.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    for k in ["HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "https_proxy", "http_proxy", "no_proxy", "AWS_REGION", "AWS_BEARER_TOKEN_BEDROCK", "ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL"] {
        if let Ok(v) = std::env::var(k) {
            if !live && (k.contains("BEARER") || k.starts_with("ANTHROPIC_")) {
                broken(format!("{k} is set in a dry run: a dry run touches no key and reaches its stand-in alone"));
            }
            env.push((k.into(), v));
        }
    }
    // A dry Codex on macOS runs outside the rule (`daemon.rs`): every proxy variable at a
    // closed port, the stand-in on 127.0.0.1 exempt, as `codex/client.rs` starts it.
    if !live && harness == Harness::Codex && cfg!(target_os = "macos") {
        env.retain(|(k, _)| !k.to_ascii_lowercase().ends_with("_proxy"));
        for p in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"] {
            env.push((p.into(), "http://127.0.0.1:9".into()));
        }
        for p in ["NO_PROXY", "no_proxy"] {
            env.push((p.into(), "127.0.0.1,localhost".into()));
        }
    }
    (env, data, codex_home, config, tmp)
}

// For this round root checked only the metadata block. Neither the
// proxy nor the no-DNS probe belongs to a directly connected machine.
fn direct_path() -> bool {
    cfg!(target_os = "linux") && std::env::args().nth(1).is_some()
        && std::env::var("ACCEPT_CASES").as_deref() == Ok("cli_path")
}

fn main() {
    if matches!(std::env::args().nth(1).as_deref(), Some("app-server" | "-p")) && std::env::var_os("WORKRIVER_AGENT").is_some() {
        return lead::run();
    }
    let Ok(mode) = std::env::var("ACCEPT") else {
        println!("accept: ACCEPT is not set (dry or live): nothing is run");
        return;
    };
    let live = match mode.as_str() {
        "dry" => false,
        "live" => true,
        m => broken(format!("ACCEPT={m}: dry or live")),
    };
    if live && !cfg!(target_os = "linux") {
        broken("a live run is made only on a throwaway Linux machine that holds the rule");
    }
    let harness = match var("ACCEPT_HARNESS").as_str() {
        "codex" => Harness::Codex,
        "claude" => Harness::Claude,
        h => broken(format!("ACCEPT_HARNESS={h}: codex or claude")),
    };
    let bin = absolute("ACCEPT_BIN");
    // The rule first, before anything runs a binary: seen on Linux, sandbox-exec on macOS.
    if cfg!(target_os = "linux") && !direct_path() && !claude::home::machine_rule() {
        broken("this Linux machine does not hold the rule (CLAUDE_MACHINE_RULE=1, set by the run script after it set the rule up)");
    }

    if let Some(stage) = std::env::args().nth(1) {
        return round::stage(&stage, harness, &bin, live);
    }
    let next = absolute("ACCEPT_NEXT");
    let out = PathBuf::from(var("ACCEPT_OUT"));
    let model = if live { Some(var("ACCEPT_MODEL")) } else { None };
    let chosen: Vec<&'static cases::Case> = match std::env::var("ACCEPT_CASES") {
        Ok(list) => list.split(',').map(|id| cases::by_id(harness, id.trim()).unwrap_or_else(|| broken(format!("no case {id} for {}", harness.name())))).collect(),
        Err(_) => cases::first_batch(harness),
    };
    for (i, c) in chosen.iter().enumerate() {
        if chosen[..i].iter().any(|d| d.id == c.id) {
            broken(format!("case {} is named twice: each case runs once a run", c.id));
        }
    }
    let run = run_dir();
    // The run's own name, in its archive's: given by the machine's run script (which made it),
    // else the run directory's own unique part. Never two archives of one name.
    let run_id = match std::env::var("ACCEPT_RUN_ID") {
        Ok(id) if !id.is_empty() && id.len() <= 40 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') => id,
        Ok(id) => broken(format!("ACCEPT_RUN_ID {id:?}: lower-case letters, digits and '-', at most 40")),
        Err(_) => run.file_name().unwrap().to_string_lossy().trim_start_matches("acc-").to_ascii_lowercase(),
    };
    let (mut env, data, codex_home, config, tmp) = environment(&run, harness, live);
    let rec = shim::Rec::default();
    let stand = if live {
        match harness {
            Harness::Codex => {
                let text = std::fs::read_to_string(absolute("ACCEPT_CODEX_CONFIG")).unwrap_or_else(|e| broken(format!("ACCEPT_CODEX_CONFIG: {e}")));
                if !text.contains("default_mode_request_user_input = true") {
                    broken("ACCEPT_CODEX_CONFIG does not turn the question feature on (default_mode_request_user_input = true)");
                }
                std::fs::write(codex_home.join("config.toml"), text).unwrap();
            }
            Harness::Claude => {
                if std::env::var("ANTHROPIC_API_KEY").is_err() {
                    broken("ANTHROPIC_API_KEY (the broker's placeholder) is not set");
                }
            }
        }
        None
    } else {
        Some(match harness {
            Harness::Codex => {
                let q = codex::stream::Queue::new();
                let stream = codex::stream::Stream::start_on(rec.clone(), q.script(), daemon::free_port());
                let config = scripted_codex(&stream.base_url(), "gpt-6.2-sol");
                std::fs::write(codex_home.join("config.toml"), config).unwrap();
                Stand::Codex(stream, q)
            }
            Harness::Claude => {
                let q = claude::stream::Queue::new();
                let stream = claude::stream::Stream::start_on(rec.clone(), q.script(), daemon::free_port());
                env.push(("ANTHROPIC_BASE_URL".into(), stream.base_url()));
                env.push(("ANTHROPIC_API_KEY".into(), claude::home::KEY.into()));
                Stand::Claude(stream, q)
            }
        })
    };

    let ev_dir = run.join(format!("accept-{}-{}", harness.name(), mode));
    // The scrub is made once the session's bearer is known (below); until then nothing is
    // written to the evidence.
    let log = run.join("serve.log");

    // Prepare the local harness path before the first start. Only the
    // page runs during setup, with none of the run's secrets.
    let setup_env: Vec<(String, String)> = env.iter().filter(|(k, _)| !evidence::SECRET_VARS.contains(&k.as_str())).cloned().collect();
    let seeded = daemon::command(&next, harness == Harness::Codex)
        .args(["seed", "--profile", "empty", "--data"]).arg(&data)
        .arg("--harness").arg(format!("{}={}", harness.name(), bin.display()))
        .env_clear().envs(setup_env.iter().map(|(k, v)| (k, v))).output().unwrap();
    if !seeded.status.success() { broken(String::from_utf8_lossy(&seeded.stderr)); }
    let first = daemon::Daemon::start(&next, &data, &setup_env, None, &log);
    let password = product::password();
    api::Api::setup(&data, &password);
    let api = api::Api::sign_in(first.port, &password);
    let first_token = api.secret().to_owned();
    let m = json!({"harness": harness.name(), "model": model});
    let (status, made) = api.post("/api/projects", &json!({"title": "accept", "manager": m, "lead": m}));
    if status != 200 {
        broken(format!("the project was not added: {status} {made}"));
    }
    let project = made.pointer("/project/id").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| broken(format!("the project's id is not in {made}")));
    let mut pre_log = api.log.lock().unwrap().entries.clone();
    if let Err(e) = first.stop() {
        broken(e);
    }
    // The manager's folder, and for Claude the project settings with the ask rules the cases
    // need (under `auto` Claude asks only for an ask rule, a question or an MCP form: 5B.7).
    let dir = data.join("projects").join(&project);
    std::fs::create_dir_all(&dir).unwrap();
    if harness == Harness::Claude {
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(dir.join(".claude/settings.json"), cases::CLAUDE_SETTINGS).unwrap();
        // The allow rule goes to the user's settings (the run's own config folder): an
        // untrusted project's `allow` entries are ignored (5B, row 8).
        std::fs::write(config.join("settings.json"), cases::CLAUDE_USER_SETTINGS).unwrap();
    }

    // The machine now starts the manager on the real binary.
    let daemon = daemon::Daemon::start(&next, &data, &env, Some(harness), &log);
    let api = api::Api::sign_in(daemon.port, &password);
    let scrub = evidence::Scrub::new(&run, &[password, first_token, api.secret().to_owned()]);
    evidence::set(&scrub);
    let ev = evidence::Evidence::new(ev_dir.clone(), scrub);
    pre_log.retain(|e| e["path"] != "/api/sign-in");
    ev.json("setup/first-start.json", &Value::Array(pre_log));

    let mut r = cases::Run::new(api.clone(), harness, live, project.clone(), dir.clone(), tmp.clone(), stand, rec.clone(), &ev);
    let up = r.manager_up();
    ev.json("setup/up.json", &up);
    let runs = up.get("runs_version").and_then(Value::as_str).unwrap_or("").to_owned();
    evidence::say(&format!("accept: {} up, version {runs} (cases written against {})", harness.name(), harness.version()));

    let mut results: Vec<Value> = Vec::new();
    let mut stopped = None;
    for case in &chosen {
        evidence::say(&format!("accept: case {} ...", case.id));
        let v = r.case(case);
        evidence::say(&format!("accept: case {}: {}", case.id, v.word()));
        results.push(json!({"case": case.id, "prompts": case.prompts, "verdict": v.word(), "why": v.why(), "seen": r.seen.clone(), "usage": r.usage.clone(), "calls_omitted": r.calls_omitted.clone(), "only_real": case.only_real, "stand_in": case.stand_in}));
        if let cases::Verdict::Stopped(why) = &v {
            stopped = Some(why.clone());
            break;
        }
    }

    // 3. The end: the agent closed (unless a case closed it), the daemon stopped, evidence packed.
    if !r.closed {
        r.close_quietly();
    }
    ev.json("api.json", &Value::Array(api.log.lock().unwrap().entries.clone()));
    let all_rows = r.all_rows();
    ev.json("output.json", &Value::Array(all_rows));
    let stop = daemon.stop();
    ev.write("serve.log", &std::fs::read_to_string(&log).unwrap_or_default());
    let summary = json!({"harness": harness.name(), "mode": mode, "model": model, "runs_version": runs, "written_against": harness.version(), "stand_in_requests": rec.count(), "cases": results, "stopped": stopped, "daemon_stop": stop.as_ref().err()});
    ev.json("summary.json", &summary);
    let tar = ev.pack(&out, &format!("accept-{}-{}-{run_id}", harness.name(), mode));
    evidence::say(&format!("accept: evidence {}", tar.file_name().unwrap().display()));
    for c in &results {
        evidence::say(&format!("  {:<14} {:<14} {}", c["case"].as_str().unwrap_or(""), c["verdict"].as_str().unwrap_or(""), c["why"].as_str().unwrap_or("")));
        for seen in c["seen"].as_array().into_iter().flatten() {
            evidence::say(&format!("  {:<14} {:<14} seen: {}", "", "", seen.as_str().unwrap_or("")));
        }
    }
    if let Err(e) = stop {
        broken(e);
    }
    let code = if stopped.is_some() {
        3
    } else if results.iter().any(|c| c["verdict"] == "FAIL") {
        1
    } else {
        0
    };
    // The run directory goes; the tarball stays.
    let _ = std::fs::remove_dir_all(&run);
    std::process::exit(code);
}

fn scripted_codex(base_url: &str, model: &str) -> String {
    // As `codex/home.rs` writes it, the question feature on; credentials in the
    // run's files, never the keychain (it runs outside the rule on macOS). No retry
    // setting: the live provider (Codex's built-in `amazon-bedrock`) takes none, so
    // dry runs Codex's defaults as live does (cases `rate_limit` and
    // `unauthorized` count what a refusal costs).
    format!(
        "model = \"{model}\"\nmodel_provider = \"scripted\"\nmodel_reasoning_effort = \"low\"\ncheck_for_update_on_startup = false\ncli_auth_credentials_store = \"file\"\n\n[model_providers.scripted]\nname = \"Scripted stream\"\nbase_url = \"{}\"\nwire_api = \"responses\"\n\n[analytics]\nenabled = false\n\n[features]\nenable_request_compression = false\ndefault_mode_request_user_input = true\n",
        base_url
    )
}

#[path = "accept/path_script.rs"]
mod path_script;
#[path = "accept/path_verdict.rs"]
mod path_verdict;
#[path = "accept/judge.rs"]
mod judge;
#[path = "accept/lead.rs"]
mod lead;
#[path = "accept/script.rs"]
mod script;
#[path = "accept/control.rs"]
mod control;
