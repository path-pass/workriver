//! The live list's own rig (plan 2.1, L0 to L4): run only when `CLAUDE_LIVE` names the
//! wrapper that gives the binary its key. Nothing here reads, prints or keeps the key, the
//! wrapper's text or any `.env`; the wrapper is started as the program, the binary's arguments
//! after it.
//!
//! A live run cannot be killed at its first outside connection: it must reach the API. So the
//! binary runs under [`rule`], which kills it at a connection to anything but this machine and
//! at a name lookup as the scripted rule does, and reaches the API only through [`Proxy`], a
//! CONNECT proxy on 127.0.0.1 that lets one host through (`api.anthropic.com:443`) and refuses
//! every other; the proxy keeps of each request only its host and whether it went through.
//! `l0_preflight` shows both refusals (the control) before the wrapper is started.
//!
//! Every live case first runs its own lines and prompts against the stand-in and reads what
//! the model would be sent ([`private_words`]): no user name, no home path, no host name, no
//! repository name. Any found: the case is broken before anything is paid.
//!
//! The budget: at most [`BUDGET`] prompts in all the live cases together, counted in a file of
//! the run directory; a failure for budget, quota or authentication stops the whole list (a
//! file says so and every later case refuses to start). No retry.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::Value;

/// The one host a live run may reach.
pub const API: &str = "api.anthropic.com";

/// The most prompts the live list may send, all cases together (the manager's 24).
pub const BUDGET: u32 = 24;

/// The model a live case runs on first; the other only where the first cannot make the case.
pub const SMALL: &str = "claude-haiku-5-5";
pub const LARGER: &str = "claude-sonnet-5-5";

/// The wrapper `CLAUDE_LIVE` names, or none: the live cases are then broken, never run.
pub fn wrapper() -> PathBuf {
    match std::env::var_os("CLAUDE_LIVE") {
        Some(p) if Path::new(&p).is_file() => PathBuf::from(p),
        _ => super::point::broken("CLAUDE_LIVE names no wrapper: the live list is not run"),
    }
}

/// The directory of the run's shared counts (`TMPDIR`, one short directory).
fn ledger() -> PathBuf {
    std::env::temp_dir().canonicalize().unwrap()
}

/// Refuses to go on when an earlier live case stopped the list.
pub fn not_stopped() {
    let p = ledger().join("claude-live-stopped");
    if p.exists() {
        super::point::broken(format!(
            "the live list was stopped: {}",
            std::fs::read_to_string(&p).unwrap_or_default()
        ));
    }
}

/// Stops the live list (budget, quota or authentication) and breaks the case.
pub fn stop(why: &str) -> ! {
    std::fs::write(ledger().join("claude-live-stopped"), why).unwrap();
    super::point::broken(format!("the live list stops: {why}"))
}

/// Counts one prompt about to be sent; refuses past the budget. The count after it.
pub fn spend(case: &str) -> u32 {
    not_stopped();
    let p = ledger().join("claude-live-prompts");
    let text = std::fs::read_to_string(&p).unwrap_or_default();
    let n = text.lines().count() as u32;
    if n >= BUDGET {
        stop(&format!("the budget of {BUDGET} prompts is spent"));
    }
    std::fs::write(&p, format!("{text}{case}\n")).unwrap();
    n + 1
}

/// What the ledger counted, by case.
pub fn spent() -> Vec<(String, u32)> {
    let text = std::fs::read_to_string(ledger().join("claude-live-prompts")).unwrap_or_default();
    let mut out: Vec<(String, u32)> = Vec::new();
    for l in text.lines() {
        match out.iter_mut().find(|(c, _)| c == l) {
            Some(e) => e.1 += 1,
            None => out.push((l.to_string(), 1)),
        }
    }
    out
}

/// Whether a frame says the key's budget, quota or authentication failed: the list stops.
pub fn refused(f: &Value) -> Option<String> {
    let words = [
        "credit",
        "quota",
        "billing",
        "budget",
        "authentication",
        "invalid x-api-key",
        "permission_error",
        "rate_limit",
    ];
    let err = f.get("error").and_then(Value::as_str).map(str::to_string);
    let text = match f.get("type").and_then(Value::as_str) {
        Some("result") if f.get("is_error") == Some(&Value::Bool(true)) => Some(f.to_string()),
        Some("assistant") if err.is_some() => Some(f.to_string()),
        Some("system") if f.get("subtype").and_then(Value::as_str) == Some("api_retry") => {
            Some(f.to_string())
        }
        _ => None,
    }?;
    let low = text.to_lowercase();
    words.iter().find(|w| low.contains(*w)).map(|w| {
        format!(
            "a frame names {w:?} ({})",
            err.unwrap_or_else(|| "no error field".into())
        )
    })
}

/// This machine's own words that what the model is sent must not hold: the user's name, the
/// home path, the host's names, the repository's name. Read at run time; never written down.
pub fn private_words() -> Vec<String> {
    let mut out = Vec::new();
    for v in ["USER", "LOGNAME", "HOME"] {
        if let Ok(s) = std::env::var(v) {
            if s.len() > 2 {
                out.push(s);
            }
        }
    }
    let mut buf = [0u8; 256];
    // SAFETY: a buffer of its stated length.
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } == 0 {
        let h = String::from_utf8_lossy(&buf[..buf.iter().position(|b| *b == 0).unwrap_or(0)])
            .into_owned();
        if let Some(short) = h.split('.').next() {
            if short.len() > 2 {
                out.push(short.to_string());
            }
        }
    }
    // The repository: its folder's name and the project's own name.
    if let Some(top) = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .and_then(Path::file_name)
    {
        out.push(top.to_string_lossy().into_owned());
    }
    out.push("workriver".into());
    out.sort();
    out.dedup();
    out
}

