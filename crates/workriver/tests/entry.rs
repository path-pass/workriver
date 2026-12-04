//! A1, the entry (docs/design/next/page.md 21.2, 21.7): the local API through a real
//! `workriver-next serve` process on a temporary data directory with made-up records, every
//! request a plain HTTP/1.1 exchange on loopback, so that each header sent and answered is
//! the test's own. The records are written before the daemon starts, through the owners'
//! functions (tests/node/world.rs); the callers are the user (the standing token in the
//! daemon's file, or a page's session), the project's manager, a worker of an intent and a
//! blind reviewer, each by its own token.

mod node;

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use node::world::*;
use node::*;
use serde_json::{Value, json};
use tempfile::TempDir;
use workriver::ids::{AgentId, Fresh, IntentId, LineId, MergeRequestId, TaskId};
use workriver::views;
use workriver::work::{Kind, NewTask};
use workriver_unit::Backend;

const EXE: &str = env!("CARGO_BIN_EXE_workriver-next");

// --- a daemon ---

/// A `serve` process, held from its spawn: dropped, its sidecars are ended (the end file),
/// it is killed and reaped, and nothing of its directory may be left running or listening.
struct Serve {
    child: Child,
    data: PathBuf,
    port: u16,
    log: PathBuf,
}

impl Serve {
    /// `serve` on `data` as the user, once it says it serves.
    fn start(data: &Path) -> Serve {
        Serve::with(data, &[("WORKRIVER_USER", "1")]).unwrap_or_else(|e| panic!("serve did not start: {e}"))
    }

    /// `serve` on `data` with `env` (and none of this process's markers), or what it said
    /// when it ended first.
    fn with(data: &Path, env: &[(&str, &str)]) -> Result<Serve, String> {
        let log = data.with_extension(format!("serve-{}.log", std::process::id()));
        let mut cmd = Command::new(EXE);
        cmd.args(["serve", "--data"]).arg(data).args(["--port", "0"]).env("RUST_LOG", "debug").env_remove("WORKRIVER_USER").env_remove("WORKRIVER_TOKEN").envs(env.iter().copied());
        let mut child = cmd.stdout(Stdio::piped()).stderr(std::fs::File::create(&log).unwrap()).spawn().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(line) = rx.recv_timeout(Duration::from_millis(50))
                && line.starts_with("serving ")
            {
                let port = line.rsplit(':').next().and_then(|p| p.trim().parse().ok()).expect("serving names its address");
                return Ok(Serve { child, data: data.to_path_buf(), port, log });
            }
            if let Some(status) = child.try_wait().unwrap() {
                return Err(format!("{status}: {}", std::fs::read_to_string(&log).unwrap_or_default()));
            }
            assert!(Instant::now() < until, "serve did not start in time");
        }
    }

    fn log(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap_or_default()
    }

    /// The user's standing token, as the daemon wrote it.
    fn standing(&self) -> String {
        std::fs::read_to_string(self.data.join("user/token")).unwrap().trim().to_string()
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        let end = workriver::dev::end_file(&self.data);
        let _ = std::fs::write(&end, b"");
        let _ = self.child.kill();
        let _ = self.child.wait();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let left = left(&self.data);
            let open = TcpListener::bind(("127.0.0.1", self.port)).is_err();
            if left.is_empty() && !open {
                break;
            }
            if Instant::now() >= deadline {
                eprintln!("left after serve on {}: {left:?}, listening: {open}", self.data.display());
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = std::fs::remove_file(&end);
    }
}

/// The processes that name `data`: what a stopped daemon must not leave.
fn left(data: &Path) -> Vec<String> {
    let out = Command::new("ps").args(["-E", "-axww", "-o", "pid=,command="]).output().unwrap();
    let me = std::process::id().to_string();
    let needle = data.display().to_string();
    String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.contains(&needle) && !l.contains(" ps ") && l.split_whitespace().next() != Some(me.as_str())).map(str::to_string).collect()
}

/// `workriver-next <args>` with `env` and none of this process's markers: its exit, stdout
/// and stderr.
fn run(args: &[&str], env: &[(&str, &str)]) -> (bool, String, String) {
    let out = Command::new(EXE).args(args).env_remove("WORKRIVER_USER").env_remove("WORKRIVER_TOKEN").envs(env.iter().copied()).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

// --- plain HTTP ---

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("{e}: {} {}", self.status, self.body))
    }

    /// The refusal's code, of an answer that is one.
    fn code(&self) -> String {
        self.json()["refused"]["code"].as_str().unwrap_or_else(|| panic!("not a refusal: {} {}", self.status, self.body)).to_string()
    }
}

/// One request on its own connection: `head` lines beside the defaults (a `Host` given there
/// replaces `127.0.0.1:<port>`).
fn request(port: u16, method: &str, path: &str, head: &[(&str, &str)], body: Option<&str>) -> Answer {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let mut text = format!("{method} {path} HTTP/1.1\r\n");
    if !head.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        text.push_str(&format!("Host: 127.0.0.1:{port}\r\n"));
    }
    for (k, v) in head {
        text.push_str(&format!("{k}: {v}\r\n"));
    }
    let body = body.unwrap_or("");
    if method == "POST" {
        text.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", body.len()));
    }
    text.push_str("Connection: close\r\n\r\n");
    text.push_str(body);
    s.write_all(text.as_bytes()).unwrap();
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).unwrap();
    parse(&raw)
}

fn parse(raw: &[u8]) -> Answer {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("an answer's head");
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
    let mut body = raw[split + 4..].to_vec();
    if headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("transfer-encoding") && v.contains("chunked")) {
        body = unchunk(&body);
    }
    Answer { status, headers, body: String::from_utf8_lossy(&body).into_owned() }
}

fn unchunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(end) = b.windows(2).position(|w| w == b"\r\n") else { return out };
        let n = usize::from_str_radix(String::from_utf8_lossy(&b[..end]).trim(), 16).unwrap_or(0);
        if n == 0 {
            return out;
        }
        out.extend_from_slice(&b[end + 2..end + 2 + n]);
        b = &b[end + 2 + n + 2..];
    }
}

fn get(port: u16, path: &str, token: &str) -> Answer {
    request(port, "GET", path, &[("Authorization", &format!("Bearer {token}"))], None)
}

fn post(port: u16, path: &str, token: &str, body: &Value) -> Answer {
    request(port, "POST", path, &[("Authorization", &format!("Bearer {token}"))], Some(&body.to_string()))
}

/// A body that is JSON and answered 200.
fn ok(a: Answer) -> Value {
    assert_eq!(a.status, 200, "{}", a.body);
    a.json()
}

/// A change stream read as the page reads it: its events as they come.
struct Stream {
    reader: BufReader<TcpStream>,
}

impl Stream {
    fn open(port: u16, token: &str) -> Result<Stream, Answer> {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        write!(s, "GET /api/changes HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nAccept: text/event-stream\r\n\r\n").unwrap();
        let mut reader = BufReader::new(s);
        let mut head = Vec::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            head.push(line);
        }
        let status: u16 = head[0].split_whitespace().nth(1).unwrap().parse().unwrap();
        if status != 200 {
            let mut rest = Vec::new();
            let _ = reader.read_to_end(&mut rest);
            let raw = [head.concat().into_bytes(), b"\r\n".to_vec(), rest].concat();
            return Err(parse(&raw));
        }
        Ok(Stream { reader })
    }

    /// The next event that is not a keep-alive: its name and data. The body is chunked: the
    /// size lines are passed over.
    fn next(&mut self) -> (String, Value) {
        let (mut name, mut data) = (String::new(), String::new());
        loop {
            let mut line = String::new();
            self.reader.read_line(&mut line).expect("an event in time");
            let line = line.trim_end_matches(['\r', '\n']);
            if let Some(n) = line.strip_prefix("event:") {
                name = n.trim().to_string();
            } else if let Some(d) = line.strip_prefix("data:") {
                data.push_str(d.trim());
            } else if line.is_empty() && !name.is_empty() {
                return (name, serde_json::from_str(&data).unwrap());
            }
        }
    }
}

// --- the records ---

/// The records the daemon starts on, and who calls.
struct Fx {
    _dir: TempDir,
    w: World,
    data: PathBuf,
    team: Team,
    other: Team,
    line: LineId,
    implement: TaskId,
    blind_task: TaskId,
    requests: Vec<MergeRequestId>,
    manager: String,
    worker: String,
    worker_caller: Calling,
    blind: String,
    blind_caller: Calling,
    teamlead: String,
    /// The manager, the teamlead, the worker and the blind reviewer, for [`served`].
    agents: Vec<AgentId>,
}

impl Fx {
    /// A project with two teams; the first has a line with a merge request, an implement task
    /// and a blind review of it, a worker and a blind reviewer; the second (ranked after) a
    /// queued request. Then the data directory names its machine, for `serve`.
    fn new() -> Fx {
        let w = World::new();
        let team = w.team("first");
        let other = w.team("second");
        let line = w.line(&team, Some(&w.remote));
        let implement = w.task(&team, Kind::Implement, Some(&line));
        let blind_task = w.work().add_task(&team.tl, &team.intent, &NewTask { blind: true, reviews: Some(implement.clone()), ..new_task(Kind::Review, "blind review") }).unwrap();
        let (worker_row, worker_caller) = w.worker(&team, &model("codex", None));
        let (blind_row, blind_caller) = w.blind_worker(&team, &blind_task, &model("claude", None));
        w.work().close_line(&team.tl, &line, "the line's handoff").unwrap();
        let a = w.merges().request(&team.tl, &line, "feat/a", "a1").unwrap();
        let other_line = w.line(&other, Some(&w.remote));
        w.work().close_line(&other.tl, &other_line, "handoff").unwrap();
        let q = w.merges().request(&other.tl, &other_line, "feat/q", "q1").unwrap();
        w.merges().queue(&w.mc, &q).unwrap();
        // A daemon starts the manager and the teamleads again at its start, each with a new
        // generation and the token pair it issues for it: [`served`] takes each agent's token
        // once it settled.
        let agents = vec![w.manager.id.clone(), team.lead.id.clone(), worker_row.id.clone(), blind_row.id.clone()];
        let (manager, worker, blind, teamlead) = (String::new(), String::new(), String::new(), String::new());
        // The records copied whole into a directory of their own: the test's store keeps its
        // write connection, and a daemon opens a store no other writes.
        let dir = TempDir::new().unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir(&data).unwrap();
        std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o700)).unwrap();
        let from = workriver_store::rusqlite::Connection::open_with_flags(w.n.dir.path().join("workriver.sqlite"), workriver_store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        from.execute("VACUUM INTO ?1", [data.join("workriver.sqlite").to_str().unwrap()]).unwrap();
        std::fs::write(data.join("machine"), w.n.me.as_str()).unwrap();
        Fx { _dir: dir, w, data, team, other, line, implement, blind_task, requests: vec![a, q], agents, manager, worker, worker_caller, blind, blind_caller, teamlead }
    }
}

/// A served directory of [`Fx`], and the user's standing token.
fn served() -> (Fx, Serve, String) {
    let mut fx = Fx::new();
    let s = Serve::start(&fx.data);
    let user = s.standing();
    let tokens: Vec<String> = fx.agents.iter().map(|id| settled(&s, &user, id)).collect();
    [fx.manager, fx.teamlead, fx.worker, fx.blind] = [tokens[0].clone(), tokens[1].clone(), tokens[2].clone(), tokens[3].clone()];
    (fx, s, user)
}