/// Which of [`private_words`] a text holds (case ignored), by index only: the words are never
/// shown.
pub fn private_in(text: &str) -> Vec<usize> {
    let low = text.to_lowercase();
    private_words()
        .iter()
        .enumerate()
        .filter(|(_, w)| low.contains(&w.to_lowercase()))
        .map(|(i, _)| i)
        .collect()
}

/// The live rule (macOS, `sandbox-exec`): as the scripted rule, killed at a connection to
/// anything but this machine and at a name lookup; reading the user's Claude and Codex
/// directories and the keychains denied. It does not deny `.env` (the wrapper may read its
/// own); nothing of this test reads one.
pub fn rule() -> String {
    super::home::rule()
        .lines()
        .filter(|l| !l.contains(r#"/\.env$"#))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// A CONNECT proxy on 127.0.0.1 that lets [`API`]`:443` through and refuses everything else.
/// Where the machine holds the rule it is not this process's: the tests' user cannot reach the
/// API, so the proxy runs as another user, set up by the machine (n3-ec2), and is named by
/// `CLAUDE_LIVE_PROXY` (its URL) and `CLAUDE_LIVE_PROXY_LOG` (a file it appends a line
/// `host<TAB>yes|no` to for each request: the host only).
pub struct Proxy {
    pub port: u16,
    /// Each request's host, and whether it went through.
    pub log: Arc<Mutex<Vec<(String, bool)>>>,
    /// The outside proxy's log and its length when this rig began.
    file: Option<(std::path::PathBuf, u64)>,
}

impl Proxy {
    pub fn start() -> Proxy {
        if super::home::machine_rule() {
            return Proxy::outside();
        }
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        assert_ne!(port, 47820, "never the daemon's port");
        let log: Arc<Mutex<Vec<(String, bool)>>> = Arc::default();
        let lg = log.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let lg = lg.clone();
                std::thread::spawn(move || {
                    let _ = serve(s, &lg);
                });
            }
        });
        Proxy {
            port,
            log,
            file: None,
        }
    }

    fn outside() -> Proxy {
        let var = |v: &str| {
            std::env::var(v).unwrap_or_else(|_| {
                super::point::broken(format!("{v} is not set: the machine's proxy is named by it"))
            })
        };
        let url = var("CLAUDE_LIVE_PROXY");
        let port: u16 = url
            .strip_prefix("http://127.0.0.1:")
            .and_then(|p| p.trim_end_matches('/').parse().ok())
            .unwrap_or_else(|| {
                super::point::broken("CLAUDE_LIVE_PROXY must be http://127.0.0.1:<port>")
            });
        assert_ne!(port, 47820, "never the daemon's port");
        let path = std::path::PathBuf::from(var("CLAUDE_LIVE_PROXY_LOG"));
        let from = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Proxy {
            port,
            log: Arc::default(),
            file: Some((path, from)),
        }
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn hosts(&self) -> Vec<(String, bool)> {
        let Some((path, from)) = &self.file else {
            return self.log.lock().unwrap().clone();
        };
        // Every read fails loudly: a log that cannot be read is no evidence of "no host".
        let all = std::fs::read(path).unwrap_or_else(|e| {
            super::point::broken(format!("the machine's proxy log cannot be read: {e}"))
        });
        parse_log(&all[(*from as usize).min(all.len())..])
    }
}

/// The outside proxy's lines, `host<TAB>yes|no`.
pub fn parse_log(bytes: &[u8]) -> Vec<(String, bool)> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(h, ok)| (h.to_string(), ok == "yes"))
        .collect()
}

fn serve(mut s: TcpStream, log: &Mutex<Vec<(String, bool)>>) -> std::io::Result<()> {
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if s.read(&mut b)? == 0 || head.len() > 16384 {
            return Ok(());
        }
        head.push(b[0]);
    }
    let text = String::from_utf8_lossy(&head);
    let mut first = text.lines().next().unwrap_or("").split_whitespace();
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    // The host only: never a path or a query.
    let hostport = target
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or("");
    let host = hostport
        .rsplit_once(':')
        .map_or(hostport, |(h, _)| h)
        .to_string();
    let ok = method == "CONNECT" && hostport == format!("{API}:443");
    log.lock().unwrap().push((host, ok));
    if !ok {
        s.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        return Ok(());
    }
    let up = TcpStream::connect(hostport)?;
    s.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
    let (mut a, mut b2) = (s.try_clone()?, up.try_clone()?);
    let (mut s2, mut up2) = (s, up);
    let t = std::thread::spawn(move || {
        let _ = std::io::copy(&mut a, &mut up2);
        let _ = up2.shutdown(Shutdown::Write);
    });
    let _ = std::io::copy(&mut b2, &mut s2);
    let _ = s2.shutdown(Shutdown::Write);
    let _ = t.join();
    Ok(())
}