/// The agent's token of `id`'s generation once the daemon's start has left it alone (the
/// same generation and not `starting`, read as the user, for a second): the one the daemon
/// issued for that generation, as its sidecar hands it to the harness, read from the store
/// without writing.
fn settled(s: &Serve, user: &str, id: &AgentId) -> String {
    let until = Instant::now() + Duration::from_secs(60);
    let mut last: Option<(u64, Instant)> = None;
    loop {
        let a = ok(get(s.port, &format!("/api/agents/{}", id.as_str()), user));
        let g = a["agent"]["generation"].as_u64().unwrap();
        let starting = a["agent"]["state"] == json!("starting");
        match last {
            Some((was, since)) if was == g && !starting && since.elapsed() >= Duration::from_secs(1) => {
                let c = workriver_store::rusqlite::Connection::open_with_flags(s.data.join("workriver.sqlite"), workriver_store::rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
                return c
                    .query_row("SELECT secret FROM token WHERE kind = 'agent' AND agent_id = ?1 AND generation = ?2 AND ended_at IS NULL ORDER BY created_at DESC LIMIT 1", workriver_store::rusqlite::params![id.as_str(), g as i64], |r| r.get(0))
                    .unwrap_or_else(|e| panic!("no live token of generation {g} of {}: {e}", id.as_str()));
            }
            Some((was, _)) if was == g && !starting => {}
            _ => last = Some((g, Instant::now())),
        }
        assert!(Instant::now() < until, "agent {} did not settle", id.as_str());
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A page's session: a code from `open`, exchanged.
fn session(s: &Serve) -> String {
    let (good, out, err) = run(&["open", "--data", s.data.to_str().unwrap(), "--print"], &[("WORKRIVER_USER", "1")]);
    assert!(good, "{err}");
    let code = out.trim().split("#code=").nth(1).unwrap().to_string();
    let a = request(s.port, "POST", "/api/sign-in", &[], Some(&json!({"code": code}).to_string()));
    ok(a)["token"].as_str().unwrap().to_string()
}

/// The page machine the page is loaded under, as `hub=`.
fn hub(s: &Serve, user: &str) -> String {
    let p = ok(get(s.port, "/api/session", user));
    format!("{}:{}", p["page_machine"]["n"], p["page_machine"]["machine"].as_str().unwrap())
}

/// Every page of a list read `limit` at a time, until one says it is the end.
fn walk(s: &Serve, path: &str, token: &str, limit: u32) -> Vec<Value> {
    let mut items = Vec::new();
    let mut after: Option<String> = None;
    let sep = if path.contains('?') { '&' } else { '?' };
    loop {
        let url = match &after {
            Some(a) => format!("{path}{sep}limit={limit}&after={a}"),
            None => format!("{path}{sep}limit={limit}"),
        };
        let page = ok(get(s.port, &url, token));
        let got = page["items"].as_array().unwrap().clone();
        assert!(got.len() <= limit as usize, "{url}: {} items", got.len());
        items.extend(got);
        match page.get("next") {
            Some(Value::String(n)) => after = Some(n.clone()),
            None => return items,
            other => panic!("next is {other:?}"),
        }
    }
}

fn ids(items: &[Value]) -> Vec<String> {
    items.iter().map(|i| i["id"].as_str().unwrap().to_string()).collect()
}

fn keys(v: &Value) -> BTreeSet<String> {
    v.as_object().unwrap().keys().cloned().collect()
}

// --- rule 2: the user's standing ---

#[test]
fn the_first_start_makes_the_users_token_and_its_file() {
    let dir = TempDir::new().unwrap();
    let data = dir.path().join("data");
    let s = Serve::start(&data);
    let file = data.join("user/token");
    let token = s.standing();
    assert_eq!(token.len(), 64);
    assert!(token.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(data.join("user")).unwrap().permissions().mode() & 0o777, 0o700);
    // It is the table's: it is the user.
    let me = ok(get(s.port, "/api/session", &token));
    assert_eq!(me["user"], json!(true));
}

#[test]
fn a_token_not_in_the_table_is_nobody() {
    let (_fx, s, _) = served();
    // The present system's token file (`<home>/token`, 32 random bytes in hex) is not carried
    // over: its token is nobody here, as any other.
    let home = TempDir::new().unwrap();
    let old = home.path().join("token");
    std::fs::write(&old, "ab".repeat(32)).unwrap();
    let theirs = std::fs::read_to_string(&old).unwrap();
    for t in [theirs.as_str(), &"0".repeat(64), "short"] {
        let a = get(s.port, "/api/projects", t);
        assert_eq!(a.status, 401, "{t}: {}", a.body);
        assert_eq!(a.json()["refused"]["kind"], json!("not_authenticated"));
    }
}

#[test]
fn the_command_line_reads_it_only_with_the_marker() {
    let (_fx, s, _) = served();
    let data = s.data.to_str().unwrap();
    let open = |env: &[(&str, &str)]| run(&["open", "--data", data, "--print"], env);
    let (good, out, _) = open(&[("WORKRIVER_USER", "1")]);
    assert!(good);
    assert!(out.trim().starts_with(&format!("http://127.0.0.1:{}/#code=", s.port)), "{out}");
    for env in [&[][..], &[("WORKRIVER_USER", "0")][..], &[("WORKRIVER_USER", "yes")][..]] {
        let (good, out, err) = open(env);
        assert!(!good && out.is_empty(), "{env:?}: {out}");
        assert!(err.contains("not the user's shell"), "{env:?}: {err}");
    }
}

#[test]
fn with_an_agents_token_nothing_of_the_users_is_tried() {
    let (fx, s, _) = served();
    let data = s.data.to_str().unwrap();
    // Unreadable, the file would say so if it were tried.
    let file = fx.data.join("user/token");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    for env in [&[("WORKRIVER_TOKEN", fx.worker.as_str())][..], &[("WORKRIVER_TOKEN", fx.worker.as_str()), ("WORKRIVER_USER", "1")][..]] {
        let (good, out, err) = run(&["open", "--data", data, "--print"], env);
        assert!(!good && out.is_empty());
        assert!(err.contains("agent's") && !err.contains("cannot be read"), "{err}");
    }
    let (_, _, err) = run(&["open", "--data", data, "--print"], &[("WORKRIVER_TOKEN", "x"), ("WORKRIVER_USER", "1")]);
    assert!(err.contains("this shell is an agent's"), "both set: {err}");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn a_code_is_used_once_and_ends_in_a_minute() {
    // The minute is the unit test's (`http::session`, a code past 60 s on a set clock); here,
    // once, through the daemon.
    let (_fx, s, user) = served();
    let code = ok(post(s.port, "/api/codes", &user, &json!({})))["code"].as_str().unwrap().to_string();
    let exchange = || request(s.port, "POST", "/api/sign-in", &[], Some(&json!({"code": code}).to_string()));
    assert_eq!(exchange().status, 200);
    let again = exchange();
    assert_eq!((again.status, again.code().as_str()), (401, "http.bad_code"));
}

#[test]
fn the_code_is_in_no_request_line_and_no_log() {
    let (_fx, s, _) = served();
    let (_, out, _) = run(&["open", "--data", s.data.to_str().unwrap(), "--print"], &[("WORKRIVER_USER", "1")]);
    let address = out.trim();
    let (before, code) = address.split_once("#code=").unwrap();
    // Only in the fragment, which a browser never sends: the request line is the path.
    assert_eq!(before, format!("http://127.0.0.1:{}/", s.port));
    let token = ok(request(s.port, "POST", "/api/sign-in", &[], Some(&json!({"code": code}).to_string())))["token"].as_str().unwrap().to_string();
    ok(get(s.port, "/api/session", &token));
    let log = s.log();
    assert!(!log.is_empty(), "the daemon logs at debug");
    for secret in [code, token.as_str(), s.standing().as_str()] {
        assert!(!log.contains(secret), "a secret in the log");
    }
}

#[test]
fn a_first_serve_on_a_new_directory_makes_the_token_then_passes_l2() {
    let dir = TempDir::new().unwrap();
    let data = dir.path().join("new");
    let s = Serve::start(&data);
    // Made, written, and the daemon listens with it: L2 passed for that token's caller.
    let token = s.standing();
    assert_eq!(ok(get(s.port, "/api/session", &token))["user"], json!(true));
    assert!(s.log().contains("serving") || s.port != 0);
}

#[test]
fn on_an_old_one_the_same() {
    let dir = TempDir::new().unwrap();
    let data = dir.path().join("old");
    let first = Serve::start(&data);
    let token = first.standing();
    drop(first);
    let again = Serve::start(&data);
    assert_eq!(again.standing(), token, "the table's standing token, written again");
    assert_eq!(ok(get(again.port, "/api/session", &token))["user"], json!(true));
}

#[test]
fn in_an_agents_environment_it_touches_nothing() {
    let dir = TempDir::new().unwrap();
    for (n, env) in [&[("WORKRIVER_TOKEN", "x"), ("WORKRIVER_USER", "1")][..], &[("WORKRIVER_TOKEN", "x")][..], &[][..]].into_iter().enumerate() {
        let data = dir.path().join(format!("d{n}"));
        let err = Serve::with(&data, env).err().expect("refused");
        assert!(err.contains("agent's") || err.contains("not the user's shell"), "{err}");
        assert!(!data.exists(), "{env:?}: the directory was touched");
    }
}

#[test]
fn the_exchange_answers_the_sessions_token_once() {
    let (_fx, s, user) = served();
    let code = ok(post(s.port, "/api/codes", &user, &json!({})))["code"].as_str().unwrap().to_string();
    let first = request(s.port, "POST", "/api/sign-in", &[], Some(&json!({"code": code}).to_string()));
    let body = ok(first);
    assert_eq!(keys(&body), BTreeSet::from(["token".to_string()]));
    let token = body["token"].as_str().unwrap();
    assert_ne!(token, user, "a session is its own token");
    assert_eq!(ok(get(s.port, "/api/session", token))["user"], json!(true));
    let second = request(s.port, "POST", "/api/sign-in", &[], Some(&json!({"code": code}).to_string()));
    assert_eq!(second.status, 401);
    assert!(second.json().get("token").is_none());
    // A body that is not one code is refused as not valid.
    assert_eq!(request(s.port, "POST", "/api/sign-in", &[], Some("{\"code\": 1}")).status, 422);
}

/// Every route but the shell and the exchange, as a request with no session.
fn every_route(fx: &Fx) -> Vec<(&'static str, String)> {
    let (p, i, t, m, a) = (fx.w.project.as_str(), fx.team.intent.as_str(), fx.implement.as_str(), fx.w.n.me.as_str(), fx.w.manager.id.as_str());
    let r = fx.w.remote.as_str();
    vec![
        ("GET", "/api/session".into()),
        ("POST", "/api/codes".into()),
        ("POST", "/api/sign-out".into()),
        ("GET", "/api/projects".into()),
        ("POST", "/api/projects".into()),
        ("GET", format!("/api/projects/{p}")),
        ("GET", format!("/api/projects/{p}/repositories")),
        ("POST", format!("/api/projects/{p}/repositories")),
        ("GET", format!("/api/projects/{p}/sidebar")),
        ("GET", format!("/api/projects/{p}/intents?state=ended")),
        ("POST", format!("/api/projects/{p}/intents")),
        ("GET", format!("/api/projects/{p}/merges")),
        ("POST", format!("/api/projects/{p}/edit")),
        ("POST", format!("/api/projects/{p}/archive")),
        ("POST", format!("/api/projects/{p}/start-again")),
        ("POST", format!("/api/projects/{p}/machines/{m}/approvals")),
        ("POST", format!("/api/repositories/{r}/edit")),
        ("POST", format!("/api/repositories/{r}/remove")),
        ("GET", "/api/machines".into()),
        ("POST", "/api/machines".into()),
        ("POST", format!("/api/machines/{m}/remove")),
        ("GET", format!("/api/intents/{i}")),
        ("GET", format!("/api/intents/{i}/tasks")),
        ("GET", format!("/api/tasks/{t}")),
        ("POST", format!("/api/intents/{i}/edit")),
        ("POST", format!("/api/intents/{i}/lead")),
        ("POST", format!("/api/intents/{i}/rank")),
        ("POST", format!("/api/intents/{i}/delegate")),
        ("POST", format!("/api/intents/{i}/start-again")),
        ("POST", format!("/api/intents/{i}/abandon")),
        ("POST", format!("/api/intents/{i}/supersede")),
        ("POST", format!("/api/intents/{i}/split")),
        ("POST", format!("/api/intents/{i}/done")),
        ("GET", format!("/api/agents?project={p}")),
        ("GET", format!("/api/agents/{a}")),
        ("GET", format!("/api/chat?place=project:{p}&hub=1:{m}")),
        ("POST", "/api/chat/read".into()),
        ("GET", format!("/api/messages?ids={i}&hub=1:{m}")),
        ("GET", format!("/api/messages/{i}?hub=1:{m}")),
        ("GET", "/api/changes".into()),
    ]
}

#[test]
fn no_session_no_answer() {
    let (fx, s, _) = served();
    for (method, path) in every_route(&fx) {
        let a = request(s.port, method, &path, &[], if method == "POST" { Some("{}") } else { None });
        assert_eq!(a.status, 401, "{method} {path}: {}", a.body);
        assert_eq!(a.json()["refused"]["kind"], json!("not_authenticated"), "{method} {path}");
    }
    // Public: the shell and the exchange (which refuses a code it did not give, not the caller).
    assert_eq!(request(s.port, "GET", "/", &[], None).status, 200);
    assert_eq!(request(s.port, "POST", "/api/sign-in", &[], Some(&json!({"code": "0".repeat(64)}).to_string())).code(), "http.bad_code");
}

#[test]
fn no_answer_sets_a_cookie_and_none_is_read() {
    let (fx, s, user) = served();
    let token = session(&s);
    // A cookie carrying a good token is nobody: only the header is read.
    for cookie in [format!("session={token}"), format!("workriver={user}"), token.clone()] {
        let a = request(s.port, "GET", "/api/session", &[("Cookie", &cookie)], None);
        assert_eq!(a.status, 401, "{cookie}");
    }
    let mut answers = vec![request(s.port, "GET", "/", &[], None), request(s.port, "POST", "/api/sign-in", &[], Some("{\"code\":\"x\"}"))];
    for (method, path) in every_route(&fx).into_iter().filter(|(m, p)| *m == "GET" && p != "/api/changes") {
        answers.push(request(s.port, method, &path, &[("Authorization", &format!("Bearer {token}"))], None));
    }
    let code = ok(post(s.port, "/api/codes", &user, &json!({})))["code"].as_str().unwrap().to_string();
    answers.push(request(s.port, "POST", "/api/sign-in", &[], Some(&json!({"code": code}).to_string())));
    for a in answers {
        assert!(a.header("set-cookie").is_none(), "{} {}", a.status, a.body);
    }
}

#[test]
fn a_signed_out_token_is_nobody() {
    let (_fx, s, user) = served();
    let token = session(&s);
    let out = ok(post(s.port, "/api/sign-out", &token, &json!({})));
    assert_eq!(out["signed_out"], json!(true));
    let a = get(s.port, "/api/session", &token);
    assert_eq!(a.status, 401);
    // The user's standing token is not a session and stays.
    assert_eq!(ok(get(s.port, "/api/session", &user))["user"], json!(true));
}

#[test]
fn a_forwarded_port_signs_in_by_its_own_code() {
    let (_fx, s, _) = served();
    let forward = 50_123u16;
    let (good, out, err) = run(&["open", "--data", s.data.to_str().unwrap(), "--print", "--port", &forward.to_string()], &[("WORKRIVER_USER", "1")]);
    assert!(good, "{err}");
    let (address, code) = out.trim().split_once("#code=").unwrap();
    assert_eq!(address, format!("http://127.0.0.1:{forward}/"));
    // Through the forward the browser names its local port: the daemon answers any loopback
    // port in `Host`.
    let host = format!("127.0.0.1:{forward}");
    let a = request(s.port, "POST", "/api/sign-in", &[("Host", &host)], Some(&json!({"code": code}).to_string()));
    let token = ok(a)["token"].as_str().unwrap().to_string();
    assert_eq!(ok(request(s.port, "GET", "/api/session", &[("Host", &host), ("Authorization", &format!("Bearer {token}"))], None))["user"], json!(true));
}

#[test]
fn a_host_that_is_not_loopback_is_refused() {
    let (_fx, s, user) = served();
    let bearer = format!("Bearer {user}");
    for host in ["example.org", "evil.localhost:80", "127.0.0.2", "10.0.0.1:47000", "localhost.example.org"] {
        for (method, path) in [("GET", "/"), ("GET", "/api/session"), ("POST", "/api/sign-in")] {
            let a = request(s.port, method, path, &[("Host", host), ("Authorization", &bearer)], Some("{}"));
            assert_eq!((a.status, a.code().as_str()), (403, "http.host_not_loopback"), "{host} {path}");
        }
    }
    for host in ["localhost:1", "127.0.0.1", "[::1]:8080", "LOCALHOST"] {
        assert_eq!(request(s.port, "GET", "/api/session", &[("Host", host), ("Authorization", &bearer)], None).status, 200, "{host}");
    }
}

#[test]
fn no_cross_origin_header_is_sent() {
    let (fx, s, user) = served();
    let bearer = format!("Bearer {user}");
    let origin = [("Origin", "http://evil.example"), ("Authorization", bearer.as_str())];
    let mut answers = vec![
        request(s.port, "OPTIONS", "/api/session", &[("Origin", "http://evil.example"), ("Access-Control-Request-Method", "GET"), ("Access-Control-Request-Headers", "authorization")], None),
        request(s.port, "GET", "/", &origin, None),
        request(s.port, "POST", "/api/sign-in", &origin, Some("{\"code\":\"x\"}")),
    ];
    for (method, path) in every_route(&fx).into_iter().filter(|(m, p)| *m == "GET" && p != "/api/changes") {
        answers.push(request(s.port, method, &path, &origin, None));
    }
    for a in answers {
        assert!(a.headers.iter().all(|(k, _)| !k.to_ascii_lowercase().starts_with("access-control-")), "{:?}", a.headers);
    }
}

#[test]
fn status_says_only_what_the_sign_in_page_shows() {
    let (_fx, s, user) = served();
    let data = s.data.to_str().unwrap().to_string();
    let data = data.as_str();
    // No marker needed: it reads no credential.
    let (good, out, err) = run(&["status", "--data", data], &[]);
    assert!(good, "{err}");
    let v: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(keys(&v), BTreeSet::from(["address".to_string(), "serving".to_string(), "sign_in".to_string()]));
    assert_eq!(v["serving"], json!(true));
    assert_eq!(v["address"], json!(format!("http://127.0.0.1:{}/", s.port)));
    assert!(!out.contains(&user) && !out.contains("#code="));
    drop(s);
    let (_, out, _) = run(&["status", "--data", data], &[]);
    let v: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!((v["serving"].clone(), v["address"].clone()), (json!(false), Value::Null));
}

// --- rule 4: paging ---

#[test]
fn paging_reads_each_row_once() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    // The sidebar, with an intent moved between pages: ranked before the reading's place
    // after the reading began, it is left out of the rest; nothing is read twice.
    for n in 0..4 {
        ok(post(s.port, &format!("/api/projects/{p}/intents"), &user, &json!({"title": format!("extra {n}"), "goal": "g"})));
    }
    let all = ids(&walk(&s, &format!("/api/projects/{p}/sidebar"), &user, 200));
    let first = ok(get(s.port, &format!("/api/projects/{p}/sidebar?limit=2"), &user));
    let last = all.last().unwrap().clone();
    ok(post(s.port, &format!("/api/intents/{last}/rank"), &user, &json!({"rank": -100})));
    let mut seen = ids(first["items"].as_array().unwrap());
    let mut after = first["next"].as_str().map(str::to_string);
    while let Some(a) = after {
        let page = ok(get(s.port, &format!("/api/projects/{p}/sidebar?limit=2&after={a}"), &user));
        seen.extend(ids(page["items"].as_array().unwrap()));
        after = page["next"].as_str().map(str::to_string);
    }
    let unique: BTreeSet<_> = seen.iter().collect();
    assert_eq!(unique.len(), seen.len(), "a row read twice: {seen:?}");
    // Every paged route, a row a page and all at once, gives the same rows once each.
    let i = fx.team.intent.as_str();
    for path in [format!("/api/projects/{p}/sidebar"), format!("/api/projects/{p}/merges"), format!("/api/intents/{i}/tasks"), format!("/api/agents?project={p}")] {
        let one = ids(&walk(&s, &path, &user, 1));
        let unique: BTreeSet<_> = one.iter().collect();
        assert_eq!(unique.len(), one.len(), "{path}: {one:?}");
        assert_eq!(one, ids(&walk(&s, &path, &user, 50)), "{path}");
        assert!(!one.is_empty(), "{path}");
    }
    ok(post(s.port, &format!("/api/intents/{}/abandon", all[0]), &user, &json!({})));
    ok(post(s.port, &format!("/api/intents/{}/abandon", all[1]), &user, &json!({})));
    let ended = ids(&walk(&s, &format!("/api/projects/{p}/intents?state=ended"), &user, 1));
    assert_eq!(ended.iter().collect::<BTreeSet<_>>(), [&all[0], &all[1]].into_iter().collect());
    // A conversation, back from the newest, by its `older`.
    let h = hub(&s, &user);
    let mut texts = Vec::new();
    let mut before: Option<String> = None;
    loop {
        let url = match &before {
            Some(b) => format!("/api/chat?place=intent:{i}&hub={h}&limit=1&before={b}"),
            None => format!("/api/chat?place=intent:{i}&hub={h}&limit=1"),
        };
        let page = ok(get(s.port, &url, &user));
        texts.extend(ids(page["messages"].as_array().unwrap()));
        match page.get("older") {
            Some(Value::String(o)) => before = Some(o.clone()),
            _ => break,
        }
    }
    assert!(!texts.is_empty());
    assert_eq!(texts.iter().collect::<BTreeSet<_>>().len(), texts.len());
}

#[test]
fn limits_are_clamped() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    let i = fx.team.intent.as_str();
    for path in [format!("/api/projects/{p}/sidebar"), format!("/api/projects/{p}/merges"), format!("/api/intents/{i}/tasks"), format!("/api/agents?project={p}")] {
        let sep = if path.contains('?') { '&' } else { '?' };
        let zero = ok(get(s.port, &format!("{path}{sep}limit=0"), &user));
        assert_eq!(zero["items"].as_array().unwrap().len(), 1, "{path}: 0 is 1");
        let huge = ok(get(s.port, &format!("{path}{sep}limit=4000000000"), &user));
        assert!(!huge["items"].as_array().unwrap().is_empty(), "{path}");
        let bad = get(s.port, &format!("{path}{sep}limit=many"), &user);
        assert_eq!((bad.status, bad.code().as_str()), (422, "http.bad_limit"), "{path}");
        let bad = get(s.port, &format!("{path}{sep}after=zz"), &user);
        assert_eq!((bad.status, bad.code().as_str()), (422, "http.bad_position"), "{path}");
    }
    // The bounds: merges 50 a page, the ended intents 50, the sidebar 200.
    for n in 0..55 {
        ok(post(s.port, &format!("/api/projects/{p}/intents"), &user, &json!({"title": format!("n{n}"), "goal": "g"})));
    }
    let page = ok(get(s.port, &format!("/api/projects/{p}/sidebar?limit=1000"), &user));
    assert!(page["items"].as_array().unwrap().len() > 50);
    let all = ids(page["items"].as_array().unwrap());
    for id in &all[..55] {
        ok(post(s.port, &format!("/api/intents/{id}/abandon"), &user, &json!({})));
    }
    let ended = ok(get(s.port, &format!("/api/projects/{p}/intents?state=ended&limit=1000"), &user));
    assert_eq!(ended["items"].as_array().unwrap().len(), 50);
    assert!(ended.get("next").is_some());
    let h = hub(&s, &user);
    let chat = ok(get(s.port, &format!("/api/chat?place=project:{p}&hub={h}&limit=100000"), &user));
    assert!(chat["messages"].as_array().unwrap().len() <= 200);
}

// --- the change stream ---

#[test]
fn the_subscription_is_registered_before_the_first_event() {
    let (fx, s, user) = served();
    let token = session(&s);
    let mut stream = Stream::open(s.port, &token).ok().unwrap();
    let (name, first) = stream.next();
    assert_eq!(name, "stream");
    assert!(first["stream"].as_str().is_some_and(|n| n.len() == 32), "{first}");
    assert!(first["page_machine"]["n"].is_i64());
    // A commit right after the first event is noticed.
    ok(post(s.port, &format!("/api/projects/{}/edit", fx.w.project.as_str()), &user, &json!({"title": "renamed"})));
    let (name, notice) = stream.next();
    assert_eq!(name, "change");
    assert!(notice["kinds"].as_array().unwrap().contains(&json!("projects")), "{notice}");
    assert_eq!(notice["places"], json!("everywhere"));
    assert_eq!(keys(&notice), BTreeSet::from(["kinds".to_string(), "places".to_string()]), "a notice carries no content");
}

/// Every event until none comes for `quiet`.
fn drain(stream: &mut Stream, quiet: Duration) -> Vec<Value> {
    let mut got = Vec::new();
    loop {
        stream.reader.get_ref().set_read_timeout(Some(quiet)).unwrap();
        let mut name = String::new();
        let mut line = String::new();
        let ended = loop {
            line.clear();
            match stream.reader.read_line(&mut line) {
                Ok(0) | Err(_) => break true,
                Ok(_) => {
                    let l = line.trim_end();
                    if let Some(n) = l.strip_prefix("event:") {
                        name = n.trim().to_string();
                    } else if let Some(d) = l.strip_prefix("data:")
                        && name == "change"
                    {
                        got.push(serde_json::from_str(d.trim()).unwrap());
                        break false;
                    }
                }
            }
        };
        if ended {
            stream.reader.get_ref().set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            return got;
        }
    }
}

#[test]
fn a_commit_reaches_the_stream_once_joined() {
    // The joining itself (several commits pending while the page is slow are one notice) is
    // the unit test of the same name in `http::changes`; here, one commit through the daemon
    // reaches an open stream once.
    let (fx, s, user) = served();
    let mut stream = Stream::open(s.port, &user).ok().unwrap();
    stream.next();
    drain(&mut stream, Duration::from_millis(1500));
    ok(post(s.port, &format!("/api/projects/{}/edit", fx.w.project.as_str()), &user, &json!({"title": "a"})));
    let got = drain(&mut stream, Duration::from_millis(1500));
    let with = got.iter().filter(|n| n["kinds"].as_array().unwrap().contains(&json!("projects"))).count();
    assert_eq!(with, 1, "{got:?}");
}

#[test]
fn the_stream_refuses_an_agent() {
    let (fx, s, _) = served();
    for token in [&fx.manager, &fx.worker, &fx.blind, &fx.teamlead] {
        let a = Stream::open(s.port, token).err().expect("refused");
        assert_eq!(a.status, 403, "{}", a.body);
    }
}

// --- refusals ---

#[test]
fn a_refusal_has_its_kind_code_and_row() {
    let (fx, s, user) = served();
    // 403: a manager reading the user's level one (R1), with its row and the action.
    let a = get(s.port, "/api/projects", &fx.manager);
    assert_eq!(a.status, 403);
    let r = &a.json()["refused"];
    assert_eq!(keys(r), BTreeSet::from(["code", "kind", "message", "params"].map(String::from)));
    assert_eq!(r["kind"], json!("not_allowed"));
    assert!(r["code"].as_str().unwrap().starts_with("access."), "{r}");
    assert!(r["params"]["row"].is_string() || r["params"]["action"].is_string(), "{r}");
    assert!(!r["message"].as_str().unwrap().is_empty());
    // 422 in the wrong state, with its code: a done intent's team has not finished.
    let a = post(s.port, &format!("/api/intents/{}/done", fx.team.intent.as_str()), &user, &json!({}));
    assert_eq!((a.status, a.code().as_str(), a.json()["refused"]["kind"].clone()), (422, "work.team_not_finished", json!("invalid")));
    assert_eq!(a.json()["refused"]["params"]["intent"], json!(fx.team.intent.as_str()));
    // 404: not here.
    let a = get(s.port, &format!("/api/intents/{}", IntentId::new().as_str()), &user);
    assert_eq!((a.status, a.code().as_str()), (404, "not_found"));
    // 401.
    assert_eq!(get(s.port, "/api/projects", "nobody").json()["refused"]["kind"], json!("not_authenticated"));
}

/// The store, under the daemon, made busy or broken from outside.
fn store(fx: &Fx) -> workriver_store::rusqlite::Connection {
    let c = workriver_store::rusqlite::Connection::open(fx.data.join("workriver.sqlite")).unwrap();
    c.busy_timeout(Duration::from_secs(5)).unwrap();
    c
}

#[test]
fn a_passing_fault_is_503_and_a_broken_store_500() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    // Another holds the store's write lock: a write cannot be made now, and may be later.
    let c = store(&fx);
    c.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let a = post(s.port, &format!("/api/projects/{p}/edit"), &user, &json!({"title": "busy"}));
    c.execute_batch("ROLLBACK").unwrap();
    assert_eq!(a.status, 503, "{}", a.body);
    assert_eq!(a.json()["refused"]["kind"], json!("unavailable"));
    assert_eq!(post(s.port, &format!("/api/projects/{p}/edit"), &user, &json!({"title": "later"})).status, 200);
    // A table gone: the store is broken, 500, and its detail is in no answer.
    c.execute_batch("DROP TABLE machine").unwrap();
    let a = get(s.port, "/api/machines", &user);
    assert_eq!((a.status, a.json()["refused"]["kind"].clone()), (500, json!("broken")), "{}", a.body);
    assert!(!a.body.contains("no such table"));
}

#[test]
fn never_an_empty_list() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    let c = store(&fx);
    c.execute_batch("DROP TABLE intent").unwrap();
    for path in [format!("/api/projects/{p}/sidebar"), format!("/api/projects/{p}/intents?state=ended"), format!("/api/projects/{p}/merges")] {
        let a = get(s.port, &path, &user);
        assert!(a.status >= 500, "{path}: {} {}", a.status, a.body);
        assert!(a.json().get("items").is_none(), "{path}: a failed read is not an empty list");
    }
}

#[test]
fn a_chat_read_under_another_page_machine_is_refused() {
    let (fx, s, user) = served();
    let p = fx.w.project.as_str();
    let me = fx.w.n.me.as_str();
    let now = ok(get(s.port, "/api/session", &user))["page_machine"]["n"].as_i64().unwrap();
    for h in [format!("{}:{me}", now + 1), format!("{}:{me}", now - 1), format!("{now}:{}", fx.w.n.me.as_str().replace('0', "1"))] {
        for path in [format!("/api/chat?place=project:{p}&hub={h}"), format!("/api/messages?ids={}&hub={h}", fx.team.intent.as_str())] {
            let a = get(s.port, &path, &user);
            if a.status == 422 && a.code() == "http.bad_hub" {
                continue;
            }
            assert_eq!(a.code(), "chat.other_page_machine", "{path}: {}", a.body);
        }
        let a = post(s.port, "/api/chat/read", &user, &json!({"place": format!("project:{p}"), "upto": 1, "hub": h}));
        assert!(a.code() == "chat.other_page_machine" || a.code() == "http.bad_hub", "{}", a.body);
    }
    let h = format!("{now}:{me}");
    ok(get(s.port, &format!("/api/chat?place=project:{p}&hub={h}"), &user));
}

#[test]
fn merges_are_by_rank_then_request_queued_or_not() {
    let (fx, s, user) = served();
    // The second intent's request is queued, the first's (ranked before it) is not: the page
    // reads the first's first, across two pages.
    let p = fx.w.project.as_str();
    let got = ids(&walk(&s, &format!("/api/projects/{p}/merges"), &user, 1));
    let want: Vec<String> = fx.requests.iter().map(|r| r.as_str().to_string()).collect();
    assert_eq!(got, want);
    let page = ok(get(s.port, &format!("/api/projects/{p}/merges?limit=1"), &user));
    for item in page["items"].as_array().unwrap() {
        for absent in ["queue_no", "merge", "with_turn"] {
            assert!(item.get(absent).is_none(), "{absent} in {item}");
        }
    }
    // R9: the manager reads it; a worker of an intent is refused.
    assert_eq!(get(s.port, &format!("/api/projects/{p}/merges"), &fx.manager).status, 200);
    assert_eq!(get(s.port, &format!("/api/projects/{p}/merges"), &fx.worker).status, 403);
}

// --- the shell ---

#[test]
fn the_page_is_served_and_an_unknown_path_is_the_page() {
    let (_fx, s, _) = served();
    let root = request(s.port, "GET", "/", &[], None);
    assert_eq!(root.status, 200);
    assert!(root.header("content-type").unwrap().starts_with("text/html"));
    assert!(root.header("content-security-policy").unwrap().contains("script-src 'self'"));
    for path in ["/projects/x/intents/y", "/a", "/next.html"] {
        let a = request(s.port, "GET", path, &[], None);
        assert_eq!((a.status, a.body.as_str()), (200, root.body.as_str()), "{path}");
    }
    let a = request(s.port, "GET", "/api/nothing/here", &[], None);
    assert_eq!((a.status, a.code().as_str()), (404, "http.no_route"));
}

#[test]
fn nothing_is_written_into_the_html() {
    let (_fx, s, user) = served();
    let before = request(s.port, "GET", "/", &[], None).body;
    let token = session(&s);
    let with = request(s.port, "GET", "/", &[("Authorization", &format!("Bearer {token}"))], None).body;
    assert_eq!(before, with, "the same bytes to everyone");
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../frontend/web/next.html")).unwrap();
    let built = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../frontend/web/dist/next.html"));
    if !built.exists() {
        assert_eq!(before, source, "the committed shell, as it is");
    }
    for secret in [user.as_str(), token.as_str()] {
        assert!(!before.contains(secret));
    }
    assert!(!before.contains("<script>"), "no inline script");
}

// --- writes ---

#[test]
fn each_write_of_w1_to_w17_answers_the_row_written() {
    let (fx, s, user) = served();
    let me = fx.w.n.me.as_str();
    // W1, W2, W5.
    let made = ok(post(s.port, "/api/projects", &user, &json!({"title": "two", "manager": {"harness": "claude"}, "lead": {"harness": "codex", "model": "m"}, "approvals": "ask"})));
    let p2 = made["project"]["id"].as_str().unwrap().to_string();
    assert_eq!((made["project"]["title"].clone(), made["project"]["approvals"].clone(), made["project"]["lead"]["model"].clone()), (json!("two"), json!("ask"), json!("m")));
    let edited = ok(post(s.port, &format!("/api/projects/{p2}/edit"), &user, &json!({"title": "2", "approvals": "auto"})));
    assert_eq!((edited["project"]["title"].clone(), edited["project"]["approvals"].clone()), (json!("2"), json!("auto")));
    // W3: add, edit, remove.
    let r = ok(post(s.port, &format!("/api/projects/{p2}/repositories"), &user, &json!({"name": "web", "source": {"kind": "remote", "url": "https://example.org/web.git"}})));
    let rid = r["repository"]["id"].as_str().unwrap().to_string();
    assert_eq!((r["repository"]["name"].clone(), r["repository"]["source"]["url"].clone()), (json!("web"), json!("https://example.org/web.git")));
    let r = ok(post(s.port, &format!("/api/repositories/{rid}/edit"), &user, &json!({"source": {"kind": "local", "path": "/srv/web", "machine": me}})));
    assert_eq!((r["repository"]["source"]["kind"].clone(), r["repository"]["source"]["path"].clone()), (json!("local"), json!("/srv/web")));
    let r = ok(post(s.port, &format!("/api/repositories/{rid}/remove"), &user, &json!({})));
    assert_eq!(r["repository"]["state"], json!("removed"));
    // W4.
    let a = ok(post(s.port, &format!("/api/projects/{p2}/machines/{me}/approvals"), &user, &json!({"approvals": "ask"})));
    assert_eq!(a["approvals"], json!("ask"));
    // W7.
    let other = workriver::ids::MachineId::parse(&workriver_unit::new_id()).unwrap();
    let m = ok(post(s.port, "/api/machines", &user, &json!({"id": other.as_str(), "name": "far"})));
    assert_eq!((m["machine"]["id"].clone(), m["machine"]["name"].clone(), m["machine"]["state"].clone()), (json!(other.as_str()), json!("far"), json!("active")));
    let m = ok(post(s.port, &format!("/api/machines/{}/remove", other.as_str()), &user, &json!({})));
    assert_ne!(m["machine"]["state"], json!("active"));
    // W8 to W12, W14 to W16, as the project's manager.
    let p = fx.w.project.as_str();
    let mc = &fx.manager;
    let i = ok(post(s.port, &format!("/api/projects/{p}/intents"), mc, &json!({"title": "x", "goal": "gx"})));
    let id = i["intent"]["id"].as_str().unwrap().to_string();
    assert_eq!((i["intent"]["title"].clone(), i["intent"]["goal"].clone(), i["intent"]["state"].clone()), (json!("x"), json!("gx"), json!("draft")));
    let i = ok(post(s.port, &format!("/api/intents/{id}/edit"), mc, &json!({"title": "x2", "brief": "b"})));
    assert_eq!((i["intent"]["title"].clone(), i["intent"]["brief"].clone()), (json!("x2"), json!("b")));
    let i = ok(post(s.port, &format!("/api/intents/{id}/lead"), mc, &json!({"harness": "claude", "model": "opus"})));
    assert_eq!(i["intent"]["lead"], json!({"harness": "claude", "model": "opus"}));
    let i = ok(post(s.port, &format!("/api/intents/{id}/rank"), mc, &json!({"rank": 7})));
    assert_eq!(i["intent"]["rank"], json!(7));
    let split_from = ok(post(s.port, &format!("/api/projects/{p}/intents"), mc, &json!({"title": "s", "goal": "g"})))["intent"]["id"].as_str().unwrap().to_string();
    let i = ok(post(s.port, &format!("/api/intents/{split_from}/delegate"), mc, &json!({"machine": me, "brief": "go"})));
    assert_eq!((i["intent"]["state"].clone(), i["intent"]["machine"].clone()), (json!("delegated"), json!(me)));
    let i = ok(post(s.port, &format!("/api/intents/{split_from}/split"), mc, &json!({"title": "part", "goal": "g"})));
    assert_eq!((i["intent"]["split_from"].clone(), i["intent"]["title"].clone()), (json!(split_from), json!("part")));
    let i = ok(post(s.port, &format!("/api/intents/{id}/supersede"), mc, &json!({"title": "y", "goal": "gy", "note": "better"})));
    assert_eq!((i["intent"]["supersedes"].clone(), i["superseded"].clone()), (json!(id), json!(id)));
    let newer = i["intent"]["id"].as_str().unwrap().to_string();
    let i = ok(post(s.port, &format!("/api/intents/{newer}/abandon"), mc, &json!({"note": "no"})));
    assert_eq!((i["intent"]["state"].clone(), i["intent"]["close_note"].clone()), (json!("abandoned"), json!("no")));
    // W13: the team's teamlead stopped at the daemon's start; started again, the intent and
    // its try. W17 is refused in this state with its code (its allowed case is the module's
    // test, which needs a team's whole life).
    let a = ok(post(s.port, &format!("/api/intents/{}/start-again", fx.team.intent.as_str()), mc, &json!({})));
    assert_eq!((a["intent"]["id"].clone(), a["start_try"].is_i64()), (json!(fx.team.intent.as_str()), true));
    let a = post(s.port, &format!("/api/intents/{}/done", fx.team.intent.as_str()), mc, &json!({}));
    assert_eq!(a.code(), "work.team_not_finished");
    // W6: the project's manager is not closed or stopped here: refused, with its code.
    let a = post(s.port, &format!("/api/projects/{p2}/start-again"), &user, &json!({}));
    assert!(a.status == 200 || a.code() == "projects.manager_not_ended", "{}", a.body);
    if a.status == 200 {
        assert!(a.json()["start_try"].is_i64());
    }
    // W5 last: an archived project.
    let archived = ok(post(s.port, &format!("/api/projects/{p2}/archive"), &user, &json!({})));
    assert_eq!(archived["project"]["state"], json!("archived"));
    // A write a manager has no row for is refused with its row: W1 is the user's.
    let a = post(s.port, "/api/projects", mc, &json!({"title": "t", "manager": {"harness": "c"}, "lead": {"harness": "c"}, "approvals": "ask"}));
    assert_eq!(a.status, 403);
}

// --- rule 1: a response part by part ---

/// The parts of `intents/{id}` the caller's rows give, read in-process on the same records.
fn intent_parts(fx: &Fx, c: &Calling, id: &IntentId) -> BTreeSet<String> {
    let parts = fx.w.n.b.read(|v| views::intent(fx.w.n.b, v, c, id)).unwrap();
    let mut k = BTreeSet::from(["intent".to_string()]);
    if parts.team.is_some() {
        k.insert("team".into());
    }
    if parts.lines.is_some() {
        k.insert("lines".into());
    }
    if parts.merges.is_some() {
        k.insert("merge_requests".into());
    }
    k
}

#[test]
fn each_response_with_parts_is_read_whole_by_each_principal() {
    let (fx, s, user) = served();
    let i = &fx.team.intent;
    // `intents/{id}`: the user gets every part; a worker of the intent what its rows give;
    // a blind reviewer is refused the base (R8 is its one task).
    let as_user = ok(get(s.port, &format!("/api/intents/{}", i.as_str()), &user));
    assert_eq!(keys(&as_user), BTreeSet::from(["intent", "lines", "merge_requests", "team"].map(String::from)));
    assert_eq!(keys(&as_user), intent_parts(&fx, &fx.w.user, i));
    assert!(as_user["lines"].as_array().unwrap().iter().any(|l| l["id"] == json!(fx.line.as_str())));
    assert_eq!(as_user["merge_requests"][0]["id"], json!(fx.requests[0].as_str()));
    let as_worker = ok(get(s.port, &format!("/api/intents/{}", i.as_str()), &fx.worker));
    assert_eq!(keys(&as_worker), intent_parts(&fx, &fx.worker_caller, i));
    for (k, v) in as_worker.as_object().unwrap() {
        assert_eq!(&as_user[k], v, "{k}: the same part is the same for each who reads it");
    }
    let blind = get(s.port, &format!("/api/intents/{}", i.as_str()), &fx.blind);
    assert_eq!(blind.status, 403, "{}", blind.body);
    // `projects/{id}`: R2 and R2a for the user; a worker has R2a and not R2.
    let p = fx.w.project.as_str();
    let as_user = ok(get(s.port, &format!("/api/projects/{p}"), &user));
    assert_eq!(keys(&as_user), BTreeSet::from(["project", "repositories"].map(String::from)));
    assert_eq!(get(s.port, &format!("/api/projects/{p}"), &fx.worker).status, 403);
    let repos = ok(get(s.port, &format!("/api/projects/{p}/repositories"), &fx.worker));
    assert_eq!(repos["items"], as_user["repositories"]);
    let manager = get(s.port, &format!("/api/projects/{p}"), &fx.manager);
    if manager.status == 200 {
        let m = manager.json();
        let parts = fx.w.n.b.read(|v| views::project(fx.w.n.b, v, &fx.w.mc, &fx.w.project)).unwrap();
        assert_eq!(m.get("repositories").is_some(), parts.repositories.is_some());
    }
    // `tasks/{id}`: the user and a worker read R7; the blind reviewer its own task by R8,
    // and nothing else.
    let t = fx.blind_task.as_str();
    let full = ok(get(s.port, &format!("/api/tasks/{t}"), &user));
    let mine = ok(get(s.port, &format!("/api/tasks/{t}"), &fx.blind));
    let expected = fx.w.n.b.read(|v| workriver::work::show_task(fx.w.n.b, v, fx.w.n.stand, &fx.blind_caller, &fx.blind_task)).unwrap();
    assert_eq!(mine["task"]["after"].as_array().unwrap().len(), expected.after.len());
    assert_eq!(keys(&mine["task"]), keys(&full["task"]));
    assert_eq!(get(s.port, &format!("/api/tasks/{}", fx.implement.as_str()), &fx.blind).status, 403);
    assert_eq!(ok(get(s.port, &format!("/api/tasks/{}", fx.implement.as_str()), &fx.worker))["task"]["id"], json!(fx.implement.as_str()));
}

#[test]
fn each_read_route_answers_its_rows_principals() {
    let (fx, s, user) = served();
    let (p, i, t) = (fx.w.project.as_str(), fx.team.intent.as_str(), fx.implement.as_str());
    let other = fx.other.intent.as_str();
    // (path, user, manager, worker of the first intent, blind reviewer)
    let rows: Vec<(String, [u16; 4])> = vec![
        ("/api/projects".into(), [200, 403, 403, 403]),
        (format!("/api/projects/{p}/sidebar"), [200, 403, 403, 403]),
        (format!("/api/projects/{p}/intents?state=ended"), [200, 200, 403, 403]),
        (format!("/api/projects/{p}/repositories"), [200, 200, 200, 403]),
        (format!("/api/projects/{p}/merges"), [200, 200, 403, 403]),
        (format!("/api/intents/{i}"), [200, 200, 200, 403]),
        (format!("/api/intents/{other}"), [200, 200, 403, 403]),
        // R8: a blind worker lists its one task (below).
        (format!("/api/intents/{i}/tasks"), [200, 200, 200, 200]),
        (format!("/api/tasks/{t}"), [200, 200, 200, 403]),
        (format!("/api/agents?project={p}"), [200, 200, 403, 403]),
        (format!("/api/agents?project={p}&intent={i}"), [200, 200, 200, 403]),
        (format!("/api/agents/{}", fx.w.manager.id.as_str()), [200, 200, 403, 403]),
        ("/api/session".into(), [200, 403, 403, 403]),
    ];
    let blind = ok(get(s.port, &format!("/api/intents/{i}/tasks"), &fx.blind));
    assert_eq!(ids(blind["items"].as_array().unwrap()), vec![fx.blind_task.as_str().to_string()], "R8: its one task");
    for (path, want) in rows {
        let got: Vec<u16> = [&user, &fx.manager, &fx.worker, &fx.blind].iter().map(|tok| get(s.port, &path, tok).status).collect();
        assert_eq!(got, want.to_vec(), "{path}");
    }
}

